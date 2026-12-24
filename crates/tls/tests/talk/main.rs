//! Connections between the client of this crate and a server, in memory.
//!
//! The server is that of `rustls` with the cryptography of
//! `rustls-rustcrypto`, and shows the certificates of `tests/certificates`. It
//! is the one the lab of the scenarios has (`xtask/src/lab_tls.rs`).

mod foreign;
#[path = "../../../../xtask/src/lab_tls.rs"]
mod lab_tls;
mod line;
mod refused;
mod talking;
mod wire;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use duffos_tls::{Library, NoRandom, Random, Seconds, Session, TlsError, Trust};
use rustls::version::{TLS12, TLS13};
use rustls::{ServerConfig, SupportedProtocolVersion};

use lab_tls::Shown;
use line::Line;

/// 22 December 2026, 12:00: the time of the client in all the tests, whatever
/// the computer they run on says.
const NOW: Seconds = 1_797_940_800;
/// Who signs for the lab.
const ROOT: &[u8] = include_bytes!("../../../../tests/certificates/root.der");
const BOTH: &[&SupportedProtocolVersion] = &[&TLS13, &TLS12];

/// Numbers that look like chance and are the same in every run of a test.
#[derive(Clone, Copy, Debug)]
pub struct Dice;

impl Random for Dice {
    fn fill(bytes: &mut [u8]) -> Result<(), NoRandom> {
        static THROWN: AtomicU64 = AtomicU64::new(0);
        for byte in bytes {
            *byte = mixed(THROWN.fetch_add(1, Ordering::Relaxed)) as u8;
        }
        Ok(())
    }
}

/// A number that looks nothing like the next one (the end of SplitMix64).
pub fn mixed(number: u64) -> u64 {
    let number = number.wrapping_add(1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let number = (number ^ (number >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let number = (number ^ (number >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    number ^ (number >> 31)
}

/// Bytes that say where they are.
pub fn row(count: usize) -> Vec<u8> {
    (0..count).map(|at| (at * 31 + at / 251) as u8).collect()
}

/// Those whom a client in the lab trusts.
pub fn trust() -> Arc<Trust> {
    let mut trust = Trust::nobody(Library::built_in::<Dice>());
    trust.add(ROOT).unwrap();
    Arc::new(trust)
}

pub fn showing(name: &str, versions: &[&'static SupportedProtocolVersion]) -> ServerConfig {
    lab_tls::config(Shown::named(name).unwrap(), versions).unwrap()
}

pub fn connect(line: &mut Line, host: &str) -> Result<Session, TlsError> {
    Session::connect(line, host, &trust(), NOW, 10_000)
}

/// Everything that comes until the server says that it was all.
pub fn all(session: &mut Session, line: &mut Line) -> Result<Vec<u8>, TlsError> {
    let (mut all, mut buffer) = (Vec::new(), [0; 3000]);
    loop {
        match session.receive(line, &mut buffer, 100)? {
            0 => return Ok(all),
            count => all.extend_from_slice(&buffer[..count]),
        }
    }
}
