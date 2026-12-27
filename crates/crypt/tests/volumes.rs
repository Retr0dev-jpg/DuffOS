//! Both file systems on an encrypted disk, next to themselves on a plain one: each is told the
//! same, and what comes of it has to be the same to the last byte and to the last flush. So
//! whatever the tests of the file systems have found out about them, above all what a power cut
//! leaves of a volume, holds for an encrypted one as well.

use std::cell::RefCell;
use std::rc::Rc;

use duffos_crypt::{Encrypted, UNIT};
use duffos_fs::block::{BlockDevice, BlockError, MemoryDisk, SECTOR_SIZE};
use duffos_fs::duff::{self, Duff};
use duffos_fs::fat32::{self, Fat32};
use duffos_fs::{FileSystem, FsError, Timestamp, VolumeKind, WriteMode};

const MADE: Timestamp = Timestamp { year: 2026, month: 12, day: 23, hour: 11, minute: 0, second: 0 };
/// Where the volume begins on the disk under the cipher, in sectors.
const FIRST: u64 = 2048;

fn clock() -> Timestamp {
    MADE
}

fn key() -> [u8; 64] {
    std::array::from_fn(|index| (index * index + 5) as u8)
}

/// A small deterministic generator, so that failures can be reproduced.
struct Rng(u64);

impl Rng {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }
}

/// Something that reaches the medium, or makes sure that it does: the first sector and how
/// many there are, or `None` for a flush.
type Asked = Option<(u64, usize)>;

/// A disk that writes down what it is asked to change.
#[derive(Clone)]
struct Recorder {
    disk: Rc<RefCell<MemoryDisk>>,
    asked: Rc<RefCell<Vec<Asked>>>,
    sector_bytes: u32,
}

impl Recorder {
    fn new(sectors: u64, sector_bytes: u32) -> Self {
        Self { disk: Rc::new(RefCell::new(MemoryDisk::new(sectors))), asked: Rc::default(), sector_bytes }
    }
}

impl BlockDevice for Recorder {
    fn sector_count(&self) -> u64 {
        self.disk.borrow().sector_count()
    }

    fn native_sector_bytes(&self) -> u32 {
        self.sector_bytes
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        self.disk.borrow_mut().read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        self.asked.borrow_mut().push(Some((lba, data.len() / SECTOR_SIZE)));
        self.disk.borrow_mut().write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.asked.borrow_mut().push(None);
        self.disk.borrow_mut().flush()
    }
}

/// Makes a volume on a disk.
fn format(device: &mut impl BlockDevice, kind: VolumeKind) {
    match kind {
        VolumeKind::Fat32 => {
            let format = fat32::Format { label: "SAFE", serial: 1, hidden_sectors: 0, cluster_bytes: None, made: MADE };
            fat32::format(device, &format, &mut |_, _| {}).unwrap();
        }
        VolumeKind::Duff => {
            let format = duff::Format { label: "SAFE", id: [7; 16], made: MADE, owner: 1 };
            duff::format(device, &format, &mut |_, _| {}).unwrap();
        }
    }
}

fn mount<'a>(device: impl BlockDevice + 'a, kind: VolumeKind) -> Box<dyn FileSystem + 'a> {
    match kind {
        VolumeKind::Fat32 => Box::new(Fat32::mount(device, clock).unwrap()),
        VolumeKind::Duff => Box::new(Duff::mount(device, clock).unwrap()),
    }
}

/// One thing that somebody does with his files, whichever volume they are on. What cannot be
/// done has to be refused on both, for the same reason.
fn step(volume: &mut dyn FileSystem, what: usize, names: [&str; 2], data: &[u8]) -> Result<Vec<u8>, FsError> {
    let [one, other] = names;
    match what {
        0..=2 => volume.write(one, data, WriteMode::Replace)?,
        3..=5 => volume.write(one, data, WriteMode::Append)?,
        6 => volume.create_dir(one)?,
        7 => volume.remove(one)?,
        8 => volume.rename(one, other)?,
        9 => volume.sync()?,
        _ => {
            let mut buffer = vec![0; 70_000];
            let read = volume.read_at(one, (data.len() / 2) as u64, &mut buffer)?;
            buffer.truncate(read);
            return Ok(buffer);
        }
    }
    Ok(Vec::new())
}

/// What an encrypted volume holds, read from the disk below by itself.
fn decrypted(disk: &Recorder, sectors: u64) -> Vec<u8> {
    let data = FIRST * SECTOR_SIZE as u64..(FIRST + sectors) * SECTOR_SIZE as u64;
    let mut volume = Encrypted::open(disk.clone(), &key(), data).unwrap();
    let mut bytes = vec![0; sectors as usize * SECTOR_SIZE];
    volume.read(0, &mut bytes).unwrap();
    bytes
}

#[test]
fn both_file_systems_do_on_it_what_they_do_on_a_plain_disk() {
    const NAMES: [&str; 6] =
        ["/a.txt", "/Letters", "/Letters/to Bruno.txt", "/Letters/Grüße.txt", "/a much longer name than others.bin", "/b"];
    for (kind, sector_bytes, mib) in [
        (VolumeKind::Duff, 512, 8),
        (VolumeKind::Duff, 4096, 8),
        (VolumeKind::Fat32, 512, 40),
        (VolumeKind::Fat32, 4096, 264),
    ] {
        let sectors = mib * 2048;
        let plain = Recorder::new(sectors, sector_bytes);
        let below = Recorder::new(FIRST + sectors + 1, sector_bytes);
        let data = FIRST * SECTOR_SIZE as u64..(FIRST + sectors) * SECTOR_SIZE as u64;
        let mut encrypted = Encrypted::open(below.clone(), &key(), data).unwrap();
        assert_eq!(encrypted.native_sector_bytes(), sector_bytes);
        // Both begin with nothing but zeros. What nobody has ever written would be something else
        // when it is decrypted.
        encrypted.write(0, &vec![0; sectors as usize * SECTOR_SIZE]).unwrap();
        format(&mut plain.clone(), kind);
        format(&mut encrypted, kind);
        // A long write is told to the disk in several pieces when it is encrypted. That is so only
        // while a volume is made and in the middle of a file.
        plain.asked.take();
        below.asked.take();

        let mut dice = Rng(4711 + mib);
        let mut volumes = [mount(plain.clone(), kind), mount(encrypted, kind)];
        for turn in 0..400 {
            let what = dice.below(12);
            let names = [NAMES[dice.below(NAMES.len())], NAMES[dice.below(NAMES.len())]];
            let most = if dice.below(8) == 0 { 60_000 } else { 3000 };
            let data = vec![turn as u8; dice.below(most)];
            let [one, other] = volumes.each_mut().map(|volume| step(&mut **volume, what, names, &data));
            assert_eq!(one, other, "{kind:?}, turn {turn}: {what} with {names:?}");
            assert_eq!(on_the_medium(&plain, 0), on_the_medium(&below, FIRST), "{kind:?}, turn {turn}: {what}");
        }
        for volume in &mut volumes {
            volume.unmount().unwrap();
        }
        drop(volumes);
        assert_eq!(on_the_medium(&plain, 0), on_the_medium(&below, FIRST));
        let plain = plain.disk.borrow().as_slice().to_vec();
        assert!(decrypted(&below, sectors) == plain, "{kind:?} with sectors of {sector_bytes} bytes");
        // And what is really there is nothing that anybody could read. All of it is at the start.
        let below = below.disk.borrow().as_slice()[..9 * 1024 * 1024].to_vec();
        for text in [&b"Letters"[..], b"to Bruno", b"SAFE"] {
            assert!(!below.windows(text.len()).any(|part| part == text), "{}", String::from_utf8_lossy(text));
        }
    }
}

/// What a disk was asked since the last time, in the order in which it was: pieces that follow
/// each other on the disk with no flush between them are one, and `first` is where the volume
/// begins on it.
fn on_the_medium(disk: &Recorder, first: u64) -> Vec<Asked> {
    let mut all: Vec<Asked> = Vec::new();
    for asked in disk.asked.take() {
        match (all.last_mut(), asked) {
            (Some(Some((lba, count))), Some((next, more))) if *lba + *count as u64 == next - first => *count += more,
            (_, Some((lba, count))) => all.push(Some((lba - first, count))),
            (_, None) => all.push(None),
        }
    }
    assert!(first.is_multiple_of((UNIT / SECTOR_SIZE) as u64));
    all
}
