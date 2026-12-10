//! What letting go of things that are dragged would do.
//!
//! Files and folders are taken with the mouse in one place and let go over
//! a folder: over the list that shows it, over its row, over its icon. They
//! are moved there, or copied if Ctrl is held. Some places take nothing,
//! and the rule for that is the same wherever the things are let go, so it
//! is here, where the tests of the build machine reach it. It looks at the
//! paths alone: what the disk says to the move or the copy itself is found
//! out when it is made ([`crate::ops::paste`]).

use alloc::string::String;

use duffos_fs::path;

use crate::inside;

/// What letting go of things over a folder would do with them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dropping {
    /// The folder takes nothing of this.
    Nothing,
    /// The things are moved into the folder.
    Move,
    /// They are copied into it.
    Copy,
}

/// What letting go of `sources` over the folder `into` would do; `copy`
/// says that the key for a copy is held.
///
/// Nothing is taken
/// * if there is nothing;
/// * by a folder that is one of the things, or lies inside one of them: a
///   folder does not go into itself, and nothing goes onto something that
///   is carried with it;
/// * for a move, by the folder all the things lie in already: they are
///   where they would go.
///
/// A copy into the folder a thing lies in is taken: the copy gets a name
/// of its own there, as a pasted one does.
pub fn into_folder(sources: &[String], into: &str, copy: bool) -> Dropping {
    if sources.is_empty() || sources.iter().any(|source| inside(into, source)) {
        return Dropping::Nothing;
    }
    if copy {
        return Dropping::Copy;
    }
    if sources.iter().all(|source| path::parent(source).eq_ignore_ascii_case(into)) {
        return Dropping::Nothing;
    }
    Dropping::Move
}
