//! The functions the USB port offers, which init sets up as
//! `sys.usb.config` asks: adb while the recovery waits, with files over MTP
//! beside it while file transfer is on.

use crate::{prop, set_prop, wait_prop};
use anyhow::{ensure, Result};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

static MTP: AtomicBool = AtomicBool::new(false);

/// The property file transfer's function sets once it has written its
/// descriptors, which init waits for before it binds the port.
const MTP_READY: &str = "sys.usb.ffs.mtp.ready";

/// What the port offers while nothing else has it. File transfer goes beside
/// adb only once its function has its descriptors: a port asked for a
/// configuration init never binds serves nothing at all, and adb, which is
/// how a computer reaches a recovery, would go with it.
pub fn resting() -> &'static str {
    match MTP.load(Ordering::Relaxed) && prop(MTP_READY).as_deref() == Some("1") {
        true => "mtp,adb",
        false => "adb",
    }
}

/// Whether MTP goes beside adb while the port rests: from when its function
/// has its descriptors until it goes.
pub fn set_mtp(on: bool) {
    MTP.store(on, Ordering::Relaxed);
}

/// Ask init for `config` and wait until it is in place. Going to "none"
/// also waits for adbd to be gone, so its function is free.
pub fn set(config: &str, timeout: Duration) -> Result<()> {
    // A port serving the configuration already needs nothing done to it, and
    // reaching it through "none" would take adb down and up again for it.
    if prop("sys.usb.state").as_deref() == Some(config) {
        return Ok(());
    }
    set_prop("sys.usb.config", config)?;
    if let Err(e) = wait_prop("sys.usb.state", config, timeout) {
        // A configuration init never binds leaves the port off, and adb with
        // it, which is how a computer reaches the recovery: adb alone is asked
        // for, and the configuration that failed is said to have failed.
        if config != "none" && config != "adb" && config.contains("adb") {
            let _ = set_prop("sys.usb.config", "adb");
            let _ = wait_prop("sys.usb.state", "adb", timeout);
            return Err(e.context(format!("the port did not take {config}, so it offers adb alone")));
        }
        return Err(e);
    }
    if config == "none" {
        let start = Instant::now();
        while !matches!(prop("init.svc.adbd").as_deref(), None | Some("stopped")) {
            ensure!(start.elapsed() < timeout, "adbd still runs {} ms after the port went to none", timeout.as_millis());
            thread::sleep(Duration::from_millis(10));
        }
    }
    Ok(())
}

/// Hand the port to `config` through "none", which stops the programs
/// serving it and takes every function off; init then sets the port up
/// once the programs behind the new configuration are ready.
pub fn switch(config: &str, timeout: Duration) -> Result<()> {
    set("none", timeout)?;
    set(config, timeout)
}
