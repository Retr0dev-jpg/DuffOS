//! Making signatures, on the build machine.

use alloc::vec::Vec;

use duffos_lang::t;
use ed25519_dalek::{Signer, SigningKey};

use super::check::message;
use super::{BLOCK_HEAD_BYTES, ENTRY_BYTES, Key, Kind, Signature, block, verify};
use crate::system::{self, Refusal};
use crate::{PackError, SIGNATURE, SIGNED_FORMAT, SUM_BYTES, Sha256, Sum, check_sum, from_memory, read_container, read_head};

/// The public half of a secret key.
pub fn public_key(secret: &[u8; 32]) -> Key {
    SigningKey::from_bytes(secret).verifying_key().to_bytes()
}

/// Signs something of this kind with this sum.
pub fn sign(secret: &[u8; 32], kind: Kind, sum: &Sum) -> Signature {
    let secret = SigningKey::from_bytes(secret);
    Signature { key: secret.verifying_key().to_bytes(), bytes: secret.sign(&message(kind, sum)).to_bytes() }
}

/// Signs a package: what comes back is the same package with one signature more.
/// Those that it has stay as they are, and if the key has signed it already,
/// nothing changes. A package that is damaged, or that has a wrong signature, is
/// not signed.
pub fn sign_package(package: &[u8], secret: &[u8; 32]) -> Result<Vec<u8>, PackError> {
    let signed = sign_container(SIGNATURE, Kind::Package, package, secret)?;
    // Read once more, the way the system will read it.
    read_head(signed.len() as u64, from_memory(&signed))?;
    Ok(signed)
}

/// The same for an update of the system.
pub fn sign_update(update: &[u8], secret: &[u8; 32]) -> Result<Vec<u8>, Refusal> {
    let signed = sign_container(system::SIGNATURE, Kind::System, update, secret)?;
    system::read_head(signed.len() as u64, from_memory(&signed))?;
    Ok(signed)
}

/// Signs a file that begins with `start`, as something of this kind.
fn sign_container(start: &[u8; 8], kind: Kind, package: &[u8], secret: &[u8; 32]) -> Result<Vec<u8>, PackError> {
    let mut read = from_memory(package);
    let head = read_container(start, package.len() as u64, &mut read)?;
    let mut room = alloc::vec![0; 64 * 1024];
    for file in &head.files {
        check_sum(file, &mut read, &mut room)?;
    }
    if !head.signatures.iter().all(|signature| verify(kind, &head.sum, signature)) {
        return Err(PackError::Signatures(t!("one of them is wrong")));
    }
    // The head goes from the start to its sum. Behind that come the signatures,
    // if there are some, and then the files up to the end.
    let mut signatures = head.signatures;
    let files = package.len() - head.bytes as usize;
    let block_bytes = if signatures.is_empty() { 0 } else { BLOCK_HEAD_BYTES + signatures.len() * ENTRY_BYTES };
    let mut signed = package[..files - block_bytes - SUM_BYTES].to_vec();
    signed[start.len()..][..4].copy_from_slice(&SIGNED_FORMAT.to_le_bytes());
    let sum = Sha256::of(&signed);
    let signature = sign(secret, kind, &sum);
    if !signatures.iter().any(|other| other.key == signature.key) {
        signatures.push(signature);
    }
    signed.extend_from_slice(&sum);
    signed.extend_from_slice(&block(&signatures));
    signed.extend_from_slice(&package[files..]);
    Ok(signed)
}
