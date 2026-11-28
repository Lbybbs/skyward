use anyhow::{ensure, Context, Result};
use clap::{Parser, Subcommand};
use sha2::{Digest, Sha256};
use skyward_config::ramdisk as paths;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

mod avb;
mod described;

use skyward_bootimg::{BootImage, Ramdisk};

/// Builds Skyward recovery images from a device's own stock images.
#[derive(Parser)]
#[command(name = "skyward-pack")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Print an image's header and the files in its ramdisk.
    List { image: PathBuf },
    /// Write one ramdisk file to stdout.
    Cat { image: PathBuf, path: String },
    /// Unpack and pack an image's ramdisk unchanged, to check that a rebuilt
    /// archive keeps every entry.
    Repack { image: PathBuf, out: PathBuf },
    /// Take partitions out of a package on the phone maker's server, by the
    /// names the package gives them, fetching only what those partitions take
    /// of it: the packages are gigabytes, and one partition of one is not.
    Take {
        /// The package, by its URL.
        package: String,
        /// A partition to take out, by its name in the package.
        #[arg(long)]
        partition: Vec<String>,
        /// The folder to write them in, each as `<name>.img`.
        #[arg(long)]
        out: PathBuf,
    },
    /// Join a kernel and another image's ramdisk into one boot image.
    Boot {
        /// Image holding the kernel (the device's boot partition).
        #[arg(long)]
        kernel: PathBuf,
        /// Image holding the ramdisk.
        #[arg(long)]
        ramdisk: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Build a Skyward recovery image on top of the device's stock recovery:
    /// its init, adbd, SELinux policy and libraries stay, the recovery
    /// service becomes Skyward. The image fills the whole partition and ends
    /// in an unsigned AVB footer of its own.
    Recovery {
        /// The device's stock recovery image: the whole partition, as the
        /// phone or a full update package holds it, ending in its AVB footer.
        #[arg(long)]
        stock: PathBuf,
        /// Skyward built for the device (aarch64-linux-android).
        #[arg(long)]
        binary: PathBuf,
        /// The first program of a system installed beside the installed
        /// one, skyward-system-init built for the device and linked
        /// statically.
        #[arg(long)]
        system_init: PathBuf,
        /// The device configuration, devices/<codename>.toml.
        #[arg(long)]
        config: PathBuf,
        /// The UI typeface.
        #[arg(long)]
        font: PathBuf,
        /// The terminal's monospaced typeface.
        #[arg(long)]
        mono: PathBuf,
        /// The monospaced typeface's licence, which goes with it.
        #[arg(long)]
        mono_license: PathBuf,
        /// An account the recovery's own tables are to name, as
        /// `name:uid:gid`, for a program whose init script names an account
        /// only the system installed beside the recovery keeps.
        #[arg(long)]
        account: Vec<String>,
        /// A property line to have the recovery start with, as `key=value`.
        #[arg(long)]
        prop: Vec<String>,
        /// A boot configuration line to have the image carry, as
        /// `key=value`: a vendor boot image is where a phone's own boot
        /// configuration from the vendor partition is put in front of.
        #[arg(long)]
        bootconfig: Vec<String>,
        #[arg(long)]
        out: PathBuf,
    },
    /// Print the stock build a device's recovery is made on, as lines of
    /// name=value: its version, where its full update package is, and the
    /// SHA-256 of the recovery partition in that package. Given somewhere
    /// to write it, also take that partition out of the package on its
    /// server, reading only what the partition takes, and write it there
    /// once its SHA-256 is that one.
    Stock {
        /// The device configuration, devices/<codename>.toml.
        #[arg(long)]
        config: PathBuf,
        /// Where to write the stock recovery image.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Take what a device's own partitions say of the programs they carry
    /// out of its stock build's full update package on its server: the
    /// init scripts, the service descriptions, the accounts and the build
    /// properties of each partition that carries such programs, written
    /// under `out` as the partition and then the path in it. Only the
    /// parts of the package that hold these files are downloaded, each
    /// checked against the package's own sum of it.
    Described {
        /// The device configuration, devices/<codename>.toml.
        #[arg(long)]
        config: PathBuf,
        /// A partition to take them out of; vendor, odm and system_ext
        /// when none is named.
        #[arg(long = "partition")]
        partitions: Vec<String>,
        /// The folder to write the files under, which is not there yet.
        #[arg(long)]
        out: PathBuf,
    },
}

fn main() -> Result<()> {
    match Cli::parse().cmd {
        Cmd::List { image } => list(&image),
        Cmd::Cat { image, path } => {
            let rd = Ramdisk::decode(&BootImage::read(&image)?.ramdisk)?;
            let e = rd.find(&path).with_context(|| format!("{path} is not in the ramdisk"))?;
            std::io::stdout().write_all(&e.data)?;
            Ok(())
        }
        Cmd::Repack { image, out } => {
            let mut img = BootImage::read(&image)?;
            img.ramdisk = Ramdisk::decode(&img.ramdisk)?.encode()?;
            write(&out, &img, &img.to_bytes()?)
        }
        Cmd::Boot { kernel, ramdisk, out } => {
            let mut img = BootImage::read(&ramdisk)?;
            img.kernel = BootImage::read(&kernel)?.kernel;
            write(&out, &img, &img.to_bytes()?)
        }
        Cmd::Recovery { stock, binary, system_init, config, font, mono, mono_license, bootconfig, prop, account, out } => {
            let size = partition_size(&stock)?;
            let read = |p: &PathBuf| std::fs::read(p).with_context(|| format!("read {}", p.display()));
            skyward_config::DeviceConfig::load(&config)?;
            let parts = Parts {
                accounts: account,
                props: prop,
                binary: read(&binary)?,
                system_init: read(&system_init)?,
                config: read(&config)?,
                font: read(&font)?,
                mono: read(&mono)?,
                mono_license: read(&mono_license)?,
            };
            // A phone with a recovery partition has the recovery's ramdisk in
            // a boot image of its own; one without keeps it as a run of the
            // vendor boot image's ramdisk, the run the bootloader takes for
            // the recovery.
            let bytes = match std::fs::read(&stock).with_context(|| format!("read {}", stock.display()))? {
                stock_bytes if skyward_bootimg::VendorBoot::parse(&stock_bytes).is_ok() => {
                    let mut vendor = skyward_bootimg::VendorBoot::parse(&stock_bytes).context("read the vendor boot image")?;
                    let run = vendor
                        .ramdisks
                        .iter()
                        .position(|run| run.kind == skyward_bootimg::KIND_RECOVERY)
                        .with_context(|| format!("{} holds no run for the recovery", stock.display()))?;
                    let name = vendor.ramdisks[run].name.clone();
                    vendor.ramdisks[run].bytes = skyward_ramdisk(&vendor.ramdisks[run].bytes, &parts, &stock)?;
                    // A vendor boot image carries the platform's own ramdisk
                    // beside the recovery's, and init reads the properties of
                    // that one first: a property the recovery is to start with
                    // has to be put there as well, or the platform's is the
                    // one init keeps.
                    for other in vendor.ramdisks.iter_mut().filter(|r| r.kind == skyward_bootimg::KIND_PLATFORM) {
                        let mut rd = Ramdisk::decode(&other.bytes)?;
                        without_its_build(&mut rd);
    for said in &parts.accounts {
        let fields: Vec<&str> = said.split(':').collect();
        anyhow::ensure!(fields.len() == 3, "{said} is not name:uid:gid");
        let (name, uid, gid) = (fields[0], fields[1], fields[2]);
        // The recovery's /etc is a link to the system's own, so the tables
        // are written where it points.
        let etc = match rd.find("etc").map(|entry| String::from_utf8_lossy(&entry.data).to_string()) {
            Some(target) if target.starts_with('/') => target.trim_end_matches('/').to_string(),
            _ => "/etc".to_string(),
        };
        for (path, line) in [
            (format!("{etc}/passwd"), format!("{name}:x:{uid}:{gid}::/data/{name}:/system/bin/sh")),
            (format!("{etc}/group"), format!("{name}:x:{gid}:")),
        ] {
            let path = path.as_str();
            match rd.find(path) {
                Some(entry) => {
                    let mut data = entry.data.clone();
                    if !data.ends_with(b"\n") {
                        data.push(b'\n');
                    }
                    data.extend_from_slice(line.as_bytes());
                    data.push(b'\n');
                    rd.replace(path, data)?;
                }
                None => rd.add(path, 0o644, format!("{line}\n").into_bytes())?,
            }
        }
    }
                        if rd.find(paths::PROP_DEFAULT).is_some() && !parts.props.is_empty() {
                            let props = patched_props(&rd, &parts.props)?;
                            rd.replace(paths::PROP_DEFAULT, props)?;
                        }
                        other.bytes = rd.encode()?;
                    }
                    for said in &bootconfig {
                        let (key, _) = said.split_once('=').with_context(|| format!("{said} names no value"))?;
                        // A key said again replaces the one the image came
                        // with, so that what the recovery reports is what was
                        // asked for and nothing else.
                        let kept: Vec<&[u8]> = vendor
                            .bootconfig
                            .split(|b| *b == b'\n')
                            .filter(|line| !line.starts_with(key.as_bytes()) || line.get(key.len()) != Some(&b'='))
                            .filter(|line| !line.is_empty())
                            .collect();
                        let mut merged = kept.join(&b'\n');
                        if !merged.is_empty() {
                            merged.push(b'\n');
                        }
                        merged.extend_from_slice(said.as_bytes());
                        merged.push(b'\n');
                        vendor.bootconfig = merged;
                    }
                    let bytes = vendor.to_bytes()?;
                    println!("the recovery's ramdisk {name:?} is {} bytes", vendor.ramdisks[run].bytes.len());
                    avb::footed(&bytes, "vendor_boot", size, &Sha256::digest(&bytes))?
                }
                _ => {
                    let mut img = BootImage::read(&stock)?;
                    img.ramdisk = skyward_ramdisk(&img.ramdisk, &parts, &stock)?;
                    let bytes = img.to_bytes()?;
                    avb::footed(&bytes, "recovery", size, &Sha256::digest(&bytes))?
                }
            };
            std::fs::write(&out, &bytes).with_context(|| format!("write {}", out.display()))?;
            println!("wrote {} ({} bytes in all)", out.display(), bytes.len());
            Ok(())
        }
        Cmd::Stock { config, out } => {
            let stock = skyward_config::DeviceConfig::load(&config)?.stock.with_context(|| format!("{} names no stock build", config.display()))?;
            println!("version={}\npackage={}\nrecovery={}", stock.version, stock.package, stock.recovery);
            match out {
                Some(out) => take_stock_recovery(&stock, &out),
                None => Ok(()),
            }
        }
        Cmd::Take { package, partition, out } => {
            std::fs::create_dir_all(&out).with_context(|| format!("make {}", out.display()))?;
            let payload = unpayload::Payload::open_url(&package).with_context(|| format!("open {package}"))?;
            let options = unpayload::ExtractOptions { output_dir: out.clone(), partitions: partition.clone(), ..Default::default() };
            let report = |event: unpayload::Event<'_>| match event {
                unpayload::Event::Started { partitions } => {
                    for (name, bytes) in partitions {
                        println!("taking {name} out of the package: {bytes} bytes");
                    }
                }
                unpayload::Event::Extracted(image) => println!("took {} out: {} bytes", image.partition, image.size),
                unpayload::Event::Progress { .. } => {}
            };
            let taken = payload.extract(&options, &report).with_context(|| format!("take {partition:?} out of {package}"))?;
            for image in taken {
                let to = out.join(format!("{}.img", image.partition));
                std::fs::rename(&image.path, &to).with_context(|| format!("move {} to {}", image.path.display(), to.display()))?;
                println!("wrote {} ({} bytes)", to.display(), image.size);
            }
            Ok(())
        }
        Cmd::Described { config, partitions, out } => {
            let stock = skyward_config::DeviceConfig::load(&config)?.stock.with_context(|| format!("{} names no stock build", config.display()))?;
            let partitions = if partitions.is_empty() { skyward_programs::phone::PARTITIONS.map(str::to_string).to_vec() } else { partitions };
            described::take(&stock.package, &partitions, &out)
        }
    }
}

/// What Skyward puts in the recovery's ramdisk, read from the files the
/// packer was given.
struct Parts {
    /// Accounts the recovery's own tables are to name, as `name:uid:gid`.
    accounts: Vec<String>,
    /// Properties put in the property file the recovery starts with, which
    /// init takes as they are and will not change afterwards: what the
    /// recovery must say of itself from the first property it reads.
    props: Vec<String>,
    binary: Vec<u8>,
    system_init: Vec<u8>,
    config: Vec<u8>,
    font: Vec<u8>,
    mono: Vec<u8>,
    mono_license: Vec<u8>,
}

/// The property file a ramdisk carries, with the properties the recovery is
/// to start with, and with the three the installed system is asked for put
/// where init reads them first: init takes the first line it reads of a
/// property and turns away the rest.
fn patched_props(rd: &Ramdisk, extra: &[String]) -> Result<Vec<u8>> {
    let stock_props = &rd
        .find(paths::PROP_DEFAULT)
        .with_context(|| format!("{} is not in the ramdisk", paths::PROP_DEFAULT))?
        .data;
    let mut props = without(stock_props, &BUILD_VERSION);
    props.extend_from_slice(b"\nro.secure=0\nro.adb.secure=0\nro.debuggable=1\nro.ota.allow_downgrade=true\n");
    for said in extra {
        let (key, _) = said.split_once('=').with_context(|| format!("{said} names no value"))?;
        // init takes the first line it reads of a property and turns away the
        // rest, so the line is put where the one it replaces was rather than
        // after it, which would be read too late to be the first.
        let mut lines: Vec<Vec<u8>> = props.split(|b| *b == b'\n').map(|line| line.to_vec()).collect();
        let matches = |line: &[u8]| line.starts_with(key.as_bytes()) && line.get(key.len()) == Some(&b'=');
        let mut placed = false;
        let mut kept: Vec<Vec<u8>> = Vec::with_capacity(lines.len() + 1);
        for line in lines.drain(..) {
            match matches(&line) {
                true if !placed => {
                    kept.push(said.as_bytes().to_vec());
                    placed = true;
                }
                true => {}
                false => kept.push(line),
            }
        }
        if !placed {
            kept.push(said.as_bytes().to_vec());
        }
        kept.retain(|line| !line.is_empty());
        let mut merged = kept.join(&b'\n');
        merged.push(b'\n');
        props = merged;
    }
    Ok(props)
}

/// Whether a property says which Android the ramdisk it is in was built for.
/// `ro.build.version.release` is set once and kept, so a ramdisk that says its
/// own would have the recovery report the build it was packed from rather than
/// the system installed beside it — and MediaTek's secure world reads that
/// report when it decides whether a key blob is one it may read at all. The
/// recovery adopts the installed system's instead, which it can only do where
/// nothing said its own first.
fn names_the_build(key: &str) -> bool {
    key.ends_with(".build.version.release")
        || key.ends_with(".build.version.release_or_codename")
        || key.ends_with(".build.version.release_or_preview_display")
        || key.ends_with(".build.version.security_patch")
        || key.ends_with(".build.security_patch")
}

/// `props` with the lines that name the build taken out.
fn without_named_build(props: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(props.len());
    for line in props.split(|b| *b == b'\n') {
        let key = line.split(|b| *b == b'=').next().unwrap_or(line);
        let named = std::str::from_utf8(key).is_ok_and(names_the_build);
        if named {
            continue;
        }
        out.extend_from_slice(line);
        out.push(b'\n');
    }
    out
}

/// Take the lines that name the build out of every property file of a
/// ramdisk, which is what the recovery does before packing each of them.
fn without_its_build(rd: &mut Ramdisk) {
    for entry in rd.entries.iter_mut() {
        let name = entry.name.as_str();
        let props = name == "prop.default" || name == "default.prop" || name.ends_with(".prop");
        if props {
            entry.data = without_named_build(&entry.data);
        }
    }
}

/// The stock recovery's ramdisk, `stock`'s, with the recovery service
/// replaced by Skyward's and what it reads added; compressed again as the
/// stock one was.
fn skyward_ramdisk(stock: &[u8], parts: &Parts, image: &Path) -> Result<Vec<u8>> {
    let mut rd = Ramdisk::decode(stock)?;
    // A stock recovery ramdisk has no third-party tree; refuse to build on
    // top of another custom recovery.
    if let Some(e) = rd.entries.iter().find(|e| e.name == "FFiles" || e.name.starts_with("twres")) {
        anyhow::bail!("{} holds {}, which is not a stock recovery", image.display(), e.name);
    }
    rd.replace(paths::RECOVERY, parts.binary.clone())?;
    without_its_build(&mut rd);
    // Install scripts look for the commands a stock recovery lacks among its
    // programs, and its unzip there too, a link to ziptool until it points
    // here; the recovery binary is each of them.
    let (_, recovery) = paths::RECOVERY.rsplit_once('/').expect("the recovery binary is in a folder");
    for command in paths::COMMANDS {
        rd.link(command, recovery)?;
    }
    rd.add(paths::SYSTEM_INIT, 0o755, parts.system_init.clone())?;
    rd.add(paths::CONFIG, 0o644, parts.config.clone())?;
    rd.add(paths::FONT, 0o644, parts.font.clone())?;
    rd.add(paths::MONO, 0o644, parts.mono.clone())?;
    rd.add(paths::MONO_LICENSE, 0o644, parts.mono_license.clone())?;
    // A stock ramdisk may run logd without any scheduling profiles, and logd
    // stops as soon as it cannot find the one it asks for.
    if rd.find(paths::TASK_PROFILES).is_none() {
        rd.add(paths::TASK_PROFILES, 0o644, TASK_PROFILES.to_vec())?;
    }
    rd.add(paths::MTP_RC, 0o644, MTP_RC.to_vec())?;
    // On an unlocked device adbd keeps root when ro.secure is 0 and lets any
    // computer in without authorization when ro.adb.secure is 0; init lets a
    // later line of a property file override an earlier one. update_engine
    // refuses a package built before the recovery itself unless both of the
    // last two are set; the recovery checks packages against the installed
    // system instead.
    let props = patched_props(&rd, &parts.props)?;
    rd.replace(paths::PROP_DEFAULT, props)?;
    rd.encode()
}

/// The partition a recovery is made on, as a full update package names it.
const RECOVERY: &str = "recovery";

/// Take the recovery partition out of the stock build's full update package
/// on its server, reading only what that partition takes of it, and write it
/// to `out` once its SHA-256 is the one the configuration names.
fn take_stock_recovery(stock: &skyward_config::Stock, out: &Path) -> Result<()> {
    let parent = out.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent).with_context(|| format!("make {}", parent.display()))?;
    // Taken out beside where it goes, so it is moved there whole.
    let work = tempfile::Builder::new().prefix(".stock").tempdir_in(parent).with_context(|| format!("make a folder in {}", parent.display()))?;
    let payload = unpayload::Payload::open_url(&stock.package).with_context(|| format!("open {}", stock.package))?;
    let options = unpayload::ExtractOptions { output_dir: work.path().to_path_buf(), partitions: vec![RECOVERY.into()], ..Default::default() };
    let report = |event: unpayload::Event<'_>| match event {
        unpayload::Event::Started { partitions } => {
            for (name, bytes) in partitions {
                println!("taking {name} out of the package: {bytes} bytes");
            }
        }
        unpayload::Event::Extracted(image) => println!("took {} out: {} bytes", image.partition, image.size),
        unpayload::Event::Progress { .. } => {}
    };
    let taken = payload.extract(&options, &report).with_context(|| format!("take {RECOVERY} out of {}", stock.package))?;
    let image = taken.iter().find(|i| i.partition == RECOVERY).with_context(|| format!("{} holds no {RECOVERY} partition", stock.package))?;
    let sum = hex::encode(image.sha256.as_deref().context("the package's own sum of the image was not checked")?);
    ensure!(sum == stock.recovery, "the {RECOVERY} partition in {} has the SHA-256 {sum}, where the configuration names {}", stock.package, stock.recovery);
    std::fs::rename(&image.path, out).with_context(|| format!("move {} to {}", image.path.display(), out.display()))?;
    println!("wrote {} ({} bytes), its SHA-256 the one the configuration names", out.display(), image.size);
    Ok(())
}

/// The size of the partition `stock` fills: all of it, as the phone and a
/// full update package hold it, which its AVB footer ends.
fn partition_size(stock: &Path) -> Result<usize> {
    let mut file = File::open(stock).with_context(|| format!("open {}", stock.display()))?;
    let size = file.metadata().with_context(|| format!("stat {}", stock.display()))?.len();
    let mut magic = [0u8; 4];
    if size >= 64 {
        file.seek(SeekFrom::Start(size - 64)).with_context(|| format!("seek in {}", stock.display()))?;
        file.read_exact(&mut magic).with_context(|| format!("read {}", stock.display()))?;
    }
    ensure!(
        &magic == b"AVBf",
        "{} does not end in an AVB footer; give the whole recovery partition, as the phone or a full update package holds it",
        stock.display()
    );
    Ok(usize::try_from(size)?)
}

/// What a recovery image says about the build it is: the version and patch
/// levels of its own ramdisk's system and vendor partition, which are older
/// than those installed beside it whenever the phone has taken an update.
/// The phone's secure services read these to tell the secure world which
/// build is running, and keys the installed system made are refused when
/// they say the wrong one, so they are left out here for the recovery to
/// fill in from the installed system once it has that mounted.
const BUILD_VERSION: [&str; 3] = ["ro.build.version.release", "ro.build.version.security_patch", "ro.vendor.build.security_patch"];

/// The scheduling profiles a recovery's programs look up by name. A
/// recovery's cgroup setup mounts no controllers, so of all a system's
/// profiles do, only the timer slack applies here.
const TASK_PROFILES: &[u8] = include_bytes!("task_profiles.json");

/// The init rules that give the USB port file transfer beside adb, which a
/// stock recovery does not offer.
const MTP_RC: &[u8] = include_bytes!("mtp.rc");

/// A property file without the lines that set any of `names`.
fn without(props: &[u8], names: &[&str]) -> Vec<u8> {
    let mut out = Vec::with_capacity(props.len());
    for line in props.split_inclusive(|b| *b == b'\n') {
        let key = line.split(|b| *b == b'=').next().unwrap_or_default();
        if !names.iter().any(|n| n.as_bytes() == key) {
            out.extend_from_slice(line);
        }
    }
    out
}

/// Write `bytes`, the image `img` makes, to `out`.
fn write(out: &Path, img: &BootImage, bytes: &[u8]) -> Result<()> {
    std::fs::write(out, bytes).with_context(|| format!("write {}", out.display()))?;
    println!(
        "wrote {} ({} bytes kernel, {} bytes ramdisk, {} bytes in all)",
        out.display(),
        img.kernel.len(),
        img.ramdisk.len(),
        bytes.len()
    );
    Ok(())
}

fn list(image: &Path) -> Result<()> {
    let img = BootImage::read(image)?;
    let h = &img.header;
    println!(
        "header v{}  kernel {} bytes  ramdisk {} bytes  {:?}",
        h.header_version(),
        img.kernel.len(),
        img.ramdisk.len(),
        h.osversionpatch
    );
    if img.ramdisk.is_empty() {
        return Ok(());
    }
    let rd = Ramdisk::decode(&img.ramdisk)?;
    for e in &rd.entries {
        println!("{:06o} {:>5}:{:<5} {:>10}  {}", e.mode, e.uid, e.gid, e.data.len(), e.name);
    }
    println!("{} entries", rd.entries.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lines_that_set_a_name_are_the_only_ones_left_out() {
        let props = b"ro.build.id=TQ\nro.build.version.release=13\nro.build.version.release_or_codename=13\nro.product.name=ishtar\n\
ro.vendor.build.security_patch=2026-10-01\nro.vendor.build.security_patch_level=1\n";
        let out = without(props, &BUILD_VERSION);
        let text = String::from_utf8(out).expect("property files are text");
        assert!(!text.contains("ro.build.version.release=13"));
        assert!(!text.contains("ro.vendor.build.security_patch=2026-10-01"), "the vendor partition's patch level is left out too");
        assert!(text.contains("ro.build.version.release_or_codename=13"), "a longer name is left alone");
        assert!(text.contains("ro.vendor.build.security_patch_level=1"), "a longer name is left alone");
        assert!(text.contains("ro.build.id=TQ") && text.contains("ro.product.name=ishtar"));
    }

    #[test]
    fn the_profiles_name_all_the_recovery_asks_for() {
        let profiles: serde_json::Value = serde_json::from_slice(TASK_PROFILES).expect("the profiles are JSON");
        let names = |key: &str| -> Vec<String> {
            profiles[key].as_array().expect("a list").iter().map(|p| p["Name"].as_str().expect("a name").to_string()).collect()
        };
        let (plain, aggregate) = (names("Profiles"), names("AggregateProfiles"));
        // What libprocessgroup asks for when a program sets its scheduling
        // policy, and what the recovery's own init scripts give logd.
        let asked = [
            "SCHED_SP_DEFAULT",
            "SCHED_SP_BACKGROUND",
            "SCHED_SP_FOREGROUND",
            "SCHED_SP_TOP_APP",
            "SCHED_SP_SYSTEM",
            "SCHED_SP_RT_APP",
            "CPUSET_SP_DEFAULT",
            "CPUSET_SP_BACKGROUND",
            "CPUSET_SP_FOREGROUND",
            "CPUSET_SP_TOP_APP",
            "CPUSET_SP_SYSTEM",
            "CPUSET_SP_RESTRICTED",
            "BlkIOBackground",
            "BlkIOForeground",
            "ServiceCapacityLow",
        ];
        for name in asked {
            assert!(plain.iter().chain(&aggregate).any(|n| n == name), "{name} is missing");
        }
        for a in profiles["AggregateProfiles"].as_array().expect("a list") {
            for part in a["Profiles"].as_array().expect("a list") {
                let part = part.as_str().expect("a name");
                assert!(plain.iter().any(|n| n == part), "{} is made of {part}, which is not a profile", a["Name"]);
            }
        }
    }

    #[test]
    fn the_partition_is_as_large_as_a_stock_image_ending_in_its_footer() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("recovery.img");
        let mut whole = vec![0u8; 8192];
        whole[8192 - 64..8192 - 60].copy_from_slice(b"AVBf");
        std::fs::write(&path, &whole).unwrap();
        assert_eq!(partition_size(&path).unwrap(), 8192);
        std::fs::write(&path, &whole[..8000]).unwrap();
        assert!(partition_size(&path).is_err(), "an image cut short of its partition's end");
        std::fs::write(&path, b"AVBf").unwrap();
        assert!(partition_size(&path).is_err(), "too short to end in a footer");
    }

    #[test]
    fn a_file_without_a_last_newline_keeps_its_last_line() {
        let out = without(b"a=1\nro.build.version.release=13", &BUILD_VERSION);
        assert_eq!(out, b"a=1\n");
        let kept = without(b"a=1\nb=2", &BUILD_VERSION);
        assert_eq!(kept, b"a=1\nb=2");
    }
}
