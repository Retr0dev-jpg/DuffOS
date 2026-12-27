//! What a disk held when it was made: a copy of its file beside it, so that
//! a scenario can say that nothing was written to a disk, or to a partition
//! that belongs to somebody else (`host-same`).

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};

use duffos_fs::block::SECTOR_SIZE;
use duffos_fs::gpt::{self, Gpt, GptPartition};
use duffos_fs::parts;
use duffos_fs::probe::Content;

use crate::Result;

use super::{ImageFile, MIB, has_guest_path, list_guest_dir, partition_named, read_guest_file};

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
        let what = partition.map_or("the disk".into(), |name| format!("partition {name:?}"));
        self.compare_bytes(disk, &what, &[bytes])
    }

    /// The names of the partitions with DuffFS on `disk`, if somebody has divided it anew since
    /// it was made; `None` if it has the partitions that it had, or no copy to be compared
    /// with.
    pub fn new_duff(&self, disk: &Path) -> Result<Option<Vec<String>>> {
        if !self.file.is_file() {
            return Ok(None);
        }
        // A disk without a table has none that is another one, and none that names anything.
        let table = |image: &Path| -> Result<Vec<GptPartition>> {
            Ok(gpt::read(&mut ImageFile::open(image)?).map(|table| table.partitions).unwrap_or_default())
        };
        let (now, then) = (table(disk)?, table(&self.file)?);
        if now == then {
            return Ok(None);
        }
        let found = parts::find(&mut ImageFile::open(disk)?).map_err(|e| format!("{}: {e}", disk.display()))?;
        let is_duff = |number| found.iter().any(|part| part.partition == number && part.content == Content::Duff);
        Ok(Some(now.into_iter().filter(|part| is_duff(part.number)).map(|part| part.name).collect()))
    }

    /// Fails unless everything on `disk` but the partitions named in `others` is what
    /// it was when the disk was made: every partition that was there is where it
    /// was, with the same number, type, identifier, name and attributes, and every
    /// sector outside of the named ones and of the two copies of the partition
    /// table, whether it belongs to a partition or to nobody, holds the same bytes.
    /// The first one, which protects the table, is not a part of it here.
    pub fn compare_outside(&self, disk: &Path, others: &[String]) -> Result<()> {
        if !self.file.is_file() {
            return Err(format!("nothing says how {} was made", disk.display()).into());
        }
        let table = |image: &Path| -> Result<Gpt> {
            Ok(gpt::read(&mut ImageFile::open(image)?).map_err(|e| format!("{}: {e}", image.display()))?)
        };
        let (now, then) = (table(disk)?, table(&self.file)?);
        if now.disk_guid != then.disk_guid {
            return Err(format!("the disk was {} and is {}", then.disk_guid, now.disk_guid).into());
        }
        for old in &then.partitions {
            if !now.partitions.contains(old) {
                return Err(format!("the partition table had {old:?}, and has {:?}", now.partitions).into());
            }
        }
        let mut left_out = Vec::new();
        for name in others {
            let partition = partition_named(disk, name)?;
            left_out.push(partition.first_lba..partition.last_lba + 1);
        }
        left_out.sort_by_key(|run| run.start);
        // Before the first copy of the table, and between the two but for those
        // partitions. A copy is a header, which is a sector of the disk, and the entries.
        let sectors = fs::metadata(disk)?.len() / SECTOR_SIZE as u64;
        let header = u64::from(then.sector_bytes) / SECTOR_SIZE as u64;
        let (mut start, mut rest) = (2 * header + ENTRIES, Vec::new());
        rest.push(0..header);
        for run in left_out {
            rest.push(start..run.start);
            start = run.end;
        }
        rest.push(start..sectors - ENTRIES - header);
        let bytes: Vec<_> = rest.iter().map(|run| run.start * SECTOR_SIZE as u64..run.end * SECTOR_SIZE as u64).collect();
        self.compare_bytes(disk, &format!("what lies outside of {}", others.join(", ")), &bytes)
    }

    /// Fails unless every file and every folder that the FAT volume in the partition
    /// with the name `partition` had when the disk was made is still there and holds
    /// the same. There can be others now. Returns how many files that were.
    pub fn compare_files(&self, disk: &Path, partition: &str) -> Result<usize> {
        if !self.file.is_file() {
            return Err(format!("nothing says how {} was made", disk.display()).into());
        }
        let (mut folders, mut files) = (vec![String::new()], 0);
        while let Some(folder) = folders.pop() {
            for (name, is_dir, _) in list_guest_dir(&self.file, partition, &folder)? {
                let path = format!("{folder}/{name}");
                if !has_guest_path(disk, partition, &path)? {
                    return Err(format!("{path} was on {partition:?} when the disk was made, and is gone").into());
                }
                if is_dir {
                    folders.push(path);
                } else {
                    if read_guest_file(disk, partition, &path)? != read_guest_file(&self.file, partition, &path)? {
                        return Err(format!("{path} on {partition:?} is not what it was when the disk was made").into());
                    }
                    files += 1;
                }
            }
        }
        Ok(files)
    }

    /// Fails unless `disk` holds the same as the copy at these places. `what` says
    /// what they are.
    fn compare_bytes(&self, disk: &Path, what: &str, places: &[Range<u64>]) -> Result<()> {
        let (mut now, mut then) = (File::open(disk)?, File::open(&self.file)?);
        let sizes = (now.metadata()?.len(), then.metadata()?.len());
        if sizes.0 != sizes.1 {
            return Err(format!("the disk had {} bytes and has {}", sizes.1, sizes.0).into());
        }
        let (mut first, mut count) = (None, 0);
        for piece in places.iter().cloned().flat_map(pieces) {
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
                let differ = format!("sectors that differ: {count}, the first is sector {sector} of the disk");
                Err(format!("{what} is not what it was when the disk was made ({differ})").into())
            }
        }
    }
}

/// The entries of a partition table as everybody makes it, 128 of 128 bytes each, in
/// units of 512 bytes.
const ENTRIES: u64 = 32;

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
    use super::super::tests::{NothingBuilt, Small, Temporary};
    use super::super::windows;
    use super::super::{Contents, Volumes, change_efi_partition, files, grow, make, setup, zero_sector};
    use crate::image::MadeFor;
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
        make(disk, 0, 3, &Contents::Mbr, MadeFor::USUAL, None, &NothingBuilt).unwrap();
        original.follow(disk, 0..512).unwrap();
        original.take(disk).unwrap();
        assert!(original.compare(disk, None).is_ok());
        assert!(original.compare(disk, Some("DuffOS")).is_err());
        grow(disk, 4).unwrap();
        let error = original.compare(disk, None).unwrap_err().to_string();
        assert_eq!(error, "the disk had 3145728 bytes and has 4194304");
    }

    #[test]
    fn what_is_outside_of_the_partitions_that_are_named() {
        let disk = Temporary::new("original-outside");
        let (disk, original) = (&disk.0, Original::of(&disk.0));
        let (efi, new) = ("EFI system partition".to_string(), "DuffOS".to_string());
        windows::make(disk, 0, 700, b"plays another system").unwrap();
        original.take(disk).unwrap();
        // The same disk with DuffOS beside what was there.
        setup::make(disk, 0, 700, MadeFor::USUAL, true, None, &Small).unwrap();
        original.compare_outside(disk, &[efi.clone(), new.clone()]).unwrap();
        assert_eq!(original.compare_files(disk, &efi).unwrap(), 2);
        // The boot files are on the EFI partition, and the volume is new.
        assert!(original.compare_outside(disk, std::slice::from_ref(&efi)).is_err());
        assert!(original.compare_outside(disk, std::slice::from_ref(&new)).is_err());

        // A sector of the volume of the other system, and what belongs to nobody: the
        // one before the table, and those next to its two copies.
        let both = [efi.clone(), new];
        for sector in [239_616 + 77, 0, 34, 2047, 700 * 2048 - 34] {
            write_at(disk, sector, b"DuffOS was here");
            let error = original.compare_outside(disk, &both).unwrap_err().to_string();
            assert!(error.ends_with(&format!("(sectors that differ: 1, the first is sector {sector} of the disk)")), "{error}");
            original.follow(disk, sector * 512..(sector + 1) * 512).unwrap();
        }
        original.compare_outside(disk, &both).unwrap();
        let change = |path: &str| {
            change_efi_partition(disk, |mut volume| {
                files::change(&mut volume, |volume| volume.put(path, b"another one"))?;
                Ok(volume)
            })
            .unwrap();
        };
        change("EFI/new.efi");
        assert_eq!(original.compare_files(disk, &efi).unwrap(), 2);
        change("EFI/BOOT/BOOTX64.EFI");
        let error = original.compare_files(disk, &efi).unwrap_err().to_string();
        assert!(error.starts_with("/EFI/BOOT/BOOTX64.EFI on "), "{error}");

        // A disk that was divided anew is another one.
        setup::make(disk, 0, 700, MadeFor::USUAL, false, None, &Small).unwrap();
        assert!(original.compare_outside(disk, &both).unwrap_err().to_string().starts_with("the disk was 57494E00-"));
    }

    #[test]
    fn a_disk_that_was_divided_anew_is_looked_at_as_it_is_now() {
        let disk = Temporary::new("original-divided");
        let (disk, original) = (&disk.0, Original::of(&disk.0));
        let volumes = |what| Contents::Volumes(Volumes::parse(what).unwrap());
        let make = |mib, what| make(disk, 0, mib, &volumes(what), MadeFor::USUAL, None, &NothingBuilt).unwrap();
        make(80, "fat32:STICK+duff:Data");
        assert_eq!(original.new_duff(disk).unwrap(), None);
        original.take(disk).unwrap();
        // Files that come and go divide nothing.
        write_at(disk, 100_000, b"DuffOS was here");
        assert_eq!(original.new_duff(disk).unwrap(), None);
        make(80, "duff:Trips+duff:Data");
        assert_eq!(original.new_duff(disk).unwrap().unwrap(), ["Trips", "Data"]);
        make(80, "fat32:STICK");
        assert_eq!(original.new_duff(disk).unwrap().unwrap(), [""; 0]);
        // Nor has a disk with one volume and no table any that is another one.
        make(80, "whole/duff:STICK");
        assert_eq!(original.new_duff(disk).unwrap().unwrap(), [""; 0]);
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
