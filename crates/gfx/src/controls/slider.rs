//! Sliders: a knob on a line, for something that goes from nothing to all of it.

use duffos_kcore::keyboard::{Key, KeyEvent};

use super::Touch;
use crate::canvas::Rect;
use crate::painter::Painter;
use crate::theme;

/// Side of the knob, and how thick the line is that it moves on.
const KNOB: i32 = 16;
const TRACK: i32 = 4;

/// A slider. What it counts (per cent, seconds) is up to whoever shows it.
///
/// It says where the user has moved it to, and moves when it is told
/// ([`Slider::set`]). While the knob is held it stays with the pointer: what is set
/// meanwhile, by a song that goes on for instance, does not pull it away.
pub struct Slider {
    rect: Rect,
    value: u64,
    max: u64,
    /// While the knob is held: where on it the pointer is, from its middle.
    grip: Option<i32>,
}

/// The value that is `steps` steps further than `value`, or less far if that is a
/// negative number. The steps are counted from 0: with steps of 5 what comes after 63
/// is 65, and before it 60.
pub fn stepped(value: u64, max: u64, step: u64, steps: i64) -> u64 {
    let step = step.max(1);
    let count = steps.unsigned_abs();
    let at = if steps < 0 { value.div_ceil(step).saturating_sub(count) } else { (value / step).saturating_add(count) };
    if steps == 0 { value } else { at.saturating_mul(step).min(max) }
}

impl Slider {
    /// How high a slider is.
    pub const HEIGHT: i32 = 22;

    pub const fn new() -> Self {
        Self { rect: Rect::new(0, 0, 0, 0), value: 0, max: 0, grip: None }
    }

    /// Says where the slider is, and what it stands at.
    pub fn set(&mut self, rect: Rect, value: u64, max: u64) {
        self.rect = rect;
        self.max = max;
        self.value = if self.grip.is_some() { self.value } else { value }.min(max);
    }

    /// What it stands at.
    pub fn value(&self) -> u64 {
        self.value
    }

    /// Whether the knob is held.
    pub fn is_held(&self) -> bool {
        self.grip.is_some()
    }

    /// Whether a point is on the slider. A press beside the line is one on it: it is thin.
    pub fn contains(&self, x: i32, y: i32) -> bool {
        self.max > 0 && self.rect.contains(x, y)
    }

    /// How far the knob can go.
    fn way(&self) -> i32 {
        (self.rect.w - KNOB).max(1)
    }

    /// Where the middle of the knob is.
    fn middle(&self) -> i32 {
        let gone = (i128::from(self.value) * i128::from(self.way())).checked_div(self.max.into()).unwrap_or(0);
        self.rect.x + KNOB / 2 + gone as i32
    }

    /// The value for a knob whose middle is at `x`.
    fn value_at(&self, x: i32) -> u64 {
        let way = i128::from(self.way());
        let gone = (i128::from(x) - i128::from(self.rect.x + KNOB / 2)).clamp(0, way);
        ((gone * i128::from(self.max) + way / 2) / way) as u64
    }

    /// Goes to the value for a knob whose middle is at `x`, and says it if it is another
    /// one than before.
    fn go_to(&mut self, x: i32) -> Option<u64> {
        let value = self.value_at(x);
        let is_new = value != self.value;
        self.value = value;
        is_new.then_some(value)
    }

    /// The mouse button went down on the slider: the knob is held from here on. Beside it,
    /// it comes to the pointer. Returns the new value, if it is another one.
    pub fn press(&mut self, x: i32) -> Option<u64> {
        let off = x - self.middle();
        if off.abs() <= KNOB / 2 {
            self.grip = Some(off);
            return None;
        }
        self.grip = Some(0);
        self.go_to(x)
    }

    /// The pointer has moved. Returns the new value, if the knob is held and that gives
    /// another one.
    pub fn drag(&mut self, x: i32) -> Option<u64> {
        let grip = self.grip?;
        self.go_to(x.saturating_sub(grip))
    }

    /// The button was let go. Returns whether the knob was held.
    pub fn release(&mut self) -> bool {
        self.grip.take().is_some()
    }

    /// A key while the keyboard is on the slider: the arrows go a step, Page Up and Page
    /// Down four, Home and End to the ends. `None` for any other key. The value is the
    /// same as before at an end. It stands there from now on: several keys can come before
    /// the next [`Slider::set`].
    pub fn key(&mut self, key: &KeyEvent, step: u64) -> Option<u64> {
        let by = |steps| stepped(self.value, self.max, step, steps);
        self.value = match key.key {
            Key::Right | Key::Up => by(1),
            Key::Left | Key::Down => by(-1),
            Key::PageUp => by(4),
            Key::PageDown => by(-4),
            Key::Home => 0,
            Key::End => self.max,
            _ => return None,
        };
        Some(self.value)
    }

    /// Paints it. What cannot be used has no knob.
    pub fn paint(&self, painter: &mut Painter<'_, '_>, touch: Touch) {
        let rect = self.rect;
        let line = Rect::new(rect.x, rect.y + (rect.h - TRACK) / 2, rect.w, TRACK);
        painter.round(line, TRACK / 2, theme::BORDER);
        if touch.disabled || self.max == 0 {
            return;
        }
        let middle = self.middle();
        painter.round(Rect::new(line.x, line.y, middle - line.x, line.h), TRACK / 2, theme::ACCENT);
        let is_lit = touch.hovered || self.is_held();
        let side = if is_lit { KNOB } else { KNOB - 2 };
        let knob = Rect::new(middle - side / 2, rect.y + (rect.h - side) / 2, side, side);
        // The knob is as light as that of a switch in either theme; the ring around it is
        // what it is seen by on a light ground.
        painter.round(knob, side / 2, theme::ACCENT);
        let inner = knob.inset(if self.is_held() { 5 } else { 3 });
        painter.round(inner, inner.w / 2, theme::KNOB);
        if touch.focused {
            painter.stroke(knob.inset(-3), side / 2 + 3, theme::ACCENT_MARK);
        }
    }
}

impl Default for Slider {
    fn default() -> Self {
        Self::new()
    }
}
