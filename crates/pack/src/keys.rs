//! Whose signatures count on this computer.
//!
//! There are two lists. One is part of the system: the keys of DuffOS itself
//! ([`OF_DUFFOS`]), which count for packages, for updates of the system and for
//! the catalogue, and those of its tests ([`OF_TESTS`]), which only a test build
//! believes. The other one is made by the user, who tells the Installer to trust
//! a maker: a folder ([`FOLDER`]) with a file for each key.
//!
//! ```text
//! DuffOS key 1
//! name = Anna's programs
//! key = ed25519 9c1f...            (64 digits)
//! use = packages
//! ```
//!
//! A key from there counts for packages and nothing else. The file is called by the
//! fingerprint of the key in it, `7f3a91c204de55b0.txt`. One that says anything
//! else than this, or has another name than its key, is not believed at all:
//! every line of it may be the one that matters.
//!
//! # The keys of DuffOS
//!
//! The owner of the project has made the one in [`OF_DUFFOS`] on a computer of their
//! own with `cargo xtask keygen`, which prints the line that belongs here. Only that
//! owner has its secret half. A spare one with the same name, which is kept elsewhere,
//! is still to come: any version that is signed with this one can bring it. If the
//! list is empty, no update of the system and no catalogue is taken by any but a test
//! build.
//!
//! # Without cryptography
//!
//! The kernel has none, and checks no signature. But it knows the key with which the
//! package of an installed program was signed, because the Installer has checked it and
//! written it into the registry, and it says whose that is when it asks the user something
//! about the program ([`holder_of`]). So reading the keys needs no feature, and only what
//! checks a signature is behind `signatures`.
//!
//! If the main one is lost or stolen, an update that is signed with the spare brings a
//! new list. The old key stays in it, for nothing (`kinds: &[]`). What it signs counts
//! for no more than what somebody unknown signs, and the programs that were installed
//! with it are not orphans: the registry names it as theirs, and only through its name
//! here can the other keys of the same maker replace them.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_lang::t;

#[cfg(any(test, feature = "signatures"))]
use crate::Sum;
use crate::sign::{Key, Kind, Maker, fingerprint, key_text, read_key};
#[cfg(any(test, feature = "signatures"))]
use crate::sign::{Signature, is_key, verify};

/// Where the keys are that the user trusts.
pub const FOLDER: &str = "/System/Keys";
/// The ending of the name of a file there, with the dot.
const FILE_ENDING: &str = ".txt";
/// The first line of such a file.
const FIRST_LINE: &str = "DuffOS key 1";
/// The bytes of the longest file that is read there.
pub const MAX_FILE_BYTES: usize = 1024;
/// The characters of the longest name of a maker: the Installer has room for so
/// many beside the fingerprint of the key.
pub const MAX_MAKER_NAME: usize = 24;

/// A key that the system comes with.
#[derive(Debug)]
pub struct Trusted {
    /// Whose it is. Two keys with the same name are the same maker's.
    pub name: &'static str,
    pub key: Key,
    /// What it may sign. Nothing, if it is no longer used.
    pub kinds: &'static [Kind],
}

/// The keys of DuffOS. There is one so far: see the head of this file.
pub static OF_DUFFOS: &[Trusted] = &[Trusted {
    name: "DuffOS",
    key: hex("ba9a1492c9fc62e8ccb3b49aa78f0646d36f6282b68039f2a35381c374f916e3"),
    kinds: &[Kind::Package, Kind::System, Kind::Catalogue],
}];

/// The key of the tests. Its secret half lies in the repository
/// (`tests/keys/test-maker.key`) for everybody to read, so it proves nothing: only
/// a test build takes it for a key.
pub static OF_TESTS: &[Trusted] = &[Trusted {
    name: "Test maker",
    key: hex("ca6a907de5d792922902cf1b19d45ef227caaacc713f999d5f25326ad39c22a0"),
    kinds: &[Kind::Package, Kind::System, Kind::Catalogue],
}];

/// A key from its 64 digits, for the lists above. A wrong one does not compile.
const fn hex(digits: &str) -> Key {
    const fn digit(sign: u8) -> u8 {
        match sign {
            b'0'..=b'9' => sign - b'0',
            b'a'..=b'f' => sign - b'a' + 10,
            _ => panic!("a key is written with the digits 0 to 9 and a to f"),
        }
    }
    let digits = digits.as_bytes();
    assert!(digits.len() == 64, "a key has 64 digits");
    let mut key = [0; 32];
    let mut index = 0;
    while index < key.len() {
        key[index] = digit(digits[2 * index]) << 4 | digit(digits[2 * index + 1]);
        index += 1;
    }
    key
}

/// A key this computer has a name for.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Known {
    name: String,
    key: Key,
    kinds: Vec<Kind>,
    /// It comes from the user's folder.
    added: bool,
}

/// One of the signatures is not one: what is signed was changed afterwards, or
/// the signature was.
#[cfg(any(test, feature = "signatures"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WrongSignature;

/// The keys that count on this computer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Keyring {
    known: Vec<Known>,
}

impl Keyring {
    /// The keys that the system comes with. `is_test` says that it is a test
    /// build, which believes the key of the tests as well.
    pub fn of_the_system(is_test: bool) -> Self {
        let tests = if is_test { OF_TESTS } else { &[] };
        Self::of(OF_DUFFOS.iter().chain(tests))
    }

    fn of<'a>(trusted: impl Iterator<Item = &'a Trusted>) -> Self {
        let known = trusted.map(|trusted| Known {
            name: String::from(trusted.name),
            key: trusted.key,
            kinds: trusted.kinds.to_vec(),
            added: false,
        });
        Self { known: known.collect() }
    }

    /// Takes in a key that the user trusts: the file `file` of [`FOLDER`], which
    /// holds `text`. The error says why it is not believed.
    pub fn add(&mut self, file: &str, text: &str) -> Result<(), &'static str> {
        let (name, key) = read_file(text)?;
        if !file.eq_ignore_ascii_case(&file_name(&key)) {
            return Err("the file is not named after the key in it");
        }
        // What the system says of its own keys stands.
        if self.known.iter().any(|known| known.key == key) {
            return Err("the system has a name for this key already");
        }
        self.known.push(Known { name, key, kinds: alloc::vec![Kind::Package], added: true });
        Ok(())
    }

    /// Who the holder of a key is, for something of this kind.
    pub fn holder(&self, kind: Kind, key: &Key) -> Maker {
        match self.known.iter().find(|known| known.key == *key && known.kinds.contains(&kind)) {
            Some(Known { name, added, .. }) => Maker::Known { name: name.clone(), key: *key, added: *added },
            None => Maker::Unknown { key: *key },
        }
    }

    /// Whether there is any key that counts for something of this kind.
    pub fn has_one_for(&self, kind: Kind) -> bool {
        self.known.iter().any(|known| known.kinds.contains(&kind))
    }

    /// Who has signed something of this kind, of which `sum` is the sum. Every
    /// signature has to be right, also those of makers nobody here has heard of.
    /// Of several makers it is the first one with a name.
    #[cfg(any(test, feature = "signatures"))]
    pub fn maker(&self, kind: Kind, sum: &Sum, signatures: &[Signature]) -> Result<Maker, WrongSignature> {
        if !signatures.iter().all(|signature| verify(kind, sum, signature)) {
            return Err(WrongSignature);
        }
        let mut makers = signatures.iter().map(|signature| self.holder(kind, &signature.key));
        let first = makers.next().unwrap_or(Maker::Nobody);
        Ok(match first {
            Maker::Unknown { .. } => makers.find(|maker| matches!(maker, Maker::Known { .. })).unwrap_or(first),
            _ => first,
        })
    }

    /// Whether something that is signed like this comes from the holder of `old`,
    /// and if so, who that is: the key itself has signed, or another one that the
    /// system has for the same maker, as the spare key of DuffOS is. The names a
    /// user has given make no two keys the same. A key of the system that is not for
    /// this has its name, and what it signs itself opens nothing: it may be one that was
    /// stolen.
    ///
    /// The signatures have been found right before ([`Self::maker`]).
    #[cfg(any(test, feature = "signatures"))]
    pub(crate) fn same_maker(&self, kind: Kind, old: &Key, signatures: &[Signature]) -> Option<Maker> {
        let known = self.known.iter().find(|known| known.key == *old);
        let counts = known.is_none_or(|known| known.kinds.contains(&kind));
        if counts && signatures.iter().any(|signature| signature.key == *old) {
            return Some(self.holder(kind, old));
        }
        let Known { name: wanted, added: false, .. } = known? else {
            return None;
        };
        signatures
            .iter()
            .map(|signature| self.holder(kind, &signature.key))
            .find(|maker| matches!(maker, Maker::Known { name, added: false, .. } if name == wanted))
    }
}

/// Who the holder of `key` is, with which the package of a program was signed that is
/// installed: whoever installed it has checked the signature. `is_test` says that it is a test
/// build. `read` answers the text of the file with this name in [`FOLDER`], if there is one.
pub fn holder_of(key: &Key, is_test: bool, read: impl FnOnce(&str) -> Option<String>) -> Maker {
    let mut keys = Keyring::of_the_system(is_test);
    let file = file_name(key);
    // A file that is not believed says nothing about whose the key is.
    let _ = read(&file).map(|text| keys.add(&file, &text));
    keys.holder(Kind::Package, key)
}

/// What is wrong with the name a user gives a maker, if something is. It is shown
/// where the Installer says who made a package.
pub fn check_maker_name(name: &str) -> Result<(), &'static str> {
    if name.is_empty() {
        return Err(t!("A maker needs a name."));
    }
    if name.chars().count() > MAX_MAKER_NAME {
        return Err(t!("This name is too long."));
    }
    if name.starts_with(' ') || name.ends_with(' ') {
        return Err(t!("A name cannot begin or end with a blank."));
    }
    // The letters the system has pictures of, without the hyphen nobody sees. The
    // brackets are for what the system itself says behind a name.
    let is_shown = |ch: char| matches!(ch, ' '..='~' | '\u{a1}'..='\u{17f}') && !matches!(ch, '(' | ')' | '\u{ad}');
    if !name.chars().all(is_shown) {
        return Err(t!("This name has a character that cannot be used here."));
    }
    if name.to_ascii_lowercase().contains("duffos") {
        return Err(t!("This name would pass for that of the system."));
    }
    Ok(())
}

/// What the file of a key is called.
pub fn file_name(key: &Key) -> String {
    fingerprint(key).replace(' ', "") + FILE_ENDING
}

/// The file with which the user trusts the holder of `key` under this name.
pub fn file_text(name: &str, key: &Key) -> String {
    format!("{FIRST_LINE}\nname = {name}\nkey = {}\nuse = packages\n", key_text(key))
}

/// Reads such a file: the name and the key. Of everything it can say there is one
/// line each, and none that is not known here: it could take back what another one
/// says.
fn read_file(text: &str) -> Result<(String, Key), &'static str> {
    let mut lines = text.lines().map(str::trim_end);
    if lines.next() != Some(FIRST_LINE) {
        return Err("it does not begin like the file of a key");
    }
    let (mut name, mut key, mut used_for) = (None, None, None);
    for line in lines.filter(|line| !line.is_empty()) {
        let (what, value) = line.split_once(" = ").ok_or("a line of it is not \"key = value\"")?;
        let field = match what {
            "name" => &mut name,
            "key" => &mut key,
            "use" => &mut used_for,
            _ => return Err("it says something that is not known here"),
        };
        if field.replace(value).is_some() {
            return Err("it says something twice");
        }
    }
    let (Some(name), Some(key), Some(used_for)) = (name, key, used_for) else {
        return Err("it does not say the name, the key and what the key is for");
    };
    check_maker_name(name).map_err(|_| "its name is not one a maker can have")?;
    if used_for != "packages" {
        return Err("a key that a user has added counts for packages only");
    }
    let key = read_key(key).ok_or("its key is not \"ed25519\" and 64 digits")?;
    // Whoever checks no signatures loses nothing by it: such a key has made none.
    #[cfg(any(test, feature = "signatures"))]
    if !is_key(&key) {
        return Err("nothing can be signed with its key");
    }
    Ok((String::from(name), key))
}

#[cfg(test)]
mod tests;
