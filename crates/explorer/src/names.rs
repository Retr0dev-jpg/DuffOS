//! Names of files and folders: checking the ones that are typed, and
//! finding ones that are not taken yet.

use alloc::format;
use alloc::string::String;

use duffos_lang::{tf, tr};

/// The longest name the disk can store, in characters.
const MAX_LENGTH: usize = 255;
/// The characters that cannot be part of a name.
const FORBIDDEN: &str = "\\/:*?\"<>|";

/// Says what is wrong with a name the user typed, in plain words and in the
/// language in use; `Ok` if it can be used.
pub fn check(name: &str) -> Result<(), &'static str> {
    if name.trim().is_empty() {
        return Err(tr("Type a name first."));
    }
    if name.chars().any(|ch| FORBIDDEN.contains(ch) || ch.is_control()) {
        return Err(tr("A name cannot contain any of these:  \\ / : * ? \" < > |"));
    }
    if name.trim_matches(|ch| ch == '.' || ch == ' ').is_empty() {
        return Err(tr("A name needs more than dots."));
    }
    if name.ends_with('.') {
        return Err(tr("A name cannot end with a dot."));
    }
    if name.chars().count() > MAX_LENGTH {
        return Err(tr("This name is too long."));
    }
    Ok(())
}

/// Splits a name into what comes before its ending and the ending with
/// its dot: `("Welcome", ".txt")`. A name without an ending has an empty
/// one; a dot at the very start does not begin an ending.
pub fn split(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    }
}

/// The name with the ending of text files, if it has no ending of its own.
pub fn with_text_ending(name: &str) -> String {
    let name = name.trim();
    if split(name).1.is_empty() {
        format!("{name}.txt")
    } else {
        String::from(name)
    }
}

/// The name with a number in front of its ending: "notes 2.txt", and without one
/// below two. A name that has no room for that loses letters in front of it, as
/// many as it takes.
pub fn numbered(name: &str, number: u32) -> String {
    // Behind a dot can be half a sentence. Where room is short that is no ending.
    const LONGEST_ENDING: usize = 16;
    let units = |text: &str| text.encode_utf16().count();
    let put = |stem: &str, ending: &str| {
        if number < 2 { format!("{stem}{ending}") } else { format!("{stem} {number}{ending}") }
    };
    let (stem, ending) = split(name);
    let whole = put(stem, ending);
    if units(&whole) <= MAX_LENGTH {
        return whole;
    }
    let (stem, ending) = if ending.len() > LONGEST_ENDING { (name, "") } else { (stem, ending) };
    let mut room = MAX_LENGTH - units(&put("", ending));
    let fits = |ch: &char| {
        let left = room.checked_sub(ch.len_utf16());
        room = left.unwrap_or(0);
        left.is_some()
    };
    put(&stem.chars().take_while(fits).collect::<String>(), ending)
}

/// A name like `wanted` that is not taken: `wanted` itself, or else with a
/// number in front of its ending: "New folder 2", "New text file 2.txt".
/// `taken` says whether a name is in use. For names on a volume, which can fail
/// to answer, there is [`crate::ops::free_path`].
pub fn free(wanted: &str, taken: &mut dyn FnMut(&str) -> bool) -> String {
    let mut number = 1;
    loop {
        let name = numbered(wanted, number);
        if !taken(&name) {
            return name;
        }
        number += 1;
    }
}

/// A name for a copy that goes next to the thing it is a copy of:
/// "Welcome - copy.txt", then "Welcome - copy 2.txt". The file is called so in
/// the language in use, for good: it is a name like one the user has typed.
pub fn copy_of(name: &str, taken: &mut dyn FnMut(&str) -> bool) -> String {
    let (stem, ending) = split(name);
    free(&(tf!("{name} - copy", name = stem) + ending), taken)
}

/// A name for a thing that comes back from the Recycle Bin to a place
/// where its name is taken: "Welcome - restored.txt", then "Welcome -
/// restored 2.txt". In the language in use, as [`copy_of`].
pub fn restored(name: &str, taken: &mut dyn FnMut(&str) -> bool) -> String {
    let (stem, ending) = split(name);
    free(&(tf!("{name} - restored", name = stem) + ending), taken)
}
