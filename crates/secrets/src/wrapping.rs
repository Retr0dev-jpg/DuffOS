//! Wrapping one key with another: XChaCha20-Poly1305, over the key where it lies.

use chacha20poly1305::{AeadInOut, KeyInit, Tag, XChaCha20Poly1305, XNonce};

use crate::secret::{Secret, leaving_nothing};

/// The random bytes that go into a wrapped key. New ones each time.
pub(crate) const NONCE_BYTES: usize = 24;
/// The bytes that show that a wrapped key is whole.
pub(crate) const TAG_BYTES: usize = 16;

/// Wraps `key` with another key, and answers with the tag. That one also covers
/// `covered`, what is said about the key beside it: with another text there, the
/// key does not come out again.
pub(crate) fn wrap(with: &Secret<32>, nonce: [u8; NONCE_BYTES], covered: &[u8], key: &mut [u8]) -> Option<[u8; TAG_BYTES]> {
    let tag = leaving_nothing(|| {
        let cipher = XChaCha20Poly1305::new((&**with).into());
        cipher.encrypt_inout_detached(&XNonce::from(nonce), covered, key.into())
    });
    // It refuses nothing but a text of more than 256 GiB.
    tag.ok().map(Into::into)
}

/// Unwraps `key`. Answers whether that worked. It does not with another key around
/// it, or with anything else than what was there, and `key` stays as it is then.
pub(crate) fn unwrap(
    with: &Secret<32>,
    nonce: [u8; NONCE_BYTES],
    covered: &[u8],
    key: &mut [u8],
    tag: [u8; TAG_BYTES],
) -> bool {
    let opened = leaving_nothing(|| {
        let cipher = XChaCha20Poly1305::new((&**with).into());
        cipher.decrypt_inout_detached(&XNonce::from(nonce), covered, key.into(), &Tag::from(tag))
    });
    opened.is_ok()
}
