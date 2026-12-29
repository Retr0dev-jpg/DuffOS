//! The programs of two versions change places on real volumes: with the power cut after
//! every write, and with no room left. What has to hold is in `duffos_pack::versions`:
//! whichever of the two starts next, it has programs of its own, and they are whole.
//!
//! An update is brought to such a volume in the same ways (`duffos_pack::system`): a
//! version that is in its place is whole.

use std::cell::RefCell;
use std::rc::Rc;

use duffos_fs::block::{BlockDevice, BlockError};
use duffos_fs::duff::{self, Duff};
use duffos_fs::fat32::{self, Fat32};
use duffos_fs::{FileSystem, FsError, Timestamp, VolumeKind, WriteMode};
use duffos_lang::{Plain, Said, Say};
use duffos_pack::install::{Entry, Failure, Room, System};
use duffos_pack::keys::Keyring;
use duffos_pack::sign::sign_update;
use duffos_pack::system::{self, Description, Halt, Update, Updater};
use duffos_pack::versions::{self, Change, FOLDERS, KERNEL_FILE, MANAGER_FILE, PROGRAMS, VERSION_FILE};
use duffos_pack::{SUMS_FILE, Sha256, Sums, from_memory};

use super::disk::{Contents, Lost, Recorder, each_cut};

const OLD: &str = "0.6.0";
const NEW: &str = "0.7.0";
const KINDS: [VolumeKind; 2] = [VolumeKind::Fat32, VolumeKind::Duff];

fn clock() -> Timestamp {
    Timestamp { year: 2027, ..Timestamp::EPOCH }
}

/// A volume as the kernel moves things on it.
struct Root(Box<dyn FileSystem>);

fn failed(what: &str, error: FsError) -> Failure {
    let error: &dyn Say = &error;
    Said::new("{what}: {error}", &[("what", &Plain(what)), ("error", error)])
}

/// `versions` asks for nothing but files.
impl System for Root {
    fn find(&mut self, path: &str) -> Result<Option<bool>, Failure> {
        match self.0.metadata(path) {
            Ok(found) => Ok(Some(found.is_dir)),
            Err(FsError::NotFound) => Ok(None),
            Err(error) => Err(failed(path, error)),
        }
    }

    fn list(&mut self, folder: &str) -> Result<Vec<Entry>, Failure> {
        let entries = self.0.list(folder).map_err(|error| failed(folder, error))?;
        Ok(entries.into_iter().map(|entry| Entry { name: entry.name, is_folder: entry.is_dir }).collect())
    }

    fn create_dir(&mut self, path: &str) -> Result<(), Failure> {
        self.0.create_dir(path).map_err(|error| failed(path, error))
    }

    fn write(&mut self, path: &str, data: &[u8], append: bool) -> Result<(), Failure> {
        let mode = if append { WriteMode::Append } else { WriteMode::Replace };
        self.0.write(path, data, mode).map_err(|error| failed(path, error))
    }

    fn read(&mut self, path: &str) -> Result<Vec<u8>, Failure> {
        let size = self.0.metadata(path).map_err(|error| failed(path, error))?.size;
        let mut bytes = vec![0; size as usize];
        let count = self.0.read_at(path, 0, &mut bytes).map_err(|error| failed(path, error))?;
        bytes.truncate(count);
        Ok(bytes)
    }

    fn read_at(&mut self, path: &str, at: u64, into: &mut [u8]) -> Result<usize, Failure> {
        self.0.read_at(path, at, into).map_err(|error| failed(path, error))
    }

    fn remove(&mut self, path: &str) -> Result<(), Failure> {
        self.0.remove(path).map_err(|error| failed(path, error))
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), Failure> {
        self.0.rename(from, to).map_err(|error| failed(from, error))
    }

    fn sync(&mut self) -> Result<(), Failure> {
        self.0.sync().map_err(|error| failed("/", error))
    }

    fn room(&mut self) -> Result<Room, Failure> {
        let info = self.0.info().map_err(|error| failed("/", error))?;
        Ok(Room { free_bytes: info.free_bytes, cluster_bytes: info.cluster_bytes })
    }

    fn value(&mut self, _: &str) -> Option<String> {
        unreachable!()
    }

    fn set(&mut self, _: &str, _: &str) -> Result<(), Failure> {
        unreachable!()
    }

    fn unset(&mut self, _: &str) -> Result<(), Failure> {
        unreachable!()
    }

    fn values(&mut self, _: &str) -> Vec<(String, String)> {
        unreachable!()
    }

    fn keys(&mut self, _: &str) -> Vec<String> {
        unreachable!()
    }

    fn homes(&mut self) -> Vec<String> {
        unreachable!()
    }
}

/// Mounts a volume as a start does: what a cut has left is put in order first. Says what
/// is damaged as well.
fn open(kind: VolumeKind, disk: impl BlockDevice + 'static) -> (Root, Option<&'static str>) {
    match kind {
        VolumeKind::Fat32 => {
            let mut volume = Fat32::mount(disk, clock).unwrap();
            let damage = if volume.was_dirty() { volume.check().unwrap().damage } else { None };
            (Root(Box::new(volume)), damage)
        }
        VolumeKind::Duff => (Root(Box::new(Duff::mount(disk, clock).unwrap())), None),
    }
}

/// The same for a volume that nothing can have damaged.
fn mount(kind: VolumeKind, disk: impl BlockDevice + 'static) -> Root {
    let (root, damage) = open(kind, disk);
    assert_eq!(damage, None);
    root
}

impl Root {
    /// Makes a file, and the folders it is in.
    fn put(&mut self, path: &str, contents: &[u8]) {
        for (end, _) in path.match_indices('/').skip(1) {
            match self.0.create_dir(&path[..end]) {
                Ok(()) | Err(FsError::AlreadyExists) => {}
                Err(error) => panic!("{path}: {error}"),
            }
        }
        self.0.write(path, contents, WriteMode::Replace).unwrap();
    }

    /// Leaves no room for anything.
    fn fill_up(&mut self) {
        let mut piece = vec![0; 1 << 20];
        while !piece.is_empty() {
            match self.0.write("/full.bin", &piece, WriteMode::Append) {
                Ok(()) => {}
                Err(FsError::NoSpace) => piece.truncate(piece.len() / 2),
                Err(error) => panic!("{error}"),
            }
        }
    }

    /// The folder of a version: a file that says whose it is, and some more.
    fn fill(&mut self, folder: &str, version: &str) {
        for number in 0..20 {
            self.put(&format!("{folder}/it/a program with number {number}.app"), format!("{version} {number}").repeat(200).as_bytes());
        }
        self.put(&format!("{folder}/{VERSION_FILE}"), versions::version_text(version).as_bytes());
    }

    /// Starts a version: everything that follows it is its own afterwards, and whole.
    fn start(&mut self, version: &str) {
        for folder in FOLDERS {
            let change = versions::change_over(self, folder, version).unwrap();
            assert!(!matches!(change, Change::Missing { .. }), "{folder} of {version}: {change:?}");
            for number in 0..20 {
                let path = format!("{}/it/a program with number {number}.app", versions::place(folder));
                let contents = self.read(&path).unwrap();
                assert!(contents.starts_with(format!("{version} {number}").as_bytes()), "{path} is not that of {version}");
            }
        }
    }
}

/// A volume on which the older version runs. The newer one lies beside it, as an update
/// has brought it; the folder where the older one is to go has its kernel in it already.
fn updated(kind: VolumeKind, sectors: u64) -> Contents {
    let mut disk = Contents::new(sectors, 512);
    match kind {
        VolumeKind::Fat32 => {
            let wanted = fat32::Format { label: "ROOT", serial: 7, hidden_sectors: 0, cluster_bytes: None, made: clock() };
            fat32::format(&mut disk, &wanted, &mut |_, _| {}).unwrap();
        }
        VolumeKind::Duff => {
            let wanted = duff::Format { label: "ROOT", id: [7; 16], made: clock(), owner: 0 };
            duff::format(&mut disk, &wanted, &mut |_, _| {}).unwrap();
        }
    }
    let shared = Shared::new(Recorder::new(disk));
    let mut root = mount(kind, shared.clone());
    for folder in FOLDERS {
        root.fill(&versions::place(folder), OLD);
        root.fill(&versions::kept(NEW, folder), NEW);
    }
    root.put(&versions::kept(OLD, "kernel.efi"), b"MZ");
    root.put(&versions::kept(NEW, "kernel.efi"), b"MZ");
    root.0.unmount().unwrap();
    shared.0.borrow().contents.clone()
}

/// A disk that can be looked at while a volume on it is mounted.
#[derive(Clone)]
struct Shared(Rc<RefCell<Recorder>>);

impl Shared {
    fn new(recorder: Recorder) -> Self {
        Self(Rc::new(RefCell::new(recorder)))
    }
}

impl BlockDevice for Shared {
    fn sector_count(&self) -> u64 {
        self.0.borrow().sector_count()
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

#[test]
fn the_power_goes_while_the_programs_change_places() {
    /// Some orders in which a disk can bring to the medium what it was told since the
    /// last flush. None of them may cost a folder: there is no other copy of it.
    const WAYS: [Lost; 9] = [
        Lost::Nothing,
        Lost::Everything,
        Lost::Last,
        Lost::One(0),
        Lost::One(1),
        Lost::One(2),
        Lost::Some(1),
        Lost::Some(2),
        Lost::Some(3),
    ];
    for kind in KINDS {
        let before = updated(kind, 70 * 2048);
        for (from, to) in [(OLD, NEW), (NEW, OLD)] {
            // The way back begins where the way there has led to.
            let shared = Shared::new(Recorder::new(before.clone()));
            let mut root = mount(kind, shared.clone());
            root.start(from);
            root.0.unmount().unwrap();
            let disk = shared.0.borrow().contents.clone();

            let shared = Shared::new(Recorder::new(disk.clone()));
            let mut root = mount(kind, shared.clone());
            root.start(to);
            let events = shared.0.borrow().events.clone();
            let mut cuts = 0;
            each_cut(&disk, &events, &WAYS, |_, _, left| {
                for next in [from, to] {
                    let mut root = mount(kind, left.clone());
                    root.start(next);
                    // Nothing was lost of the other one either.
                    root.start(if next == from { to } else { from });
                    cuts += 1;
                }
            });
            assert!(cuts > 40, "{kind:?}: only {cuts} cuts");
        }
    }
}

#[test]
fn the_programs_change_places_on_a_volume_that_is_full() {
    for kind in KINDS {
        let mut root = mount(kind, updated(kind, 70 * 2048));
        root.fill_up();
        assert_eq!(root.0.write("/more.bin", &[1; 100_000], WriteMode::Replace), Err(FsError::NoSpace));
        root.start(NEW);
        root.start(OLD);
        root.start(NEW);

        // Where the version before has no folder, there may be no room for one either.
        // Then the programs stay where they were.
        let mut root = mount(kind, updated(kind, 70 * 2048));
        root.0.remove(&versions::kept(OLD, "kernel.efi")).unwrap();
        root.0.remove(&format!("{}/{OLD}", versions::VERSIONS)).unwrap();
        root.fill_up();
        match versions::change_over(&mut root, PROGRAMS, NEW) {
            Ok(change) => assert_eq!(change, Change::Done { before: Some(OLD.into()) }),
            Err(why) => {
                assert!(why.to_string().ends_with(": no space left"), "{why}");
                root.start(OLD);
            }
        }
    }
}

/// The version that an update brings to a volume where [`OLD`] runs and [`NEW`] is kept.
const LATER: &str = "0.8.0";

/// An update to [`LATER`], signed by the maker of the tests.
fn update() -> Vec<u8> {
    update_with(100_000)
}

/// The same with a kernel of so many bytes.
fn update_with(kernel: usize) -> Vec<u8> {
    let mut files = vec![(KERNEL_FILE.to_string(), vec![7; kernel]), (MANAGER_FILE.to_string(), b"the boot manager".to_vec())];
    for folder in FOLDERS {
        files.extend((0..20).map(|number| {
            (format!("{folder}/it/a program with number {number}.app"), format!("{LATER} {number}").repeat(200).into_bytes())
        }));
        files.push((format!("{folder}/{VERSION_FILE}"), versions::version_text(LATER).into_bytes()));
    }
    let files: Vec<(&str, &[u8])> = files.iter().map(|(name, bytes)| (name.as_str(), bytes.as_slice())).collect();
    let description =
        Description { version: LATER.into(), from: OLD.into(), date: "2027-01-15".into(), about: String::new() };
    let update = system::build(&description, &files).unwrap();
    let key = include_str!("../../../../tests/keys/test-maker.key");
    let digits = key.lines().find_map(|line| line.strip_prefix("secret = ")).unwrap();
    let mut secret = [0; 32];
    for (byte, pair) in secret.iter_mut().zip(digits.as_bytes().chunks(2)) {
        *byte = u8::from_str_radix(str::from_utf8(pair).unwrap(), 16).unwrap();
    }
    sign_update(&update, &secret).unwrap()
}

/// Why it was not written, which nobody has stopped.
fn in_words(halt: Halt<impl ToString>) -> String {
    match halt {
        Halt::Failed(failure) => failure.to_string(),
        Halt::Stopped => panic!("nobody has stopped it"),
    }
}

impl Root {
    fn check(&mut self, update: &[u8]) -> Result<Update, String> {
        system::known(&Keyring::of_the_system(true), OLD, update.len() as u64, from_memory(update))
            .map_err(|refusal| refusal.to_string())
            .and_then(|known| Updater::new(self).check(known, |_, _| true).map_err(in_words))
    }

    fn take(&mut self, update: &[u8]) -> Result<(), String> {
        let checked = self.check(update)?;
        let written = Updater::new(self).write(&checked, from_memory(update), |_, _, _| true);
        written.map_err(in_words)
    }

    /// Whether [`LATER`] is in its place. If it is, it has to be whole.
    fn has_later(&mut self) -> bool {
        let is_there = versions::list(self).unwrap().contains(&LATER.to_string());
        if is_there {
            let sums = Sums::parse(&self.read(&versions::kept(LATER, SUMS_FILE)).unwrap()).unwrap();
            let kernel = self.read(&versions::kept(LATER, KERNEL_FILE)).unwrap();
            assert_eq!(sums.of(KERNEL_FILE), Some(&Sha256::of(&kernel)));
            self.start(LATER);
        }
        is_there
    }
}

#[test]
fn the_power_goes_while_an_update_is_brought() {
    /// Some orders in which a disk can bring to the medium what it was told since the
    /// last flush.
    const WAYS: [Lost; 6] = [Lost::Nothing, Lost::Everything, Lost::Last, Lost::One(0), Lost::Some(1), Lost::Some(2)];
    let update = update();
    for kind in KINDS {
        let before = updated(kind, 70 * 2048);
        let shared = Shared::new(Recorder::new(before.clone()));
        let mut root = mount(kind, shared.clone());
        root.take(&update).unwrap();
        let events = shared.0.borrow().events.clone();
        assert!(root.has_later());
        let (mut without, mut with, mut damaged) = (0, 0, 0);
        each_cut(&before, &events, &WAYS, |index, lost, left| {
            let (mut root, damage) = open(kind, left);
            if let Some(what) = damage {
                // FAT has no journal: what was being written may be damaged if the disk
                // writes in an order of its own, but nothing else is.
                assert!(kind == VolumeKind::Fat32 && matches!(lost, Lost::One(_) | Lost::Some(_)), "{kind:?}, {lost:?}: {what}");
                damaged += 1;
                root.start(OLD);
                root.start(NEW);
                // Whole, if it is there.
                root.has_later();
                return;
            }
            versions::remove_unfinished(&mut root).unwrap();
            // The version that runs, and the one that is kept, are as they were.
            root.start(OLD);
            if root.has_later() {
                with += 1;
                root.start(NEW);
            } else {
                without += 1;
                // Now and then the update is taken again, which takes its time.
                if index % 40 == 0 && matches!(lost, Lost::Some(_)) {
                    root.take(&update).unwrap_or_else(|why| panic!("{kind:?}, event {index}: {why}"));
                    assert!(root.has_later());
                }
            }
        });
        println!("{kind:?}: {without} without it, {with} with it, {damaged} with damage");
        assert!(without > 100 && with >= 1 && damaged < without, "{kind:?}: {without} without it, {with} with it, {damaged} with damage");
    }
}

#[test]
fn an_update_that_does_not_fit_leaves_the_volume_as_it_was() {
    let update = update();
    for kind in KINDS {
        let mut root = mount(kind, updated(kind, 70 * 2048));
        root.fill_up();
        let why = root.take(&update).unwrap_err();
        assert!(why.starts_with("it needs ") && why.ends_with(" are free"), "{why}");
        // The room is gone after the check: somebody else has taken it meanwhile.
        for pieces in [1, 8, 20] {
            let mut root = mount(kind, updated(kind, 70 * 2048));
            let checked = root.check(&update).unwrap();
            root.fill_up();
            root.0.remove("/full.bin").unwrap();
            let free = root.0.info().unwrap().free_bytes;
            let taken = vec![0; (free - pieces * 8192) as usize];
            root.0.write("/full.bin", &taken, WriteMode::Replace).unwrap();
            let why = in_words(Updater::new(&mut root).write(&checked, from_memory(&update), |_, _, _| true).unwrap_err());
            assert!(why.ends_with(": no space left"), "{kind:?}, {pieces}: {why}");
            assert_eq!(versions::remove_unfinished(&mut root), Ok(0), "{kind:?}, {pieces}: something was left");
            assert!(!root.has_later());
            root.start(OLD);
            root.start(NEW);
        }
    }
}

/// Whoever ends the program in the middle leaves a folder behind that takes the room of
/// the next try.
#[test]
fn what_is_left_of_an_update_makes_room_for_the_next_try() {
    let update = update();
    for kind in KINDS {
        let mut root = mount(kind, updated(kind, 70 * 2048));
        let needs = root.check(&update).unwrap().needs_bytes;
        root.put(&versions::kept(&format!("{LATER}.new"), KERNEL_FILE), &vec![1; needs as usize]);
        root.fill_up();
        root.0.remove("/full.bin").unwrap();
        let free = root.0.info().unwrap().free_bytes;
        root.0.write("/full.bin", &vec![0; (free - needs / 2) as usize], WriteMode::Replace).unwrap();
        assert!(root.0.info().unwrap().free_bytes < needs, "{kind:?}");
        root.take(&update).unwrap_or_else(|why| panic!("{kind:?}: {why}"));
        assert!(root.has_later());
        root.start(OLD);
        root.start(NEW);
    }
}

/// What the check asks for is enough: the update is taken on a volume that has just that
/// much room, whatever lies there already.
#[test]
fn an_update_is_taken_where_there_is_just_room_for_it() {
    /// More than one block of either file system, so that a file is made smaller by it.
    const STEP: u64 = 4096;
    for kernel in [100_000, 12_000_000] {
        let update = update_with(kernel);
        for (kind, lies) in KINDS.into_iter().flat_map(|kind| ["nothing", "rubbish", "another"].map(|lies| (kind, lies))) {
            let mut root = mount(kind, updated(kind, 100 * 2048));
            match lies {
                "rubbish" => root.put(&versions::kept(&format!("{LATER}.new"), "Apps/it/half.app"), &[1; 3000]),
                "another" => root.put(&versions::kept(LATER, KERNEL_FILE), b"another"),
                _ => {}
            }
            let needs = root.check(&update).unwrap().needs_bytes;
            let free = |root: &mut Root| root.0.info().unwrap().free_bytes;
            let mut full = (free(&mut root) - needs).next_multiple_of(STEP);
            root.0.write("/full.bin", &vec![0; full as usize], WriteMode::Replace).unwrap();
            while free(&mut root) < needs {
                full -= STEP;
                root.0.write("/full.bin", &vec![0; full as usize], WriteMode::Replace).unwrap();
            }
            let when = format!("{kind:?}, a kernel of {kernel} bytes, {lies} there, {needs} needed, {} free", free(&mut root));
            assert!(free(&mut root) < needs + 2 * STEP, "{when}");
            root.take(&update).unwrap_or_else(|why| panic!("{when}: {why}"));
            assert!(root.has_later(), "{when}");
        }
    }
}
