//! Making an empty FAT32 volume.
//!
//! What is made is what every other system expects: two FATs, the boot sector
//! with its copy six sectors further, and clusters of the size that is usual
//! for a volume of that size. The parts begin at multiples of 4096 bytes,
//! the clusters at multiples of their own size, so that a disk that works in
//! pieces of 4096 bytes and only says otherwise is not made to work twice.
//!
//! Before anything else the old boot sector goes, and the new one is written
//! last, each with a flush in between. A power cut leaves a volume or none,
//! never the frame of the old one around what is there of the new.

use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use super::bpb;
use super::dir;
use super::name;
use crate::Timestamp;
use crate::block::{BlockDevice, BlockError, SECTOR_SIZE, units_in};
use crate::bytes::{put_u16, put_u32};

const MIB: u64 = 1024 * 1024;

/// Fewest clusters a volume is given. By the official rule one with fewer
/// than 65,525 is not FAT32, whatever it says; not every system counts them
/// alike, so a few more are asked for.
const MIN_CLUSTERS: u64 = 65_600;
/// Sectors of the volume in front of the first FAT: the boot sector, FSInfo
/// and the copies of both. More are added where the clusters would not begin
/// at a multiple of their size.
const RESERVED: u64 = 32;
/// Where the copy of the boot sector is; that of FSInfo follows it.
const BOOT_COPY: u64 = 6;
/// Where FSInfo is.
const INFO: u64 = 1;
/// The root folder is the first cluster.
const ROOT_CLUSTER: u32 = 2;
/// Parts of the volume begin at multiples of this many bytes.
const ALIGNMENT: u64 = 4096;
/// Bytes written with one request while the tables are filled with zeros.
const CHUNK_BYTES: usize = 64 * 1024;
/// The media byte: a disk that is built in.
const MEDIA: u8 = 0xF8;

/// Size of the EFI system partition that DuffOS makes, in bytes, on a disk
/// with sectors of `sector_bytes` bytes: room for several kernels. With
/// sectors of 4096 bytes FAT32 cannot be smaller than some 257 MiB, because a
/// cluster has at least one of them.
pub const fn efi_partition_bytes(sector_bytes: u32) -> u64 {
    if sector_bytes < 4096 { 200 * MIB } else { 264 * MIB }
}

/// What a new volume is to be like.
#[derive(Debug, Clone, Copy)]
pub struct Format<'a> {
    /// The name of the volume: at most 11 letters, digits and the few other
    /// characters of a short name; small letters become capitals. Empty for
    /// a volume without a name.
    pub label: &'a str,
    /// A number to tell the volume from others with the same name.
    pub serial: u32,
    /// Where the volume begins on its disk, in units of 512 bytes.
    pub hidden_sectors: u64,
    /// Bytes in a cluster, if it is not to be the usual number.
    pub cluster_bytes: Option<u32>,
    /// The time the volume gets as that of its making.
    pub made: Timestamp,
}

/// Why no volume could be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatError {
    /// The device has too few sectors for FAT32, or for clusters of the size
    /// that was asked for.
    TooSmall,
    /// The device has more sectors than FAT32 can count.
    TooLarge,
    /// The name is too long or has a character that is not allowed.
    BadLabel,
    /// The clusters are not a power of two of at least one sector and at most
    /// 128 sectors.
    BadClusterSize,
    /// The disk reported an error. The new volume is not there, and the old
    /// one only if nothing at all could be written.
    Disk(BlockError),
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FormatError::TooSmall => f.write_str("too small for FAT32"),
            FormatError::TooLarge => f.write_str("too large for FAT32"),
            FormatError::BadLabel => f.write_str("the name cannot be the name of a volume"),
            FormatError::BadClusterSize => f.write_str("a cluster cannot have this size"),
            FormatError::Disk(error) => write!(f, "disk error ({error})"),
        }
    }
}

impl From<BlockError> for FormatError {
    fn from(error: BlockError) -> Self {
        FormatError::Disk(error)
    }
}

/// Where everything goes. All numbers are in sectors of the volume, which
/// are those of the disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Layout {
    sector_bytes: u32,
    total: u32,
    sectors_per_cluster: u64,
    reserved: u64,
    /// Sectors of one FAT.
    fat: u64,
    clusters: u64,
}

impl Layout {
    /// The layout with clusters of a given number of sectors; `None` if there
    /// is no room for a single one.
    fn with(sector_bytes: u32, total: u32, sectors_per_cluster: u64) -> Option<Self> {
        let align = (ALIGNMENT / sector_bytes as u64).max(1);
        let entries_per_sector = sector_bytes as u64 / 4;
        // The smallest FAT that has an entry for each cluster of what the
        // FATs themselves leave, and the two entries at its beginning that
        // stand for none.
        let fat = (total as u64)
            .checked_sub(RESERVED)?
            .saturating_add(2 * sectors_per_cluster)
            .div_ceil(entries_per_sector * sectors_per_cluster + 2)
            .next_multiple_of(align);
        let data = (RESERVED + 2 * fat).next_multiple_of(align.max(sectors_per_cluster));
        let clusters = (total as u64).checked_sub(data)? / sectors_per_cluster;
        (clusters > 0).then_some(Self {
            sector_bytes,
            total,
            sectors_per_cluster,
            reserved: data - 2 * fat,
            fat,
            clusters,
        })
    }

    fn new(sector_bytes: u32, units: u64, cluster_bytes: Option<u32>) -> Result<Self, FormatError> {
        let total = u32::try_from(units / units_in(sector_bytes)).map_err(|_| FormatError::TooLarge)?;
        let layout = match cluster_bytes {
            Some(bytes) => {
                let sectors = bytes / sector_bytes;
                if !bytes.is_power_of_two() || !(1..=128).contains(&sectors) {
                    return Err(FormatError::BadClusterSize);
                }
                Self::with(sector_bytes, total, sectors as u64)
            }
            None => {
                let mut sectors = usual_cluster_bytes(units * SECTOR_SIZE as u64).max(sector_bytes) / sector_bytes;
                loop {
                    let layout = Self::with(sector_bytes, total, sectors as u64);
                    if sectors == 1 || layout.is_some_and(|layout| layout.clusters >= MIN_CLUSTERS) {
                        break layout;
                    }
                    sectors /= 2;
                }
            }
        };
        let layout = layout.filter(|layout| layout.clusters >= MIN_CLUSTERS).ok_or(FormatError::TooSmall)?;
        if layout.clusters > bpb::MAX_CLUSTERS {
            return Err(FormatError::TooLarge);
        }
        Ok(layout)
    }

    /// First sector of the clusters.
    fn data(&self) -> u64 {
        self.reserved + 2 * self.fat
    }

    fn boot_sector(&self, format: &Format<'_>, label: [u8; 11]) -> Vec<u8> {
        let mut sector = vec![0u8; self.sector_bytes as usize];
        // A jump over the numbers, to a program that halts the computer. No
        // computer that starts by UEFI runs it; one that starts the old way
        // and is given this disk by mistake stops there.
        sector[..3].copy_from_slice(&[0xEB, 0x58, 0x90]);
        sector[90..93].copy_from_slice(&[0xF4, 0xEB, 0xFD]);
        // The name of the system that made the volume. The specification
        // recommends this one, because there are systems that look at it.
        sector[3..11].copy_from_slice(b"MSWIN4.1");
        put_u16(&mut sector, 11, self.sector_bytes as u16);
        sector[13] = self.sectors_per_cluster as u8;
        put_u16(&mut sector, 14, self.reserved as u16);
        sector[16] = 2; // FATs
        sector[21] = MEDIA;
        // Tracks and heads mean nothing any more. These are the largest
        // numbers there were, which is what others write too.
        put_u16(&mut sector, 24, 63);
        put_u16(&mut sector, 26, 255);
        // A place that cannot be said in 32 bits is not said.
        put_u32(&mut sector, 28, u32::try_from(format.hidden_sectors / units_in(self.sector_bytes)).unwrap_or(0));
        put_u32(&mut sector, 32, self.total);
        put_u32(&mut sector, 36, self.fat as u32);
        put_u32(&mut sector, 44, ROOT_CLUSTER);
        put_u16(&mut sector, 48, INFO as u16);
        put_u16(&mut sector, 50, BOOT_COPY as u16);
        sector[64] = 0x80; // the number of the disk for the old way to start
        sector[66] = 0x29; // the three fields that follow are there
        put_u32(&mut sector, 67, format.serial);
        sector[71..82].copy_from_slice(&label);
        sector[82..90].copy_from_slice(b"FAT32   ");
        sector[510..512].copy_from_slice(&[0x55, 0xAA]);
        sector
    }

    fn info_sector(&self) -> Vec<u8> {
        let mut sector = vec![0u8; self.sector_bytes as usize];
        // The root folder has the first cluster.
        let info = bpb::new_fs_info(self.clusters as u32 - 1, ROOT_CLUSTER + 1);
        sector[..SECTOR_SIZE].copy_from_slice(&info);
        sector
    }
}

/// The size of a cluster, by the size of the volume. Large clusters make a
/// small FAT, of which more is in memory at a time; small ones waste less
/// behind the end of each file.
fn usual_cluster_bytes(volume_bytes: u64) -> u32 {
    const KIB: u32 = 1024;
    const GIB: u64 = 1024 * MIB;
    match volume_bytes {
        ..=268_435_456 => KIB,
        bytes if bytes <= 8 * GIB => 4 * KIB,
        bytes if bytes <= 16 * GIB => 8 * KIB,
        bytes if bytes <= 32 * GIB => 16 * KIB,
        bytes if bytes <= 512 * GIB => 32 * KIB,
        _ => 64 * KIB,
    }
}

/// Whether [`format`] can make a volume of so many sectors, in units of 512 bytes, on a
/// disk with sectors of `sector_bytes` bytes, and give it this name. Nobody needs to begin
/// to find that out.
pub fn can_format(sectors: u64, sector_bytes: u32, label: &str) -> Result<(), FormatError> {
    if !label.is_empty() && name::volume_label(label).is_none() {
        return Err(FormatError::BadLabel);
    }
    Layout::new(sector_bytes, sectors, None).map(|_| ())
}

/// Makes an empty FAT32 volume that takes the whole of `device`. What was on
/// it is gone, although only the beginning of it is written over.
///
/// `say` is told how far it is: how many sectors are written, and how many
/// there are to write.
pub fn format<D: BlockDevice>(
    device: &mut D,
    format: &Format<'_>,
    say: &mut dyn FnMut(u64, u64),
) -> Result<(), FormatError> {
    let label = match format.label {
        "" => None,
        text => Some(name::volume_label(text).ok_or(FormatError::BadLabel)?),
    };
    let layout = Layout::new(device.native_sector_bytes(), device.sector_count(), format.cluster_bytes)?;
    let units = units_in(layout.sector_bytes);

    // The old boot sector goes by itself, and so does its copy. A disk may
    // carry out what it was asked since the last flush in any order, so only
    // after one is it certain that nothing leads to the old tables any more.
    let zeros = vec![0u8; CHUNK_BYTES];
    for place in [0, BOOT_COPY] {
        device.write(place * units, &zeros[..layout.sector_bytes as usize])?;
    }
    device.flush()?;

    // Zeros up to the end of the root folder.
    let end = (layout.data() + layout.sectors_per_cluster) * units;
    let mut done = 0;
    while done < end {
        let sectors = (end - done).min((CHUNK_BYTES / SECTOR_SIZE) as u64);
        device.write(done, &zeros[..sectors as usize * SECTOR_SIZE])?;
        done += sectors;
        say(done, end);
    }
    device.flush()?;

    // The first two entries of a FAT stand for no cluster. The first repeats
    // the media byte, the second says that the volume was left in order. The
    // third is the end of the root folder.
    let mut sector = vec![0u8; layout.sector_bytes as usize];
    put_u32(&mut sector, 0, 0x0FFF_FF00 | MEDIA as u32);
    put_u32(&mut sector, 4, 0x0FFF_FFFF);
    put_u32(&mut sector, 8, 0x0FFF_FFFF);
    for copy in 0..2 {
        device.write((layout.reserved + copy * layout.fat) * units, &sector)?;
    }
    if let Some(label) = label {
        sector.fill(0);
        let entry = dir::encode_short(&label, 0, dir::ATTR_VOLUME_ID, 0, 0, format.made);
        sector[..dir::SLOT_SIZE].copy_from_slice(&entry);
        device.write(layout.data() * units, &sector)?;
    }
    let boot = layout.boot_sector(format, label.unwrap_or(*b"NO NAME    "));
    let info = layout.info_sector();
    device.write(INFO * units, &info)?;
    device.write(BOOT_COPY * units, &boot)?;
    device.write((BOOT_COPY + INFO) * units, &info)?;
    device.flush()?;
    device.write(0, &boot)?;
    device.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1024 * MIB;

    fn layout(bytes: u64, sector_bytes: u32) -> Result<Layout, FormatError> {
        Layout::new(sector_bytes, bytes / 512, None)
    }

    #[test]
    fn it_is_known_beforehand_what_can_be_made() {
        let can = |mib: u64, sector_bytes, label| can_format(mib * 2048, sector_bytes, label);
        assert_eq!(can(34, 512, "STICK"), Ok(()));
        assert_eq!(can(32, 512, ""), Err(FormatError::TooSmall));
        assert_eq!(can(258, 4096, "my stick"), Ok(()));
        assert_eq!(can(256, 4096, ""), Err(FormatError::TooSmall));
        assert_eq!(can(4 * 1024 * 1024, 512, ""), Err(FormatError::TooLarge));
        assert_eq!(can(64, 512, "twelve chars"), Err(FormatError::BadLabel));
        assert_eq!(can(64, 512, "citt\u{e0}"), Err(FormatError::BadLabel));
    }

    #[test]
    fn clusters_have_the_size_that_is_usual() {
        let cases = [
            // The live image and the partitions of the disk image.
            (40 * MIB, 512, 512),
            (86 * MIB, 512, 1024),
            (200 * MIB, 512, 1024),
            (256 * MIB, 512, 1024),
            // Just too small for clusters of 4 KiB, and just large enough.
            (256 * MIB + MIB / 2, 512, 2048),
            (257 * MIB, 512, 4096),
            (300 * MIB, 512, 4096),
            (8 * GIB, 512, 4096),
            (9 * GIB, 512, 8192),
            (32 * GIB, 512, 16384),
            (64 * GIB, 512, 32768),
            (512 * GIB, 512, 32768),
            (1000 * GIB, 512, 65536),
            (2048 * GIB - 512, 512, 65536),
            (200 * MIB, 1024, 1024),
            (200 * MIB, 2048, 2048),
            (264 * MIB, 4096, 4096),
            (9 * GIB, 4096, 8192),
            (4096 * GIB, 4096, 65536),
        ];
        for (bytes, sector_bytes, cluster_bytes) in cases {
            let layout = layout(bytes, sector_bytes).unwrap();
            assert_eq!(layout.sectors_per_cluster * sector_bytes as u64, cluster_bytes, "{bytes} bytes");
        }
    }

    #[test]
    fn everything_fits_and_begins_where_it_should() {
        let mut sizes: Vec<u64> = (33..700).map(|mib| mib * MIB).collect();
        // Sizes that are no round number of anything.
        sizes.extend((0..2000).map(|i| 34 * MIB + i * 512 * 1237));
        sizes.extend((0..60).map(|i| (40 * MIB) << (i / 4) | i << 9));
        for bytes in sizes {
            for sector_bytes in [512u32, 1024, 2048, 4096] {
                let Ok(layout) = layout(bytes, sector_bytes) else {
                    assert!(bytes < (MIN_CLUSTERS + 200) * sector_bytes as u64 || bytes >= 2048 * GIB, "{bytes}");
                    continue;
                };
                let case = format!("{bytes} bytes, sectors of {sector_bytes}: {layout:?}");
                let clusters = layout.clusters;
                assert!(clusters >= MIN_CLUSTERS, "{case}");
                assert!(layout.fat * sector_bytes as u64 / 4 >= clusters + 2, "{case}");
                // No more than one cluster is wasted at the end, and no more
                // than some sectors in the FAT.
                let used = layout.data() + clusters * layout.sectors_per_cluster;
                assert!(used <= layout.total as u64 && layout.total as u64 - used < layout.sectors_per_cluster, "{case}");
                assert!(layout.fat * sector_bytes as u64 / 4 < clusters + 2 + 8 * 4096, "{case}");
                assert!((RESERVED..=u16::MAX as u64).contains(&layout.reserved), "{case}");
                let begins_at = |sector: u64, bytes: u64| (sector * sector_bytes as u64).is_multiple_of(bytes);
                assert!(begins_at(layout.reserved, 4096) && begins_at(layout.reserved + layout.fat, 4096), "{case}");
                assert!(begins_at(layout.data(), 4096.max(layout.sectors_per_cluster * sector_bytes as u64)), "{case}");

                // What the driver makes of the boot sector is the same.
                let format = Format {
                    label: "",
                    serial: 1,
                    hidden_sectors: 2048,
                    cluster_bytes: None,
                    made: Timestamp::EPOCH,
                };
                let boot = layout.boot_sector(&format, *b"NO NAME    ");
                let geometry = bpb::parse(boot.first_chunk().unwrap(), bytes / 512).unwrap();
                let units = units_in(sector_bytes);
                assert_eq!(geometry.sector_bytes, sector_bytes, "{case}");
                assert_eq!(geometry.cluster_count as u64, clusters, "{case}");
                assert_eq!(geometry.fat_start, layout.reserved * units, "{case}");
                assert_eq!(geometry.data_start, layout.data() * units, "{case}");
                assert_eq!(geometry.fs_info_sector, Some(units), "{case}");
                assert!(!geometry.dirty, "{case}");
                let info = bpb::parse_fs_info(layout.info_sector().first_chunk().unwrap(), &geometry).unwrap();
                assert_eq!(info.free_clusters, Some(clusters as u32 - 1), "{case}");
                assert_eq!(info.next_free, Some(3), "{case}");
            }
        }
    }

    #[test]
    fn sizes_and_clusters_that_cannot_be() {
        assert_eq!(layout(0, 512), Err(FormatError::TooSmall));
        assert_eq!(layout(16 * 1024, 512), Err(FormatError::TooSmall));
        assert_eq!(layout(32 * MIB, 512), Err(FormatError::TooSmall));
        assert_eq!(layout(200 * MIB, 4096), Err(FormatError::TooSmall));
        assert_eq!(layout(2048 * GIB, 512), Err(FormatError::TooLarge));
        assert_eq!(layout(16384 * GIB, 4096), Err(FormatError::TooLarge));
        // The partition for the firmware can be made on every disk.
        for sector_bytes in [512, 1024, 2048, 4096] {
            assert!(layout(efi_partition_bytes(sector_bytes), sector_bytes).is_ok(), "{sector_bytes}");
        }

        let with = |bytes: u64, cluster_bytes| Layout::new(512, bytes / 512, Some(cluster_bytes));
        assert_eq!(with(GIB, 512).unwrap().sectors_per_cluster, 1);
        assert_eq!(with(GIB, 8192).unwrap().sectors_per_cluster, 16);
        assert_eq!(with(GIB, 65536), Err(FormatError::TooSmall));
        for wrong in [0, 256, 1000, 1536, 131_072] {
            assert_eq!(with(GIB, wrong), Err(FormatError::BadClusterSize), "{wrong}");
        }
        assert_eq!(Layout::new(4096, GIB / 512, Some(2048)), Err(FormatError::BadClusterSize));
        // Clusters so small that there would be more than FAT32 can number.
        assert_eq!(with(1024 * GIB, 512), Err(FormatError::TooLarge));
    }
}
