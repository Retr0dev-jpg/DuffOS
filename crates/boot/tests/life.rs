//! The life of an installed system on a real EFI partition, with the power cut
//! at every moment of it.
//!
//! The story is taken once on a disk that writes down what it is told. Then the
//! power goes after each thing the disk was told, and what may be on the medium
//! at that moment is started: by the boot manager as it is in `duffos_boot::manager`,
//! and by kernels that work or do not. Wherever the cut was, a kernel that works
//! runs after two starts, without a question to anybody.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::fmt;
use std::rc::Rc;

use duffos_boot::entry::Variables;
use duffos_boot::manager::{Computer, End, Manager, Question, Refusal};
use duffos_boot::options::Options;
use duffos_boot::origin::HardDrive;
use duffos_boot::record::{RECORD_BYTES, Record, Start};
use duffos_boot::{update, volume};
use duffos_fs::block::{BlockDevice, BlockError, SECTOR_SIZE, check_range};
use duffos_fs::fat32::{Fat32, Format, format};
use duffos_fs::gpt::Guid;
use duffos_fs::{FileSystem, FsError, Timestamp};

type Sector = [u8; SECTOR_SIZE];

/// A disk that writes down what it is told. A clone is the same disk.
#[derive(Clone)]
struct Disk {
    empty: Rc<Vec<u8>>,
    changed: Rc<RefCell<HashMap<u64, Sector>>>,
    told: Rc<RefCell<Vec<Event>>>,
    /// The disk has brought its cache to the medium in any order, and the
    /// power went in the middle of that.
    in_any_order: bool,
}

#[derive(Clone)]
enum Event {
    Write(u64, Rc<[u8]>),
    Flush,
}

impl Disk {
    fn new(empty: &Rc<Vec<u8>>, changed: HashMap<u64, Sector>) -> Self {
        Self {
            empty: empty.clone(),
            changed: Rc::new(RefCell::new(changed)),
            told: Rc::default(),
            in_any_order: false,
        }
    }
}

fn put(changed: &mut HashMap<u64, Sector>, lba: u64, data: &[u8]) {
    for (index, sector) in data.as_chunks().0.iter().enumerate() {
        changed.insert(lba + index as u64, *sector);
    }
}

impl BlockDevice for Disk {
    fn sector_count(&self) -> u64 {
        (self.empty.len() / SECTOR_SIZE) as u64
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        check_range(self.sector_count(), lba, buffer.len())?;
        let changed = self.changed.borrow();
        for (index, sector) in buffer.as_chunks_mut::<SECTOR_SIZE>().0.iter_mut().enumerate() {
            let lba = lba + index as u64;
            match changed.get(&lba) {
                Some(changed) => *sector = *changed,
                None => sector.copy_from_slice(&self.empty[lba as usize * SECTOR_SIZE..][..SECTOR_SIZE]),
            }
        }
        Ok(())
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        check_range(self.sector_count(), lba, data.len())?;
        put(&mut self.changed.borrow_mut(), lba, data);
        self.told.borrow_mut().push(Event::Write(lba, data.into()));
        Ok(())
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.told.borrow_mut().push(Event::Flush);
        Ok(())
    }
}

fn clock() -> Timestamp {
    Timestamp { year: 2027, ..Timestamp::EPOCH }
}

/// An empty EFI partition, as small as FAT32 can be.
fn empty_partition() -> Rc<Vec<u8>> {
    let mut disk = duffos_fs::block::MemoryDisk::new(34 * 2048);
    let wanted = Format { label: "EFI", serial: 1, hidden_sectors: 2048, cluster_bytes: Some(512), made: clock() };
    format(&mut disk, &wanted, &mut |_, _| {}).unwrap();
    Rc::new(disk.into_vec())
}

const ROOT: Guid = Guid::DUFFOS_DATA;

/// The kernel of a version: some bytes nobody else has.
fn kernel_of(version: &str) -> Vec<u8> {
    let seed = version.bytes().fold(7u32, |sum, byte| sum.wrapping_mul(31).wrapping_add(byte.into()));
    (0..20_000u32).map(|at| (at.wrapping_mul(seed) >> 9) as u8).collect()
}

/// The boot manager of a version.
fn manager_of(version: &str) -> Vec<u8> {
    [kernel_of(version).as_slice(), format!("DuffOS boot manager {version}\n").as_bytes(), &[0; 700]].concat()
}

/// Versions with a zero at the end work; others do not get to the desktop.
fn works(version: &str) -> bool {
    version.ends_with('0')
}

/// The system mounts the partition and checks it if that is due. The check may
/// find a kernel that was being written and is not whole, which it does not put
/// right today; the record can be written nevertheless.
fn mount(disk: &Disk) -> Fat32<Disk> {
    let mut volume = Fat32::mount(disk.clone(), clock).unwrap();
    if volume.was_dirty() {
        let damage = volume.check().unwrap().damage;
        assert!(damage.is_none() || disk.in_any_order, "{damage:?}");
    }
    volume
}

/// The version of a boot manager that is there, and whole.
fn manager_on(volume: &mut Fat32<Disk>, path: &str) -> String {
    let size = volume.metadata(path).unwrap_or_else(|error| panic!("{path}: {error}")).size;
    let mut contents = vec![0; size as usize];
    assert_eq!(volume.read_at(path, 0, &mut contents).unwrap(), contents.len(), "{path}");
    let version = volume::manager_version(&contents).unwrap_or_else(|| panic!("{path} is none"));
    assert_eq!(contents, manager_of(version), "{path}");
    version.into()
}

/// What the record names is there: an update is entered only when its kernel is
/// on the medium, or the user would hear that it has failed.
fn names_what_is_there(disk: &Disk) -> bool {
    let mut volume = Fat32::mount(disk.clone(), clock).unwrap();
    let kernels = volume::kernels(&mut volume).unwrap_or_default();
    let Ok(record) = volume::read_record(&mut volume) else {
        return true;
    };
    [record.current(), record.trying()].iter().flatten().all(|version| kernels.iter().any(|kernel| kernel == version))
}

/// The computer as the boot manager sees it, with nobody in front of it.
struct Machine {
    volume: Fat32<Disk>,
    /// The version of the boot manager.
    manager: String,
    /// The list was shown.
    has_asked: bool,
}

/// Its firmware has nothing to say.
impl Variables for Machine {
    fn read(&mut self, _name: &str) -> Result<Option<Vec<u8>>, String> {
        Ok(None)
    }

    fn write(&mut self, _name: &str, _data: &[u8]) -> Result<(), String> {
        Err("UNSUPPORTED".into())
    }
}

impl Computer for Machine {
    type Kernel = Options;

    fn version(&self) -> &str {
        &self.manager
    }

    fn read_record(&mut self) -> Result<Option<Vec<u8>>, String> {
        match self.volume.metadata(volume::RECORD) {
            Err(FsError::NotFound) => Ok(None),
            Err(error) => Err(error.to_string()),
            Ok(file) => {
                let mut bytes = vec![0; file.size as usize];
                let read = self.volume.read_at(volume::RECORD, 0, &mut bytes).map_err(|error| error.to_string())?;
                bytes.truncate(read);
                Ok(Some(bytes))
            }
        }
    }

    fn write_record(&mut self, bytes: &[u8; RECORD_BYTES]) -> Result<(), String> {
        volume::write_record(&mut self.volume, &Record::parse(bytes).unwrap()).map_err(|error| error.to_string())
    }

    fn kernels(&mut self) -> Result<Vec<String>, String> {
        // A folder that was just being made may not be whole. Then there is nothing
        // in it either.
        volume::kernels(&mut self.volume).map_err(|error| error.to_string())
    }

    fn partition(&self) -> Option<HardDrive> {
        None
    }

    fn starts_us_without_entry(&mut self) -> bool {
        false
    }

    fn is_key_pressed(&mut self) -> bool {
        false
    }

    fn ask(&mut self, _question: &Question<'_>) -> Option<usize> {
        self.has_asked = true;
        None
    }

    fn load(&mut self, version: &str, options: &Options) -> Result<Options, Refusal> {
        // What has the name of a kernel is a whole one.
        let path = volume::kernel_path(version);
        let expected = kernel_of(version);
        let mut found = vec![0; expected.len() + 1];
        assert_eq!(self.volume.read_at(&path, 0, &mut found).unwrap(), expected.len(), "{path}");
        assert_eq!(found[..expected.len()], expected, "{path}");
        Ok(options.clone())
    }

    fn say(&mut self, _line: fmt::Arguments<'_>) {}
}

/// The boot manager: whether it asks, and what it starts. A question nobody
/// answers is an answer, too.
fn boot(disk: &Disk) -> (bool, Option<Start>) {
    let mut volume = Fat32::mount(disk.clone(), clock).unwrap();
    // Before the system is installed there may be none yet.
    let manager = match volume.metadata(volume::BOOT_MANAGER) {
        Ok(_) => manager_on(&mut volume, volume::BOOT_MANAGER),
        Err(_) => "0.6.0".into(),
    };
    let mut machine = Machine { volume, manager, has_asked: false };
    let mut manager = Manager::new(&mut machine);
    let start = match manager.run(&mut machine) {
        End::Start { version, kernel } => Some(Start { version, options: kernel }),
        _ => None,
    };
    (machine.has_asked, start)
}

/// The kernel that was started, if it gets that far: it has the start entered as a good
/// one, and puts in order what an update has left.
fn run(disk: &Disk, start: &Start) {
    let Start { version, options } = start;
    if !works(version) {
        return;
    }
    let mut volume = mount(disk);
    let mut record = volume::read_record(&mut volume).unwrap();
    if record.started_well(version, options.safe) {
        volume::write_record(&mut volume, &record).unwrap();
    }
    let start = update::Start { running: version, by: options.by.as_deref() };
    update::renew_manager(&mut volume, &start, || Some(manager_of(version))).unwrap();
    volume::remove_other_kernels(&mut volume, &record, version).unwrap();
    volume.unmount().unwrap();
}

/// Changes the record from the running system.
fn change(disk: &Disk, change: impl FnOnce(&mut Record, &[String]) -> bool) {
    let mut volume = mount(disk);
    let kernels = volume::kernels(&mut volume).unwrap();
    let mut record = volume::read_record(&mut volume).unwrap();
    if change(&mut record, &kernels) {
        volume::write_record(&mut volume, &record).unwrap();
    }
    volume.unmount().unwrap();
}

/// One start as it is, to the desktop or not that far.
fn start(disk: &Disk) {
    let (has_asked, start) = boot(disk);
    assert!(!has_asked);
    run(disk, &start.unwrap());
}

fn install(disk: &Disk) {
    let mut volume = mount(disk);
    volume::write_kernel(&mut volume, "0.6.0", &kernel_of("0.6.0")).unwrap();
    volume::write_record(&mut volume, &Record::new("0.6.0", ROOT).unwrap()).unwrap();
    volume::write_program(&mut volume, volume::BOOT_MANAGER, &manager_of("0.6.0")).unwrap();
    volume::write_program(&mut volume, volume::WITHOUT_ENTRY, &manager_of("0.6.0")).unwrap();
    volume.unmount().unwrap();
}

/// The update brings its kernel and enters it. The volume of the system has the rest
/// already.
fn update(disk: &Disk, version: &str) {
    let mut volume = mount(disk);
    let running = String::from(volume::read_record(&mut volume).unwrap().current().unwrap());
    assert_eq!(update::enter(&mut volume, &running, version, &kernel_of(version)), Ok(update::Plan::default()));
    volume.unmount().unwrap();
}

/// What a story leaves behind: the version that runs when all is over, and
/// how many starts it took. No version that does not work is started twice,
/// and none without a way back.
fn outcome(disk: &Disk, may_ask: bool) -> Option<(String, usize)> {
    let mut failed = BTreeSet::new();
    for starts in 1..=3 {
        let (has_asked, start) = boot(disk);
        assert!(!has_asked || may_ask, "it asks");
        let start = start?;
        run(disk, &start);
        if works(&start.version) {
            let mut volume = mount(disk);
            let record = volume::read_record(&mut volume).unwrap();
            assert_eq!(record.current(), Some(start.version.as_str()));
            // The user hears of the one that failed, and can look it up later.
            assert!(failed.is_empty() || start.options.refused.as_ref() == failed.first());
            assert!(failed.is_empty() || record.failed() == failed.first().map(String::as_str));
            return Some((start.version, starts));
        }
        assert!(start.options.trial.as_deref().is_some_and(works), "{start:?}");
        assert!(failed.insert(start.version), "started twice");
    }
    panic!("three starts, and nothing works");
}

type Act = (&'static str, fn(&Disk));

const STORY: [Act; 14] = [
    ("install", install),
    ("the first start", start),
    ("an update that does not work", |disk| update(disk, "0.7.1")),
    ("it is tried", start),
    ("the old one is back", start),
    ("an update that works", |disk| update(disk, "0.7.0")),
    ("it is tried, too", start),
    ("every day", start),
    // It is forgotten for the one that comes after it.
    ("an update nobody waits for", |disk| update(disk, "0.7.1")),
    ("another update", |disk| update(disk, "0.8.0")),
    ("it is tried as well", start),
    ("going back", |disk| change(disk, Record::go_back)),
    ("the version before", start),
    ("one more that does not work", |disk| update(disk, "0.9.1")),
];

#[test]
fn the_power_goes_at_any_moment() {
    let empty = empty_partition();
    let disk = Disk::new(&empty, HashMap::new());
    // Where each act ends, and what comes of the story if it ends there.
    let mut ends = vec![0];
    let mut outcomes = vec![None];
    for (_, act) in STORY {
        act(&disk);
        // What it has written does not wait in the cache of the disk. After the
        // boot manager comes a kernel that may stand still for ever, and then
        // somebody pulls the plug.
        assert!(matches!(disk.told.borrow().last(), Some(Event::Flush)));
        ends.push(disk.told.borrow().len());
        outcomes.push(outcome(&Disk::new(&empty, disk.changed.borrow().clone()), false));
    }
    let versions: Vec<_> = outcomes.iter().flatten().map(|(version, starts)| (version.as_str(), *starts)).collect();
    assert_eq!(
        versions,
        [
            ("0.6.0", 1), ("0.6.0", 1), ("0.6.0", 2), ("0.6.0", 1), ("0.6.0", 1), ("0.7.0", 1), ("0.7.0", 1), ("0.7.0", 1),
            ("0.7.0", 2), ("0.8.0", 1), ("0.8.0", 1), ("0.7.0", 1), ("0.7.0", 1), ("0.7.0", 2)
        ]
    );

    // The boot manager of the last version that has worked starts it, and the other one
    // has followed since that one was seen to work.
    let mut volume = mount(&Disk::new(&empty, disk.changed.borrow().clone()));
    assert_eq!(manager_on(&mut volume, volume::BOOT_MANAGER), "0.8.0");
    assert_eq!(manager_on(&mut volume, volume::WITHOUT_ENTRY), "0.7.0");

    let told = disk.told.borrow().clone();
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    let mut medium = HashMap::new();
    let mut pending: Vec<(u64, Rc<[u8]>)> = Vec::new();
    let mut cuts = 0;
    for count in 0..=told.len() {
        match count.checked_sub(1).map(|last| &told[last]) {
            None => {}
            Some(Event::Write(lba, data)) => pending.push((*lba, data.clone())),
            Some(Event::Flush) => pending.drain(..).for_each(|(lba, data)| put(&mut medium, lba, &data)),
        }
        let act = ends.iter().rposition(|end| *end <= count).unwrap();
        // The disk has done all it was told, nothing since the last flush, or
        // any part of that.
        for loss in 0..if pending.is_empty() { 1 } else { 34 } {
            let mut left = medium.clone();
            for (lba, data) in &pending {
                for (index, sector) in data.chunks(SECTOR_SIZE).enumerate() {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    if loss == 0 || loss > 1 && state >> 32 & 1 == 1 {
                        put(&mut left, lba + index as u64, sector);
                    }
                }
            }
            cuts += 1;
            let what = STORY.get(act).map_or("the end", |(what, _)| what);
            let left = Disk { in_any_order: loss > 1, ..Disk::new(&empty, left) };
            // Before the system is installed there may be nothing yet, or a
            // kernel and no record. A disk that brings its cache to the medium
            // in any order can leave a file that is not whole there; whatever
            // is started then, the installation is done again.
            if act == 0 && left.in_any_order {
                boot(&left);
                continue;
            }
            assert!(names_what_is_there(&left), "{what}, after {count} of {} (loss {loss})", told.len());
            // What the firmware starts is there, by either way, and whole.
            if act > 0 {
                let mut volume = Fat32::mount(left.clone(), clock).unwrap();
                manager_on(&mut volume, volume::BOOT_MANAGER);
                manager_on(&mut volume, volume::WITHOUT_ENTRY);
            }
            let found = outcome(&left, act == 0).map(|(version, _)| version);
            let version = |at: usize| outcomes.get(at).cloned().flatten().map(|(version, _)| version);
            // Who switches off in the middle of the first start of a new
            // version gets the old one: nobody can tell that from a failure.
            let is_expected = found == version(act)
                || found == version(act + 1)
                || what.starts_with("it is tried") && found == version(act - 1);
            assert!(is_expected, "{what}, after {count} of {} (loss {loss}): {found:?}", told.len());
        }
    }
    assert!(cuts > 2000, "{cuts}");
}
