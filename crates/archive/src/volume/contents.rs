//! What is in an archive: read once, and shown folder by folder.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_explorer::Files;
use duffos_fs::{FsError, Metadata, WriteMode, path};
use duffos_net::time::Zone;

use super::{Failure, File, Kind, Watch, Work};
use crate::names::{folded, with_slashes};
use crate::tar::{self, Source};
use crate::{ArchiveError, Bytes, Entry, Method, gzip, names, zip};

/// An archive that was opened.
#[derive(Clone, Debug)]
pub struct Contents {
    /// Where it lies.
    pub path: String,
    pub kind: Kind,
    /// Its own length.
    pub size: u64,
    /// Everything in it, in its order.
    pub entries: Vec<Entry>,
    /// Links, devices and the like in a tar, which are not named here.
    pub left_out: usize,
    /// The way to each of the entries as it is shown, folder by folder; none
    /// for one whose name cannot be used.
    pub(super) ways: Vec<Option<String>>,
    /// Where the end of a tar begins, in the bytes that come of it: what is
    /// added to it goes there.
    pub(super) end: u64,
}

/// The name of an entry without what means nothing in it: "./a//b" is "a/b".
pub(super) fn way(name: &str) -> String {
    let mut way = String::with_capacity(name.len());
    for part in with_slashes(name).split('/').filter(|part| !matches!(*part, "" | ".")) {
        if !way.is_empty() {
            way.push('/');
        }
        way.push_str(part);
    }
    way
}

impl Contents {
    /// Opens the archive at `path`. `watch` is told how far that is; only of a
    /// file that is packed with gzip all has to be unpacked for it.
    pub fn read(files: &mut dyn Files, path: &str, zone: Zone, watch: &mut dyn Watch) -> Result<Self, Failure> {
        Self::read_with(&Work::new(files, watch), path, zone)
    }

    pub(super) fn read_with(work: &Work<'_>, path: &str, zone: Zone) -> Result<Self, Failure> {
        let name = path::file_name(path).ok_or(FsError::IsAFolder)?;
        let kind = Kind::of(name).ok_or(Failure::NoKind)?;
        let mut file = File::open(work, path, true)?;
        let size = file.size();
        let list = match kind {
            Kind::Zip => zip::list(&mut file).map(List::of),
            Kind::Tar => list_tar(&mut tar::Plain::new(&mut file), zone),
            Kind::TarGz => gzip::Reader::open(&mut file, u64::MAX).and_then(|mut source| list_tar(&mut source, zone)),
            Kind::Gz => list_gzip(&mut file, Kind::stem(name), zone).map(|entry| List::of(Vec::from([entry]))),
        };
        let List { entries, left_out, end } = list.map_err(|error| work.failure(error))?;
        let ways = entries.iter().map(|entry| names::safe_name(&entry.name).ok().map(|_| way(&entry.name))).collect();
        Ok(Self { path: String::from(path), kind, size, entries, left_out, ways, end })
    }

    /// The entries that lie at one of these ways, or in the folders there: what
    /// somebody has chosen in a list. All of them have to be in `folder`, a way
    /// as well, and an empty one means the top. Behind them, the names at which
    /// there is nothing.
    ///
    /// All names are looked for in one go: of a large archive a hundred thousand
    /// can be chosen, and each of them can be one of as many entries.
    pub fn chosen<'a>(&self, folder: &str, names: &[&'a str]) -> (Vec<usize>, Vec<&'a str>) {
        // Whether something was found there.
        let mut wanted: BTreeMap<String, bool> = names.iter().map(|name| (below(folder, name), false)).collect();
        let mut chosen = Vec::new();
        for (index, way) in self.ways.iter().enumerate() {
            let Some(way) = way else { continue };
            // The top, the folders it lies in, and the thing itself.
            let ends = way.match_indices('/').map(|(at, _)| at);
            let mut is_chosen = false;
            for end in [0].into_iter().chain(ends).chain([way.len()]) {
                if let Some(found) = wanted.get_mut(&way[..end]) {
                    (*found, is_chosen) = (true, true);
                }
            }
            if is_chosen {
                chosen.push(index);
            }
        }
        let missing = names.iter().copied().filter(|name| !wanted[&below(folder, name)]).collect();
        (chosen, missing)
    }

    /// The entry of a file of a folder, as [`Inside`] shows it: of several with
    /// one name the last one, and never a folder that is called so too.
    pub fn file_in(&self, folder: &str, name: &str) -> Option<usize> {
        let wanted = below(folder, name);
        let is_it = |&index: &usize| !self.entries[index].is_dir && self.ways[index].as_ref() == Some(&wanted);
        (0..self.entries.len()).rev().find(is_it)
    }

    /// How many of the entries have a name that cannot be used.
    pub fn refused(&self) -> usize {
        self.ways.iter().filter(|way| way.is_none()).count()
    }
}

/// A name in a folder of the archive.
fn below(folder: &str, name: &str) -> String {
    way(&alloc::format!("{folder}/{name}"))
}

/// What is left of a way behind this one: "b/c" of "a/b/c" behind "a", nothing
/// of "a" itself. `None` if it does not lead there.
pub(super) fn rest_of<'a>(whole: &'a str, front: &str) -> Option<&'a str> {
    if front.is_empty() {
        return Some(whole);
    }
    match whole.strip_prefix(front)? {
        "" => Some(""),
        rest => rest.strip_prefix('/'),
    }
}

/// What was found when an archive was gone through.
struct List {
    entries: Vec<Entry>,
    left_out: usize,
    end: u64,
}

impl List {
    /// For the kinds in which only files and folders are, and which are added to
    /// in another way.
    fn of(entries: Vec<Entry>) -> Self {
        Self { entries, left_out: 0, end: 0 }
    }
}

fn list_tar(source: &mut dyn Source, zone: Zone) -> Result<List, ArchiveError> {
    let mut reader = tar::Reader::new(source, zone);
    let mut entries = Vec::new();
    while let Some(entry) = reader.next_entry()? {
        entries.push(entry);
    }
    Ok(List { entries, left_out: reader.left_out(), end: reader.place() })
}

/// The one file of a gzip. It is called as the archive is, without the ending:
/// that is what whoever has named the archive knows it by. How long it is only
/// shows when it is unpacked.
fn list_gzip(file: &mut dyn Bytes, name: &str, zone: Zone) -> Result<Entry, ArchiveError> {
    let packed = file.size();
    let mut reader = gzip::Reader::open(file, u64::MAX)?;
    let modified = reader.modified(zone);
    let mut piece = alloc::vec![0; crate::PIECE_BYTES];
    let mut size = 0;
    loop {
        match reader.read(&mut piece)? {
            0 => break,
            count => size += count as u64,
        }
    }
    Ok(Entry {
        name: String::from(name),
        is_dir: false,
        size,
        packed,
        modified,
        method: Method::Deflated,
        encrypted: false,
        crc: 0,
        from: 0,
        to: packed,
        along: zip::Along::default(),
    })
}

/// The contents of an archive as a volume that can only be looked at: each thing
/// in its folder. A folder that is only there in the names of its files is one
/// as well.
///
/// The paths begin with `/`, which stands for the top of the archive.
pub struct Inside {
    /// The things of every folder, by the way to it.
    folders: BTreeMap<String, Vec<Metadata>>,
    /// The bytes that each file takes in the archive, by the way to it.
    packed: BTreeMap<String, u64>,
}

/// What nobody can do in an archive that is only shown.
const ONLY_SHOWN: FsError = FsError::NotAllowed(duffos_lang::t!("an archive is only changed by adding to it"));

/// The inside of an archive with nothing in it.
impl Default for Inside {
    fn default() -> Self {
        Self { folders: BTreeMap::from([(String::new(), Vec::new())]), packed: BTreeMap::new() }
    }
}

impl Inside {
    pub fn new(contents: &Contents) -> Self {
        let mut inside = Self::default();
        // Of two things with one name, the one that came later is shown: that
        // is the newer one of a file that was added once more.
        let mut places: BTreeMap<String, usize> = BTreeMap::new();
        for (entry, way) in contents.entries.iter().zip(&contents.ways) {
            let Some(way) = way else { continue };
            let mut front = 0;
            loop {
                let end = way[front..].find('/').map(|at| front + at);
                let is_dir = end.is_some() || entry.is_dir;
                let whole = &way[..end.unwrap_or(way.len())];
                let folder = &way[..front.saturating_sub(1)];
                let found = Metadata {
                    name: String::from(&whole[front..]),
                    is_dir,
                    size: if is_dir { 0 } else { entry.size },
                    modified: entry.modified.filter(|_| end.is_none()),
                };
                inside.put(&mut places, folder, whole, found);
                match end {
                    Some(end) => front = end + 1,
                    None => break,
                }
            }
            if !entry.is_dir {
                inside.packed.insert(way.clone(), entry.packed);
            }
        }
        inside
    }

    /// Puts a thing into a folder, which is there already.
    fn put(&mut self, places: &mut BTreeMap<String, usize>, folder: &str, whole: &str, thing: Metadata) {
        // A folder and a file can have one name in an archive.
        let key = alloc::format!("{whole}{}", if thing.is_dir { "/" } else { "" });
        if thing.is_dir {
            self.folders.entry(String::from(whole)).or_default();
        }
        let things = self.folders.entry(String::from(folder)).or_default();
        match places.get(&key) {
            Some(&place) if things[place].is_dir => {
                // Named by its files so far, and by itself now.
                things[place].modified = thing.modified.or(things[place].modified);
            }
            Some(&place) => things[place] = thing,
            None => {
                places.insert(key, things.len());
                things.push(thing);
            }
        }
    }

    /// The bytes that a file takes in the archive.
    pub fn packed(&self, path: &str) -> Option<u64> {
        self.packed.get(&way(path)).copied()
    }

    /// How many things are in all folders together.
    pub fn count(&self) -> usize {
        self.folders.values().map(Vec::len).sum()
    }
}

impl Files for Inside {
    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
        self.folders.get(&way(path)).cloned().ok_or(FsError::NotFound)
    }

    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError> {
        let way = way(path);
        let (folder, name) = way.rsplit_once('/').unwrap_or(("", &way));
        let things = self.folders.get(folder).ok_or(FsError::NotFound)?;
        things.iter().find(|thing| thing.name == name).cloned().ok_or(FsError::NotFound)
    }

    fn read_at(&mut self, _: &str, _: u64, _: &mut [u8]) -> Result<usize, FsError> {
        Err(ONLY_SHOWN)
    }

    fn write(&mut self, _: &str, _: &[u8], _: WriteMode) -> Result<(), FsError> {
        Err(ONLY_SHOWN)
    }

    fn create_dir(&mut self, _: &str) -> Result<(), FsError> {
        Err(ONLY_SHOWN)
    }

    fn remove(&mut self, _: &str) -> Result<(), FsError> {
        Err(ONLY_SHOWN)
    }

    fn rename(&mut self, _: &str, _: &str) -> Result<(), FsError> {
        Err(ONLY_SHOWN)
    }

    fn sync(&mut self, _: &str) -> Result<(), FsError> {
        Err(ONLY_SHOWN)
    }
}

/// The names at the top of what these entries are, each once, without regard to
/// large letters and small ones.
pub(super) fn tops<'a>(contents: &'a Contents, folder: &str) -> Vec<&'a str> {
    let mut tops: BTreeMap<String, &str> = BTreeMap::new();
    for rest in contents.ways.iter().flatten().filter_map(|way| rest_of(way, folder)).filter(|rest| !rest.is_empty()) {
        let top = rest.split('/').next().unwrap_or(rest);
        tops.entry(folded(top)).or_insert(top);
        // Whoever asks wants to know whether there is one.
        if tops.len() > 1 {
            break;
        }
    }
    tops.into_values().collect()
}
