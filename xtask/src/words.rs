//! `cargo xtask words`: whether every text of the system and its programs has
//! its translation.
//!
//! What looks is in `duffos_lang::host`, for the tool of the programs' folder
//! has the same command. It is a test here as well, so that `cargo test` fails
//! when a text is new and has no Italian yet.

use duffos_lang::host::{self, Report};

use crate::{Paths, Result, programs};

fn look(paths: &Paths) -> Result<Report> {
    Ok(host::check(&paths.root, &programs::folder(paths)?)?)
}

/// Says what the languages lack. It is an error if they lack anything.
pub fn run(paths: &Paths) -> Result<()> {
    let report = look(paths)?;
    print!("{report}");
    if report.is_complete() { Ok(()) } else { Err("not every text has its translation".into()) }
}

#[cfg(test)]
mod tests {
    use std::fs;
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
