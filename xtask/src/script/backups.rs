//! What this computer's own programs make of the backups that DuffOS has written. The way is
//! the one that `crates/backup` describes for whoever has nothing else at hand, and nothing of
//! that crate is used:
//!
//! ```text
//! host-backup "<store>" "<path>" "<original>" ...  put files of the newest backup in this
//!                               folder of the partition that is looked at together again
//!                               (after exit), with gzip and sha256sum of this computer:
//!                               fail unless every piece there has the sum it is called by,
//!                               and unless what the backup has below each <path> is what
//!                               the volume of the system has below <original>, no more and
//!                               no less. Without gzip or sha256sum it is passed over, with
//!                               a line that says so
//! host-backup-without "<store>" "<text>" ...  fail if one of the texts is in any backup
//!                               there: in a file, in the settings, or in a list. This one
//!                               unpacks what is packed in the same way
//! ```

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::Result;
use crate::disks;

use super::{Area, Runner, Words, archives, disk};

pub(super) const AREA: Area = Area {
    options: &[],
    steps: &[("host-backup", host_backup), ("host-backup-without", host_backup_without)],
    check_options: |_| Ok(()),
    check_step: |_, words| {
        words.text(1)?;
        if words.name == "host-backup" && words.words.len() % 2 == 0 {
            return Err("each path in the backup needs the one of its original behind it".into());
        }
        if words.words.iter().any(String::is_empty) {
            return Err("nothing between two quotes is in everything".into());
        }
        Ok(())
    },
};

/// The disk with the originals, and its volume.
const SYSTEM: (&str, &str) = ("image", "DuffOS");

/// The backups of one computer, with every piece unpacked.
struct Backups {
    /// The lists by their names, the oldest first.
    lists: BTreeMap<String, String>,
    /// The pieces by the sums they are called by.
    pieces: BTreeMap<String, Vec<u8>>,
}

impl Backups {
    /// Reads them from the folder `store`. Nothing if this computer lacks a program for it.
    fn read(runner: &mut Runner, store: &str) -> Result<Option<Self>> {
        let (disk, partition) = disk::looked_at(runner)?;
        // Beside the disk, which only this machine has.
        let folder = disk.with_extension("pieces");
        let files = disks::files_below(disk, partition, store)?;
        fs::create_dir_all(&folder)?;
        let read = Self::unpack(&files, &folder);
        fs::remove_dir_all(&folder)?;
        let read = read?;
        if read.is_none() {
            runner.say(&format!("  this computer has no gzip or no sha256sum: {store} was not looked at"));
        }
        Ok(read)
    }

    fn unpack(files: &BTreeMap<String, Vec<u8>>, folder: &Path) -> Result<Option<Self>> {
        let mut lists = BTreeMap::new();
        let mut unpacked: Vec<(String, PathBuf)> = Vec::new();
        for (path, contents) in files {
            let name = path.rsplit('/').next().unwrap_or(path);
            if path.starts_with("snapshots/") && name.ends_with(".txt") {
                lists.insert(name.to_string(), String::from_utf8(contents.clone())?);
            } else if path.starts_with("objects/") && !name.ends_with(".part") {
                fs::write(folder.join(name), contents)?;
                let sum = name.trim_end_matches(".gz");
                unpacked.push((sum.to_string(), folder.join(sum)));
            }
        }
        if archives::run("gzip", &["-dr"], folder, None)?.is_none() {
            return Ok(None);
        }
        let sums: Vec<String> = unpacked.iter().map(|(sum, file)| format!("{sum}  {}\n", file.display())).collect();
        let list = folder.join("sums.txt");
        fs::write(&list, sums.concat())?;
        // It takes an empty list for a mistake.
        if !sums.is_empty() && archives::run("sha256sum", &["-c", "--quiet"], &list, None)?.is_none() {
            return Ok(None);
        }
        let pieces = unpacked.into_iter().map(|(sum, file)| Ok((sum, fs::read(file)?)));
        Ok(Some(Self { lists, pieces: pieces.collect::<Result<_>>()? }))
    }

    /// The files of the newest backup, put together from their pieces.
    fn newest(&self) -> Result<BTreeMap<String, Vec<u8>>> {
        let (name, list) = self.lists.last_key_value().ok_or("there is no backup")?;
        let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let mut last = String::new();
        for line in list.lines().skip(1) {
            // The sum of the line and its number come first.
            let mut words = line.splitn(4, ' ').skip(2);
            let (kind, rest) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
            let sums = match kind {
                "file" => {
                    let words: Vec<&str> = rest.splitn(5, ' ').collect();
                    let [_, _, _, sums, path] = words[..] else {
                        return Err(format!("a line of {name} makes no sense: {line}").into());
                    };
                    last = path.to_string();
                    files.insert(last.clone(), Vec::new());
                    sums
                }
                "more" => rest.split_once(' ').ok_or("a line of more pieces names none")?.1,
                _ => continue,
            };
            let file = files.get_mut(&last).ok_or("more pieces of no file")?;
            for sum in sums.split(',').filter(|sum| *sum != "-") {
                let piece = self.pieces.get(sum).ok_or_else(|| format!("a piece of {last} is missing: {sum}"))?;
                file.extend_from_slice(piece);
            }
        }
        Ok(files)
    }
}

fn host_backup(runner: &mut Runner, words: &Words) -> Result<()> {
    let Some(backups) = Backups::read(runner, words.text(0)?)? else {
        return Ok(());
    };
    let there = backups.newest()?;
    let mut count = 0;
    for [path, original] in words.words[1..].as_chunks().0 {
        let path = path.trim_end_matches('/');
        let originals = disks::files_below(disk::file_of(runner, SYSTEM.0)?, SYSTEM.1, original)?;
        let copies = there.iter().filter_map(|(file, contents)| Some((file.strip_prefix(path)?.strip_prefix('/')?, contents)));
        let copies: BTreeMap<&str, &Vec<u8>> = copies.collect();
        if let Some(missing) = originals.keys().find(|file| !copies.contains_key(file.as_str())) {
            return Err(format!("{path}/{missing} is not in the backup").into());
        }
        for (file, contents) in copies {
            match originals.get(file) {
                Some(original) if original == contents => count += 1,
                Some(_) => return Err(format!("{path}/{file} is something else in the backup").into()),
                None => return Err(format!("{path}/{file} is in the backup, and not in {original}").into()),
            }
        }
    }
    let (lists, pieces) = (backups.lists.len(), backups.pieces.len());
    runner.say(&format!("  {lists} backups with {pieces} pieces; files that are what their originals are: {count}"));
    Ok(())
}

fn host_backup_without(runner: &mut Runner, words: &Words) -> Result<()> {
    let store = words.text(0)?;
    let Some(backups) = Backups::read(runner, store)? else {
        return Ok(());
    };
    let everything = backups.lists.iter().map(|(name, list)| (name, list.as_bytes()));
    let everything = everything.chain(backups.pieces.iter().map(|(sum, piece)| (sum, piece.as_slice())));
    for (name, contents) in everything {
        let has = |text: &&String| contents.windows(text.len()).any(|bytes| bytes == text.as_bytes());
        if let Some(text) = words.words[1..].iter().find(has) {
            return Err(format!("{text:?} is in {name} of {store}").into());
        }
    }
    runner.say(&format!("  none of that is in {} backups with {} pieces", backups.lists.len(), backups.pieces.len()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::parse;
    use super::*;

    #[test]
    fn a_path_and_its_original_go_together() {
        for script in ["host-backup \"/S\" \"/Home\" \"/Users/anna\"\n", "host-backup-without \"/S\" \"a\" \"b\"\n"] {
            assert!(parse(script).is_ok(), "{script}");
        }
        for script in ["host-backup \"/S\"\n", "host-backup \"/S\" \"/Home\"\n", "host-backup-without \"/S\"\n"] {
            assert!(parse(script).is_err(), "{script}");
        }
    }

    #[test]
    fn a_file_is_put_together_from_its_pieces() {
        let list = "DuffOS backup 1\n0 1 made 2026-12-22T14:30:00 pieces 4\n0 2 folder - - /Home\n0 3 file 6 - 1:3 aa,bb /Home/a b.txt\n\
                    0 4 more 2 cc\n0 5 file 0 - - - /Home/empty\n0 6 end 3 dd\n";
        let pieces = [("aa", "1234"), ("bb", "56"), ("cc", "7")].map(|(sum, piece)| (sum.to_string(), piece.as_bytes().to_vec()));
        let mut backups = Backups { lists: [("2026".to_string(), list.to_string())].into(), pieces: pieces.into() };
        let files = backups.newest().unwrap();
        assert_eq!(files["/Home/a b.txt"], b"1234567");
        assert_eq!((files["/Home/empty"].len(), files.len()), (0, 2));
        backups.pieces.remove("bb");
        assert!(backups.newest().is_err());
    }
}
