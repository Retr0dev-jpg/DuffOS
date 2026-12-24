//! Intel's High Definition Audio, as far as it can be said without a device:
//! the registers of the controller, the words it is spoken to with, and what
//! the answers mean.
//!
//! There are two parts. The *controller* is a device on the PCI bus. It moves
//! sound between the memory and a wire, in streams that each have a number. The
//! *codecs* hang on the wire: chips that make a voltage out of the numbers, with
//! sockets, amplifiers and switches between them. There can be up to 15, each
//! with an address. A codec has no registers. It is asked and told everything
//! with *verbs*, words of 20 bits for one of its *nodes*, and answers each with
//! 32 bits. [`codec`](crate::codec) finds out what is in a codec.
//!
//! The names are those of the High Definition Audio Specification 1.0a: section
//! 3.3 for the registers, 7.3 for the verbs and what they answer.

/// The registers of the controller, by their distance from its first one.
pub mod reg {
    /// What the controller can do, 16 bits: [`Controller`](super::Controller).
    pub const GCAP: usize = 0x00;
    pub const VMIN: usize = 0x02;
    pub const VMAJ: usize = 0x03;
    /// 32 bits: [`GCTL_RUN`] and [`GCTL_UNSOLICITED`].
    pub const GCTL: usize = 0x08;
    /// Which codecs may wake the computer, 16 bits: one for each address.
    pub const WAKEEN: usize = 0x0C;
    /// Which codecs have reported since the reset, 16 bits: one for each
    /// address. Writing a one takes it back.
    pub const STATESTS: usize = 0x0E;
    /// `STATESTS`: all of the 15 there can be.
    pub const STATESTS_ALL: u16 = 0x7FFF;
    /// 32 bits: [`INT_ALL`], [`INT_CONTROLLER`] and one for each stream.
    pub const INTCTL: usize = 0x20;
    /// What an interrupt was for: the same bits. They go when their cause does.
    pub const INTSTS: usize = 0x24;
    /// A clock of 24 MHz, 32 bits.
    pub const WALCLK: usize = 0x30;

    /// The ring with the commands: where it is (two times 32 bits), where the
    /// last command is that was put in and the last that was sent (16 bits
    /// each), and three registers of 8 bits.
    pub const CORBLBASE: usize = 0x40;
    pub const CORBUBASE: usize = 0x44;
    pub const CORBWP: usize = 0x48;
    pub const CORBRP: usize = 0x4A;
    pub const CORBCTL: usize = 0x4C;
    pub const CORBSTS: usize = 0x4D;
    pub const CORBSIZE: usize = 0x4E;

    /// The ring with the answers, likewise. `RINTCNT` says after how many
    /// answers there is an interrupt.
    pub const RIRBLBASE: usize = 0x50;
    pub const RIRBUBASE: usize = 0x54;
    pub const RIRBWP: usize = 0x58;
    pub const RINTCNT: usize = 0x5A;
    pub const RIRBCTL: usize = 0x5C;
    pub const RIRBSTS: usize = 0x5D;
    pub const RIRBSIZE: usize = 0x5E;

    /// Where the controller writes down how far each stream is.
    pub const DPLBASE: usize = 0x70;
    pub const DPUBASE: usize = 0x74;

    /// The registers of the first stream. Every stream has
    /// [`STREAM_BYTES`] of them.
    pub const STREAMS: usize = 0x80;
    pub const STREAM_BYTES: usize = 0x20;

    /// `GCTL`: zero holds the controller and all codecs in reset.
    pub const GCTL_RUN: u32 = 1 << 0;
    /// `GCTL`: answers that nobody asked for are taken: a socket that says that
    /// something was put in.
    pub const GCTL_UNSOLICITED: u32 = 1 << 8;

    /// `INTCTL`: interrupts at all, and those for answers.
    pub const INT_ALL: u32 = 1 << 31;
    pub const INT_CONTROLLER: u32 = 1 << 30;

    /// `CORBCTL`: commands are fetched. `CORBRP`: the ring begins anew.
    pub const CORB_RUN: u8 = 1 << 1;
    pub const CORBRP_RESET: u16 = 1 << 15;

    /// `RIRBCTL`: an interrupt for answers, and answers are written at all.
    pub const RIRB_INTERRUPT: u8 = 1 << 0;
    pub const RIRB_RUN: u8 = 1 << 1;
    /// `RIRBWP`: the ring begins anew.
    pub const RIRBWP_RESET: u16 = 1 << 15;
    /// `RIRBSTS`: there are answers; there were more than fit. Writing a one
    /// takes them back.
    pub const RIRBSTS_ANSWERS: u8 = 1 << 0;
    pub const RIRBSTS_OVERRUN: u8 = 1 << 2;
}

/// The registers of one stream, by their distance from [`Controller::output`]
/// or [`Controller::input`].
pub mod stream {
    /// The lower 24 of these 32 bits, see below and [`number`].
    pub const CTL: usize = 0x00;
    /// 8 bits, the upper ones of the same 32.
    pub const STS: usize = 0x03;
    /// How many bytes of the buffer are through, 32 bits.
    pub const LPIB: usize = 0x04;
    /// How many bytes the buffer has, 32 bits.
    pub const CBL: usize = 0x08;
    /// The number of the last entry in the list of the pieces, 16 bits.
    pub const LVI: usize = 0x0C;
    pub const FIFOS: usize = 0x10;
    /// The form of the sound, 16 bits: [`format`](super::format).
    pub const FMT: usize = 0x12;
    /// Where the list of the pieces is, two times 32 bits.
    pub const BDPL: usize = 0x18;
    pub const BDPU: usize = 0x1C;

    /// `CTL`: the stream is held in reset; it runs; an interrupt after a piece
    /// that asks for it, after the memory was too slow, after a piece that
    /// could not be read.
    pub const CTL_RESET: u32 = 1 << 0;
    pub const CTL_RUN: u32 = 1 << 1;
    pub const CTL_ON_PIECE: u32 = 1 << 2;
    pub const CTL_ON_GAP: u32 = 1 << 3;
    pub const CTL_ON_ERROR: u32 = 1 << 4;
    /// `CTL`: a stream that can do both plays and does not record. After its
    /// reset this has to be said before anything else. The others have a fixed
    /// direction and do not look at it.
    pub const CTL_PLAYS: u32 = 1 << 19;

    /// `STS`: what of it has happened. Writing a one takes it back.
    pub const STS_PIECE: u8 = 1 << 2;
    pub const STS_GAP: u8 = 1 << 3;
    pub const STS_ERROR: u8 = 1 << 4;

    /// The number a stream has on the wire, for `CTL`: 1 to 15. A converter
    /// that was told the same number plays it.
    pub const fn number(number: u8) -> u32 {
        (number as u32 & 0xF) << 20
    }
}

/// What the controller has, by its register `GCAP`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Controller {
    pub inputs: u8,
    pub outputs: u8,
    /// Streams that can be used in either direction: [`stream::CTL_PLAYS`].
    pub either: u8,
    /// Whether it reaches memory above 4 GiB.
    pub is_wide: bool,
}

impl Controller {
    pub const fn new(gcap: u16) -> Self {
        Self {
            outputs: (gcap >> 12) as u8,
            inputs: (gcap >> 8 & 0xF) as u8,
            either: (gcap >> 3 & 0x1F) as u8,
            is_wide: gcap & 1 != 0,
        }
    }

    /// How many streams there are. In the registers, and in the bits of
    /// `INTCTL`, those for input come first, then those for output.
    pub const fn streams(self) -> u8 {
        self.inputs + self.outputs + self.either
    }

    /// The place of the first stream that can play, among all.
    pub const fn output(self) -> Option<u8> {
        if self.outputs + self.either > 0 { Some(self.inputs) } else { None }
    }

    /// The place of the first stream that can record.
    pub const fn input(self) -> Option<u8> {
        if self.inputs > 0 {
            Some(0)
        } else if self.either > 0 {
            Some(self.outputs)
        } else {
            None
        }
    }

    /// Where the registers of a stream begin.
    pub const fn registers_of(stream: u8) -> usize {
        reg::STREAMS + stream as usize * reg::STREAM_BYTES
    }
}

/// How many entries a ring for commands or answers can have, and what is
/// written into the lower bits of its register for that. By the register
/// `CORBSIZE` or `RIRBSIZE`, whose upper half says what is possible: the longest
/// there is. `None` if it says that nothing is, as a missing device does.
pub const fn ring(size: u8) -> Option<(u16, u8)> {
    if size == 0xFF {
        None
    } else if size & 0x40 != 0 {
        Some((256, 2))
    } else if size & 0x20 != 0 {
        Some((16, 1))
    } else if size & 0x10 != 0 {
        Some((2, 0))
    } else {
        None
    }
}

/// One entry of the list that says where the pieces of a buffer are. `address`
/// and `bytes` must be multiples of 128.
pub const fn piece(address: u64, bytes: u32, interrupts: bool) -> [u32; 4] {
    [address as u32, (address >> 32) as u32, bytes, interrupts as u32]
}

/// The most entries that list can have; it must have two.
pub const MOST_PIECES: usize = 256;

/// The rates a codec can name, in the order of their bits in [`Formats`]. Each
/// is made from one of two clocks, times one number and divided by another: from
/// 44,100 if it says so, and else from 48,000.
const RATES: [(u32, bool, u16, u16); 11] = [
    (8_000, false, 1, 6),
    (11_025, true, 1, 4),
    (16_000, false, 1, 3),
    (22_050, true, 1, 2),
    (32_000, false, 2, 3),
    (44_100, true, 1, 1),
    (48_000, false, 1, 1),
    (88_200, true, 2, 1),
    (96_000, false, 2, 1),
    (176_400, true, 4, 1),
    (192_000, false, 4, 1),
];

/// The lengths a sample can have, in the order of their numbers and bits. 20
/// and 24 bits lie in the upper part of 32.
const LENGTHS: [u8; 5] = [8, 16, 20, 24, 32];

/// The word that says which form a sound has, for a stream and for a
/// converter, which must be told the same. `None` if there is no word for it.
pub fn format(rate: u32, bits: u8, channels: u8) -> Option<u16> {
    let &(_, is_other_clock, times, divided) = RATES.iter().find(|entry| entry.0 == rate)?;
    let length = LENGTHS.iter().position(|&length| length == bits)? as u16;
    if !(1..=16).contains(&channels) {
        return None;
    }
    Some(u16::from(is_other_clock) << 14 | (times - 1) << 11 | (divided - 1) << 8 | length << 4 | u16::from(channels - 1))
}

/// The word for the sound of the system itself: [`format`] of its rate, with 16 bits for
/// left and right.
pub const SYSTEM_FORMAT: u16 = 0x0011;

/// Which rates and lengths a converter takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Formats(pub u32);

impl Formats {
    pub fn has_rate(self, rate: u32) -> bool {
        RATES.iter().position(|entry| entry.0 == rate).is_some_and(|bit| self.0 >> bit & 1 != 0)
    }

    pub fn has_bits(self, bits: u8) -> bool {
        LENGTHS.iter().position(|&length| length == bits).is_some_and(|bit| self.0 >> (16 + bit) & 1 != 0)
    }
}

/// The numbers of nodes are all below this one. The bit above them says that the
/// command names its node in another way, which this specification does not
/// have: nothing answers such a command.
pub const END_OF_NODES: u8 = 0x80;

/// A command for the ring: a verb for a node of a codec.
pub const fn command(codec: u8, node: u8, verb: u32) -> u32 {
    (codec as u32 & 0xF) << 28 | ((node & (END_OF_NODES - 1)) as u32) << 20 | verb & 0xF_FFFF
}

/// What a codec said, out of the two words the ring has for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answer {
    pub codec: u8,
    pub value: u32,
    /// Nobody asked. The number is the one the node was given with
    /// [`verb::report`].
    pub reported_by: Option<u8>,
}

impl Answer {
    pub const fn new(value: u32, from: u32) -> Self {
        Self {
            codec: (from & 0xF) as u8,
            value,
            reported_by: if from & 1 << 4 != 0 { Some((value >> 26) as u8) } else { None },
        }
    }
}

/// The verbs that are used, and what they answer.
pub mod verb {
    /// What can be asked with [`parameter`]. The numbers never change.
    pub const VENDOR: u8 = 0x00;
    pub const REVISION: u8 = 0x02;
    /// The nodes below this one: the first in bits 16 to 23, how many in the
    /// lower eight.
    pub const NODES: u8 = 0x04;
    /// What a group is for: [`SOUND`] or a modem.
    pub const FUNCTION: u8 = 0x05;
    pub const WIDGET: u8 = 0x09;
    /// [`Formats`](super::Formats).
    pub const FORMATS: u8 = 0x0A;
    pub const PIN: u8 = 0x0C;
    pub const AMPLIFIER_IN: u8 = 0x0D;
    /// How long the list of inputs is, in seven bits. The eighth says that its
    /// entries have 16 bits instead of 8.
    pub const INPUTS: u8 = 0x0E;
    pub const AMPLIFIER_OUT: u8 = 0x12;

    /// The answer to [`FUNCTION`] of a group for sound.
    pub const SOUND: u32 = 1;

    pub const fn parameter(which: u8) -> u32 {
        0xF_0000 | which as u32
    }

    /// The entries of the list of inputs from `first` on: four, or two long
    /// ones, the first in the lowest bits.
    pub const fn inputs(first: u8) -> u32 {
        0xF_0200 | first as u32
    }

    /// What the maker of the computer has wired to a pin.
    pub const CONFIGURATION: u32 = 0xF_1C00;
    /// Which computer it is: a number of its maker.
    pub const SUBSYSTEM: u32 = 0xF_2000;

    /// Which of its inputs a node takes.
    pub const fn select(input: u8) -> u32 {
        0x7_0100 | input as u32
    }

    /// Awake, or asleep as deeply as it can be and still be spoken to.
    pub const POWER_ON: u32 = 0x7_0500;
    pub const POWER_OFF: u32 = 0x7_0503;
    /// Answers with the state a node has in bits 4 to 7, zero when it is awake.
    pub const POWER: u32 = 0xF_0500;

    /// Which stream a converter plays, and the first of its channels it takes.
    /// Stream 0 is none.
    pub const fn stream(number: u8, channel: u8) -> u32 {
        0x7_0600 | (number as u32 & 0xF) << 4 | channel as u32 & 0xF
    }

    /// The form of the sound, for a converter: [`format`](super::format).
    pub const fn format(word: u16) -> u32 {
        0x2_0000 | word as u32
    }

    /// Sets an amplifier, for left and right. `input` is the number of the
    /// input it belongs to, `None` for the one at the output.
    pub const fn amplifier(input: Option<u8>, step: u8, is_muted: bool) -> u32 {
        let side = match input {
            Some(input) => 1 << 14 | (input as u32 & 0xF) << 8,
            None => 1 << 15,
        };
        0x3_0000 | side | 0b11 << 12 | (is_muted as u32) << 7 | step as u32 & 0x7F
    }

    /// What a pin does: [`PIN_OUT`] and its neighbours together.
    pub const fn pin(control: u8) -> u32 {
        0x7_0700 | control as u32
    }

    /// The amplifier for headphones, sound goes out, sound comes in. The lowest
    /// three bits are the voltage a microphone is fed with.
    pub const PIN_HEADPHONES: u8 = 1 << 7;
    pub const PIN_OUT: u8 = 1 << 6;
    pub const PIN_IN: u8 = 1 << 5;

    /// The pin (or whatever can do so) reports by itself when something
    /// changes, with a number between 0 and 63.
    pub const fn report(number: u8) -> u32 {
        0x7_0800 | 1 << 7 | number as u32 & 0x3F
    }

    /// Whether something is in the socket: see [`is_plugged`]. Some pins have
    /// to be told first to look: [`LOOK`](self::LOOK).
    pub const SENSE: u32 = 0xF_0900;
    pub const LOOK: u32 = 0x7_0900;

    pub const fn is_plugged(sense: u32) -> bool {
        sense >> 31 != 0
    }

    /// Switches the amplifier on that lies outside of the codec, between the
    /// pin and a loudspeaker.
    pub const POWER_AMPLIFIER_ON: u32 = 0x7_0C02;

    /// Everything in a group as after power came.
    pub const RESET: u32 = 0x7_FF00;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What QEMU's controller says of itself: four streams each way.
    #[test]
    fn what_a_controller_has() {
        let qemu = Controller::new(0x4401);
        assert_eq!(qemu, Controller { inputs: 4, outputs: 4, either: 0, is_wide: true });
        assert_eq!((qemu.streams(), qemu.output(), qemu.input()), (8, Some(4), Some(0)));
        assert_eq!(Controller::registers_of(4), 0x100);
        assert_eq!(Controller::registers_of(0) + stream::FMT, 0x92);
        // One stream that can do both; one each way, and three that can do both;
        // only one to play.
        for (gcap, streams, output, input) in
            [(0x0008, 1, Some(0), Some(0)), (0x1118, 5, Some(1), Some(0)), (0x1000, 1, Some(0), None), (0x2008, 3, Some(0), Some(2))]
        {
            let one = Controller::new(gcap);
            assert_eq!((one.streams(), one.output(), one.input()), (streams, output, input), "{gcap:04X}");
        }
        let none = Controller::new(0);
        assert_eq!((none.streams(), none.output(), none.input(), none.is_wide), (0, None, None, false));
        // Whatever a broken one says, the sum fits.
        assert_eq!(Controller::new(0xFFFF).streams(), 15 + 15 + 31);
    }

    #[test]
    fn rings_are_as_long_as_can_be() {
        assert_eq!(ring(0x42), Some((256, 2)));
        assert_eq!(ring(0x70), Some((256, 2)));
        assert_eq!(ring(0x20), Some((16, 1)));
        assert_eq!(ring(0x31), Some((16, 1)));
        assert_eq!(ring(0x10), Some((2, 0)));
        assert_eq!(ring(0x0F), None);
        assert_eq!(ring(0xFF), None);
    }

    #[test]
    fn pieces_of_a_buffer() {
        assert_eq!(piece(0x1_2345_6780, 1920, true), [0x2345_6780, 1, 1920, 1]);
        assert_eq!(piece(0x80, 128, false), [0x80, 0, 128, 0]);
    }

    #[test]
    fn words_for_the_form_of_a_sound() {
        assert_eq!(format(crate::RATE, 16, 2), Some(SYSTEM_FORMAT));
        assert_eq!(format(44_100, 16, 2), Some(0x4011));
        assert_eq!(format(192_000, 24, 2), Some(0x1831));
        assert_eq!(format(8_000, 8, 1), Some(0x0500));
        assert_eq!(format(32_000, 32, 16), Some(0x0A4F));
        assert_eq!(format(22_050, 20, 2), Some(0x4121));
        assert_eq!(format(48_001, 16, 2), None);
        assert_eq!(format(48_000, 17, 2), None);
        assert_eq!(format(48_000, 16, 0), None);
        assert_eq!(format(48_000, 16, 17), None);
        // Each word says its rate, if it is taken apart again.
        for (rate, ..) in RATES {
            let word = u32::from(format(rate, 16, 2).unwrap());
            let base = if word >> 14 & 1 != 0 { 44_100 } else { 48_000 };
            assert_eq!(base * ((word >> 11 & 7) + 1) / ((word >> 8 & 7) + 1), rate);
        }
    }

    #[test]
    fn what_a_converter_takes() {
        // QEMU's: 16 bits, and 16,000 to 96,000.
        let qemu = Formats(0x0002_01FC);
        assert!(qemu.has_bits(16) && !qemu.has_bits(8) && !qemu.has_bits(24) && !qemu.has_bits(17));
        let rates: Vec<u32> = RATES.iter().map(|entry| entry.0).filter(|&rate| qemu.has_rate(rate)).collect();
        assert_eq!(rates, [16_000, 22_050, 32_000, 44_100, 48_000, 88_200, 96_000]);
        assert!(!qemu.has_rate(0) && !Formats(u32::MAX).has_rate(47_999));
        assert!(Formats(1 << 20).has_bits(32) && !Formats(1 << 21).has_bits(32));
    }

    #[test]
    fn commands_and_answers() {
        assert_eq!(command(2, 0x14, verb::parameter(verb::PIN)), 0x214F_000C);
        // Bit 27 stays free, whatever is asked for.
        assert_eq!(command(0xFF, 0xFF, u32::MAX), 0xF7FF_FFFF);
        assert_eq!(Answer::new(0x1234, 0x3), Answer { codec: 3, value: 0x1234, reported_by: None });
        assert_eq!(Answer::new(0x0400_0000, 0x10), Answer { codec: 0, value: 0x0400_0000, reported_by: Some(1) });
        assert_eq!(Answer::new(u32::MAX, u32::MAX).reported_by, Some(63));
    }

    #[test]
    fn verbs() {
        assert_eq!(verb::parameter(verb::WIDGET), 0xF_0009);
        assert_eq!(verb::inputs(4), 0xF_0204);
        assert_eq!(verb::select(3), 0x7_0103);
        assert_eq!((verb::stream(1, 0), verb::stream(10, 5)), (0x7_0610, 0x7_06A5));
        assert_eq!(verb::format(0x4030), 0x2_4030);
        assert_eq!(verb::amplifier(None, 0x57, false), 0x3_B057);
        assert_eq!(verb::amplifier(Some(1), 0, true), 0x3_7180);
        assert_eq!(verb::pin(verb::PIN_OUT | verb::PIN_HEADPHONES), 0x7_07C0);
        assert_eq!((verb::report(4), verb::report(63)), (0x7_0884, 0x7_08BF));
        assert!(verb::is_plugged(0x8000_0000) && !verb::is_plugged(0x7FFF_FFFF));
    }
}
