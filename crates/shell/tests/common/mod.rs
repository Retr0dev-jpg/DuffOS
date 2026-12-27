//! The system the tests of the shell run on: a FAT32 volume in memory, and
//! programs that are made up.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::OnceLock;

use duffos_boot::next::NextStart;
use duffos_fs::block::{BlockError, MemoryDisk, SECTOR_SIZE};
use duffos_fs::fat32::Fat32;
use duffos_fs::{Access, FileSystem, FsError, Listing, Metadata, Timestamp, WriteMode};
use duffos_net::time::Date;
use duffos_pack::install::Installed;
use duffos_registry::{Registry, Value};
use duffos_shell::{Env, Outcome, ProgramEnd, ProgramRead, Shell};

/// Just large enough to count as FAT32 with 512-byte clusters.
const VOLUME_SECTORS: usize = 72 * 1024;

/// What the clock shows when a test begins.
const START: Timestamp = Timestamp {
    year: 2026,
    month: 3,
    day: 14,
    hour: 15,
    minute: 9,
    second: 26,
};

thread_local! {
    /// The time the volume writes down for what is changed on it: that of
    /// the clock when the last command changed something.
    static NOW: Cell<Timestamp> = const { Cell::new(START) };
}

/// An empty FAT32 volume. Formatting is done once and the result copied.
fn empty_volume() -> Fat32<MemoryDisk> {
    static IMAGE: OnceLock<Vec<u8>> = OnceLock::new();
    let image = IMAGE.get_or_init(|| {
        let mut image = vec![0u8; VOLUME_SECTORS * SECTOR_SIZE];
        let options = fatfs::FormatVolumeOptions::new()
            .fat_type(fatfs::FatType::Fat32)
            .bytes_per_cluster(512)
            .volume_label(*b"SHELLTEST  ");
        fatfs::format_volume(Cursor::new(&mut image[..]), options).unwrap();
        image
    });
    NOW.set(START);
    Fat32::mount(MemoryDisk::from_vec(image.clone()), || NOW.get()).unwrap()
}

/// The system the shell runs on in these tests.
pub struct TestEnv {
    pub volume: Fat32<MemoryDisk>,
    /// Everything shown in the terminal and not yet taken by [`TestEnv::run`].
    pub screen: String,
    pub clears: usize,
    /// How many more times `interrupted` answers "no" before it answers
    /// "yes" once. `None`: Ctrl+C is never pressed.
    pub interrupt_after: Option<usize>,
    /// How many more non-empty writes succeed. `None`: all of them.
    pub writes_left: Option<usize>,
    pub log: String,
    /// What Notepad was opened with, one entry per window.
    pub notepads: Vec<Option<String>>,
    /// Whether opening Notepad fails.
    pub notepad_refuses: bool,
    /// What the next program does once it is started, step by step.
    pub script: Vec<Step>,
    /// The program that runs: the steps it has left.
    pub running: Option<std::collections::VecDeque<Step>>,
    /// Every program that was started: its path and its arguments.
    pub started: Vec<(String, Vec<String>)>,
    /// The folder each of them was started in.
    pub started_in: Vec<String>,
    /// How often a program was asked to end.
    pub asked_to_end: usize,
    /// The registry of the system.
    pub registry: Registry,
    /// Whether what the registry is told stays off the disk.
    pub registry_unsaved: bool,
    /// The programs that were installed from packages.
    pub installed: Vec<Installed>,
    /// How often everything was to be on the disk for good.
    pub syncs: usize,
    /// How often an administrator was to be asked, and what comes back if he does not allow it.
    pub asked_for_an_administrator: usize,
    pub no_administrator: Option<&'static str>,
    /// The lines the user types when a command asks for one, the last one
    /// first.
    pub typed: Vec<String>,
    /// The most memory the program with the shell in it may have.
    pub memory: usize,
    /// What the clock of the computer shows at the beginning.
    pub clock: Option<Timestamp>,
    /// How many milliseconds commands have waited.
    pub waited: u64,
    /// What somebody else writes to a file while a command waits, one after
    /// the other, the last one first.
    pub later: Vec<(String, Vec<u8>, WriteMode)>,
    /// What the next start was asked for.
    pub next_starts: Vec<NextStart>,
    /// Why it cannot be asked for anything, if it cannot.
    pub no_next_start: Option<String>,
    /// Whose files are, for those that are not as every new one is. `None`: the volume
    /// does not keep it.
    pub rights: Option<BTreeMap<String, Access>>,
    pub users: Vec<(u32, String)>,
    /// Files and folders with a place in them that the disk cannot read. In a folder it is
    /// the last thing that is not seen.
    pub worn: Vec<&'static str>,
}

/// The seconds from 1970 to this time.
pub fn seconds(time: Timestamp) -> u64 {
    let date = Date {
        year: time.year,
        month: time.month,
        day: time.day,
        hour: time.hour,
        minute: time.minute,
        second: time.second,
    };
    date.to_seconds().unwrap() as u64
}

/// One answer of a program that the tests make up.
#[derive(Clone)]
pub enum Step {
    /// It writes these bytes.
    Write(Vec<u8>),
    /// It writes nothing for a moment.
    Quiet,
    /// It writes nothing until it is ended from outside.
    Hang,
    /// It is over.
    End(ProgramEnd),
}

/// The steps of a program that writes `text` and ends with `code`.
pub fn writes(text: &str, code: i32) -> Vec<Step> {
    vec![Step::Write(text.as_bytes().to_vec()), Step::End(ProgramEnd::Exited(code))]
}

impl TestEnv {
    pub fn new() -> Self {
        Self {
            volume: empty_volume(),
            screen: String::new(),
            clears: 0,
            interrupt_after: None,
            writes_left: None,
            log: String::new(),
            notepads: Vec::new(),
            notepad_refuses: false,
            script: Vec::new(),
            running: None,
            started: Vec::new(),
            started_in: Vec::new(),
            asked_to_end: 0,
            registry: Registry::new(),
            registry_unsaved: false,
            installed: Vec::new(),
            syncs: 0,
            asked_for_an_administrator: 0,
            no_administrator: None,
            typed: Vec::new(),
            memory: usize::MAX,
            clock: Some(START),
            waited: 0,
            later: Vec::new(),
            next_starts: Vec::new(),
            no_next_start: None,
            rights: None,
            users: Vec::new(),
            worn: Vec::new(),
        }
    }

    /// Runs a command line that is expected to end normally and returns what
    /// it showed in the terminal.
    pub fn run(&mut self, shell: &mut Shell, line: &str) -> String {
        assert_eq!(shell.execute(line, self), Outcome::Continue, "outcome of {line:?}");
        let shown = std::mem::take(&mut self.screen);
        assert!(shown.is_empty() || shown.ends_with('\n'), "{line:?} left the terminal in the middle of a line");
        shown
    }

    /// Runs a command line that must not show anything.
    pub fn quiet(&mut self, shell: &mut Shell, line: &str) {
        assert_eq!(self.run(shell, line), "", "output of {line:?}");
    }

    /// Lets the volume know what time it is.
    fn look_at_the_clock(&mut self) {
        if let Some(now) = self.clock() {
            NOW.set(now);
        }
    }

    pub fn put(&mut self, path: &str, data: &[u8]) {
        self.look_at_the_clock();
        self.volume.write(path, data, WriteMode::Replace).unwrap();
    }

    pub fn get(&mut self, path: &str) -> Vec<u8> {
        let size = self.volume.metadata(path).unwrap().size as usize;
        let mut data = vec![0u8; size];
        assert_eq!(self.volume.read_at(path, 0, &mut data).unwrap(), size);
        data
    }

    pub fn exists(&mut self, path: &str) -> bool {
        match self.volume.metadata(path) {
            Ok(_) => true,
            Err(FsError::NotFound) => false,
            Err(error) => panic!("{path}: {error}"),
        }
    }

    /// The volume must be sound after whatever the shell did to it.
    pub fn check(mut self) {
        let report = self.volume.check().unwrap();
        assert_eq!(report.damage, None);
        assert_eq!(report.reclaimed_clusters, 0);
        assert_eq!(report.orphaned_slots, 0);
    }
}

impl Env for TestEnv {
    fn print(&mut self, text: &str) {
        self.screen.push_str(text);
    }

    fn clear_screen(&mut self) {
        self.screen.clear();
        self.clears += 1;
    }

    fn interrupted(&mut self) -> bool {
        match self.interrupt_after {
            Some(0) => {
                self.interrupt_after = None;
                true
            }
            Some(left) => {
                self.interrupt_after = Some(left - 1);
                false
            }
            None => false,
        }
    }

    fn kernel_log(&mut self) -> String {
        self.log.clone()
    }

    fn as_administrator(&mut self) -> Result<(), String> {
        self.asked_for_an_administrator += 1;
        self.no_administrator.map_or(Ok(()), |why| Err(why.into()))
    }

    fn open_notepad(&mut self, path: Option<&str>) -> Result<(), String> {
        if self.notepad_refuses {
            return Err("there are too many windows".into());
        }
        self.notepads.push(path.map(String::from));
        Ok(())
    }

    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
        Env::list_readable(self, path)?.all()
    }

    fn list_readable(&mut self, path: &str) -> Result<Listing, FsError> {
        let mut listing = self.volume.list_readable(path)?;
        if self.worn.contains(&path) {
            listing.entries.pop();
            listing.missing = Some(FsError::Disk(BlockError::DeviceError));
        }
        Ok(listing)
    }

    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError> {
        self.volume.metadata(path)
    }

    fn read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
        if self.worn.contains(&path) {
            return Err(FsError::Disk(BlockError::DeviceError));
        }
        self.volume.read_at(path, offset, buffer)
    }

    fn write(&mut self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError> {
        if !data.is_empty() {
            match self.writes_left {
                Some(0) => return Err(FsError::NoSpace),
                Some(left) => self.writes_left = Some(left - 1),
                None => {}
            }
        }
        self.look_at_the_clock();
        self.volume.write(path, data, mode)
    }

    fn create_dir(&mut self, path: &str) -> Result<(), FsError> {
        self.look_at_the_clock();
        self.volume.create_dir(path)
    }

    fn remove(&mut self, path: &str) -> Result<(), FsError> {
        self.volume.remove(path)
    }

    fn replace(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        self.volume.replace(from, to)
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        self.volume.rename(from, to)
    }

    fn sync(&mut self, _path: &str) -> Result<(), FsError> {
        self.syncs += 1;
        match self.writes_left {
            Some(0) => Err(FsError::Disk(BlockError::DeviceError)),
            _ => self.volume.sync(),
        }
    }

    fn access(&mut self, path: &str) -> Result<Access, FsError> {
        self.volume.metadata(path)?;
        let rights = self.rights.as_ref().ok_or(FsError::Unsupported("FAT32 has no place for the rights of a file"))?;
        Ok(rights.get(path).copied().unwrap_or(Access { owner: 1, mode: 15 }))
    }

    fn set_access(&mut self, path: &str, owner: Option<u32>, mode: Option<u16>) -> Result<(), FsError> {
        let before = self.access(path)?;
        if before.owner == 0 {
            return Err(FsError::NotAllowed("only an administrator may do this"));
        }
        let after = Access { owner: owner.unwrap_or(before.owner), mode: mode.unwrap_or(before.mode) };
        self.rights.as_mut().unwrap().insert(path.into(), after);
        Ok(())
    }

    fn users(&mut self) -> Vec<(u32, String)> {
        self.users.clone()
    }

    fn start_program(&mut self, path: &str, arguments: &[String], folder: &str) -> Result<(), String> {
        assert!(self.running.is_none(), "a program was started while another one ran");
        // Like the system, the tests take a file for a program only if it
        // begins the way an executable does.
        let mut start = [0u8; 4];
        let read = self.volume.read_at(path, 0, &mut start).map_err(|error| error.to_string())?;
        if &start[..read] != b"\x7fELF" {
            return Err("it is not a DuffOS program: the file does not begin like an executable".into());
        }
        self.started.push((path.to_string(), arguments.to_vec()));
        self.started_in.push(folder.to_string());
        self.running = Some(std::mem::take(&mut self.script).into());
        Ok(())
    }

    fn read_program(&mut self, buffer: &mut [u8]) -> ProgramRead {
        let steps = self.running.as_mut().expect("nothing runs that could be read from");
        match steps.pop_front() {
            Some(Step::Write(bytes)) => {
                let count = bytes.len().min(buffer.len());
                buffer[..count].copy_from_slice(&bytes[..count]);
                if count < bytes.len() {
                    steps.push_front(Step::Write(bytes[count..].to_vec()));
                }
                ProgramRead::Bytes(count)
            }
            Some(Step::Quiet) => ProgramRead::Nothing,
            Some(Step::Hang) => {
                steps.push_front(Step::Hang);
                ProgramRead::Nothing
            }
            Some(Step::End(end)) => {
                self.running = None;
                ProgramRead::Ended(end)
            }
            None => {
                self.running = None;
                ProgramRead::Ended(ProgramEnd::Exited(0))
            }
        }
    }

    fn end_program(&mut self) {
        self.asked_to_end += 1;
        if let Some(steps) = &mut self.running {
            *steps = [Step::End(ProgramEnd::Killed)].into();
        }
    }

    fn memory_limit(&mut self) -> usize {
        self.memory
    }

    fn program_number(&mut self) -> u32 {
        42
    }

    fn installed(&mut self) -> Vec<Installed> {
        self.installed.clone()
    }

    fn uninstall(&mut self, program: &Installed) -> Result<(), String> {
        if program.folder.is_empty() {
            return Err("its folder is not known".into());
        }
        self.installed.retain(|other| other != program);
        Ok(())
    }

    fn read_line(&mut self) -> Option<String> {
        self.typed.pop()
    }

    fn clock(&mut self) -> Option<Timestamp> {
        // Time only goes by for a command that waits.
        let date = Date::from_seconds((seconds(self.clock?) + self.waited / 1000) as i64)?;
        Some(Timestamp {
            year: date.year,
            month: date.month,
            day: date.day,
            hour: date.hour,
            minute: date.minute,
            second: date.second,
        })
    }

    fn utc(&mut self) -> Option<u64> {
        // The clock is that of a place an hour ahead.
        self.clock().map(|time| seconds(time) - 60 * 60)
    }

    fn ask_next_start(&mut self, next: NextStart) -> Result<(), String> {
        match &self.no_next_start {
            Some(why) => Err(why.clone()),
            None => {
                self.next_starts.push(next);
                Ok(())
            }
        }
    }

    fn wait_ms(&mut self, milliseconds: u64) {
        self.waited += milliseconds;
        if let Some((path, text, mode)) = self.later.pop() {
            self.volume.write(&path, &text, mode).unwrap();
        }
    }

    fn registry_list(&mut self, key: &str) -> Result<Vec<(String, String)>, String> {
        self.registry
            .list(key)
            .map(|entries| entries.into_iter().map(|entry| (entry.key.clone(), entry.value.to_string())).collect())
            .map_err(|error| error.to_string())
    }

    fn registry_set(&mut self, key: &str, value: &str) -> Result<(), String> {
        let value = Value::parse(value).map_err(|error| error.to_string())?;
        self.registry.set(key, value).map_err(|error| error.to_string())?;
        if self.registry_unsaved {
            return Err("it is in use, but could not be written to the disk (no space left)".into());
        }
        Ok(())
    }

    fn registry_remove(&mut self, key: &str) -> Result<bool, String> {
        self.registry
            .remove(key)
            .map(|branch| branch.is_some())
            .map_err(|error| error.to_string())
    }
}

