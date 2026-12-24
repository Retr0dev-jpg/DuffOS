//! Sound in files: WAV, FLAC, MP3 and Ogg Vorbis.
//!
//! [`open`] finds out what a file is and gives a [`Source`], which hands out the
//! sound piece by piece, in the form the system plays it in, and can jump to any
//! place in it. [`Info`] says how long it is, and what the file says about the music.
//!
//! ```
//! use duffos_media::open;
//!
//! // Two moments at 8000 Hz, in both ears.
//! let file = b"RIFF\x2C\0\0\0WAVEfmt \x10\0\0\0\x01\0\x02\0\x40\x1F\0\0\0\x7D\0\0\x04\0\x10\0data\x08\0\0\0\
//!     \x01\0\xFF\xFF\x02\0\xFE\xFF";
//! let mut source = open(Box::new(file.to_vec())).unwrap();
//! assert_eq!((source.info().format, source.info().rate, source.info().frames), ("WAV", 8000, Some(2)));
//! let mut frames = Vec::new();
//! while source.read(&mut frames).unwrap() {}
//! assert_eq!(frames, [[1, -1], [2, -2]]);
//! ```
//!
//! The rate stays that of the file: `duffos_audio::resample` makes the 48,000 of the
//! system out of it.
//!
//! MP3 and Ogg Vorbis are made for numbers with a point. Without the feature `float` they
//! are kinds that are not read, and everything else is there.
//!
//! A file comes from anywhere, and what it says about itself may be a mistake or a trap:
//!
//! * It is never in memory as a whole. Of what is there, a piece of 64 KiB is fetched at
//!   a time, and nothing the file claims makes that more than a sound of that kind can
//!   need (`tests/media/memory.rs` counts it). If the computer does not have the memory, that
//!   is an error and not the end of the program.
//! * A file that was cut off is played as far as it goes. A place that is damaged is
//!   silent for as long as it would have been heard, and the sound goes on behind it.
//! * No call keeps the program busy without an end, whatever is in the file. A call of
//!   [`Source::read`] that has looked through a lot of rubbish comes back without a
//!   frame, so that the program can do something else in between.

#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

extern crate alloc;

mod checksum;
mod flac;
mod input;
#[cfg(feature = "float")]
mod mp3;
#[cfg(feature = "float")]
mod ogg;
mod tags;
#[cfg(feature = "float")]
mod vorbis;
mod wav;

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::fmt;
use core::hint::black_box;

use duffos_audio::resample::{LEAST_RATE, MOST_RATE};
use duffos_lang::{Say, Speaker, Word, say, t};

pub use duffos_audio::Frame;
pub use tags::Tags;

use input::Input;

/// Whoever was asked for bytes cannot go on: the disk reports an error, or the stick was
/// pulled out. Why is known to the one who says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stop;

/// The bytes of a file, wherever they are. A thread of its own may do the reading, so
/// they have to be able to go there.
pub trait Bytes: Send {
    /// How many there are.
    fn size(&self) -> u64;

    /// Fills the front of `buffer` with the bytes from `at` on, and says how many it has
    /// fetched. Less than there is room for means nothing, but none means that there
    /// are no more.
    fn read_at(&mut self, at: u64, buffer: &mut [u8]) -> Result<usize, Stop>;
}

/// A file that is in memory.
impl Bytes for Vec<u8> {
    fn size(&self) -> u64 {
        self.len() as u64
    }

    fn read_at(&mut self, at: u64, buffer: &mut [u8]) -> Result<usize, Stop> {
        let rest = usize::try_from(at).ok().and_then(|at| self.get(at..)).unwrap_or_default();
        let count = rest.len().min(buffer.len());
        buffer[..count].copy_from_slice(&rest[..count]);
        Ok(count)
    }
}

/// What is known about a sound before it is heard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    /// So many frames are heard in a second.
    pub rate: u32,
    /// How many channels the file has. Two come out in every case: one is heard on both
    /// sides, and more are mixed as `duffos_audio::convert` does it.
    pub channels: u8,
    /// How many bits a sample has in the file. 16 come out in every case.
    pub bits: u8,
    /// How long it is, and that much is heard, with silence where something is missing.
    /// Unknown if there is a megabyte of rubbish and more where the end should be.
    pub frames: Option<u64>,
    /// What people call this kind of file.
    pub format: &'static str,
    pub tags: Tags,
}

/// A sound that is being read.
pub trait Source: Send {
    fn info(&self) -> &Info;

    /// Adds the frames that come next to `frames`: some thousand at a time, of FLAC up
    /// to 65,535. `false` means that the sound has ended, and that nothing was added.
    /// `true` with nothing added is possible as well: the file is damaged here, and
    /// looking for the place where it goes on takes more than one call.
    ///
    /// After an error the next call may go on, as after a stick that was pulled out and
    /// put in again.
    fn read(&mut self, frames: &mut Vec<Frame>) -> Result<bool, MediaError>;

    /// Goes to a place, and says which one it is: exactly the one that was asked for, or
    /// the end if the sound is shorter. What [`read`](Self::read) hands out next is what
    /// it would have handed out there without the jump.
    fn seek(&mut self, frame: u64) -> Result<u64, MediaError>;

    /// The picture that belongs to the music, as the file has it: a JPEG or a PNG, which
    /// `duffos_picture` reads. `None` if there is none, or none of at most `limit`
    /// bytes. Where the sound stands is not changed by it.
    fn cover(&mut self, limit: usize) -> Result<Option<Vec<u8>>, MediaError>;
}

/// Finds out what a file is, by what is in it and not by its name, and begins to read
/// it.
///
/// This takes a look at the front and the end of the file. Few MP3 do not say how long they
/// are; these are read from the front to the end, because nothing but counting the frames
/// can tell.
pub fn open(bytes: Box<dyn Bytes>) -> Result<Box<dyn Source>, MediaError> {
    let source = recognize(bytes)?;
    // Whoever plays it makes the rate of the system out of its own, and cannot do that with
    // any number that a file may say.
    match (LEAST_RATE..=MOST_RATE).contains(&source.info().rate) {
        true => Ok(source),
        false => Err(MediaError::ODD_RATE),
    }
}

/// The same, whatever rate it has.
fn recognize(bytes: Box<dyn Bytes>) -> Result<Box<dyn Source>, MediaError> {
    let mut input = Input::new(bytes);
    // Some programs put the tags of MP3 in front of other kinds as well.
    let mut notes = tags::Notes::default();
    let start = tags::id3::skip(&mut input, &mut notes)?;

    let mut head = [0; 16];
    let there = input.look(start, head.len())?;
    head[..there.len()].copy_from_slice(there);
    if head.starts_with(b"RIFF") && head[8..12] == *b"WAVE" {
        return Ok(put(wav::Wav::open(input, start, notes)?)?);
    }
    if head.starts_with(b"fLaC") {
        return Ok(put(flac::Flac::open(input, start, notes)?)?);
    }
    #[cfg(feature = "float")]
    if head.starts_with(b"OggS") {
        return Ok(put(ogg::Ogg::open(input, start, notes)?)?);
    }
    if let Some(name) = other_kind(&head) {
        return Err(MediaError::NotSupported(name));
    }
    // This one has no sign in front, so it comes last.
    #[cfg(feature = "float")]
    if let Some(mp3) = mp3::Mp3::open(input, start, notes)? {
        return Ok(put(mp3)?);
    }
    Err(MediaError::Unknown)
}

/// The name of a kind of sound that cannot be read here, so that nobody is told that a
/// song is no sound.
fn other_kind(head: &[u8; 16]) -> Option<&'static str> {
    // A film without a film in it.
    if head[4..8] == *b"ftyp" {
        return Some("MPEG-4");
    }
    if head.starts_with(b"FORM") && matches!(&head[8..12], b"AIFF" | b"AIFC") {
        return Some("AIFF");
    }
    let kinds: [(&[u8], &str); 9] = [
        (b"RF64", "RF64"),
        (b"RIFX", "RIFX"),
        (b"MThd", "MIDI"),
        (b"MAC ", "Monkey's Audio"),
        (b"wvpk", "WavPack"),
        (b"#!AMR", "AMR"),
        (b"\x30\x26\xB2\x75\x8E\x66\xCF\x11", "WMA"),
        (b"\x1A\x45\xDF\xA3", "Matroska"),
        (b"ADIF", "AAC"),
    ];
    if let Some((_, name)) = kinds.iter().find(|(signature, _)| head.starts_with(signature)) {
        return Some(name);
    }
    // The packets AAC is sent in: twelve bits that are set and a layer that is none. Then
    // what was there before MP3, the second layer of three.
    if head[0] == 0xFF && head[1] & 0xF6 == 0xF0 {
        return Some("AAC");
    }
    if head[0] == 0xFF && head[1] & 0xE6 == 0xE4 && head[2] < 0xF0 {
        return Some("MP2");
    }
    if cfg!(feature = "float") {
        return None;
    }
    if head[0] == 0xFF && head[1] & 0xE6 == 0xE2 {
        return Some("MP3");
    }
    head.starts_with(b"OggS").then_some("Ogg Vorbis")
}

/// Why a sound cannot be played. The text reads on after "sunrise.flac cannot be
/// played: ".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaError {
    /// Whoever fetches the bytes could not go on ([`Stop`]).
    Stopped,
    /// It is something else.
    Unknown,
    /// It is what it should be, but nothing in it can be heard.
    Empty,
    /// It contradicts itself; the words say where.
    Damaged(&'static str),
    /// It is a kind of sound that is not read here; the words say which.
    NotSupported(&'static str),
    /// There is not enough memory.
    NoMemory,
}

impl MediaError {
    const NO_FORM: Self = MediaError::Damaged(t!("it does not say how its samples are written"));
    const MANY_CHANNELS: Self = MediaError::NotSupported(t!("more than eight channels"));
    const ODD_RATE: Self = MediaError::NotSupported(t!("less than 4,000 or more than 384,000 frames a second"));
}

/// What can be wrong with the packets in front of a Vorbis.
#[cfg(feature = "float")]
impl MediaError {
    const ENDS: Self = MediaError::Damaged(t!("its beginning is not complete"));
    const CONTRADICTS: Self = MediaError::Damaged(t!("its beginning contradicts itself"));
    const TABLES: Self = MediaError::Damaged(t!("its tables are larger than any that make sense"));
    const OLD_FLOOR: Self = MediaError::NotSupported(t!("an Ogg Vorbis from before the year 2001"));
}

impl From<Stop> for MediaError {
    fn from(_: Stop) -> Self {
        MediaError::Stopped
    }
}

impl Say for MediaError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            MediaError::Stopped => say!(to, "it could not be read any further"),
            MediaError::Unknown => say!(to, "it is not a sound"),
            MediaError::Empty => say!(to, "there is no sound in it"),
            MediaError::Damaged(why) => say!(to, "it is damaged ({why})", why = Word(why)),
            MediaError::NotSupported(what) => say!(to, "this kind of file is not read here ({what})", what = Word(what)),
            MediaError::NoMemory => say!(to, "there is not enough memory for it"),
        }
    }
}

impl fmt::Display for MediaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// What is kept free for texts and other small things.
const SPARE_BYTES: usize = 4096;

/// Makes room for `count` more in `list`. In the ordinary way of asking for memory a
/// program ends when there is none, so what is large is asked for in this way; and as
/// small things are asked for in the ordinary one, there has to be something left for
/// them.
fn make_room<T>(list: &mut Vec<T>, count: usize) -> Result<(), MediaError> {
    if list.capacity() - list.len() < count {
        let mut spare = Vec::<u8>::new();
        list.try_reserve(count).and_then(|()| spare.try_reserve_exact(SPARE_BYTES)).map_err(|_| MediaError::NoMemory)?;
        // Memory that nobody touches need not be asked for at all, as far as the compiler
        // is concerned.
        black_box((list.as_ptr(), spare.as_ptr()));
    }
    Ok(())
}

/// Puts something into a box. A box cannot be asked whether there is the memory for one, but
/// a list can.
fn put<T>(value: T) -> Result<Box<T>, MediaError> {
    make_room(&mut Vec::<T>::new(), 1)?;
    Ok(Box::new(value))
}

/// Adds `count` times the same to `list`.
fn grow<T: Clone>(list: &mut Vec<T>, count: usize, value: T) -> Result<(), MediaError> {
    make_room(list, count)?;
    list.resize(list.len() + count, value);
    Ok(())
}

#[cfg(all(test, not(feature = "float")))]
mod tests {
    use super::*;

    #[test]
    fn without_numbers_with_a_point_some_kinds_are_not_read() {
        let files: [(&[u8], &str); 2] = [(b"\xFF\xFB\x90\0\0\0\0\0", "MP3"), (b"OggS\0\x02\0\0", "Ogg Vorbis")];
        for (bytes, name) in files {
            assert_eq!(open(Box::new(bytes.to_vec())).err(), Some(MediaError::NotSupported(name)));
        }
    }
}
