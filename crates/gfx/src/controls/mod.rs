//! The parts windows and panels are built from: buttons, switches, boxes to
//! tick, rings to choose by, scroll bars, sliders and text fields.
//!
//! They are drawn here and nowhere else, for a program in its window and
//! for the kernel in a panel of its own. Nothing here waits for anything: a
//! control is drawn, and is asked where it is or what a key does to it, and
//! whoever shows it decides what a click means.

use alloc::string::String;
use alloc::vec::Vec;
use core::mem;

use crate::canvas::Rect;
use crate::color::Color;
use crate::font::{self, Weight};
use crate::icons::{self, Icon};
use crate::painter::{Painter, text_y};
use crate::theme;

mod edit;
mod field;
mod scrollbar;
mod secret;
mod slider;

pub use edit::{
    Clipboard, Edited, MENU_COPY, MENU_CUT, MENU_PASTE, MENU_REDO, MENU_SELECT_ALL, MENU_UNDO, cells_of, edit_key, edit_menu,
    edit_menu_items, use_clipboard,
};
pub use field::TextField;
pub use scrollbar::Scrollbar;
pub use secret::MAX_SECRET_BYTES;
pub use slider::{Slider, stepped};

// --- Buttons -----------------------------------------------------------------

/// How much a button stands out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// White with a line around it.
    Plain,
    /// In the accent colour: what the user most likely wants.
    Primary,
    /// Nothing but its label until the pointer is over it.
    Quiet,
}

/// What the user is doing with a button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Touch {
    /// The pointer is over it.
    pub hovered: bool,
    /// The mouse button went down on it and is still held.
    pub pressed: bool,
    /// It cannot be used right now.
    pub disabled: bool,
    /// The keyboard is on it.
    pub focused: bool,
}

impl Touch {
    pub fn new(hovered: bool, pressed: bool) -> Self {
        Self {
            hovered,
            pressed: pressed && hovered,
            ..Self::default()
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }
}

/// Draws the background of a button and returns the colour for what is on
/// it.
fn button_face(painter: &mut Painter<'_, '_>, rect: Rect, look: Look, touch: Touch) -> Color {
    let active = !touch.disabled;
    let content = match look {
        Look::Primary => {
            let fill = if !active {
                theme::BORDER
            } else if touch.pressed {
                theme::ACCENT.blend(theme::SHADE, 70)
            } else if touch.hovered {
                theme::ACCENT.blend(theme::SURFACE, 40)
            } else {
                theme::ACCENT
            };
            painter.round(rect, theme::RADIUS_CONTROL, fill);
            if active { theme::ON_ACCENT } else { theme::ON_DISABLED }
        }
        Look::Plain => {
            let fill = if active && touch.pressed {
                theme::PRESSED
            } else if active && touch.hovered {
                theme::HOVER
            } else {
                theme::SURFACE
            };
            painter.panel(rect, theme::RADIUS_CONTROL, fill, theme::BORDER);
            if active { theme::TEXT } else { theme::TEXT_FAINT }
        }
        Look::Quiet => {
            if active && touch.pressed {
                painter.round(rect, theme::RADIUS_CONTROL, theme::PRESSED);
            } else if active && touch.hovered {
                painter.round(rect, theme::RADIUS_CONTROL, theme::HOVER_CHROME);
            }
            if active { theme::TEXT } else { theme::TEXT_FAINT }
        }
    };
    if touch.focused && active {
        painter.stroke(rect.inset(-2), theme::RADIUS_CONTROL + 2, theme::ACCENT_MARK);
    }
    content
}

/// A button with a word on it.
pub fn button(painter: &mut Painter<'_, '_>, rect: Rect, label: &str, look: Look, touch: Touch) {
    let color = button_face(painter, rect, look, touch);
    let width = font::text_width(label).min(rect.w - 8);
    painter.text_fitted(rect.x + (rect.w - width) / 2, text_y(rect), label, width, color, Weight::Regular);
}

/// A button with a picture on it.
pub fn icon_button(painter: &mut Painter<'_, '_>, rect: Rect, icon: Icon, touch: Touch) {
    let color = button_face(painter, rect, Look::Quiet, touch);
    painter.icon_centred(icon, icons::SMALL, rect, color);
}

/// A button with a picture and a word on it.
pub fn icon_text_button(painter: &mut Painter<'_, '_>, rect: Rect, icon: Icon, label: &str, look: Look, touch: Touch) {
    let color = button_face(painter, rect, look, touch);
    let side = icons::SMALL as i32;
    let x = rect.x + (rect.w - side - 6 - font::text_width(label)) / 2;
    painter.icon(icon, icons::SMALL, x, rect.y + (rect.h - side) / 2, color);
    painter.text(x + side + 6, text_y(rect), label, color);
}

/// How wide a button with this word on it is.
pub fn button_width(label: &str) -> i32 {
    (font::text_width(label) + 28).max(84)
}

/// Width and height of a switch.
pub const SWITCH_SIZE: (i32, i32) = (40, 22);

/// A switch: something that is either on or off. `rect` is of
/// [`SWITCH_SIZE`].
pub fn switch(painter: &mut Painter<'_, '_>, rect: Rect, on: bool, touch: Touch) {
    let track = match (on, touch.hovered) {
        (true, false) => theme::ACCENT,
        (true, true) => theme::ACCENT.blend(theme::SURFACE, 40),
        (false, false) => theme::BORDER,
        (false, true) => theme::BORDER.blend(theme::TEXT, 40),
    };
    painter.round(rect, rect.h / 2, track);
    let side = rect.h - 6;
    let x = if on { rect.right() - 3 - side } else { rect.x + 3 };
    painter.round(Rect::new(x, rect.y + 3, side, side), side / 2, theme::KNOB);
    if touch.focused {
        painter.stroke(rect.inset(-3), rect.h / 2 + 3, theme::ACCENT_MARK);
    }
}

/// Blank space between two buttons.
const BUTTON_GAP: i32 = 8;

/// The buttons along the bottom of a panel, from the right edge to the
/// left: the last one is the rightmost.
pub fn button_rects(labels: &[&str], right: i32, y: i32) -> Vec<Rect> {
    let mut rects = Vec::with_capacity(labels.len());
    let mut x = right;
    for label in labels.iter().rev() {
        let width = button_width(label);
        x -= width;
        rects.push(Rect::new(x, y, width, theme::CONTROL_HEIGHT));
        x -= BUTTON_GAP;
    }
    rects.reverse();
    rects
}

// --- Boxes to tick -----------------------------------------------------------

/// Side of the box that can be ticked.
pub const TICK_BOX: i32 = 18;
/// Height of the line the box is on.
pub const TICK_LINE: i32 = 22;

/// Draws a box that can be ticked, with its words: `area` is the line
/// both are on ([`TICK_LINE`] high), `right` where the words end at the
/// latest. A dialog has one below its text; a program that asks in its own
/// window draws its own with this.
pub fn tick_box(painter: &mut Painter<'_, '_>, area: Rect, right: i32, words: &str, ticked: bool, hovered: bool, focused: bool) {
    let tick = beside_words(painter, area, right, words, 4, ticked, Touch::new(hovered, false).focused(focused));
    if ticked {
        painter.icon_centred(Icon::Check, icons::SMALL, tick, theme::ON_ACCENT);
    }
}

/// Draws one of several things of which one is chosen: a ring that is filled
/// if this is the one, with its words. Everything else is as in
/// [`tick_box`].
pub fn option_ring(painter: &mut Painter<'_, '_>, area: Rect, right: i32, words: &str, chosen: bool, touch: Touch) {
    let ring = beside_words(painter, area, right, words, TICK_BOX / 2, chosen, touch);
    if chosen {
        let dot = ring.inset(6);
        painter.round(dot, dot.w / 2, theme::ON_ACCENT);
    }
}

/// Draws the ground of a box or a ring, whose corners are rounded with `radius`,
/// and the words next to it. Returns where the box is.
fn beside_words(painter: &mut Painter<'_, '_>, area: Rect, right: i32, words: &str, radius: i32, on: bool, touch: Touch) -> Rect {
    let mark = Rect::new(area.x, area.y + (area.h - TICK_BOX) / 2, TICK_BOX, TICK_BOX);
    let (fill, line) = match (on, touch.hovered) {
        (true, false) => (theme::ACCENT, theme::ACCENT),
        (true, true) => (theme::ACCENT.blend(theme::SURFACE, 40), theme::ACCENT),
        (false, false) => (theme::SURFACE, theme::BORDER),
        (false, true) => (theme::HOVER, theme::BORDER.blend(theme::TEXT, 40)),
    };
    painter.panel(mark, radius, fill, line);
    if touch.focused {
        painter.stroke(mark.inset(-2), radius + 2, theme::ACCENT_MARK);
    }
    let x = mark.right() + 8;
    painter.text_fitted(x, text_y(area), words, right - x, theme::TEXT, Weight::Regular);
    mark
}

// --- Panels ------------------------------------------------------------------

/// How dark it gets behind a panel, in the light theme and in the dark one.
const DIM: u8 = 56;
const DIM_DARK: u8 = 120;

/// Makes everything in `area` darker: something in front of it is to be answered first.
pub fn dim(painter: &mut Painter<'_, '_>, area: Rect) {
    painter.tint(area, theme::SHADE, if theme::is_dark() { DIM_DARK } else { DIM });
}

/// Draws a panel that stands in front of everything in `area`, which gets
/// darker around it: what it asks is to be answered first.
pub fn panel_over(painter: &mut Painter<'_, '_>, area: Rect, panel: Rect) {
    dim(painter, area);
    painter.shadow(panel, theme::RADIUS_PANEL, theme::SHADOW_FOCUSED);
    painter.panel(panel, theme::RADIUS_PANEL, theme::SURFACE, theme::BORDER);
}

/// A text from elsewhere in one line of `most` signs at the most, of which there are more than three. What is
/// left out is left out of the middle: the end of a path says most, and that of the name of a server whose it is.
pub fn shortened(text: &str, most: usize) -> String {
    let plain: Vec<char> = font::signs(text).filter(|ch| !ch.is_control()).collect();
    if plain.len() <= most {
        return plain.into_iter().collect();
    }
    let front = (most - 3) / 3;
    let back = most - 3 - front;
    plain[..front].iter().chain(&['.'; 3]).chain(&plain[plain.len() - back..]).collect()
}

/// Breaks text into lines of at most `columns` signs, at blanks where that is
/// possible. A line break in the text starts a new line. The lines are for
/// drawing: a letter and the accent behind it are one character there.
pub fn wrap(text: &str, columns: usize) -> Vec<String> {
    let columns = columns.max(8);
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        let mut length = 0;
        for word in paragraph.split(' ').filter(|word| !word.is_empty()) {
            let mut word: Vec<char> = font::signs(word).collect();
            // A word that is longer than a line is cut.
            while word.len() > columns {
                if length > 0 {
                    lines.push(mem::take(&mut line));
                    length = 0;
                }
                lines.push(word.drain(..columns).collect());
            }
            if length > 0 && length + 1 + word.len() > columns {
                lines.push(mem::take(&mut line));
                length = 0;
            }
            if length > 0 {
                line.push(' ');
                length += 1;
            }
            length += word.len();
            line.extend(word);
        }
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod tests;
