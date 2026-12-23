//! The parts of the ATA command set a SATA disk driver needs: command
//! encoding and the IDENTIFY DEVICE data.

use core::fmt;

use crate::label::Label;

/// ATA command codes.
pub mod command {
    pub const READ_DMA_EXT: u8 = 0x25;
    pub const WRITE_DMA_EXT: u8 = 0x35;
    pub const STANDBY_IMMEDIATE: u8 = 0xE0;
    pub const FLUSH_CACHE: u8 = 0xE7;
    pub const FLUSH_CACHE_EXT: u8 = 0xEA;
    pub const IDENTIFY_DEVICE: u8 = 0xEC;
}

/// Size of the data block IDENTIFY DEVICE returns.
pub const IDENTIFY_BYTES: usize = 512;
/// Length of a register host-to-device FIS.
pub const COMMAND_FIS_BYTES: usize = 20;
/// Highest sector address a 48-bit command can carry, plus one.
pub const LBA48_LIMIT: u64 = 1 << 48;

/// Builds the register host-to-device FIS that carries a command: the frame
/// a SATA host sends to start it.
///
/// `lba` is used by the 48-bit read and write commands and `count` is their
/// sector count; other commands take zero for both.
pub fn command_fis(command: u8, lba: u64, count: u16) -> [u8; COMMAND_FIS_BYTES] {
    let mut fis = [0u8; COMMAND_FIS_BYTES];
    fis[0] = 0x27; // FIS type: register, host to device
    fis[1] = 0x80; // the frame updates the command register
    fis[2] = command;
    fis[4] = lba as u8;
    fis[5] = (lba >> 8) as u8;
    fis[6] = (lba >> 16) as u8;
    fis[7] = 0x40; // device register: LBA addressing
    fis[8] = (lba >> 24) as u8;
    fis[9] = (lba >> 32) as u8;
    fis[10] = (lba >> 40) as u8;
    fis[12] = count as u8;
    fis[13] = (count >> 8) as u8;
    fis
}

/// How a disk is told to write its cache to the medium.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlushCommand {
    /// The disk has no flush command (and then no volatile cache to flush).
    None,
    Flush,
    FlushExt,
}

/// What IDENTIFY DEVICE says about a disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Identity {
    pub model: Label<40>,
    pub serial: Label<20>,
    pub firmware: Label<8>,
    /// Number of addressable sectors.
    pub sectors: u64,
    /// Bytes in each of them, as the disk says it: 512 or, on some, 4096. Whoever
    /// uses the disk looks whether it is a size a sector can have.
    pub sector_bytes: u32,
    pub flush: FlushCommand,
    /// Whether the disk currently buffers writes in a volatile cache.
    pub write_cache_enabled: bool,
}

/// Why a device cannot be used as a disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentifyError {
    /// The data does not describe an ATA disk (it may be an ATAPI device).
    NotAtaDisk,
    /// The disk lacks 48-bit addressing, which DuffOS uses for every transfer.
    NoLba48,
    /// The disk reports a capacity of zero.
    NoCapacity,
}

impl fmt::Display for IdentifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IdentifyError::NotAtaDisk => f.write_str("device does not identify as an ATA disk"),
            IdentifyError::NoLba48 => f.write_str("disk does not support 48-bit addressing"),
            IdentifyError::NoCapacity => f.write_str("disk reports no capacity"),
        }
    }
}

/// Interprets the data block returned by IDENTIFY DEVICE.
pub fn parse_identify(data: &[u8; IDENTIFY_BYTES]) -> Result<Identity, IdentifyError> {
    let word = |index: usize| u16::from_le_bytes([data[index * 2], data[index * 2 + 1]]);
    // Each word holds two characters, the first one in its high byte.
    let text = |first: usize, last: usize| (first..=last).flat_map(|index| [data[index * 2 + 1], data[index * 2]]);

    // Bit 15 of word 0 is clear for ATA devices. Word 49 bit 9: LBA.
    if word(0) & 0x8000 != 0 || word(49) & (1 << 9) == 0 {
        return Err(IdentifyError::NotAtaDisk);
    }
    // Words 83 and 86 are valid if bit 14 is set and bit 15 is clear.
    let features = word(83);
    let features_valid = features & 0xC000 == 0x4000;
    if !features_valid || features & (1 << 10) == 0 {
        return Err(IdentifyError::NoLba48);
    }
    let sectors = (0..4).fold(0u64, |sum, index| sum | (word(100 + index) as u64) << (16 * index));
    if sectors == 0 {
        return Err(IdentifyError::NoCapacity);
    }

    // Word 106 says whether the sectors the disk counts in are longer than 512
    // bytes; if so, words 117 and 118 say how long, counted in 16-bit words. What
    // it says about the ones on the medium is only advice: a disk may have large
    // ones there and take requests in small ones.
    let sector_info = word(106);
    let sector_bytes = if sector_info & 0xC000 == 0x4000 && sector_info & (1 << 12) != 0 {
        (word(117) as u32 | (word(118) as u32) << 16).saturating_mul(2)
    } else {
        512
    };

    let flush = if features & (1 << 13) != 0 {
        FlushCommand::FlushExt
    } else if features & (1 << 12) != 0 {
        FlushCommand::Flush
    } else {
        FlushCommand::None
    };
    Ok(Identity {
        model: Label::decode(text(27, 46)),
        serial: Label::decode(text(10, 19)),
        firmware: Label::decode(text(23, 26)),
        sectors: sectors.min(LBA48_LIMIT),
        sector_bytes,
        flush,
        write_cache_enabled: word(85) & (1 << 5) != 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// IDENTIFY data of a plain modern SATA disk.
    fn identify_block(model: &str, sectors: u64) -> [u8; IDENTIFY_BYTES] {
        let mut data = [0u8; IDENTIFY_BYTES];
        let mut set = |index: usize, value: u16| data[index * 2..index * 2 + 2].copy_from_slice(&value.to_le_bytes());
        set(0, 0x0040);
        set(49, 1 << 9 | 1 << 8);
        set(60, sectors.min(0x0FFF_FFFF) as u16);
        set(61, (sectors.min(0x0FFF_FFFF) >> 16) as u16);
        set(83, 0x4000 | 1 << 10 | 1 << 12 | 1 << 13);
        set(85, 1 << 5);
        for index in 0..4 {
            set(100 + index, (sectors >> (16 * index)) as u16);
        }
        let mut put_text = |first: usize, words: usize, text: &str| {
            let mut padded = [b' '; 40];
            padded[..text.len()].copy_from_slice(text.as_bytes());
            for index in 0..words {
                // The first character of each pair goes into the high byte.
                data[(first + index) * 2] = padded[index * 2 + 1];
                data[(first + index) * 2 + 1] = padded[index * 2];
            }
        };
        put_text(27, 20, model);
        put_text(10, 10, "QM00001");
        put_text(23, 4, "2.5+");
        data
    }

    #[test]
    fn builds_command_frames() {
        let fis = command_fis(command::READ_DMA_EXT, 0x0000_1234_5678_9ABC, 0x0180);
        assert_eq!(
            fis,
            [0x27, 0x80, 0x25, 0, 0xBC, 0x9A, 0x78, 0x40, 0x56, 0x34, 0x12, 0, 0x80, 0x01, 0, 0, 0, 0, 0, 0]
        );
        let fis = command_fis(command::IDENTIFY_DEVICE, 0, 0);
        assert_eq!(&fis[..8], &[0x27, 0x80, 0xEC, 0, 0, 0, 0, 0x40]);
        assert!(fis[8..].iter().all(|&byte| byte == 0));
    }

    #[test]
    fn reads_identity() {
        let identity = parse_identify(&identify_block("QEMU HARDDISK", 262_144)).unwrap();
        assert_eq!(identity.model.as_str(), "QEMU HARDDISK");
        assert_eq!(identity.serial.as_str(), "QM00001");
        assert_eq!(identity.firmware.as_str(), "2.5+");
        assert_eq!((identity.sectors, identity.sector_bytes), (262_144, 512));
        assert_eq!(identity.flush, FlushCommand::FlushExt);
        assert!(identity.write_cache_enabled);
        assert_eq!(format!("{}", identity.model), "QEMU HARDDISK");

        // More sectors than 28-bit addressing can express.
        let big = parse_identify(&identify_block("BIG", 8_000_000_000)).unwrap();
        assert_eq!(big.sectors, 8_000_000_000);
    }

    #[test]
    fn text_fields_are_cleaned() {
        let mut data = identify_block("  Padded  Model ", 1000);
        // A non-printable byte in the serial number.
        data[10 * 2 + 1] = 0x01;
        let identity = parse_identify(&data).unwrap();
        assert_eq!(identity.model.as_str(), "Padded  Model");
        assert_eq!(identity.serial.as_str(), "?M00001");

        let blank = parse_identify(&identify_block("", 1000)).unwrap();
        assert_eq!(blank.model.as_str(), "");
    }

    #[test]
    fn flush_command_follows_the_feature_bits() {
        let set = |data: &mut [u8; IDENTIFY_BYTES], index: usize, value: u16| {
            data[index * 2..index * 2 + 2].copy_from_slice(&value.to_le_bytes())
        };
        let mut data = identify_block("DISK", 1000);
        set(&mut data, 83, 0x4000 | 1 << 10 | 1 << 12);
        set(&mut data, 85, 0);
        let identity = parse_identify(&data).unwrap();
        assert_eq!(identity.flush, FlushCommand::Flush);
        assert!(!identity.write_cache_enabled);
        set(&mut data, 83, 0x4000 | 1 << 10);
        assert_eq!(parse_identify(&data).unwrap().flush, FlushCommand::None);
    }

    #[test]
    fn rejects_what_duffos_cannot_use() {
        let set = |data: &mut [u8; IDENTIFY_BYTES], index: usize, value: u16| {
            data[index * 2..index * 2 + 2].copy_from_slice(&value.to_le_bytes())
        };
        assert_eq!(parse_identify(&[0u8; IDENTIFY_BYTES]), Err(IdentifyError::NotAtaDisk));
        assert_eq!(parse_identify(&[0xFFu8; IDENTIFY_BYTES]), Err(IdentifyError::NotAtaDisk));

        let mut atapi = identify_block("CD-ROM", 1000);
        set(&mut atapi, 0, 0x85C0);
        assert_eq!(parse_identify(&atapi), Err(IdentifyError::NotAtaDisk));

        let mut old = identify_block("OLD", 1000);
        set(&mut old, 83, 0x4000);
        assert_eq!(parse_identify(&old), Err(IdentifyError::NoLba48));
        // Feature words that are not marked valid are not believed.
        set(&mut old, 83, 0xFFFF);
        assert_eq!(parse_identify(&old), Err(IdentifyError::NoLba48));

        assert_eq!(parse_identify(&identify_block("EMPTY", 0)), Err(IdentifyError::NoCapacity));
    }

    #[test]
    fn the_sectors_of_a_disk_are_as_long_as_it_says() {
        let sectors = |words: &[(usize, u16)]| {
            let mut data = identify_block("DISK", 1000);
            for &(index, value) in words {
                data[index * 2..index * 2 + 2].copy_from_slice(&value.to_le_bytes());
            }
            let identity = parse_identify(&data).unwrap();
            assert_eq!(identity.sectors, 1000);
            identity.sector_bytes
        };
        // A disk that takes requests in sectors of 4096 bytes only.
        assert_eq!(sectors(&[(106, 0x4000 | 1 << 13 | 1 << 12 | 3), (117, 2048)]), 4096);
        // One that has such sectors on the medium and takes requests in small ones,
        // as nearly every disk of today does.
        assert_eq!(sectors(&[(106, 0x4000 | 1 << 13 | 3)]), 512);
        // The length does not count if the word that announces it is not valid.
        assert_eq!(sectors(&[(106, 1 << 12), (117, 2048)]), 512);
        assert_eq!(sectors(&[(106, 0xFFFF), (117, 2048)]), 512);
        // Whatever it says is handed on, whether there can be such sectors or not.
        assert_eq!(sectors(&[(106, 0x4000 | 1 << 12), (117, 260)]), 520);
        assert_eq!(sectors(&[(106, 0x4000 | 1 << 12)]), 0);
        assert_eq!(sectors(&[(106, 0x4000 | 1 << 12), (117, 0xFFFF), (118, 0xFFFF)]), u32::MAX);
    }
}
