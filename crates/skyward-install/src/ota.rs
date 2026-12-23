//! update_engine_sideload, the phone's own program that applies an A/B
//! update package: how it is started, and what it reports while it works.

use crate::package::Update;
use crate::signature::{self, Key};
use crate::Refusal;
use anyhow::{ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::io::{Read, Seek, SeekFrom};

/// Where the recovery ramdisk keeps it.
pub const PROGRAM: &str = "/system/bin/update_engine_sideload";

/// What a payload starts with, and from which version its header names the
/// signature that follows the manifest.
const MAGIC: &[u8; 4] = b"CrAU";
const SIGNED_FROM: u64 = 2;
/// A manifest larger than this is no manifest.
const MANIFEST_MOST: u64 = 1 << 26;
/// A signature larger than this is no signature.
const SIGNATURE_MOST: u64 = 1 << 16;

/// Its arguments for `update`, read from the file `package`; it writes
/// its status lines to `status_fd`.
pub fn arguments(package: &str, update: &Update, status_fd: i32) -> Vec<String> {
    vec![
        format!("--payload=file://{package}"),
        format!("--offset={}", update.payload_offset),
        format!("--headers={}", update.properties),
        format!("--status_fd={status_fd}"),
    ]
}

/// A payload's signature: the digest it is made over, its manifest's, and
/// the blob that follows the manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signature {
    pub hash: [u8; 32],
    pub blob: Vec<u8>,
}

/// The signature the payload of `update` carries, read from `file`; none
/// where it carries none. It is made over the payload's metadata, the
/// header and the manifest together, as update_engine hashes it.
pub fn signature<R: Read + Seek>(file: &mut R, update: &Update) -> Result<Option<Signature>> {
    file.seek(SeekFrom::Start(update.payload_offset)).context("seek to the payload")?;
    let mut magic = [0u8; 4];
    let mut sizes = [0u8; 8 + 8];
    file.read_exact(&mut magic).context("read the payload's first bytes")?;
    ensure!(magic == *MAGIC, "the payload does not start with {}", String::from_utf8_lossy(MAGIC));
    file.read_exact(&mut sizes).context("read the payload's header")?;
    let version = be(&sizes[..8]);
    let manifest_size = be(&sizes[8..]);
    ensure!(manifest_size <= MANIFEST_MOST, "the payload's manifest is {manifest_size} bytes");
    // The signature the header names is the metadata's, which is what the
    // package's key leaves this recovery to tell.
    let mut header = magic.to_vec();
    header.extend_from_slice(&sizes);
    let signature_size = if version >= SIGNED_FROM {
        let mut size = [0u8; 4];
        file.read_exact(&mut size).context("read the payload's header")?;
        header.extend_from_slice(&size);
        let size = be(&size);
        ensure!(size <= SIGNATURE_MOST, "the payload's signature is {size} bytes");
        size
    } else {
        0
    };
    ensure!(
        manifest_size + signature_size <= update.payload_size,
        "the payload's manifest and signature come to more than the payload"
    );
    let mut manifest = vec![0u8; manifest_size as usize];
    file.read_exact(&mut manifest).context("read the payload's manifest")?;
    if signature_size == 0 {
        return Ok(None);
    }
    let mut blob = vec![0u8; signature_size as usize];
    file.read_exact(&mut blob).context("read the payload's signature")?;
    header.extend_from_slice(&manifest);
    Ok(Some(Signature { hash: Sha256::digest(&header).into(), blob }))
}

/// What a payload's signature leaves this recovery to trust while the
/// payload is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trust {
    /// The phone's own keys made it: update_engine checks it as it always
    /// does.
    Phone,
    /// The package's own key did: update_engine is handed that key to check
    /// it against, as the screen asked for a package signed elsewhere.
    Package,
}

/// Whether the payload may be written, and what its signature leaves this
/// recovery to trust. `signature` is what the payload carries, none where
/// it carries none; `phone` the keys the phone's updates are signed with;
/// `certificate` the key the package carries, in PEM; `official` whether
/// the screen asked for one signed with the phone's keys only.
pub fn trust(signature: Option<&Signature>, phone: &[Key], certificate: Option<&str>, official: bool) -> Result<Result<Trust, Refusal>> {
    let Some(signature) = signature else {
        // update_engine writes a payload that carries no signature where the
        // checks are not mandatory, as a recovery is started with them.
        return Ok(if official { Err(Refusal::Unsigned) } else { Ok(Trust::Phone) });
    };
    if signed_payload(signature, phone) {
        return Ok(Ok(Trust::Phone));
    }
    if official {
        return Ok(Err(Refusal::Unverified));
    }
    if let Some(pem) = certificate {
        let key = signature::certificate(pem.as_bytes()).context("read the package's certificate")?;
        if signed_payload(signature, std::slice::from_ref(&key)) {
            return Ok(Ok(Trust::Package));
        }
    }
    // With the phone's keys left behind, this is not the screen's to turn
    // off: no key at all made the signature that is here.
    Ok(Err(Refusal::UpdateUnverified))
}

/// Whether one of `keys` made the payload's signature, as update_engine
/// checks it: over the manifest's SHA-256 digest.
fn signed_payload(signature: &Signature, keys: &[Key]) -> bool {
    let Some(made) = signatures(&signature.blob) else { return false };
    made.iter().any(|data| keys.iter().any(|key| key.signed(&signature.hash, data)))
}

/// The signatures in a `Signatures` blob, each cut to the size it was made
/// at; none if the blob is not one.
fn signatures(blob: &[u8]) -> Option<Vec<Vec<u8>>> {
    let mut at = 0;
    let mut made = Vec::new();
    while at < blob.len() {
        // The blob holds one field: the signatures, each a message of its own.
        if varint(blob, &mut at)? != (1 << 3) | 2 {
            return None;
        }
        let len = usize::try_from(varint(blob, &mut at)?).ok()?;
        let end = at.checked_add(len)?;
        made.push(one(blob.get(at..end)?)?);
        at = end;
    }
    (!made.is_empty()).then_some(made)
}

/// The signature in one `Signature` message: its data, cut to the unpadded
/// size it names.
fn one(message: &[u8]) -> Option<Vec<u8>> {
    let (mut at, mut data, mut unpadded) = (0, None, None);
    while at < message.len() {
        match varint(message, &mut at)? {
            // The version the signature was made in, which says nothing here.
            tag if tag == (1 << 3) => _ = varint(message, &mut at)?,
            tag if tag == (2 << 3) | 2 => {
                let len = usize::try_from(varint(message, &mut at)?).ok()?;
                let end = at.checked_add(len)?;
                data = Some(message.get(at..end)?.to_vec());
                at = end;
            }
            tag if tag == (3 << 3) => unpadded = Some(usize::try_from(varint(message, &mut at)?).ok()?),
            // delta_generator writes the size as a fixed32 in the packages
            // this recovery meets, and a varint in some.
            tag if tag == (3 << 3) | 5 => {
                let bytes = message.get(at..at.checked_add(4)?)?;
                at += 4;
                unpadded = Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize);
            }
            _ => return None,
        }
    }
    let data = data?;
    match unpadded {
        Some(size) if size <= data.len() => Some(data[..size].to_vec()),
        Some(_) => None,
        None => Some(data),
    }
}

/// A varint from `bytes` at `at`, which it moves past.
fn varint(bytes: &[u8], at: &mut usize) -> Option<u64> {
    let (mut value, mut shift) = (0u64, 0);
    loop {
        let byte = *bytes.get(*at)?;
        *at += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
        shift += 7;
        if shift > 63 {
            return None;
        }
    }
}

/// The number the big-endian bytes at the start of `bytes` are.
fn be(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0u64, |n, b| (n << 8) | u64::from(*b))
}

/// A line it writes to the status descriptor that matters here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Step 1 writes the partitions; step 2 runs the package's last steps,
    /// after the written partitions are read back.
    Step(u32),
    /// It failed with this error code.
    Error(i32),
}

pub fn status(line: &str) -> Option<Status> {
    let text = line.strip_prefix("ui_print ")?;
    if let Some(step) = text.strip_prefix("Step ") {
        return step.split_once('/')?.0.parse().ok().map(Status::Step);
    }
    let code = text.strip_prefix("Error applying update: ")?;
    code.split_whitespace().next()?.parse().ok().map(Status::Error)
}

/// What its log on stderr tells beyond the status lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Log {
    /// A partition the payload writes, listed once before writing starts.
    Partition(String),
    /// Super has no room for snapshots, so it writes over the partitions
    /// of the slot the phone runs from.
    Overwriting,
    /// It started reading back the `index`th partition it wrote, from 0.
    Hashing { index: usize, partition: String },
}

pub fn log(line: &str) -> Option<Log> {
    if let Some(rest) = after(line, "PartitionInfo new ") {
        let (name, _) = rest.split_once(' ')?;
        return Some(Log::Partition(name.to_string()));
    }
    if line.contains("Will overwrite existing partitions.") {
        return Some(Log::Overwriting);
    }
    let rest = after(line, "Hashing partition ")?;
    let (index, rest) = rest.split_once(" (")?;
    let (name, _) = rest.split_once(')')?;
    Some(Log::Hashing { index: index.parse().ok()?, partition: name.to_string() })
}

fn after<'a>(line: &'a str, marker: &str) -> Option<&'a str> {
    line.find(marker).map(|at| &line[at + marker.len()..])
}

/// What an update_engine error code comes down to for whoever installs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// The package is not signed with the keys this phone trusts.
    Signature,
    /// The package is damaged.
    Damaged,
    /// It is older than what the recovery allows.
    Older,
    /// Super has no room for the new partitions.
    NoSpace,
    /// Reading the package failed: the computer stopped sending.
    Transfer,
    /// Writing a partition failed.
    Write,
    /// The written partitions read back wrong.
    Verify,
    /// The package's own last step failed.
    PostInstall,
    /// The package is in a format this update_engine does not know.
    Unsupported,
    Other,
}

impl Trouble {
    pub fn of(code: i32) -> Trouble {
        match code {
            12 | 18 | 22 | 24 | 25 | 26 | 33 | 39 => Trouble::Signature,
            10 | 11 | 21 | 23 | 27 | 28 | 29 | 32 | 38 => Trouble::Damaged,
            51 => Trouble::Older,
            60 => Trouble::NoSpace,
            9 => Trouble::Transfer,
            7 | 14 | 20 => Trouble::Write,
            15 | 16 | 47 | 56 => Trouble::Verify,
            5 | 63 => Trouble::PostInstall,
            6 | 17 | 44 | 45 => Trouble::Unsupported,
            _ => Trouble::Other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::Metadata;

    #[test]
    fn the_command_line_is_the_one_recovery_builds() {
        let update = Update {
            payload_offset: 2365,
            payload_size: 7_103_041_280,
            properties: "FILE_HASH=abc=\nFILE_SIZE=7103041280\n".into(),
            metadata: Metadata::default(),
            certificate: None,
        };
        assert_eq!(
            arguments("/sideload/package.zip", &update, 9),
            [
                "--payload=file:///sideload/package.zip",
                "--offset=2365",
                "--headers=FILE_HASH=abc=\nFILE_SIZE=7103041280\n",
                "--status_fd=9",
            ]
        );
    }

    #[test]
    fn status_lines_give_steps_and_errors() {
        assert_eq!(status("ui_print Step 1/2"), Some(Status::Step(1)));
        assert_eq!(status("ui_print Step 2/2"), Some(Status::Step(2)));
        assert_eq!(
            status("ui_print Error applying update: 51 (ErrorCode::kPayloadTimestampError)"),
            Some(Status::Error(51))
        );
        assert_eq!(status("progress 0.5 0"), None);
        assert_eq!(status("set_progress 1"), None);
    }

    #[test]
    fn the_log_names_partitions_and_the_one_being_read_back() {
        assert_eq!(
            log("[INFO:delta_performer.cc(267)] PartitionInfo new vendor_boot sha256: 3f8a size: 100663296"),
            Some(Log::Partition("vendor_boot".into()))
        );
        assert_eq!(
            log("[INFO:filesystem_verifier_action.cc(377)] Hashing partition 3 (odm) on device /dev/block/dm-12"),
            Some(Log::Hashing { index: 3, partition: "odm".into() })
        );
        assert_eq!(
            log("[INFO:dynamic_partition_control_android.cc(1349)] Will overwrite existing partitions. Slot B may be unbootable until update finishes!"),
            Some(Log::Overwriting)
        );
        assert_eq!(log("[INFO:delta_performer.cc(267)] PartitionInfo old odm sha256: 00 size: 4"), None);
        assert_eq!(log("[INFO:delta_performer.cc(108)] Completed 10/400 operations (2%)"), None);
    }

    #[test]
    fn error_codes_come_down_to_their_trouble() {
        assert_eq!(Trouble::of(26), Trouble::Signature);
        assert_eq!(Trouble::of(51), Trouble::Older);
        assert_eq!(Trouble::of(9), Trouble::Transfer);
        assert_eq!(Trouble::of(60), Trouble::NoSpace);
        assert_eq!(Trouble::of(1), Trouble::Other);
    }

    /// The key a payload's signature is made with here, and its certificate,
    /// both made for these tests alone.
    const KEY: &str = include_str!("../tests/payload/payload.key.pem");
    const CERTIFICATE_OF_KEY: &str = include_str!("../tests/payload/payload.crt");

    use crate::signature;
    use rsa::pkcs8::DecodePrivateKey;
    use rsa::RsaPrivateKey;
    use std::io::Cursor;

    /// The manifest these tests' payloads carry.
    const MANIFEST: &[u8] = b"a manifest, which the payload's first bytes measure";

    fn private() -> RsaPrivateKey {
        RsaPrivateKey::from_pkcs8_pem(KEY).expect("the test key reads")
    }

    fn phone() -> Vec<signature::Key> {
        vec![signature::certificate(CERTIFICATE_OF_KEY.as_bytes()).expect("the test certificate reads")]
    }

    /// A certificate of another key, one the payload was not signed with.
    fn other() -> Vec<signature::Key> {
        vec![signature::certificate(include_bytes!("../tests/signature/testkey.crt")).expect("the other certificate reads")]
    }

    /// A `Signatures` blob of these signatures, each laid out as
    /// delta_generator lays one out.
    fn blob(signatures: &[(&[u8], Option<usize>)]) -> Vec<u8> {
        let mut outer = Vec::new();
        for (data, unpadded) in signatures {
            let mut message = vec![0x08, 0x01];
            message.push(0x12);
            message.extend_from_slice(&varint_of(data.len()));
            message.extend_from_slice(data);
            if let Some(size) = unpadded {
                // A fixed32, as delta_generator writes it.
                message.push(0x1d);
                message.extend_from_slice(&(*size as u32).to_le_bytes());
            }
            outer.push(0x0a);
            outer.extend_from_slice(&varint_of(message.len()));
            outer.extend_from_slice(&message);
        }
        outer
    }

    /// `value` as the protobuf varint that holds it.
    fn varint_of(mut value: usize) -> Vec<u8> {
        let mut out = Vec::new();
        loop {
            let byte = (value & 0x7f) as u8;
            value >>= 7;
            if value == 0 {
                out.push(byte);
                return out;
            }
            out.push(byte | 0x80);
        }
    }

    /// A payload's metadata: its header, which names the signature's size,
    /// and its manifest — the bytes a signature is made over.
    fn metadata(manifest: &[u8], signature: usize) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&2u64.to_be_bytes());
        bytes.extend_from_slice(&(manifest.len() as u64).to_be_bytes());
        bytes.extend_from_slice(&(signature as u32).to_be_bytes());
        bytes.extend_from_slice(manifest);
        bytes
    }

    /// A payload of `manifest` signed with this test's key, and the
    /// signature its header names, `unpadded` naming the signature's size
    /// before padding as a package made by delta_generator does.
    fn signed(manifest: &[u8], unpadded: bool) -> (Vec<u8>, Signature) {
        // The blob's size follows from the signature's length alone, so it
        // is measured before the header that names it is signed.
        let holder = [0u8; 256];
        let size = blob(&[(&holder, unpadded.then_some(holder.len()))]).len();
        let hash = Sha256::digest(metadata(manifest, size));
        let made = private().sign(rsa::Pkcs1v15Sign::new::<Sha256>(), &hash).expect("the test key signs");
        let signature = blob(&[(&made, unpadded.then_some(made.len()))]);
        assert_eq!(signature.len(), size);
        let mut bytes = metadata(manifest, size);
        bytes.extend_from_slice(&signature);
        (bytes, Signature { hash: hash.into(), blob: signature })
    }

    /// A payload of `manifest` that carries no signature.
    fn unsigned(manifest: &[u8]) -> Vec<u8> {
        metadata(manifest, 0)
    }

    fn update(size: u64) -> Update {
        Update {
            payload_offset: 0,
            payload_size: size,
            properties: String::new(),
            metadata: crate::package::Metadata::default(),
            certificate: None,
        }
    }

    fn signature_of(bytes: &[u8]) -> Option<Signature> {
        signature(&mut Cursor::new(bytes), &update(bytes.len() as u64)).expect("the payload reads")
    }

    #[test]
    fn a_payload_says_where_its_manifest_and_its_signature_end() {
        let (bytes, made) = signed(MANIFEST, true);
        let read = signature_of(&bytes).expect("the payload reads");
        assert_eq!(read, made, "the metadata's digest, and the blob that signed it");
        assert!(signed_payload(&read, &phone()));
        assert!(!signed_payload(&read, &other()), "another key did not sign it");
        let (whole, _) = signed(MANIFEST, false);
        assert!(signed_payload(&signature_of(&whole).expect("the payload reads"), &phone()), "a signature naming no unpadded size is taken whole");
        let (mut changed, _) = signed(MANIFEST, false);
        changed[24] ^= 1;
        assert!(!signed_payload(&signature_of(&changed).expect("the payload reads"), &phone()), "the manifest it covers is signed too");
        let mut forged = made.clone();
        forged.hash[0] ^= 1;
        assert!(!signed_payload(&forged, &phone()));
    }

    #[test]
    fn a_payload_that_carries_no_signature_says_so() {
        assert_eq!(signature_of(&unsigned(MANIFEST)), None);
        let mut older = Vec::new();
        older.extend_from_slice(MAGIC);
        older.extend_from_slice(&1u64.to_be_bytes());
        older.extend_from_slice(&(MANIFEST.len() as u64).to_be_bytes());
        older.extend_from_slice(MANIFEST);
        assert_eq!(signature_of(&older), None, "a payload from before signatures has no field for one");
    }

    #[test]
    fn a_package_signed_where_the_phone_is_not_is_taken_only_as_asked() {
        let (_, made) = signed(MANIFEST, true);
        let certificate = Some(CERTIFICATE_OF_KEY);
        assert_eq!(trust(Some(&made), &phone(), certificate, true).unwrap(), Ok(Trust::Phone));
        assert_eq!(trust(Some(&made), &phone(), certificate, false).unwrap(), Ok(Trust::Phone));
        // The phone's own certificates are what update_engine reads for a
        // payload it checks as it always does.
        assert_eq!(trust(Some(&made), &other(), certificate, true).unwrap(), Err(Refusal::Unverified));
        assert_eq!(trust(Some(&made), &other(), certificate, false).unwrap(), Ok(Trust::Package));
        assert_eq!(trust(Some(&made), &other(), None, false).unwrap(), Err(Refusal::UpdateUnverified));
        assert_eq!(trust(None, &other(), certificate, true).unwrap(), Err(Refusal::Unsigned));
        assert_eq!(trust(None, &other(), certificate, false).unwrap(), Ok(Trust::Phone), "update_engine writes one that carries none");
    }

    #[test]
    fn a_signature_blob_that_is_no_signatures_blob_is_read_as_none() {
        assert_eq!(signatures(&[]), None);
        assert_eq!(signatures(&[0x12, 0x00]), None, "another field is not a signature");
        assert_eq!(signatures(&[0x0a, 0x02, 0x12, 0x05]), None, "a signature longer than its message");
        let mut cut = blob(&[(&[0u8; 256], None)]);
        cut.pop();
        assert_eq!(signatures(&cut), None);
    }
}
