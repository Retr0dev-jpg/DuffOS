//! Drawing with the colours of the theme.
//!
//! A [`Painter`] wraps a [`Canvas`] and takes [`Color`]s instead of native
//! pixel values. It can also draw in coordinates that differ from those of
//! the canvas: the desktop paints parts of the screen on a canvas that
//! starts somewhere in the middle of it, and still names every place by its
//! position on the screen.

use crate::canvas::{Canvas, Corners, Rect};
use crate::color::Color;
use crate::font::{CELL_H, Weight};
use crate::icons::{self, Icon};
use crate::theme;

pub struct Painter<'c, 'a> {
    canvas: &'c mut Canvas<'a>,
    /// Where the top-left corner of the canvas is, in the coordinates the
    /// caller uses.
    ox: i32,
    oy: i32,
}

impl<'c, 'a> Painter<'c, 'a> {
    /// A painter that uses the coordinates of the canvas itself.
    pub fn new(canvas: &'c mut Canvas<'a>) -> Self {
        Self {
            canvas,
            ox: 0,
            oy: 0,
        }
    }

    /// A painter for a canvas whose top-left corner is the point `(ox, oy)`
    /// of the caller's coordinates.
    pub fn with_origin(canvas: &'c mut Canvas<'a>, ox: i32, oy: i32) -> Self {
        Self { canvas, ox, oy }
    }

    fn local(&self, rect: Rect) -> Rect {
        rect.translate(-self.ox, -self.oy)
    }

    /// The canvas, for what the painter has no word for. Its coordinates are
    /// its own.
    pub fn canvas(&mut self) -> &mut Canvas<'a> {
        self.canvas
    }

    /// Where the top-left corner of the canvas is.
    pub fn origin(&self) -> (i32, i32) {
        (self.ox, self.oy)
    }

    /// Whether anything of `rect` lies on the canvas.
    pub fn shows(&self, rect: Rect) -> bool {
        !self.local(rect).intersect(&self.canvas.bounds()).is_empty()
    }

    /// Has `draw` draw what lies outside of `hole`, and nothing in it: with a painter for the part
    /// above it, one for the part below it and one for each side.
    pub fn around(&mut self, hole: Rect, mut draw: impl FnMut(&mut Painter<'_, '_>)) {
        let bounds = self.canvas.bounds();
        for part in bounds.around(&self.local(hole)).iter().filter(|part| !part.is_empty()) {
            let mut canvas = self.canvas.region(*part);
            draw(&mut Painter::with_origin(&mut canvas, self.ox + part.x, self.oy + part.y));
        }
    }

    pub fn fill(&mut self, rect: Rect, color: Color) {
        self.canvas.fill_rect(self.local(rect), color.to_native());
    }

    /// A filled rectangle with rounded corners.
    pub fn round(&mut self, rect: Rect, radius: i32, color: Color) {
        self.canvas
            .fill_round_rect(self.local(rect), radius, color.to_native());
    }

    /// A filled rectangle of which only some corners are rounded.
    pub fn round_corners(&mut self, rect: Rect, radius: i32, color: Color, corners: Corners) {
        self.canvas
            .fill_round_rect_corners(self.local(rect), radius, color.to_native(), corners);
    }

    /// A line one pixel wide just inside a rectangle with rounded corners.
    pub fn stroke(&mut self, rect: Rect, radius: i32, color: Color) {
        self.canvas
            .stroke_round_rect(self.local(rect), radius, color.to_native());
    }

    /// A filled rectangle with rounded corners and a line around it.
    pub fn panel(&mut self, rect: Rect, radius: i32, fill: Color, line: Color) {
        self.round(rect, radius, fill);
        self.stroke(rect, radius, line);
    }

    /// Lays a colour over a rectangle with the given opacity.
    pub fn tint(&mut self, rect: Rect, color: Color, alpha: u8) {
        self.canvas
            .blend_rect(self.local(rect), color.to_native(), alpha);
    }

    /// The soft shadow that something of the shape of `rect`, with corners
    /// rounded by `radius`, throws on what is below it. To be drawn before
    /// the thing itself. `strength` is that of the light theme.
    pub fn shadow(&mut self, rect: Rect, radius: i32, strength: u8) {
        let rect = self.local(rect);
        self.canvas.draw_shadow(
            rect.translate(0, theme::SHADOW_OFFSET),
            radius,
            theme::SHADOW_SPREAD,
            theme::shadow(strength),
            // Its corners must have the shadow under them.
            rect.inset(radius.max(1)),
        );
    }

    /// Text in the regular weight. Returns the x coordinate after it.
    pub fn text(&mut self, x: i32, y: i32, text: &str, color: Color) -> i32 {
        self.canvas.draw_text_over(
            x - self.ox,
            y - self.oy,
            text,
            color.to_native(),
            Weight::Regular,
        ) + self.ox
    }

    /// Text in the bold weight. Returns the x coordinate after it.
    pub fn bold(&mut self, x: i32, y: i32, text: &str, color: Color) -> i32 {
        self.canvas.draw_text_over(
            x - self.ox,
            y - self.oy,
            text,
            color.to_native(),
            Weight::Bold,
        ) + self.ox
    }

    /// Text in the regular weight and in another height, one of
    /// [`crate::font::HEIGHTS`]. Returns the x coordinate after it.
    pub fn tall_text(&mut self, x: i32, y: i32, text: &str, height: usize, color: Color) -> i32 {
        self.canvas.draw_tall_text(x - self.ox, y - self.oy, text, height, color.to_native(), Weight::Regular) + self.ox
    }

    /// Text cut to `max_width` pixels; three dots stand for what is left out.
    pub fn text_fitted(
        &mut self,
        x: i32,
        y: i32,
        text: &str,
        max_width: i32,
        color: Color,
        weight: Weight,
    ) -> i32 {
        self.canvas.draw_text_fitted(
            x - self.ox,
            y - self.oy,
            text,
            max_width,
            color.to_native(),
            weight,
        ) + self.ox
    }

    /// A picture, given as rows of `width` native pixels.
    pub fn image(&mut self, x: i32, y: i32, pixels: &[u32], width: usize) {
        self.canvas
            .draw_image(x - self.ox, y - self.oy, pixels, width);
    }

    pub fn icon(&mut self, icon: Icon, size: usize, x: i32, y: i32, tint: Color) {
        icons::draw(self.canvas, icon, size, x - self.ox, y - self.oy, tint);
    }

    /// An icon that shows only as much as `opacity` says, 255 for all of
    /// it, with what is below showing through.
    pub fn icon_faint(
        &mut self,
        icon: Icon,
        size: usize,
        x: i32,
        y: i32,
        tint: Color,
        opacity: u8,
    ) {
        icons::draw_faint(
            self.canvas,
            icon,
            size,
            x - self.ox,
            y - self.oy,
            tint,
            opacity,
        );
    }

    /// An icon in the middle of `rect`.
    pub fn icon_centred(&mut self, icon: Icon, size: usize, rect: Rect, tint: Color) {
        let side = size as i32;
        self.icon(
            icon,
            size,
            rect.x + (rect.w - side) / 2,
            rect.y + (rect.h - side) / 2,
            tint,
        );
    }
}

/// The y coordinate at which a line of text sits in the middle of `rect`.
pub fn text_y(rect: Rect) -> i32 {
    rect.y + (rect.h - CELL_H as i32) / 2
}
