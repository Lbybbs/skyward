//! The phone's own watchdog of its boot. OPPO's and OnePlus' builds arm one
//! that resets the phone into the recovery when the boot has not told it that
//! it finished in the time the kernel command line gives — 240 seconds on the
//! OnePlus Pad 3 Pro, whose line reads `phx_hlos_wd_pet_time 240`. Their own
//! system and their own recovery both say so as they come up, by writing the
//! stage they have reached to /proc/phoenix; a recovery that says nothing, as
//! this one did, is reset every five minutes, and comes back only to be reset
//! again.
//!
//! The reset is the phone's, not the kernel's: it leaves no message in the
//! kernel log, and the bootloader records it as `PonReason=0x1`, a hard
//! reset. What the phone does on being told is in its log: `phx_recovery:
//! clear cnt`, the count of starts that got nowhere.

use anyhow::{Context, Result};
use std::fs;
use std::path::Path;

/// Where the phone takes what userspace says of the boot.
const NODE: &str = "/proc/phoenix";

/// The stage the phone's own system reports once it has finished starting,
/// which is the one that clears the phone's count of starts that got nowhere.
const STAGE: &str = "SET_BOOTSTAGE@ANDROID_BOOT_COMPLETED";

/// Tell the phone's own watchdog that the boot is done, on a phone that has
/// one; a phone without the node, as Xiaomi's are, is left as it is. The
/// write is refused on a recovery whose policy is not told to allow it, in
/// which case the phone restarts as it would have without this.
pub fn report_boot_completed() -> Result<()> {
    if !Path::new(NODE).exists() {
        return Ok(());
    }
    fs::write(NODE, STAGE).with_context(|| format!("write {STAGE} to {NODE}"))
}
