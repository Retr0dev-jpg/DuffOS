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
//! names, so that the same files always make the same package.

use std::fs;
use std::path::Path;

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
/// has one (`about`), and the name its file has in the package, which is
/// its id with the ending of a program.
pub fn describe(program: &[u8]) -> Result<Description, String> {
    let image = duffos_exe::parse(program).map_err(|error| format!("it is not a program DuffOS would start: {error}"))?;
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
    Ok(Description {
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

/// Makes the package of the program in the file `program`, with the files
/// in the folder `more` beside it if such a folder is named and is there.
pub fn pack(program: &Path, more: Option<&Path>) -> Result<Made, String> {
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
    let mut files: Vec<(&str, &[u8])> = vec![(description.program.as_str(), code.as_slice())];
    files.extend(beside.iter().map(|(name, bytes)| (name.as_str(), bytes.as_slice())));
    let bytes = build(&description, &files).map_err(|error| format!("{} cannot be packed: {error}", program.display()))?;
    Ok(Made {
        files: files.iter().map(|(name, _)| (*name).to_string()).collect(),
        description,
        bytes,
    })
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
            }
        );
        assert_eq!(describe(&program("abi = 1\nid = clock\nname = Clock\nversion = 2\nwindow = 1x1\n")).unwrap().about, "");
        let error = describe(&program("abi = 1\nid = clock\nname = Clock\nversion = 2\n")).unwrap_err();
        assert!(error.contains("asks for no window"), "{error}");
        let error = describe(b"some words").unwrap_err();
        assert!(error.starts_with("it is not a program DuffOS would start: "), "{error}");
        let error = describe(&program("abi = 1\nname = Clock\nversion = 1\nwindow = 1x1\n")).unwrap_err();
        assert!(error.contains("names no id"), "{error}");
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

        let made = pack(&folder.join("clock"), Some(&more)).unwrap();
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
        assert_eq!(pack(&folder.join("clock"), Some(&more)).unwrap(), made);
        // Without a folder beside it, the program is alone in its package.
        let alone = pack(&folder.join("clock"), None).unwrap();
        assert_eq!(alone.files, ["clock.app"]);
        assert_eq!(pack(&folder.join("clock"), Some(&folder.join("not-there"))).unwrap(), alone);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn what_cannot_be_a_package_is_refused_with_words() {
        let folder = scratch("refused");
        let error = pack(&folder.join("missing"), None).unwrap_err();
        assert!(error.starts_with("cannot read the program "), "{error}");
        // A file beside the program that has the program's own name.
        fs::write(folder.join("clock"), program(NOTE)).unwrap();
        let more = folder.join("files");
        fs::create_dir_all(&more).unwrap();
        fs::write(more.join("Clock.app"), "another one").unwrap();
        let error = pack(&folder.join("clock"), Some(&more)).unwrap_err();
        assert!(error.contains("holds a file Clock.app"), "{error}");
        fs::remove_file(more.join("Clock.app")).unwrap();
        // A name the volume could not take.
        fs::write(more.join("a..b"), "x").ok();
        fs::write(more.join("what is this?.txt"), "x").ok();
        fs::create_dir_all(more.join("1").join("2").join("3").join("4")).unwrap();
        fs::write(more.join("1").join("2").join("3").join("4").join("deep.txt"), "x").unwrap();
        let error = pack(&folder.join("clock"), Some(&more)).unwrap_err();
        assert!(error.contains("more than 3 folders"), "{error}");
        fs::remove_dir_all(more.join("1")).unwrap();
        // A note that says too little for a package.
        fs::write(folder.join("nameless"), program("abi = 1\nid = clock\nversion = 1.0.0\nwindow = 1x1\n")).unwrap();
        let error = pack(&folder.join("nameless"), None).unwrap_err();
        assert!(error.contains("cannot be packed: "), "{error}");
        fs::remove_dir_all(&folder).unwrap();
    }
}
