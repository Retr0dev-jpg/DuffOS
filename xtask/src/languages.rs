//! The languages other than English that go on the volume: the folders
//! `languages` of the system and of its programs, put together.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use duffos_lang::files;

use crate::programs::{self, Program};
use crate::{Paths, Result};

/// The folder of the languages, in both repositories.
pub const FOLDER: &str = "languages";

/// A file of a language: where it goes on the volume, and what is in it.
pub type LanguageFile = (String, String);

/// The files of all languages of the system and of its programs. One of
/// `programs` that goes on the volume as a package has its texts in there, and
/// brings them when it is installed.
pub fn all(paths: &Paths, programs: &[Program]) -> Result<Vec<LanguageFile>> {
    let packed: Vec<&str> = programs.iter().filter_map(|program| program.packed.as_deref()).collect();
    read(&[&paths.root, &programs::folder(paths)?], &packed)
}

/// The files of the languages, in the order of their paths, but for those of
/// the programs whose ids are `packed`. `repositories` are the folders of the
/// system and of the programs. Where both have a file of the same name, there
/// is one on the volume, with the lines of the later one last.
fn read(repositories: &[&Path], packed: &[&str]) -> Result<Vec<LanguageFile>> {
    let mut found = BTreeMap::<String, String>::new();
    for repository in repositories {
        let folder = repository.join(FOLDER);
        // One of the two may have nothing to translate.
        if !folder.is_dir() {
            continue;
        }
        for (tag, language) in entries(&folder)? {
            if !language.is_dir() {
                continue;
            }
            for (name, file) in entries(&language)? {
                let Some(name) = name.strip_suffix(files::ENDING).filter(|name| !packed.contains(name)) else {
                    continue;
                };
                let text = fs::read_to_string(&file).map_err(|error| format!("cannot read {}: {error}", file.display()))?;
                let joined = found.entry(files::path(&tag, name)).or_default();
                if !joined.is_empty() {
                    joined.push('\n');
                }
                joined.push_str(&text);
            }
        }
    }
    Ok(found.into_iter().collect())
}

/// What is in a folder: names and paths.
fn entries(folder: &Path) -> Result<Vec<(String, PathBuf)>> {
    let listed = fs::read_dir(folder).map_err(|error| format!("cannot read {}: {error}", folder.display()))?;
    listed
        .map(|entry| {
            let path = entry?.path();
            let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
            Ok((name.to_string(), path))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_both_have_is_one_file() {
        let folder = std::env::temp_dir().join(format!("duffos-languages-{}", std::process::id()));
        let write = |path: &str, text: &str| {
            let path = folder.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        write("system/languages/README.md", "Not a language.");
        write("system/languages/it/language.txt", "name = Italiano\n");
        write("system/languages/it/common.txt", "\"Close\" = \"Chiudi\"");
        write("system/languages/it/notes.md", "Not a file of a language.");
        write("programs/languages/it/common.txt", "\"Clock\" = \"Orologio\"\n");
        write("programs/languages/it/notepad.txt", "\"Stop\" = \"Ferma\"\n");
        // This one goes into the package of its program.
        write("programs/languages/it/clock.txt", "\"Stop\" = \"Ferma\"\n");
        let read = read(&[&folder.join("system"), &folder.join("programs"), &folder.join("nothing")], &["clock"]);
        fs::remove_dir_all(&folder).unwrap();
        let file = |name: &str, text: &str| (format!("/System/Languages/it/{name}.txt"), text.to_string());
        assert_eq!(
            read.unwrap(),
            [
                file("common", "\"Close\" = \"Chiudi\"\n\"Clock\" = \"Orologio\"\n"),
                file("language", "name = Italiano\n"),
                file("notepad", "\"Stop\" = \"Ferma\"\n"),
            ]
        );
    }
}
