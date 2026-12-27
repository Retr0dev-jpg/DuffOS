//! The screen itself: the memory the picture is sent from.
//!
//! On a real computer that memory is far away. What is written to it is gathered on the way and
//! goes quickly; reading one pixel waits for the graphics card, and reading a whole picture
//! takes longer than painting it. So nothing here reads: a [`Screen`] can only be written to. A
//! picture that has to be mixed or moved is made in ordinary memory and is shown from there.

use duffos_kcore::rect::Rect;

use crate::canvas::Canvas;
use crate::font::TextStyle;

/// The memory of the screen, or a part of it.
pub struct Screen<'a>(Canvas<'a>);

impl<'a> Screen<'a> {
    /// The screen whose picture lies at `pixels`, `stride` of them for each row.
    ///
    /// # Safety
    ///
    /// `pixels` must point to `stride * height` pixels of memory that can be written to for as
    /// long as the screen is used, and nothing else may draw there meanwhile. `width` must not be
    /// larger than `stride`.
    pub unsafe fn from_raw(pixels: *mut u32, width: usize, height: usize, stride: usize) -> Self {
        // SAFETY: the caller promises it.
        Self(unsafe { Canvas::from_raw(pixels, width, height, stride) })
    }

    /// Fills all of it with one colour.
    pub fn clear(&mut self, color: u32) {
        self.0.clear(color);
    }

    pub fn fill_rect(&mut self, rect: Rect, color: u32) {
        self.0.fill_rect(rect, color);
    }

    /// Draws a letter with its background, as [`Canvas::draw_char`] does.
    pub fn draw_char(&mut self, x: i32, y: i32, ch: char, style: &TextStyle) {
        self.0.draw_char(x, y, ch, style);
    }

    /// Draws text with its background, as [`Canvas::draw_text`] does.
    pub fn draw_text(&mut self, x: i32, y: i32, text: &str, style: &TextStyle) -> i32 {
        self.0.draw_text(x, y, text, style)
    }

    /// Shows a part of a picture that is as large as the screen, in the same place.
    pub fn show(&mut self, picture: &Canvas<'_>, part: Rect) {
        self.0.copy_from(picture, part, part.x, part.y);
    }
}
