//! The FAT32 boot sector ("BIOS parameter block") and the FSInfo sector.

use crate::FsError;
use crate::block::{SECTOR_SIZE, is_sector_size, units_in};
use crate::bytes::{put_u16, put_u32, u16_at, u32_at};

/// Offset of the volume state byte in the boot sector. Bit 0 set means the
/// volume was not cleanly unmounted. Linux and DuffOS note it here. The
/// specification, and Windows with it, has two bits in the FAT for that
/// ([`says_open`]): whoever wants to know looks at both.
pub const STATE_OFFSET: usize = 0x41;
/// "Volume is dirty" bit of the state byte.
pub const STATE_DIRTY: u8 = 0x01;
/// Flag beside it: a repair of the volume was begun. Other systems take it for the wish
/// that somebody looks at the volume thoroughly, which is right as well.
pub const STATE_IN_REPAIR: u8 = 0x02;

/// Offset of the field that says which of the FATs count, and in it the bit
/// that says that only one does, whose number is in the lowest four bits.
const FLAGS_OFFSET: usize = 40;
const FLAG_ONE_FAT: u16 = 0x80;
const FLAGS_FAT: u16 = 0x0F;

/// Largest number of data clusters a FAT32 volume can have.
pub const MAX_CLUSTERS: u64 = 0x0FFF_FFF5;

/// Where everything is on a FAT32 volume. The sectors here are the units of
/// 512 bytes that the whole crate counts in; a volume with larger ones is
/// converted once, when its boot sector is read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Geometry {
    /// The size of the sectors the volume itself counts in.
    pub sector_bytes: u32,
    pub sectors_per_cluster: u32,
    /// First sector of the first FAT.
    pub fat_start: u64,
    /// Sectors per FAT.
    pub fat_sectors: u64,
    /// Number of FAT copies.
    pub fat_count: u32,
    /// `Some(n)` if only FAT `n` is kept up to date; `None` if all copies
    /// mirror each other (the normal case).
    pub active_fat: Option<u32>,
    /// First sector of the data area, i.e. of cluster 2.
    pub data_start: u64,
    /// Number of data clusters. Valid cluster numbers are `2..cluster_count + 2`.
    pub cluster_count: u32,
    pub root_cluster: u32,
    /// Sector of the FSInfo structure, if the volume has one.
    pub fs_info_sector: Option<u64>,
    pub total_sectors: u64,
    /// Volume label as stored in the boot sector.
    pub label: [u8; 11],
    /// Whether the volume was already marked dirty when it was read.
    pub dirty: bool,
    /// Whether a repair of it was begun and not finished.
    pub in_repair: bool,
}

impl Geometry {
    /// Bytes per cluster.
    pub fn cluster_bytes(&self) -> usize {
        self.sectors_per_cluster as usize * SECTOR_SIZE
    }

    /// One past the highest valid cluster number.
    pub fn cluster_limit(&self) -> u32 {
        self.cluster_count + 2
    }

    /// Whether everything is in the same places as on a volume with the other
    /// geometry. The rest changes while a volume is used: its name, the mark
    /// that it is in use, and which of its FATs count.
    pub fn has_places_of(&self, other: &Self) -> bool {
        let same = Self {
            label: other.label,
            dirty: other.dirty,
            in_repair: other.in_repair,
            active_fat: other.active_fat,
            ..self.clone()
        };
        same == *other
    }

    /// Byte offset of a data cluster from the start of the volume.
    pub fn cluster_offset(&self, cluster: u32) -> u64 {
        (self.data_start + (cluster as u64 - 2) * self.sectors_per_cluster as u64) * SECTOR_SIZE as u64
    }
}

/// The number that whoever made the volume has put into its boot sector, to tell it from others.
/// Some leave zeros there, or say that the field is not used, and some put the same number into
/// every one: that is no better than none.
pub fn serial(sector: &[u8; SECTOR_SIZE]) -> Option<u32> {
    const OF_EVERY_ONE: u32 = 0x1234_5678;
    let is_there = matches!(sector[66], 0x28 | 0x29);
    is_there.then(|| u32_at(sector, 67)).filter(|&serial| !matches!(serial, 0 | OF_EVERY_ONE))
}

/// Validates a boot sector and derives the volume geometry from it.
/// `device_sectors` is the size of the partition that holds the volume.
///
/// Everything a boot sector says is in its first 512 bytes, however large
/// the sectors of the volume are.
pub fn parse(sector: &[u8; SECTOR_SIZE], device_sectors: u64) -> Result<Geometry, FsError> {
    if sector[510] != 0x55 || sector[511] != 0xAA {
        return Err(FsError::Unsupported("no boot sector signature"));
    }
    let sector_bytes = u16_at(sector, 11) as u32;
    if !is_sector_size(sector_bytes) {
        return Err(FsError::Unsupported("invalid sector size"));
    }
    // From here on everything that counts sectors is made to count units.
    let units = units_in(sector_bytes);
    let sectors_per_cluster = sector[13] as u32;
    if !sectors_per_cluster.is_power_of_two() || sectors_per_cluster > 128 {
        return Err(FsError::Unsupported("invalid cluster size"));
    }
    let sectors_per_cluster = sectors_per_cluster * units as u32;
    let reserved_sectors = u16_at(sector, 14) as u64 * units;
    let fat_count = sector[16] as u32;
    if reserved_sectors == 0 || fat_count == 0 || fat_count > 4 {
        return Err(FsError::Unsupported("invalid FAT layout"));
    }
    // FAT12 and FAT16 have a fixed root directory and a 16-bit FAT size.
    let fat_sectors = u32_at(sector, 36) as u64 * units;
    if u16_at(sector, 17) != 0 || u16_at(sector, 22) != 0 || fat_sectors == 0 {
        return Err(FsError::Unsupported("not a FAT32 volume"));
    }
    if u16_at(sector, 42) != 0 {
        return Err(FsError::Unsupported("unknown FAT32 version"));
    }
    let total_sectors = units
        * match u16_at(sector, 19) {
            0 => u32_at(sector, 32) as u64,
            small => small as u64,
        };
    if total_sectors > device_sectors {
        return Err(FsError::Corrupt("volume is larger than its partition"));
    }

    let data_start = reserved_sectors + fat_count as u64 * fat_sectors;
    if data_start >= total_sectors {
        return Err(FsError::Corrupt("no room for data"));
    }
    let cluster_count = (total_sectors - data_start) / sectors_per_cluster as u64;
    if cluster_count == 0 || cluster_count > MAX_CLUSTERS {
        return Err(FsError::Corrupt("invalid cluster count"));
    }
    // Every cluster needs a 4-byte entry, plus the two reserved entries.
    if fat_sectors * (SECTOR_SIZE as u64 / 4) < cluster_count + 2 {
        return Err(FsError::Corrupt("FAT is too small for the volume"));
    }
    let cluster_count = cluster_count as u32;

    let root_cluster = u32_at(sector, 44);
    if root_cluster < 2 || root_cluster >= cluster_count + 2 {
        return Err(FsError::Corrupt("root folder is outside of the volume"));
    }

    let flags = u16_at(sector, FLAGS_OFFSET);
    let active_fat = if flags & FLAG_ONE_FAT != 0 {
        let active = (flags & FLAGS_FAT) as u32;
        if active >= fat_count {
            return Err(FsError::Corrupt("active FAT does not exist"));
        }
        Some(active)
    } else {
        None
    };

    let fs_info_sector = match u16_at(sector, 48) as u64 {
        0 | 0xFFFF => None,
        info if info * units < reserved_sectors => Some(info * units),
        _ => None,
    };

    let mut label = [0u8; 11];
    label.copy_from_slice(&sector[71..82]);
    Ok(Geometry {
        sector_bytes,
        sectors_per_cluster,
        fat_start: reserved_sectors,
        fat_sectors,
        fat_count,
        active_fat,
        data_start,
        cluster_count,
        root_cluster,
        fs_info_sector,
        total_sectors,
        label,
        dirty: sector[STATE_OFFSET] & STATE_DIRTY != 0,
        in_repair: sector[STATE_OFFSET] & STATE_DIRTY != 0 && sector[STATE_OFFSET] & STATE_IN_REPAIR != 0,
    })
}

/// Makes a boot sector say what [`Geometry::active_fat`] says. The rest of the
/// field is left as it is.
pub fn set_active_fat(sector: &mut [u8], active: Option<u32>) {
    let flags = u16_at(sector, FLAGS_OFFSET);
    let rest = flags & !(FLAG_ONE_FAT | FLAGS_FAT);
    let flags = match active {
        Some(number) => rest | FLAG_ONE_FAT | number as u16 & FLAGS_FAT,
        None if flags & FLAG_ONE_FAT != 0 => rest,
        // The number means nothing then, whatever it is.
        None => flags,
    };
    put_u16(sector, FLAGS_OFFSET, flags);
}

/// Whether the first sector of a FAT begins as it has to on the volume with
/// this boot sector: two entries stand for no cluster, of which the first
/// repeats the byte that says what the volume is on, and the second is the end
/// of a chain. Two bits of that one some systems use for marks of their own.
pub fn is_start_of_fat(boot_sector: &[u8], sector: &[u8; SECTOR_SIZE]) -> bool {
    const VALUE: u32 = 0x0FFF_FFFF;
    const END: u32 = 0x03FF_FFF8;
    let media = boot_sector[21] as u32;
    u32_at(sector, 0) & VALUE == 0x0FFF_FF00 | media && u32_at(sector, 4) & END == END
}

/// Where the first sector of a FAT has its second entry, and the two bits of it that are
/// there as long as the volume was closed and its disk has not failed.
pub const SECOND_ENTRY: usize = 4;
pub const CLOSED_AND_SOUND: u32 = 0x0C00_0000;

/// Whether the first sector of a FAT says that the volume was not closed, or that its disk
/// has failed. This is how Windows notes it.
pub fn says_open(sector: &[u8; SECTOR_SIZE]) -> bool {
    u32_at(sector, SECOND_ENTRY) & CLOSED_AND_SOUND != CLOSED_AND_SOUND
}

const FS_INFO_LEAD_SIGNATURE: u32 = 0x4161_5252;
const FS_INFO_STRUCT_SIGNATURE: u32 = 0x6141_7272;
const FS_INFO_TRAIL_SIGNATURE: u32 = 0xAA55_0000;
/// Value of an FSInfo field whose content is unknown.
const FS_INFO_UNKNOWN: u32 = 0xFFFF_FFFF;

/// The hints stored in the FSInfo sector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FsInfo {
    /// Number of free clusters, if recorded.
    pub free_clusters: Option<u32>,
    /// Cluster at which to start looking for a free one, if recorded.
    pub next_free: Option<u32>,
}

fn fs_info_valid(sector: &[u8; SECTOR_SIZE]) -> bool {
    u32_at(sector, 0) == FS_INFO_LEAD_SIGNATURE
        && u32_at(sector, 484) == FS_INFO_STRUCT_SIGNATURE
        && u32_at(sector, 508) == FS_INFO_TRAIL_SIGNATURE
}

/// Reads the hints from an FSInfo sector. Values that are out of range for
/// the volume are treated as unknown; `None` if the signatures are missing.
pub fn parse_fs_info(sector: &[u8; SECTOR_SIZE], geometry: &Geometry) -> Option<FsInfo> {
    if !fs_info_valid(sector) {
        return None;
    }
    let free = u32_at(sector, 488);
    let next = u32_at(sector, 492);
    Some(FsInfo {
        free_clusters: (free != FS_INFO_UNKNOWN && free <= geometry.cluster_count).then_some(free),
        next_free: (next >= 2 && next < geometry.cluster_limit()).then_some(next),
    })
}

/// Stores new hints in an FSInfo sector. Returns `false` (and changes
/// nothing) if the sector does not carry the FSInfo signatures.
pub fn update_fs_info(sector: &mut [u8; SECTOR_SIZE], free_clusters: Option<u32>, next_free: u32) -> bool {
    if !fs_info_valid(sector) {
        return false;
    }
    sector[488..492].copy_from_slice(&free_clusters.unwrap_or(FS_INFO_UNKNOWN).to_le_bytes());
    sector[492..496].copy_from_slice(&next_free.to_le_bytes());
    true
}

/// Makes the FSInfo sector of a new volume.
pub fn new_fs_info(free_clusters: u32, next_free: u32) -> [u8; SECTOR_SIZE] {
    let mut sector = [0u8; SECTOR_SIZE];
    put_u32(&mut sector, 0, FS_INFO_LEAD_SIGNATURE);
    put_u32(&mut sector, 484, FS_INFO_STRUCT_SIGNATURE);
    put_u32(&mut sector, 488, free_clusters);
    put_u32(&mut sector, 492, next_free);
    put_u32(&mut sector, 508, FS_INFO_TRAIL_SIGNATURE);
    sector
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A boot sector describing a volume of `total` sectors with the given
    /// cluster size, two FATs and 32 reserved sectors.
    pub(crate) fn boot_sector(total: u32, sectors_per_cluster: u8) -> [u8; SECTOR_SIZE] {
        let reserved = 32u32;
        // Smallest FAT that covers the clusters remaining after the FATs.
        let mut fat_sectors = 1u32;
        loop {
            let clusters = (total - reserved - 2 * fat_sectors) / sectors_per_cluster as u32;
            if fat_sectors * 128 >= clusters + 2 {
                break;
            }
            fat_sectors += 1;
        }
        let mut sector = [0u8; SECTOR_SIZE];
        sector[11..13].copy_from_slice(&512u16.to_le_bytes());
        sector[13] = sectors_per_cluster;
        sector[14..16].copy_from_slice(&(reserved as u16).to_le_bytes());
        sector[16] = 2;
        sector[32..36].copy_from_slice(&total.to_le_bytes());
        sector[36..40].copy_from_slice(&fat_sectors.to_le_bytes());
        sector[44..48].copy_from_slice(&2u32.to_le_bytes());
        sector[48..50].copy_from_slice(&1u16.to_le_bytes());
        sector[71..82].copy_from_slice(b"TESTVOLUME ");
        sector[510] = 0x55;
        sector[511] = 0xAA;
        sector
    }

    #[test]
    fn derives_geometry() {
        let sector = boot_sector(200_000, 2);
        let geometry = parse(&sector, 200_000).unwrap();
        assert_eq!(geometry.sectors_per_cluster, 2);
        assert_eq!(geometry.cluster_bytes(), 1024);
        assert_eq!(geometry.fat_start, 32);
        assert_eq!(geometry.fat_count, 2);
        assert_eq!(geometry.active_fat, None);
        assert_eq!(geometry.data_start, 32 + 2 * geometry.fat_sectors);
        assert_eq!(geometry.cluster_count as u64, (200_000 - geometry.data_start) / 2);
        assert_eq!(geometry.root_cluster, 2);
        assert_eq!(geometry.fs_info_sector, Some(1));
        assert_eq!(&geometry.label, b"TESTVOLUME ");
        assert!(!geometry.dirty);
        assert_eq!(geometry.cluster_offset(2), geometry.data_start * 512);
        assert_eq!(geometry.cluster_offset(3), (geometry.data_start + 2) * 512);
        assert_eq!(geometry.cluster_limit(), geometry.cluster_count + 2);
    }

    #[test]
    fn larger_sectors_become_units_of_512_bytes() {
        for (sector_bytes, units) in [(1024u32, 2u64), (2048, 4), (4096, 8)] {
            // The same numbers as before, which now count larger sectors.
            let plain = parse(&boot_sector(200_000, 2), 200_000).unwrap();
            let mut sector = boot_sector(200_000, 2);
            sector[11..13].copy_from_slice(&(sector_bytes as u16).to_le_bytes());
            let geometry = parse(&sector, 200_000 * units).unwrap();
            assert_eq!(geometry.sector_bytes, sector_bytes);
            assert_eq!(geometry.sectors_per_cluster as u64, 2 * units);
            assert_eq!(geometry.cluster_bytes() as u32, 2 * sector_bytes);
            assert_eq!(geometry.fat_start, plain.fat_start * units);
            assert_eq!(geometry.fat_sectors, plain.fat_sectors * units);
            assert_eq!(geometry.data_start, plain.data_start * units);
            assert_eq!(geometry.cluster_count, plain.cluster_count);
            assert_eq!(geometry.total_sectors, 200_000 * units);
            assert_eq!(geometry.fs_info_sector, Some(units));
            // One unit less, and the volume does not fit.
            assert!(matches!(parse(&sector, 200_000 * units - 1), Err(FsError::Corrupt(_))));
            // The FSInfo sector has to lie in front of the FAT.
            sector[48..50].copy_from_slice(&32u16.to_le_bytes());
            assert_eq!(parse(&sector, 200_000 * units).unwrap().fs_info_sector, None);
        }
    }

    #[test]
    fn reads_flags() {
        let mut sector = boot_sector(200_000, 1);
        sector[STATE_OFFSET] = STATE_DIRTY;
        sector[40..42].copy_from_slice(&0x0081u16.to_le_bytes());
        sector[48..50].copy_from_slice(&0xFFFFu16.to_le_bytes());
        let geometry = parse(&sector, 300_000).unwrap();
        assert!(geometry.dirty);
        assert_eq!(geometry.active_fat, Some(1));
        assert_eq!(geometry.fs_info_sector, None);
    }

    #[test]
    fn says_which_fat_counts() {
        let mut sector = boot_sector(200_000, 1);
        sector[40..42].copy_from_slice(&0x5503u16.to_le_bytes());
        let before = sector;
        // All count, and there is nothing to change about that.
        set_active_fat(&mut sector, None);
        assert_eq!(sector, before);
        set_active_fat(&mut sector, Some(1));
        assert_eq!(u16_at(&sector, 40), 0x5581);
        assert_eq!(parse(&sector, 200_000).unwrap().active_fat, Some(1));
        set_active_fat(&mut sector, Some(0));
        assert_eq!(parse(&sector, 200_000).unwrap().active_fat, Some(0));
        set_active_fat(&mut sector, None);
        assert_eq!(u16_at(&sector, 40), 0x5500);
        assert_eq!(parse(&sector, 200_000).unwrap().active_fat, None);
    }

    #[test]
    fn the_start_of_a_fat() {
        let mut boot = boot_sector(200_000, 1);
        boot[21] = 0xF8;
        let starts = |first: u32, second: u32| {
            let mut sector = [0u8; SECTOR_SIZE];
            put_u32(&mut sector, 0, first);
            put_u32(&mut sector, 4, second);
            is_start_of_fat(&boot, &sector)
        };
        // As this driver, `mkfs.fat`, Windows and macOS write it, and with
        // the marks for a volume in use and for a disk that failed.
        for second in [0x0FFF_FFFF, 0x0FFF_FFF8, 0xFFFF_FFFF, 0x07FF_FFFF, 0x03FF_FFFF] {
            assert!(starts(0x0FFF_FFF8, second) && starts(0xFFFF_FFF8, second), "{second:#x}");
        }
        for (second, open) in [(0x0FFF_FFFF, false), (0x0FFF_FFF8, false), (0x07FF_FFFF, true), (0x0BFF_FFFF, true)] {
            let mut sector = [0u8; SECTOR_SIZE];
            put_u32(&mut sector, SECOND_ENTRY, second);
            assert_eq!(says_open(&sector), open, "{second:#x}");
        }
        assert!(!starts(0x0FFF_FFF0, 0x0FFF_FFFF), "the byte for another kind of disk");
        assert!(!starts(0, 0));
        assert!(!starts(0x0FFF_FFF8, 0), "the last cluster of a file, and one that is free");
        assert!(!starts(0x0FFF_FFF8, 0x0000_0123), "and one in the middle of a file");
    }

    #[test]
    fn rejects_what_it_cannot_use() {
        let good = boot_sector(200_000, 1);
        let reject = |change: &dyn Fn(&mut [u8; SECTOR_SIZE])| {
            let mut sector = good;
            change(&mut sector);
            parse(&sector, 200_000).unwrap_err()
        };
        assert!(matches!(reject(&|s| s[510] = 0), FsError::Unsupported(_)));
        assert!(matches!(reject(&|s| s[12] = 0), FsError::Unsupported(_)), "sectors of 0 bytes");
        assert!(matches!(reject(&|s| s[12] = 1), FsError::Unsupported(_)), "sectors of 256 bytes");
        assert!(matches!(reject(&|s| s[12] = 6), FsError::Unsupported(_)), "sectors of 1536 bytes");
        assert!(matches!(reject(&|s| s[12] = 32), FsError::Unsupported(_)), "sectors of 8192 bytes");
        assert!(matches!(reject(&|s| s[13] = 3), FsError::Unsupported(_)));
        assert!(matches!(reject(&|s| s[13] = 0), FsError::Unsupported(_)));
        assert!(matches!(reject(&|s| s[14] = 0), FsError::Unsupported(_)));
        assert!(matches!(reject(&|s| s[16] = 0), FsError::Unsupported(_)));
        assert!(matches!(reject(&|s| s[17] = 2), FsError::Unsupported(_)), "FAT16 root entries");
        assert!(matches!(reject(&|s| s[22] = 9), FsError::Unsupported(_)), "FAT16 FAT size");
        assert!(matches!(reject(&|s| s[36..40].fill(0)), FsError::Unsupported(_)));
        assert!(matches!(reject(&|s| s[42] = 1), FsError::Unsupported(_)));
        assert!(matches!(reject(&|s| s[32..36].copy_from_slice(&300_000u32.to_le_bytes())), FsError::Corrupt(_)));
        assert!(matches!(reject(&|s| s[32..36].copy_from_slice(&40u32.to_le_bytes())), FsError::Corrupt(_)));
        assert!(matches!(reject(&|s| s[36..40].copy_from_slice(&3u32.to_le_bytes())), FsError::Corrupt(_)));
        assert!(matches!(reject(&|s| s[44..48].copy_from_slice(&1u32.to_le_bytes())), FsError::Corrupt(_)));
        assert!(matches!(reject(&|s| s[44..48].copy_from_slice(&u32::MAX.to_le_bytes())), FsError::Corrupt(_)));
        assert!(matches!(reject(&|s| s[40] = 0x82), FsError::Corrupt(_)), "active FAT 2 of 2");
        assert!(matches!(parse(&[0u8; SECTOR_SIZE], 1000), Err(FsError::Unsupported(_))));
        assert!(parse(&[0xFFu8; SECTOR_SIZE], 1000).is_err());
    }

    #[test]
    fn fs_info_hints() {
        let geometry = parse(&boot_sector(200_000, 1), 200_000).unwrap();
        let mut sector = [0u8; SECTOR_SIZE];
        assert_eq!(parse_fs_info(&sector, &geometry), None);
        assert!(!update_fs_info(&mut sector, Some(1), 2));

        sector = new_fs_info(FS_INFO_UNKNOWN, FS_INFO_UNKNOWN);
        assert_eq!(
            parse_fs_info(&sector, &geometry),
            Some(FsInfo {
                free_clusters: None,
                next_free: None
            })
        );

        assert!(update_fs_info(&mut sector, Some(1234), 77));
        assert_eq!(
            parse_fs_info(&sector, &geometry),
            Some(FsInfo {
                free_clusters: Some(1234),
                next_free: Some(77)
            })
        );
        // A free count larger than the volume is not believed.
        assert!(update_fs_info(&mut sector, Some(geometry.cluster_count + 1), 1));
        assert_eq!(
            parse_fs_info(&sector, &geometry),
            Some(FsInfo {
                free_clusters: None,
                next_free: None
            })
        );
    }
}
