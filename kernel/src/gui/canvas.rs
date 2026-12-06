//! Drawing primitives over a 32-bit pixel buffer.
//!
//! A [`Canvas`] is a view of pixels in the framebuffer's native format. The
//! same code draws on the real framebuffer, on the compositor's back buffer
//! and on window surfaces. All operations clip to the canvas bounds, so no
//! coordinate can cause an out-of-bounds write.

use core::marker::PhantomData;

use super::font::{self, CELL_H, CELL_W, TextStyle};

/// An axis-aligned rectangle in pixel coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    /// Creates a rectangle from its top-left corner and size.
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    /// X coordinate one past the right edge.
    pub const fn right(&self) -> i32 {
        self.x.saturating_add(self.w)
    }

    /// Y coordinate one past the bottom edge.
    pub const fn bottom(&self) -> i32 {
        self.y.saturating_add(self.h)
    }

    /// Returns whether the rectangle covers no pixels.
    pub const fn is_empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }

    /// Returns whether the point lies inside the rectangle.
    pub const fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }

    /// The overlapping area of two rectangles (empty if they do not overlap).
    pub fn intersect(&self, other: &Rect) -> Rect {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        Rect::new(x, y, (right - x).max(0), (bottom - y).max(0))
    }

    /// The smallest rectangle containing both rectangles.
    pub fn union(&self, other: &Rect) -> Rect {
        if self.is_empty() {
            return *other;
        }
        if other.is_empty() {
            return *self;
        }
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        let right = self.right().max(other.right());
        let bottom = self.bottom().max(other.bottom());
        Rect::new(x, y, right - x, bottom - y)
    }

    /// The rectangle moved by `(dx, dy)`.
    pub const fn translate(&self, dx: i32, dy: i32) -> Rect {
        Rect::new(self.x.saturating_add(dx), self.y.saturating_add(dy), self.w, self.h)
    }
}

/// A mutable view of a pixel buffer.
pub struct Canvas<'a> {
    pixels: *mut u32,
    width: usize,
    height: usize,
    stride: usize,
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
    pub unsafe fn from_raw(pixels: *mut u32, width: usize, height: usize, stride: usize) -> Self {
        Self {
            pixels,
            width,
            height,
            stride,
            _borrow: PhantomData,
        }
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
                _borrow: PhantomData,
            };
        }
        Canvas {
            // SAFETY: `part` lies inside this canvas, so its first pixel and
            // the `stride * height` pixels behind it (of which the new canvas
            // only touches the first `width` of each row) are inside the
            // memory this canvas owns. The borrow of `self` keeps the two
            // canvases from being used at the same time.
            pixels: unsafe { self.pixels.add(part.y as usize * self.stride + part.x as usize) },
            width: part.w as usize,
            height: part.h as usize,
            stride: self.stride,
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
        for ch in text.chars() {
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

    /// Moves the contents of the canvas up by `rows` pixel rows and fills the
    /// vacated area at the bottom with `fill`.
    pub fn scroll_up(&mut self, rows: usize, fill: u32) {
        if rows >= self.height {
            self.clear(fill);
            return;
        }
        for y in 0..self.height - rows {
            // SAFETY: both rows lie inside the canvas and are distinct rows,
            // so the `width`-pixel ranges do not overlap.
            unsafe {
                core::ptr::copy_nonoverlapping(
                    self.pixels.add((y + rows) * self.stride),
                    self.pixels.add(y * self.stride),
                    self.width,
                );
            }
        }
        let vacated = Rect::new(0, (self.height - rows) as i32, self.width as i32, rows as i32);
        self.fill_rect(vacated, fill);
    }
}
