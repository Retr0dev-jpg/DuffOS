//! The programs of DuffOS: built from their own folder and put on the
//! volume.
//!
//! The programs are not in this repository. They are a Cargo workspace of
//! their own, by default the folder `DuffOS Apps` next to this one; the
//! option `--apps <folder>` or the variable `DUFFOS_APPS` names another
//! place. The file `programs.txt` in that folder lists its programs, and for
//! each that is part of the image where it goes on the volume. A path that
//! ends with `.duff` stands for the package of the program: the program's
//! file and what lies in the folder `files` beside its sources, packed the
//! way the Installer reads it. The word `float` between the two says that the
//! program calculates with floating-point numbers and is built for the Rust
//! target that uses the registers for them. What goes to
//! `/System/Libraries` is no program but a library that programs share.
//!
//! The programs are built once, in release mode, for every kind of image:
//! they have no test features. What a test kernel wants from a program it
//! tells it when it starts it.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use duffos_exe::{Image, LIBRARY_ENDING, LIBRARY_FOLDER, Manifest, Places, Program as Parts};
use duffos_gfx::icons::{Drawing, Icon};
use duffos_guard::asks::{Asks, Word};
use duffos_guard::reach::Reaches;
use duffos_licences::{Parts as Licences, Workspace};
use duffos_pack::host::Made;
use duffos_pack::published;
use duffos_registry::programs as known;

use crate::script::PartOfPort;
use crate::{Paths, Result, languages};

/// The Rust target the programs are built for.
const TARGET_PLAIN: &str = "x86_64-unknown-none";
/// The one for programs that calculate with floating-point numbers. Nothing
/// of Linux gets into them: `.cargo/config.toml` in the folder of the programs
/// says why it is this target.
const TARGET_FLOAT: &str = "x86_64-unknown-linux-musl";
/// The word in the list that makes the difference.
const FLOAT: &str = "float";
/// The variable of the environment that names the folder of the programs.
pub const FOLDER_VARIABLE: &str = "DUFFOS_APPS";
/// The folder of the programs, next to the repository, if nothing else is
/// named.
pub const FOLDER_NAME: &str = "DuffOS Apps";
/// The file in that folder that lists the programs.
const LIST_FILE: &str = "programs.txt";
/// The folder beside the sources of a program whose files go into its
/// package with it.
pub const PACKED_FOLDER: &str = "files";
/// The program the kernel carries a copy of inside its own file, by its
/// path on the volume: the one that has to start when the volume cannot be
/// read.
pub const CARRIED_BY_THE_KERNEL: &str = "/System/Apps/prompt.app";
/// The variable of the environment that tells the build of the kernel
/// where the file of that program is.
pub const CARRIED_VARIABLE: &str = "DUFFOS_RESCUE_PROMPT";
/// The file with that copy, in the folder of what is built.
const CARRIED_COPY: &str = "rescue-prompt.app";
/// The variable of the environment that tells the build of the kernel where the sums are of
/// the programs that the user is not asked about: those that come with the system.
pub const VOUCHED_VARIABLE: &str = "DUFFOS_VOUCHED";
/// The file with them, in the folder of what is built.
const VOUCHED_SUMS: &str = "vouched-programs";
/// The folder of the programs that belong to the system itself.
const SYSTEM_PROGRAMS: &str = "/System/Apps/";

/// A program that was built and goes on the volume: as the file the
/// system starts, or as a package the Installer installs. Or a library, which is there for
/// other programs.
pub struct Program {
    /// The name of its package in the workspace of the programs.
    pub package: String,
    /// The Rust target it was built for.
    target: &'static str,
    /// What goes on the volume, on the build machine: its executable, or
    /// the package made of it.
    pub file: PathBuf,
    /// Where it goes on the volume, as folders and a file name.
    pub volume_path: Vec<String>,
    /// The id of the program in a package, which brings its texts itself.
    pub packed: Option<String>,
}

impl Program {
    /// Whether the program goes to this path on the volume, which begins
    /// with "/". Capital and small letters are the same there.
    pub fn is_at(&self, path: &str) -> bool {
        let mut names = path.split('/').filter(|name| !name.is_empty());
        self.volume_path.iter().all(|name| names.next().is_some_and(|other| other.eq_ignore_ascii_case(name)))
            && names.next().is_none()
    }
}

/// One line of the list: a package and where its program goes on the
/// volume, as folders and a file name; nothing if the program is not part
/// of the image.
#[derive(Debug, PartialEq, Eq)]
struct Listed {
    package: String,
    /// Whether it calculates with floating-point numbers.
    float: bool,
    volume_path: Vec<String>,
}

impl Listed {
    /// The Rust target the program is built for.
    fn target(&self) -> &'static str {
        if self.float { TARGET_FLOAT } else { TARGET_PLAIN }
    }

    /// Whether it goes on the volume as a package.
    fn is_packed(&self) -> bool {
        self.volume_path.last().is_some_and(|name| is_package(name))
    }
}

/// Takes the path of a file on the volume apart: the folders and the name of
/// the file. The error says what a path has to be.
pub fn names_in(path: &str) -> std::result::Result<Vec<String>, &'static str> {
    let names: Vec<String> = path.split('/').filter(|name| !name.is_empty()).map(String::from).collect();
    if !path.starts_with('/') || names.is_empty() || path.ends_with('/') {
        return Err("the path on the volume begins with \"/\" and ends with the name of a file");
    }
    if names.iter().any(|name| name == "." || name == ".." || name.contains('\\')) {
        return Err("the path on the volume names folders and a file, nothing else");
    }
    Ok(names)
}

/// Reads the list of the programs: on each line the name of a package, the
/// word `float` if it calculates with floating-point numbers, and, if its
/// program is part of the image, the path of its file on the volume. Lines
/// that are empty or begin with `#` say nothing.
fn parse_list(text: &str) -> Result<Vec<Listed>> {
    let mut listed: Vec<Listed> = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let wrong = |what: &str| format!("{LIST_FILE}, line {}: {what}", index + 1);
        let (package, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim_start();
        let (word, behind) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        let float = word == FLOAT;
        let path = if float { behind.trim() } else { rest };
        let volume_path = if path.is_empty() { Vec::new() } else { names_in(path).map_err(wrong)? };
        if listed.iter().any(|other| other.package == package) {
            return Err(wrong("this package is listed twice").into());
        }
        let same_place = |other: &Listed| {
            !volume_path.is_empty()
                && other.volume_path.len() == volume_path.len()
                && other.volume_path.iter().zip(&volume_path).all(|(a, b)| a.eq_ignore_ascii_case(b))
        };
        if listed.iter().any(same_place) {
            return Err(wrong("two programs would be the same file on the volume").into());
        }
        listed.push(Listed {
            package: package.to_string(),
            float,
            volume_path,
        });
    }
    Ok(listed)
}

/// Holds what the note of a program says against what the system needs of
/// it: a picture that can be shown, permissions and servers that there can be, and, for a program of the system
/// itself, the same id, name, picture and number of windows as the system
/// has written down for when the file cannot be read. `path` is where the
/// program goes on the volume.
fn check_note(manifest: &Manifest<'_>, path: &str) -> std::result::Result<(), String> {
    let icon = manifest.get("icon").unwrap_or("").trim();
    if !icon.is_empty() && Icon::from_name(icon).is_none() {
        Drawing::parse(icon).map_err(|error| {
            format!("its note asks for a picture (icon) that is not the name of one, and as a drawing it cannot be read: {error}")
        })?;
    }
    // A system that runs gives nothing for a word that it does not know, without saying so.
    let asks = Asks::parse(manifest.get("asks").unwrap_or("")).map_err(|error| format!("its note says wrong what it asks for: {error}"))?;
    if let Some(servers) = manifest.get("reaches") {
        if !asks.has(Word::Network) {
            return Err("its note names servers (reaches) and does not ask for the network (asks: \"network\")".into());
        }
        Reaches::parse(servers).map_err(|error| format!("its note says wrong which servers it reaches: {error}"))?;
    }
    let Some(system) = known::SYSTEM.iter().find(|system| system.file.eq_ignore_ascii_case(path)) else {
        return Ok(());
    };
    let single = manifest.get("single").is_some_and(|single| single.eq_ignore_ascii_case("yes"));
    let yes_or_no = |yes: bool| if yes { "yes" } else { "no" };
    for (key, says, wanted) in [
        ("id", manifest.get("id").unwrap_or(""), system.id),
        ("name", manifest.name().unwrap_or(""), system.name),
        ("icon", icon, system.icon),
        ("single", yes_or_no(single), yes_or_no(system.single)),
    ] {
        if says != wanted {
            return Err(format!(
                "it is a program of the system, and its note does not say what the system says of it: \
                 {key} is \"{says}\" in the note and \"{wanted}\" in the list of the system (crates/registry/src/programs.rs)"
            ));
        }
    }
    Ok(())
}

/// Holds a program against what the system does with it when it starts: it can
/// run at any address, and what its linker has left to be done is nothing but
/// to put the addresses in its data right. One that needs more fails here, and
/// not when somebody starts it.
fn check_places(file: &[u8], mut program: Parts) -> std::result::Result<(), String> {
    let mut file = file.to_vec();
    if !program.is_movable() {
        return Err(
            "it is linked to a fixed address, and the system loads its programs at another one each time \
             (the options for the linker are in .cargo/config.toml of the folder of the programs)"
                .into(),
        );
    }
    duffos_exe::relocate(&mut file, &mut program, Places::FIXED.image).map_err(|error| error.to_string())?;
    Ok(())
}

/// Reads a file that is to go to this path on the volume the way the system will read it: as a library, if it
/// goes where those are. One is found by the name of its file, so that has to be what it is called.
fn read_as_the_system<'a>(file: &'a [u8], path: &str) -> std::result::Result<Image<'a>, String> {
    let name = path.strip_prefix(LIBRARY_FOLDER).and_then(|rest| rest.strip_prefix('/'));
    let Some(name) = name else {
        return duffos_exe::parse(file).map_err(|error| format!("it is not a program DuffOS would start: {error}"));
    };
    let (image, _) = duffos_exe::parse_library(file).map_err(|error| format!("it is no library: {error}"))?;
    let own = image.manifest.get("id").unwrap_or_default();
    if name.strip_suffix(LIBRARY_ENDING) == Some(own) {
        Ok(image)
    } else {
        Err(format!("programs would look for it at {LIBRARY_FOLDER}/{own}{LIBRARY_ENDING}, by what its note says"))
    }
}

/// Whether a name on the volume is the name of a package.
fn is_package(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, ending)| ending.eq_ignore_ascii_case(duffos_pack::ENDING))
}

/// The folder the programs are built from.
pub fn folder(paths: &Paths) -> Result<PathBuf> {
    let (folder, named_by) = match (&paths.apps, env::var_os(FOLDER_VARIABLE)) {
        (Some(folder), _) => (folder.clone(), "the option --apps"),
        (None, Some(folder)) if !folder.is_empty() => (PathBuf::from(folder), "the variable DUFFOS_APPS"),
        _ => (
            paths.root.parent().map(|parent| parent.join(FOLDER_NAME)).unwrap_or_else(|| PathBuf::from(FOLDER_NAME)),
            "its place next to this repository",
        ),
    };
    if !folder.join("Cargo.toml").is_file() || !folder.join(LIST_FILE).is_file() {
        return Err(format!(
            "the programs of DuffOS are not at {} ({named_by}): there is no Cargo.toml and no {LIST_FILE} there.\n\
             An image holds the system and its programs, and the programs are built from a folder of their own:\n\
             \"{FOLDER_NAME}\" next to this repository, or the one that --apps <folder> or the variable \
             {FOLDER_VARIABLE} names.",
            folder.display()
        )
        .into());
    }
    Ok(folder)
}

/// The targets that programs of the list are built for.
fn targets(listed: &[Listed]) -> Vec<&'static str> {
    [TARGET_PLAIN, TARGET_FLOAT]
        .into_iter()
        .filter(|target| listed.iter().any(|program| program.target() == *target))
        .collect()
}

/// Fails with words that say what to do if a Rust target the programs need
/// is not installed.
fn check_targets(folder: &Path, targets: &[&str]) -> Result<()> {
    let output = Command::new("rustc").current_dir(folder).args(["--print", "sysroot"]).output();
    let Ok(output) = output else {
        // Without `rustc` to ask, the build itself says what is wrong.
        return Ok(());
    };
    let sysroot = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    if !output.status.success() {
        return Ok(());
    }
    let is_there = |target: &&str| sysroot.join("lib").join("rustlib").join(target).join("lib").is_dir();
    let missing: Vec<&str> = targets.iter().copied().filter(|target| !is_there(target)).collect();
    if missing.is_empty() { Ok(()) } else { Err(missing_targets(&missing).into()) }
}

/// What is said when these targets are not installed: what each is for, and
/// what to type.
fn missing_targets(missing: &[&str]) -> String {
    let mut words = String::new();
    for target in missing {
        let what = if *target == TARGET_FLOAT {
            "the programs of DuffOS that calculate with floating-point numbers"
        } else {
            "the programs of DuffOS"
        };
        words.push_str(&format!("the Rust target {target}, which {what} are built for, is not installed.\n"));
    }
    let them = if missing.len() == 1 { "it" } else { "them" };
    words.push_str(&format!("Install {them} once with: rustup target add {}", missing.join(" ")));
    words
}

/// The part of an executable that is loaded. Behind it the linker writes the
/// names of the functions, which is a fifth of the Command Prompt.
fn without_names(file: &[u8]) -> Result<Vec<u8>> {
    /// Where the header of an ELF file keeps the place of its program
    /// headers and their number; the size of one, and where in it the place
    /// and the length of its part of the file stand.
    const PROGRAM_HEADERS: usize = 32;
    const PROGRAM_HEADER_COUNT: usize = 56;
    const PROGRAM_HEADER_BYTES: usize = 56;
    const PART_OFFSET: usize = 8;
    const PART_SIZE: usize = 32;
    /// Where the header says that there are sections: where their list is,
    /// how many there are, and which one holds their names.
    const SECTIONS: [std::ops::Range<usize>; 2] = [40..48, 60..64];

    let before = duffos_exe::parse(file).map_err(|error| format!("it is no program: {error}"))?;
    let number = |at: usize| -> Result<usize> {
        let bytes = file.get(at..at + 8).ok_or("the file ends in its headers")?;
        Ok(usize::try_from(u64::from_le_bytes(bytes.try_into()?))?)
    };
    let headers = number(PROGRAM_HEADERS)?;
    let count = usize::from(u16::from_le_bytes([file[PROGRAM_HEADER_COUNT], file[PROGRAM_HEADER_COUNT + 1]]));
    let mut end = headers + count * PROGRAM_HEADER_BYTES;
    for header in (0..count).map(|index| headers + index * PROGRAM_HEADER_BYTES) {
        end = end.max(number(header + PART_OFFSET)? + number(header + PART_SIZE)?);
    }
    let mut loaded = file.get(..end).ok_or("the file ends before its last part")?.to_vec();
    for place in SECTIONS {
        loaded[place].fill(0);
    }
    let after = duffos_exe::parse(&loaded).map_err(|error| format!("without the names it is no program: {error}"))?;
    if after.program.entry != before.program.entry || after.program.segments() != before.program.segments() {
        return Err("without the names it is another program".into());
    }
    Ok(loaded)
}

/// Makes the copy of a program that the kernel carries, in the folder of
/// what is built, and returns its place. It has no names of functions in it:
/// every byte of it is a byte more that a computer with little memory has to
/// have room for before anything runs, and whoever looks up the address a
/// fault names has the file on the volume for that.
pub fn copy_for_the_kernel(program: &Program, build: &Path) -> Result<PathBuf> {
    let from = &program.file;
    let copy = fs::read(from)
        .map_err(Into::into)
        .and_then(|file| without_names(&file))
        .map_err(|error| format!("{}: {error}", from.display()))?;
    let to = build.join(CARRIED_COPY);
    // The same bytes are not written again: a new file would have the kernel
    // built again.
    if fs::read(&to).ok().as_ref() != Some(&copy) {
        fs::write(&to, &copy).map_err(|error| format!("cannot write {}: {error}", to.display()))?;
    }
    println!("Copy for the kernel: {} ({} KiB)", to.display(), copy.len().div_ceil(1024));
    Ok(to)
}

/// Writes down for the kernel which programs come with the system and are not in its folder: the
/// SHA-256 sum of the file of each, one behind the other. What such a program asks for it is allowed
/// without a question. A package is not among them: whoever installs a program is asked
/// about it. Returns the place of the file, in the folder of what is built.
pub fn sums_for_the_kernel(programs: &[Program], build: &Path) -> Result<PathBuf> {
    let mut sums = Vec::new();
    for program in programs {
        let is_of_the_system = format!("/{}", program.volume_path.join("/"))
            .get(..SYSTEM_PROGRAMS.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(SYSTEM_PROGRAMS));
        if !is_of_the_system && program.packed.is_none() {
            sums.extend_from_slice(&duffos_pack::Sha256::of(&fs::read(&program.file)?));
        }
    }
    let to = build.join(VOUCHED_SUMS);
    // As with the copy above: a new file would have the kernel built again.
    if fs::read(&to).ok().as_ref() != Some(&sums) {
        fs::write(&to, &sums).map_err(|error| format!("cannot write {}: {error}", to.display()))?;
    }
    println!("Programs the kernel vouches for: {} ({})", sums.len() / duffos_pack::SUM_BYTES, to.display());
    Ok(to)
}

/// Has Cargo build the programs of the list that are for this target. What is packed, or was
/// released as a package before, is built by itself, as it is for a release of that program:
/// together with others it would be another one, and not what is published under its number.
fn compile_all(folder: &Path, listed: &[Listed], numbers: &published::List, target: &str) -> Result<()> {
    let listed = listed.iter().filter(|program| program.target() == target);
    let (alone, together): (Vec<_>, Vec<_>) =
        listed.partition(|program| program.is_packed() || numbers.names(&program.package));
    if !together.is_empty() {
        compile(folder, &together, target)?;
    }
    alone.iter().try_for_each(|program| compile(folder, &[program], target))
}

/// Has Cargo build these programs for this target.
fn compile(folder: &Path, programs: &[&Listed], target: &str) -> Result<()> {
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut command = Command::new(cargo);
    command.current_dir(folder);
    command.args(["build", "--release", "--target", target]);
    // The same sources make the same programs wherever they lie, and do not say where.
    duffos_pack::host::build_alike(&mut command, folder, target)?;
    for program in programs {
        command.args(["--package", &program.package]);
    }
    // The options that make a program run at any address are in the folder's
    // own `.cargo/config.toml`; flags from the environment would take
    // their place.
    command.env_remove("RUSTFLAGS").env_remove("CARGO_ENCODED_RUSTFLAGS");
    if !command.status()?.success() {
        return Err(format!("the build of the programs in {} failed", folder.display()).into());
    }
    Ok(())
}

/// The tool of the programs' folder, ready to make programs of what others have written in C (`port` there).
fn port_tool(folder: &Path) -> Command {
    let mut command = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    command.current_dir(folder).args(["xtask", "port"]);
    command.env_remove("RUSTFLAGS").env_remove("CARGO_ENCODED_RUSTFLAGS");
    command
}

/// Why this of a port cannot be had on this computer, if so: the compiler for C is not there, which DuffOS does not need for
/// anything else, or what others have written was not fetched, which no test does. It is the first line of what the tool says.
/// A tool that does not even come to look for that is a mistake, and no reason to leave a scenario out.
pub fn no_port(paths: &Paths, port: &str, part: PartOfPort) -> Result<Option<String>> {
    // The test of `port` itself is left out there for the same reason (`a_program_in_c_is_one_that_the_system_starts`).
    if cfg!(windows) {
        return Ok(Some("nobody has tried yet to make programs in C on Windows".into()));
    }
    let mut tool = port_tool(&folder(paths)?);
    tool.args([port_name(port), "--look"]).args((part == PartOfPort::Tests).then_some("--tests"));
    let output = tool.output()?;
    if output.status.success() {
        return Ok(None);
    }
    let said = String::from_utf8_lossy(&output.stderr);
    let reason = said.lines().find_map(|line| line.strip_prefix("error: "));
    match reason.filter(|_| output.stdout.starts_with(b"Port: ")) {
        Some(reason) => Ok(Some(reason.into())),
        None => Err(format!("the tool of the programs cannot be asked about {port}:\n{said}").into()),
    }
}

/// What the tool calls a port, whose folder is named from that of the programs: what lies in `ports` it knows by the name alone.
fn port_name(port: &str) -> &str {
    port.strip_prefix("ports/").unwrap_or(port)
}

/// Makes the program of a port or its package, or unpacks the tests of its authors, and writes that to `to`.
pub fn build_port(paths: &Paths, port: &str, part: PartOfPort, to: &Path) -> Result<()> {
    let mut tool = port_tool(&folder(paths)?);
    tool.arg(port_name(port)).args((part == PartOfPort::Tests).then_some("--tests")).arg(std::path::absolute(to)?);
    if !tool.status()?.success() {
        return Err(format!("what a scenario wants of the program in C of {port} was not made").into());
    }
    Ok(())
}

/// Builds the programs and returns those that go on the volume. Each of
/// them is read the way the kernel's loader will read it, so that a
/// program the system would refuse stops the build, not the test.
pub fn build(paths: &Paths) -> Result<Vec<Program>> {
    let folder = folder(paths)?;
    let list = fs::read_to_string(folder.join(LIST_FILE))?;
    let listed = parse_list(&list)?;
    if listed.is_empty() {
        return Ok(Vec::new());
    }
    let numbers = published::List::read(&folder)?;
    let targets = targets(&listed);
    check_targets(&folder, &targets)?;
    for target in targets {
        compile_all(&folder, &listed, &numbers, target)?;
    }

    let built = env::var_os("CARGO_TARGET_DIR").map(PathBuf::from).unwrap_or_else(|| folder.join("target"));
    let mut programs = Vec::new();
    for program in listed {
        let target = program.target();
        let output = built.join(target).join("release");
        let is_packed = program.is_packed();
        let Listed { package, volume_path, .. } = program;
        let file = output.join(&package);
        let bytes = fs::read(&file).map_err(|error| format!("cannot read the program {}: {error}", file.display()))?;
        let path = format!("/{}", volume_path.join("/"));
        let image = read_as_the_system(&bytes, &path).map_err(|error| format!("{}: {error}", file.display()))?;
        let name = image.manifest.name().unwrap_or("without a name");
        let size = bytes.len().div_ceil(1024);
        if let Some(place) = duffos_pack::host::carries_the_place(&bytes, &folder) {
            println!("Note: {} names the folder the system was built in ({place}); its size depends on that name.", file.display());
        }
        check_places(&bytes, image.program).map_err(|error| format!("{} cannot go on the volume as it is: {error}", file.display()))?;
        check_note(&image.manifest, &path)
            .map_err(|error| format!("{} cannot go on the volume as it is: {error}", file.display()))?;
        if volume_path.is_empty() {
            println!("Program: {name} ({size} KiB, built from {package}; not part of the image)");
            continue;
        }
        if is_packed {
            let made = pack(&folder, &package, target, &file)?;
            let packed = output.join(format!("{package}.{}", duffos_pack::ENDING));
            fs::write(&packed, &made.bytes).map_err(|error| format!("cannot write {}: {error}", packed.display()))?;
            println!(
                "Package: /{} ({} {}, {} KiB with {} {}, built from {package})",
                volume_path.join("/"),
                made.description.name,
                made.description.version,
                made.bytes.len().div_ceil(1024),
                made.files.len(),
                if made.files.len() == 1 { "file" } else { "files" }
            );
            // No fault of an image that is made to be tried; `check_numbers` holds a release to it.
            if let Err(error) = numbers.check(&made.bytes) {
                println!("Note: {error}");
            }
            programs.push(Program {
                package,
                target,
                file: packed,
                volume_path,
                packed: Some(made.description.id),
            });
            continue;
        }
        println!(
            "{}: {path} ({name}, {size} KiB in {} parts, built from {package})",
            if path.starts_with(LIBRARY_FOLDER) { "Library" } else { "Program" },
            image.program.segments().len()
        );
        programs.push(Program {
            package,
            target,
            file,
            volume_path,
            packed: None,
        });
    }
    for system in &known::SYSTEM {
        if !programs.iter().any(|program| program.is_at(system.file)) {
            println!("Note: no program goes to {}, so {} is in the Menu and cannot be started.", system.file, system.name);
        }
    }
    Ok(programs)
}

/// Makes the package of the program that was built into `file`: with the files beside its sources, the
/// licences of what others have written in it, and its texts in other languages.
fn pack(folder: &Path, package: &str, target: &str, file: &Path) -> Result<Made> {
    let name = duffos_pack::host::describe(&fs::read(file)?).map_err(|error| format!("{}: {error}", file.display()))?.name;
    let licences = duffos_licences::of_a_program(folder, package, target, &name)?;
    let beside = folder.join(package).join(PACKED_FOLDER);
    Ok(duffos_pack::host::pack(file, Some(&beside), &licences, Some(&folder.join(languages::FOLDER)))?)
}

/// Adds what others have written in the programs of the list. Those for one target are looked at as if they were
/// built together: a program that is built by itself has nothing in it that it would not have then.
pub fn add_licences(paths: &Paths, licences: &mut Licences) -> Result<()> {
    let folder = folder(paths)?;
    let listed = parse_list(&fs::read_to_string(folder.join(LIST_FILE))?)?;
    let targets = targets(&listed);
    let workspace = Workspace::read(&folder, &targets)?;
    for target in targets {
        let packages: Vec<&str> =
            listed.iter().filter(|program| program.target() == target).map(|program| program.package.as_str()).collect();
        workspace.add(licences, &packages, target)?;
    }
    Ok(())
}

/// Holds the programs against the list of what was published: for what others will get. A number
/// that was published once never comes again with something else in it. That goes for a package,
/// and for a program that is in the image as a file and is released as a package besides: for
/// that one the package is made that a release would have.
pub fn check_numbers(paths: &Paths, programs: &[Program]) -> Result<()> {
    let folder = folder(paths)?;
    let numbers = published::List::read(&folder)?;
    for program in programs {
        let package = if program.packed.is_some() {
            fs::read(&program.file)?
        } else if numbers.names(&program.package) {
            pack(&folder, &program.package, program.target, &program.file)?.bytes
        } else {
            continue;
        };
        numbers.check(&package).map_err(|error| format!("{}: {error}", program.package))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The programs of earlier releases stay the files they were: one that
    /// was built again would show that the system runs its programs of
    /// today, which nobody doubts.
    #[test]
    fn the_programs_of_earlier_releases_are_the_files_that_were_released() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/frozen");
        let list = fs::read_to_string(folder.join("SHA256SUMS")).unwrap();
        let mut listed = Vec::new();
        for line in list.lines() {
            let (sum, name) = line.split_once("  ").unwrap();
            let found: String =
                duffos_pack::Sha256::of(&fs::read(folder.join(name)).unwrap()).iter().map(|byte| format!("{byte:02x}")).collect();
            assert_eq!(found, sum, "tests/frozen/{name} is not the file it was; take the old one back");
            listed.push(name.to_string());
        }
        // And none is there that the list does not name.
        let mut there = Vec::new();
        for release in fs::read_dir(&folder).unwrap().map(|entry| entry.unwrap()).filter(|entry| entry.path().is_dir()) {
            for file in fs::read_dir(release.path()).unwrap().map(|entry| entry.unwrap()) {
                there.push(format!("{}/{}", release.file_name().display(), file.file_name().display()));
            }
        }
        there.sort();
        assert_eq!(there, listed);
    }

    #[test]
    fn the_list_names_packages_and_their_places() {
        let listed = parse_list(
            "# a remark\n\
             \n\
             hello   /samples/hello.app\n\
             notepad\t/System/Apps/Notepad.app  \n",
        )
        .unwrap();
        assert_eq!(
            listed,
            [
                Listed {
                    package: "hello".into(),
                    float: false,
                    volume_path: vec!["samples".into(), "hello.app".into()],
                },
                Listed {
                    package: "notepad".into(),
                    float: false,
                    volume_path: vec!["System".into(), "Apps".into(), "Notepad.app".into()],
                },
            ]
        );
        assert!(parse_list("").unwrap().is_empty());
        // A program that is built and not put on the volume.
        assert_eq!(
            parse_list("clock\nhello /samples/hello.app\nother  ").unwrap(),
            [
                Listed {
                    package: "clock".into(),
                    float: false,
                    volume_path: vec![],
                },
                Listed {
                    package: "hello".into(),
                    float: false,
                    volume_path: vec!["samples".into(), "hello.app".into()],
                },
                Listed {
                    package: "other".into(),
                    float: false,
                    volume_path: vec![],
                },
            ]
        );
    }

    #[test]
    fn a_program_with_floating_point_is_built_for_another_target() {
        let listed = parse_list("hello /samples/hello.app\ncurves  float\t/samples/curves.app\nplotter float\n").unwrap();
        let read: Vec<(&str, &str, String)> = listed
            .iter()
            .map(|program| (program.package.as_str(), program.target(), program.volume_path.join("/")))
            .collect();
        assert_eq!(
            read,
            [
                ("hello", TARGET_PLAIN, "samples/hello.app".into()),
                ("curves", TARGET_FLOAT, "samples/curves.app".into()),
                ("plotter", TARGET_FLOAT, String::new()),
            ]
        );
        // Cargo is called once for each target there is a program for.
        assert_eq!(targets(&listed), [TARGET_PLAIN, TARGET_FLOAT]);
        assert_eq!(targets(&listed[..1]), [TARGET_PLAIN]);
        assert_eq!(targets(&listed[1..]), [TARGET_FLOAT]);
        assert!(targets(&[]).is_empty());
        // The word is written the way it is written, and stands before the
        // path; a package may have its name.
        assert!(parse_list("curves Float /samples/curves.app").is_err());
        assert!(parse_list("curves /samples/curves.app\nfloat /samples/float.app").is_ok_and(|listed| !listed[1].float));
    }

    #[test]
    fn a_target_that_is_missing_is_said_with_what_to_type() {
        let words = missing_targets(&[TARGET_FLOAT]);
        assert!(words.contains("that calculate with floating-point numbers are built for, is not installed"), "{words}");
        assert!(words.ends_with("\nInstall it once with: rustup target add x86_64-unknown-linux-musl"), "{words}");
        let words = missing_targets(&[TARGET_PLAIN, TARGET_FLOAT]);
        assert_eq!(words.lines().count(), 3);
        assert!(words.ends_with("\nInstall them once with: rustup target add x86_64-unknown-none x86_64-unknown-linux-musl"), "{words}");
    }

    #[test]
    fn a_path_that_ends_like_a_package_stands_for_one() {
        assert!(is_package("clock-1.0.0.duff"));
        assert!(is_package("CLOCK.DUFF"));
        assert!(!is_package("clock.app"));
        assert!(!is_package("duff"));
        assert!(!is_package("clock.duff.txt"));
    }

    #[test]
    fn a_list_that_makes_no_sense_is_refused_with_its_line() {
        for (text, line) in [
            ("hello samples/hello.app", 1),
            ("hello /samples/", 1),
            ("hello /", 1),
            ("curves float samples/curves.app", 1),
            ("# fine\nhello /samples/../hello.app", 2),
            ("hello /a.app\nhello /b.app", 2),
            ("hello /Samples/Hello.app\nfaults /samples/hello.APP", 2),
        ] {
            let error = parse_list(text).unwrap_err().to_string();
            assert!(error.starts_with(&format!("programs.txt, line {line}: ")), "{text:?}: {error}");
        }
    }

    #[test]
    fn the_note_of_a_program_is_held_against_what_the_system_needs() {
        let check = |note: &str, path: &str| check_note(&Manifest::new(note), path);
        // A program of its own: any name, and a picture or none.
        assert_eq!(check("name = Hello", "/samples/hello.app"), Ok(()));
        assert_eq!(check("name = Hello\nicon = gear", "/samples/hello.app"), Ok(()));
        assert_eq!(check("name = Peek\nicon = #3A6FD8 disc 16 16 12; #FFFFFF disc 16 16 5", "/samples/peek.app"), Ok(()));
        let error = check("name = Peek\nicon = #3A6FD8 disk 16 16 12", "/samples/peek.app").unwrap_err();
        assert!(error.contains("picture (icon)") && error.contains("layer 1, shape 1"), "{error}");
        let error = check("name = Peek\nicon = a picture", "/samples/peek.app").unwrap_err();
        assert!(error.contains("as a drawing it cannot be read"), "{error}");

        // What it asks for is something that there is.
        assert_eq!(check("name = Knock\nasks = network, network-listen", "/samples/knock.app"), Ok(()));
        assert_eq!(check("name = Knock\nasks = nothing", "/samples/knock.app"), Ok(()));
        for asks in ["network, netwrok", "location"] {
            let error = check(&format!("name = Knock\nasks = {asks}"), "/samples/knock.app").unwrap_err();
            assert!(error.starts_with("its note says wrong what it asks for: \""), "{error}");
        }

        // A program of the system says what the system says of it.
        let settings = "name = Settings\nid = settings\nicon = gear\nsingle = yes";
        assert_eq!(check(settings, "/System/Apps/settings.app"), Ok(()));
        assert_eq!(check(settings, "/system/apps/SETTINGS.APP"), Ok(()));
        // The same note at another place is the note of any program.
        assert_eq!(check(settings, "/samples/settings.app"), Ok(()));
        for (note, key) in [
            ("name = Settings\nid = setting\nicon = gear\nsingle = yes", "id"),
            ("name = Options\nid = settings\nicon = gear\nsingle = yes", "name"),
            ("name = Settings\nid = settings\nicon = activity\nsingle = yes", "icon"),
            ("name = Settings\nid = settings\nsingle = yes", "icon"),
            ("name = Settings\nid = settings\nicon = gear", "single"),
            ("name = Settings\nid = settings\nicon = gear\nsingle = no", "single"),
        ] {
            let error = check(note, "/System/Apps/settings.app").unwrap_err();
            assert!(error.contains("a program of the system") && error.contains(&format!(": {key} is ")), "{note:?}: {error}");
        }
        // Every program of the system has its line here.
        for system in &known::SYSTEM {
            let single = if system.single { "\nsingle = yes" } else { "" };
            let note = format!("name = {}\nid = {}\nicon = {}{single}", system.name, system.id, system.icon);
            assert_eq!(check(&note, system.file), Ok(()), "{}", system.id);
            assert!(Icon::from_description(system.icon).is_ok(), "{}", system.id);
        }
    }

    #[test]
    fn a_program_that_can_run_at_one_address_only_does_not_go_on_the_volume() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let old = fs::read(root.join("tests/frozen/0.6.0/hello.app")).unwrap();
        let program = duffos_exe::parse(&old).unwrap().program;
        assert!(check_places(&old, program).unwrap_err().starts_with("it is linked to a fixed address"));
        // Nor does what cannot be started at all, nor a program where the libraries are.
        let refused = |file: &[u8], path| read_as_the_system(file, path).unwrap_err();
        assert_eq!(
            refused(b"text", "/samples/text.app"),
            "it is not a program DuffOS would start: the file does not start with the signature of an executable"
        );
        assert_eq!(refused(&old, "/System/Libraries/hello.dlib"), "it is no library: it is a program to be started");
    }

    #[test]
    fn a_program_runs_without_its_names() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let file = fs::read(root.join("tests/frozen/0.6.0/hello.app")).unwrap();
        let short = without_names(&file).unwrap();
        assert!(short.len() < file.len() * 9 / 10, "{} bytes of {}", short.len(), file.len());
        let (before, after) = (duffos_exe::parse(&file).unwrap(), duffos_exe::parse(&short).unwrap());
        assert_eq!(after.program.segments(), before.program.segments());
        for part in before.program.segments() {
            // The first part begins with the header itself, in which the
            // sections were named.
            let from = part.file_offset.max(64);
            assert_eq!(file[from..part.file_offset + part.file_size], short[from..part.file_offset + part.file_size]);
        }
        // Doing it twice takes nothing more away.
        assert_eq!(without_names(&short).unwrap(), short);
        assert!(without_names(&file[..file.len() / 2]).is_err());
        assert!(without_names(b"text").is_err());
    }

    #[test]
    fn a_program_is_found_by_its_place_on_the_volume() {
        let prompt = Program {
            package: "prompt".into(),
            target: TARGET_PLAIN,
            file: PathBuf::from("prompt"),
            volume_path: vec!["System".into(), "Apps".into(), "prompt.app".into()],
            packed: None,
        };
        assert!(prompt.is_at(CARRIED_BY_THE_KERNEL));
        // Capital and small letters are the same on the volume, and so are
        // one stroke and two.
        assert!(prompt.is_at("/system/APPS/Prompt.App"));
        assert!(prompt.is_at("//System/Apps//prompt.app/"));
        // A folder on the way, a file beside it, a file below it.
        assert!(!prompt.is_at("/System/Apps"));
        assert!(!prompt.is_at("/System/Apps/notepad.app"));
        assert!(!prompt.is_at("/System/Apps/prompt.app/more"));
        assert!(!prompt.is_at("/"));
        assert!(!prompt.is_at(""));
    }
}
