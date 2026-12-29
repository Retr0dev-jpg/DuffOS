//! A file system in memory that keeps everything a [`FileSystem`] can keep: times,
//! owners and rights. It writes down what it is told, so that a power cut can be tried
//! after each change, and it can fail, be full, and have somebody else at work in it.

use std::collections::BTreeMap;
use std::ops::Range;
use std::rc::Rc;

use duffos_fs::{Access, FileSystem, FsError, Health, Listing, Metadata, Timestamp, VolumeInfo, VolumeKind, WriteMode, path};

use super::moment;

#[derive(Clone, PartialEq, Debug)]
struct Node {
    name: String,
    /// The contents of a file; none for a folder.
    data: Option<Rc<Vec<u8>>>,
    modified: Option<Timestamp>,
    access: Access,
    /// Contents that are not on the medium for certain.
    is_fresh: bool,
}

/// Everything there is, by the path in small letters.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct State(BTreeMap<String, Node>);

fn key(path: &str) -> String {
    path::normalize("/", path).to_lowercase()
}

impl State {
    fn is_folder(&self, key: &str) -> bool {
        key == "/" || self.0.get(key).is_some_and(|node| node.data.is_none())
    }

    /// Whether something can be made at a path.
    fn is_place(&self, path: &str) -> Result<(), FsError> {
        let path = path::normalize("/", path);
        let name = path::file_name(&path).ok_or(FsError::RootFolder)?;
        let above = key(path::parent(&path));
        if !self.is_folder(&above) {
            return Err(if self.0.contains_key(&above) { FsError::NotAFolder } else { FsError::NotFound });
        }
        let is_bad = |ch: char| ch < ' ' || matches!(ch, '"' | '*' | '/' | ':' | '<' | '>' | '?' | '\\' | '|');
        if name.chars().any(is_bad) || name.starts_with(' ') || name.ends_with([' ', '.']) {
            return Err(FsError::InvalidName);
        }
        Ok(())
    }

    fn inside<'s>(&'s self, folder: &str) -> impl Iterator<Item = (&'s String, &'s Node)> {
        let above = if folder == "/" { "/".into() } else { format!("{folder}/") };
        self.0.range(above.clone()..).take_while(move |(key, _)| key.starts_with(&above))
    }

    fn bytes(&self) -> u64 {
        self.0.values().filter_map(|node| node.data.as_ref()).map(|data| data.len() as u64).sum()
    }
}

/// What goes wrong.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fails {
    Never,
    /// The change with this number, counted from zero, and nothing after it.
    Once(usize, FsError),
    /// That one, and from then on everything.
    FromThen(usize, FsError),
    /// The read with this number.
    Read(usize, FsError),
}

/// A path, what is there, its time, and its owner and rights.
pub type Entry = (String, Option<Rc<Vec<u8>>>, Option<Timestamp>, Access);

/// Something that happens in the file system while others use it. It gets the path that
/// was read.
pub type Meddler = Box<dyn FnMut(&str, &mut State)>;

pub struct Memory {
    pub state: State,
    /// What was there after each change, and at which of them everything was on the
    /// medium.
    pub history: Vec<State>,
    pub synced: Vec<usize>,
    pub keeps_history: bool,
    pub fails: Fails,
    changes: usize,
    reads: usize,
    has_failed: bool,
    /// Bytes there is room for.
    pub room: u64,
    /// The seconds the clock shows; it goes on by one with each change.
    pub clock: i64,
    /// Files that cannot be read, and folders that cannot be listed.
    pub unreadable: Vec<(String, FsError)>,
    /// Things that a folder has lost, and why: it is listed without them.
    pub lost: Vec<(String, FsError)>,
    /// Places in files that the disk does not give out: whatever touches one fails.
    pub holes: Vec<(String, Range<u64>, FsError)>,
    pub meddler: Option<Meddler>,
    /// How often contents were asked for, by path.
    pub read: BTreeMap<String, usize>,
}

impl Default for Memory {
    fn default() -> Self {
        Self::new(State::default())
    }
}

impl Memory {
    pub fn new(state: State) -> Self {
        Self {
            state,
            history: Vec::new(),
            synced: Vec::new(),
            keeps_history: false,
            fails: Fails::Never,
            changes: 0,
            reads: 0,
            has_failed: false,
            room: u64::MAX,
            clock: 1_800_000_000,
            unreadable: Vec::new(),
            lost: Vec::new(),
            holes: Vec::new(),
            meddler: None,
            read: BTreeMap::new(),
        }
    }

    pub fn changes(&self) -> usize {
        self.changes
    }

    pub fn reads(&self) -> usize {
        self.reads
    }

    fn change(&mut self) -> Result<(), FsError> {
        let number = self.changes;
        self.changes += 1;
        match self.fails {
            Fails::Once(failed, error) if number == failed => Err(error),
            Fails::FromThen(first, error) if number >= first => {
                self.has_failed = true;
                Err(error)
            }
            _ => Ok(()),
        }
    }

    fn look(&mut self) -> Result<(), FsError> {
        match self.fails {
            Fails::FromThen(_, error) if self.has_failed => Err(error),
            _ => Ok(()),
        }
    }

    fn is_readable(&self, path: &str) -> Result<(), FsError> {
        match self.unreadable.iter().find(|(bad, _)| key(bad) == key(path)) {
            Some((_, error)) => Err(*error),
            None => Ok(()),
        }
    }

    fn changed(&mut self) {
        self.clock += 1;
        if self.keeps_history {
            self.history.push(self.state.clone());
        }
    }

    fn now(&self) -> Option<Timestamp> {
        Some(moment(self.clock))
    }

    /// Makes a file in the state, folders in front of it included.
    pub fn put(&mut self, path: &str, data: &[u8], modified: i64) {
        self.state.put(path, Some(data), modified);
    }

    pub fn put_folder(&mut self, path: &str, modified: i64) {
        self.state.put(path, None, modified);
    }

    pub fn get(&self, path: &str) -> Option<&[u8]> {
        self.state.get(path)
    }

    /// All paths, as they are spelled.
    pub fn paths(&self) -> Vec<String> {
        self.state.paths()
    }

    /// Everything below a folder.
    pub fn tree(&self, folder: &str) -> Vec<Entry> {
        let spelled = self.state.paths();
        let nodes = self.state.0.values();
        spelled
            .into_iter()
            .zip(nodes)
            .filter(|(path, _)| path.starts_with(&format!("{folder}/")))
            .map(|(path, node)| (path[folder.len()..].to_string(), node.data.clone(), node.modified, node.access))
            .collect()
    }
}

impl State {
    pub fn put(&mut self, path: &str, data: Option<&[u8]>, modified: i64) {
        let path = path::normalize("/", path);
        let above = path::parent(&path).to_string();
        if above != "/" && !self.0.contains_key(&key(&above)) {
            self.put(&above, None, modified);
        }
        // Rights that tell one path from the next.
        let mode = path.len() as u16 % 16;
        self.0.insert(
            key(&path),
            Node {
                name: path::file_name(&path).unwrap().into(),
                data: data.map(|data| Rc::new(data.to_vec())),
                modified: Some(moment(modified)),
                access: Access { owner: 1 + path.len() as u32 % 3, mode },
                is_fresh: false,
            },
        );
    }

    /// Changes contents and leaves everything else, the time too.
    pub fn set_data(&mut self, path: &str, data: &[u8]) {
        self.0.get_mut(&key(path)).unwrap().data = Some(Rc::new(data.to_vec()));
    }

    pub fn set_time(&mut self, path: &str, time: Option<Timestamp>) {
        self.0.get_mut(&key(path)).unwrap().modified = time;
    }

    pub fn delete(&mut self, path: &str) {
        let key = key(path);
        let inside = format!("{key}/");
        self.0.retain(|path, _| *path != key && !path.starts_with(&inside));
    }

    pub fn get(&self, path: &str) -> Option<&[u8]> {
        self.0.get(&key(path))?.data.as_ref().map(|data| data.as_slice())
    }

    pub fn paths(&self) -> Vec<String> {
        let mut spelled: BTreeMap<&str, String> = BTreeMap::new();
        let mut paths = Vec::new();
        for (key, node) in &self.0 {
            let above = match path::parent(key) {
                "/" => String::new(),
                above => spelled[above].clone(),
            };
            let path = format!("{above}/{}", node.name);
            spelled.insert(key, path.clone());
            paths.push(path);
        }
        paths
    }

    /// What a power cut can leave where the names are kept in order and the contents are
    /// not: of every file that was written since the last time everything was on the
    /// medium, `left` says what is there.
    pub fn with_fresh_contents(&self, left: &mut dyn FnMut(&[u8]) -> Vec<u8>) -> Self {
        let mut state = self.clone();
        for node in state.0.values_mut().filter(|node| node.is_fresh) {
            if let Some(data) = &mut node.data {
                *data = Rc::new(left(data));
            }
            node.is_fresh = false;
        }
        state
    }

    pub fn has_fresh_contents(&self) -> bool {
        self.0.values().any(|node| node.is_fresh)
    }
}

impl FileSystem for Memory {
    fn list_readable(&mut self, path: &str) -> Result<Listing, FsError> {
        self.look()?;
        let folder = key(path);
        if !self.state.is_folder(&folder) {
            return Err(if self.state.0.contains_key(&folder) { FsError::NotAFolder } else { FsError::NotFound });
        }
        self.is_readable(path)?;
        let skip = if folder == "/" { 1 } else { folder.len() + 1 };
        let lost: Vec<_> = self.lost.iter().map(|(path, why)| (key(path), *why)).collect();
        let mut listing = Listing::whole(Vec::new());
        for (key, node) in self.state.inside(&folder).filter(|(key, _)| !key[skip..].contains('/')) {
            match lost.iter().find(|(lost, _)| lost == key) {
                Some((_, why)) => listing.missing = Some(*why),
                None => listing.entries.push(node.metadata()),
            }
        }
        // A folder does not have them in any order.
        listing.entries.reverse();
        Ok(listing)
    }

    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError> {
        self.look()?;
        match key(path).as_str() {
            "/" => Ok(Metadata { name: "/".into(), is_dir: true, size: 0, modified: None }),
            key => self.state.0.get(key).map(Node::metadata).ok_or(FsError::NotFound),
        }
    }

    fn read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
        self.look()?;
        let number = self.reads;
        self.reads += 1;
        if let Fails::Read(failed, error) = self.fails
            && failed == number
        {
            return Err(error);
        }
        self.is_readable(path)?;
        let is_touched = |hole: &Range<u64>| hole.start < offset + buffer.len() as u64 && offset < hole.end;
        if let Some((.., error)) = self.holes.iter().find(|(bad, hole, _)| key(bad) == key(path) && is_touched(hole)) {
            return Err(*error);
        }
        *self.read.entry(path.into()).or_default() += 1;
        let node = self.state.0.get(&key(path)).ok_or(FsError::NotFound)?;
        let data = node.data.as_ref().ok_or(FsError::IsAFolder)?;
        let from = (offset as usize).min(data.len());
        // Not always as much as was asked for.
        let count = (data.len() - from).min(buffer.len());
        buffer[..count].copy_from_slice(&data[from..from + count]);
        if let Some(meddler) = &mut self.meddler {
            meddler(path, &mut self.state);
        }
        Ok(count)
    }

    fn write(&mut self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError> {
        self.change()?;
        let place = key(path);
        if !self.state.0.contains_key(&place) {
            self.state.is_place(path)?;
        }
        if self.state.is_folder(&place) {
            return Err(FsError::IsAFolder);
        }
        let there = self.state.0.get(&place);
        let old = match (mode, there) {
            (WriteMode::Append, Some(node)) => node.data.as_ref().unwrap().to_vec(),
            _ => Vec::new(),
        };
        let name = there.map_or(path::file_name(path).unwrap().to_string(), |node| node.name.clone());
        let access = there.map_or(Access { owner: 9, mode: 3 }, |node| node.access);
        // It writes what fits, as FAT32 does.
        let others = self.state.bytes() - there.map_or(0, |node| node.data.as_ref().unwrap().len() as u64);
        let room = self.room.saturating_sub(others + old.len() as u64);
        let fits = room.min(data.len() as u64) as usize;
        let contents = Rc::new([&old, &data[..fits]].concat());
        let node = Node { name, data: Some(contents), modified: self.now(), access, is_fresh: true };
        self.state.0.insert(place, node);
        self.changed();
        if fits == data.len() { Ok(()) } else { Err(FsError::NoSpace) }
    }

    fn create_dir(&mut self, path: &str) -> Result<(), FsError> {
        self.change()?;
        let place = key(path);
        if place == "/" || self.state.0.contains_key(&place) {
            return Err(FsError::AlreadyExists);
        }
        self.state.is_place(path)?;
        let name = path::file_name(&path::normalize("/", path)).unwrap().into();
        let node = Node { name, data: None, modified: self.now(), access: Access { owner: 9, mode: 3 }, is_fresh: false };
        self.state.0.insert(place, node);
        self.changed();
        Ok(())
    }

    fn remove(&mut self, path: &str) -> Result<(), FsError> {
        self.change()?;
        let place = key(path);
        if !self.state.0.contains_key(&place) {
            return Err(FsError::NotFound);
        }
        if self.state.inside(&place).next().is_some() {
            return Err(FsError::FolderNotEmpty);
        }
        self.state.0.remove(&place);
        self.changed();
        Ok(())
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        self.change()?;
        if key(from) != key(to) && self.state.0.contains_key(&key(to)) {
            return Err(FsError::AlreadyExists);
        }
        self.moved(from, to, None)
    }

    fn replace(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        self.change()?;
        let old = self.state.0.get(&key(to)).map(|node| (node.name.clone(), node.access));
        if self.state.is_folder(&key(to)) || self.state.is_folder(&key(from)) {
            return Err(FsError::AlreadyExists);
        }
        // Like DuffFS: what takes the place of a file has its name and its rights.
        let (name, access) = old.unzip();
        if let (Some(access), Some(node)) = (access, self.state.0.get_mut(&key(from))) {
            node.access = access;
        }
        self.moved(from, to, name)
    }

    fn sync(&mut self) -> Result<(), FsError> {
        self.change()?;
        for node in self.state.0.values_mut() {
            node.is_fresh = false;
        }
        if self.keeps_history {
            self.history.push(self.state.clone());
            self.synced.push(self.history.len() - 1);
        }
        Ok(())
    }

    fn unmount(&mut self) -> Result<(), FsError> {
        self.sync()
    }

    fn info(&mut self) -> Result<VolumeInfo, FsError> {
        let free_bytes = self.room.saturating_sub(self.state.bytes());
        Ok(VolumeInfo { label: "MEMORY".into(), total_bytes: self.room, free_bytes, cluster_bytes: 1, files: None })
    }

    fn kind(&self) -> VolumeKind {
        VolumeKind::Duff
    }

    fn health(&self) -> Health {
        Health { read_only: None, marked: false, unsynced: false }
    }

    fn access(&mut self, path: &str) -> Result<Access, FsError> {
        self.look()?;
        self.state.0.get(&key(path)).map(|node| node.access).ok_or(FsError::NotFound)
    }

    fn set_access(&mut self, path: &str, access: Access) -> Result<(), FsError> {
        self.change()?;
        self.state.0.get_mut(&key(path)).ok_or(FsError::NotFound)?.access = access;
        self.changed();
        Ok(())
    }

    fn set_modified(&mut self, path: &str, time: Timestamp) -> Result<(), FsError> {
        self.change()?;
        self.state.0.get_mut(&key(path)).ok_or(FsError::NotFound)?.modified = Some(time);
        self.changed();
        Ok(())
    }
}

impl Memory {
    fn moved(&mut self, from: &str, to: &str, name: Option<String>) -> Result<(), FsError> {
        let (from, place) = (key(from), key(to));
        if !self.state.0.contains_key(&from) {
            return Err(FsError::NotFound);
        }
        self.state.is_place(to)?;
        let inside: Vec<String> = self.state.inside(&from).map(|(key, _)| key.clone()).collect();
        let mut node = self.state.0.remove(&from).unwrap();
        node.name = name.unwrap_or(path::file_name(&path::normalize("/", to)).unwrap().into());
        self.state.0.insert(place.clone(), node);
        for key in inside {
            let node = self.state.0.remove(&key).unwrap();
            self.state.0.insert(format!("{place}{}", &key[from.len()..]), node);
        }
        self.changed();
        Ok(())
    }
}

impl Node {
    fn metadata(&self) -> Metadata {
        Metadata {
            name: self.name.clone(),
            is_dir: self.data.is_none(),
            size: self.data.as_ref().map_or(0, |data| data.len() as u64),
            modified: self.modified,
        }
    }
}
