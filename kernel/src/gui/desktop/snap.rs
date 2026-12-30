//! Places: a window fills the screen, a half of it or a quarter, and comes
//! loose again. And beyond that, the whole screen, for a window whose program asks for it.
//!
//! What a place is and how the pointer and the keys lead to it is plain
//! logic, in `duffos_kcore::places`. Here a window is put into one, and the
//! outline is kept that shows, while a window is dragged at an edge of the
//! screen, where letting go would put it.

use duffos_gfx::frame;
use duffos_kcore::keyboard::Key;
use duffos_kcore::places::{self, Change, Place};

use super::geometry::FRAME_BUTTONS;
use super::mouse::Drag;
use super::{Desktop, TITLE_BUTTON};
use crate::gui::canvas::Rect;
use crate::gui::painter::Painter;
use crate::gui::theme;
use crate::time;

/// How long the pointer is at an edge with a window before the outline
/// shows, in ticks: a window that only passes by does not make it flash.
const OUTLINE_DELAY_TICKS: u64 = time::TICK_HZ * 12 / 100;
/// How much of the accent lies over what is below the outline: a fifth.
const OUTLINE_TINT: u8 = 51;

/// What the desktop keeps of a window that is dragged at an edge.
#[derive(Default)]
pub(super) struct Snapping {
    /// The tick at which the pointer came to the edge.
    since: Option<u64>,
    outline: Option<Outline>,
}

/// Where letting go would put the window that is dragged.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Outline {
    window: u32,
    place: Place,
    frame: Rect,
}

impl Snapping {
    /// Whether the outline is due soon: the desktop looks after it then.
    pub(super) fn is_waiting(&self) -> bool {
        self.since.is_some() && self.outline.is_none()
    }
}

impl Desktop {
    /// The frame of the window at `index` in a place.
    pub(super) fn frame_in(&self, index: usize, place: Place) -> Rect {
        places::frame_of(place, self.work(), self.windows[index].min_frame())
    }

    /// Gives a window a place, or takes its place from it, and with that the
    /// frame that belongs to it. Returns whether that worked; if there is
    /// not enough memory for the frame, everything stays as it was.
    pub(super) fn give_place(&mut self, index: usize, place: Option<Place>, frame: Rect) -> bool {
        // What the window throws on the screen around it hangs on its place.
        self.damage_window(index);
        let before = core::mem::replace(&mut self.windows[index].place, place);
        let done = self.set_frame(index, frame);
        if !done {
            self.windows[index].place = before;
        }
        self.damage_window(index);
        done
    }

    /// The frame of a window that has the whole screen.
    pub(super) fn frame_around_screen(&self) -> Rect {
        frame::around(self.screen())
    }

    /// Gives a window the whole screen, or puts it back where it stood before. If there is not
    /// enough memory for that, everything stays as it was.
    pub(super) fn fill_screen(&mut self, id: u32, is_wanted: bool) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        let managed = &mut self.windows[index];
        if managed.is_whole == is_wanted || managed.backdrop || managed.is_tool() {
            return;
        }
        if is_wanted && managed.place.is_none() {
            managed.restore = managed.frame;
        }
        let (place, restore) = (managed.place, managed.restore);
        let frame = if is_wanted {
            self.frame_around_screen()
        } else {
            place.map_or(restore, |place| self.frame_in(index, place))
        };
        // Nobody holds it any more by a title or an edge that has moved.
        if matches!(self.drag, Drag::Move { id: held, .. } | Drag::Resize { id: held, .. } if held == id) {
            self.drag = Drag::None;
        }
        self.damage_window(index);
        self.windows[index].is_whole = is_wanted;
        if !self.set_frame(index, frame) {
            self.windows[index].is_whole = !is_wanted;
        }
        self.damage_window(index);
        self.tell_frame(index);
        // Something else lies under the pointer now.
        self.refresh_hover();
    }

    /// Puts a window into a place, or, without one, gives it back the frame
    /// it had before it had a place. One that has the whole screen keeps it until its
    /// program gives it back: it has said how that is done, and the desktop has not.
    pub(super) fn put(&mut self, id: u32, place: Option<Place>) {
        let Some(index) = self.index_of(id).filter(|&index| !self.windows[index].is_whole) else {
            return;
        };
        let managed = &self.windows[index];
        let loose = if managed.place.is_some() { managed.restore } else { managed.frame };
        self.put_from(index, place, loose);
    }

    /// The same for a window that is to go back to `loose` from the place.
    fn put_from(&mut self, index: usize, place: Option<Place>, loose: Rect) {
        let frame = place.map_or(loose, |place| self.frame_in(index, place));
        if self.give_place(index, place, frame) {
            self.windows[index].restore = loose;
        }
        self.tell_frame(index);
    }

    /// Makes a window fill the screen, or gives it back the size it had.
    pub(super) fn toggle_maximize(&mut self, id: u32) {
        if let Some(index) = self.index_of(id) {
            let full = self.windows[index].place == Some(Place::Full);
            self.put(id, (!full).then_some(Place::Full));
        }
    }

    /// Tells the tests where a window is now.
    pub(super) fn tell_frame(&self, index: usize) {
        let managed = &self.windows[index];
        let Rect { x, y, w, h } = managed.frame;
        match managed.place {
            _ if managed.is_whole => mirror!("window {} frame {x} {y} {w} {h} whole", managed.id()),
            Some(place) => mirror!("window {} frame {x} {y} {w} {h} {}", managed.id(), place.name()),
            None => mirror!("window {} frame {x} {y} {w} {h}", managed.id()),
        }
    }

    /// The system key with an arrow: another place for the window that has
    /// the keyboard.
    pub(super) fn place_by_key(&mut self, arrow: Key) {
        // Of several keys that waited, one may have taken a window off the
        // screen: the next one is for the window in front now.
        self.update_focus();
        let Some(index) = self.focus.and_then(|id| self.index_of(id)) else {
            return;
        };
        if self.windows[index].backdrop || self.windows[index].is_whole {
            return;
        }
        let id = self.windows[index].id();
        match places::by_arrow(self.windows[index].place, arrow) {
            Some(Change::To(place)) => self.put(id, Some(place)),
            Some(Change::Loose) => self.put(id, None),
            Some(Change::Minimize) => self.minimize(id),
            None => {}
        }
        // Something else lies under the pointer now.
        self.refresh_hover();
    }

    /// The title of the window at `index` is dragged, held at `grab`: if the
    /// window has a place it leaves it, with the size it had before and with
    /// the pointer over the same part of its title. Returns where the
    /// pointer holds it from now on, `None` if there is not enough memory
    /// for the window to become as large as it was.
    pub(super) fn come_loose(&mut self, index: usize, grab: (i32, i32)) -> Option<(i32, i32)> {
        let managed = &self.windows[index];
        if managed.place.is_none() {
            return Some(grab);
        }
        let (now, loose) = (managed.frame, managed.restore);
        let buttons = FRAME_BUTTONS.len() as i32 * TITLE_BUTTON;
        let grab = (places::grab_in(grab.0, now.w, loose.w, buttons), grab.1);
        let frame = Rect::new(self.pointer.0 - grab.0, self.pointer.1 - grab.1, loose.w, loose.h);
        self.give_place(index, None, frame).then_some(grab)
    }

    /// The window that is dragged, and the place that letting go of it now
    /// would give it.
    fn dragged_to(&self) -> Option<(u32, Place)> {
        match self.drag {
            // A click on the title of a window that lies at the top of the
            // screen is no way to make it larger.
            Drag::Move { id, moved: true, .. } if self.settings.snap_windows => {
                places::zone(self.pointer, self.screen(), self.work()).map(|place| (id, place))
            }
            _ => None,
        }
    }

    /// A window was let go that was dragged by its title; `back` is where its
    /// corner was before. At an edge of the screen it takes the place there,
    /// whether the outline has shown yet or not: what happens does not hang
    /// on how fast the hand was. Called while the window still counts as
    /// dragged.
    pub(super) fn let_go_of_window(&mut self, id: u32, back: (i32, i32)) {
        let to = self.dragged_to();
        self.drag = Drag::None;
        let Some(index) = self.index_of(id) else {
            return;
        };
        match to {
            Some((_, place)) => {
                let Rect { w, h, .. } = self.windows[index].frame;
                self.put_from(index, Some(place), Rect::new(back.0, back.1, w, h));
            }
            // It was only clicked on.
            None if self.windows[index].place.is_some() => {}
            None => self.tell_frame(index),
        }
    }

    /// Shows the outline, moves it to another place or takes it away, as the
    /// pointer has it.
    pub(super) fn follow_edge(&mut self) {
        let to = self.dragged_to();
        let now = time::ticks();
        // From one place to the next along the edge the outline follows at
        // once: the pointer has been at the edge all the while.
        self.snapping.since = to.map(|_| self.snapping.since.unwrap_or(now));
        let shows = self.snapping.since.is_some_and(|since| now.saturating_sub(since) >= OUTLINE_DELAY_TICKS);
        let outline = to.filter(|_| shows).and_then(|(window, place)| {
            let frame = self.frame_in(self.index_of(window)?, place);
            Some(Outline { window, place, frame })
        });
        let before = core::mem::replace(&mut self.snapping.outline, outline);
        if outline == before {
            return;
        }
        for Outline { frame, .. } in before.into_iter().chain(outline) {
            self.add_damage(frame);
        }
        match outline {
            Some(Outline { place, frame, .. }) => {
                mirror!("outline at {} {} {} {} {}", frame.x, frame.y, frame.w, frame.h, place.name());
            }
            None => mirror!("outline closed"),
        }
    }

    /// Where the outline is, if it belongs to the window with this number: it lies
    /// below that window and above all others.
    pub(super) fn outline_below(&self, window: u32) -> Option<Rect> {
        self.snapping.outline.filter(|outline| outline.window == window).map(|outline| outline.frame)
    }

    pub(super) fn paint_outline(&self, painter: &mut Painter<'_, '_>, window: u32) {
        if let Some(frame) = self.outline_below(window) {
            painter.tint(frame, theme::ACCENT, OUTLINE_TINT);
            painter.stroke(frame, 0, theme::ACCENT_MARK);
            painter.stroke(frame.inset(1), 0, theme::ACCENT_MARK);
        }
    }
}
