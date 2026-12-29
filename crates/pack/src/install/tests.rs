//! Tests of installing: on a volume and a registry in memory that can be
//! cut off after any number of steps, the way the power goes.

use std::collections::BTreeMap;

use super::*;
use crate::sign::{key_text, public_key, sign_package};
use crate::{Description, SIGNED_FORMAT, build, head, read_head};

// --- A system in memory -----------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Node {
    File(Vec<u8>),
    Folder,
}

/// A volume and a registry in memory. Names are found without regard to
/// large and small letters, as on the real volume.
#[derive(Clone)]
pub(crate) struct Fake {
    /// By the path in small letters: the name as it was written, and what
    /// is there.
    nodes: BTreeMap<String, (String, Node)>,
    /// By the key in small letters: the key as it was written, and its
    /// text. A value that begins with `#` stands for a number: it is no
    /// text, and is not among the texts of a branch.
    registry: BTreeMap<String, (String, String)>,
    pub(crate) free: u64,
    cluster: u32,
    /// The path of a file that is not read as it was written.
    pub(crate) spoiled: Option<String>,
    /// Steps taken so far: every question and every change is one.
    pub(crate) steps: usize,
    /// The step at which the power goes: it and every later one fail.
    pub(crate) cut: Option<usize>,
    /// The change (counted from 0) that fails once, as a full volume would.
    pub(crate) fail_change: Option<usize>,
    /// Changes made so far.
    pub(crate) changes: usize,
    /// What they were, with the waits for the medium among them.
    pub(crate) made: Vec<String>,
    /// The home folders of those who use the computer.
    homes: Vec<String>,
    /// A program makes another folder in this one whenever somebody has looked at it.
    grows: Option<String>,
}

const CUT: &str = "the power is off";

fn failed(words: impl fmt::Display) -> Failure {
    said!("{words}", words = Plain(words))
}

/// What a system holds: its files and folders by their paths, and the
/// keys of its registry with their values.
pub(crate) type State = (Vec<(String, Node)>, Vec<(String, String)>);

impl Fake {
    pub(crate) fn new() -> Self {
        let mut fake = Self {
            nodes: BTreeMap::new(),
            registry: BTreeMap::new(),
            free: 10 * 1024 * 1024,
            cluster: 512,
            spoiled: None,
            steps: 0,
            cut: None,
            fail_change: None,
            changes: 0,
            made: Vec::new(),
            homes: vec!["/Home".into()],
            grows: None,
        };
        for folder in ["/Apps", "/System", "/Home", "/samples"] {
            fake.nodes.insert(folder.to_lowercase(), (folder[1..].to_string(), Node::Folder));
        }
        fake
    }

    /// One more step, unless the power is off.
    fn step(&mut self) -> Result<(), Failure> {
        if self.cut.is_some_and(|cut| self.steps >= cut) {
            return Err(failed(CUT));
        }
        self.steps += 1;
        Ok(())
    }

    /// One more change, unless it is the one that fails.
    fn change(&mut self, what: &str) -> Result<(), Failure> {
        self.step()?;
        let index = self.changes;
        self.changes += 1;
        self.made.push(what.to_string());
        if self.fail_change == Some(index) {
            return Err(failed("the volume is full"));
        }
        Ok(())
    }

    fn node(&self, path: &str) -> Option<&Node> {
        if path == "/" {
            return Some(&Node::Folder);
        }
        self.nodes.get(&path.to_lowercase()).map(|(_, node)| node)
    }

    fn parent_is_folder(&self, path: &str) -> bool {
        let parent = path.rsplit_once('/').map_or("", |(parent, _)| parent);
        parent.is_empty() || self.node(parent) == Some(&Node::Folder)
    }

    fn put(&mut self, path: &str, node: Node) {
        let name = path.rsplit('/').next().unwrap().to_string();
        self.nodes.insert(path.to_lowercase(), (name, node));
    }

    /// The files and folders outside the folder the installer works in,
    /// and the registry: what an installation is to leave whole.
    pub(crate) fn state(&self) -> State {
        let nodes = self
            .nodes
            .iter()
            .filter(|(path, _)| !path.starts_with(&WORK.to_lowercase()))
            .map(|(path, (_, node))| (path.clone(), node.clone()))
            .collect();
        let registry = self.registry.values().cloned().collect();
        (nodes, registry)
    }

    /// What lies in the folder the installer works in, besides its own
    /// folders.
    fn rubbish(&self) -> Vec<String> {
        let own = [WORK.to_lowercase(), NEW.to_lowercase(), OLD.to_lowercase()];
        self.nodes
            .keys()
            .filter(|path| path.starts_with(&own[0]) && !own.contains(path))
            .cloned()
            .collect()
    }

    pub(crate) fn file(&self, path: &str) -> Option<&[u8]> {
        match self.node(path) {
            Some(Node::File(bytes)) => Some(bytes),
            _ => None,
        }
    }

    fn key(&self, key: &str) -> Option<&str> {
        self.registry.get(&key.to_lowercase()).map(|(_, value)| value.as_str())
    }
}

impl System for Fake {
    fn find(&mut self, path: &str) -> Result<Option<bool>, Failure> {
        self.step()?;
        Ok(self.node(path).map(|node| *node == Node::Folder))
    }

    fn list(&mut self, folder: &str) -> Result<Vec<Entry>, Failure> {
        self.step()?;
        if self.node(folder) != Some(&Node::Folder) {
            return Err(failed(format!("{folder} is no folder")));
        }
        let inside = format!("{}/", folder.to_lowercase());
        let found = self
            .nodes
            .iter()
            .filter(|(path, _)| path.strip_prefix(&inside).is_some_and(|rest| !rest.contains('/')))
            .map(|(_, (name, node))| Entry {
                name: name.clone(),
                is_folder: *node == Node::Folder,
            })
            .collect();
        if self.grows.as_deref() == Some(folder) {
            self.put(&format!("{folder}/{}", self.steps), Node::Folder);
        }
        Ok(found)
    }

    fn create_dir(&mut self, path: &str) -> Result<(), Failure> {
        self.change(&format!("make {path}"))?;
        if self.node(path).is_some() || !self.parent_is_folder(path) {
            return Err(failed(format!("{path} cannot be made")));
        }
        self.put(path, Node::Folder);
        Ok(())
    }

    fn write(&mut self, path: &str, data: &[u8], append: bool) -> Result<(), Failure> {
        self.change(&format!("write {path}"))?;
        if !self.parent_is_folder(path) || self.node(path) == Some(&Node::Folder) {
            return Err(failed(format!("{path} cannot be written")));
        }
        if data.len() as u64 > self.free {
            // The name is there by then.
            if self.node(path).is_none() {
                self.put(path, Node::File(Vec::new()));
            }
            return Err(failed("the volume is full"));
        }
        self.free -= data.len() as u64;
        let mut bytes = match (append, self.node(path)) {
            (true, Some(Node::File(bytes))) => bytes.clone(),
            (true, _) => return Err(failed(format!("{path} is not there to be added to"))),
            (false, _) => Vec::new(),
        };
        bytes.extend_from_slice(data);
        self.put(path, Node::File(bytes));
        Ok(())
    }

    fn read(&mut self, path: &str) -> Result<Vec<u8>, Failure> {
        self.step()?;
        let mut bytes = self.file(path).map(<[u8]>::to_vec).ok_or_else(|| failed(format!("{path} is no file")))?;
        if self.spoiled.as_deref() == Some(path) {
            bytes[0] ^= 1;
        }
        Ok(bytes)
    }

    fn read_at(&mut self, path: &str, at: u64, into: &mut [u8]) -> Result<usize, Failure> {
        let bytes = self.read(path)?;
        let rest = bytes.get(at as usize..).unwrap_or_default();
        let count = rest.len().min(into.len());
        into[..count].copy_from_slice(&rest[..count]);
        Ok(count)
    }

    fn remove(&mut self, path: &str) -> Result<(), Failure> {
        self.change(&format!("remove {path}"))?;
        let inside = format!("{}/", path.to_lowercase());
        if self.node(path).is_none() || self.nodes.keys().any(|other| other.starts_with(&inside)) {
            return Err(failed(format!("{path} cannot be removed")));
        }
        if let Some((_, Node::File(bytes))) = self.nodes.remove(&path.to_lowercase()) {
            self.free += bytes.len() as u64;
        }
        Ok(())
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), Failure> {
        self.change(&format!("rename {from}"))?;
        if self.node(from).is_none() || self.node(to).is_some() || !self.parent_is_folder(to) {
            return Err(failed(format!("{from} cannot be moved to {to}")));
        }
        let (old, new) = (from.to_lowercase(), to.to_lowercase());
        let moved: Vec<String> = self
            .nodes
            .keys()
            .filter(|path| **path == old || path.starts_with(&format!("{old}/")))
            .cloned()
            .collect();
        for path in moved {
            let (name, node) = self.nodes.remove(&path).unwrap();
            let name = if path == old { to.rsplit('/').next().unwrap().to_string() } else { name };
            self.nodes.insert(format!("{new}{}", &path[old.len()..]), (name, node));
        }
        Ok(())
    }

    fn sync(&mut self) -> Result<(), Failure> {
        self.change("sync")
    }

    fn room(&mut self) -> Result<Room, Failure> {
        self.step()?;
        Ok(Room {
            free_bytes: self.free,
            cluster_bytes: self.cluster,
        })
    }

    fn value(&mut self, key: &str) -> Option<String> {
        self.step().ok()?;
        self.key(key).filter(|value| !value.starts_with('#')).map(str::to_string)
    }

    fn set(&mut self, key: &str, value: &str) -> Result<(), Failure> {
        self.change(&format!("set {key}"))?;
        self.registry.insert(key.to_lowercase(), (key.to_string(), value.to_string()));
        Ok(())
    }

    fn unset(&mut self, key: &str) -> Result<(), Failure> {
        self.change(&format!("unset {key}"))?;
        self.registry.remove(&key.to_lowercase());
        Ok(())
    }

    fn values(&mut self, below: &str) -> Vec<(String, String)> {
        if self.step().is_err() {
            return Vec::new();
        }
        let inside = format!("{}/", below.to_lowercase());
        self.registry
            .iter()
            .filter(|(key, (_, value))| key.starts_with(&inside) && !value.starts_with('#'))
            .map(|(_, pair)| pair.clone())
            .collect()
    }

    fn keys(&mut self, below: &str) -> Vec<String> {
        if self.step().is_err() {
            return Vec::new();
        }
        let inside = format!("{}/", below.to_lowercase());
        self.registry
            .iter()
            .filter(|(key, _)| key.starts_with(&inside))
            .map(|(_, (key, _))| key.clone())
            .collect()
    }

    fn homes(&mut self) -> Vec<String> {
        self.homes.clone()
    }
}

// --- Packages ---------------------------------------------------------------------

/// A program's file whose note says this about it.
pub(crate) fn program(id: &str, name: &str, version: &str, window: bool) -> Vec<u8> {
    let window = if window { "window = 300x200\n" } else { "" };
    program_with_note(&format!("abi = 1\nid = {id}\nname = {name}\nversion = {version}\n{window}"))
}

/// A program's file with this note.
fn program_with_note(note: &str) -> Vec<u8> {
    let mut file = vec![0u8; duffos_exe::BUILT_HEADER_BYTES + 64];
    let len = duffos_exe::build(&[0xc3], note, &mut file).expect("a program for the test");
    file.truncate(len);
    file
}

pub(crate) fn description(id: &str, name: &str, version: &str) -> Description {
    Description {
        id: id.to_string(),
        name: name.to_string(),
        version: version.to_string(),
        program: format!("{id}.app"),
        about: String::new(),
        needs: Vec::new(),
    }
}

/// A package of a program and the files given.
fn package(id: &str, name: &str, version: &str, more: &[(&str, &[u8])]) -> Vec<u8> {
    let program = program(id, name, version, true);
    let file = format!("{id}.app");
    let mut files: Vec<(&str, &[u8])> = vec![(file.as_str(), program.as_slice())];
    files.extend_from_slice(more);
    build(&description(id, name, version), &files).expect("a package for the test")
}

/// Bytes that fill more than one piece of copying.
fn long() -> Vec<u8> {
    (0..PIECE_BYTES + PIECE_BYTES / 2).map(|index| (index % 251) as u8).collect()
}

fn clock_1() -> Vec<u8> {
    package("clock", "Clock", "1.0.0", &[("docs/notes.txt", b"The first version.\n"), ("only-in-1.txt", b"old")])
}

fn clock_2() -> Vec<u8> {
    let long = long();
    package(
        "clock",
        "Clock",
        "1.1.0",
        &[("docs/notes.txt", b"Shows seconds too.\n"), ("docs/more/long.bin", &long), ("empty", &[])],
    )
}

/// Makers, by their secret keys.
const ANNA: [u8; 32] = [7; 32];
const BRUNO: [u8; 32] = [8; 32];
const EVE: [u8; 32] = [9; 32];

/// The package signed by these, one after the other.
fn signed(package: Vec<u8>, by: &[&[u8; 32]]) -> Vec<u8> {
    by.iter().fold(package, |package, secret| sign_package(&package, secret).unwrap())
}

/// The keys that count: the user trusts Anna.
fn keys() -> Keyring {
    let mut keys = Keyring::of_the_system(false);
    let anna = public_key(&ANNA);
    keys.add(&crate::keys::file_name(&anna), &crate::keys::file_text("Anna's programs", &anna)).unwrap();
    keys
}

/// The version of DuffOS that runs in the tests.
const RUNS: &str = "0.7.0";

/// What [`super::check`] says with those keys.
pub(crate) fn check(
    system: &mut impl System,
    len: u64,
    read: impl FnMut(u64, &mut [u8]) -> bool,
) -> Result<(Head, Plan), Refusal> {
    super::check(system, &keys(), RUNS, len, read)
}

pub(crate) fn reader(package: &[u8]) -> impl FnMut(u64, &mut [u8]) -> bool + '_ {
    move |offset, into| {
        let start = offset as usize;
        match package.get(start..start + into.len()) {
            Some(bytes) => {
                into.copy_from_slice(bytes);
                true
            }
            None => false,
        }
    }
}

/// Checks and installs a package, as the Installer does.
pub(crate) fn put_on(fake: &mut Fake, package: &[u8]) -> Result<Plan, String> {
    let (head, plan) = check(fake, package.len() as u64, reader(package)).map_err(|refusal| refusal.to_string())?;
    install(fake, &head, &plan, reader(package), |_, _| {}).map_err(|error| error.to_string())?;
    Ok(plan)
}

fn with_clock_1() -> Fake {
    let mut fake = Fake::new();
    put_on(&mut fake, &clock_1()).unwrap();
    fake
}

// --- The tests --------------------------------------------------------------------

#[test]
fn a_package_is_installed_whole() {
    let mut fake = Fake::new();
    let package = clock_1();
    let (head, plan) = check(&mut fake, package.len() as u64, reader(&package)).unwrap();
    assert_eq!(fake.changes, 0, "checking changes nothing");
    assert_eq!(plan.folder, "/Apps/Clock");
    assert_eq!(plan.program, "/Apps/Clock/clock.app");
    assert_eq!(plan.replaces, None);
    assert_eq!(plan.needs_bytes, needs_bytes(&head.files, 512));
    let mut told: Vec<(String, u64)> = Vec::new();
    install(&mut fake, &head, &plan, reader(&package), |name, bytes| told.push((name.to_string(), bytes))).unwrap();
    assert_eq!(told.first().map(|(name, bytes)| (name.as_str(), *bytes)), Some(("clock.app", 0)));
    assert_eq!(told.last().map(|(name, bytes)| (name.as_str(), *bytes)), Some(("only-in-1.txt", head.bytes)));

    assert_eq!(fake.file("/Apps/Clock/clock.app"), Some(program("clock", "Clock", "1.0.0", true).as_slice()));
    assert_eq!(fake.file("/Apps/Clock/docs/notes.txt"), Some(&b"The first version.\n"[..]));
    assert_eq!(fake.file("/Apps/Clock/only-in-1.txt"), Some(&b"old"[..]));
    assert_eq!(fake.key("system/programs/clock"), Some("/Apps/Clock/clock.app"));
    assert_eq!(fake.key("system/installed/clock/name"), Some("Clock"));
    assert_eq!(fake.key("system/installed/clock/version"), Some("1.0.0"));
    assert_eq!(fake.key("system/installed/clock/folder"), Some("/Apps/Clock"));
    assert_eq!(fake.registry.len(), 4);
    assert_eq!(fake.rubbish(), Vec::<String>::new());
    assert_eq!(
        installed(&mut fake),
        [Installed {
            id: "clock".into(),
            name: "Clock".into(),
            version: "1.0.0".into(),
            folder: "/Apps/Clock".into(),
            program: "/Apps/Clock/clock.app".into(),
            key: None,
            needs: String::new(),
        }]
    );
    assert_eq!(recover(&mut fake), Ok(Recovered::Nothing));
}

#[test]
fn what_is_installed_can_be_told_from_the_keys_alone() {
    let mut fake = with_clock_1();
    let mut clock = installed(&mut fake).remove(0);
    clock.program.clear();
    assert_eq!(described_in(fake.values(INSTALLED)).unwrap(), [clock]);
    // One of which not everything is known is none.
    fake.unset("system/installed/clock/folder").unwrap();
    assert_eq!(described_in(fake.values(INSTALLED)).unwrap(), []);
}

#[test]
fn a_newer_version_takes_the_place_of_the_older_one() {
    let mut fake = with_clock_1();
    let package = clock_2();
    let (head, plan) = check(&mut fake, package.len() as u64, reader(&package)).unwrap();
    assert_eq!(plan.replaces.as_ref().map(|old| old.version.as_str()), Some("1.0.0"));
    assert_eq!(plan.order, Ordering::Greater);
    install(&mut fake, &head, &plan, reader(&package), |_, _| {}).unwrap();
    assert_eq!(fake.file("/Apps/Clock/clock.app"), Some(program("clock", "Clock", "1.1.0", true).as_slice()));
    assert_eq!(fake.file("/Apps/Clock/docs/notes.txt"), Some(&b"Shows seconds too.\n"[..]));
    assert_eq!(fake.file("/Apps/Clock/docs/more/long.bin"), Some(long().as_slice()));
    assert_eq!(fake.file("/Apps/Clock/empty"), Some(&[][..]));
    assert_eq!(fake.node("/Apps/Clock/only-in-1.txt"), None, "nothing of the old version is left");
    assert_eq!(fake.key("system/installed/clock/version"), Some("1.1.0"));
    assert_eq!(fake.registry.len(), 4);
    assert_eq!(fake.rubbish(), Vec::<String>::new());

    // The same version again, and the older one over the newer: both can
    // be done, and the plan says which it is.
    let (_, plan) = check(&mut fake, package.len() as u64, reader(&package)).unwrap();
    assert_eq!(plan.order, Ordering::Equal);
    let older = clock_1();
    let (_, plan) = check(&mut fake, older.len() as u64, reader(&older)).unwrap();
    assert_eq!(plan.order, Ordering::Less);
    put_on(&mut fake, &older).unwrap();
    assert_eq!(fake.key("system/installed/clock/version"), Some("1.0.0"));
    assert_eq!(fake.node("/Apps/Clock/docs/more"), None);
}

#[test]
fn a_program_that_changed_its_name_moves_to_the_new_folder() {
    let mut fake = with_clock_1();
    let renamed = package("clock", "Clock Pro", "2.0.0", &[]);
    let plan = put_on(&mut fake, &renamed).unwrap();
    assert_eq!(plan.folder, "/Apps/Clock Pro");
    assert_eq!(fake.node("/Apps/Clock"), None);
    assert!(fake.file("/Apps/Clock Pro/clock.app").is_some());
    assert_eq!(fake.key("system/programs/clock"), Some("/Apps/Clock Pro/clock.app"));
    assert_eq!(fake.key("system/installed/clock/folder"), Some("/Apps/Clock Pro"));
    // Only the letters changed: the folder is the same one on the volume.
    let mut fake = with_clock_1();
    put_on(&mut fake, &package("clock", "CLOCK", "2.0.0", &[])).unwrap();
    assert_eq!(fake.nodes.get("/apps/clock").map(|(name, _)| name.as_str()), Some("CLOCK"));
    assert_eq!(fake.rubbish(), Vec::<String>::new());
}

/// Holds that a package is refused with what `said` returns true for, and
/// that nothing at all was changed.
#[track_caller]
pub(crate) fn refused(fake: &Fake, package: &[u8], said: impl Fn(&Refusal) -> bool) -> String {
    let mut tried = fake.clone();
    let refusal = check(&mut tried, package.len() as u64, reader(package)).expect_err("the package is refused");
    assert!(said(&refusal), "{refusal:?}");
    assert_eq!(tried.changes, fake.changes, "nothing was written");
    assert_eq!(tried.state(), fake.state());
    refusal.to_string()
}

#[test]
fn a_package_that_is_wrong_is_refused_before_anything_is_written() {
    let fake = Fake::new();
    let good = clock_1();

    // A byte of a file is another one.
    let mut damaged = good.clone();
    let last = damaged.len() - 1;
    damaged[last] ^= 1;
    let said = refused(&fake, &damaged, |refusal| matches!(refusal, Refusal::Package(PackError::FileSum { .. })));
    assert_eq!(
        said,
        "it is damaged: the file only-in-1.txt in it does not have the sum that the package names for it"
    );
    // A byte of the head is.
    let mut damaged = good.clone();
    damaged[40] ^= 1;
    refused(&fake, &damaged, |refusal| *refusal == Refusal::Package(PackError::HeadSum));
    // The file was cut.
    refused(&fake, &good[..good.len() - 1], |refusal| matches!(refusal, Refusal::Package(PackError::Length { .. })));
    refused(&fake, b"some words", |refusal| matches!(refusal, Refusal::Package(PackError::NotAPackage(_))));

    // A file that would lie outside the folder of the program. The sums
    // are right: only its name is wrong.
    let program = program("clock", "Clock", "1.0.0", true);
    let text = crate::description_text(&description("clock", "Clock", "1.0.0"));
    let mut outside = head(
        &text,
        &[("clock.app", program.len() as u64, Sha256::of(&program)), ("../../Home/planted.txt", 2, Sha256::of(b"hi"))],
    );
    outside.extend_from_slice(&program);
    outside.extend_from_slice(b"hi");
    let said = refused(&fake, &outside, |refusal| matches!(refusal, Refusal::Package(PackError::Name { .. })));
    assert_eq!(
        said,
        "it holds a file whose name cannot be used (\"../../Home/planted.txt\": it leads out of the folder of the program)"
    );

    // More than the volume has room for.
    let mut small = Fake::new();
    small.free = 3000;
    let said = refused(&small, &good, |refusal| matches!(refusal, Refusal::NoRoom { free: 3000, .. }));
    assert!(said.starts_with("it needs ") && said.ends_with(" KB on the volume, and 2 KB are free"), "{said}");
    // Room for the files alone is not enough: the reserve counts.
    let head_of_good = read_head(good.len() as u64, reader(&good)).unwrap();
    small.free = needs_bytes(&head_of_good.files, 512) - 1;
    refused(&small, &good, |refusal| matches!(refusal, Refusal::NoRoom { .. }));
    small.free += 1;
    assert!(check(&mut small, good.len() as u64, reader(&good)).is_ok());
}

#[test]
fn a_program_that_is_not_what_the_package_says_is_refused() {
    let fake = Fake::new();
    let with_program = |program: &[u8], id: &str| {
        let file = format!("{id}.app");
        build(&description(id, "Clock", "1.0.0"), &[(file.as_str(), program)]).unwrap()
    };
    // No program at all.
    let said = refused(&fake, &with_program(b"just text", "clock"), |refusal| matches!(refusal, Refusal::Program(_)));
    assert!(said.starts_with("the program in it cannot be used: clock.app is not a DuffOS program ("), "{said}");
    // Another id, name or version than the package says.
    for (program, what) in [
        (program("other", "Clock", "1.0.0", true), "id"),
        (program("clock", "Watch", "1.0.0", true), "name"),
        (program("clock", "Clock", "9.9.9", true), "version"),
    ] {
        let said = refused(&fake, &with_program(&program, "clock"), |refusal| matches!(refusal, Refusal::Program(_)));
        assert!(said.contains(&format!("its {what} is")), "{said}");
    }
    let said = refused(&fake, &with_program(&program("other", "Clock", "1.0.0", true), "clock"), |_| true);
    assert_eq!(
        said,
        "the program in it cannot be used: it says that its id is \"other\", and the package says \"clock\""
    );
    // A program this system would not start: made for a later one, or
    // without a word on what it was made for. Installed over the version
    // that is there, it would leave the user with none that runs.
    let old = with_clock_1();
    for (abi, why) in [
        ("abi = 4000000000\n", "it was made for a newer DuffOS (system calls of version 4000000000; this system has "),
        ("", "its DuffOS note is damaged ("),
    ] {
        let program = program_with_note(&format!("{abi}id = clock\nname = Clock\nversion = 1.0.0\nwindow = 300x200\n"));
        let said = refused(&old, &with_program(&program, "clock"), |refusal| matches!(refusal, Refusal::Program(_)));
        assert!(said.starts_with(&format!("the program in it cannot be used: {why}")), "{said}");
    }
    // A program without a window, and one that belongs into the Command Prompt.
    let said = refused(&fake, &with_program(&program("clock", "Clock", "1.0.0", false), "clock"), |refusal| {
        matches!(refusal, Refusal::Program(_))
    });
    assert!(said.ends_with("it has no window, and does not say that it belongs into the Command Prompt: the Menu cannot start it"), "{said}");
    let for_the_prompt = program_with_note("abi = 1\nid = clock\nname = Clock\nversion = 1.0.0\nprompt = yes\n");
    let package = with_program(&for_the_prompt, "clock");
    assert!(check(&mut fake.clone(), package.len() as u64, reader(&package)).is_ok());
    // A program that takes the id of one of the system.
    let own = program("notepad", "Notepad", "9.0.0", true);
    let notepad = build(&description("notepad", "Notepad", "9.0.0"), &[("notepad.app", own.as_slice())]).unwrap();
    let said = refused(&fake, &notepad, |refusal| *refusal == Refusal::OfTheSystem("notepad".into()));
    assert_eq!(said, "its program calls itself \"notepad\", which is a program of the system");
}

#[test]
fn what_is_in_the_way_is_not_overwritten() {
    let good = clock_1();
    // The registry names a program of that id, and no package put it there.
    let mut fake = Fake::new();
    fake.set("system/programs/clock", "/samples/clock.app").unwrap();
    let said = refused(&fake, &good, |refusal| matches!(refusal, Refusal::Registered { .. }));
    assert!(said.contains("(/samples/clock.app)"), "{said}");
    // The folder is there and is nobody's, or another program's.
    let mut fake = Fake::new();
    fake.create_dir("/Apps/clock").unwrap();
    refused(&fake, &good, |refusal| *refusal == Refusal::FolderTaken("/Apps/Clock".into()));
    let mut fake = with_clock_1();
    let other = package("other-clock", "Clock", "1.0.0", &[]);
    let said = refused(&fake, &other, |refusal| matches!(refusal, Refusal::FolderTaken(_)));
    assert_eq!(said, "/Apps/Clock is there already and belongs to something else");
    // An installation has not ended.
    fake.create_dir(WORK).ok();
    fake.write(JOURNAL, b"id = clock\n", false).unwrap();
    refused(&fake, &clock_2(), |refusal| *refusal == Refusal::Busy);
    assert_eq!(uninstall(&mut fake, "clock", None), Err(UninstallError::Busy));
}

/// What `fake` holds is what `before` or `after` held, and nothing lies
/// around. Returns whether it is `after`.
#[track_caller]
fn whole(fake: &Fake, before: &Fake, after: &Fake, when: &str) -> bool {
    assert_eq!(fake.rubbish(), Vec::<String>::new(), "{when}");
    let state = fake.state();
    if state == after.state() {
        return true;
    }
    assert!(state == before.state(), "{when}: neither as before nor installed:\n{state:#?}");
    false
}

/// Installs `package` on `before` with the power going at every step in
/// turn, puts things right when the power is back, and holds that the
/// program is then installed whole or not at all. Returns how often each
/// came out.
pub(crate) fn cut_at_every_step(before: &Fake, package: &[u8]) -> (usize, usize) {
    let mut after = before.clone();
    put_on(&mut after, package).unwrap();
    let steps = after.steps - before.steps;
    let (mut undone, mut done) = (0, 0);
    for cut in 0..=steps {
        let mut fake = before.clone();
        fake.cut = Some(before.steps + cut);
        let result = put_on(&mut fake, package);
        assert!(result.is_ok() || cut < steps, "nothing was cut: {result:?}");
        // The power is back. The system looks at what was left.
        fake.cut = None;
        let before_it = fake.nodes.clone();
        let is_unfinished = super::is_unfinished(&mut fake).unwrap();
        assert_eq!(fake.nodes, before_it, "a question changes nothing");
        let found = recover(&mut fake).unwrap_or_else(|failure| panic!("cut after {cut} steps: {failure}"));
        assert!(is_unfinished || fake.nodes == before_it, "cut after {cut} steps: nobody would have put that right");
        assert!(!super::is_unfinished(&mut fake).unwrap(), "cut after {cut} steps");
        let installed = whole(&fake, before, &after, &format!("cut after {cut} steps"));
        // What was said to be installed is.
        assert!(installed || result.is_err(), "cut after {cut} steps");
        if installed {
            assert_eq!(found, Recovered::Nothing, "cut after {cut} steps");
            done += 1;
        } else {
            undone += 1;
        }
        // Looking again finds nothing to do.
        assert_eq!(recover(&mut fake), Ok(Recovered::Nothing));
        // And the package can be installed after all.
        put_on(&mut fake, package).unwrap_or_else(|error| panic!("cut after {cut} steps, then again: {error}"));
        assert!(whole(&fake, before, &after, "installed after the cut"));
    }
    (undone, done)
}

#[test]
fn an_installation_that_is_cut_off_leaves_nothing_behind() {
    let (undone, done) = cut_at_every_step(&Fake::new(), &clock_1());
    assert!(undone > 20, "{undone} cuts were undone");
    // Once the journal is gone the program is installed, whenever the
    // power goes after that.
    assert!(done >= 2, "{done} cuts left the program installed");
}

#[test]
fn an_update_that_is_cut_off_leaves_the_old_version_whole() {
    let before = with_clock_1();
    let (undone, done) = cut_at_every_step(&before, &clock_2());
    assert!(undone > 30 && done >= 2, "{undone} undone, {done} done");
    // The same when one of them, or both, are signed: the key goes and comes back
    // with the version.
    let clock_2 = signed(clock_2(), &[&ANNA]);
    let (undone, done) = cut_at_every_step(&before, &clock_2);
    assert!(undone > 30 && done >= 2, "{undone} undone, {done} done");
    let mut signed_before = Fake::new();
    put_on(&mut signed_before, &signed(clock_1(), &[&ANNA])).unwrap();
    let (undone, done) = cut_at_every_step(&signed_before, &clock_2);
    assert!(undone > 30 && done >= 2, "{undone} undone, {done} done");
    // The same when the program moves to a folder of another name.
    let (undone, done) = cut_at_every_step(&before, &package("clock", "Clock Pro", "2.0.0", &[("notes.txt", b"new")]));
    assert!(undone > 20 && done >= 2, "{undone} undone, {done} done");
}

#[test]
fn putting_right_can_be_cut_off_too() {
    for (before, package) in [
        (Fake::new(), signed(clock_1(), &[&EVE])),
        (with_clock_1(), clock_2()),
        (with_clock_1(), signed(clock_2(), &[&ANNA])),
    ] {
        let mut after = before.clone();
        put_on(&mut after, &package).unwrap();
        let steps = after.steps - before.steps;
        for cut in 0..steps {
            let mut stopped = before.clone();
            stopped.cut = Some(before.steps + cut);
            let _ = put_on(&mut stopped, &package);
            stopped.cut = None;
            // How many steps putting right takes from here.
            let mut probe = stopped.clone();
            recover(&mut probe).unwrap();
            let needed = probe.steps - stopped.steps;
            for second in 0..needed {
                let mut fake = stopped.clone();
                fake.cut = Some(stopped.steps + second);
                recover(&mut fake).expect_err("putting right was cut off");
                fake.cut = None;
                recover(&mut fake).unwrap_or_else(|failure| panic!("cut after {cut}, then after {second}: {failure}"));
                whole(&fake, &before, &after, &format!("cut after {cut} steps, then after {second} of putting right"));
            }
        }
    }
}

#[test]
fn the_medium_has_what_the_next_step_relies_on() {
    // Where the journal is written and where it is removed, among the changes
    // from the one with the number `from` on.
    let journal = |fake: &Fake, from: usize| {
        let at = |what: String| fake.made.iter().skip(from).position(|made| *made == what).map(|index| from + index);
        (at(format!("write {JOURNAL}")), at(format!("remove {JOURNAL}")))
    };
    let mut fake = with_clock_1();
    let from = fake.changes;
    put_on(&mut fake, &clock_2()).unwrap();
    let (Some(written), Some(removed)) = journal(&fake, from) else {
        panic!("an installation has a journal: {:?}", fake.made);
    };
    // The journal is there for good before anything is touched, everything
    // is there for good before the journal goes, and that it is gone is for
    // good before the old version goes.
    assert_eq!(fake.made[written + 1], "sync");
    assert_eq!(fake.made[removed - 1], "sync");
    assert_eq!(fake.made[removed + 1], "sync");
    assert_eq!(fake.made[removed + 2], format!("remove {OLD}/Clock/clock.app"));

    // Undoing one is no different.
    let mut fake = with_clock_1();
    fake.fail_change = Some(removed - 2);
    put_on(&mut fake, &clock_2()).unwrap_err();
    let (_, removed) = journal(&fake, from);
    assert_eq!(fake.made[removed.unwrap() - 1], "sync");
}

#[test]
fn a_step_that_fails_is_undone_at_once() {
    for (before, package) in [(Fake::new(), clock_1()), (with_clock_1(), clock_2())] {
        let mut after = before.clone();
        put_on(&mut after, &package).unwrap();
        let changes = after.changes - before.changes;
        let mut undone = 0;
        for failing in 0..changes {
            let mut fake = before.clone();
            fake.fail_change = Some(before.changes + failing);
            let (head, plan) = check(&mut fake, package.len() as u64, reader(&package)).unwrap();
            match install(&mut fake, &head, &plan, reader(&package), |_, _| {}) {
                Err(InstallError::Undone(why)) => {
                    assert_eq!(why.to_string(), "the volume is full", "change {failing}");
                    assert!(!whole(&fake, &before, &after, &format!("change {failing} failed")));
                    assert_eq!(fake.node(JOURNAL), None);
                    undone += 1;
                }
                // What fails after the journal is gone is the wait for the
                // medium or the removal of the old version, which the next
                // start makes up for.
                Ok(_) => {
                    recover(&mut fake).unwrap();
                    assert!(whole(&fake, &before, &after, &format!("change {failing} failed")));
                }
                Err(error) => panic!("change {failing}: {error}"),
            }
        }
        assert!(undone > 10, "{undone}");
    }
    // The package is not what it was when it was checked.
    let mut fake = Fake::new();
    let package = clock_1();
    let (head, plan) = check(&mut fake, package.len() as u64, reader(&package)).unwrap();
    let mut changed = package.clone();
    let last = changed.len() - 1;
    changed[last] ^= 1;
    let error = install(&mut fake, &head, &plan, reader(&changed), |_, _| {}).unwrap_err();
    assert_eq!(error.to_string(), "The package changed while it was read (only-in-1.txt). Nothing was changed");
    assert!(!whole(&fake, &Fake::new(), &with_clock_1(), "a package that changed"));
}

#[test]
fn a_program_is_taken_off_whole() {
    let mut fake = with_clock_1();
    fake.set("apps/clock/alarm", "7:00").unwrap();
    fake.set("apps/clock/hours", "#12").unwrap();
    fake.set("apps/clock/window/size", "300x200").unwrap();
    fake.set("system/installed/clock/count", "#3").unwrap();
    fake.set("apps/clock2/alarm", "8:00").unwrap();
    fake.set("types/txt/program", "clock").unwrap();
    fake.set("types/md/program", "notepad").unwrap();
    fake.set("types/clock/kind", "clock").unwrap();
    // What stays is about another program: one of the same maker, and files in other folders.
    let others = [("0123", "/Home/clock.app"), ("4567", "/Apps/Clock2/clock.app"), ("89ab", "/Volumes/STICK/Apps/Clock/clock.app")];
    let set_others = |fake: &mut Fake| {
        for (makers, files) in PERMISSIONS {
            fake.set(&format!("{makers}/0123/clock2/may"), "network").unwrap();
            for (sum, file) in others {
                fake.set(&format!("{files}/{sum}/from"), file).unwrap();
                fake.set(&format!("{files}/{sum}/may"), "none").unwrap();
            }
        }
    };
    set_others(&mut fake);
    for (makers, files) in PERMISSIONS {
        fake.set(&format!("{makers}/0123/clock/may"), "network").unwrap();
        fake.set(&format!("{makers}/4567/clock/asks"), "network").unwrap();
        for sum in ["01234", "cdef"] {
            for (what, text) in [("asks", "network"), ("from", "/Apps/Clock/clock.app"), ("may", "none"), ("name", "Clock")] {
                fake.set(&format!("{files}/{sum}/{what}"), text).unwrap();
            }
        }
    }
    let installed_with_keys = fake.clone();

    let removed = uninstall(&mut fake, "clock", None).unwrap();
    assert_eq!(removed.left, None);
    assert_eq!((removed.program.name.as_str(), removed.program.version.as_str()), ("Clock", "1.0.0"));
    assert_eq!(removed.program.program, "/Apps/Clock/clock.app");
    let mut clean = Fake::new();
    clean.set("apps/clock2/alarm", "8:00").unwrap();
    clean.set("types/md/program", "notepad").unwrap();
    clean.set("types/clock/kind", "clock").unwrap();
    set_others(&mut clean);
    assert_eq!(fake.state(), clean.state());
    assert_eq!(fake.rubbish(), Vec::<String>::new());
    assert_eq!(installed(&mut fake), []);
    assert_eq!(uninstall(&mut fake, "clock", None), Err(UninstallError::NotInstalled("clock".into())));
    assert_eq!(uninstall(&mut fake, "Not An Id", None), Err(UninstallError::NotInstalled("Not An Id".into())));
    assert_eq!(
        uninstall(&mut fake, "notepad", None).unwrap_err().to_string(),
        "no program \"notepad\" was installed from a package"
    );

    // Cut off at any step, it is finished by doing it again.
    let mut probe = installed_with_keys.clone();
    uninstall(&mut probe, "clock", None).unwrap();
    let steps = probe.steps - installed_with_keys.steps;
    for cut in 0..steps {
        let mut fake = installed_with_keys.clone();
        fake.cut = Some(installed_with_keys.steps + cut);
        let _ = uninstall(&mut fake, "clock", None);
        fake.cut = None;
        assert_eq!(recover(&mut fake), Ok(Recovered::Nothing), "cut after {cut} steps");
        match uninstall(&mut fake, "clock", None) {
            Ok(_) | Err(UninstallError::NotInstalled(_)) => {}
            Err(error) => panic!("cut after {cut} steps: {error}"),
        }
        assert_eq!(fake.state(), clean.state(), "cut after {cut} steps");
        assert_eq!(fake.rubbish(), Vec::<String>::new());
    }
}

#[test]
fn only_the_folder_of_a_program_is_ever_removed() {
    for (path, is) in [
        ("/Apps/Clock", true),
        ("/Apps/My clock 2", true),
        ("/Apps", false),
        ("/Apps/", false),
        ("/Apps/..", false),
        ("/Apps/Clock/docs", false),
        ("/Apps/Clock/..", false),
        ("/Home", false),
        ("/Home/Clock", false),
        ("Apps/Clock", false),
        ("/AppsClock", false),
        ("", false),
    ] {
        assert_eq!(is_program_folder(path), is, "{path:?}");
    }
    // The registry says that the program lies where no program lies.
    let mut fake = Fake::new();
    fake.write("/Home/notes.txt", b"mine", false).unwrap();
    fake.set("system/installed/clock/name", "Clock").unwrap();
    fake.set("system/installed/clock/version", "1.0.0").unwrap();
    fake.set("system/installed/clock/folder", "/Home").unwrap();
    assert_eq!(installed(&mut fake), [], "it is not listed");
    let removed = uninstall(&mut fake, "clock", None).unwrap();
    assert_eq!(removed.program.folder, "/Home");
    assert_eq!(fake.file("/Home/notes.txt"), Some(&b"mine"[..]));
    assert!(fake.registry.is_empty());
    // The journal names such a place: it is not acted on.
    for text in [
        "id = clock\nfolder = /Home\nend\n",
        "id = clock\nfolder = /Apps/Clock/..\nend\n",
        "id = clock\nfolder = /Apps/Clock\nold-name = Clock\nold-version = 1\nold-folder = /Home\nold-program = \nend\n",
        "id = Not An Id\nfolder = /Apps/Clock\nend\n",
        "id = clock\nfolder = /Apps/Clock\n",
        "id = clock\nfolder = /Apps/Clock\nsomething = else\nend\n",
        "",
    ] {
        assert_eq!(Journal::parse(text), None, "{text:?}");
    }
}

#[test]
fn the_journal_is_read_as_it_was_written() {
    let fresh = Journal {
        id: "clock".into(),
        folder: "/Apps/Clock".into(),
        old: None,
        aside: Vec::new(),
    };
    assert_eq!(fresh.text(), "id = clock\nfolder = /Apps/Clock\nend\n");
    assert_eq!(Journal::parse(&fresh.text()), Some(fresh.clone()));
    // What was put aside is only moved back to where a program with this id has its files.
    let aside = |home: &str, name: &str| Aside { from: format!("{home}/AppData/clock"), to: format!("{home}/AppData/{name}") };
    let with_files = Journal { aside: vec![aside("/Home", "clock.old"), aside("/Users/b.old", "clock.old 2")], ..fresh };
    assert!(with_files.text().ends_with("\naside = /Home/AppData/clock.old\naside = /Users/b.old/AppData/clock.old 2\nend\n"));
    assert_eq!(Journal::parse(&with_files.text()), Some(with_files));
    for wrong in ["/Home/AppData/other.old", "/Home/AppData/clock", "/Apps/Clock.old", "clock.old", "", "/Home/x/../AppData/clock.old/../y"] {
        assert_eq!(Journal::parse(&format!("id = clock\nfolder = /Apps/Clock\naside = {wrong}\nend\n")), None, "{wrong}");
    }
    let update = Journal {
        id: "clock".into(),
        folder: "/Apps/Clock Pro".into(),
        old: Some(Installed {
            id: "clock".into(),
            name: "Clock".into(),
            version: "1.0.0".into(),
            folder: "/Apps/Clock".into(),
            program: "/Apps/Clock/clock.app".into(),
            key: None,
            needs: String::new(),
        }),
        aside: Vec::new(),
    };
    assert_eq!(Journal::parse(&update.text()), Some(update.clone()));
    // The Menu did not know the old version: that is kept too.
    let unlisted = Journal {
        old: update.old.clone().map(|old| Installed {
            program: String::new(),
            ..old
        }),
        ..update.clone()
    };
    assert_eq!(Journal::parse(&unlisted.text()), Some(unlisted));
    // It was not signed and needs nothing, so there is no line a system from before
    // would stumble over.
    assert!(!update.text().contains("key") && !update.text().contains("needs"));
    let more = Journal {
        old: update.old.clone().map(|old| Installed {
            key: Some(key_text(&public_key(&ANNA))),
            needs: "dictionary >= 1.0, system".into(),
            ..old
        }),
        ..update
    };
    assert_eq!(Journal::parse(&more.text()), Some(more));
}

#[test]
fn a_journal_that_cannot_be_read_costs_no_program() {
    // An update was stopped with the old version moved aside, and the
    // journal is not what was written.
    let mut fake = with_clock_1();
    fake.rename("/Apps/Clock", "/System/Installer/old/Clock").unwrap();
    fake.create_dir("/System/Installer/new/Clock").unwrap();
    fake.write("/System/Installer/new/Clock/clock.app", b"half", false).unwrap();
    fake.write(JOURNAL, b"id = clo", false).unwrap();
    assert_eq!(recover(&mut fake), Ok(Recovered::Unreadable));
    assert_eq!(fake.rubbish(), Vec::<String>::new());
    assert_eq!(fake.state(), with_clock_1().state());
    // With the new version in its place already, the old one goes.
    let mut fake = with_clock_1();
    fake.create_dir("/System/Installer/old/Clock").unwrap();
    fake.write("/System/Installer/old/Clock/old.txt", b"old", false).unwrap();
    fake.write(JOURNAL, &[0xff, 0xfe], false).unwrap();
    assert_eq!(recover(&mut fake), Ok(Recovered::Unreadable));
    assert_eq!(fake.rubbish(), Vec::<String>::new());
    assert_eq!(fake.state(), with_clock_1().state());
    // What is said of each outcome.
    assert_eq!(
        Recovered::Undone {
            id: "clock".into(),
            folder: "/Apps/Clock".into(),
            back: None
        }
        .to_string(),
        "the installation of clock in /Apps/Clock had not ended; it was undone, and nothing of it is left"
    );
    let old = installed(&mut with_clock_1()).pop();
    assert_eq!(
        Recovered::Undone {
            id: "clock".into(),
            folder: "/Apps/Clock".into(),
            back: old.map(Box::new)
        }
        .to_string(),
        "the installation of clock in /Apps/Clock had not ended; it was undone, and Clock 1.0.0 is back"
    );
}

#[test]
fn the_room_a_package_needs_counts_whole_pieces() {
    let one = build(&description("clock", "Clock", "1.0.0"), &[("clock.app", &[7u8; 513][..])]).unwrap();
    let head_of = |package: &[u8]| read_head(package.len() as u64, reader(package)).unwrap();
    // Two pieces for the file, one for the folder.
    assert_eq!(needs_bytes(&head_of(&one).files, 512), 2 * 512 + 512 + RESERVE_BYTES);
    assert_eq!(needs_bytes(&head_of(&one).files, 4096), 4096 + 4096 + RESERVE_BYTES);
    // A folder inside takes a piece of its own, however its name is
    // written; an empty file takes none.
    let more = build(
        &description("clock", "Clock", "1.0.0"),
        &[("clock.app", &[7u8; 513][..]), ("docs/a.txt", b"a"), ("DOCS/b.txt", b"b"), ("empty", &[])],
    )
    .unwrap();
    assert_eq!(needs_bytes(&head_of(&more).files, 512), (2 + 1 + 1) * 512 + 2 * 512 + RESERVE_BYTES);
    // Many names fill more than one piece of a folder.
    let names: Vec<String> = (0..40).map(|index| format!("a-long-name-for-a-small-file-{index}.txt")).collect();
    let mut files: Vec<(&str, &[u8])> = vec![("clock.app", &[7u8; 1][..])];
    files.extend(names.iter().map(|name| (name.as_str(), &b"x"[..])));
    let many = build(&description("clock", "Clock", "1.0.0"), &files).unwrap();
    let entries = 2 + 2 + 40 * 4;
    assert_eq!(needs_bytes(&head_of(&many).files, 512), 41 * 512 + (entries * 32u64).div_ceil(512) * 512 + RESERVE_BYTES);
}

// --- Whose a program is -----------------------------------------------------------

/// The registry's word for who has signed the Clock.
fn key_of_the_clock(fake: &Fake) -> Option<String> {
    fake.key("system/installed/clock/key").map(String::from)
}

#[test]
fn the_registry_remembers_who_has_signed() {
    let key = |secret| Some(key_text(&public_key(secret)));
    let mut fake = Fake::new();
    let package = signed(clock_1(), &[&ANNA]);
    let (head, plan) = check(&mut fake, package.len() as u64, reader(&package)).unwrap();
    assert_eq!(plan.maker.to_string(), "Anna's programs (fe81 2c12 f3ab 4ce6)");
    assert_eq!(plan.needs_bytes, needs_bytes(&read_head(clock_1().len() as u64, reader(&clock_1())).unwrap().files, 512));
    install(&mut fake, &head, &plan, reader(&package), |_, _| {}).unwrap();
    assert_eq!(key_of_the_clock(&fake), key(&ANNA));
    assert_eq!(installed(&mut fake)[0].key, key(&ANNA));
    assert_eq!(fake.registry.len(), 5);
    // The next version, also with somebody else's name beside it: it stays hers.
    for package in [signed(clock_2(), &[&ANNA]), signed(clock_2(), &[&EVE, &ANNA]), signed(clock_1(), &[&ANNA, &EVE])] {
        let plan = put_on(&mut fake, &package).unwrap();
        assert_eq!(plan.maker.key(), Some(&public_key(&ANNA)));
        assert_eq!(key_of_the_clock(&fake), key(&ANNA));
    }
    // Also where it is somebody with a name who signs beside a maker nobody knows.
    let mut hers = Fake::new();
    put_on(&mut hers, &signed(clock_1(), &[&EVE])).unwrap();
    let plan = put_on(&mut hers, &signed(clock_2(), &[&ANNA, &EVE])).unwrap();
    assert_eq!(plan.maker.key(), Some(&public_key(&EVE)));
    assert_eq!(key_of_the_clock(&hers), key(&EVE));
    // With the program goes what was known of it, and somebody else may come.
    assert_eq!(uninstall(&mut fake, "clock", None).unwrap().program.key, key(&ANNA));
    assert!(fake.registry.is_empty());
    put_on(&mut fake, &signed(clock_2(), &[&EVE])).unwrap();
    assert_eq!(key_of_the_clock(&fake), key(&EVE));

    // What nobody has signed becomes the first one's who does.
    let mut fake = with_clock_1();
    assert_eq!(key_of_the_clock(&fake), None);
    put_on(&mut fake, &clock_2()).unwrap();
    assert_eq!(key_of_the_clock(&fake), None);
    put_on(&mut fake, &signed(clock_2(), &[&EVE])).unwrap();
    assert_eq!(key_of_the_clock(&fake), key(&EVE));
}

#[test]
fn a_program_is_not_replaced_by_that_of_another_maker() {
    let of = |by: &[&[u8; 32]]| {
        let mut fake = Fake::new();
        put_on(&mut fake, &signed(clock_1(), by)).unwrap();
        fake
    };
    let is_other = |refusal: &Refusal| matches!(refusal, Refusal::OtherMaker { .. });
    let (anna, eve) = (of(&[&ANNA]), of(&[&EVE]));
    let said = refused(&anna, &clock_2(), is_other);
    assert_eq!(
        said,
        "Clock was signed by Anna's programs (fe81 2c12 f3ab 4ce6), and this package is not. Uninstall Clock first if you want this one"
    );
    refused(&anna, &signed(clock_2(), &[&EVE]), is_other);
    // However well known: Eve's program is not Anna's to replace.
    let said = refused(&eve, &signed(clock_2(), &[&ANNA]), is_other);
    assert!(said.starts_with("Clock was signed by somebody unknown ("), "{said}");
    refused(&eve, &signed(clock_2(), &[&ANNA, &BRUNO]), is_other);
    // Whoever signs beside the maker has not become the maker.
    let both = of(&[&ANNA, &EVE]);
    refused(&both, &signed(clock_2(), &[&EVE]), is_other);
    // Another name for the program changes nothing: it goes by its id.
    refused(&anna, &package("clock", "Clock Pro", "2.0.0", &[]), is_other);
}

#[test]
fn a_key_in_the_registry_that_is_none_opens_nothing() {
    let ours = signed(clock_2(), &[&ANNA]);
    for held in ["", "ed25519", "anna", "ed25519 0000", "#17", "#"] {
        let mut fake = with_clock_1();
        fake.set("system/installed/clock/Key", held).unwrap();
        for package in [&clock_2(), &ours] {
            let said = refused(&fake, package, |refusal| {
                *refusal == Refusal::OtherMaker { name: "Clock".into(), maker: None }
            });
            assert_eq!(
                said,
                "Clock was signed, and by whom cannot be read any more. Uninstall Clock first if you want this one"
            );
        }
        // Taking it off is the way out.
        uninstall(&mut fake, "clock", None).unwrap();
        assert!(fake.registry.is_empty());
        put_on(&mut fake, &ours).unwrap();
    }
}

#[test]
fn a_wrong_signature_is_worse_than_none() {
    let fake = Fake::new();
    let good = signed(clock_1(), &[&ANNA, &EVE]);
    let head = read_head(good.len() as u64, reader(&good)).unwrap();
    let files = good.len() - head.bytes as usize;
    // The last byte of either signature, and a key that is another one's.
    for at in [files - 1, files - 96 - 1, files - 96, files - 2 * 96] {
        let mut wrong = good.clone();
        wrong[at] ^= 1;
        let said = refused(&fake, &wrong, |refusal| *refusal == Refusal::WrongSignature);
        assert_eq!(said, "its signature is wrong: it was changed after it was signed, or it is damaged");
    }
    // Whoever changes the program and puts all the sums right has no signature
    // for it.
    let other = package("clock", "Clock", "1.0.0", &[("docs/notes.txt", b"Something else.\n")]);
    let theirs = signed(other, &[&EVE]);
    let mut forged = theirs.clone();
    let head = read_head(theirs.len() as u64, reader(&theirs)).unwrap();
    let place = theirs.len() - head.bytes as usize - 96;
    let hers = read_head(good.len() as u64, reader(&good)).unwrap().signatures[0];
    forged[place..place + 32].copy_from_slice(&hers.key);
    forged[place + 32..place + 96].copy_from_slice(&hers.bytes);
    refused(&fake, &forged, |refusal| *refusal == Refusal::WrongSignature);
}

/// Whatever is changed in a signed package, it is not taken for the package its
/// maker has signed.
#[test]
fn no_byte_of_a_signed_package_can_be_another() {
    let good = signed(package("clock", "Clock", "1.0.0", &[("a.txt", b"some words")]), &[&ANNA]);
    let mut fake = Fake::new();
    let taken = |fake: &mut Fake, package: &[u8]| check(fake, package.len() as u64, reader(package)).is_ok();
    assert!(taken(&mut fake, &good));
    for at in 0..good.len() {
        for change in [0x01, 0x80, 0xff] {
            let mut changed = good.clone();
            changed[at] ^= change;
            assert!(!taken(&mut fake, &changed), "byte {at} changed by {change:#x}");
        }
        assert!(!taken(&mut fake, &good[..at]), "cut after {at} bytes");
    }
    assert!(!taken(&mut fake, &[&good[..], b"!"].concat()));
}

/// The head is the only thing that is signed, so it has to be held against
/// everything else: a head that was signed and lies.
#[test]
fn a_signed_head_that_says_something_else_than_its_files_is_refused() {
    let fake = Fake::new();
    let program = program("clock", "Clock", "1.0.0", true);
    let text = crate::description_text(&description("clock", "Clock", "1.0.0"));
    let lying = |files: &[(&str, u64, crate::Sum)], bytes: &[u8]| {
        let mut head = head(&text, files);
        head.truncate(head.len() - 32);
        head[8..12].copy_from_slice(&SIGNED_FORMAT.to_le_bytes());
        let sum = Sha256::of(&head);
        let signature = crate::sign::sign(&ANNA, crate::Kind::Package, &sum);
        [&head, &sum[..], &crate::sign::block(&[signature]), bytes].concat()
    };
    let size = program.len() as u64;
    let honest = lying(&[("clock.app", size, Sha256::of(&program))], &program);
    assert!(check(&mut fake.clone(), honest.len() as u64, reader(&honest)).is_ok());
    let wrong_sum = lying(&[("clock.app", size, [0; 32])], &program);
    refused(&fake, &wrong_sum, |refusal| matches!(refusal, Refusal::Package(PackError::FileSum { .. })));
    let wrong_size = lying(&[("clock.app", size - 1, Sha256::of(&program))], &program);
    refused(&fake, &wrong_size, |refusal| matches!(refusal, Refusal::Package(PackError::Length { .. })));
    let wrong_place = lying(&[("clock.app", size, Sha256::of(&program)), ("../x", 0, Sha256::of(b""))], &program);
    refused(&fake, &wrong_place, |refusal| matches!(refusal, Refusal::Package(PackError::Name { .. })));
}

// --- What a program has kept ------------------------------------------------------

/// Anna's Clock on a computer of two users, each of whom it has kept something for.
fn with_kept_files(by: &[&[u8; 32]]) -> Fake {
    let mut fake = Fake::new();
    fake.homes = vec!["/Users/anna".into(), "/Users/bruno".into(), "/Users/eve".into()];
    put_on(&mut fake, &signed(clock_1(), by)).unwrap();
    for folder in ["/Users", "/Users/anna", "/Users/anna/AppData", "/Users/bruno", "/Users/bruno/AppData", "/Users/eve"] {
        fake.create_dir(folder).unwrap();
    }
    for home in ["/Users/anna", "/Users/bruno"] {
        fake.create_dir(&format!("{home}/AppData/clock")).unwrap();
        fake.create_dir(&format!("{home}/AppData/clock/more")).unwrap();
        fake.write(&format!("{home}/AppData/clock/more/alarms.txt"), home.as_bytes(), false).unwrap();
    }
    fake
}

/// Where the alarms of the two are.
fn alarms(fake: &Fake) -> Vec<&str> {
    fake.nodes.keys().filter_map(|path| path.strip_suffix("/more/alarms.txt")).collect()
}

const THEIRS: [&str; 2] = ["/users/anna/appdata/clock", "/users/bruno/appdata/clock"];

#[test]
fn what_a_program_has_kept_is_not_for_another_one_with_its_id() {
    let mut before = with_kept_files(&[&ANNA]);
    uninstall(&mut before, "clock", None).unwrap();
    assert_eq!(alarms(&before), THEIRS, "it stays");
    assert_eq!(before.key("system/left/clock"), Some(key_text(&public_key(&ANNA)).as_str()));
    // Of the same maker, also with somebody beside her: it has its files again.
    for by in [&[&ANNA][..], &[&EVE, &ANNA]] {
        let mut fake = before.clone();
        assert!(put_on(&mut fake, &signed(clock_2(), by)).unwrap().knows_its_files);
        assert_eq!(alarms(&fake), THEIRS);
    }
    // Of somebody else, and of nobody: they are put aside for everybody, and whoever installs it is told where.
    for package in [signed(clock_2(), &[&EVE]), clock_2()] {
        let mut fake = before.clone();
        fake.write("/Users/bruno/AppData/clock.old", b"his own", false).unwrap();
        let (head, plan) = check(&mut fake, package.len() as u64, reader(&package)).unwrap();
        assert!(!plan.knows_its_files);
        let aside = install(&mut fake, &head, &plan, reader(&package), |_, _| {}).unwrap();
        assert_eq!(
            aside.iter().map(|aside| (aside.from.as_str(), aside.to.as_str())).collect::<Vec<_>>(),
            [
                ("/Users/anna/AppData/clock", "/Users/anna/AppData/clock.old"),
                ("/Users/bruno/AppData/clock", "/Users/bruno/AppData/clock.old 2"),
            ]
        );
        assert_eq!(alarms(&fake), ["/users/anna/appdata/clock.old", "/users/bruno/appdata/clock.old 2"]);
        assert_eq!(fake.file("/Users/bruno/AppData/clock.old"), Some(&b"his own"[..]));
        // Its next version has what it has kept itself.
        fake.create_dir("/Users/eve/AppData").unwrap();
        fake.create_dir("/Users/eve/AppData/clock").unwrap();
        fake.write("/Users/eve/AppData/clock/hers.txt", b"new", false).unwrap();
        assert!(put_on(&mut fake, &package).unwrap().knows_its_files);
        assert_eq!(fake.file("/Users/eve/AppData/clock/hers.txt"), Some(&b"new"[..]));
    }
}

/// Before there were these notes, or where a program was only started from its file: nobody knows whose the files are.
#[test]
fn files_of_which_nobody_knows_whose_they_are_are_put_aside_too() {
    for by in [&[][..], &[&ANNA]] {
        let mut fake = with_kept_files(by);
        uninstall(&mut fake, "clock", None).unwrap();
        fake.unset("system/left/clock").unwrap();
        put_on(&mut fake, &signed(clock_1(), by)).unwrap();
        assert_eq!(alarms(&fake), ["/users/anna/appdata/clock.old", "/users/bruno/appdata/clock.old"]);
    }
    let mut fake = with_kept_files(&[]);
    uninstall(&mut fake, "clock", None).unwrap();
    assert_eq!(fake.key("system/left/clock"), Some("nobody"));
    // An empty folder is nothing to be put aside, and a file is none.
    let mut fake = Fake::new();
    for folder in ["/Home/AppData", "/Home/AppData/clock"] {
        fake.create_dir(folder).unwrap();
    }
    let (head, plan) = check(&mut fake, clock_1().len() as u64, reader(&clock_1())).unwrap();
    assert_eq!(install(&mut fake, &head, &plan, reader(&clock_1()), |_, _| {}), Ok(Vec::new()));
    uninstall(&mut fake, "clock", None).unwrap();
    assert_eq!(fake.key("system/left/clock"), None);
}

#[test]
fn whoever_takes_a_program_off_can_delete_its_files() {
    let mut fake = with_kept_files(&[&ANNA]);
    // Deeper than any package may be.
    let mut deep = String::from("/Users/anna/AppData/clock/more");
    for _ in 0..3 * MAX_DEPTH {
        deep.push_str("/x");
        fake.create_dir(&deep).unwrap();
    }
    fake.write(&format!("{deep}/y"), b"y", false).unwrap();
    let removed = uninstall(&mut fake, "clock", Some("/Users/anna")).unwrap();
    assert_eq!((removed.left, removed.kept), (None, None));
    assert_eq!(fake.node("/Users/anna/AppData/clock"), None);
    assert_eq!(fake.node("/Users/anna/AppData"), Some(&Node::Folder));
    // His are his, and there is still a note whose they are.
    assert_eq!(alarms(&fake), [THEIRS[1]]);
    assert!(fake.key("system/left/clock").is_some());
    // With the last ones goes the note.
    put_on(&mut fake, &signed(clock_1(), &[&ANNA])).unwrap();
    uninstall(&mut fake, "clock", Some("/Users/bruno")).unwrap();
    assert!(alarms(&fake).is_empty());
    assert!(fake.registry.is_empty());
}

/// One that was not installed and only says that it has the same id does not get them, nor a folder in the home of somebody
/// who has none: at its next start that would be one of them. When the last one was deleted the id is free, for good.
#[test]
fn an_id_is_not_free_as_long_as_somebody_has_files_of_the_program() {
    let mut fake = with_kept_files(&[&ANNA]);
    assert!(!left::has_left(&mut fake, "clock"), "it is installed, and nothing is left of it");
    uninstall(&mut fake, "clock", Some("/Users/anna")).unwrap();
    assert!(left::has_left(&mut fake, "clock"), "Bruno has some");
    assert!(!left::has_left(&mut fake, "clocks"));
    let folder = "/Users/bruno/AppData/clock";
    fake.remove(&format!("{folder}/more/alarms.txt")).unwrap();
    fake.remove(&format!("{folder}/more")).unwrap();
    assert!(left::has_left(&mut fake, "clock"));
    fake.remove(folder).unwrap();
    assert!(!left::has_left(&mut fake, "clock"));
    assert_eq!(fake.key("system/left/clock"), None);
    // The one that has the id now makes a folder, and still has it at its next start.
    fake.create_dir(folder).unwrap();
    assert!(!left::has_left(&mut fake, "clock"));
}

/// A program that still runs can put things into its folder faster than anybody deletes them.
#[test]
fn deleting_files_comes_to_an_end_while_there_are_more_of_them() {
    let mut fake = with_kept_files(&[&ANNA]);
    fake.grows = Some("/Users/anna/AppData/clock".into());
    let removed = uninstall(&mut fake, "clock", Some("/Users/anna")).unwrap();
    assert!(removed.kept.is_some());
    assert_eq!(installed(&mut fake), []);
    assert!(fake.key("system/left/clock").is_some());
}

/// They are where they were, or put aside with the other program there, whenever the power goes.
#[test]
fn files_that_are_put_aside_are_not_lost_on_the_way() {
    let mut before = with_kept_files(&[&ANNA]);
    uninstall(&mut before, "clock", None).unwrap();
    let (undone, done) = cut_at_every_step(&before, &signed(clock_2(), &[&EVE]));
    assert!(undone > 30 && done >= 2, "{undone} undone, {done} done");
    let package = signed(clock_1(), &[&EVE]);
    let mut probe = before.clone();
    put_on(&mut probe, &package).unwrap();
    for change in 0..probe.changes - before.changes {
        let mut fake = before.clone();
        fake.fail_change = Some(before.changes + change);
        let result = put_on(&mut fake, &package);
        whole(&fake, &before, &probe, &format!("change {change} failed ({result:?})"));
    }
}

/// The user looks at the question for as long as they like. If somebody else has
/// changed what is installed by then, nobody has asked whose it is.
#[test]
fn what_is_installed_is_looked_at_once_more_before_it_is_replaced() {
    let package = signed(clock_2(), &[&EVE]);
    let mut fake = Fake::new();
    let (head, plan) = check(&mut fake, package.len() as u64, reader(&package)).unwrap();
    put_on(&mut fake, &signed(clock_1(), &[&ANNA])).unwrap();
    let before = fake.clone();
    let error = install(&mut fake, &head, &plan, reader(&package), |_, _| {}).unwrap_err();
    assert_eq!(error.to_string(), "Another program was installed or taken off meanwhile. Nothing was changed");
    assert_eq!(fake.state(), before.state());
    // The same the other way round: it was hers when it was asked, and it is gone.
    let package = signed(clock_2(), &[&ANNA]);
    let (head, plan) = check(&mut fake, package.len() as u64, reader(&package)).unwrap();
    uninstall(&mut fake, "clock", None).unwrap();
    assert!(matches!(install(&mut fake, &head, &plan, reader(&package), |_, _| {}), Err(InstallError::Undone(_))));
    assert!(fake.registry.is_empty());
}

/// The package is read twice: when it is checked, and when it is installed. The
/// second time it is held against the head from the first.
#[test]
fn another_package_in_the_place_of_the_one_that_was_checked_is_not_installed() {
    let good = signed(clock_1(), &[&ANNA]);
    let other = signed(package("clock", "Clock", "1.0.0", &[("docs/notes.txt", b"The first Version.\n"), ("only-in-1.txt", b"old")]), &[&EVE]);
    assert_eq!(good.len(), other.len());
    let mut fake = Fake::new();
    let (head, plan) = check(&mut fake, good.len() as u64, reader(&good)).unwrap();
    let error = install(&mut fake, &head, &plan, reader(&other), |_, _| {}).unwrap_err();
    assert_eq!(error.to_string(), "The package changed while it was read (docs/notes.txt). Nothing was changed");
    assert!(fake.registry.is_empty());
}

/// What the program in a package says about itself is read apart from its sum. It has to
/// be the same file both times: otherwise a program is judged by what another one says.
#[test]
fn what_is_read_of_a_program_belongs_to_the_file_with_its_sum() {
    let good = program("clock", "Clock", "1.0.0", true);
    let posing = program("chess", "Clock", "1.0.0", true);
    assert_eq!(good.len(), posing.len());
    let package = signed(build(&description("clock", "Clock", "1.0.0"), &[("clock.app", posing.as_slice())]).unwrap(), &[&EVE]);
    let fake = Fake::new();
    let said = refused(&fake, &package, |refusal| matches!(refusal, Refusal::Program(_)));
    assert_eq!(said, "the program in it cannot be used: it says that its id is \"chess\", and the package says \"clock\"");
    // Somebody writes to the file while it is read: at one reading, or from one on,
    // there is the good program in it.
    let place = package.len() - posing.len();
    let mut honest = package.clone();
    honest[place..].copy_from_slice(&good);
    for from in 0..40 {
        for last in [from, usize::MAX] {
            let mut reads = 0;
            let read = |offset, into: &mut [u8]| {
                let now = if (from..=last).contains(&reads) { &honest } else { &package };
                reads += 1;
                reader(now)(offset, into)
            };
            assert!(check(&mut fake.clone(), package.len() as u64, read).is_err(), "the good one from {from} to {last}");
        }
    }
}

#[test]
fn each_byte_that_was_read_twice_is_compared() {
    let parts = [(10, b"abc".to_vec()), (11, b"bcde".to_vec())];
    let file = *b"..........abcde...";
    for at in 0..=file.len() {
        let mut now = file;
        if let Some(byte) = now.get_mut(at) {
            *byte = b'!';
        }
        for length in 1..=file.len() {
            let is_same = now.chunks(length).enumerate().all(|(index, piece)| agrees(&parts, (index * length) as u64, piece));
            assert_eq!(is_same, !(10..15).contains(&at), "byte {at}, read in pieces of {length}");
        }
    }
}

/// The folder was free when the package was checked. By the time the user has answered it
/// may be somebody else's, and an installation that fails there would take it for its own.
#[test]
fn a_folder_that_was_taken_meanwhile_stays_whose_it_is() {
    let ours = clock_1();
    let mut fake = Fake::new();
    let (head, plan) = check(&mut fake, ours.len() as u64, reader(&ours)).unwrap();
    put_on(&mut fake, &package("other-clock", "Clock", "3.0.0", &[])).unwrap();
    let before = fake.clone();
    let error = install(&mut fake, &head, &plan, reader(&ours), |_, _| {}).unwrap_err();
    assert_eq!(error.to_string(), "/Apps/Clock is there already and belongs to something else. Nothing was changed");
    assert_eq!(fake.state(), before.state());
}

/// Another program may have begun an installation meanwhile. Its journal is what undoes it.
#[test]
fn an_installation_that_was_begun_meanwhile_is_left_alone() {
    let ours = clock_1();
    let mut fake = Fake::new();
    let (head, plan) = check(&mut fake, ours.len() as u64, reader(&ours)).unwrap();
    // One that is cut off in the middle of its files.
    let theirs = package("chess", "Chess", "1.0.0", &[("notes.txt", b"words")]);
    let mut done = fake.clone();
    put_on(&mut done, &theirs).unwrap();
    let steps = fake.steps;
    fake.cut = (steps..done.steps).find(|cut| {
        let mut cut_off = fake.clone();
        cut_off.cut = Some(*cut);
        put_on(&mut cut_off, &theirs).is_err() && cut_off.file(&format!("{NEW}/Chess/notes.txt")).is_some()
    });
    put_on(&mut fake, &theirs).unwrap_err();
    fake.cut = None;
    assert!(fake.file(JOURNAL).is_some());
    let nodes = fake.nodes.clone();
    let error = install(&mut fake, &head, &plan, reader(&ours), |_, _| {}).unwrap_err();
    assert_eq!(error.to_string(), "another installation has not ended yet. Nothing was changed");
    assert_eq!(fake.nodes, nodes);
    assert!(matches!(recover(&mut fake), Ok(Recovered::Undone { id, .. }) if id == "chess"));
}

// --- Whose turn it is, and what a start clears away -------------------------------

#[test]
fn one_program_at_a_time_installs() {
    use super::turn::is_at_work;

    let mut fake = Fake::new();
    let all_run = |_: u32| true;
    assert!(!is_at_work(&mut fake, 7, all_run).unwrap());
    assert!(take_turn(&mut fake, 7, all_run).unwrap());
    // Another one has to wait, and knows that somebody is at it.
    assert!(is_at_work(&mut fake, 8, all_run).unwrap());
    assert!(!take_turn(&mut fake, 8, all_run).unwrap());
    // The one that has it is not in its own way.
    assert!(!is_at_work(&mut fake, 7, all_run).unwrap());
    assert!(take_turn(&mut fake, 7, all_run).unwrap());
    give_turn_back(&mut fake).unwrap();
    assert!(take_turn(&mut fake, 8, all_run).unwrap());
    // One that has ended does not keep it.
    let without_8 = |number: u32| number != 8;
    assert!(!is_at_work(&mut fake, 9, without_8).unwrap());
    assert!(take_turn(&mut fake, 9, without_8).unwrap());
    give_turn_back(&mut fake).unwrap();
    assert_eq!(fake.rubbish(), Vec::<String>::new());
    // Installing and putting right do not touch it.
    assert!(take_turn(&mut fake, 7, all_run).unwrap());
    put_on(&mut fake, &clock_1()).unwrap();
    recover(&mut fake).unwrap();
    assert!(is_at_work(&mut fake, 8, all_run).unwrap());
    // Two see at once that a program has ended without giving it back. When the second one
    // clears that away, the first one has the turn already, and keeps it.
    let nodes = fake.nodes.clone();
    assert!(!turn::clear_the_way(&mut fake, 8, all_run).unwrap());
    assert_eq!(fake.nodes, nodes);
    // What is no number is nobody.
    fake.write(turn::TURN, b"somebody", false).unwrap();
    assert!(!is_at_work(&mut fake, 8, all_run).unwrap());
    assert!(take_turn(&mut fake, 8, all_run).unwrap());
    give_turn_back(&mut fake).unwrap();
    // Without room for the number there is no turn, and nothing is left of the attempt.
    let free = core::mem::take(&mut fake.free);
    take_turn(&mut fake, 9, all_run).expect_err("the volume is full");
    assert_eq!(fake.rubbish(), Vec::<String>::new());
    fake.free = free;
    assert!(take_turn(&mut fake, 9, all_run).unwrap());
}

#[test]
fn a_start_takes_away_what_a_download_has_left() {
    let mut fake = with_clock_1();
    assert!(!tidy(&mut fake).unwrap());
    let before = fake.state();
    fake.create_dir(DOWNLOAD).unwrap();
    for file in ["words-1.0.0.duff", "dictionary-1.0.0.duff.part", "dictionary-1.0.0.duff.part.txt"] {
        fake.write(&format!("{DOWNLOAD}/{file}"), b"some of it", false).unwrap();
    }
    assert!(take_turn(&mut fake, 7, |_| true).unwrap());
    // One that was cut off while it took the turn.
    fake.write(&format!("{WORK}/at work 8.txt"), b"8", false).unwrap();
    // What was cut off is taken away by the start after.
    let steps = {
        let mut probe = fake.clone();
        assert!(tidy(&mut probe).unwrap());
        probe.steps - fake.steps
    };
    for cut in 0..steps {
        let mut stopped = fake.clone();
        stopped.cut = Some(fake.steps + cut);
        tidy(&mut stopped).expect_err("it was cut off");
        stopped.cut = None;
        tidy(&mut stopped).unwrap();
        assert_eq!(stopped.rubbish(), Vec::<String>::new());
        assert_eq!(stopped.state(), before);
    }
}
