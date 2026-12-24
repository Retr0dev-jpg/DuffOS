//! The proof that a catalogue is from somebody who may make one.

use duffos_pack::keys::Keyring;
use duffos_pack::sign::read_block;
use duffos_pack::{Kind, Maker, Sha256, Sum};

use crate::read::{MAX_BYTES, Refused};

/// The keys that count for a catalogue, and how a signature is checked: those of
/// this computer ([`Keyring`]), with the calculation of the packages.
pub trait Keys {
    /// Whether `block`, which is the file `catalogue.sig` as it came, has a good
    /// signature for the catalogue with this sum, made with a key that may sign
    /// catalogues. A signature for a package or for an update of the system does
    /// not count. The block comes from the network as everything does, and can be
    /// of any length and hold anything.
    fn vouch(&self, sum: &Sum, block: &[u8]) -> bool;
}

/// Every signature of the block has to be right, and one of them has to be of a key
/// that this computer knows and that may sign catalogues. The keys a user has
/// added may not.
impl Keys for Keyring {
    fn vouch(&self, sum: &Sum, block: &[u8]) -> bool {
        read_block(block)
            .is_ok_and(|signatures| matches!(self.maker(Kind::Catalogue, sum, &signatures), Ok(Maker::Known { .. })))
    }
}

/// The text of a catalogue whose signature was found good.
///
/// There is no other way to one than [`Signed::check`], and none to a
/// [`Catalogue`](crate::Catalogue) without one. So whoever forgets to look at the
/// signature has nothing to go on with:
///
/// ```compile_fail,E0451
/// let text = b"DuffOS catalogue 1\ndate = 2027-01-15\n".as_slice();
/// let signed = duffos_catalogue::Signed { text };
/// ```
/// ```compile_fail
/// let text = "DuffOS catalogue 1\ndate = 2027-01-15\n";
/// let catalogue = duffos_catalogue::Catalogue::read(text, None);
/// ```
#[derive(Debug)]
pub struct Signed<'a> {
    /// What the sum was made of, and not another copy of it.
    text: &'a [u8],
}

impl<'a> Signed<'a> {
    /// Holds `text`, the file `catalogue.txt`, against `block`, the file
    /// `catalogue.sig`.
    pub fn check(text: &'a [u8], block: &[u8], keys: &dyn Keys) -> Result<Self, Refused> {
        if text.len() > MAX_BYTES {
            return Err(Refused::TooLarge);
        }
        if !keys.vouch(&Sha256::of(text), block) {
            return Err(Refused::NotSigned);
        }
        Ok(Self { text })
    }

    pub(crate) fn text(&self) -> &'a [u8] {
        self.text
    }
}
