//! WAV: samples as they are, behind a head that says how they are written.
//!
//! The file is a row of chunks, each with a name of four letters and its length. Programs
//! that write a sound while it is heard do not know the length yet, and leave a zero there,
//! or all bits set; and one that was ended in the middle never comes back to put it right.
//! So the sound goes on to the end of the file whenever its length cannot be true.

use alloc::vec::Vec;

use duffos_audio::convert::{Layout, Sample};
use duffos_lang::t;

use crate::input::Input;
use crate::tags::{Cover, Field, Notes, Pull, Stretch, TEXT_BYTES, guessed, id3};
use crate::{Frame, Info, MediaError, Source, make_room};

/// So many frames are read at a time.
const BLOCK_FRAMES: u64 = 1024;
/// So many chunks are looked at. A file has a handful; one with a million of them wants
/// to keep somebody busy.
const MOST_CHUNKS: usize = 1000;

pub struct Wav {
    input: Input,
    info: Info,
    cover: Option<Cover>,
    form: Form,
    /// Where the samples begin, how many frames there are, and which one comes next.
    from: u64,
    frames: u64,
    next: u64,
    /// The samples of a block, where they are written in a way the mixer does not read.
    rewritten: Vec<u8>,
}

/// How the samples are written.
#[derive(Clone, Copy)]
struct Form {
    layout: Layout,
    /// Numbers with a point of eight bytes. They are made into those of four, which
    /// `layout` is for.
    is_double: bool,
}

impl Form {
    fn frame_bytes(self) -> u64 {
        self.layout.frame_bytes() as u64 * if self.is_double { 2 } else { 1 }
    }
}

impl Wav {
    /// Opens the file whose first chunk begins at `start`.
    pub fn open(mut input: Input, start: u64, mut notes: Notes) -> Result<Self, MediaError> {
        let head = array::<12>(&mut input, start)?.ok_or(MediaError::Unknown)?;
        // The length of everything, without the name and the length itself.
        let end = start + 8 + u64::from(number(&head[4..8]));

        let mut form = None;
        let mut data = None;
        let mut at = start + 12;
        for _ in 0..MOST_CHUNKS {
            let Some([a, b, c, d, length @ ..]) = array::<8>(&mut input, at)? else {
                break;
            };
            at += 8;
            let length = u64::from(u32::from_le_bytes(length));
            match &[a, b, c, d] {
                b"fmt " if form.is_none() => form = Some(read_form(input.look(at, length.min(40) as usize)?)?),
                b"data" if data.is_none() => {
                    let rest = input.size().saturating_sub(at);
                    // Nothing is what somebody meant only if the file ends where it says.
                    let is_true = length <= rest && (length > 0 || end == input.size());
                    data = Some((at, if is_true { length } else { rest }));
                    if !is_true {
                        break;
                    }
                }
                b"LIST" => read_list(&mut input, at, length, &mut notes)?,
                b"id3 " | b"ID3 " => _ = id3::block(&mut input, at, &mut notes)?,
                _ => {}
            }
            // Chunks begin at even places.
            at += length + (length & 1);
        }

        let (from, bytes) = data.ok_or(MediaError::Empty)?;
        let Described { form, rate, channels, bits } = form.ok_or(MediaError::NO_FORM)?;
        let frames = bytes / form.frame_bytes();
        if frames == 0 {
            return Err(MediaError::Empty);
        }
        let cover = notes.cover().cloned();
        let info = Info { rate, channels, bits, frames: Some(frames), format: "WAV", tags: notes.tags };
        Ok(Self { input, info, cover, form, from, frames, next: 0, rewritten: Vec::new() })
    }
}

fn array<const N: usize>(input: &mut Input, at: u64) -> Result<Option<[u8; N]>, MediaError> {
    Ok(input.look(at, N)?.try_into().ok())
}

fn number(bytes: &[u8]) -> u32 {
    bytes.iter().rev().fold(0, |number, &byte| number << 8 | u32::from(byte))
}

/// What the chunk `fmt ` says.
struct Described {
    form: Form,
    rate: u32,
    channels: u8,
    bits: u8,
}

fn read_form(chunk: &[u8]) -> Result<Described, MediaError> {
    const PCM: u32 = 1;
    const POINT: u32 = 3;
    const EXTENSIBLE: u32 = 0xFFFE;

    if chunk.len() < 16 {
        return Err(MediaError::NO_FORM);
    }
    let two = |at: usize| number(&chunk[at..at + 2]);
    let (kind, channels, rate, align, bits) = (two(0), two(2), number(&chunk[4..8]), two(12), two(14));
    // Here the first number only says that the true one is further behind.
    let kind = if kind == EXTENSIBLE && chunk.len() >= 26 { two(24) } else { kind };
    match kind {
        PCM | POINT => {}
        2 | 0x11 => return Err(MediaError::NotSupported(t!("a WAV that is packed as ADPCM"))),
        6 | 7 => return Err(MediaError::NotSupported(t!("a WAV with sound for telephones"))),
        0x50 | 0x55 => return Err(MediaError::NotSupported(t!("a WAV with an MP3 in it"))),
        _ => return Err(MediaError::NotSupported(t!("a WAV that is packed"))),
    }
    if rate == 0 || channels == 0 || bits == 0 || bits > 64 {
        return Err(MediaError::NO_FORM);
    }
    // The bytes a sample takes may be more than its bits need. Then it is in the upper
    // part of them.
    let least = bits.div_ceil(8);
    let bytes = if align % channels == 0 && align / channels >= least { align / channels } else { least };
    let is_double = kind == POINT && bytes == 8;
    let sample = match (kind, bytes) {
        (PCM, 1) => Sample::U8,
        (PCM, 2) => Sample::I16,
        (PCM, 3) => Sample::I24,
        (PCM, 4) => Sample::I32,
        (POINT, 4 | 8) => Sample::F32,
        _ => return Err(MediaError::NotSupported(t!("a WAV with samples of an unusual length"))),
    };
    let few = u8::try_from(channels).ok();
    let layout = few.and_then(|channels| Layout::new(sample, channels)).ok_or(MediaError::NotSupported(t!("more than eight channels")))?;
    Ok(Described { form: Form { layout, is_double }, rate, channels: channels as u8, bits: bits as u8 })
}

/// Reads what a list says about the music. There are lists of other things as well.
fn read_list(input: &mut Input, at: u64, length: u64, notes: &mut Notes) -> Result<(), MediaError> {
    if input.look(at, 4)? != b"INFO" {
        return Ok(());
    }
    let mut list = Stretch::new(at + 4, length.saturating_sub(4));
    let mut pull = list.of(input);
    for _ in 0..MOST_CHUNKS {
        let Some([a, b, c, d, length @ ..]) = pull.pull_array::<8>()? else {
            break;
        };
        let length = u32::from_le_bytes(length);
        let field = match &[a, b, c, d] {
            b"INAM" => Some(Field::Title),
            b"IART" => Some(Field::Artist),
            b"IPRD" => Some(Field::Album),
            b"ITRK" | b"IPRT" => Some(Field::Track),
            _ => None,
        };
        let mut left = u64::from(length) + u64::from(length & 1);
        if let Some(field) = field {
            let mut text = [0; TEXT_BYTES];
            let some = text.len().min(length as usize);
            let there = pull.pull_all(&mut text[..some])?;
            notes.tags.add(field, &guessed(&text[..there]));
            left -= there as u64;
        }
        pull.skip(left)?;
    }
    Ok(())
}

/// The bits of a number of eight bytes as one of four. What is too large becomes endless,
/// and what is too small nothing; what is cut off is far below what can be heard.
fn shortened(bits: u64) -> u32 {
    let sign = (bits >> 32) as u32 & 1 << 31;
    let digits = (bits >> 29) as u32 & 0x7F_FFFF;
    let is_none = bits << 12 != 0;
    match (bits >> 52 & 0x7FF) as u32 {
        0x7FF if is_none => 0x7FC0_0000,
        exponent @ 897..=1150 => sign | (exponent - 896) << 23 | digits,
        exponent if exponent > 1150 => sign | 0x7F80_0000,
        _ => sign,
    }
}

impl Source for Wav {
    fn info(&self) -> &Info {
        &self.info
    }

    fn read(&mut self, frames: &mut Vec<Frame>) -> Result<bool, MediaError> {
        let count = (self.frames - self.next).min(BLOCK_FRAMES);
        let bytes = self.input.look(self.from + self.next * self.form.frame_bytes(), (count * self.form.frame_bytes()) as usize)?;
        // Fewer if the file has become shorter.
        let count = bytes.len() / self.form.frame_bytes() as usize;
        if count == 0 {
            return Ok(false);
        }
        make_room(frames, count)?;
        if self.form.is_double {
            self.rewritten.clear();
            make_room(&mut self.rewritten, bytes.len() / 2)?;
            self.rewritten.extend(bytes.as_chunks::<8>().0.iter().flat_map(|sample| shortened(u64::from_le_bytes(*sample)).to_le_bytes()));
            self.form.layout.read(&self.rewritten, frames);
        } else {
            self.form.layout.read(bytes, frames);
        }
        self.next += count as u64;
        Ok(true)
    }

    fn seek(&mut self, frame: u64) -> Result<u64, MediaError> {
        self.next = frame.min(self.frames);
        Ok(self.next)
    }

    fn cover(&mut self, limit: usize) -> Result<Option<Vec<u8>>, MediaError> {
        match &self.cover {
            Some(Cover::Stretch(stretch)) => stretch.clone().of(&mut self.input).pull_whole(limit),
            _ => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The processor makes a short number out of a long one as well, and knows how to
    /// round. Here the rest is cut off.
    #[test]
    fn long_numbers_become_short_ones() {
        let check = |number: f64| {
            let short = f32::from_bits(shortened(number.to_bits()));
            let theirs = number as f32;
            if number.is_nan() {
                return assert!(short.is_nan());
            }
            if theirs.abs() < f32::MIN_POSITIVE {
                return assert_eq!(short, 0.0, "{number}");
            }
            // One step in the last place at the most, and never away from zero.
            assert!(theirs.to_bits() - short.to_bits() <= 1, "{number}: {short}, {theirs}");
            assert_eq!(short.is_sign_negative(), number.is_sign_negative());
        };
        for number in [0.0, 1.0, 0.5, 0.1, 1.0 / 3.0, 0.999_999_999, 1e-9, 1e-37, 1e-38, 1e-39, 1e-300, 1e38, f64::INFINITY, f64::NAN, f64::MIN_POSITIVE] {
            check(number);
            check(-number);
        }
        assert_eq!(f32::from_bits(shortened(1e39f64.to_bits())), f32::INFINITY);
        assert_eq!(f32::from_bits(shortened((-1e300f64).to_bits())), f32::NEG_INFINITY);
        for index in 0..100_000 {
            check((f64::from(index) * 0.731).sin() * 0.9f64.powi(index % 300));
        }
    }
}
