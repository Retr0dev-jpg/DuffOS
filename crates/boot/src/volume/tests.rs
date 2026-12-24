use std::cell::Cell;
use std::rc::Rc;

use duffos_fs::Timestamp;
use duffos_fs::block::{BlockDevice, BlockError, MemoryDisk};
use duffos_fs::fat32::{Fat32, Format, format};
use duffos_fs::gpt::Guid;

use super::*;

fn clock() -> Timestamp {
    Timestamp::EPOCH
}

fn empty() -> Fat32<MemoryDisk> {
    let mut disk = MemoryDisk::new(34 * 2048);
    let wanted = Format { label: "EFI", serial: 1, hidden_sectors: 0, cluster_bytes: Some(512), made: clock() };
    format(&mut disk, &wanted, &mut |_, _| {}).unwrap();
    Fat32::mount(disk, clock).unwrap()
}

fn record() -> Record {
    Record::new("0.7.0", Guid::DUFFOS_DATA).unwrap()
}

fn names(volume: &mut Fat32<MemoryDisk>) -> Vec<String> {
    let mut names: Vec<String> = volume.list(FOLDERS[1]).unwrap().into_iter().map(|file| file.name).collect();
    names.sort();
    names
}

#[test]
fn the_names_of_kernels() {
    assert_eq!(kernel_path("0.7.0"), "/EFI/DUFFOS/kernel-0.7.0.efi");
    assert_eq!(firmware_path(&kernel_path("0.7.0")), "\\EFI\\DUFFOS\\kernel-0.7.0.efi");
    for (file, version) in [
        ("kernel-0.7.0.efi", Some("0.7.0")),
        ("KERNEL-0.8.0-B1.EFI", Some("0.8.0-B1")),
        ("kernel-1.efi.efi", Some("1.efi")),
        ("kernel.new", None),
        ("kernel-.efi", None),
        ("kernel-...efi", None),
        ("kernel-0.7.0.efi.old", None),
        ("kernel-0 7.efi", None),
        ("kernel-1234567890123456789012345.efi", None),
        ("bootmgr.efi", None),
        ("kernel-efi", None),
        (".efi", None),
        ("", None),
        ("kernèl-1.efi", None),
        ("kernel-1.ef\u{131}", None),
        ("è", None),
    ] {
        assert_eq!(kernel_version(file), version, "{file}");
    }
}

#[test]
fn a_boot_manager_says_its_version() {
    for (contents, version) in [
        (&b"MZ..DuffOS boot manager 0.7.0\nThe firmware"[..], Some("0.7.0")),
        // The words alone come first, or something else.
        (b"DuffOS boot manager \0DuffOS boot manager is\0..DuffOS boot manager 0.8.0-rc1\n", Some("0.8.0-rc1")),
        (b"DuffOS boot manager 0.7.0", None),
        (b"DuffOS boot manager 0.7.0The firmware\n", None),
        (b"DuffOS boot manager \n", None),
        (b"DuffOS boot manager 1234567890123456789012345\n", None),
        (b"DuffOS boot manager 123456789012345678901234\n", Some("123456789012345678901234")),
        (b"DuffOS", None),
        (b"", None),
    ] {
        assert_eq!(manager_version(contents), version, "{}", contents.escape_ascii());
    }
}

#[test]
fn a_record_is_written_and_read() {
    let mut volume = empty();
    assert_eq!(read_record(&mut volume), Err(NoRecord::File(FsError::NotFound)));
    assert_eq!(kernels(&mut volume), Ok(Vec::new()));
    // The folder is made on the way.
    write_record(&mut volume, &record()).unwrap();
    assert_eq!(read_record(&mut volume), Ok(record()));
    let place = volume.runs(RECORD).unwrap();
    // From then on it is one sector in place, and nothing else of the volume.
    volume.unmount().unwrap();
    let before = volume.into_device();
    let mut volume = Fat32::mount(before.clone(), clock).unwrap();
    let mut changed = record();
    changed.set_wait(5);
    write_record(&mut volume, &changed).unwrap();
    assert_eq!(read_record(&mut volume), Ok(changed));
    assert_eq!(volume.runs(RECORD).unwrap(), place);
    let after = volume.into_device();
    let differ: Vec<usize> = (0..34 * 2048).filter(|at| before.as_slice()[at * 512..][..512] != after.as_slice()[at * 512..][..512]).collect();
    assert_eq!(differ, [place[0].0 as usize]);
}

#[test]
fn a_record_that_cannot_be_used_is_replaced() {
    let good = record().bytes();
    let mut damaged = good;
    damaged[30] ^= 1;
    for (contents, error) in [
        (&[][..], NoRecord::Contents(RecordError::Length(0))),
        (&good[..511], NoRecord::Contents(RecordError::Length(511))),
        (&[&good[..], b" "].concat(), NoRecord::Contents(RecordError::Length(513))),
        (&damaged, NoRecord::Contents(RecordError::Checksum)),
        (&[0; 512], NoRecord::Contents(RecordError::NoRecord)),
    ] {
        let mut volume = empty();
        make_folder(&mut volume).unwrap();
        volume.write(RECORD, contents, WriteMode::Replace).unwrap();
        assert_eq!(read_record(&mut volume), Err(error));
        write_record(&mut volume, &record()).unwrap();
        assert_eq!(read_record(&mut volume), Ok(record()));
        assert_eq!(names(&mut volume), ["start.txt"]);
    }
    // A folder has the name: nothing is thrown away for the record.
    let mut volume = empty();
    make_folder(&mut volume).unwrap();
    volume.create_dir(RECORD).unwrap();
    assert!(read_record(&mut volume).is_err());
    assert_eq!(write_record(&mut volume, &record()), Err(FsError::IsAFolder));
}

#[test]
fn kernels_come_and_go() {
    let mut volume = empty();
    let contents = |version: &str| -> Vec<u8> { version.bytes().cycle().take(150_000).collect() };
    for version in ["0.5.0", "0.6.0", "0.7.0"] {
        write_kernel(&mut volume, version, &contents(version)).unwrap();
    }
    // Something that belongs to nobody who names kernels.
    volume.write("/EFI/DUFFOS/notes.txt", b"mine", WriteMode::Replace).unwrap();
    volume.write(NEW_KERNEL, b"half", WriteMode::Replace).unwrap();
    volume.create_dir("/EFI/DUFFOS/kernel-0.1.0.efi").unwrap();
    let mut found = kernels(&mut volume).unwrap();
    found.sort();
    assert_eq!(found, ["0.5.0", "0.6.0", "0.7.0"]);

    // The same version again, with other contents.
    write_kernel(&mut volume, "0.7.0", b"another").unwrap();
    let mut read = [0; 20];
    assert_eq!(volume.read_at(&kernel_path("0.7.0"), 0, &mut read), Ok(7));
    assert_eq!(volume.metadata(NEW_KERNEL), Err(FsError::NotFound));

    // The record names 0.7.0, and an update that waits.
    volume.write(NEW_KERNEL, b"half", WriteMode::Replace).unwrap();
    let mut record = record();
    record.try_version("0.6.0");
    assert_eq!(remove_other_kernels(&mut volume, &record, "0.7.0"), Ok(2));
    assert_eq!(names(&mut volume), ["kernel-0.1.0.efi", "kernel-0.6.0.efi", "kernel-0.7.0.efi", "notes.txt"]);
    assert_eq!(remove_other_kernels(&mut volume, &record, "0.7.0"), Ok(0));
    for nonsense in ["", "..", "../../x", "0 7"] {
        assert_eq!(write_kernel(&mut volume, nonsense, b"x"), Err(ProgramError::NoVersion));
    }
    assert_eq!(volume.check().unwrap().damage, None);
}

#[test]
fn the_kernel_that_runs_stays() {
    let mut volume = empty();
    for version in ["0.6.0", "0.7.0", "0.8.0-b1"] {
        write_kernel(&mut volume, version, b"kernel").unwrap();
    }
    // The firmware refuses that of 0.7.0, so another one was chosen that the
    // record does not name.
    assert_eq!(remove_other_kernels(&mut volume, &record(), "0.8.0-B1"), Ok(1));
    assert_eq!(names(&mut volume), ["kernel-0.7.0.efi", "kernel-0.8.0-b1.efi"]);
}

#[test]
fn a_kernel_there_is_no_room_for_leaves_nothing_behind() {
    let mut volume = empty();
    write_kernel(&mut volume, "0.6.0", &[1; 10_000]).unwrap();
    let free = volume.info().unwrap().free_bytes;
    let large = vec![2; free as usize + 1];
    assert_eq!(write_kernel(&mut volume, "0.7.0", &large), Err(ProgramError::File(FsError::NoSpace)));
    assert_eq!(names(&mut volume), ["kernel-0.6.0.efi"]);
    assert_eq!(volume.info().unwrap().free_bytes, free);
}

/// A disk that does wrong what it is told to.
struct Broken {
    disk: MemoryDisk,
    fault: Rc<Cell<Fault>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    /// It says that it has written the contents of a file, and has not. They
    /// are what is written in pieces of more than 4096 bytes.
    Forgets,
    /// It does not answer when it is to read, or to write.
    Reads,
    Writes,
}

impl Broken {
    fn mount(volume: Fat32<MemoryDisk>) -> (Fat32<Self>, Rc<Cell<Fault>>) {
        let fault = Rc::new(Cell::new(Fault::None));
        let disk = Self { disk: volume.into_device(), fault: fault.clone() };
        (Fat32::mount(disk, clock).unwrap(), fault)
    }
}

impl BlockDevice for Broken {
    fn sector_count(&self) -> u64 {
        self.disk.sector_count()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        if self.fault.get() == Fault::Reads {
            return Err(BlockError::Timeout);
        }
        self.disk.read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        match self.fault.get() {
            Fault::Forgets if data.len() > 4096 => Ok(()),
            Fault::Writes => Err(BlockError::Timeout),
            _ => self.disk.write(lba, data),
        }
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.disk.flush()
    }
}

#[test]
fn a_kernel_the_disk_does_not_give_back_is_not_used() {
    let (mut volume, fault) = Broken::mount(empty());
    fault.set(Fault::Forgets);
    assert_eq!(write_kernel(&mut volume, "0.7.0", &[7; 100_000]), Err(ProgramError::Differs));
    assert_eq!(kernels(&mut volume), Ok(Vec::new()));
    assert_eq!(volume.metadata(NEW_KERNEL), Err(FsError::NotFound));
}

#[test]
fn an_error_of_the_disk_is_passed_on() {
    let mut volume = empty();
    write_record(&mut volume, &record()).unwrap();
    volume.unmount().unwrap();
    let (mut volume, fault) = Broken::mount(volume);
    let error = FsError::Disk(BlockError::Timeout);
    fault.set(Fault::Reads);
    assert_eq!(read_record(&mut volume), Err(NoRecord::File(error)));
    assert_eq!(kernels(&mut volume), Err(error));
    fault.set(Fault::Writes);
    assert_eq!(write_record(&mut volume, &Record::lost()), Err(error));
    assert_eq!(write_kernel(&mut volume, "0.8.0", b"x"), Err(ProgramError::File(error)));
    fault.set(Fault::None);
    assert_eq!(read_record(&mut volume), Ok(record()));

    for (text, expected) in [
        (NoRecord::File(error).to_string(), "disk error (device did not respond)"),
        (NoRecord::Contents(RecordError::Checksum).to_string(), "its checksum is wrong"),
        (ProgramError::Differs.to_string(), "the disk gives back something else than was written"),
        (ProgramError::File(FsError::NoSpace).to_string(), "no space left"),
        (ProgramError::NoVersion.to_string(), "the name of the version cannot be used"),
    ] {
        assert_eq!(text, expected);
    }
}

#[test]
fn the_settings_for_the_start_are_one_sector_that_is_written_in_place() {
    let read = |volume: &mut Fat32<MemoryDisk>| {
        let mut bytes = [0; SECTOR_BYTES + 1];
        let read = volume.read_at(SETTINGS, 0, &mut bytes).unwrap();
        StartSettings::parse(&bytes[..read])
    };
    let mut volume = empty();
    let usual = StartSettings::default();
    // What was there before, the folder among it, does not matter.
    for contents in [None, Some(&b"screen size = 1024x768\r\n"[..]), Some(b""), Some(&[0; 4096])] {
        if let Some(contents) = contents {
            volume.write(SETTINGS, contents, WriteMode::Replace).unwrap();
        }
        write_settings(&mut volume, &usual).unwrap();
        assert_eq!(read(&mut volume), Ok(usual));
        let place = volume.runs(SETTINGS).unwrap();
        let changed = StartSettings { processors: 3, ..usual };
        write_settings(&mut volume, &changed).unwrap();
        assert_eq!((read(&mut volume), volume.runs(SETTINGS).unwrap()), (Ok(changed), place));
    }
    // What a person has written beside it stays.
    volume.write(OPTIONS, b"safe", WriteMode::Replace).unwrap();
    write_settings(&mut volume, &usual).unwrap();
    assert_eq!(volume.metadata(OPTIONS).unwrap().size, 4);
    assert_eq!(volume.check().unwrap().damage, None);
}

#[test]
fn what_the_next_start_was_asked_for_is_taken_back_in_the_same_place() {
    let read = |volume: &mut Fat32<MemoryDisk>| {
        let mut bytes = [0; SECTOR_BYTES + 1];
        let read = volume.read_at(NEXT, 0, &mut bytes).unwrap();
        next::parse(&bytes[..read])
    };
    let mut volume = empty();
    // Nobody has ever asked for anything, and that says as much as the file would.
    write_next(&mut volume, None).unwrap();
    assert_eq!(volume.metadata(NEXT), Err(FsError::NotFound));
    write_next(&mut volume, Some(Once::Safe)).unwrap();
    assert_eq!(read(&mut volume), Ok(Some(Once::Safe)));
    let place = volume.runs(NEXT).unwrap();
    for once in [Some(Once::Choices), None, None, Some(Once::Safe)] {
        write_next(&mut volume, once).unwrap();
        assert_eq!((read(&mut volume), volume.runs(NEXT).unwrap()), (Ok(once), place.clone()));
    }
    assert_eq!(volume.check().unwrap().damage, None);
}

/// The owner of a computer can sign every system on it with a key that is called after
/// one of them.
#[test]
fn whose_a_program_is_does_not_hang_on_who_has_signed_it() {
    const SIGNED: &[u8] = include_bytes!("../../../../tests/secure-boot/small-signed.efi");
    assert!(names_duffos(SIGNED), "it is in the certificate");
    let parts = Parts::of(SIGNED).unwrap();
    let small = parts.signatures.start as usize;
    let mut volume = empty();
    assert_eq!(without_entry(&mut volume), Ok(WithoutEntry::Nobody));
    // As it is, and with signatures that begin close to the end of the first piece that is
    // read from a disk and in the second one.
    for end in [small, PIECE - 1000, PIECE - 10, PIECE, PIECE + 8, 2 * PIECE + 8] {
        let mut another = SIGNED[..small].to_vec();
        another.resize(end, 0);
        another[parts.entry..parts.entry + 4].copy_from_slice(&(end as u32).to_le_bytes());
        another.extend(&SIGNED[small..]);
        // The end of what is signed, and of the program.
        let mut ours = another.clone();
        ours[end - 6..end].copy_from_slice(b"DuffOS");
        for (program, whose) in [(another, WithoutEntry::Another), (ours, WithoutEntry::DuffOs)] {
            assert_eq!(is_of_duffos(&program), whose == WithoutEntry::DuffOs, "{end}");
            write_program(&mut volume, WITHOUT_ENTRY, &program).unwrap();
            assert_eq!(without_entry(&mut volume), Ok(whose), "{end}");
        }
    }
    // Headers that name a place behind the end of the file.
    assert!(!is_of_duffos(&SIGNED[..small]));
    assert!(is_of_duffos(b"MZ, DuffOS"));
}
