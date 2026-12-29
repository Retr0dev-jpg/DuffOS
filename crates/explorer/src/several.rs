//! The words for what is done with the things that are chosen, whether
//! that is one thing or several.
//!
//! The File Explorer and the Desktop ask the same questions and say the
//! same things, because both take their words from here. One thing is
//! called by its name ("Deleted notes.txt."), several by their number
//! ("Deleted 3 things."), and a question that cannot be taken back names
//! what it is about.
//!
//! All of it is in the language in use. A question and what is told in a
//! window of its own are [`Words`]; what a status line says when something is
//! done is a [`Said`], which has the English for the log and the tests too.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::Timestamp;
use duffos_lang::{Plain, Said, said, t, tf, tr};

use duffos_fs::path;

use crate::ops::{LeftOut, Measure};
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

/// How many files and folders there are, in words; `None` for none.
/// Where a part of a folder cannot be read, that there may be more is said with them.
fn counted(measure: Measure) -> Option<String> {
    let files = match measure.files {
        0 => None,
        1 => Some(String::from(tr("1 file"))),
        files => Some(tf!("{count} files", count = files)),
    };
    let folders = match measure.folders {
        0 => None,
        1 => Some(String::from(tr("1 folder"))),
        folders => Some(tf!("{count} folders", count = folders)),
    };
    let counted = match (files, folders) {
        (Some(files), Some(folders)) => Some(format!("{files}, {folders}")),
        (files, folders) => files.or(folders),
    };
    match (counted, measure.missing) {
        (counted, None) => counted,
        (Some(counted), Some(_)) => Some(tf!("{contents}, and what cannot be read", contents = counted)),
        (None, Some(_)) => Some(String::from(tr("what cannot be read"))),
    }
}

/// What a folder holds, in words: "3 files, 1 folder", or "Nothing".
pub fn contents(measure: Measure) -> String {
    counted(measure).unwrap_or_else(|| String::from(tr("Nothing")))
}

/// The same inside of a sentence.
pub fn contents_inside(measure: Measure) -> String {
    counted(measure).unwrap_or_else(|| String::from(tr("nothing")))
}

/// A size in round numbers and to the byte.
pub fn both_sizes(bytes: u64) -> String {
    format!("{} ({})", words::size(bytes), words::exact_size(bytes))
}

/// What one thing or several are called together: the name of the one, or
/// "3 things".
pub fn called(names: &[&str]) -> Said {
    match names {
        [one] => Said::of(&Plain(one)),
        many => said!("{count} things", count = Plain(many.len())),
    }
}

/// The names of several things in a sentence: "a", "a and b", "a, b and
/// c", and from five on "a, b, c and 2 more".
pub fn listed(names: &[&str]) -> String {
    listed_of(names, names.len())
}

/// The same where there are `count` things and `names` has the first of them.
fn listed_of(names: &[&str], count: usize) -> String {
    match names {
        [] => String::from(tr("nothing")),
        [one] if count == 1 => String::from(*one),
        [first @ .., last] if count == names.len() && count <= LISTED + 1 => {
            tf!("{names} and {last}", names = first.join(", "), last = last)
        }
        many => {
            let named = many.len().min(LISTED);
            tf!("{names} and {count} more", names = many[..named].join(", "), count = count - named)
        }
    }
}

/// The question before something is deleted for good. `things` are the
/// names of what is chosen and whether each is a folder; `inside` is what
/// all of them hold together, the files among them counted as files and
/// the folders among them not counted.
pub fn delete_question(things: &[(&str, bool)], inside: Measure) -> Words {
    match things {
        [(name, true)] => Words::new(
            tr("Delete this folder?"),
            if inside.files + inside.folders > 0 {
                tf!(
                    "Do you want to delete the folder {name} and everything in it ({contents})? It cannot be brought back.",
                    name = name,
                    contents = contents_inside(inside)
                )
            } else {
                tf!("Do you want to delete the folder {name}? It cannot be brought back.", name = name)
            },
        ),
        [(name, false)] => Words::new(
            tr("Delete this file?"),
            tf!("Do you want to delete {name}? It cannot be brought back.", name = name),
        ),
        many => {
            let names: Vec<&str> = many.iter().map(|(name, _)| *name).collect();
            let files = many.iter().filter(|(_, folder)| !folder).count() as u32;
            // Only what the folders hold is news: the files are named.
            let text = if inside.files > files || inside.folders > 0 {
                let held = Measure {
                    files: inside.files - files.min(inside.files),
                    ..inside
                };
                tf!(
                    "Do you want to delete {names}, and what the folders among them hold ({contents})? They cannot be brought back.",
                    names = listed(&names),
                    contents = contents_inside(held)
                )
            } else {
                tf!("Do you want to delete {names}? They cannot be brought back.", names = listed(&names))
            };
            Words::new(&tf!("Delete these {count} things?", count = many.len()), text)
        }
    }
}

/// Why something is deleted for good that is on another disk than the bin:
/// what follows the question in [`delete_question`].
pub fn no_bin_on(disk: &str) -> String {
    tf!("Things on {disk} do not go to the Recycle Bin.", disk = disk)
}

/// What the status line says when things were deleted.
pub fn deleted(names: &[&str]) -> Said {
    match names {
        [one] => said!("Deleted {name}.", name = Plain(one)),
        many => said!("Deleted {count} things.", count = Plain(many.len())),
    }
}

/// What is said when one of the things could not be deleted: `why` are
/// the words for what the disk said.
pub fn not_deleted(name: &str, why: &str) -> Words {
    Words::new(
        tr("Not everything was deleted"),
        tf!("{name} could not be deleted. {why}", name = name, why = why),
    )
}

/// What the status line says when things were copied, or cut.
pub fn copied(names: &[&str], cut: bool) -> Said {
    match (names, cut) {
        ([one], true) => said!("{name} moves to where you paste it.", name = Plain(one)),
        ([one], false) => said!("Copied {name}. Paste it where you want the copy.", name = Plain(one)),
        (many, true) => said!("{count} things move to where you paste them.", count = Plain(many.len())),
        (many, false) => {
            said!("Copied {count} things. Paste them where you want the copies.", count = Plain(many.len()))
        }
    }
}

/// What the status line says when things were pasted: `names` are the
/// names they have where they are now.
pub fn pasted(names: &[&str], cut: bool) -> Said {
    match (names, cut) {
        (_, true) => dropped(names, true, None),
        ([one], false) => said!("Pasted {name}.", name = Plain(one)),
        (many, false) => said!("Pasted {count} things.", count = Plain(many.len())),
    }
}

/// What the status line says when things that were dragged were let go
/// over a folder: `names` are the names they have there, `moved` says that
/// they were moved and not copied, and `folder` is what the folder is
/// called if it is not the one the line stands under.
pub fn dropped(names: &[&str], moved: bool, folder: Option<&str>) -> Said {
    let count = Plain(names.len());
    match (names, folder, moved) {
        ([one], None, true) => said!("Moved {name} here.", name = Plain(one)),
        ([one], None, false) => said!("Copied {name} here.", name = Plain(one)),
        ([one], Some(folder), true) => said!("Moved {name} to {folder}.", name = Plain(one), folder = Plain(folder)),
        ([one], Some(folder), false) => said!("Copied {name} to {folder}.", name = Plain(one), folder = Plain(folder)),
        (_, None, true) => said!("Moved {count} things here.", count = count),
        (_, None, false) => said!("Copied {count} things here.", count = count),
        (_, Some(folder), true) => said!("Moved {count} things to {folder}.", count = count, folder = Plain(folder)),
        (_, Some(folder), false) => said!("Copied {count} things to {folder}.", count = count, folder = Plain(folder)),
    }
}

// --- What cannot be read -----------------------------------------------------------

/// The names of what was left out, in a sentence.
fn unread(left_out: &LeftOut) -> String {
    let names: Vec<String> = left_out
        .first()
        .iter()
        .map(|thing| match path::file_name(&thing.path) {
            Some(name) if thing.is_folder => tf!("a part of the folder {name}", name = name),
            Some(name) => String::from(name),
            None => String::from(tr("a part of the disk")),
        })
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    listed_of(&names, left_out.count())
}

/// What is said when a part of what was to be copied could not be read: `is_any` says that
/// there is a copy of the rest, and `why` are the words for what the disk said.
pub fn not_all_copied(left_out: &LeftOut, is_any: bool, why: &str) -> Words {
    Words::new(
        if is_any { tr("Not everything was copied") } else { tr("Nothing was copied") },
        tf!("This could not be read, and there is no copy of it: {things}. {why}", things = unread(left_out), why = why),
    )
}

/// Why something stays where it is that was to be moved to another disk: what cannot be read
/// of it would be gone.
pub fn stays(name: &str, left_out: &LeftOut, why: &str) -> String {
    tf!(
        "{name} stays where it is, because this cannot be read: {things}. Copy it instead to save the rest. {why}",
        name = name,
        things = unread(left_out),
        why = why
    )
}

/// What stands above the list of a folder that cannot be read whole.
pub fn not_whole(why: &str) -> String {
    tf!("Something in this folder cannot be read and is missing here. {why}", why = why)
}

// What stands in these constants is English, and is handed to `tr` by whoever
// shows it.

/// What is said when there is nothing to paste.
pub const NOTHING_TO_PASTE: &str = t!("There is nothing to paste. Copy or cut a file or a folder first.");

/// What is said when something is to be done with what is chosen, and
/// nothing is chosen.
pub const NOTHING_CHOSEN: &str = t!("Select a file or a folder first.");

/// What is said when a name is to be given and more than one thing is
/// chosen.
pub const ONE_NAME_AT_A_TIME: &str = t!("A name is given to one thing at a time. Select one file or folder.");

/// What is said when a name is taken: `place` is where, "in this folder"
/// or "on the desktop", in English and marked for the translators.
pub fn name_taken(name: &str, place: &'static str) -> Words {
    Words::new(
        tr("This name is taken"),
        tf!("There is already something called {name} {place}. Choose another name.", name = name, place = tr(place)),
    )
}

/// What is said when more things are to be opened at once than `most`.
pub fn too_many_to_open(count: usize, most: usize) -> Words {
    Words::new(
        tr("That is a lot to open at once"),
        tf!("{count} things are selected. Select {most} or fewer to open them together.", count = count, most = most),
    )
}

// --- The Recycle Bin -------------------------------------------------------------

/// What the status line says when things went to the Recycle Bin.
pub fn binned(names: &[&str]) -> Said {
    match names {
        [one] => said!("Moved {name} to the Recycle Bin.", name = Plain(one)),
        many => said!("Moved {count} things to the Recycle Bin.", count = Plain(many.len())),
    }
}

/// The question when the volume has no room for what the bin writes down
/// about a thing: `names` are the things that did not go. The heading and
/// the text are one sentence, read one after the other.
pub fn bin_full_question(names: &[&str]) -> Words {
    let text = match names {
        [one] => tf!("{name} cannot go to the Recycle Bin. Delete it for good?", name = one),
        many => tf!("{names} cannot go to the Recycle Bin. Delete them for good?", names = listed(many)),
    };
    Words::new(tr("The volume is full"), text)
}

/// The question about a shortcut that leads nowhere: `missing` says what
/// it led to, in a sentence, and the question is whether the shortcut is
/// to go to the bin.
pub fn nowhere_question(title: &str, missing: &str) -> Words {
    Words::new(title, tf!("{missing} Delete the shortcut? It goes to the Recycle Bin.", missing = missing))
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
        tr("Not everything was deleted"),
        tf!("{name} could not be moved to the Recycle Bin. {why}", name = name, why = why),
    )
}

/// What the status line says when things came back from the bin.
pub fn restored(names: &[&str]) -> Said {
    match names {
        [one] => said!("Restored {name}.", name = Plain(one)),
        many => said!("Restored {count} things.", count = Plain(many.len())),
    }
}

/// The question when a thing comes back to a place where its name is
/// taken: `place` is the folder, as the user reads it, and `other` the
/// name the thing would get beside the one that is there.
pub fn restore_taken(name: &str, place: &str, other: &str) -> Words {
    Words::new(
        tr("This name is taken"),
        tf!(
            "There is already something called {name} in {place}. Keep both? The one that comes back is then called {other}.",
            name = name,
            place = place,
            other = other
        ),
    )
}

/// Whether something newer may be lost when a file takes the place of the one that is
/// `there`: that one is newer, or as old, or nobody knows. A question about the two
/// then begins with the answer that keeps both, so that Enter alone does no harm.
/// FAT and archives keep a time in steps of two seconds, so nothing finer counts.
pub fn may_lose_newer(there: Option<Timestamp>, new: Option<Timestamp>) -> bool {
    let step = |time: Timestamp| Timestamp { second: time.second / 2 * 2, ..time };
    there.zip(new).is_none_or(|(there, new)| step(there) >= step(new))
}

/// What is said when one of the things could not be brought back.
pub fn not_restored(name: &str, why: &str) -> Words {
    Words::new(
        tr("Not everything was restored"),
        tf!("{name} could not be restored. {why}", name = name, why = why),
    )
}

/// The question before the bin is emptied: how many things it holds, and
/// what they hold together.
pub fn empty_question(things: usize, inside: Measure) -> Words {
    let (contents, size) = (contents_inside(inside), words::size(inside.bytes));
    let text = match things {
        1 => tf!(
            "Do you want to delete the one thing in the Recycle Bin for good ({contents}, {size})? It cannot be brought back.",
            contents = contents,
            size = size
        ),
        more => tf!(
            "Do you want to delete the {count} things in the Recycle Bin for good ({contents}, {size})? They cannot be brought back.",
            count = more,
            contents = contents,
            size = size
        ),
    };
    Words::new(tr("Empty the Recycle Bin?"), text)
}

/// What the status line says when the bin was emptied.
pub fn emptied(things: u32) -> Said {
    match things {
        1 => said!("Emptied the Recycle Bin: 1 thing is gone."),
        more => said!("Emptied the Recycle Bin: {count} things are gone.", count = Plain(more)),
    }
}

/// What is said when the bin is to be emptied and holds nothing.
pub const BIN_IS_EMPTY: &str = t!("The Recycle Bin is empty.");

/// What is said when something is asked of a thing in the bin that is
/// done with files where they belong.
pub const RESTORE_IT_FIRST: &str = t!("This is in the Recycle Bin. Restore it first.");

/// What is said when something is to be made in the bin, or pasted into
/// it.
pub const BIN_TAKES_DELETED: &str = t!("Things come into the Recycle Bin by being deleted.");
