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
    parts.page(name)
}
