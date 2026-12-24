//! What a volume holds, as the tests keep it in mind.

use std::collections::BTreeMap;

use duffos_fs::{FileSystem, FsError, path};

/// What a path leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    File(Vec<u8>),
    Folder,
}

/// Everything on a volume: lower-case path -> (name as stored, contents).
/// The root folder is not included.
pub type Tree = BTreeMap<String, (String, Node)>;

/// No volume of these tests has as many entries as this. A damaged one may
/// seem to, where a folder leads back to one that it is in.
const TOO_MANY: usize = 5000;

fn try_read_all(volume: &mut (impl FileSystem + ?Sized), path: &str) -> Result<Vec<u8>, FsError> {
    let size = volume.metadata(path)?.size as usize;
    // It grows with what is read: a damaged volume may give a file any size.
    let mut data = Vec::new();
    let mut done = 0;
    while done < size {
        // An odd chunk size: reads must not depend on alignment.
        let chunk = (size - done).min(7001);
        data.resize(done + chunk, 0);
        let read = volume.read_at(path, done as u64, &mut data[done..])?;
        assert_eq!(read, chunk, "short read of {path} at {done}");
        done += read;
    }
    let mut extra = [0u8; 16];
    assert_eq!(volume.read_at(path, size as u64, &mut extra)?, 0, "read past the end of {path}");
    Ok(data)
}

/// The whole contents of a file.
pub fn read_all(volume: &mut (impl FileSystem + ?Sized), path: &str) -> Vec<u8> {
    try_read_all(volume, path).unwrap()
}

/// Everything on a volume that may be damaged.
pub fn try_driver_tree(volume: &mut (impl FileSystem + ?Sized)) -> Result<Tree, FsError> {
    let mut tree = Tree::new();
    let mut pending = vec![String::from("/")];
    while let Some(folder) = pending.pop() {
        for entry in volume.list(&folder)? {
            let path = path::join(&folder, &entry.name);
            // Of two with one name the path leads to one of them only.
            if tree.contains_key(&path.to_lowercase()) || volume.metadata(&path)? != entry {
                return Err(FsError::Corrupt("a name is there twice"));
            }
            let node = if entry.is_dir {
                assert_eq!(entry.size, 0);
                pending.push(path.clone());
                Node::Folder
            } else {
                let data = try_read_all(volume, &path)?;
                assert_eq!(data.len() as u64, entry.size, "{path}");
                Node::File(data)
            };
            tree.insert(path.to_lowercase(), (entry.name, node));
            if tree.len() > TOO_MANY {
                return Err(FsError::Corrupt("there is no end to the folders"));
            }
        }
    }
    Ok(tree)
}

/// Everything on a volume that has to be sound.
pub fn driver_tree(volume: &mut (impl FileSystem + ?Sized)) -> Tree {
    try_driver_tree(volume).unwrap()
}

/// In a few words, what one volume has and the other has not.
pub fn difference(expected: &Tree, found: &Tree) -> String {
    let mut words = Vec::new();
    for (key, (name, node)) in expected {
        match found.get(key) {
            None => words.push(format!("{key} is missing")),
            Some((other, _)) if other != name => words.push(format!("{key} is spelled {other}")),
            Some((_, other)) if other != node => words.push(match (node, other) {
                (Node::File(old), Node::File(new)) => format!("{key} has {} other bytes than its {}", new.len(), old.len()),
                _ => format!("{key} is of another kind"),
            }),
            Some(_) => {}
        }
    }
    words.extend(found.keys().filter(|key| !expected.contains_key(*key)).map(|key| format!("{key} is there")));
    if words.is_empty() { "nothing differs".into() } else { words.join(", ") }
}
