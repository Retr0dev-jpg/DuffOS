//! What fingers on a touchpad mean.
//!
//! * One finger moves the pointer. It goes the further for the same way the faster
//!   the finger is: slowly it finds a letter, and one stroke crosses the screen.
//! * A touch that is over at once and stays in its place is a click: with one finger
//!   the left button, with two the right one, with three the middle one. If the
//!   finger comes back at once and stays, the button is still down, and it drags.
//! * Two fingers that go the same way turn the wheel.
//! * The pad pressed is the left button; in its lower right corner, or with two fingers
//!   side by side, the right one. Buttons beside the pad are what they are.
//! * What is not meant does nothing: the ball of the hand, a thumb that rests, and what
//!   touches the pad while somebody types.
//!
//! All of it is counted in whole numbers: places in hundredths of a millimetre, the
//! way of the pointer in 256ths of a pixel. Nothing here takes memory, and nothing that
//! a pad can say, right or wrong, does more than move the pointer to a wrong place: a button
//! that goes down is let go of once, by the finger, by the time, or when the pad is
//! gone ([`Touchpad::release_all`]).

use crate::frames::{Contact, Frame, MOST_FINGERS};
use crate::setup::PadKind;

/// What the user can choose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preferences {
    /// How far the pointer goes for the same way of the finger, 1 to 9.
    pub speed: u8,
    /// Touching the pad for a moment is a click.
    pub tap: bool,
    /// What is in the window goes the way the fingers go, as on a telephone. If not, the
    /// view does.
    pub natural: bool,
    /// What touches the pad while somebody types is no finger.
    pub ignore_while_typing: bool,
}

/// What comes of the fingers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// The pointer goes so many pixels to the right and down.
    Move { dx: i16, dy: i16 },
    /// A button goes down: one of [`button`].
    Press(u8),
    Release(u8),
    /// The wheel is turned, as in [`crate::PointerChange::wheel`]: positive scrolls down.
    Wheel(i8),
    /// The same to the side: positive scrolls to the right.
    Pan(i8),
}

/// The buttons, each as its bit in [`crate::PointerChange::buttons`].
pub mod button {
    pub const LEFT: u8 = 1 << 0;
    pub const RIGHT: u8 = 1 << 1;
    pub const MIDDLE: u8 = 1 << 2;
}

/// A touch is a click if it takes no longer than this, in milliseconds, and no finger
/// goes further, in hundredths of a millimetre.
const TAP_MS: u64 = 180;
const TAP_WAY: u32 = 150;
/// How long the button stays down after it: a finger that comes back meanwhile
/// drags.
const TAPPED_MS: u64 = 200;
/// When the pad is pressed or let go, the finger rolls a little. That moves nothing, up to
/// this way.
const PRESS_WAY: u32 = 100;
/// One step of the wheel for so much way of two fingers.
const WHEEL_WAY: i32 = 300;
/// Two fingers have to go so far before it is clear what they do; and one of them so far
/// alone before the other one is taken for one that rests.
const DECIDED_WAY: u32 = 100;
const ALONE_WAY: u32 = 250;
/// A finger rests that has not gone the way above for so long.
const RESTS_MS: u64 = 300;
/// The fingers of a hand never leave the pad in the same moment. The last ones of several
/// move nothing for so long.
const LAST_MS: u64 = 150;
/// So long after a key somebody still types.
const TYPING_MS: u64 = 400;
/// What touches the pad this near to its left or right edge then, is the hand.
const EDGE: u32 = 300;
/// What is wider than this is no finger.
const PALM_WIDTH: u32 = 2_500;
/// Two fingers press side by side if they are not further apart than this: a finger that
/// moves the pointer and a thumb that presses below it are.
const SIDE_BY_SIDE: (u32, u32) = (4_000, 2_000);
/// A finger under another number is the same one if it is no further away than this.
const SAME_FINGER: u32 = 500;
/// So far a finger can go in a millisecond. What has gone further is another one, and
/// that the first was lifted has not arrived. The clock of a pad may be off by a few.
const FASTEST: u64 = 300;
const FASTEST_AT_LEAST: u64 = 1_000;
/// After a silence of so many milliseconds nobody knows what way a finger has taken.
const SILENCE_MS: u64 = 150;
/// A finger that has not been seen for so long is gone, also where each time something was
/// lost and it might have been in that.
const LOST_MS: u64 = 100;
/// The clock of a pad is believed if it does not say that so many milliseconds more have
/// passed than have. It begins again every 6.5 seconds, so not for longer than the second.
const AHEAD_MS: u64 = 1_000;
const CLOCK_MS: u64 = 5_000;

/// For each speed how far the pointer goes, in 256ths of a pixel for each hundredth of a
/// millimetre: for a slow finger, and for a fast one.
const CURVES: [(i32, i32); 9] = [(5, 13), (8, 20), (11, 29), (15, 41), (20, 56), (26, 74), (33, 95), (42, 120), (54, 150)];
/// What is slow and what is fast, in millimetres a second. Between the two it is between
/// them.
const SLOW: i32 = 25;
const FAST: i32 = 250;

/// The gain for a finger that goes `speed` millimetres a second.
fn gain(preferred: u8, speed: i32) -> i32 {
    let (slow, fast) = CURVES[usize::from(preferred.clamp(1, CURVES.len() as u8)) - 1];
    slow + (fast - slow) * (speed.clamp(SLOW, FAST) - SLOW) / (FAST - SLOW)
}

/// A place on the pad, or a way from one to another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Point {
    x: i32,
    y: i32,
}

impl Point {
    /// The way to here from another place.
    fn from(self, other: Point) -> Point {
        Point { x: self.x - other.x, y: self.y - other.y }
    }

    fn length(self) -> u32 {
        let square = |way: i32| u64::from(way.unsigned_abs()).pow(2);
        (square(self.x) + square(self.y)).isqrt() as u32
    }

    /// Whether two ways go to the same side, more or less.
    fn goes_with(self, other: Point) -> bool {
        i64::from(self.x) * i64::from(other.x) + i64::from(self.y) * i64::from(other.y) > 0
    }
}

/// Whether the way of a finger counts yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    Free,
    /// It may be a click: not before it has gone the way for that, or this time has come.
    Touched(u64),
    /// The pad was pressed or let go beneath it: not before it has gone the way for that.
    Pressed,
    /// It is left of several, alone or with others: whatever way it goes, not before this time.
    Last(u64),
}

/// Something that touches the pad.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Finger {
    id: u32,
    at: Point,
    /// From where its way still has to be followed, and since when.
    from: Point,
    since: u64,
    held: Held,
    /// Where it was when the present touch began, for a click has to stay there.
    began: Point,
    /// Whether it is one of the fingers of that touch, or was there before.
    in_touch: bool,
    /// Where it was when it last had gone some way, and when that was. `None` if it is known
    /// to rest.
    rests_at: Point,
    moved: Option<u64>,
    /// When it was last in a frame.
    seen: u64,
    /// It is no finger, and does nothing until it is lifted, or until the pad takes back that
    /// it is none.
    is_palm: bool,
    /// That it is none has the pad said, and not its width or its place.
    is_doubted: bool,
    /// When it came down.
    landed: u64,
    /// It came while somebody typed, and does nothing as long as he does.
    waits: bool,
}

impl Finger {
    /// Whether the way it has gone moves something.
    fn counts(&self, clock: u64) -> bool {
        let way = || self.at.from(self.from).length();
        match self.held {
            Held::Free => true,
            Held::Touched(until) => clock >= until || way() > TAP_WAY,
            Held::Pressed => way() > PRESS_WAY,
            Held::Last(until) => clock >= until,
        }
    }
}

/// Fingers that have come down one soon after the other, and may be a click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Touch {
    since: u64,
    /// How many fingers it had so far.
    fingers: usize,
    /// It is none any more: something moved, or was pressed.
    is_spoiled: bool,
}

/// How a click goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Click {
    None,
    /// The left button is down until this time, on the clock of the computer and on that of
    /// the pad: the reports can be late, and a finger that has come back in time has done so.
    Until { ms: u64, clock: u64 },
    /// A finger has come back, and the button is still down. What it does is not known yet.
    Again,
    /// It drags: the button is down until it is lifted.
    Drags,
}

/// What two fingers do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pair {
    Undecided,
    Scrolls { sideways: bool },
    /// Something else.
    Nothing,
}

/// The fingers on one touchpad.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Touchpad {
    size: (u32, u32),
    kind: PadKind,
    preferences: Preferences,
    fingers: [Option<Finger>; MOST_FINGERS],
    /// The time in tenths of a millisecond, by the clock of the pad, which knows when it has
    /// looked: the reports can come late, and several at once.
    clock: u64,
    last_scan: Option<u16>,
    last_ms: u64,
    touch: Option<Touch>,
    click: Click,
    /// The buttons that are down because the pad is pressed, or beside it.
    pressed: u8,
    /// Which of them the pad itself is, as long as it is pressed; otherwise zero.
    beneath: u8,
    /// The last frame said that none is, and part of it was lost.
    is_doubtful: bool,
    /// Which of the fingers are at work, a bit for each, and what they do if they are two.
    at_work: u8,
    pair: Pair,
    /// How fast the pointer was moved, in millimetres a second.
    speed: i32,
    /// What is left of a pixel, and of a step of the wheel.
    rest: (i32, i32),
    wheel_rest: i32,
}

impl Touchpad {
    /// A pad of this size, in hundredths of a millimetre.
    pub fn new(size: (u32, u32), kind: PadKind, preferences: Preferences) -> Self {
        Self {
            size,
            kind,
            preferences,
            fingers: [None; MOST_FINGERS],
            clock: 0,
            last_scan: None,
            last_ms: 0,
            touch: None,
            click: Click::None,
            pressed: 0,
            beneath: 0,
            is_doubtful: false,
            at_work: 0,
            pair: Pair::Undecided,
            speed: 0,
            rest: (0, 0),
            wheel_rest: 0,
        }
    }

    /// The user has chosen something else. It holds for what the fingers do from now on.
    pub fn prefer(&mut self, preferences: Preferences) {
        self.preferences = preferences;
    }

    /// The pad has looked. `now_ms` is the time of the computer, and `key_ms` when a key was
    /// last pressed that types something, if one was.
    pub fn frame(&mut self, frame: &Frame, now_ms: u64, key_ms: Option<u64>, out: &mut dyn FnMut(Action)) {
        let passed = self.go_on(frame.scan, now_ms);
        if let Click::Until { clock, .. } = self.click
            && self.clock >= clock
        {
            self.end_click(out);
        }
        let is_typing = self.preferences.ignore_while_typing && key_ms.is_some_and(|key| now_ms < key.saturating_add(TYPING_MS));
        if self.touch.is_some_and(|touch| self.clock - touch.since > TAP_MS * 10) {
            self.end_touch();
        }
        self.see(frame, passed, is_typing, out);
        let beside = frame.buttons & (button::LEFT | button::RIGHT | button::MIDDLE);
        let is_down = frame.is_pressed || beside != 0;
        if is_down {
            self.press(frame.is_pressed, beside, out);
        }
        self.follow(is_typing, out);
        // That it is let go of counts after what the fingers have done: a thing is dropped
        // where it was taken to.
        let is_up = !is_down && self.pressed != 0;
        if is_up && (frame.is_whole || self.is_doubtful) {
            self.let_go(out);
        }
        self.is_doubtful = is_up && self.pressed != 0;
    }

    /// Time has passed. A click ends by that and not by a report: called about a hundred times
    /// a second while [`Touchpad::waits`].
    pub fn tick(&mut self, now_ms: u64, out: &mut dyn FnMut(Action)) {
        if let Click::Until { ms, .. } = self.click
            && now_ms >= ms
        {
            self.end_click(out);
        }
    }

    /// Whether something ends by itself soon, so that [`Touchpad::tick`] has to be called.
    pub fn waits(&self) -> bool {
        matches!(self.click, Click::Until { .. })
    }

    /// Lets go of what is down, for a pad that has gone. It begins anew afterwards.
    pub fn release_all(&mut self, out: &mut dyn FnMut(Action)) {
        self.end_click(out);
        self.let_go(out);
        *self = Self::new(self.size, self.kind, self.preferences);
    }

    /// Moves the clock on. Returns the tenths of a millisecond that have passed since the last
    /// frame.
    fn go_on(&mut self, scan: Option<u16>, now_ms: u64) -> u64 {
        let by_computer = now_ms.saturating_sub(self.last_ms);
        let by_pad = scan.zip(self.last_scan).map(|(now, last)| u64::from(now.wrapping_sub(last)));
        // One that stands still, or has begun anew, says nothing.
        let believed = by_pad.filter(|&tenths| tenths > 0 && tenths / 10 <= by_computer + AHEAD_MS && by_computer < CLOCK_MS);
        let passed = believed.unwrap_or(by_computer * 10);
        self.clock += passed;
        (self.last_scan, self.last_ms) = (scan, now_ms.max(self.last_ms));
        passed
    }

    // --- The fingers --------------------------------------------------------------

    /// Finds out which finger is which, which are gone and which have come.
    fn see(&mut self, frame: &Frame, passed: u64, is_typing: bool, out: &mut dyn FnMut(Action)) {
        let mut seen = [false; MOST_FINGERS];
        let mut unknown = frame.contacts;
        // When each of them has come down.
        let mut landed = [self.clock; MOST_FINGERS];
        for (place, landed) in unknown.iter_mut().zip(&mut landed) {
            let Some(contact) = *place else {
                continue;
            };
            let known = (0..MOST_FINGERS).find(|&index| !seen[index] && self.fingers[index].is_some_and(|finger| finger.id == contact.id));
            if let Some(index) = known {
                // The pad has thought better of it: that is a finger that comes now.
                let is_one = |finger: &mut Finger| finger.is_doubted && contact.tip && !is_palm(&contact);
                if let Some(finger) = self.fingers[index].take_if(is_one) {
                    *landed = finger.landed;
                    continue;
                }
                seen[index] = true;
                self.goes(index, &contact, passed, out);
                *place = None;
            } else if !contact.tip {
                *place = None;
            }
        }
        // A pad that gives its fingers new numbers has not lifted them.
        for place in &mut unknown {
            let Some(contact) = *place else {
                continue;
            };
            let near = |finger: &Finger| at(&contact).from(finger.at).length() <= SAME_FINGER;
            let same = (0..MOST_FINGERS).find(|&index| !seen[index] && self.fingers[index].as_ref().is_some_and(near));
            if let Some(index) = same {
                seen[index] = true;
                if let Some(finger) = &mut self.fingers[index] {
                    finger.id = contact.id;
                }
                self.goes(index, &contact, passed, out);
                *place = None;
            }
        }
        for (index, seen) in seen.into_iter().enumerate() {
            let is_lost = |finger: Finger| frame.is_whole || self.clock - finger.seen > LOST_MS * 10;
            if !seen && self.fingers[index].is_some_and(is_lost) {
                self.lift(index, out);
            }
        }
        for (contact, landed) in unknown.iter().zip(landed) {
            if let Some(contact) = contact {
                self.land(contact, landed, is_typing, out);
            }
        }
    }

    /// The fingers that mean something.
    fn meant(&self) -> impl Iterator<Item = &Finger> {
        self.fingers.iter().flatten().filter(|finger| !finger.is_palm)
    }

    /// A finger that was there is there still, or is lifted.
    fn goes(&mut self, index: usize, contact: &Contact, passed: u64, out: &mut dyn FnMut(Action)) {
        if !contact.tip {
            // Where it was lifted is not looked at: some pads say zero for it.
            self.lift(index, out);
            return;
        }
        let clock = self.clock;
        let Some(finger) = &mut self.fingers[index] else {
            return;
        };
        let at = at(contact);
        let way = u64::from(at.from(finger.at).length());
        (finger.at, finger.seen) = (at, clock);
        if passed > SILENCE_MS * 10 || way > (FASTEST * passed / 10).max(FASTEST_AT_LEAST) {
            // It is there, and how it got there is not known.
            (finger.from, finger.since) = (at, clock);
        }
        if at.from(finger.rests_at).length() > DECIDED_WAY {
            (finger.rests_at, finger.moved) = (at, Some(clock));
        }
        if finger.is_palm {
            return;
        }
        let is_far = at.from(finger.began).length() > TAP_WAY;
        (finger.is_palm, finger.is_doubted) = (is_palm(contact), !contact.confident);
        let is_palm = finger.is_palm;
        if is_far || is_palm {
            self.spoil_touch();
        }
        if is_palm {
            self.is_gone(index, out);
        }
    }

    /// Something new touches the pad. If the pad did not take it for a finger until now, it has
    /// `landed` before.
    fn land(&mut self, contact: &Contact, landed: u64, is_typing: bool, out: &mut dyn FnMut(Action)) {
        let Some(index) = self.fingers.iter().position(Option::is_none) else {
            return;
        };
        let (at, clock) = (at(contact), self.clock);
        let is_at_an_edge = contact.x < EDGE || contact.x > self.size.0.saturating_sub(EDGE);
        let is_palm = is_palm(contact) || is_typing && is_at_an_edge;
        let is_alone = self.meant().next().is_none();
        // What has been there for longer is no click.
        let is_late = clock - landed > TAP_MS * 10;
        self.fingers[index] = Some(Finger {
            id: contact.id,
            at,
            from: at,
            since: clock,
            held: if self.preferences.tap && !is_late { Held::Touched(landed + TAP_MS * 10) } else { Held::Free },
            began: at,
            in_touch: !is_palm,
            rests_at: at,
            moved: Some(clock),
            seen: clock,
            is_palm,
            is_doubted: !contact.confident,
            landed,
            waits: is_typing,
        });
        if is_palm {
            return;
        }
        match &mut self.touch {
            Some(touch) => {
                touch.fingers += 1;
                touch.is_spoiled |= is_typing || is_late;
            }
            None => {
                for finger in self.fingers.iter_mut().flatten() {
                    finger.began = finger.at;
                }
                let is_spoiled = is_typing || is_late || self.pressed != 0 || self.click == Click::Drags;
                self.touch = Some(Touch { since: clock, fingers: 1, is_spoiled });
            }
        }
        match self.click {
            Click::Until { .. } if is_alone && !is_typing && !is_late => self.click = Click::Again,
            // Two fingers do not drag, they scroll.
            Click::Until { .. } | Click::Again => self.end_click(out),
            Click::None | Click::Drags => {}
        }
        if is_alone {
            self.speed = 0;
        }
    }

    /// A finger does not touch any more.
    fn lift(&mut self, index: usize, out: &mut dyn FnMut(Action)) {
        let Some(finger) = self.fingers[index].take() else {
            return;
        };
        let touch = self.touch.filter(|_| finger.in_touch && !self.meant().any(|finger| finger.in_touch));
        if let Some(touch) = touch {
            // It was the last one of them.
            self.end_touch();
            if !touch.is_spoiled && self.preferences.tap {
                self.tapped(touch.fingers, out);
            }
        }
        // That a palm means nothing was said when it turned out to be one.
        if !finger.is_palm {
            self.is_gone(index, out);
        }
    }

    /// One finger less means something. If it was the last, a drag is over; if not, the ones
    /// that are left are on their way as well.
    fn is_gone(&mut self, index: usize, out: &mut dyn FnMut(Action)) {
        let was_at_work = self.at_work & 1 << index != 0;
        self.at_work &= !(1 << index);
        if self.meant().next().is_none() {
            if matches!(self.click, Click::Again | Click::Drags) {
                self.end_click(out);
            }
            return;
        }
        // One that has only rested is nothing to the others. And while a button is down a finger
        // goes on: a thumb is lifted that has pressed.
        if was_at_work && self.pressed == 0 && self.click == Click::None {
            let until = self.clock + LAST_MS * 10;
            for finger in self.fingers.iter_mut().flatten() {
                finger.held = Held::Last(until);
            }
        }
    }

    // --- Clicks ---------------------------------------------------------------------

    fn spoil_touch(&mut self) {
        if let Some(touch) = &mut self.touch {
            touch.is_spoiled = true;
        }
    }

    /// It is no click any more, or was one.
    fn end_touch(&mut self) {
        self.touch = None;
        for finger in self.fingers.iter_mut().flatten() {
            finger.in_touch = false;
        }
    }

    /// So many fingers have touched the pad for a moment.
    fn tapped(&mut self, fingers: usize, out: &mut dyn FnMut(Action)) {
        let button = match fingers {
            1 => button::LEFT,
            2 => button::RIGHT,
            3 => button::MIDDLE,
            _ => return,
        };
        self.end_click(out);
        if self.pressed != 0 {
            return;
        }
        out(Action::Press(button));
        // Another finger that is still there would drag without wanting to.
        if button == button::LEFT && self.meant().next().is_none() {
            self.click = Click::Until { ms: self.last_ms + TAPPED_MS, clock: self.clock + TAPPED_MS * 10 };
        } else {
            out(Action::Release(button));
        }
    }

    /// Lets go of the button that a click has pressed.
    fn end_click(&mut self, out: &mut dyn FnMut(Action)) {
        if core::mem::replace(&mut self.click, Click::None) != Click::None {
            out(Action::Release(button::LEFT));
        }
    }

    /// The pad is pressed, or buttons beside it are, or both.
    fn press(&mut self, is_pad: bool, beside: u8, out: &mut dyn FnMut(Action)) {
        let beneath = match (is_pad, self.kind) {
            (false, _) => 0,
            // It has said that it does not give way, so it is a button all the same.
            (true, PadKind::Buttons) => button::LEFT,
            // Which one it is was said when it began to give way.
            (true, PadKind::Whole) if self.beneath != 0 => self.beneath,
            (true, PadKind::Whole) => self.button_beneath(),
        };
        let now = beneath | beside;
        if (now, beneath) == (self.pressed, self.beneath) {
            return;
        }
        self.spoil_touch();
        self.end_click(out);
        for button in [button::LEFT, button::RIGHT, button::MIDDLE] {
            match (self.pressed & button != 0, now & button != 0) {
                (false, true) => out(Action::Press(button)),
                (true, false) => out(Action::Release(button)),
                _ => {}
            }
        }
        self.pressed = now;
        self.gives_way(beneath);
    }

    /// Lets go of the buttons that the pad has.
    fn let_go(&mut self, out: &mut dyn FnMut(Action)) {
        for button in [button::LEFT, button::RIGHT, button::MIDDLE] {
            if self.pressed & button != 0 {
                out(Action::Release(button));
            }
        }
        self.pressed = 0;
        self.gives_way(0);
    }

    /// The pad is this button now, or none. If it gives way beneath the fingers or comes back,
    /// they roll.
    fn gives_way(&mut self, beneath: u8) {
        let before = core::mem::replace(&mut self.beneath, beneath);
        if self.kind == PadKind::Whole && (before == 0) != (beneath == 0) {
            for finger in self.fingers.iter_mut().flatten() {
                (finger.held, finger.from, finger.since) = (Held::Pressed, finger.at, self.clock);
            }
        }
    }

    /// Which button is meant when the pad as a whole is pressed.
    fn button_beneath(&self) -> u8 {
        // Whoever moves the pointer with one finger and presses with another has the one that
        // presses below: a thumb.
        let Some(lowest) = self.meant().max_by_key(|finger| finger.at.y) else {
            return button::LEFT;
        };
        let is_beside = |finger: &Finger| {
            let way = lowest.at.from(finger.at);
            finger.id != lowest.id && way.x.unsigned_abs() <= SIDE_BY_SIDE.0 && way.y.unsigned_abs() <= SIDE_BY_SIDE.1
        };
        let (width, height) = (self.size.0 as i32, self.size.1 as i32);
        let is_in_the_corner = lowest.at.x > width / 2 && lowest.at.y > height / 4 * 3;
        if is_in_the_corner || self.meant().any(is_beside) { button::RIGHT } else { button::LEFT }
    }

    // --- Ways -----------------------------------------------------------------------

    /// Does what the ways of the fingers mean.
    fn follow(&mut self, is_typing: bool, out: &mut dyn FnMut(Action)) {
        if self.click == Click::Again && self.touch.is_none_or(|touch| touch.is_spoiled) {
            self.click = Click::Drags;
        }
        let clock = self.clock;
        for finger in self.fingers.iter_mut().flatten() {
            // Whoever stops typing and moves the pointer has not to lift the finger first. And the way
            // of one that is left of several is nothing, whatever becomes of it later.
            if finger.waits || matches!(finger.held, Held::Last(until) if clock < until) {
                (finger.from, finger.since) = (finger.at, clock);
            }
            finger.waits &= is_typing;
        }

        self.choose();

        let mut indices = (0..MOST_FINGERS).filter(|&index| self.at_work & 1 << index != 0);
        match (indices.next(), indices.next(), indices.next()) {
            (Some(index), None, _) => self.follow_one(index, out),
            (Some(_), _, _) if self.is_down() => self.follow_the_fastest(out),
            (Some(one), Some(other), None) => self.follow_two(one, other, out),
            _ => {}
        }
        // What the others do is not made up for later. But if all of them rest, one may have
        // begun. Nor is what three do together: two of them are left when the first is lifted, and
        // would turn the wheel by all of it.
        let is_nothing = self.at_work.count_ones() > 2 && !self.is_down();
        for (index, finger) in self.fingers.iter_mut().enumerate() {
            if let Some(finger) = finger
                && (is_nothing || self.at_work & 1 << index == 0 && (self.at_work != 0 || !finger.counts(clock)))
            {
                (finger.from, finger.since) = (finger.at, clock);
            }
        }
    }

    /// Whether a button is down.
    fn is_down(&self) -> bool {
        self.pressed != 0 || self.click != Click::None
    }

    /// Finds out which fingers are at work: one that rests while others move is not.
    fn choose(&mut self) {
        let (clock, is_down, count) = (self.clock, self.is_down(), self.meant().count());
        let moves = |finger: &Finger| finger.moved.is_some_and(|moved| clock - moved <= RESTS_MS * 10);
        let is_at_work = |finger: &Finger| !finger.is_palm && !finger.waits && (count == 1 || is_down || moves(finger));
        let fingers = self.fingers.iter().enumerate().filter(|(_, finger)| finger.as_ref().is_some_and(is_at_work));
        let at_work = fingers.fold(0u8, |all, (index, _)| all | 1 << index);
        // If all of them rest, the ones that were at work still are, or a slow finger would
        // move nothing. And while two scroll, one of them may stand still.
        let goes_on = matches!(self.pair, Pair::Scrolls { .. }) && at_work & !self.at_work == 0;
        if at_work == self.at_work || !is_down && (at_work == 0 || goes_on) {
            return;
        }
        // What they have done among others is over.
        for finger in self.fingers.iter_mut().flatten().filter(|_| self.at_work != 0) {
            (finger.from, finger.since) = (finger.at, clock);
        }
        (self.at_work, self.pair, self.wheel_rest) = (at_work, Pair::Undecided, 0);
    }

    /// While a button is down: whichever finger presses, another one can move.
    fn follow_the_fastest(&mut self, out: &mut dyn FnMut(Action)) {
        let clock = self.clock;
        let way = |index: usize| {
            let finger = self.fingers[index].filter(|finger| self.at_work & 1 << index != 0 && finger.counts(clock));
            finger.map(|finger| finger.at.from(finger.from).length())
        };
        let Some((_, fastest)) = (0..MOST_FINGERS).filter_map(|index| Some((way(index)?, index))).max() else {
            return;
        };
        self.follow_one(fastest, out);
        // The way of the others is over with that, as far as it counts already.
        for (index, finger) in self.fingers.iter_mut().enumerate() {
            if let Some(finger) = finger
                && index != fastest
                && finger.held == Held::Free
            {
                (finger.from, finger.since) = (finger.at, clock);
            }
        }
    }

    /// Moves the pointer as a finger moves.
    fn follow_one(&mut self, index: usize, out: &mut dyn FnMut(Action)) {
        let clock = self.clock;
        let Some(finger) = &mut self.fingers[index] else {
            return;
        };
        if !finger.counts(clock) {
            return;
        }
        finger.held = Held::Free;
        let way = finger.at.from(finger.from);
        // At least a millisecond: a pad may say the same time twice.
        let tenths = (clock - finger.since).max(10);
        (finger.from, finger.since) = (finger.at, clock);
        // Hundredths of a millimetre in tenths of a millisecond are a hundred times as many
        // millimetres in a second.
        let speed = (u64::from(way.length()) * 100 / tenths).min(10_000) as i32;
        // One report is not much to tell a speed by.
        self.speed = (self.speed + speed) / 2;
        let gain = gain(self.preferences.speed, self.speed);
        let along = |rest: &mut i32, way: i32| {
            let parts = way * gain + *rest;
            // Rounded down in both directions: a hand that goes to and fro ends where it began.
            *rest = parts.rem_euclid(256);
            parts.div_euclid(256).clamp(i16::MIN.into(), i16::MAX.into()) as i16
        };
        let (dx, dy) = (along(&mut self.rest.0, way.x), along(&mut self.rest.1, way.y));
        if (dx, dy) != (0, 0) {
            out(Action::Move { dx, dy });
        }
    }

    /// Two fingers: whether they scroll, and how far.
    fn follow_two(&mut self, one: usize, other: usize, out: &mut dyn FnMut(Action)) {
        let clock = self.clock;
        let [Some(first), Some(second)] = [self.fingers[one], self.fingers[other]] else {
            return;
        };
        let ways = [first, second].map(|finger| finger.at.from(finger.from));
        let both = Point { x: ways[0].x + ways[1].x, y: ways[0].y + ways[1].y };
        if self.pair == Pair::Undecided {
            let lengths = ways.map(Point::length);
            let (short, long) = (lengths[0].min(lengths[1]), lengths[0].max(lengths[1]));
            if long < DECIDED_WAY {
                return;
            }
            if short * 4 < long {
                // One has begun, and the other may follow; or the other rests.
                let slow = if lengths[0] < lengths[1] { one } else { other };
                if let Some(finger) = &mut self.fingers[slow]
                    && long >= ALONE_WAY
                {
                    finger.moved = None;
                }
                return;
            }
            self.pair = if ways[0].goes_with(ways[1]) {
                Pair::Scrolls { sideways: both.x.abs() > both.y.abs() }
            } else {
                Pair::Nothing
            };
        }
        for finger in [one, other] {
            if let Some(finger) = &mut self.fingers[finger] {
                (finger.from, finger.since, finger.held) = (finger.at, clock, Held::Free);
            }
        }
        let Pair::Scrolls { sideways } = self.pair else {
            return;
        };
        // The way of both is twice that of one.
        self.wheel_rest += if sideways { both.x } else { both.y };
        let steps = self.wheel_rest / (2 * WHEEL_WAY);
        self.wheel_rest %= 2 * WHEEL_WAY;
        let steps = if self.preferences.natural { -steps } else { steps }.clamp(-127, 127) as i8;
        if steps != 0 {
            out(if sideways { Action::Pan(steps) } else { Action::Wheel(steps) });
        }
    }
}

fn at(contact: &Contact) -> Point {
    // A pad is a metre long at most, whatever is reported.
    let limited = |place: u32| place.min(1 << 20) as i32;
    Point { x: limited(contact.x), y: limited(contact.y) }
}

fn is_palm(contact: &Contact) -> bool {
    !contact.confident || contact.width > PALM_WIDTH
}

#[cfg(test)]
mod tests;
