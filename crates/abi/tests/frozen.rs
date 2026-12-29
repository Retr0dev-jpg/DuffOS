//! Keeps the promise the contract makes: *a program that ran on DuffOS 0.7
//! runs on every later one*.
//!
//! For every version of the contract there is a text file here,
//! `contract-<version>.txt`: what a program that was built against this
//! version may count on. The tables of the crate ([`duffos_abi::contract`])
//! are held against all of them, and the crate against its tables, so that
//! nothing changes its meaning, and nothing is added without saying since
//! when.
//!
//! When a test here says that a file and the contract differ, the contract
//! has broken the promise and is what has to be put right. The files are
//! never edited.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use duffos_abi::contract::{CALLS, Call, FAILURES, LAST_CALL, LIMITS, NO_CALLS, NUMBERS, RECORDS};
use duffos_abi::{ABI_OLDEST, ABI_VERSION, Error, note};

/// What stands at the top of a file for people who open it.
const HEADING: &str = "\
# What a program that was built against version {version} of the contract may count
# on, for as long as there is DuffOS. crates/abi/tests/frozen.rs holds the
# contract against this file. It was written when the version was released
# and is never edited: if it and the contract differ, the contract is wrong.
#
#   note <name>                               the name of the note of a program
#   call <number> <name>
#   no-call <number>                          is answered with BadCall
#   error <code> <name>
#   number <value> <name>
#   limit <value> <name>                      may be raised, never lowered
#   record <bytes> <name>                     a structure, and its fields:
#   field <offset> <bytes> <record>.<name> <type>
";

/// A name or a type as the tables have it from the compiler, without the
/// blanks: where it puts those is its own matter.
fn plain(text: &str) -> String {
    text.replace(char::is_whitespace, "").trim_start_matches("crate::").to_string()
}

/// Everything the contract holds since `version` or longer, one thing on
/// each line.
fn contract_of(version: u32) -> Vec<String> {
    let mut lines = vec![format!("note {}", note::NAME.escape_ascii())];
    lines.extend(CALLS.iter().filter(|call| call.since <= version).map(|call| format!("call {} {}", call.number, call.name)));
    lines.extend(NO_CALLS.iter().map(|number| format!("no-call {number}")));
    lines.extend(
        FAILURES.iter().filter(|error| error.since <= version).map(|error| format!("error {} {}", error.code, error.name)),
    );
    lines.extend(
        NUMBERS
            .iter()
            .filter(|number| number.since <= version)
            .map(|number| format!("number {:#x} {}", number.value, plain(number.name))),
    );
    lines.extend(
        LIMITS
            .iter()
            .filter(|limit| limit.since <= version)
            .map(|limit| format!("limit {} {}", limit.value, plain(limit.name))),
    );
    for record in RECORDS.iter().filter(|record| record.since <= version) {
        lines.push(format!("record {} {}", record.bytes, record.name));
        lines.extend(record.fields.iter().map(|field| {
            format!("field {} {} {}.{} {}", field.offset, field.bytes, record.name, field.name, plain(field.kind))
        }));
    }
    lines
}

/// The value and the name in the line of a limit.
fn limit(line: &str) -> Option<(u64, &str)> {
    let (value, name) = line.strip_prefix("limit ")?.split_once(' ')?;
    Some((value.parse().ok()?, name))
}

/// In what the contract, line by line as [`contract_of`] gives it, differs
/// from what the file of a version says.
fn broken(frozen: &str, now: &[String]) -> Vec<String> {
    let frozen: BTreeSet<&str> =
        frozen.lines().map(str::trim_end).filter(|line| !line.is_empty() && !line.starts_with('#')).collect();
    let now: BTreeSet<&str> = now.iter().map(String::as_str).collect();
    // A limit that is higher than it was is as good as the old one.
    let kept = |line: &str| {
        now.contains(line)
            || limit(line).is_some_and(|(least, name)| {
                now.iter().filter_map(|line| limit(line)).any(|(value, other)| other == name && value >= least)
            })
    };
    let known = |line: &str| {
        frozen.contains(line)
            || limit(line).is_some_and(|(_, name)| frozen.iter().filter_map(|line| limit(line)).any(|(_, other)| other == name))
    };
    let gone = frozen.iter().filter(|line| !kept(line)).map(|line| format!("the contract no longer says \"{line}\""));
    let new = now.iter().filter(|line| !known(line)).map(|line| format!("the file does not know \"{line}\""));
    gone.chain(new).collect()
}

/// The file of a version.
fn file_of(version: u32) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join(format!("contract-{version}.txt"))
}

#[test]
fn every_version_of_the_contract_is_kept() {
    const { assert!(1 <= ABI_OLDEST && ABI_OLDEST <= ABI_VERSION) };
    for version in ABI_OLDEST..=ABI_VERSION {
        let file = file_of(version);
        let now = contract_of(version);
        let Ok(frozen) = fs::read_to_string(&file) else {
            // A version that has just been released: its file is written
            // where the build leaves its things, for somebody to look at.
            let written = Path::new(env!("CARGO_TARGET_TMPDIR")).join(file.file_name().unwrap());
            let heading = HEADING.replace("{version}", &version.to_string());
            fs::write(&written, format!("{heading}\n{}\n", now.join("\n"))).unwrap();
            panic!(
                "there is no {}. If version {version} of the contract is being released, look through {} and put it there.",
                file.display(),
                written.display()
            );
        };
        let broken = broken(&frozen, &now);
        assert!(
            broken.is_empty(),
            "programs that were built against version {version} of the contract would break ({}):\n{}",
            file.display(),
            broken.join("\n")
        );
    }
    let next = file_of(ABI_VERSION + 1);
    assert!(!next.exists(), "there is a {}, and the contract is at version {ABI_VERSION}", next.display());
}

#[test]
fn whatever_changes_is_noticed() {
    let now = contract_of(ABI_VERSION);
    let frozen = now.join("\n");
    assert_eq!(broken(&frozen, &now), Vec::<String>::new());
    assert_eq!(broken(&format!("# words\n\n{frozen}\n"), &now), Vec::<String>::new());

    // One line of each kind says something else than it did.
    for (was, is) in [
        ("note DuffOS\\x00", "note Duff\\x00"),
        ("call 19 FS_READ", "call 19 FS_WRITE"),
        ("no-call 47", "no-call 46"),
        ("error 8 TimedOut", "error 9 TimedOut"),
        ("number 0x2 window::CURSOR", "number 0x3 window::CURSOR"),
        ("record 48 StartInfo", "record 56 StartInfo"),
        ("field 4 4 ExitInfo.code i32", "field 4 4 ExitInfo.code u32"),
        ("field 8 8 StartInfo.flags u64", "field 12 8 StartInfo.flags u64"),
    ] {
        assert!(now.iter().any(|line| line == was), "{was:?} is no line of the contract");
        let changed: Vec<String> = now.iter().map(|line| if line == was { is.to_string() } else { line.clone() }).collect();
        assert_eq!(
            broken(&frozen, &changed),
            [format!("the contract no longer says \"{was}\""), format!("the file does not know \"{is}\"")]
        );
        // And one that is taken away, or was never told.
        let fewer: Vec<String> = now.iter().filter(|line| *line != was).cloned().collect();
        assert_eq!(broken(&frozen, &fewer), [format!("the contract no longer says \"{was}\"")]);
        assert_eq!(broken(&fewer.join("\n"), &now), [format!("the file does not know \"{was}\"")]);
    }

    // A limit may be raised and not lowered.
    const LIMIT: usize = duffos_abi::net::MAX_SOCKETS;
    let was = format!("limit {LIMIT} net::MAX_SOCKETS");
    let with = |value: usize| -> Vec<String> {
        let other = format!("limit {value} net::MAX_SOCKETS");
        now.iter().map(|line| if *line == was { other.clone() } else { line.clone() }).collect()
    };
    assert_eq!(broken(&frozen, &with(LIMIT * 2)), Vec::<String>::new());
    assert_eq!(broken(&frozen, &with(LIMIT - 1)), [format!("the contract no longer says \"{was}\"")]);
}

#[test]
fn no_number_has_two_meanings_and_no_name_two_numbers() {
    fn all_differ<T: Ord + std::fmt::Debug>(what: &str, values: impl Iterator<Item = T>) {
        let mut seen = BTreeSet::new();
        for value in values {
            let words = format!("{value:?}");
            assert!(seen.insert(value), "two {what}: {words}");
        }
    }
    all_differ("calls with one number", CALLS.iter().map(|call| call.number).chain(NO_CALLS.iter().copied()));
    all_differ("calls with one name", CALLS.iter().map(|call| call.name));
    all_differ("errors with one code", FAILURES.iter().map(|error| error.code));
    all_differ("errors with one name", FAILURES.iter().map(|error| error.name));
    all_differ("numbers with one name", NUMBERS.iter().chain(LIMITS).map(|number| number.name));
    all_differ("structures with one name", RECORDS.iter().map(|record| record.name));
}

/// How the names of numbers begin that a program puts into the same place, so
/// that each of them has to differ from the others. A name belongs to the
/// longest one it begins with.
const FAMILIES: [&str; 45] = [
    "START_", "WRITE_", "SPAWN_", "ended::", "window::", "window::CLOSE_", "window::OPEN_", "event::", "clipboard::",
    "task::", "log::", "power::", "net::state::", "net::CLOCK_", "test::", "test::PANIC_", "test::REPORT_PLACE_",
    "test::FIRMWARE_", "test::GATE_", "test::PROCESSORS_", "notify::", "disk::", "disk::BUS_", "boot::",
    "boot::SECURE_BOOT_", "boot::NEXT_",
    "energy::", "energy::BATTERY_", "energy::CHARGE_", "energy::SPEED_", "power_control::", "pick::", "start::",
    "usb::", "usb::SPEED_", "usb::PACKET_",
    "bluetooth::", "bluetooth::ADAPTER_", "bluetooth::PAIRING_", "bluetooth::KIND_", "bluetooth::DEVICE_", "bluetooth::WHY_",
    "library::tls::", "library::tls::TRUST_", "library::tls::TROUBLE_",
];

/// Two numbers of one family with the same value.
fn alike<'a>(numbers: &[(&'a str, u64)]) -> Vec<(&'a str, &'a str)> {
    let family = |name: &str| FAMILIES.iter().filter(|start| name.starts_with(**start)).max_by_key(|start| start.len());
    let mut found = Vec::new();
    for (index, (name, value)) in numbers.iter().enumerate() {
        let Some(family_of_it) = family(name) else {
            continue;
        };
        for (other, _) in numbers[..index].iter().filter(|(other, same)| same == value && family(other) == Some(family_of_it)) {
            found.push((*other, *name));
        }
    }
    found
}

#[test]
fn numbers_that_stand_in_one_place_differ() {
    let numbers: Vec<(String, u64)> = NUMBERS.iter().map(|number| (plain(number.name), number.value)).collect();
    let numbers: Vec<(&str, u64)> = numbers.iter().map(|(name, value)| (name.as_str(), *value)).collect();
    assert_eq!(alike(&numbers), []);
    for start in FAMILIES {
        assert!(numbers.iter().any(|(name, _)| name.starts_with(start)), "nothing begins with {start} any more");
    }
    // What two people add without knowing of each other is found, and what
    // stands in different places may be the same.
    let mut more = numbers.clone();
    more.extend([("window::ONE", 100), ("window::OTHER", 100), ("window::CLOSE_LATER", 5), ("power::LATER", 2)]);
    assert_eq!(alike(&more), [("window::ONE", "window::OTHER"), ("power::POWER_OFF", "power::LATER")]);
}

/// Something that names the next version is planned. Its number is given out,
/// so that it is not given to anything else, but it is not promised yet: it
/// may still move or change, and it may not be built. No file holds it, and
/// the kernel need not answer it, until [`ABI_VERSION`] is raised. From then
/// on the tests here ask for both, and what is not built has to be moved to
/// the version after that. Nothing can be planned further ahead than one
/// version.
#[test]
fn what_is_added_names_this_version_or_the_next() {
    let since = CALLS
        .iter()
        .map(|call| (call.name, call.since))
        .chain(FAILURES.iter().map(|error| (error.name, error.since)))
        .chain(NUMBERS.iter().chain(LIMITS).map(|number| (number.name, number.since)))
        .chain(RECORDS.iter().map(|record| (record.name, record.since)));
    for (name, since) in since {
        assert!(
            (1..=ABI_VERSION + 1).contains(&since),
            "{name} is there since version {since}, and the contract is at version {ABI_VERSION}"
        );
    }
}

#[test]
fn the_fields_of_a_structure_follow_each_other_without_gaps() {
    for record in RECORDS {
        let mut end = 0;
        for field in record.fields {
            assert_eq!(field.offset, end, "{}.{}", record.name, field.name);
            end += field.bytes;
        }
        assert_eq!(end, record.bytes, "{}", record.name);
    }
}

/// Addresses the kernel chooses and tells the program: it may choose others.
const CHOSEN_BY_THE_KERNEL: [&str; 2] = ["layout::HEAP_BASE", "layout::STACK_TOP"];
/// Versions of the contract itself; the name of the note, which has a line of
/// its own in the files; and words that only the programs of the system
/// compare, which are built with it.
const APART: [&str; 4] = ["ABI_VERSION", "ABI_OLDEST", "note::NAME", "user::NEEDS_ADMINISTRATOR"];

/// The names of what source files of the contract define, with the modules
/// they are in: its constants, without those that belong to a type, and the
/// structures that cross the border. A file is named by its path from
/// `src` on.
fn defined_in(files: &[(PathBuf, String)]) -> (Vec<String>, Vec<String>) {
    // What is in a file of its own that is not public itself is shown by the
    // module around it (`mod files; pub use files::*;`), under its name there.
    let public: BTreeSet<&str> = files
        .iter()
        .flat_map(|(_, source)| source.lines())
        .filter_map(|line| line.trim().strip_prefix("pub mod ")?.strip_suffix(';'))
        .collect();
    let (mut constants, mut records) = (Vec::new(), Vec::new());
    for (path, source) in files {
        let path = path.with_extension("");
        let module = path.iter().map(|name| name.to_str().unwrap()).filter(|name| public.contains(name));
        // The blocks around a line: modules by their names, others without one.
        let mut around: Vec<Option<&str>> = module.map(Some).collect();
        let outside = around.len();
        for line in source.lines().take_while(|line| *line != "#[cfg(test)]").map(str::trim) {
            if line.starts_with("//") {
                continue;
            }
            if line.starts_with('}') {
                around.pop();
            }
            if let Some(name) = line.strip_prefix("unsafe impl Plain for ") {
                records.push(name.trim_end_matches(['{', '}', ' ']).to_string());
            } else if let Some((name, _)) = line.strip_prefix("pub const ").and_then(|rest| rest.split_once(':'))
                // Not a function, which has more words in front of its first colon.
                && name.chars().all(|character| character.is_alphanumeric() || character == '_')
                && let Some(modules) = around.iter().copied().collect::<Option<Vec<&str>>>()
            {
                constants.push(modules.into_iter().chain([name]).collect::<Vec<&str>>().join("::"));
            }
            if line.ends_with('{') {
                around.push(line.strip_prefix("pub mod ").map(|rest| rest.trim_end_matches(" {")));
            }
        }
        assert_eq!(around.len(), outside, "the blocks of {} were not told apart", path.display());
    }
    (constants, records)
}

#[test]
fn what_is_defined_is_found_in_whichever_file_it_is() {
    let lib = "\
pub mod call;
pub mod net;
mod files;
mod records;

pub use files::*;

/// A time limit that never runs out.
pub const FOREVER: u64 = u64::MAX;

/// What [`call::WINDOW_SET`] can tell the system.
pub mod window {
    pub const CURSOR: u64 = 2;
}
";
    let files = "\
#[repr(C)]
pub struct DirEntry {
    pub size: u64,
}
pub const ENTRY_FOLDER: u32 = 1 << 0;
impl DirEntry {
    pub const HEADER: usize = 24;
    pub const fn record_len(name_len: usize) -> usize {
        name_len
    }
}
pub const fn from_bytes<T: Plain>(bytes: &[u8]) -> Option<T> {
    None
}
// SAFETY: as above.
unsafe impl Plain for DirEntry {}

#[cfg(test)]
mod tests {
    pub const NOT_THIS_ONE: u32 = 1;
}
";
    let (constants, records) = defined_in(
        &[
            ("lib.rs", lib),
            ("call.rs", "/// `(code)`\npub const EXIT: u64 = 0;\npub const A_LONG_NAME:\n    u64 = 1;\n"),
            ("files.rs", files),
            ("net/mod.rs", "pub mod state;\npub const TCP: u64 = 1;\n"),
            ("net/state.rs", "pub const IDLE: u8 = 0;\n"),
            ("records/net.rs", "unsafe impl Plain for Endpoint {\n}\n"),
        ]
        .map(|(path, source)| (PathBuf::from(path), source.to_string())),
    );
    assert_eq!(
        constants,
        [
            "FOREVER", "window::CURSOR", "call::EXIT", "call::A_LONG_NAME", "ENTRY_FOLDER", "net::TCP",
            "net::state::IDLE",
        ]
    );
    assert_eq!(records, ["DirEntry", "Endpoint"]);
}

/// Every source file at and below a folder: its path and what is in it.
fn sources(folder: &Path) -> Vec<(PathBuf, String)> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(sources(&path));
        } else if path.extension().is_some_and(|ending| ending == "rs") {
            let source = fs::read_to_string(&path).unwrap();
            found.push((path, source));
        }
    }
    found
}

/// The source files of the contract, by their paths from `src` on, without
/// the one with its tables.
fn sources_of_the_contract() -> Vec<(PathBuf, String)> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut sources = sources(&folder);
    for (path, _) in &mut sources {
        *path = path.strip_prefix(&folder).unwrap().to_path_buf();
    }
    sources.retain(|(path, _)| path != Path::new("contract.rs"));
    sources
}

#[test]
fn everything_the_contract_defines_is_in_its_tables() {
    let (constants, records) = defined_in(&sources_of_the_contract());
    assert!(constants.len() > 150 && records.len() >= 15, "{} constants, {} structures", constants.len(), records.len());

    let missing = "is not in the tables of crates/abi/src/contract.rs, which say since when it is there";
    for name in &constants {
        let known = match name.strip_prefix("call::") {
            Some(name) => CALLS.iter().any(|call| call.name == name),
            None => {
                NUMBERS.iter().chain(LIMITS).any(|number| plain(number.name) == *name)
                    || CHOSEN_BY_THE_KERNEL.contains(&name.as_str())
                    || APART.contains(&name.as_str())
            }
        };
        assert!(known, "{name} {missing}");
    }
    for name in &records {
        assert!(RECORDS.iter().any(|record| record.name == name), "{name} {missing}");
    }
}

#[test]
fn every_error_is_in_the_table_and_read_from_its_code() {
    // The errors as they are written down: a name, its code, a comma.
    let sources = sources_of_the_contract();
    let (_, errors) = sources.iter().find_map(|(_, source)| source.split_once("pub enum Error {")).unwrap();
    let (errors, _) = errors.split_once("\n}").unwrap();
    let mut count = 0;
    for name in errors.lines().filter_map(|line| line.trim().split_once(" = ")).map(|(name, _)| name) {
        if name.chars().all(char::is_alphanumeric) {
            count += 1;
            assert!(FAILURES.iter().any(|error| error.name == name), "Error::{name} is not in the tables of the contract");
        }
    }
    assert_eq!(count, FAILURES.len());
    for error in FAILURES {
        assert_eq!(format!("{:?}", Error::from_code(error.code)), error.name, "code {}", error.code);
    }
}

/// The file each group of sixteen numbers is answered in, as `dispatch` in
/// `kernel/src/user/syscall/mod.rs` says it, line by line:
/// `1 => files::call(...)` is `files`, and `9 => not_built()` is none yet.
fn groups_of(dispatch: &str) -> BTreeMap<u64, Option<&str>> {
    let lines = dispatch.lines().filter_map(|line| line.trim().split_once(" => "));
    lines
        .filter_map(|(group, answer)| Some((group.parse().ok()?, answer.split_once("::call(").map(|(file, _)| file))))
        .collect()
}

/// The calls that do not reach the place where the kernel answers them. A
/// call is answered where a source file has `call::NAME =>`, and that has to
/// be the file of its group, or one in a folder of that name: `dispatch`
/// looks at the number and goes nowhere else. For a call that is planned it
/// is no fault that there is no answer, but one that nobody can get is.
/// `files` are the source files, by their paths from `kernel/src/user/syscall`
/// on.
fn out_of_reach(calls: &[Call], groups: &BTreeMap<u64, Option<&str>>, files: &[(PathBuf, String)]) -> Vec<String> {
    let mut found = Vec::new();
    for call in calls {
        let Some(file) = groups.get(&(call.number / 16)) else {
            found.push(format!("{} ({}): dispatch does not know its group", call.name, call.number));
            continue;
        };
        let arm = format!("call::{} =>", call.name);
        let places: Vec<&Path> =
            files.iter().filter(|(_, source)| source.contains(&arm)).map(|(path, _)| path.as_path()).collect();
        let reached = |path: &&Path| file.is_some_and(|file| path.with_extension("").starts_with(file));
        if places.iter().any(reached) {
            continue;
        }
        if let Some(place) = places.first() {
            let place = place.display();
            found.push(format!("{} ({}): dispatch does not go to {place}, where \"{arm}\" is", call.name, call.number));
        } else if call.since <= ABI_VERSION {
            found.push(format!("{} ({}): nothing has \"{arm}\"", call.name, call.number));
        }
    }
    found
}

#[test]
fn the_kernel_answers_every_call_that_was_released() {
    let user = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../kernel/src/user");
    let folder = user.join("syscall");
    let mut files = sources(&user);
    for (path, _) in &mut files {
        // What is beside the folder keeps its whole path, which is that of no
        // group.
        if let Ok(inside) = path.strip_prefix(&folder) {
            *path = inside.to_path_buf();
        }
    }
    let dispatch = fs::read_to_string(folder.join("mod.rs")).unwrap();
    let found = out_of_reach(CALLS, &groups_of(&dispatch), &files);
    assert!(found.is_empty(), "these calls get no answer from the kernel:\n{}", found.join("\n"));
}

#[test]
fn no_call_has_a_number_behind_the_last_one() {
    // The kernel looks at no higher number.
    assert_eq!(CALLS.iter().map(|call| call.number).max(), Some(LAST_CALL));
}

#[test]
fn an_answer_that_no_call_reaches_is_noticed() {
    let dispatch = "\
    match number >> 4 {
        // 0: the end, the output.
        0 => basic::call(process, number, a),
        // 16: files.
        1 => files::call(process, number, a),
        // 32: threads.
        2 => not_built(),
        _ => Err(Error::BadCall).into(),
    }
";
    let groups = groups_of(dispatch);
    assert_eq!(groups, BTreeMap::from([(0, Some("basic")), (1, Some("files")), (2, None)]));

    let call = |number, name, since| Call { number, name, since };
    let released = [call(0, "EXIT", ABI_VERSION), call(16, "FS_READ", ABI_VERSION), call(17, "FS_LIST", ABI_VERSION)];
    let planned = [call(32, "THREAD_START", ABI_VERSION + 1)];
    let files = |sources: &[(&str, &str)]| -> Vec<(PathBuf, String)> {
        sources.iter().map(|(path, source)| (PathBuf::from(path), source.to_string())).collect()
    };
    let basic = ("basic.rs", "call::EXIT => return Outcome::Exit(a[0] as i32),");
    let right = files(&[basic, ("files.rs", "call::FS_READ => read(),"), ("files/list.rs", "call::FS_LIST => list(),")]);
    assert_eq!(out_of_reach(&released, &groups, &right), Vec::<String>::new());
    assert_eq!(out_of_reach(&planned, &groups, &right), Vec::<String>::new());

    // In the file of another group, in none of them, and nowhere.
    let wrong = files(&[
        (basic.0, "call::EXIT => return Outcome::Exit(a[0] as i32),\ncall::FS_READ => read(),"),
        ("/kernel/src/user/files.rs", "call::FS_LIST => list(),"),
    ]);
    assert_eq!(
        out_of_reach(&released, &groups, &wrong),
        [
            "FS_READ (16): dispatch does not go to basic.rs, where \"call::FS_READ =>\" is",
            "FS_LIST (17): dispatch does not go to /kernel/src/user/files.rs, where \"call::FS_LIST =>\" is",
        ]
    );
    assert_eq!(out_of_reach(&released, &groups, &files(&[basic])).len(), 2);

    // One that was built, with a file, and `dispatch` was not told.
    let forgotten = files(&[("threads.rs", "call::THREAD_START => start(),")]);
    assert_eq!(
        out_of_reach(&planned, &groups, &forgotten),
        ["THREAD_START (32): dispatch does not go to threads.rs, where \"call::THREAD_START =>\" is"]
    );
    // A number in a group that is not there.
    let beyond = [call(48, "REGISTRY_READ", ABI_VERSION + 1)];
    assert_eq!(out_of_reach(&beyond, &groups, &right), ["REGISTRY_READ (48): dispatch does not know its group"]);
}
