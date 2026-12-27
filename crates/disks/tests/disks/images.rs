//! Images go to disks and come from them.

use duffos_disks::{
    Change, Contents as Kind, Failed, Image, Left, Made, Missing, NoImage, Obstacle, Step, Target, Why, Writing, make_image,
    write_image,
};
use duffos_fs::block::{BlockDevice, BlockError, SECTOR_SIZE};
use duffos_fs::{FsError, VolumeKind, gpt};
use duffos_setup::{Division, MIB, Refused, Run};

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
    keeps_part: bool,
    list: Option<String>,
}

impl Target for Saved {
    fn write(&mut self, data: &[u8]) -> Result<(), FsError> {
        if self.room.is_some_and(|room| self.bytes.len() + data.len() > room) {
            return Err(FsError::NoSpace);
        }
        self.bytes.extend_from_slice(data);
        Ok(())
    }

    fn overwrite(&mut self, at: u64, data: &[u8]) -> Result<(), FsError> {
        let there = &mut self.bytes[at as usize..][..data.len()];
        assert!(there.iter().all(|&byte| byte == 0), "something was there already");
        there.copy_from_slice(data);
        Ok(())
    }

    fn finish(&mut self, missing: &Missing) -> Result<(), FsError> {
        self.finished = true;
        self.list = (!missing.is_nothing()).then(|| missing.list("disk.img"));
        Ok(())
    }

    fn give_up(&mut self) {
        self.given_up = true;
    }

    fn keeps_part(&self) -> bool {
        self.keeps_part
    }
}

/// Nothing is missing.
fn is_whole(result: &Result<Made, Failed>) -> bool {
    result.as_ref().is_ok_and(|made| made.missing.is_nothing() && made.ended.is_none())
}

#[test]
fn a_disk_goes_to_a_file_with_every_byte_or_not_at_all() {
    let mut disk = Recorder::new(small(24, 512));
    let mut saved = Saved::default();
    let (result, steps) = with_tools(&mut || false, |tools| make_image(&mut disk, &mut saved, tools));
    assert!(is_whole(&result) && steps == [Step::Read]);
    assert!(saved.finished && saved.list.is_none() && !saved.given_up && saved.bytes == file_of(&disk.contents).bytes);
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

/// A disk that is wearing out.
struct Worn {
    sectors: Vec<u8>,
    native: u32,
    /// What cannot be read, and what the disk says of it.
    bad: Vec<(Run, BlockError)>,
    /// After so many more requests it does not answer any more.
    left: Option<u32>,
    /// What it was asked for, and whether it could be read.
    asked: Vec<(Run, bool)>,
}

impl Worn {
    /// Every sector has something else in it, and none of them is all zeros.
    fn new(mib: u64, native: u32, bad: &[(u64, u64)]) -> Self {
        let sectors = (0..mib * MIB).flat_map(|sector| [(sector as u32 + 1).to_le_bytes(); SECTOR_SIZE / 4]).flatten().collect();
        let bad = bad.iter().map(|&(first, sectors)| (Run { first, sectors }, BlockError::DeviceError)).collect();
        Self { sectors, native, bad, left: None, asked: Vec::new() }
    }

    /// What an image without anything but these places has in it.
    fn without(&self, places: &[Run]) -> Vec<u8> {
        let mut image = self.sectors.clone();
        for place in places {
            image[place.first as usize * SECTOR_SIZE..place.end() as usize * SECTOR_SIZE].fill(0);
        }
        image
    }
}

impl BlockDevice for Worn {
    fn sector_count(&self) -> u64 {
        (self.sectors.len() / SECTOR_SIZE) as u64
    }

    fn native_sector_bytes(&self) -> u32 {
        self.native
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        if self.left == Some(0) {
            return Err(BlockError::Removed);
        }
        self.left = self.left.map(|left| left - 1);
        let part = Run { first: lba, sectors: (buffer.len() / SECTOR_SIZE) as u64 };
        let bad = self.bad.iter().find(|(place, _)| place.overlaps(&part));
        self.asked.push((part, bad.is_none()));
        if let Some(&(_, error)) = bad {
            // What the disk has given before it failed is worth nothing.
            buffer.fill(0xEE);
            return Err(error);
        }
        buffer.copy_from_slice(&self.sectors[lba as usize * SECTOR_SIZE..][..buffer.len()]);
        Ok(())
    }

    fn write(&mut self, _: u64, _: &[u8]) -> Result<(), BlockError> {
        panic!("a disk that is read is written to")
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        panic!("a disk that is read is written to")
    }
}

/// All that can be read is in the image, zeros are where the rest is, and the list says it.
#[test]
fn an_image_of_a_worn_disk_lacks_only_what_cannot_be_read() {
    let run = |first, sectors| Run { first, sectors };
    for (native, bad, missing) in [
        (512, &[(5000, 1)][..], vec![run(5000, 1)]),
        // A sector of the disk is lost as a whole.
        (4096, &[(5003, 1)], vec![run(5000, 8)]),
        // One place after the other, over the border of two pieces, and at both ends.
        (512, &[(0, 1), (4095, 2), (4100, 3), (32767, 1)], vec![run(0, 1), run(4095, 2), run(4100, 3), run(32767, 1)]),
        (512, &[(6000, 9000)], vec![run(6000, 9000)]),
    ] {
        let mut disk = Worn::new(16, native, bad);
        let mut saved = Saved::default();
        let (result, steps) = with_tools(&mut || false, |tools| make_image(&mut disk, &mut saved, tools));
        let made = result.unwrap();
        assert_eq!((made.missing.places(), made.ended), (&missing[..], None));
        assert_eq!(made.missing.sectors(), missing.iter().map(|place| place.sectors).sum::<u64>());
        assert_eq!(steps, [Step::Read, Step::Again]);
        assert!(saved.finished && !saved.given_up);
        assert!(saved.bytes == disk.without(&missing), "{bad:?}");
    }
}

/// The good parts come first, in large pieces, and the places around the damage only then.
#[test]
fn a_dying_disk_is_asked_as_little_as_can_be() {
    let mut disk = Worn::new(64, 512, &[(4 * MIB, 6 * MIB), (40 * MIB + 77, 1)]);
    let mut saved = Saved::default();
    let (result, _) = with_tools(&mut || false, |tools| make_image(&mut disk, &mut saved, tools));
    assert_eq!(result.unwrap().missing.places().len(), 2);
    let last_large = disk.asked.iter().rposition(|(part, _)| part.sectors == MIB).unwrap();
    assert!(disk.asked[..last_large].iter().all(|(part, _)| part.sectors == MIB), "the good parts come first");
    // Six mebibytes in a row are bad. Three of them are asked for, and what is behind each is
    // passed over: one, two and four mebibytes.
    let in_vain = disk.asked[..=last_large].iter().filter(|(_, is_there)| !is_there).count();
    assert_eq!(in_vain, 4, "with the one place that is alone");
    // And nothing that was there is asked for again.
    let mut there: Vec<_> = disk.asked.iter().filter(|(_, is_there)| *is_there).map(|(part, _)| *part).collect();
    there.sort_unstable();
    assert!(there.windows(2).all(|two| two[0].end() <= two[1].first));
}

/// Whoever stops it, or whose disk is gone in the middle of it, has what was read until then.
#[test]
fn what_was_read_can_be_kept() {
    for stops in [true, false] {
        for requests in [1, 6, 14, 20, 25] {
            let mut disk = Worn::new(16, 512, &[(4100, 1), (9000, 1)]);
            let mut saved = Saved { keeps_part: true, ..Saved::default() };
            let mut asked = 0;
            let mut stop = || {
                asked += 1;
                stops && asked > requests
            };
            if !stops {
                disk.left = Some(requests);
            }
            let (result, _) = with_tools(&mut stop, |tools| make_image(&mut disk, &mut saved, tools));
            let made = result.unwrap();
            let is_so = match made.ended {
                Some(Why::Stopped) => stops,
                Some(Why::Disk { error: BlockError::Removed, .. }) => !stops,
                _ => false,
            };
            assert!(is_so, "{:?} after {requests}", made.ended);
            assert!(saved.finished && !saved.given_up);
            // The image can be shorter than the disk. What there is of it is right.
            let whole = disk.without(made.missing.places());
            assert!(saved.bytes == whole[..saved.bytes.len()]);
            let short = (whole.len() - saved.bytes.len()) / SECTOR_SIZE;
            let holes: u64 = made.missing.places().iter().map(|place| place.sectors).sum();
            assert_eq!(made.missing.sectors(), holes + short as u64);
            assert!(!made.missing.is_nothing());
            assert_eq!(saved.list.as_deref().unwrap().contains("The image ends at byte"), short > 0);
        }
    }
    // Whoever does not want it has nothing.
    let mut disk = Worn::new(16, 512, &[(4100, 1)]);
    let (mut asked, mut saved) = (0, Saved::default());
    let mut stop = || {
        asked += 1;
        asked > 19
    };
    let (result, steps) = with_tools(&mut stop, |tools| make_image(&mut disk, &mut saved, tools));
    assert_eq!(result, Err(Failed { why: Why::Stopped, left: Left::Untouched }));
    assert!(steps.contains(&Step::Again) && saved.given_up && !saved.finished);
}

/// A disk that says nothing takes half a minute to say it. Where that is one place the others
/// are read; a disk that is silent everywhere is not asked for every one of its places.
#[test]
fn a_disk_that_does_not_answer_is_not_asked_for_ever() {
    let mut disk = Worn::new(64, 512, &[]);
    disk.bad = vec![(Run { first: 3 * MIB + 5, sectors: 1 }, BlockError::Timeout)];
    let mut saved = Saved::default();
    let (result, _) = with_tools(&mut || false, |tools| make_image(&mut disk, &mut saved, tools));
    let made = result.unwrap();
    assert_eq!((made.missing.places(), made.ended), (&[Run { first: 3 * MIB + 5, sectors: 1 }][..], None));

    disk.bad = vec![(Run { first: 3 * MIB, sectors: 61 * MIB }, BlockError::Timeout)];
    disk.asked.clear();
    let mut saved = Saved::default();
    let (result, _) = with_tools(&mut || false, |tools| make_image(&mut disk, &mut saved, tools));
    assert!(matches!(result.unwrap().ended, Some(Why::Disk { error: BlockError::Timeout, .. })));
    assert_eq!(disk.asked.len(), 3 + 4);
    assert!(saved.finished && saved.bytes[..3 * (1 << 20)] == disk.sectors[..3 * (1 << 20)]);
}

/// If nothing at all can be read there is no image.
#[test]
fn a_dead_disk_makes_no_image() {
    for error in [BlockError::DeviceError, BlockError::Timeout, BlockError::Removed] {
        let mut disk = Worn::new(16, 512, &[]);
        disk.bad = vec![(Run { first: 0, sectors: 16 * MIB }, error)];
        let mut saved = Saved::default();
        let (result, _) = with_tools(&mut || false, |tools| make_image(&mut disk, &mut saved, tools));
        let failed = result.unwrap_err();
        assert!(matches!(failed.why, Why::Disk { error: said, .. } if said == error), "{:?}", failed.why);
        assert!(saved.given_up && !saved.finished);
    }
}

#[test]
fn the_list_says_where_something_is_missing() {
    let mut disk = Worn::new(16, 512, &[(4100, 1), (9000, 3)]);
    let mut saved = Saved::default();
    let (result, _) = with_tools(&mut || false, |tools| make_image(&mut disk, &mut saved, tools));
    assert!(result.is_ok());
    assert_eq!(
        saved.list.unwrap(),
        "What is missing in disk.img: 2 KB of 16.0 MB.\n\n\
         The disk could not read these places. In the image there are zeros there.\n\
         from byte 2099200 on: 512 bytes (sectors 4100 to 4100)\n\
         from byte 4608000 on: 1536 bytes (sectors 9000 to 9002)\n"
    );
}
