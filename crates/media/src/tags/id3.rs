//! ID3, the tags of MP3, which some programs write into other files as well: a block in
//! front of the sound (versions 2.2, 2.3 and 2.4), or 128 bytes behind it (version 1).
//!
//! The three versions of the block differ in small things that matter: how the length of
//! an entry is written, and whether the zeros that keep it from looking like music are
//! put into the block or into each entry.

use alloc::string::String;
use alloc::vec::Vec;

use super::{Cover, Field, Notes, Pull, Stretch, TEXT_BYTES, western};
use crate::MediaError;
use crate::input::Input;

const HEAD_BYTES: u64 = 10;
/// Several blocks behind each other are the work of programs that did not see the first
/// one. There are never many.
const MOST_BLOCKS: usize = 8;
/// So many entries of one are looked at.
const MOST_ENTRIES: usize = 10_000;

/// Reads the blocks a file begins with, and says where they end.
pub fn skip(input: &mut Input, notes: &mut Notes) -> Result<u64, MediaError> {
    let mut at = 0;
    for _ in 0..MOST_BLOCKS {
        match block(input, at, notes)? {
            Some(next) => at = next,
            None => break,
        }
    }
    Ok(at)
}

/// The 128 bytes at the end of a file, which is what there was at first.
#[cfg(feature = "float")]
const LAST_BYTES: u64 = 128;

/// Reads them, if they are there. Each text has thirty bytes, so what stands in front of
/// the sound is better.
#[cfg(feature = "float")]
pub fn last(input: &mut Input, notes: &mut Notes) -> Result<(), MediaError> {
    let Some(at) = input.size().checked_sub(LAST_BYTES) else {
        return Ok(());
    };
    let bytes = input.look(at, LAST_BYTES as usize)?;
    if bytes.len() < LAST_BYTES as usize || !bytes.starts_with(b"TAG") {
        return Ok(());
    }
    let mut tags = super::Tags::default();
    let mut add = |field, text: &[u8]| tags.add(field, &western(text.split(|&byte| byte == 0).next().unwrap_or_default()));
    add(Field::Title, &bytes[3..33]);
    add(Field::Artist, &bytes[33..63]);
    add(Field::Album, &bytes[63..93]);
    // A remark of thirty bytes, of which the last two may be a zero and a number.
    if bytes[125] == 0 && bytes[126] != 0 {
        tags.track = Some(bytes[126].into());
    }
    notes.tags.fill(tags);
    Ok(())
}

/// Reads the block at `at`, if there is one, and says where it ends.
pub fn block(input: &mut Input, at: u64, notes: &mut Notes) -> Result<Option<u64>, MediaError> {
    let &[b'I', b'D', b'3', version, revision, flags, ref size @ ..] = input.look(at, HEAD_BYTES as usize)? else {
        return Ok(None);
    };
    let Some(size) = <[u8; 4]>::try_from(size).ok().and_then(seven_bits).filter(|_| version != 0xFF && revision != 0xFF) else {
        return Ok(None);
    };
    // A second head at the end, for those who come from behind.
    let foot = if version == 4 && flags & 0x10 != 0 { HEAD_BYTES } else { 0 };
    // A version that nobody knows is passed over, and one of 2.2 that is packed: nobody
    // has ever said how.
    if (2..=4).contains(&version) && (version != 2 || flags & 0x40 == 0) {
        entries(input, version, flags, at + HEAD_BYTES, size.into(), notes)?;
    }
    Ok(Some(at + HEAD_BYTES + u64::from(size) + foot))
}

/// A number of which each byte has seven bits, so that none looks like the beginning of
/// music.
fn seven_bits(bytes: [u8; 4]) -> Option<u32> {
    bytes.iter().all(|&byte| byte < 0x80).then(|| bytes.iter().fold(0, |number, &byte| number << 7 | u32::from(byte)))
}

fn entries(input: &mut Input, version: u8, flags: u8, at: u64, size: u64, notes: &mut Notes) -> Result<(), MediaError> {
    // 2.4 says it for each entry.
    let is_stuffed = flags & 0x80 != 0;
    let mut block = if is_stuffed && version < 4 { Stretch::stuffed(at, size) } else { Stretch::new(at, size) };
    if version > 2 && flags & 0x40 != 0 {
        // More about the block, which nobody needs.
        let Some(length) = block.of(input).pull_array()? else {
            return Ok(());
        };
        let rest = if version == 4 { seven_bits(length).unwrap_or(0).saturating_sub(4) } else { u32::from_be_bytes(length) };
        block.of(input).skip(rest.into())?;
    }

    for _ in 0..MOST_ENTRIES {
        let entry = if version == 2 {
            let Some([a, b, c, sizes @ ..]) = block.of(input).pull_array::<6>()? else {
                break;
            };
            Entry { name: [a, b, c, 0], size: u32::from_be_bytes([0, sizes[0], sizes[1], sizes[2]]), flags: 0 }
        } else {
            let Some([a, b, c, d, s0, s1, s2, s3, _, flags]) = block.of(input).pull_array::<10>()? else {
                break;
            };
            let sizes = [s0, s1, s2, s3];
            let plain = u32::from_be_bytes(sizes);
            let size = match seven_bits(sizes) {
                // Some programs write the lengths of 2.4 as those of 2.3. Which one it is
                // shows behind the entry: there is another one, or nothing.
                Some(size) if version == 4 && (size == plain || is_followed(input, &block, size)? || !is_followed(input, &block, plain)?) => size,
                _ => plain,
            };
            Entry { name: [a, b, c, d], size, flags }
        };
        // Zeros fill the rest of the block.
        if entry.name[0] == 0 {
            break;
        }
        let mut inside = block.at_most(entry.size.into());
        if version == 4 {
            inside.is_stuffed = is_stuffed || entry.flags & 0x02 != 0;
            inside.end = inside.end.min(inside.at.saturating_add(entry.size.into()));
        }
        read_entry(input, version, &entry, inside, notes)?;
        block.of(input).skip(entry.size.into())?;
    }
    Ok(())
}

struct Entry {
    /// Three letters in 2.2, and a zero.
    name: [u8; 4],
    size: u32,
    flags: u8,
}

/// Whether an entry that is `size` bytes long has behind it what has to be there.
fn is_followed(input: &mut Input, block: &Stretch, size: u32) -> Result<bool, MediaError> {
    let mut behind = block.clone();
    behind.of(input).skip(size.into())?;
    Ok(match behind.of(input).pull_array::<4>()? {
        None => behind.at == behind.end && u64::from(size) <= block.end - block.at,
        Some(name) => name == [0; 4] || name.iter().all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit()),
    })
}

fn read_entry(input: &mut Input, version: u8, entry: &Entry, mut inside: Stretch, notes: &mut Notes) -> Result<(), MediaError> {
    enum Kind {
        Text(Field),
        Picture,
    }
    let kind = match &entry.name {
        b"TIT2" | b"TT2\0" => Kind::Text(Field::Title),
        b"TPE1" | b"TP1\0" => Kind::Text(Field::Artist),
        b"TALB" | b"TAL\0" => Kind::Text(Field::Album),
        b"TRCK" | b"TRK\0" => Kind::Text(Field::Track),
        b"APIC" | b"PIC\0" => Kind::Picture,
        _ => return Ok(()),
    };
    // What is packed or has a password is left out. What else may stand in front of the
    // entry: the group it belongs to, and how long it was before something was done to
    // it.
    let (closed, in_front) = match version {
        3 => (entry.flags & 0xC0, u64::from(entry.flags & 0x20 != 0)),
        4 => (entry.flags & 0x0C, u64::from(entry.flags & 0x40 != 0) + 4 * u64::from(entry.flags & 0x01 != 0)),
        _ => (0, 0),
    };
    if closed != 0 {
        return Ok(());
    }
    let mut pull = inside.of(input);
    pull.skip(in_front)?;
    let Some([encoding]) = pull.pull_array()? else {
        return Ok(());
    };
    match kind {
        Kind::Text(field) => {
            let mut bytes = [0; TEXT_BYTES];
            let there = pull.pull_all(&mut bytes)?;
            notes.tags.add(field, &text(encoding, &bytes[..there]));
        }
        Kind::Picture => {
            // What kind of file it is shows in the file itself. But one kind is only a link
            // to a picture somewhere else.
            let format = if version == 2 { pull.pull_array()? } else { until_zero(&mut pull, 1)? };
            let (Some(format), Some([kind])) = (format, pull.pull_array()?) else {
                return Ok(());
            };
            if format == *b"-->" {
                return Ok(());
            }
            let width = if matches!(encoding, 1 | 2) { 2 } else { 1 };
            if until_zero(&mut pull, width)?.is_some() {
                notes.add_cover(kind.into(), Cover::Stretch(inside));
            }
        }
    }
    Ok(())
}

/// The longest description of a picture that is passed over.
const LONGEST_WORDS: usize = 4096;

/// Passes over a text up to the zero behind it, which is one byte or two, and gives its
/// first three bytes. `None` if it has no end.
fn until_zero(pull: &mut impl Pull, width: usize) -> Result<Option<[u8; 3]>, MediaError> {
    let mut first = [0; 3];
    for at in 0..LONGEST_WORDS {
        let mut unit = [0; 2];
        if pull.pull_all(&mut unit[..width])? < width {
            return Ok(None);
        }
        if unit == [0; 2] {
            return Ok(Some(first));
        }
        if let Some(place) = first.get_mut(at) {
            *place = unit[0];
        }
    }
    Ok(None)
}

/// A text, in one of the four ways ID3 knows.
fn text(encoding: u8, bytes: &[u8]) -> String {
    match encoding {
        1 | 2 => {
            // The first two bytes of the first way say which half of a character comes
            // first. Where they are missing the lower one does, as Windows writes it.
            let from_low = |pair: &[u8; 2]| u16::from_le_bytes(*pair);
            let from_high = |pair: &[u8; 2]| u16::from_be_bytes(*pair);
            let pairs = bytes.as_chunks::<2>().0;
            let is_high_first = encoding == 2 || pairs.first() == Some(&[0xFE, 0xFF]);
            let units: Vec<u16> = pairs.iter().map(if is_high_first { &from_high as &dyn Fn(&[u8; 2]) -> u16 } else { &from_low }).collect();
            let characters = char::decode_utf16(units).map(|ch| ch.unwrap_or(char::REPLACEMENT_CHARACTER));
            // Each of several texts may have the two bytes again.
            characters.filter(|&ch| ch != '\u{FEFF}').collect()
        }
        3 => String::from_utf8_lossy(bytes).into_owned(),
        _ => western(bytes),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tags::Tags;

    fn seven(number: usize) -> [u8; 4] {
        [21, 14, 7, 0].map(|shift| (number >> shift & 0x7F) as u8)
    }

    /// The whole block.
    fn block_of(version: u8, flags: u8, entries: &[u8]) -> Vec<u8> {
        [b"ID3", &[version, 0, flags][..], &seven(entries.len()), entries].concat()
    }

    fn entry(version: u8, name: &str, flags: u8, data: &[u8]) -> Vec<u8> {
        let size = data.len();
        match version {
            2 => [name.as_bytes(), &size.to_be_bytes()[5..], data].concat(),
            3 => [name.as_bytes(), &size.to_be_bytes()[4..], &[0, flags], data].concat(),
            _ => [name.as_bytes(), &seven(size), &[0, flags], data].concat(),
        }
    }

    fn stuffed(bytes: &[u8]) -> Vec<u8> {
        bytes.iter().flat_map(|&byte| [byte, 0].into_iter().take(if byte == 0xFF { 2 } else { 1 })).collect()
    }

    /// What is read out of a file that begins with these bytes: the notes, the cover, and
    /// where the sound begins.
    fn read(bytes: &[u8]) -> (Tags, Option<Vec<u8>>, u64) {
        let mut input = Input::new(Box::new(bytes.to_vec()));
        let mut notes = Notes::default();
        let end = skip(&mut input, &mut notes).unwrap();
        let cover = match notes.cover() {
            Some(Cover::Stretch(stretch)) => stretch.clone().of(&mut input).pull_whole(10_000).unwrap(),
            _ => None,
        };
        (notes.tags, cover, end)
    }

    fn tags(title: &str, artist: &str, album: &str, track: u32) -> Tags {
        Tags { title: Some(title.into()), artist: Some(artist.into()), album: Some(album.into()), track: Some(track) }
    }

    /// A picture with everything in it that looks like the beginning of music.
    fn picture() -> Vec<u8> {
        (0..700).flat_map(|at| [0xFF, 0, 0xFF, 0xFF, 0xE0, (at / 3) as u8]).collect()
    }

    fn picture_data(format: &[u8], kind: u8, words: &[u8]) -> Vec<u8> {
        [format, &[kind], words, &picture()].concat()
    }

    fn wide(text: &str, is_high_first: bool) -> Vec<u8> {
        text.encode_utf16().flat_map(|unit| if is_high_first { unit.to_be_bytes() } else { unit.to_le_bytes() }).collect()
    }

    /// One block of each version, with all that is known of it.
    fn blocks() -> Vec<(&'static str, Vec<u8>, Tags)> {
        let two = [
            entry(2, "TT2", 0, b"\0Caf\xE9\0"),
            entry(2, "TP1", 0, &[&[1, 0xFF, 0xFE], &wide("Ørsted", false)[..]].concat()),
            entry(2, "XXX", 0, &[7; 300]),
            entry(2, "TAL", 0, &[&[1, 0xFE, 0xFF], &wide("Zwölf", true)[..]].concat()),
            entry(2, "PIC", 0, &picture_data(b"\0PNG", 3, b"front\0")),
            entry(2, "TRK", 0, b"\x003/12"),
            vec![0; 50],
        ]
        .concat();
        let three = [
            entry(3, "APIC", 0, &picture_data(b"\x01image/png\0", 3, &[&[0xFF, 0xFE], &wide("front", false)[..], &[0, 0]].concat())),
            entry(3, "TIT2", 0, b"\0Caf\xE9"),
            entry(3, "TPE1", 0, &[&[1, 0xFF, 0xFE], &wide("Ørsted\0", false)[..]].concat()),
            entry(3, "COMM", 0x80, &[9; 99]),
            entry(3, "TALB", 0x20, b"\x05\0Zw\xF6lf"),
            entry(3, "TRCK", 0, b"\x003"),
            // Packed, and with a password.
            entry(3, "TRCK", 0x80, b"\0\0\0\x07\x009"),
            vec![0; 5],
        ]
        .concat();
        let four = [
            entry(4, "TIT2", 0, "\x03Café".as_bytes()),
            entry(4, "TPE1", 0, "\x03Ørsted".as_bytes()),
            entry(4, "TALB", 0, &[&[2], &wide("Zwölf", true)[..]].concat()),
            entry(4, "APIC", 0x03, &[&seven(4200)[..], &stuffed(&picture_data(b"\0image/png\0", 3, b"\0"))].concat()),
            entry(4, "TRCK", 0x40, b"\x01\x003"),
        ]
        .concat();
        // Lengths as they are in 2.3, which is wrong and not rare.
        let wrong = [
            entry(3, "TIT2", 0, "\x03Café".as_bytes()),
            entry(3, "APIC", 0, &picture_data(b"\0image/png\0", 3, b"\0")),
            entry(3, "TPE1", 0, "\x03Ørsted".as_bytes()),
            entry(3, "TALB", 0, &[&[2], &wide("Zwölf", true)[..], &[0; 200]].concat()),
            entry(3, "TRCK", 0, b"\x003"),
        ]
        .concat();
        let known = tags("Café", "Ørsted", "Zwölf", 3);
        vec![
            ("2.2", block_of(2, 0, &two), known.clone()),
            ("2.3", block_of(3, 0, &three), known.clone()),
            ("2.3, stuffed", block_of(3, 0x80, &stuffed(&three)), known.clone()),
            ("2.3, with more in front", block_of(3, 0x40, &[&[0, 0, 0, 6, 0, 0, 0, 0, 0, 5][..], &three].concat()), known.clone()),
            ("2.4", block_of(4, 0, &four), known.clone()),
            ("2.4, with more in front and a foot", [block_of(4, 0x50, &[&[0, 0, 0, 6, 1, 0][..], &four].concat()), vec![b'3'; 10]].concat(), known.clone()),
            ("2.4 with the lengths of 2.3", block_of(4, 0, &wrong), known),
        ]
    }

    #[test]
    fn every_version_is_read() {
        for (name, bytes, tags) in blocks() {
            let (read_tags, cover, end) = read(&bytes);
            assert_eq!(read_tags, tags, "{name}");
            assert!(cover == Some(picture()), "{name}");
            assert_eq!(end, bytes.len() as u64, "{name}");
        }
    }

    #[test]
    fn several_people_and_several_blocks() {
        let first = block_of(4, 0, &entry(4, "TPE1", 0, b"\x03Her\0Him"));
        let second = block_of(3, 0, &[entry(3, "TPE1", 0, b"\0Them"), entry(3, "TIT2", 0, b"\0Title")].concat());
        let (tags, _, end) = read(&[&first[..], &second, b"music"].concat());
        assert_eq!((tags.artist.as_deref(), tags.title.as_deref()), (Some("Her, Him, Them"), Some("Title")));
        assert_eq!(end, (first.len() + second.len()) as u64);
    }

    #[test]
    fn what_is_no_block_is_left_alone() {
        for bytes in [&b"ID3"[..], b"ID3\x03\0\0\0\0\0\x80", b"ID3\xFF\0\0\0\0\0\x05TIT2 and", b"IDE\x03\0\0\0\0\0\x05TIT2 and", b""] {
            assert_eq!(read(bytes), (Tags::default(), None, 0));
        }
        // One of a version that is not known is passed over.
        assert_eq!(read(&block_of(5, 0, &[1; 20])), (Tags::default(), None, 30));
        // A link is no picture.
        assert_eq!(read(&block_of(3, 0, &entry(3, "APIC", 0, b"\0-->\0\x03\0http://x/y.png"))).1, None);
    }

    /// Only that it ends, and that nothing is made up.
    #[test]
    fn damaged_blocks() {
        for (name, bytes, _) in blocks() {
            for end in 0..bytes.len() {
                let (_, cover, _) = read(&bytes[..end]);
                assert!(cover.is_none_or(|cover| picture().starts_with(&cover)), "{name}, {end}");
            }
            for at in 0..bytes.len().min(400) {
                for wrong in [0, 1, 0x7F, 0x80, 0xFF, bytes[at] ^ 0x10] {
                    let mut bytes = bytes.clone();
                    bytes[at] = wrong;
                    read(&bytes);
                }
            }
        }
    }
}
