//! What a person wants to see of a volume: names instead of numbers.

use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::fmt;
use std::io::Write;

use crate::nodes::{ATTIC, Kind, Node, ROOT};
use crate::source::Source;
use crate::{BLOCK, Date, Volume, name};

/// A file or a folder with the path that leads to it.
#[derive(Clone, Debug)]
pub struct Item<'a> {
    pub path: String,
    pub node: &'a Node,
}

impl fmt::Display for Item<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let node = self.node;
        let right = |bit, letter| if node.mode & bit != 0 { letter } else { '-' };
        write!(
            f,
            "{} {}{} {}{} {:>5} {:>12} {} {} {}",
            if node.kind == Kind::Folder { 'd' } else { '-' },
            right(1, 'r'),
            right(2, 'w'),
            right(4, 'r'),
            right(8, 'w'),
            node.owner,
            node.size,
            Date::of(node.made),
            Date::of(node.changed),
            self.path,
        )
    }
}

impl Volume {
    /// Everything a path leads to, but for the root folder itself: each folder
    /// in front of what is in it, and what is in one folder by its name.
    pub fn tree(&self) -> Vec<Item<'_>> {
        let mut items = Vec::new();
        // A damaged volume can lead in circles.
        let mut seen = BTreeSet::from([ROOT]);
        // The next one is taken from the end.
        let mut ahead = self.inside(ROOT, "");
        while let Some(item) = ahead.pop() {
            if !seen.insert(item.node.number) {
                continue;
            }
            ahead.extend(self.inside(item.node.number, &item.path));
            items.push(item);
        }
        items
    }

    /// What waits in the attic to be taken away. A name can be there twice.
    pub fn attic(&self) -> Vec<Item<'_>> {
        let mut items = self.inside(ATTIC, "");
        items.reverse();
        items
    }

    /// What is in a folder, the last one first.
    fn inside(&self, folder: u32, path: &str) -> Vec<Item<'_>> {
        let children = self.children.get(&folder).map_or(&[][..], Vec::as_slice);
        let mut items: Vec<Item> = children
            .iter()
            .filter_map(|child| self.nodes.get(child))
            .map(|node| Item { path: format!("{path}/{}", node.name), node })
            .collect();
        items.sort_by_cached_key(|item| Reverse((name::lower(&item.node.name), item.node.number)));
        items
    }

    /// The node a path leads to, `/` or `/folder/file`.
    pub fn find(&self, path: &str) -> Option<&Node> {
        let mut at = ROOT;
        for part in path.split('/').filter(|part| !part.is_empty()) {
            let wanted = name::lower(part);
            at = *self.children.get(&at)?.iter().find(|child| {
                self.nodes.get(child).is_some_and(|node| name::lower(&node.name) == wanted)
            })?;
        }
        self.nodes.get(&at)
    }

    /// Writes the contents of a node to `to`. They never go through the log, so
    /// they are read from the place where they are.
    pub fn copy(&self, source: &mut dyn Source, node: &Node, to: &mut dyn Write) -> Result<(), String> {
        const AT_ONCE: u32 = 256;
        if !node.contents_are_there {
            return Err(format!("the extents of node {} are damaged", node.number));
        }
        let mut buffer = vec![0; AT_ONCE as usize * BLOCK];
        let mut left = node.size;
        for &(first, count) in &node.extents {
            let mut done = 0;
            while done < count {
                let now = AT_ONCE.min(count - done);
                let bytes = &mut buffer[..now as usize * BLOCK];
                source.read_at(u64::from(first + done) * BLOCK as u64, bytes)?;
                let of_it = left.min(bytes.len() as u64);
                to.write_all(&bytes[..of_it as usize]).map_err(|error| error.to_string())?;
                left -= of_it;
                done += now;
            }
        }
        Ok(())
    }

    /// The contents of a file, all at once.
    pub fn contents(&self, source: &mut dyn Source, node: &Node) -> Result<Vec<u8>, String> {
        let mut contents = Vec::new();
        self.copy(source, node, &mut contents)?;
        Ok(contents)
    }
}
