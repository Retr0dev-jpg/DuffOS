//! Which folders and files somebody follows, and whether one of them may be different by now.
//!
//! Whoever shows a folder wants to hear of what happens in it, and not of what happens
//! anywhere else: a program that writes some thousand files would have it read again some
//! thousand times. So it asks for a number here before it looks, and once more later on. As
//! long as the number is the same, it would find what it has found.
//!
//! Nobody has to say that he follows a place, or that he does no longer. A place is known from
//! the moment somebody asks about it until it changes: then it is forgotten, and whoever asks
//! again hears a number that nobody has heard before. There is room for a certain number of
//! places, and the one that nobody has asked about for the longest time makes room for a new
//! one. Who asks about that one again looks once for nothing. So nothing here can grow without
//! an end, and nobody ever misses a change.

use alloc::string::String;
use alloc::vec::Vec;

use crate::name::names_equal;
use crate::path;

/// How many places are followed at once. A folder that is shown is one, and so is each thing
/// that a shortcut in it leads to.
const PLACES: usize = 512;

/// A folder or a file that somebody has asked about, and that has not changed since.
struct Place {
    /// The volume it is on, by a number that no other volume ever has.
    volume: u32,
    /// Where it is there. It says nothing about whether something is there.
    path: String,
    /// What whoever asks about it hears.
    number: u64,
    /// When it was asked about last, by [`Followed::asked`].
    asked: u64,
}

/// The places that somebody follows.
pub struct Followed {
    places: Vec<Place>,
    /// The next number. None is given out for two places, nor for one that has changed.
    next: u64,
    /// How often somebody has asked.
    asked: u64,
}

impl Followed {
    pub const fn new() -> Self {
        Self { places: Vec::new(), next: 1, asked: 0 }
    }

    /// A number that changes whenever what is at this place may have changed: the contents of
    /// a file, what is right in a folder, or that something is there at all. What happens
    /// further down in a folder does not count: nobody sees that who looks into it.
    pub fn number_of(&mut self, volume: u32, path: &str) -> u64 {
        self.asked += 1;
        let known = self.places.iter_mut().find(|place| place.volume == volume && is_same(&place.path, path));
        if let Some(place) = known {
            place.asked = self.asked;
            return place.number;
        }
        let number = self.next;
        self.next += 1;
        // Without memory for it the place is not followed. Whoever asks hears another number
        // each time then, and looks more often than he would have to.
        let mut own = String::new();
        if own.try_reserve_exact(path.len()).is_ok() && self.has_room() {
            own.push_str(path);
            self.places.push(Place { volume, path: own, number, asked: self.asked });
        }
        number
    }

    /// Makes room for one more place. Says whether there is.
    fn has_room(&mut self) -> bool {
        if self.places.len() < PLACES {
            return self.places.try_reserve_exact(PLACES - self.places.len()).is_ok();
        }
        let oldest = self.places.iter().enumerate().min_by_key(|(_, place)| place.asked).map(|(index, _)| index);
        if let Some(oldest) = oldest {
            self.places.swap_remove(oldest);
        }
        true
    }

    /// Something was done to what is at this path, or was tried: it may be there now or not be
    /// there any more, or be another thing than before.
    pub fn changed(&mut self, volume: u32, path: &str) {
        self.places.retain(|place| place.volume != volume || !concerns(path, &place.path));
    }

    /// Nothing is known any more to be what it was: a volume has come or gone, or was checked.
    pub fn everything_changed(&mut self) {
        self.places.clear();
    }
}

impl Default for Followed {
    fn default() -> Self {
        Self::new()
    }
}

/// Whether two parts of a path are the name of one thing, as far as that can be told without
/// the volume: FAT32 has short names beside the real ones, and they have a `~` in them.
fn may_be_same(a: &str, b: &str) -> bool {
    a.contains('~') || b.contains('~') || names_equal(a, b)
}

/// Whether two paths are the same as they are written.
fn is_same(a: &str, b: &str) -> bool {
    let (mut a, mut b) = (path::components(a), path::components(b));
    loop {
        match (a.next(), b.next()) {
            (None, None) => return true,
            (Some(a), Some(b)) if names_equal(a, b) => {}
            _ => return false,
        }
    }
}

/// Whether a change of what is at `changed` can be seen by somebody who looks at `place`: it
/// is that place, or something that it is in, or something right in it.
fn concerns(changed: &str, place: &str) -> bool {
    let (mut changed, mut place) = (path::components(changed), path::components(place));
    loop {
        match (changed.next(), place.next()) {
            (None, _) => return true,
            (Some(_), None) => return changed.next().is_none(),
            (Some(a), Some(b)) if may_be_same(a, b) => {}
            _ => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;

    /// Whether the number of a place is another one after a change of what is at `changed`.
    fn is_news(place: &str, changed: &str) -> bool {
        let mut followed = Followed::new();
        let before = followed.number_of(0, place);
        assert_eq!(followed.number_of(0, place), before);
        followed.changed(0, changed);
        followed.number_of(0, place) != before
    }

    #[test]
    fn a_folder_changes_with_what_is_right_in_it() {
        assert!(is_news("/Home/Desktop", "/Home/Desktop/letter.txt"));
        assert!(is_news("/Home/Desktop", "/home/DESKTOP/letter.txt"));
        assert!(is_news("/", "/Home"));
        // Something further down, beside it, or with a name that only begins the same.
        assert!(!is_news("/Home/Desktop", "/Home/Desktop/Trip/a.jpg"));
        assert!(!is_news("/Home/Desktop", "/Home/Many/1.txt"));
        assert!(!is_news("/Home/Desktop", "/Home/Desktop 2/1.txt"));
        assert!(!is_news("/Home/Desktop", "/Home/Desktops"));
        assert!(!is_news("/", "/Home/letter.txt"));
    }

    #[test]
    fn it_changes_with_itself_and_with_what_it_is_in() {
        assert!(is_news("/Home/Desktop", "/Home/Desktop"));
        assert!(is_news("/Home/Desktop", "/Home"));
        assert!(is_news("/Home/Desktop", "/"));
        assert!(is_news("/Home/letter.txt", "/Home/letter.txt"));
        assert!(!is_news("/Home/letter.txt", "/Home/other.txt"));
    }

    #[test]
    fn a_short_name_can_be_anything() {
        assert!(is_news("/Home/Programs of Anna", "/Home/PROGRA~1/a.txt"));
        assert!(is_news("/HOME~1/Desktop", "/Home/Desktop/a.txt"));
        assert!(!is_news("/Home/Desktop", "/Other/DESKTO~1/a.txt"));
    }

    #[test]
    fn a_volume_has_paths_of_its_own() {
        let mut followed = Followed::new();
        let (here, there) = (followed.number_of(0, "/A"), followed.number_of(7, "/A"));
        assert_ne!(here, there);
        followed.changed(7, "/A/1");
        assert_eq!(followed.number_of(0, "/A"), here);
        assert_ne!(followed.number_of(7, "/A"), there);
    }

    #[test]
    fn everything_is_news_after_a_volume_has_come() {
        let mut followed = Followed::new();
        let before = [followed.number_of(0, "/A"), followed.number_of(3, "/")];
        followed.everything_changed();
        let after = [followed.number_of(0, "/A"), followed.number_of(3, "/")];
        assert!(after.iter().all(|number| !before.contains(number)));
    }

    #[test]
    fn a_place_that_had_to_go_is_news() {
        let mut followed = Followed::new();
        let first = followed.number_of(0, "/first");
        let second = followed.number_of(0, "/second");
        // The first one is asked about again and again, the second one is not.
        for number in 0..2 * PLACES {
            followed.number_of(0, &format!("/{number}"));
            assert_eq!(followed.number_of(0, "/first"), first);
        }
        assert!(followed.places.len() <= PLACES);
        followed.changed(0, "/second/thing");
        assert_ne!(followed.number_of(0, "/second"), second);
    }

    #[test]
    fn no_number_comes_twice() {
        let mut followed = Followed::new();
        let mut seen = std::collections::BTreeSet::new();
        for round in 0..3 * PLACES {
            assert!(seen.insert(followed.number_of(0, &format!("/{round}"))));
            assert!(seen.insert(followed.number_of(0, "/A")));
            followed.changed(0, "/A/1");
        }
    }
}
