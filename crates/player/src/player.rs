//! The player itself: the list, the song that is heard, and what to do next.
//!
//! It is told what the user wants, and [`Player::work`] does a little of what there is to do
//! each time. All of that is for a thread that has nothing else on its mind, because opening
//! a file takes as long as the disk does. What a window shows of it is [`Player::shown`].
//!
//! A song that the user asked for and that cannot be played is where it ends: he is told why,
//! and not given another one in its place. One that would only have followed is passed
//! over. When the disk is gone, what was read already is heard to its end, and nothing else is
//! tried: the first song that could not be read is the one that is named, and none of them is
//! marked as one that cannot be played.

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::string::String;

use duffos_media::{Info, MediaError, Source};

use crate::deck::{Deck, Sink, Step, Trouble};
use crate::list::{List, Repeat};

/// The disk, and what goes wrong there.
pub trait Files {
    type Why: Clone;

    /// Opens a song. `Err(None)` if that was called off, because the user wants something
    /// else by now.
    fn open(&mut self, path: &str) -> Result<Box<dyn Source>, Option<Self::Why>>;

    /// Why the song that is read could not be read any further.
    fn why(&mut self, error: MediaError) -> Self::Why;

    /// Whether that was the disk and not the song: it may be there again when the user asks
    /// the next time, and all the others with it.
    fn may_be_over(why: &Self::Why) -> bool;

    /// Whether the whole disk is gone: then none of the other songs can be read either.
    fn is_gone(why: &Self::Why) -> bool;
}

/// Whether something is heard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Now {
    #[default]
    Stopped,
    Playing,
    Paused,
}

/// What went wrong last: with this file, or with the sound as a whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wrong<W, E> {
    File { path: String, why: W },
    Sound(E),
}

/// What there is to be seen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown<W, E> {
    pub now: Now,
    /// The song that is heard, or was, or could not be, and what is known about it.
    pub path: Option<String>,
    pub info: Option<Info>,
    /// Where it is.
    pub ms: u64,
    pub wrong: Option<Wrong<W, E>>,
}

impl<W, E> Default for Shown<W, E> {
    /// Nothing was played yet.
    fn default() -> Self {
        Self { now: Now::Stopped, path: None, info: None, ms: 0, wrong: None }
    }
}

impl<W: PartialEq, E: PartialEq> Shown<W, E> {
    /// Whether nothing is different but where the song is.
    pub fn is_same_but_time(&self, other: &Self) -> bool {
        self.now == other.now && self.path == other.path && self.info == other.info && self.wrong == other.wrong
    }
}

/// Why a song was not opened.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shut {
    /// Something else is wanted by now.
    CalledOff,
    /// It cannot be played.
    Bad,
    /// The disk is gone.
    Gone,
}

/// A song on its way to the ear.
struct Song {
    number: u64,
    path: String,
    info: Info,
}

pub struct Player<S: Sink, F: Files> {
    deck: Deck<S>,
    files: F,
    list: List,
    /// The one that is heard, and the one behind it if that is being read already.
    songs: VecDeque<Song>,
    /// How many songs there were.
    count: u64,
    now: Now,
    /// The number of the song that the user asked for last.
    asked: u64,
    /// A file that he asked for and whose opening was called off, and the place in it, until
    /// he has something else.
    wanted: Option<(String, u64)>,
    /// The file that is read to its end, or could not be read, as long as nothing is found
    /// that comes behind it.
    behind: Option<String>,
    wrong: Option<Wrong<F::Why, S::Error>>,
}

impl<S: Sink, F: Files> Player<S, F>
where
    S::Error: Clone,
{
    pub fn new(sink: S, files: F) -> Self {
        Self {
            deck: Deck::new(sink),
            files,
            list: List::default(),
            songs: VecDeque::new(),
            count: 0,
            now: Now::Stopped,
            asked: 0,
            wanted: None,
            behind: None,
            wrong: None,
        }
    }

    pub fn sink(&self) -> &S {
        self.deck.sink()
    }

    pub fn sink_mut(&mut self) -> &mut S {
        self.deck.sink_mut()
    }

    pub fn list(&self) -> &List {
        &self.list
    }

    /// Puts other files into the list. What is heard goes on.
    pub fn set_list(&mut self, paths: impl IntoIterator<Item = String>) {
        self.list.set(paths);
        self.look_behind();
    }

    pub fn set_repeat(&mut self, repeat: Repeat) {
        self.list.repeat = repeat;
        self.look_behind();
    }

    /// The last song may be read to its end, and nothing was to come behind it. That can be
    /// different now, and there is still time.
    fn look_behind(&mut self) {
        if self.now != Now::Stopped && self.behind.is_none() && self.deck.is_read() {
            self.behind = self.songs.back().map(|song| song.path.clone());
        }
    }

    /// What there is to be seen now.
    pub fn shown(&mut self) -> Shown<F::Why, S::Error> {
        let place = self.deck.place().unwrap_or_default();
        let song = self.songs.front();
        Shown {
            now: self.now,
            path: song.map(|song| song.path.clone()).or(self.list.current().and_then(|at| self.list.path(at)).map(String::from)),
            info: song.map(|song| song.info.clone()),
            ms: place.map_or(0, |place| place.ms),
            wrong: self.wrong.clone(),
        }
    }

    // --- What the user wants --------------------------------------------------------------

    /// Plays the file at this place of the list from its beginning.
    pub fn play(&mut self, at: usize) {
        self.play_from(at, 0);
    }

    fn play_from(&mut self, at: usize, ms: u64) {
        if matches!(self.wrong.take(), Some(Wrong::File { why, .. }) if F::may_be_over(&why)) {
            self.list.try_all_again();
        }
        self.stop();
        self.songs.clear();
        self.list.go_to(at);
        let Some(path) = self.list.path(at).map(String::from) else { return };
        let source = match self.open(at) {
            Ok(source) => source,
            Err(shut) => {
                // Something else was wanted meanwhile. That may come to nothing, as the next song
                // does behind the last one, and then this one is wanted still.
                self.wanted = (shut == Shut::CalledOff).then_some((path, ms));
                return;
            }
        };
        self.asked = self.count;
        let result = self.deck.play(self.count, source, ms).and_then(|()| Ok(self.deck.go_on()?));
        match result {
            Ok(()) => self.now = Now::Playing,
            Err(trouble) => {
                self.stop();
                self.fails(path, trouble);
            }
        }
    }

    /// Stops the song for a while, or lets it go on. One that is over begins again.
    pub fn toggle(&mut self) {
        let result = match self.now {
            Now::Stopped => return self.play(self.list.current().unwrap_or(0)),
            Now::Playing => self.deck.pause(),
            Now::Paused => self.deck.go_on(),
        };
        self.now = if self.now == Now::Playing { Now::Paused } else { Now::Playing };
        self.note(result);
    }

    /// Ends it. The song stays in the window, at its beginning.
    pub fn stop(&mut self) {
        self.now = Now::Stopped;
        self.wanted = None;
        self.behind = None;
        self.songs.truncate(1);
        let result = self.deck.stop();
        self.note(result);
    }

    /// Plays the next one, if there is one.
    pub fn next(&mut self) {
        if let Some(at) = self.list.next() {
            self.play(at);
        }
    }

    /// Plays the one before. In front of the first one there is none, and it begins again.
    pub fn previous(&mut self) {
        if let Some(at) = self.list.previous().or(self.list.current()) {
            self.play(at);
        }
    }

    /// Goes to a place in the song that is heard. One that waits goes on waiting there, and
    /// one that is over begins there.
    pub fn seek(&mut self, ms: u64) {
        let Some(song) = self.songs.front() else { return };
        // It may not be in the list any more, and is still heard.
        let path = song.path.clone();
        match self.deck.seek(ms) {
            Ok(true) => {
                self.behind = None;
                self.songs.truncate(1);
            }
            // The next one is being read already, or nothing: this one has to be opened again.
            Ok(false) => {
                let Some(at) = self.list.find(&path) else { return };
                let was_paused = self.now == Now::Paused;
                self.play_from(at, ms);
                if was_paused && self.now == Now::Playing {
                    self.toggle();
                }
            }
            Err(trouble) => self.fails(path, trouble),
        }
    }

    // --- What there is to do --------------------------------------------------------------

    /// Does a little. Returns after how many milliseconds there is more to do, `None` if
    /// there is nothing until the user wants something.
    pub fn work(&mut self) -> Option<u64> {
        if let Some((path, ms)) = self.wanted.take() {
            if let Some(at) = self.list.find(&path) {
                self.play_from(at, ms);
            }
            return Some(0);
        }
        if let Some(path) = self.behind.take() {
            self.follow(path);
            return Some(0);
        }
        let step = self.deck.work();
        self.look_what_is_heard();
        match step {
            Ok(Step::On) => {}
            Ok(Step::Rest(ms)) => return ms,
            Ok(Step::Read(number)) => self.behind = self.path_of(number),
            Ok(Step::Failed(number, error)) => {
                let Some(path) = self.path_of(number) else { return Some(0) };
                // What was read of it is still heard, and then the next one. If nothing was,
                // it is as if it could not even have been opened.
                if error == MediaError::Empty && number == self.asked {
                    self.stop();
                } else {
                    self.behind = Some(path.clone());
                }
                self.fails(path, Trouble::File(error));
                if matches!(&self.wrong, Some(Wrong::File { why, .. }) if F::is_gone(why)) {
                    self.behind = None;
                }
            }
            Ok(Step::Over(_)) => self.stop(),
            Err(error) => {
                self.stop();
                self.wrong = Some(Wrong::Sound(error));
            }
        }
        Some(0)
    }

    fn path_of(&self, number: u64) -> Option<String> {
        self.songs.iter().find(|song| song.number == number).map(|song| song.path.clone())
    }

    /// The next song may have taken over from the one before.
    fn look_what_is_heard(&mut self) {
        let Ok(Some(place)) = self.deck.place() else { return };
        while self.songs.len() > 1 && self.songs[0].number != place.song {
            self.songs.pop_front();
        }
        if let Some(at) = self.songs.front().and_then(|song| self.list.find(&song.path)) {
            self.list.has_come_to(at);
        }
    }

    /// Opens the song that comes behind this one.
    fn follow(&mut self, path: String) {
        let Some(next) = self.list.find(&path).or(self.list.current()).and_then(|at| self.list.follows(at)) else { return };
        match self.open(next) {
            Ok(source) => {
                let result = self.deck.append(self.count, source);
                self.note(result);
            }
            // The one behind that, the next time.
            Err(Shut::Bad) => self.behind = self.list.path(next).map(String::from),
            // None of them can be opened.
            Err(Shut::Gone) => {}
            // If the user wants nothing that ends the music, it is tried again.
            Err(Shut::CalledOff) => self.behind = Some(path),
        }
    }

    /// Opens a file of the list, and puts it among the songs.
    fn open(&mut self, at: usize) -> Result<Box<dyn Source>, Shut> {
        let path = String::from(self.list.path(at).ok_or(Shut::Bad)?);
        match self.files.open(&path) {
            Ok(source) => {
                // The disk may be back before anybody has noticed that it was gone.
                if matches!(&self.wrong, Some(Wrong::File { path: other, .. }) if *other == path) {
                    self.wrong = None;
                }
                self.count += 1;
                self.songs.push_back(Song { number: self.count, path, info: source.info().clone() });
                Ok(source)
            }
            Err(None) => Err(Shut::CalledOff),
            Err(Some(why)) => {
                let shut = if F::is_gone(&why) { Shut::Gone } else { Shut::Bad };
                self.list.set_bad(at, shut == Shut::Bad);
                // One song is named for a disk that is gone: the first that could not be read.
                if shut == Shut::Bad || !matches!(&self.wrong, Some(Wrong::File { why, .. }) if F::is_gone(why)) {
                    self.wrong = Some(Wrong::File { path, why });
                }
                Err(shut)
            }
        }
    }

    /// Notes what went wrong with a file.
    fn fails(&mut self, path: String, trouble: Trouble<S::Error>) {
        match trouble {
            Trouble::File(error) => {
                let why = self.files.why(error);
                if let Some(at) = self.list.find(&path) {
                    self.list.set_bad(at, !F::is_gone(&why));
                }
                self.wrong = Some(Wrong::File { path, why });
            }
            Trouble::Sound(error) => self.wrong = Some(Wrong::Sound(error)),
        }
    }

    fn note(&mut self, result: Result<(), S::Error>) {
        if let Err(error) = result {
            self.wrong = Some(Wrong::Sound(error));
        }
    }
}

#[cfg(test)]
mod tests;
