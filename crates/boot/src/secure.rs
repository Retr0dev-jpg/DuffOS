//! Whether the firmware starts only what is signed (Secure Boot).
//!
//! Two variables of the firmware say it, each a byte that is 0 or 1.
//! `SecureBoot` says whether signatures are asked for. `SetupMode` says that the
//! firmware has no key of an owner: anybody may put keys in, and until then
//! nothing is asked for.

use core::fmt;

/// How Secure Boot stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecureBoot {
    /// The firmware does not know it, or keeps silent about it.
    NotOffered,
    /// It is off, and the firmware waits for keys.
    SetupMode,
    Off,
    /// It is on. What runs has been signed by somebody the firmware trusts.
    On,
}

impl SecureBoot {
    /// What the two variables say; `None` for one that is not there or cannot
    /// be read.
    pub fn read(secure_boot: Option<&[u8]>, setup_mode: Option<&[u8]>) -> Self {
        match (secure_boot, setup_mode) {
            (None | Some([]), _) => SecureBoot::NotOffered,
            (Some([1, ..]), _) => SecureBoot::On,
            (Some(_), Some([1, ..])) => SecureBoot::SetupMode,
            (Some(_), _) => SecureBoot::Off,
        }
    }
}

/// What is said behind "Secure Boot is".
impl fmt::Display for SecureBoot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            SecureBoot::NotOffered => "not offered by this firmware",
            SecureBoot::SetupMode => "off, the firmware is in setup mode",
            SecureBoot::Off => "off",
            SecureBoot::On => "on; the signature of this kernel was accepted",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_two_variables_say_how_it_stands() {
        const NO: Option<&[u8]> = Some(&[0]);
        const YES: Option<&[u8]> = Some(&[1]);
        for (secure_boot, setup_mode, state) in [
            (None, None, SecureBoot::NotOffered),
            // Older firmware has the second one alone.
            (None, YES, SecureBoot::NotOffered),
            (Some(&[][..]), NO, SecureBoot::NotOffered),
            (NO, YES, SecureBoot::SetupMode),
            (NO, NO, SecureBoot::Off),
            (NO, None, SecureBoot::Off),
            (YES, NO, SecureBoot::On),
            (YES, None, SecureBoot::On),
        ] {
            assert_eq!(SecureBoot::read(secure_boot, setup_mode), state, "{secure_boot:?} {setup_mode:?}");
        }
    }

    #[test]
    fn it_is_said_in_a_sentence() {
        let line = |state: SecureBoot| format!("Secure Boot is {state}");
        assert_eq!(line(SecureBoot::Off), "Secure Boot is off");
        assert_eq!(line(SecureBoot::On), "Secure Boot is on; the signature of this kernel was accepted");
    }
}
