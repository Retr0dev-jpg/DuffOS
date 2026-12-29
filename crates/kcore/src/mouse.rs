//! PS/2 mouse: decoding of movement packets.
//!
//! A standard PS/2 mouse reports in packets of three bytes; a wheel mouse
//! ("IntelliMouse") that has been switched to its extended mode adds a
//! fourth byte with the wheel movement.
//!
//! Reports that nobody has looked at yet can be added up
//! ([`MousePacket::add`]), whatever mouse they come from. A tablet and a touch
//! screen do not say how far something was moved but where it is
//! ([`PointerPacket`]).
//!
//! How far the pointer goes for a movement is up to the user ([`Speed`],
//! [`Travel`]).

/// The buttons that are held down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Buttons {
    pub left: bool,
    pub right: bool,
    pub middle: bool,
    /// The two at the side, under the thumb.
    pub back: bool,
    pub forward: bool,
}

impl Buttons {
    /// No button.
    pub const NONE: Buttons = Buttons {
        left: false,
        right: false,
        middle: false,
        back: false,
        forward: false,
    };

    /// The buttons as USB numbers them: bit 0 the left one, then the right, the
    /// middle one, "back" and "forward". Further ones do nothing.
    pub const fn from_bits(bits: u8) -> Self {
        Self {
            left: bits & 1 << 0 != 0,
            right: bits & 1 << 1 != 0,
            middle: bits & 1 << 2 != 0,
            back: bits & 1 << 3 != 0,
            forward: bits & 1 << 4 != 0,
        }
    }

    /// The same buttons on a mouse that lies in the left hand: the two under
    /// the first fingers change places.
    pub const fn for_left_hand(self) -> Self {
        Self {
            left: self.right,
            right: self.left,
            ..self
        }
    }

    /// Whether one is held that was not held `before`.
    pub const fn goes_beyond(self, before: Self) -> bool {
        self.left && !before.left
            || self.right && !before.right
            || self.middle && !before.middle
            || self.back && !before.back
            || self.forward && !before.forward
    }
}

/// One report of the mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MousePacket {
    /// Movement to the right.
    pub dx: i16,
    /// Movement down, i.e. in the direction of growing screen coordinates.
    pub dy: i16,
    /// Wheel movement; positive when the wheel is turned towards the user,
    /// which scrolls down.
    pub wheel: i8,
    pub buttons: Buttons,
}

impl MousePacket {
    /// Adds the report that came `next` to this one, if the two together say
    /// the same as one after the other: both are plain movement. `before` is
    /// what was held down before this report. Returns whether they were added.
    ///
    /// Where the pointer is when a button goes down or is let go is what
    /// counts for the button. A report that says so stays by itself: what
    /// comes after it would move the pointer first.
    pub fn add(&mut self, next: &MousePacket, before: Buttons) -> bool {
        if self.buttons != before || next.buttons != before || self.wheel != 0 || next.wheel != 0 {
            return false;
        }
        self.dx = self.dx.saturating_add(next.dx);
        self.dy = self.dy.saturating_add(next.dy);
        true
    }
}

/// One report of a tablet or a touch screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PointerPacket {
    /// Where the pointer is: 0 to 65535 over the whole width of the screen and
    /// its whole height.
    pub x: u16,
    pub y: u16,
    /// As in [`MousePacket::wheel`].
    pub wheel: i8,
    /// The tip of the pen and a finger on the screen are the left button.
    pub buttons: Buttons,
}

impl PointerPacket {
    /// Puts the report that came `next` in the place of this one, if nothing is
    /// lost by that: both only say where the pointer is. For the rest see
    /// [`MousePacket::add`].
    pub fn follow(&mut self, next: &PointerPacket, before: Buttons) -> bool {
        if self.buttons != before || next.buttons != before || self.wheel != 0 || next.wheel != 0 {
            return false;
        }
        *self = *next;
        true
    }
}

/// The pixel, of `pixels` in a row, that a place from 0 to 65535 is on.
///
/// An emulator turns the pixel its user points at into such a number, and
/// rounds down as it does so. This goes back to that very pixel, so that the
/// pointer of the guest is where the hand of the user is.
pub fn pixel_at(place: u16, pixels: i32) -> i32 {
    let pixel = (i64::from(place) * i64::from(pixels) + i64::from(u16::MAX) - 1) / i64::from(u16::MAX);
    pixel.clamp(0, i64::from(pixels - 1).max(0)) as i32
}

/// How far the pointer goes for the same movement of the hand, from 1, slow, to
/// 9, fast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Speed(u8);

impl Speed {
    pub const SLOWEST: Speed = Speed(1);
    pub const FASTEST: Speed = Speed(9);

    /// The pointer moves by as much as the mouse says.
    pub const AS_IT_COMES: Speed = Speed(5);

    /// The speed with this number.
    pub fn new(number: i64) -> Option<Self> {
        let range = i64::from(Self::SLOWEST.0)..=i64::from(Self::FASTEST.0);
        range.contains(&number).then_some(Self(number as u8))
    }

    pub const fn number(self) -> u8 {
        self.0
    }

    /// The pixels for each step of the mouse, in eighths: from a quarter of a
    /// pixel up to four.
    const fn eighths(self) -> i32 {
        const EACH: [i32; 9] = [2, 3, 4, 6, 8, 12, 16, 24, 32];
        EACH[self.0 as usize - 1]
    }
}

impl Default for Speed {
    fn default() -> Self {
        Self::AS_IT_COMES
    }
}

/// Turns the movements of a mouse into movements of the pointer. What is less
/// than a pixel is kept for the next one, so that a slow hand gets where it
/// wants to as well.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Travel {
    /// What is left over to the right and down, in eighths of a pixel.
    rest: (i32, i32),
}

impl Travel {
    /// How far the pointer goes for a movement of the mouse.
    pub fn go(&mut self, dx: i16, dy: i16, speed: Speed) -> (i32, i32) {
        let along = |rest: &mut i32, distance: i16| {
            let eighths = i32::from(distance) * speed.eighths() + *rest;
            // Rounded down in both directions: a hand that goes to and fro ends
            // where it began.
            *rest = eighths.rem_euclid(8);
            eighths.div_euclid(8)
        };
        (along(&mut self.rest.0, dx), along(&mut self.rest.1, dy))
    }
}

const BYTE0_LEFT: u8 = 1 << 0;
const BYTE0_RIGHT: u8 = 1 << 1;
const BYTE0_MIDDLE: u8 = 1 << 2;
/// Always set in the first byte of a packet; used to find packet boundaries.
const BYTE0_SYNC: u8 = 1 << 3;
const BYTE0_X_NEGATIVE: u8 = 1 << 4;
const BYTE0_Y_NEGATIVE: u8 = 1 << 5;
const BYTE0_OVERFLOW: u8 = 1 << 6 | 1 << 7;

/// Collects the bytes of a mouse into packets.
pub struct MouseDecoder {
    has_wheel: bool,
    bytes: [u8; 4],
    count: usize,
}

impl MouseDecoder {
    /// A decoder for three-byte packets, or four-byte packets if the mouse
    /// was switched to wheel mode.
    pub const fn new(has_wheel: bool) -> Self {
        Self {
            has_wheel,
            bytes: [0; 4],
            count: 0,
        }
    }

    /// Whether the decoder is in the middle of a packet.
    pub fn is_mid_packet(&self) -> bool {
        self.count != 0
    }

    /// Forgets a partly received packet, for example after a long pause in
    /// the middle of one, which means bytes were lost.
    pub fn reset(&mut self) {
        self.count = 0;
    }

    /// Takes the next byte from the mouse and returns the packet it
    /// completes, if any.
    pub fn feed(&mut self, byte: u8) -> Option<MousePacket> {
        if self.count == 0 && byte & BYTE0_SYNC == 0 {
            // Not the start of a packet: skip bytes until one could be.
            return None;
        }
        self.bytes[self.count] = byte;
        self.count += 1;
        if self.count < if self.has_wheel { 4 } else { 3 } {
            return None;
        }
        self.count = 0;

        let [flags, x, y, z] = self.bytes;
        if flags & BYTE0_OVERFLOW != 0 {
            // The movement counters overflowed; their contents mean nothing.
            return None;
        }
        // The movement values are nine-bit two's complement numbers whose
        // sign bits are in the first byte. The mouse counts upwards as
        // positive; the screen counts downwards.
        let dx = x as i16 - if flags & BYTE0_X_NEGATIVE != 0 { 256 } else { 0 };
        let up = y as i16 - if flags & BYTE0_Y_NEGATIVE != 0 { 256 } else { 0 };
        // The wheel value is four bits wide, sign-extended here.
        let wheel = if self.has_wheel { ((z & 0x0F) << 4) as i8 >> 4 } else { 0 };
        Some(MousePacket {
            dx,
            dy: -up,
            wheel,
            buttons: Buttons {
                left: flags & BYTE0_LEFT != 0,
                right: flags & BYTE0_RIGHT != 0,
                middle: flags & BYTE0_MIDDLE != 0,
                ..Buttons::NONE
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed_all(decoder: &mut MouseDecoder, bytes: &[u8]) -> Vec<MousePacket> {
        bytes.iter().filter_map(|&byte| decoder.feed(byte)).collect()
    }

    #[test]
    fn three_byte_packets() {
        let mut decoder = MouseDecoder::new(false);
        let packets = feed_all(&mut decoder, &[0x08, 5, 3, 0x09, 0, 0, 0x38, 0xFB, 0xFD, 0x0E, 0, 0]);
        assert_eq!(packets.len(), 4);
        // Right 5, up 3: up is negative on the screen.
        assert_eq!((packets[0].dx, packets[0].dy), (5, -3));
        assert_eq!(packets[0].buttons, Buttons::default());
        assert!(packets[1].buttons.left);
        // Both sign bits set: left 5, down 3.
        assert_eq!((packets[2].dx, packets[2].dy), (-5, 3));
        assert_eq!(packets[3].buttons, Buttons { right: true, middle: true, ..Buttons::NONE });
        assert!(!decoder.is_mid_packet());
    }

    #[test]
    fn extreme_movement_values() {
        let mut decoder = MouseDecoder::new(false);
        let packets = feed_all(&mut decoder, &[0x08, 255, 255, 0x38, 0x00, 0x01, 0x38, 0x01, 0x00]);
        assert_eq!((packets[0].dx, packets[0].dy), (255, -255));
        assert_eq!((packets[1].dx, packets[1].dy), (-256, 255));
        assert_eq!((packets[2].dx, packets[2].dy), (-255, 256));
    }

    #[test]
    fn four_byte_packets_carry_the_wheel() {
        let mut decoder = MouseDecoder::new(true);
        let packets = feed_all(&mut decoder, &[0x08, 0, 0, 0x01, 0x08, 0, 0, 0x0F, 0x08, 1, 1, 0x00, 0x08, 0, 0, 0xF8]);
        assert_eq!(packets.len(), 4);
        assert_eq!(packets[0].wheel, 1);
        assert_eq!(packets[1].wheel, -1);
        assert_eq!((packets[2].dx, packets[2].dy, packets[2].wheel), (1, -1, 0));
        // Only the low four bits count; the upper ones can hold extra buttons.
        assert_eq!(packets[3].wheel, -8);
    }

    #[test]
    fn movement_is_added_up() {
        let held = Buttons { left: true, ..Buttons::default() };
        for buttons in [Buttons::default(), held] {
            let step = |dx, dy| MousePacket { dx, dy, wheel: 0, buttons };
            let mut sum = step(3, -4);
            assert!(sum.add(&step(10, 1), buttons) && sum.add(&step(-1, 0), buttons));
            assert_eq!(sum, step(12, -3));
            // A pointer that has gone further than the numbers reach stops at
            // the edge of the screen in any case.
            assert!(sum.add(&step(i16::MAX, i16::MIN), buttons));
            assert_eq!(sum, step(i16::MAX, i16::MIN));
        }
    }

    #[test]
    fn a_button_counts_where_the_pointer_was() {
        let (up, down) = (Buttons::default(), Buttons { left: true, ..Buttons::default() });
        let step = |dx, buttons| MousePacket { dx, dy: 0, wheel: 0, buttons };
        // The button goes down, and the mouse moves on with it held; and the
        // same as it is let go.
        for (before, after) in [(up, down), (down, up)] {
            let mut report = step(0, after);
            assert!(!report.add(&step(100, after), before));
            assert_eq!(report, step(0, after));
            // Before the button changes the mouse has moved.
            let mut report = step(5, before);
            assert!(!report.add(&step(0, after), before));
            assert_eq!(report, step(5, before));
        }
        // Turns of the wheel are for what lies under the pointer.
        let turned = MousePacket { wheel: 1, ..step(0, up) };
        assert!(!step(1, up).add(&turned, up));
        assert!(!{ turned }.add(&step(1, up), up));
    }

    #[test]
    fn a_newer_place_takes_the_place_of_an_older_one() {
        let (up, down) = (Buttons::NONE, Buttons::from_bits(1));
        let at = |x, buttons| PointerPacket { x, y: 7, wheel: 0, buttons };
        for held in [up, down] {
            let mut report = at(100, held);
            assert!(report.follow(&at(60_000, held), held));
            assert_eq!(report, at(60_000, held));
        }
        // Where the pen came down is where the button counts, and where it was
        // when it was lifted.
        for (before, after) in [(up, down), (down, up)] {
            let mut report = at(100, after);
            assert!(!report.follow(&at(200, after), before));
            let mut report = at(100, before);
            assert!(!report.follow(&at(100, after), before));
            assert_eq!(report, at(100, before));
        }
        let turned = PointerPacket { wheel: -1, ..at(100, up) };
        assert!(!at(100, up).follow(&turned, up));
        assert!(!{ turned }.follow(&at(200, up), up));
    }

    #[test]
    fn a_pointer_in_an_emulator_is_where_the_hand_is() {
        for pixels in [1, 2, 640, 800, 1024, 1280, 1366, 1920, 2560, 3840, 7680] {
            assert_eq!(pixel_at(0, pixels), 0);
            assert_eq!(pixel_at(u16::MAX, pixels), pixels - 1);
            for pixel in 0..pixels {
                // What QEMU sends for that pixel, and what the reader of the
                // reports makes of it.
                let sent = pixel * 0x7FFF / pixels;
                let place = sent * 0xFFFF / 0x7FFF;
                assert_eq!(pixel_at(place as u16, pixels), pixel, "of {pixels}");
            }
        }
        // A screen that is not there.
        assert_eq!(pixel_at(u16::MAX, 0), 0);
    }

    #[test]
    fn the_pointer_goes_as_far_as_the_user_wants() {
        assert_eq!(Speed::default(), Speed::AS_IT_COMES);
        assert_eq!([0, 10, -5, 261, i64::MAX].map(Speed::new), [None; 5]);
        let speeds: Vec<Speed> = (1..=9).filter_map(Speed::new).collect();
        assert_eq!((speeds[0], speeds[8]), (Speed::SLOWEST, Speed::FASTEST));
        // In the middle it is what it always was, step by step.
        let mut travel = Travel::default();
        for (dx, dy) in [(1, -1), (0, 5), (-120, 7), (i16::MAX, i16::MIN), (-3, 0)] {
            assert_eq!(travel.go(dx, dy, Speed::AS_IT_COMES), (dx.into(), dy.into()));
            assert_eq!(travel, Travel::default());
        }
        // Every speed is faster than the one before.
        let far = speeds.iter().map(|&speed| Travel::default().go(100, -100, speed)).collect::<Vec<_>>();
        assert!(far.is_sorted_by(|one, other| one.0 < other.0 && one.1 > other.1), "{far:?}");
        assert_eq!((far[0], far[8]), ((25, -25), (400, -400)));
    }

    #[test]
    fn a_slow_hand_gets_there_too() {
        for speed in (1..=9).filter_map(Speed::new) {
            // Pixel by pixel as far as in one go, and back to where it was.
            let mut travel = Travel::default();
            let mut walk = |step: i16| {
                (0..100).map(|_| travel.go(step, -step, speed)).fold((0, 0), |sum, by| (sum.0 + by.0, sum.1 + by.1))
            };
            let there = walk(1);
            assert!((there.0 + there.1).abs() <= 1, "{speed:?}: {there:?}");
            assert_eq!(there.0, Travel::default().go(100, 0, speed).0);
            let back = walk(-1);
            assert_eq!((there.0 + back.0, there.1 + back.1), (0, 0), "{speed:?}");
        }
    }

    #[test]
    fn the_buttons_have_the_numbers_usb_gives_them() {
        assert_eq!(Buttons::from_bits(0), Buttons::NONE);
        assert_eq!(Buttons::NONE, Buttons::default());
        assert_eq!(Buttons::from_bits(0b0_0101), Buttons { left: true, middle: true, ..Buttons::NONE });
        assert_eq!(Buttons::from_bits(0b1_1010), Buttons { right: true, back: true, forward: true, ..Buttons::NONE });
        // More than five do nothing.
        assert_eq!(Buttons::from_bits(0b1110_0000), Buttons::NONE);
    }

    #[test]
    fn the_left_hand_has_its_first_finger_on_the_other_button() {
        for bits in 0..32 {
            let buttons = Buttons::from_bits(bits);
            let changed = buttons.for_left_hand();
            assert_eq!((changed.left, changed.right), (buttons.right, buttons.left));
            assert_eq!((changed.middle, changed.back, changed.forward), (buttons.middle, buttons.back, buttons.forward));
            assert_eq!(changed.for_left_hand(), buttons);
        }
    }

    #[test]
    fn a_button_that_goes_down_is_one_more_than_before() {
        for before in 0..32u8 {
            for now in 0..32u8 {
                let is_more = now & !before != 0;
                assert_eq!(Buttons::from_bits(now).goes_beyond(Buttons::from_bits(before)), is_more, "{before:05b} {now:05b}");
            }
        }
    }

    #[test]
    fn resynchronizes_on_the_sync_bit() {
        let mut decoder = MouseDecoder::new(false);
        // Two stray bytes without the sync bit, then a proper packet.
        assert_eq!(feed_all(&mut decoder, &[0x00, 0x04, 0x08, 2, 2]).len(), 1);
        // A partly received packet is dropped by a reset.
        assert!(decoder.feed(0x08).is_none());
        assert!(decoder.is_mid_packet());
        decoder.reset();
        assert!(feed_all(&mut decoder, &[0x09, 1, 1])[0].buttons.left);
    }

    #[test]
    fn overflowed_packets_are_dropped() {
        let mut decoder = MouseDecoder::new(false);
        assert!(feed_all(&mut decoder, &[0x48, 1, 1, 0x88, 1, 1]).is_empty());
        assert_eq!(feed_all(&mut decoder, &[0x08, 1, 1]).len(), 1);
    }
}
