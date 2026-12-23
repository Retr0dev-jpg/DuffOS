//! The built-in commands, run against a FAT32 volume in memory.

use std::io::Cursor;
use std::sync::OnceLock;

use duffos_fs::block::{BlockError, MemoryDisk, SECTOR_SIZE};
use duffos_fs::fat32::Fat32;
use duffos_fs::{FileSystem, FsError, Metadata, Timestamp, WriteMode};
use duffos_registry::{Registry, Value};
use duffos_shell::{Env, Outcome, ProgramEnd, ProgramRead, Shell};

/// Just large enough to count as FAT32 with 512-byte clusters.
const VOLUME_SECTORS: usize = 72 * 1024;

fn clock() -> Timestamp {
    Timestamp {
        year: 2026,
        month: 3,
        day: 14,
        hour: 15,
        minute: 9,
        second: 26,
    }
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
    Fat32::mount(MemoryDisk::from_vec(image.clone()), clock).unwrap()
}

/// The system the shell runs on in these tests.
struct TestEnv {
    volume: Fat32<MemoryDisk>,
    /// Everything shown in the terminal and not yet taken by [`TestEnv::run`].
    screen: String,
    clears: usize,
    /// How many more times `interrupted` answers "no" before it answers
    /// "yes" once. `None`: Ctrl+C is never pressed.
    interrupt_after: Option<usize>,
    /// How many more non-empty writes succeed. `None`: all of them.
    writes_left: Option<usize>,
    log: String,
    /// What Notepad was opened with, one entry per window.
    notepads: Vec<Option<String>>,
    /// Whether opening Notepad fails.
    notepad_refuses: bool,
    /// What the next program does once it is started, step by step.
    script: Vec<Step>,
    /// The program that runs: the steps it has left.
    running: Option<std::collections::VecDeque<Step>>,
    /// Every program that was started: its path and its arguments.
    started: Vec<(String, Vec<String>)>,
    /// The folder each of them was started in.
    started_in: Vec<String>,
    /// How often a program was asked to end.
    asked_to_end: usize,
    /// The registry of the system.
    registry: Registry,
    /// Whether what the registry is told stays off the disk.
    registry_unsaved: bool,
    /// How often everything was to be on the disk for good.
    syncs: usize,
}

/// One answer of a program that the tests make up.
#[derive(Clone)]
enum Step {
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
fn writes(text: &str, code: i32) -> Vec<Step> {
    vec![Step::Write(text.as_bytes().to_vec()), Step::End(ProgramEnd::Exited(code))]
}

impl TestEnv {
    fn new() -> Self {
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
            syncs: 0,
        }
    }

    /// Runs a command line that is expected to end normally and returns what
    /// it showed in the terminal.
    fn run(&mut self, shell: &mut Shell, line: &str) -> String {
        assert_eq!(shell.execute(line, self), Outcome::Continue, "outcome of {line:?}");
        let shown = std::mem::take(&mut self.screen);
        assert!(shown.is_empty() || shown.ends_with('\n'), "{line:?} left the terminal in the middle of a line");
        shown
    }

    /// Runs a command line that must not show anything.
    fn quiet(&mut self, shell: &mut Shell, line: &str) {
        assert_eq!(self.run(shell, line), "", "output of {line:?}");
    }

    fn put(&mut self, path: &str, data: &[u8]) {
        self.volume.write(path, data, WriteMode::Replace).unwrap();
    }

    fn get(&mut self, path: &str) -> Vec<u8> {
        let size = self.volume.metadata(path).unwrap().size as usize;
        let mut data = vec![0u8; size];
        assert_eq!(self.volume.read_at(path, 0, &mut data).unwrap(), size);
        data
    }

    fn exists(&mut self, path: &str) -> bool {
        match self.volume.metadata(path) {
            Ok(_) => true,
            Err(FsError::NotFound) => false,
            Err(error) => panic!("{path}: {error}"),
        }
    }

    /// The volume must be sound after whatever the shell did to it.
    fn check(mut self) {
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

    fn open_notepad(&mut self, path: Option<&str>) -> Result<(), String> {
        if self.notepad_refuses {
            return Err("there are too many windows".into());
        }
        self.notepads.push(path.map(String::from));
        Ok(())
    }

    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
        self.volume.list(path)
    }

    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError> {
        self.volume.metadata(path)
    }

    fn read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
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
        self.volume.write(path, data, mode)
    }

    fn create_dir(&mut self, path: &str) -> Result<(), FsError> {
        self.volume.create_dir(path)
    }

    fn remove(&mut self, path: &str) -> Result<(), FsError> {
        self.volume.remove(path)
    }

    fn replace(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        self.volume.replace(from, to)
    }

    fn sync(&mut self) -> Result<(), FsError> {
        self.syncs += 1;
        match self.writes_left {
            Some(0) => Err(FsError::Disk(BlockError::DeviceError)),
            _ => self.volume.sync(),
        }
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

/// Text of a given length whose every part is recognizable.
fn numbered_lines(bytes: usize) -> Vec<u8> {
    let mut text = Vec::new();
    let mut number = 0;
    while text.len() < bytes {
        text.extend_from_slice(format!("line {number:06}\n").as_bytes());
        number += 1;
    }
    text.truncate(bytes);
    text
}

#[test]
fn help_lists_every_command() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    let help = env.run(&mut shell, "help");
    for name in [
        "help", "ls", "cd", "pwd", "cat", "mkdir", "rm", "sync", "echo", "notepad", "clear", "dmesg", "reg", "ipconfig",
        "ping", "nslookup", "arp", "netstat", "curl", "reboot", "shutdown",
    ] {
        assert!(
            help.lines().any(|line| line.starts_with(&format!("  {name} "))),
            "{name} is missing in:\n{help}"
        );
    }
    assert!(help.contains("  rm [-r] <path>...    remove files"));
    assert!(help.contains("  help                 list the commands\n"));
    // A call that is too long for its column stands on a line of its own.
    assert!(help.contains(
        "  curl [-I] [-C] [-o <file>] <address>\n                       fetch what an address on the web names (-o: into a file)\n"
    ));
    assert!(help.contains("  nslookup <name>      ask the name servers for the addresses of a name\n"));
    assert!(help.lines().all(|line| line.len() < 80), "a line is too long for the window:\n{help}");
    assert_eq!(env.run(&mut shell, "help me"), "help: unexpected argument \"me\" (usage: help)\n");
}

#[test]
fn notepad_opens_with_or_without_a_file() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.quiet(&mut shell, "mkdir Docs");
    env.put("/Docs/Note.txt", b"hello");
    env.quiet(&mut shell, "notepad");
    // The name is spelled the way it is stored.
    env.quiet(&mut shell, "notepad docs/NOTE.TXT");
    env.quiet(&mut shell, "cd Docs");
    env.quiet(&mut shell, "notepad note.txt");
    // A file that is not there yet is started, in a folder that is.
    env.quiet(&mut shell, "notepad new.txt");
    assert_eq!(
        env.notepads,
        [
            None,
            Some("/Docs/Note.txt".to_string()),
            Some("/Docs/Note.txt".to_string()),
            Some("/Docs/new.txt".to_string()),
        ]
    );
    assert_eq!(env.run(&mut shell, "notepad /Docs"), "notepad: /Docs: is a folder\n");
    assert_eq!(
        env.run(&mut shell, "notepad /nowhere/a.txt"),
        "notepad: /nowhere/a.txt: no such file or folder\n"
    );
    assert_eq!(env.run(&mut shell, "notepad note.txt/x"), "notepad: note.txt/x: not a folder\n");
    assert_eq!(
        env.run(&mut shell, "notepad a b"),
        "notepad: unexpected argument \"b\" (usage: notepad [file])\n"
    );
    assert_eq!(env.notepads.len(), 4);
    env.notepad_refuses = true;
    assert_eq!(
        env.run(&mut shell, "notepad note.txt"),
        "notepad: Notepad: there are too many windows\n"
    );
    assert!(!env.exists("/Docs/new.txt"));
    env.check();
}

#[test]
fn blank_lines_do_nothing() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.quiet(&mut shell, "");
    env.quiet(&mut shell, "   \t ");
    assert!(env.volume.list("/").unwrap().is_empty());
}

#[test]
fn unknown_commands_and_syntax_errors() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    assert_eq!(env.run(&mut shell, "dir"), "dir: unknown command (type \"help\" for the list)\n");
    // A misspelled command must not touch the file its output would go to.
    env.put("/keep.txt", b"important");
    assert_eq!(env.run(&mut shell, "ehco x > keep.txt"), "ehco: unknown command (type \"help\" for the list)\n");
    assert_eq!(env.get("/keep.txt"), b"important");
    assert_eq!(env.run(&mut shell, "echo 'abc"), "syntax error: missing closing '\n");
    assert_eq!(env.run(&mut shell, "echo abc >"), "syntax error: missing file name after >\n");
    assert_eq!(env.run(&mut shell, "echo > a > b"), "syntax error: the output can only be redirected once\n");
    assert!(!env.exists("/a"));
    // Command names are matched without regard to case.
    assert_eq!(env.run(&mut shell, "ECHO Hi"), "Hi\n");
    assert_eq!(env.run(&mut shell, "Pwd"), "/\n");
}

#[test]
fn echo_prints_its_arguments() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    assert_eq!(env.run(&mut shell, "echo hello   world"), "hello world\n");
    assert_eq!(env.run(&mut shell, "echo \"a  b\" 'c' d\\ e"), "a  b c d e\n");
    assert_eq!(env.run(&mut shell, "echo"), "\n");
    assert_eq!(env.run(&mut shell, "echo -r $HOME *"), "-r $HOME *\n");
}

#[test]
fn redirection_creates_replaces_and_appends() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.quiet(&mut shell, "echo hello > note.txt");
    assert_eq!(env.get("/note.txt"), b"hello\n");
    env.quiet(&mut shell, "echo again >> note.txt");
    assert_eq!(env.get("/note.txt"), b"hello\nagain\n");
    env.quiet(&mut shell, "echo new > note.txt");
    assert_eq!(env.get("/note.txt"), b"new\n");
    // Appending to a file that does not exist creates it.
    env.quiet(&mut shell, "echo first >> other.txt");
    assert_eq!(env.get("/other.txt"), b"first\n");
    // A redirection without a command creates or empties the file.
    env.quiet(&mut shell, "> note.txt");
    assert_eq!(env.get("/note.txt"), b"");
    env.quiet(&mut shell, ">> other.txt");
    assert_eq!(env.get("/other.txt"), b"first\n");
    // Commands without output leave an empty file.
    env.quiet(&mut shell, "pwd > where.txt");
    assert_eq!(env.get("/where.txt"), b"/\n");
    env.quiet(&mut shell, "mkdir sub > made.txt");
    assert_eq!(env.get("/made.txt"), b"");
    // The file name is relative to the current folder, and may be quoted.
    env.quiet(&mut shell, "cd sub");
    env.quiet(&mut shell, "echo inside > 'my note.txt'");
    assert_eq!(env.get("/sub/my note.txt"), b"inside\n");
    env.quiet(&mut shell, "echo up > ../up.txt");
    assert_eq!(env.get("/up.txt"), b"up\n");
    env.check();
}

#[test]
fn redirection_errors() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.quiet(&mut shell, "mkdir folder");
    assert_eq!(env.run(&mut shell, "echo x > folder"), "echo: folder: is a folder\n");
    assert_eq!(env.run(&mut shell, "echo x > missing/file.txt"), "echo: missing/file.txt: no such file or folder\n");
    assert_eq!(env.run(&mut shell, "echo x > 'a*b'"), "echo: a*b: invalid name\n");
    assert_eq!(env.run(&mut shell, "> folder"), "folder: is a folder\n");
    assert_eq!(env.run(&mut shell, "echo x > /"), "echo: /: is a folder\n");
    // Error messages go to the terminal, not into the file.
    assert_eq!(env.run(&mut shell, "cat nothing > out.txt"), "cat: nothing: no such file or folder\n");
    assert_eq!(env.get("/out.txt"), b"");
    env.check();
}

#[test]
fn an_empty_name_is_not_the_current_folder() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.quiet(&mut shell, "mkdir folder");
    env.quiet(&mut shell, "cd folder");
    env.put("/folder/file.txt", b"text\n");
    assert_eq!(env.run(&mut shell, "mkdir ''"), "mkdir: \"\": invalid name\n");
    assert_eq!(env.run(&mut shell, "ls ''"), "ls: \"\": invalid name\n");
    assert_eq!(env.run(&mut shell, "cd \"\""), "cd: \"\": invalid name\n");
    assert_eq!(env.run(&mut shell, "cat '' file.txt"), "cat: \"\": invalid name\ntext\n");
    assert_eq!(env.run(&mut shell, "rm ''"), "rm: \"\": invalid name\n");
    assert_eq!(env.run(&mut shell, "rm -r ''"), "rm: \"\": invalid name\n");
    assert_eq!(env.run(&mut shell, "echo x > ''"), "echo: \"\": invalid name\n");
    assert_eq!(env.run(&mut shell, "> ''"), "\"\": invalid name\n");
    // Nothing was touched, and the shell is where it was.
    assert_eq!(env.run(&mut shell, "pwd"), "/folder\n");
    assert_eq!(env.run(&mut shell, "ls"), "         5  file.txt\n");
    env.check();
}

#[test]
fn a_failing_output_file_is_reported_once() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    let text = numbered_lines(200_000);
    env.put("/big.txt", &text);
    env.writes_left = Some(2);
    assert_eq!(env.run(&mut shell, "cat big.txt big.txt > copy.txt"), "cat: copy.txt: no space left\n");
    env.writes_left = None;
    // What was written before the failure is there, and it is a prefix.
    let copy = env.get("/copy.txt");
    assert_eq!(copy.len(), 2 * 16 * 1024);
    assert_eq!(copy, &text[..copy.len()]);
    env.check();
}

#[test]
fn ls_lists_folders_first() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.quiet(&mut shell, "ls");
    env.quiet(&mut shell, "mkdir zoo Docs \"my folder\"");
    env.put("/readme.txt", &[b'x'; 532]);
    env.put("/Alpha.bin", &[0; 70_000]);
    env.put("/empty", b"");
    let expected = "     <DIR>  Docs\n     <DIR>  my folder\n     <DIR>  zoo\n     70000  Alpha.bin\n         0  empty\n       532  readme.txt\n";
    assert_eq!(env.run(&mut shell, "ls"), expected);
    assert_eq!(env.run(&mut shell, "ls /"), expected);
    assert_eq!(env.run(&mut shell, "ls ."), expected);
    assert_eq!(env.run(&mut shell, "ls zoo/.."), expected);
    env.quiet(&mut shell, "ls zoo");
    env.put("/zoo/cat.txt", b"meow");
    assert_eq!(env.run(&mut shell, "ls ZOO"), "         4  cat.txt\n");
    env.quiet(&mut shell, "cd zoo");
    assert_eq!(env.run(&mut shell, "ls"), "         4  cat.txt\n");
    assert_eq!(env.run(&mut shell, "ls .."), expected);
    // A file is listed by itself.
    assert_eq!(env.run(&mut shell, "ls /readme.txt"), "       532  readme.txt\n");
    assert_eq!(env.run(&mut shell, "ls nothing"), "ls: nothing: no such file or folder\n");
    assert_eq!(env.run(&mut shell, "ls cat.txt/x"), "ls: cat.txt/x: not a folder\n");
    assert_eq!(env.run(&mut shell, "ls a b"), "ls: too many arguments (usage: ls [path])\n");
    // The output file exists by the time the folder is listed.
    env.quiet(&mut shell, "ls / > /listing.txt");
    let with_listing = expected.replace("       532  readme", "         0  listing.txt\n       532  readme");
    assert_eq!(String::from_utf8(env.get("/listing.txt")).unwrap(), with_listing);
    env.check();
}

#[test]
fn cd_and_pwd() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    assert_eq!(shell.cwd(), "/");
    assert_eq!(shell.prompt(), "/> ");
    env.quiet(&mut shell, "mkdir Docs");
    env.quiet(&mut shell, "mkdir Docs/Deep");
    env.put("/Docs/file.txt", b"text");

    env.quiet(&mut shell, "cd Docs");
    assert_eq!(env.run(&mut shell, "pwd"), "/Docs\n");
    assert_eq!(shell.prompt(), "/Docs> ");
    env.quiet(&mut shell, "cd Deep");
    assert_eq!(shell.cwd(), "/Docs/Deep");
    env.quiet(&mut shell, "cd ..");
    assert_eq!(shell.cwd(), "/Docs");
    env.quiet(&mut shell, "cd ./Deep/../Deep/.");
    assert_eq!(shell.cwd(), "/Docs/Deep");
    env.quiet(&mut shell, "cd");
    assert_eq!(shell.cwd(), "/");
    env.quiet(&mut shell, "cd ../..");
    assert_eq!(shell.cwd(), "/");
    // The current folder is spelled the way the names are stored.
    env.quiet(&mut shell, "cd /DOCS/deep");
    assert_eq!(shell.cwd(), "/Docs/Deep");
    env.quiet(&mut shell, "cd /");

    assert_eq!(env.run(&mut shell, "cd nowhere"), "cd: nowhere: no such file or folder\n");
    assert_eq!(env.run(&mut shell, "cd Docs/file.txt"), "cd: Docs/file.txt: not a folder\n");
    assert_eq!(env.run(&mut shell, "cd Docs/file.txt/deeper"), "cd: Docs/file.txt/deeper: not a folder\n");
    assert_eq!(env.run(&mut shell, "cd a b"), "cd: too many arguments (usage: cd [path])\n");
    assert_eq!(shell.cwd(), "/", "a failed cd changes nothing");
    assert_eq!(env.run(&mut shell, "pwd now"), "pwd: unexpected argument \"now\" (usage: pwd)\n");
    env.check();
}

#[test]
fn cat_prints_files() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.put("/a.txt", b"first\nsecond\n");
    env.put("/b.txt", b"no newline at the end");
    env.put("/empty.txt", b"");
    assert_eq!(env.run(&mut shell, "cat a.txt"), "first\nsecond\n");
    // The terminal ends up at the start of a line in any case.
    assert_eq!(env.run(&mut shell, "cat b.txt"), "no newline at the end\n");
    assert_eq!(env.run(&mut shell, "cat b.txt a.txt"), "no newline at the endfirst\nsecond\n");
    env.quiet(&mut shell, "cat empty.txt");
    assert_eq!(
        env.run(&mut shell, "cat b.txt nothing a.txt"),
        "no newline at the end\ncat: nothing: no such file or folder\nfirst\nsecond\n"
    );
    env.quiet(&mut shell, "mkdir folder");
    assert_eq!(env.run(&mut shell, "cat folder"), "cat: folder: is a folder\n");
    assert_eq!(env.run(&mut shell, "cat /"), "cat: /: is a folder\n");
    assert_eq!(env.run(&mut shell, "cat"), "cat: missing file name (usage: cat <file>...)\n");

    // A file much larger than one read, and not a multiple of its size.
    let text = String::from_utf8(numbered_lines(55_008)).unwrap();
    env.put("/numbers.txt", text.as_bytes());
    assert_eq!(env.run(&mut shell, "cat numbers.txt"), text);
    env.check();
}

#[test]
fn cat_shows_bytes_as_text() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    // Characters of several bytes that straddle the 4096-byte reads.
    let mut text = String::new();
    while text.len() < 10_000 {
        text.push_str("x\u{e9}\u{2014}\u{1f600}");
    }
    env.put("/utf8.txt", text.as_bytes());
    assert_eq!(env.run(&mut shell, "cat utf8.txt"), format!("{text}\n"));
    // Bytes that are not text are replaced, never passed on or dropped.
    env.put("/binary", b"ok\xff\xfe\x00end\xe2\x82");
    assert_eq!(env.run(&mut shell, "cat binary"), "ok\u{fffd}\u{fffd}\0end\u{fffd}\n");
    // The broken end of one file does not swallow the start of the next.
    env.put("/next", b"\xacnext\n");
    assert_eq!(env.run(&mut shell, "cat binary next"), "ok\u{fffd}\u{fffd}\0end\u{fffd}\u{fffd}next\n");
}

#[test]
fn cat_into_a_file_copies_bytes_exactly() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    let binary: Vec<u8> = (0..100_000u32).map(|index| (index * 7 + index / 256) as u8).collect();
    env.put("/binary", &binary);
    env.put("/tail.txt", b"tail");
    env.quiet(&mut shell, "cat binary tail.txt > copy");
    assert_eq!(env.get("/copy"), [&binary[..], b"tail"].concat());
    env.quiet(&mut shell, "cat tail.txt >> copy");
    assert_eq!(env.get("/copy").len(), binary.len() + 8);

    // A file as its own output: only what it held at the start is read.
    env.put("/self.txt", &numbered_lines(40_000));
    env.quiet(&mut shell, "cat self.txt >> self.txt");
    assert_eq!(env.get("/self.txt"), [numbered_lines(40_000), numbered_lines(40_000)].concat());
    env.quiet(&mut shell, "cat self.txt > self.txt");
    assert_eq!(env.get("/self.txt"), b"");
    env.check();
}

#[test]
fn mkdir_creates_folders() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.quiet(&mut shell, "mkdir one two \"with space\"");
    env.quiet(&mut shell, "mkdir one/inner");
    env.quiet(&mut shell, "cd one");
    env.quiet(&mut shell, "mkdir sibling ../three");
    for folder in ["/one", "/two", "/with space", "/one/inner", "/one/sibling", "/three"] {
        assert!(env.volume.metadata(folder).unwrap().is_dir, "{folder}");
    }
    assert_eq!(env.run(&mut shell, "mkdir inner"), "mkdir: inner: already exists\n");
    assert_eq!(env.run(&mut shell, "mkdir INNER"), "mkdir: INNER: already exists\n");
    assert_eq!(env.run(&mut shell, "mkdir a/b"), "mkdir: a/b: no such file or folder\n");
    assert_eq!(env.run(&mut shell, "mkdir 'a?b' ok"), "mkdir: a?b: invalid name\n");
    assert!(env.exists("/one/ok"), "the arguments after a failing one are still handled");
    assert_eq!(env.run(&mut shell, "mkdir /"), "mkdir: /: already exists\n");
    assert_eq!(env.run(&mut shell, "mkdir"), "mkdir: missing folder name (usage: mkdir <folder>...)\n");
    let long = "n".repeat(300);
    assert_eq!(env.run(&mut shell, &format!("mkdir {long}")), format!("mkdir: {long}: name is too long\n"));
    env.check();
}

#[test]
fn rm_removes_files_and_empty_folders() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.put("/a.txt", b"a");
    env.put("/b.txt", b"b");
    env.put("/c.txt", b"c");
    env.quiet(&mut shell, "mkdir empty full");
    env.put("/full/file.txt", b"content");

    env.quiet(&mut shell, "rm a.txt");
    assert!(!env.exists("/a.txt"));
    assert_eq!(env.run(&mut shell, "rm a.txt"), "rm: a.txt: no such file or folder\n");
    assert_eq!(env.run(&mut shell, "rm nothing b.txt"), "rm: nothing: no such file or folder\n");
    assert!(!env.exists("/b.txt"), "the arguments after a failing one are still handled");
    env.quiet(&mut shell, "rm empty");
    assert!(!env.exists("/empty"));
    assert_eq!(env.run(&mut shell, "rm full"), "rm: full: folder is not empty\n");
    assert!(env.exists("/full/file.txt"));
    // Names are matched without regard to case.
    env.quiet(&mut shell, "rm C.TXT");
    assert!(!env.exists("/c.txt"));

    assert_eq!(env.run(&mut shell, "rm"), "rm: missing path (usage: rm [-r] <path>...)\n");
    assert_eq!(env.run(&mut shell, "rm -r"), "rm: missing path (usage: rm [-r] <path>...)\n");
    assert_eq!(env.run(&mut shell, "rm -f full"), "rm: unknown option -f (usage: rm [-r] <path>...)\n");
    assert!(env.exists("/full"));
    assert_eq!(env.run(&mut shell, "rm /"), "rm: /: not possible for the root folder\n");
    assert_eq!(env.run(&mut shell, "rm -r /"), "rm: /: not possible for the root folder\n");
    assert_eq!(env.run(&mut shell, "rm -r full/.."), "rm: full/..: not possible for the root folder\n");
    assert_eq!(env.run(&mut shell, "rm full/file.txt/x"), "rm: full/file.txt/x: not a folder\n");
    // A name that starts with "-" can be removed through a path.
    env.put("/-r", b"odd name");
    env.quiet(&mut shell, "rm ./-r");
    assert!(!env.exists("/-r"));
    assert!(env.exists("/full/file.txt"));
    env.check();
}

#[test]
fn rm_r_removes_whole_trees() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.quiet(&mut shell, "mkdir tree tree/a tree/a/b tree/a/b/c tree/d tree/e other");
    for index in 0..150 {
        env.put(&format!("/tree/file number {index}.txt"), b"x");
        env.put(&format!("/tree/a/b/deep{index}.dat"), &[index as u8; 700]);
    }
    env.put("/tree/d/last.txt", b"last");
    env.put("/other/keep.txt", b"keep");
    env.put("/treehouse.txt", b"keep");
    let free_before = {
        let mut empty = TestEnv::new();
        empty.volume.info().unwrap().free_bytes
    };

    env.quiet(&mut shell, "rm -r tree");
    assert!(!env.exists("/tree"));
    assert_eq!(env.run(&mut shell, "ls"), "     <DIR>  other\n         4  treehouse.txt\n");
    // The option may come after the path; a file can be removed with it too.
    env.quiet(&mut shell, "rm treehouse.txt -r");
    env.quiet(&mut shell, "rm -r other");
    assert!(env.volume.list("/").unwrap().is_empty());
    assert_eq!(env.volume.info().unwrap().free_bytes, free_before, "all space is free again");
    env.check();
}

#[test]
fn rm_keeps_the_current_folder() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.quiet(&mut shell, "mkdir Top Top/Middle Top/Middle/Here Top/Middle/Here/below Topping");
    env.quiet(&mut shell, "cd Top/Middle/Here");
    assert_eq!(env.run(&mut shell, "rm ."), "rm: .: is the current folder\n");
    assert_eq!(env.run(&mut shell, "rm -r ."), "rm: .: is the current folder\n");
    assert_eq!(env.run(&mut shell, "rm -r /top/middle/here"), "rm: /top/middle/here: is the current folder\n");
    assert_eq!(env.run(&mut shell, "rm -r .."), "rm: ..: contains the current folder\n");
    assert_eq!(env.run(&mut shell, "rm -r /TOP"), "rm: /TOP: contains the current folder\n");
    assert_eq!(env.run(&mut shell, "rm /Top"), "rm: /Top: contains the current folder\n");
    assert!(env.exists("/Top/Middle/Here/below"));
    // A folder whose name merely starts like an outer folder is not affected.
    env.quiet(&mut shell, "rm -r /Topping");
    assert!(!env.exists("/Topping"));
    // What is inside the current folder can go.
    env.quiet(&mut shell, "rm -r below");
    assert!(!env.exists("/Top/Middle/Here/below"));
    env.quiet(&mut shell, "cd /");
    env.quiet(&mut shell, "rm -r Top");
    assert!(env.volume.list("/").unwrap().is_empty());
    env.check();
}

#[test]
fn rm_r_gives_up_on_bottomless_trees() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    let mut path = String::new();
    for _ in 0..70 {
        path.push_str("/d");
        env.volume.create_dir(&path).unwrap();
    }
    let shown = env.run(&mut shell, "rm -r d");
    assert!(shown.starts_with("rm: /d/d/"), "{shown}");
    assert!(shown.ends_with("/d: folders are nested too deeply\n"), "{shown}");
    assert!(env.exists(&path), "nothing was removed");
    env.check();
}

#[test]
fn ctrl_c_stops_long_commands() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    let text = numbered_lines(100_000);
    env.put("/long.txt", &text);
    env.interrupt_after = Some(3);
    let shown = env.run(&mut shell, "cat long.txt");
    // Three reads of 4096 bytes went through; they happen to end with a line.
    let printed = shown.strip_suffix("^C\n").expect("the interruption is shown");
    assert_eq!(printed.as_bytes(), &text[..3 * 4096]);
    // If the output stops in the middle of a line, the mark gets its own line.
    env.put("/odd.txt", &text[5..]);
    env.interrupt_after = Some(1);
    let shown = env.run(&mut shell, "cat odd.txt");
    assert_eq!(shown.as_bytes(), [&text[5..5 + 4096], b"\n^C\n"].concat());

    // Into a file: what was read up to then is in the file.
    env.interrupt_after = Some(5);
    assert_eq!(env.run(&mut shell, "cat long.txt > part.txt"), "^C\n");
    assert_eq!(env.get("/part.txt"), &text[..5 * 4096]);

    // A removal that is interrupted leaves a sound volume behind.
    env.quiet(&mut shell, "mkdir tree tree/a tree/b tree/c");
    for index in 0..100 {
        env.put(&format!("/tree/a/{index}"), b"x");
        env.put(&format!("/tree/c/{index}"), b"x");
    }
    env.interrupt_after = Some(4);
    assert_eq!(env.run(&mut shell, "rm -r tree"), "^C\n");
    assert!(env.exists("/tree"));
    env.quiet(&mut shell, "rm -r tree");
    assert!(!env.exists("/tree"));

    env.log = (0..500).map(|index| format!("[  OK  ] Step {index}\n")).collect();
    env.interrupt_after = Some(2);
    let shown = env.run(&mut shell, "dmesg");
    assert!(shown.ends_with("[  OK  ] Step 63\n^C\n"), "{shown}");
    env.check();
}

#[test]
fn dmesg_prints_the_kernel_log() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.log = "[  OK  ] Reached the first step\n[ WARN ] Second step \u{2014} with a reason\n[ INFO ] Detail\n".into();
    let log = env.log.clone();
    assert_eq!(env.run(&mut shell, "dmesg"), log);
    env.quiet(&mut shell, "dmesg > boot.log");
    assert_eq!(env.get("/boot.log"), log.as_bytes());
    assert_eq!(env.run(&mut shell, "dmesg -c"), "dmesg: unexpected argument \"-c\" (usage: dmesg)\n");
    // A log larger than one write to the file.
    env.log = (0..3000).map(|index| format!("[ INFO ] Message number {index}\n")).collect();
    let log = env.log.clone();
    assert!(log.len() > 64 * 1024);
    assert_eq!(env.run(&mut shell, "dmesg"), log);
    env.quiet(&mut shell, "dmesg > boot.log");
    assert_eq!(env.get("/boot.log"), log.as_bytes());
    env.log.clear();
    env.quiet(&mut shell, "dmesg");
    env.check();
}

#[test]
fn sync_waits_for_the_disk() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.quiet(&mut shell, "echo a line > a.txt");
    assert!(env.volume.health().unsynced);
    env.quiet(&mut shell, "sync");
    assert_eq!(env.syncs, 1);
    assert!(!env.volume.health().unsynced);
    assert_eq!(env.run(&mut shell, "sync now"), "sync: unexpected argument \"now\" (usage: sync)\n");
    assert_eq!(env.syncs, 1);
    env.writes_left = Some(0);
    assert_eq!(env.run(&mut shell, "sync"), "sync: disk error (device reported an error)\n");
    env.check();
}

#[test]
fn clear_empties_the_terminal() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.quiet(&mut shell, "clear");
    assert_eq!(env.clears, 1);
    assert_eq!(env.run(&mut shell, "clear all"), "clear: unexpected argument \"all\" (usage: clear)\n");
    assert_eq!(env.clears, 1);
}

#[test]
fn reboot_and_shutdown_are_left_to_the_caller() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    assert_eq!(shell.execute("reboot", &mut env), Outcome::Reboot);
    assert_eq!(shell.execute("shutdown", &mut env), Outcome::Shutdown);
    assert_eq!(shell.execute("  SHUTDOWN  ", &mut env), Outcome::Shutdown);
    assert_eq!(env.screen, "");
    assert_eq!(env.run(&mut shell, "reboot now"), "reboot: unexpected argument \"now\" (usage: reboot)\n");
    assert_eq!(env.run(&mut shell, "shutdown -h"), "shutdown: unexpected argument \"-h\" (usage: shutdown)\n");
}

#[test]
fn nothing_panics_on_odd_input() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.put("/file.txt", b"text\n");
    let pieces = [
        "", " ", "ls", "cd", "cat", "rm", "-r", "mkdir", "echo", "pwd", "dmesg", "clear", "help", "/", ".", "..", "//",
        "file.txt", "FILE.TXT", "nothing", "a/b/c", "../..", ">", ">>", "'", "\"", "\\", "*", "?", "\u{e9}", "\t",
        "x".repeat(300).as_str(),
    ]
    .map(String::from);
    // Every pair and triple of these, with and without blanks in between.
    let mut lines = Vec::new();
    for first in &pieces {
        for second in &pieces {
            lines.push(format!("{first} {second}"));
            lines.push(format!("{first}{second}"));
            for third in ["/", ">", "'", "..", "file.txt"] {
                lines.push(format!("{first} {second} {third}"));
            }
        }
    }
    for line in &lines {
        let outcome = shell.execute(line, &mut env);
        assert_eq!(outcome, Outcome::Continue, "{line:?}");
        assert!(env.screen.is_empty() || env.screen.ends_with('\n'), "{line:?}");
        env.screen.clear();
    }
    assert!(env.started.is_empty());
    env.check();
}

/// The first bytes of an executable; the tests' system asks for no more.
const EXECUTABLE: &[u8] = b"\x7fELF and the rest of a program";

#[test]
fn a_program_is_started_by_the_path_of_its_file() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.quiet(&mut shell, "mkdir Tools");
    env.put("/Tools/Hello.app", EXECUTABLE);
    env.put("/Tools/plain", EXECUTABLE);

    env.script = writes("Hello from outside the kernel\n", 0);
    assert_eq!(env.run(&mut shell, "/Tools/Hello.app"), "Hello from outside the kernel\n");
    // The name is matched like every file name, a path may be relative, and
    // the words after it are passed on as they are, quoted ones as one.
    env.quiet(&mut shell, "cd tools");
    env.script = writes("one\n", 0);
    assert_eq!(env.run(&mut shell, "HELLO.APP first 'second word' -x"), "one\n");
    // A file without the ending is a program when a path names it.
    env.script = writes("two\n", 0);
    assert_eq!(env.run(&mut shell, "./plain"), "two\n");
    env.script = writes("three\n", 0);
    assert_eq!(env.run(&mut shell, "../Tools/hello.app"), "three\n");
    assert_eq!(
        env.started,
        [
            ("/Tools/Hello.app".to_string(), vec![]),
            (
                "/Tools/Hello.app".to_string(),
                vec!["first".to_string(), "second word".to_string(), "-x".to_string()]
            ),
            ("/Tools/plain".to_string(), vec![]),
            ("/Tools/Hello.app".to_string(), vec![]),
        ]
    );
    // Each of them starts in the folder the prompt was in.
    assert_eq!(env.started_in, ["/", "/Tools", "/Tools", "/Tools"]);
    // A name alone is a command, and there is none of that name.
    assert_eq!(env.run(&mut shell, "plain"), "plain: unknown command (type \"help\" for the list)\n");
    assert_eq!(env.started.len(), 4);
    assert_eq!(env.asked_to_end, 0);
    env.check();
}

#[test]
fn what_a_program_writes_is_shown_as_it_comes() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.put("/a.app", EXECUTABLE);
    // In pieces, with pauses, and with a character cut in two.
    let text = "gr\u{fc}n \u{2014} done\n".as_bytes();
    env.script = vec![
        Step::Write(text[..3].to_vec()),
        Step::Quiet,
        Step::Quiet,
        Step::Write(text[3..].to_vec()),
        Step::End(ProgramEnd::Exited(0)),
    ];
    assert_eq!(env.run(&mut shell, "a.app"), "gr\u{fc}n \u{2014} done\n");
    // The prompt comes on a line of its own after a last line without an end.
    env.script = writes("no line end", 0);
    assert_eq!(env.run(&mut shell, "a.app"), "no line end\n");
    // More than one read takes.
    let long = String::from_utf8(numbered_lines(12_000)).unwrap();
    env.script = writes(&long, 0);
    assert_eq!(env.run(&mut shell, "a.app"), long);
    // Nothing at all.
    env.script = vec![];
    env.quiet(&mut shell, "a.app");
    // Bytes that are no text do not stop anything.
    env.script = vec![Step::Write(vec![b'a', 0xff, b'\n']), Step::Write(vec![0xe2, 0x80]), Step::End(ProgramEnd::Exited(0))];
    assert_eq!(env.run(&mut shell, "a.app"), "a\u{fffd}\n\u{fffd}\n");
}

#[test]
fn the_output_of_a_program_can_go_to_a_file() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.put("/a.app", EXECUTABLE);
    let long = numbered_lines(40_000);
    env.script = vec![
        Step::Write(long[..25_000].to_vec()),
        Step::Write(long[25_000..].to_vec()),
        Step::End(ProgramEnd::Exited(0)),
    ];
    env.quiet(&mut shell, "a.app > out.txt");
    assert_eq!(env.get("/out.txt"), long);
    env.script = writes("more\n", 0);
    env.quiet(&mut shell, "/a.app >> out.txt");
    assert_eq!(env.get("/out.txt").len(), long.len() + 5);
    // Bytes go to the file as the program wrote them.
    env.script = vec![Step::Write(vec![0, 0xff, 0x80]), Step::End(ProgramEnd::Exited(0))];
    env.quiet(&mut shell, "a.app > raw.bin");
    assert_eq!(env.get("/raw.bin"), [0, 0xff, 0x80]);
    // What the shell has to say about the program is not part of that.
    env.script = writes("partly\n", 2);
    assert_eq!(env.run(&mut shell, "a.app > out.txt"), "a.app: ended with code 2\n");
    assert_eq!(env.get("/out.txt"), b"partly\n");

    // A file that cannot be written ends the program.
    env.script = vec![Step::Write(numbered_lines(20_000)), Step::Hang];
    env.writes_left = Some(0);
    assert_eq!(env.run(&mut shell, "a.app > full.txt"), "a.app: full.txt: no space left\n");
    env.writes_left = None;
    assert_eq!(env.asked_to_end, 1);
    assert!(env.running.is_none());

    // A name that starts nothing does not empty the file.
    assert_eq!(env.run(&mut shell, "b.app > out.txt"), "b.app: no such file or folder\n");
    assert_eq!(env.get("/out.txt"), b"partly\n");
    env.check();
}

#[test]
fn ctrl_c_ends_a_program() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.put("/loop.app", EXECUTABLE);
    env.script = vec![Step::Write(b"working\n".to_vec()), Step::Hang];
    env.interrupt_after = Some(5);
    assert_eq!(env.run(&mut shell, "loop.app"), "working\n^C\n");
    assert_eq!(env.asked_to_end, 1);
    assert!(env.running.is_none());
    // In the middle of a line.
    env.script = vec![Step::Write(b"half a li".to_vec()), Step::Hang];
    env.interrupt_after = Some(0);
    assert_eq!(env.run(&mut shell, "loop.app"), "half a li\n^C\n");
    // A program that takes its time to end is asked once, and what it still
    // writes is shown.
    env.script = vec![Step::Hang];
    env.interrupt_after = Some(2);
    env.asked_to_end = 0;
    assert_eq!(shell.execute("loop.app", &mut SlowToEnd(&mut env)), Outcome::Continue);
    assert_eq!(std::mem::take(&mut env.screen), "last words\n^C\n");
    assert_eq!(env.asked_to_end, 1);
    // The next command runs as always.
    assert_eq!(env.run(&mut shell, "echo next"), "next\n");
}

/// A system whose programs write a last line and take three more reads
/// before they are over after they were asked to end.
struct SlowToEnd<'a>(&'a mut TestEnv);

impl Env for SlowToEnd<'_> {
    fn print(&mut self, text: &str) {
        self.0.print(text);
    }
    fn clear_screen(&mut self) {
        self.0.clear_screen();
    }
    fn interrupted(&mut self) -> bool {
        self.0.interrupted()
    }
    fn kernel_log(&mut self) -> String {
        self.0.kernel_log()
    }
    fn open_notepad(&mut self, path: Option<&str>) -> Result<(), String> {
        self.0.open_notepad(path)
    }
    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
        self.0.list(path)
    }
    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError> {
        self.0.metadata(path)
    }
    fn read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
        self.0.read_at(path, offset, buffer)
    }
    fn write(&mut self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError> {
        Env::write(self.0, path, data, mode)
    }
    fn create_dir(&mut self, path: &str) -> Result<(), FsError> {
        self.0.create_dir(path)
    }
    fn remove(&mut self, path: &str) -> Result<(), FsError> {
        self.0.remove(path)
    }
    fn replace(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        self.0.replace(from, to)
    }
    fn sync(&mut self) -> Result<(), FsError> {
        self.0.sync()
    }
    fn start_program(&mut self, path: &str, arguments: &[String], folder: &str) -> Result<(), String> {
        self.0.start_program(path, arguments, folder)
    }
    fn read_program(&mut self, buffer: &mut [u8]) -> ProgramRead {
        self.0.read_program(buffer)
    }
    fn end_program(&mut self) {
        self.0.asked_to_end += 1;
        self.0.running = Some(
            [
                Step::Write(b"last words\n".to_vec()),
                Step::Quiet,
                Step::Quiet,
                Step::End(ProgramEnd::Killed),
            ]
            .into(),
        );
    }
    fn registry_list(&mut self, key: &str) -> Result<Vec<(String, String)>, String> {
        self.0.registry_list(key)
    }
    fn registry_set(&mut self, key: &str, value: &str) -> Result<(), String> {
        self.0.registry_set(key, value)
    }
    fn registry_remove(&mut self, key: &str) -> Result<bool, String> {
        self.0.registry_remove(key)
    }
}

#[test]
fn the_end_of_a_program_is_told_when_it_is_not_a_good_one() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.put("/a.app", EXECUTABLE);
    env.script = writes("", 3);
    assert_eq!(env.run(&mut shell, "a.app"), "a.app: ended with code 3\n");
    env.script = writes("no line end", -1);
    assert_eq!(env.run(&mut shell, "/a.app"), "no line end\n/a.app: ended with code -1\n");
    env.script = vec![
        Step::Write(b"before\n".to_vec()),
        Step::End(ProgramEnd::Faulted(
            "it tried to write to 0xffff800000000000, which is memory of the kernel".into(),
        )),
    ];
    assert_eq!(
        env.run(&mut shell, "a.app"),
        "before\na.app: the system ended it: it tried to write to 0xffff800000000000, which is memory of the kernel\n"
    );
    // Ended by somebody else, the Task Manager for one.
    env.script = vec![Step::Quiet, Step::End(ProgramEnd::Killed)];
    assert_eq!(env.run(&mut shell, "a.app"), "a.app: was ended from outside\n");
    assert_eq!(env.asked_to_end, 0);
}

#[test]
fn what_is_no_program_is_not_started() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.quiet(&mut shell, "mkdir Folder.app Docs");
    env.put("/Docs/Note.txt", b"just text");
    env.put("/Docs/Fake.app", b"just text with another name");
    env.put("/Docs/Empty.app", b"");
    assert_eq!(env.run(&mut shell, "nothing.app"), "nothing.app: no such file or folder\n");
    assert_eq!(env.run(&mut shell, "/nowhere/a.app x y"), "/nowhere/a.app: no such file or folder\n");
    assert_eq!(env.run(&mut shell, "Docs/Note.txt/x"), "Docs/Note.txt/x: not a folder\n");
    assert_eq!(env.run(&mut shell, "Folder.app"), "Folder.app: is a folder\n");
    assert_eq!(env.run(&mut shell, "/"), "/: is a folder\n");
    assert_eq!(env.run(&mut shell, "./Docs"), "./Docs: is a folder\n");
    // The reason comes from the system, word for word.
    for line in ["Docs/Fake.app", "/Docs/Note.txt", "docs/empty.app"] {
        let name = line.split(' ').next().unwrap();
        assert_eq!(
            env.run(&mut shell, line),
            format!("{name}: it is not a DuffOS program: the file does not begin like an executable\n")
        );
    }
    assert!(env.started.is_empty());
    assert!(env.running.is_none());
    env.check();
}

/// The value the registry of the tests holds at a key.
fn stored(env: &TestEnv, key: &str) -> Option<Value> {
    env.registry.get(key).unwrap().map(|entry| entry.value.clone())
}

#[test]
fn reg_shows_the_registry() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    assert_eq!(
        env.run(&mut shell, "reg"),
        "The registry holds nothing: everything is as it is when nothing was set.\n"
    );
    env.quiet(&mut shell, "reg set system/desktop/colour = Sage");
    // A key can have blanks in it, and the blanks around the sign are free.
    env.quiet(&mut shell, "reg set system/display/screen size=1024x768");
    env.quiet(&mut shell, "reg set apps/clock/seconds = yes");
    env.quiet(&mut shell, "reg set apps/clock/places = [Rome, 'New York', \"Paris\"]");
    assert_eq!(
        env.run(&mut shell, "reg"),
        "apps/clock/places = [Rome, New York, Paris]\n\
         apps/clock/seconds = yes\n\
         system/desktop/colour = Sage\n\
         system/display/screen size = 1024x768\n"
    );
    // Everything below a key, and one value by its whole key, however the
    // key is spelled.
    assert_eq!(env.run(&mut shell, "reg system/desktop"), "system/desktop/colour = Sage\n");
    assert_eq!(
        env.run(&mut shell, "reg SYSTEM/Display/Screen Size"),
        "system/display/screen size = 1024x768\n"
    );
    assert_eq!(
        env.run(&mut shell, "reg apps/"),
        "apps/clock/places = [Rome, New York, Paris]\napps/clock/seconds = yes\n"
    );
    assert_eq!(env.run(&mut shell, "reg types"), "reg: types: nothing is stored at or below this key\n");
    assert_eq!(
        env.run(&mut shell, "reg system/desk?top"),
        "reg: system/desk?top: \"?\" cannot be part of a key (letters, digits, blanks and - _ . can)\n"
    );
    // Like the output of every command, the listing can go into a file.
    env.quiet(&mut shell, "reg system > /stored.txt");
    assert_eq!(
        env.get("/stored.txt"),
        b"system/desktop/colour = Sage\nsystem/display/screen size = 1024x768\n"
    );
    env.check();
}

#[test]
fn reg_stores_and_removes_values() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.quiet(&mut shell, "reg set system/taskbar/date = no");
    assert_eq!(stored(&env, "system/taskbar/date"), Some(Value::YesNo(false)));
    // What is stored again takes the place of what was there, of whatever
    // kind that was.
    env.quiet(&mut shell, "reg SET System/Taskbar/Date = 12");
    assert_eq!(stored(&env, "system/taskbar/date"), Some(Value::Number(12)));
    assert_eq!(env.registry.len(), 1);
    // Quotes that are meant for the registry are kept from the prompt by
    // quotes of the other kind.
    env.quiet(&mut shell, "reg set apps/notes/title = '\"yes\"'");
    assert_eq!(stored(&env, "apps/notes/title"), Some(Value::Text("yes".into())));
    env.quiet(&mut shell, "reg set apps/notes/empty =");
    assert_eq!(stored(&env, "apps/notes/empty"), Some(Value::Text(String::new())));
    assert_eq!(
        env.run(&mut shell, "reg apps/notes"),
        "apps/notes/empty = \"\"\napps/notes/title = \"yes\"\n"
    );

    env.quiet(&mut shell, "reg rm apps/notes/title");
    env.quiet(&mut shell, "reg RM Apps/Notes/Empty");
    assert_eq!(
        env.run(&mut shell, "reg rm apps/notes/title"),
        "reg: apps/notes/title: nothing is stored at this key\n"
    );
    assert_eq!(env.run(&mut shell, "reg"), "system/taskbar/date = 12\n");
}

#[test]
fn reg_says_what_it_cannot_do() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    let no_branch = "a key begins with \"system/\", \"types/\" or \"apps/<program>/\"";
    let no_value = "the key names a branch, and no value in it";
    let how_to_set = "reg: a value is stored with \"reg set <key> = <value>\"\n".to_string();
    for (line, said) in [
        ("reg set", how_to_set.clone()),
        ("reg set system/taskbar/date", how_to_set.clone()),
        ("reg set = yes", how_to_set.clone()),
        ("reg rm", "reg: a value is removed with \"reg rm <key>\"\n".to_string()),
        ("reg set colour = Sage", format!("reg: colour: {no_branch}\n")),
        ("reg set system = Sage", format!("reg: system: {no_value}\n")),
        ("reg set apps/clock = 1", format!("reg: apps/clock: {no_value}\n")),
        (
            "reg set system//colour = Sage",
            "reg: system//colour: a name is missing between two \"/\" or at an end of the key\n".to_string(),
        ),
        (
            "reg set system/list = [a, b",
            "reg: system/list: the closing bracket is missing\n".to_string(),
        ),
        (
            "reg set system/text = '\"open'",
            "reg: system/text: the closing quote is missing\n".to_string(),
        ),
        ("reg rm system", format!("reg: system: {no_value}\n")),
        ("reg rm nowhere/at all", format!("reg: nowhere/at all: {no_branch}\n")),
    ] {
        assert_eq!(env.run(&mut shell, line), said, "{line}");
    }
    assert!(env.registry.is_empty());

    // A value that is in use and could not be written is told as that.
    env.registry_unsaved = true;
    assert_eq!(
        env.run(&mut shell, "reg set system/desktop/colour = Sand"),
        "reg: system/desktop/colour: it is in use, but could not be written to the disk (no space left)\n"
    );
    assert_eq!(env.run(&mut shell, "reg system/desktop/colour"), "system/desktop/colour = Sand\n");
}

#[test]
fn ctrl_c_stops_a_long_listing_of_the_registry() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    for number in 0..200 {
        env.registry
            .set(&format!("apps/many/value {number:03}"), Value::Number(number))
            .unwrap();
    }
    assert_eq!(env.run(&mut shell, "reg").lines().count(), 200);
    env.interrupt_after = Some(2);
    let shown = env.run(&mut shell, "reg apps");
    assert!(shown.ends_with("^C\n"), "{shown}");
    assert!(shown.lines().count() < 200, "{} lines", shown.lines().count());
}
