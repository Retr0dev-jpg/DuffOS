//! An encrypted volume on a disk that is wearing out, or that somebody else has written to: what
//! is whole of it opens, as the kernel does it (`kernel/src/disklock.rs`).

use duffos_crypt::Encrypted;
use duffos_fs::block::{BlockDevice, BlockError, MemoryDisk, SECTOR_SIZE};
use duffos_fs::duff::{Duff, Format, format};
use duffos_fs::gpt::{GptPartition, Guid, Table};
use duffos_fs::parts;
use duffos_fs::probe::{self, Content};
use duffos_fs::{FileSystem, Timestamp, WriteMode};
use duffos_secrets::keyarea::{AREA_BYTES, COPIES, DATA_START, KeyArea, Kind, SLOT_RANDOM, Slot, VolumeKey, places};
use duffos_secrets::password::{Block, Strength};

/// So little work that nobody waits for it.
const LITTLE: Strength = Strength { memory_kib: 8, rounds: 1 };
const PASSWORD: &[u8] = b"Quark-7-Zebra";
const MADE: Timestamp = Timestamp { year: 2026, month: 12, day: 26, hour: 11, minute: 0, second: 0 };
/// The partition ends with a sector that is no part of a whole unit.
const SECTORS: u64 = 32 * 2048 + 1;
/// The first sector of the second copy.
const LAST: u64 = SECTORS - 1 - 8;

fn clock() -> Timestamp {
    MADE
}

fn memory(bytes: usize) -> Option<Vec<Block>> {
    Some(vec![Block::new(); bytes / size_of::<Block>()])
}

/// A disk with sectors that cannot be read until they are written again.
#[derive(Clone)]
struct Worn {
    disk: MemoryDisk,
    unreadable: Vec<u64>,
}

impl BlockDevice for Worn {
    fn sector_count(&self) -> u64 {
        self.disk.sector_count()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        let asked = lba..lba + (buffer.len() / SECTOR_SIZE) as u64;
        if self.unreadable.iter().any(|sector| asked.contains(sector)) {
            return Err(BlockError::DeviceError);
        }
        self.disk.read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        let written = lba..lba + (data.len() / SECTOR_SIZE) as u64;
        self.unreadable.retain(|sector| !written.contains(sector));
        self.disk.write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.disk.flush()
    }
}

/// An encrypted volume with a letter in it.
fn encrypted() -> MemoryDisk {
    let mut disk = MemoryDisk::new(SECTORS);
    let mut key = VolumeKey::empty();
    key.iter_mut().zip(1..).for_each(|(byte, number)| *byte = number);
    let mut area = KeyArea::new([3; 16], SECTORS * SECTOR_SIZE as u64).unwrap();
    let slot = Slot { kind: Kind::Password, user: 1, name: "" };
    area.add(slot, PASSWORD, &key, &[9; SLOT_RANDOM], LITTLE, &mut [Block::new(); 8]).unwrap();
    area.write(|place, copy| disk.write(place / SECTOR_SIZE as u64, copy)).unwrap();
    let mut data = Encrypted::open(&mut disk, &key, area.data()).unwrap();
    format(&mut data, &Format { label: "DUFFOS", id: [7; 16], made: MADE, owner: 1 }, &mut |_, _| {}).unwrap();
    let mut volume = Duff::mount(data, clock).unwrap();
    volume.write("/letter.txt", b"To Eve", WriteMode::Replace).unwrap();
    volume.unmount().unwrap();
    drop(volume);
    disk
}

/// Opens the volume, puts the copies of the key area right, and reads the letter.
fn letter(disk: &mut Worn) -> Vec<u8> {
    let mut copies = [[0; AREA_BYTES]; COPIES];
    for (copy, place) in copies.iter_mut().zip(places(SECTORS * SECTOR_SIZE as u64).unwrap()) {
        match disk.read(place / SECTOR_SIZE as u64, copy) {
            // It is one that is not there.
            Err(BlockError::DeviceError) => copy.fill(0),
            result => result.unwrap(),
        }
    }
    let mut area = KeyArea::read(SECTORS * SECTOR_SIZE as u64, &copies[0], &copies[1]).unwrap();
    let (_, key) = area.open(PASSWORD, Kind::Password, memory).unwrap();
    if area.has_to_be_written() {
        area.write(|place, copy| disk.write(place / SECTOR_SIZE as u64, copy)).unwrap();
    }
    let mut volume = Duff::mount(Encrypted::open(disk, &key, area.data()).unwrap(), clock).unwrap();
    let mut text = vec![0; 6];
    assert_eq!(volume.read_at("/letter.txt", 0, &mut text).unwrap(), 6);
    text
}

/// The rest is whole, and the password opens it. So it has to be asked for.
#[test]
fn one_sector_that_cannot_be_read_does_not_hide_the_volume() {
    let good = encrypted();
    let volume = DATA_START / SECTOR_SIZE as u64;
    for unreadable in [0, 7, 8, 100, 255, 256, volume, LAST, LAST + 7, LAST - 8] {
        let mut disk = Worn { disk: good.clone(), unreadable: vec![unreadable] };
        assert_eq!(probe::look(&mut disk), Ok(Content::Encrypted), "sector {unreadable}");
        assert_eq!(letter(&mut disk), b"To Eve", "sector {unreadable}");
        // What there is a copy of was written again. Nobody writes to what is not in use, and the
        // copy at the end of the file system waits for a check.
        let waits = (8..volume).contains(&unreadable) || unreadable == LAST - 8;
        assert_eq!(disk.unreadable.is_empty(), !waits, "sector {unreadable}");
        let data = DATA_START as usize..LAST as usize * SECTOR_SIZE;
        assert!(disk.disk.as_slice()[data.clone()] == good.as_slice()[data], "sector {unreadable}");
    }
    // Both copies, or all that is in front of the volume.
    let mut disk = Worn { disk: good.clone(), unreadable: vec![0, LAST] };
    assert_eq!(probe::look(&mut disk), Err(BlockError::DeviceError));
    let mut disk = Worn { disk: good, unreadable: (0..volume).collect() };
    assert_eq!(probe::look(&mut disk), Ok(Content::Encrypted));
    assert_eq!(letter(&mut disk), b"To Eve");
}

/// On a stick or a second disk every partition is looked at, and what nobody knows is not offered
/// to be opened.
#[test]
fn a_stick_with_such_a_sector_is_offered() {
    const FIRST: u64 = 2048;
    let volume = encrypted();
    let mut disk = MemoryDisk::new(volume.sector_count() + 2 * FIRST);
    let mut table = Table::new(&disk, Guid([9; 16])).unwrap();
    let (type_guid, unique_guid) = (Guid::DUFFOS_DATA, Guid([1; 16]));
    let last_lba = FIRST + volume.sector_count() - 1;
    table.add(&GptPartition { number: 0, type_guid, unique_guid, first_lba: FIRST, last_lba, name: "x".into() }).unwrap();
    table.write(&mut disk).unwrap();
    disk.write(FIRST, volume.as_slice()).unwrap();
    for unreadable in [vec![], vec![FIRST], vec![FIRST + 3], vec![1, FIRST], vec![FIRST + LAST]] {
        let found = parts::find(&mut Worn { disk: disk.clone(), unreadable: unreadable.clone() }).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].content, found[0].is_unreadable), (Content::Encrypted, false), "{unreadable:?}");
    }
    let found = parts::find(&mut Worn { disk, unreadable: vec![FIRST, FIRST + LAST] }).unwrap();
    assert_eq!((found[0].content, found[0].is_unreadable), (Content::Unknown, true));
}

/// What another system has written in front counts, everywhere but at the start of the system. The
/// volume is still there for whoever looks behind it.
#[test]
fn a_boot_sector_in_front_is_what_the_partition_is() {
    let mut disk = Worn { disk: encrypted(), unreadable: Vec::new() };
    let mut boot = [0; SECTOR_SIZE];
    boot[3..11].copy_from_slice(b"NTFS    ");
    boot[510..].copy_from_slice(&[0x55, 0xAA]);
    disk.write(0, &boot).unwrap();
    // It has a copy of its own in the last sector of the partition, behind the key area.
    disk.write(LAST + 7, &boot).unwrap();
    assert_eq!(probe::look(&mut disk), Ok(Content::Ntfs));
    assert_eq!(letter(&mut disk), b"To Eve");
}
