//! What others have written in DuffOS, and the licences they want beside it.
//!
//! Nearly every licence of a crate wants one thing: that its text, and the lines that say who has written the
//! crate, go wherever the crate goes, also as a part of a program that nobody can read any more. This crate finds
//! out which crates are in what is built ([`Workspace::add`]), collects their texts from the folders they lie
//! in ([`texts_of`]), and makes one file of them ([`Parts::page`]): `licences.txt`, which is on the volume of the
//! system and in every package.
//!
//! **It is a check as well.** A crate that names no licence, that stands under one nobody has looked at
//! ([`known::KNOWN`]), or whose folder has no text of it gets no line in that file, and there is no file then: what is
//! being built is not built.
//!
//! **What does not count**: what only the computer needs that builds DuffOS. The build tools, build scripts, and
//! the crates that write code while others are compiled are told apart by Cargo ([`Parts::helpers`]), and so is what
//! the lock files name and nothing uses ([`Parts::unused`]).
//!
//! Beside the crates there is one part more in everything, the library that comes with the compiler.
//!
//! This is for the build tools of the two repositories, and only runs where those do.

pub mod known;

mod cargo;
mod choice;
mod json;
mod page;
mod text;

use std::path::Path;

pub use cargo::{Helper, Part, Parts, Workspace};
pub use text::{Text, texts_of};

/// The file for one program: what is in this package of the workspace `folder` if Cargo builds it by itself for
/// `target`. `name` is what the program is called.
pub fn of_a_program(folder: &Path, package: &str, target: &str, name: &str) -> Result<String, String> {
    let mut parts = Parts::default();
    Workspace::read(folder, &[target])?.add(&mut parts, &[package], target)?;
    parts.add_the_sdk();
    parts.page(name)
}

/// The licences of DuffOS itself, in full: that of the system, and that of what goes into the programs of others.
const SYSTEM_TEXT: &str = include_str!("../../../LICENSE");
const SDK_TEXT: &str = include_str!("../../../LICENSE-MIT");

/// What stands at the beginning of the file of the system: whose DuffOS itself is, and what everybody may do with it.
pub const DUFFOS_ITSELF: &str = "\
DuffOS itself
-------------

Copyright (c) 2026 Retr0dev-jpg

DuffOS and its programs are free software. You may use them, copy them,
change them and hand them on under the GNU General Public License,
version 3. What programs are built with (the SDK), the samples and the
C library are under the MIT licence. There is no warranty, to the extent
that the law allows that. A program that only uses DuffOS may have any
licence. Both texts are at the end of this file.

The source: https://github.com/Retr0dev-jpg/DuffOS
            https://github.com/Retr0dev-jpg/DuffOS-Apps

";

/// The file of the system: what others have written in it, DuffOS itself, and the two licences of that.
pub fn of_the_system(parts: &Parts) -> Result<String, String> {
    let page = parts.page("DuffOS")?;
    let (introduction, theirs) = page.split_at(page.find(page::PARTS).ok_or("the page has no list of the parts")?);
    let title = "The licences of DuffOS itself";
    let line = "-".repeat(title.len());
    Ok(format!("{introduction}{DUFFOS_ITSELF}{theirs}\n{title}\n{line}\n\n{SDK_TEXT}\n{SYSTEM_TEXT}"))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    /// What a program of somebody else takes along may take along nothing that wants the program to be under
    /// the licence of the system.
    #[test]
    fn what_goes_into_programs_needs_nothing_of_the_system() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let is_free = |folder: &Path| fs::read_to_string(folder.join("Cargo.toml")).unwrap().contains("\nlicense = \"MIT\"\n");
        let crates = fs::read_dir(root.join("crates")).unwrap().map(|entry| entry.unwrap().path());
        let mut looked_at = 0;
        for folder in crates.chain([root.join("sdk")]).filter(|folder| folder.join("Cargo.toml").is_file() && is_free(folder)) {
            looked_at += 1;
            let manifest = fs::read_to_string(folder.join("Cargo.toml")).unwrap();
            let needed = manifest.split("\n[").filter(|section| section.starts_with("dependencies") || section.starts_with("target"));
            for path in needed.flat_map(str::lines).filter_map(|line| line.split_once("path = \"")?.1.split('"').next()) {
                assert!(is_free(&folder.join(path)), "{} needs {path}, which is not under the MIT licence", folder.display());
            }
        }
        assert_eq!(looked_at, 20);
    }

    #[test]
    fn the_file_of_the_system_ends_with_its_own_licences() {
        let page = of_the_system(&Parts::default()).unwrap();
        assert!(page.starts_with("DuffOS: what others have written in it\n"));
        let places = ["DuffOS itself\n", "The parts\n", "The licences of DuffOS itself\n", "Permission is hereby granted, free of charge", "GNU GENERAL PUBLIC LICENSE\n", "END OF TERMS AND CONDITIONS"];
        let found: Vec<usize> = places.iter().map(|words| page.find(words).unwrap()).collect();
        assert!(found.is_sorted(), "{found:?}");
        assert!(DUFFOS_ITSELF.lines().all(|line| line.chars().count() <= 72));
    }
}
