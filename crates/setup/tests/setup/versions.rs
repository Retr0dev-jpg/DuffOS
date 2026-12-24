//! The programs of two versions change places on real volumes: with the power cut after
//! every write, and with no room left. What has to hold is in `duffos_pack::versions`:
//! whichever of the two starts next, it has programs of its own, and they are whole.

use std::cell::RefCell;
use std::rc::Rc;

use duffos_fs::block::{BlockDevice, BlockError};
use duffos_fs::duff::{self, Duff};
use duffos_fs::fat32::{self, Fat32};
use duffos_fs::{FileSystem, FsError, Timestamp, VolumeKind, WriteMode};
use duffos_lang::{Plain, Said, Say};
use duffos_pack::install::{Entry, Failure, Room, System};
use duffos_pack::versions::{self, Change, FOLDERS, PROGRAMS, VERSION_FILE};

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
        let mut bytes = vec![0; 4096];
        let count = self.0.read_at(path, 0, &mut bytes).map_err(|error| failed(path, error))?;
        bytes.truncate(count);
        Ok(bytes)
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
        unreachable!()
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
}

/// Mounts a volume as a start does: what a cut has left is put in order first.
fn mount(kind: VolumeKind, disk: impl BlockDevice + 'static) -> Root {
    match kind {
        VolumeKind::Fat32 => {
            let mut volume = Fat32::mount(disk, clock).unwrap();
            if volume.was_dirty() {
                assert_eq!(volume.check().unwrap().damage, None);
            }
            Root(Box::new(volume))
        }
        VolumeKind::Duff => Root(Box::new(Duff::mount(disk, clock).unwrap())),
    }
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
    /// last flush. A FAT32 volume can come to harm from those that leave something out
    /// in the middle, whatever is changed on it, so it gets the others.
    const IN_ORDER: [Lost; 3] = [Lost::Nothing, Lost::Everything, Lost::Last];
    const ANY: [Lost; 6] =
        [Lost::Nothing, Lost::Everything, Lost::Last, Lost::One(0), Lost::Some(1), Lost::Some(2)];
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
            let ways: &[Lost] = if kind == VolumeKind::Duff { &ANY } else { &IN_ORDER };
            each_cut(&disk, &events, ways, |_, _, left| {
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
