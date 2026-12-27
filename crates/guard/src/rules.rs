//! Who may do what: with a file, with a permission, with a key of the registry.
//!
//! # The way of a path
//!
//! A program names a file in its own way: `docs/../SYSTEM~1/random seed`. What
//! it means is found out in one place, [`place`], in four steps:
//!
//! 1. the normal form: absolute, without `.` and `..`;
//! 2. where that is on the disk ([`View::to_disk`]);
//! 3. what it is really called there ([`resolve`]): a file on FAT32 has a short
//!    name beside its own, and both lead to it;
//! 4. whether this program may ([`file()`]).
//!
//! The file system is then asked for the path that was judged, not for the one
//! that was typed. Names are compared by the function the volume compares them
//! with ([`path::leads_to`]), so what is one name there is one name here.
//!
//! # Zones
//!
//! The path says in which [`Zone`] a file lies, and that says who may use it:
//!
//! | Zone | Where | Other programs | Programs of the system |
//! |---|---|---|---|
//! | Sealed | the random seed, the secret of the network | see that it is there | that, and delete it as administrator |
//! | Keys | what the registry keeps of things nobody may know, such as the keys of paired devices | nothing | see that it is there, and delete it as administrator |
//! | Secret | the list of the users and what is kept for them, the registry | nothing | as administrator |
//! | System | the rest of `/System`, `/Apps` | read | read; change as administrator |
//! | Bin | the user's Recycle Bin | read, with a permission | everything |
//! | Home | the home folder of the user | with a permission | everything |
//! | Other homes | everybody else's, their bins, and their backups on any volume; `/Recovered`, `/Recovered 2` | nothing | as administrator |
//! | Open | `/`, `/docs`, `/samples`, `/readme.txt` | read | read; change as administrator |
//! | Temporary | `/tmp` | everything | everything |
//! | Volumes | `/Volumes` | with a permission | everything |
//! | Elsewhere | everything else | with a permission | read; change as administrator |
//!
//! "As administrator" is for a program that an administrator has said yes to.
//! **On a computer without accounts every program of the system is one**: there
//! nobody is asked, and what a user can do with the programs of the system is
//! what he always could. For the other programs the zones hold there too. One
//! that has the permission for files may then also change what is open and what
//! is elsewhere, as it always could: these files belong to nobody else.
//!
//! A file the user has pointed at ([`Grant`]) needs no permission, in the zones
//! where one would help. It opens nothing that is closed to all programs.

use alloc::string::String;

use duffos_abi::user::NEEDS_ADMINISTRATOR;
use duffos_fs::path::{self, LeadsTo};
use duffos_fs::Metadata;
use duffos_fs::words::RIGHTS_OF_THE_SYSTEM;
use duffos_lang::t;

use crate::asks::{Asks, Rights, Word};
use crate::grants::Grant;
use crate::view::{BIN, HOME, HOMES, KEPT, KEPT_BIN, View, below, below_recovered, same};

/// The file the random numbers of the next start are made from.
pub const RANDOM_SEED: &str = "/System/random seed";
/// The secret that the network makes its addresses and numbers from.
pub const NETWORK_SECRET: &str = "/System/network secret";
/// Files that no program may read or write, not even one of the system with an
/// administrator behind it: what is in them counts as something nobody knows.
/// They lie in the folder of the system itself.
const SEALED: [&str; 2] = [RANDOM_SEED, NETWORK_SECRET];
/// The folder of the system.
const SYSTEM: &str = "/System";
/// The folder of the programs that were installed.
const APPS: &str = "/Apps";
/// The text of the registry.
const REGISTRY: &str = "/System/Registry";
/// The files there with the branch `secret`: the one that counts, and the one that is written
/// beside it.
const KEYS: [&str; 2] = ["secret.txt", "secret.new"];
/// What the registry has about the devices that are connected by Bluetooth: the key of each.
/// Whoever has it can listen to what is typed on a keyboard, or be that keyboard.
const PAIRED_DEVICES: &str = "secret/bluetooth";
/// What everybody may read.
const OPEN: [&str; 3] = ["/docs", "/samples", "/readme.txt"];
/// Where everybody may leave something for a while.
const TEMPORARY: &str = "/tmp";
/// Where the other volumes are.
const VOLUMES: &str = "/Volumes";
/// The folder at the top of a volume with the backups of all computers, and the one for those of
/// the users in that of a computer. They are called so in `duffos-backup`.
const BACKUPS: &str = "DuffOS Backup";
const BACKUPS_OF_USERS: &str = "Users";
/// The program that prints.
const PRINT: &str = "/System/Apps/print.app";
/// The guide of the first start, and what it keeps for the whole computer: that it is still to
/// be gone through.
const WELCOME: &str = "/System/Apps/welcome.app";
const FIRST_START: &str = "system/first start";
/// What the registry has about the printers.
const PRINTERS: &str = "system/printers";
/// What that program is told to have it find out which printer is at an address.
const PRINT_ASK: &str = "--ask";
/// Programs of the system that do something for any other one: show it a
/// message, print its file ([`is_helper`]).
const HELPERS: [&str; 2] = ["/System/Apps/message.app", PRINT];

// Why something is refused. It stands behind the error the program shows, and
// is translated there.
const NO_PROGRAM: &str = t!("no program may read this file");
const NO_PROGRAMS_KEY: &str = t!("no program may use this key");
const HOLDS_SUCH_A_FILE: &str = t!("it holds a file that no program may read");
const ONLY_THE_SYSTEM: &str = t!("only programs of the system may change this folder");
const ONLY_THE_SYSTEM_DOES: &str = t!("only programs of the system may do this");
const ONLY_THE_SYSTEM_READS: &str = t!("only programs of the system may read this folder");
pub const ANOTHER_USER: &str = t!("it belongs to another user");
const NOT_IN_FRONT: &str = t!("only the program in front may use the clipboard");
const NOT_ITS_KEY: &str = t!("a program can only use the keys of its own");
const NOT_ITS_FILE: &str = t!("it may not hand on a file that it may not change");

/// What is to be done with a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    /// To see that it is there: its size, its time. The list of its folder says
    /// the same.
    See,
    /// To see what is in it: its contents, the list of a folder.
    Read,
    /// To say what is in it.
    Write,
    /// To make a folder, or to delete what is there. It puts nothing into a
    /// file and gets nothing out of it, which matters for the few files that
    /// nobody may read or write.
    Change,
}

/// Where a file lies, as far as it matters for who may use it. What each is, is
/// said at the head of this module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Sealed,
    Keys,
    Secret,
    System,
    Bin,
    Home,
    OtherHomes,
    Open,
    Temporary,
    Volumes,
    Elsewhere,
}

/// The zone of the file at `path`, a disk path that was looked up.
pub fn zone(view: &View, path: &str) -> Zone {
    let is_in = |folder: &str| below(path, folder).is_some();
    let is_at = |file: &str| below(path, file) == Some("");
    let is_in_own = |folder: Option<&str>| folder.is_some_and(is_in);
    if is_in_own(view.bin()) {
        Zone::Bin
    } else if is_in_own(view.home()) {
        Zone::Home
    } else if SEALED.iter().any(|file| is_at(file)) {
        Zone::Sealed
    } else if let Some(rest) = below(path, KEPT) {
        // Somebody else's bin holds what he has deleted: his files.
        let is_a_bin = path::components(rest).nth(1).is_some_and(|name| same(name, KEPT_BIN));
        if is_a_bin { Zone::OtherHomes } else { Zone::Secret }
    } else if let Some(rest) = below(path, REGISTRY) {
        // [`resolve`] looks at no name in here. So what can be another name of such a file
        // counts as one: nobody needs short names in this folder.
        let may_be = |name: &str| KEYS.iter().any(|file| path::leads_to(name, file) != LeadsTo::No);
        if path::components(rest).next().is_some_and(may_be) { Zone::Keys } else { Zone::Secret }
    } else if view.has_accounts()
        && (is_in(HOMES) || is_in(HOME) || is_in(BIN) || below_recovered(path).is_some() || is_a_backup_of_others(view, path))
    {
        // `/Home` and its bin are the folders of the first user, if they could not
        // be moved to him. What a repair has found without a folder may be anybody's.
        Zone::OtherHomes
    } else if is_in(SYSTEM) || is_in(APPS) {
        Zone::System
    } else if is_at(path::ROOT) || OPEN.iter().any(|folder| is_in(folder)) {
        Zone::Open
    } else if is_in(TEMPORARY) {
        Zone::Temporary
    } else if is_in(VOLUMES) {
        Zone::Volumes
    } else {
        Zone::Elsewhere
    }
}

/// The names on the way to `path` behind the folder with the backups of a volume, if it is that
/// folder or lies in it.
fn below_backups(path: &str) -> Option<impl Iterator<Item = &str>> {
    let mut names = path::components(path);
    if below(path, VOLUMES).is_some() {
        // `/Volumes`, and the name of the volume.
        names.by_ref().take(2).for_each(drop);
    }
    same(names.next()?, BACKUPS).then_some(names)
}

/// Whether a file belongs to the backups of somebody else, or to those of the whole computer, in
/// which there is something of everybody.
///
/// On FAT32 a file belongs to nobody, and what a volume says that can be carried from one computer
/// to another does not count here either. So it goes by the names of the folders, for whoever comes
/// through DuffOS: `DuffOS Backup/<computer>/Users/<user>` is that user's, and the folders above it
/// are everybody's, so that each can make his own.
fn is_a_backup_of_others(view: &View, path: &str) -> bool {
    let Some(mut names) = below_backups(path) else { return false };
    let (_computer, users, user) = (names.next(), names.next(), names.next());
    let own = view.home().and_then(path::file_name);
    match (users, user) {
        (None, _) => false,
        (Some(users), None) => !same(users, BACKUPS_OF_USERS),
        (Some(users), Some(user)) => !same(users, BACKUPS_OF_USERS) || !own.is_some_and(|own| same(user, own)),
    }
}

/// Whether `path` is a folder above the backups of several users: under another name of it they
/// would be anybody's.
fn holds_backups(path: &str) -> bool {
    below_backups(path).is_some_and(|names| names.count() <= 2)
}

/// Whether `path` is the folder of everything, or of all other volumes.
pub fn holds_volumes(path: &str) -> bool {
    [path::ROOT, VOLUMES].iter().any(|folder| below(path, folder) == Some(""))
}

/// What a file at a disk path is really called: each short name on the way
/// becomes the long one. `look` tells what is there, and `None` for nothing, as
/// there is in a folder that is not there or is a file. What it cannot tell
/// nobody knows, and that is no yes: its error is the answer.
///
/// The volume is only asked where it has to be, because this comes up at every
/// piece of a file that is read: for a name that can be a short one, and for
/// the files that lie in the folder of the system itself. The names of those
/// that are sealed are too long for a volume to have them as short ones, so a
/// short one need not look like one: other systems can be told to make them
/// without a `~`.
pub fn resolve<E>(
    view: &View,
    disk_path: &str,
    mut look: impl FnMut(&str) -> Result<Option<Metadata>, E>,
) -> Result<String, E> {
    let mut real = String::from(path::ROOT);
    let mut names = path::components(disk_path).peekable();
    let mut ends = false;
    while let Some(typed) = names.next() {
        let path = path::join(&real, typed);
        // What is in a folder that is closed is closed, whatever it is called.
        // Nobody is told by way of an error, or by the time it takes, what is
        // in there. The folders on the way to the user's own are not meant.
        let leads_home = [view.home(), view.bin()].into_iter().flatten().any(|own| below(own, &real).is_some());
        ends |= !leads_home && matches!(zone(view, &real), Zone::Keys | Zone::Secret | Zone::OtherHomes);
        let may_be_short = path::leads_to(typed, "") == LeadsTo::AskTheVolume;
        let may_be_sealed = names.peek().is_none() && below(&real, SYSTEM) == Some("") && zone(view, &path) != Zone::Sealed;
        real = if !ends && (may_be_short || may_be_sealed) {
            match look(&path)? {
                Some(found) => path::join(&real, &found.name),
                None => {
                    // Nothing is there, so nothing is in it either.
                    ends = true;
                    path
                }
            }
        } else {
            path
        };
    }
    Ok(real)
}

/// Who asks: a program, for the user who is signed in.
#[derive(Clone, Copy, Debug)]
pub struct Asker<'a> {
    /// What the program may do. For one that another program has started,
    /// [`Rights::under`] says it.
    pub rights: Rights,
    /// Whether an administrator has said yes to it. Counts for a program of
    /// the system only.
    pub elevated: bool,
    pub view: &'a View,
    /// Its own files, and those the user has given it.
    pub grants: &'a [Grant],
}

/// Whether something may be done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Yes,
    /// The user has not been asked yet. These are all the words the program
    /// asks for: one question for everything, and then this is asked again.
    AskFirst(Asks),
    /// For the reason given, which stands behind the error.
    No(&'static str),
}

/// Whether the program may do something that is not the user's alone: change
/// the users, the network, a disk as a whole.
pub fn administrator(asker: &Asker<'_>) -> Verdict {
    if asker.rights.system && (asker.elevated || !asker.view.has_accounts()) {
        Verdict::Yes
    } else if asker.rights.system {
        Verdict::No(NEEDS_ADMINISTRATOR)
    } else {
        Verdict::No(ONLY_THE_SYSTEM_DOES)
    }
}

/// Whether one of `words` allows it, or could once the user was asked.
fn by_words(asker: &Asker<'_>, words: &[Word], refusal: &'static str) -> Verdict {
    let Rights { system, may, unasked } = asker.rights;
    let is_one_of = |asks: Asks| words.iter().any(|word| asks.has(*word));
    if system || is_one_of(may) {
        Verdict::Yes
    } else if is_one_of(unasked) {
        Verdict::AskFirst(unasked)
    } else {
        Verdict::No(refusal)
    }
}

/// Whether the program may do what this word stands for.
pub fn word(asker: &Asker<'_>, word: Word) -> Verdict {
    by_words(asker, &[word], word.refusal())
}

/// Whether the program may have a socket. One that only waits for others to
/// connect needs one as well; what it may do with it is asked when it does it.
pub fn socket(asker: &Asker<'_>) -> Verdict {
    by_words(asker, &[Word::Network, Word::NetworkListen], Word::Network.refusal())
}

/// Whether the program may read or change the clipboard. It has what the user copies
/// anywhere, a password as well, so a program that runs somewhere behind has no
/// business there: the keyboard has to be with it (`has_keyboard`).
pub fn clipboard(asker: &Asker<'_>, has_keyboard: bool) -> Verdict {
    if asker.rights.system || has_keyboard { Verdict::Yes } else { Verdict::No(NOT_IN_FRONT) }
}

/// Whether the program may do this with this file by one of its permissions:
/// `files` is the one for all files, to read them or to change them.
fn by_permission(asker: &Asker<'_>, path: &str, files: Word) -> Verdict {
    let is_in = |name| asker.view.home().is_some_and(|home| below(path, &path::join(home, name)).is_some());
    // The two folders of a home that have a word of their own.
    let own = [("Documents", Word::Documents), ("Pictures", Word::Pictures)].into_iter().find(|(name, _)| is_in(name));
    by_words(asker, &[files, own.map_or(files, |(_, word)| word)], files.refusal())
}

/// Whether the program may do this with the file at `path`, a disk path that
/// was looked up ([`resolve`]). Whether the file is there is another question.
pub fn file(asker: &Asker<'_>, path: &str, need: Need) -> Verdict {
    let zone = zone(asker.view, path);
    let is_only_seen = need == Need::See;
    let need = match (zone, need) {
        (Zone::Sealed, Need::See) => return Verdict::Yes,
        (Zone::Sealed, Need::Read | Need::Write) => return Verdict::No(NO_PROGRAM),
        (_, Need::See) => Need::Read,
        _ => need,
    };
    if asker.rights.system {
        return match (zone, need) {
            // Said to whoever may be in the folder.
            (Zone::Keys, Need::Read | Need::Write) if !is_only_seen && administrator(asker) == Verdict::Yes => {
                Verdict::No(NO_PROGRAM)
            }
            (Zone::Sealed | Zone::Keys | Zone::Secret | Zone::OtherHomes, _) => administrator(asker),
            (Zone::System | Zone::Open | Zone::Elsewhere, Need::Write | Need::Change) => administrator(asker),
            _ => Verdict::Yes,
        };
    }
    let granted = || asker.grants.iter().any(|grant| grant.covers(path, need));
    let has_accounts = asker.view.has_accounts();
    match (zone, need) {
        (Zone::Temporary, _) | (Zone::System | Zone::Open, Need::Read) => Verdict::Yes,
        (Zone::OtherHomes, _) => Verdict::No(ANOTHER_USER),
        (Zone::Keys | Zone::Secret, Need::Read) => Verdict::No(ONLY_THE_SYSTEM_READS),
        (Zone::Sealed | Zone::Keys | Zone::Secret | Zone::System, _) | (Zone::Bin, Need::Write | Need::Change) => {
            Verdict::No(ONLY_THE_SYSTEM)
        }
        _ if granted() => Verdict::Yes,
        (Zone::Open | Zone::Elsewhere, Need::Write | Need::Change) if has_accounts => Verdict::No(NEEDS_ADMINISTRATOR),
        (_, Need::Read) => by_permission(asker, path, Word::FilesRead),
        _ => by_permission(asker, path, Word::Files),
    }
}

/// Whether the program may say whose the file at `path` is, a disk path that was looked up, and
/// who may do what with it. This is about the program: which user may, the volume says.
///
/// The system's own files are left as they are, closed to the others their programs would not
/// start any more. And `/tmp` is there for everybody, whoever its number says it belongs to: it
/// takes an administrator to close it, and not any program that this one user has started.
pub fn rights(asker: &Asker<'_>, path: &str) -> Verdict {
    match zone(asker.view, path) {
        Zone::Sealed | Zone::Keys | Zone::Secret | Zone::System => Verdict::No(RIGHTS_OF_THE_SYSTEM),
        Zone::Temporary if below(path, TEMPORARY) == Some("") => administrator(asker),
        _ => file(asker, path, Need::Change),
    }
}

/// What a path comes to that a program has named: where that is on the disk,
/// and whether the program may do this with it. `folder` is the folder it is
/// in, a shown path. `look` is that of [`resolve`].
pub fn place<E>(
    asker: &Asker<'_>,
    folder: &str,
    typed: &str,
    need: Need,
    look: impl FnMut(&str) -> Result<Option<Metadata>, E>,
) -> Result<(String, Verdict), E> {
    let disk = asker.view.to_disk(&path::normalize(folder, typed));
    let real = resolve(asker.view, &disk, look)?;
    let verdict = file(asker, &real, need);
    Ok((real, verdict))
}

/// Whether the program may take the file or folder at `from` to `to`, disk
/// paths that were looked up.
///
/// The folder of a sealed file stays where it is as long as the file is there:
/// under another name of the folder it could be read. For the same reason the
/// folders above the backups of the users are moved by an administrator only.
/// With the other zones that cannot happen: whoever may move the folder above
/// one may do what he likes with what is in it.
pub fn rename<E>(
    asker: &Asker<'_>,
    from: &str,
    to: &str,
    mut look: impl FnMut(&str) -> Result<Option<Metadata>, E>,
) -> Result<Verdict, E> {
    let verdicts = [from, to].map(|path| {
        if asker.view.has_accounts() && holds_backups(path) { administrator(asker) } else { file(asker, path, Need::Write) }
    });
    // The user is not asked for something that is refused in the end.
    for refused in verdicts {
        if matches!(refused, Verdict::No(_)) {
            return Ok(refused);
        }
    }
    let keys = KEYS.map(|file| path::join(REGISTRY, file));
    for file in SEALED.into_iter().chain(keys.iter().map(String::as_str)) {
        // The root itself goes nowhere.
        let is_above = from != path::ROOT && below(file, from).is_some_and(|rest| !rest.is_empty());
        if is_above && look(file)?.is_some() {
            return Ok(Verdict::No(HOLDS_SUCH_A_FILE));
        }
    }
    Ok(if verdicts[0] == Verdict::Yes { verdicts[1] } else { verdicts[0] })
}

/// Whether the program at `path`, a disk path that was looked up, is one of the
/// system that does something for any other one. It is the exception from
/// [`Rights::under`]: whoever has started it, it keeps the rights of the system.
pub fn is_helper(path: &str) -> bool {
    HELPERS.iter().any(|helper| below(path, helper) == Some(""))
}

/// What a program hands to one that it starts, as far as somebody has to look at
/// it: those that are held to nothing do with it what the first one asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handed<'a> {
    Nothing,
    /// A file, which is gone when it was printed.
    File(&'a str),
    /// An address, to which a connection is made.
    Address,
}

/// What the words behind the name of a `program`, a disk path that was looked up,
/// hand to it. The file is the word as it was typed.
pub fn handed<'a>(program: &str, words: impl IntoIterator<Item = &'a str>) -> Handed<'a> {
    match words.into_iter().next() {
        Some(PRINT_ASK) if below(program, PRINT) == Some("") => Handed::Address,
        Some(file) if below(program, PRINT) == Some("") && file.starts_with(path::SEPARATOR) => Handed::File(file),
        _ => Handed::Nothing,
    }
}

/// Whether the program may start the one at `program`, a disk path that was looked
/// up. `handed` is what it hands to it ([`handed()`]), here with the disk path of
/// the file.
///
/// A program needs no permission to start itself, or one that lies in a folder
/// of its own or that the user has given it: it is held to what the first one may
/// do ([`Rights::under`]). Nor for one of the two helpers. Those are held to
/// nothing, so the program can have them do no more than it may do itself.
pub fn start(asker: &Asker<'_>, program: &str, handed: Handed<'_>) -> Verdict {
    if matches!(zone(asker.view, program), Zone::Sealed | Zone::Keys | Zone::Secret | Zone::OtherHomes) {
        return file(asker, program, Need::Read);
    }
    if !asker.rights.system && is_helper(program) {
        return match handed {
            Handed::Nothing => Verdict::Yes,
            Handed::Address => word(asker, Word::Network),
            Handed::File(path) => match file(asker, path, Need::Change) {
                Verdict::No(_) => Verdict::No(NOT_ITS_FILE),
                verdict => verdict,
            },
        };
    }
    if asker.grants.iter().any(|grant| grant.covers(program, Need::Read)) {
        return Verdict::Yes;
    }
    word(asker, Word::Programs)
}

/// Whether the program may read or change `key`, a normalized key of the
/// registry. `id` is the name in its note, if it is really its own.
///
/// What a program of the system notes by itself, without a person who wants
/// it, belongs into `user/`: `system/` is for the whole computer, and to change
/// it takes an administrator.
///
/// The keys of paired devices are nobody's, not even an administrator's: what pairs a device
/// and forgets it is a call of its own.
pub fn key(asker: &Asker<'_>, id: Option<&str>, key: &str, need: Need) -> Verdict {
    let mut names = key.split('/').map(str::trim);
    let first = names.next().unwrap_or_default();
    let is_branch = |branch: &str| first.eq_ignore_ascii_case(branch);
    if asker.rights.system {
        if is_key_below(key, PAIRED_DEVICES) {
            return Verdict::No(NO_PROGRAMS_KEY);
        }
        let is_everybodys = is_branch("system") && matches!(need, Need::Write | Need::Change);
        return if is_everybodys { administrator(asker) } else { Verdict::Yes };
    }
    let is_own = is_branch("apps") && names.next().zip(id).is_some_and(|(name, id)| name.eq_ignore_ascii_case(id.trim()));
    let may_read = is_branch("system") || is_branch("types");
    if is_own || (may_read && matches!(need, Need::See | Need::Read)) { Verdict::Yes } else { Verdict::No(NOT_ITS_KEY) }
}

/// Whether the program of the system at `program`, a path as it is shown, keeps
/// something at `key` that is for the whole computer without an administrator.
///
/// The one that prints writes down who a printer is that was plugged in. Whoever
/// has plugged it in wants to print, and need not be asked: the printer says itself
/// what is written, and not the person who sits there. Who adds, removes or chooses a
/// printer in Settings is asked like for everything else.
///
/// The guide of the first start writes down that it was gone through. Nothing about
/// the computer changes with it but that nobody is asked again.
pub fn is_its_task(program: &str, key: &str) -> bool {
    (is_key_below(key, PRINTERS) && below(program, PRINT) == Some(""))
        || (is_key_below(key, FIRST_START) && below(program, WELCOME) == Some(""))
}

/// Whether `key` is this folder of the registry, or something in it.
fn is_key_below(key: &str, folder: &str) -> bool {
    let mut names = key.split('/').map(str::trim);
    folder.split('/').all(|name| names.next().is_some_and(|typed| typed.eq_ignore_ascii_case(name)))
}

#[cfg(test)]
mod tests;
