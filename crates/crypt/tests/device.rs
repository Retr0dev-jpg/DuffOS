//! Tests of the encrypted disk: next to a plain one that is told the same, next
//! to the bytes that are really on the disk below, and with a volume on it that
//! is locked and opened as the system does it.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use duffos_crypt::{Encrypted, UNIT, UNITS_AT_ONCE, UNITS_WITHOUT_HEAP};
use duffos_fs::block::{BlockDevice, BlockError, MemoryDisk, Partition, SECTOR_SIZE, Whole};
use duffos_fs::fat32::{Fat32, Format, format};
use duffos_fs::parts;
use duffos_fs::probe::{self, Content};
use duffos_fs::{FileSystem, Timestamp, WriteMode};
use duffos_secrets::keyarea::{self, AREA_BYTES, DATA_START, KeyArea, KeyAreaError, Kind, Slot, VolumeKey};
use duffos_secrets::password::{Block, Strength};
use duffos_secrets::recovery;

/// A small deterministic generator, so that failures can be reproduced.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }

    /// Below one of these limits, whichever it is.
    fn below_one_of<const LIMITS: usize>(&mut self, limits: [usize; LIMITS]) -> usize {
        let limit = limits[self.below(LIMITS)];
        self.below(limit)
    }

    fn fill(&mut self, bytes: &mut [u8]) {
        bytes.fill_with(|| (self.next() >> 24) as u8);
    }

    fn bytes(&mut self, length: usize) -> Vec<u8> {
        let mut bytes = vec![0; length];
        self.fill(&mut bytes);
        bytes
    }
}

fn key() -> [u8; 64] {
    std::array::from_fn(|index| (index * index + 5) as u8)
}

/// Something a disk was asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Asked {
    Read(Range<u64>),
    Write(u64, Vec<u8>),
    Flush,
}

/// A disk that writes down what it is asked for. A clone is the same disk once
/// more, for whoever wants to look at it meanwhile.
#[derive(Clone)]
struct Recorder {
    disk: Rc<RefCell<MemoryDisk>>,
    asked: Rc<RefCell<Vec<Asked>>>,
}

impl Recorder {
    fn new(image: Vec<u8>) -> Self {
        Self {
            disk: Rc::new(RefCell::new(MemoryDisk::from_vec(image))),
            asked: Rc::default(),
        }
    }

    fn image(&self) -> Vec<u8> {
        self.disk.borrow().as_slice().to_vec()
    }

    /// What it was asked for since the last time.
    fn asked(&self) -> Vec<Asked> {
        self.asked.take()
    }
}

impl BlockDevice for Recorder {
    fn sector_count(&self) -> u64 {
        self.disk.borrow().sector_count()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        self.asked.borrow_mut().push(Asked::Read(lba..lba + (buffer.len() / SECTOR_SIZE) as u64));
        self.disk.borrow_mut().read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        self.asked.borrow_mut().push(Asked::Write(lba, data.to_vec()));
        self.disk.borrow_mut().write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.asked.borrow_mut().push(Asked::Flush);
        self.disk.borrow_mut().flush()
    }
}

/// Reads all of a disk.
fn contents(disk: &mut dyn BlockDevice) -> Vec<u8> {
    let mut contents = vec![0; disk.sector_count() as usize * SECTOR_SIZE];
    disk.read(0, &mut contents).unwrap();
    contents
}

/// The range of bytes these sectors have.
fn bytes_of(first: usize, count: usize) -> Range<usize> {
    first * SECTOR_SIZE..(first + count) * SECTOR_SIZE
}

#[test]
fn a_request_touches_its_own_sectors_and_no_other() {
    // Four units with something else before and behind them.
    const SECTORS: usize = 32;
    const FIRST: usize = 16;
    let old = Rng(1).bytes(64 * SECTOR_SIZE);
    let data = (FIRST * SECTOR_SIZE) as u64..((FIRST + SECTORS) * SECTOR_SIZE) as u64;
    let plain = contents(&mut Encrypted::open(MemoryDisk::from_vec(old.clone()), &key(), data.clone()).unwrap());
    let new = Rng(2).bytes(SECTORS * SECTOR_SIZE);
    for first in 0..=SECTORS {
        for count in 0..=SECTORS - first {
            let (disk, place) = (Recorder::new(old.clone()), bytes_of(first, count));
            let below = (FIRST + first) as u64;
            let mut encrypted = Encrypted::open(disk.clone(), &key(), data.clone()).unwrap();
            assert_eq!(encrypted.sector_count(), SECTORS as u64);
            assert_eq!(disk.asked(), []);

            let mut buffer = vec![0xEE; place.len()];
            encrypted.read(first as u64, &mut buffer).unwrap();
            assert!(buffer == plain[place.clone()], "{count} from {first}");
            assert_eq!(disk.asked(), [Asked::Read(below..below + count as u64)]);

            encrypted.write(first as u64, &new[place.clone()]).unwrap();
            let image = disk.image();
            let written = bytes_of(FIRST + first, count);
            match &disk.asked()[..] {
                [] => assert_eq!(count, 0),
                [Asked::Write(lba, bytes)] => {
                    assert_eq!((*lba, bytes.len()), (below, place.len()));
                    assert!(*bytes == image[written.clone()]);
                }
                other => panic!("{count} at {first}: {other:?}"),
            }
            // Byte by byte: nothing beside them, neither of the disk nor of
            // what is around it.
            assert!(image[..written.start] == old[..written.start], "{count} at {first}");
            assert!(image[written.end..] == old[written.end..], "{count} at {first}");
            for sector in 0..count {
                let sector = bytes_of(FIRST + first + sector, 1);
                assert!(image[sector.clone()] != old[sector], "{count} at {first}");
            }
            let mut expected = plain.clone();
            expected[place.clone()].copy_from_slice(&new[place]);
            assert!(contents(&mut encrypted) == expected, "{count} at {first}");
        }
    }
}

#[test]
fn it_behaves_like_a_plain_disk() {
    const SECTORS: usize = 4096;
    const FIRST: usize = 40;
    for native in [512, 4096] {
        let mut dice = Rng(0x0D1C_E000 + u64::from(native));
        let old = dice.bytes((FIRST + SECTORS + 24) * SECTOR_SIZE);
        let mut disk = MemoryDisk::from_vec(old.clone()).with_sectors_of(native);
        {
            let whole = Whole::new(&mut disk).unwrap();
            let data = (FIRST * SECTOR_SIZE) as u64..((FIRST + SECTORS) * SECTOR_SIZE) as u64;
            let mut encrypted = Encrypted::open(whole, &key(), data).unwrap();
            assert_eq!(encrypted.native_sector_bytes(), native);
            let mut plain = MemoryDisk::from_vec(contents(&mut encrypted));
            for _ in 0..3000 {
                // Mostly small ones, and some that are longer than what is
                // written at once.
                let count = 1 + dice.below_one_of([8, 8, 40, 500]);
                let lba = dice.below(SECTORS - count + 1) as u64;
                let mut one = vec![0; count * SECTOR_SIZE];
                if dice.below(2) == 0 {
                    let mut other = one.clone();
                    encrypted.read(lba, &mut one).unwrap();
                    plain.read(lba, &mut other).unwrap();
                    assert!(one == other, "{count} from {lba}");
                } else {
                    dice.fill(&mut one);
                    encrypted.write(lba, &one).unwrap();
                    plain.write(lba, &one).unwrap();
                }
            }
            encrypted.flush().unwrap();
            assert!(contents(&mut encrypted) == plain.as_slice());
        }
        let data = bytes_of(FIRST, SECTORS);
        assert!(disk.as_slice()[..data.start] == old[..data.start]);
        assert!(disk.as_slice()[data.end..] == old[data.end..]);
    }
}

#[test]
fn a_long_write_goes_in_order_and_in_whole_pieces() {
    let disk = Recorder::new(vec![0; 1024 * SECTOR_SIZE]);
    let mut encrypted = Encrypted::open(disk.clone(), &key(), 4096..512 * 1024).unwrap();
    // 200 KiB from the fourth sector on.
    encrypted.write(3, &vec![1; 400 * SECTOR_SIZE]).unwrap();
    encrypted.flush().unwrap();
    let asked: Vec<_> = disk
        .asked()
        .iter()
        .map(|asked| match asked {
            Asked::Write(lba, data) => (*lba - 8, data.len() / SECTOR_SIZE),
            Asked::Flush => (0, 0),
            Asked::Read(_) => panic!("nothing has to be read for it"),
        })
        .collect();
    assert_eq!(asked, [(3, 125), (128, 128), (256, 128), (384, 19), (0, 0)]);
}

#[test]
fn a_power_cut_leaves_what_it_leaves_of_a_plain_disk() {
    // The same writes go to both. Of each disk any choice of the sectors is on
    // the medium that were written since the last flush: the same choice for
    // both. What can be read then is the same. So whatever a file system
    // promises for a plain disk holds on an encrypted one.
    const SECTORS: usize = 512;
    let mut dice = Rng(99);
    let below = Recorder::new(dice.bytes(SECTORS * SECTOR_SIZE));
    let data = 0..(SECTORS * SECTOR_SIZE) as u64;
    let mut encrypted = Encrypted::open(below.clone(), &key(), data.clone()).unwrap();
    let above = Recorder::new(contents(&mut encrypted));
    let mut media = [below.image(), above.image()];
    below.asked();
    for round in 0..300 {
        let mut above = above.clone();
        let mut pending: [Vec<(usize, Vec<u8>)>; 2] = Default::default();
        for _ in 0..1 + dice.below(5) {
            let count = 1 + dice.below_one_of([1, 8, 200]);
            let lba = dice.below(SECTORS - count + 1) as u64;
            let new = dice.bytes(count * SECTOR_SIZE);
            encrypted.write(lba, &new).unwrap();
            above.write(lba, &new).unwrap();
        }
        encrypted.flush().unwrap();
        above.flush().unwrap();
        for (disk, pending) in [&below, &above].into_iter().zip(&mut pending) {
            let mut asked = disk.asked();
            assert_eq!(asked.pop(), Some(Asked::Flush));
            for asked in asked {
                let Asked::Write(lba, data) = asked else { panic!("{asked:?}") };
                pending.extend((lba as usize..).zip(data.chunks(SECTOR_SIZE).map(<[u8]>::to_vec)));
            }
        }
        // Sector by sector they were told the same things in the same order.
        let order = |pending: &[(usize, Vec<u8>)]| pending.iter().map(|(lba, _)| *lba).collect::<Vec<_>>();
        assert_eq!(order(&pending[0]), order(&pending[1]), "round {round}");
        for _ in 0..8 {
            let arrived: Vec<bool> = pending[0].iter().map(|_| dice.below(2) == 0).collect();
            let [mut left_below, left_above] = [0, 1].map(|which| {
                let mut left = media[which].clone();
                for ((lba, sector), _) in pending[which].iter().zip(&arrived).filter(|(_, arrived)| **arrived) {
                    left[bytes_of(*lba, 1)].copy_from_slice(sector);
                }
                MemoryDisk::from_vec(left)
            });
            let mut opened = Encrypted::open(&mut left_below, &key(), data.clone()).unwrap();
            assert!(contents(&mut opened) == left_above.as_slice(), "round {round}");
        }
        media = [below.image(), above.image()];
    }
}

#[test]
fn the_wrong_key_gives_rubbish_and_no_panic() {
    let zeros = vec![0; 256 * SECTOR_SIZE];
    let data = 0..zeros.len() as u64;
    let mut disk = MemoryDisk::from_vec(zeros.clone());
    Encrypted::open(&mut disk, &key(), data.clone()).unwrap().write(0, &zeros).unwrap();
    for bit in 0..512 {
        let mut other = key();
        other[bit / 8] ^= 1 << (bit % 8);
        let mut opened = Encrypted::open(&mut disk, &other, data.clone()).unwrap();
        let read = contents(&mut opened);
        // Zeros were written. Of random bytes one in 256 is zero.
        let zeros = read.iter().filter(|byte| **byte == 0).count();
        assert!((200..900).contains(&zeros), "bit {bit}: {zeros} zeros");
        assert_eq!(probe::look(&mut opened), Ok(Content::Unknown), "bit {bit}");
        assert!(Fat32::mount(opened, clock).is_err());
    }
}

#[test]
fn a_disk_that_cannot_be_is_refused() {
    let open = |key: &[u8; 64], data| Encrypted::open(MemoryDisk::new(80), key, data).map(|_| ());
    assert_eq!(open(&key(), 0..40960), Ok(()));
    assert_eq!(open(&key(), 36864..40960), Ok(()));
    let reversed = Range { start: 8192, end: 4096 };
    for data in [0..0, 4096..4096, reversed, 0..512, 512..4608, 512..8192, 4096..8193, 0..45056] {
        assert_eq!(open(&key(), data.clone()), Err(BlockError::OutOfRange), "{data:?}");
    }
    for data in [40960..45056, 0..u64::MAX, 0..u64::MAX - 4095] {
        assert_eq!(open(&key(), data.clone()), Err(BlockError::OutOfRange), "{data:?}");
    }
    // The key nobody has filled in, and any other with two halves alike.
    assert_eq!(open(&[0; 64], 0..4096), Err(BlockError::Unsupported));
    assert_eq!(open(&std::array::from_fn(|index| index as u8 % 32), 0..4096), Err(BlockError::Unsupported));
}

#[test]
fn errors_come_through() {
    let mut disk = MemoryDisk::new(80);
    {
        let mut encrypted = Encrypted::open(&mut disk, &key(), 4096..12288).unwrap();
        let mut sector = [0; SECTOR_SIZE];
        assert_eq!(encrypted.read(16, &mut sector), Err(BlockError::OutOfRange));
        assert_eq!(encrypted.write(16, &sector), Err(BlockError::OutOfRange));
        assert_eq!(encrypted.write(15, &[0; 2 * SECTOR_SIZE]), Err(BlockError::OutOfRange));
        assert_eq!(encrypted.write(u64::MAX, &sector), Err(BlockError::OutOfRange));
        assert_eq!(encrypted.read(0, &mut sector[..100]), Err(BlockError::OutOfRange));
        assert_eq!(encrypted.write(0, &sector[..100]), Err(BlockError::OutOfRange));
    }
    assert_eq!(disk.writes, 0);
    disk.fail_with = Some(BlockError::Removed);
    let mut encrypted = Encrypted::open(&mut disk, &key(), 4096..12288).unwrap();
    assert_eq!(encrypted.read(1, &mut [0; 5120]), Err(BlockError::Removed));
    assert_eq!(encrypted.write(1, &[0; 5120]), Err(BlockError::Removed));
    assert_eq!(encrypted.flush(), Err(BlockError::Removed));
}

#[test]
fn it_is_opened_once_more_without_the_key() {
    let mut disk = MemoryDisk::new(80);
    let told = [7; 2 * SECTOR_SIZE];
    let (cipher, place) = {
        let mut encrypted = Encrypted::open(&mut disk, &key(), 8192..40960).unwrap();
        encrypted.write(3, &told).unwrap();
        (encrypted.cipher(), encrypted.place())
    };
    let plain = contents(&mut Encrypted::open(&mut disk, &key(), 8192..40960).unwrap());
    let mut again = Encrypted::with_cipher(&mut disk, cipher.clone(), place).unwrap();
    assert_eq!(contents(&mut again), plain);
    assert_eq!(plain[3 * SECTOR_SIZE..][..told.len()], told);
    // Another disk may be smaller than the one of before.
    for place in [(16, 65), (81, 0), (u64::MAX, 2)] {
        let refused = Encrypted::with_cipher(MemoryDisk::new(80), cipher.clone(), place).map(|_| ());
        assert_eq!(refused, Err(BlockError::OutOfRange), "{place:?}");
    }
}

#[test]
fn units_from_many_places_are_what_a_long_piece_is() {
    const UNITS: usize = 20;
    let old = Rng(3).bytes(24 * UNIT);
    let data = UNIT as u64..((UNITS + 1) * UNIT) as u64;
    let new = Rng(4).bytes(UNITS * UNIT);
    let unit_of = |index: usize| &new[index * UNIT..(index + 1) * UNIT];
    for (first, count) in [(0, 1), (0, UNITS_AT_ONCE), (3, 7), (4, 16), (19, 1), (20, 0)] {
        let (disk, other) = (Recorder::new(old.clone()), Recorder::new(old.clone()));
        let mut encrypted = Encrypted::open(disk.clone(), &key(), data.clone()).unwrap();
        encrypted.write_units(first as u64, count, |index, unit| unit.copy_from_slice(unit_of(first + index))).unwrap();
        let mut in_one_piece = Encrypted::open(other.clone(), &key(), data.clone()).unwrap();
        in_one_piece.write((first * 8) as u64, &new[first * UNIT..(first + count) * UNIT]).unwrap();
        assert!(disk.image() == other.image(), "{count} from {first}");
        // One request for all of them.
        assert_eq!(disk.asked().len(), 1);

        let mut found = Vec::new();
        encrypted.read_units(first as u64, count, |index, unit| found.push((index, *unit))).unwrap();
        assert_eq!(disk.asked(), [Asked::Read(((first + 1) * 8) as u64..((first + 1 + count) * 8) as u64)]);
        assert_eq!(found.len(), count);
        assert!(found.iter().enumerate().all(|(at, (index, unit))| at == *index && unit == unit_of(first + at)));
    }
}

#[test]
fn units_that_are_not_there_are_neither_read_nor_written() {
    let mut disk = MemoryDisk::new(320);
    {
        let mut encrypted = Encrypted::open(&mut disk, &key(), 4096..163_840).unwrap();
        for (first, count) in [(39, 1), (38, 2), (0, UNITS_AT_ONCE + 1), (u64::MAX, 1), (u64::MAX / 8, 1)] {
            let wrong = Err(BlockError::OutOfRange);
            assert_eq!(encrypted.write_units(first, count, |_, _| panic!("nothing is put there")), wrong);
            assert_eq!(encrypted.read_units(first, count, |_, _| panic!("nothing is there")), wrong);
        }
    }
    assert_eq!(disk.writes, 0);
    disk.fail_with = Some(BlockError::Removed);
    let mut encrypted = Encrypted::open(&mut disk, &key(), 4096..163_840).unwrap();
    assert_eq!(encrypted.write_units(0, 1, |_, unit| unit.fill(1)), Err(BlockError::Removed));
    assert_eq!(encrypted.read_units(0, 1, |_, _| panic!("nothing was read")), Err(BlockError::Removed));
}

#[test]
fn the_form_without_a_heap_is_the_same_disk() {
    // The report of a panic is written with it. The kernel hands the disk from one task
    // to another, too, and the cipher to whoever keeps it for the report.
    fn can_be_sent<T: Send>(_: &T) {}
    fn can_be_shared<T: Sync>(_: &T) {}
    const FIRST: usize = 3;
    const SECTORS: usize = 64;
    let mut dice = Rng(31);
    let mut disk = MemoryDisk::from_vec(dice.bytes((FIRST + SECTORS + 5) * SECTOR_SIZE));
    let old = disk.clone();
    let mut plain = {
        let mut inside = Partition::new(&mut disk, FIRST as u64, SECTORS as u64).unwrap();
        contents(&mut Encrypted::open(&mut inside, &key(), 0..(SECTORS * SECTOR_SIZE) as u64).unwrap())
    };
    // Whatever begins where: a file on FAT32 may begin in the middle of a unit.
    let mut buffer = [[0xEE; UNIT]; UNITS_WITHOUT_HEAP];
    for (first, count) in (0..=SECTORS).flat_map(|first| [1, 8, 9, 23].map(|count| (first, count))) {
        if first + count > SECTORS {
            continue;
        }
        let (place, new) = (bytes_of(first, count), dice.bytes(count * SECTOR_SIZE));
        let inside = Partition::new(&mut disk, FIRST as u64, SECTORS as u64).unwrap();
        let mut whole = Encrypted::open(inside, &key(), 0..(SECTORS * SECTOR_SIZE) as u64).unwrap();
        can_be_sent(&whole);
        let mut read = vec![0; new.len()];
        whole.read(first as u64, &mut read).unwrap();
        assert!(read == plain[place.clone()], "{count} from {first}");
        let (cipher, at) = (whole.cipher(), whole.place());
        can_be_shared(&cipher);
        assert_eq!(at, (0, SECTORS as u64));
        drop(whole);

        let mut small = Encrypted::without_heap(&mut disk, &cipher, (FIRST as u64, SECTORS as u64), &mut buffer).unwrap();
        small.write(first as u64, &new).unwrap();
        plain[place].copy_from_slice(&new);
        assert!(contents(&mut small) == plain, "{count} at {first}");
        assert_eq!(small.write(SECTORS as u64, &new[..SECTOR_SIZE]), Err(BlockError::OutOfRange));
    }
    let ends = [bytes_of(0, FIRST), bytes_of(FIRST + SECTORS, 5)];
    assert!(ends.into_iter().all(|end| disk.as_slice()[end.clone()] == old.as_slice()[end]));
    let cipher = Encrypted::open(MemoryDisk::new(8), &key(), 0..4096).unwrap().cipher();
    for place in [(0, 9), (9, 1), (u64::MAX, 1)] {
        let refused = Encrypted::without_heap(MemoryDisk::new(8), &cipher, place, &mut buffer).map(|_| ());
        assert_eq!(refused, Err(BlockError::OutOfRange));
    }
}

// --- A whole volume -------------------------------------------------------

const MADE: Timestamp = Timestamp { year: 2026, month: 12, day: 23, hour: 11, minute: 0, second: 0 };

fn clock() -> Timestamp {
    MADE
}

/// So little work that nobody waits for it.
const LITTLE: Strength = Strength { memory_kib: 8, rounds: 1 };

/// The disk is one partition, with a piece at the end that is no whole unit.
const PARTITION: u64 = 43 * 1024 * 1024 + AREA_BYTES as u64 + 3 * SECTOR_SIZE as u64;

fn memory_of(bytes: usize) -> Option<Vec<Block>> {
    Some(vec![Block::new(); bytes / size_of::<Block>()])
}

/// What is in the two places of the key area.
fn read_area(disk: &mut MemoryDisk) -> Result<KeyArea, KeyAreaError> {
    let [copy_1, copy_2] = keyarea::places(PARTITION).unwrap().map(|place| {
        let mut copy = [0; AREA_BYTES];
        disk.read(place / SECTOR_SIZE as u64, &mut copy).unwrap();
        copy
    });
    KeyArea::read(PARTITION, &copy_1, &copy_2)
}

fn mount<'a>(disk: &'a mut MemoryDisk, key: &VolumeKey, data: Range<u64>) -> Fat32<Encrypted<&'a mut MemoryDisk>> {
    Fat32::mount(Encrypted::open(disk, key, data).unwrap(), clock).unwrap()
}

#[test]
fn a_volume_is_locked_and_opened_with_the_password_and_with_the_recovery_key() {
    assert_eq!(keyarea::UNIT_BYTES as usize, UNIT);
    let mut dice = Rng(4711);
    let mut memory = [Block::new(); 8];
    let mut disk = MemoryDisk::from_vec(dice.bytes(PARTITION as usize));
    let data = DATA_START..43 * 1024 * 1024;

    // The disk is made: its key, a password, a recovery key, a volume.
    let mut key = VolumeKey::empty();
    dice.fill(&mut key[..]);
    let recovery_key: [u8; 24] = dice.bytes(24).try_into().unwrap();
    let mut area = KeyArea::new(dice.bytes(16).try_into().unwrap(), PARTITION).unwrap();
    assert_eq!(area.data(), data);
    let password = Slot { kind: Kind::Password, user: 1, name: "Anna" };
    let recovery = Slot { kind: Kind::RecoveryKey, user: 0, name: "" };
    for (slot, secret) in [(password, &b"a good password"[..]), (recovery, &recovery_key)] {
        area.add(slot, secret, &key, &dice.bytes(56).try_into().unwrap(), LITTLE, &mut memory).unwrap();
    }
    area.write(|place, copy| {
        disk.write(place / SECTOR_SIZE as u64, copy)?;
        disk.flush()
    })
    .unwrap();

    // It is told from others by its number, whoever looks at the disk from outside.
    let found = parts::find(&mut disk).unwrap();
    assert_eq!(found.iter().map(|part| part.id).collect::<Vec<_>>(), [Some(area.volume())]);

    let layout = Format { label: "Secret", serial: 1, hidden_sectors: 0, cluster_bytes: None, made: MADE };
    let mut encrypted = Encrypted::open(&mut disk, &key, data.clone()).unwrap();
    format(&mut encrypted, &layout, &mut |_, _| {}).unwrap();
    assert_eq!(probe::look(&mut encrypted), Ok(Content::Fat32));
    let text = b"Nobody is to read this sentence without the password. ".repeat(3000);
    let mut volume = mount(&mut disk, &key, data.clone());
    volume.create_dir("/Letters of Anna").unwrap();
    volume.write("/Letters of Anna/to nobody.txt", &text, WriteMode::Replace).unwrap();
    volume.write("/Letters of Anna/to nobody.txt", b"The end.", WriteMode::Append).unwrap();
    volume.unmount().unwrap();
    drop(volume);
    drop(key);

    // Neither the text nor a name is anywhere on the disk.
    let is_there = |disk: &MemoryDisk, part: &[u8]| disk.as_slice().windows(part.len()).any(|window| window == part);
    let wide: Vec<u8> = "nobody".bytes().flat_map(|byte| [byte, 0]).collect();
    for part in [&text[..16], b"The end.", b"LETTER", b"SECRET", b"FAT32", &wide] {
        assert!(!is_there(&disk, part), "{:?}", String::from_utf8_lossy(part));
    }
    assert!(is_there(&disk, b"DUFFLOCK"));
    assert_eq!(probe::look(&mut disk), Ok(Content::Encrypted));

    // It is opened again, with what is on the disk and what a person knows.
    let typed = recovery::to_text(&recovery_key).to_lowercase();
    let typed = recovery::from_text(&typed).unwrap();
    let places = keyarea::places(PARTITION).unwrap();
    for damaged in [None, Some(places[0]), Some(places[1])] {
        let mut disk = disk.clone();
        if let Some(place) = damaged {
            disk.write(place / SECTOR_SIZE as u64, &[0; AREA_BYTES]).unwrap();
            assert_eq!(probe::look(&mut disk), Ok(Content::Encrypted));
        }
        let area = read_area(&mut disk).unwrap();
        assert_eq!(area.has_to_be_written(), damaged.is_some());
        let wrong = area.open(b"a bad password", Kind::Password, memory_of).unwrap_err();
        assert_eq!(wrong, KeyAreaError::WrongSecret);
        for (secret, kind, number) in [(&b"a good password"[..], Kind::Password, 0), (&typed[..], Kind::RecoveryKey, 1)] {
            let (slot, key) = area.open(secret, kind, memory_of).unwrap();
            assert_eq!(slot, number);
            let mut volume = mount(&mut disk, &key, area.data());
            let mut read = vec![0; text.len() + 100];
            let length = volume.read_at("/letters of anna/TO NOBODY.TXT", 0, &mut read).unwrap();
            assert!(read[..length] == [&text[..], b"The end."].concat());
            assert_eq!(volume.check().unwrap().damage, None);
        }
    }
    // Whoever makes something else of the partition has to write to both ends of it.
    disk.as_mut_slice()[..DATA_START as usize].fill(0);
    assert!(read_area(&mut disk).is_ok());
    disk.as_mut_slice()[data.end as usize..].fill(0);
    assert_eq!(read_area(&mut disk).unwrap_err(), KeyAreaError::NoKeyArea);
}
