//! The disks of a scenario's machine as this computer has them: files. They
//! are made here if they are further disks (`option target-disk`), changed
//! before the machine starts, and looked at after it has ended.
//!
//! The partition table is read with the code of the kernel (`crates/fs`),
//! the FAT volumes in the partitions with the `fatfs` crate, which shares
//! nothing with the driver that wrote to them.

use std::fs::{self, File};
use std::io::{Cursor, Read, Seek, SeekFrom, Write};
use std::path::Path;

use duffos_fs::block::{BlockDevice, BlockError, SECTOR_SIZE, check_range};
use duffos_fs::gpt::{self, GptPartition};

use crate::Result;

const MIB: u64 = 1024 * 1024;

/// What a further disk holds before the machine starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Contents {
    /// Nothing: every sector is full of zeros, as on a new disk.
    Empty,
    /// The partition table of an older computer (an MBR), with one
    /// partition of the type Windows gives its volumes, and nothing in it.
    Mbr,
    /// DuffOS, as on a disk the disk image was written to.
    System,
}

impl Contents {
    /// The name a script uses for it.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "empty" => Some(Contents::Empty),
            "mbr" => Some(Contents::Mbr),
            "system" => Some(Contents::System),
            _ => None,
        }
    }
}

/// Makes the file of a further disk of `mib` MiB. `system` writes the disk
/// image to a file, for a disk that is to hold it.
pub fn make(file: &Path, mib: u32, contents: Contents, system: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    match contents {
        Contents::Empty | Contents::Mbr => {
            // What was in the file before is gone, and what it gets here is
            // full of zeros without taking room on this computer.
            let mut disk = File::create(file)?;
            disk.set_len(u64::from(mib) * MIB)?;
            if contents == Contents::Mbr {
                disk.write_all(&mbr(u64::from(mib) * MIB / SECTOR_SIZE as u64))?;
            }
            Ok(())
        }
        Contents::System => {
            system(file)?;
            grow(file, u64::from(mib))
        }
    }
}

/// The first sector of a disk with an MBR and one partition, which begins
/// after the first MiB and takes the rest.
fn mbr(sectors: u64) -> [u8; SECTOR_SIZE] {
    const FIRST: u32 = (MIB / SECTOR_SIZE as u64) as u32;
    /// The type of NTFS volumes.
    const NTFS: u8 = 0x07;
    /// A place that cannot be said in cylinders, heads and sectors.
    const BY_NUMBER: [u8; 3] = [0xFE, 0xFF, 0xFF];
    let count = u32::try_from(sectors).unwrap_or(u32::MAX).saturating_sub(FIRST);
    let mut sector = [0; SECTOR_SIZE];
    let entry = &mut sector[446..462];
    entry[1..4].copy_from_slice(&BY_NUMBER);
    entry[4] = NTFS;
    entry[5..8].copy_from_slice(&BY_NUMBER);
    entry[8..12].copy_from_slice(&FIRST.to_le_bytes());
    entry[12..16].copy_from_slice(&count.to_le_bytes());
    sector[510..].copy_from_slice(&[0x55, 0xAA]);
    sector
}

/// Fills one 512-byte sector of a disk with zeros.
pub fn zero_sector(image: &Path, sector: u64) -> Result<()> {
    let mut file = fs::OpenOptions::new().write(true).open(image)?;
    let sectors = file.metadata()?.len() / SECTOR_SIZE as u64;
    if sector >= sectors {
        return Err(format!("sector {sector} is not on the disk image, which has {sectors} sectors").into());
    }
    file.seek(SeekFrom::Start(sector * SECTOR_SIZE as u64))?;
    file.write_all(&[0; SECTOR_SIZE])?;
    Ok(())
}

/// Makes the file of a disk `mib` MiB long by adding zeros to its end. The
/// partition table in it goes on describing a disk of the old size.
pub fn grow(image: &Path, mib: u64) -> Result<()> {
    let file = fs::OpenOptions::new().write(true).open(image)?;
    let now = file.metadata()?.len();
    match mib.checked_mul(MIB) {
        Some(wanted) if wanted >= now => Ok(file.set_len(wanted)?),
        _ => Err(format!("a disk of {mib} MiB is not as large as the disk image, which has {} MiB", now / MIB).into()),
    }
}

/// The file of a disk, for the code that reads partition tables.
struct ImageFile {
    file: File,
    sectors: u64,
}

impl ImageFile {
    fn open(image: &Path) -> Result<Self> {
        let file = File::open(image).map_err(|e| format!("cannot open {}: {e}", image.display()))?;
        let sectors = file.metadata()?.len() / SECTOR_SIZE as u64;
        Ok(Self { file, sectors })
    }

    fn go_to(&mut self, lba: u64, bytes: usize) -> std::result::Result<(), BlockError> {
        check_range(self.sectors, lba, bytes)?;
        let place = SeekFrom::Start(lba * SECTOR_SIZE as u64);
        self.file.seek(place).map(drop).map_err(|_| BlockError::DeviceError)
    }
}

impl BlockDevice for ImageFile {
    fn sector_count(&self) -> u64 {
        self.sectors
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> std::result::Result<(), BlockError> {
        self.go_to(lba, buffer.len())?;
        self.file.read_exact(buffer).map_err(|_| BlockError::DeviceError)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> std::result::Result<(), BlockError> {
        self.go_to(lba, data.len())?;
        self.file.write_all(data).map_err(|_| BlockError::DeviceError)
    }

    fn flush(&mut self) -> std::result::Result<(), BlockError> {
        self.file.flush().map_err(|_| BlockError::DeviceError)
    }
}

/// Loads the partition with the name `name` of a disk into memory, so that
/// the volume in it can be looked at.
fn load_partition(image: &Path, name: &str) -> Result<Cursor<Vec<u8>>> {
    let mut disk = ImageFile::open(image)?;
    let table = gpt::read(&mut disk).map_err(|e| format!("{}: {e}", image.display()))?;
    let Some(partition) = table.partitions.iter().find(|partition| partition.name == name) else {
        let names: Vec<&str> = table.partitions.iter().map(|partition| partition.name.as_str()).collect();
        return Err(format!("{} has no partition {name:?}, only: {}", image.display(), names.join(", ")).into());
    };
    let mut bytes = vec![0; partition_bytes(partition)?];
    disk.read(partition.first_lba, &mut bytes).map_err(|e| format!("{}: {e}", image.display()))?;
    Ok(Cursor::new(bytes))
}

fn partition_bytes(partition: &GptPartition) -> Result<usize> {
    let bytes = partition.sectors().checked_mul(SECTOR_SIZE as u64).and_then(|bytes| usize::try_from(bytes).ok());
    bytes.ok_or_else(|| format!("partition {:?} is too large to be loaded", partition.name).into())
}

/// Reads one file from a partition of a disk.
pub fn read_guest_file(image: &Path, partition: &str, path: &str) -> Result<Vec<u8>> {
    let mut volume = load_partition(image, partition)?;
    let fs = fatfs::FileSystem::new(&mut volume, fatfs::FsOptions::new())?;
    let mut file = fs.root_dir().open_file(path.trim_start_matches('/'))?;
    let mut contents = Vec::new();
    file.read_to_end(&mut contents)?;
    Ok(contents)
}

/// Lists a folder of a partition of a disk as `(name, is_dir, size)`.
pub fn list_guest_dir(image: &Path, partition: &str, path: &str) -> Result<Vec<(String, bool, u64)>> {
    let mut volume = load_partition(image, partition)?;
    let fs = fatfs::FileSystem::new(&mut volume, fatfs::FsOptions::new())?;
    let trimmed = path.trim_matches('/');
    let dir = if trimmed.is_empty() {
        fs.root_dir()
    } else {
        fs.root_dir().open_dir(trimmed)?
    };
    let mut entries = Vec::new();
    for entry in dir.iter() {
        let entry = entry?;
        let name = entry.file_name();
        if name != "." && name != ".." {
            entries.push((name, entry.is_dir(), entry.len()));
        }
    }
    Ok(entries)
}

/// Whether a partition of a disk has a file or a folder at `path`. What
/// cannot be read is an error, and no answer.
pub fn has_guest_path(image: &Path, partition: &str, path: &str) -> Result<bool> {
    let mut volume = load_partition(image, partition)?;
    let fs = fatfs::FileSystem::new(&mut volume, fatfs::FsOptions::new())?;
    let mut folder = Some(fs.root_dir());
    for name in path.split('/').filter(|name| !name.is_empty()) {
        // A file is no folder that could hold something with this name.
        let Some(here) = folder else {
            return Ok(false);
        };
        let mut found = None;
        for entry in here.iter() {
            let entry = entry?;
            if entry.file_name().eq_ignore_ascii_case(name) {
                found = Some(entry);
                break;
            }
        }
        match found {
            Some(entry) => folder = entry.is_dir().then(|| entry.to_dir()),
            None => return Ok(false),
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image;
    use std::path::PathBuf;

    /// A file in the folder for temporary files that goes when the test
    /// ends.
    struct Temporary(PathBuf);

    impl Temporary {
        fn new(name: &str) -> Self {
            Self(std::env::temp_dir().join(format!("duffos-xtask-{name}-{}.img", std::process::id())))
        }
    }

    impl Drop for Temporary {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    fn table_of(image: &Path) -> std::result::Result<gpt::Gpt, gpt::GptError> {
        gpt::read(&mut ImageFile::open(image).unwrap())
    }

    #[test]
    fn a_volume_is_looked_at_by_the_name_of_its_partition() {
        let rootfs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rootfs");
        let contents = image::Contents { rootfs: &rootfs, programs: &[], added: &[] };
        let disk = Temporary::new("volume");
        let image = &disk.0;
        // The live image is a disk with one partition, the volume of the
        // system; written to a larger disk, its table is where it was.
        let system = |file: &Path| Ok(fs::write(file, image::build_live_image(&contents)?)?);
        make(image, 64, Contents::System, system).unwrap();
        assert_eq!(fs::metadata(image).unwrap().len(), 64 * MIB);
        assert_eq!(table_of(image).unwrap().partitions.len(), 1);

        let hello = read_guest_file(image, "DuffOS", "/samples/hello.txt").unwrap();
        assert_eq!(hello, fs::read(rootfs.join("samples/hello.txt")).unwrap());
        let entries = list_guest_dir(image, "DuffOS", "/samples").unwrap();
        assert!(entries.contains(&("hello.txt".into(), false, hello.len() as u64)), "{entries:?}");
        assert!(list_guest_dir(image, "DuffOS", "/").unwrap().iter().any(|(name, is_dir, _)| name == "Home" && *is_dir));
        for (path, there) in [
            ("/", true),
            ("/samples/hello.txt", true),
            ("SAMPLES/Hello.TXT", true),
            ("/samples/", true),
            ("/samples/nothing.txt", false),
            ("/nothing/hello.txt", false),
            ("/samples/hello.txt/more", false),
        ] {
            assert_eq!(has_guest_path(image, "DuffOS", path).unwrap(), there, "{path}");
        }

        // A partition that is not there is no volume without files.
        let error = has_guest_path(image, "EFI System", "/samples").unwrap_err().to_string();
        assert!(error.ends_with("has no partition \"EFI System\", only: DuffOS"), "{error}");
        // A sector of the table that is gone: the copy at the end of the
        // disk is where the smaller disk ended.
        zero_sector(image, 1).unwrap();
        assert!(read_guest_file(image, "DuffOS", "/samples/hello.txt").is_err());
        assert!(zero_sector(image, 64 * MIB / 512).is_err());
        assert!(grow(image, 63).is_err());
        assert!(grow(image, u64::MAX).is_err());
    }

    #[test]
    fn a_further_disk_is_empty_or_that_of_an_older_computer() {
        let not_asked = |_: &Path| -> Result<()> { panic!("no system goes on this disk") };
        let disk = Temporary::new("further");
        let image = &disk.0;
        make(image, 3, Contents::Mbr, not_asked).unwrap();
        let bytes = fs::read(image).unwrap();
        assert_eq!(bytes.len(), 3 * MIB as usize);
        assert_eq!(bytes[510..512], [0x55, 0xAA]);
        // One partition: its type, its first sector and how many it has.
        assert_eq!(bytes[446 + 4], 0x07);
        assert_eq!(bytes[446 + 8..446 + 12], 2048u32.to_le_bytes());
        assert_eq!(bytes[446 + 12..446 + 16], 4096u32.to_le_bytes());
        assert!(bytes[462..510].iter().chain(&bytes[512..]).all(|&byte| byte == 0));
        assert_eq!(table_of(image), Err(gpt::GptError::NoTable));
        assert!(list_guest_dir(image, "DuffOS", "/").is_err());

        // What was there before is gone from an empty one.
        make(image, 1, Contents::Empty, not_asked).unwrap();
        assert_eq!(fs::read(image).unwrap(), vec![0; MIB as usize]);
    }
}
