//! What the tests of the drivers share: random operations that are held
//! against a model, operations that have to be refused, and a disk that fails
//! a single request.

use std::cell::Cell;
use std::rc::Rc;

use duffos_fs::block::{BlockDevice, BlockError, MemoryDisk, SECTOR_SIZE};
use duffos_fs::{FileSystem, FsError, Timestamp, WriteMode};

use super::cut::Rng;
use super::cut::model::{Node, Tree};
use super::cut::place::put_at;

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

    match rng.below(120) {
        // Bytes at any place, and another length.
        100.. => {
            let length = match &existing {
                Some(Node::File(contents)) => contents.len(),
                _ => 0,
            };
            // Up to so much behind the end of it.
            let gap = *rng.pick(&[0, 300, 5000, 70_000]);
            let at = rng.below(length + 1 + gap);
            let is_writing = rng.chance(60);
            let data = if is_writing { random_data(rng) } else { Vec::new() };
            let result = if is_writing { volume.write_at(&path, at as u64, &data) } else { volume.set_len(&path, at as u64) };
            match existing {
                None => assert_eq!(result, Err(FsError::NotFound), "{path}"),
                Some(Node::Folder) => assert_eq!(result, Err(FsError::IsAFolder), "{path}"),
                Some(Node::File(mut contents)) => {
                    result.unwrap();
                    if is_writing {
                        put_at(&mut contents, at, &data);
                    } else {
                        contents.resize(at, 0);
                    }
                    model.get_mut(&key).unwrap().1 = Node::File(contents);
                }
            }
        }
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

/// Tries what no file system may do. The volume has the folder `/docs` with
/// the file `note.txt` in it, of four bytes, and `/file.txt`. The caller looks
/// whether anything was written.
pub fn refused_operations(volume: &mut impl FileSystem) {
    let replace = WriteMode::Replace;
    let mut buffer = [0u8; 8];
    assert_eq!(volume.list("/missing"), Err(FsError::NotFound));
    assert_eq!(volume.list("/file.txt"), Err(FsError::NotAFolder));
    assert_eq!(volume.list("/file.txt/deeper"), Err(FsError::NotAFolder));
    assert_eq!(volume.metadata("/docs/missing"), Err(FsError::NotFound));
    assert_eq!(volume.metadata("/file.txt/deeper"), Err(FsError::NotAFolder));
    assert_eq!(volume.read_at("/", 0, &mut buffer), Err(FsError::IsAFolder));
    assert_eq!(volume.read_at("/docs", 0, &mut buffer), Err(FsError::IsAFolder));
    assert_eq!(volume.read_at("/missing", 0, &mut buffer), Err(FsError::NotFound));
    assert_eq!(volume.read_at("/file.txt", 0, &mut []), Ok(0));
    assert_eq!(volume.read_at("/file.txt", u64::MAX, &mut buffer), Ok(0));

    assert_eq!(volume.write("/", b"x", replace), Err(FsError::IsAFolder));
    assert_eq!(volume.write("/docs", b"x", WriteMode::Append), Err(FsError::IsAFolder));
    assert_eq!(volume.write("/missing/file", b"x", replace), Err(FsError::NotFound));
    assert_eq!(volume.write("/file.txt/file", b"x", replace), Err(FsError::NotAFolder));
    let bad_names = [
        "a*b", "a?b", "a<b", "a>b", "a|b", "a\"b", "a:b", "a\\b", "tab\tname", " leading", "trailing ", "trailing.",
        "...", "bell\u{7}",
    ];
    for bad in bad_names {
        assert_eq!(volume.write(&format!("/{bad}"), b"x", replace), Err(FsError::InvalidName), "{bad:?}");
        assert_eq!(volume.create_dir(&format!("/docs/{bad}")), Err(FsError::InvalidName), "{bad:?}");
    }
    let too_long = "x".repeat(256);
    assert_eq!(volume.write(&format!("/{too_long}"), b"x", replace), Err(FsError::NameTooLong));
    assert_eq!(volume.create_dir(&format!("/{too_long}")), Err(FsError::NameTooLong));

    for (path, error) in [
        ("/", FsError::IsAFolder),
        ("/docs", FsError::IsAFolder),
        ("/missing", FsError::NotFound),
        ("/missing/file", FsError::NotFound),
        ("/file.txt/file", FsError::NotAFolder),
    ] {
        assert_eq!(volume.write_at(path, 0, b"x"), Err(error), "{path}");
        assert_eq!(volume.set_len(path, 3), Err(error), "{path}");
    }
    for (path, error) in
        [("/", FsError::RootFolder), ("/missing", FsError::NotFound), ("/file.txt/x", FsError::NotAFolder)]
    {
        assert_eq!(volume.set_modified(path, Timestamp::EPOCH), Err(error), "{path}");
    }

    assert_eq!(volume.create_dir("/"), Err(FsError::AlreadyExists));
    assert_eq!(volume.create_dir("/docs"), Err(FsError::AlreadyExists));
    assert_eq!(volume.create_dir("/DOCS/"), Err(FsError::AlreadyExists));
    assert_eq!(volume.create_dir("/file.txt"), Err(FsError::AlreadyExists));
    assert_eq!(volume.create_dir("/missing/new"), Err(FsError::NotFound));
    assert_eq!(volume.create_dir("/file.txt/new"), Err(FsError::NotAFolder));

    assert_eq!(volume.remove("/"), Err(FsError::RootFolder));
    assert_eq!(volume.remove("/docs/.."), Err(FsError::RootFolder));
    assert_eq!(volume.remove("/missing"), Err(FsError::NotFound));
    assert_eq!(volume.remove("/docs"), Err(FsError::FolderNotEmpty));
    assert_eq!(volume.remove("/file.txt/x"), Err(FsError::NotAFolder));

    assert_eq!(volume.replace("/", "/file.txt"), Err(FsError::RootFolder));
    assert_eq!(volume.replace("/file.txt", "/"), Err(FsError::RootFolder));
    assert_eq!(volume.replace("/missing", "/file.txt"), Err(FsError::NotFound));
    assert_eq!(volume.replace("/file.txt", "/missing/file.txt"), Err(FsError::NotFound));
    assert_eq!(volume.replace("/file.txt", "/a:b"), Err(FsError::InvalidName));
    assert_eq!(volume.replace("/file.txt", "/docs"), Err(FsError::AlreadyExists));
    assert_eq!(volume.replace("/docs", "/file.txt"), Err(FsError::AlreadyExists));
    assert_eq!(volume.replace("/docs", "/docs/in itself"), Err(FsError::IntoItself));
    // The file in its own place.
    assert_eq!(volume.replace("/FILE.txt", "/file.txt"), Ok(()));

    // Paths are resolved lexically.
    assert_eq!(volume.metadata("/docs/../file.txt").unwrap().name, "file.txt");
    assert_eq!(volume.metadata("//docs//./note.txt").unwrap().size, 4);
    assert_eq!(volume.metadata("docs/note.txt").unwrap().size, 4);
    assert_eq!(volume.metadata("/../..").unwrap().name, "/");
    assert!(volume.metadata("/").unwrap().is_dir);
}

/// The bytes of a file, collected from the sectors that `runs` names.
pub fn bytes_at(runs: &[(u64, u32)], image: &[u8], size: usize) -> Vec<u8> {
    let mut bytes = Vec::new();
    for &(first, count) in runs {
        let start = first as usize * SECTOR_SIZE;
        bytes.extend_from_slice(&image[start..start + count as usize * SECTOR_SIZE]);
    }
    assert_eq!(bytes.len(), size.next_multiple_of(SECTOR_SIZE), "the sectors the file needs, and no more");
    bytes.truncate(size);
    bytes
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
    /// Whether it can be a flush that fails.
    pub flushes_too: bool,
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
        if self.flushes_too {
            self.admit()?;
        }
        self.inner.flush()
    }
}
