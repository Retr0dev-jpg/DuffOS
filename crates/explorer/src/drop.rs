//! What letting go of things that are dragged would do.
//!
//! Files and folders are taken with the mouse in one place and let go over
//! a folder: over the list that shows it, over its row, over its icon. They
//! are moved there, or copied if the folder is on another volume; Ctrl and
//! Shift say which of the two it is to be ([`Wish`]). Some places take
//! nothing, and the rule for that is the same wherever the things are let go,
//! so it is here, where the tests of the build machine reach it. It looks at
//! the paths alone: what the disk says to the move or the copy itself is found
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

/// What somebody who drags things says with the keys that are held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
    /// Nothing: things are moved within a volume, and copied to another one.
    /// A stick that is taken along should not take the only copy with it.
    None,
    Move,
    Copy,
}

impl Wish {
    /// What Ctrl and Shift say. Both together say a copy, which takes nothing
    /// away from anywhere.
    pub fn of(ctrl: bool, shift: bool) -> Wish {
        match (ctrl, shift) {
            (true, _) => Wish::Copy,
            (false, true) => Wish::Move,
            (false, false) => Wish::None,
        }
    }
}

/// What letting go of `sources` over the folder `into` would do, with the
/// keys that say `wish`.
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
pub fn into_folder(sources: &[String], into: &str, wish: Wish) -> Dropping {
    if sources.is_empty() || sources.iter().any(|source| inside(into, source)) {
        return Dropping::Nothing;
    }
    let copies = match wish {
        Wish::Copy => true,
        Wish::Move => false,
        Wish::None => !sources.iter().all(|source| path::on_one_volume(source, into)),
    };
    if copies {
        return Dropping::Copy;
    }
    if sources.iter().all(|source| path::parent(source).eq_ignore_ascii_case(into)) {
        return Dropping::Nothing;
    }
    Dropping::Move
}
