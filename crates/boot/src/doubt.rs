//! Whether a computer will start the kernel that is to take the place of the one it has
//! started.
//!
//! With Secure Boot the firmware decides that, at the next start, by the certificates it
//! knows. A system that runs cannot ask it. What can be known before is this: a kernel
//! that is signed with the key of the one that runs is taken, for that one was; and one
//! that nobody has signed is refused, unless somebody has told the firmware to take that
//! very file. Of every other key nothing is known, and no more than that is said.
//!
//! Nothing is lost if the firmware refuses it: the boot manager goes back to the kernel
//! before. But whoever takes an update is to know it before.

use alloc::string::String;
use core::fmt;

use duffos_lang::{Plain, Say, Speaker, say};

use crate::secure::SecureBoot;
use crate::signature::Signer;

/// Why the computer may not start a new kernel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Doubt {
    /// Secure Boot is on, and nobody has signed the kernel.
    Unsigned,
    /// Secure Boot is on, and it is not signed with the key of the kernel that runs, or it
    /// cannot be found out which that is. This is the name in the certificate, if that has
    /// one.
    UnknownKey(Option<String>),
}

impl Doubt {
    /// What is to be said of a kernel that `new` has signed, on a computer that runs one
    /// that `runs` has signed. `None` if there is no doubt.
    pub fn about(secure_boot: SecureBoot, runs: Option<&Signer>, new: Option<&Signer>) -> Option<Doubt> {
        if secure_boot != SecureBoot::On {
            return None;
        }
        let Some(new) = new else {
            return Some(Doubt::Unsigned);
        };
        let is_the_same = runs.is_some_and(|runs| runs.certificate == new.certificate);
        (!is_the_same).then(|| Doubt::UnknownKey(new.name.clone()))
    }

    /// Whether the computer will refuse the kernel, as far as anybody can say: somebody may
    /// have told the firmware to take this one file, by its sum.
    pub fn is_likely_refused(&self) -> bool {
        *self == Doubt::Unsigned
    }
}

impl Say for Doubt {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Doubt::Unsigned => say!(
                to,
                "Secure Boot is on, and this version is not signed for it: the computer will most likely refuse it at the next start, and go on with the one that runs now."
            ),
            Doubt::UnknownKey(Some(name)) => say!(
                to,
                "Secure Boot is on, and this version is signed with a key that this computer may not know (\"{name}\"). If it does not, it goes on with the one that runs now.",
                name = Plain(name)
            ),
            Doubt::UnknownKey(None) => say!(
                to,
                "Secure Boot is on, and this version is signed with a key that this computer may not know. If it does not, it goes on with the one that runs now."
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;
    use alloc::vec::Vec;

    use duffos_lang::Said;

    use super::*;

    fn signer(name: &str, certificate: u8) -> Signer {
        Signer { name: Some(name.into()), certificate: Vec::from([certificate; 4]) }
    }

    #[test]
    fn only_what_is_not_known_is_doubted() {
        let (runs, same, other) = (signer("Anna", 1), signer("Anna", 1), signer("Bruno", 2));
        let about = |new| Doubt::about(SecureBoot::On, Some(&runs), new);
        assert_eq!(about(Some(&same)), None);
        assert_eq!(about(Some(&other)), Some(Doubt::UnknownKey(Some("Bruno".into()))));
        assert_eq!(about(None), Some(Doubt::Unsigned));
        // The name proves nothing: whoever makes a certificate chooses it.
        assert_eq!(about(Some(&signer("Anna", 3))), Some(Doubt::UnknownKey(Some("Anna".into()))));
        // It cannot be found out who has signed the kernel that runs.
        assert_eq!(Doubt::about(SecureBoot::On, None, Some(&same)), Some(Doubt::UnknownKey(Some("Anna".into()))));
        for off in [SecureBoot::Off, SecureBoot::SetupMode, SecureBoot::NotOffered] {
            assert_eq!(Doubt::about(off, None, None), None, "{off:?}");
            assert_eq!(Doubt::about(off, Some(&runs), Some(&other)), None, "{off:?}");
        }
    }

    #[test]
    fn it_says_what_is_known_and_no_more() {
        let said = |doubt: &Doubt| Said::of(doubt).to_string();
        assert!(Doubt::Unsigned.is_likely_refused());
        assert!(said(&Doubt::Unsigned).contains("will most likely refuse it"));
        for doubt in [Doubt::UnknownKey(Some("Bruno".into())), Doubt::UnknownKey(None)] {
            assert!(!doubt.is_likely_refused());
            assert!(said(&doubt).contains("a key that this computer may not know"));
        }
        assert!(said(&Doubt::UnknownKey(Some("Bruno".into()))).contains("(\"Bruno\")"));
    }
}
