//! Kernel module (LKM) providers: the KernelSU forks' newest releases, the
//! module they build for a KMI, and the patcher each of them ships.
//!
//! Every fork builds one `.ko` per KMI from the GKI tree, so the module a
//! phone takes is chosen by its kernel's KMI alone. The forks do not name
//! their assets alike, which is the only thing the table holds besides the
//! repository.

use anyhow::{Context, Result, ensure};
use serde::Deserialize;

/// The version of GitHub's API the answers are read as.
const API_VERSION: &str = "2022-11-28";

/// How a fork names the module it builds for a KMI, and the patcher it
/// ships beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Naming {
    /// `lkm-aarch64-<kmi>_kernelsu.ko` with `ksud-aarch64-linux-android`:
    /// KernelSU and SukiSU name theirs this way.
    LkmPrefixed,
    /// `aarch64_<kmi>_kernelsu.ko`: KernelSU-Next and FinaSU.
    Plain,
}

/// Which of a fork's releases a build is taken from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    /// The newest release GitHub marks as a release, not a pre-release.
    Stable,
    /// The newest release of any kind, pre-releases included: what the
    /// fork's own CI publishes before a release is cut.
    Preview,
}

/// The channels the page offers, in the order it lists them.
pub const CHANNELS: [(&str, Channel); 2] = [("正式版", Channel::Stable), ("预览 / CI", Channel::Preview)];

/// One fork's releases.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Provider {
    /// The name the page shows.
    pub name: &'static str,
    /// The repository, as `owner/name` on GitHub.
    pub repo: &'static str,
    pub naming: Naming,
    /// Whether the release carries the patcher: where it does not, the page
    /// only downloads the module.
    pub patcher: bool,
}

/// The forks the page offers, in the order it lists them.
pub const PROVIDERS: [Provider; 4] = [
    Provider { name: "KernelSU", repo: "tiann/KernelSU", naming: Naming::LkmPrefixed, patcher: true },
    Provider { name: "SukiSU", repo: "SukiSU-Nova/SukiSU-Nova", naming: Naming::LkmPrefixed, patcher: true },
    Provider { name: "KernelSU-Next", repo: "KernelSU-Next/KernelSU-Next", naming: Naming::Plain, patcher: true },
    Provider { name: "FinaSU", repo: "LyraVoid/FinaSU", naming: Naming::Plain, patcher: false },
];

impl Provider {
    /// The module's asset name for `kmi`, such as `android16-6.12`.
    pub fn module_asset(&self, kmi: &str) -> String {
        match self.naming {
            Naming::LkmPrefixed => format!("lkm-aarch64-{kmi}_kernelsu.ko"),
            Naming::Plain => format!("aarch64_{kmi}_kernelsu.ko"),
        }
    }

    /// The patcher's asset name, where the release carries one.
    pub fn patcher_asset(&self) -> Option<&'static str> {
        self.patcher.then_some("ksud-aarch64-linux-android")
    }

    /// The repository's newest release, for the page to name before it
    /// downloads anything.
    pub fn latest_url(&self) -> String {
        format!("https://api.github.com/repos/{}/releases/latest", self.repo)
    }

    /// Where GitHub lists the fork's releases, newest first.
    pub fn releases_url(&self) -> String {
        format!("https://api.github.com/repos/{}/releases?per_page=10", self.repo)
    }

    pub fn find(name: &str) -> Option<Provider> {
        PROVIDERS.iter().copied().find(|p| p.name.eq_ignore_ascii_case(name))
    }
}

/// One asset of a release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    /// Its SHA-256 in hex, as GitHub gives it; none where GitHub gives none.
    pub sha256: Option<String>,
    pub size: u64,
}

/// What a release holds for one KMI: the module, and the patcher where the
/// release ships one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// The release's tag, such as `v3.3.2`.
    pub tag: String,
    pub module: Asset,
    pub patcher: Option<Asset>,
}

impl Release {
    /// The release's version as its tag names it, without the `v`.
    pub fn version(&self) -> &str {
        self.tag.strip_prefix('v').unwrap_or(&self.tag)
    }
}

#[derive(Deserialize)]
struct Answer {
    tag_name: String,
    assets: Vec<RawAsset>,
}

#[derive(Deserialize)]
struct RawAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    digest: Option<String>,
    size: u64,
}

impl RawAsset {
    /// GitHub gives the digest as `sha256:<hex>`; older releases give none.
    fn sha256(&self) -> Option<String> {
        let digest = self.digest.as_deref()?;
        let hex = digest.strip_prefix("sha256:")?;
        (hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit())).then(|| hex.to_ascii_lowercase())
    }
}

/// Read GitHub's answer for one fork's newest release, choosing what a
/// phone running `kmi` and `abi` takes from it.
pub fn parse(provider: Provider, answer: &str, kmi: &str, abi: &str) -> Result<Release> {
    let answer: Answer = serde_json::from_str(answer).context("read the release")?;
    let wanted = match abi {
        "aarch64" => provider.module_asset(kmi),
        other => anyhow::bail!("{other} is not a CPU the modules are built for"),
    };
    let wanted_patcher = provider.patcher_asset();
    let mut module = None;
    let mut patcher = None;
    for asset in answer.assets {
        if asset.name == wanted {
            module = Some(Asset {
                sha256: asset.sha256(),
                name: asset.name,
                url: asset.browser_download_url,
                size: asset.size,
            });
        } else if Some(asset.name.as_str()) == wanted_patcher {
            patcher = Some(Asset {
                sha256: asset.sha256(),
                name: asset.name,
                url: asset.browser_download_url,
                size: asset.size,
            });
        }
    }
    let module = module.with_context(|| {
        format!("{} {} has no {wanted}; the release builds other kernels only", provider.name, answer.tag_name)
    })?;
    ensure!(module.size > 0, "{}: {wanted} is empty", provider.name);
    Ok(Release { tag: answer.tag_name, module, patcher })
}

/// Ask GitHub for the release `channel` takes from `provider`, and what it
/// holds for `kmi`.
pub fn latest(agent: &ureq::Agent, provider: Provider, kmi: &str, abi: &str, channel: Channel) -> Result<Release> {
    let url = match channel {
        Channel::Stable => provider.latest_url(),
        Channel::Preview => provider.releases_url(),
    };
    let asked = agent
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", API_VERSION)
        .header("User-Agent", "skyward")
        .call()
        .with_context(|| format!("ask GitHub for {}'s releases", provider.name))?;
    let answer = asked.into_body().read_to_string().context("read GitHub's answer")?;
    match channel {
        Channel::Stable => parse(provider, &answer, kmi, abi),
        // The list holds every release, newest first; the first that carries
        // this kernel's module is the newest one the page can offer.
        Channel::Preview => {
            let list: Vec<serde_json::Value> = serde_json::from_str(&answer).context("read the releases")?;
            let mut last = None;
            for entry in list {
                match parse(provider, &entry.to_string(), kmi, abi) {
                    Ok(release) => return Ok(release),
                    Err(e) => last = Some(e),
                }
            }
            Err(last.unwrap_or_else(|| anyhow::anyhow!("{} published no release", provider.name)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KSU: &str = r#"{
        "tag_name": "v3.3.2",
        "assets": [
            {"name": "lkm-aarch64-android16-6.12_kernelsu.ko",
             "browser_download_url": "https://example.invalid/ksud.ko",
             "digest": "sha256:00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff",
             "size": 472256},
            {"name": "ksud-aarch64-linux-android",
             "browser_download_url": "https://example.invalid/ksud",
             "digest": "sha256:ffeeddccbbaa99887766554433221100ffeeddccbbaa99887766554433221100",
             "size": 8704240}
        ]
    }"#;

    #[test]
    fn the_module_and_the_patcher_are_the_ones_the_kmi_names() {
        let release = parse(PROVIDERS[0], KSU, "android16-6.12", "aarch64").unwrap();
        assert_eq!(release.version(), "3.3.2");
        assert_eq!(release.module.name, "lkm-aarch64-android16-6.12_kernelsu.ko");
        assert_eq!(release.module.sha256.as_deref(), Some("00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff"));
        assert_eq!(release.patcher.as_ref().map(|p| p.name.as_str()), Some("ksud-aarch64-linux-android"));
    }

    #[test]
    fn a_release_without_the_module_is_refused() {
        let e = parse(PROVIDERS[1], KSU, "android14-6.1", "aarch64").unwrap_err();
        assert!(format!("{e:#}").contains("no lkm-aarch64-android14-6.1_kernelsu.ko"), "{e:#}");
    }

    #[test]
    fn each_fork_names_its_module_the_way_it_does() {
        assert_eq!(PROVIDERS[0].module_asset("android16-6.12"), "lkm-aarch64-android16-6.12_kernelsu.ko");
        assert_eq!(PROVIDERS[2].module_asset("android16-6.12"), "aarch64_android16-6.12_kernelsu.ko");
        assert!(PROVIDERS[3].patcher_asset().is_none(), "FinaSU ships no patcher");
    }

    #[test]
    fn an_unknown_cpu_is_refused() {
        let e = parse(PROVIDERS[0], KSU, "android16-6.12", "x86").unwrap_err();
        assert!(format!("{e:#}").contains("x86"), "{e:#}");
    }
}
