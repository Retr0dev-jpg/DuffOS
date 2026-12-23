//! What a certificate says about itself that `rustls` keeps to itself: whether
//! it belongs to somebody who may sign for others.

use rsa::pkcs8::ObjectIdentifier;
use rsa::pkcs8::der::asn1::AnyRef;
use rsa::pkcs8::der::{Decode, Reader, SliceReader, Tag, TagNumber};

/// The extension in which it stands (`basicConstraints`, RFC 5280, 4.2.1.9).
const CONSTRAINTS: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.5.29.19");

/// Whether whoever has this certificate may sign for others. One in which it
/// cannot be found does not say so, and then it is not so. The oldest form has
/// no place for it: such a one can be used for nothing else, a server cannot
/// show it, and whoever adds it means that.
pub(super) fn may_sign(certificate: &[u8]) -> bool {
    says_so(certificate).unwrap_or(false)
}

fn says_so(certificate: &[u8]) -> Option<bool> {
    // What is signed is the first of the three parts of a certificate.
    let signed = parts(AnyRef::from_der(certificate).ok()?).next()?;
    // The number of the form comes first, and is left out in the oldest one.
    if !is_numbered(&parts(signed).next()?, 0) {
        return Some(true);
    }
    let extensions = parts(parts(signed).find(|part| is_numbered(part, 3))?).next()?;
    // Each has a name, perhaps a word that it has to be heeded, and what it
    // says, which is packed once more.
    let of_constraints = |part: &AnyRef<'_>| {
        parts(*part).next().is_some_and(|name| name.decode_as::<ObjectIdentifier>() == Ok(CONSTRAINTS))
    };
    let packed = parts(parts(extensions).find(of_constraints)?).last()?;
    let first = parts(AnyRef::from_der(packed.value()).ok()?).next()?;
    first.decode_as::<bool>().ok()
}

/// What a thing that is made of others is made of. It ends where something
/// cannot be read.
fn parts(whole: AnyRef<'_>) -> impl Iterator<Item = AnyRef<'_>> {
    let mut reader = SliceReader::new(whole.value()).ok();
    core::iter::from_fn(move || {
        let reader = reader.as_mut().filter(|reader| !reader.is_finished())?;
        AnyRef::decode(reader).ok()
    })
}

/// Whether it is the part with this number, which parts have that can be left
/// out.
fn is_numbered(part: &AnyRef<'_>, number: u32) -> bool {
    matches!(part.header().tag(), Tag::ContextSpecific { number: known, .. } if known == TagNumber(number))
}

#[cfg(test)]
mod tests {
    use super::*;

    macro_rules! file {
        ($name:literal) => {
            &include_bytes!(concat!("../../../../tests/certificates/", $name, ".der"))[..]
        };
    }

    #[test]
    fn whoever_may_sign_says_so() {
        for signer in [file!("root"), file!("middle"), file!("stranger"), file!("selfmade"), file!("weak-middle")] {
            assert!(may_sign(signer));
            // One bit of what it says is enough: the extension is not there.
            let at = signer.windows(3).position(|bytes| bytes == [0x55, 0x1D, 0x13]).unwrap();
            let mut other = signer.to_vec();
            other[at + 2] ^= 0x40;
            assert!(!may_sign(&other));
        }
        for server in [file!("good"), file!("good-rsa4096"), file!("homemade"), file!("neighbour"), file!("client")] {
            assert!(!may_sign(server));
        }
        // The oldest form begins with a number where the others say which form
        // they have.
        assert!(may_sign(&[0x30, 5, 0x30, 3, 2, 1, 7]));
    }

    #[test]
    fn what_cannot_be_read_may_not_sign() {
        let root = file!("root");
        for length in 0..root.len() {
            assert!(!may_sign(&root[..length]), "{length} bytes");
        }
        assert!(!may_sign(b"-----BEGIN CERTIFICATE-----"));
    }
}
