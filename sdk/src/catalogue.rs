//! What there is for DuffOS on the network: the newest system, and the programs. (The
//! feature `catalogue`.)
//!
//! The registry has the address of a folder ([`updates::SOURCE`]). In it are the
//! catalogue, a text, and the signature of its maker; [`duffos_catalogue`] says what
//! stands in it, and what is held against it before a word of it is believed. [`fetch`]
//! brings it.
//!
//! ```ignore
//! let catalogue = catalogue::fetch(&mut || true)?;
//! let installed = catalogue::installed(&packages::installed());
//! for item in catalogue::resolve(&catalogue, &installed, &system::version(), "words")? {
//!     // to be fetched from catalogue::address(&item.program.file), and installed
//! }
//! ```
//!
//! The date of the newest catalogue that was seen is kept, and none that is older is
//! used: whoever is between this computer and the server could go on showing the one of
//! last year, whose signature is as right as it was then, to hide that something is
//! mended.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

pub use duffos_catalogue::{
    Catalogue, Download, Item, Program, Refused, SystemVersion, Trouble, Update, date_text, read_date, resolve, update_all,
};
use duffos_catalogue::{MAX_BYTES, Signed};
use duffos_lang::{Plain, Say, Speaker, say};
use duffos_net::http::Url;
use duffos_net::time::Date;
use duffos_pack::keys::Keyring;
use duffos_pack::sign::{Kind, MAX_BLOCK_BYTES};
use duffos_registry::{programs, updates};

use crate::packages::Installed;
use crate::registry::{self, Value};
use crate::system::{self, LogLevel};
use crate::web::{self, FetchError, Options};
use crate::{env, time};

/// What a catalogue begins with, whatever the version of its format.
const BEGINNING: &[u8] = b"DuffOS catalogue ";

/// Why there is no catalogue. The text is one or two whole sentences.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoCatalogue {
    /// The registry has no address of one.
    NoSource,
    /// This DuffOS has no key that a catalogue could be signed with.
    NoMaker,
    /// It, or its signature, could not be fetched.
    NotFetched(FetchError),
    /// This server answered with something else. The page that some networks show before
    /// they let anybody through is the usual reason.
    SomethingElse(String),
    /// It is not to be believed, or cannot be used.
    Refused(Refused),
}

impl Say for NoCatalogue {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            NoCatalogue::NoSource => say!(to, "There is no address yet from which new versions and programs can be fetched."),
            NoCatalogue::NoMaker => say!(to, "This DuffOS knows no maker of a catalogue yet, so it uses none."),
            NoCatalogue::NotFetched(why) => say!(to, "The catalogue could not be fetched: {why}.", why = why),
            NoCatalogue::SomethingElse(server) => say!(
                to,
                "{server} answered with something that is no catalogue. In a hotel, on a train or at school the network may want you to sign in first.",
                server = Plain(server)
            ),
            NoCatalogue::Refused(why) => why.say(to),
        }
    }
}

impl fmt::Display for NoCatalogue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

impl From<FetchError> for NoCatalogue {
    fn from(why: FetchError) -> Self {
        NoCatalogue::NotFetched(why)
    }
}

impl From<Refused> for NoCatalogue {
    fn from(why: Refused) -> Self {
        NoCatalogue::Refused(why)
    }
}

/// The address of the folder with the catalogue, if there is one.
pub fn source() -> Option<String> {
    let source = registry::read_text(updates::SOURCE)?;
    // Whoever has typed it may have put a blank beside it.
    Some(String::from(source.trim())).filter(|source| !source.is_empty())
}

/// The address of something that the catalogue has. `None` if there is no source any more.
pub fn address(file: &Download) -> Option<String> {
    source().map(|source| updates::address_of(&source, &file.path))
}

/// The name of the server in an address, as it is told to people.
pub fn server_of(address: &str) -> String {
    Url::parse(address).map_or_else(|_| String::from(address), |url| url.host)
}

/// Fetches the catalogue and looks at it. `goes_on` is asked many times a second whether
/// to go on; if not, the answer is that it was stopped. That a window is to be closed does not
/// stop it ([`Options::beside`]).
///
/// What comes back has the right signature and is no older than any that was here before.
/// That it was, and when, is kept, and is in the log.
pub fn fetch(goes_on: &mut dyn FnMut() -> bool) -> Result<Catalogue, NoCatalogue> {
    let fetched = read(goes_on);
    if let Err(why) = &fetched
        && !matches!(why, NoCatalogue::NotFetched(FetchError::Stopped))
    {
        let _ = system::write_log(LogLevel::Warn, &format!("Update — no catalogue: {why}"));
    }
    fetched
}

fn read(goes_on: &mut dyn FnMut() -> bool) -> Result<Catalogue, NoCatalogue> {
    let source = source().ok_or(NoCatalogue::NoSource)?;
    let keys = Keyring::of_the_system(env::is_test());
    if !keys.has_one_for(Kind::Catalogue) {
        return Err(NoCatalogue::NoMaker);
    }
    let mut bring = |file: &str, limit: usize| {
        let address = updates::address_of(&source, file);
        let options = Options { beside: true, ..Options::up_to(limit as u64) };
        web::to_memory(&address, &options, &mut |_| goes_on())
    };
    let (done, text) = bring(updates::CATALOGUE, MAX_BYTES)?;
    if !text.starts_with(BEGINNING) {
        return Err(NoCatalogue::SomethingElse(server_of(&done.url)));
    }
    let signatures = match bring(updates::SIGNATURES, MAX_BLOCK_BYTES) {
        Ok((_, signatures)) => signatures,
        // Where there is none, nobody has signed it; and what is so long is none.
        Err(FetchError::Server { trouble: web::Trouble::Status { status: 404, .. } | web::Trouble::TooLong(_), .. }) => {
            return Err(Refused::NotSigned.into());
        }
        Err(why) => return Err(why.into()),
    };
    let signed = Signed::check(&text, &signatures, &keys)?;
    let seen = registry::read_text(updates::LAST_CATALOGUE).and_then(|date| read_date(&date));
    let mut catalogue = Catalogue::read(&signed, seen)?;
    catalogue.leave_out(|id| programs::of_the_system(id).is_some());
    note(&catalogue);
    let (date, count) = (date_text(&catalogue.date), catalogue.programs().len());
    let programs = if count == 1 { "program" } else { "programs" };
    let _ = system::write_log(
        LogLevel::Info,
        &format!("Asked {} for the catalogue ({date}, {count} {programs})", server_of(&source)),
    );
    Ok(catalogue)
}

/// Keeps the date of a catalogue, and that it was there just now.
fn note(catalogue: &Catalogue) {
    let now = time::utc().and_then(|now| Date::from_seconds(now as i64));
    let kept = [(updates::LAST_CATALOGUE, Some(catalogue.date)), (updates::LAST_CHECK, now)];
    for (key, date) in kept {
        let Some(date) = date else { continue };
        if let Err(why) = registry::write(key, &Value::Text(date_text(&date))) {
            // The catalogue is as good without it.
            let _ = system::write_log(LogLevel::Warn, &format!("Update — {key} was not stored: {why}"));
        }
    }
}

/// When a catalogue was here last, in seconds of UTC since the start of 1970.
pub fn last_check() -> Option<u64> {
    let date = read_date(&registry::read_text(updates::LAST_CHECK)?)?;
    u64::try_from(date.to_seconds()?).ok()
}

/// What there is, the way [`resolve`] wants it: these programs that were installed, and those
/// of the system, which are of its version.
pub fn installed(programs: &[Installed]) -> Vec<(String, String)> {
    let runs = system::version();
    let own = programs::SYSTEM.iter().map(|own| (String::from(own.id), runs.clone()));
    programs.iter().map(|program| (program.id.clone(), program.version.clone())).chain(own).collect()
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::*;

    #[test]
    fn why_there_is_none_is_a_sentence() {
        let reasons = [
            NoCatalogue::NoSource,
            NoCatalogue::NoMaker,
            NoCatalogue::NotFetched(FetchError::Stopped),
            NoCatalogue::SomethingElse("updates.lab".into()),
            Refused::NotSigned.into(),
        ];
        for why in reasons {
            let words = why.to_string();
            assert!(words.ends_with('.') && words.starts_with(|first: char| first.is_uppercase() || first == 'u'), "{words}");
        }
    }

    #[test]
    fn the_server_is_what_people_know_it_by() {
        assert_eq!(server_of("https://updates.lab/duffos/"), "updates.lab");
        assert_eq!(server_of("nothing"), "nothing");
    }
}
