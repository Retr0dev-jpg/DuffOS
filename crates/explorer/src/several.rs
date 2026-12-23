//! The words for what is done with the things that are chosen, whether
//! that is one thing or several.
//!
//! The File Explorer and the Desktop ask the same questions and say the
//! same things, because both take their words from here. One thing is
//! called by its name ("Deleted notes.txt."), several by their number
//! ("Deleted 3 things."), and a question that cannot be taken back names
//! what it is about.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_lang::{t, tf, tr};

use crate::ops::Measure;
use crate::words;

/// The names a sentence spells out before it says "and so many more".
const LISTED: usize = 3;

/// A question, or something to tell: what stands above it, and the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words {
    pub title: String,
    pub text: String,
}

impl Words {
    pub fn new(title: &str, text: String) -> Self {
        Self {
            title: String::from(title),
            text,
        }
    }
}

/// What a folder holds, in words: "3 files, 1 folder".
pub fn contents(measure: Measure) -> String {
    let count = |number: u32, one: &str, many: &str| match number {
        1 => format!("1 {one}"),
        number => format!("{number} {many}"),
    };
    match (measure.files, measure.folders) {
        (0, 0) => String::from("Nothing"),
        (files, 0) => count(files, "file", "files"),
        (0, folders) => count(folders, "folder", "folders"),
        (files, folders) => format!("{}, {}", count(files, "file", "files"), count(folders, "folder", "folders")),
    }
}

/// A size in round numbers and to the byte.
pub fn both_sizes(bytes: u64) -> String {
    format!("{} ({})", words::size(bytes), words::exact_size(bytes))
}

/// What one thing or several are called in a sentence about all of them:
/// the name of the one, or "3 things".
pub fn called(names: &[&str]) -> String {
    match names {
        [one] => String::from(*one),
        many => format!("{} things", many.len()),
    }
}

/// The names of several things in a sentence: "a", "a and b", "a, b and
/// c", and from five on "a, b, c and 2 more".
pub fn listed(names: &[&str]) -> String {
    match names {
        [] => String::from("nothing"),
        [one] => String::from(*one),
        [first @ .., last] if names.len() <= LISTED + 1 => format!("{} and {last}", first.join(", ")),
        many => format!("{} and {} more", many[..LISTED].join(", "), many.len() - LISTED),
    }
}

/// The question before something is deleted for good. `things` are the
/// names of what is chosen and whether each is a folder; `inside` is what
/// all of them hold together, the files among them counted as files and
/// the folders among them not counted.
pub fn delete_question(things: &[(&str, bool)], inside: Measure) -> Words {
    match things {
        [(name, true)] => {
            let inside = if inside.files + inside.folders > 0 {
                format!(" and everything in it ({})", contents(inside).to_lowercase())
            } else {
                String::new()
            };
            Words::new(
                "Delete this folder?",
                format!("Do you want to delete the folder {name}{inside}? It cannot be brought back."),
            )
        }
        [(name, false)] => Words::new(
            "Delete this file?",
            format!("Do you want to delete {name}? It cannot be brought back."),
        ),
        many => {
            let names: Vec<&str> = many.iter().map(|(name, _)| *name).collect();
            let files = many.iter().filter(|(_, folder)| !folder).count() as u32;
            // Only what the folders hold is news: the files are named.
            let inside = if inside.files > files || inside.folders > 0 {
                let held = Measure {
                    files: inside.files - files.min(inside.files),
                    ..inside
                };
                format!(", and what the folders among them hold ({})", contents(held).to_lowercase())
            } else {
                String::new()
            };
            Words::new(
                &format!("Delete these {} things?", many.len()),
                format!("Do you want to delete {}{inside}? They cannot be brought back.", listed(&names)),
            )
        }
    }
}

/// What the status line says when things were deleted.
pub fn deleted(names: &[&str]) -> String {
    format!("Deleted {}.", called(names))
}

/// What is said when one of the things could not be deleted: `why` are
/// the words for what the disk said.
pub fn not_deleted(name: &str, why: &str) -> Words {
    Words::new("Not everything was deleted", format!("{name} could not be deleted. {why}"))
}

/// What the status line says when things were copied, or cut.
pub fn copied(names: &[&str], cut: bool) -> String {
    match (names, cut) {
        ([one], true) => format!("{one} moves to where you paste it."),
        ([one], false) => format!("Copied {one}. Paste it where you want the copy."),
        (many, true) => format!("{} things move to where you paste them.", many.len()),
        (many, false) => format!("Copied {} things. Paste them where you want the copies.", many.len()),
    }
}

/// What the status line says when things were pasted: `names` are the
/// names they have where they are now.
pub fn pasted(names: &[&str], cut: bool) -> String {
    match (names, cut) {
        ([one], true) => format!("Moved {one} here."),
        ([one], false) => format!("Pasted {one}."),
        (many, true) => format!("Moved {} things here.", many.len()),
        (many, false) => format!("Pasted {} things.", many.len()),
    }
}

/// What the status line says when things that were dragged were let go
/// over a folder: `names` are the names they have there, `moved` says that
/// they were moved and not copied, and `folder` is what the folder is
/// called if it is not the one the line stands under.
pub fn dropped(names: &[&str], moved: bool, folder: Option<&str>) -> String {
    let done = if moved { "Moved" } else { "Copied" };
    match folder {
        Some(folder) => format!("{done} {} to {folder}.", called(names)),
        None => format!("{done} {} here.", called(names)),
    }
}

/// What is said when there is nothing to paste.
pub const NOTHING_TO_PASTE: &str = "There is nothing to paste. Copy or cut a file or a folder first.";

/// What is said when something is to be done with what is chosen, and
/// nothing is chosen.
pub const NOTHING_CHOSEN: &str = "Select a file or a folder first.";

/// What is said when a name is to be given and more than one thing is
/// chosen.
pub const ONE_NAME_AT_A_TIME: &str = "A name is given to one thing at a time. Select one file or folder.";

/// What is said when a name is taken: `place` is where, "in this folder"
/// or "on the desktop".
pub fn name_taken(name: &str, place: &str) -> Words {
    Words::new(
        "This name is taken",
        format!("There is already something called {name} {place}. Choose another name."),
    )
}

/// What is said when more things are to be opened at once than `most`.
pub fn too_many_to_open(count: usize, most: usize) -> Words {
    Words::new(
        "That is a lot to open at once",
        format!("{count} things are selected. Select {most} or fewer to open them together."),
    )
}

// --- The Recycle Bin -------------------------------------------------------------

/// What the status line says when things went to the Recycle Bin.
pub fn binned(names: &[&str]) -> String {
    format!("Moved {} to the Recycle Bin.", called(names))
}

/// The question when the volume has no room for what the bin writes down
/// about a thing: `names` are the things that did not go. The heading and
/// the text are one sentence, read one after the other.
pub fn bin_full_question(names: &[&str]) -> Words {
    let them = if names.len() == 1 { "it" } else { "them" };
    Words::new(
        "The volume is full",
        format!("{} cannot go to the Recycle Bin. Delete {them} for good?", listed(names)),
    )
}

/// The question about a shortcut that leads nowhere: `missing` says what
/// it led to, in a sentence, and the question is whether the shortcut is
/// to go to the bin.
pub fn nowhere_question(title: &str, missing: &str) -> Words {
    Words::new(title, format!("{missing} Delete the shortcut? It goes to the Recycle Bin."))
}

/// The answers to [`nowhere_question`]: the first deletes.
pub const NOWHERE_ANSWERS: [&str; 2] = [t!("Delete"), t!("Keep")];

/// What the status line says when a shortcut was put on the desktop: `to`
/// is what it leads to, `called` what its icon is called there, which is
/// something else where the name was taken.
pub fn shortcut_made(to: &str, called: &str) -> String {
    if to == called {
        tf!("A shortcut to {to} is on the desktop now.", to = to)
    } else {
        tf!("A shortcut to {to} is on the desktop now, called {called}.", to = to, called = called)
    }
}

/// What is said when a shortcut could not be put on the desktop: `why`
/// are the words for what the disk said.
pub fn no_shortcut(to: &str, why: &str) -> Words {
    Words::new(
        tr("The shortcut was not made"),
        tf!("A shortcut to {to} could not be put on the desktop. {why}", to = to, why = why),
    )
}

/// What is said when one of the things could not be moved to the bin:
/// `why` are the words for what the disk said.
pub fn not_binned(name: &str, why: &str) -> Words {
    Words::new(
        "Not everything was deleted",
        format!("{name} could not be moved to the Recycle Bin. {why}"),
    )
}

/// What the status line says when things came back from the bin.
pub fn restored(names: &[&str]) -> String {
    format!("Restored {}.", called(names))
}

/// The question when a thing comes back to a place where its name is
/// taken: `place` is the folder, as the user reads it, and `other` the
/// name the thing would get beside the one that is there.
pub fn restore_taken(name: &str, place: &str, other: &str) -> Words {
    Words::new(
        "This name is taken",
        format!("There is already something called {name} in {place}. Keep both? The one that comes back is then called {other}."),
    )
}

/// What is said when one of the things could not be brought back.
pub fn not_restored(name: &str, why: &str) -> Words {
    Words::new("Not everything was restored", format!("{name} could not be restored. {why}"))
}

/// The question before the bin is emptied: how many things it holds, and
/// what they hold together.
pub fn empty_question(things: usize, inside: Measure) -> Words {
    let (what, they) = match things {
        1 => (String::from("the one thing"), "It"),
        more => (format!("the {more} things"), "They"),
    };
    Words::new(
        "Empty the Recycle Bin?",
        format!(
            "Do you want to delete {what} in the Recycle Bin for good ({}, {})? {they} cannot be brought back.",
            contents(inside).to_lowercase(),
            words::size(inside.bytes)
        ),
    )
}

/// What the status line says when the bin was emptied.
pub fn emptied(things: u32) -> String {
    match things {
        1 => String::from("Emptied the Recycle Bin: 1 thing is gone."),
        more => format!("Emptied the Recycle Bin: {more} things are gone."),
    }
}

/// What is said when the bin is to be emptied and holds nothing.
pub const BIN_IS_EMPTY: &str = "The Recycle Bin is empty.";

/// What is said when something is asked of a thing in the bin that is
/// done with files where they belong.
pub const RESTORE_IT_FIRST: &str = "This is in the Recycle Bin. Restore it first.";

/// What is said when something is to be made in the bin, or pasted into
/// it.
pub const BIN_TAKES_DELETED: &str = "Things come into the Recycle Bin by being deleted.";
