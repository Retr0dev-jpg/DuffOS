//! How fast a processor is to be: the words of the registers for it.
//!
//! The newer processors of Intel choose their speed by themselves, many times in a second
//! (HWP). What the system says is between which speeds they may, and what matters more to
//! it: that work is done soon, or that it costs little. That is one number for each
//! processor, and all that is done here is to work it out.
//!
//! Those of AMD, and older ones, are left as the firmware has set them up. Most of them
//! choose for themselves as well.

use crate::fpu::Answer;
use crate::settings::Pace;

/// Bit 0 switches the choice of the processor on. Only a restart takes that back.
pub const PM_ENABLE: u32 = 0x770;
/// Between which speeds it can choose.
pub const HWP_CAPABILITIES: u32 = 0x771;
/// Which changes of those it interrupts for.
pub const HWP_INTERRUPT: u32 = 0x773;
/// Between which it may choose, and how.
pub const HWP_REQUEST: u32 = 0x774;
/// What it chose by before it had a place for that in the request.
pub const ENERGY_BIAS: u32 = 0x1B0;

/// What a processor has for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hwp {
    /// The request says what matters more.
    has_preference: bool,
    /// It interrupts when its speeds change, unless it is told not to.
    pub interrupts: bool,
    /// There is a register of its own for what matters more.
    has_bias: bool,
}

impl Hwp {
    /// Asks a processor through `cpuid`, which is given the two numbers of a question. `None`
    /// if it does not choose its speed, or does not say so.
    pub fn of(cpuid: impl Fn(u32, u32) -> Answer) -> Option<Self> {
        if cpuid(0, 0).eax < 6 {
            return None;
        }
        let Answer { eax, ecx, .. } = cpuid(6, 0);
        (eax & 1 << 7 != 0).then_some(Self {
            has_preference: eax & 1 << 10 != 0,
            interrupts: eax & 1 << 8 != 0,
            has_bias: ecx & 1 << 3 != 0,
        })
    }

    /// The request for a pace, when the processor says that it has these `capabilities`:
    /// anything between its slowest and its fastest, as it likes. `None` if what it says
    /// makes no sense.
    pub fn request(&self, capabilities: u64, pace: Pace) -> Option<u64> {
        let [fastest, _, _, slowest, ..] = capabilities.to_le_bytes();
        if slowest == 0 || slowest > fastest {
            return None;
        }
        let preference = match pace {
            Pace::Saving => 0xC0,
            Pace::Balanced => 0x80,
            Pace::Fast => 0x00,
        };
        // The third byte would be a speed that it has to keep to.
        Some(u32::from_le_bytes([slowest, fastest, 0, if self.has_preference { preference } else { 0 }]).into())
    }

    /// The bias for a pace, for a processor whose request has no place for it.
    pub fn bias(&self, pace: Pace) -> Option<u64> {
        let bias = match pace {
            Pace::Saving => 15,
            Pace::Balanced => 6,
            Pace::Fast => 0,
        };
        (self.has_bias && !self.has_preference).then_some(bias)
    }
}

/// Why the processors save power although the user has chosen something else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The computer runs from a battery that is nearly empty.
    Battery,
    /// It is so hot that the firmware wants the processors to do less.
    Heat,
}

/// The pace for now, when the user has `chosen` one; and why it is another, if it is.
pub fn for_now(chosen: Pace, battery_is_low: bool, is_hot: bool) -> (Pace, Option<Why>) {
    let why = if is_hot {
        Some(Why::Heat)
    } else if battery_is_low {
        Some(Why::Battery)
    } else {
        None
    };
    match why {
        Some(why) if chosen != Pace::Saving => (Pace::Saving, Some(why)),
        _ => (chosen, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A processor that answers this to the question about its speed.
    fn processor(eax: u32, ecx: u32) -> Option<Hwp> {
        Hwp::of(|leaf, _| match leaf {
            0 => Answer { eax: 0x16, ..Answer::default() },
            6 => Answer { eax, ecx, ..Answer::default() },
            _ => Answer::default(),
        })
    }

    /// Fastest 39, always there 24, best use of the power 11, slowest 4.
    const CAPABILITIES: u64 = 0x040B_1827;

    #[test]
    fn who_does_not_say_so_does_not_have_it() {
        assert_eq!(processor(1 << 2, 1 << 3), None);
        assert_eq!(Hwp::of(|leaf, _| Answer { eax: if leaf == 0 { 5 } else { u32::MAX }, ..Answer::default() }), None);
        let whole = processor(1 << 7 | 1 << 8 | 1 << 10, 1 << 3).unwrap();
        assert!(whole.interrupts && whole.has_preference && whole.has_bias);
        let least = processor(1 << 7, 0).unwrap();
        assert!(!least.interrupts && !least.has_preference && !least.has_bias);
    }

    #[test]
    fn what_a_processor_is_asked_for() {
        let hwp = processor(1 << 7 | 1 << 10, 1 << 3).unwrap();
        let asked = Pace::ALL.map(|pace| hwp.request(CAPABILITIES, pace));
        assert_eq!(asked, [Some(0xC000_2704), Some(0x8000_2704), Some(0x0000_2704)]);
        // What the register for it says does not count then.
        assert_eq!(Pace::ALL.map(|pace| hwp.bias(pace)), [None; 3]);
    }

    #[test]
    fn one_without_a_preference_has_a_bias_or_nothing() {
        let with_bias = processor(1 << 7, 1 << 3).unwrap();
        assert_eq!(with_bias.request(CAPABILITIES, Pace::Saving), Some(0x2704));
        assert_eq!(Pace::ALL.map(|pace| with_bias.bias(pace)), [Some(15), Some(6), Some(0)]);
        assert_eq!(processor(1 << 7, 0).unwrap().bias(Pace::Saving), None);
    }

    #[test]
    fn a_processor_that_talks_nonsense_is_left_alone() {
        let hwp = processor(1 << 7 | 1 << 10, 0).unwrap();
        for nonsense in [0, 0x0000_1827, 0x280B_1827, 0x0400_0000] {
            assert_eq!(hwp.request(nonsense, Pace::Balanced), None, "{nonsense:#x}");
        }
        // One that has a single speed says so.
        assert_eq!(hwp.request(0x0A0A_0A0A, Pace::Fast), Some(0x0A0A));
    }

    #[test]
    fn a_low_battery_and_heat_come_before_what_the_user_has_chosen() {
        for chosen in Pace::ALL {
            assert_eq!(for_now(chosen, false, false), (chosen, None));
        }
        assert_eq!(for_now(Pace::Fast, true, false), (Pace::Saving, Some(Why::Battery)));
        assert_eq!(for_now(Pace::Balanced, false, true), (Pace::Saving, Some(Why::Heat)));
        assert_eq!(for_now(Pace::Balanced, true, true), (Pace::Saving, Some(Why::Heat)));
        // Who has chosen it anyway needs no reason.
        assert_eq!(for_now(Pace::Saving, true, true), (Pace::Saving, None));
    }
}
