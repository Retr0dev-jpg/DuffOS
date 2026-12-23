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

/// A name like `wanted` that is not taken: `wanted` itself, or else with a
/// number in front of its ending: "New folder 2", "New text file 2.txt".
/// `taken` says whether a name is in use.
pub fn free(wanted: &str, taken: &mut dyn FnMut(&str) -> bool) -> String {
    if !taken(wanted) {
        return String::from(wanted);
    }
    let (stem, ending) = split(wanted);
    let mut number = 2;
    loop {
        let name = format!("{stem} {number}{ending}");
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
