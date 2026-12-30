//! Whether what a program shows from the disks is still what is there.
//!
//! A program that shows a folder has to hear of what somebody else does to it. The system
//! counts what is done to all files together ([`fs::generation`]), which costs next to nothing
//! to ask, and says of a single folder or file whether something was done to that
//! ([`fs::changes`]). A [`Follower`] asks for both in the right order: a program that says what
//! it looks at, and before it looks, misses nothing, and does not look again because a file was
//! written anywhere else.
//!
//! ```ignore
//! follower.look_at([folder.as_str()]);
//! let entries = files::list(&folder)?;
//! // Later, a few times in a second:
//! if follower.has_news() {
//!     // Look again, from the top.
//! }
//! ```

use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::block::BlockError;
use duffos_fs::{FsError, path};

use crate::{Error, fs};

/// What the system says of a place: a number, and another one when it may have changed.
type Said = Result<u64, Error>;

/// A place a program has looked at.
struct Place {
    path: String,
    before: Said,
    /// What the system has said of the folder it is in, if it only matters whether something is
    /// there.
    folder: Option<Said>,
}

/// The places a program has looked at, and what the system has said about them before.
pub struct Follower {
    /// What [`fs::generation`] was when all of them were as they were found.
    generation: u64,
    places: Vec<Place>,
    /// It has looked at so much that every change counts.
    follows_everything: bool,
    /// Something was different once. That stays so until the program looks again.
    has_news: bool,
}

impl Follower {
    /// Nothing was looked at yet, so everything is news.
    pub const fn new() -> Self {
        Self { generation: 0, places: Vec::new(), follows_everything: false, has_news: true }
    }

    /// The program is about to look at these places, and at nothing that it has looked at
    /// before: folders, for what is right in them, and files.
    pub fn look_at<'a>(&mut self, places: impl IntoIterator<Item = &'a str>) {
        self.generation = fs::generation();
        (self.has_news, self.follows_everything) = (false, false);
        self.places.clear();
        for place in places {
            self.and_at(place);
        }
    }

    /// It is about to look at this one as well.
    pub fn and_at(&mut self, place: &str) {
        self.places.push(Place { path: place.into(), before: fs::changes(place), folder: None });
    }

    /// It is about to look whether there is something at this place, and does not look into it
    /// if that is a folder: what comes into the folder or goes out of it is no news.
    pub fn and_whether_there_is(&mut self, place: &str) {
        let folder = Some(fs::changes(path::parent(place)));
        self.places.push(Place { path: place.into(), before: fs::changes(place), folder });
    }

    /// What it has just looked at could not be read. A reason that lies in the place is there until
    /// something is done to that. Any other one, such as no memory or a disk that does not answer, can
    /// be over at any time, and nothing says so: then every change is news, until the program has
    /// looked again. A place that is damaged, or that the disk cannot read, does not get better by being
    /// asked about: a disk that is wearing out would only die faster.
    pub fn was_refused(&mut self, error: FsError) {
        let is_of_the_place =
            matches!(error, FsError::NotFound | FsError::NotAFolder | FsError::NotAllowed(_) | FsError::Disk(BlockError::Removed));
        self.follows_everything |= !is_of_the_place && !error.is_of_one_place();
    }

    /// It is about to look at so many places, or at such, that every change is news: at how much
    /// room there is on a disk.
    pub fn and_at_everything(&mut self) {
        self.follows_everything = true;
    }

    /// Whether anything may be different from what the program has found.
    pub fn has_news(&mut self) -> bool {
        if self.has_news {
            return true;
        }
        let now = fs::generation();
        if now == self.generation {
            return false;
        }
        self.has_news = self.follows_everything || self.places.iter().any(|place| place.is_news(&fs::changes));
        self.generation = now;
        self.has_news
    }
}

impl Default for Follower {
    fn default() -> Self {
        Self::new()
    }
}

impl Place {
    /// Whether it may be another one by now, as `ask` says what the system says of a place.
    fn is_news(&self, ask: &dyn Fn(&str) -> Said) -> bool {
        if is_the_same(self.before, ask(&self.path)) {
            return false;
        }
        // Something was done to it, or to something in it. The first is something that was done
        // in the folder that it is in as well, if that one says anything.
        self.folder.is_none_or(|before| {
            let now = ask(path::parent(&self.path));
            now.is_err() || !is_the_same(before, now)
        })
    }
}

/// Whether the system says the same of a place as before. What cannot be read for a reason that
/// lies in the place is as it was as long as the reason is the same one. Of any other answer
/// nobody knows.
fn is_the_same(before: Said, now: Said) -> bool {
    let is_known = match now {
        Ok(_) => true,
        Err(error) => matches!(error, Error::NotFound | Error::NotAFolder | Error::NotAllowed | Error::DiskRemoved),
    };
    is_known && now == before
}

#[cfg(test)]
mod tests {
    use duffos_fs::words::NO_PROGRAM;

    use super::*;

    #[test]
    fn a_place_is_as_it_was_while_the_system_says_the_same() {
        assert!(is_the_same(Ok(4), Ok(4)));
        assert!(!is_the_same(Ok(4), Ok(5)));
        assert!(!is_the_same(Ok(4), Err(Error::NotFound)));
        assert!(!is_the_same(Err(Error::NotFound), Ok(4)));
        assert!(is_the_same(Err(Error::NotFound), Err(Error::NotFound)));
        assert!(!is_the_same(Err(Error::NotFound), Err(Error::NotAllowed)));
        // A system that does not know the call, or has no memory for the answer.
        assert!(!is_the_same(Err(Error::BadCall), Err(Error::BadCall)));
        assert!(!is_the_same(Err(Error::NoMemory), Err(Error::NoMemory)));
    }

    /// Whether it is news that the system says `now` of `/Home/Trip` and of `/Home`, of which it
    /// has said 1 and 2.
    fn is_news(folder: Option<Said>, now: [Said; 2]) -> bool {
        let place = Place { path: "/Home/Trip".into(), before: Ok(1), folder };
        place.is_news(&|asked| if asked == "/Home" { now[1] } else { now[0] })
    }

    #[test]
    fn what_could_not_be_read_for_a_reason_that_passes_is_looked_at_again() {
        let follows_everything = |error| {
            let mut follower = Follower::new();
            follower.was_refused(error);
            follower.follows_everything
        };
        for lasting in [
            FsError::NotFound,
            FsError::NotAllowed(NO_PROGRAM),
            FsError::Disk(BlockError::Removed),
            FsError::Disk(BlockError::DeviceError),
            FsError::Corrupt("a part of a folder is gone"),
        ] {
            assert!(!follows_everything(lasting), "{lasting:?}");
        }
        for passing in [FsError::NoMemory, FsError::Disk(BlockError::Timeout), FsError::NotMounted] {
            assert!(follows_everything(passing), "{passing:?}");
        }
    }

    #[test]
    fn what_comes_into_a_folder_is_news_for_whoever_looks_into_it() {
        assert!(!is_news(None, [Ok(1), Ok(2)]));
        assert!(!is_news(None, [Ok(1), Ok(5)]));
        assert!(is_news(None, [Ok(5), Ok(2)]));
    }

    #[test]
    fn and_not_for_whoever_only_wants_to_know_whether_it_is_there() {
        let there = Some(Ok(2));
        // Something in it, and something beside it.
        assert!(!is_news(there, [Ok(5), Ok(2)]));
        assert!(!is_news(there, [Ok(1), Ok(5)]));
        // It went, or came back.
        assert!(is_news(there, [Err(Error::NotFound), Ok(5)]));
        assert!(is_news(there, [Ok(5), Ok(6)]));
        // Of the folder it is in nobody may know anything.
        let hidden = Some(Err(Error::NotAllowed));
        assert!(is_news(hidden, [Ok(5), Err(Error::NotAllowed)]));
        assert!(!is_news(hidden, [Ok(1), Err(Error::NotAllowed)]));
    }
}
