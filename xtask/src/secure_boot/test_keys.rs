//! The keys of the scenarios, which everybody has, and what is signed with them.
//!
//! They are in `tests/secure-boot`; `make.sh` there says how they were made. The firmware
//! of a machine with `option secure-boot` knows the certificate of the first one (see
//! `qemu/variables.rs`) and has never heard of the second.

use duffos_boot::signature::{About, Parts};

use crate::Result;

use super::Signer;

/// A file of `tests/secure-boot`.
macro_rules! file {
    ($name:literal) => {
        include_bytes!(concat!("../../../tests/secure-boot/", $name))
    };
}

/// The certificate that the firmware of the scenarios knows.
pub const TEST_CERTIFICATE: &[u8] = file!("test.cer");
const TEST_KEY: &[u8] = file!("test.key.der");
const TEST_NAME: &str = "DuffOS TEST KEY, everybody has it";
/// And one that it does not know.
const ANOTHER_CERTIFICATE: &[u8] = file!("another.cer");
const ANOTHER_KEY: &[u8] = file!("another.key.der");
const ANOTHER_NAME: &str = "Another TEST KEY, everybody has it";

/// Whether everybody has the key to this certificate. It is asked by the key: anybody can
/// make another certificate for the same one, with a name that does not warn of it.
pub(super) fn is_public(certificate: &[u8]) -> bool {
    let key = |certificate| About::read(certificate).map(|about| about.key);
    [TEST_CERTIFICATE, ANOTHER_CERTIFICATE].into_iter().any(|public| key(public) == key(certificate))
}

/// Who has signed what the machine of a scenario starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Signature {
    Nobody,
    /// Somebody the firmware knows.
    Test,
    /// Somebody it does not know.
    Another,
    /// Somebody it knows, and one byte has changed since.
    Damaged,
}

impl Signature {
    /// The name that a script and the files of the runner use for it.
    pub fn name(self) -> &'static str {
        match self {
            Signature::Nobody => "none",
            Signature::Test => "test",
            Signature::Another => "another",
            Signature::Damaged => "damaged",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        let all = [Signature::Nobody, Signature::Test, Signature::Another, Signature::Damaged];
        all.into_iter().find(|signature| signature.name() == name)
    }

    /// The certificate that goes along.
    pub fn certificate(self) -> Option<&'static [u8]> {
        match self {
            Signature::Nobody => None,
            Signature::Test | Signature::Damaged => Some(TEST_CERTIFICATE),
            Signature::Another => Some(ANOTHER_CERTIFICATE),
        }
    }

    /// The name in it.
    pub fn owner(self) -> Option<&'static str> {
        self.certificate().map(|certificate| if certificate == TEST_CERTIFICATE { TEST_NAME } else { ANOTHER_NAME })
    }

    /// Makes of a program that nobody has signed one that is signed like this.
    pub fn apply(self, program: &[u8]) -> Result<Vec<u8>> {
        let (key, certificate) = match self {
            Signature::Nobody => return Ok(program.into()),
            Signature::Test | Signature::Damaged => (TEST_KEY, TEST_CERTIFICATE),
            Signature::Another => (ANOTHER_KEY, ANOTHER_CERTIFICATE),
        };
        let mut signed = Signer::new(key, certificate)?.sign(program)?;
        if self == Signature::Damaged {
            let parts = Parts::of(&signed).ok_or("it is not a program for the firmware")?;
            let code = parts.sections.first().ok_or("the program has no code")?;
            signed[code.start + code.len() / 2] ^= 1;
        }
        Ok(signed)
    }
}
