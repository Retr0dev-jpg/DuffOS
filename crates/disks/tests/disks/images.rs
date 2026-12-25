//! Images go to disks and come from them.

use duffos_disks::{
    Change, Contents as Kind, Failed, Image, Left, NoImage, Obstacle, Step, Target, Why, Writing, make_image, write_image,
};
use duffos_fs::block::{BlockDevice, SECTOR_SIZE};
use duffos_fs::{FsError, VolumeKind, gpt};
use duffos_setup::{Division, MIB, Refused};

use super::changes::{partitions, stick};
use super::disk::{Contents, Event, Fails, Lost, Recorder, Rng, each_cut};
use super::systems::*;
use super::{changed, volume, with_tools};

/// A file in memory.
#[derive(Clone)]
struct File {
    bytes: Vec<u8>,
    /// It cannot be read from this byte on.
    broken: Option<u64>,
}

impl Image for File {
    fn bytes(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn read(&mut self, at: u64, into: &mut [u8]) -> Result<(), FsError> {
        if self.broken.is_some_and(|broken| at + into.len() as u64 > broken) {
            return Err(FsError::NotFound);
        }
        into.copy_from_slice(&self.bytes[at as usize..][..into.len()]);
        Ok(())
    }
}

/// All of a disk, as the bytes of a file.
fn file_of(disk: &Contents) -> File {
    let mut bytes = vec![0; disk.sectors as usize * SECTOR_SIZE];
    disk.clone().read(0, &mut bytes).unwrap();
    File { bytes, broken: None }
}

/// A small disk with a volume that has a table, as images of sticks are.
fn small(mib: u64, sector_bytes: u32) -> Contents {
    let disk = Contents::new(mib * MIB, sector_bytes);
    let mut disk = changed(&disk, Change::Table { volume: Some(volume(VolumeKind::Duff, "Live")) });
    let part = partition(&mut disk, 1);
    scatter(&mut disk, part.first_lba + 4 * MIB, 4 * MIB);
    disk
}

fn writing(disk: &Contents, file: &mut File) -> Writing {
    Writing::new(&look_at(disk), None, Writing::look(file).unwrap()).unwrap()
}

/// Writes an image that can be written.
fn write(disk: &mut dyn BlockDevice, plan: &Writing, file: &mut File, stop: &mut dyn FnMut() -> bool) -> (Result<(), Failed>, Vec<Step>) {
    with_tools(stop, |tools| write_image(disk, plan, file, tools))
}

fn same_beginning(disk: &Contents, file: &File) {
    let mut found = vec![0; file.bytes.len().next_multiple_of(SECTOR_SIZE)];
    disk.clone().read(0, &mut found).unwrap();
    assert!(found[..file.bytes.len()] == file.bytes[..], "the disk has something else than the image");
    assert!(found[file.bytes.len()..].iter().all(|&byte| byte == 0));
}

#[test]
fn an_image_goes_to_a_disk_with_every_byte() {
    for (image, mut before) in [
        (small(24, 512), stick(512)),
        (small(24, 4096), stick(4096)),
        // As large as the disk, less than two mebibytes larger than nothing, and smaller.
        (small(24, 512), Contents::new(24 * MIB, 512)),
        (Contents::new(MIB, 512), stick(512)),
    ] {
        let sectors = before.sectors;
        before.put_sector(sectors - 1, &[7; SECTOR_SIZE]);
        let mut file = file_of(&image);
        file.bytes[..3].copy_from_slice(b"\xEB\x58\x90");
        let plan = writing(&before, &mut file);
        let mut disk = Recorder::new(before.clone());
        let (result, steps) = write(&mut disk, &plan, &mut file, &mut || false);
        assert_eq!(result, Ok(()));
        let long = [Step::Prepare, Step::Write, Step::Compare, Step::Finish];
        let short = [Step::Prepare, Step::Finish];
        assert_eq!(steps, if image.sectors > MIB { &long[..] } else { &short[..] });
        same_beginning(&disk.contents, &file);
        // Nothing of the table from before is found behind it.
        if let Ok(gpt) = gpt::read(&mut disk.contents.clone()) {
            assert!(!gpt.from_backup);
            assert_eq!(gpt.partitions, partitions(&image));
        }
    }
    // One that ends in the middle of a sector.
    let mut odd = File { bytes: Rng::new(4).bytes(3 * 1024 * 1024 + 700), broken: None };
    odd.bytes[0] = 0;
    for sector_bytes in [512, 4096] {
        let before = stick(sector_bytes);
        let plan = writing(&before, &mut odd);
        let mut disk = Recorder::new(before);
        assert_eq!(write(&mut disk, &plan, &mut odd, &mut || false).0, Ok(()));
        same_beginning(&disk.contents, &odd);
    }
}

#[test]
fn half_an_image_is_no_disk() {
    for (image, before) in [(small(24, 512), stick(512)), (small(24, 512), Contents::new(24 * MIB, 512))] {
        let mut file = file_of(&image);
        let old = gpt::read(&mut before.clone()).ok().map(|gpt| gpt.partitions);
        let new = partitions(&image);
        let plan = writing(&before, &mut file);
        let mut recorder = Recorder::new(before.clone());
        assert_eq!(write(&mut recorder, &plan, &mut file, &mut || false).0, Ok(()));
        let ways = [Lost::Nothing, Lost::Everything, Lost::Last, Lost::One(0), Lost::Some(1), Lost::Some(2)];
        let mut seen = [0; 3];
        each_cut(&before, &recorder.events, &ways, |event, lost, medium| {
            let found = gpt::read(&mut medium.clone()).ok().map(|gpt| gpt.partitions);
            if found.is_some() && found == old {
                assert_eq!(before.differences(&medium, MIB, medium.sectors - 2 * MIB), [0u64; 0], "{event} {lost:?}");
                seen[0] += 1;
            } else if found.as_ref() == Some(&new) {
                // All that lies between the tables is there.
                assert_eq!(image.differences(&medium, MIB, image.sectors - 2 * MIB), [0u64; 0], "{event} {lost:?}");
                seen[2] += 1;
            } else {
                assert_eq!(found, None, "{event} {lost:?}");
                seen[1] += 1;
            }
        });
        assert!(seen[1] > 0 && seen[2] > 0, "{seen:?}");
    }
}

#[test]
fn somebody_can_think_better_of_it() {
    let before = stick(512);
    let mut file = file_of(&small(24, 512));
    let plan = writing(&before, &mut file);
    for after in [0, 1, 5, 30] {
        let mut disk = Recorder::new(before.clone());
        let mut asked = 0;
        let mut stop = || {
            asked += 1;
            asked > after
        };
        let (result, _) = write(&mut disk, &plan, &mut file, &mut stop);
        let left = if after == 0 { Left::Untouched } else { Left::HalfImage };
        assert_eq!(result, Err(Failed { why: Why::Stopped, left }));
        if after == 0 {
            assert_eq!(disk.writes(), 0);
        } else {
            let view = look_at(&disk.contents);
            assert!(matches!(view.division, Division::Undivided(_)), "{:?}", view.division);
            // The next attempt goes as well as the first.
            let plan = writing(&disk.contents, &mut file);
            assert_eq!(write(&mut disk, &plan, &mut file, &mut || false).0, Ok(()));
            same_beginning(&disk.contents, &file);
        }
    }
}

/// A disk that forgets something: what goes to this sector does not get there.
struct Forgets(Contents, u64);

impl BlockDevice for Forgets {
    fn sector_count(&self) -> u64 {
        self.0.sector_count()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), duffos_fs::block::BlockError> {
        self.0.read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), duffos_fs::block::BlockError> {
        let old = self.0.sector(self.1);
        self.0.write(lba, data)?;
        self.0.put_sector(self.1, &old);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), duffos_fs::block::BlockError> {
        Ok(())
    }
}

#[test]
fn what_goes_wrong_is_noticed_and_said() {
    let before = Contents::new(64 * MIB, 512);
    let image = small(24, 512);
    let mut file = file_of(&image);
    for sector in [5 * MIB + 77, 3] {
        file.bytes[sector as usize * SECTOR_SIZE..][..4].copy_from_slice(b"here");
        let plan = writing(&before, &mut file);
        let mut disk = Forgets(before.clone(), sector);
        let failed = write(&mut disk, &plan, &mut file, &mut || false).0.unwrap_err();
        assert_eq!(failed, Failed { why: Why::Differs { sector }, left: Left::HalfImage });
        // It is no disk that anybody would use.
        assert!(gpt::read(&mut disk.0).is_err());
    }

    let plan = writing(&before, &mut file);
    let mut broken = File { broken: Some(9 * 1024 * 1024), ..file.clone() };
    let failed = write(&mut Recorder::new(before.clone()), &plan, &mut broken, &mut || false).0.unwrap_err();
    assert_eq!(failed, Failed { why: Why::From(FsError::NotFound), left: Left::HalfImage });

    let mut whole = Recorder::new(before.clone());
    write(&mut whole, &plan, &mut file, &mut || false).0.unwrap();
    let writes = whole.events.iter().filter(|event| matches!(event, Event::Write { .. })).count();
    for at in 0..writes {
        for fails in [Fails::Once(at), Fails::Removed(at)] {
            let mut disk = Recorder::failing(before.clone(), fails);
            let failed = write(&mut disk, &plan, &mut file, &mut || false).0.unwrap_err();
            assert!(matches!(failed.why, Why::Disk { .. }), "{fails:?}: {failed}");
            assert!(matches!(failed.left, Left::Erased | Left::HalfImage), "{fails:?}: {failed}");
            if let Fails::Once(_) = fails {
                assert!(gpt::read(&mut disk.contents).is_err(), "{fails:?}");
            }
        }
    }
}

#[test]
fn what_is_in_a_file_is_looked_at_first() {
    let of = |bytes: &[u8]| Writing::look(&mut File { bytes: bytes.to_vec(), broken: None });
    assert_eq!(of(b""), Err(NoImage::Empty));
    for packed in [&b"\x1F\x8B\x08\0\0"[..], b"PK\x03\x04", b"\xFD7zXZ\0", b"BZh9", b"\x28\xB5\x2F\xFD", b"7z\xBC\xAF\x27\x1C"] {
        assert_eq!(of(packed), Err(NoImage::Packed));
    }
    let mut unreadable = File { bytes: vec![1; 100], broken: Some(0) };
    assert_eq!(Writing::look(&mut unreadable), Err(NoImage::Unreadable(FsError::NotFound)));
    assert_eq!(of(b"a text"), Ok((6, Kind::Unknown)));
    assert_eq!(Writing::look(&mut file_of(&small(24, 512))), Ok((24 << 20, Kind::Gpt(512))));
    assert_eq!(Writing::look(&mut file_of(&small(24, 4096))), Ok((24 << 20, Kind::Gpt(4096))));
    let mut boots = vec![0; 40_000];
    boots[32769..32774].copy_from_slice(b"CD001");
    assert_eq!(of(&boots), Ok((40_000, Kind::Cd)));
    boots[510..512].copy_from_slice(&[0x55, 0xAA]);
    assert_eq!(of(&boots), Ok((40_000, Kind::BootSector)));

    let view = look_at(&stick(512));
    let plan = |about| Writing::new(&view, None, about).unwrap();
    assert!(plan((512, Kind::Gpt(512))).warnings().is_empty());
    assert!(all_english(&plan((512, Kind::Gpt(4096))).warnings()).contains("sectors of 4096 bytes, and this one has sectors of 512"));
    assert_eq!(plan((512, Kind::Unknown)).warnings().len(), 1);
    assert_eq!(
        Writing::new(&view, None, (view.bytes() + 1, Kind::Unknown)),
        Err(Obstacle::ImageTooLarge { image: view.bytes() + 1, disk: view.bytes() })
    );
    let refused = Writing::new(&view, Some(Refused::Running), (512, Kind::Unknown));
    assert_eq!(refused, Err(Obstacle::Refused(Refused::Running)));
}

/// A file that a disk goes to.
#[derive(Default)]
struct Saved {
    bytes: Vec<u8>,
    /// How many it takes.
    room: Option<usize>,
    finished: bool,
    given_up: bool,
}

impl Target for Saved {
    fn write(&mut self, data: &[u8]) -> Result<(), FsError> {
        if self.room.is_some_and(|room| self.bytes.len() + data.len() > room) {
            return Err(FsError::NoSpace);
        }
        self.bytes.extend_from_slice(data);
        Ok(())
    }

    fn finish(&mut self) -> Result<(), FsError> {
        self.finished = true;
        Ok(())
    }

    fn give_up(&mut self) {
        self.given_up = true;
    }
}

#[test]
fn a_disk_goes_to_a_file_with_every_byte_or_not_at_all() {
    let mut disk = Recorder::new(small(24, 512));
    let mut saved = Saved::default();
    let (result, steps) = with_tools(&mut || false, |tools| make_image(&mut disk, &mut saved, tools));
    assert_eq!((result, steps), (Ok(()), vec![Step::Read]));
    assert!(saved.finished && !saved.given_up && saved.bytes == file_of(&disk.contents).bytes);
    assert_eq!((disk.writes(), disk.flushes()), (0, 0));

    let mut full = Saved { room: Some(9 << 20), ..Saved::default() };
    let (result, _) = with_tools(&mut || false, |tools| make_image(&mut disk, &mut full, tools));
    assert_eq!(result, Err(Failed { why: Why::To(FsError::NoSpace), left: Left::Untouched }));
    assert!(full.given_up && !full.finished);

    let (mut asked, mut stopped) = (0, Saved::default());
    let mut stop = || {
        asked += 1;
        asked > 7
    };
    let (result, _) = with_tools(&mut stop, |tools| make_image(&mut disk, &mut stopped, tools));
    assert_eq!(result, Err(Failed { why: Why::Stopped, left: Left::Untouched }));
    assert!(stopped.given_up && !stopped.finished);
    assert_eq!(stopped.bytes.len(), 7 << 20);
}
