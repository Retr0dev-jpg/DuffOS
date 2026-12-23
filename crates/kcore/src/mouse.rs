//! PS/2 mouse: decoding of movement packets.
//!
//! A standard PS/2 mouse reports in packets of three bytes; a wheel mouse
//! ("IntelliMouse") that has been switched to its extended mode adds a
//! fourth byte with the wheel movement.
//!
//! Reports that nobody has looked at yet can be added up
//! ([`MousePacket::add`]), whatever mouse they come from.

/// The buttons that are held down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Buttons {
    pub left: bool,
    pub right: bool,
    pub middle: bool,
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
        assert_eq!(packets[3].buttons, Buttons { left: false, right: true, middle: true });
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
