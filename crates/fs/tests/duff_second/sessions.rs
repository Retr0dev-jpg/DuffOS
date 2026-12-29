//! What the driver leaves on the disk, looked at while it goes on working: the
//! log is full of changes that are nowhere else then.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use duffos_duff_reader::{Allowed, Kind, Person, Source, Volume, name};
use duffos_fs::access::{Want, Who, ask, ask_to_take};
use duffos_fs::block::{BlockDevice, BlockError, MemoryDisk, Whole};
use duffos_fs::duff::{BLOCKS_ASIDE, Duff, Format, NODES_ASIDE, format};
use duffos_fs::{Access, FileSystem, FsError, Timestamp, WriteMode};

use crate::by_hand::{ByHand, Shape};
use crate::common::{GlitchDisk, driver_operation};
use crate::cut::Rng;
use crate::cut::model::{self, Node, driver_tree, read_all};
use crate::sparse::SparseDisk;
use crate::{as_model, assert_tidy, clock, difference, image_of, made_by_driver, mount, read_by_both, read_whole, seen_by_driver, seen_by_reader};

/// A disk that the driver has, and the reader looks at behind its back.
#[derive(Clone)]
struct Shared(Rc<RefCell<MemoryDisk>>);

impl BlockDevice for Shared {
    fn sector_count(&self) -> u64 {
        self.0.borrow().sector_count()
    }

    fn native_sector_bytes(&self) -> u32 {
        self.0.borrow().native_sector_bytes()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        self.0.borrow_mut().read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        self.0.borrow_mut().write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.0.borrow_mut().flush()
    }
}

struct Session {
    disk: Shared,
    sector: u32,
    volume: Duff<Whole<Shared>>,
    dice: Rng,
    /// How many records the reader has seen in logs.
    records: usize,
    /// The most extents a file had.
    extents: usize,
    /// How often somebody was not let at the contents of something, and how often he was.
    answers: [usize; 2],
    /// The same for taking something elsewhere, where he might have changed both folders.
    taken: [usize; 2],
}

impl Session {
    fn new(seed: u64) -> Self {
        let mut dice = Rng::new(seed);
        // From the smallest there is to 48 MiB, hardly ever a round number.
        let sector = *dice.pick(&[512, 1024, 2048, 4096]);
        let most = if dice.chance(50) { 2 << 20 } else { 40 << 20 };
        let bytes = ((8 << 20) + dice.below(most)).next_multiple_of(sector as usize);
        let disk = Shared(Rc::new(RefCell::new(made_by_driver(bytes, seed as u8).with_sectors_of(sector))));
        let volume = Duff::mount(Whole::new(disk.clone()).unwrap(), clock).unwrap();
        Self { disk, sector, volume, dice, records: 0, extents: 0, answers: [0; 2], taken: [0; 2] }
    }

    /// Reads the disk as it is at this moment, and asks the driver.
    fn look(&mut self) -> Volume {
        let (volume, tree) = {
            let disk = self.disk.0.borrow();
            let mut source = disk.as_slice();
            let volume = read_whole(&mut source);
            assert_tidy(&volume);
            let tree = seen_by_reader(&mut source, &volume);
            (volume, tree)
        };
        if let Some(difference) = difference(&tree, &seen_by_driver(&mut self.volume)) {
            panic!("the reader and the driver differ: {difference}");
        }
        assert_eq!(self.volume.info().unwrap().free_bytes, u64::from(volume.free_blocks.saturating_sub(BLOCKS_ASIDE)) * 4096);
        self.records += volume.journal.records.len();
        self.extents = self.extents.max(volume.nodes.values().map(|node| node.extents.len()).max().unwrap());
        volume
    }

    /// Random changes, held against a model as those of any file system.
    fn ordinary(&mut self, model: &mut model::Tree, steps: usize) {
        for _ in 0..steps {
            driver_operation(&mut self.volume, model, &mut self.dice);
            self.what_only_this_one_does(model);
            if self.dice.chance(8) {
                let volume = self.look();
                let found = as_model(&seen_by_reader(&mut self.disk.0.borrow().as_slice(), &volume));
                assert!(found == *model, "{}", model::difference(model, &found));
                assert!(driver_tree(&mut self.volume) == *model);
                self.who_may_do_what(&volume);
            }
        }
    }

    /// Asks both for everything on the volume what somebody may do with it.
    fn who_may_do_what(&mut self, volume: &Volume) {
        let paths: Vec<String> = volume.tree().into_iter().map(|item| item.path).chain(["/".into()]).collect();
        let owners: Vec<u32> = volume.nodes.values().map(|node| node.owner).chain([0, 1]).collect();
        for _ in 0..4 {
            let home = self.dice.chance(50).then(|| self.dice.pick(&paths).clone()).filter(|home| home != "/");
            let user = *self.dice.pick(&owners);
            let is_administrator = self.dice.chance(30);
            // The system is never the one who is left.
            let is_alone = user != 0 && self.dice.chance(20);
            let person = Person { number: user, is_administrator, is_alone, home: home.as_deref() };
            let who = Who { user, is_administrator, is_alone, home: home.as_deref(), bin: None, refusal: "" };
            for path in &paths {
                let mut may = |want| match ask(&mut self.volume, &who, path, want) {
                    Ok(()) => true,
                    Err(FsError::NotAllowed(_)) => false,
                    Err(error) => panic!("{path}: {error}"),
                };
                let mut said = Allowed { see: may(Want::See), read: may(Want::Read), write: may(Want::Write), rename: may(Want::Change) };
                // The root folder is in no folder, so the document has nothing to say here.
                said.rename &= path != "/";
                assert_eq!(volume.allowed(path, person), Some(said), "{who:?} {path}");
                self.answers[usize::from(said.read)] += 1;
            }
            let is_folder = |path: &String| volume.find(path).is_some_and(|node| node.kind == Kind::Folder);
            let folders: Vec<String> = paths.iter().filter(|path| is_folder(path)).cloned().collect();
            for _ in 0..20 {
                let from = self.dice.pick(&paths).clone();
                let to = if self.dice.chance(40) {
                    self.dice.pick(&paths).clone()
                } else {
                    let own = home.as_ref().filter(|home| folders.contains(home) && self.dice.chance(60));
                    let folder = own.unwrap_or_else(|| self.dice.pick(&folders));
                    format!("{}/taken there", folder.trim_end_matches('/'))
                };
                if from == "/" || to == "/" {
                    continue;
                }
                let may = ask_to_take(&mut self.volume, &who, &from, &to, true);
                assert!(matches!(may, Ok(()) | Err(FsError::NotAllowed(_))), "{from} to {to}: {may:?}");
                assert_eq!(volume.may_take(&from, &to, person), may.is_ok(), "{who:?} {from} to {to}");
                if [&from, &to].into_iter().all(|path| ask(&mut self.volume, &who, path, Want::Change).is_ok()) {
                    self.taken[usize::from(may.is_ok())] += 1;
                }
            }
        }
    }

    /// What the tests of all file systems do not try.
    fn what_only_this_one_does(&mut self, model: &mut model::Tree) {
        if model.is_empty() {
            return;
        }
        let dice = &mut self.dice;
        let keys: Vec<String> = model.keys().cloned().collect();
        let key = dice.pick(&keys).clone();
        match dice.below(40) {
            0..5 => {
                let access = Access { owner: dice.below(3000) as u32, mode: dice.below(16) as u16 };
                self.volume.set_access(&key, access).unwrap();
            }
            5..8 => self.volume.sync().unwrap(),
            8 => self.volume.settle().unwrap(),
            9 => {
                if let Node::File(contents) = &mut model.get_mut(&key).unwrap().1 {
                    let at = dice.below(contents.len() + 1);
                    let length = dice.below(contents.len() - at + 1);
                    let data = dice.bytes(length);
                    self.volume.overwrite(&key, at as u64, &data).unwrap();
                    contents[at..at + length].copy_from_slice(&data);
                }
            }
            10 => {
                let bytes = dice.below(50_000);
                if !model.contains_key("/one piece") {
                    self.volume.create_contiguous("/One Piece", bytes as u32).unwrap();
                    model.insert("/one piece".into(), ("One Piece".into(), Node::File(vec![0; bytes])));
                }
            }
            11..13 => {
                let time = Timestamp { year: 1601 + dice.below(4000) as u16, ..clock() };
                self.volume.set_modified(&key, time).unwrap();
            }
            _ => {}
        }
    }

    /// Fills the volume with small files, takes away every second one and
    /// writes large ones into what is left.
    fn in_pieces(&mut self) {
        self.volume.create_dir("/small").unwrap();
        let count = 100 + self.dice.below(3000);
        let mut written = 0;
        for index in 0..count {
            let data = self.dice.bytes(1 + index % 4096);
            match self.volume.write(&format!("/small/{index}"), &data, WriteMode::Replace) {
                Ok(()) => written += 1,
                Err(error) => {
                    assert!(error.is_full(), "{error}");
                    break;
                }
            }
        }
        // What is behind them goes to files that stay, so that there is
        // nothing but holes.
        self.fill("/large", 1 << 20);
        self.look();
        for index in (0..written).step_by(2) {
            self.volume.remove(&format!("/small/{index}")).unwrap();
        }
        self.look();
        self.fill("/in pieces", 1 << 20);
        self.look();
        // From the end, so that the extent blocks go one after the other.
        for name in ["/in pieces", "/large 0", "/small/1"] {
            let _ = self.volume.write(name, b"short", WriteMode::Replace);
        }
        self.look();
        self.volume.settle().unwrap();
        self.look();
    }

    /// Writes until there is no room for one more byte.
    fn fill(&mut self, name: &str, largest: usize) {
        for index in 0.. {
            let name = format!("{name} {index}");
            let mut size = largest;
            while size > 0 {
                let data = self.dice.bytes(size);
                match self.volume.write(&name, &data, WriteMode::Append) {
                    Ok(()) => {}
                    Err(error) if error.is_full() => size /= 4,
                    Err(error) => panic!("{name}: {error}"),
                }
                if self.dice.chance(3) {
                    break;
                }
            }
            if size == 0 {
                return;
            }
        }
    }

    /// Takes every node there is, and fills a folder over its first block.
    fn all_nodes(&mut self) {
        self.volume.create_dir("/many").unwrap();
        for index in 0.. {
            match self.volume.create_dir(&format!("/many/{index}")) {
                Ok(()) => {}
                Err(error) if error.is_full() => break,
                Err(error) => panic!("{error}"),
            }
        }
        let volume = self.look();
        let is_full = volume.nodes.len() as u32 >= volume.superblock.nodes - 1 - NODES_ASIDE;
        assert!(is_full || volume.free_blocks < BLOCKS_ASIDE + 8, "room is left");
        for index in (0..500).step_by(3) {
            self.volume.remove(&format!("/many/{index}")).unwrap();
        }
        self.look();
    }

    /// The end: what is on the disk is read once more by both, from the
    /// beginning, first with the log and then without.
    fn end(mut self) {
        self.look();
        let image = self.disk.0.borrow().as_slice().to_vec();
        read_by_both(&image, self.sector);
        self.volume.unmount().unwrap();
        assert!(self.look().journal.records.is_empty());
    }
}

fn many(seeds: std::ops::Range<u64>) {
    let (mut records, mut extents, mut answers, mut taken) = (0, 0, [0; 2], [0; 2]);
    for seed in seeds {
        let mut session = Session::new(seed);
        println!("session {seed}: {} bytes, sectors of {}", session.disk.0.borrow().as_slice().len(), session.sector);
        match seed % 5 {
            0 => session.in_pieces(),
            1 => session.all_nodes(),
            _ => {}
        }
        let mut model = as_model(&seen_by_driver(&mut session.volume));
        // A volume that is full has no room for what the model expects.
        if seed % 5 > 1 {
            let steps = 20 + session.dice.below(100);
            session.ordinary(&mut model, steps);
        }
        records += session.records;
        extents = extents.max(session.extents);
        answers = [answers[0] + session.answers[0], answers[1] + session.answers[1]];
        taken = [taken[0] + session.taken[0], taken[1] + session.taken[1]];
        session.end();
    }
    println!("{records} records were read, and a file with {extents} extents; {answers:?} times somebody could not read and could");
    println!("{taken:?} times somebody could not take something to where he could change things, and could");
    assert!(records > 1000 && extents > 14 + 509, "these sessions show little");
    assert!(answers.iter().all(|&times| times > 1000), "these sessions show little of the rights");
    assert!(taken.iter().all(|&times| times > 100), "these sessions show little of what is taken elsewhere");
}

#[test]
fn what_the_driver_leaves_is_what_the_document_says() {
    many(0..40);
}

#[test]
#[ignore = "takes minutes"]
fn a_thousand_volumes_of_the_driver_are_what_the_document_says() {
    many(1000..2000);
}

/// A request to the disk fails in the middle of a change. The driver makes good
/// what it can; where it says that a change has failed, the disk may have it
/// all the same, but as a whole.
#[test]
fn a_request_that_fails_leaves_a_volume_that_was_there() {
    let mut image = made_by_driver(8 << 20, 4).into_vec();
    let (mut refused, mut made_good) = (0, 0);
    for round in 0..400 {
        let mut dice = Rng::new(round);
        let steps: Vec<(u64, String, String)> = (0..4)
            .map(|_| {
                let name = |dice: &mut Rng| format!("/{}{}", ["", "folder/"][dice.below(2)], dice.below(6));
                (dice.next(), name(&mut dice), name(&mut dice))
            })
            .collect();
        let start = crate::NOW.get();
        let take = |volume: &mut dyn FileSystem, index: usize| -> Result<(), FsError> {
            let (seed, path, other) = &steps[index];
            let mut dice = Rng::new(*seed);
            // The same time for the same step, whatever was before it.
            crate::NOW.set(start + index as i64 * 60);
            let size = dice.below(20_000);
            match dice.below(8) {
                0..3 => volume.write(path, &dice.bytes(size), WriteMode::Replace),
                3 => volume.write(path, &dice.bytes(size), WriteMode::Append),
                4 => volume.remove(path),
                5 => volume.replace(path, other),
                6 => volume.create_dir("/folder"),
                _ => volume.settle(),
            }
        };
        // What it would be after each step.
        let mut volume = mount(image.clone(), 512);
        let mut states = vec![seen_by_driver(&mut volume)];
        let results: Vec<Result<(), FsError>> = (0..steps.len())
            .map(|index| {
                let result = take(&mut volume, index);
                states.push(seen_by_driver(&mut volume));
                result
            })
            .collect();

        let countdown = Rc::new(Cell::new(None));
        let disk = GlitchDisk {
            inner: MemoryDisk::from_vec(image),
            countdown: countdown.clone(),
            error: BlockError::DeviceError,
            carried_out: dice.chance(50),
            flushes_too: true,
        };
        let mut glitch = Duff::mount(disk, clock).unwrap();
        countdown.set(Some(dice.below(30) as u64));
        let failed = (0..steps.len()).find(|index| take(&mut glitch, *index) != results[*index]);
        let has_happened = countdown.get().is_none();
        let left = glitch.into_device().inner.into_vec();
        let (_, tree) = read_by_both(&left, 512);
        match failed {
            Some(step) => {
                let is = |state: usize| difference(&tree, &states[state]).is_none();
                assert!(is(step) || is(step + 1), "round {round}, step {step}: neither old nor new");
                refused += 1;
            }
            None => {
                assert_eq!(difference(&tree, &states[steps.len()]), None, "round {round}");
                made_good += u32::from(has_happened);
            }
        }
        image = image_of(volume);
    }
    println!("{refused} changes failed, {made_good} times it was made good");
    assert!(refused > 20 && made_good > 20);
}

/// What the document says of the times, owners, rights and generations of things,
/// and the driver does not tell, or tells only in part.
#[test]
fn what_is_written_down_beside_the_contents() {
    let mut by_hand = ByHand::new(Shape::usual(2048), "", &mut Rng::new(1), 0);
    // Its lowest 20 bits go into a generation.
    by_hand.epoch = 0x3_1234_5678;
    by_hand.write_header(by_hand.epoch - 1, 0);
    by_hand.settle();
    let disk = Shared(Rc::new(RefCell::new(MemoryDisk::from_vec(by_hand.image))));
    let mut volume = Duff::mount(disk.clone(), clock).unwrap();
    let look = || read_whole(&mut disk.0.borrow().as_slice());
    // The number of the record that is written next.
    let next = |volume: &Volume| (volume.journal.epoch * 4096 + volume.journal.records.len() as u64 % 4096) as u32;

    volume.create_dir("/folder").unwrap();
    volume.set_access("/folder", Access { owner: 77, mode: 5 }).unwrap();
    let before = look();
    let folder = before.find("/folder").unwrap().clone();
    assert_eq!((folder.owner, folder.mode, folder.changed), (77, 5, folder.made));
    volume.write("/folder/File", b"one", WriteMode::Replace).unwrap();
    let after = look();
    let file = after.find("/folder/file").unwrap().clone();
    assert_eq!((file.owner, file.mode, file.parent), (77, 5, folder.number));
    assert!(file.made > folder.made && file.changed >= file.made);
    assert_eq!(file.generation, next(&before));
    assert_eq!(after.find("/folder").unwrap().changed, folder.changed);

    // More contents, and others in their place.
    volume.write("/folder/file", b" and two", WriteMode::Append).unwrap();
    let longer = look().find("/folder/file").unwrap().clone();
    assert_eq!((longer.made, longer.generation), (file.made, file.generation));
    assert!(longer.changed > file.changed);
    volume.overwrite("/folder/file", 0, b"ONE").unwrap();
    assert_eq!(look().find("/folder/file"), Some(&longer));

    // Something else gets the name, and with it all that is not contents.
    volume.write("/other", b"three", WriteMode::Replace).unwrap();
    let other = look().find("/other").unwrap().clone();
    assert_eq!((other.owner, other.mode), (1000, 15));
    volume.replace("/other", "/FOLDER/FILE").unwrap();
    let last = look();
    let now = last.find("/folder/file").unwrap();
    assert_eq!((now.number, now.generation, now.changed), (other.number, other.generation, other.changed));
    assert_eq!((now.owner, now.mode, now.made, &now.name), (file.owner, file.mode, file.made, &file.name));

    // The node is taken once more, by something else.
    let before = look();
    volume.create_dir("/again").unwrap();
    let again = look().find("/again").unwrap().clone();
    assert_eq!((again.number, again.generation), (file.number, next(&before)));
    assert!(again.generation != file.generation);
}

impl Source for SparseDisk {
    fn bytes(&self) -> u64 {
        self.bytes
    }

    fn read_at(&mut self, at: u64, into: &mut [u8]) -> Result<(), String> {
        self.get(at, into);
        Ok(())
    }
}

/// Volumes larger than any memory: more than one block in each map, and a node
/// table of gigabytes.
fn large(bytes: u64) {
    let mut disk = SparseDisk::new(bytes, 4096);
    let wanted = Format { label: "", id: [3; 16], made: clock(), owner: 7 };
    format(&mut disk, &wanted, &mut |_, _| ()).unwrap();
    let mut volume = Duff::mount(Whole::new(disk).unwrap(), clock).unwrap();
    let mut dice = Rng::new(bytes);
    let mut model = model::Tree::new();
    for _ in 0..100 {
        driver_operation(&mut volume, &mut model, &mut dice);
    }
    let tree = seen_by_driver(&mut volume);
    let free = volume.info().unwrap().free_bytes;
    let mut disk = volume.into_device().into_inner();
    let found = read_whole(&mut disk);
    assert_tidy(&found);
    assert_eq!(difference(&seen_by_reader(&mut disk, &found), &tree), None);
    assert_eq!(u64::from(found.free_blocks - BLOCKS_ASIDE) * 4096, free);
    assert_eq!(u64::from(found.superblock.blocks), bytes / 4096);
    assert!(found.superblock.block_map_blocks > 1 && found.superblock.node_map_blocks > 1);
}

#[test]
fn volumes_larger_than_any_memory() {
    large((1 << 40) + 512 * 5);
    large(5 << 40);
    // As large as a volume can be: the number of the blocks has 32 bits.
    large((16 << 40) - 4096);
}

/// The names in both are compared character by character. The driver takes a
/// path in any spelling; the reader finds the same thing.
#[test]
fn both_find_a_thing_under_every_spelling() {
    let mut disk = made_by_driver(8 << 20, 9);
    let mut volume = Duff::mount(&mut disk, clock).unwrap();
    let names = ["Ordner", "ÉCOLE", "\u{130}stanbul", "\u{212A}elvin", "ΟΔΟΣ", "straße", "ǅ", "Ⅷ", "ꙀꙂ", "𐐀"];
    for name in names {
        volume.write(&format!("/{name}"), name.as_bytes(), WriteMode::Replace).unwrap();
        assert_eq!(read_all(&mut volume, &format!("/{name}")), name.as_bytes());
    }
    let spelled = names.map(|name| [name.to_string(), name::lower(name), name.to_uppercase(), name.to_lowercase()]);
    let mut answers = Vec::new();
    for spelling in spelled.iter().flatten() {
        let mut buffer = [0; 40];
        let read = volume.read_at(&format!("/{spelling}"), 0, &mut buffer);
        answers.push((spelling, read.ok().map(|count| buffer[..count].to_vec())));
    }
    let image = disk.into_vec();
    let mut source = &image[..];
    let found = read_whole(&mut source);
    for (spelling, answer) in answers {
        let node = found.find(&format!("/{spelling}")).filter(|node| node.kind == Kind::File);
        assert_eq!(node.map(|node| found.contents(&mut source, node).unwrap()), answer, "{spelling}");
    }
}
