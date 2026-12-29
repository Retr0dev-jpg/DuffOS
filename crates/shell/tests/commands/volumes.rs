//! The commands about volumes, and what those for files do with two of them.

use super::common::{ TestEnv, writes};
use duffos_fs::block::BlockError;
use duffos_fs::probe::Content;
use duffos_fs::{FileSystem, FsError, Listing, Metadata, WriteMode, words};
use duffos_shell::{Awaited, Env, ProgramEnd, Shell, Start, Started, Volume, Woken};

const STICK: &str = "/Volumes/STICK";

/// A system with a stick beside its volume, and a part of a disk that is not for files.
struct Two {
    root: TestEnv,
    stick: TestEnv,
    is_open: bool,
    /// The stick was stopped, and is not in the list any more.
    is_gone: bool,
    /// What is left of a check, and what it has found.
    checking: u32,
    report: Option<String>,
    is_damaged: bool,
    is_write_protected: bool,
    /// The stick is pulled out before the next check of it is over.
    is_pulled_out: bool,
    /// The file on the stick that Notepad has open.
    held: Option<&'static str>,
    /// What was asked for.
    calls: Vec<String>,
}

impl Two {
    fn new() -> Self {
        Self {
            root: TestEnv::new(),
            stick: TestEnv::new(),
            is_open: false,
            is_gone: false,
            checking: 0,
            report: None,
            is_damaged: false,
            is_write_protected: false,
            is_pulled_out: false,
            held: None,
            calls: Vec::new(),
        }
    }

    fn at<'a>(&mut self, path: &'a str) -> Result<(&mut TestEnv, &'a str), FsError> {
        match path.strip_prefix(STICK) {
            Some(_) if !self.is_open => Err(FsError::NotFound),
            Some("") => Ok((&mut self.stick, "/")),
            Some(inside) => Ok((&mut self.stick, inside)),
            None => Ok((&mut self.root, path)),
        }
    }

    /// Fails if the file that is open would go with what is at `path`.
    fn may_go(&self, path: &str) -> Result<(), FsError> {
        if self.held.is_some_and(|held| held.starts_with(path)) { Err(FsError::InUse) } else { Ok(()) }
    }

    fn run(&mut self, shell: &mut Shell, line: &str) -> String {
        self.root.screen.clear();
        shell.execute(line, self);
        std::mem::take(&mut self.root.screen)
    }

    fn quiet(&mut self, shell: &mut Shell, line: &str) {
        assert_eq!(self.run(shell, line), "", "{line}");
    }
}

fn folder(name: &str) -> Metadata {
    Metadata { name: name.into(), is_dir: true, size: 0, modified: None }
}

impl Env for Two {
    fn print(&mut self, text: &str) {
        self.root.print(text);
    }
    fn clear_screen(&mut self) {
        self.root.clear_screen();
    }
    fn interrupted(&mut self) -> bool {
        self.root.interrupted()
    }
    fn kernel_log(&mut self) -> String {
        String::new()
    }
    fn open_notepad(&mut self, _: Option<&str>) -> Result<(), String> {
        Ok(())
    }
    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
        if path == "/Volumes" && self.is_open {
            return Ok(vec![folder("STICK")]);
        }
        let mut entries = {
            let (volume, path) = self.at(path)?;
            Env::list(volume, path)?
        };
        if path == "/" && self.is_open {
            entries.push(folder("Volumes"));
        }
        Ok(entries)
    }
    fn list_readable(&mut self, path: &str) -> Result<Listing, FsError> {
        if matches!(path, "/" | "/Volumes") {
            return self.list(path).map(Listing::whole);
        }
        let (volume, path) = self.at(path)?;
        Env::list_readable(volume, path)
    }
    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError> {
        match path.to_ascii_uppercase().as_str() {
            "/VOLUMES" if self.is_open => return Ok(folder("Volumes")),
            "/VOLUMES/STICK" if self.is_open => return Ok(folder("STICK")),
            _ => {}
        }
        let (volume, path) = self.at(path)?;
        Env::metadata(volume, path)
    }
    fn read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
        let (volume, path) = self.at(path)?;
        Env::read_at(volume, path, offset, buffer)
    }
    fn write(&mut self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError> {
        let (volume, path) = self.at(path)?;
        Env::write(volume, path, data, mode)
    }
    fn create_dir(&mut self, path: &str) -> Result<(), FsError> {
        let (volume, path) = self.at(path)?;
        Env::create_dir(volume, path)
    }
    fn who_is_using_it(&mut self) -> Option<String> {
        self.held.map(|_| "Notepad".into())
    }
    fn remove(&mut self, path: &str) -> Result<(), FsError> {
        self.may_go(path)?;
        let (volume, path) = self.at(path)?;
        Env::remove(volume, path)
    }
    fn replace(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        if from.starts_with(STICK) != to.starts_with(STICK) {
            return Err(FsError::OtherVolume);
        }
        self.may_go(from).and_then(|()| self.may_go(to))?;
        let to = self.at(to)?.1;
        let (volume, from) = self.at(from)?;
        Env::replace(volume, from, to)
    }
    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        if from.starts_with(STICK) != to.starts_with(STICK) {
            return Err(FsError::OtherVolume);
        }
        self.may_go(from).and_then(|()| self.may_go(to))?;
        let to = self.at(to)?.1;
        let (volume, from) = self.at(from)?;
        Env::rename(volume, from, to)
    }
    fn sync(&mut self, path: &str) -> Result<(), FsError> {
        let (volume, path) = self.at(path)?;
        Env::sync(volume, path)
    }
    fn volumes(&mut self) -> Result<Vec<Volume>, FsError> {
        let volume = |id: u32, name: &str, path: Option<&str>, content: Content| Volume {
            id,
            name: name.into(),
            path: path.map(String::from),
            content,
            total_bytes: 64 << 20,
            free_bytes: if path.is_some() { 32 << 20 } else { 0 },
            is_removable: id == 7,
            is_read_only: false,
            is_damaged: false,
            is_write_protected: false,
            is_system: false,
            progress: None,
        };
        let mut volumes = vec![volume(0, "DUFFOS", Some("/"), Content::Duff)];
        if !self.is_gone {
            volumes.push(Volume {
                is_damaged: self.is_damaged,
                is_read_only: self.is_write_protected,
                is_write_protected: self.is_write_protected,
                progress: (self.checking > 0).then(|| 1000 - self.checking * 100),
                ..volume(7, "STICK", self.is_open.then_some(STICK), Content::Fat32)
            });
        }
        volumes.push(Volume { is_system: true, ..volume(8, "Disk 2 partition 1", None, Content::Fat32) });
        volumes.push(volume(9, "Disk 2 partition 2", None, Content::Ntfs));
        self.checking = self.checking.saturating_sub(1);
        if self.is_pulled_out && self.checking == 1 {
            (self.checking, self.is_gone) = (0, true);
        }
        Ok(volumes)
    }
    fn open_volume(&mut self, id: u32) -> Result<(), FsError> {
        self.calls.push(format!("open {id}"));
        match id {
            7 => {
                self.is_open = true;
                Ok(())
            }
            8 => Err(FsError::NotAllowed(words::NOT_FOR_FILES)),
            _ => Err(FsError::Unsupported(words::FORMAT_NOT_READ)),
        }
    }
    fn eject_volume(&mut self, id: u32) -> Result<(), FsError> {
        self.calls.push(format!("eject {id}"));
        if id == 0 {
            return Err(FsError::NotAllowed(words::RUNS_FROM_IT));
        }
        self.may_go(STICK)?;
        (self.is_open, self.is_gone) = (false, true);
        Ok(())
    }
    fn check_volume(&mut self, id: u32, repair: bool) -> Result<(), FsError> {
        self.calls.push(format!("check {id} {repair}"));
        if repair {
            self.may_go(STICK)?;
        }
        self.checking = 3;
        self.report = Some(format!("a line about {id}\n"));
        Ok(())
    }
    fn volume_report(&mut self, _: u32) -> Result<String, FsError> {
        assert_eq!(self.checking, 0, "the report was asked for too early");
        if self.is_gone {
            return Err(if self.is_pulled_out { FsError::Disk(BlockError::Removed) } else { FsError::NotFound });
        }
        self.report.clone().ok_or(FsError::NotFound)
    }
    fn start(&mut self, start: &Start<'_>) -> Result<Started, String> {
        let (volume, path) = self.at(start.path).map_err(|error| error.to_string())?;
        let (input, output, errors) = (start.input.clone(), start.output.clone(), start.errors.clone());
        volume.start(&Start { path, input, output, errors, ..*start })
    }
    // Only programs on the stick are started here.
    fn how_it_ended(&mut self, program: u32) -> Option<ProgramEnd> {
        self.stick.how_it_ended(program)
    }
    fn wait(&mut self, things: &mut [Awaited], waits: bool) -> Woken {
        self.stick.wait(things, waits)
    }
    fn registry_list(&mut self, _: &str) -> Result<Vec<(String, String)>, String> {
        Ok(Vec::new())
    }
    fn registry_set(&mut self, _: &str, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn registry_remove(&mut self, _: &str) -> Result<bool, String> {
        Ok(false)
    }
    fn wait_ms(&mut self, milliseconds: u64) {
        self.root.wait_ms(milliseconds);
    }
    fn now_ms(&mut self) -> u64 {
        self.root.now_ms()
    }
}

#[test]
fn the_volumes_are_listed_and_opened() {
    let (mut two, mut shell) = (Two::new(), Shell::new());
    assert_eq!(
        two.run(&mut shell, "disks"),
        "Name                Format     Size       Free       Folder\n\
         DUFFOS              DuffFS     64.0 MB    32.0 MB    /\n\
         STICK               FAT32      64.0 MB    -          (not open)\n\
         Disk 2 partition 2  NTFS       64.0 MB    -          (cannot be opened)\n"
    );
    assert!(two.run(&mut shell, "disks -a").contains("Disk 2 partition 1  FAT32      64.0 MB    -          (cannot be opened)\n"));
    assert_eq!(two.run(&mut shell, "disks -o stick"), "STICK is open: /Volumes/STICK\n");
    assert!(two.run(&mut shell, "disks").contains("STICK               FAT32      64.0 MB    32.0 MB    /Volumes/STICK\n"));
    assert_eq!(
        two.run(&mut shell, "disks -o \"Disk 2 partition 2\""),
        "disks: Disk 2 partition 2: unsupported volume (DuffOS cannot read its format)\n"
    );
    assert_eq!(two.run(&mut shell, "disks -o CAMERA"), "disks: CAMERA: there is no such volume\n");
    assert_eq!(two.run(&mut shell, "disks STICK"), "disks: unexpected argument \"STICK\" (usage: disks [-a] [-o <name>])\n");
    two.is_damaged = true;
    assert!(two.run(&mut shell, "disks").contains("/Volumes/STICK (damaged)\n"));
    two.checking = 5;
    assert!(two.run(&mut shell, "disks").contains("/Volumes/STICK (is being checked: 50 %)\n"));
    (two.is_damaged, two.is_write_protected, two.checking) = (false, true, 0);
    assert!(two.run(&mut shell, "disks").contains("/Volumes/STICK (write-protected)\n"));
}

#[test]
fn a_volume_is_ejected_by_its_name_or_its_folder() {
    let (mut two, mut shell) = (Two::new(), Shell::new());
    two.is_open = true;
    // Whoever is in it has to leave first, as with a folder that is removed.
    two.quiet(&mut shell, "cd /Volumes/STICK");
    assert_eq!(two.run(&mut shell, "eject STICK"), "eject: STICK: is the current folder\n");
    two.quiet(&mut shell, "cd /");
    assert_eq!(two.run(&mut shell, "eject Volumes/stick"), "STICK can be taken out now.\n");
    assert_eq!(two.calls, ["eject 7"]);
    assert_eq!(two.run(&mut shell, "eject STICK"), "eject: STICK: there is no such volume\n");
    assert_eq!(two.run(&mut shell, "eject /"), "eject: /: not allowed (the system runs from it)\n");
    assert_eq!(two.run(&mut shell, "eject"), "eject: missing name of a volume (usage: eject <name>...)\n");
}

#[test]
fn whoever_is_in_the_way_is_named() {
    let (mut two, mut shell) = (Two::new(), Shell::new());
    two.is_open = true;
    two.quiet(&mut shell, "mkdir /Volumes/STICK/Letters; echo a > /Volumes/STICK/Letters/a; echo b > /Volumes/STICK/b");
    two.held = Some("/Volumes/STICK/Letters/a");
    for (line, says) in [
        ("rm /Volumes/STICK/Letters/a", "rm: /Volumes/STICK/Letters/a: Notepad is using it\n"),
        ("mv /Volumes/STICK/Letters /Volumes/STICK/Mail", "mv: /Volumes/STICK/Letters: Notepad is using it\n"),
        ("mv /Volumes/STICK/b /Volumes/STICK/Letters/a", "mv: /Volumes/STICK/Letters/a: Notepad is using it\n"),
        ("eject STICK", "eject: STICK: Notepad is using it\n"),
        ("check --repair STICK", "check: STICK: Notepad is using it\n"),
        // What has nothing to do with it goes on, and says what it always did.
        ("rm /Volumes/STICK/c", "rm: /Volumes/STICK/c: no such file or folder\n"),
        ("rm /Volumes/STICK/b", ""),
    ] {
        assert_eq!(two.run(&mut shell, line), says, "{line}");
    }
    two.held = None;
    assert_eq!(two.run(&mut shell, "eject STICK"), "STICK can be taken out now.\n");
}

#[test]
fn a_check_is_waited_for_and_its_report_printed() {
    let (mut two, mut shell) = (Two::new(), Shell::new());
    assert_eq!(two.run(&mut shell, "check STICK; echo $?"), "a line about 7\n0\n");
    assert_eq!(two.calls, ["open 7", "check 7 false"]);
    two.is_damaged = true;
    assert_eq!(two.run(&mut shell, "check --repair STICK; echo $?"), "a line about 7\n1\n");
    assert_eq!(two.calls[2..], ["check 7 true"]);
    // Ctrl+C ends the command and not the check.
    two.root.interrupt_after = Some(1);
    two.run(&mut shell, "check STICK");
    assert!(two.checking > 0);
    assert_eq!(two.run(&mut shell, "check"), "check: missing name of a volume (usage: check [--repair] <name>)\n");
    assert_eq!(two.run(&mut shell, "check -r STICK"), "check: unknown option -r (usage: check [--repair] <name>)\n");
    two.root.interrupt_after = None;
    (two.checking, two.is_pulled_out) = (0, true);
    assert_eq!(
        two.run(&mut shell, "check STICK; echo $?"),
        "check: STICK: disk error (device is no longer connected)\n1\n"
    );
}

#[test]
fn a_sync_is_about_one_volume_or_about_all() {
    let (mut two, mut shell) = (Two::new(), Shell::new());
    two.quiet(&mut shell, "sync");
    assert_eq!((two.root.syncs, two.stick.syncs), (1, 0));
    two.is_open = true;
    two.quiet(&mut shell, "sync");
    assert_eq!((two.root.syncs, two.stick.syncs), (2, 1));
    two.quiet(&mut shell, "sync /Volumes/STICK");
    assert_eq!((two.root.syncs, two.stick.syncs), (2, 2));
    assert_eq!(two.run(&mut shell, "sync /Volumes/STICK/a"), "sync: /Volumes/STICK/a: no such file or folder\n");
    assert_eq!((two.root.syncs, two.stick.syncs), (2, 2));
    two.stick.writes_left = Some(0);
    assert_eq!(two.run(&mut shell, "sync"), "sync: /Volumes/STICK: disk error (device reported an error)\n");
}

#[test]
fn files_go_from_one_volume_to_another() {
    let (mut two, mut shell) = (Two::new(), Shell::new());
    two.is_open = true;
    two.quiet(&mut shell, "mkdir Trip Trip/Deep; echo one > Trip/one.txt; echo two > Trip/Deep/two.txt");
    two.quiet(&mut shell, "cp Trip/one.txt /Volumes/STICK");
    assert_eq!(two.stick.get("/one.txt"), b"one\n");
    assert_eq!(two.run(&mut shell, "mv -v Trip /Volumes/STICK"), "Trip -> /Volumes/STICK/Trip\n");
    assert!(!two.root.exists("/Trip"));
    assert_eq!(two.stick.get("/Trip/Deep/two.txt"), b"two\n");
    assert!(two.stick.syncs >= 2, "the copy was removed before it was safe");
    // A file takes the place of one that is there.
    two.quiet(&mut shell, "echo another > one.txt; mv one.txt /Volumes/STICK/one.txt");
    assert_eq!(two.stick.get("/one.txt"), b"another\n");
    assert!(!two.root.exists("/one.txt"));
    // Within one volume it goes by a new name, and nothing is copied.
    let syncs = two.stick.syncs;
    two.quiet(&mut shell, "mv /Volumes/STICK/one.txt /Volumes/STICK/Trip/two.txt");
    assert_eq!(two.stick.syncs, syncs);
    assert_eq!(two.run(&mut shell, "find /Volumes -name two.txt | sort"), "/Volumes/STICK/Trip/Deep/two.txt\n/Volumes/STICK/Trip/two.txt\n");
    // What does not fit stays where it is.
    two.quiet(&mut shell, "echo long > long.txt");
    two.stick.writes_left = Some(0);
    assert_eq!(two.run(&mut shell, "mv long.txt /Volumes/STICK"), "mv: long.txt: no space left\n");
    assert_eq!(two.root.get("/long.txt"), b"long\n");
    two.stick.writes_left = None;
    assert!(!two.stick.exists("/long.txt") && !two.stick.exists("/.copy"));
    two.stick.volume.settle().unwrap();
    two.stick.check();
    two.root.check();
}

#[test]
fn a_volume_is_not_removed_like_a_folder() {
    let (mut two, mut shell) = (Two::new(), Shell::new());
    two.is_open = true;
    two.quiet(&mut shell, "echo here > /Volumes/STICK/a.txt");
    for path in ["/Volumes", "/Volumes/STICK", "/volumes/stick"] {
        let said = two.run(&mut shell, &format!("rm -rf {path}"));
        assert!(said.ends_with("not allowed (this folder is for the other volumes)\n"), "{path}: {said}");
    }
    assert_eq!(two.stick.get("/a.txt"), b"here\n");
}

/// A program can lie on any volume, and finds its folder there.
#[test]
fn a_program_runs_from_another_volume() {
    let (mut two, mut shell) = (Two::new(), Shell::new());
    two.is_open = true;
    two.stick.put("/hello.elf", b"\x7fELF");
    two.stick.script = writes("hello\n", 0);
    two.quiet(&mut shell, "cd /Volumes/STICK");
    assert_eq!(two.run(&mut shell, "./hello.elf world"), "hello\n");
    assert_eq!(two.stick.started, [("/hello.elf".into(), vec!["world".into()])]);
    assert_eq!(two.stick.started_in, [STICK]);
    // The volume went away meanwhile, and the shell stands in a folder that is not there.
    (two.is_open, two.is_gone) = (false, true);
    assert!(two.run(&mut shell, "./hello.elf").contains("./hello.elf"));
    two.quiet(&mut shell, "cd /");
}

/// What cannot be read would be gone with the rest.
#[test]
fn what_is_not_whole_is_not_moved_to_another_volume() {
    let (mut two, mut shell) = (Two::new(), Shell::new());
    two.is_open = true;
    two.quiet(&mut shell, "mkdir trip trip/deep");
    two.quiet(&mut shell, "echo a > trip/a.txt; echo b > trip/b.txt; echo c > trip/deep/c.txt");
    let stays = "mv: trip: stays where it is, because not all of it can be read (cp -r copies the rest)\n";
    for (worn, told) in [
        ("/trip/b.txt", "mv: trip/b.txt: disk error (device reported an error)\n"),
        ("/trip/deep", "mv: trip/deep: not everything in it can be read: disk error (device reported an error)\n"),
    ] {
        two.root.worn = vec![worn];
        assert_eq!(two.run(&mut shell, "mv trip /Volumes/STICK"), format!("{told}{stays}"));
        two.root.worn.clear();
        assert_eq!(two.run(&mut shell, "find trip"), "trip\ntrip/a.txt\ntrip/b.txt\ntrip/deep\ntrip/deep/c.txt\n");
        assert_eq!(two.run(&mut shell, "ls /Volumes/STICK"), "", "nothing is left of the copy");
    }
    two.quiet(&mut shell, "mv trip /Volumes/STICK");
    assert_eq!(two.run(&mut shell, "cat /Volumes/STICK/trip/deep/c.txt"), "c\n");
}
