//! What is still meant for the panel when it has gone.
//!
//! Somebody who types or clicks while the panel is there means the panel. It goes in the moment in which it was
//! answered, and what comes right behind the answer would get to a window that nobody has seen yet: the
//! second click of a double click on "Allow", or the key that is still held. So three things
//! stay with the panel for a little longer:
//!
//! * whatever comes before the picture without the panel is on the screen;
//! * a key or a button that went down before that, until it is let go;
//! * a button that goes down where the panel was, for as long as it could be the second click of a
//!   double one ([`MOMENT_MS`]), and until it is let go. At the other places nobody has clicked on the
//!   panel, so a click there is what it seems to be.

use duffos_gfx::canvas::Rect;
use duffos_kcore::keyboard::{Key, KeyEvent};
use duffos_kcore::mouse::Buttons;

use super::MOMENT_MS;

/// The panel, as far as keys and buttons are meant for it.
#[derive(Debug, Default)]
pub struct Meant {
    is_there: bool,
    /// It has gone, but the picture on the screen still has it.
    is_leaving: bool,
    /// Where it was: the panel, and what stood at the lower edge of the screen.
    was_at: [Rect; 2],
    /// Until when it is still meant there, once the screen shows that it has gone.
    until_ms: u64,
    /// The key that went down last for the panel, as long as it is held.
    key: Option<Key>,
    /// A button went down for the panel and is still held, or another one that went down since.
    is_pressed: bool,
}

impl Meant {
    /// The panel is there.
    pub fn came(&mut self) {
        *self = Self { is_there: true, key: self.key, ..Self::default() };
    }

    /// The panel has gone. `places` are what it took of the screen, and `buttons` those that are held.
    pub fn went(&mut self, places: [Rect; 2], buttons: Buttons) {
        self.is_there = false;
        self.is_leaving = true;
        self.was_at = places;
        self.is_pressed = buttons != Buttons::NONE;
    }

    /// The screen shows what there is now.
    pub fn is_shown(&mut self, now_ms: u64) {
        if self.is_leaving {
            self.is_leaving = false;
            self.until_ms = now_ms + MOMENT_MS;
        }
    }

    /// Whether a key belongs to the panel and gets to nobody else. The key that has answered may still be
    /// held, and its repetitions are kept as well.
    pub fn keeps_key(&mut self, event: &KeyEvent) -> bool {
        if self.is_there || self.is_leaving {
            if event.pressed {
                self.key = Some(event.key);
            } else if self.key == Some(event.key) {
                self.key = None;
            }
            return true;
        }
        if self.key == Some(event.key) && event.pressed {
            return true;
        }
        // It was let go, or another one was pressed: only the last one repeats.
        if event.pressed || self.key == Some(event.key) {
            self.key = None;
        }
        false
    }

    /// Whether what the buttons do belongs to a panel that has gone, and nobody else hears of it: `before` were
    /// held, and `now` are, with the pointer at `at`. Not for the time in which the panel is there.
    pub fn keeps_buttons(&mut self, at: (i32, i32), before: Buttons, now: Buttons, now_ms: u64) -> bool {
        let was_here = now_ms < self.until_ms && self.was_at.iter().any(|place| place.contains(at.0, at.1));
        let is_for_it = now.goes_beyond(before) && (self.is_leaving || was_here);
        if !self.is_pressed && !is_for_it {
            return false;
        }
        // Until all of them are let go: a window hears of no button that it does not know.
        self.is_pressed = now != Buttons::NONE;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACES: [Rect; 2] = [Rect { x: 100, y: 100, w: 200, h: 100 }, Rect { x: 0, y: 440, w: 640, h: 40 }];
    const ON_IT: (i32, i32) = (150, 150);
    const ON_THE_STRIP: (i32, i32) = (20, 460);
    const BESIDE_IT: (i32, i32) = (50, 50);
    const LEFT: Buttons = Buttons { left: true, ..Buttons::NONE };
    const RIGHT: Buttons = Buttons { right: true, ..Buttons::NONE };
    const BOTH: Buttons = Buttons { left: true, ..RIGHT };
    const NONE: Buttons = Buttons::NONE;

    fn key(key: Key, pressed: bool) -> KeyEvent {
        KeyEvent { key, pressed, modifiers: Default::default(), character: None }
    }

    /// One that was there and is on the screen no more since this time.
    fn gone(at_ms: u64) -> Meant {
        let mut meant = Meant::default();
        meant.came();
        meant.went(PLACES, NONE);
        meant.is_shown(at_ms);
        meant
    }

    /// The first click has answered the panel when it was let go. The second one is not for the window below.
    #[test]
    fn the_second_click_of_a_double_click_is_still_for_the_panel() {
        let mut meant = gone(1000);
        assert!(meant.keeps_buttons(ON_IT, NONE, LEFT, 1100));
        assert!(meant.keeps_buttons(ON_IT, LEFT, LEFT, 1110), "the mouse has moved meanwhile");
        assert!(meant.keeps_buttons(ON_IT, LEFT, NONE, 1200));
        // A third one as well, and one that is let go when the time is over, wherever that is.
        assert!(meant.keeps_buttons(ON_IT, NONE, LEFT, 1499));
        assert!(meant.keeps_buttons(BESIDE_IT, LEFT, NONE, 5000));
        assert!(!meant.keeps_buttons(ON_IT, NONE, LEFT, 5100));
        assert!(!meant.keeps_buttons(ON_IT, LEFT, NONE, 5200));
    }

    #[test]
    fn a_click_is_what_it_seems_after_the_time_and_beside_the_panel() {
        for (at, now_ms) in [(ON_IT, 1000 + MOMENT_MS), (BESIDE_IT, 1001)] {
            let mut meant = gone(1000);
            assert!(!meant.keeps_buttons(at, NONE, LEFT, now_ms));
            assert!(!meant.keeps_buttons(at, LEFT, NONE, now_ms + 1));
        }
        // To move the mouse is no click.
        assert!(!gone(1000).keeps_buttons(ON_IT, NONE, NONE, 1001));
        // The buttons at the lower edge are on the panel as well.
        assert!(gone(1000).keeps_buttons(ON_THE_STRIP, NONE, LEFT, 1001));
        // Where there was no panel nothing is kept.
        assert!(!Meant::default().keeps_buttons(ON_IT, NONE, LEFT, 0));
    }

    /// While the picture still has the panel, nobody can know what is below it, or beside it.
    #[test]
    fn nothing_gets_through_before_the_picture_is_there() {
        let mut meant = Meant::default();
        meant.came();
        meant.went(PLACES, NONE);
        assert!(meant.keeps_buttons(BESIDE_IT, NONE, RIGHT, 1000));
        assert!(meant.keeps_key(&key(Key::Enter, true)));
        meant.is_shown(1010);
        assert!(meant.keeps_buttons(BESIDE_IT, RIGHT, BOTH, 1020), "with one that is held already");
        assert!(meant.keeps_buttons(BESIDE_IT, BOTH, LEFT, 1030));
        assert!(meant.keeps_buttons(BESIDE_IT, LEFT, NONE, 1040));
        assert!(!meant.keeps_buttons(BESIDE_IT, NONE, LEFT, 1050));
        assert!(meant.keeps_key(&key(Key::Enter, true)), "it is held and repeats");
        assert!(!meant.keeps_key(&key(Key::Enter, false)));
        assert!(!meant.keeps_key(&key(Key::Enter, true)));
    }

    /// Whoever answers with a key while he holds a button lets that go over a window.
    #[test]
    fn a_button_that_was_held_when_the_panel_went_stays_its_own() {
        let mut meant = Meant::default();
        meant.came();
        meant.went(PLACES, LEFT);
        meant.is_shown(1000);
        assert!(meant.keeps_buttons(BESIDE_IT, LEFT, LEFT, 9000));
        assert!(meant.keeps_buttons(BESIDE_IT, LEFT, NONE, 9001));
        assert!(!meant.keeps_buttons(BESIDE_IT, NONE, LEFT, 9002));
    }

    #[test]
    fn another_panel_has_nothing_to_do_with_the_one_before() {
        let mut meant = gone(1000);
        meant.came();
        assert!(meant.keeps_key(&key(Key::Tab, true)));
        meant.went([Rect { x: 0, y: 0, w: 10, h: 10 }, Rect::default()], NONE);
        meant.is_shown(1100);
        // Where the first one was there has been another one since, or nothing at all.
        assert!(!meant.keeps_buttons(ON_IT, NONE, LEFT, 1101));
        // Another key than the one that is held is one for a window, and so is that one afterwards.
        assert!(!meant.keeps_key(&key(Key::Escape, true)));
        assert!(!meant.keeps_key(&key(Key::Tab, true)));
    }
}
