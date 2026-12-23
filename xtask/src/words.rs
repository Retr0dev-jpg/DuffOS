//! `cargo xtask words`: whether every text of the system and its programs has
//! its translation.
//!
//! What looks is in `duffos_lang::host`, for the tool of the programs' folder
//! has the same command. It is a test here as well, so that `cargo test` fails
//! when a text is new and has no Italian yet.

use std::fs;

use duffos_kcore::keyboard::layout;
use duffos_lang::Locale;
use duffos_lang::host::{self, Report};

use crate::{Paths, Result, programs};

fn look(paths: &Paths) -> Result<Report> {
    Ok(host::check(&paths.root, &programs::folder(paths)?)?)
}

/// The languages that go with a keyboard whose layout the system does not have.
/// Only this repository says what a language is, and only here the layouts are
/// known.
fn without_keyboard(paths: &Paths) -> Result<Vec<String>> {
    let mut found = Vec::new();
    for folder in fs::read_dir(paths.root.join("languages"))? {
        let path = folder?.path().join("language.txt");
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let (locale, _) = Locale::parse(&text);
        if layout::by_id(locale.layout()).is_none() {
            let there_are: Vec<&str> = layout::ALL.iter().map(|layout| layout.id).collect();
            let there_are = there_are.join(", ");
            found.push(format!("{}: there is no keyboard layout {:?} ({there_are})", path.display(), locale.layout()));
        }
    }
    Ok(found)
}

/// Says what the languages lack. It is an error if they lack anything.
pub fn run(paths: &Paths) -> Result<()> {
    let report = look(paths)?;
    print!("{report}");
    if let Some(first) = without_keyboard(paths)?.into_iter().next() {
        return Err(first.into());
    }
    if report.is_complete() { Ok(()) } else { Err("not every text has its translation".into()) }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use duffos_gfx::font::{CELL_H, file_of, give, rasterize};

    use super::*;
    use crate::fonts;

    /// The folders of all languages, of both repositories. `None` where the
    /// programs are not beside this one, and there is nothing to be held
    /// against the sources.
    fn languages() -> Option<Vec<PathBuf>> {
        let paths = crate::paths();
        let programs = programs::folder(&paths).map_err(|error| println!("Not looked at: {error}")).ok()?;
        let inside = |folder: PathBuf| {
            let entries = fs::read_dir(folder).into_iter().flatten();
            entries.map(|entry| entry.unwrap().path()).collect::<Vec<_>>()
        };
        let folders = [paths.root, programs].into_iter().flat_map(|root| inside(root.join("languages")));
        Some(folders.filter(|folder| folder.is_dir()).flat_map(inside).collect())
    }

    #[test]
    fn every_text_has_its_translation() {
        if languages().is_none() {
            return;
        }
        let report = look(&crate::paths()).unwrap();
        assert!(report.is_complete(), "{report}");
        assert!(report.languages.iter().any(|language| language.tag == "it"), "{report}");
    }

    #[test]
    fn every_language_has_a_keyboard() {
        assert_eq!(without_keyboard(&crate::paths()).unwrap(), Vec::<String>::new());
    }

    #[test]
    fn whatever_a_keyboard_types_has_a_picture() {
        let (_, font) = fonts::files().find(|(path, _)| *path == file_of(CELL_H)).unwrap();
        assert!(give(CELL_H, Some(font)).is_some());
        for layout in &layout::ALL {
            for ch in ('!'..='\u{2122}').filter(|&ch| ch != '?' && layout.key_for(ch).is_some()) {
                assert!(rasterize(ch) != rasterize('?'), "{}: there is no picture of {ch:?}", layout.name);
            }
        }
    }

    /// What the font has no picture of is drawn as a question mark.
    #[test]
    fn every_character_of_a_translation_has_a_picture() {
        let (_, font) = fonts::files().find(|(path, _)| *path == file_of(CELL_H)).unwrap();
        assert!(give(CELL_H, Some(font)).is_some());
        for file in languages().unwrap_or_default() {
            let text = fs::read_to_string(&file).unwrap();
            for ch in text.chars().filter(|&ch| ch != '\n' && ch != '?') {
                assert!(rasterize(ch) != rasterize('?'), "{}: there is no picture of {ch:?}", file.display());
            }
        }
    }
}
