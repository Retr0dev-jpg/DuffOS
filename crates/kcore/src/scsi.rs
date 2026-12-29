//! USB mass storage: the bulk-only transport and the SCSI commands a disk
//! driver needs.
//!
//! A USB stick or disk takes SCSI commands. Each one travels in a command
//! block wrapper sent to the device, is followed by the data of the command
//! in one direction or the other, and ends with a command status wrapper
//! from the device (USB Mass Storage Class, Bulk-Only Transport 1.0). The
//! commands are those of the SCSI block and primary command sets.

use core::fmt;

use crate::label::Label;
use crate::usb::Setup;

/// Interface subclass of devices that take SCSI commands as they are.
pub const SUBCLASS_SCSI: u8 = 6;
/// Interface protocol of the bulk-only transport.
pub const PROTOCOL_BULK_ONLY: u8 = 0x50;

/// Length of a command block wrapper.
pub const CBW_BYTES: usize = 31;
/// Length of a command status wrapper.
pub const CSW_BYTES: usize = 13;
const CBW_SIGNATURE: u32 = 0x4342_5355;
const CSW_SIGNATURE: u32 = 0x5342_5355;

/// The request that makes a device forget the command it is working on,
/// the first step of recovering from a failed transfer.
pub const fn bulk_only_reset(interface: u8) -> Setup {
    Setup::class_interface(false, 0xFF, 0, interface, 0)
}

/// The request that asks for the highest logical unit number of a device;
/// the answer is one byte.
pub const fn get_max_lun(interface: u8) -> Setup {
    Setup::class_interface(true, 0xFE, 0, interface, 1)
}

/// Length of the data INQUIRY is asked for.
pub const INQUIRY_BYTES: usize = 36;
/// Length of the data REQUEST SENSE is asked for.
pub const SENSE_BYTES: usize = 18;
/// Length of the data READ CAPACITY (10) returns.
pub const CAPACITY_10_BYTES: usize = 8;
/// Length of the data READ CAPACITY (16) is asked for.
pub const CAPACITY_16_BYTES: usize = 32;
/// The beginning of the answer to MODE SENSE, which is all that is read of it, and as many
/// bytes as are asked for: other systems ask sticks for so many, and there are some that get lost
/// over any other number.
pub const MODE_BYTES: usize = 4;
const ALL_MODES_BYTES: u8 = 192;

/// Most sectors one READ (10) or WRITE (10) command can move.
pub const MAX_TRANSFER_SECTORS: u32 = 0xFFFF;

/// A SCSI command with what the transport has to know about its data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command {
    /// The command descriptor block, padded with zeros.
    block: [u8; 16],
    /// Its length without the padding.
    block_len: u8,
    /// Number of bytes that follow the command.
    pub data_bytes: u32,
    /// Whether those bytes go from the device to the host.
    pub to_host: bool,
}

impl Command {
    fn new(block: &[u8], data_bytes: u32, to_host: bool) -> Self {
        let mut padded = [0; 16];
        padded[..block.len()].copy_from_slice(block);
        Self {
            block: padded,
            block_len: block.len() as u8,
            data_bytes,
            to_host,
        }
    }

    /// The command descriptor block.
    pub fn block(&self) -> &[u8] {
        &self.block[..self.block_len as usize]
    }

    /// The operation code, for messages.
    pub fn operation(&self) -> u8 {
        self.block[0]
    }

    /// Asks whether the device is ready to take commands for its medium.
    pub fn test_unit_ready() -> Self {
        Self::new(&[0x00, 0, 0, 0, 0, 0], 0, false)
    }

    /// Asks why the last command failed.
    pub fn request_sense() -> Self {
        Self::new(&[0x03, 0, 0, 0, SENSE_BYTES as u8, 0], SENSE_BYTES as u32, true)
    }

    /// Asks what kind of device this is and what it is called.
    pub fn inquiry() -> Self {
        Self::new(&[0x12, 0, 0, 0, INQUIRY_BYTES as u8, 0], INQUIRY_BYTES as u32, true)
    }

    /// Asks for everything that is set on the device. Its beginning says whether the medium is
    /// write-protected ([`parse_write_protection`]).
    pub fn mode_sense() -> Self {
        Self::new(&[0x1A, 0, 0x3F, 0, ALL_MODES_BYTES, 0], ALL_MODES_BYTES as u32, true)
    }

    /// Asks for the size of the medium, in a form that holds up to 2 TiB.
    pub fn read_capacity_10() -> Self {
        Self::new(&[0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0], CAPACITY_10_BYTES as u32, true)
    }

    /// Asks for the size of the medium, in the form for large media.
    pub fn read_capacity_16() -> Self {
        // Service action 0x10 of the operation 0x9E.
        let mut block = [0u8; 16];
        block[0] = 0x9E;
        block[1] = 0x10;
        block[13] = CAPACITY_16_BYTES as u8;
        Self::new(&block, CAPACITY_16_BYTES as u32, true)
    }

    /// Reads `sectors` sectors of `sector_bytes` bytes, starting at `lba`.
    pub fn read(lba: u64, sectors: u16, sector_bytes: u32) -> Self {
        Self::transfer(0x28, 0x88, lba, sectors, sector_bytes, true)
    }

    /// Writes `sectors` sectors of `sector_bytes` bytes, starting at `lba`.
    pub fn write(lba: u64, sectors: u16, sector_bytes: u32) -> Self {
        Self::transfer(0x2A, 0x8A, lba, sectors, sector_bytes, false)
    }

    /// A read or write: the ten-byte form if the address fits into it (the
    /// form every device knows), the sixteen-byte form otherwise.
    fn transfer(short: u8, long: u8, lba: u64, sectors: u16, sector_bytes: u32, to_host: bool) -> Self {
        let data_bytes = sectors as u32 * sector_bytes;
        match u32::try_from(lba) {
            Ok(lba) => {
                let mut block = [0u8; 10];
                block[0] = short;
                block[2..6].copy_from_slice(&lba.to_be_bytes());
                block[7..9].copy_from_slice(&sectors.to_be_bytes());
                Self::new(&block, data_bytes, to_host)
            }
            Err(_) => {
                let mut block = [0u8; 16];
                block[0] = long;
                block[2..10].copy_from_slice(&lba.to_be_bytes());
                block[10..14].copy_from_slice(&(sectors as u32).to_be_bytes());
                Self::new(&block, data_bytes, to_host)
            }
        }
    }

    /// Makes the device write everything it holds in a cache to its medium.
    pub fn synchronize_cache() -> Self {
        Self::new(&[0x35, 0, 0, 0, 0, 0, 0, 0, 0, 0], 0, false)
    }

    /// Tells the device that its medium will not be used any more, so that
    /// it can be unplugged or lose power.
    pub fn stop_unit() -> Self {
        Self::new(&[0x1B, 0, 0, 0, 0, 0], 0, false)
    }

    /// The command block wrapper that carries this command to the logical
    /// unit `lun`. The `tag` comes back in the status of the command.
    pub fn wrapper(&self, tag: u32, lun: u8) -> [u8; CBW_BYTES] {
        let mut wrapper = [0; CBW_BYTES];
        wrapper[0..4].copy_from_slice(&CBW_SIGNATURE.to_le_bytes());
        wrapper[4..8].copy_from_slice(&tag.to_le_bytes());
        wrapper[8..12].copy_from_slice(&self.data_bytes.to_le_bytes());
        wrapper[12] = if self.to_host { 0x80 } else { 0 };
        wrapper[13] = lun & 0x0F;
        wrapper[14] = self.block_len;
        wrapper[15..].copy_from_slice(&self.block);
        wrapper
    }
}

/// How a command ended, as its status wrapper says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandStatus {
    Passed,
    /// The command failed; REQUEST SENSE tells why.
    Failed,
    /// Device and host disagree about where in the command they are; the
    /// device has to be reset.
    PhaseError,
}

/// What a command status wrapper holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status {
    pub status: CommandStatus,
    /// Bytes of the data the command announced that were not transferred.
    pub residue: u32,
}

/// Why a command status wrapper cannot be believed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusError {
    /// It does not have the length of a status wrapper.
    Length(usize),
    Signature(u32),
    /// It answers another command than the one that was sent.
    Tag(u32),
    /// Its status byte has no meaning.
    Status(u8),
}

impl fmt::Display for StatusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StatusError::Length(bytes) => write!(f, "command status of {bytes} bytes instead of {CSW_BYTES}"),
            StatusError::Signature(signature) => write!(f, "command status with the wrong signature {signature:#010x}"),
            StatusError::Tag(tag) => write!(f, "command status for another command (tag {tag:#x})"),
            StatusError::Status(status) => write!(f, "command status with the unknown value {status}"),
        }
    }
}

/// Reads the command status wrapper of the command that was sent with `tag`.
pub fn parse_status(bytes: &[u8], tag: u32) -> Result<Status, StatusError> {
    if bytes.len() != CSW_BYTES {
        return Err(StatusError::Length(bytes.len()));
    }
    let word = |offset: usize| u32::from_le_bytes([bytes[offset], bytes[offset + 1], bytes[offset + 2], bytes[offset + 3]]);
    if word(0) != CSW_SIGNATURE {
        return Err(StatusError::Signature(word(0)));
    }
    if word(4) != tag {
        return Err(StatusError::Tag(word(4)));
    }
    let status = match bytes[12] {
        0 => CommandStatus::Passed,
        1 => CommandStatus::Failed,
        2 => CommandStatus::PhaseError,
        other => return Err(StatusError::Status(other)),
    };
    Ok(Status { status, residue: word(8) })
}

/// Peripheral device type of a disk, as INQUIRY reports it.
pub const DEVICE_TYPE_DISK: u8 = 0x00;

/// What INQUIRY says about a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Inquiry {
    /// The kind of device; [`DEVICE_TYPE_DISK`] for disks and sticks.
    pub device_type: u8,
    /// Whether the medium can be taken out, which sticks claim too.
    pub removable: bool,
    pub vendor: Label<8>,
    pub product: Label<16>,
    pub revision: Label<4>,
}

impl Inquiry {
    /// What the kind of device is called, for messages.
    pub fn device_type_name(&self) -> &'static str {
        match self.device_type {
            DEVICE_TYPE_DISK => "disk",
            0x01 => "tape drive",
            0x05 => "CD or DVD drive",
            0x07 => "optical disk drive",
            0x0E => "simplified disk",
            _ => "device of an unknown kind",
        }
    }
}

/// Reads the data INQUIRY returned. `None` if it is too short, or if no
/// device is behind the logical unit.
pub fn parse_inquiry(data: &[u8]) -> Option<Inquiry> {
    if data.len() < INQUIRY_BYTES {
        return None;
    }
    // The upper three bits say whether a device is connected to the unit.
    if data[0] >> 5 != 0 {
        return None;
    }
    Some(Inquiry {
        device_type: data[0] & 0x1F,
        removable: data[1] & 0x80 != 0,
        vendor: Label::decode(data[8..16].iter().copied()),
        product: Label::decode(data[16..32].iter().copied()),
        revision: Label::decode(data[32..36].iter().copied()),
    })
}

/// The size of a medium.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capacity {
    /// Number of sectors. Their bytes can be counted with 64 bits, whatever
    /// the device says.
    pub sectors: u64,
    /// Size of a sector in bytes.
    pub sector_bytes: u32,
}

/// Reads the data of READ CAPACITY (10). `None` means that the medium is
/// too large for this form and READ CAPACITY (16) has to be asked.
pub fn parse_capacity_10(data: &[u8; CAPACITY_10_BYTES]) -> Option<Capacity> {
    let last = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
    if last == u32::MAX {
        return None;
    }
    Some(Capacity {
        sectors: last as u64 + 1,
        sector_bytes: u32::from_be_bytes([data[4], data[5], data[6], data[7]]),
    })
}

/// Reads the data of READ CAPACITY (16); its first twelve bytes are enough.
pub fn parse_capacity_16(data: &[u8]) -> Option<Capacity> {
    if data.len() < 12 {
        return None;
    }
    let last = u64::from_be_bytes([data[0], data[1], data[2], data[3], data[4], data[5], data[6], data[7]]);
    let sector_bytes = u32::from_be_bytes([data[8], data[9], data[10], data[11]]);
    Some(Capacity {
        sectors: last.saturating_add(1).min(u64::MAX / sector_bytes.max(1) as u64),
        sector_bytes,
    })
}

/// Whether the medium is write-protected, as MODE SENSE says it. `None` if the answer is too
/// short to say that.
pub fn parse_write_protection(data: &[u8]) -> Option<bool> {
    (data.len() >= MODE_BYTES).then(|| data[2] & 0x80 != 0)
}

/// Why a command failed, as REQUEST SENSE reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sense {
    /// The kind of error.
    pub key: u8,
    /// What exactly went wrong: the additional sense code and its qualifier.
    pub code: u8,
    pub qualifier: u8,
}

/// Additional sense codes: there may be another medium than before, and there is none.
const MEDIUM_CHANGED: u8 = 0x28;
const NO_MEDIUM: u8 = 0x3A;
/// And two that come with [`sense_key::DATA_PROTECT`] and are about a device that wants a
/// password first.
const ACCESS_DENIED: u8 = 0x20;
const SECURITY: u8 = 0x74;

/// Sense keys.
pub mod sense_key {
    pub const NO_SENSE: u8 = 0x0;
    pub const NOT_READY: u8 = 0x2;
    pub const MEDIUM_ERROR: u8 = 0x3;
    pub const UNIT_ATTENTION: u8 = 0x6;
    pub const DATA_PROTECT: u8 = 0x7;
}

impl Sense {
    /// Whether the device says that something about it has happened since the last command,
    /// which it has not carried out for that reason alone: it was reset, for one.
    pub fn is_unit_attention(&self) -> bool {
        self.key == sense_key::UNIT_ATTENTION
    }

    /// Whether what has happened is that there may be another medium in it now. The command
    /// was meant for the one before.
    pub fn is_medium_changed(&self) -> bool {
        self.is_unit_attention() && self.code == MEDIUM_CHANGED
    }

    /// Whether the device has no medium, like a card reader without a card. Some say that
    /// this has happened, and others that it is so.
    pub fn is_no_medium(&self) -> bool {
        matches!(self.key, sense_key::NOT_READY | sense_key::UNIT_ATTENTION) && self.code == NO_MEDIUM
    }

    /// Whether the medium cannot be written to, because its switch says so or the device has
    /// decided it: some sticks do that when their memory is worn out.
    pub fn is_write_protected(&self) -> bool {
        self.key == sense_key::DATA_PROTECT && !matches!(self.code, ACCESS_DENIED | SECURITY)
    }

    /// What the sense key means.
    pub fn key_name(&self) -> &'static str {
        match self.key {
            sense_key::NO_SENSE => "no error reported",
            0x1 => "recovered error",
            sense_key::NOT_READY => "not ready",
            sense_key::MEDIUM_ERROR => "medium error",
            0x4 => "hardware error",
            0x5 => "illegal request",
            sense_key::UNIT_ATTENTION => "unit attention",
            sense_key::DATA_PROTECT => "write protected",
            0x8 => "blank check",
            0xB => "command aborted",
            0xD => "volume overflow",
            0xE => "miscompare",
            _ => "unknown error",
        }
    }
}

impl fmt::Display for Sense {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (sense {:x}/{:02x}/{:02x})", self.key_name(), self.key, self.code, self.qualifier)
    }
}

/// Reads the data REQUEST SENSE returned, in either of its two formats.
pub fn parse_sense(data: &[u8]) -> Option<Sense> {
    match data.first()? & 0x7F {
        // Fixed format.
        0x70 | 0x71 if data.len() >= 14 => Some(Sense {
            key: data[2] & 0x0F,
            code: data[12],
            qualifier: data[13],
        }),
        // Descriptor format.
        0x72 | 0x73 if data.len() >= 4 => Some(Sense {
            key: data[1] & 0x0F,
            code: data[2],
            qualifier: data[3],
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn class_requests() {
        assert_eq!(bulk_only_reset(1).to_u64().to_le_bytes(), [0x21, 0xFF, 0, 0, 1, 0, 0, 0]);
        assert_eq!(get_max_lun(0).to_u64().to_le_bytes(), [0xA1, 0xFE, 0, 0, 0, 0, 1, 0]);
    }

    #[test]
    fn commands_without_an_address() {
        let command = Command::test_unit_ready();
        assert_eq!((command.block(), command.data_bytes), (&[0u8; 6][..], 0));
        let command = Command::inquiry();
        assert_eq!(command.block(), [0x12, 0, 0, 0, 36, 0]);
        assert_eq!((command.data_bytes, command.to_host), (36, true));
        let command = Command::request_sense();
        assert_eq!(command.block(), [0x03, 0, 0, 0, 18, 0]);
        assert_eq!((command.data_bytes, command.to_host), (18, true));
        let command = Command::read_capacity_10();
        assert_eq!(command.block(), [0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!((command.data_bytes, command.to_host), (8, true));
        let command = Command::read_capacity_16();
        assert_eq!(command.block(), [0x9E, 0x10, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 32, 0, 0]);
        assert_eq!((command.data_bytes, command.to_host), (32, true));
        assert_eq!(Command::synchronize_cache().block(), [0x35, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(Command::stop_unit().block(), [0x1B, 0, 0, 0, 0, 0]);
        assert_eq!(Command::stop_unit().operation(), 0x1B);
    }

    #[test]
    fn reads_and_writes() {
        let command = Command::read(0x1234_5678, 0x0180, 512);
        assert_eq!(command.block(), [0x28, 0, 0x12, 0x34, 0x56, 0x78, 0, 0x01, 0x80, 0]);
        assert_eq!((command.data_bytes, command.to_host), (0x0180 * 512, true));
        let command = Command::write(0xFFFF_FFFF, 1, 512);
        assert_eq!(command.block(), [0x2A, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 1, 0]);
        assert_eq!((command.data_bytes, command.to_host), (512, false));
        // Beyond 2 TiB the long form is needed.
        let command = Command::read(0x1_0000_0000, 8, 512);
        assert_eq!(command.block(), [0x88, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 8, 0, 0]);
        let command = Command::write(0x0102_0304_0506_0708, 0xFFFF, 512);
        assert_eq!(command.block(), [0x8A, 0, 1, 2, 3, 4, 5, 6, 7, 8, 0, 0, 0xFF, 0xFF, 0, 0]);
        assert_eq!(command.data_bytes, 0xFFFF * 512);
    }

    #[test]
    fn write_protection() {
        let command = Command::mode_sense();
        assert_eq!(command.block(), [0x1A, 0, 0x3F, 0, 192, 0]);
        assert_eq!((command.data_bytes, command.to_host), (192, true));
        // The length of the rest, the kind of medium, what is set, and more that nobody reads.
        assert_eq!(parse_write_protection(&[0x03, 0, 0x80, 0]), Some(true));
        assert_eq!(parse_write_protection(&[0x23, 0, 0x90, 8, 1, 2, 3]), Some(true));
        assert_eq!(parse_write_protection(&[0x03, 0, 0x10, 0]), Some(false));
        assert_eq!(parse_write_protection(&[0x03, 0, 0x80]), None);
    }

    #[test]
    fn command_wrappers() {
        let wrapper = Command::read(2048, 16, 512).wrapper(0xAABB_CCDD, 0);
        assert_eq!(&wrapper[..4], b"USBC");
        assert_eq!(wrapper[4..8], [0xDD, 0xCC, 0xBB, 0xAA]);
        assert_eq!(wrapper[8..12], 8192u32.to_le_bytes());
        assert_eq!((wrapper[12], wrapper[13], wrapper[14]), (0x80, 0, 10));
        assert_eq!(wrapper[15..25], [0x28, 0, 0, 0, 0x08, 0x00, 0, 0, 16, 0]);
        assert!(wrapper[25..].iter().all(|&byte| byte == 0));

        let wrapper = Command::write(0, 1, 512).wrapper(7, 3);
        assert_eq!((wrapper[12], wrapper[13], wrapper[14]), (0, 3, 10));
        let wrapper = Command::test_unit_ready().wrapper(1, 0);
        assert_eq!(wrapper[8..15], [0, 0, 0, 0, 0, 0, 6]);
        let wrapper = Command::read_capacity_16().wrapper(1, 0);
        assert_eq!(wrapper[14], 16);
        assert_eq!(wrapper[28], 32);
    }

    #[test]
    fn command_status() {
        let mut bytes = [0u8; CSW_BYTES];
        bytes[..4].copy_from_slice(b"USBS");
        bytes[4..8].copy_from_slice(&0x1234u32.to_le_bytes());
        assert_eq!(parse_status(&bytes, 0x1234), Ok(Status { status: CommandStatus::Passed, residue: 0 }));
        bytes[8] = 0x00;
        bytes[9] = 0x02;
        bytes[12] = 1;
        assert_eq!(parse_status(&bytes, 0x1234), Ok(Status { status: CommandStatus::Failed, residue: 512 }));
        bytes[12] = 2;
        assert_eq!(parse_status(&bytes, 0x1234).unwrap().status, CommandStatus::PhaseError);

        assert_eq!(parse_status(&bytes, 0x1235), Err(StatusError::Tag(0x1234)));
        bytes[12] = 3;
        assert_eq!(parse_status(&bytes, 0x1234), Err(StatusError::Status(3)));
        bytes[0] = b'X';
        assert_eq!(parse_status(&bytes, 0x1234), Err(StatusError::Signature(0x5342_5358)));
        assert_eq!(parse_status(&bytes[..12], 0x1234), Err(StatusError::Length(12)));
        assert_eq!(parse_status(&[], 0), Err(StatusError::Length(0)));
        assert_eq!(format!("{}", StatusError::Length(12)), "command status of 12 bytes instead of 13");
        assert_eq!(format!("{}", StatusError::Signature(0x5342_5358)), "command status with the wrong signature 0x53425358");
    }

    fn inquiry_data(vendor: &[u8; 8], product: &[u8; 16], revision: &[u8; 4]) -> [u8; INQUIRY_BYTES] {
        let mut data = [0u8; INQUIRY_BYTES];
        data[1] = 0x80;
        data[4] = 31;
        data[8..16].copy_from_slice(vendor);
        data[16..32].copy_from_slice(product);
        data[32..36].copy_from_slice(revision);
        data
    }

    #[test]
    fn inquiry_data_is_read() {
        let inquiry = parse_inquiry(&inquiry_data(b"QEMU    ", b"QEMU HARDDISK   ", b"2.5+")).unwrap();
        assert_eq!(inquiry.device_type, DEVICE_TYPE_DISK);
        assert_eq!(inquiry.device_type_name(), "disk");
        assert!(inquiry.removable);
        assert_eq!(inquiry.vendor.as_str(), "QEMU");
        assert_eq!(inquiry.product.as_str(), "QEMU HARDDISK");
        assert_eq!(format!("{} {}", inquiry.vendor, inquiry.revision), "QEMU 2.5+");

        // Zero padding and bytes that are not text.
        let inquiry = parse_inquiry(&inquiry_data(b"\0\0\0\0\0\0\0\0", b"  Stick\x01\xFF\0\0\0\0\0\0\0", b"1\0\0\0")).unwrap();
        assert_eq!(inquiry.vendor.as_str(), "");
        assert_eq!(inquiry.product.as_str(), "Stick??");
        assert_eq!(inquiry.revision.as_str(), "1");

        let mut cd = inquiry_data(b"VENDOR  ", b"DVD             ", b"1.00");
        cd[0] = 0x05;
        assert_eq!(parse_inquiry(&cd).unwrap().device_type_name(), "CD or DVD drive");
        // No device behind the logical unit.
        cd[0] = 0x7F;
        assert_eq!(parse_inquiry(&cd), None);
        assert_eq!(parse_inquiry(&cd[..35]), None);
    }

    #[test]
    fn capacities() {
        assert_eq!(
            parse_capacity_10(&[0x00, 0x03, 0xFF, 0xFF, 0, 0, 0x02, 0]),
            Some(Capacity { sectors: 0x40000, sector_bytes: 512 })
        );
        assert_eq!(parse_capacity_10(&[0, 0, 0, 0, 0, 0, 0x10, 0]), Some(Capacity { sectors: 1, sector_bytes: 4096 }));
        assert_eq!(parse_capacity_10(&[0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 2, 0]), None);

        let mut data = [0u8; CAPACITY_16_BYTES];
        data[..8].copy_from_slice(&0x1_FFFF_FFFFu64.to_be_bytes());
        data[8..12].copy_from_slice(&512u32.to_be_bytes());
        assert_eq!(parse_capacity_16(&data), Some(Capacity { sectors: 0x2_0000_0000, sector_bytes: 512 }));
        assert_eq!(parse_capacity_16(&data[..12]).map(|capacity| capacity.sector_bytes), Some(512));
        assert_eq!(parse_capacity_16(&data[..11]), None);

        // Whoever multiplies the two numbers of a device that is lying or
        // broken must get a number.
        for sector_bytes in [0, 1, 512, 4096, u32::MAX] {
            let mut most = [0xFF; CAPACITY_16_BYTES];
            most[8..12].copy_from_slice(&u32::to_be_bytes(sector_bytes));
            let capacity = parse_capacity_16(&most).unwrap();
            assert_eq!(capacity.sector_bytes, sector_bytes);
            assert!(capacity.sectors > 0 && capacity.sectors.checked_mul(sector_bytes as u64).is_some());
        }
    }

    #[test]
    fn sense_data() {
        // Fixed format: unrecovered read error.
        let mut data = [0u8; SENSE_BYTES];
        data[0] = 0xF0;
        data[2] = 0x03;
        data[7] = 10;
        data[12] = 0x11;
        let sense = parse_sense(&data).unwrap();
        assert_eq!(sense, Sense { key: 3, code: 0x11, qualifier: 0 });
        assert_eq!(format!("{sense}"), "medium error (sense 3/11/00)");
        assert!(!sense.is_unit_attention() && !sense.is_no_medium());

        // Unit attention after a reset.
        data[0] = 0x70;
        data[2] = 0x06;
        data[12] = 0x29;
        let sense = parse_sense(&data).unwrap();
        assert!(sense.is_unit_attention() && !sense.is_medium_changed() && !sense.is_no_medium());
        // No medium.
        data[2] = 0x02;
        data[12] = 0x3A;
        let sense = parse_sense(&data).unwrap();
        assert!(sense.is_no_medium());
        assert_eq!(format!("{sense}"), "not ready (sense 2/3a/00)");
        // Some say that of a card that was taken out as something that has just happened.
        let since = |key, code| Sense { key, code, qualifier: 0 };
        assert!(since(6, 0x3A).is_no_medium() && !since(6, 0x3A).is_medium_changed());
        // The command was for another card.
        assert!(since(6, 0x28).is_medium_changed() && !since(6, 0x28).is_no_medium());
        assert!(!since(2, 0x28).is_medium_changed() && !since(3, 0x3A).is_no_medium());
        // The switch of a card, and a stick that wants a password.
        assert!(since(7, 0x27).is_write_protected() && since(7, 0).is_write_protected());
        assert!(!since(7, 0x20).is_write_protected() && !since(7, 0x74).is_write_protected());
        assert!(!since(5, 0x27).is_write_protected());

        // Descriptor format.
        assert_eq!(parse_sense(&[0x72, 0x05, 0x20, 0x00, 0, 0, 0, 0]), Some(Sense { key: 5, code: 0x20, qualifier: 0 }));
        assert_eq!(parse_sense(&[0x72, 0x05, 0x24]), None);
        // Too short, empty, or not sense data at all.
        assert_eq!(parse_sense(&data[..13]), None);
        assert_eq!(parse_sense(&[]), None);
        assert_eq!(parse_sense(&[0u8; 18]), None);
        assert_eq!(Sense { key: 0, code: 0, qualifier: 0 }.key_name(), "no error reported");
        assert_eq!(Sense { key: 9, code: 0, qualifier: 0 }.key_name(), "unknown error");
    }
}
