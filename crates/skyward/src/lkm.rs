//! The kernel module a phone's root runs from: which KMI its kernel is, the
//! image the module is patched into, and the work of doing that.
//!
//! The patching is the fork's own: their `ksud boot-patch` writes the module
//! into the ramdisk and puts its bootstrap in `init`'s place. The recovery
//! downloads that patcher and the module, keeps the image it started from,
//! and writes the patched one only once it is whole.

use anyhow::{Context, Result, ensure};
use skyward_net::download::{self, Progress, Sum};
use skyward_net::ksu::{self, Provider, Release};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// The CPU the modules are built for.
pub const ABI: &str = "aarch64";

/// Where the images the work keeps go.
pub const LKM_INTO: &str = "/data/media/0/skyward";
/// Where under it the work keeps what it downloads and the image it replaced.
pub const WORK: &str = "lkm";
/// Where the image that was patched is kept, by release, to go back to.
const BACKUP: &str = "backup";

/// The partition the module is patched into, without its slot.
const PARTITION: &str = "init_boot";

/// The kernel's KMI, such as `android16-6.12`, from the running kernel's
/// own version string.
pub fn kmi() -> Result<String> {
    let version = fs::read_to_string("/proc/version").context("read /proc/version")?;
    parse_kmi(&version)
}

/// The KMI a version string names: the `android16-6.12` of
/// `Linux version 6.12.69-android16-6-gb1d12d482d76`, or its second form,
/// `6.12.69-android16-6.12`. GKI keeps to a KMI's ABI, so the patch level
/// after it does not matter.
pub fn parse_kmi(text: &str) -> Result<String> {
    let rest = match text.split_once('-') {
        Some((_, rest)) => rest,
        None => anyhow::bail!("{text:?} names no kernel"),
    };
    let android = rest
        .split_once('-')
        .map(|(first, _)| first)
        .filter(|first| first.starts_with("android"))
        .with_context(|| format!("{text:?} names no KMI"))?;
    // `android16-6.12` may already be the whole KMI, or the kernel may give
    // its version as `android16-6` and the KMI's own part may not follow.
    let (major, minor) = version_after(text).with_context(|| format!("{text:?} names no kernel version"))?;
    let k = format!("{android}-{major}.{minor}");
    ensure!(k.starts_with("android"), "unreachable: {k} is a KMI");
    Ok(k)
}

/// The kernel version's major and minor, as `Linux version 6.12.69-…` names
/// them.
fn version_after(text: &str) -> Option<(u32, u32)> {
    let at = text.find("version ")? + "version ".len();
    let rest = &text[at..];
    let digits = rest.split_once('-').map(|(first, _)| first).unwrap_or(rest);
    let mut parts = digits.split('.');
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

/// The slot the phone runs from, which its boot control names.
pub fn slot() -> String {
    match skyward_sys::prop("ro.boot.slot_suffix").as_deref() {
        Some("_a") => "_a".into(),
        Some("_b") => "_b".into(),
        _ => "_a".into(),
    }
}

/// The partition the patched image goes to, for the slot the phone runs
/// from.
pub fn partition(slot: &str) -> PathBuf {
    Path::new(skyward_block::BY_NAME).join(format!("{PARTITION}{slot}"))
}

/// Read a whole partition.
pub fn read_image(path: &Path) -> Result<Vec<u8>> {
    let mut file = fs::File::open(path).with_context(|| format!("open {}", path.display()))?;
    let mut data = Vec::new();
    std::io::Read::read_to_end(&mut file, &mut data).with_context(|| format!("read {}", path.display()))?;
    ensure!(!data.is_empty(), "{} is empty", path.display());
    Ok(data)
}

/// Write a whole image back into a partition, and have it on the disk
/// before returning.
pub fn write_image(path: &Path, data: &[u8]) -> Result<()> {
    use std::io::Write;
    let file = fs::OpenOptions::new()
        .write(true)
        .open(path)
        .with_context(|| format!("open {} for writing", path.display()))?;
    let mut file = file;
    file.write_all(data).with_context(|| format!("write {}", path.display()))?;
    file.sync_all().with_context(|| format!("sync {}", path.display()))?;
    Ok(())
}

/// How the work goes, as the page tells it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The release is being asked of GitHub.
    Asking,
    /// What the release holds, once GitHub has answered.
    Found { tag: String, module: String, size: u64 },
    /// The module is on its way: how far, of how many bytes.
    Downloading { done: u64, total: u64 },
    /// The image the module is patched into is being read and kept.
    Reading,
    /// The provider's own patcher is running on the image.
    Patching,
    /// The patched image is on its way into the partition.
    Writing { done: u64, total: u64 },
    /// It went in; the phone starts the patched image next time.
    Written { kept: PathBuf },
    /// A line the work or the patcher printed, for the page to show as it
    /// comes.
    Log(String),
    /// It did not, and why.
    Failed(String),
}

/// One patch to make: a provider's module, into the slot the phone runs
/// from, with what it needs kept under `into`.
#[derive(Clone)]
pub struct Task {
    pub provider: Provider,
    pub kmi: String,
    /// The slot whose image is patched, `_a` or `_b`.
    pub slot: String,
    /// The partition, `init_boot` or `boot`.
    pub partition: String,
    pub into: PathBuf,
}

pub struct Worker {
    worker: skyward_sys::worker::Worker<Event>,
}

impl Worker {
    pub fn start(task: Task, servers: skyward_net::http::Servers) -> Result<Worker> {
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let worker = skyward_sys::worker::Worker::start("lkm", move |teller| {
            let tell = |event: Event| {
                teller.tell(event);
            };
            if let Err(e) = patch(&task, servers, &stopping, &tell) {
                let why = format!("{e:#}");
                let _ = skyward_sys::kmsg(&format!("lkm: {why}"));
                tell(Event::Failed(why));
            }
        })?;
        let _ = &stop;
        Ok(Worker { worker })
    }

    pub fn events(&self) -> Vec<Event> {
        self.worker.events()
    }

    pub fn ended(&self) -> bool {
        self.worker.ended()
    }

}

fn patch(task: &Task, servers: skyward_net::http::Servers, stop: &AtomicBool, tell: &dyn Fn(Event)) -> Result<()> {
    let log = |line: String| tell(Event::Log(line));
    tell(Event::Asking);
    let agent = skyward_net::http::agent(servers);
    let release: Release = ksu::latest(&agent, task.provider, &task.kmi, ABI)?;
    tell(Event::Found {
        tag: release.tag.clone(),
        module: release.module.name.clone(),
        size: release.module.size,
    });

    let folder = task.into.join(WORK).join(task.provider.name.replace(' ', "-"));
    fs::create_dir_all(&folder).with_context(|| format!("make {}", folder.display()))?;

    let module = folder.join(&release.module.name);
    download_asset(&agent, &release, &release.module.url, &release.module.sha256, &module, stop, |p| match p {
        Progress::Downloading { done, total } | Progress::Checking { done, total } => tell(Event::Downloading { done, total }),
    })?;

    let patcher = match (&release.patcher, task.provider.patcher_asset()) {
        (Some(asset), Some(name)) => {
            let path = folder.join(name);
            download_asset(&agent, &release, &asset.url, &asset.sha256, &path, stop, |_| {})?;
            // The patcher is a program the recovery runs: it has to be.
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755))
                .with_context(|| format!("make {} runnable", path.display()))?;
            Some(path)
        }
        _ => None,
    };
    let patcher = patcher.with_context(|| {
        format!("{} ships no patcher; its module is saved in {} for a computer to patch with", task.provider.name, folder.display())
    })?;

    tell(Event::Reading);
    let partition = Path::new(skyward_block::BY_NAME).join(format!("{}{}", task.partition, task.slot));
    let stock = read_image(&partition)?;
    log(format!("{}({}{}) {} bytes, sha256 {}", partition.display(), task.partition, task.slot, stock.len(), sha256_hex(&stock)?));
    // The partition ends in the AVB footer avbtool laid over the image; the
    // image itself is what a patcher takes, and `strip_footer` gives it.
    let bare = strip_footer(&stock)?;
    log(format!("without the AVB footer: {} bytes", bare.len()));
    let kept = folder.join(BACKUP).join(format!("{}{}-{}.img", task.partition, task.slot, release.version()));
    if !kept.exists() {
        fs::create_dir_all(kept.parent().expect("the backup has a folder"))
            .with_context(|| format!("make {}", kept.parent().expect("a folder").display()))?;
        fs::write(&kept, &stock).with_context(|| format!("keep the image in {}", kept.display()))?;
    }

    tell(Event::Patching);
    let stock_path = folder.join("stock.img");
    fs::write(&stock_path, &bare).with_context(|| format!("write {}", stock_path.display()))?;
    let out = folder.join("patched");
    let _ = fs::remove_dir_all(&out);
    fs::create_dir_all(&out).with_context(|| format!("make {}", out.display()))?;
    log(format!("$ {} boot-patch -b stock.img -m {} --kmi {} -o patched", patcher.display(), release.module.name, task.kmi));
    let mut child = std::process::Command::new(&patcher)
        .args(["boot-patch", "-b"])
        .arg(&stock_path)
        .arg("-m")
        .arg(&module)
        .arg("--kmi")
        .arg(&task.kmi)
        .arg("-o")
        .arg(&out)
        .arg("--out-name")
        .arg("init_boot.img")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .with_context(|| format!("run {}", patcher.display()))?;
    {
        use std::io::{BufRead, BufReader};
        let mut readers: Vec<Box<dyn BufRead + Send>> = Vec::new();
        if let Some(stdout) = child.stdout.take() {
            readers.push(Box::new(BufReader::new(stdout)));
        }
        if let Some(stderr) = child.stderr.take() {
            readers.push(Box::new(BufReader::new(stderr)));
        }
        let mut lines: Vec<String> = Vec::new();
        for mut reader in readers {
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap_or(0) > 0 {
                let text = line.trim_end().to_string();
                line.clear();
                if !text.is_empty() {
                    lines.push(text.clone());
                    log(text);
                }
            }
        }
        let status = child.wait().with_context(|| format!("wait for {}", patcher.display()))?;
        ensure!(status.success(), "{} ended with {status}: {}", patcher.display(), lines.last().cloned().unwrap_or_else(|| "no reason given".into()));
    }
    let patched = out.join("init_boot.img");
    let image = read_image(&patched).with_context(|| format!("read {}", patched.display()))?;
    ensure!(
        image.len() <= stock.len(),
        "the patched image is {} bytes, larger than the {} the partition holds",
        image.len(),
        stock.len()
    );

    log(format!("patched image: {} bytes, sha256 {}", image.len(), sha256_hex(&image)?));
    tell(Event::Writing { done: 0, total: image.len() as u64 });
    // The rest of the partition is zeroed: the footer the stock image ended
    // in names a size and a digest that the patched image no longer has.
    let mut whole = vec![0u8; stock.len()];
    whole[..image.len()].copy_from_slice(&image);
    write_image(&partition, &whole)?;
    log(format!("written into {} ({} bytes)", partition.display(), whole.len()));
    tell(Event::Writing { done: image.len() as u64, total: image.len() as u64 });
    // The vbmeta of the slot names the digest the stock image had, and the
    // bootloader stops at a mismatch. It is rewritten with verification
    // disabled before the phone starts again, the stock one kept first.
    let vbmeta = Path::new(skyward_block::BY_NAME).join(format!("vbmeta{}", task.slot));
    let stock_vbmeta = read_image(&vbmeta)?;
    let kept_vbmeta = folder.join(BACKUP).join(format!("vbmeta{}-{}-{}.img", task.slot, task.provider.name.replace(' ', "-"), release.version()));
    if !kept_vbmeta.exists() {
        fs::write(&kept_vbmeta, &stock_vbmeta).with_context(|| format!("keep the vbmeta in {}", kept_vbmeta.display()))?;
    }
    let disabled = vbmeta_disabled(&stock_vbmeta)?;
    let mut whole_vbmeta = vec![0u8; stock_vbmeta.len()];
    whole_vbmeta[..disabled.len()].copy_from_slice(&disabled);
    write_image(&vbmeta, &whole_vbmeta)?;
    log(format!("{}: verification disabled ({} bytes, stock kept in {})", vbmeta.display(), disabled.len(), kept_vbmeta.display()));

    let _ = skyward_sys::kmsg(&format!("lkm: {} {} patched into {}", task.provider.name, release.tag, partition.display()));
    tell(Event::Written { kept });
    Ok(())
}

fn download_asset(
    agent: &ureq::Agent,
    _release: &Release,
    url: &str,
    sha256: &Option<String>,
    into: &Path,
    stop: &AtomicBool,
    mut progress: impl FnMut(Progress),
) -> Result<()> {
    let sum = match sha256 {
        Some(hex) => Sum::Sha256(hex.clone()),
        None => anyhow::bail!("{} comes without a digest, which is not taken", into.display()),
    };
    download::fetch(agent, url, into, &sum, stop, &mut progress).with_context(|| format!("download {}", into.display()))?;
    Ok(())
}

/// Put back the image that was patched, for the newest backup in `into`.
pub fn rollback(into: &Path) -> Result<PathBuf> {
    let slot = slot();
    let mut kept: Vec<PathBuf> = Vec::new();
    let work = into.join(WORK);
    if work.is_dir() {
        for provider in fs::read_dir(&work).with_context(|| format!("read {}", work.display()))? {
            let provider = provider?;
            let backup = provider.path().join(BACKUP);
            if !backup.is_dir() {
                continue;
            }
            for file in fs::read_dir(&backup).with_context(|| format!("read {}", backup.display()))? {
                let file = file?;
                let name = file.file_name().to_string_lossy().into_owned();
                if name.starts_with(&format!("{PARTITION}{slot}-")) && name.ends_with(".img") {
                    kept.push(file.path());
                }
            }
        }
    }
    kept.sort();
    let newest = kept.last().context("nothing was patched, so there is nothing to go back to")?.clone();
    let image = read_image(&newest)?;
    let partition = self::partition(&slot);
    let now = read_image(&partition)?;
    ensure!(image.len() == now.len(), "the kept image is not the partition's size");
    write_image(&partition, &image)?;
    let _ = skyward_sys::kmsg(&format!("lkm: {} put back into {}", newest.display(), partition.display()));
    Ok(newest)
}




/// The image a partition holds without the AVB footer avbtool laid over it:
/// the footer is the partition's last 64 bytes, and its `original_image_size`
/// is how much of the partition the image itself takes.
fn strip_footer(partition: &[u8]) -> Result<Vec<u8>> {
    if partition.len() < 64 || &partition[partition.len() - 64..partition.len() - 60] != b"AVBf" {
        return Ok(partition.to_vec());
    }
    let at = partition.len() - 52;
    let size = u64::from_be_bytes(partition[at..at + 8].try_into().expect("eight bytes"));
    let size = usize::try_from(size).context("the footer names an image larger than memory")?;
    anyhow::ensure!(size > 0 && size <= partition.len(), "the footer names {size} bytes of {}", partition.len());
    Ok(partition[..size].to_vec())
}

/// A vbmeta holding no descriptors with verification disabled: the header
/// the bootloader reads for `FLAVOR_VERIFICATION_DISABLED`, keeping the
/// rollback index and location the stock one names, so that a patched image
/// whose digest the stock vbmeta no longer names still starts.
pub fn vbmeta_disabled(stock: &[u8]) -> Result<Vec<u8>> {
    anyhow::ensure!(stock.len() >= 256 && &stock[..4] == b"AVB0", "the stock vbmeta is not one");
    let be32 = |at: usize| u32::from_be_bytes(stock[at..at + 4].try_into().expect("four bytes"));
    let be64 = |at: usize| u64::from_be_bytes(stock[at..at + 8].try_into().expect("eight bytes"));
    let release = &stock[128..176];
    let mut out = vec![0u8; 256];
    out[..4].copy_from_slice(b"AVB0");
    out[4..8].copy_from_slice(&be32(4).to_be_bytes()); // required major version
    out[8..12].copy_from_slice(&be32(8).to_be_bytes()); // required minor version
    // No authentication block: the algorithm says nothing signs this.
    out[12..20].copy_from_slice(&0u64.to_be_bytes());
    out[20..28].copy_from_slice(&0u64.to_be_bytes());
    out[28..32].copy_from_slice(&0u32.to_be_bytes()); // AVB_ALGORITHM_TYPE_NONE
    out[112..120].copy_from_slice(&be64(112).to_be_bytes()); // rollback index
    out[120..124].copy_from_slice(&2u32.to_be_bytes()); // verification disabled
    out[124..128].copy_from_slice(&be32(124).to_be_bytes()); // rollback index location
    out[128..176].copy_from_slice(release);
    Ok(out)
}

/// A file's digest in hex, for the log.
fn sha256_hex(data: &[u8]) -> Result<String> {
    use sha2::{Digest, Sha256};
    Ok(Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kmi_comes_from_the_kernel_version() {
        // This tablet's own, as `/proc/version` gives it.
        assert_eq!(
            parse_kmi("Linux version 6.12.69-android16-6-gb1d12d482d76-ab16966461-4k (build-user@build-host)").unwrap(),
            "android16-6.12"
        );
        assert_eq!(parse_kmi("Linux version 5.10.198-android12-9-00001-g1234abcd").unwrap(), "android12-5.10");
    }

    #[test]
    fn the_disabled_vbmeta_keeps_the_rollback_the_stock_one_names() {
        let mut stock = vec![0u8; 512];
        stock[..4].copy_from_slice(b"AVB0");
        stock[4..8].copy_from_slice(&1u32.to_be_bytes());
        stock[8..12].copy_from_slice(&0u32.to_be_bytes());
        stock[112..120].copy_from_slice(&7u64.to_be_bytes());
        stock[124..128].copy_from_slice(&3u32.to_be_bytes());
        stock[128..133].copy_from_slice(b"stock");
        let out = vbmeta_disabled(&stock).unwrap();
        assert_eq!(out.len(), 256);
        assert_eq!(&out[..4], b"AVB0");
        assert_eq!(u32::from_be_bytes(out[28..32].try_into().unwrap()), 0, "no algorithm signs it");
        assert_eq!(u32::from_be_bytes(out[120..124].try_into().unwrap()), 2, "verification disabled");
        assert_eq!(u64::from_be_bytes(out[112..120].try_into().unwrap()), 7, "the rollback index stays");
        assert_eq!(u32::from_be_bytes(out[124..128].try_into().unwrap()), 3, "and its location");
        assert_eq!(&out[128..133], b"stock");
    }

    #[test]
    fn a_version_without_a_kmi_is_refused() {
        assert!(parse_kmi("Linux version 6.1.0 (nothing here)").is_err());
    }
}
