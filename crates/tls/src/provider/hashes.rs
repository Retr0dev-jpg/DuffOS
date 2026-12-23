//! Sums over what was said (SHA-256 and SHA-384), and sums that only somebody
//! with a key can make (HMAC).

use alloc::boxed::Box;
use core::marker::PhantomData;

use hmac::{EagerHash, KeyInit, Mac};
use rustls::crypto::hash::{Context, Hash, HashAlgorithm, Output};
use rustls::crypto::hmac::{Hmac, Key, Tag};
use sha2::digest::{Digest, OutputSizeUser};
use sha2::{Sha256, Sha384};

pub(super) const SHA256: Sum<Sha256> = Sum(PhantomData);
pub(super) const SHA384: Sum<Sha384> = Sum(PhantomData);

/// One of the sums.
pub(super) struct Sum<D>(PhantomData<D>);

/// What `rustls` calls it.
trait Named {
    const NAME: HashAlgorithm;
}

impl Named for Sha256 {
    const NAME: HashAlgorithm = HashAlgorithm::SHA256;
}

impl Named for Sha384 {
    const NAME: HashAlgorithm = HashAlgorithm::SHA384;
}

impl<D: Digest + Named + Clone + Send + Sync + 'static> Hash for Sum<D> {
    fn start(&self) -> Box<dyn Context> {
        Box::new(Running(D::new()))
    }

    fn hash(&self, data: &[u8]) -> Output {
        Output::new(&D::digest(data))
    }

    fn output_len(&self) -> usize {
        <D as Digest>::output_size()
    }

    fn algorithm(&self) -> HashAlgorithm {
        D::NAME
    }
}

/// A sum that is not finished.
struct Running<D>(D);

impl<D: Digest + Clone + Send + Sync + 'static> Context for Running<D> {
    fn fork_finish(&self) -> Output {
        Output::new(&self.0.clone().finalize())
    }

    fn fork(&self) -> Box<dyn Context> {
        Box::new(Running(self.0.clone()))
    }

    fn finish(self: Box<Self>) -> Output {
        Output::new(&self.0.finalize())
    }

    fn update(&mut self, data: &[u8]) {
        self.0.update(data);
    }
}

impl<D: EagerHash + Digest + Send + Sync + 'static> Hmac for Sum<D>
where
    hmac::Hmac<D>: Clone + Send + Sync,
{
    fn with_key(&self, key: &[u8]) -> Box<dyn Key> {
        // A key of any length is one: a long one is summed up first.
        Box::new(Keyed(<hmac::Hmac<D> as KeyInit>::new_from_slice(key).expect("a key of any length")))
    }

    fn hash_output_len(&self) -> usize {
        <D as Digest>::output_size()
    }
}

/// A sum that a key has gone into, and nothing else yet.
struct Keyed<D: EagerHash>(hmac::Hmac<D>);

impl<D: EagerHash> Key for Keyed<D>
where
    hmac::Hmac<D>: Clone + Send + Sync,
{
    fn sign_concat(&self, first: &[u8], middle: &[&[u8]], last: &[u8]) -> Tag {
        let mut sum = self.0.clone();
        sum.update(first);
        for part in middle {
            sum.update(part);
        }
        sum.update(last);
        Tag::new(&sum.finalize().into_bytes())
    }

    fn tag_len(&self) -> usize {
        <hmac::Hmac<D> as OutputSizeUser>::output_size()
    }
}
