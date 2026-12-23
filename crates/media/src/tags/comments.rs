//! The comments of FLAC and Ogg: lines such as `TITLE=Morning`.
//!
//! In front of them stands who wrote them, and how many there are. A picture may be one of
//! them: that is `METADATA_BLOCK_PICTURE=` and the block FLAC has for pictures, with six
//! bits in each letter (Base64).

use alloc::vec::Vec;

use super::{Cover, Field, Notes, Pull, TEXT_BYTES, guessed};
use crate::MediaError;

/// So many comments are looked at.
const MOST_COMMENTS: u32 = 10_000;
/// The longest name that matters.
const NAME_BYTES: usize = b"METADATA_BLOCK_PICTURE".len();

/// Reads all comments, and takes note of what they say.
pub fn read(pull: &mut impl Pull, notes: &mut Notes) -> Result<(), MediaError> {
    walk(pull, |number, name, value| {
        let field = match name {
            b"TITLE" => Field::Title,
            b"ARTIST" => Field::Artist,
            b"ALBUM" => Field::Album,
            b"TRACKNUMBER" => Field::Track,
            b"METADATA_BLOCK_PICTURE" => {
                if let Some(kind) = picture_head(&mut Letters::new(value))? {
                    notes.add_cover(kind, Cover::Comment(number));
                }
                return Ok(false);
            }
            _ => return Ok(false),
        };
        let mut text = [0; TEXT_BYTES];
        let there = value.pull_all(&mut text)?;
        notes.tags.add(field, &guessed(&text[..there]));
        Ok(false)
    })
}

/// The picture in the comment with that number.
pub fn cover(pull: &mut impl Pull, wanted: u32, limit: usize) -> Result<Option<Vec<u8>>, MediaError> {
    let mut found = None;
    walk(pull, |number, _, value| {
        if number == wanted {
            let mut picture = Letters::new(value);
            if picture_head(&mut picture)?.is_some() {
                found = picture.pull_whole(limit)?;
            }
        }
        Ok(number == wanted)
    })?;
    Ok(found)
}

/// Goes through the comments. `each` gets the number of one, its name in capitals, and the
/// rest of it, of which it may read as much as it likes; it says whether that was the
/// last one it wanted.
fn walk<P: Pull>(pull: &mut P, mut each: impl FnMut(u32, &[u8], &mut Value<'_, P>) -> Result<bool, MediaError>) -> Result<(), MediaError> {
    let Some(writer) = low_first(pull)? else {
        return Ok(());
    };
    pull.skip(writer.into())?;
    let Some(count) = low_first(pull)? else {
        return Ok(());
    };
    for index in 0..count.min(MOST_COMMENTS) {
        let Some(length) = low_first(pull)? else {
            break;
        };
        let mut value = Value { pull, left: length };
        let mut name = [0; NAME_BYTES];
        let mut there = 0;
        let is_named = loop {
            match value.pull_array()? {
                Some([b'=']) => break true,
                Some([byte]) if there < NAME_BYTES => {
                    name[there] = byte.to_ascii_uppercase();
                    there += 1;
                }
                _ => break false,
            }
        };
        if is_named && each(index, &name[..there], &mut value)? {
            break;
        }
        let left = value.left;
        pull.skip(left.into())?;
    }
    Ok(())
}

/// The numbers of the comments begin with their lowest byte, those of the pictures with
/// their highest.
fn low_first(pull: &mut impl Pull) -> Result<Option<u32>, MediaError> {
    Ok(pull.pull_array()?.map(u32::from_le_bytes))
}

fn high_first(pull: &mut impl Pull) -> Result<Option<u32>, MediaError> {
    Ok(pull.pull_array()?.map(u32::from_be_bytes))
}

/// The rest of a comment.
struct Value<'a, P> {
    pull: &'a mut P,
    left: u32,
}

impl<P: Pull> Pull for Value<'_, P> {
    fn pull(&mut self, buffer: &mut [u8]) -> Result<usize, MediaError> {
        let count = buffer.len().min(self.left as usize);
        let read = self.pull.pull(&mut buffer[..count])?;
        self.left -= read as u32;
        Ok(read)
    }
}

/// Bytes that are written in letters, four for three bytes.
struct Letters<'a, P> {
    letters: &'a mut P,
    bits: u32,
    count: u32,
}

impl<'a, P: Pull> Letters<'a, P> {
    fn new(letters: &'a mut P) -> Self {
        Self { letters, bits: 0, count: 0 }
    }
}

impl<P: Pull> Pull for Letters<'_, P> {
    fn pull(&mut self, buffer: &mut [u8]) -> Result<usize, MediaError> {
        let mut read = 0;
        let mut letters = [0; 256];
        while read < buffer.len() {
            // As many as there is room for what they hold: a letter has less than a byte.
            let some = (buffer.len() - read).min(letters.len());
            let there = self.letters.pull(&mut letters[..some])?;
            if there == 0 {
                break;
            }
            for &letter in &letters[..there] {
                let value = match letter {
                    b'A'..=b'Z' => letter - b'A',
                    b'a'..=b'z' => letter - b'a' + 26,
                    b'0'..=b'9' => letter - b'0' + 52,
                    b'+' => 62,
                    b'/' => 63,
                    // What fills the end, and the ends of lines.
                    _ => continue,
                };
                self.bits = self.bits << 6 | u32::from(value);
                self.count += 6;
                if self.count >= 8 {
                    self.count -= 8;
                    buffer[read] = (self.bits >> self.count) as u8;
                    read += 1;
                }
            }
        }
        Ok(read)
    }
}

/// Reads the block FLAC has for a picture up to the picture itself, and gives its kind.
/// How long the picture is stands there as well, but what is behind it is its end.
/// `None` for what is no picture, or only a link to one.
pub fn picture_head(pull: &mut impl Pull) -> Result<Option<u32>, MediaError> {
    let (Some(kind), Some(format_bytes)) = (high_first(pull)?, high_first(pull)?) else {
        return Ok(None);
    };
    let mut format = [0; 3];
    let some = format.len().min(format_bytes as usize);
    let there = pull.pull_all(&mut format[..some])?;
    pull.skip(u64::from(format_bytes) - there as u64)?;
    let Some(words_bytes) = high_first(pull)? else {
        return Ok(None);
    };
    pull.skip(words_bytes.into())?;
    // Its width, height, bits and colours, which the picture says itself, and its length.
    let Some(numbers) = pull.pull_array::<20>()? else {
        return Ok(None);
    };
    let is_empty = numbers[16..] == [0; 4];
    Ok((!is_empty && format != *b"-->").then_some(kind))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Input;
    use crate::tags::{Stretch, Tags};

    fn low(text: &[u8]) -> Vec<u8> {
        [&(text.len() as u32).to_le_bytes(), text].concat()
    }

    fn comments(lines: &[&[u8]]) -> Vec<u8> {
        let lines: Vec<Vec<u8>> = [low(b"somebody"), (lines.len() as u32).to_le_bytes().to_vec()].into_iter().chain(lines.iter().map(|line| low(line))).collect();
        lines.concat()
    }

    fn in_letters(bytes: &[u8]) -> Vec<u8> {
        const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut text = Vec::new();
        for three in bytes.chunks(3) {
            let number = three.iter().chain(&[0; 2]).take(3).fold(0, |number, &byte| number << 8 | usize::from(byte));
            for index in 0..4 {
                text.push(if index <= three.len() { LETTERS[number >> (18 - 6 * index) & 63] } else { b'=' });
            }
        }
        text
    }

    fn picture_block(kind: u32, format: &[u8], picture: &[u8]) -> Vec<u8> {
        let high = |number: usize| (number as u32).to_be_bytes();
        [&kind.to_be_bytes()[..], &high(format.len()), format, &high(5), b"words", &[0; 16], &high(picture.len()), picture].concat()
    }

    fn read_all(bytes: &[u8]) -> (Notes, Option<Vec<u8>>) {
        let mut input = Input::new(Box::new(bytes.to_vec()));
        let mut notes = Notes::default();
        let whole = Stretch::new(0, bytes.len() as u64);
        read(&mut whole.clone().of(&mut input), &mut notes).unwrap();
        let cover = match notes.cover() {
            Some(&Cover::Comment(number)) => cover(&mut whole.clone().of(&mut input), number, 5000).unwrap(),
            _ => None,
        };
        (notes, cover)
    }

    #[test]
    fn lines_are_read() {
        let long = [b"album=".as_slice(), "\u{E8}".repeat(1000).as_bytes()].concat();
        let picture: Vec<u8> = (0..4000).map(|at| (at * at / 7) as u8).collect();
        for cut in 0..3 {
            let picture = &picture[cut..];
            let back = [b"METADATA_BLOCK_PICTURE=".as_slice(), &in_letters(&picture_block(4, b"image/png", b"the back"))].concat();
            let front = [b"metadata_block_picture=".as_slice(), &in_letters(&picture_block(3, b"image/png", picture))].concat();
            let link = [b"METADATA_BLOCK_PICTURE=".as_slice(), &in_letters(&picture_block(3, b"-->", b"http://"))].concat();
            let lines: [&[u8]; 11] = [b"Title=Zw\xC3\xB6lf", b"", b"no name", b"ARTIST=Her", &link, &back, &front, b"ARTIST=Him", b"TRACKNUMBER=12", &long, b"A NAME THAT IS MUCH TOO LONG=x"];
            let (notes, cover) = read_all(&comments(&lines));
            let album = Some("\u{E8}".repeat(250));
            assert_eq!(notes.tags, Tags { title: Some("Zwölf".into()), artist: Some("Her, Him".into()), album, track: Some(12) });
            assert!(cover.as_deref() == Some(picture), "{cut}");
        }
    }

    /// They have to be UTF-8, but not every program knows that.
    #[test]
    fn a_line_in_other_characters_keeps_its_last_one() {
        let (notes, _) = read_all(&comments(&[b"TITLE=Perch\xE9", b"ARTIST=Caf\xE9 Noir"]));
        assert_eq!((notes.tags.title.as_deref(), notes.tags.artist.as_deref()), (Some("Perché"), Some("Café Noir")));
    }

    #[test]
    fn damaged_lines() {
        let picture = [b"METADATA_BLOCK_PICTURE=".as_slice(), &in_letters(&picture_block(3, b"image/png", &[7; 100]))].concat();
        let bytes = comments(&[b"TITLE=One", &picture, b"ARTIST=Two"]);
        for end in 0..bytes.len() {
            let (_, cover) = read_all(&bytes[..end]);
            assert!(cover.is_none_or(|cover| cover.iter().all(|&byte| byte == 7)));
        }
        for at in 0..bytes.len() {
            for wrong in [0, 1, 0x7F, 0x80, 0xFF] {
                let mut bytes = bytes.clone();
                bytes[at] = wrong;
                read_all(&bytes);
            }
        }
        // As many lines as there are numbers, and none there.
        read_all(&[0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF]);
    }
}
