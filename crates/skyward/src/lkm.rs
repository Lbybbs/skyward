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

/// Where the images the work keeps go, under the place the user chose.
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
    /// It did not, and why.
    Failed(String),
}

/// One patch to make: a provider's module, into the slot the phone runs
/// from, with what it needs kept under `into`.
#[derive(Clone)]
pub struct Task {
    pub provider: Provider,
    pub kmi: String,
    pub slot: String,
    pub into: PathBuf,
}

pub struct Worker {
    stop: Arc<AtomicBool>,
    worker: skyward_sys::worker::Worker<Event>,
}

impl Worker {
    pub fn start(task: Task, servers: skyward_net::http::Servers) -> Result<Worker> {
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let worker = skyward_sys::worker::Worker::start("lkm", move |teller| {
            let tell = |event: Event| teller.tell(event);
            if let Err(e) = patch(&task, servers, &stopping, &tell) {
                let why = format!("{e:#}");
                let _ = skyward_sys::kmsg(&format!("lkm: {why}"));
                tell(Event::Failed(why));
            }
        })?;
        Ok(Worker { stop, worker })
    }

    pub fn fd(&self) -> std::os::fd::RawFd {
        self.worker.fd()
    }

    pub fn events(&self) -> Vec<Event> {
        self.worker.events()
    }

    pub fn ended(&self) -> bool {
        self.worker.ended()
    }

    pub fn stop(&self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

fn patch(task: &Task, servers: skyward_net::http::Servers, stop: &AtomicBool, tell: &dyn Fn(Event)) -> Result<()> {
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
    let partition = partition(&task.slot);
    let stock = read_image(&partition)?;
    let kept = folder.join(BACKUP).join(format!("{PARTITION}{}-{}.img", task.slot, release.version()));
    if !kept.exists() {
        fs::create_dir_all(kept.parent().expect("the backup has a folder"))
            .with_context(|| format!("make {}", kept.parent().expect("a folder").display()))?;
        fs::write(&kept, &stock).with_context(|| format!("keep the image in {}", kept.display()))?;
    }

    tell(Event::Patching);
    let stock_path = folder.join("stock.img");
    fs::write(&stock_path, &stock).with_context(|| format!("write {}", stock_path.display()))?;
    let out = folder.join("patched");
    let _ = fs::remove_dir_all(&out);
    fs::create_dir_all(&out).with_context(|| format!("make {}", out.display()))?;
    let run = std::process::Command::new(&patcher)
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
        .output()
        .with_context(|| format!("run {}", patcher.display()))?;
    ensure!(
        run.status.success(),
        "{} ended with {}: {}",
        patcher.display(),
        run.status,
        String::from_utf8_lossy(&run.stderr).lines().last().unwrap_or("no reason given")
    );
    let patched = out.join("init_boot.img");
    let image = read_image(&patched).with_context(|| format!("read {}", patched.display()))?;
    ensure!(
        image.len() <= stock.len(),
        "the patched image is {} bytes, larger than the {} the partition holds",
        image.len(),
        stock.len()
    );

    tell(Event::Writing { done: 0, total: image.len() as u64 });
    let mut whole = stock.clone();
    whole[..image.len()].copy_from_slice(&image);
    write_image(&partition, &whole)?;
    tell(Event::Writing { done: image.len() as u64, total: image.len() as u64 });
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
    fn a_version_without_a_kmi_is_refused() {
        assert!(parse_kmi("Linux version 6.1.0 (nothing here)").is_err());
    }
}
