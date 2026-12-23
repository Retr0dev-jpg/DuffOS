//! The partition table of a disk as a whole (`host-table`): whether every part
//! of it is in order, the backup copy too, which nothing reads as long as the
//! primary one is; and what it says, as text.

use std::path::Path;

use duffos_fs::block::{BlockDevice, BlockError, SECTOR_SIZE};
use duffos_fs::gpt::{self, Gpt};
use duffos_fs::mbr::{self, PartitionKind};

use crate::Result;

use super::ImageFile;

const SECTORS_IN_MIB: f64 = 2048.0;

/// Checks the partition table of a disk and describes it: how many partitions
/// there are, each of them, and the largest free piece between them, every one
/// on a line of its own.
pub fn describe(image: &Path) -> Result<String> {
    let mut disk = ImageFile::open(image)?;
    let (table, taken) = checked(&mut disk).map_err(|e| format!("{}: {e}", image.display()))?;

    let count = table.partitions.len();
    let mut text = format!("{count} partition{}", if count == 1 { "" } else { "s" });
    for partition in &table.partitions {
        text += &format!(
            "\n{} {:?} ({}, {:.1} MiB from sector {} on)",
            partition.number,
            partition.name,
            partition.type_name(),
            partition.sectors() as f64 / SECTORS_IN_MIB,
            partition.first_lba,
        );
    }
    let free = taken.windows(2).map(|pair| pair[1].0 - pair[0].1).max().unwrap_or(0);
    Ok(text + &format!("\nlargest free piece: {:.1} MiB", free as f64 / SECTORS_IN_MIB))
}

/// Reads the table and says what is wrong with it, if anything is. With it
/// come the parts of the disk that are taken, each as its first sector and the
/// one behind it, in the order they lie there; the last is the backup copy.
fn checked(disk: &mut ImageFile) -> Result<(Gpt, Vec<(u64, u64)>)> {
    let table = gpt::read(disk).map_err(|e| e.to_string())?;
    if table.from_backup {
        return Err("the primary copy of the partition table is damaged".into());
    }
    let backup = gpt::read(&mut WithoutPrimary(disk))
        .map_err(|_| "the backup copy of the partition table is not in order, or not in the last sector")?;
    let units = u64::from(table.sector_bytes) / SECTOR_SIZE as u64;
    let (first, last) = (units, disk.sectors - units);
    let (primary, copy) = (Header::read(disk, first)?, Header::read(disk, last)?);
    if table.partitions != backup.partitions || primary.same_in_both != copy.same_in_both {
        return Err("the two copies of the partition table say different things".into());
    }
    if (primary.other * units, copy.other * units) != (last, first) {
        return Err("the two copies of the partition table do not name each other".into());
    }
    let old = mbr::read(disk).map_err(|e| format!("the first sector: {e}"))?;
    if !matches!(&old[..], [one] if one.kind == PartitionKind::PROTECTIVE && one.first_lba == 1) {
        return Err("the first sector does not say that the disk has a GUID partition table".into());
    }

    let entries = primary.entry_bytes.div_ceil(u64::from(table.sector_bytes)) * units;
    let mut taken: Vec<(u64, u64, &str)> = vec![
        (0, primary.entries * units + entries, "the partition table"),
        (copy.entries * units, disk.sectors, "the backup copy of the table"),
    ];
    taken.extend(table.partitions.iter().map(|one| (one.first_lba, one.last_lba + 1, one.name.as_str())));
    taken.sort_unstable();
    for pair in taken.windows(2) {
        if pair[1].0 < pair[0].1 {
            return Err(format!("{:?} and {:?} have some of the same sectors", pair[0].2, pair[1].2).into());
        }
    }
    let taken = taken.into_iter().map(|(first, end, _)| (first, end)).collect();
    Ok((table, taken))
}

/// What the header of one copy says that `gpt::read` does not hand on. The
/// headers are known to be in order when they are read here.
struct Header {
    /// Everything but the places of the two copies and the checksum over them:
    /// the version, which sectors can be used, the disk, the entries with
    /// their checksum.
    same_in_both: Vec<u8>,
    /// Where the other copy has its header, in sectors of the table.
    other: u64,
    /// Where this copy has its entries, and how many bytes they are.
    entries: u64,
    entry_bytes: u64,
}

impl Header {
    fn read(disk: &mut ImageFile, sector: u64) -> Result<Self> {
        let mut bytes = [0; SECTOR_SIZE];
        disk.read(sector, &mut bytes).map_err(|e| e.to_string())?;
        let number = |at: usize| u64::from_le_bytes(std::array::from_fn(|index| bytes[at + index]));
        let small = |at: usize| u64::from(u32::from_le_bytes(std::array::from_fn(|index| bytes[at + index])));
        Ok(Self {
            same_in_both: [&bytes[8..16], &bytes[40..72], &bytes[80..92]].concat(),
            other: number(32),
            entries: number(72),
            entry_bytes: small(80) * small(84),
        })
    }
}

/// A disk whose first copy of the table cannot be read, so that whoever wants
/// the table takes the backup.
struct WithoutPrimary<'a>(&'a mut ImageFile);

impl BlockDevice for WithoutPrimary<'_> {
    fn sector_count(&self) -> u64 {
        self.0.sector_count()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> std::result::Result<(), BlockError> {
        // The header is in the second sector of the disk, however long those
        // are. The backup is far behind it.
        if lba < self.0.sectors / 2 {
            return Err(BlockError::DeviceError);
        }
        self.0.read(lba, buffer)
    }

    fn write(&mut self, _: u64, _: &[u8]) -> std::result::Result<(), BlockError> {
        Err(BlockError::DeviceError)
    }

    fn flush(&mut self) -> std::result::Result<(), BlockError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Contents, make, tests::NothingBuilt, tests::Temporary, windows, zero_sector};
    use super::*;

    /// The last sector of a disk of 150 MiB.
    const LAST: u64 = 150 * 2048 - 1;

    /// What is said about the table of a disk with another system on it, the
    /// further disk with this index, after `bytes` were written from `sector`
    /// on.
    fn after(name: &str, index: usize, sector: u64, bytes: &[u8]) -> String {
        let disk = Temporary::new(name);
        windows::make(&disk.0, index, 150, b"").unwrap();
        ImageFile::open_to_change(&disk.0).unwrap().write(sector, bytes).unwrap();
        error_of(&disk.0)
    }

    fn error_of(disk: &Path) -> String {
        let error = describe(disk).unwrap_err().to_string();
        error.strip_prefix(&format!("{}: ", disk.display())).unwrap_or(&error).to_string()
    }

    #[test]
    fn a_table_is_in_order_if_every_part_of_it_is() {
        let nothing = [0; SECTOR_SIZE];
        assert_eq!(after("table-primary", 0, 1, &nothing), "the primary copy of the partition table is damaged");
        // The header of the backup copy, and the first of its entries.
        for (name, sector) in [("table-backup", LAST), ("table-backup-entries", LAST - 32)] {
            assert_eq!(
                after(name, 0, sector, &nothing),
                "the backup copy of the partition table is not in order, or not in the last sector"
            );
        }
        assert_eq!(
            after("table-first-sector", 0, 0, &nothing),
            "the first sector: no partition table found"
        );
        // Each copy is in order by itself, and they do not belong together.
        let other = Temporary::new("table-other");
        windows::make(&other.0, 1, 150, b"").unwrap();
        let mut backup = [0; 33 * SECTOR_SIZE];
        ImageFile::open(&other.0).unwrap().read(LAST - 32, &mut backup).unwrap();
        assert_eq!(
            after("table-two", 0, LAST - 32, &backup),
            "the two copies of the partition table say different things"
        );
    }

    #[test]
    fn a_disk_without_a_table_has_none_to_describe() {
        let disk = Temporary::new("table-none");
        make(&disk.0, 0, 3, Contents::Mbr, &NothingBuilt).unwrap();
        assert_eq!(error_of(&disk.0), "no GUID partition table found");
        zero_sector(&disk.0, 0).unwrap();
        assert_eq!(error_of(&disk.0), "no GUID partition table found");
    }
}
