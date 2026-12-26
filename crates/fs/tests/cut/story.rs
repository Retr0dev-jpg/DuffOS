//! What is done with a volume, one step after the other.

use std::fmt;

use duffos_fs::{FileSystem, FsError, WriteMode, path};

use super::Rng;
use super::model::{Node, Tree};
use super::place::put_at;

/// A step. Each of them has to succeed.
#[derive(Clone)]
pub enum Step {
    /// Writes a file anew.
    Write(String, Vec<u8>),
    Append(String, Vec<u8>),
    /// Changes bytes of a file where they are, from this place on.
    Overwrite(String, usize, Vec<u8>),
    /// Writes to a file from this place on, over what is there and behind it.
    WriteAt(String, usize, Vec<u8>),
    /// Gives a file another length.
    SetLen(String, usize),
    CreateDir(String),
    Remove(String),
    Rename(String, String),
    Replace(String, String),
    Sync,
    Settle,
}

impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Step::Write(path, data) => write!(f, "write {path} ({} bytes)", data.len()),
            Step::Append(path, data) => write!(f, "append to {path} ({} bytes)", data.len()),
            Step::Overwrite(path, at, data) => write!(f, "overwrite {path} ({} bytes at {at})", data.len()),
            Step::WriteAt(path, at, data) => write!(f, "change {path} ({} bytes at {at})", data.len()),
            Step::SetLen(path, size) => write!(f, "cut {path} to {size} bytes"),
            Step::CreateDir(path) => write!(f, "make {path}"),
            Step::Remove(path) => write!(f, "remove {path}"),
            Step::Rename(from, to) => write!(f, "rename {from} to {to}"),
            Step::Replace(from, to) => write!(f, "replace {to} by {from}"),
            Step::Sync => f.write_str("sync"),
            Step::Settle => f.write_str("settle"),
        }
    }
}

/// What a tree has at a path.
fn enter(tree: &mut Tree, path: &str, node: Node) {
    let name = path::file_name(path).unwrap().to_string();
    match tree.get_mut(&path.to_lowercase()) {
        Some((_, old)) => *old = node,
        None => {
            tree.insert(path.to_lowercase(), (name, node));
        }
    }
}

impl Step {
    /// Takes the step on a volume.
    pub fn take(&self, volume: &mut dyn FileSystem) -> Result<(), FsError> {
        match self {
            Step::Write(path, data) => volume.write(path, data, WriteMode::Replace),
            Step::Append(path, data) => volume.write(path, data, WriteMode::Append),
            Step::Overwrite(path, at, data) => volume.overwrite(path, *at as u64, data),
            Step::WriteAt(path, at, data) => volume.write_at(path, *at as u64, data),
            Step::SetLen(path, size) => volume.set_len(path, *size as u64),
            Step::CreateDir(path) => volume.create_dir(path),
            Step::Remove(path) => volume.remove(path),
            Step::Rename(from, to) => volume.rename(from, to),
            Step::Replace(from, to) => volume.replace(from, to),
            Step::Sync => volume.sync(),
            Step::Settle => volume.settle(),
        }
    }

    /// Does the same to what the tests keep in mind.
    fn imagine(&self, tree: &mut Tree) {
        let contents = |tree: &Tree, path: &str| match tree.get(&path.to_lowercase()) {
            Some((_, Node::File(contents))) => contents.clone(),
            _ => Vec::new(),
        };
        match self {
            Step::Write(path, data) => enter(tree, path, Node::File(data.clone())),
            Step::Append(path, data) => {
                let contents = [contents(tree, path).as_slice(), data].concat();
                enter(tree, path, Node::File(contents));
            }
            Step::Overwrite(path, at, data) => {
                let mut contents = contents(tree, path);
                contents[*at..*at + data.len()].copy_from_slice(data);
                enter(tree, path, Node::File(contents));
            }
            Step::WriteAt(path, at, data) => {
                let mut contents = contents(tree, path);
                put_at(&mut contents, *at, data);
                enter(tree, path, Node::File(contents));
            }
            Step::SetLen(path, size) => {
                let mut contents = contents(tree, path);
                contents.resize(*size, 0);
                enter(tree, path, Node::File(contents));
            }
            Step::CreateDir(path) => enter(tree, path, Node::Folder),
            Step::Remove(path) => {
                tree.remove(&path.to_lowercase());
            }
            Step::Replace(from, to) if tree.contains_key(&to.to_lowercase()) => {
                let (_, node) = tree.remove(&from.to_lowercase()).unwrap();
                enter(tree, to, node);
            }
            Step::Rename(from, to) | Step::Replace(from, to) => {
                let (from, inside) = (from.to_lowercase(), format!("{}/", from.to_lowercase()));
                let moved: Vec<String> =
                    tree.keys().filter(|key| **key == from || key.starts_with(&inside)).cloned().collect();
                for old in moved {
                    let (mut name, node) = tree.remove(&old).unwrap();
                    if old == from {
                        name = path::file_name(to).unwrap().to_string();
                    }
                    tree.insert(format!("{}{}", to.to_lowercase(), &old[from.len()..]), (name, node));
                }
            }
            Step::Sync | Step::Settle => {}
        }
    }

    /// What a volume with `tree` holds after this step.
    pub fn after(&self, tree: &Tree) -> Tree {
        let mut tree = tree.clone();
        self.imagine(&mut tree);
        tree
    }
}

/// The names of the random stories: few, so that things meet, some of them
/// longer than one entry of a folder.
const NAMES: [&str; 8] =
    ["a", "b.txt", "C.TXT", "notes.md", "Mixed Case.txt", "a longer name than one entry has room for.text", "d", "e.new"];

/// A story of `length` steps that begins with the volume holding `tree`, made
/// up by the dice. A step that makes no sense at its place, such as a sync
/// after which nothing was changed, is not in it.
pub fn random_story(dice: &mut Rng, tree: &Tree, length: usize) -> Vec<Step> {
    let mut tree = tree.clone();
    let mut steps: Vec<Step> = Vec::new();
    while steps.len() < length {
        let folders: Vec<String> = std::iter::once(String::new())
            .chain(tree.iter().filter(|(_, (_, node))| *node == Node::Folder).map(|(key, _)| key.clone()))
            .collect();
        let mut place = |tree: &Tree| {
            let path = format!("{}/{}", dice.pick(&folders), dice.pick(&NAMES));
            let there = tree.get(&path.to_lowercase()).map(|(_, node)| node.clone());
            (path, there)
        };
        let (path, there) = place(&tree);
        let (to, there_too) = place(&tree);
        let is_file = |node: &Option<Node>| matches!(node, Some(Node::File(_)));
        let inside = format!("{}/", path.to_lowercase());
        let (inside_itself, holds_something) =
            (to.to_lowercase().starts_with(&inside), tree.keys().any(|key| key.starts_with(&inside)));
        let size = [0, dice.below(600), dice.below(600), dice.below(5000), dice.below(12_000)][dice.below(5)];
        let length = match &there {
            Some(Node::File(contents)) => contents.len(),
            _ => 0,
        };
        let step = match dice.below(125) {
            0..25 if there != Some(Node::Folder) => Step::Write(path, dice.bytes(size)),
            25..38 if there != Some(Node::Folder) => Step::Append(path, dice.bytes(size)),
            38..48 if there.is_none() && path.matches('/').count() < 4 => Step::CreateDir(path),
            48..60 if there.is_some() && !holds_something => Step::Remove(path),
            60..72 if there.is_some() && there_too.is_none() && !inside_itself => Step::Rename(path, to),
            72..84 if is_file(&there) && path.to_lowercase() != to.to_lowercase() && there_too != Some(Node::Folder) => {
                Step::Replace(path, to)
            }
            84..95 if !matches!(steps.last(), None | Some(Step::Sync | Step::Settle)) => Step::Sync,
            95..100 if !matches!(steps.last(), None | Some(Step::Sync | Step::Settle)) => Step::Settle,
            100..115 if is_file(&there) && size > 0 => {
                Step::WriteAt(path, dice.below(length + 1 + length / 4), dice.bytes(size))
            }
            // Less, more than there was, or a little of either.
            115.. if is_file(&there) => {
                let most = *dice.pick(&[length + 1, 9000, length + 700]);
                Step::SetLen(path, dice.below(most))
            }
            _ => continue,
        };
        step.imagine(&mut tree);
        steps.push(step);
    }
    steps
}
