//! `cargo xtask volume`: works with the volume in a file of this computer, with the
//! drivers of the kernel. For DuffFS there is nothing else that could: Linux and
//! Windows do not know it.
//!
//! What only looks at a volume writes nothing to it. If its journal is not empty, it
//! is completed in memory ([`Overlay`]).

use std::fs::{self, File};
use std::hash::{BuildHasher, RandomState};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use duffos_fs::block::{BlockDevice, Partition};
use duffos_fs::duff::{self, Duff, Paths};
use duffos_fs::fat32::{self, Fat32, Repair};
use duffos_fs::probe::{self, Content};
use duffos_fs::gpt::{self, Guid};
use duffos_fs::{FileSystem, Timestamp, VolumeKind};
use duffos_guard::view::View;
use duffos_net::time::Date;

use crate::disks::files::{self, Driven, Files};
use crate::disks::overlay::Overlay;
use crate::disks::{ImageFile, SYSTEM_PARTITION};
use crate::{Result, image, reject_leftovers, take_option};

const MIB: u64 = 1024 * 1024;
/// How large a new volume is if nobody says it, in MiB.
const USUAL_MIB: u64 = 64;

/// The volume in a file, and how to open it.
struct Device {
    disk: Partition<Box<dyn BlockDevice>>,
    kind: VolumeKind,
}

/// Does what the words behind `cargo xtask volume` ask for.
pub fn run(mut args: Vec<String>) -> Result<()> {
    let partition = take_option(&mut args, "--partition")?;
    let partition = partition.as_deref().unwrap_or(SYSTEM_PARTITION);
    let new = New {
        kind: take_option(&mut args, "--file-system")?.map_or(Ok(VolumeKind::Duff), |name| files::kind_of(&name))?,
        mib: take_option(&mut args, "--size")?.map(|size| size.parse()).transpose()?,
        label: take_option(&mut args, "--label")?.unwrap_or("DUFFOS".into()),
        from: take_option(&mut args, "--from")?.map(PathBuf::from),
    };
    let mut words = args.into_iter();
    let what = words.next().ok_or("volume needs to be told what to do (see `cargo xtask help`)")?;
    let file = PathBuf::from(words.next().ok_or_else(|| format!("volume {what} needs a file"))?);
    let rest: Vec<String> = words.collect();
    let given = |index: usize, what: &str| rest.get(index).ok_or_else(|| format!("{what} is missing"));
    let takes = match what.as_str() {
        "make" | "check" | "repair" => 0,
        "list" => 1,
        "read" | "write" => 2,
        other => return Err(format!("volume cannot {other:?} (see `cargo xtask help`)").into()),
    };
    reject_leftovers(rest.get(takes..).unwrap_or_default())?;

    match what.as_str() {
        "make" => return make(&file, &new),
        "check" => return check(open(&file, partition, false)?),
        "list" => list(&mut *mount(open(&file, partition, false)?)?, rest.first().map_or("/", String::as_str))?,
        "read" => {
            let contents = Driven(&mut *mount(open(&file, partition, false)?)?).read(given(0, "the path of the file")?)?;
            match rest.get(1) {
                Some(to) => fs::write(to, contents).map_err(|e| format!("cannot write {to}: {e}"))?,
                None => std::io::stdout().write_all(&contents)?,
            }
        }
        "write" => {
            let (path, from) = (given(0, "the path of the file")?, given(1, "the file of this computer")?);
            let contents = fs::read(from).map_err(|e| format!("cannot read {from}: {e}"))?;
            let mut volume = mount(open(&file, partition, true)?)?;
            Driven(&mut *volume).put(path, &contents)?;
            volume.unmount().map_err(|e| e.to_string())?;
            File::open(&file)?.sync_all()?;
        }
        _ => {
            repair(open(&file, partition, true)?)?;
            File::open(&file)?.sync_all()?;
        }
    }
    Ok(())
}

/// The date and the time of this computer, UTC.
pub fn today() -> Option<Date> {
    let passed = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |passed| passed.as_secs());
    Date::from_seconds(passed as i64)
}

/// The time for what is made or changed.
fn now() -> Timestamp {
    today().map_or(Timestamp::EPOCH, |date| Timestamp {
        year: date.year,
        month: date.month,
        day: date.day,
        hour: date.hour,
        minute: date.minute,
        second: date.second,
    })
}

/// Opens the volume in a file: all of it, or the partition with the name `partition`
/// if it has a partition table. Without `to_change` nothing reaches the file.
fn open(file: &Path, partition: &str, to_change: bool) -> Result<Device> {
    let mut disk: Box<dyn BlockDevice> = if to_change {
        Box::new(ImageFile::open_to_change(file)?)
    } else {
        Box::new(Overlay::new(ImageFile::open(file)?))
    };
    let sectors = disk.sector_count();
    let (first, sectors, declared) = match probe::look(&mut disk) {
        Ok(Content::Fat32) => (0, sectors, VolumeKind::Fat32),
        Ok(Content::Duff) => (0, sectors, VolumeKind::Duff),
        _ => {
            let table = gpt::read(&mut disk);
            let table = table.map_err(|e| format!("{} has no volume and no partition table: {e}", file.display()))?;
            let place = table.partitions.iter().find(|there| there.name == partition);
            let place = place.ok_or_else(|| format!("{} has no partition {partition:?}", file.display()))?;
            let is_duff = place.type_guid == Guid::DUFFOS_DATA;
            (place.first_lba, place.sectors(), if is_duff { VolumeKind::Duff } else { VolumeKind::Fat32 })
        }
    };
    let mut disk = Partition::new(disk, first, sectors).map_err(|e| e.to_string())?;
    let kind = probe::kind_to_open(&mut disk, declared);
    Ok(Device { disk, kind })
}

fn mount(Device { disk, kind }: Device) -> Result<Box<dyn FileSystem>> {
    Ok(match kind {
        VolumeKind::Fat32 => Box::new(Fat32::open(disk, now).map_err(|e| e.to_string())?.0),
        VolumeKind::Duff => Box::new(Duff::mount(disk, now).map_err(|e| e.to_string())?),
    })
}

/// What a new volume is to be like.
struct New {
    kind: VolumeKind,
    mib: Option<u64>,
    label: String,
    from: Option<PathBuf>,
}

/// Makes a volume in a new file, or in one that has nothing but zeros in the places
/// where volumes and partition tables are: what is there is never written over.
fn make(file: &Path, new: &New) -> Result<()> {
    if !file.exists() {
        File::create_new(file)?.set_len(new.mib.unwrap_or(USUAL_MIB) * MIB)?;
    } else if new.mib.is_some() {
        return Err(format!("{} is there already, and has the size it has", file.display()).into());
    }
    let mut disk = ImageFile::open_to_change(file)?;
    let there = probe::look(&mut disk).map_err(|e| e.to_string())?;
    if there != Content::Empty {
        return Err(format!("there is something in {} already ({there})", file.display()).into());
    }
    // A table whose first copy is gone has a second one at the end.
    if gpt::read(&mut disk).is_ok() {
        return Err(format!("there is something in {} already (a partition table)", file.display()).into());
    }
    // Two halves that nobody has seen before.
    let seed = RandomState::new();
    let [one, other] = [1u8, 2].map(|half| seed.hash_one(half));
    match new.kind {
        VolumeKind::Fat32 => {
            let format = fat32::Format {
                label: &new.label,
                serial: one as u32,
                hidden_sectors: 0,
                cluster_bytes: None,
                made: now(),
            };
            fat32::format(&mut disk, &format, &mut |_, _| {}).map_err(|e| e.to_string())?;
        }
        VolumeKind::Duff => {
            let mut id = [0; 16];
            id[..8].copy_from_slice(&one.to_le_bytes());
            id[8..].copy_from_slice(&other.to_le_bytes());
            let format = duff::Format { label: &new.label, id, made: now(), owner: files::FIRST_USER };
            duff::format(&mut disk, &format, &mut |_, _| {}).map_err(|e| e.to_string())?;
        }
    }
    drop(disk);
    let mut volume = mount(open(file, "", true)?)?;
    if let Some(from) = &new.from {
        image::copy_tree(from, "", &View::without_accounts(), &mut Driven(&mut *volume))?;
    }
    println!("{}", describe(&mut *volume)?);
    volume.unmount().map_err(|e| e.to_string())?;
    Ok(File::open(file)?.sync_all()?)
}

/// What a volume is, in one line.
fn describe(volume: &mut dyn FileSystem) -> Result<String> {
    let info = volume.info().map_err(|e| e.to_string())?;
    let mib = |bytes: u64| format!("{}.{} MiB", bytes / MIB, bytes % MIB * 10 / MIB);
    let (total, free) = (mib(info.total_bytes), mib(info.free_bytes));
    Ok(format!("{} volume \"{}\", {total} with {free} free", files::name_of(volume.kind()), info.label))
}

fn list(volume: &mut dyn FileSystem, path: &str) -> Result<()> {
    for entry in volume.list(path).map_err(|e| format!("{path}: {e}"))? {
        let kind = if entry.is_dir { "<DIR>".into() } else { entry.size.to_string() };
        let changed = entry.modified.map_or(String::new(), |time| time.to_string());
        println!("{changed:16}  {kind:>10}  {}", entry.name);
    }
    Ok(())
}

/// Says what is wrong with a volume. That is an error if there is anything.
fn check(device: Device) -> Result<()> {
    match look_through(device, false)? {
        true => Ok(()),
        false => Err("the volume is damaged; `cargo xtask volume repair` puts it in order".into()),
    }
}

fn repair(device: Device) -> Result<()> {
    match look_through(device, true)? {
        true => Ok(()),
        false => Err("the volume could not be repaired".into()),
    }
}

/// Goes through a whole volume, with `repair` to put it in order, and prints what
/// there is to say. The result is whether it is in order in the end.
fn look_through(Device { disk, kind }: Device, repair: bool) -> Result<bool> {
    match kind {
        VolumeKind::Fat32 => {
            let (mut volume, rescue) = Fat32::open(disk, now).map_err(|e| e.to_string())?;
            println!("{}", describe(&mut volume)?);
            if volume.was_dirty() && rescue.is_none() {
                println!("It was not unmounted cleanly.");
            }
            if volume.is_in_repair() {
                println!("A repair of it was begun and not finished.");
            }
            // It cleans up what a power cut leaves, and takes a copy where there is one:
            // only in memory if this is a check.
            let report = volume.check().map_err(|e| e.to_string())?;
            for rescue in rescue.iter().chain(&report.rescue) {
                if rescue.boot_sector {
                    println!("Its boot sector is damaged; there is a copy of it.");
                }
                if rescue.fat {
                    println!("Its file allocation table is damaged; there is a copy of it.");
                }
            }
            println!(
                "{} files, {} folders; {} lost clusters, {} stray name entries, {} second names, {} FAT sectors that differ",
                report.files,
                report.folders,
                report.reclaimed_clusters,
                report.orphaned_slots,
                report.second_names,
                report.mirrored_sectors
            );
            if let Some(damage) = report.damage {
                println!("Damaged: {damage}.");
                let text = |repair: &Repair| fat32::report_text(repair, &now().to_string(), &|text| text);
                let done = match repair {
                    true => volume.repair(damage, &text, &mut |_| {}),
                    false => volume.look(&mut |_| {}),
                };
                let done = done.map_err(|e| e.to_string())?;
                let (would, now) = if repair { ("was", "is") } else { ("would be", "would be") };
                print_paths(&done.shortened, &format!("{would} shortened"));
                print_paths(&done.lost, "has lost something that was in it");
                print_paths(&done.copied, &format!("had a part in common with another file, which {would} copied"));
                print_paths(&done.recovered, &format!("{now} what has lost its name and its folder"));
                print_paths(&done.renamed, &format!("{would} renamed"));
                if let Some(folder) = done.folder {
                    println!("  {folder} {now} the folder with the report");
                }
            }
            volume.unmount().map_err(|e| e.to_string())?;
            let was_damaged = rescue.is_some() || report.rescue.is_some() || report.damage.is_some();
            Ok(repair || !was_damaged)
        }
        VolumeKind::Duff => {
            let mut volume = Duff::mount(disk, now).map_err(|e| e.to_string())?;
            println!("{}", describe(&mut volume)?);
            if volume.replayed() > 0 {
                println!("It was not unmounted: its journal has {} changes that were completed.", volume.replayed());
            }
            if volume.is_in_repair() {
                println!("A repair of it was begun and not finished.");
            }
            let superblock = volume.superblock_restored();
            if superblock {
                println!("One of its two superblocks is damaged.");
            }
            let report = volume.check(repair, &mut |_| {}).map_err(|e| e.to_string())?;
            println!("{} files, {} folders", report.files, report.folders);
            if let Some(damage) = report.damage {
                println!("Damaged: {damage}.");
                let (would, now) = if repair { ("was", "is") } else { ("would be", "would be") };
                print_paths(&report.shortened, &format!("{would} shortened"));
                print_paths(&report.lost, "has lost something that was in it");
                print_paths(&report.recovered, &format!("{now} in /Recovered, because its own folder is gone"));
                print_paths(&report.renamed, &format!("{would} renamed"));
            }
            volume.unmount().map_err(|e| e.to_string())?;
            Ok(repair || report.damage.is_none() && !superblock)
        }
    }
}

fn print_paths(paths: &Paths, what: &str) {
    for path in &paths.first {
        println!("  {path} {what}");
    }
    match paths.count as usize - paths.first.len() {
        0 => {}
        more => println!("  and {more} more of them, without a name that is known"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disks::tests::Temporary;

    fn volume(words: &[&str]) -> std::result::Result<(), String> {
        run(words.iter().map(|word| word.to_string()).collect()).map_err(|error| error.to_string())
    }

    #[test]
    fn a_volume_is_made_filled_read_checked_and_repaired() {
        for kind in ["duff", "fat32"] {
            let (disk, out) = (Temporary::new(&format!("volume-{kind}")), Temporary::new(&format!("out-{kind}")));
            let (file, out) = (disk.0.to_str().unwrap(), out.0.to_str().unwrap());
            let rootfs = concat!(env!("CARGO_MANIFEST_DIR"), "/../rootfs");
            let hello = concat!(env!("CARGO_MANIFEST_DIR"), "/../rootfs/samples/hello.txt");
            volume(&["make", file, "--file-system", kind, "--size", "48", "--label", "TRIED", "--from", rootfs]).unwrap();
            assert_eq!(fs::metadata(file).unwrap().len(), 48 * MIB);
            // It is not made anew over what is there.
            assert!(volume(&["make", file]).unwrap_err().contains("something in"));
            volume(&["write", file, "/Home/New Folder/hello.txt", hello]).unwrap();
            volume(&["read", file, "/home/new folder/HELLO.TXT", out]).unwrap();
            assert_eq!(fs::read(out).unwrap(), fs::read(hello).unwrap());
            volume(&["list", file, "/samples"]).unwrap();
            assert!(volume(&["list", file, "/nothing"]).is_err());
            volume(&["check", file]).unwrap();

            // The first sector of the volume is gone. Looking at it changes nothing.
            crate::disks::zero_sector(&disk.0, 0).unwrap();
            let damaged = fs::read(file).unwrap();
            assert!(volume(&["check", file]).unwrap_err().contains("damaged"));
            volume(&["read", file, "/samples/hello.txt", out]).unwrap();
            assert!(fs::read(file).unwrap() == damaged);
            volume(&["repair", file]).unwrap();
            volume(&["check", file]).unwrap();
        }
    }

    #[test]
    fn what_there_is_no_copy_of_is_repaired_as_well() {
        let (disk, out) = (Temporary::new("volume-damaged"), Temporary::new("out-damaged"));
        let (file, out) = (disk.0.to_str().unwrap(), out.0.to_str().unwrap());
        let hello = concat!(env!("CARGO_MANIFEST_DIR"), "/../rootfs/samples/hello.txt");
        volume(&["make", file, "--file-system", "fat32", "--size", "48"]).unwrap();
        volume(&["write", file, "/Home/notes/hello.txt", hello]).unwrap();
        // The first entry of the root folder, which is that of /Home, leads to nothing.
        let mut bytes = fs::read(file).unwrap();
        let number = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]) as usize;
        let root = (number(14) + 2 * number(36)) * 512;
        let home = (root..).step_by(32).find(|at| bytes[*at..].starts_with(b"HOME~1 ")).unwrap();
        bytes[home + 20..home + 22].fill(0);
        bytes[home + 26..home + 28].fill(0);
        fs::write(file, &bytes).unwrap();

        assert!(volume(&["check", file]).unwrap_err().contains("damaged"));
        assert!(fs::read(file).unwrap() == bytes);
        volume(&["repair", file]).unwrap();
        volume(&["check", file]).unwrap();
        volume(&["read", file, "/Recovered/folder-0001/notes/hello.txt", out]).unwrap();
        assert_eq!(fs::read(out).unwrap(), fs::read(hello).unwrap());
        volume(&["read", file, "/Recovered/report.txt", out]).unwrap();
        assert!(fs::read_to_string(out).unwrap().contains("/Recovered/folder-0001"));
    }

    #[test]
    fn a_disk_whose_table_has_only_its_second_copy_is_not_empty() {
        let disk = Temporary::new("volume-table");
        let file = disk.0.to_str().unwrap();
        File::create(file).unwrap().set_len(48 * MIB).unwrap();
        let mut image = ImageFile::open_to_change(&disk.0).unwrap();
        gpt::Table::new(&image, Guid([1; 16])).unwrap().write(&mut image).unwrap();
        for sector in [0, 1] {
            crate::disks::zero_sector(&disk.0, sector).unwrap();
        }
        let before = fs::read(file).unwrap();
        assert!(volume(&["make", file]).unwrap_err().contains("a partition table"));
        assert!(fs::read(file).unwrap() == before);
    }

    #[test]
    fn what_makes_no_sense_is_refused() {
        for wrong in [
            &[][..],
            &["make"],
            &["burn", "file"],
            &["read", "file"],
            &["check", "file", "more"],
            &["make", "file", "--file-system", "ntfs"],
            &["make", "file", "--size", "many"],
        ] {
            assert!(volume(wrong).is_err(), "{wrong:?}");
        }
    }
}
