//! The report of a panic: written beside the file system, found by the next
//! start, and lost at no moment at which the power goes.

use std::cell::Cell;
use std::rc::Rc;

use duffos_fs::block::{BlockDevice, BlockError, SECTOR_SIZE, Whole};
use duffos_fs::fat32::Fat32;
use duffos_fs::report::{self, Found, Key, Names, NotWritten, Place, Report, Room, Writer};
use duffos_fs::{FileSystem, FsError, Timestamp, WriteMode};

use super::cut::disk::{Contents, CutDisk, Order, each_cut};
use super::cut::model::{Node, Tree, difference, driver_tree};
use super::cut::Rng;
use super::power_cuts::{start_damaged, volume_with_a_history};
use super::{Strictness, check};

const RAW: &str = "/failure.raw";
const NAMES: Names<'_> = Names { unfinished: "/failure.new", last: "/failure.txt", before: "/failure-1.txt" };

fn key(number: u8) -> Key {
    [number; 16]
}

/// What a start does about reports. Returns the one it has found.
fn next_start(volume: &mut dyn FileSystem, number: u8) -> Result<(Option<Report>, Place), FsError> {
    let found = match report::look(volume, RAW)? {
        Found::Ready(place) => return Ok((None, place)),
        Found::Nothing => None,
        Found::Report(found) => {
            report::keep(volume, &found.text, &NAMES)?;
            Some(found)
        }
    };
    Ok((found, report::make(volume, RAW, key(number))?))
}

/// What a panic does. The volume is on the whole of the disk.
fn panic(disk: CutDisk, place: Place, text: &str) -> Result<(), NotWritten> {
    let mut room = Room::new();
    let mut writer = Writer::begin(disk, place, &mut room)?;
    writer.add(text)?;
    writer.finish()
}

/// Starts the volume, does something with it and leaves it at peace.
fn with_volume<R>(contents: &Contents, action: impl FnOnce(&mut dyn FileSystem) -> R) -> (R, CutDisk) {
    let disk = CutDisk::new(contents.clone());
    let (mut volume, _) = start_damaged(disk.clone()).unwrap();
    let result = action(&mut *volume);
    volume.settle().unwrap();
    (result, disk)
}

fn without_reports(mut tree: Tree) -> Tree {
    [RAW, NAMES.unfinished, NAMES.last, NAMES.before].iter().for_each(|path| drop(tree.remove(*path)));
    tree
}

fn text_of(tree: &Tree, path: &str) -> Option<String> {
    match tree.get(path) {
        Some((_, Node::File(contents))) => Some(String::from_utf8(contents.clone()).unwrap()),
        _ => None,
    }
}

fn long_text(seed: u64, bytes: usize) -> String {
    let mut dice = Rng::new(seed);
    (0..bytes).map(|_| char::from(b' ' + dice.below(95) as u8)).collect()
}

/// A volume that is ready for a report, and where.
fn ready() -> (Contents, Place) {
    let ((_, place), disk) = with_volume(&Contents::new(volume_with_a_history()), |volume| next_start(volume, 1).unwrap());
    (disk.contents(), place)
}

#[test]
fn reports_come_back_at_the_next_start_and_the_last_two_are_kept() {
    let (mut contents, mut place) = ready();
    let others = without_reports(with_volume(&contents, |volume| driver_tree(volume)).0);
    let texts = [long_text(1, 30_000), long_text(2, 100), long_text(3, report::MAX_TEXT)];
    for (number, text) in texts.iter().enumerate() {
        let disk = CutDisk::new(contents);
        assert_eq!(panic(disk.clone(), place, text), Ok(()));
        let ((found, tree), disk) = with_volume(&disk.contents(), |volume| {
            let (found, next) = next_start(volume, number as u8 + 2).unwrap();
            place = next;
            // The start after this one finds everything ready, and writes nothing.
            assert_eq!(report::look(volume, RAW), Ok(Found::Ready(next)));
            (found, driver_tree(volume))
        });
        contents = disk.contents();
        assert_eq!(found, Some(Report { text: text.clone(), whole: true }));
        assert_eq!(place.key, key(number as u8 + 2));
        assert_eq!(text_of(&tree, NAMES.last).as_ref(), Some(text));
        assert_eq!(text_of(&tree, NAMES.before), number.checked_sub(1).map(|before| texts[before].clone()));
        assert_eq!(text_of(&tree, NAMES.unfinished), None);
        assert!(others == without_reports(tree));
        check(&contents.image(), Strictness::Clean);
    }
}

#[test]
fn a_panic_does_not_write_to_what_was_the_file_once() {
    let (contents, place) = ready();
    // The file is gone, and its room belongs to another one.
    let (_, disk) = with_volume(&contents, |volume| {
        volume.remove(RAW).unwrap();
        while volume.info().unwrap().free_bytes > 0 {
            volume.write("/another.bin", &[0x5A; 512], WriteMode::Append).unwrap();
        }
    });
    let before = disk.event_count();
    assert_eq!(panic(disk.clone(), place, "text"), Err(NotWritten::NotThePlace));
    assert_eq!(disk.event_count(), before);
}

#[test]
fn a_file_that_is_no_good_is_made_once_more() {
    let start = Contents::new(volume_with_a_history());
    type Make = fn(&mut dyn FileSystem);
    let wrong: [(&str, Make); 4] = [
        ("a folder", |volume| volume.create_dir(RAW).unwrap()),
        ("one of another size", |volume| volume.create_contiguous(RAW, 100).unwrap()),
        ("other contents", |volume| volume.create_contiguous(RAW, report::BYTES as u32).unwrap()),
        ("in pieces", |volume| {
            for sector in 0..report::SECTORS {
                volume.write(RAW, &[0; 512], WriteMode::Append).unwrap();
                if sector == 9 {
                    volume.write("/between.bin", &[0; 512], WriteMode::Append).unwrap();
                }
            }
            assert!(volume.runs(RAW).unwrap().len() > 1);
        }),
    ];
    for (what, make) in wrong {
        let ((), disk) = with_volume(&start, |volume| {
            make(volume);
            assert_eq!(report::look(volume, RAW), Ok(Found::Nothing), "{what}");
            let (_, place) = next_start(volume, 9).unwrap();
            assert_eq!(report::look(volume, RAW), Ok(Found::Ready(place)), "{what}");
        });
        check(&disk.contents().image(), Strictness::Clean);
    }
}

/// A disk with a sector that it cannot read, until somebody writes to it: that is what
/// a power cut in the middle of a write leaves on some.
struct WithBadSector {
    disk: CutDisk,
    /// Where it begins.
    bad: Rc<Cell<Option<u64>>>,
    /// Bytes in the sectors of the disk.
    sector_bytes: u32,
}

impl WithBadSector {
    fn has(&self, lba: u64, bytes: usize) -> bool {
        assert!(bytes.is_multiple_of(self.sector_bytes as usize));
        self.bad.get().is_some_and(|bad| (lba..lba + (bytes / SECTOR_SIZE) as u64).contains(&bad))
    }
}

impl BlockDevice for WithBadSector {
    fn sector_count(&self) -> u64 {
        self.disk.sector_count()
    }

    fn native_sector_bytes(&self) -> u32 {
        self.sector_bytes
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        if self.has(lba, buffer.len()) {
            return Err(BlockError::DeviceError);
        }
        self.disk.read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        if self.has(lba, data.len()) {
            self.bad.set(None);
        }
        self.disk.write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.disk.flush()
    }
}

#[test]
fn a_sector_that_cannot_be_read_costs_what_is_behind_it() {
    /// Text that a sector has room for.
    const PART: usize = report::MAX_TEXT / report::SECTORS;
    let (contents, place) = ready();
    let text = long_text(9, 5 * PART + 7);
    let disk = CutDisk::new(contents.clone());
    panic(disk.clone(), place, &text).unwrap();
    let reported = disk.contents();
    // Without the first sector nobody knows of a report; behind its last one there is
    // nothing of it.
    let part = |sectors: usize| Some(Report { text: text[..sectors * PART].into(), whole: false });
    let all = Some(Report { text: text.clone(), whole: true });
    for (left, bad, expected) in [
        (&reported, 0, None),
        (&reported, 1, part(1)),
        (&reported, 5, part(5)),
        (&reported, 6, all.clone()),
        (&reported, 127, all),
        (&contents, 0, None),
        (&contents, 77, None),
    ] {
        let disk = CutDisk::new(left.clone());
        let bad_now = Rc::new(Cell::new(Some(place.first + bad)));
        let odd = WithBadSector { disk: disk.clone(), bad: bad_now.clone(), sector_bytes: 512 };
        let (mut volume, _) = Fat32::open(odd, || Timestamp::EPOCH).unwrap();
        let (found, next) = next_start(&mut volume, 7).unwrap();
        assert_eq!(found, expected, "sector {bad}");
        // It was written over, and everything is ready again.
        assert_eq!(bad_now.get(), None);
        assert_eq!(report::look(&mut volume, RAW), Ok(Found::Ready(next)));
        assert_eq!(next, Place { key: key(7), ..place });
        // A request has failed, so the volume is checked at the next start, which finds
        // nothing wrong.
        volume.settle().unwrap();
        let (_, disk) = with_volume(&disk.contents(), |volume| driver_tree(volume));
        check(&disk.contents().image(), Strictness::Clean);
    }
}

/// The same with a disk that only takes whole pieces of 4096 bytes. To write a part of
/// one it has to be read, and this one cannot be.
#[test]
fn a_large_sector_that_cannot_be_read_is_written_over() {
    // A disk that has whole sectors only.
    let mut image = volume_with_a_history();
    image.resize(image.len().next_multiple_of(4096), 0);
    // The file is to begin where a sector of the disk does. Another one in front of it
    // moves it there, once that has filled the gaps between the older ones.
    let (contents, place) = (0..100)
        .map(|sectors| {
            let ((_, place), disk) = with_volume(&Contents::new(image.clone()), |volume| {
                volume.write("/before.bin", &vec![1; sectors * SECTOR_SIZE], WriteMode::Replace).unwrap();
                next_start(volume, 1).unwrap()
            });
            (disk.contents(), place)
        })
        .find(|(_, place)| place.first.is_multiple_of(8))
        .unwrap();
    let text = long_text(9, 30_000);
    let disk = CutDisk::new(contents);
    panic(disk.clone(), place, &text).unwrap();
    let reported = disk.contents();
    for bad in [0, 8, 48, 120] {
        let disk = CutDisk::new(reported.clone());
        let bad_now = Rc::new(Cell::new(Some(place.first + bad)));
        let odd = WithBadSector { disk: disk.clone(), bad: bad_now.clone(), sector_bytes: 4096 };
        let (mut volume, _) = Fat32::open(Whole::new(odd).unwrap(), || Timestamp::EPOCH).unwrap();
        let (found, next) = next_start(&mut volume, 7).unwrap();
        assert_eq!(found.is_some(), bad > 0, "sector {bad}");
        assert!(found.is_none_or(|found| text.starts_with(&found.text)), "sector {bad}");
        assert_eq!(bad_now.get(), None, "sector {bad}");
        assert_eq!(report::look(&mut volume, RAW), Ok(Found::Ready(next)));
        assert_eq!(next, Place { key: key(7), ..place });
    }
}

#[test]
fn without_room_there_is_no_place_and_no_harm() {
    let (left, disk) = with_volume(&Contents::new(volume_with_a_history()), |volume| {
        while volume.info().unwrap().free_bytes > 40_000 {
            volume.write("/large.bin", &[1; 512], WriteMode::Append).unwrap();
        }
        let before = driver_tree(volume);
        assert_eq!(next_start(volume, 1), Err(FsError::NoSpace));
        (before, driver_tree(volume))
    });
    assert!(left.0 == left.1, "{}", difference(&left.0, &left.1));
    check(&disk.contents().image(), Strictness::Clean);
}

/// The power goes while the report is written, on a disk that brings what it is
/// told to the medium in any order. Either there is all of it, or nothing.
#[test]
fn a_report_is_there_as_a_whole_or_not_at_all() {
    let (contents, place) = ready();
    for text in [long_text(4, 50), long_text(5, 3000), long_text(6, 9000)] {
        let disk = CutDisk::new(contents.clone());
        panic(disk.clone(), place, &text).unwrap();
        let mut whole = 0;
        each_cut(&contents, &disk.events(), Order::Any, &mut |cut, left| {
            let (found, _) = with_volume(&left, |volume| report::look(volume, RAW).unwrap());
            match found {
                Found::Report(found) if found.text == text && found.whole => whole += 1,
                // The first sector was written and others were not, which are looked for.
                Found::Report(found) if !found.whole && text.starts_with(&found.text) => {}
                Found::Ready(_) | Found::Nothing => {}
                Found::Report(found) => return Err(format!("{cut}: {} bytes, whole: {}", found.text.len(), found.whole)),
            }
            Ok(())
        })
        .unwrap();
        assert!(whole > 0);
    }
}

/// The power goes while the next start makes a file of a report, and once more while
/// the start after that goes on with it. The report is there in the end, once, and so
/// is the one before it.
#[test]
fn a_power_cut_loses_no_report() {
    let (contents, place) = ready();
    let (older, newer) = (long_text(7, 1500), long_text(8, 5000));
    let disk = CutDisk::new(contents);
    panic(disk.clone(), place, &older).unwrap();
    let ((_, place), disk) = with_volume(&disk.contents(), |volume| next_start(volume, 2).unwrap());
    panic(disk.clone(), place, &newer).unwrap();
    let before = disk.contents();
    let others = without_reports(with_volume(&before, |volume| driver_tree(volume)).0);

    fn start(left: &Contents, again: usize, look: &mut dyn FnMut(&Tree) -> Result<(), String>) -> Result<(), String> {
        let disk = CutDisk::new(left.clone());
        let (mut volume, _) = start_damaged(disk.clone())?;
        next_start(&mut *volume, 3).map_err(|error| error.to_string())?;
        let events = disk.events();
        look(&driver_tree(&mut *volume))?;
        if again == 0 {
            return Ok(());
        }
        each_cut(left, &events, Order::Kept, &mut |cut, left| {
            start(&left, again - 1, look).map_err(|error| format!("{cut}: {error}"))
        })
    }
    let mut starts = 0;
    start(&before, 2, &mut |tree| {
        starts += 1;
        let (last, first) = (text_of(tree, NAMES.last), text_of(tree, NAMES.before));
        if last.as_ref() != Some(&newer) || first.as_ref() != Some(&older) {
            return Err(format!("{:?} and {:?} bytes", last.map(|text| text.len()), first.map(|text| text.len())));
        }
        if tree.contains_key(NAMES.unfinished) || !matches!(tree.get(RAW), Some((_, Node::File(_)))) {
            return Err("a file is there or is missing".into());
        }
        if without_reports(tree.clone()) != others {
            return Err("another file has changed".into());
        }
        Ok(())
    })
    .unwrap();
    assert!(starts > 100, "{starts}");
}
