//! What a new system is made of: the system that installs, without what
//! belongs to it alone.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use duffos_fs::access::on_a_new_system;
use duffos_fs::block::SECTOR_SIZE;
use duffos_fs::{Access, FileSystem, FsError, Metadata, Timestamp, VolumeKind, WriteMode, duff, fat32, name, path};
use duffos_lang::{Plain, Say, Speaker, say};
use duffos_pack::versions::{self, UNFINISHED, VERSION_FILE, VERSIONS};
use duffos_pack::{Sha256, Sum};

use crate::efi;
use crate::install::Step;
use crate::people::People;

/// The files that are copied: a volume, or what a program of the system gets to
/// see of one.
pub trait Source {
    fn list(&mut self, folder: &str) -> Result<Vec<Metadata>, FsError>;

    /// Reads from byte `at` on and says how many bytes there were; zero at the
    /// end of the file.
    fn read(&mut self, path: &str, at: u64, into: &mut [u8]) -> Result<usize, FsError>;

    /// Whose a file or a folder is and who may do what with it, if that is
    /// known.
    fn access(&mut self, path: &str) -> Option<Access> {
        let _ = path;
        None
    }

    /// Whose the files are that go along if somebody wants that.
    fn people(&self) -> People {
        People::default()
    }
}

impl<T: FileSystem + ?Sized> Source for T {
    fn list(&mut self, folder: &str) -> Result<Vec<Metadata>, FsError> {
        FileSystem::list(self, folder)
    }

    fn read(&mut self, path: &str, at: u64, into: &mut [u8]) -> Result<usize, FsError> {
        self.read_at(path, at, into)
    }

    fn access(&mut self, path: &str) -> Option<Access> {
        FileSystem::access(self, path).ok()
    }
}

/// Lets a volume that is known only as a [`FileSystem`] be a [`Source`].
pub(crate) struct Volume<'a>(pub &'a mut dyn FileSystem);

impl Source for Volume<'_> {
    fn list(&mut self, folder: &str) -> Result<Vec<Metadata>, FsError> {
        self.0.list(folder)
    }

    fn read(&mut self, path: &str, at: u64, into: &mut [u8]) -> Result<usize, FsError> {
        self.0.read_at(path, at, into)
    }

    fn access(&mut self, path: &str) -> Option<Access> {
        self.0.access(path).ok()
    }
}

/// For whoever repairs a system without having another one at hand.
pub struct NoSource;

impl Source for NoSource {
    fn list(&mut self, _folder: &str) -> Result<Vec<Metadata>, FsError> {
        Err(FsError::NotFound)
    }

    fn read(&mut self, _path: &str, _at: u64, _into: &mut [u8]) -> Result<usize, FsError> {
        Err(FsError::NotFound)
    }
}

/// The folder of the system.
const SYSTEM: &str = "/System";
/// The programs of the system.
pub(crate) const PROGRAMS: &str = "/System/Apps";
/// The registry of the system, and the folder it is in.
pub(crate) const REGISTRY: &str = "/System/Registry/system.txt";
pub(crate) const REGISTRY_FOLDER: &str = "/System/Registry";
/// What the one who uses a computer without accounts has set, other than for the computer.
pub(crate) const USER_REGISTRY: &str = "/System/Registry/user.txt";

/// What says of the folders that belong to a version which one that is, where there is
/// such a folder. That of the programs is the last one: whoever writes them in this
/// order writes it when everything else is there and has been compared, so a volume that
/// has it is whole.
pub(crate) fn version_files() -> impl Iterator<Item = String> {
    versions::FOLDERS.iter().rev().map(|folder| path::join(&versions::place(folder), VERSION_FILE))
}

/// The kernel and the boot manager in the folder of a version, and the certificate there if both
/// are signed for Secure Boot.
pub use duffos_pack::versions::{CERTIFICATE_FILE, KERNEL_FILE, MANAGER_FILE};

/// The path of a file that belongs to a version of the system: [`KERNEL_FILE`],
/// [`MANAGER_FILE`], [`CERTIFICATE_FILE`], or the list of their sums,
/// `duffos_pack::SUMS_FILE`.
pub fn version_file(version: &str, name: &str) -> String {
    [VERSIONS, "/", version, "/", name].concat()
}

/// What no other system gets. Logs and the files of the program that unpacks
/// packages speak of the system they are from, and what lies in the bin is not
/// wanted any more. The two secrets tell one system from every other. What the
/// firmware has done was done to the system that asked it. Keys and passwords
/// for something else stay where the system keeps them closed: the new disk can be read
/// in any computer. The icon of a live medium is for installing from there.
const NEVER: [&str; 10] = [
    "/System/Logs",
    "/System/Installer",
    "/System/Recycle",
    "/System/random seed",
    "/System/network secret",
    "/System/firmware.txt",
    "/System/firmware-once.txt",
    "/System/Registry/secret.txt",
    // The text that was to take its place, if that could not be written to its end.
    "/System/Registry/secret.new",
    LIVE_ICON,
];
/// The icon of the program that installs, which the desktop of a live medium has.
pub const LIVE_ICON: &str = "/Home/Desktop/Install DuffOS.link";
/// The folder in which each user has his settings and an own bin, and what that is called.
pub(crate) const USERS: &str = "/System/Users";
const BIN: &str = "Recycle";
/// What people have made of the system. It goes along if they want it to.
const PERSONAL: [&str; 3] = [REGISTRY_FOLDER, USERS, "/System/settings.txt"];
/// What lies beside the folder of the system and is a part of it.
const BESIDE: [&str; 3] = ["/docs", "/samples", "/readme.txt"];
/// For files nobody needs after the next start.
const TEMPORARY: &str = "/tmp";
/// The folders of a new system. The one of the desktop is not among them: the
/// system makes it at its first start, with everything that is on a new one.
pub(crate) const NEW_HOME: [&str; 3] = ["/Home", "/Home/Documents", "/Home/Pictures"];

/// Whether `path` is `folder` or in it. A volume does not tell small letters
/// from large ones.
pub(crate) fn is_in(path: &str, folder: &str) -> bool {
    path.get(..folder.len()).is_some_and(|start| start.eq_ignore_ascii_case(folder))
        && matches!(path.as_bytes().get(folder.len()), None | Some(b'/'))
}

/// Whether a repair compares this with the files of `version` and puts it back if it is
/// not the same.
pub(crate) fn belongs_to_version(path: &str, version: &str) -> bool {
    versions::FOLDERS.iter().any(|folder| is_in(path, &versions::place(folder))) || is_in(path, &path::join(VERSIONS, version))
}

/// Which files are copied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Which<'a> {
    /// The system with this version and nothing personal.
    System(&'a str),
    /// The same with everything people have on it.
    Everything(&'a str),
}

impl Which<'_> {
    fn has(self, path: &str) -> bool {
        let (version, along) = match self {
            Which::System(version) => (version, false),
            Which::Everything(version) => (version, true),
        };
        // Which version it is will be said when all of it is there.
        if NEVER.iter().any(|never| is_in(path, never)) || version_files().any(|file| is_in(path, &file)) {
            return false;
        }
        if is_in(path, USERS) && path.split('/').nth(4).is_some_and(|name| name.eq_ignore_ascii_case(BIN)) {
            return false;
        }
        if is_in(path, TEMPORARY) {
            return path.len() == TEMPORARY.len();
        }
        if is_in(path, VERSIONS) {
            // The others are there to go back to. A new system has no version
            // before it.
            return path.split('/').nth(3).is_none_or(|name| name.eq_ignore_ascii_case(version));
        }
        along
            || is_in(path, SYSTEM) && !PERSONAL.iter().any(|personal| is_in(path, personal))
            || BESIDE.iter().any(|beside| is_in(path, beside))
    }
}

/// A file or folder that is copied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Item {
    pub path: String,
    pub is_dir: bool,
    pub bytes: u64,
    pub modified: Option<Timestamp>,
}

/// What went wrong with a file, and on which side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CopyError {
    From(String, FsError),
    To(String, FsError),
    /// The disk gives back something else than was written.
    Differs(String),
    /// The person wants no more of it.
    Stopped,
}

/// Everything that is copied, each folder before what is in it. The error has
/// the path of what was not given out.
pub(crate) fn items(source: &mut dyn Source, which: Which<'_>) -> Result<Vec<Item>, (String, FsError)> {
    /// Bytes in the longest path. On a volume that is damaged a folder can be in
    /// itself, and then there is no end to it.
    const LONGEST_PATH: usize = 4096;
    let mut items: Vec<Item> = Vec::new();
    let mut folders = Vec::from([String::from("/")]);
    while let Some(folder) = folders.pop() {
        let entries = match source.list(&folder) {
            Ok(entries) => entries,
            Err(error) => return Err((folder, error)),
        };
        for entry in entries {
            let path = path::join(&folder, &entry.name);
            if !which.has(&path) {
                continue;
            }
            if path.len() > LONGEST_PATH {
                return Err((path, FsError::NameTooLong));
            }
            if entry.is_dir {
                folders.push(path.clone());
            }
            items.push(Item { path, is_dir: entry.is_dir, bytes: entry.size, modified: entry.modified });
        }
    }
    Ok(items)
}

/// How much there is to copy. [`survey`] finds out, and the plan rests on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Load {
    /// The version that is installed.
    pub version: String,
    /// Whether the files and settings of the people who use it go along, and whose
    /// those are.
    pub along: bool,
    pub people: People,
    pub files: u64,
    pub folders: u64,
    pub bytes: u64,
    /// The largest file, and how large it is.
    pub largest: (String, u64),
    /// The file or folder with the longest name, and how many bytes that has in UTF-8.
    pub longest: (String, usize),
    /// A file or folder with a name that this system gives to none, such as one that begins
    /// with a blank. Another system has made it on a volume with FAT32, and no new volume
    /// takes it.
    pub misnamed: Option<String>,
    /// A folder with more in it than one can have on FAT32.
    pub overfull: Option<String>,
    /// Bytes of the files that start it.
    pub boot: u64,
    /// Whose key these are signed with for Secure Boot, if it is one for all of them.
    pub signer: Option<String>,
}

impl Load {
    /// Bytes a volume of this kind must have for all of it and to work with. Files begin
    /// with a cluster, and those are 64 KiB at most; the volume keeps books about itself,
    /// which take less than one part in fifty, or fit into what there is to work with. A
    /// volume with DuffFS has room for as many files as its size says, however small they
    /// are, so very many need a large one.
    pub(crate) fn room(&self, kind: VolumeKind) -> u64 {
        const TO_WORK_WITH: u64 = 64 * 1024 * 1024;
        /// Files that can be made on the new volume, and one more for every fifty.
        const MORE_FILES: u64 = 1024;
        let things = self.files + self.folders;
        let contents = self.bytes.saturating_add(things.saturating_mul(64 * 1024));
        let contents = contents.saturating_add(contents / 50).saturating_add(TO_WORK_WITH);
        match kind {
            VolumeKind::Fat32 => contents,
            VolumeKind::Duff => {
                let sectors = duff::sectors_for(things.saturating_add(things / 50).saturating_add(MORE_FILES));
                contents.max(sectors.saturating_mul(SECTOR_SIZE as u64))
            }
        }
    }
}

/// Why there is nothing to install from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoLoad {
    /// This file or folder was not given out.
    Unread(String, FsError),
    /// The boot files of the version are not there.
    Boot(efi::NoBootFiles),
}

impl Say for NoLoad {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            NoLoad::Unread(path, error) => {
                say!(to, "{path} cannot be read: {error}", path = Plain(path), error = error)
            }
            NoLoad::Boot(why) => why.say(to),
        }
    }
}

/// Looks at what would be copied: the system of `version`, the one that runs,
/// and with `along` what people have on it.
pub fn survey(source: &mut dyn Source, version: &str, along: bool) -> Result<Load, NoLoad> {
    // Without these the rest is of no use, and it is better to know before
    // anything is erased.
    let boot = efi::BootFiles::read(source, version).map_err(NoLoad::Boot)?;
    let items = items(source, Which::of(version, along)).map_err(|(path, error)| NoLoad::Unread(path, error))?;
    let mut load = Load {
        version: version.into(),
        along,
        people: source.people(),
        files: 0,
        folders: 0,
        bytes: 0,
        largest: (String::new(), 0),
        longest: (String::new(), 0),
        misnamed: None,
        overfull: None,
        boot: boot.bytes(),
        signer: boot.signer(),
    };
    // What is in a folder comes one after the other.
    for inside in items.chunk_by(|one, next| path::parent(&one.path) == path::parent(&next.path)) {
        let names = inside.iter().filter_map(|item| path::file_name(&item.path));
        if load.overfull.is_none() && !fat32::fit_in_a_folder(names) {
            load.overfull = Some(path::parent(&inside[0].path).into());
        }
    }
    for item in items {
        let name = path::file_name(&item.path).unwrap_or_default();
        if load.misnamed.is_none() && name::validate(name).is_err() {
            load.misnamed = Some(item.path.clone());
        }
        if name.len() > load.longest.1 {
            load.longest = (item.path.clone(), name.len());
        }
        if item.is_dir {
            load.folders += 1;
            continue;
        }
        load.files += 1;
        load.bytes = load.bytes.saturating_add(item.bytes);
        if item.bytes >= load.largest.1 {
            load.largest = (item.path, item.bytes);
        }
    }
    Ok(load)
}

impl<'a> Which<'a> {
    pub fn of(version: &'a str, along: bool) -> Self {
        if along { Which::Everything(version) } else { Which::System(version) }
    }
}

/// Bytes that are read and written at once.
const PIECE: usize = 256 * 1024;

/// The sum of a file, which `read` gives out piece by piece.
fn sum_of<E>(piece: &mut [u8], mut read: impl FnMut(u64, &mut [u8]) -> Result<usize, E>) -> Result<Sum, E> {
    let mut sum = Sha256::new();
    let mut at = 0;
    loop {
        let bytes = read(at, piece)?;
        if bytes == 0 {
            return Ok(sum.finish());
        }
        sum.update(&piece[..bytes]);
        at += bytes as u64;
    }
}

/// How far a step is of which every file is a part, and whether it goes on.
struct Progress<'a> {
    step: Step,
    /// Bytes of the files that are finished, and of all of them.
    done: u64,
    total: u64,
    say: &'a mut dyn FnMut(Step, u64, u64),
    stop: &'a mut dyn FnMut() -> bool,
}

impl Progress<'_> {
    /// Asks whether to go on, and says how far it is: `at` bytes of a file that had
    /// `size` when the files were counted. A file can take minutes, and can have grown
    /// since then.
    fn go_on(&mut self, at: u64, size: u64) -> Result<(), CopyError> {
        if (self.stop)() {
            return Err(CopyError::Stopped);
        }
        (self.say)(self.step, self.done + at.min(size), self.total);
        Ok(())
    }

    fn finish(&mut self, size: u64) {
        self.done += size;
        (self.say)(self.step, self.done, self.total);
    }
}

/// Lets `new` belong to whom `path` of the source belongs, with the same rights:
/// otherwise the files of one person would be open to all others, or closed to
/// the one they are of. Where the source keeps no rights, the folders of the system
/// get those they have on every new one, and the rest has them from its folder.
fn hand_over(source: &mut dyn Source, path: &str, target: &mut dyn FileSystem, new: &str) -> Result<(), FsError> {
    let Some(access) = source.access(path).or_else(|| on_a_new_system(path)) else {
        return Ok(());
    };
    match target.set_access(new, access) {
        // A file system without rights has no place for them.
        Ok(()) | Err(FsError::Unsupported(_)) => Ok(()),
        Err(error) => Err(error),
    }
}

/// Writes a file of the source as `new` and returns the sum of what was read.
/// `go_on` hears how much of it is written, before each piece.
fn copy_file(
    source: &mut dyn Source,
    item: &Item,
    target: &mut dyn FileSystem,
    new: &str,
    piece: &mut [u8],
    go_on: &mut dyn FnMut(u64) -> Result<(), CopyError>,
) -> Result<Sum, CopyError> {
    let from = |error| CopyError::From(item.path.clone(), error);
    let to = |error| CopyError::To(item.path.clone(), error);
    let mut sum = Sha256::new();
    let mut at = 0;
    loop {
        go_on(at)?;
        let bytes = source.read(&item.path, at, piece).map_err(from)?;
        if bytes > 0 || at == 0 {
            let mode = if at == 0 { WriteMode::Replace } else { WriteMode::Append };
            target.write(new, &piece[..bytes], mode).map_err(to)?;
        }
        if bytes == 0 {
            break;
        }
        sum.update(&piece[..bytes]);
        at += bytes as u64;
    }
    if let Some(time) = item.modified {
        match target.set_modified(new, time) {
            // A file system that cannot do this gives every file the time of
            // the installation, which harms nobody.
            Ok(()) | Err(FsError::Unsupported(_)) => {}
            Err(error) => return Err(to(error)),
        }
    }
    hand_over(source, &item.path, target, new).map_err(to)?;
    Ok(sum.finish())
}

/// Copies everything onto a new volume, reads it back, and says how many files
/// there were. Ends early when `stop` says so.
pub(crate) fn copy(
    source: &mut dyn Source,
    which: Which<'_>,
    target: &mut dyn FileSystem,
    say: &mut dyn FnMut(Step, u64, u64),
    stop: &mut dyn FnMut() -> bool,
) -> Result<u64, CopyError> {
    let items = items(source, which).map_err(|(path, error)| CopyError::From(path, error))?;
    let total = items.iter().map(|item| item.bytes).sum();
    let mut piece = vec![0; PIECE];
    let mut sums = Vec::new();
    say(Step::Copy, 0, total);
    let mut progress = Progress { step: Step::Copy, done: 0, total, say: &mut *say, stop: &mut *stop };
    for item in &items {
        if item.is_dir {
            let to = |error| CopyError::To(item.path.clone(), error);
            target.create_dir(&item.path).map_err(to)?;
            hand_over(source, &item.path, target, &item.path).map_err(to)?;
            continue;
        }
        let copied = copy_file(source, item, target, &item.path, &mut piece, &mut |at| progress.go_on(at, item.bytes));
        match copied {
            Ok(sum) => sums.push((item, sum)),
            // People go on working while this runs, and have removed it. Half of it may
            // be there already.
            Err(CopyError::From(path, FsError::NotFound)) if !is_in(&path, SYSTEM) => match target.remove(&path) {
                Ok(()) | Err(FsError::NotFound) => {}
                Err(error) => return Err(CopyError::To(path, error)),
            },
            Err(error) => return Err(error),
        }
        progress.finish(item.bytes);
    }
    target.sync().map_err(|error| CopyError::To("/".into(), error))?;

    say(Step::Compare, 0, total);
    let mut progress = Progress { step: Step::Compare, done: 0, total, say, stop };
    for (item, sum) in &sums {
        let found = sum_of(&mut piece, |at, into| {
            progress.go_on(at, item.bytes)?;
            target.read_at(&item.path, at, into).map_err(|error| CopyError::To(item.path.clone(), error))
        })?;
        if found != *sum {
            return Err(CopyError::Differs(item.path.clone()));
        }
        progress.finish(item.bytes);
    }
    Ok(sums.len() as u64)
}

/// What [`renew`] puts there.
fn system_items(source: &mut dyn Source, version: &str) -> Result<Vec<Item>, CopyError> {
    let mut items = items(source, Which::System(version)).map_err(|(path, error)| CopyError::From(path, error))?;
    items.retain(|item| is_in(&item.path, SYSTEM));
    Ok(items)
}

/// Whether [`renew`] has the room it needs on a volume: each file is there twice
/// until the new one is whole, and may be larger than the one before.
pub(crate) fn has_room(source: &mut dyn Source, version: &str, target: &mut dyn FileSystem) -> Result<bool, CopyError> {
    /// Clusters by which folders may grow.
    const FOR_FOLDERS: u64 = 16;
    let volume = target.info().map_err(|error| CopyError::To("/".into(), error))?;
    let cluster = volume.cluster_bytes.max(1) as u64;
    // What is taken in between, and the most that ever is.
    let (mut taken, mut most) = (0i64, 0);
    for item in system_items(source, version)?.iter().filter(|item| !item.is_dir) {
        let before = match target.metadata(&item.path) {
            Ok(file) => file.size,
            Err(FsError::NotFound | FsError::NotAFolder) => 0,
            Err(error) => return Err(CopyError::To(item.path.clone(), error)),
        };
        let new = item.bytes.next_multiple_of(cluster) as i64;
        most = most.max(taken + new);
        taken += new - before.next_multiple_of(cluster) as i64;
    }
    Ok(most as u64 + FOR_FOLDERS * cluster <= volume.free_bytes)
}

/// The folders that are kept for this version on a volume because another one ran
/// last. The next start of it puts them in their place, by the same rule.
pub(crate) fn folders_kept(target: &mut dyn FileSystem, version: &str) -> Result<Vec<&'static str>, CopyError> {
    let mut kept = Vec::new();
    for folder in versions::FOLDERS {
        let (place, of_it) = (versions::place(folder), versions::kept(version, folder));
        let here = whose(target, &place).map_err(|error| CopyError::To(place, error))?;
        let own = whose(target, &of_it).map_err(|error| CopyError::To(of_it, error))?.flatten();
        let own_is_kept = own.is_some_and(|own| own.eq_ignore_ascii_case(version));
        if matches!(
            versions::next_step(version, here.as_ref().map(Option::as_deref), own_is_kept),
            versions::Step::PutAway { .. } | versions::Step::TakeOut
        ) {
            kept.push(folder);
        }
    }
    Ok(kept)
}

/// Whether a folder of a version is there, and which one it says it is of.
pub(crate) fn whose(volume: &mut dyn FileSystem, folder: &str) -> Result<Option<Option<String>>, FsError> {
    match volume.metadata(folder) {
        Ok(found) if found.is_dir => {}
        Ok(_) | Err(FsError::NotFound | FsError::NotAFolder) => return Ok(None),
        Err(error) => return Err(error),
    }
    let mut text = [0; 64];
    match volume.read_at(&path::join(folder, VERSION_FILE), 0, &mut text) {
        Ok(read) => Ok(Some(versions::version_in(&text[..read]).map(String::from))),
        Err(FsError::NotFound) => Ok(Some(None)),
        Err(error) => Err(error),
    }
}

/// Makes the folder of the system on a volume what it is in the source. Files
/// that are the same stay as they are; the others are replaced when the new one
/// is whole. Says how many files were not as they should be. `kept`: folders that
/// are not in their place, see [`folders_kept`].
pub(crate) fn renew(
    source: &mut dyn Source,
    version: &str,
    target: &mut dyn FileSystem,
    kept: &[&str],
    say: &mut dyn FnMut(Step, u64, u64),
) -> Result<u64, CopyError> {
    let mut items: Vec<(Item, String)> = Vec::new();
    for item in system_items(source, version)? {
        let folder = kept.iter().find(|folder| is_in(&item.path, &versions::place(folder)));
        let place = match folder {
            Some(folder) => [&versions::kept(version, folder), &item.path[versions::place(folder).len()..]].concat(),
            None => item.path.clone(),
        };
        items.push((item, place));
    }
    let total = items.iter().map(|(item, _)| item.bytes).sum();
    let mut piece = vec![0; PIECE];
    let (mut done, mut renewed) = (0, 0);
    say(Step::Compare, 0, total);
    for (item, place) in &items {
        let to = |error| CopyError::To(place.clone(), error);
        if item.is_dir {
            match target.create_dir(place) {
                Ok(()) | Err(FsError::AlreadyExists) => {}
                Err(error) => return Err(to(error)),
            }
            continue;
        }
        let wanted = sum_of(&mut piece, |at, into| source.read(&item.path, at, into))
            .map_err(|error| CopyError::From(item.path.clone(), error))?;
        // One that cannot be read is as good as none.
        let found = sum_of(&mut piece, |at, into| target.read_at(place, at, into));
        if found != Ok(wanted) {
            let new = [place, ".new"].concat();
            // A repair that was begun is finished.
            if let Err(error) = copy_file(source, item, target, &new, &mut piece, &mut |_| Ok(())) {
                // What is there of it takes room, and there may be none left.
                let _ = target.remove(&new);
                return Err(error);
            }
            target.sync().map_err(to)?;
            if sum_of(&mut piece, |at, into| target.read_at(&new, at, into)).map_err(to)? != wanted {
                // If it stays, the next attempt writes over it.
                let _ = target.remove(&new);
                return Err(CopyError::Differs(place.clone()));
            }
            target.replace(&new, place).map_err(to)?;
            renewed += 1;
        }
        done += item.bytes;
        say(Step::Compare, done, total);
    }

    // Programs of another version, which this one does not have.
    let folder = if kept.contains(&versions::PROGRAMS) { versions::kept(version, versions::PROGRAMS) } else { PROGRAMS.into() };
    let programs = target.list(&folder).map_err(|error| CopyError::To(folder.clone(), error))?;
    for program in programs.iter().filter(|program| !program.is_dir && !program.name.eq_ignore_ascii_case(VERSION_FILE)) {
        let path = path::join(&folder, &program.name);
        if !items.iter().any(|(_, place)| place.eq_ignore_ascii_case(&path)) {
            target.remove(&path).map_err(|error| CopyError::To(path, error))?;
            renewed += 1;
        }
    }
    target.sync().map_err(|error| CopyError::To("/".into(), error))?;
    Ok(renewed)
}

/// The files of the version that `source` runs, as an update brings them, each with its
/// place in the folder of the version: what starts it, and the folders that belong to it.
fn version_items(source: &mut dyn Source, version: &str) -> Result<Vec<(Item, String)>, CopyError> {
    let start = path::join(VERSIONS, version);
    let mut found = Vec::new();
    for item in system_items(source, version)? {
        let own = versions::FOLDERS.iter().find_map(|folder| {
            let place = versions::place(folder);
            is_in(&item.path, &place).then(|| [folder, &item.path[place.len()..]].concat())
        });
        // Only the files: a folder there is one of the programs of a version that does
        // not run.
        let of_start = item.path.get(start.len() + 1..).filter(|name| is_in(&item.path, &start) && !name.contains('/'));
        match (own, of_start) {
            (Some(place), _) => found.push((item, place)),
            (None, Some(name)) if !item.is_dir => {
                let name = name.into();
                found.push((item, name));
            }
            _ => {}
        }
    }
    Ok(found)
}

/// Brings the version that `source` runs to a volume that keeps another one, without
/// touching anything of that: into the folder of the version, where the first start with
/// its kernel finds it. The folder gets its name when everything in it was read back.
pub(crate) fn bring(
    source: &mut dyn Source,
    version: &str,
    target: &mut dyn FileSystem,
    say: &mut dyn FnMut(Step, u64, u64),
) -> Result<(), CopyError> {
    let new = [&path::join(VERSIONS, version), UNFINISHED].concat();
    let brought = bring_as(&new, source, version, target, say);
    if brought.is_err() {
        // It is of no use. What cannot be removed now is removed by the next start.
        let _ = remove_all(target, &new).and_then(|()| target.sync());
    }
    brought
}

/// The same, with the name that the folder has until it is whole.
fn bring_as(
    new: &str,
    source: &mut dyn Source,
    version: &str,
    target: &mut dyn FileSystem,
    say: &mut dyn FnMut(Step, u64, u64),
) -> Result<(), CopyError> {
    /// Clusters that the folders take, and that somebody can go on working with.
    const TO_SPARE: u64 = 256;
    let to = |path: &str, error| CopyError::To(path.into(), error);
    let place = path::join(VERSIONS, version);
    // What a cut has left the last time. The next start of the system would remove it.
    remove_all(target, new).map_err(|error| to(new, error))?;

    let items = version_items(source, version)?;
    let total = items.iter().map(|(item, _)| item.bytes).sum();
    let volume = target.info().map_err(|error| to("/", error))?;
    let cluster = u64::from(volume.cluster_bytes.max(1));
    let needs: u64 = items.iter().map(|(item, _)| item.bytes.next_multiple_of(cluster) + cluster).sum();
    if needs + TO_SPARE * cluster > volume.free_bytes {
        return Err(to("/", FsError::NoSpace));
    }

    for folder in [VERSIONS, new] {
        match target.create_dir(folder) {
            Ok(()) | Err(FsError::AlreadyExists) => {}
            Err(error) => return Err(to(folder, error)),
        }
    }
    let mut piece = vec![0; PIECE];
    let mut sums = Vec::new();
    let mut done = 0;
    say(Step::Copy, 0, total);
    for (item, name) in &items {
        let path = path::join(new, name);
        if item.is_dir {
            target.create_dir(&path).map_err(|error| to(&path, error))?;
            hand_over(source, &item.path, target, &path).map_err(|error| to(&path, error))?;
            continue;
        }
        let sum = copy_file(source, item, target, &path, &mut piece, &mut |at| {
            say(Step::Copy, done + at.min(item.bytes), total);
            Ok(())
        })?;
        done += item.bytes;
        sums.push((path, item.bytes, sum));
    }
    for folder in versions::FOLDERS {
        if items.iter().any(|(item, name)| item.is_dir && name.as_str() == folder) {
            let path = path::join(&path::join(new, folder), VERSION_FILE);
            let text = versions::version_text(version);
            target.write(&path, text.as_bytes(), WriteMode::Replace).map_err(|error| to(&path, error))?;
            sums.push((path, text.len() as u64, Sha256::of(text.as_bytes())));
        }
    }
    target.sync().map_err(|error| to("/", error))?;

    say(Step::Compare, 0, total);
    let mut done = 0;
    for (path, bytes, sum) in &sums {
        let found = sum_of(&mut piece, |at, into| target.read_at(path, at, into)).map_err(|error| to(path, error))?;
        if found != *sum {
            return Err(CopyError::Differs(path.clone()));
        }
        done += bytes;
        say(Step::Compare, done.min(total), total);
    }

    // One of the same version that is there already, from an update that was left again,
    // goes out of the way under a name that the next start removes.
    let aside = [&place, ".old", UNFINISHED].concat();
    if efi::exists(target, &place).map_err(|error| to(&place, error))? {
        remove_all(target, &aside).map_err(|error| to(&aside, error))?;
        target.rename(&place, &aside).map_err(|error| to(&place, error))?;
        target.sync().map_err(|error| to("/", error))?;
    }
    target.rename(new, &place).map_err(|error| to(&place, error))?;
    target.sync().map_err(|error| to("/", error))?;
    remove_all(target, &aside).map_err(|error| to(&aside, error))
}

/// Removes a folder with everything in it. That there is none is fine.
fn remove_all(volume: &mut dyn FileSystem, folder: &str) -> Result<(), FsError> {
    let entries = match volume.list(folder) {
        Err(FsError::NotFound) => return Ok(()),
        entries => entries?,
    };
    for entry in entries {
        let path = path::join(folder, &entry.name);
        if entry.is_dir { remove_all(volume, &path)? } else { volume.remove(&path)? }
    }
    volume.remove(folder)
}
