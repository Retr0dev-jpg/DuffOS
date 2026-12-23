//! What the tests of the drivers share: random operations that are held
//! against a model, and a disk that fails a single request.

use std::cell::Cell;
use std::rc::Rc;

use duffos_fs::block::{BlockDevice, BlockError, MemoryDisk};
use duffos_fs::{FileSystem, FsError, WriteMode};

use super::cut::Rng;
use super::cut::model::{Node, Tree};

/// The path of a tree entry in the spelling that is stored on the volume.
pub fn stored_path(tree: &Tree, key: &str) -> String {
    let mut stored = String::new();
    let mut prefix = String::new();
    for component in key.split('/').filter(|component| !component.is_empty()) {
        prefix.push('/');
        prefix.push_str(component);
        stored.push('/');
        stored.push_str(&tree[&prefix].0);
    }
    stored
}

/// Names used by the random tests. Several differ only in case, which must
/// address the same file.
const NAMES: &[&str] = &[
    "a.txt",
    "A.TXT",
    "B.TXT",
    "notes.md",
    "Notes.MD",
    "x",
    "UPPER",
    "lower",
    "data.bin",
    "Mixed Case Name.txt",
    "mixed case name.TXT",
    "a much longer file name that needs several long entries.text",
    "a much longer file name that needs several long entries (copy).text",
    "dots.in.the.name.tar.gz",
    ".hidden",
    "Grüße aus Köln.txt",
    "日本語のファイル.txt",
    "with space",
    "semi;colon+plus,comma.txt",
    "12345678.123",
    "123456789.1234",
];

/// Picks a folder of the model (as key, the root being "") and a name in it.
pub fn random_target(model: &Tree, rng: &mut Rng) -> (String, &'static str, String) {
    let mut folders = vec![String::new()];
    folders.extend(model.iter().filter(|(_, (_, node))| *node == Node::Folder).map(|(key, _)| key.clone()));
    let folder = rng.pick(&folders).clone();
    let name = *rng.pick(NAMES);
    let key = format!("{folder}/{}", name.to_lowercase());
    (folder, name, key)
}

pub fn random_data(rng: &mut Rng) -> Vec<u8> {
    let len = match rng.below(100) {
        0..=9 => 0,
        10..=59 => rng.below(1500),
        60..=91 => rng.below(20_000),
        _ => rng.below(150_000),
    };
    rng.bytes(len)
}

pub fn has_children(model: &Tree, key: &str) -> bool {
    let prefix = format!("{key}/");
    model.range(prefix.clone()..).next().is_some_and(|(other, _)| other.starts_with(&prefix))
}

pub fn folder_count(model: &Tree) -> usize {
    model.values().filter(|(_, node)| *node == Node::Folder).count()
}

/// Performs one random operation with the driver and checks that it behaves
/// as the model says it must.
pub fn driver_operation(volume: &mut impl FileSystem, model: &mut Tree, rng: &mut Rng) {
    let (folder, name, key) = random_target(model, rng);
    // Either spelling of the folder must work.
    let path = if rng.chance(50) {
        format!("{}/{name}", stored_path(model, &folder))
    } else {
        format!("{folder}/{name}")
    };
    let existing = model.get(&key).map(|(_, node)| node.clone());

    match rng.below(100) {
        0..=49 => {
            let mode = if rng.chance(60) { WriteMode::Replace } else { WriteMode::Append };
            let data = random_data(rng);
            let result = volume.write(&path, &data, mode);
            match existing {
                Some(Node::Folder) => assert_eq!(result, Err(FsError::IsAFolder), "{path}"),
                Some(Node::File(mut contents)) => {
                    result.unwrap();
                    if mode == WriteMode::Replace {
                        contents.clear();
                    }
                    contents.extend_from_slice(&data);
                    model.get_mut(&key).unwrap().1 = Node::File(contents);
                }
                None => {
                    result.unwrap();
                    model.insert(key, (name.into(), Node::File(data)));
                }
            }
        }
        50..=59 => {
            let depth = key.matches('/').count();
            if existing.is_none() && (depth > 3 || folder_count(model) >= 10) {
                return;
            }
            let result = volume.create_dir(&path);
            match existing {
                Some(_) => assert_eq!(result, Err(FsError::AlreadyExists), "{path}"),
                None => {
                    result.unwrap();
                    model.insert(key, (name.into(), Node::Folder));
                }
            }
        }
        60..=79 => {
            let result = volume.remove(&path);
            match existing {
                None => assert_eq!(result, Err(FsError::NotFound), "{path}"),
                Some(Node::Folder) if has_children(model, &key) => {
                    assert_eq!(result, Err(FsError::FolderNotEmpty), "{path}")
                }
                Some(_) => {
                    result.unwrap();
                    model.remove(&key);
                }
            }
        }
        80..=91 => {
            let mut buffer = vec![0u8; rng.below(5000) + 1];
            let result = volume.read_at(&path, 0, &mut buffer);
            match existing {
                None => assert_eq!(result, Err(FsError::NotFound), "{path}"),
                Some(Node::Folder) => assert_eq!(result, Err(FsError::IsAFolder), "{path}"),
                Some(Node::File(contents)) => {
                    let offset = rng.below(contents.len() + 1);
                    let read = volume.read_at(&path, offset as u64, &mut buffer).unwrap();
                    assert_eq!(read, buffer.len().min(contents.len() - offset), "{path}");
                    assert_eq!(&buffer[..read], &contents[offset..offset + read], "{path} at {offset}");
                }
            }
        }
        92..=95 => {
            let (to_folder, to_name, to_key) = random_target(model, rng);
            let to_path = format!("{}/{to_name}", stored_path(model, &to_folder));
            let replacing = rng.chance(50);
            let result = if replacing { volume.replace(&path, &to_path) } else { volume.rename(&path, &to_path) };
            match existing {
                None => assert_eq!(result, Err(FsError::NotFound), "{path} to {to_path}"),
                // The thing itself: at most its spelling changes.
                Some(_) if to_key == key => {
                    result.unwrap();
                    model.get_mut(&key).unwrap().0 = to_name.into();
                }
                Some(Node::File(contents)) if replacing && matches!(model.get(&to_key), Some((_, Node::File(_)))) => {
                    result.unwrap();
                    model.remove(&key);
                    // The name stays as it is spelled.
                    model.get_mut(&to_key).unwrap().1 = Node::File(contents);
                }
                Some(_) if model.contains_key(&to_key) => {
                    assert_eq!(result, Err(FsError::AlreadyExists), "{path} to {to_path}")
                }
                Some(Node::Folder) if to_key.starts_with(&format!("{key}/")) => {
                    assert_eq!(result, Err(FsError::IntoItself), "{path} to {to_path}")
                }
                Some(_) => {
                    result.unwrap();
                    // Everything inside goes along.
                    let prefix = format!("{key}/");
                    let moved: Vec<String> =
                        model.keys().filter(|other| **other == key || other.starts_with(&prefix)).cloned().collect();
                    for old in moved {
                        let (stored, node) = model.remove(&old).unwrap();
                        let stored = if old == key { to_name.to_string() } else { stored };
                        model.insert(format!("{to_key}{}", &old[key.len()..]), (stored, node));
                    }
                }
            }
        }
        _ => {
            let listing = volume.list(&format!("{folder}/")).unwrap();
            let mut listed: Vec<(String, bool, u64)> =
                listing.into_iter().map(|entry| (entry.name, entry.is_dir, entry.size)).collect();
            listed.sort();
            let prefix = format!("{folder}/");
            let mut expected: Vec<(String, bool, u64)> = model
                .range(prefix.clone()..)
                .take_while(|(other, _)| other.starts_with(&prefix))
                .filter(|(other, _)| !other[prefix.len()..].contains('/'))
                .map(|(_, (name, node))| match node {
                    Node::Folder => (name.clone(), true, 0),
                    Node::File(contents) => (name.clone(), false, contents.len() as u64),
                })
                .collect();
            expected.sort();
            assert_eq!(listed, expected, "listing of {folder}/");
        }
    }
}

/// A disk on which a single request fails, as with a sector that cannot be
/// read once or a cable that lost contact for a moment. Afterwards it works
/// again.
pub struct GlitchDisk {
    pub inner: MemoryDisk,
    /// Number of requests that still succeed before the one that fails;
    /// `None` when no failure is due.
    pub countdown: Rc<Cell<Option<u64>>>,
    pub error: BlockError,
    /// Whether the write that fails is carried out all the same, and only the
    /// answer is lost.
    pub carried_out: bool,
}

impl GlitchDisk {
    fn admit(&mut self) -> Result<(), BlockError> {
        match self.countdown.get() {
            None => Ok(()),
            Some(0) => {
                self.countdown.set(None);
                Err(self.error)
            }
            Some(left) => {
                self.countdown.set(Some(left - 1));
                Ok(())
            }
        }
    }
}

impl BlockDevice for GlitchDisk {
    fn sector_count(&self) -> u64 {
        self.inner.sector_count()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        self.admit()?;
        self.inner.read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        let answer = self.admit();
        if answer.is_ok() || self.carried_out {
            self.inner.write(lba, data)?;
        }
        answer
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.inner.flush()
    }
}
