//! Making a package on the build machine: from the file of a program as
//! it was built, and the files that go with it.
//!
//! What the package says of its program is not written down a second time:
//! it is read from the note inside the program's file ([`describe`]), the
//! one the system reads when it starts the program. So a package cannot
//! say something else than its program does, which is what the Installer
//! holds every package against. A program without a window is not packed:
//! the Installer would refuse it.
//!
//! The files that go with a program lie in a folder, with folders of their
//! own if they have some; [`pack`] takes them all, in the order of their
//! names, so that the same files always make the same package. Behind them
//! come the texts of the program in other languages, from the folder where the
//! repository has them for all its programs.

use std::fs;
use std::path::Path;

use duffos_exe::Places;
use duffos_lang::files;

use crate::needs::Need;
use crate::{Description, MAX_FOLDERS, PROGRAM_ENDING, build};

/// A package that was made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Made {
    /// What it says of its program.
    pub description: Description,
    /// The names of its files, the program first.
    pub files: Vec<String>,
    /// The package itself.
    pub bytes: Vec<u8>,
}

/// What a package says of the program whose file holds these bytes: the
/// id, the name and the version from its note, a line about it if the note
/// has one (`about`), what it needs if it says so (`needs`), and the name its
/// file has in the package, which is its id with the ending of a program.
pub fn describe(program: &[u8]) -> Result<Description, String> {
    let refused = |error| format!("it is not a program DuffOS would start: {error}");
    let image = duffos_exe::parse(program).map_err(refused)?;
    // The system looks at the addresses in a program one by one when it puts them right for the
    // place it has chosen. What it would refuse then is refused here.
    let mut parts = image.program;
    duffos_exe::relocate(&mut program.to_vec(), &mut parts, Places::FIXED.image).map_err(refused)?;
    let said = |key: &str| image.manifest.get(key).map(str::trim).unwrap_or("").to_string();
    let id = said("id");
    if id.is_empty() {
        return Err(String::from("the note of the program names no id, and a package is known by the id of its program"));
    }
    // What is installed goes into the Menu, which starts programs that
    // have a window. The Installer refuses any other; so does this.
    if image.manifest.get("window").is_none() {
        return Err(String::from(
            "the note of the program asks for no window, and only a program with a window can be installed",
        ));
    }
    let needs = Need::list(&said("needs")).map_err(|why| format!("the note of the program cannot be used: {why}"))?;
    Ok(Description {
        needs,
        program: format!("{id}{PROGRAM_ENDING}"),
        id,
        name: said("name"),
        version: said("version"),
        about: said("about"),
    })
}

/// The files in `folder` and in the folders inside it, each with its name
/// from `folder` on, in the order of the names.
fn gather(folder: &Path, inside: &str, depth: usize, found: &mut Vec<(String, Vec<u8>)>) -> Result<(), String> {
    let cannot = |error: std::io::Error| format!("cannot read {}: {error}", folder.display());
    let mut entries: Vec<fs::DirEntry> = fs::read_dir(folder).map_err(cannot)?.collect::<Result<_, _>>().map_err(cannot)?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| format!("the name of {} cannot be written on the volume of DuffOS", path.display()))?;
        let name = if inside.is_empty() { name } else { format!("{inside}/{name}") };
        if path.is_dir() {
            if depth >= MAX_FOLDERS {
                return Err(format!(
                    "{} lies in more than {MAX_FOLDERS} folders, and a package has no room for that",
                    path.display()
                ));
            }
            gather(&path, &name, depth + 1, found)?;
        } else {
            let bytes = fs::read(&path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
            found.push((name, bytes));
        }
    }
    Ok(())
}

/// The texts of the program with this id in every language that `languages`
/// has a folder for: each with the name that the program looks for it by.
fn texts_of(id: &str, languages: &Path) -> Result<Vec<(String, Vec<u8>)>, String> {
    let cannot = |error: std::io::Error| format!("cannot read {}: {error}", languages.display());
    let mut texts = Vec::new();
    for entry in fs::read_dir(languages).map_err(cannot)? {
        let folder = entry.map_err(cannot)?.path();
        let file = folder.join(format!("{id}{}", files::ENDING));
        let Some(tag) = folder.file_name().and_then(|name| name.to_str()).filter(|_| file.is_file()) else {
            continue;
        };
        let bytes = fs::read(&file).map_err(|error| format!("cannot read {}: {error}", file.display()))?;
        texts.push((files::own(tag), bytes));
    }
    texts.sort();
    Ok(texts)
}

/// Makes the package of the program in the file `program`, with the files
/// in the folder `more` beside it if such a folder is named and is there, and
/// with the texts that the folder `languages` has for the program, which is
/// where the repository keeps those of all its programs.
pub fn pack(program: &Path, more: Option<&Path>, languages: Option<&Path>) -> Result<Made, String> {
    let code = fs::read(program).map_err(|error| format!("cannot read the program {}: {error}", program.display()))?;
    let description = describe(&code).map_err(|error| format!("{}: {error}", program.display()))?;
    let mut beside: Vec<(String, Vec<u8>)> = Vec::new();
    if let Some(folder) = more.filter(|folder| folder.is_dir()) {
        gather(folder, "", 0, &mut beside)?;
    }
    if let Some((name, _)) = beside.iter().find(|(name, _)| name.eq_ignore_ascii_case(&description.program)) {
        return Err(format!(
            "{} holds a file {name}, which is the name the program itself has in its package",
            more.unwrap_or(program).display()
        ));
    }
    if let Some(languages) = languages.filter(|folder| folder.is_dir()) {
        beside.extend(texts_of(&description.id, languages)?);
    }
    let mut files: Vec<(&str, &[u8])> = vec![(description.program.as_str(), code.as_slice())];
    files.extend(beside.iter().map(|(name, bytes)| (name.as_str(), bytes.as_slice())));
    let bytes = build(&description, &files).map_err(|error| format!("{} cannot be packed: {error}", program.display()))?;
    Ok(Made {
        files: files.iter().map(|(name, _)| (*name).to_string()).collect(),
        description,
        bytes,
    })
}

/// The name the folder of the system has next to the folder of the
/// programs: their `Cargo.toml` names the SDK by `../DuffOS/sdk`.
pub const SYSTEM_FOLDER: &str = "DuffOS";

/// What a program says where it would say where the sources of the system
/// lie on the machine that built it.
pub const SOURCES_IN_PROGRAMS: &str = "duffos";

/// The places a compiler may name the sources of the system by when it
/// builds the programs of the folder `apps`. It names a file by the folder
/// it was started in: as that folder was named to it, or as the system
/// resolves that name.
pub fn places_of_the_system(apps: &Path) -> Vec<String> {
    let mut places: Vec<String> = Vec::new();
    for folder in [std::path::absolute(apps).ok(), fs::canonicalize(apps).ok()].into_iter().flatten() {
        let Some(place) = folder.parent().map(|parent| parent.join(SYSTEM_FOLDER)) else {
            continue;
        };
        let Some(place) = place.to_str() else {
            continue;
        };
        // Windows resolves a path to the form `\\?\C:\...`, which no
        // compiler is given.
        let place = place.strip_prefix(r"\\?\").filter(|rest| rest.as_bytes().get(1) == Some(&b':')).unwrap_or(place);
        if !places.iter().any(|known| known == place) {
            places.push(place.to_string());
        }
    }
    places
}

/// The argument that makes Cargo build programs which do not carry the
/// place of the system's sources (`cargo build --config <this>`, for the
/// Rust target `target`): the compiler writes [`SOURCES_IN_PROGRAMS`]
/// where it would write that place. Cargo adds these options to the ones
/// the folder's own `.cargo/config.toml` has for the target.
///
/// A program names the files its messages come from, and the files of the
/// system by their whole path: the name of a user and of every folder
/// above the sources would be in each program, and the size of a program
/// would change with the length of that path. What is left of the place
/// after this is a sum over it in the names of the functions, which moves
/// the size of a program by a few bytes from one folder to another.
pub fn hide_the_place(apps: &Path, target: &str) -> Option<String> {
    let places = places_of_the_system(apps);
    if places.is_empty() {
        return None;
    }
    let options: Vec<String> = places
        .iter()
        .map(|place| {
            let quoted = place.replace('\\', "\\\\").replace('"', "\\\"");
            format!("\"--remap-path-prefix={quoted}={SOURCES_IN_PROGRAMS}\"")
        })
        .collect();
    Some(format!("target.{target}.rustflags=[{}]", options.join(", ")))
}

/// The place of the system's sources that a built program carries after
/// all, if it does: the compiler was started in a way that
/// [`places_of_the_system`] did not foresee.
pub fn carries_the_place(program: &[u8], apps: &Path) -> Option<String> {
    places_of_the_system(apps)
        .into_iter()
        .find(|place| !place.is_empty() && program.windows(place.len()).any(|part| part == place.as_bytes()))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::{check_sum, read_head};

    /// A folder for one test, empty, under the one the system has for such
    /// things.
    fn scratch(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("duffos-pack-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// A program's file whose note says this.
    fn program(note: &str) -> Vec<u8> {
        let mut file = vec![0u8; duffos_exe::BUILT_HEADER_BYTES + 64];
        let len = duffos_exe::build(&[0xc3], note, &mut file).unwrap();
        file.truncate(len);
        file
    }

    const NOTE: &str = "abi = 1\nid = clock\nname = Clock\nversion = 1.0.0\nwindow = 320x170\nabout = Shows the time and the date.\n";

    #[test]
    fn a_package_says_what_the_note_of_its_program_says() {
        let description = describe(&program(NOTE)).unwrap();
        assert_eq!(
            description,
            Description {
                id: "clock".into(),
                name: "Clock".into(),
                version: "1.0.0".into(),
                program: "clock.app".into(),
                about: "Shows the time and the date.".into(),
                needs: Vec::new(),
            }
        );
        assert_eq!(describe(&program("abi = 1\nid = clock\nname = Clock\nversion = 2\nwindow = 1x1\n")).unwrap().about, "");
        let needs = describe(&program(&format!("{NOTE}needs = words >= 1.2, system >= 0.7.0\n"))).unwrap().needs;
        assert_eq!(Need::text(&needs), "words >= 1.2, system >= 0.7.0");
        let error = describe(&program(&format!("{NOTE}needs = words > 1\n"))).unwrap_err();
        assert!(error.starts_with("the note of the program cannot be used: what it needs is not a list "), "{error}");
        let error = describe(&program("abi = 1\nid = clock\nname = Clock\nversion = 2\n")).unwrap_err();
        assert!(error.contains("asks for no window"), "{error}");
        let error = describe(b"some words").unwrap_err();
        assert!(error.starts_with("it is not a program DuffOS would start: "), "{error}");
        let error = describe(&program("abi = 1\nname = Clock\nversion = 1\nwindow = 1x1\n")).unwrap_err();
        assert!(error.contains("names no id"), "{error}");
    }

    /// The same program as one that can run at any address and wants one address put right, at
    /// `place`. Its code begins at 0x1000, and its data at 0x2000.
    fn movable(place: u64) -> Vec<u8> {
        const HEADERS: usize = 0x1100;
        const TABLE: usize = 0x1200;
        const LIST: usize = 0x1300;
        const DATA: usize = 0x1400;
        let mut file = program(NOTE);
        let note = file[120..176].to_vec();
        file.resize(DATA + 8, 0);
        let mut put = |at: usize, numbers: &[u64]| {
            for (index, number) in numbers.iter().enumerate() {
                file[at + index * 8..][..8].copy_from_slice(&number.to_le_bytes());
            }
        };
        // One header: what it is for with its rights above that, where it is in the file, its
        // address twice, how much there is of it in the file and in memory, and the border.
        let header = |kind: u64, rights: u64, at: usize, address: u64, bytes: u64| {
            [kind | rights << 32, at as u64, address, address, bytes, bytes, 0x1000]
        };
        put(24, &[0x1000, HEADERS as u64]);
        put(HEADERS, &header(1, 5, 0x1000, 0x1000, 0x400));
        put(HEADERS + 56, &header(1, 6, DATA, 0x2000, 8));
        put(HEADERS + 112, &header(2, 6, TABLE, 0, 0x100));
        // Where the list is, of 24 bytes in entries of 24: at `place`, add the address, to 0x1000.
        put(TABLE, &[7, 0x1300, 8, 24, 9, 24, 0, 0]);
        put(LIST, &[place, 8, 0x1000]);
        file[HEADERS + 168..][..56].copy_from_slice(&note);
        file[16] = 3;
        file[56] = 4;
        file
    }

    #[test]
    fn a_program_with_an_address_where_it_has_no_data_is_not_packed() {
        assert_eq!(describe(&movable(0x2000)).unwrap().id, "clock");
        // In its code, and behind its data: the system would refuse to start it.
        for place in [0x1000, 0x2008] {
            assert_eq!(
                describe(&movable(place)).unwrap_err(),
                format!("it is not a program DuffOS would start: it wants an address written at {place:#x}, where it has no data")
            );
        }
    }

    #[test]
    fn a_program_is_packed_with_the_files_beside_it() {
        let folder = scratch("packed");
        let code = program(NOTE);
        fs::write(folder.join("clock"), &code).unwrap();
        let more = folder.join("files");
        fs::create_dir_all(more.join("docs").join("more")).unwrap();
        fs::write(more.join("readme.txt"), "About the clock.\n").unwrap();
        fs::write(more.join("docs").join("b.txt"), "b").unwrap();
        fs::write(more.join("docs").join("a.txt"), "a").unwrap();
        fs::write(more.join("docs").join("more").join("deep.txt"), "").unwrap();

        let made = pack(&folder.join("clock"), Some(&more), None).unwrap();
        assert_eq!(made.description.name, "Clock");
        assert_eq!(made.files, ["clock.app", "docs/a.txt", "docs/b.txt", "docs/more/deep.txt", "readme.txt"]);
        // It is a package the reader takes, with every file as it was.
        let read = |offset: u64, into: &mut [u8]| match made.bytes.get(offset as usize..offset as usize + into.len()) {
            Some(bytes) => {
                into.copy_from_slice(bytes);
                true
            }
            None => false,
        };
        let head = read_head(made.bytes.len() as u64, read).unwrap();
        assert_eq!(head.description, made.description);
        assert_eq!(head.program().size, code.len() as u64);
        let mut room = [0u8; 64];
        for file in &head.files {
            check_sum(file, read, &mut room).unwrap();
        }
        // The same files make the same package.
        assert_eq!(pack(&folder.join("clock"), Some(&more), None).unwrap(), made);
        // Without a folder beside it, the program is alone in its package.
        let alone = pack(&folder.join("clock"), None, None).unwrap();
        assert_eq!(alone.files, ["clock.app"]);
        assert_eq!(pack(&folder.join("clock"), Some(&folder.join("not-there")), None).unwrap(), alone);
        fs::remove_dir_all(&folder).unwrap();
    }

    /// The repository has the texts of all its programs in one folder, and a
    /// package takes those of its program with it.
    #[test]
    fn the_texts_of_a_program_travel_with_it() {
        let folder = scratch("texts");
        fs::write(folder.join("clock"), program(NOTE)).unwrap();
        let more = folder.join("files");
        fs::create_dir_all(&more).unwrap();
        fs::write(more.join("readme.txt"), "About the clock.\n").unwrap();
        let languages = folder.join("languages");
        for (tag, file, text) in [
            ("pt-br", "clock.txt", "\"Stop\" = \"Parar\"\n"),
            ("it", "clock.txt", "\"Stop\" = \"Ferma\"\n"),
            // What belongs to others stays where it is.
            ("it", "common.txt", "\"Clock\" = \"Orologio\"\n"),
            ("de", "notepad.txt", "\"Open\" = \"Öffnen\"\n"),
        ] {
            fs::create_dir_all(languages.join(tag)).unwrap();
            fs::write(languages.join(tag).join(file), text).unwrap();
        }
        fs::write(languages.join("README.md"), "Not a language.").unwrap();

        let made = pack(&folder.join("clock"), Some(&more), Some(&languages)).unwrap();
        assert_eq!(made.files, ["clock.app", "readme.txt", "languages/it.txt", "languages/pt-br.txt"]);
        let read = |offset: u64, into: &mut [u8]| {
            into.copy_from_slice(&made.bytes[offset as usize..offset as usize + into.len()]);
            true
        };
        let head = read_head(made.bytes.len() as u64, read).unwrap();
        let texts = head.texts("it").unwrap();
        let mut bytes = vec![0; texts.size as usize];
        read(texts.offset, &mut bytes);
        assert_eq!(bytes, "\"Stop\" = \"Ferma\"\n".as_bytes());
        assert!(head.texts("de").is_none());
        // Whoever puts such a file beside the program as well has two of them.
        fs::create_dir_all(more.join("languages")).unwrap();
        fs::write(more.join("languages").join("it.txt"), "\"Stop\" = \"Basta\"\n").unwrap();
        let error = pack(&folder.join("clock"), Some(&more), Some(&languages)).unwrap_err();
        assert!(error.contains("languages/it.txt") && error.contains("twice"), "{error}");
        // Without that folder, or without texts in it, there is none.
        let alone = pack(&folder.join("clock"), None, None).unwrap();
        assert_eq!(pack(&folder.join("clock"), None, Some(&folder.join("not-there"))).unwrap(), alone);
        assert_eq!(pack(&folder.join("clock"), None, Some(&more)).unwrap(), alone);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn what_cannot_be_a_package_is_refused_with_words() {
        let folder = scratch("refused");
        let error = pack(&folder.join("missing"), None, None).unwrap_err();
        assert!(error.starts_with("cannot read the program "), "{error}");
        // A file beside the program that has the program's own name.
        fs::write(folder.join("clock"), program(NOTE)).unwrap();
        let more = folder.join("files");
        fs::create_dir_all(&more).unwrap();
        fs::write(more.join("Clock.app"), "another one").unwrap();
        let error = pack(&folder.join("clock"), Some(&more), None).unwrap_err();
        assert!(error.contains("holds a file Clock.app"), "{error}");
        fs::remove_file(more.join("Clock.app")).unwrap();
        // A name the volume could not take.
        fs::write(more.join("a..b"), "x").ok();
        fs::write(more.join("what is this?.txt"), "x").ok();
        fs::create_dir_all(more.join("1").join("2").join("3").join("4")).unwrap();
        fs::write(more.join("1").join("2").join("3").join("4").join("deep.txt"), "x").unwrap();
        let error = pack(&folder.join("clock"), Some(&more), None).unwrap_err();
        assert!(error.contains("more than 3 folders"), "{error}");
        fs::remove_dir_all(more.join("1")).unwrap();
        // A note that says too little for a package.
        fs::write(folder.join("nameless"), program("abi = 1\nid = clock\nversion = 1.0.0\nwindow = 1x1\n")).unwrap();
        let error = pack(&folder.join("nameless"), None, None).unwrap_err();
        assert!(error.contains("cannot be packed: "), "{error}");
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_place_of_the_sources_is_named_to_be_hidden() {
        let folder = scratch("place");
        let apps = folder.join("DuffOS Apps");
        fs::create_dir_all(&apps).unwrap();
        // The system lies next to the programs, and no place has the form
        // that only Windows itself understands.
        let places = places_of_the_system(&apps);
        assert!(!places.is_empty());
        for place in &places {
            assert!(place.ends_with(SYSTEM_FOLDER), "{place}");
            assert!(!place.starts_with(r"\\?\"), "{place}");
            assert!(!place.contains("DuffOS Apps"), "{place}");
        }
        // One option of the compiler for each place, as a list Cargo reads.
        let argument = hide_the_place(&apps, "x86_64-unknown-none").unwrap();
        assert!(argument.starts_with("target.x86_64-unknown-none.rustflags=[\"--remap-path-prefix="), "{argument}");
        assert!(argument.ends_with("=duffos\"]"), "{argument}");
        assert_eq!(argument.matches("--remap-path-prefix=").count(), places.len(), "{argument}");
        assert_eq!(argument.matches('\\').count(), 2 * places.iter().map(|place| place.matches('\\').count()).sum::<usize>());
        // A program that names a place is found out; one that names the
        // folder of the programs, or nothing, is not.
        let mut program = b"some code, and DuffOS Apps".to_vec();
        assert_eq!(carries_the_place(&program, &apps), None);
        program.extend_from_slice(places[0].as_bytes());
        program.extend_from_slice(b"/sdk/src/io.rs");
        assert_eq!(carries_the_place(&program, &apps).as_deref(), Some(places[0].as_str()));
        // A folder that is not there has a place all the same: its name.
        assert!(hide_the_place(&folder.join("missing").join("DuffOS Apps"), "x86_64-unknown-none").is_some());
        fs::remove_dir_all(&folder).unwrap();
    }
}
