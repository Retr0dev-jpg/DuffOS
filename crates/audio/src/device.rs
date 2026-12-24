//! What a device for sound is called: by the place where the sound comes out, and by what
//! that place belongs to. "Headphones of Intel HD Audio".
//!
//! The names are English. They are in the log, in the registry, where the device stands
//! that the user has chosen, and programs are told them. [`shown`] is what people read.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_lang::{tf, tr};

use crate::codec::Place;

/// What is between the place and what it belongs to.
const OF: &str = " of ";

/// The name of a place at a device.
pub fn name(place: Place, device: &str) -> String {
    alloc::format!("{place}{OF}{device}")
}

/// Tells devices apart that have the same name: the second of them gets a (2) behind its
/// name, and so on.
pub fn numbered(names: &mut [String]) {
    let plain: Vec<String> = names.to_vec();
    for (at, name) in names.iter_mut().enumerate() {
        let before = plain[..at].iter().filter(|other| **other == plain[at]).count();
        if before > 0 {
            *name = alloc::format!("{name} ({})", before + 1);
        }
    }
}

/// The place in a name, and what follows it. `None` if it is not made as [`name`] does it.
pub fn parts(name: &str) -> Option<(Place, &str)> {
    let of = |place: Place| Some((place, name.strip_prefix(place.name())?.strip_prefix(OF)?));
    Place::ALL.into_iter().find_map(of)
}

/// The name of a device in the language in use. What is no place stays as it is.
pub fn shown(name: &str) -> String {
    match parts(name) {
        Some((place, device)) => tf!("{place} of {device}", place = tr(place.name()), device = device),
        None => name.into(),
    }
}

/// The same in a word, where there is no room for more: the place alone.
pub fn shown_short(name: &str) -> &str {
    parts(name).map_or(name, |(place, _)| tr(place.name()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_comes_apart_again() {
        for place in Place::ALL {
            let name = name(place, "Intel HD Audio (2)");
            assert_eq!(parts(&name), Some((place, "Intel HD Audio (2)")), "{name}");
            assert_eq!((shown(&name), shown_short(&name)), (name.clone(), place.name()));
        }
        for other in ["Speaker", "Speaker of", "Speakers of one", "of one", ""] {
            assert_eq!((parts(other), shown(other).as_str(), shown_short(other)), (None, other, other));
        }
    }

    #[test]
    fn the_same_name_twice_gets_a_number() {
        let mut names = ["Speaker of A", "Line output of A", "Speaker of A", "Speaker of B", "Speaker of A"].map(String::from);
        numbered(&mut names);
        let expected = ["Speaker of A", "Line output of A", "Speaker of A (2)", "Speaker of B", "Speaker of A (3)"];
        assert_eq!(names, expected);
    }
}
