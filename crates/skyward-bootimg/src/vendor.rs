//! Vendor boot images, header version 4: the vendor ramdisk, the device tree
//! and the table that says what each run of bytes inside the vendor ramdisk
//! is for. A phone without a recovery partition keeps the recovery's own
//! ramdisk in one of those runs, of the kind the bootloader takes for the
//! recovery, which is the run this builds Skyward's ramdisk into.
//!
//! The header is read from the length it gives itself rather than from a
//! fixed layout: the command line it carries sits in a field as long as the
//! build that wrote it made it, and everything after the command line moves
//! with that length. The OnePlus Pad 3 Pro's recovery and the images of
//! Xiaomi's phones both carry a field of 2048 bytes, and the MediaTek phones
//! of OnePlus' own, such as the Ace 6 Ultra's, one of 2000.

use anyhow::{anyhow, ensure, Context, Result};
use std::fs;
use std::path::Path;

/// What a vendor boot image begins with.
const MAGIC: &[u8; 8] = b"VNDRBOOT";

/// The version this reads and writes: the one with the table of ramdisks.
const VERSION: u32 = 4;

/// The bytes the header takes before the command line: the magic, the
/// version, the page size and the three addresses and sizes.
const BEFORE_CMDLINE: usize = 28;

/// The bytes the header takes after the command line: the tags address, the
/// name, the header size, the device tree's size and address, and the
/// sizes of the table of ramdisks and of the boot configuration.
const AFTER_CMDLINE: usize = 4 + 64 + 4 + 4 + 8 + 4 + 4 + 4 + 4;

/// The length of one entry of the table of ramdisks: its size, where it
/// starts, what it is for, its name and the boards it is for.
const ENTRY: usize = 108;

/// What a run of the vendor ramdisk is for, as the table says.
pub const KIND_PLATFORM: u32 = 1;
/// The ramdisk the bootloader takes for the recovery.
pub const KIND_RECOVERY: u32 = 2;

/// One run of the vendor ramdisk, as the table describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RamdiskEntry {
    pub kind: u32,
    pub name: String,
    /// The boards this run is for, as the image's own numbers; a run for
    /// every board names none.
    pub board_id: [u32; 16],
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct VendorBoot {
    pub page_size: u32,
    pub kernel_addr: u32,
    pub ramdisk_addr: u32,
    /// The command line, padded to the length of the field it sits in.
    pub cmdline: Vec<u8>,
    pub tags_addr: u32,
    pub name: [u8; 64],
    pub dtb_addr: u64,
    /// The runs of the vendor ramdisk, in the order the image holds them.
    pub ramdisks: Vec<RamdiskEntry>,
    pub dtb: Vec<u8>,
    /// The boot configuration the first stage of init reads, if the image
    /// carries one.
    pub bootconfig: Vec<u8>,
}

impl VendorBoot {
    pub fn read(path: &Path) -> Result<Self> {
        let bytes = fs::read(path).with_context(|| format!("read {}", path.display()))?;
        VendorBoot::parse(&bytes).with_context(|| format!("read {}", path.display()))
    }

    /// The image `bytes` hold, as a partition holds it: the image, then
    /// whatever fills the partition after it, ending in its AVB footer.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() > BEFORE_CMDLINE + AFTER_CMDLINE, "the image is too short to hold a header");
        ensure!(&bytes[..8] == MAGIC, "the image does not begin with {:?}", String::from_utf8_lossy(MAGIC));
        let word = |at: usize| -> Result<u32> {
            let bytes = bytes.get(at..at + 4).ok_or_else(|| anyhow!("the header ends before its word at {at}"))?;
            Ok(u32::from_le_bytes(bytes.try_into().expect("four bytes")))
        };
        let version = word(8)?;
        ensure!(version == VERSION, "header version {version} is not the one with a table of ramdisks ({VERSION})");
        let page_size = word(12)?;
        ensure!(page_size.is_power_of_two(), "page size {page_size} is not a power of two");

        // The command line's field is as long as the build that wrote the
        // image made it; the length is found by the header size it leads to,
        // which has to say the same.
        let cmdline_len = (0..=2048)
            .step_by(8)
            .find(|len| {
                let after = BEFORE_CMDLINE + len + 4 + 64;
                let table = after + 16;
                let (Ok(header_size), Ok(table_size), Ok(entries), Ok(entry_size)) =
                    (word(after), word(table), word(table + 4), word(table + 8))
                else {
                    return false;
                };
                header_size as usize == BEFORE_CMDLINE + len + AFTER_CMDLINE
                    && header_size as usize <= page_size as usize
                    && table_size == entries * entry_size
            })
            .ok_or_else(|| anyhow!("no length of command line field makes the header's own size and its table agree"))?;

        let at = |len: usize| BEFORE_CMDLINE + cmdline_len + len;
        let cmdline = bytes[BEFORE_CMDLINE..BEFORE_CMDLINE + cmdline_len].to_vec();
        let tags_addr = word(at(0))?;
        let mut name = [0u8; 64];
        name.copy_from_slice(&bytes[at(4)..at(4) + 64]);
        let header_size = word(at(68))? as usize;
        let dtb_size = word(at(72))?;
        let dtb_addr = {
            let bytes = &bytes[at(76)..at(84)];
            u64::from_le_bytes(bytes.try_into().expect("eight bytes"))
        };
        let table_size = word(at(84))? as usize;
        let entries = word(at(88))? as usize;
        let entry_size = word(at(92))? as usize;
        let bootconfig_size = word(at(96))? as usize;
        ensure!(entry_size == ENTRY, "an entry of the table takes {entry_size} bytes, not {ENTRY}");
        ensure!(header_size <= at(96) + 4, "the header says it takes {header_size} bytes, more than it holds");

        let page = page_size as usize;
        let align = |n: usize| n.div_ceil(page) * page;
        let vendor_ramdisk_size = word(24)? as usize;
        let ramdisk_at = align(header_size);
        let dtb_at = align(ramdisk_at + vendor_ramdisk_size);
        let table_at = align(dtb_at + dtb_size as usize);
        let bootconfig_at = align(table_at + table_size);
        let end = bootconfig_at + bootconfig_size;
        ensure!(end <= bytes.len(), "the image says it takes {end} bytes, more than its {}", bytes.len());

        let ramdisk = &bytes[ramdisk_at..ramdisk_at + vendor_ramdisk_size];
        let mut ramdisks = Vec::with_capacity(entries);
        for i in 0..entries {
            let entry = &bytes[table_at + i * ENTRY..table_at + (i + 1) * ENTRY];
            let size = u32::from_le_bytes(entry[0..4].try_into().expect("four bytes")) as usize;
            let offset = u32::from_le_bytes(entry[4..8].try_into().expect("four bytes")) as usize;
            let kind = u32::from_le_bytes(entry[8..12].try_into().expect("four bytes"));
            let name = entry[12..44].split(|b| *b == 0).next().unwrap_or_default();
            let name = String::from_utf8(name.to_vec()).context("a ramdisk's name is not UTF-8")?;
            let mut board_id = [0u32; 16];
            for (j, board) in board_id.iter_mut().enumerate() {
                *board = u32::from_le_bytes(entry[44 + j * 4..48 + j * 4].try_into().expect("four bytes"));
            }
            let bytes = ramdisk
                .get(offset..offset + size)
                .ok_or_else(|| anyhow!("the ramdisk {name:?} runs past the vendor ramdisk"))?
                .to_vec();
            ramdisks.push(RamdiskEntry { kind, name, board_id, bytes });
        }

        Ok(VendorBoot {
            page_size,
            kernel_addr: word(16)?,
            ramdisk_addr: word(20)?,
            cmdline,
            tags_addr,
            name,
            dtb_addr,
            ramdisks,
            dtb: bytes[dtb_at..dtb_at + dtb_size as usize].to_vec(),
            bootconfig: bytes[bootconfig_at..end].to_vec(),
        })
    }

    /// The image as a partition holds it, up to the boot configuration: the
    /// header, the runs of the vendor ramdisk one after another, the device
    /// tree, the table that says where each run is and the boot
    /// configuration, each on a page of its own.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        let cmdline_len = self.cmdline.len();
        ensure!(cmdline_len <= 2048 && cmdline_len.is_multiple_of(8), "a command line field of {cmdline_len} bytes is not one an image holds");
        let header_size = BEFORE_CMDLINE + cmdline_len + AFTER_CMDLINE;
        let page = self.page_size as usize;
        let mut out = Vec::new();
        let push = |out: &mut Vec<u8>, bytes: &[u8]| {
            out.extend_from_slice(bytes);
            out.resize(out.len().div_ceil(page) * page, 0);
        };

        let vendor_ramdisk_size: usize = self.ramdisks.iter().map(|r| r.bytes.len()).sum();
        let table_size = self.ramdisks.len() * ENTRY;

        let mut head = Vec::with_capacity(header_size);
        head.extend_from_slice(MAGIC);
        head.extend_from_slice(&VERSION.to_le_bytes());
        head.extend_from_slice(&self.page_size.to_le_bytes());
        head.extend_from_slice(&self.kernel_addr.to_le_bytes());
        head.extend_from_slice(&self.ramdisk_addr.to_le_bytes());
        head.extend_from_slice(&(vendor_ramdisk_size as u32).to_le_bytes());
        head.extend_from_slice(&self.cmdline);
        head.extend_from_slice(&self.tags_addr.to_le_bytes());
        head.extend_from_slice(&self.name);
        head.extend_from_slice(&(header_size as u32).to_le_bytes());
        head.extend_from_slice(&(self.dtb.len() as u32).to_le_bytes());
        head.extend_from_slice(&self.dtb_addr.to_le_bytes());
        head.extend_from_slice(&(table_size as u32).to_le_bytes());
        head.extend_from_slice(&(self.ramdisks.len() as u32).to_le_bytes());
        head.extend_from_slice(&(ENTRY as u32).to_le_bytes());
        head.extend_from_slice(&(self.bootconfig.len() as u32).to_le_bytes());
        ensure!(head.len() == header_size, "the header is {} bytes, not {header_size}", head.len());
        push(&mut out, &head);

        // The runs lie one after another inside the vendor ramdisk, each
        // where the table says it starts; the ramdisk itself is what the
        // page is left for.
        let mut vendor_ramdisk = Vec::with_capacity(vendor_ramdisk_size);
        for ramdisk in &self.ramdisks {
            vendor_ramdisk.extend_from_slice(&ramdisk.bytes);
        }
        ensure!(vendor_ramdisk.len() == vendor_ramdisk_size, "the vendor ramdisk is {} bytes, not {vendor_ramdisk_size}", vendor_ramdisk.len());
        push(&mut out, &vendor_ramdisk);
        push(&mut out, &self.dtb);

        let mut table = Vec::with_capacity(table_size);
        let mut at = 0u32;
        for ramdisk in &self.ramdisks {
            table.extend_from_slice(&(ramdisk.bytes.len() as u32).to_le_bytes());
            table.extend_from_slice(&at.to_le_bytes());
            table.extend_from_slice(&ramdisk.kind.to_le_bytes());
            let mut name = [0u8; 32];
            let bytes = ramdisk.name.as_bytes();
            ensure!(bytes.len() < name.len(), "a ramdisk's name is longer than the table holds");
            name[..bytes.len()].copy_from_slice(bytes);
            table.extend_from_slice(&name);
            for board in ramdisk.board_id {
                table.extend_from_slice(&board.to_le_bytes());
            }
            at += ramdisk.bytes.len() as u32;
        }
        ensure!(table.len() == table_size, "the table is {} bytes, not {table_size}", table.len());
        push(&mut out, &table);
        push(&mut out, &self.bootconfig);
        Ok(out)
    }

    /// The run the bootloader takes for the recovery.
    pub fn recovery(&self) -> Option<&RamdiskEntry> {
        self.ramdisks.iter().find(|r| r.kind == KIND_RECOVERY)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An image with the parts given, as a build writes one: a command line
    /// field of `cmdline` bytes, and the runs named by `runs`.
    fn image(cmdline: usize, runs: &[(&str, u32, &[u8])]) -> Vec<u8> {
        let boot = VendorBoot {
            page_size: 4096,
            kernel_addr: 0x8000,
            ramdisk_addr: 0x100_0000,
            cmdline: vec![b'x'; cmdline],
            tags_addr: 0x100,
            name: [0u8; 64],
            dtb_addr: 0x1f000000,
            ramdisks: runs
                .iter()
                .map(|(name, kind, bytes)| RamdiskEntry { kind: *kind, name: name.to_string(), board_id: [0; 16], bytes: bytes.to_vec() })
                .collect(),
            dtb: vec![0xaa; 100],
            bootconfig: vec![b'b'; 30],
        };
        boot.to_bytes().unwrap()
    }

    #[test]
    fn an_image_read_back_is_the_image_written() {
        for cmdline in [2048, 2000] {
            let bytes = image(cmdline, &[("platform", KIND_PLATFORM, &[1u8; 5000]), ("recovery", KIND_RECOVERY, &[2u8; 7000])]);
            let read = VendorBoot::parse(&bytes).unwrap();
            assert_eq!(read.cmdline.len(), cmdline, "the command line field is as long as it was written");
            assert_eq!(read.to_bytes().unwrap(), bytes, "a command line field of {cmdline} bytes");
        }
    }

    #[test]
    fn the_runs_of_the_vendor_ramdisk_are_read_with_what_the_table_says_of_them() {
        let bytes = image(2000, &[("platform", KIND_PLATFORM, &[1u8; 300]), ("recovery", KIND_RECOVERY, &[2u8; 400])]);
        let read = VendorBoot::parse(&bytes).unwrap();
        assert_eq!(read.ramdisks.len(), 2);
        assert_eq!(read.ramdisks[0].name, "platform");
        assert_eq!(read.ramdisks[0].kind, KIND_PLATFORM);
        assert_eq!(read.ramdisks[0].bytes, vec![1u8; 300]);
        assert_eq!(read.recovery().unwrap().bytes, vec![2u8; 400]);
    }

    #[test]
    fn a_run_that_grows_moves_the_ones_after_it() {
        let mut read = VendorBoot::parse(&image(2000, &[("a", KIND_PLATFORM, &[1u8; 100]), ("b", KIND_RECOVERY, &[2u8; 200])])).unwrap();
        read.ramdisks[0].bytes = vec![1u8; 4600];
        let again = VendorBoot::parse(&read.to_bytes().unwrap()).unwrap();
        assert_eq!(again.ramdisks[1].bytes, vec![2u8; 200], "the run after a longer one is found where the table now says");
    }

    #[test]
    fn an_image_that_is_not_a_vendor_boot_one_is_refused() {
        let mut bytes = image(2000, &[("platform", KIND_PLATFORM, &[1u8; 10])]);
        bytes[..8].copy_from_slice(b"ANDROID!");
        assert!(VendorBoot::parse(&bytes).is_err());
    }
}
