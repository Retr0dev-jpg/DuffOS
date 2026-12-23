//! What is left of a channel when its floor is taken away: fine values, which are added up
//! in up to eight passes. A stretch of them belongs to a class, and the class says which
//! books its passes are in, if any.

use alloc::vec::Vec;

use super::bits::Bits;
use super::book::{Book, ends};
use crate::{MediaError, make_room};

pub struct Residue {
    kind: Order,
    /// The values from here to there are written; the others are zero.
    begin: usize,
    end: usize,
    /// How many values are in a stretch.
    stretch: usize,
    /// The book that the classes are in. A number of it is for several stretches.
    class_book: u8,
    /// The books of the passes of each class.
    classes: Vec<[Option<u8>; PASSES]>,
}

const PASSES: usize = 8;

/// In which order the values of a stretch come.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Order {
    /// The values of a row lie far from each other: each begins a part of the stretch.
    Spread,
    /// One behind the other.
    Plain,
    /// The same, but for all channels at once, one value of each in turn.
    Together,
}

impl Residue {
    pub fn read(bits: &mut Bits<'_>, books: &[Book]) -> Result<Self, MediaError> {
        let kind = match ends(bits.read(16))? {
            0 => Order::Spread,
            1 => Order::Plain,
            2 => Order::Together,
            _ => return Err(MediaError::CONTRADICTS),
        };
        let begin = ends(bits.read(24))? as usize;
        let end = ends(bits.read(24))? as usize;
        let stretch = ends(bits.read(24))? as usize + 1;
        let count = ends(bits.read(6))? + 1;
        let class_book = ends(bits.read(8))? as u8;
        let mut passes = [0u32; 64];
        for passes in &mut passes[..count as usize] {
            *passes = ends(bits.read(3))?;
            if ends(bits.read_flag())? {
                *passes |= ends(bits.read(5))? << 3;
            }
        }
        let mut classes = Vec::new();
        make_room(&mut classes, count as usize)?;
        for passes in &passes[..count as usize] {
            let mut own = [None; PASSES];
            for (pass, own) in own.iter_mut().enumerate() {
                if passes >> pass & 1 != 0 {
                    let book = ends(bits.read(8))?;
                    // A row that is longer than the stretch would be for nothing.
                    let is_good = books.get(book as usize).is_some_and(|book| book.has_values() && book.dimensions <= stretch);
                    if !is_good {
                        return Err(MediaError::CONTRADICTS);
                    }
                    *own = Some(book as u8);
                }
            }
            classes.push(own);
        }
        if end < begin || books.get(usize::from(class_book)).is_none_or(|book| book.dimensions == 0) {
            return Err(MediaError::CONTRADICTS);
        }
        Ok(Self { kind, begin, end, stretch, class_book, classes })
    }

    /// How many stretches there are at the most in a block with `length` pitches.
    pub fn stretches(&self, channels: usize, length: usize) -> usize {
        // Together they may have more than each alone, where a stretch is cut off at the
        // end of every channel.
        (self.end - self.begin).min(channels * length) / self.stretch + channels * (length / self.stretch)
    }

    /// Reads the values of some channels and adds them to what is in `values`, where each
    /// channel has `length` places. `channels` says which ones, and whether anything is
    /// written of each. If the packet ends, what was read until then is what there is.
    /// `class_of` has room for the class of each stretch.
    pub fn add(&self, bits: &mut Bits<'_>, books: &[Book], channels: &[(usize, bool)], length: usize, values: &mut [f32], class_of: &mut [u8]) {
        if channels.iter().all(|&(_, is_written)| !is_written) {
            return;
        }
        // Together the channels are one, which is as long as all of them.
        let (rows, all) = if self.kind == Order::Together { (1, length * channels.len()) } else { (channels.len(), length) };
        let (begin, end) = (self.begin.min(all), self.end.min(all));
        let stretches = (end - begin) / self.stretch;
        // Nothing but the end of the packet is possible in there.
        let _ = self.read_passes(bits, books, channels, (rows, stretches, begin, length), values, class_of);
    }

    fn read_passes(
        &self,
        bits: &mut Bits<'_>,
        books: &[Book],
        channels: &[(usize, bool)],
        (rows, stretches, begin, length): (usize, usize, usize, usize),
        values: &mut [f32],
        class_of: &mut [u8],
    ) -> Option<()> {
        let class_book = &books[usize::from(self.class_book)];
        let is_written = |row: usize| self.kind == Order::Together || channels[row].1;
        for pass in 0..PASSES {
            for from in (0..stretches).step_by(class_book.dimensions) {
                let to = (from + class_book.dimensions).min(stretches);
                if pass == 0 {
                    for row in (0..rows).filter(|&row| is_written(row)) {
                        // One number is the classes of all these stretches, the first one in
                        // its highest digit.
                        let mut number = class_book.number(bits)? as usize;
                        for at in (from..from + class_book.dimensions).rev() {
                            if at < to {
                                class_of[row * stretches + at] = (number % self.classes.len()) as u8;
                            }
                            number /= self.classes.len();
                        }
                    }
                }
                for at in from..to {
                    for row in (0..rows).filter(|&row| is_written(row)) {
                        let class = class_of[row * stretches + at];
                        let Some(book) = self.classes[usize::from(class)][pass] else {
                            continue;
                        };
                        let first = begin + at * self.stretch;
                        self.read_stretch(bits, &books[usize::from(book)], |place, value| {
                            let place = first + place;
                            let (channel, place) = match self.kind {
                                Order::Together => (channels[place % channels.len()].0, place / channels.len()),
                                _ => (channels[row].0, place),
                            };
                            values[channel * length + place] += value;
                        })?;
                    }
                }
            }
        }
        Some(())
    }

    fn read_stretch(&self, bits: &mut Bits<'_>, book: &Book, mut each: impl FnMut(usize, f32)) -> Option<()> {
        if self.kind == Order::Spread {
            let step = self.stretch / book.dimensions;
            for at in 0..step {
                book.values(bits, |place, value| each(at + place * step, value))?;
            }
        } else {
            for at in (0..self.stretch).step_by(book.dimensions) {
                book.values(bits, |place, value| {
                    if at + place < self.stretch {
                        each(at + place, value);
                    }
                })?;
            }
        }
        Some(())
    }
}
