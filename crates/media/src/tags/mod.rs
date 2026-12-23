//! What a file says about the music in it: title, artist, album, and a picture.
//!
//! There are three ways to say it: [`id3`] of MP3, the [`comments`] of FLAC and Ogg, and
//! a list in WAV files ([`crate::wav`]). All of them write lengths in front of texts, and
//! none of those is believed: a text is read as far as it can be shown, and a picture as
//! far as there are bytes.

pub mod comments;
pub mod id3;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::input::{Input, PIECE};
use crate::{MediaError, grow};

/// What people read about a piece of music.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tags {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    /// Which one it is on the album.
    pub track: Option<u32>,
}

/// So many bytes of a text are read, and so many characters of it are kept.
pub const TEXT_BYTES: usize = 1024;
const TEXT_CHARS: usize = 250;

/// Which of the texts one is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Title,
    Artist,
    Album,
    Track,
}

impl Tags {
    /// Takes a text over. If there are several, as when two people sing together, they
    /// stand one behind the other.
    pub fn add(&mut self, field: Field, text: &str) {
        for text in text.split('\0') {
            // Some would begin a new line, or draw what cannot be read.
            let clean: String = text.trim().chars().map(|ch| if ch.is_control() { ' ' } else { ch }).take(TEXT_CHARS).collect();
            if clean.is_empty() {
                continue;
            }
            let place = match field {
                Field::Title => &mut self.title,
                Field::Artist => &mut self.artist,
                Field::Album => &mut self.album,
                Field::Track => {
                    // Often it says of how many: "3/12".
                    let digits = clean.split(|ch: char| !ch.is_ascii_digit()).next().unwrap_or_default();
                    self.track = self.track.or(digits.parse().ok());
                    continue;
                }
            };
            match place {
                None => *place = Some(clean),
                Some(before) => {
                    let is_known = format!(", {before}, ").contains(&format!(", {clean}, "));
                    let room = TEXT_CHARS.saturating_sub(before.chars().count() + 2);
                    if field == Field::Artist && !is_known && room > 0 {
                        before.push_str(", ");
                        before.extend(clean.chars().take(room));
                    }
                }
            }
        }
    }

    /// Takes over what is not known yet.
    pub fn fill(&mut self, other: Tags) {
        self.title = self.title.take().or(other.title);
        self.artist = self.artist.take().or(other.artist);
        self.album = self.album.take().or(other.album);
        self.track = self.track.or(other.track);
    }
}

/// A text of which nothing says what characters its bytes are: UTF-8, and if it cannot
/// be that, what was usual in Western Europe. Of a longer one these are the first
/// [`TEXT_BYTES`], and then the last character may lack its end.
pub fn guessed(bytes: &[u8]) -> String {
    let is_cut_off = bytes.len() == TEXT_BYTES;
    match core::str::from_utf8(bytes) {
        Ok(text) => String::from(text),
        Err(error) if is_cut_off && error.error_len().is_none() => String::from_utf8_lossy(&bytes[..error.valid_up_to()]).into_owned(),
        Err(_) => western(bytes),
    }
}

fn western(bytes: &[u8]) -> String {
    bytes.iter().map(|&byte| char::from(byte)).collect()
}

/// What was found out about the music on the way to the sound.
#[derive(Debug, Default)]
pub struct Notes {
    pub tags: Tags,
    cover: Option<(u32, Cover)>,
}

/// The number of a picture that is the front of the album. Others are its back, or the
/// people who play.
const FRONT: u32 = 3;

impl Notes {
    /// Takes note of a picture. The front of the album is better than any other one, and
    /// if there is none, the first one is as good as the others.
    pub fn add_cover(&mut self, kind: u32, cover: Cover) {
        let is_better = self.cover.as_ref().is_none_or(|&(known, _)| known != FRONT && kind == FRONT);
        if is_better {
            self.cover = Some((kind, cover));
        }
    }

    pub fn cover(&self) -> Option<&Cover> {
        self.cover.as_ref().map(|(_, cover)| cover)
    }
}

/// Where a picture is.
#[derive(Clone, Debug)]
pub enum Cover {
    /// It lies in the file as it is, or with only what ID3 puts between.
    Stretch(Stretch),
    /// It is in the comment with this number, written in letters.
    Comment(u32),
}

/// Bytes that are read one after the other, wherever they are.
pub trait Pull {
    /// Fills the front of `buffer`, and says how much of it. None means that there are no
    /// more.
    fn pull(&mut self, buffer: &mut [u8]) -> Result<usize, MediaError>;

    /// Leaves bytes out.
    fn skip(&mut self, count: u64) -> Result<(), MediaError> {
        read_over(self, count)
    }

    /// Fills all of `buffer`, or as much as there is, and says how much that was.
    fn pull_all(&mut self, buffer: &mut [u8]) -> Result<usize, MediaError> {
        let mut there = 0;
        while there < buffer.len() {
            match self.pull(&mut buffer[there..])? {
                0 => break,
                read => there += read,
            }
        }
        Ok(there)
    }

    /// So many bytes, or `None` if there are not as many.
    fn pull_array<const N: usize>(&mut self) -> Result<Option<[u8; N]>, MediaError>
    where
        Self: Sized,
    {
        let mut array = [0; N];
        Ok((self.pull_all(&mut array)? == N).then_some(array))
    }

    /// Everything there is, but for `None` if that is more than `limit`. What a length in
    /// the file claimed does not matter for it: memory is asked for as the bytes come.
    fn pull_whole(&mut self, limit: usize) -> Result<Option<Vec<u8>>, MediaError> {
        let mut whole = Vec::new();
        loop {
            let there = whole.len();
            // One more than is wanted shows that there are too many.
            let room = (limit - there).saturating_add(1).min(there.clamp(4096, PIECE));
            grow(&mut whole, room, 0)?;
            let read = self.pull(&mut whole[there..])?;
            whole.truncate(there + read);
            if read == 0 {
                return Ok(Some(whole));
            }
            if whole.len() > limit {
                return Ok(None);
            }
        }
    }
}

/// Leaves bytes out where it cannot be known without a look at them how many there are.
fn read_over(pull: &mut (impl Pull + ?Sized), count: u64) -> Result<(), MediaError> {
    let mut rubbish = [0; 512];
    let mut left = count;
    while left > 0 {
        let some = left.min(rubbish.len() as u64) as usize;
        match pull.pull(&mut rubbish[..some])? {
            0 => break,
            read => left -= read as u64,
        }
    }
    Ok(())
}

/// A stretch of the file.
#[derive(Clone, Debug)]
pub struct Stretch {
    at: u64,
    end: u64,
    /// Whether there is a zero behind each byte with the value 255 that does not belong to
    /// it. ID3 puts it there so that no player takes a picture for music.
    is_stuffed: bool,
    is_after_ff: bool,
    /// How many bytes are left when the zeros are gone.
    left: u64,
}

impl Stretch {
    pub fn new(at: u64, count: u64) -> Self {
        Self { at, end: at.saturating_add(count), is_stuffed: false, is_after_ff: false, left: u64::MAX }
    }

    fn stuffed(at: u64, count: u64) -> Self {
        Self { is_stuffed: true, ..Self::new(at, count) }
    }

    /// The same, but at most `count` bytes from here on.
    fn at_most(&self, count: u64) -> Self {
        Self { left: self.left.min(count), ..self.clone() }
    }

    pub fn of<'a>(&'a mut self, input: &'a mut Input) -> InFile<'a> {
        InFile { input, stretch: self }
    }
}

/// A [`Stretch`] and the file it is in.
pub struct InFile<'a> {
    input: &'a mut Input,
    stretch: &'a mut Stretch,
}

impl Pull for InFile<'_> {
    fn pull(&mut self, buffer: &mut [u8]) -> Result<usize, MediaError> {
        let stretch = &mut *self.stretch;
        let count = (buffer.len() as u64).min(stretch.left).min(stretch.end.saturating_sub(stretch.at)) as usize;
        if count == 0 {
            return Ok(0);
        }
        let there = self.input.look(stretch.at, count.min(PIECE))?;
        let mut read = 0;
        for &byte in there {
            stretch.at += 1;
            let is_extra = stretch.is_stuffed && stretch.is_after_ff && byte == 0;
            stretch.is_after_ff = byte == 0xFF;
            if !is_extra {
                buffer[read] = byte;
                read += 1;
            }
        }
        stretch.left -= read as u64;
        // A single zero that was left out is not the end.
        if read == 0 && !there.is_empty() { self.pull(buffer) } else { Ok(read) }
    }

    fn skip(&mut self, count: u64) -> Result<(), MediaError> {
        let stretch = &mut *self.stretch;
        if !stretch.is_stuffed {
            let count = count.min(stretch.left);
            stretch.at = stretch.at.saturating_add(count).min(stretch.end);
            stretch.left -= count;
            return Ok(());
        }
        read_over(self, count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_are_tidied() {
        let mut tags = Tags::default();
        tags.add(Field::Title, "\0\0 ");
        assert_eq!(tags, Tags::default());
        tags.add(Field::Title, " One\nline\u{1B}[2J\0");
        tags.add(Field::Title, "Another one");
        tags.add(Field::Artist, "Her\0Him\0Her");
        tags.add(Field::Artist, "Her, Him");
        tags.add(Field::Track, "x");
        tags.add(Field::Track, "03/12");
        tags.add(Field::Track, "4");
        tags.add(Field::Album, &"\u{E8}".repeat(1000));
        assert_eq!(tags.title.as_deref(), Some("One line [2J"));
        assert_eq!(tags.artist.as_deref(), Some("Her, Him"));
        assert_eq!(tags.track, Some(3));
        assert_eq!(tags.album, Some("\u{E8}".repeat(TEXT_CHARS)));
        for number in 0..1000 {
            tags.add(Field::Artist, &format!("Somebody else {number}"));
        }
        assert_eq!(tags.artist.map(|artist| artist.chars().count()), Some(TEXT_CHARS));
    }

    #[test]
    fn characters_are_guessed() {
        assert_eq!(guessed("Perché".as_bytes()), "Perché");
        // Its last byte could be the beginning of a character, if something came behind it.
        assert_eq!(guessed(b"Perch\xE9"), "Perché");
        assert_eq!(guessed(b"Perch\xE9 no?"), "Perché no?");
        let long = ["a", &"è".repeat(TEXT_BYTES)].concat();
        assert_eq!(guessed(&long.as_bytes()[..TEXT_BYTES]), ["a", &"è".repeat(TEXT_BYTES / 2 - 1)].concat());
    }

    #[test]
    fn a_track_with_too_many_digits_is_none() {
        let mut tags = Tags::default();
        tags.add(Field::Track, "99999999999999999999");
        assert_eq!(tags.track, None);
    }

    #[test]
    fn what_is_stuffed_is_taken_out() {
        let bytes = [1, 0xFF, 0, 0xFF, 0xFF, 0, 0, 7, 0xFF, 0, 8];
        let plain = [1, 0xFF, 0xFF, 0xFF, 0, 7, 0xFF, 8];
        let mut input = Input::new(Box::new(bytes.to_vec()));
        for at_once in 1..12 {
            let mut stretch = Stretch::stuffed(0, 11);
            let mut pull = stretch.of(&mut input);
            let (mut all, mut piece) = (Vec::<u8>::new(), vec![0; at_once]);
            loop {
                let read = pull.pull(&mut piece).unwrap();
                all.extend(&piece[..read]);
                if read == 0 {
                    break;
                }
            }
            assert_eq!(all, plain);
        }
        let mut stretch = Stretch::stuffed(0, 11);
        let mut pull = stretch.of(&mut input);
        pull.skip(4).unwrap();
        assert_eq!(pull.pull_whole(100), Ok(Some(plain[4..].to_vec())));
        assert_eq!(Stretch::stuffed(0, 11).of(&mut input).pull_whole(7), Ok(None));
        assert_eq!(Stretch::stuffed(0, 11).of(&mut input).pull_whole(8), Ok(Some(plain.to_vec())));
        assert_eq!(Stretch::stuffed(0, 11).at_most(3).of(&mut input).pull_whole(8), Ok(Some(plain[..3].to_vec())));
    }

    #[test]
    fn the_front_of_an_album_is_the_best_picture() {
        let mut notes = Notes::default();
        for (kind, number, best) in [(4, 0, 0), (8, 1, 0), (FRONT, 2, 2), (4, 3, 2), (FRONT, 4, 2)] {
            notes.add_cover(kind, Cover::Comment(number));
            assert!(matches!(notes.cover(), Some(&Cover::Comment(known)) if known == best));
        }
    }
}
