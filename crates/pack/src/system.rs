//! A new version of the system: the file that it comes in, ending `.dsu`, and bringing
//! it to the volume.
//!
//! The file is made like a package (see the head of this crate) and begins with another
//! word, "DUFFSYS" and a line feed, so that nobody takes one for the other. Its
//! description says
//!
//! ```text
//! version = 0.8.0
//! from = 0.7.0             the oldest version that can take it
//! date = 2027-01-15        the day it was made
//! about = Two monitors.    a line about it, if there is something to say
//! ```
//!
//! and its files are those a version has in its folder in `/System/Versions` (see
//! [`crate::versions`]): `kernel.efi`, `bootmgr.efi`, `duffos.cer` if those two are signed
//! for the firmware, and `Apps/`, `Libraries/`, `Languages/` and `Fonts/`, each with the
//! `version.txt` that says whose it is. Any other file, and a folder of another version, is
//! refused: an update can put nothing anywhere else.
//!
//! **Who may update the system** ([`known`]). Only who makes it: the signature has to be one
//! for updates ([`Kind::System`]) by a key that the system itself has brought along. A
//! maker whom a user trusts makes programs, not DuffOS. As long as there are no such
//! keys ([`crate::keys::OF_DUFFOS`]), no update is taken at all.
//!
//! **Taking it** ([`Updater`]). All of it is written into `/System/Versions/<version>.new`,
//! waited for, read again and held against the sums; then the folder gets its name,
//! and what has that name is whole. Nothing that runs, and nothing that the next start
//! needs, is touched, so that the power may go at any moment. What was not finished goes
//! at the next start ([`remove_unfinished`]), or before if its room is needed. That the
//! next start tries the new version is another matter, and that of `duffos_boot::update`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::Cell;
use core::fmt;

use duffos_lang::{Free, Needed, Plain, Say, Speaker, Word, said, say, t};

use crate::install::{CopyError, Failure, System, PIECE_BYTES, copy_files, ensure_folder, needs_bytes, remove_tree};
use crate::keys::Keyring;
use crate::sign::{Kind, Maker, Signature};
use crate::versions::{
    CERTIFICATE_FILE, FOLDERS, KERNEL_FILE, MANAGER_FILE, UNFINISHED, VERSION_FILE, VERSIONS, remove_unfinished, version_text,
};
use crate::{
    Container, File, MAX_ABOUT_BYTES, MAX_FILES, PackError, SIGNED_FORMAT, SUMS_FILE, Sha256, Sum, Sums, check_sum, compare_versions,
    from_memory, head_of, is_version, read_container,
};

/// What the file of an update starts with.
pub const SIGNATURE: &[u8; 8] = b"DUFFSYS\n";
/// The ending of its name, without the dot.
pub const ENDING: &str = "dsu";

/// What an update says about itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Description {
    pub version: String,
    /// The oldest version that can take it.
    pub from: String,
    /// The day it was made, as in `2027-01-15`.
    pub date: String,
    /// A line about it; may be empty.
    pub about: String,
}

/// The head of an update: what it says about itself, checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    pub description: Description,
    pub files: Vec<File>,
    /// The bytes of all the files together.
    pub bytes: u64,
    /// The sum behind the head: what a signature is about.
    pub sum: Sum,
    /// The signatures as they are written, none of them checked.
    pub signatures: Vec<Signature>,
}

/// Why an update is not taken. The text reads on after a colon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The file is no update, or a damaged one.
    File(PackError),
    /// It holds a file that belongs to no version of the system.
    Foreign(String),
    /// It does not hold this file, or it is that of another version.
    Missing(String),
    /// It is signed, and a signature is not one of what is in it.
    WrongSignature,
    /// No key counts for updates in this system, so nobody can have signed one.
    NoMaker,
    /// It was made by somebody who does not make this system.
    Stranger(Maker),
    /// It is the version that runs.
    Same(String),
    /// It is older than the version that runs.
    Older { version: String, runs: String },
    /// It can only be taken by a later version than the one that runs.
    TooFar { from: String, runs: String },
    /// The volume has not enough room.
    NoRoom { needs: u64, free: u64 },
    /// The system could not be asked.
    System(Failure),
}

impl Say for Refusal {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Refusal::File(PackError::NotAPackage(_)) => say!(to, "it is no update of DuffOS"),
            Refusal::File(PackError::Format(found)) => say!(
                to,
                "it is an update in version {found} of the format, and this system reads version {reads}",
                found = Plain(found),
                reads = Plain(SIGNED_FORMAT)
            ),
            Refusal::File(PackError::Description(why)) => {
                say!(to, "what it says about itself cannot be used: {why}", why = Word(why))
            }
            Refusal::File(PackError::Files(count @ 1..)) => {
                say!(to, "it holds {count} files, and an update holds {most} at most", count = Plain(count), most = Plain(MAX_FILES))
            }
            Refusal::File(PackError::FileSum { name }) => {
                say!(to, "it is damaged: the file {name} in it does not have the sum that is written for it", name = Plain(name))
            }
            Refusal::File(error) => error.say(to),
            Refusal::Foreign(name) => {
                say!(to, "it holds a file that belongs to no version of the system (\"{name}\")", name = Plain(name))
            }
            Refusal::Missing(name) => {
                say!(to, "it does not hold the file {name}, or that of another version", name = Plain(name))
            }
            Refusal::WrongSignature => {
                say!(to, "its signature is wrong: it was changed after it was signed, or it is damaged")
            }
            Refusal::NoMaker => say!(to, "this DuffOS knows no maker of updates yet"),
            Refusal::Stranger(Maker::Nobody) => {
                say!(to, "it is not signed, and an update is only taken from the makers of DuffOS")
            }
            Refusal::Stranger(maker) => {
                say!(to, "it was signed by {maker}, and an update is only taken from the makers of DuffOS", maker = maker)
            }
            Refusal::Same(version) => say!(to, "it is DuffOS {version}, which runs already", version = Plain(version)),
            Refusal::Older { version, runs } => say!(
                to,
                "it is DuffOS {version}, which is older than the one that runs ({runs})",
                version = Plain(version),
                runs = Plain(runs)
            ),
            Refusal::TooFar { from, runs } => say!(
                to,
                "only DuffOS {from} or later can take it, and this is {runs}; take one of the updates between them first",
                from = Plain(from),
                runs = Plain(runs)
            ),
            Refusal::NoRoom { needs, free } => say!(
                to,
                "it needs {needs} on the volume, and {free} are free",
                needs = Needed(*needs),
                free = Free(*free)
            ),
            Refusal::System(failure) => failure.say(to),
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

impl From<PackError> for Refusal {
    fn from(error: PackError) -> Self {
        match error {
            // Whatever is wrong with it: no file of a version has such a name.
            PackError::Name { name, .. } => Refusal::Foreign(crate::printable(&name)),
            error => Refusal::File(error),
        }
    }
}

/// Whether a file that starts with these bytes claims to be an update.
pub fn has_signature(start: &[u8]) -> bool {
    start.starts_with(SIGNATURE)
}

// --- The description ---------------------------------------------------------------

/// Whether a text is a day, written like `2027-01-15`.
fn is_day(text: &str) -> bool {
    let number = |digits: &str| digits.bytes().all(|byte| byte.is_ascii_digit()).then(|| digits.parse::<u32>().ok()).flatten();
    let parts: Vec<&str> = text.split('-').collect();
    let &[year, month, day] = parts.as_slice() else { return false };
    let is_long_enough = (year.len(), month.len(), day.len()) == (4, 2, 2);
    is_long_enough
        && number(year).is_some()
        && number(month).is_some_and(|month| (1..=12).contains(&month))
        && number(day).is_some_and(|day| (1..=31).contains(&day))
}

impl Description {
    /// Reads the lines `key = value` of a head.
    fn read(text: &str) -> Result<Self, &'static str> {
        let mut description = Self::default();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line.split_once('=').ok_or(t!("a line of it is not \"key = value\""))?;
            let field = match key.trim() {
                "version" => &mut description.version,
                "from" => &mut description.from,
                "date" => &mut description.date,
                "about" => &mut description.about,
                // What a later version of the tools adds says nothing here.
                _ => continue,
            };
            if !field.is_empty() {
                return Err(t!("a key is there twice"));
            }
            *field = value.trim().into();
        }
        description.check()?;
        Ok(description)
    }

    /// Holds it against what each of its parts may be.
    fn check(&self) -> Result<(), &'static str> {
        if self.version.is_empty() || self.from.is_empty() || self.date.is_empty() {
            return Err(t!("it does not name the version, the oldest one that can take it, and the day"));
        }
        // It becomes the name of a folder, and one with this ending is not finished yet.
        let is_unfinished = self.version.to_ascii_lowercase().ends_with(UNFINISHED);
        if !is_version(&self.version) || !is_version(&self.from) || is_unfinished {
            return Err(t!("the name of the version cannot be used"));
        }
        if !is_day(&self.date) {
            return Err(t!("the day is not written like 2027-01-15"));
        }
        if self.about.len() > MAX_ABOUT_BYTES || self.about.chars().any(char::is_control) {
            return Err(t!("the line about it is too long, or not text"));
        }
        Ok(())
    }

    /// The text a head holds.
    pub fn text(&self) -> String {
        let Self { version, from, date, about } = self;
        let mut text = format!("version = {version}\nfrom = {from}\ndate = {date}\n");
        if !about.is_empty() {
            text.push_str(&format!("about = {about}\n"));
        }
        text
    }
}

// --- Reading and writing the file ---------------------------------------------------

/// Reads the head of an update, as [`crate::read_head`] does that of a package. What
/// comes back is a whole version of the system, if its files have the sums
/// ([`check_files`]); who has made it is another question ([`known`]).
pub fn read_head(len: u64, read: impl FnMut(u64, &mut [u8]) -> bool) -> Result<Head, Refusal> {
    let Container { description, files, bytes, sum, signatures } = read_container(SIGNATURE, len, read)?;
    let wrong = |why| Refusal::File(PackError::Description(why));
    let text = str::from_utf8(&description).map_err(|_| wrong(t!("it is not text")))?;
    let description = Description::read(text).map_err(wrong)?;
    for File { name, .. } in &files {
        let is_in_a_folder = name.split_once('/').is_some_and(|(folder, _)| FOLDERS.contains(&folder));
        if !is_in_a_folder && !START_FILES.contains(&name.as_str()) {
            return Err(Refusal::Foreign(name.clone()));
        }
    }
    let find = |name: &str| files.iter().find(|file| file.name == name);
    for name in [KERNEL_FILE, MANAGER_FILE] {
        find(name).ok_or_else(|| Refusal::Missing(name.into()))?;
    }
    // A folder that does not say whose it is would be nobody's once it is in its place.
    let whose = Sha256::of(version_text(&description.version).as_bytes());
    for folder in FOLDERS {
        let name = format!("{folder}/{VERSION_FILE}");
        if find(&name).is_none_or(|file| file.sum != whose) {
            return Err(Refusal::Missing(name));
        }
    }
    Ok(Head { description, files, bytes, sum, signatures })
}

/// Why the work on an update came to no end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Halt<E> {
    /// Whoever was told how far it is did not want it to go on.
    Stopped,
    Failed(E),
}

impl<E> From<E> for Halt<E> {
    fn from(error: E) -> Self {
        Halt::Failed(error)
    }
}

/// Holds every file of an update against its sum. `read` is as for [`read_head`];
/// `progress` is told the name of the file that is being read and how many bytes were
/// read before, of [`Head::bytes`], and says whether to go on.
pub fn check_files(
    head: &Head,
    mut read: impl FnMut(u64, &mut [u8]) -> bool,
    mut progress: impl FnMut(&str, u64) -> bool,
) -> Result<(), Halt<Refusal>> {
    let mut room = alloc::vec![0; PIECE_BYTES];
    let mut done = 0;
    for file in &head.files {
        let mut goes_on = true;
        let read_on = |offset, into: &mut [u8]| {
            goes_on = progress(&file.name, done + (offset - file.offset));
            goes_on && read(offset, into)
        };
        let checked = check_sum(file, read_on, &mut room);
        if !goes_on {
            return Err(Halt::Stopped);
        }
        checked.map_err(Refusal::from)?;
        done += file.size;
    }
    Ok(())
}

/// Writes the head of an update. It writes what it is given and checks nothing, so that
/// one that is wrong can be made on purpose; [`build`] makes one that is right.
pub fn head(description: &str, files: &[(&str, u64, Sum)]) -> Vec<u8> {
    head_of(SIGNATURE, description, files)
}

/// Makes an update of a version, of which `files` are all the files by their names in
/// its folder, without the list of their sums. It is signed by nobody. What comes back
/// was read again the way the system will read it.
pub fn build(description: &Description, files: &[(&str, &[u8])]) -> Result<Vec<u8>, Refusal> {
    description.check().map_err(|why| Refusal::File(PackError::Description(why)))?;
    let listed: Vec<(&str, u64, Sum)> =
        files.iter().map(|(name, bytes)| (*name, bytes.len() as u64, Sha256::of(bytes))).collect();
    let mut update = head(&description.text(), &listed);
    for (_, bytes) in files {
        update.extend_from_slice(bytes);
    }
    read_head(update.len() as u64, from_memory(&update))?;
    Ok(update)
}

// --- Taking it --------------------------------------------------------------------

/// An update that is one for this system: whoever makes the system has made it, and it is
/// a later version. Only [`known`] can say so.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Known {
    pub head: Head,
    /// Who has made it.
    pub maker: Maker,
}

/// Reads the head of an update in a file of `len` bytes, and says whether it is one for
/// this system, of which the version `runs` runs. `keys` are those that count on this
/// computer. It is the first question, and is answered before the volume is looked at:
/// what an unknown file says about itself decides nothing.
pub fn known(keys: &Keyring, runs: &str, len: u64, read: impl FnMut(u64, &mut [u8]) -> bool) -> Result<Known, Refusal> {
    let head = read_head(len, read)?;
    let maker = keys.maker(Kind::System, &head.sum, &head.signatures).map_err(|_| Refusal::WrongSignature)?;
    match maker {
        Maker::Known { .. } => {}
        _ if !keys.has_one_for(Kind::System) => return Err(Refusal::NoMaker),
        _ => return Err(Refusal::Stranger(maker)),
    }

    let Description { version, from, .. } = &head.description;
    // Two names that are one on the volume are one version.
    let order = compare_versions(version, runs);
    if order.is_eq() || version.eq_ignore_ascii_case(runs) {
        return Err(Refusal::Same(version.clone()));
    }
    if order.is_lt() {
        return Err(Refusal::Older { version: version.clone(), runs: runs.into() });
    }
    if compare_versions(from, runs).is_gt() {
        return Err(Refusal::TooFar { from: from.clone(), runs: runs.into() });
    }
    Ok(Known { head, maker })
}

/// An update that [`Updater::check`] has found good. Nobody else can make one, so that
/// nothing is written that was not checked.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Update {
    pub head: Head,
    /// Who has made it.
    pub maker: Maker,
    /// The bytes it needs on the volume.
    pub needs_bytes: u64,
    /// Whether the version is on the volume already, whole: it was written before, and
    /// nobody has had the next start try it, or it did not work.
    pub is_there: bool,
}

/// What is being done with a file while an update is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Writing,
    /// It is read from the volume again.
    Checking,
    /// The version is in its place, and its kernel is about to go to where the computer
    /// starts from. [`Updater::write`] is done then and never says so: this is for whoever
    /// has the next start try the version, and to them it is the last moment to stop.
    Entering,
}

/// Brings new versions to the volume of the system. There must be one at a time: two would
/// write into the same folder.
pub struct Updater<'a, S> {
    system: &'a mut S,
}

impl<'a, S: System> Updater<'a, S> {
    pub fn new(system: &'a mut S) -> Self {
        Self { system }
    }

    /// Whether the volume has room for an update. Changes nothing, but that what is left of
    /// one that was broken off goes if its room is needed. With [`check_files`] everything
    /// is known then.
    ///
    /// If the version lies on the volume already, all of it is read, to see whether it is whole.
    /// `progress` is told of that as by [`check_files`], and says whether to go on. If there is no
    /// such version it is not asked.
    pub fn check(&mut self, known: Known, progress: impl FnMut(&str, u64) -> bool) -> Result<Update, Halt<Refusal>> {
        let Known { head, maker } = known;
        let is_there = match self.is_there(&head, progress) {
            Ok(is_there) => is_there,
            Err(Halt::Stopped) => return Err(Halt::Stopped),
            // One that cannot be read is not whole, and is written anew.
            Err(Halt::Failed(_)) => false,
        };
        let mut room = self.system.room().map_err(Refusal::System)?;
        let needs = if is_there { 0 } else { needs_bytes(&head.files, room.cluster_bytes) };
        if needs > room.free_bytes && remove_unfinished(self.system).map_err(Refusal::System)? > 0 {
            // Somebody has ended the program that was writing one.
            self.system.sync().map_err(Refusal::System)?;
            room = self.system.room().map_err(Refusal::System)?;
        }
        if needs > room.free_bytes {
            return Err(Refusal::NoRoom { needs, free: room.free_bytes }.into());
        }
        Ok(Update { head, maker, needs_bytes: needs, is_there })
    }

    /// Whether the version is in its place already, every file as it has to be.
    fn is_there(&mut self, head: &Head, progress: impl FnMut(&str, u64) -> bool) -> Result<bool, Halt<Failure>> {
        let folder = place(head);
        if self.system.find(&folder)? != Some(true) {
            return Ok(false);
        }
        self.holds(&folder, head, progress).map(|wrong| wrong.is_none())
    }

    /// Holds what is in a folder against the update, and against the list of sums that
    /// belongs to it. Returns the path of the first file that is another one. `progress` is asked
    /// before every piece that is read: a kernel has many, and a disk can be slow.
    fn holds(
        &mut self,
        folder: &str,
        head: &Head,
        mut progress: impl FnMut(&str, u64) -> bool,
    ) -> Result<Option<String>, Halt<Failure>> {
        let list = sums(head).text();
        let list = (SUMS_FILE, list.len() as u64, Sha256::of(list.as_bytes()));
        let mut room = alloc::vec![0; PIECE_BYTES];
        let mut done = 0;
        for (name, size, sum) in head.files.iter().map(|file| (file.name.as_str(), file.size, file.sum)).chain([list]) {
            if !progress(name, done) {
                return Err(Halt::Stopped);
            }
            let path = format!("{folder}/{name}");
            if self.system.find(&path)? != Some(false) {
                return Ok(Some(path));
            }
            let (mut found, mut at) = (Sha256::new(), 0);
            while at < size {
                if at > 0 && !progress(name, done + at) {
                    return Err(Halt::Stopped);
                }
                let piece = usize::try_from(size - at).unwrap_or(usize::MAX).min(room.len());
                match self.system.read_at(&path, at, &mut room[..piece])? {
                    0 => break,
                    count => {
                        found.update(&room[..count]);
                        at += count as u64;
                    }
                }
            }
            // One that goes on behind that is another one as well.
            if found.finish() != sum || self.system.read_at(&path, size, &mut room[..1])? > 0 {
                return Ok(Some(path));
            }
            done += size;
        }
        Ok(None)
    }

    /// Brings an update to the volume. `read` reads the same file as for [`known`].
    /// `progress` is told what is being done with which file, and the bytes that this was
    /// done with so far, of [`Head::bytes`], and says whether to go on.
    ///
    /// When this returns, the version is in its place, whole, or as before. The latter
    /// also if `progress` has stopped it; it is not asked any more once the version gets
    /// its name.
    pub fn write(
        &mut self,
        update: &Update,
        mut read: impl FnMut(u64, &mut [u8]) -> bool,
        mut progress: impl FnMut(Stage, &str, u64) -> bool,
    ) -> Result<(), Halt<Failure>> {
        let head = &update.head;
        // Between the check and the word of the user the system may have removed it: a
        // version that has failed goes once a start was a good one.
        if update.is_there {
            match self.is_there(head, |name, done| progress(Stage::Checking, name, done)) {
                Ok(true) => return Ok(()),
                Err(Halt::Stopped) => return Err(Halt::Stopped),
                Ok(false) | Err(Halt::Failed(_)) => {}
            }
        }
        let new = place(head) + UNFINISHED;
        let written = self
            .bring(head, &new, &mut read, &mut progress)
            .and_then(|()| Ok(self.put_in_place(&place(head), &new)?));
        if written.is_err() {
            // What cannot be removed now is removed by the next start.
            let _ = remove_tree(self.system, &new, 0);
        }
        written
    }

    /// Writes all files into the folder `new`, and reads them again.
    fn bring(
        &mut self,
        head: &Head,
        new: &str,
        read: &mut impl FnMut(u64, &mut [u8]) -> bool,
        progress: &mut impl FnMut(Stage, &str, u64) -> bool,
    ) -> Result<(), Halt<Failure>> {
        ensure_folder(self.system, VERSIONS)?;
        // There is one if an update could not be finished since the start.
        remove_tree(self.system, new, 0)?;
        // Nothing more is read for whoever does not want it to go on.
        let goes_on = Cell::new(true);
        let mut read_on = |offset, into: &mut [u8]| goes_on.get() && read(offset, into);
        let mut tell = |name: &str, done| goes_on.set(goes_on.get() && progress(Stage::Writing, name, done));
        let copied = copy_files(self.system, &head.files, new, &mut read_on, &mut tell);
        if !goes_on.get() {
            return Err(Halt::Stopped);
        }
        copied.map_err(|error| match error {
            CopyError::Unreadable => said!("The update could not be read to its end"),
            CopyError::Changed(name) => said!("The update changed while it was read ({file})", file = Plain(name)),
            CopyError::System(failure) => failure,
        })?;
        self.system.write(&format!("{new}/{SUMS_FILE}"), sums(head).text().as_bytes(), false)?;
        self.system.sync()?;
        match self.holds(new, head, |name, done| progress(Stage::Checking, name, done))? {
            None => Ok(()),
            Some(path) => Err(said!("The disk gives back something else than was written ({path})", path = Plain(path)).into()),
        }
    }

    /// Gives the version that lies in `new` its name.
    fn put_in_place(&mut self, place: &str, new: &str) -> Result<(), Failure> {
        // One that is there already is not whole, or was made anew under the same name.
        // It goes out of the way as something that the next start removes.
        let aside = format!("{place}.old{UNFINISHED}");
        let is_replaced = self.system.find(place)?.is_some();
        if is_replaced {
            remove_tree(self.system, &aside, 0)?;
            self.system.rename(place, &aside)?;
        }
        // The place has to be free on the disk before anything else gets it.
        let is_free = if is_replaced { self.system.sync() } else { Ok(()) };
        if let Err(why) = is_free.and_then(|()| self.system.rename(new, place)) {
            if is_replaced {
                let _ = self.system.rename(&aside, place);
            }
            return Err(why);
        }
        self.system.sync()?;
        if is_replaced {
            let _ = remove_tree(self.system, &aside, 0);
        }
        Ok(())
    }

    /// Removes an update that [`Self::write`] has brought and that nobody wants after all,
    /// as long as nothing says yet that a start is to try it. It loses its name first, so
    /// that what cannot be removed now goes at the next start.
    pub fn take_back(&mut self, update: &Update) -> Result<(), Failure> {
        let place = place(&update.head);
        let aside = place.clone() + UNFINISHED;
        self.system.rename(&place, &aside)?;
        remove_tree(self.system, &aside, 0)?;
        self.system.sync()
    }
}

/// What a version is started with, in its folder. The certificate need not be there.
const START_FILES: [&str; 3] = [KERNEL_FILE, MANAGER_FILE, CERTIFICATE_FILE];

/// The folder of the version that an update brings.
fn place(head: &Head) -> String {
    format!("{VERSIONS}/{}", head.description.version)
}

/// What the file [`SUMS_FILE`] of the version says: the sums of what it is started with.
fn sums(head: &Head) -> Sums {
    let mut sums = Sums::default();
    for name in START_FILES {
        if let Some(file) = head.files.iter().find(|file| file.name == name) {
            sums.add_sum(name, file.sum);
        }
    }
    sums
}

#[cfg(test)]
mod tests;
