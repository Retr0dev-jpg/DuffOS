//! Things that lie over each other, painted with as little work as they need.
//!
//! What the desktop shows are layers: the background, one window after the other, the taskbar,
//! a menu. Painting all of them from the back to the front always gives the right picture, and
//! most of what is painted that way is covered by the next one. [`paint`] begins at the topmost
//! layer that covers all that is to be painted; and where a layer covers a good deal of it but
//! not all, it paints that part by itself. The pixels are the same to the last one.
//!
//! The [`BackBuffer`] is the copy of the screen in ordinary memory where that happens, with the
//! pointer of the mouse on it. It says which parts of it the screen has to get.

use alloc::vec::Vec;

use duffos_kcore::rect::Rect;

use crate::canvas::Canvas;
use crate::damage::Damage;
use crate::glyphs::Glyphs;
use crate::painter::Painter;
use crate::pointer::{Laid, Pointer};

/// One of the things that lie over each other.
///
/// What it draws may depend on what is below it, but only on that very pixel: a layer that is
/// drawn in parts has to look like one that is drawn whole.
pub trait Layer {
    /// Everything it may draw on: nothing outside of this looks otherwise for it.
    fn reach(&self) -> Rect;

    /// A part of that in which nothing of what is below it can be seen: every pixel there gets a
    /// colour that does not depend on the one before. Empty if there is none.
    fn covers(&self) -> Rect;

    /// Draws it, in the coordinates of the screen. Only `part` is asked for, and the painter
    /// leaves out what lies outside.
    fn draw(&self, painter: &mut Painter<'_, '_>, part: Rect);
}

/// A part that a layer covers is painted by itself if it has so many pixels: below that
/// it costs more to paint one part more than to paint a few pixels twice.
const WORTH_A_PART: u64 = 4096;
/// So many parts may wait at the same time. Where there would be more, they stay in one piece.
const WAITING: usize = 32;

/// Paints `part` of the screen: the layers, which are in their order from the back to the front.
/// The lowest has to cover all of the screen. Answers how many pixels the layers were asked
/// for, all together.
pub fn paint<L: Layer>(layers: &[L], screen: &mut Canvas<'_>, part: Rect) -> u64 {
    let mut waiting = [Rect::default(); WAITING];
    waiting[0] = part.intersect(&screen.bounds());
    let mut count = 1;
    let mut drawn = 0;
    while count > 0 {
        count -= 1;
        let part = waiting[count];
        if part.is_empty() {
            continue;
        }
        let has_room = count + 4 <= WAITING;
        let from_top = layers.iter().enumerate().rev().map(|(place, layer)| (place, layer.covers().intersect(&part)));
        let (from, covered) = from_top
            .into_iter()
            .find(|(_, covered)| *covered == part || has_room && covered.pixels() >= WORTH_A_PART)
            .unwrap_or((0, part));
        if covered != part {
            waiting[count..count + 4].copy_from_slice(&part.around(&covered));
            count += 4;
        }
        drawn += paint_from(&layers[from..], screen, covered);
    }
    drawn
}

/// Paints a part with all of the layers.
fn paint_from<L: Layer>(layers: &[L], screen: &mut Canvas<'_>, part: Rect) -> u64 {
    let mut canvas = screen.region(part);
    let mut painter = Painter::with_origin(&mut canvas, part.x, part.y);
    let mut drawn = 0;
    for layer in layers {
        let here = layer.reach().intersect(&part);
        if !here.is_empty() {
            layer.draw(&mut painter, part);
            drawn += here.pixels();
        }
    }
    drawn
}

/// What a filled rectangle with rounded corners covers: the band between the corners, as wide as
/// it is. One without round corners covers all of itself.
pub fn covered_by_round(rect: Rect, radius: i32) -> Rect {
    let radius = radius.clamp(0, rect.w.min(rect.h).max(0) / 2);
    Rect::new(rect.x, rect.y + radius, rect.w, rect.h - 2 * radius)
}

/// How many parts of the screen are painted by themselves at most.
pub const PARTS: usize = 32;

/// The screen as it should be, and what of it is not painted yet.
#[derive(Default)]
pub struct BackBuffer {
    pixels: Vec<u32>,
    width: usize,
    height: usize,
    damage: Damage<PARTS>,
    /// The pointer as it lies there, and what is below it.
    pointer: Option<Laid>,
}

/// What came of painting.
pub struct Painted {
    /// What the screen has to get.
    pub parts: Damage<PARTS>,
    /// How many pixels were drawn for that, those of each layer counted.
    pub drawn: u64,
}

impl BackBuffer {
    /// One for a screen of this size, in one colour. `None` if there is no memory for it.
    pub fn new(width: usize, height: usize, color: u32) -> Option<Self> {
        let mut pixels = Vec::new();
        let count = width.checked_mul(height)?;
        pixels.try_reserve_exact(count).ok()?;
        pixels.resize(count, color);
        Some(Self { pixels, width, height, ..Self::default() })
    }

    /// The part of the screen that is painted.
    pub fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.width as i32, self.height as i32)
    }

    /// Takes note that a part of the screen looks otherwise than before.
    pub fn add_damage(&mut self, rect: Rect) {
        self.damage.add(rect.intersect(&self.bounds()));
    }

    /// Whether nothing has to be painted, and the pointer has this shape and is in this place.
    pub fn is_up_to_date(&self, shape: Pointer, at: (i32, i32)) -> bool {
        self.damage.is_empty() && self.pointer.as_ref().is_some_and(|laid| laid.is(shape, at))
    }

    /// The picture, to be copied to the screen.
    pub fn picture(&mut self) -> Canvas<'_> {
        Canvas::from_slice(&mut self.pixels, self.width, self.height, self.width)
    }

    /// Paints what has to be painted, with letters from `glyphs`, and lays the pointer where it
    /// belongs.
    pub fn paint<L: Layer>(&mut self, layers: &[L], shape: Pointer, at: (i32, i32), glyphs: &Glyphs) -> Painted {
        let damage = core::mem::take(&mut self.damage);
        let mut parts = damage;
        // Whatever is painted must find no pointer there, and one that is painted over is laid
        // down anew.
        let stays = |laid: &Laid| laid.is(shape, at) && !damage.meets(&laid.area());
        if let Some(laid) = self.pointer.take_if(|laid| !stays(laid)) {
            laid.lift(&mut self.picture());
            parts.add(laid.area());
        }
        let mut picture = self.picture().with_glyphs(glyphs);
        let drawn = damage.parts().iter().map(|&part| paint(layers, &mut picture, part)).sum();
        if self.pointer.is_none() {
            let laid = Laid::lay(&mut self.picture(), shape, at);
            parts.add(laid.area());
            self.pointer = Some(laid);
        }
        Painted { parts, drawn }
    }

    /// Leaves nothing of the picture in memory, nor of what is below the pointer.
    pub fn wipe(&mut self) {
        self.pixels.fill(0);
        if let Some(laid) = &mut self.pointer {
            laid.wipe();
        }
        // Or the compiler sees that nobody reads it any more, and leaves it out.
        core::hint::black_box((&self.pixels, &self.pointer));
        self.pointer = None;
    }
}
