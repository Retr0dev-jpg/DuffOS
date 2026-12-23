//! What an 8125 is told besides what the others are: registers that only it
//! has, and settings without which it does not receive or send.
//!
//! **This is the part with the least behind it.** What most of these settings
//! mean is not known here. The numbers are the ones that Linux writes, and
//! OpenBSD writes nearly all of them, too. One has a meaning that is known and
//! matters: the adapter has a second form of transmit descriptors, twice as
//! long, which it must be told not to expect (`SHORT_DESCRIPTORS`).
//!
//! What both systems do besides, and what is not done here, is to tune the
//! part that drives the cable, with many numbers and a file of Realtek's that
//! is loaded into it. Linux goes on without the file. If an 8125 finds its
//! cable, but not at the speed it should or not for long, that is the first
//! place to look.

use super::Version;
use crate::adapter::MIN_FRAME;

/// Kinds of 8125 that are told different things.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The 8125A.
    First,
    /// The 8125B.
    Second,
    /// All that came later: 8125BP, CP and D.
    Later,
}

impl Kind {
    pub const fn of(version: Version) -> Self {
        match version.0 {
            0x600..=0x60F => Self::First,
            0x640..=0x64F => Self::Second,
            _ => Self::Later,
        }
    }

    /// Where the table ends that says how long interrupts are held back. It
    /// begins at [`reg::MODERATION`] and has 32 bits an entry.
    pub const fn moderation_end(self) -> usize {
        match self {
            Self::Second => 0xA80,
            Self::First | Self::Later => 0xB00,
        }
    }

    /// The least bytes a frame is sent with; a shorter one is filled up.
    ///
    /// Linux works around a fault of the first two kinds: a short datagram of
    /// UDP to port 319 or 320 can keep them from sending. These ports belong to
    /// a protocol that sets clocks, which the adapter knows, and there have to
    /// be so many bytes after the header of IP that a message of it could be
    /// there. Any program can send such a datagram. No frame is shorter here,
    /// whatever is in it, which spares the driver from looking.
    pub const fn shortest_frame(self) -> usize {
        /// The header of Ethernet, and the longer one of IPv4's and IPv6's.
        const HEADERS: usize = 14 + 40;
        /// What there has to be after them.
        const MESSAGE: usize = 47;
        match self {
            Self::First | Self::Second => HEADERS + MESSAGE,
            Self::Later => MIN_FRAME,
        }
    }

    /// The settings behind the window, in the order they are made in.
    pub fn settings(self) -> impl Iterator<Item = Setting> {
        let own = match self {
            Self::Second => [Setting(0xE614, 0x0700, 0x0200), Setting(0xE63E, 0x0C30, 0x0000)],
            Self::First | Self::Later => [Setting(0xE614, 0x0700, 0x0300), Setting(0xE63E, 0x0C30, 0x0020)],
        };
        BEFORE.into_iter().chain(own).chain(AFTER)
    }
}

/// The registers that only the 8125 has, or has elsewhere.
pub mod reg {
    /// How interrupts are told apart and held back (8 bits), and in the 8125B
    /// a second one for that (16 bits).
    pub const INTERRUPTS: usize = 0x34;
    pub const INTERRUPTS_MORE: usize = 0x7A;
    /// What may interrupt, and what has happened (32 bits each).
    pub const IMR: usize = 0x38;
    pub const ISR: usize = 0x3C;
    /// Two of the settings under the lock (8 bits each).
    pub const CONFIG1: usize = 0x52;
    pub const CONFIG3: usize = 0x54;
    /// "Look into the transmit ring" (16 bits).
    pub const TPPOLL: usize = 0x90;
    /// Whether what it does with the memory is at rest (16 bits), in all but
    /// the 8125A.
    pub const REST: usize = 0xE2;
    /// Nobody says what this one is (16 bits).
    pub const UNKNOWN: usize = 0x382;
    /// How long interrupts are held back.
    pub const MODERATION: usize = 0xA00;
    /// Something about the queues (16 bits).
    pub const QUEUES: usize = 0x1880;
    /// The address the adapter was made with, where nobody writes over it.
    pub const MADE_WITH: usize = 0x19E0;
    /// How frames are given out to several receive rings (32 bits), and to how
    /// many (16 bits). Zero: there is one.
    pub const SPREAD: usize = 0x4500;
    pub const RINGS: usize = 0x4800;
    /// How long nothing is sent before the cable is put to sleep, counted in
    /// bytes that could have been sent (16 bits).
    pub const DOZE_AFTER: usize = 0x6048;
    /// The registers end before this, as far as they are used.
    pub const END: usize = 0x7000;
}

/// What `UNKNOWN` is set to.
pub const UNKNOWN_VALUE: u16 = 0x221B;
/// Bits of `REST`: all of them, and it is.
pub const AT_REST: u16 = 0x0103;
/// `CONFIG1`: slow down when nothing happens.
pub const SLOW_DOWN: u8 = 1 << 4;
/// `CONFIG3`: be ready for the bus to be switched off.
pub const READY_FOR_OFF: u8 = 1 << 1;
/// `QUEUES`: what is cleared there.
pub const QUEUES_CLEARED: u16 = 3 << 4;
/// The bit of `TPPOLL` that sends one to the first ring.
pub const LOOK: u16 = 1 << 0;

/// A setting of 16 bits behind the window: where it is, the bits of it that
/// are cleared, and those that are set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Setting(pub u32, pub u16, pub u16);

/// How the memory for frames is divided, when the adapter is taken from the
/// firmware.
pub const DIVISION: [Setting; 3] = [
    Setting(0xC0AA, 0xFFFF, 0x07D0),
    Setting(0xC0A6, 0xFFFF, 0x0150),
    Setting(0xC01E, 0xFFFF, 0x5555),
];

/// Do not go into the deepest sleep the bus knows.
pub const STAY_AWAKE: Setting = Setting(0xE092, 0x00FF, 0x0000);
/// Expect transmit descriptors of 16 bytes and not of 32.
const SHORT_DESCRIPTORS: Setting = Setting(0xEB58, 0x0001, 0x0000);

const BEFORE: [Setting; 7] = [
    Setting(0xD40A, 0x0010, 0x0000),
    Setting(0xC140, 0xFFFF, 0xFFFF),
    Setting(0xC142, 0xFFFF, 0xFFFF),
    Setting(0xD3E2, 0x0FFF, 0x03A9),
    Setting(0xD3E4, 0x00FF, 0x0000),
    Setting(0xE860, 0x0000, 0x0080),
    SHORT_DESCRIPTORS,
];

const AFTER: [Setting; 13] = [
    Setting(0xC0B4, 0x0000, 0x000C),
    Setting(0xEB6A, 0x00FF, 0x0033),
    Setting(0xEB50, 0x03E0, 0x0040),
    Setting(0xE056, 0x00F0, 0x0000),
    Setting(0xE040, 0x1000, 0x0000),
    Setting(0xEA1C, 0x0007, 0x0001),
    Setting(0xE0C0, 0x4F0F, 0x4403),
    Setting(0xE052, 0x0080, 0x0068),
    Setting(0xD430, 0x0FFF, 0x047F),
    // The table of what may wake the computer is emptied: the bit goes up
    // and down.
    Setting(0xEB54, 0x0000, 0x0001),
    Setting(0xEB54, 0x0001, 0x0000),
    Setting(0xE098, 0xFFFF, 0xC302),
    // What may wake the bus.
    Setting(0xC0AC, 0x0000, 0x1F80),
];

/// The register behind the window that says whether the settings have been
/// taken over, and the bit of it that is clear when they have.
pub const BUSY: (u32, u16) = (0xE00E, 1 << 13);
