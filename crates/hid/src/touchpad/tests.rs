//! Hands on a touchpad, all of them invented: nobody had a real one to record.

use super::button::{LEFT, MIDDLE, RIGHT};
use super::*;

const SIZE: (u32, u32) = (10_500, 6_500);
/// The pad looks this often, in milliseconds.
const LOOK_MS: u64 = 8;

const USUAL: Preferences = Preferences { speed: 5, tap: true, natural: true, ignore_while_typing: true };

/// A hand on a pad, and what the pad has made of it.
struct Hand {
    pad: Touchpad,
    /// Everything that touches.
    fingers: Vec<Contact>,
    /// Whether the pad is pressed, and which buttons beside it.
    pressed: bool,
    buttons: u8,
    now: u64,
    /// The clock of the pad, if it has one.
    scan: Option<u16>,
    key: Option<u64>,
    said: Vec<Action>,
    /// The buttons that are down.
    held: u8,
}

impl Hand {
    fn new() -> Self {
        Self::on(PadKind::Whole, USUAL)
    }

    fn on(kind: PadKind, preferences: Preferences) -> Self {
        Self {
            pad: Touchpad::new(SIZE, kind, preferences),
            fingers: Vec::new(),
            pressed: false,
            buttons: 0,
            now: 100_000,
            scan: Some(0),
            key: None,
            said: Vec::new(),
            held: 0,
        }
    }

    /// What was said is kept, and a button goes down only if it was up, and the other way
    /// round.
    fn hear(&mut self, actions: Vec<Action>) {
        for action in actions {
            match action {
                Action::Press(button) => {
                    assert!([LEFT, RIGHT, MIDDLE].contains(&button) && self.held & button == 0, "{:?} {action:?}", self.said);
                    self.held |= button;
                }
                Action::Release(button) => {
                    assert!(self.held & button != 0, "{:?} {action:?}", self.said);
                    self.held &= !button;
                }
                Action::Move { dx, dy } => assert_ne!((dx, dy), (0, 0)),
                Action::Wheel(steps) | Action::Pan(steps) => assert_ne!(steps, 0),
            }
            self.said.push(action);
        }
    }

    fn frame(&mut self, frame: &Frame) {
        let mut actions = Vec::new();
        self.pad.frame(frame, self.now, self.key, &mut |action| actions.push(action));
        self.hear(actions);
    }

    fn seen(&self) -> Frame {
        let mut contacts = [None; MOST_FINGERS];
        for (place, finger) in contacts.iter_mut().zip(&self.fingers) {
            *place = Some(*finger);
        }
        Frame { contacts, is_pressed: self.pressed, buttons: self.buttons, scan: self.scan, is_whole: true }
    }

    /// Time passes, and nobody looks at the pad.
    fn pass(&mut self, ms: u64) {
        for _ in 0..ms {
            self.now += 1;
            self.scan = self.scan.map(|scan| scan.wrapping_add(10));
            if self.now.is_multiple_of(10) {
                let mut actions = Vec::new();
                let waits = self.pad.waits();
                self.pad.tick(self.now, &mut |action| actions.push(action));
                assert!(waits || actions.is_empty());
                self.hear(actions);
            }
        }
    }

    /// The pad looks.
    fn look(&mut self) {
        self.pass(LOOK_MS);
        let frame = self.seen();
        self.frame(&frame);
        // A finger that was lifted is in one frame without touching.
        self.fingers.retain(|finger| finger.tip);
    }

    fn put(&mut self, id: u32, x: u32, y: u32) {
        self.fingers.push(Contact { id, tip: true, confident: true, x, y, width: 900 });
    }

    /// A finger comes down.
    fn down(&mut self, id: u32, x: u32, y: u32) {
        self.put(id, x, y);
        self.look();
    }

    fn finger(&mut self, id: u32) -> &mut Contact {
        self.fingers.iter_mut().find(|finger| finger.id == id).unwrap()
    }

    /// Fingers are lifted together.
    fn up(&mut self, ids: &[u32]) {
        for &id in ids {
            // Some pads say that it was in the corner.
            let finger = self.finger(id);
            (finger.tip, finger.x, finger.y) = (false, 0, 0);
        }
        self.look();
    }

    /// Fingers go a way each, all in so many milliseconds.
    fn go(&mut self, ways: &[(u32, i32, i32)], ms: u64) {
        let steps = (ms / LOOK_MS).max(1) as i32;
        let from: Vec<Contact> = ways.iter().map(|&(id, ..)| *self.finger(id)).collect();
        for step in 1..=steps {
            for (&(id, dx, dy), from) in ways.iter().zip(&from) {
                let finger = self.finger(id);
                finger.x = from.x.checked_add_signed(dx * step / steps).unwrap();
                finger.y = from.y.checked_add_signed(dy * step / steps).unwrap();
            }
            self.look();
        }
    }

    /// The fingers stay where they are.
    fn stay(&mut self, ms: u64) {
        for _ in 0..ms / LOOK_MS {
            self.look();
        }
    }

    /// Fingers side by side touch the pad for a moment.
    fn tap(&mut self, fingers: u32) {
        for id in 0..fingers {
            self.put(id, 3_000 + 1_800 * id, 3_000);
        }
        self.look();
        self.stay(56);
        self.up(&(0..fingers).collect::<Vec<_>>());
    }

    /// What was said since the last time.
    fn told(&mut self) -> Vec<Action> {
        std::mem::take(&mut self.said)
    }

    /// The same without the ways, and how far they were together.
    fn sorted(&mut self) -> (Vec<Action>, (i32, i32)) {
        let mut way = (0, 0);
        let others = self.told().into_iter().filter(|action| match action {
            Action::Move { dx, dy } => {
                (way.0, way.1) = (way.0 + i32::from(*dx), way.1 + i32::from(*dy));
                false
            }
            _ => true,
        });
        (others.collect(), way)
    }

    /// How far the pointer went, and nothing else has happened.
    fn way(&mut self) -> (i32, i32) {
        let (others, way) = self.sorted();
        assert_eq!(others, []);
        way
    }

    /// How far the wheel was turned, and to the side, and nothing else has happened.
    fn wheel(&mut self) -> (i32, i32) {
        self.told().into_iter().fold((0, 0), |(wheel, pan), action| match action {
            Action::Wheel(steps) => (wheel + i32::from(steps), pan),
            Action::Pan(steps) => (wheel, pan + i32::from(steps)),
            other => panic!("{other:?}"),
        })
    }
}

const CLICK: [Action; 2] = [Action::Press(LEFT), Action::Release(LEFT)];
const RIGHT_CLICK: [Action; 2] = [Action::Press(RIGHT), Action::Release(RIGHT)];

// --- One finger -------------------------------------------------------------------

#[test]
fn a_slow_finger_moves_the_pointer_by_a_fixed_share_of_its_way() {
    let mut last = 0;
    for speed in 1..=9 {
        let mut hand = Hand::on(PadKind::Whole, Preferences { speed, ..USUAL });
        hand.down(1, 2_000, 3_000);
        // Two centimetres in a second.
        hand.go(&[(1, 2_000, -1_000)], 1_000);
        let (x, y) = hand.way();
        let slow = CURVES[usize::from(speed) - 1].0;
        assert_eq!((x, y), (2_000 * slow / 256, (-1_000 * slow).div_euclid(256)), "{speed}");
        assert!(x > last);
        last = x;
        // And back to where it was, on the pad and on the screen.
        hand.go(&[(1, -2_000, 1_000)], 1_000);
        assert_eq!(hand.way(), (-x, -y));
        hand.up(&[1]);
        hand.pass(1_000);
        assert_eq!(hand.told(), []);
    }
}

#[test]
fn a_fast_finger_goes_further() {
    for speed in 1..=9 {
        let mut hand = Hand::on(PadKind::Whole, Preferences { speed, ..USUAL });
        let mut ways = Vec::new();
        for ms in [2_000, 400, 160, 80] {
            hand.down(1, 2_000, 3_000);
            hand.go(&[(1, 5_000, 0)], ms);
            hand.up(&[1]);
            hand.pass(500);
            ways.push(hand.way().0);
        }
        assert!(ways.is_sorted_by(|slower, faster| slower < faster), "{ways:?}");
        let (slow, fast) = CURVES[usize::from(speed) - 1];
        assert!(ways[0] >= 5_000 * slow / 256 - 1 && ways[3] <= 5_000 * fast / 256 + 1, "{ways:?}");
    }
    // Speeds that there are not.
    assert_eq!((gain(0, 0), gain(u8::MAX, i32::MAX), gain(5, i32::MIN)), (5, 150, 20));
}

#[test]
fn where_the_way_goes_does_not_matter() {
    for (x, y) in [(2_400, 0), (0, 2_400), (-2_400, 0), (0, -2_400), (1_697, -1_697)] {
        let mut hand = Hand::new();
        hand.down(1, 5_000, 3_250);
        hand.go(&[(1, x, y)], 200);
        let (dx, dy) = hand.way();
        assert_eq!((dx.signum(), dy.signum()), (x.signum(), y.signum()));
        let length = f64::from(dx).hypot(dy.into());
        assert!((290.0..=335.0).contains(&length), "{x} {y}: {length}");
    }
}

// --- A click --------------------------------------------------------------------------

#[test]
fn a_touch_that_is_over_at_once_is_a_click() {
    let mut hand = Hand::new();
    hand.tap(1);
    assert_eq!(hand.told(), [CLICK[0]]);
    // It ends by time, for no report comes any more.
    hand.pass(180);
    assert_eq!(hand.told(), []);
    hand.pass(30);
    assert_eq!(hand.told(), [CLICK[1]]);
    assert!(!hand.pad.waits());

    // The finger may roll a little, and that does not move the pointer.
    hand.down(1, 5_000, 3_000);
    hand.go(&[(1, 90, -110)], 100);
    hand.up(&[1]);
    hand.pass(300);
    assert_eq!(hand.told(), CLICK);
}

#[test]
fn what_is_no_click() {
    // It takes too long.
    let mut hand = Hand::new();
    hand.down(1, 5_000, 3_000);
    hand.stay(200);
    hand.up(&[1]);
    hand.pass(300);
    assert_eq!(hand.told(), []);
    // It goes too far, and that moves the pointer.
    hand.down(1, 5_000, 3_000);
    hand.go(&[(1, 0, 400)], 80);
    hand.up(&[1]);
    hand.pass(300);
    assert!(hand.way().1 > 30);
    // It comes back, and is none all the same.
    hand.down(1, 5_000, 3_000);
    hand.go(&[(1, 200, 0)], 40);
    hand.go(&[(1, -200, 0)], 40);
    hand.up(&[1]);
    hand.pass(300);
    assert_eq!(hand.sorted().0, []);
    // Nobody wants it.
    let mut hand = Hand::on(PadKind::Whole, Preferences { tap: false, ..USUAL });
    for fingers in 1..=3 {
        hand.tap(fingers);
        hand.pass(300);
    }
    assert_eq!(hand.told(), []);
    // Then the pointer has not to wait for what a touch is to be.
    hand.down(1, 5_000, 3_000);
    hand.go(&[(1, 100, 0)], 32);
    assert!(hand.way().0 > 5);
}

#[test]
fn two_and_three_fingers_are_the_other_buttons() {
    let mut hand = Hand::new();
    hand.tap(2);
    assert_eq!(hand.told(), RIGHT_CLICK);
    hand.tap(3);
    assert_eq!(hand.told(), [Action::Press(MIDDLE), Action::Release(MIDDLE)]);
    hand.tap(4);
    hand.tap(5);
    hand.pass(300);
    assert_eq!(hand.told(), []);

    // They come and go one after the other, as those of a real hand do.
    hand.down(1, 4_000, 3_000);
    hand.stay(24);
    hand.down(2, 5_800, 2_800);
    hand.stay(40);
    hand.up(&[1]);
    hand.stay(16);
    hand.up(&[2]);
    hand.pass(300);
    assert_eq!(hand.told(), RIGHT_CLICK);

    // Too late for the first of them.
    hand.down(1, 4_000, 3_000);
    hand.stay(120);
    hand.down(2, 5_800, 2_800);
    hand.stay(40);
    hand.up(&[2]);
    hand.up(&[1]);
    hand.pass(300);
    assert_eq!(hand.told(), []);
}

#[test]
fn two_clicks_one_after_the_other() {
    let mut hand = Hand::new();
    hand.tap(1);
    hand.pass(80);
    hand.tap(1);
    hand.pass(300);
    assert_eq!(hand.told(), [CLICK, CLICK].concat());
    // A left and a right one.
    hand.tap(1);
    hand.pass(80);
    hand.tap(2);
    hand.pass(300);
    assert_eq!(hand.told(), [CLICK, RIGHT_CLICK].concat());
}

#[test]
fn a_click_that_goes_on_drags() {
    let mut hand = Hand::new();
    hand.tap(1);
    hand.pass(100);
    hand.down(1, 3_000, 3_000);
    assert_eq!(hand.told(), [CLICK[0]]);
    hand.go(&[(1, 3_000, 0)], 300);
    let (others, way) = hand.sorted();
    assert!(others.is_empty() && way.0 > 200, "{others:?} {way:?}");
    // Resting on the way does not end it, nor does another finger.
    hand.stay(1_000);
    hand.down(2, 1_000, 6_000);
    hand.stay(80);
    hand.up(&[2]);
    hand.go(&[(1, 1_000, 0)], 100);
    let (others, way) = hand.sorted();
    assert!(others.is_empty() && way.0 > 50, "{others:?} {way:?}");
    hand.up(&[1]);
    assert_eq!(hand.told(), [CLICK[1]]);

    // Held down in one place.
    hand.tap(1);
    hand.pass(100);
    hand.down(1, 3_000, 3_000);
    hand.stay(1_000);
    assert_eq!(hand.told(), [CLICK[0]]);
    hand.up(&[1]);
    assert_eq!(hand.told(), [CLICK[1]]);

    // The finger comes back too late, and only moves the pointer.
    hand.tap(1);
    hand.pass(250);
    hand.down(1, 3_000, 3_000);
    hand.go(&[(1, 3_000, 0)], 300);
    hand.up(&[1]);
    assert_eq!(hand.sorted().0, CLICK);
}

#[test]
fn two_fingers_after_a_click_scroll() {
    let mut hand = Hand::new();
    hand.tap(1);
    hand.pass(80);
    hand.put(1, 4_000, 3_000);
    hand.down(2, 5_800, 3_000);
    assert_eq!(hand.told(), CLICK);
    hand.go(&[(1, 0, -1_500), (2, 0, -1_500)], 200);
    assert_eq!(hand.wheel(), (5, 0));
}

// --- Two fingers ----------------------------------------------------------------------

#[test]
fn two_fingers_turn_the_wheel() {
    for (natural, sign) in [(true, 1), (false, -1)] {
        let mut hand = Hand::on(PadKind::Whole, Preferences { natural, ..USUAL });
        hand.put(1, 4_000, 5_000);
        hand.down(2, 5_800, 4_800);
        // Up on the pad by three centimetres: a natural page goes up, to what is below.
        hand.go(&[(1, 0, -3_000), (2, 0, -3_000)], 400);
        assert_eq!(hand.wheel(), (10 * sign, 0));
        hand.go(&[(1, 40, 1_500), (2, -40, 1_500)], 400);
        assert_eq!(hand.wheel(), (-5 * sign, 0));
        hand.up(&[1, 2]);
        // To the left: to what is at the right.
        hand.put(1, 6_000, 3_000);
        hand.down(2, 7_800, 3_000);
        hand.go(&[(1, -3_000, 200), (2, -3_000, 200)], 400);
        assert_eq!(hand.wheel(), (0, 10 * sign));
        hand.up(&[1, 2]);
        hand.pass(300);
        assert_eq!(hand.told(), []);
    }
}

#[test]
fn nothing_of_a_slow_scroll_gets_lost() {
    let mut hand = Hand::new();
    hand.put(1, 4_000, 1_000);
    hand.down(2, 5_800, 1_000);
    // Three millimetres a second. After three seconds one of the fingers stops.
    hand.go(&[(1, 0, 900), (2, 0, 900)], 3_000);
    assert_eq!(hand.wheel(), (-3, 0));
    hand.go(&[(1, 0, 1_200)], 1_000);
    assert_eq!(hand.wheel(), (-2, 0));
}

#[test]
fn the_last_finger_of_two_does_not_move_the_pointer() {
    let mut hand = Hand::new();
    hand.put(1, 4_000, 5_000);
    hand.down(2, 5_800, 5_000);
    hand.go(&[(1, 0, -2_000), (2, 0, -2_000)], 200);
    hand.told();
    hand.up(&[1]);
    hand.go(&[(2, 0, -800)], 80);
    hand.up(&[2]);
    assert_eq!(hand.told(), []);
    // One that stays does, after a moment.
    hand.put(1, 4_000, 5_000);
    hand.down(2, 5_800, 5_000);
    hand.go(&[(1, 0, -2_000), (2, 0, -2_000)], 200);
    hand.told();
    hand.up(&[1]);
    hand.stay(160);
    assert_eq!(hand.told(), []);
    hand.go(&[(2, 1_000, 0)], 500);
    assert_eq!(hand.way(), (1_000 * 20 / 256, 0));
}

#[test]
fn fingers_that_go_apart_do_nothing() {
    let mut hand = Hand::new();
    hand.put(1, 4_000, 3_000);
    hand.down(2, 5_000, 3_000);
    hand.go(&[(1, -2_000, 0), (2, 2_000, 0)], 280);
    hand.up(&[1, 2]);
    // Nor do three together, or five.
    for fingers in [3, 5] {
        for id in 0..fingers {
            hand.put(id, 1_000 + 1_800 * id, 5_000);
        }
        hand.look();
        hand.go(&(0..fingers).map(|id| (id, 0, -3_000)).collect::<Vec<_>>(), 200);
        hand.up(&(0..fingers).collect::<Vec<_>>());
    }
    hand.pass(300);
    assert_eq!(hand.told(), []);
}

#[test]
fn a_stroke_of_several_fingers_turns_nothing_when_they_are_lifted_one_after_the_other() {
    for fingers in [3, 4, 5] {
        for (dx, dy) in [(0, 4_000), (0, -4_000), (3_000, 0)] {
            let mut hand = Hand::new();
            for id in 0..fingers {
                hand.put(id, 300 + 1_500 * id, 5_000 - if dy > 0 { 4_500 } else { 0 });
            }
            hand.look();
            hand.go(&(0..fingers).map(|id| (id, dx, dy)).collect::<Vec<_>>(), 200);
            // Those that are left go on a little.
            for left in (0..fingers).rev() {
                hand.up(&[left]);
                hand.go(&(0..left).map(|id| (id, dx.signum() * 100, dy.signum() * 100)).collect::<Vec<_>>(), 16);
            }
            hand.pass(300);
            assert_eq!(hand.told(), [], "{fingers} fingers: {dx} {dy}");
        }
    }
    // Two of three that stay scroll, after a moment, and only what they do from then on.
    let mut hand = Hand::new();
    for id in 0..3 {
        hand.put(id, 2_000 + 1_800 * id, 1_000);
    }
    hand.look();
    hand.go(&[(0, 0, 2_000), (1, 0, 2_000), (2, 0, 2_000)], 200);
    hand.up(&[2]);
    hand.go(&[(0, 0, 900), (1, 0, 900)], 144);
    assert_eq!(hand.told(), []);
    hand.go(&[(0, 0, 1_500), (1, 0, 1_500)], 400);
    let (wheel, pan) = hand.wheel();
    assert!((-5..=-4).contains(&wheel) && pan == 0, "{wheel} {pan}");
}

#[test]
fn a_finger_that_rests_is_not_in_the_way() {
    // The thumb lies at the lower edge, and the pointer goes with the other finger, as exactly
    // as it does alone, also so slowly that this one seems to rest.
    let mut hand = Hand::new();
    hand.down(1, 5_000, 6_300);
    hand.stay(400);
    hand.down(2, 4_000, 3_000);
    hand.go(&[(2, 2_000, 0)], 1_000);
    assert_eq!(hand.way(), (2_000 * 20 / 256, 0));
    hand.stay(1_000);
    hand.go(&[(2, 0, 256)], 2_000);
    assert_eq!(hand.way(), (0, 20));
    // Another finger touches for a moment: a click, and no drag.
    hand.down(3, 5_800, 3_000);
    hand.stay(56);
    hand.up(&[3]);
    assert_eq!(hand.told(), CLICK);
    hand.stay(160);
    // The thumb goes, which nobody notices.
    hand.go(&[(2, 100, 0)], 50);
    hand.up(&[1]);
    hand.go(&[(2, 156, 0)], 78);
    let (others, way) = hand.sorted();
    assert!(others.is_empty() && way.0 >= 18, "{others:?} {way:?}");
    hand.up(&[2]);
    hand.pass(300);
    assert_eq!(hand.told(), []);

    // The thumb comes later. Then it takes a little until it is clear what the two do.
    hand.down(2, 2_000, 3_000);
    hand.stay(200);
    hand.go(&[(2, 1_000, 0)], 100);
    hand.down(1, 5_000, 6_300);
    hand.told();
    hand.go(&[(2, 3_000, 0)], 300);
    let (others, way) = hand.sorted();
    assert!(others.is_empty() && (150..350).contains(&way.0), "{others:?} {way:?}");
    // It begins to go with the other one: they scroll.
    hand.go(&[(1, 0, -2_000), (2, 0, -2_000)], 300);
    let (others, _) = hand.sorted();
    assert!(!others.is_empty() && others.iter().all(|action| matches!(action, Action::Wheel(1..))), "{others:?}");
}

#[test]
fn a_finger_that_moves_is_not_disturbed_by_one_that_touches() {
    let mut hand = Hand::new();
    hand.down(1, 2_000, 3_000);
    hand.stay(200);
    hand.go(&[(1, 500, 0)], 100);
    hand.put(2, 8_000, 5_000);
    hand.go(&[(1, 800, 0)], 100);
    hand.up(&[2]);
    hand.go(&[(1, 500, 0)], 100);
    hand.up(&[1]);
    hand.pass(300);
    assert_eq!(hand.sorted().0, []);
}

// --- The pad pressed ------------------------------------------------------------------

/// Presses the pad with a finger at this place and lets go again.
fn press_at(x: u32, y: u32) -> Vec<Action> {
    let mut hand = Hand::new();
    hand.down(1, x, y);
    hand.stay(100);
    hand.pressed = true;
    hand.stay(80);
    hand.pressed = false;
    hand.look();
    hand.up(&[1]);
    hand.pass(300);
    hand.told()
}

#[test]
fn the_pad_pressed_is_the_left_button_and_its_corner_the_right_one() {
    let (right, bottom) = SIZE;
    for (x, y) in [(0, 0), (right, 0), (0, bottom), (right / 2, bottom), (right / 2, bottom / 2), (right * 3 / 5, bottom * 3 / 5)] {
        assert_eq!(press_at(x, y), CLICK, "{x} {y}");
    }
    for (x, y) in [(right, bottom), (right / 2 + 10, bottom), (right, bottom * 3 / 4 + 10), (right * 3 / 4, bottom * 9 / 10)] {
        assert_eq!(press_at(x, y), RIGHT_CLICK, "{x} {y}");
    }
    // Nobody knows by what: the pad saw nothing.
    let mut hand = Hand::new();
    hand.pressed = true;
    hand.look();
    hand.pressed = false;
    hand.look();
    assert_eq!(hand.told(), CLICK);
}

#[test]
fn the_pad_pressed_with_two_fingers() {
    let press = |first: (u32, u32), second: (u32, u32)| {
        let mut hand = Hand::new();
        hand.put(1, first.0, first.1);
        hand.down(2, second.0, second.1);
        hand.pressed = true;
        hand.stay(300);
        // Which button it is does not change on the way.
        hand.up(&[2]);
        hand.stay(80);
        hand.pressed = false;
        hand.look();
        hand.up(&[1]);
        hand.pass(300);
        hand.told()
    };
    assert_eq!(press((3_000, 3_000), (4_800, 2_800)), RIGHT_CLICK);
    assert_eq!(press((4_800, 2_800), (3_000, 3_000)), RIGHT_CLICK);
    // A thumb below the finger that moves the pointer.
    assert_eq!(press((4_000, 2_000), (3_500, 6_000)), CLICK);
    assert_eq!(press((3_500, 6_000), (4_000, 2_000)), CLICK);
    // Two hands.
    assert_eq!(press((1_000, 3_000), (9_000, 3_000)), CLICK);
    // The thumb in the corner.
    assert_eq!(press((4_000, 2_000), (9_000, 6_000)), RIGHT_CLICK);
}

#[test]
fn a_finger_that_presses_does_not_move_the_pointer() {
    let mut hand = Hand::new();
    hand.down(1, 5_000, 3_000);
    hand.stay(200);
    hand.pressed = true;
    hand.go(&[(1, 50, 80)], 56);
    hand.pressed = false;
    hand.go(&[(1, -50, -60)], 56);
    hand.pressed = true;
    hand.go(&[(1, 50, 60)], 56);
    hand.pressed = false;
    hand.stay(56);
    assert_eq!(hand.told(), [CLICK, CLICK].concat());
    // From there on every way counts again, once it is one.
    hand.go(&[(1, 0, 1_000)], 500);
    assert!((70..=80).contains(&hand.way().1));
}

#[test]
fn a_thing_is_dragged_with_the_pad_pressed() {
    // With the finger that presses, which begins and ends in one place.
    let mut hand = Hand::new();
    hand.down(1, 3_000, 3_000);
    hand.stay(200);
    hand.pressed = true;
    hand.look();
    assert_eq!(hand.told(), [CLICK[0]]);
    hand.go(&[(1, 2_000, 0)], 1_000);
    assert_eq!(hand.way(), (2_000 * 20 / 256, 0));
    // The last way belongs to it, also in the frame in which it is let go.
    hand.pressed = false;
    hand.go(&[(1, 0, 100)], 8);
    let told = hand.told();
    assert!(matches!(told[..], [Action::Move { dy: 1.., .. }, Action::Release(LEFT)]), "{told:?}");
    hand.up(&[1]);

    // With another one, while the thumb presses. It is not fast: the thumb rolls further in
    // all than this one goes from one look to the next.
    hand.down(1, 3_000, 6_000);
    hand.stay(400);
    hand.pressed = true;
    hand.look();
    hand.down(2, 4_000, 2_000);
    hand.told();
    hand.go(&[(1, 80, 0), (2, 2_000, 0)], 1_000);
    let (others, (x, y)) = hand.sorted();
    assert!(others.is_empty() && (150..=157).contains(&x) && y == 0, "{others:?} {x} {y}");
    // Both let go at once.
    hand.pressed = false;
    hand.up(&[1, 2]);
    hand.pass(300);
    assert_eq!(hand.told(), [CLICK[1]]);
}

#[test]
fn a_press_ends_what_a_touch_has_begun() {
    let mut hand = Hand::new();
    hand.tap(1);
    hand.down(1, 5_000, 3_000);
    hand.pressed = true;
    hand.look();
    assert_eq!(hand.told(), [CLICK[0], CLICK[1], CLICK[0]]);
    hand.pressed = false;
    // A short press is no touch as well.
    hand.up(&[1]);
    hand.pass(300);
    assert_eq!(hand.told(), [CLICK[1]]);
}

#[test]
fn buttons_beside_the_pad_are_what_they_are() {
    let mut hand = Hand::on(PadKind::Buttons, USUAL);
    // The finger in the corner has nothing to do with them.
    hand.down(1, 10_000, 6_300);
    hand.stay(200);
    let mut told = |buttons| {
        hand.buttons = buttons;
        hand.look();
        hand.told()
    };
    assert_eq!(told(LEFT), [CLICK[0]]);
    assert_eq!(told(LEFT | RIGHT), [RIGHT_CLICK[0]]);
    // Of more than three nobody knows what they are.
    assert_eq!(told(RIGHT | MIDDLE | 1 << 3), [CLICK[1], Action::Press(MIDDLE)]);
    assert_eq!(told(1 << 7), [RIGHT_CLICK[1], Action::Release(MIDDLE)]);
    assert_eq!(told(0), []);
    // The pad does not give way, so a finger moves from the first bit on.
    hand.buttons = LEFT;
    hand.go(&[(1, -64, 0)], 40);
    assert_eq!(hand.sorted(), (vec![CLICK[0]], (-5, 0)));
    // It has said that it cannot be pressed, and is: that is a button, wherever the finger is.
    hand.buttons = 0;
    hand.look();
    hand.pressed = true;
    hand.look();
    hand.pressed = false;
    hand.look();
    assert_eq!(hand.told(), [CLICK[1], CLICK[0], CLICK[1]]);
}

#[test]
fn a_pad_that_gives_way_and_has_buttons_beside_it() {
    let mut hand = Hand::new();
    // One of them is what it is, also with two fingers on the pad or one in the corner.
    hand.down(1, 9_000, 6_000);
    hand.stay(200);
    hand.buttons = LEFT;
    hand.look();
    assert_eq!(hand.told(), [CLICK[0]]);
    // The pad does not give way for it, so the finger goes on at once.
    hand.go(&[(1, -64, 0)], 40);
    assert_eq!(hand.way(), (-5, 0));
    // The pad is pressed as well, in its corner; and one after the other is let go.
    hand.pressed = true;
    hand.look();
    assert_eq!(hand.told(), [RIGHT_CLICK[0]]);
    hand.buttons = 0;
    hand.look();
    assert_eq!(hand.told(), [CLICK[1]]);
    hand.pressed = false;
    hand.look();
    assert_eq!(hand.told(), [RIGHT_CLICK[1]]);
    // Both are the same button: it goes down once, and up when both are.
    hand.go(&[(1, -5_000, 0)], 200);
    hand.told();
    hand.pressed = true;
    hand.look();
    hand.buttons = LEFT;
    hand.look();
    hand.pressed = false;
    hand.look();
    assert_eq!(hand.told(), [CLICK[0]]);
    hand.buttons = 0;
    hand.look();
    assert_eq!(hand.told(), [CLICK[1]]);
}

// --- What is no finger ------------------------------------------------------------------

#[test]
fn a_palm_does_nothing() {
    let palms = [(false, 900), (true, 2_600)];
    for (confident, width) in palms {
        let palm = Contact { confident, width, ..Contact::default() };
        let mut hand = Hand::new();
        hand.fingers.push(Contact { id: 7, tip: true, x: 5_000, y: 5_000, ..palm });
        hand.look();
        hand.go(&[(7, 0, -3_000)], 200);
        // Beside it one finger is one finger, and two are two.
        hand.tap(1);
        hand.pass(300);
        assert_eq!(hand.told(), CLICK);
        hand.tap(2);
        assert_eq!(hand.told(), RIGHT_CLICK);
        hand.down(1, 2_000, 3_000);
        hand.go(&[(1, 2_000, 0), (7, 2_000, 0)], 1_000);
        assert_eq!(hand.way(), (2_000 * 20 / 256, 0));
        // One that was too wide is one until it is lifted, whatever the pad thinks later.
        (hand.finger(7).confident, hand.finger(7).width) = (confident, 900);
        hand.up(&[1]);
        hand.go(&[(7, 0, 2_000)], 200);
        hand.up(&[7]);
        hand.pass(300);
        assert_eq!(hand.told(), []);
    }
    // A finger turns out to be one: no click, and the drag is over.
    let mut hand = Hand::new();
    hand.down(1, 5_000, 3_000);
    hand.finger(1).confident = false;
    hand.look();
    hand.up(&[1]);
    hand.tap(1);
    hand.down(1, 5_000, 3_000);
    hand.go(&[(1, 1_000, 0)], 100);
    hand.finger(1).width = 5_000;
    hand.look();
    hand.up(&[1]);
    hand.pass(300);
    assert_eq!(hand.sorted().0, CLICK);
}

/// Since version 24H2 of Windows 11 a pad may take back that something is no finger, and each time that it
/// is sure is a touch of its own, says Microsoft's description. A pad that is not sure at once is one that can be used.
#[test]
fn a_pad_that_changes_its_mind() {
    let mut hand = Hand::new();
    hand.fingers.push(Contact { id: 1, tip: true, confident: false, x: 5_000, y: 3_000, width: 900 });
    hand.look();
    hand.go(&[(1, -1_000, 0)], 80);
    assert_eq!(hand.told(), []);
    hand.finger(1).confident = true;
    hand.look();
    hand.go(&[(1, 1_000, 0)], 500);
    assert_eq!(hand.way(), (1_000 * 20 / 256, 0));
    // It is a palm once more, and a finger for a moment: it has been there for too long for a click.
    hand.finger(1).confident = false;
    hand.stay(100);
    hand.finger(1).confident = true;
    hand.stay(16);
    hand.up(&[1]);
    hand.pass(300);
    assert_eq!(hand.told(), []);
    // Two looks are not too long.
    hand.fingers.push(Contact { id: 2, tip: true, confident: false, x: 5_000, y: 3_000, width: 900 });
    hand.stay(16);
    hand.finger(2).confident = true;
    hand.stay(40);
    hand.up(&[2]);
    hand.pass(300);
    assert_eq!(hand.told(), CLICK);
}

#[test]
fn what_touches_while_somebody_types() {
    // A tap is none, and a finger that stays waits for the end of it.
    let mut hand = Hand::new();
    hand.key = Some(hand.now);
    hand.tap(1);
    hand.tap(2);
    hand.down(1, 5_000, 3_000);
    hand.go(&[(1, 1_000, 0)], 160);
    assert_eq!(hand.told(), []);
    hand.stay(100);
    hand.go(&[(1, 1_000, 0)], 500);
    assert_eq!(hand.way(), (1_000 * 20 / 256, 0));
    // Whoever has a finger on the pad already goes on with it.
    hand.key = Some(hand.now);
    hand.go(&[(1, 1_000, 0)], 500);
    let (x, _) = hand.way();
    assert!((77..=79).contains(&x));
    // The pad pressed is meant.
    hand.key = Some(hand.now);
    hand.pressed = true;
    hand.look();
    hand.pressed = false;
    hand.look();
    hand.up(&[1]);
    assert_eq!(hand.told(), CLICK);

    // At the edges it is the hand, and that for as long as it lies there.
    for x in [0, 299, SIZE.0 - 299, SIZE.0] {
        let mut hand = Hand::new();
        hand.key = Some(hand.now);
        hand.down(1, x, 3_000);
        hand.stay(1_000);
        hand.go(&[(1, 0, 2_000)], 400);
        assert_eq!(hand.told(), []);
        hand.up(&[1]);
        // And if nobody types, or nobody wants to know, a finger.
        hand.down(1, x, 3_000);
        hand.go(&[(1, 0, 2_000)], 400);
        assert!(hand.way().1 > 100);
        hand.up(&[1]);
        hand.key = Some(hand.now);
        hand.pad.prefer(Preferences { ignore_while_typing: false, ..USUAL });
        hand.down(1, x, 3_000);
        hand.up(&[1]);
        hand.pass(300);
        assert_eq!(hand.told(), CLICK);
    }

    // It types between a click and the finger that would drag.
    let mut hand = Hand::new();
    hand.tap(1);
    hand.key = Some(hand.now);
    hand.down(1, 5_000, 3_000);
    assert_eq!(hand.told(), CLICK);
}

// --- Pads that are not as they should be, and reports that do not arrive ----------------

#[test]
fn a_finger_that_was_lifted_without_a_word() {
    // The pad does not say it, and the finger is not in the next frame.
    let mut hand = Hand::new();
    hand.down(1, 5_000, 3_000);
    hand.stay(40);
    hand.fingers.clear();
    hand.look();
    hand.pass(300);
    assert_eq!(hand.told(), CLICK);
    // The frame that says it was lost: the same number comes down somewhere else.
    hand.down(1, 1_000, 1_000);
    hand.stay(300);
    (hand.finger(1).x, hand.finger(1).y) = (9_000, 5_000);
    hand.look();
    assert_eq!(hand.told(), []);
    hand.go(&[(1, 0, -1_000)], 500);
    assert_eq!(hand.way(), (0, (-1_000i32 * 20).div_euclid(256)));
    // The pad has not said anything for a while.
    hand.pass(600);
    hand.finger(1).x -= 900;
    hand.look();
    assert_eq!(hand.told(), []);
}

#[test]
fn a_finger_under_another_number() {
    let mut hand = Hand::new();
    hand.down(1, 2_000, 3_000);
    for id in 2..=26 {
        let finger = hand.finger(id - 1);
        (finger.id, finger.x) = (id, finger.x + 80);
        hand.look();
    }
    hand.up(&[26]);
    hand.pass(300);
    let (x, y) = hand.way();
    assert!(x >= 2_000 * 20 / 256 && y == 0);
    // Two that have the same number are two.
    hand.put(3, 3_000, 3_000);
    hand.put(3, 4_800, 3_000);
    hand.look();
    hand.stay(40);
    hand.fingers.iter_mut().for_each(|finger| finger.tip = false);
    hand.look();
    assert_eq!(hand.told(), RIGHT_CLICK);
    // And two that change them are not taken for each other.
    hand.put(1, 3_000, 3_000);
    hand.down(2, 4_800, 3_000);
    hand.stay(40);
    (hand.fingers[0].id, hand.fingers[1].id) = (8, 9);
    hand.go(&[(8, 0, -1_500), (9, 0, -1_500)], 200);
    assert_eq!(hand.wheel(), (5, 0));
}

#[test]
fn a_frame_that_lacks_a_part() {
    // A finger that is not in it touches still.
    let mut hand = Hand::new();
    hand.put(1, 4_000, 5_000);
    hand.down(2, 5_800, 5_000);
    let lacking = |hand: &mut Hand| {
        hand.pass(LOOK_MS);
        let mut frame = hand.seen();
        (frame.contacts[1], frame.is_whole, frame.is_pressed) = (None, false, false);
        hand.frame(&frame);
    };
    hand.go(&[(1, 0, -900), (2, 0, -900)], 100);
    lacking(&mut hand);
    hand.go(&[(1, 0, -900), (2, 0, -900)], 100);
    lacking(&mut hand);
    assert_eq!(hand.wheel(), (6, 0));
    // And a button is let go when it is said twice.
    hand.pressed = true;
    hand.look();
    lacking(&mut hand);
    hand.look();
    assert_eq!(hand.told(), [RIGHT_CLICK[0]]);
    lacking(&mut hand);
    lacking(&mut hand);
    assert_eq!(hand.told(), [RIGHT_CLICK[1]]);
    // A pad with which no frame is whole gets rid of its fingers all the same.
    for _ in 0..20 {
        hand.pass(LOOK_MS);
        hand.frame(&Frame { scan: hand.scan, ..Frame::default() });
    }
    assert_eq!(hand.pad.fingers, [None; MOST_FINGERS]);
}

/// The same hand on pads with other clocks: how far the pointer went, and the clicks.
fn with_clock(clock: impl Fn(u16) -> Option<u16>) -> (Vec<Action>, (i32, i32)) {
    let mut hand = Hand::new();
    let mut time = 0u16;
    let mut look = |hand: &mut Hand, frames: u32| {
        for _ in 0..frames {
            time = time.wrapping_add(80);
            hand.pass(LOOK_MS);
            hand.scan = clock(time);
            let frame = hand.seen();
            hand.frame(&frame);
            hand.fingers.retain(|finger| finger.tip);
        }
    };
    // Longer than its clock takes to begin again.
    hand.put(1, 1_000, 3_000);
    for _ in 0..900 {
        look(&mut hand, 1);
        hand.finger(1).x += 10;
    }
    hand.finger(1).tip = false;
    look(&mut hand, 1);
    hand.put(1, 5_000, 3_000);
    look(&mut hand, 7);
    hand.finger(1).tip = false;
    look(&mut hand, 40);
    hand.sorted()
}

#[test]
fn whatever_the_clock_of_the_pad_says() {
    let (clicks, way) = with_clock(Some);
    // More than seven seconds, slowly.
    assert_eq!((&clicks[..], way), (&CLICK[..], (8_990 * 20 / 256, 0)));
    // None, one that stands still, one that goes backwards, and one that has less bits.
    assert_eq!(with_clock(|_| None), (clicks.clone(), way));
    assert_eq!(with_clock(|_| Some(77)), (clicks.clone(), way));
    assert_eq!(with_clock(|time| Some(u16::MAX - time)), (clicks.clone(), way));
    let (few_bits, _) = with_clock(|time| Some(time % 1_000));
    assert_eq!(few_bits, clicks);
    // One that runs ten times too fast is believed, and makes long touches of short ones; not
    // more than that comes of it.
    with_clock(|time| Some(time.wrapping_mul(10)));
}

#[test]
fn reports_that_come_late_and_all_at_once() {
    // The system was busy for a moment, and gets a whole click and a stroke in one go.
    let mut hand = Hand::new();
    let late = |hand: &mut Hand, frames: u32| {
        for _ in 0..frames {
            hand.scan = hand.scan.map(|scan| scan.wrapping_add(80));
            let frame = hand.seen();
            hand.frame(&frame);
            hand.fingers.retain(|finger| finger.tip);
        }
    };
    hand.put(1, 5_000, 3_000);
    late(&mut hand, 1);
    hand.now += 400;
    late(&mut hand, 7);
    hand.finger(1).tip = false;
    late(&mut hand, 1);
    assert_eq!(hand.told(), [CLICK[0]]);
    hand.pass(300);
    assert_eq!(hand.told(), [CLICK[1]]);
    // The finger comes back in time, and the system hears of it when the click is long over.
    hand.put(1, 5_000, 3_000);
    late(&mut hand, 7);
    hand.finger(1).tip = false;
    late(&mut hand, 10);
    hand.now += 300;
    hand.put(1, 5_000, 3_000);
    late(&mut hand, 40);
    assert_eq!(hand.told(), [CLICK[0]]);
    hand.finger(1).tip = false;
    late(&mut hand, 1);
    assert_eq!(hand.told(), [CLICK[1]]);
    // A touch of half a second is none.
    hand.put(1, 5_000, 3_000);
    late(&mut hand, 60);
    for _ in 0..100 {
        hand.finger(1).x += 16;
        late(&mut hand, 1);
    }
    hand.finger(1).tip = false;
    late(&mut hand, 1);
    assert_eq!(hand.way(), (1_600 * 20 / 256, 0));
}

#[test]
fn the_clock_of_the_computer_at_its_ends() {
    for now in [0, 1, u64::MAX / 20] {
        let mut hand = Hand::new();
        (hand.now, hand.key) = (now, Some(u64::MAX));
        hand.tap(1);
        hand.key = None;
        hand.tap(1);
        hand.pass(300);
        assert_eq!(hand.told(), CLICK);
        // It does not go backwards, and if it does, nothing breaks.
        hand.now = 0;
        hand.scan = None;
        hand.tap(1);
        hand.stay(400);
        hand.release_all();
    }
}

impl Hand {
    /// The pad is pulled out.
    fn release_all(&mut self) {
        let mut actions = Vec::new();
        self.pad.release_all(&mut |action| actions.push(action));
        assert!(actions.iter().all(|action| matches!(action, Action::Release(_))));
        self.hear(actions);
        assert_eq!(self.held, 0);
        assert!(!self.pad.waits());
    }
}

#[test]
fn a_pad_that_is_pulled_out_lets_go() {
    // While a click lasts, while something is dragged, while it is pressed, and with nothing.
    let mut hand = Hand::new();
    hand.tap(1);
    hand.release_all();
    assert_eq!(hand.told(), CLICK);
    hand.tap(1);
    hand.down(1, 3_000, 3_000);
    hand.go(&[(1, 1_000, 0)], 300);
    hand.release_all();
    assert_eq!(hand.sorted().0, CLICK);
    hand.fingers.clear();
    hand.down(1, 9_000, 6_000);
    hand.pressed = true;
    hand.look();
    hand.release_all();
    assert_eq!(hand.told(), RIGHT_CLICK);
    (hand.fingers, hand.pressed) = (Vec::new(), false);
    hand.release_all();
    // It is as new afterwards.
    hand.tap(1);
    hand.pass(300);
    assert_eq!(hand.told(), CLICK);
}

/// Hands that make sense, in every order: fingers come, go a little, rest, press and are lifted.
/// Whatever they do, what comes of one look at the pad is no more than what they have done
/// just now: a way that counted for nothing when it was gone is not made up for later.
#[test]
fn nothing_is_made_up_for_later() {
    let mut dice = 0x9E37_79B9_7F4A_7C15_u64;
    let mut roll = move |end: u64| {
        dice ^= dice >> 12;
        dice ^= dice << 25;
        dice ^= dice >> 27;
        (dice.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 16) % end
    };
    let fastest = CURVES[4].1;
    for _ in 0..3_000 {
        let kind = if roll(4) == 0 { PadKind::Buttons } else { PadKind::Whole };
        let mut hand = Hand::on(kind, Preferences { tap: roll(4) != 0, ..USUAL });
        let mut next = 0;
        // All of them go the same way, or each its own.
        let mut ways = [(0i32, 0i32); MOST_FINGERS];
        for _ in 0..300 {
            if roll(12) == 0 && hand.fingers.len() < MOST_FINGERS {
                hand.put(next, 1_000 + roll(8_500) as u32, 1_000 + roll(4_500) as u32);
                next += 1;
            }
            if roll(20) == 0 {
                let mut any = || (roll(161) as i32 - 80, roll(161) as i32 - 80);
                let same = any();
                ways = [same, any(), any(), any(), any()];
                if any().0 > 0 {
                    ways = [same; MOST_FINGERS];
                }
            }
            for (finger, (dx, dy)) in hand.fingers.iter_mut().zip(ways) {
                finger.x = finger.x.saturating_add_signed(dx).min(SIZE.0);
                finger.y = finger.y.saturating_add_signed(dy).min(SIZE.1);
                finger.tip = roll(40) != 0;
            }
            match roll(80) {
                0 | 1 => hand.pressed = !hand.pressed,
                2 => hand.buttons ^= LEFT,
                3 => hand.buttons ^= RIGHT,
                _ => {}
            }
            if roll(60) == 0 {
                hand.key = Some(hand.now);
            }
            hand.look();
            for action in hand.told() {
                match action {
                    // The way that a touch may go before it is one that moves something is added when
                    // it is.
                    Action::Move { dx, dy } => {
                        let most = (TAP_WAY as i32 + 2 * 114) * fastest / 256 + 1;
                        assert!(i32::from(dx).abs() <= most && i32::from(dy).abs() <= most, "{dx} {dy}");
                    }
                    Action::Wheel(steps) | Action::Pan(steps) => assert_eq!(steps.abs(), 1),
                    Action::Press(_) | Action::Release(_) => {}
                }
            }
        }
    }
}

/// Frames without sense, or a little beside one that has some.
#[test]
fn whatever_is_reported_a_button_is_let_go() {
    let mut dice = 0x0123_4567_89AB_CDEF_u64;
    let mut roll = move |end: u64| {
        dice ^= dice >> 12;
        dice ^= dice << 25;
        dice ^= dice >> 27;
        (dice.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 16) % end
    };
    for round in 0..4_000 {
        let kind = if roll(4) == 0 { PadKind::Buttons } else { PadKind::Whole };
        let mut hand = Hand::on(kind, USUAL);
        if roll(8) == 0 {
            hand.now = roll(3);
        }
        let far = [1, 40, 400, u64::from(u32::MAX)][roll(4) as usize];
        for _ in 0..60 {
            if roll(3) == 0 && hand.fingers.len() < MOST_FINGERS {
                let place = |most: u32, roll: &mut dyn FnMut(u64) -> u64| if roll(20) == 0 { u32::MAX } else { roll(most.into()) as u32 };
                let (x, y) = (place(SIZE.0 + 1, &mut roll), place(SIZE.1 + 1, &mut roll));
                hand.fingers.push(Contact { id: roll(4) as u32, tip: true, confident: roll(8) != 0, x, y, width: roll(2_700) as u32 });
            }
            for finger in &mut hand.fingers {
                finger.tip = roll(8) != 0;
                finger.x = finger.x.wrapping_add((roll(far) as u32).wrapping_sub(far as u32 / 2));
                finger.y = finger.y.wrapping_add((roll(far) as u32).wrapping_sub(far as u32 / 2));
                if roll(30) == 0 {
                    finger.id = roll(1 << 32) as u32;
                }
            }
            if roll(5) == 0 {
                (hand.pressed, hand.buttons) = (roll(2) == 0, roll(256) as u8 & if roll(2) == 0 { 0 } else { 0xFF });
            }
            match roll(12) {
                0 => hand.scan = Some(roll(1 << 16) as u16),
                1 => hand.scan = None,
                2 => hand.key = Some(hand.now),
                3 => hand.now = hand.now.saturating_sub(roll(50)),
                4 => hand.pad.prefer(Preferences {
                    speed: roll(256) as u8,
                    tap: roll(4) != 0,
                    natural: roll(2) != 0,
                    ignore_while_typing: roll(2) != 0,
                }),
                _ => {}
            }
            let ms = roll(60);
            hand.pass(ms);
            let mut frame = hand.seen();
            frame.is_whole = roll(4) != 0;
            hand.frame(&frame);
            hand.fingers.retain(|finger| finger.tip || roll(16) == 0);
        }
        // Everything is lifted, and nothing stays down.
        hand.fingers.clear();
        (hand.pressed, hand.buttons) = (false, 0);
        if round % 2 == 0 {
            hand.look();
            hand.pass(TAPPED_MS + 60);
            assert_eq!(hand.held, 0);
        }
        hand.release_all();
    }
}
