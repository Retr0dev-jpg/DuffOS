//! The files of a folder one after the other, for a program that shows one of them and
//! goes on to the next: the pictures of a folder, say.
//!
//! They stand in the order in which the File Explorer lists them by their names. The file
//! that is shown need not be there any more: it was deleted, or somebody has renamed it.
//! Then the row goes on at the place where it would be.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::Metadata;

use crate::folded;

/// Files of a folder in their order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    names: Vec<String>,
}

impl Row {
    /// The files among these entries of a folder whose names `belongs` says yes to.
    pub fn of(entries: Vec<Metadata>, belongs: impl Fn(&str) -> bool) -> Self {
        let files = entries.into_iter().filter(|entry| !entry.is_dir && belongs(&entry.name));
        let mut names: Vec<String> = files.map(|entry| entry.name).collect();
        names.sort_by_cached_key(|name| (folded(name), name.clone()));
        Self { names }
    }

    pub fn count(&self) -> usize {
        self.names.len()
    }

    /// Their names, in that order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.names.iter().map(String::as_str)
    }

    /// Where a file is, counted from 0. Capital and small letters are the same, as they
    /// are on the disk. If it is not there, where it would be.
    fn place(&self, name: &str) -> Result<usize, usize> {
        let place = self.names.partition_point(|other| folded(other) < folded(name));
        if self.names.get(place).is_some_and(|other| folded(other) == folded(name)) { Ok(place) } else { Err(place) }
    }

    /// Where a file is, counted from 0, if it is there.
    pub fn find(&self, name: &str) -> Option<usize> {
        self.place(name).ok()
    }

    /// The file behind this one.
    pub fn next(&self, name: &str) -> Option<&str> {
        let place = self.place(name).map_or_else(|place| place, |place| place + 1);
        self.names.get(place).map(String::as_str)
    }

    /// The file in front of this one.
    pub fn previous(&self, name: &str) -> Option<&str> {
        let place = self.place(name).unwrap_or_else(|place| place);
        self.names.get(place.checked_sub(1)?).map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, is_dir: bool) -> Metadata {
        Metadata { name: name.into(), is_dir, size: 1, modified: None }
    }

    fn row() -> Row {
        let names = ["Tree.PNG", "beach 10.jpg", "letter.txt", "album.png", "Beach 2.jpg", "zebra.gif"];
        let mut entries: Vec<Metadata> = names.iter().map(|name| entry(name, *name == "album.png")).collect();
        entries.push(entry("notes", false));
        Row::of(entries, |name| !name.ends_with(".txt") && name.contains('.'))
    }

    #[test]
    fn the_files_stand_in_the_order_of_the_list() {
        let row = row();
        assert_eq!(row.names, ["beach 10.jpg", "Beach 2.jpg", "Tree.PNG", "zebra.gif"]);
        assert_eq!((row.count(), row.names().nth(1)), (4, Some("Beach 2.jpg")));
        assert_eq!((row.find("Tree.PNG"), row.find("TREE.png"), row.find("tree.jpg")), (Some(2), Some(2), None));
    }

    #[test]
    fn one_goes_on_and_back_as_far_as_there_is_something() {
        let row = row();
        assert_eq!(row.previous("beach 10.jpg"), None);
        assert_eq!(row.next("beach 10.jpg"), Some("Beach 2.jpg"));
        assert_eq!(row.next("BEACH 2.JPG"), Some("Tree.PNG"));
        assert_eq!(row.previous("tree.png"), Some("Beach 2.jpg"));
        assert_eq!(row.next("zebra.gif"), None);
        assert_eq!(Row::default().next("zebra.gif"), None);
        assert_eq!(Row::default().previous("zebra.gif"), None);
    }

    #[test]
    fn a_file_that_is_gone_leaves_its_place() {
        let row = row();
        assert_eq!((row.previous("moon.bmp"), row.next("moon.bmp")), (Some("Beach 2.jpg"), Some("Tree.PNG")));
        assert_eq!((row.previous("aaa.bmp"), row.next("aaa.bmp")), (None, Some("beach 10.jpg")));
        assert_eq!((row.previous("zzz.bmp"), row.next("zzz.bmp")), (Some("zebra.gif"), None));
    }
}
