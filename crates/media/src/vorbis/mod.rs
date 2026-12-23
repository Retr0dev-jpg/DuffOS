//! Vorbis: packets into samples (the description "Vorbis I" of the Xiph.Org Foundation).
//!
//! In front of the sound there are three packets: what it is, comments, and the setup,
//! which holds the books of codes and everything else that a decoder of another kind would
//! have built in. Each packet behind them is a block: for each channel a floor, which is
//! a rough curve of how loud each pitch is, and a residue, which is the rest. Both
//! together are turned into samples, and each block overlaps with the next.
//!
//! Numbers with a point are used here, as everywhere in Vorbis. The programs that have
//! them are built for a processor that calculates with them.

mod bits;
mod book;
mod floor;
mod residue;
mod transform;

use alloc::vec::Vec;

use crate::{MediaError, grow, make_room};
use bits::{Bits, width};
use book::{Book, MOST_NUMBERS, ends};
use floor::{Curve, Floor};
use residue::Residue;
use transform::Transform;

/// The most channels: more than the mixer knows places for.
const MOST_CHANNELS: usize = 8;

/// What the first packet says.
#[derive(Clone, Copy)]
pub struct Head {
    pub channels: usize,
    pub rate: u32,
    /// The samples of a short and of a long block.
    lengths: [usize; 2],
}

/// Whether a packet is one of those in front of the sound, by its number: 1, 3 and 5.
fn is_head(packet: &[u8], number: u8) -> bool {
    packet.strip_prefix(&[number]).is_some_and(|rest| rest.starts_with(b"vorbis"))
}

/// The bytes at the beginning of each of those, before what it says.
pub const NAME_BYTES: usize = 7;

impl Head {
    /// Reads the first packet. `None` if it is something else.
    pub fn read(packet: &[u8]) -> Result<Option<Self>, MediaError> {
        if !is_head(packet, 1) {
            return Ok(None);
        }
        let mut bits = Bits::new(&packet[NAME_BYTES..]);
        if ends(bits.read(32))? != 0 {
            return Err(MediaError::CONTRADICTS);
        }
        let channels = ends(bits.read(8))? as usize;
        let rate = ends(bits.read(32))?;
        // How many bits a second has, of which nobody needs to know.
        for _ in 0..3 {
            ends(bits.read(32))?;
        }
        let lengths = [ends(bits.read(4))?, ends(bits.read(4))?];
        let is_good = lengths.iter().all(|length| (6..=13).contains(length)) && lengths[0] <= lengths[1];
        if channels == 0 || rate == 0 || !is_good {
            return Err(MediaError::CONTRADICTS);
        }
        if channels > MOST_CHANNELS {
            return Err(MediaError::MANY_CHANNELS);
        }
        Ok(Some(Self { channels, rate, lengths: lengths.map(|length| 1 << length) }))
    }
}

/// How the channels are brought together, and where each one has its floor and its rest.
struct Mapping {
    /// Pairs of which the first one has what is common, and the second one the difference.
    pairs: Vec<(u8, u8)>,
    /// For each channel the number of its part.
    part_of: [u8; MOST_CHANNELS],
    /// For each part the numbers of its floor and its residue.
    parts: Vec<(u8, u8)>,
}

impl Mapping {
    fn read(bits: &mut Bits<'_>, channels: usize, floors: usize, residues: usize) -> Result<Self, MediaError> {
        if ends(bits.read(16))? != 0 {
            return Err(MediaError::CONTRADICTS);
        }
        let count = if ends(bits.read_flag())? { ends(bits.read(4))? + 1 } else { 1 };
        let mut pairs = Vec::new();
        if ends(bits.read_flag())? {
            let digits = width(channels as u32 - 1);
            let count = ends(bits.read(8))? + 1;
            make_room(&mut pairs, count as usize)?;
            for _ in 0..count {
                let pair = (ends(bits.read(digits))?, ends(bits.read(digits))?);
                if pair.0 == pair.1 || pair.0.max(pair.1) as usize >= channels {
                    return Err(MediaError::CONTRADICTS);
                }
                pairs.push((pair.0 as u8, pair.1 as u8));
            }
        }
        if ends(bits.read(2))? != 0 {
            return Err(MediaError::CONTRADICTS);
        }
        let mut part_of = [0; MOST_CHANNELS];
        if count > 1 {
            for part in &mut part_of[..channels] {
                *part = ends(bits.read(4))? as u8;
            }
        }
        let mut parts = Vec::new();
        make_room(&mut parts, count as usize)?;
        for _ in 0..count {
            // The first number was meant for something that never came.
            ends(bits.read(8))?;
            let part = (ends(bits.read(8))?, ends(bits.read(8))?);
            if part.0 as usize >= floors || part.1 as usize >= residues {
                return Err(MediaError::CONTRADICTS);
            }
            parts.push((part.0 as u8, part.1 as u8));
        }
        if part_of.iter().any(|&part| u32::from(part) >= count) {
            return Err(MediaError::CONTRADICTS);
        }
        Ok(Self { pairs, part_of, parts })
    }
}

/// A kind of block.
struct Mode {
    is_long: bool,
    mapping: u8,
}

/// What the third packet says.
struct Setup {
    books: Vec<Book>,
    floors: Vec<Floor>,
    residues: Vec<Residue>,
    mappings: Vec<Mapping>,
    modes: Vec<Mode>,
}

/// Reads a list: how many there are, less one, in so many bits, and each of them.
fn list<T>(bits: &mut Bits<'_>, digits: u32, mut each: impl FnMut(&mut Bits<'_>) -> Result<T, MediaError>) -> Result<Vec<T>, MediaError> {
    let count = ends(bits.read(digits))? + 1;
    let mut list = Vec::new();
    make_room(&mut list, count as usize)?;
    for _ in 0..count {
        list.push(each(bits)?);
    }
    Ok(list)
}

impl Setup {
    fn read(packet: &[u8], channels: usize) -> Result<Self, MediaError> {
        if !is_head(packet, 5) {
            return Err(MediaError::CONTRADICTS);
        }
        let mut bits = Bits::new(&packet[NAME_BYTES..]);
        let mut room = MOST_NUMBERS;
        let books = list(&mut bits, 8, |bits| Book::read(bits, &mut room))?;
        // Things that never came: they are there, and have to be nothing.
        list(&mut bits, 6, |bits| if ends(bits.read(16))? == 0 { Ok(()) } else { Err(MediaError::CONTRADICTS) })?;
        let floors = list(&mut bits, 6, |bits| Floor::read(bits, &books))?;
        let residues = list(&mut bits, 6, |bits| Residue::read(bits, &books))?;
        let mappings = list(&mut bits, 6, |bits| Mapping::read(bits, channels, floors.len(), residues.len()))?;
        let modes = list(&mut bits, 6, |bits| {
            let is_long = ends(bits.read_flag())?;
            let is_known = ends(bits.read(32))? == 0;
            let mapping = ends(bits.read(8))?;
            if !is_known || mapping as usize >= mappings.len() {
                return Err(MediaError::CONTRADICTS);
            }
            Ok(Mode { is_long, mapping: mapping as u8 })
        })?;
        if !ends(bits.read_flag())? {
            return Err(MediaError::CONTRADICTS);
        }
        Ok(Self { books, floors, residues, mappings, modes })
    }

    /// The kind of block a packet is. `None` if it is no sound.
    fn mode(&self, bits: &mut Bits<'_>) -> Option<&Mode> {
        if bits.read_flag()? {
            return None;
        }
        self.modes.get(bits.read(width(self.modes.len() as u32 - 1))? as usize)
    }
}

pub struct Decoder {
    head: Head,
    setup: Setup,
    transforms: [Transform; 2],
    loudness: [f32; 256],
    /// The second half of the last block of each channel, which waits for the next one, and
    /// how long that block was: zero if there was none.
    waiting: Vec<f32>,
    last_length: usize,
    /// The samples that came out last, one channel behind the other, and how many of
    /// each.
    samples: Vec<f32>,
    count: usize,
    // What is needed while a packet is read.
    pitches: Vec<f32>,
    block: Vec<f32>,
    work: Vec<(f32, f32)>,
    classes: Vec<u8>,
}

impl Decoder {
    /// `setup` is the third packet.
    pub fn new(head: Head, setup: &[u8]) -> Result<Self, MediaError> {
        let setup = Setup::read(setup, head.channels)?;
        let [_, long] = head.lengths;
        let all = |count: usize| {
            let mut places = Vec::new();
            grow(&mut places, count, 0.0).map(|()| places)
        };
        let mut work = Vec::new();
        grow(&mut work, long / 4, (0.0, 0.0))?;
        let mut classes = Vec::new();
        grow(&mut classes, setup.residues.iter().map(|residue| residue.stretches(head.channels, long / 2)).max().unwrap_or(0), 0)?;
        Ok(Self {
            head,
            setup,
            transforms: [Transform::new(head.lengths[0])?, Transform::new(long)?],
            loudness: floor::loudness(),
            waiting: all(head.channels * long / 2)?,
            last_length: 0,
            samples: all(head.channels * long / 2)?,
            count: 0,
            pitches: all(head.channels * long / 2)?,
            block: all(long)?,
            work,
            classes,
        })
    }

    /// Forgets the last block: the next packet is not the one behind it.
    pub fn reset(&mut self) {
        self.last_length = 0;
        self.count = 0;
    }

    /// How long the block is that begins with this byte, if it is one.
    pub fn length(&self, first: u8) -> Option<usize> {
        let mode = self.setup.mode(&mut Bits::new(&[first]))?;
        Some(self.head.lengths[usize::from(mode.is_long)])
    }

    /// How many samples come out when a block follows another one: from the middle of the
    /// first to the middle of the second.
    pub fn between(last_length: usize, length: usize) -> usize {
        if last_length == 0 { 0 } else { (last_length + length) / 4 }
    }

    /// How many samples of each channel the last packet has brought.
    pub fn count(&self) -> usize {
        self.count
    }

    /// Those of a channel.
    pub fn samples(&self, channel: usize) -> &[f32] {
        &self.samples[channel * self.head.lengths[1] / 2..][..self.count]
    }

    /// Reads a packet. The first one brings no samples yet.
    pub fn decode(&mut self, packet: &[u8]) {
        self.count = 0;
        let mut bits = Bits::new(packet);
        let Some(mode) = self.setup.mode(&mut bits) else {
            // Something else, which a later version may have put there.
            return;
        };
        let transform = &self.transforms[usize::from(mode.is_long)];
        let half = transform.length / 2;
        let mapping = &self.setup.mappings[usize::from(mode.mapping)];
        let channels = self.head.channels;

        // How the block before and the one behind are, which is known from them. Whether
        // the bits are there is known as well: what follows is zero without them.
        if mode.is_long {
            let _ = bits.read(2);
        }
        let floor_of = |channel: usize| &self.setup.floors[usize::from(mapping.parts[usize::from(mapping.part_of[channel])].0)];
        let mut curves = [const { Curve::NEW }; MOST_CHANNELS];
        let mut has_curve = [false; MOST_CHANNELS];
        for channel in 0..channels {
            match floor_of(channel).curve(&mut bits, &self.setup.books, &mut curves[channel]) {
                Some(is_heard) => has_curve[channel] = is_heard,
                // A packet that ends here is silence for all.
                None => {
                    has_curve = [false; MOST_CHANNELS];
                    break;
                }
            }
        }

        self.pitches.fill(0.0);
        // Of a pair both are written, or none.
        let mut is_written = has_curve;
        for &(first, second) in &mapping.pairs {
            let (first, second) = (usize::from(first), usize::from(second));
            let either = is_written[first] || is_written[second];
            (is_written[first], is_written[second]) = (either, either);
        }
        for (part, &(_, residue)) in mapping.parts.iter().enumerate() {
            let mut own = [(0, false); MOST_CHANNELS];
            let mut count = 0;
            for channel in (0..channels).filter(|&channel| usize::from(mapping.part_of[channel]) == part) {
                own[count] = (channel, is_written[channel]);
                count += 1;
            }
            let residue = &self.setup.residues[usize::from(residue)];
            residue.add(&mut bits, &self.setup.books, &own[..count], half, &mut self.pitches, &mut self.classes);
        }
        for &(first, second) in mapping.pairs.iter().rev() {
            let (first, second) = (usize::from(first), usize::from(second));
            for at in 0..half {
                let (common, difference) = (self.pitches[first * half + at], self.pitches[second * half + at]);
                // The larger one of both, and how far the other one is from it.
                let other = if common > 0.0 { common - difference.abs() } else { common + difference.abs() };
                let (one, two) = if difference > 0.0 { (common, other) } else { (other, common) };
                (self.pitches[first * half + at], self.pitches[second * half + at]) = (one, two);
            }
        }

        let long = self.head.lengths[1] / 2;
        for channel in 0..channels {
            let pitches = &mut self.pitches[channel * half..][..half];
            let block = &mut self.block[..transform.length];
            if has_curve[channel] {
                floor_of(channel).apply(&curves[channel], &self.loudness, pitches);
                transform.samples(pitches, &mut self.work[..half / 2], block);
            } else {
                block.fill(0.0);
            }
            let waiting = &mut self.waiting[channel * long..][..long];
            if self.last_length > 0 {
                // The slope is that of the shorter one, and in the middle of what both have
                // in common.
                let last = self.last_length / 2;
                let slope = &self.transforms[usize::from(mode.is_long && self.last_length == self.head.lengths[1])].slope;
                let samples = &mut self.samples[channel * long..][..Self::between(self.last_length, transform.length)];
                let (alone, together) = ((last - slope.len()) / 2, (half - slope.len()) / 2);
                samples[..alone].copy_from_slice(&waiting[..alone]);
                for (at, (sample, up)) in samples[alone..].iter_mut().zip(slope).enumerate() {
                    *sample = waiting[alone + at] * slope[slope.len() - 1 - at] + block[together + at] * up;
                }
                let behind = alone + slope.len();
                samples[behind..].copy_from_slice(&block[together + slope.len()..half]);
            }
            waiting[..half].copy_from_slice(&block[half..]);
        }
        self.count = Self::between(self.last_length, transform.length);
        self.last_length = transform.length;
    }
}
