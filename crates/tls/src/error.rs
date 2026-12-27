//! Why there is no encrypted connection, in words that stand behind the name
//! of the server.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_abi::TlsTrouble;
use duffos_abi::library::tls;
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
    /// The code that encrypts cannot be had, for this reason.
    NoLibrary(String),
    /// The code that encrypts is older than what uses it.
    OldLibrary,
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
    /// The same of whoever has signed for the server and is known on this computer
    /// by a certificate that somebody has put there.
    SignerExpired { until: Seconds, now: Seconds },
    SignerNotYet { from: Seconds, now: Seconds },
    /// Its own key, or that of somebody who has signed it, has so few bits
    /// that others may have found it out.
    ShortKey { bits: usize },
    /// The first one that the server sends is not its own.
    WrongOrder,
    /// It is not for a server.
    WrongPurpose,
    /// It is one of those who sign for others. Many a device at home makes such a
    /// one for itself.
    ForSigning,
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
/// So many of them are handed on. One more than is shown says that there are more.
const MOST_NAMES: usize = SHOWN + 1;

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
            CertificateError::SignerExpired { until, now } => say!(
                to,
                "the certificate on this computer that vouches for the server was good until {until} (it is {now})",
                until = day(*until),
                now = day(*now)
            ),
            CertificateError::SignerNotYet { from, now } => say!(
                to,
                "the certificate on this computer that vouches for the server is not good before {from} (it is {now})",
                from = day(*from),
                now = day(*now)
            ),
            CertificateError::ShortKey { bits } => {
                say!(to, "the certificate rests on a key of {bits} bits, which is too short to be safe", bits = Plain(bits))
            }
            CertificateError::WrongOrder => say!(to, "the server sends its certificates in the wrong order"),
            CertificateError::WrongPurpose => say!(to, "the certificate is not meant for a server"),
            CertificateError::ForSigning => {
                say!(to, "the server shows a certificate for signing others, and none for a server")
            }
            CertificateError::WrongSignature => say!(to, "the signature under the certificate is not right"),
            CertificateError::Unreadable => say!(to, "the certificate of the server cannot be read"),
            CertificateError::Unfit => say!(to, "the certificate of the server cannot be used for this"),
        }
    }
}

impl Say for TlsError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            TlsError::Wire(error) => error.say(to),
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
            TlsError::NoLibrary(why) => {
                say!(to, "the library tls of the system, which encrypts, cannot be used ({why})", why = Plain(why))
            }
            TlsError::OldLibrary => {
                say!(to, "the library tls of the system, which encrypts, is older than this program needs; update the system")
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

impl CertificateError {
    /// What the table of a library says in place of this.
    #[cfg(feature = "engine")]
    pub(crate) fn trouble(&self) -> TlsTrouble {
        let (code, numbers) = match *self {
            CertificateError::NotTrusted => (tls::TROUBLE_NOT_TRUSTED, [0, 0]),
            CertificateError::WrongName { .. } => (tls::TROUBLE_WRONG_NAME, [0, 0]),
            CertificateError::Expired { until, now } => (tls::TROUBLE_EXPIRED, [until, now]),
            CertificateError::NotYet { from, now } => (tls::TROUBLE_NOT_YET, [from, now]),
            CertificateError::SignerExpired { until, now } => (tls::TROUBLE_SIGNER_EXPIRED, [until, now]),
            CertificateError::SignerNotYet { from, now } => (tls::TROUBLE_SIGNER_NOT_YET, [from, now]),
            CertificateError::ShortKey { bits } => (tls::TROUBLE_SHORT_KEY, [bits as u64, 0]),
            CertificateError::WrongOrder => (tls::TROUBLE_WRONG_ORDER, [0, 0]),
            CertificateError::WrongPurpose => (tls::TROUBLE_WRONG_PURPOSE, [0, 0]),
            CertificateError::ForSigning => (tls::TROUBLE_FOR_SIGNING, [0, 0]),
            CertificateError::WrongSignature => (tls::TROUBLE_WRONG_SIGNATURE, [0, 0]),
            CertificateError::Unreadable => (tls::TROUBLE_UNREADABLE, [0, 0]),
            CertificateError::Unfit => (tls::TROUBLE_UNFIT, [0, 0]),
        };
        TlsTrouble { code, texts: 0, numbers }
    }

    /// What the table of a library has said, if it is about a certificate. The names that belong
    /// to [`CertificateError::WrongName`] are not there yet.
    pub(crate) fn from_trouble(trouble: &TlsTrouble) -> Option<Self> {
        let [first, second] = trouble.numbers;
        Some(match trouble.code {
            tls::TROUBLE_NOT_TRUSTED => CertificateError::NotTrusted,
            tls::TROUBLE_WRONG_NAME => CertificateError::WrongName { server: String::new(), names: Vec::new() },
            tls::TROUBLE_EXPIRED => CertificateError::Expired { until: first, now: second },
            tls::TROUBLE_NOT_YET => CertificateError::NotYet { from: first, now: second },
            tls::TROUBLE_SIGNER_EXPIRED => CertificateError::SignerExpired { until: first, now: second },
            tls::TROUBLE_SIGNER_NOT_YET => CertificateError::SignerNotYet { from: first, now: second },
            tls::TROUBLE_SHORT_KEY => CertificateError::ShortKey { bits: first as usize },
            tls::TROUBLE_WRONG_ORDER => CertificateError::WrongOrder,
            tls::TROUBLE_WRONG_PURPOSE => CertificateError::WrongPurpose,
            tls::TROUBLE_FOR_SIGNING => CertificateError::ForSigning,
            tls::TROUBLE_WRONG_SIGNATURE => CertificateError::WrongSignature,
            tls::TROUBLE_UNREADABLE => CertificateError::Unreadable,
            tls::TROUBLE_UNFIT => CertificateError::Unfit,
            _ => return None,
        })
    }
}

impl TlsError {
    /// What the table of a library says in place of this.
    #[cfg(feature = "engine")]
    pub(crate) fn trouble(&self) -> TlsTrouble {
        let (code, first) = match self {
            TlsError::Certificate(error) => {
                return TlsTrouble { texts: self.texts().len() as u32, ..error.trouble() };
            }
            TlsError::Clock(now) => (tls::TROUBLE_CLOCK, *now),
            TlsError::NoRandom => (tls::TROUBLE_NO_RANDOM, 0),
            TlsError::NoCommonGround => (tls::TROUBLE_NO_COMMON_GROUND, 0),
            TlsError::NotTls => (tls::TROUBLE_NOT_TLS, 0),
            TlsError::Refused(_) => (tls::TROUBLE_REFUSED, 0),
            TlsError::CutOff => (tls::TROUBLE_CUT_OFF, 0),
            // The others are about what lies outside of the library.
            TlsError::Broken(_)
            | TlsError::Wire(_)
            | TlsError::PassedOver(_)
            | TlsError::NoClock
            | TlsError::NoLibrary(_)
            | TlsError::OldLibrary => (tls::TROUBLE_BROKEN, 0),
        };
        TlsTrouble { code, texts: self.texts().len() as u32, numbers: [first, 0] }
    }

    /// The texts that belong to that.
    #[cfg(feature = "engine")]
    pub(crate) fn texts(&self) -> &[String] {
        match self {
            TlsError::Certificate(CertificateError::WrongName { names, .. }) => &names[..names.len().min(MOST_NAMES)],
            TlsError::Refused(text) | TlsError::Broken(text) => core::slice::from_ref(text),
            _ => &[],
        }
    }

    /// What the table of a library has said of a connection to `server`. `text` gives one of the
    /// texts, the first of which is number 1.
    pub(crate) fn from_trouble(trouble: &TlsTrouble, server: &str, text: impl Fn(u64) -> String) -> Self {
        if let Some(error) = CertificateError::from_trouble(trouble) {
            let error = match error {
                CertificateError::WrongName { .. } => {
                    let names = (1..=u64::from(trouble.texts).min(MOST_NAMES as u64)).map(text).collect();
                    CertificateError::WrongName { server: server.into(), names }
                }
                error => error,
            };
            return error.into();
        }
        match trouble.code {
            tls::TROUBLE_CLOCK => TlsError::Clock(trouble.numbers[0]),
            tls::TROUBLE_NO_RANDOM => TlsError::NoRandom,
            tls::TROUBLE_NO_COMMON_GROUND => TlsError::NoCommonGround,
            tls::TROUBLE_NOT_TLS => TlsError::NotTls,
            tls::TROUBLE_REFUSED => TlsError::Refused(text(1)),
            tls::TROUBLE_CUT_OFF => TlsError::CutOff,
            tls::TROUBLE_BROKEN => TlsError::Broken(text(1)),
            // A later library knows of more that can go wrong, and has a sentence for it.
            _ => TlsError::Broken(text(0)),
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

#[cfg(all(test, feature = "engine"))]
mod tests {
    use super::*;

    /// What arrives of an error on the other side of the table.
    fn carried(error: &TlsError) -> TlsError {
        TlsError::from_trouble(&error.trouble(), "files.lab", |which| match which.checked_sub(1) {
            None => alloc::string::ToString::to_string(error),
            Some(index) => error.texts()[index as usize].clone(),
        })
    }

    #[test]
    fn what_is_wrong_is_the_same_on_both_sides_of_the_table() {
        let names = |count| CertificateError::WrongName {
            server: "files.lab".into(),
            names: (0..count).map(|number| alloc::format!("{number}.lab")).collect(),
        };
        let certificates = [
            CertificateError::NotTrusted,
            names(0),
            names(1),
            names(4),
            CertificateError::Expired { until: 1, now: 2 },
            CertificateError::NotYet { from: 3, now: 2 },
            CertificateError::SignerExpired { until: 1, now: 2 },
            CertificateError::SignerNotYet { from: 3, now: 2 },
            CertificateError::ShortKey { bits: 1024 },
            CertificateError::WrongOrder,
            CertificateError::WrongPurpose,
            CertificateError::ForSigning,
            CertificateError::WrongSignature,
            CertificateError::Unreadable,
            CertificateError::Unfit,
        ];
        let others = [
            TlsError::Clock(12),
            TlsError::NoRandom,
            TlsError::NoCommonGround,
            TlsError::NotTls,
            TlsError::Refused("InternalError".into()),
            TlsError::CutOff,
            TlsError::Broken("a state nobody knows".into()),
        ];
        for error in certificates.into_iter().map(TlsError::Certificate).chain(others) {
            assert_eq!(carried(&error), error);
        }
        // There are more than are shown, and that is all that is said of them.
        let (many, few) = (TlsError::Certificate(names(500)), TlsError::Certificate(names(4)));
        assert_eq!(carried(&many), few);
        assert_eq!(alloc::format!("{many}"), alloc::format!("{few}"));
    }

    #[test]
    fn a_later_library_has_a_sentence_for_what_is_not_known_here() {
        let trouble = TlsTrouble { code: 1000, texts: 7, numbers: [1, 2] };
        let error = TlsError::from_trouble(&trouble, "files.lab", |which| alloc::format!("text {which}"));
        assert_eq!(error, TlsError::Broken("text 0".into()));
    }
}
