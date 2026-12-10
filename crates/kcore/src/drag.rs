//! Carrying things from one window to another with the mouse: the rules.
//!
//! The desktop knows where the windows are and tells this module what the
//! pointer is over; the module says what follows from it: which window is
//! told what, whose answer counts, what letting go does, who may read what
//! is carried. It knows no screen and no window, only their numbers, so
//! the tests of the build machine go through every case.
//!
//! A drag begins in one window (the program there asks for it while the
//! user holds the button down) and ends when the button is let go or the
//! drag is called off. On the way, the window under the pointer is told
//! that something is carried over it, and says what letting go there would
//! do. Its answer is "nothing" from the moment the pointer comes over it
//! until it says otherwise, so a program that knows nothing of dragging
//! takes nothing.

/// What a window says letting go over it would do with what is carried.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Effect {
    /// The window takes nothing at this place.
    #[default]
    Nothing,
    /// The things are moved there.
    Move,
    /// They are copied there.
    Copy,
    /// The window does something with them that leaves them where they
    /// are: it opens them, it writes down their names.
    Use,
}

impl Effect {
    /// The word for the effect in the lines the tests read.
    pub const fn name(self) -> &'static str {
        match self {
            Effect::Nothing => "nothing",
            Effect::Move => "move",
            Effect::Copy => "copy",
            Effect::Use => "use",
        }
    }
}

/// What the pointer is over while something is carried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Over {
    /// The part of a window that belongs to its program. Nothing else
    /// takes what is carried.
    Window(u32),
    /// A button of the taskbar that stands for one window: that window.
    Button(u32),
    /// A button of the taskbar that stands for several windows, by the
    /// number the desktop tells it from the other buttons by.
    Group(u32),
    /// The picture of a window among those such a button has brought up:
    /// that window.
    Picture(u32),
    /// Anything else: a title bar, an edge, the taskbar, a menu.
    Nothing,
}

/// Something the desktop has to tell a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The pointer has come over the window with what is carried. Its
    /// answer is [`Effect::Nothing`] from now on; it is told where the
    /// pointer is, so that it can give another.
    Enter { window: u32, own: bool },
    /// The pointer moved over the window, or one of the keys that change
    /// what letting go does was pressed or let go: it is told again.
    Over { window: u32, own: bool },
    /// What was carried over the window is there no more.
    Leave { window: u32 },
    /// The button was let go over the window: it comes to the front and is
    /// given what was carried.
    Drop { window: u32, own: bool },
    /// The window the drag began in is told how it ended.
    End { window: u32, taken: bool },
}

/// The steps that follow from one thing that happened, in the order they
/// are to be taken. There are never more than three.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Steps {
    steps: [Option<Step>; 3],
    count: usize,
}

impl Steps {
    fn push(&mut self, step: Step) {
        if let Some(place) = self.steps.get_mut(self.count) {
            *place = Some(step);
            self.count += 1;
        }
    }

    /// The steps, first to last.
    pub fn iter(&self) -> impl Iterator<Item = Step> + '_ {
        self.steps.iter().flatten().copied()
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }
}

/// What the pointer resting on the taskbar has come to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rested {
    /// The window comes to the front, back on the screen if it was taken
    /// off it.
    Raise(u32),
    /// The windows of the button that goes by this number are shown to
    /// choose from.
    Show(u32),
}

/// Where the pointer rests on the taskbar, and since when.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rest {
    on: Rested,
    since: u64,
    /// What it came to has been done: resting on does nothing more.
    done: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Carrying {
    /// The window the drag began in.
    source: u32,
    /// The window the pointer is over.
    over: Option<u32>,
    /// What that window says letting go would do.
    answer: Effect,
    rest: Option<Rest>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// Nothing is carried.
    Idle,
    Carrying(Carrying),
    /// What was carried was let go over this window, whose program may
    /// still read it.
    Dropped(u32),
}

/// The drag there is, or is not: one for the whole desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Drag {
    state: State,
}

impl Default for Drag {
    fn default() -> Self {
        Self::new()
    }
}

impl Drag {
    pub const fn new() -> Self {
        Self { state: State::Idle }
    }

    /// Something begins to be carried from the window `source`. Returns
    /// `false`, and changes nothing, if something is carried already.
    pub fn begin(&mut self, source: u32) -> bool {
        if self.is_carrying() {
            return false;
        }
        self.state = State::Carrying(Carrying {
            source,
            over: None,
            answer: Effect::Nothing,
            rest: None,
        });
        true
    }

    pub fn is_carrying(&self) -> bool {
        matches!(self.state, State::Carrying(_))
    }

    /// The window the drag began in, while something is carried.
    pub fn source(&self) -> Option<u32> {
        match self.state {
            State::Carrying(carrying) => Some(carrying.source),
            _ => None,
        }
    }

    /// The window the pointer is over with what is carried.
    pub fn over(&self) -> Option<u32> {
        match self.state {
            State::Carrying(carrying) => carrying.over,
            _ => None,
        }
    }

    /// What letting go now would do, as the window under the pointer says:
    /// what the sign beside the pointer shows.
    pub fn effect(&self) -> Effect {
        match self.state {
            State::Carrying(carrying) => carrying.answer,
            _ => Effect::Nothing,
        }
    }

    /// The window whose program may read what is carried: the one the
    /// pointer is over, and after the button was let go the one that was
    /// given it, until something else is carried. To every other program
    /// nothing is carried.
    pub fn reader(&self) -> Option<u32> {
        match self.state {
            State::Idle => None,
            State::Carrying(carrying) => carrying.over,
            State::Dropped(window) => Some(window),
        }
    }

    /// The pointer has moved, or what lies under it has changed. `now`
    /// counts time in the units [`Drag::rested`] is asked in.
    pub fn pointer(&mut self, over: Over, now: u64) -> Steps {
        let mut steps = Steps::default();
        let State::Carrying(carrying) = &mut self.state else {
            return steps;
        };
        let window = match over {
            Over::Window(window) => Some(window),
            _ => None,
        };
        if window != carrying.over {
            if let Some(left) = carrying.over {
                steps.push(Step::Leave { window: left });
            }
            carrying.over = window;
            carrying.answer = Effect::Nothing;
            if let Some(window) = window {
                steps.push(Step::Enter {
                    window,
                    own: window == carrying.source,
                });
            }
        } else if let Some(window) = window {
            steps.push(Step::Over {
                window,
                own: window == carrying.source,
            });
        }
        let on = match over {
            Over::Button(window) | Over::Picture(window) => Some(Rested::Raise(window)),
            Over::Group(key) => Some(Rested::Show(key)),
            Over::Window(_) | Over::Nothing => None,
        };
        if on != carrying.rest.map(|rest| rest.on) {
            carrying.rest = on.map(|on| Rest {
                on,
                since: now,
                done: false,
            });
        }
        steps
    }

    /// Ctrl, Shift or Alt was pressed or let go: the window under the
    /// pointer is told, because what letting go does may depend on them.
    pub fn keys(&self) -> Steps {
        let mut steps = Steps::default();
        if let State::Carrying(Carrying {
            source,
            over: Some(window),
            ..
        }) = self.state
        {
            steps.push(Step::Over {
                window,
                own: window == source,
            });
        }
        steps
    }

    /// A window says what letting go over it would do. The answer counts
    /// only while the pointer is over that window. Returns whether what
    /// letting go would do has changed.
    pub fn answer(&mut self, window: u32, effect: Effect) -> bool {
        match &mut self.state {
            State::Carrying(carrying) if carrying.over == Some(window) && carrying.answer != effect => {
                carrying.answer = effect;
                true
            }
            _ => false,
        }
    }

    /// What the pointer resting on the taskbar has come to, if it has
    /// rested for `delay` by now. Each rest comes to something once: the
    /// pointer has to leave and come back for more.
    pub fn rested(&mut self, now: u64, delay: u64) -> Option<Rested> {
        let State::Carrying(Carrying { rest: Some(rest), .. }) = &mut self.state else {
            return None;
        };
        if rest.done || now.saturating_sub(rest.since) < delay {
            return None;
        }
        rest.done = true;
        Some(rest.on)
    }

    /// The button was let go. The window under the pointer is given what
    /// was carried if it said it would take it, and so is the window the
    /// drag began in whatever it said: it asked for the drag, so it knows
    /// what to make of the place, and that it is told does not hang on an
    /// answer that may still be on its way.
    pub fn release(&mut self) -> Steps {
        let mut steps = Steps::default();
        let State::Carrying(carrying) = self.state else {
            return steps;
        };
        match carrying.over {
            Some(window) if carrying.answer != Effect::Nothing || window == carrying.source => {
                steps.push(Step::Drop {
                    window,
                    own: window == carrying.source,
                });
                steps.push(Step::End {
                    window: carrying.source,
                    taken: true,
                });
                self.state = State::Dropped(window);
            }
            over => {
                if let Some(window) = over {
                    steps.push(Step::Leave { window });
                }
                steps.push(Step::End {
                    window: carrying.source,
                    taken: false,
                });
                self.state = State::Idle;
            }
        }
        steps
    }

    /// The drag is called off: Escape, or something that takes the mouse
    /// from the hold it began with.
    pub fn call_off(&mut self) -> Steps {
        let mut steps = Steps::default();
        let State::Carrying(carrying) = self.state else {
            return steps;
        };
        if let Some(window) = carrying.over {
            steps.push(Step::Leave { window });
        }
        steps.push(Step::End {
            window: carrying.source,
            taken: false,
        });
        self.state = State::Idle;
        steps
    }

    /// A window is gone. If the drag began in it, the drag is called off,
    /// and there is nobody left to tell how it ended. A window under the
    /// pointer that goes is a window the pointer has left: the desktop
    /// says with [`Drag::pointer`] what is under it now.
    pub fn closed(&mut self, window: u32) -> Steps {
        let mut steps = Steps::default();
        match &mut self.state {
            State::Carrying(carrying) if carrying.source == window => {
                if let Some(over) = carrying.over.filter(|over| *over != window) {
                    steps.push(Step::Leave { window: over });
                }
                self.state = State::Idle;
            }
            State::Carrying(carrying) => {
                if carrying.over == Some(window) {
                    carrying.over = None;
                    carrying.answer = Effect::Nothing;
                }
                if matches!(carrying.rest, Some(Rest { on: Rested::Raise(other), .. }) if other == window) {
                    carrying.rest = None;
                }
            }
            State::Dropped(given) if *given == window => self.state = State::Idle,
            State::Dropped(_) | State::Idle => {}
        }
        steps
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How long the pointer rests before the taskbar does something.
    const DELAY: u64 = 40;

    fn steps(steps: Steps) -> Vec<Step> {
        steps.iter().collect()
    }

    /// A drag that began in window 1.
    fn begun() -> Drag {
        let mut drag = Drag::new();
        assert!(drag.begin(1));
        drag
    }

    #[test]
    fn nothing_happens_while_nothing_is_carried() {
        let mut drag = Drag::new();
        assert!(!drag.is_carrying());
        assert!(drag.pointer(Over::Window(2), 0).is_empty());
        assert!(drag.keys().is_empty());
        assert!(!drag.answer(2, Effect::Move));
        assert_eq!(drag.rested(1000, DELAY), None);
        assert!(drag.release().is_empty());
        assert!(drag.call_off().is_empty());
        assert!(drag.closed(2).is_empty());
        assert_eq!(drag.reader(), None);
        assert_eq!(drag.effect(), Effect::Nothing);
    }

    #[test]
    fn one_drag_at_a_time() {
        let mut drag = begun();
        assert!(!drag.begin(2));
        assert_eq!(drag.source(), Some(1));
        drag.call_off();
        assert!(drag.begin(2));
        assert_eq!(drag.source(), Some(2));
    }

    #[test]
    fn over_a_window_and_off_it_again() {
        let mut drag = begun();
        assert_eq!(steps(drag.pointer(Over::Window(2), 0)), [Step::Enter { window: 2, own: false }]);
        assert_eq!(drag.over(), Some(2));
        // It moves there: the window is told again, and nobody else.
        assert_eq!(steps(drag.pointer(Over::Window(2), 1)), [Step::Over { window: 2, own: false }]);
        // Onto its title bar: the window is left.
        assert_eq!(steps(drag.pointer(Over::Nothing, 2)), [Step::Leave { window: 2 }]);
        assert_eq!(drag.over(), None);
        assert!(drag.pointer(Over::Nothing, 3).is_empty());
        // From one window straight to the next, and back to the first one.
        drag.pointer(Over::Window(2), 4);
        assert_eq!(
            steps(drag.pointer(Over::Window(3), 5)),
            [Step::Leave { window: 2 }, Step::Enter { window: 3, own: false }]
        );
        assert_eq!(
            steps(drag.pointer(Over::Window(1), 6)),
            [Step::Leave { window: 3 }, Step::Enter { window: 1, own: true }]
        );
        assert_eq!(steps(drag.pointer(Over::Window(1), 7)), [Step::Over { window: 1, own: true }]);
    }

    #[test]
    fn an_answer_counts_only_while_the_pointer_is_over_its_window() {
        let mut drag = begun();
        // Not over any window yet.
        assert!(!drag.answer(2, Effect::Move));
        drag.pointer(Over::Window(2), 0);
        assert_eq!(drag.effect(), Effect::Nothing);
        // Another window has nothing to say.
        assert!(!drag.answer(3, Effect::Move));
        assert_eq!(drag.effect(), Effect::Nothing);
        assert!(drag.answer(2, Effect::Move));
        assert_eq!(drag.effect(), Effect::Move);
        // The same answer again changes nothing.
        assert!(!drag.answer(2, Effect::Move));
        // The pointer leaves: the answer is gone with it,
        drag.pointer(Over::Nothing, 1);
        assert_eq!(drag.effect(), Effect::Nothing);
        // an answer that comes late is not heard,
        assert!(!drag.answer(2, Effect::Copy));
        // and a window the pointer comes back to has to say it again.
        drag.pointer(Over::Window(2), 2);
        assert_eq!(drag.effect(), Effect::Nothing);
        assert_eq!(steps(drag.release()), [Step::Leave { window: 2 }, Step::End { window: 1, taken: false }]);
    }

    #[test]
    fn let_go_with_an_answer() {
        let mut drag = begun();
        drag.pointer(Over::Window(2), 0);
        drag.answer(2, Effect::Move);
        assert_eq!(
            steps(drag.release()),
            [Step::Drop { window: 2, own: false }, Step::End { window: 1, taken: true }]
        );
        assert!(!drag.is_carrying());
        // The program that was given it may read it; the one it came from
        // may not.
        assert_eq!(drag.reader(), Some(2));
        // Nothing more follows from the mouse.
        assert!(drag.pointer(Over::Window(3), 1).is_empty());
        assert!(drag.release().is_empty());
    }

    #[test]
    fn let_go_without_an_answer() {
        // Over a window that says nothing.
        let mut drag = begun();
        drag.pointer(Over::Window(2), 0);
        assert_eq!(steps(drag.release()), [Step::Leave { window: 2 }, Step::End { window: 1, taken: false }]);
        assert_eq!(drag.reader(), None);
        // Over a window that says no.
        let mut drag = begun();
        drag.pointer(Over::Window(2), 0);
        drag.answer(2, Effect::Copy);
        drag.answer(2, Effect::Nothing);
        assert_eq!(steps(drag.release()), [Step::Leave { window: 2 }, Step::End { window: 1, taken: false }]);
        // Over no window at all.
        let mut drag = begun();
        drag.pointer(Over::Nothing, 0);
        assert_eq!(steps(drag.release()), [Step::End { window: 1, taken: false }]);
        // Before the pointer has moved at all.
        let mut drag = begun();
        assert_eq!(steps(drag.release()), [Step::End { window: 1, taken: false }]);
    }

    #[test]
    fn the_window_it_began_in_is_given_it_whatever_it_said() {
        let mut drag = begun();
        drag.pointer(Over::Window(1), 0);
        assert_eq!(drag.effect(), Effect::Nothing);
        assert_eq!(
            steps(drag.release()),
            [Step::Drop { window: 1, own: true }, Step::End { window: 1, taken: true }]
        );
        assert_eq!(drag.reader(), Some(1));
    }

    #[test]
    fn ctrl_pressed_and_let_go_on_the_way() {
        let mut drag = begun();
        // Over no window, a key is nobody's business.
        assert!(drag.keys().is_empty());
        drag.pointer(Over::Window(2), 0);
        drag.answer(2, Effect::Move);
        // Ctrl goes down: the window is told, and answers that it would
        // copy now.
        assert_eq!(steps(drag.keys()), [Step::Over { window: 2, own: false }]);
        assert!(drag.answer(2, Effect::Copy));
        assert_eq!(drag.effect(), Effect::Copy);
        // Ctrl is let go again: it would move.
        assert_eq!(steps(drag.keys()), [Step::Over { window: 2, own: false }]);
        assert!(drag.answer(2, Effect::Move));
        assert_eq!(drag.effect(), Effect::Move);
        assert_eq!(
            steps(drag.release()),
            [Step::Drop { window: 2, own: false }, Step::End { window: 1, taken: true }]
        );
    }

    #[test]
    fn escape_calls_it_off() {
        let mut drag = begun();
        drag.pointer(Over::Window(2), 0);
        drag.answer(2, Effect::Move);
        assert_eq!(steps(drag.call_off()), [Step::Leave { window: 2 }, Step::End { window: 1, taken: false }]);
        assert!(!drag.is_carrying());
        assert_eq!(drag.reader(), None);
        // Letting go afterwards is letting go of nothing.
        assert!(drag.release().is_empty());
        // Over no window there is only the one to tell.
        let mut drag = begun();
        assert_eq!(steps(drag.call_off()), [Step::End { window: 1, taken: false }]);
    }

    #[test]
    fn the_window_it_began_in_closes() {
        let mut drag = begun();
        drag.pointer(Over::Window(2), 0);
        drag.answer(2, Effect::Move);
        // The window under the pointer is left; the one that is gone is
        // told nothing.
        assert_eq!(steps(drag.closed(1)), [Step::Leave { window: 2 }]);
        assert!(!drag.is_carrying());
        assert_eq!(drag.reader(), None);
        // While the pointer is over that very window, nobody is told.
        let mut drag = begun();
        drag.pointer(Over::Window(1), 0);
        assert!(drag.closed(1).is_empty());
        assert!(!drag.is_carrying());
    }

    #[test]
    fn the_window_under_the_pointer_closes() {
        let mut drag = begun();
        drag.pointer(Over::Window(2), 0);
        drag.answer(2, Effect::Move);
        assert!(drag.closed(2).is_empty());
        assert!(drag.is_carrying());
        assert_eq!(drag.over(), None);
        assert_eq!(drag.effect(), Effect::Nothing);
        assert_eq!(drag.reader(), None);
        // What was behind it is under the pointer now.
        assert_eq!(steps(drag.pointer(Over::Window(3), 1)), [Step::Enter { window: 3, own: false }]);
        // A window that has nothing to do with the drag may close as it
        // likes.
        assert!(drag.closed(7).is_empty());
        assert_eq!(drag.over(), Some(3));
    }

    #[test]
    fn what_was_let_go_can_be_read_until_something_else_is_carried() {
        let mut drag = begun();
        assert_eq!(drag.reader(), None);
        drag.pointer(Over::Window(2), 0);
        // While it is carried over a window, that window may look at it.
        assert_eq!(drag.reader(), Some(2));
        drag.pointer(Over::Window(3), 1);
        assert_eq!(drag.reader(), Some(3));
        drag.answer(3, Effect::Use);
        drag.release();
        assert_eq!(drag.reader(), Some(3));
        // The next drag: what the first one left is nobody's any more.
        assert!(drag.begin(3));
        assert_eq!(drag.reader(), None);
        // Or the window that was given it closes.
        let mut drag = begun();
        drag.pointer(Over::Window(2), 0);
        drag.answer(2, Effect::Move);
        drag.release();
        drag.closed(2);
        assert_eq!(drag.reader(), None);
    }

    #[test]
    fn resting_on_a_button_of_the_taskbar_brings_its_window() {
        let mut drag = begun();
        drag.pointer(Over::Window(2), 0);
        drag.answer(2, Effect::Move);
        // Onto the button of window 3: window 2 is left, and nothing more
        // happens at once.
        assert_eq!(steps(drag.pointer(Over::Button(3), 100)), [Step::Leave { window: 2 }]);
        assert_eq!(drag.rested(100, DELAY), None);
        assert_eq!(drag.rested(100 + DELAY - 1, DELAY), None);
        // The pointer may move on the button while it rests there.
        assert!(drag.pointer(Over::Button(3), 110).is_empty());
        assert_eq!(drag.rested(100 + DELAY, DELAY), Some(Rested::Raise(3)));
        // Once: resting on does nothing more.
        assert_eq!(drag.rested(100 + 10 * DELAY, DELAY), None);
        // Up into the window that has come.
        assert_eq!(steps(drag.pointer(Over::Window(3), 200)), [Step::Enter { window: 3, own: false }]);
        assert_eq!(drag.rested(1000, DELAY), None);
    }

    #[test]
    fn a_pointer_that_only_passes_over_the_taskbar_brings_nothing() {
        let mut drag = begun();
        drag.pointer(Over::Button(3), 0);
        drag.pointer(Over::Button(4), DELAY - 1);
        // The time on the first button does not count for the second.
        assert_eq!(drag.rested(DELAY, DELAY), None);
        drag.pointer(Over::Nothing, DELAY + 1);
        assert_eq!(drag.rested(10 * DELAY, DELAY), None);
        // Back on a button, the wait begins again.
        drag.pointer(Over::Button(4), 1000);
        assert_eq!(drag.rested(1000 + DELAY - 1, DELAY), None);
        assert_eq!(drag.rested(1000 + DELAY, DELAY), Some(Rested::Raise(4)));
    }

    #[test]
    fn a_button_for_several_windows_shows_them_and_a_picture_brings_one() {
        let mut drag = begun();
        drag.pointer(Over::Group(5), 0);
        assert_eq!(drag.rested(DELAY, DELAY), Some(Rested::Show(5)));
        assert_eq!(drag.rested(2 * DELAY, DELAY), None);
        // Onto the picture of window 6, and to rest there.
        drag.pointer(Over::Picture(6), 100);
        assert_eq!(drag.rested(100 + DELAY - 1, DELAY), None);
        // On to the picture of window 7 before the time is up.
        drag.pointer(Over::Picture(7), 120);
        assert_eq!(drag.rested(100 + DELAY, DELAY), None);
        assert_eq!(drag.rested(120 + DELAY, DELAY), Some(Rested::Raise(7)));
    }

    #[test]
    fn a_window_that_closes_is_not_brought_by_its_button() {
        let mut drag = begun();
        drag.pointer(Over::Button(3), 0);
        drag.closed(3);
        assert_eq!(drag.rested(10 * DELAY, DELAY), None);
    }

    #[test]
    fn letting_go_on_the_taskbar_takes_nothing() {
        let mut drag = begun();
        drag.pointer(Over::Window(2), 0);
        drag.answer(2, Effect::Move);
        drag.pointer(Over::Button(2), 1);
        assert_eq!(drag.effect(), Effect::Nothing);
        assert_eq!(steps(drag.release()), [Step::End { window: 1, taken: false }]);
    }

    #[test]
    fn the_effects_have_words() {
        let words: Vec<&str> = [Effect::Nothing, Effect::Move, Effect::Copy, Effect::Use]
            .iter()
            .map(|effect| effect.name())
            .collect();
        assert_eq!(words, ["nothing", "move", "copy", "use"]);
        assert_eq!(Effect::default(), Effect::Nothing);
    }
}
