//! What is on a partition, or on a disk that is one volume from its first
//! sector on: told from the marks that file systems leave in fixed places.
//!
//! This is for finding what can be opened, and for the words the user sees.
//! Nothing is judged: a volume that is named here may still be damaged, and
//! whoever opens it finds out.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;
use core::ops::Range;

use duffos_lang::{Plain, Said, said};

use crate::{FsError, VolumeKind};
use crate::block::{BlockDevice, BlockError, SECTOR_SIZE, is_sector_size, units_in};
use crate::bytes::u16_at;
use crate::fat32::bpb::{self, Geometry};
use crate::memory::zeros;
use crate::swap;

/// What [`look`] can tell apart.
///
/// The numbers are what programs get to see, so they stay as they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Content {
    /// Something without any mark that is known here.
    Unknown = 0,
    /// Nothing: zeros wherever something would have to be.
    Empty = 1,
    Fat32 = 2,
    /// DuffFS, the file system of DuffOS.
    Duff = 3,
    /// A volume that DuffOS has encrypted.
    Encrypted = 4,
    /// FAT12 or FAT16, the smaller relatives of FAT32.
    Fat16 = 5,
    ExFat = 6,
    Ntfs = 7,
    /// A volume that Windows has encrypted.
    BitLocker = 8,
    /// ext2, ext3 or ext4.
    Ext = 9,
    /// A volume that Linux has encrypted.
    Luks = 10,
    /// Room for memory that was moved out, of Linux or of DuffOS.
    Swap = 11,
}

impl Content {
    /// Whether it is a volume of another system, whose format has a name that people know.
    pub fn is_foreign(self) -> bool {
        matches!(
            self,
            Content::Fat16 | Content::ExFat | Content::Ntfs | Content::BitLocker | Content::Ext | Content::Luks
        )
    }

    /// What people call the format of such a volume, for a list with a heading that says so.
    pub fn format_in_words(self) -> Said {
        match self {
            Content::Encrypted => said!("{format}, with a password", format = Plain(Content::Duff)),
            Content::Unknown => said!("Unknown"),
            Content::Empty => said!("None"),
            known => Said::of(&Plain(known)),
        }
    }
}

impl fmt::Display for Content {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Content::Unknown => "unknown contents",
            Content::Empty => "empty",
            Content::Fat32 => "FAT32",
            Content::Duff => "DuffFS",
            Content::Encrypted => "encrypted by DuffOS",
            Content::Fat16 => "FAT16",
            Content::ExFat => "exFAT",
            Content::Ntfs => "NTFS",
            Content::BitLocker => "BitLocker",
            Content::Ext => "ext4",
            Content::Luks => "LUKS",
            Content::Swap => "swap",
        })
    }
}

/// How much of the beginning is looked at where no mark is found, to tell an empty
/// place from one that is not (some file systems leave the first 64 KiB alone).
const HEAD_SECTORS: u64 = 128 * 1024 / SECTOR_SIZE as u64;
/// How much of it is read at once: so little that nobody has to ask whether there is
/// memory for it. Every mark known here lies in the first of these pieces.
const PIECE_SECTORS: u64 = 4096 / SECTOR_SIZE as u64;
/// Where the superblock of DuffFS has its mark, in both of its copies: the
/// first and the last block of the volume.
const DUFF_MARK: &[u8] = b"DUFFFS01";
const DUFF_MARK_OFFSET: usize = 4;
/// The mark of an encrypted volume. It has two copies as well, in the same places.
const ENCRYPTED_MARK: &[u8] = b"DUFFLOCK";
/// What DuffOS keeps a second copy of is in the last whole one of these: 4096 bytes.
const LAST_BLOCK_SECTORS: u64 = 8;
/// Where the number and the name of the volume are in it.
const ENCRYPTED_ID: Range<usize> = 16..32;
const ENCRYPTED_LABEL: Range<usize> = 64..128;
/// What a stick that BitLocker has encrypted carries inside a boot sector
/// that is otherwise one of FAT32: the volume with the program that asks for
/// the password on older systems. Written to as FAT32 it would be destroyed.
const BITLOCKER_TO_GO: [u8; 16] =
    [0x3B, 0xD6, 0x67, 0x49, 0x29, 0x2E, 0xD8, 0x4A, 0x83, 0x99, 0xF6, 0xA3, 0x39, 0xE3, 0xD0, 0x01];
const BITLOCKER_TO_GO_OFFSET: usize = 424;
/// The sector of a FAT32 volume, counted in its own sectors, that holds the
/// copy of the boot sector.
const FAT32_COPY: u64 = 6;
/// The same of an exFAT volume with the usual sectors of 512 bytes.
const EXFAT_COPY: u64 = 12;

/// Says what is on `device`. Fails only if the device does.
///
/// A volume whose first sector is gone is still found by the copy it keeps
/// of it. Such a copy can also be what an older volume has left where there
/// is something else now that has no mark known here, so whoever puts the
/// first sector back in its place has to look at more than the copy.
///
/// A place that the disk cannot read is one without a mark: that is what the
/// second copies are for. It is an error only if nothing is found. Then nobody
/// knows what is there, and least of all that it is nothing.
pub fn look<D: BlockDevice>(device: &mut D) -> Result<Content, BlockError> {
    let device = &mut Readable { device, failed: None };
    let sectors = device.sector_count();
    let mut head = Head::read(device)?;
    if let Some(content) = by_mark(head.piece(), sectors) {
        return Ok(content);
    }

    // The second copies.
    if copy_of_fat32(device)?.is_some() {
        return Ok(Content::Fat32);
    }
    let mut sector = [0u8; SECTOR_SIZE];
    // Whoever makes such a volume does not touch what DuffOS has in the last block. If the first
    // sector cannot be read, nothing else says that this is older.
    if device.failed.is_some() {
        if sector_at(device, EXFAT_COPY)?.is_some_and(|copy| by_mark(&copy, sectors) == Some(Content::ExFat)) {
            return Ok(Content::ExFat);
        }
        // The copy of NTFS is in the very last sector. Where that is part of the last block, DuffOS
        // writes over it along with the block, so whatever is still there came later.
        if sectors > 0 && sectors.is_multiple_of(LAST_BLOCK_SECTORS) {
            device.read(sectors - 1, &mut sector)?;
            if by_mark(&sector, sectors) == Some(Content::Ntfs) {
                return Ok(Content::Ntfs);
            }
        }
    }
    if let Some(last_block) = last_block(sectors) {
        device.read(last_block, &mut sector)?;
        if sector.starts_with(ENCRYPTED_MARK) {
            return Ok(Content::Encrypted);
        }
        if has(&sector, DUFF_MARK_OFFSET, DUFF_MARK) {
            return Ok(Content::Duff);
        }
    }
    let mut is_empty = sector.iter().all(|&byte| byte == 0);
    while is_empty && device.failed.is_none() && !head.piece().is_empty() {
        is_empty = head.piece().iter().all(|&byte| byte == 0);
        head.go_on(device)?;
    }
    if let Some(error) = device.failed {
        return Err(error);
    }
    Ok(if is_empty { Content::Empty } else { Content::Unknown })
}

/// Where the second copies are that DuffOS makes, if there is room for one.
fn last_block(sectors: u64) -> Option<u64> {
    (sectors / LAST_BLOCK_SECTORS).checked_sub(1).map(|block| block * LAST_BLOCK_SECTORS)
}

/// A device with zeros wherever it cannot read what is there. Any other error is about the
/// device and not about the place.
struct Readable<'a, D> {
    device: &'a mut D,
    /// What it has said if there was such a place.
    failed: Option<BlockError>,
}

impl<D: BlockDevice> BlockDevice for Readable<'_, D> {
    fn sector_count(&self) -> u64 {
        self.device.sector_count()
    }

    fn native_sector_bytes(&self) -> u32 {
        self.device.native_sector_bytes()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        match self.device.read(lba, buffer) {
            Err(BlockError::DeviceError) => {}
            result => return result,
        }
        // The disk refuses all of it for one sector that is bad. The marks are not all in the
        // same one. It may also be able to all of a sudden: then nothing is missing.
        let each = self.native_sector_bytes() as usize;
        let is_one = buffer.len() <= each;
        for (sector, place) in buffer.chunks_mut(each).zip((lba..).step_by(each / SECTOR_SIZE)) {
            let read = if is_one { Err(BlockError::DeviceError) } else { self.device.read(place, sector) };
            match read {
                Ok(()) => {}
                Err(error @ BlockError::DeviceError) => {
                    self.failed = Some(error);
                    sector.fill(0);
                }
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        self.device.write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.device.flush()
    }
}

/// The beginning of a device, piece by piece.
struct Head {
    at: u64,
    bytes: Vec<u8>,
}

impl Head {
    /// Reads the first piece.
    fn read<D: BlockDevice>(device: &mut D) -> Result<Self, BlockError> {
        let mut head = Self { at: 0, bytes: vec![0; PIECE_SECTORS as usize * SECTOR_SIZE] };
        head.fill(device)?;
        Ok(head)
    }

    /// The piece that was read last; nothing behind the last one.
    fn piece(&self) -> &[u8] {
        &self.bytes
    }

    fn go_on<D: BlockDevice>(&mut self, device: &mut D) -> Result<(), BlockError> {
        self.at += PIECE_SECTORS;
        self.fill(device)
    }

    fn fill<D: BlockDevice>(&mut self, device: &mut D) -> Result<(), BlockError> {
        let end = device.sector_count().min(HEAD_SECTORS);
        self.bytes.truncate(end.saturating_sub(self.at).min(PIECE_SECTORS) as usize * SECTOR_SIZE);
        if self.bytes.is_empty() { Ok(()) } else { device.read(self.at, &mut self.bytes) }
    }
}

/// What an encrypted volume is called and the number it was given when it was made: both stand in
/// front of what is encrypted, where the password is asked for. `None` if that cannot be read.
pub(crate) fn label_and_id_of_encrypted<D: BlockDevice>(device: &mut D) -> Option<(String, [u8; 16])> {
    let copies = [Some(0), last_block(device.sector_count())];
    copies.into_iter().flatten().find_map(|place| {
        let mut sector = [0u8; SECTOR_SIZE];
        device.read(place, &mut sector).ok()?;
        let label = sector.starts_with(ENCRYPTED_MARK).then(|| &sector[ENCRYPTED_LABEL])?;
        let end = label.iter().position(|&byte| byte == 0).unwrap_or(label.len());
        let id = sector[ENCRYPTED_ID].try_into().ok()?;
        Some((String::from_utf8_lossy(&label[..end]).into_owned(), id))
    })
}

/// Whether the first sector alone says that a volume begins there. If it does not, or cannot be
/// read, what [`look`] has found it by is further back, and may be older than the first sector.
pub(crate) fn is_first_sector_marked<D: BlockDevice>(device: &mut D) -> Result<bool, BlockError> {
    let mut first = [0u8; SECTOR_SIZE];
    Readable { device, failed: None }.read(0, &mut first)?;
    Ok(by_mark(&first, device.sector_count()).is_some())
}

/// Says which of the file systems of DuffOS the volume on `device` is to be
/// opened with. What is there counts; `declared`, which the type of the
/// partition says, only where nothing can be made out: then the one that
/// should be there says best what is wrong.
///
/// A volume that is declared to be FAT32 is not taken for DuffFS because of the
/// copy at its end alone. That can be what an older volume has left. If the
/// boot sectors are damaged as well, somebody may still save what is there, but
/// not from a volume that was repaired as if it were DuffFS.
pub fn kind_to_open<D: BlockDevice>(device: &mut D, declared: VolumeKind) -> VolumeKind {
    match look(device) {
        Ok(Content::Fat32) => VolumeKind::Fat32,
        Ok(Content::Duff) if declared == VolumeKind::Fat32 => {
            let mut first = [0u8; SECTOR_SIZE];
            match device.read(0, &mut first) {
                Ok(()) if has(&first, DUFF_MARK_OFFSET, DUFF_MARK) => VolumeKind::Duff,
                _ => VolumeKind::Fat32,
            }
        }
        Ok(Content::Duff) => VolumeKind::Duff,
        _ => declared,
    }
}

/// Whether `mark` stands at `offset`.
fn has(bytes: &[u8], offset: usize, mark: &[u8]) -> bool {
    bytes.get(offset..).is_some_and(|rest| rest.starts_with(mark))
}

/// What the marks at the beginning say; `None` if there are none.
fn by_mark(head: &[u8], sectors: u64) -> Option<Content> {
    if head.is_empty() {
        return None;
    }
    // The name of the system in a boot sector, where some file systems have
    // their own name. They come first: the rest of the sector looks like FAT.
    let name = &head[3..11];
    if name == b"NTFS    " {
        return Some(Content::Ntfs);
    }
    if name == b"EXFAT   " {
        return Some(Content::ExFat);
    }
    if name == b"-FVE-FS-" || has(head, BITLOCKER_TO_GO_OFFSET, &BITLOCKER_TO_GO) {
        return Some(Content::BitLocker);
    }
    if head.starts_with(ENCRYPTED_MARK) {
        return Some(Content::Encrypted);
    }
    if has(head, DUFF_MARK_OFFSET, DUFF_MARK) {
        return Some(Content::Duff);
    }
    if head.starts_with(b"LUKS\xBA\xBE") {
        return Some(Content::Luks);
    }
    // A volume that cannot be mounted, because its numbers do not fit
    // together, is one of FAT32 all the same.
    if matches!(head.first_chunk().map(|boot| bpb::parse(boot, sectors)), Some(Ok(_) | Err(FsError::Corrupt(_)))) {
        return Some(Content::Fat32);
    }
    if is_fat16(head) {
        return Some(Content::Fat16);
    }
    // The superblock of ext begins at byte 1024, its mark 56 bytes further.
    if has(head, 1080, &[0x53, 0xEF]) {
        return Some(Content::Ext);
    }
    // Linux writes its mark at the end of the first page.
    if has(head, 4086, b"SWAPSPACE2") || head.starts_with(swap::MARK_OF_ANY) {
        return Some(Content::Swap);
    }
    None
}

/// Reads one of the first sectors; `None` if there is no such sector, or it is further
/// back than anything is looked for.
fn sector_at<D: BlockDevice>(device: &mut D, index: u64) -> Result<Option<[u8; SECTOR_SIZE]>, BlockError> {
    if index >= device.sector_count().min(HEAD_SECTORS) {
        return Ok(None);
    }
    let mut sector = [0; SECTOR_SIZE];
    device.read(index, &mut sector)?;
    Ok(Some(sector))
}

/// Reads the copy that a FAT32 volume keeps of its boot sector: the whole
/// sector, as large as those of the volume are, and what it says. `None` if
/// there is none that counts, or if the first sector has the mark of something
/// else: then the copy is what an older volume has left.
///
/// For whoever opens a volume whose boot sector is damaged. That the copy
/// belongs to the volume that is there now has to be seen from more than this.
pub(crate) fn read_copy_of_fat32<D: BlockDevice>(device: &mut D) -> Result<Option<(Vec<u8>, Geometry)>, FsError> {
    let head = Head::read(device)?;
    if by_mark(head.piece(), device.sector_count()).is_some_and(|content| content != Content::Fat32) {
        return Ok(None);
    }
    let Some(geometry) = copy_of_fat32(device)? else {
        return Ok(None);
    };
    let mut sector = zeros(geometry.sector_bytes as usize)?;
    device.read(FAT32_COPY * units_in(geometry.sector_bytes), &mut sector)?;
    Ok(Some((sector, geometry)))
}

/// What the copy of the boot sector of a FAT32 volume says, whatever sectors
/// the volume has. It only counts if the sector behind the first one is still
/// that of such a volume: what makes something else out of a partition writes
/// over that one too.
fn copy_of_fat32<D: BlockDevice>(device: &mut D) -> Result<Option<Geometry>, BlockError> {
    let sectors = device.sector_count();
    for sector_bytes in [512, 1024, 2048, 4096] {
        let copy = sector_at(device, FAT32_COPY * units_in(sector_bytes))?;
        let geometry = copy.and_then(|copy| bpb::parse(&copy, sectors).ok());
        let Some(geometry) = geometry.filter(|geometry| geometry.sector_bytes == sector_bytes) else { continue };
        let Some(info) = geometry.fs_info_sector else { continue };
        if sector_at(device, info)?.is_some_and(|info| bpb::parse_fs_info(&info, &geometry).is_some()) {
            return Ok(Some(geometry));
        }
    }
    Ok(None)
}

/// Whether the first sector is the boot sector of a FAT12 or FAT16 volume.
/// Unlike FAT32 they have a root folder of a fixed size and say the size of
/// the FAT in 16 bits.
fn is_fat16(head: &[u8]) -> bool {
    head[510..512] == [0x55, 0xAA]
        && is_sector_size(u16_at(head, 11) as u32)
        && head[13].is_power_of_two()
        && u16_at(head, 14) != 0
        && (1..=4).contains(&head[16])
        && u16_at(head, 17) != 0
        && u16_at(head, 22) != 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::{MemoryDisk, Partition, Whole};

    const SECTORS: u64 = 20_000;

    fn with(sectors: u64, marks: &[(usize, &[u8])]) -> MemoryDisk {
        let mut disk = MemoryDisk::new(sectors);
        for &(offset, mark) in marks {
            disk.as_mut_slice()[offset..offset + mark.len()].copy_from_slice(mark);
        }
        disk
    }

    fn seen(marks: &[(usize, &[u8])]) -> Content {
        look(&mut with(SECTORS, marks)).unwrap()
    }

    /// The first sector of a FAT16 volume as `mkfs.fat` writes it.
    fn fat16() -> [u8; SECTOR_SIZE] {
        let mut sector = [0u8; SECTOR_SIZE];
        sector[..3].copy_from_slice(&[0xEB, 0x3C, 0x90]);
        sector[3..11].copy_from_slice(b"mkfs.fat");
        sector[11..13].copy_from_slice(&512u16.to_le_bytes());
        sector[13] = 4;
        sector[14..16].copy_from_slice(&4u16.to_le_bytes());
        sector[16] = 2;
        sector[17..19].copy_from_slice(&512u16.to_le_bytes());
        sector[19..21].copy_from_slice(&(SECTORS as u16).to_le_bytes());
        sector[21] = 0xF8;
        sector[22..24].copy_from_slice(&20u16.to_le_bytes());
        sector[510..].copy_from_slice(&[0x55, 0xAA]);
        sector
    }

    #[test]
    fn known_marks() {
        let fat32 = bpb::tests::boot_sector(SECTORS as u32, 1);
        assert_eq!(seen(&[(0, &fat32)]), Content::Fat32);
        assert_eq!(seen(&[(0, &fat16())]), Content::Fat16);
        assert_eq!(seen(&[(3, b"NTFS    "), (510, &[0x55, 0xAA])]), Content::Ntfs);
        assert_eq!(seen(&[(3, b"EXFAT   "), (510, &[0x55, 0xAA])]), Content::ExFat);
        assert_eq!(seen(&[(3, b"-FVE-FS-"), (510, &[0x55, 0xAA])]), Content::BitLocker);
        assert_eq!(seen(&[(1080, &[0x53, 0xEF])]), Content::Ext);
        assert_eq!(seen(&[(0, b"LUKS\xBA\xBE\0\x02")]), Content::Luks);
        assert_eq!(seen(&[(4086, b"SWAPSPACE2")]), Content::Swap);
        assert_eq!(seen(&[(0, b"DuffOS swap 1")]), Content::Swap);
        assert_eq!(seen(&[(0, b"DUFFLOCK\x01")]), Content::Encrypted);
        assert_eq!(seen(&[(4, b"DUFFFS01")]), Content::Duff);
    }

    #[test]
    fn the_cover_of_an_encrypted_stick_is_not_taken_for_fat32() {
        let fat32 = bpb::tests::boot_sector(SECTORS as u32, 1);
        assert_eq!(seen(&[(0, &fat32), (424, &BITLOCKER_TO_GO)]), Content::BitLocker);
    }

    #[test]
    fn a_volume_is_found_by_its_second_copy() {
        for (sector_bytes, units) in [(512u16, 1u64), (1024, 2), (2048, 4), (4096, 8)] {
            let mut boot = bpb::tests::boot_sector((SECTORS / units) as u32, 1);
            boot[11..13].copy_from_slice(&sector_bytes.to_le_bytes());
            let info = (sector_bytes as usize, &bpb::new_fs_info(u32::MAX, u32::MAX)[..]);
            let place = 6 * sector_bytes as usize;
            assert_eq!(seen(&[info, (place, &boot)]), Content::Fat32, "{sector_bytes}");
            // The same sector where a volume with other sectors has its copy
            // is something that was left over, and so is one with something
            // else in front of it.
            assert_eq!(seen(&[info, (place * 2, &boot)]), Content::Unknown, "{sector_bytes}");
            assert_eq!(seen(&[(512, b"LABELONE"), (place, &boot)]), Content::Unknown, "{sector_bytes}");
        }
        // The last whole block of 4096 bytes: the partition has 20,000
        // sectors, which are 2,500 blocks.
        for (offset, mark, content) in [(4, &b"DUFFFS01"[..], Content::Duff), (0, b"DUFFLOCK\x01", Content::Encrypted)] {
            assert_eq!(seen(&[(2499 * 4096 + offset, mark)]), content);
            assert_eq!(look(&mut with(20_007, &[(2499 * 4096 + offset, mark)])), Ok(content));
            // Whoever has made something else of the partition may have left it there.
            assert_eq!(seen(&[(3, b"NTFS    "), (2499 * 4096 + offset, mark)]), Content::Ntfs);
        }
    }

    #[test]
    fn what_is_there_says_how_to_open_it() {
        use VolumeKind::{Duff, Fat32};
        let kind = |marks: &[(usize, &[u8])], declared| kind_to_open(&mut with(SECTORS, marks), declared);
        let fat32 = bpb::tests::boot_sector(SECTORS as u32, 1);
        let copy = 2499 * 4096 + 4;
        for declared in [Fat32, Duff] {
            assert_eq!(kind(&[(0, &fat32)], declared), Fat32);
            assert_eq!(kind(&[(0, &fat32), (copy, b"DUFFFS01")], declared), Fat32);
            assert_eq!(kind(&[(4, b"DUFFFS01")], declared), Duff);
            assert_eq!(kind(&[(copy, b"DUFFFS01")], declared), declared);
            assert_eq!(kind(&[(3, b"NTFS    ")], declared), declared);
            assert_eq!(kind(&[], declared), declared);
        }
    }

    #[test]
    fn a_volume_whose_numbers_do_not_fit_is_named_all_the_same() {
        let too_large = bpb::tests::boot_sector(SECTORS as u32 + 1, 1);
        assert_eq!(seen(&[(0, &too_large)]), Content::Fat32);
    }

    #[test]
    fn empty_is_not_the_same_as_unknown() {
        assert_eq!(seen(&[]), Content::Empty);
        assert_eq!(seen(&[(0, &[1])]), Content::Unknown);
        // Where btrfs has its first mark, after 64 KiB of nothing.
        assert_eq!(seen(&[(65_600, b"_BHRfS_M")]), Content::Unknown);
        // The first sector of a disk with a partition table.
        assert_eq!(seen(&[(450, &[0x0C]), (510, &[0x55, 0xAA])]), Content::Unknown);
        for sectors in [0, 1, 2, 7, 8, 9, 255, 256, 257, 1024, 1025] {
            assert_eq!(look(&mut MemoryDisk::new(sectors)), Ok(Content::Empty), "{sectors} sectors");
            // Nothing but ones: no panic, whatever the size.
            let noise = vec![0xFF; sectors as usize * SECTOR_SIZE];
            let expected = if sectors == 0 { Content::Empty } else { Content::Unknown };
            assert_eq!(look(&mut MemoryDisk::from_vec(noise)), Ok(expected), "{sectors} sectors");
        }
    }

    #[test]
    fn looks_through_large_sectors_and_partitions() {
        let disk = with(SECTORS, &[(3 * 512 + 1080, &[0x53, 0xEF])]).with_sectors_of(4096);
        let mut partition = Partition::new(Whole::new(disk).unwrap(), 3, 1000).unwrap();
        assert_eq!(look(&mut partition), Ok(Content::Ext));
    }

    #[test]
    fn a_disk_that_fails_is_not_an_empty_one() {
        let mut disk = MemoryDisk::new(SECTORS);
        disk.fail_with = Some(BlockError::DeviceError);
        assert_eq!(look(&mut disk), Err(BlockError::DeviceError));
    }

    /// Looks at a disk that cannot read some of its sectors.
    fn seen_on_a_worn(marks: &[(usize, &[u8])], unreadable: &[u64]) -> Result<Content, BlockError> {
        look(&mut Worn { disk: with(SECTORS, marks), unreadable: unreadable.to_vec() })
    }

    #[test]
    fn what_cannot_be_read_does_not_hide_what_can() {
        let fat32 = bpb::tests::boot_sector(SECTORS as u32, 1);
        let info = bpb::new_fs_info(u32::MAX, u32::MAX);
        let end = 2499 * 4096;
        // The first sector alone, all of the first 4096 bytes, or anything behind that.
        let places: [&[u64]; 4] = [&[0], &[0, 1, 2, 3, 4, 5, 6, 7], &[3], &[8, 100, 255]];
        for unreadable in places {
            for (offset, mark, content) in [(4, &b"DUFFFS01"[..], Content::Duff), (0, b"DUFFLOCK\x01", Content::Encrypted)] {
                let marks = [(offset, mark), (end + offset, mark)];
                assert_eq!(seen_on_a_worn(&marks, unreadable), Ok(content), "{unreadable:?}");
            }
        }
        // The copy of FAT32 is among them.
        let marks: [(usize, &[u8]); 3] = [(0, &fat32), (512, &info), (6 * 512, &fat32)];
        assert_eq!(seen_on_a_worn(&marks, &[0]), Ok(Content::Fat32));
        // What has no second copy is known by its first sector, as long as that one is there.
        assert_eq!(seen_on_a_worn(&[(3, b"NTFS    ")], &[7]), Ok(Content::Ntfs));
        assert_eq!(seen_on_a_worn(&[(3, b"NTFS    ")], &[0]), Err(BlockError::DeviceError));
    }

    /// A volume that was made over one of DuffOS, and has left its last block alone, is not taken
    /// for the older one.
    #[test]
    fn what_was_made_over_it_counts_also_if_the_first_sector_cannot_be_read() {
        for (offset, mark, content) in [
            (1080, &[0x53, 0xEF][..], Content::Ext),
            (4086, b"SWAPSPACE2", Content::Swap),
            (12 * 512 + 3, b"EXFAT   ", Content::ExFat),
        ] {
            for older in [&b"DUFFFS01"[..], b"DUFFLOCK\x01"] {
                let end = 2499 * 4096 + if older.starts_with(b"DUFFFS") { 4 } else { 0 };
                assert_eq!(seen_on_a_worn(&[(offset, mark), (end, older)], &[0]), Ok(content));
            }
        }
        // As long as it can be read, it says itself what is there.
        let old_copy = [(4, &b"DUFFFS01"[..]), (12 * 512 + 3, b"EXFAT   ")];
        assert_eq!(seen(&old_copy), Content::Duff);
    }

    /// NTFS has its copy in the last sector, which is the end of the last block. Behind that block
    /// it says nothing: nobody has to have written there since.
    #[test]
    fn the_copy_of_ntfs_counts_if_the_first_sector_cannot_be_read() {
        let (end, ntfs) = (2499 * 4096, &b"NTFS    "[..]);
        for (offset, older, content) in [(4, &b"DUFFFS01"[..], Content::Duff), (0, b"DUFFLOCK\x01", Content::Encrypted)] {
            let marks = [(end + offset, older), (end + 7 * 512 + 3, ntfs)];
            for unreadable in [&[0][..], &[0, 1, 2, 3, 4, 5, 6, 7]] {
                assert_eq!(seen_on_a_worn(&marks, unreadable), Ok(Content::Ntfs));
            }
            let marks = [(end + offset, older), (end + 8 * 512 + 3, ntfs)];
            let mut disk = Worn { disk: with(SECTORS + 1, &marks), unreadable: vec![0] };
            assert_eq!(look(&mut disk), Ok(content));
        }
    }

    /// A disk that refuses the first request and then does what it is told.
    #[test]
    fn a_disk_that_reads_in_the_end_hides_nothing() {
        struct Slow(MemoryDisk, bool);
        impl BlockDevice for Slow {
            fn sector_count(&self) -> u64 {
                self.0.sector_count()
            }

            fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
                if core::mem::replace(&mut self.1, false) { Err(BlockError::DeviceError) } else { self.0.read(lba, buffer) }
            }

            fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
                self.0.write(lba, data)
            }

            fn flush(&mut self) -> Result<(), BlockError> {
                self.0.flush()
            }
        }
        assert_eq!(look(&mut Slow(with(SECTORS, &[]), true)), Ok(Content::Empty));
        assert_eq!(look(&mut Slow(with(SECTORS, &[(5000, &[1])]), true)), Ok(Content::Unknown));
        assert_eq!(look(&mut Slow(with(SECTORS, &[(3, b"NTFS    ")]), true)), Ok(Content::Ntfs));
    }

    #[test]
    fn what_cannot_be_read_is_not_empty() {
        let last = SECTORS - 8;
        for unreadable in [0, 7, 8, 255, last] {
            assert_eq!(seen_on_a_worn(&[], &[unreadable]), Err(BlockError::DeviceError), "{unreadable}");
        }
        // Nor does anybody say that nothing is known there. Somebody would format it.
        assert_eq!(seen_on_a_worn(&[(16 * 512, &[1])], &[last]), Err(BlockError::DeviceError));
        // Nobody looks at these.
        assert_eq!(seen_on_a_worn(&[], &[256, last - 1]), Ok(Content::Empty));
    }

    /// A disk that cannot read these sectors.
    struct Worn {
        disk: MemoryDisk,
        unreadable: Vec<u64>,
    }

    impl BlockDevice for Worn {
        fn sector_count(&self) -> u64 {
            self.disk.sector_count()
        }

        fn native_sector_bytes(&self) -> u32 {
            self.disk.native_sector_bytes()
        }

        fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
            let asked = lba..lba + (buffer.len() / SECTOR_SIZE) as u64;
            if self.unreadable.iter().any(|sector| asked.contains(sector)) {
                return Err(BlockError::DeviceError);
            }
            self.disk.read(lba, buffer)
        }

        fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
            self.disk.write(lba, data)
        }

        fn flush(&mut self) -> Result<(), BlockError> {
            self.disk.flush()
        }
    }

    #[test]
    fn garbled_boot_sectors_do_no_harm() {
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut boots = [bpb::tests::boot_sector(SECTORS as u32, 1), fat16()];
        for _ in 0..20_000 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let sector = &mut boots[(seed >> 60) as usize % 2];
            let place = (seed >> 8) as usize % 90;
            let old = std::mem::replace(&mut sector[place], (seed >> 32) as u8);
            by_mark(&sector[..], SECTORS);
            sector[place] = old;
        }
    }
}
