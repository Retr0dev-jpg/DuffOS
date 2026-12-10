//! Drawing primitives over a 32-bit pixel buffer.
//!
//! A [`Canvas`] is a view of pixels in the framebuffer's native format. The
//! same code draws on the real framebuffer, on the compositor's back buffer
//! and on window surfaces. All operations clip to the canvas bounds, so no
//! coordinate can cause an out-of-bounds write.

use core::marker::PhantomData;

use crate::color::Blender;
use crate::font::{self, CELL_H, CELL_W, TextStyle, Weight};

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
        Rect::new(
            self.x.saturating_add(dx),
            self.y.saturating_add(dy),
            self.w,
            self.h,
        )
    }

    /// The rectangle made smaller by `by` pixels on every side (larger, if
    /// `by` is negative).
    pub const fn inset(&self, by: i32) -> Rect {
        Rect::new(self.x + by, self.y + by, self.w - 2 * by, self.h - 2 * by)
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
            pixels: unsafe {
                self.pixels
                    .add(part.y as usize * self.stride + part.x as usize)
            },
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
        let vacated = Rect::new(
            0,
            (self.height - rows) as i32,
            self.width as i32,
            rows as i32,
        );
        self.fill_rect(vacated, fill);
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
            for pixel in self.row_mut(y as usize, clipped.x as usize, clipped.w as usize) {
                *pixel = blender.blend(*pixel, color, alpha);
            }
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
        let reach = spread * 16;
        let radius = radius.clamp(0, rect.w.min(rect.h) / 2);
        let rect = rect.inset(radius);
        for y in area.y..area.bottom() {
            let dy = (rect.y - y).max(y - (rect.bottom() - 1)).max(0);
            let row_covered = y >= covered.y && y < covered.bottom();
            let mut x = area.x - 1;
            while x + 1 < area.right() {
                x += 1;
                if row_covered && x >= covered.x && x < covered.right() {
                    // Straight to the other side of what throws the shadow.
                    x = covered.right() - 1;
                    continue;
                }
                let dx = (rect.x - x).max(x - (rect.right() - 1)).max(0);
                let distance = match (dx, dy) {
                    (0, d) | (d, 0) => d * 16,
                    _ => isqrt(((dx * dx + dy * dy) * 256) as u32) as i32,
                };
                let distance = (distance - radius * 16).max(0);
                if distance >= reach {
                    continue;
                }
                let left = (reach - distance) as u32;
                let alpha = strength as u32 * left * left / (reach as u32 * reach as u32);
                let pixel = &mut self.row_mut(y as usize, x as usize, 1)[0];
                *pixel = blender.blend(*pixel, 0, alpha as u8);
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
        for ch in text.chars() {
            if cursor >= self.width as i32 {
                break;
            }
            let cell = Rect::new(cursor, y, CELL_W as i32, CELL_H as i32).intersect(&self.bounds());
            if ch != ' ' && !cell.is_empty() {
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
        if text.chars().count() <= columns {
            return self.draw_text_over(x, y, text, color, weight);
        }
        let mut cursor = x;
        let kept = columns.saturating_sub(3);
        let mut buffer = [0u8; 4];
        for ch in text
            .chars()
            .take(kept)
            .chain("...".chars().take(columns.min(3)))
        {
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
        let blender = Blender::current();
        for (index, &coverage) in mask.iter().enumerate() {
            let (column, row) = (index % width, index / width);
            self.blend_pixel(x + column as i32, y + row as i32, color, coverage, &blender);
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
