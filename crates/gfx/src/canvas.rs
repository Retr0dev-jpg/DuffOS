//! Drawing primitives over a 32-bit pixel buffer.
//!
//! A [`Canvas`] is a view of pixels in the framebuffer's native format. The
//! same code draws on the real framebuffer, on the compositor's back buffer
//! and on window surfaces. All operations clip to the canvas bounds, so no
//! coordinate can cause an out-of-bounds write.

use core::marker::PhantomData;

pub use duffos_kcore::rect::Rect;

use crate::color::Blender;
use crate::font::{self, CELL_H, CELL_W, TextStyle, Weight};
use crate::glyphs::{Glyphs, Letter};

/// Room for how dark a shadow is at each whole pixel of the way out of a corner and off.
const MOST_SHADOW_ROWS: usize = 32;

/// A mutable view of a pixel buffer.
pub struct Canvas<'a> {
    pixels: *mut u32,
    width: usize,
    height: usize,
    stride: usize,
    /// Where finished letters are kept.
    glyphs: Option<&'a Glyphs>,
    _borrow: PhantomData<&'a mut [u32]>,
}

impl<'a> Canvas<'a> {
    /// Creates a canvas over a slice of pixels with `stride` pixels per row.
    ///
    /// The visible size is reduced if the slice is too short for it.
    pub fn from_slice(pixels: &'a mut [u32], width: usize, height: usize, stride: usize) -> Self {
        let stride = stride.max(1);
        let width = width.min(stride);
        let height = height.min(pixels.len() / stride);
        Self {
            pixels: pixels.as_mut_ptr(),
            width,
            height,
            stride,
            glyphs: None,
            _borrow: PhantomData,
        }
    }

    /// Creates a canvas over raw pixel memory, such as the framebuffer.
    ///
    /// # Safety
    ///
    /// `pixels` must point to at least `stride * height` writable `u32`
    /// values that nothing else accesses for the lifetime `'a`, and
    /// `width <= stride` must hold.
    pub(crate) unsafe fn from_raw(pixels: *mut u32, width: usize, height: usize, stride: usize) -> Self {
        Self {
            pixels,
            width,
            height,
            stride,
            glyphs: None,
            _borrow: PhantomData,
        }
    }

    /// The same canvas with a store of finished letters, which make drawing text quicker.
    pub fn with_glyphs(self, glyphs: &'a Glyphs) -> Self {
        Self { glyphs: Some(glyphs), ..self }
    }

    /// How many pixels it is wide and high.
    pub fn size(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    /// The rectangle covering the whole canvas.
    pub fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.width as i32, self.height as i32)
    }

    /// A canvas for the part of this one that lies inside `rect`. The part
    /// is `rect` clipped to this canvas; its top-left corner becomes the
    /// origin of the new canvas.
    pub fn region(&mut self, rect: Rect) -> Canvas<'_> {
        let part = rect.intersect(&self.bounds());
        if part.is_empty() {
            return Canvas {
                pixels: self.pixels,
                width: 0,
                height: 0,
                stride: self.stride,
                glyphs: None,
                _borrow: PhantomData,
            };
        }
        Canvas {
            // SAFETY: `part` lies inside this canvas, so its first pixel and
            // the `stride * height` pixels behind it (of which the new canvas
            // only touches the first `width` of each row) are inside the
            // memory this canvas owns. The borrow of `self` keeps the two
            // canvases from being used at the same time.
            pixels: unsafe {
                self.pixels
                    .add(part.y as usize * self.stride + part.x as usize)
            },
            width: part.w as usize,
            height: part.h as usize,
            stride: self.stride,
            glyphs: self.glyphs,
            _borrow: PhantomData,
        }
    }

    /// Sets one pixel; nothing happens if it lies outside of the canvas.
    pub fn put_pixel(&mut self, x: i32, y: i32, color: u32) {
        if self.bounds().contains(x, y) {
            self.row_mut(y as usize, x as usize, 1)[0] = color;
        }
    }

    /// Returns one row segment as a slice. The caller must have clipped.
    fn row_mut(&mut self, y: usize, x: usize, len: usize) -> &mut [u32] {
        debug_assert!(y < self.height && x + len <= self.width);
        // SAFETY: callers pass coordinates clipped to the canvas bounds, and
        // the canvas owns `stride * height` pixels.
        unsafe { core::slice::from_raw_parts_mut(self.pixels.add(y * self.stride + x), len) }
    }

    fn row(&self, y: usize, x: usize, len: usize) -> &[u32] {
        debug_assert!(y < self.height && x + len <= self.width);
        // SAFETY: as in `row_mut`.
        unsafe { core::slice::from_raw_parts(self.pixels.add(y * self.stride + x), len) }
    }

    /// Fills the whole canvas with one colour.
    pub fn clear(&mut self, color: u32) {
        self.fill_rect(self.bounds(), color);
    }

    /// Fills a rectangle with one colour.
    pub fn fill_rect(&mut self, rect: Rect, color: u32) {
        let clipped = rect.intersect(&self.bounds());
        if clipped.is_empty() {
            return;
        }
        for y in clipped.y..clipped.bottom() {
            self.row_mut(y as usize, clipped.x as usize, clipped.w as usize)
                .fill(color);
        }
    }

    /// Draws a one-pixel outline just inside `rect`.
    pub fn frame_rect(&mut self, rect: Rect, color: u32) {
        if rect.is_empty() {
            return;
        }
        self.fill_rect(Rect::new(rect.x, rect.y, rect.w, 1), color);
        self.fill_rect(Rect::new(rect.x, rect.bottom() - 1, rect.w, 1), color);
        self.fill_rect(Rect::new(rect.x, rect.y, 1, rect.h), color);
        self.fill_rect(Rect::new(rect.right() - 1, rect.y, 1, rect.h), color);
    }

    /// Draws one character cell (glyph and background) with its top-left
    /// corner at `(x, y)`.
    pub fn draw_char(&mut self, x: i32, y: i32, ch: char, style: &TextStyle) {
        let cell_rect = Rect::new(x, y, CELL_W as i32, CELL_H as i32);
        let clipped = cell_rect.intersect(&self.bounds());
        if clipped.is_empty() {
            return;
        }
        if ch == ' ' {
            self.fill_rect(clipped, style.background());
            return;
        }
        let bitmap = font::rasterize(ch);
        for py in clipped.y..clipped.bottom() {
            let glyph_row = (py - y) as usize * CELL_W;
            let first = (clipped.x - x) as usize;
            let row = self.row_mut(py as usize, clipped.x as usize, clipped.w as usize);
            for (offset, pixel) in row.iter_mut().enumerate() {
                *pixel = style.pixel(bitmap[glyph_row + first + offset]);
            }
        }
    }

    /// Draws text starting at `(x, y)` and returns the x coordinate after the
    /// last character. There is no wrapping; text beyond the canvas is clipped.
    pub fn draw_text(&mut self, x: i32, y: i32, text: &str, style: &TextStyle) -> i32 {
        let mut cursor = x;
        for ch in font::signs(text) {
            if cursor >= self.width as i32 {
                break;
            }
            self.draw_char(cursor, y, ch, style);
            cursor = cursor.saturating_add(CELL_W as i32);
        }
        cursor
    }

    /// Copies `src_rect` of another canvas to `(dst_x, dst_y)` on this one.
    pub fn copy_from(&mut self, src: &Canvas<'_>, src_rect: Rect, dst_x: i32, dst_y: i32) {
        // Clip against the source, then against the destination, keeping the
        // two rectangles in step.
        let src_clipped = src_rect.intersect(&src.bounds());
        if src_clipped.is_empty() {
            return;
        }
        let dst_rect = Rect::new(
            dst_x.saturating_add(src_clipped.x - src_rect.x),
            dst_y.saturating_add(src_clipped.y - src_rect.y),
            src_clipped.w,
            src_clipped.h,
        );
        let dst_clipped = dst_rect.intersect(&self.bounds());
        if dst_clipped.is_empty() {
            return;
        }
        let src_x = (src_clipped.x + (dst_clipped.x - dst_rect.x)) as usize;
        let src_y = (src_clipped.y + (dst_clipped.y - dst_rect.y)) as usize;
        let width = dst_clipped.w as usize;
        for row in 0..dst_clipped.h as usize {
            let source = src.row(src_y + row, src_x, width);
            self.row_mut(dst_clipped.y as usize + row, dst_clipped.x as usize, width)
                .copy_from_slice(source);
        }
    }

    /// Copies a picture, given as rows of `width` pixels, to `(x, y)`.
    pub fn draw_image(&mut self, x: i32, y: i32, pixels: &[u32], width: usize) {
        if width == 0 {
            return;
        }
        let area = Rect::new(x, y, width as i32, (pixels.len() / width) as i32);
        let clipped = area.intersect(&self.bounds());
        if clipped.is_empty() {
            return;
        }
        let (first, count) = ((clipped.x - x) as usize, clipped.w as usize);
        for row in clipped.y..clipped.bottom() {
            let from = (row - y) as usize * width + first;
            self.row_mut(row as usize, clipped.x as usize, count)
                .copy_from_slice(&pixels[from..from + count]);
        }
    }

    // --- Smooth shapes ----------------------------------------------------
    //
    // Everything below mixes colours with what is already on the canvas, so
    // that edges look smooth and shapes can be drawn on any background.

    /// The value of one pixel, if it lies on the canvas.
    pub fn pixel(&self, x: i32, y: i32) -> Option<u32> {
        self.bounds()
            .contains(x, y)
            .then(|| self.row(y as usize, x as usize, 1)[0])
    }

    /// The first pixel in which it differs from another picture of the same size, for tests.
    pub fn first_difference(&self, other: &Canvas<'_>) -> Option<(i32, i32)> {
        let row = |y: usize| (self.row(y, 0, self.width), other.row(y, 0, self.width));
        let y = (0..self.height).find(|&y| row(y).0 != row(y).1)?;
        let x = row(y).0.iter().zip(row(y).1).position(|(one, other)| one != other)?;
        Some((x as i32, y as i32))
    }

    /// Lays a colour over one pixel with the given opacity.
    #[inline]
    pub fn blend_pixel(&mut self, x: i32, y: i32, color: u32, alpha: u8, blender: &Blender) {
        if alpha != 0 && self.bounds().contains(x, y) {
            let pixel = &mut self.row_mut(y as usize, x as usize, 1)[0];
            *pixel = blender.blend(*pixel, color, alpha);
        }
    }

    /// Lays a colour over a rectangle with the given opacity.
    pub fn blend_rect(&mut self, rect: Rect, color: u32, alpha: u8) {
        let clipped = rect.intersect(&self.bounds());
        if clipped.is_empty() || alpha == 0 {
            return;
        }
        let blender = Blender::current();
        for y in clipped.y..clipped.bottom() {
            blender.blend_row(self.row_mut(y as usize, clipped.x as usize, clipped.w as usize), color, alpha);
        }
    }

    /// Fills a rectangle whose corners are rounded with `radius`.
    pub fn fill_round_rect(&mut self, rect: Rect, radius: i32, color: u32) {
        self.fill_round_rect_corners(rect, radius, color, Corners::ALL);
    }

    /// Fills a rectangle of which only the given corners are rounded.
    pub fn fill_round_rect_corners(
        &mut self,
        rect: Rect,
        radius: i32,
        color: u32,
        corners: Corners,
    ) {
        if rect.is_empty() || rect.intersect(&self.bounds()).is_empty() {
            return;
        }
        let radius = radius.clamp(0, rect.w.min(rect.h) / 2);
        if radius == 0 {
            self.fill_rect(rect, color);
            return;
        }
        // The band between the corners, then the strips above and below it.
        self.fill_rect(
            Rect::new(rect.x, rect.y + radius, rect.w, rect.h - 2 * radius),
            color,
        );
        self.fill_rect(
            Rect::new(rect.x + radius, rect.y, rect.w - 2 * radius, radius),
            color,
        );
        self.fill_rect(
            Rect::new(
                rect.x + radius,
                rect.bottom() - radius,
                rect.w - 2 * radius,
                radius,
            ),
            color,
        );
        let blender = Blender::current();
        for (corner, rounded) in corners.each() {
            let square = corner.square(rect, radius);
            if !rounded {
                self.fill_rect(square, color);
                continue;
            }
            for j in 0..radius {
                for i in 0..radius {
                    let (x, y) = corner.place(rect, i, j);
                    self.blend_pixel(x, y, color, corner_coverage(radius, i, j), &blender);
                }
            }
        }
    }

    /// Draws a line one pixel wide just inside a rectangle with rounded
    /// corners.
    pub fn stroke_round_rect(&mut self, rect: Rect, radius: i32, color: u32) {
        if rect.is_empty() || rect.intersect(&self.bounds()).is_empty() {
            return;
        }
        let radius = radius.clamp(0, rect.w.min(rect.h) / 2);
        if radius == 0 {
            self.frame_rect(rect, color);
            return;
        }
        self.fill_rect(
            Rect::new(rect.x + radius, rect.y, rect.w - 2 * radius, 1),
            color,
        );
        self.fill_rect(
            Rect::new(rect.x + radius, rect.bottom() - 1, rect.w - 2 * radius, 1),
            color,
        );
        self.fill_rect(
            Rect::new(rect.x, rect.y + radius, 1, rect.h - 2 * radius),
            color,
        );
        self.fill_rect(
            Rect::new(rect.right() - 1, rect.y + radius, 1, rect.h - 2 * radius),
            color,
        );
        let blender = Blender::current();
        for (corner, _) in Corners::ALL.each() {
            for j in 0..radius {
                for i in 0..radius {
                    // The ring between the outer circle and one that lies a
                    // pixel further in.
                    let outer = corner_coverage(radius, i, j);
                    let inner = if i >= 1 && j >= 1 {
                        corner_coverage(radius - 1, i - 1, j - 1)
                    } else {
                        0
                    };
                    let (x, y) = corner.place(rect, i, j);
                    self.blend_pixel(x, y, color, outer.saturating_sub(inner), &blender);
                }
            }
        }
    }

    /// Copies `src_rect` of another canvas to `(dst_x, dst_y)` like
    /// [`Self::copy_from`], but leaves the two bottom corners rounded with
    /// `radius`: there the copy is mixed with what the canvas shows already.
    pub fn copy_from_round_bottom(
        &mut self,
        src: &Canvas<'_>,
        src_rect: Rect,
        dst_x: i32,
        dst_y: i32,
        radius: i32,
    ) {
        let radius = radius.clamp(0, src_rect.w.min(src_rect.h) / 2);
        let upper = Rect::new(src_rect.x, src_rect.y, src_rect.w, src_rect.h - radius);
        self.copy_from(src, upper, dst_x, dst_y);
        let middle = Rect::new(
            src_rect.x + radius,
            src_rect.bottom() - radius,
            src_rect.w - 2 * radius,
            radius,
        );
        self.copy_from(src, middle, dst_x + radius, dst_y + src_rect.h - radius);
        let blender = Blender::current();
        let target = Rect::new(dst_x, dst_y, src_rect.w, src_rect.h);
        for corner in [Corner::BottomLeft, Corner::BottomRight] {
            for j in 0..radius {
                for i in 0..radius {
                    let (x, y) = corner.place(target, i, j);
                    let Some(pixel) = src.pixel(x - dst_x + src_rect.x, y - dst_y + src_rect.y)
                    else {
                        continue;
                    };
                    self.blend_pixel(x, y, pixel, corner_coverage(radius, i, j), &blender);
                }
            }
        }
    }

    /// Draws the soft shadow of a rectangle with rounded corners: darkest
    /// under the rectangle, fading out over `spread` pixels around it.
    /// Pixels inside `covered` are left alone, since whatever throws the
    /// shadow is drawn there afterwards.
    pub fn draw_shadow(
        &mut self,
        rect: Rect,
        radius: i32,
        spread: i32,
        strength: u8,
        covered: Rect,
    ) {
        let area = Rect::new(
            rect.x - spread,
            rect.y - spread,
            rect.w + 2 * spread,
            rect.h + 2 * spread,
        )
        .intersect(&self.bounds());
        if area.is_empty() || spread <= 0 {
            return;
        }
        let blender = Blender::current();
        // Distances are counted in sixteenths of a pixel, from the
        // rectangle that is left when the rounded corners are cut away,
        // less the radius of the corners.
        let reach = (spread * 16) as u32;
        let radius = radius.clamp(0, rect.w.min(rect.h) / 2);
        let rect = rect.inset(radius);
        let darkness = |distance: u32| {
            let left = reach.saturating_sub(distance.saturating_sub(radius as u32 * 16));
            (strength as u32 * left * left / (reach * reach)) as u8
        };
        // Straight above, below and beside the rectangle the distance is a whole number of
        // pixels, and most of the shadow lies there.
        let straight: [u8; MOST_SHADOW_ROWS] = core::array::from_fn(|pixels| darkness(pixels as u32 * 16));
        let at = |dx: i32, dy: i32| match (dx, dy) {
            (0, d) | (d, 0) => straight.get(d as usize).copied().unwrap_or_else(|| darkness(d as u32 * 16)),
            _ => darkness(isqrt(((dx * dx + dy * dy) * 256) as u32)),
        };
        for y in area.y..area.bottom() {
            let dy = (rect.y - y).max(y - (rect.bottom() - 1)).max(0);
            // Straight to the other side of what throws the shadow.
            let hidden = if y >= covered.y && y < covered.bottom() { covered.intersect(&area) } else { Rect::default() };
            let sides = if hidden.w > 0 { [(area.x, hidden.x), (hidden.right(), area.right())] } else { [(area.x, area.right()), (0, 0)] };
            for (from, to) in sides.into_iter().filter(|(from, to)| from < to) {
                // In between the shadow is equally dark all along the row.
                let (first, last) = (rect.x.clamp(from, to), rect.right().clamp(from, to));
                for x in (from..first).chain(last..to) {
                    let dx = (rect.x - x).max(x - (rect.right() - 1)).max(0);
                    let pixel = &mut self.row_mut(y as usize, x as usize, 1)[0];
                    *pixel = blender.blend(*pixel, 0, at(dx, dy));
                }
                if first < last {
                    blender.blend_row(self.row_mut(y as usize, first as usize, (last - first) as usize), 0, at(0, dy));
                }
            }
        }
    }

    /// Draws text over whatever the canvas shows, without a background of
    /// its own. Returns the x coordinate after the last character.
    pub fn draw_text_over(
        &mut self,
        x: i32,
        y: i32,
        text: &str,
        color: u32,
        weight: Weight,
    ) -> i32 {
        let blender = Blender::current();
        let mut cursor = x;
        for ch in font::signs(text) {
            if cursor >= self.width as i32 {
                break;
            }
            let cell = Rect::new(cursor, y, CELL_W as i32, CELL_H as i32).intersect(&self.bounds());
            if ch != ' ' && !cell.is_empty() && !self.draw_finished(cell, ch, weight, color, &blender) {
                let bitmap = font::rasterize_weight(ch, weight);
                for py in cell.y..cell.bottom() {
                    let glyph_row = (py - y) as usize * CELL_W + (cell.x - cursor) as usize;
                    let row = self.row_mut(py as usize, cell.x as usize, cell.w as usize);
                    for (offset, pixel) in row.iter_mut().enumerate() {
                        let coverage = bitmap[glyph_row + offset];
                        if coverage != 0 {
                            *pixel = blender.blend(*pixel, color, coverage);
                        }
                    }
                }
            }
            cursor = cursor.saturating_add(CELL_W as i32);
        }
        cursor
    }

    /// Draws a letter with what the store of finished ones has of it: if there is a store, if the
    /// whole `cell` lies on the canvas, and if one plain colour is all that is below. Returns
    /// whether that was so.
    fn draw_finished(&mut self, cell: Rect, ch: char, weight: Weight, color: u32, blender: &Blender) -> bool {
        let Some(glyphs) = self.glyphs else {
            return false;
        };
        if (cell.w, cell.h) != (CELL_W as i32, CELL_H as i32) {
            return false;
        }
        let ground = self.row(cell.y as usize, cell.x as usize, 1)[0];
        // The rows have a length that is known here, so that the compiler makes a few moves of
        // each. Calling the function that copies memory takes longer than eight pixels do.
        let is_plain = (cell.y..cell.bottom()).all(|y| {
            let row = self.row(y as usize, cell.x as usize, CELL_W).as_chunks::<CELL_W>().0;
            row.iter().all(|row| row.iter().fold(0, |other, pixel| other | (pixel ^ ground)) == 0)
        });
        is_plain
            && glyphs.with(Letter { ch, weight, ink: color, ground }, blender, |finished| {
                for (y, finished) in (cell.y..).zip(finished.as_chunks::<CELL_W>().0) {
                    let row = self.row_mut(y as usize, cell.x as usize, CELL_W).as_chunks_mut::<CELL_W>().0;
                    row.iter_mut().for_each(|row| *row = *finished);
                }
            })
    }

    /// Draws text like [`Self::draw_text_over`] in another height, one of
    /// [`font::HEIGHTS`]: for the one thing in a window that is to be read
    /// first. A character is half as wide as it is high.
    pub fn draw_tall_text(&mut self, x: i32, y: i32, text: &str, height: usize, color: u32, weight: Weight) -> i32 {
        let width = height / 2;
        let mut glyph = alloc::vec![0u8; width * height];
        let mut cursor = x;
        for ch in font::signs(text) {
            if cursor >= self.width as i32 {
                break;
            }
            if ch != ' ' && cursor + width as i32 > 0 {
                font::rasterize_at(ch, weight, height, &mut glyph);
                self.draw_mask(cursor, y, &glyph, width, color);
            }
            cursor = cursor.saturating_add(width as i32);
        }
        cursor
    }

    /// Draws text like [`Self::draw_text_over`], cut to `max_width` pixels.
    /// Three dots stand for what did not fit.
    pub fn draw_text_fitted(
        &mut self,
        x: i32,
        y: i32,
        text: &str,
        max_width: i32,
        color: u32,
        weight: Weight,
    ) -> i32 {
        let columns = (max_width / CELL_W as i32).max(0) as usize;
        if font::text_width(text) <= columns as i32 * CELL_W as i32 {
            return self.draw_text_over(x, y, text, color, weight);
        }
        let mut cursor = x;
        let kept = columns.saturating_sub(3);
        let mut buffer = [0u8; 4];
        for ch in font::signs(text).take(kept).chain("...".chars().take(columns.min(3))) {
            cursor = self.draw_text_over(cursor, y, ch.encode_utf8(&mut buffer), color, weight);
        }
        cursor
    }

    /// Draws a shape given as coverage values (`width` per row) in one
    /// colour, with its top-left corner at `(x, y)`.
    pub fn draw_mask(&mut self, x: i32, y: i32, mask: &[u8], width: usize, color: u32) {
        if width == 0 {
            return;
        }
        let shown = Rect::new(x, y, width as i32, (mask.len() / width) as i32).intersect(&self.bounds());
        if shown.is_empty() {
            return;
        }
        let blender = Blender::current();
        for row in shown.y..shown.bottom() {
            let first = (row - y) as usize * width + (shown.x - x) as usize;
            let pixels = self.row_mut(row as usize, shown.x as usize, shown.w as usize);
            for (pixel, &coverage) in pixels.iter_mut().zip(&mask[first..]) {
                *pixel = blender.blend(*pixel, color, coverage);
            }
        }
    }
}

/// Which corners of a rectangle are rounded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Corners {
    pub top_left: bool,
    pub top_right: bool,
    pub bottom_left: bool,
    pub bottom_right: bool,
}

impl Corners {
    pub const ALL: Self = Self {
        top_left: true,
        top_right: true,
        bottom_left: true,
        bottom_right: true,
    };
    pub const TOP: Self = Self {
        top_left: true,
        top_right: true,
        bottom_left: false,
        bottom_right: false,
    };
    pub const TOP_RIGHT: Self = Self {
        top_left: false,
        top_right: true,
        bottom_left: false,
        bottom_right: false,
    };

    fn each(self) -> [(Corner, bool); 4] {
        [
            (Corner::TopLeft, self.top_left),
            (Corner::TopRight, self.top_right),
            (Corner::BottomLeft, self.bottom_left),
            (Corner::BottomRight, self.bottom_right),
        ]
    }
}

#[derive(Clone, Copy)]
enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    /// The square of `radius` pixels in this corner of `rect`.
    fn square(self, rect: Rect, radius: i32) -> Rect {
        let (x, y) = match self {
            Corner::TopLeft => (rect.x, rect.y),
            Corner::TopRight => (rect.right() - radius, rect.y),
            Corner::BottomLeft => (rect.x, rect.bottom() - radius),
            Corner::BottomRight => (rect.right() - radius, rect.bottom() - radius),
        };
        Rect::new(x, y, radius, radius)
    }

    /// The pixel that lies `i` pixels along and `j` pixels down from this
    /// corner of `rect`, counted towards its inside.
    fn place(self, rect: Rect, i: i32, j: i32) -> (i32, i32) {
        match self {
            Corner::TopLeft => (rect.x + i, rect.y + j),
            Corner::TopRight => (rect.right() - 1 - i, rect.y + j),
            Corner::BottomLeft => (rect.x + i, rect.bottom() - 1 - j),
            Corner::BottomRight => (rect.right() - 1 - i, rect.bottom() - 1 - j),
        }
    }
}

/// How much of the pixel `(i, j)` of a corner square lies inside the
/// quarter circle of `radius` that rounds the corner. `(0, 0)` is the pixel
/// in the corner itself; the centre of the circle is at `(radius, radius)`.
/// Measured at sixteen points of the pixel, which makes the edge smooth.
pub fn corner_coverage(radius: i32, i: i32, j: i32) -> u8 {
    if radius <= 0 {
        return 255;
    }
    // In eighths of a pixel.
    let centre = 8 * radius;
    let mut inside = 0u32;
    for sample_y in 0..4 {
        let dy = centre - (8 * j + 2 * sample_y + 1);
        for sample_x in 0..4 {
            let dx = centre - (8 * i + 2 * sample_x + 1);
            if dx * dx + dy * dy <= centre * centre {
                inside += 1;
            }
        }
    }
    (inside * 255 / 16) as u8
}

/// The whole part of the square root of `value`.
pub fn isqrt(value: u32) -> u32 {
    let mut rest = value;
    let mut root = 0u32;
    let mut bit = 1u32 << 30;
    while bit > rest {
        bit >>= 2;
    }
    while bit != 0 {
        if rest >= root + bit {
            rest -= root + bit;
            root = (root >> 1) + bit;
        } else {
            root >>= 1;
        }
        bit >>= 2;
    }
    root
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;
    use crate::color::Color;

    const SIDE: i32 = 120;

    /// How dark a shadow is at each pixel, from what it says about itself: as dark as `strength`
    /// under the rectangle, and less with the square of the way out of it.
    fn shadow_by_the_book(pixels: &mut [u32], rect: Rect, radius: i32, spread: i32, strength: u8, covered: Rect) {
        let blender = Blender::current();
        let radius = radius.clamp(0, rect.w.min(rect.h) / 2);
        let core = rect.inset(radius);
        for (at, pixel) in pixels.iter_mut().enumerate() {
            let (x, y) = (at as i32 % SIDE, at as i32 / SIDE);
            if covered.contains(x, y) || !rect.inset(-spread).contains(x, y) {
                continue;
            }
            let dx = (core.x - x).max(x - (core.right() - 1)).max(0);
            let dy = (core.y - y).max(y - (core.bottom() - 1)).max(0);
            let distance = isqrt(((dx * dx + dy * dy) * 256) as u32) as i32;
            let left = (spread * 16 - (distance - radius * 16).max(0)).max(0) as u32;
            let alpha = u32::from(strength) * left * left / (spread * 16 * spread * 16) as u32;
            *pixel = blender.blend(*pixel, 0, alpha as u8);
        }
    }

    #[test]
    fn an_accent_is_drawn_on_the_letter_in_front_of_it() {
        let drawn = |text: &str, way: usize| {
            let mut pixels = vec![0x00FF_FFFF; (SIDE * SIDE) as usize];
            let mut canvas = Canvas::from_slice(&mut pixels, SIDE as usize, SIDE as usize, SIDE as usize);
            let end = match way {
                0 => canvas.draw_text(3, 4, text, &TextStyle::new(Color::hex(0), Color::hex(0xFF_FFFF))),
                1 => canvas.draw_text_over(3, 4, text, 0, Weight::Bold),
                2 => canvas.draw_tall_text(3, 4, text, 32, 0, Weight::Regular),
                // Once it fits, and once it is cut.
                3 => canvas.draw_text_fitted(3, 4, text, 9 * CELL_W as i32, 0, Weight::Regular),
                _ => canvas.draw_text_fitted(3, 4, text, 6 * CELL_W as i32, 0, Weight::Regular),
            };
            (pixels, end)
        };
        for way in 0..5 {
            assert!(drawn("e\u{301} cosi\u{300} u", way) == drawn("é così u", way), "{way}");
            // What does not go together looks as it always did.
            assert!(drawn("x\u{301}a", way) == drawn("x?a", way), "{way}");
        }
    }

    #[test]
    fn a_shadow_is_as_dark_as_it_says_at_every_pixel() {
        let ground = |at: i32| 0x00F0_E0D0 ^ (at as u32).wrapping_mul(0x9E37_79B9) & 0x003F_3F3F;
        for (rect, radius) in [
            (Rect::new(30, 40, 50, 30), 8),
            (Rect::new(30, 40, 50, 30), 0),
            (Rect::new(-20, 90, 70, 70), 8),
            (Rect::new(50, 50, 3, 3), 8),
            (Rect::new(-300, 10, 900, 40), 12),
        ] {
            for (spread, strength) in [(18, 46), (18, 255), (1, 200), (40, 90)] {
                for covered in [rect.inset(radius.max(1)), Rect::default(), rect.translate(15, 15)] {
                    let mut drawn: alloc::vec::Vec<u32> = (0..SIDE * SIDE).map(ground).collect();
                    let mut expected = drawn.clone();
                    let mut canvas = Canvas::from_slice(&mut drawn, SIDE as usize, SIDE as usize, SIDE as usize);
                    canvas.draw_shadow(rect, radius, spread, strength, covered);
                    shadow_by_the_book(&mut expected, rect, radius, spread, strength, covered);
                    assert!(drawn == expected, "{rect:?} {radius} {spread} {strength} {covered:?}");
                }
            }
        }
    }

    #[test]
    fn a_picture_that_is_laid_over_is_cut_at_the_edges() {
        let mask: [u8; 12] = [0, 255, 255, 255, 255, 0, 255, 255, 255, 255, 255, 0];
        for (y, x) in (-4..7).flat_map(|y| (-5..8).map(move |x| (y, x))) {
            let mut pixels = vec![1u32; 48];
            Canvas::from_slice(&mut pixels, 8, 6, 8).draw_mask(x, y, &mask, 4, 9);
            for (at, pixel) in pixels.iter().enumerate() {
                let (column, row) = (at as i32 % 8 - x, at as i32 / 8 - y);
                let inside = (0..4).contains(&column) && (0..3).contains(&row);
                let laid = inside && mask[(row * 4 + column) as usize] == 255;
                assert_eq!(*pixel, if laid { 9 } else { 1 }, "{x} {y}, pixel {at}");
            }
        }
    }
}
