//! Finished letters: with their colour, on the colour of what they stand on.
//!
//! A letter comes out of the font as the share of each pixel that it covers, and each of those
//! is mixed with what is below. Most text stands on one plain colour, and the same letters come
//! again and again: what came of mixing them is kept, and is copied the next time. So much of
//! it is kept as the memory of the computer allows ([`Glyphs::for_memory`]).

use alloc::vec::Vec;
use core::cell::RefCell;

use crate::color::Blender;
use crate::font::{self, CELL_H, CELL_W, Weight};

/// The pixels of a finished letter, row by row.
pub type Finished = [u32; CELL_W * CELL_H];

/// What a finished letter was made of.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Letter {
    pub ch: char,
    pub weight: Weight,
    /// The colour of the letter, and the one it stands on, as pixels.
    pub ink: u32,
    pub ground: u32,
}

struct Slot {
    letter: Option<Letter>,
    /// It was asked for after the one it shares its place with.
    is_later: bool,
    pixels: Finished,
}

const EMPTY: Slot = Slot { letter: None, is_later: false, pixels: [0; CELL_W * CELL_H] };

/// A letter has two places it can be in. If both are taken, the one that was asked for longer
/// ago has to go.
const PLACES: usize = 2;
/// No store has more letters. Those of one language in two weights and a few colours find room.
const MOST_LETTERS: usize = 256;
/// One that has fewer is not worth its memory.
const FEWEST_LETTERS: usize = 64;

/// The store of finished letters. It is empty, and takes no memory, until the first letter is
/// asked for.
pub struct Glyphs {
    slots: RefCell<Vec<Slot>>,
    letters: usize,
}

impl Glyphs {
    /// A store for a computer with so much memory: it takes a four-thousandth of it at most, and
    /// nothing at all where that is next to nothing.
    pub fn for_memory(bytes: u64) -> Self {
        let letters = (bytes / 4096 / size_of::<Slot>() as u64).min(MOST_LETTERS as u64) as usize;
        let letters = if letters < FEWEST_LETTERS { 0 } else { 1 << letters.ilog2() };
        Self { slots: RefCell::new(Vec::new()), letters }
    }

    /// How many letters it keeps at most.
    pub fn most(&self) -> usize {
        self.letters
    }

    /// Hands a finished letter to `take`. `false` if this store has none to give: it keeps
    /// nothing, or no font has the letter by now.
    pub fn with(&self, letter: Letter, blender: &Blender, take: impl FnOnce(&Finished)) -> bool {
        if self.letters == 0 {
            return false;
        }
        let mut slots = self.slots.borrow_mut();
        if slots.is_empty() {
            if slots.try_reserve_exact(self.letters).is_err() {
                return false;
            }
            slots.resize_with(self.letters, || EMPTY);
        }
        let pair = place_of(&letter, self.letters / PLACES) * PLACES;
        let pair = &mut slots[pair..pair + PLACES];
        let place = match pair.iter().position(|slot| slot.letter == Some(letter)) {
            Some(place) => place,
            None => {
                let place = usize::from(pair[0].is_later);
                let slot = &mut pair[place];
                if !finish(&letter, blender, &mut slot.pixels) {
                    slot.letter = None;
                    return false;
                }
                slot.letter = Some(letter);
                place
            }
        };
        pair[place].is_later = true;
        pair[1 - place].is_later = false;
        take(&pair[place].pixels);
        true
    }

    /// Forgets all letters, and leaves nothing of them in memory.
    pub fn wipe(&mut self) {
        let slots = self.slots.get_mut();
        slots.fill_with(|| EMPTY);
        // Or the compiler sees that nobody reads them any more, and leaves it out.
        core::hint::black_box(slots);
    }
}

/// Which pair of places a letter goes to, of so many.
fn place_of(letter: &Letter, pairs: usize) -> usize {
    // An odd number whose bits look like chance: a multiplication spreads each bit of what is
    // mixed over all those above it.
    const MIX: u64 = 0x9E37_79B9_7F4A_7C15;
    let which = letter.ch as u64 | (letter.weight as u64) << 32;
    let colours = u64::from(letter.ink) << 32 | u64::from(letter.ground);
    let mixed = (which.wrapping_mul(MIX) ^ colours).wrapping_mul(MIX);
    ((mixed >> 32) % pairs as u64) as usize
}

/// Makes a finished letter. `false` if no font has it: what stands in for it now may not do
/// so the next time.
fn finish(letter: &Letter, blender: &Blender, pixels: &mut Finished) -> bool {
    let mut cell = [0; CELL_W * CELL_H];
    if !font::rasterize_known(letter.ch, letter.weight, &mut cell) {
        return false;
    }
    for (pixel, coverage) in pixels.iter_mut().zip(cell) {
        *pixel = blender.blend(letter.ground, letter.ink, coverage);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const LETTER: Letter = Letter { ch: 'g', weight: Weight::Regular, ink: 0x0010_2030, ground: 0x00F0_F1F2 };

    fn finished(letter: Letter) -> Finished {
        let mut pixels = [0; CELL_W * CELL_H];
        assert!(finish(&letter, &Blender::current(), &mut pixels));
        pixels
    }

    #[test]
    fn the_more_memory_the_more_letters_and_none_with_little() {
        let most = |megabytes: u64| Glyphs::for_memory(megabytes << 20).most();
        assert_eq!([0, 64, 100].map(most), [0; 3]);
        assert_eq!([160, 256, 512, 1024, 4096, 1 << 20].map(most), [64, 64, 128, 256, 256, 256]);
        for megabytes in 1..5000 {
            let bytes = most(megabytes) * size_of::<Slot>();
            assert!(bytes as u64 * 4096 <= megabytes << 20 && bytes <= 140 * 1024);
        }
    }

    #[test]
    fn a_letter_is_the_same_whether_it_was_kept_or_not() {
        let store = Glyphs::for_memory(512 << 20);
        let blender = Blender::current();
        // Three rounds over more letters than there is room for.
        for _ in 0..3 {
            for (ch, ink) in ('!'..='~').flat_map(|ch| [(ch, 0x0010_2030), (ch, 0x00FF_FFFF), (ch, 0x0062_727D)]) {
                for weight in [Weight::Regular, Weight::Bold] {
                    let letter = Letter { ch, weight, ink, ..LETTER };
                    let mut pixels = [0; CELL_W * CELL_H];
                    assert!(store.with(letter, &blender, |finished| pixels = *finished));
                    assert!(pixels == finished(letter), "{ch}");
                }
            }
        }
    }

    #[test]
    fn a_text_that_is_drawn_again_finds_its_letters() {
        let store = Glyphs::for_memory(512 << 20);
        let blender = Blender::current();
        let text = "the quick brown fox jumps over the lazy dog";
        let draw = || text.chars().for_each(|ch| assert!(store.with(Letter { ch, ..LETTER }, &blender, |_| {})));
        draw();
        // Spoil what is kept, and see that it is what is handed out.
        store.slots.borrow_mut().iter_mut().for_each(|slot| slot.pixels = [1; CELL_W * CELL_H]);
        let mut kept = 0;
        for ch in text.chars() {
            store.with(Letter { ch, ..LETTER }, &blender, |pixels| kept += usize::from(pixels[0] == 1));
        }
        assert!(kept > text.len() * 9 / 10, "{kept} of {}", text.len());
    }

    #[test]
    fn nothing_is_left_of_letters_that_are_wiped() {
        let mut store = Glyphs::for_memory(512 << 20);
        let blender = Blender::current();
        assert!(store.with(LETTER, &blender, |_| {}));
        store.wipe();
        assert!(store.slots.borrow().iter().all(|slot| slot.letter.is_none() && slot.pixels == [0; CELL_W * CELL_H]));
        assert!(store.with(LETTER, &blender, |pixels| assert!(*pixels == finished(LETTER))));
    }

    #[test]
    fn a_letter_no_font_has_is_not_kept() {
        let store = Glyphs::for_memory(512 << 20);
        assert!(!store.with(Letter { ch: 'Ω', ..LETTER }, &Blender::current(), |_| panic!("there is none")));
        assert!(!Glyphs::for_memory(0).with(LETTER, &Blender::current(), |_| panic!("it keeps none")));
    }
}
