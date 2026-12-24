//! What a disk held when it was made: a copy of its file beside it, so that
//! a scenario can say that nothing was written to a disk, or to a partition
//! that belongs to somebody else (`host-same`).

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};

use duffos_fs::block::SECTOR_SIZE;

use crate::Result;

use super::{MIB, partition_named};

/// The copy of a disk that shows how it was made.
pub struct Original {
    file: PathBuf,
}

impl Original {
    /// The one that belongs to the disk in the file `disk`, whether there is
    /// one or not.
    pub fn of(disk: &Path) -> Self {
        Self::beside(disk, ".made")
    }

    /// The one that shows what was on it when the machine started that is running
    /// or was the last one to run. For a new disk that is the same.
    pub fn at_the_start(disk: &Path) -> Self {
        Self::beside(disk, ".before")
    }

    fn beside(disk: &Path, ending: &str) -> Self {
        let mut name = disk.as_os_str().to_owned();
        name.push(ending);
        Self { file: name.into() }
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    /// Takes the copy of a disk that has just been made.
    pub fn take(&self, disk: &Path) -> Result<()> {
        let bytes = fs::metadata(disk)?.len();
        // What is full of zeros is not written, so that the copy takes no
        // more room on this computer than what is on the disk.
        File::create(&self.file)?.set_len(bytes)?;
        self.follow(disk, 0..bytes)
    }

    /// Takes over what the test tool itself has changed on a disk that was
    /// there already. Does nothing if there is no copy of it.
    pub fn follow(&self, disk: &Path, bytes: Range<u64>) -> Result<()> {
        if !self.file.is_file() {
            return Ok(());
        }
        let mut disk = File::open(disk)?;
        let mut copy = fs::OpenOptions::new().read(true).write(true).open(&self.file)?;
        if bytes.end > copy.metadata()?.len() {
            copy.set_len(bytes.end)?;
        }
        for piece in pieces(bytes) {
            let wanted = read_at(&mut disk, &piece)?;
            if read_at(&mut copy, &piece)? != wanted {
                copy.seek(SeekFrom::Start(piece.start))?;
                copy.write_all(&wanted)?;
            }
        }
        Ok(())
    }

    /// Fails unless `disk`, or its partition with the name `partition`, is
    /// byte for byte what it was when the disk was made. A partition also has
    /// to be where it was, with the same number, type, identifier and name; its
    /// attributes only count for the disk as a whole.
    pub fn compare(&self, disk: &Path, partition: Option<&str>) -> Result<()> {
        if !self.file.is_file() {
            return Err(format!("nothing says how {} was made", disk.display()).into());
        }
        let bytes = match partition {
            Some(name) => {
                let (now, then) = (partition_named(disk, name)?, partition_named(&self.file, name)?);
                if now != then {
                    return Err(format!("the entry of partition {name:?} was {then:?} and is {now:?}").into());
                }
                now.first_lba * SECTOR_SIZE as u64..(now.last_lba + 1) * SECTOR_SIZE as u64
            }
            None => 0..fs::metadata(&self.file)?.len(),
        };
        let (mut now, mut then) = (File::open(disk)?, File::open(&self.file)?);
        let sizes = (now.metadata()?.len(), then.metadata()?.len());
        if sizes.0 != sizes.1 {
            return Err(format!("the disk had {} bytes and has {}", sizes.1, sizes.0).into());
        }
        let (mut first, mut count) = (None, 0);
        for piece in pieces(bytes) {
            let (now, then) = (read_at(&mut now, &piece)?, read_at(&mut then, &piece)?);
            if now == then {
                continue;
            }
            for (sector, (now, then)) in (0..).zip(now.chunks(SECTOR_SIZE).zip(then.chunks(SECTOR_SIZE))) {
                if now != then {
                    first = first.or(Some(piece.start / SECTOR_SIZE as u64 + sector));
                    count += 1;
                }
            }
        }
        match first {
            None => Ok(()),
            Some(sector) => {
                let what = partition.map_or("the disk".into(), |name| format!("partition {name:?}"));
                let differ = format!("sectors that differ: {count}, the first is sector {sector} of the disk");
                Err(format!("{what} is not what it was when the disk was made ({differ})").into())
            }
        }
    }
}

/// The parts of a range of bytes that are looked at one after the other.
fn pieces(bytes: Range<u64>) -> impl Iterator<Item = Range<u64>> {
    let end = bytes.end;
    bytes.step_by(MIB as usize).map(move |start| start..(start + MIB).min(end))
}

fn read_at(file: &mut File, bytes: &Range<u64>) -> Result<Vec<u8>> {
    let mut contents = vec![0; (bytes.end - bytes.start) as usize];
    file.seek(SeekFrom::Start(bytes.start))?;
    file.read_exact(&mut contents)?;
    Ok(contents)
}

#[cfg(test)]
mod tests {
    use crate::image::MadeFor;
    use super::super::{Contents, grow, make, tests::NothingBuilt, tests::Temporary, windows, zero_sector};
    use super::*;

    fn write_at(disk: &Path, sector: u64, bytes: &[u8]) {
        let mut file = fs::OpenOptions::new().write(true).open(disk).unwrap();
        file.seek(SeekFrom::Start(sector * SECTOR_SIZE as u64)).unwrap();
        file.write_all(bytes).unwrap();
    }

    #[test]
    fn a_disk_is_what_it_was_until_somebody_writes_to_it() {
        let disk = Temporary::new("original");
        let (disk, original) = (&disk.0, Original::of(&disk.0));
        let same = |partition| original.compare(disk, partition).map_err(|error| error.to_string());
        windows::make(disk, 0, 160, b"plays Windows").unwrap();
        assert!(same(None).unwrap_err().starts_with("nothing says how "));
        original.take(disk).unwrap();
        for partition in [None, Some("Basic data partition"), Some("EFI system partition")] {
            assert_eq!(same(partition), Ok(()));
        }
        assert!(same(Some("DuffOS")).is_err());

        // Two sectors of the volume, not next to each other.
        write_at(disk, 239_616 + 5000, b"DuffOS was here");
        write_at(disk, 239_616 + 9000, b"and here");
        assert_eq!(
            same(Some("Basic data partition")).unwrap_err(),
            "partition \"Basic data partition\" is not what it was when the disk was made \
             (sectors that differ: 2, the first is sector 244616 of the disk)"
        );
        assert!(same(None).unwrap_err().starts_with("the disk is not what it was"));
        assert_eq!(same(Some("Microsoft reserved partition")), Ok(()));

        // What the test tool itself does to a disk does not count.
        let done = [zero_sector(disk, 244_616).unwrap(), grow(disk, 170).unwrap()];
        assert_eq!(done, [244_616 * 512..244_617 * 512, 160 * MIB..170 * MIB]);
        for bytes in done {
            original.follow(disk, bytes).unwrap();
        }
        assert!(same(None).unwrap_err().ends_with("(sectors that differ: 1, the first is sector 248616 of the disk)"));
        original.follow(disk, 248_616 * 512..248_617 * 512).unwrap();
        assert_eq!(same(None), Ok(()));
    }

    #[test]
    fn a_disk_without_a_table_is_compared_as_a_whole() {
        let disk = Temporary::new("original-mbr");
        let (disk, original) = (&disk.0, Original::of(&disk.0));
        // Nothing to take over yet, which is no mistake.
        make(disk, 0, 3, Contents::Mbr, MadeFor::USUAL, &NothingBuilt).unwrap();
        original.follow(disk, 0..512).unwrap();
        original.take(disk).unwrap();
        assert!(original.compare(disk, None).is_ok());
        assert!(original.compare(disk, Some("DuffOS")).is_err());
        grow(disk, 4).unwrap();
        let error = original.compare(disk, None).unwrap_err().to_string();
        assert_eq!(error, "the disk had 3145728 bytes and has 4194304");
    }

    #[test]
    fn a_partition_that_was_moved_is_not_the_same() {
        let disk = Temporary::new("original-moved");
        let (disk, original) = (&disk.0, Original::of(&disk.0));
        windows::make(disk, 0, 150, b"").unwrap();
        original.take(disk).unwrap();
        // The same names, at the same places, on another disk.
        windows::make(disk, 1, 150, b"").unwrap();
        let error = original.compare(disk, Some("Microsoft reserved partition")).unwrap_err().to_string();
        assert!(error.starts_with("the entry of partition \"Microsoft reserved partition\" was "), "{error}");
    }
}
