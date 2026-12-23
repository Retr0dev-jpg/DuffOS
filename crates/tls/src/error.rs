//! Why there is no encrypted connection, in words that stand behind the name
//! of the server.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_fetch::WireError;
use duffos_lang::{Day, Moment, Plain, Said, Say, Speaker, Word, say, t};
use duffos_net::time::Date;

/// Why a connection cannot be made, or cannot be gone on with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TlsError {
    /// What is underneath does not work, or somebody has asked to stop.
    Wire(WireError),
    /// The server does not show that it is the one who was called.
    Certificate(CertificateError),
    /// Nobody who is trusted has signed its certificate, and a file with this
    /// name was to say who else is trusted, but nothing can be made of it.
    PassedOver(String),
    /// The clock of this computer cannot be right, so nobody can say whether a
    /// certificate has run out.
    Clock(Seconds),
    /// The clock of this computer cannot be read.
    NoClock,
    /// The computer has no random numbers yet that nobody can guess.
    NoRandom,
    /// The two have no way of encrypting in common.
    NoCommonGround,
    /// What answers does not speak TLS.
    NotTls,
    /// The server ends it, and calls the reason this.
    Refused(String),
    /// The connection is over, and the server has not said that it is. Somebody
    /// may have cut off the end of what it sent.
    CutOff,
    /// The server does not keep to the rules, or somebody has changed what it
    /// said. This is what a programmer would want to know about it.
    Broken(String),
}

/// What is wrong with the certificate of a server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CertificateError {
    /// Nobody who is trusted has signed it, nor anybody whom one of them has
    /// signed for.
    NotTrusted,
    /// It is for others: these are some of them.
    WrongName { server: String, names: Vec<String> },
    /// It has run out.
    Expired { until: Seconds, now: Seconds },
    /// It is not to be believed yet.
    NotYet { from: Seconds, now: Seconds },
    /// Its own key, or that of somebody who has signed it, has so few bits
    /// that others may have found it out.
    ShortKey { bits: usize },
    /// The first one that the server sends is not its own.
    WrongOrder,
    /// It is not for a server.
    WrongPurpose,
    /// A signature is not one of the key it should be of.
    WrongSignature,
    /// It is no certificate at all, or a damaged one.
    Unreadable,
    /// There is something in it, or about those who have signed it, that rules
    /// it out for this.
    Unfit,
}

/// Seconds since the start of 1970, in universal time.
pub type Seconds = u64;

/// The names of others that are shown at the most.
const SHOWN: usize = 3;

/// The day of a moment. A year that cannot be written is shown as none.
fn day(seconds: Seconds) -> Day {
    let date = i64::try_from(seconds).ok().and_then(Date::from_seconds).unwrap_or_default();
    Day(Moment { year: date.year, month: date.month, day: date.day, hour: date.hour, minute: date.minute })
}

impl Say for CertificateError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            CertificateError::NotTrusted => {
                say!(to, "the certificate is not signed by anybody this computer trusts")
            }
            CertificateError::WrongName { server, names } if names.is_empty() => {
                say!(to, "the certificate is not for {server}", server = Plain(server))
            }
            CertificateError::WrongName { server, names } => {
                let mut some = names[..names.len().min(SHOWN)].join(", ");
                if names.len() > SHOWN {
                    some.push_str(", ...");
                }
                say!(to, "the certificate is for {names}, not for {server}", names = Plain(some), server = Plain(server))
            }
            CertificateError::Expired { until, now } => {
                say!(to, "the certificate was good until {until} (it is {now})", until = day(*until), now = day(*now))
            }
            CertificateError::NotYet { from, now } => {
                say!(to, "the certificate is not good before {from} (it is {now})", from = day(*from), now = day(*now))
            }
            CertificateError::ShortKey { bits } => {
                say!(to, "the certificate rests on a key of {bits} bits, which is too short to be safe", bits = Plain(bits))
            }
            CertificateError::WrongOrder => say!(to, "the server sends its certificates in the wrong order"),
            CertificateError::WrongPurpose => say!(to, "the certificate is not meant for a server"),
            CertificateError::WrongSignature => say!(to, "the signature under the certificate is not right"),
            CertificateError::Unreadable => say!(to, "the certificate of the server cannot be read"),
            CertificateError::Unfit => say!(to, "the certificate of the server cannot be used for this"),
        }
    }
}

impl Say for TlsError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            TlsError::Wire(error) => match error {
                WireError::Failed(words) => words.say(to),
                WireError::Offline(state) => Word(state.sentence()).say(to),
                WireError::Quiet => say!(to, "the server does not answer"),
                WireError::Stopped => say!(to, "stopped"),
                WireError::NoSecure => say!(to, "the connection to this address would not be encrypted"),
            },
            TlsError::Certificate(error) => error.say(to),
            TlsError::PassedOver(file) => say!(
                to,
                "the certificate is not signed by anybody this computer trusts; {file} holds no certificate it can use",
                file = Plain(file)
            ),
            TlsError::Clock(now) => say!(
                to,
                "the clock of this computer says {day}, and a certificate cannot be checked by it; set the clock",
                day = day(*now)
            ),
            TlsError::NoClock => {
                say!(to, "the clock of this computer cannot be read, and without it a certificate cannot be checked")
            }
            TlsError::NoRandom => {
                say!(to, "this computer has not collected enough randomness yet; move the mouse and try again")
            }
            TlsError::NoCommonGround => say!(to, "the server and this computer have no encryption in common"),
            TlsError::NotTls => say!(to, "what the server sent is not an encrypted connection"),
            TlsError::Refused(reason) => {
                say!(to, "the server refused the encrypted connection ({reason})", reason = Plain(reason))
            }
            TlsError::CutOff => Word(CUT_OFF).say(to),
            TlsError::Broken(what) => {
                say!(to, "the encrypted connection is damaged ({what})", what = Plain(what))
            }
        }
    }
}

/// What is said of a connection that breaks, encrypted or not.
const CUT_OFF: &str = t!("the connection was cut before the end");

impl fmt::Display for CertificateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

impl fmt::Display for TlsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// What asks for a connection makes no difference between one that encrypts
/// and one that does not.
impl From<TlsError> for WireError {
    fn from(error: TlsError) -> Self {
        match error {
            TlsError::Wire(error) => error,
            error => WireError::Failed(Said::of(&error)),
        }
    }
}

impl From<WireError> for TlsError {
    fn from(error: WireError) -> Self {
        TlsError::Wire(error)
    }
}

impl From<CertificateError> for TlsError {
    fn from(error: CertificateError) -> Self {
        TlsError::Certificate(error)
    }
}
