//! Scroll bars.

use crate::canvas::Rect;
use crate::painter::Painter;
use crate::theme;

/// The shortest a handle of a scroll bar gets, in pixels.
const MIN_HANDLE: i32 = 24;

/// A scroll bar: shows which part of something long is in view, and moves
/// it. What it counts (lines, characters, pixels) is up to the program.
pub struct Scrollbar {
    vertical: bool,
    rect: Rect,
    /// How much there is in all, how much of it fits into the view, and
    /// where the view begins.
    total: usize,
    visible: usize,
    position: usize,
    /// While the handle is dragged: where on the handle the pointer holds
    /// it, in pixels from its start.
    grip: Option<i32>,
}

impl Scrollbar {
    pub const fn new(vertical: bool) -> Self {
        Self {
            vertical,
            rect: Rect::new(0, 0, 0, 0),
            total: 0,
            visible: 0,
            position: 0,
            grip: None,
        }
    }

    /// Tells the bar where it is and what it stands for.
    pub fn set(&mut self, rect: Rect, total: usize, visible: usize, position: usize) {
        self.rect = rect;
        self.total = total;
        self.visible = visible;
        self.position = position.min(self.last());
    }

    /// The last place the view can begin at.
    fn last(&self) -> usize {
        self.total.saturating_sub(self.visible)
    }

    /// Whether there is more than fits into the view.
    pub fn needed(&self) -> bool {
        self.total > self.visible && !self.rect.is_empty()
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        self.needed() && self.rect.contains(x, y)
    }

    /// Whether the handle is being dragged.
    pub fn dragging(&self) -> bool {
        self.grip.is_some()
    }

    fn track(&self) -> i32 {
        if self.vertical { self.rect.h } else { self.rect.w }
    }

    fn along(&self, x: i32, y: i32) -> i32 {
        if self.vertical { y - self.rect.y } else { x - self.rect.x }
    }

    /// Where the handle begins on the track and how long it is.
    fn handle(&self) -> (i32, i32) {
        let track = self.track();
        if !self.needed() {
            return (0, track);
        }
        let length = ((track as i64 * self.visible as i64 / self.total as i64) as i32)
            .max(MIN_HANDLE)
            .min(track);
        let travel = (track - length) as i64;
        let start = (travel * self.position as i64 / self.last().max(1) as i64) as i32;
        (start, length)
    }

    /// The position of the view for a handle that begins `start` pixels
    /// down the track.
    fn position_for(&self, start: i32) -> usize {
        let (_, length) = self.handle();
        let travel = (self.track() - length) as i64;
        if travel <= 0 {
            return 0;
        }
        let start = (start as i64).clamp(0, travel);
        ((start * self.last() as i64 + travel / 2) / travel) as usize
    }

    /// The mouse button went down on the bar. Returns the new position of
    /// the view if that moves it: a press beside the handle moves the view
    /// by as much as it shows.
    pub fn press(&mut self, x: i32, y: i32) -> Option<usize> {
        if !self.needed() {
            return None;
        }
        let at = self.along(x, y);
        let (start, length) = self.handle();
        if at >= start && at < start + length {
            self.grip = Some(at - start);
            return None;
        }
        let position = if at < start {
            self.position.saturating_sub(self.visible.max(1))
        } else {
            (self.position + self.visible.max(1)).min(self.last())
        };
        (position != self.position).then_some(position)
    }

    /// The pointer moved while the handle is held. Returns the new position
    /// of the view if it changed.
    pub fn drag(&mut self, x: i32, y: i32) -> Option<usize> {
        let grip = self.grip?;
        let position = self.position_for(self.along(x, y) - grip);
        (position != self.position).then_some(position)
    }

    pub fn release(&mut self) {
        self.grip = None;
    }

    pub fn paint(&self, painter: &mut Painter<'_, '_>, hovered: bool) {
        if !self.needed() {
            return;
        }
        let (start, length) = self.handle();
        let handle = if self.vertical {
            Rect::new(self.rect.x + 3, self.rect.y + start + 2, self.rect.w - 6, length - 4)
        } else {
            Rect::new(self.rect.x + start + 2, self.rect.y + 3, length - 4, self.rect.h - 6)
        };
        let color = if self.dragging() {
            theme::TEXT_MUTED
        } else if hovered {
            theme::TEXT_FAINT
        } else {
            theme::BORDER
        };
        painter.round(handle, 3, color);
    }
}
