//! The backups on trial: with pieces of 1000 bytes, so that small files have several.

mod cuts;
mod damage;
mod disk;
mod good;
mod memory;
mod odd;
mod old;

use std::collections::BTreeSet;

use duffos_fs::{FileSystem, Timestamp};
use duffos_net::time::Date;
use memory::Memory;

use crate::pieces::{Pieces, read_file};
use crate::{Answer, BackupError, Done, Name, Place, Progress, Restored, Store, Wanted, What, plan};

/// How long a piece is here.
const PIECE: usize = 1000;
/// Where the backups are.
const HERE: &str = "/DuffOS Backup/desk";
/// When the first one is made. The files are older, by days.
const NOW: i64 = 1_798_000_000;
const DAY: i64 = 24 * 60 * 60;

/// What the settings would be.
const SETTINGS: &[(&str, &[u8])] = &[("settings.txt", b"tone = dark\n")];

fn moment(seconds: i64) -> Timestamp {
    let Date { year, month, day, hour, minute, second } = Date::from_seconds(seconds).unwrap();
    Timestamp { year, month, day, hour, minute, second }
}

/// A small generator of numbers that are the same in every run.
struct Rng(u64);

impl Rng {
    fn new(number: u64) -> Self {
        Self((number ^ 0x9E37_79B9_7F4A_7C15).wrapping_mul(0xBF58_476D_1CE4_E5B9) | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, end: usize) -> usize {
        (self.next() >> 20) as usize % end
    }

    /// Bytes that cannot be packed.
    fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| (self.next() >> 24) as u8).collect()
    }

    /// Bytes that can.
    fn text(&mut self, len: usize) -> Vec<u8> {
        const WORDS: [&str; 8] = ["the ", "backup ", "of ", "yesterday ", "holds ", "all ", "files ", "whole\n"];
        let mut text = Vec::new();
        while text.len() < len {
            text.extend_from_slice(WORDS[self.below(8)].as_bytes());
        }
        text.truncate(len);
        text
    }
}

/// Some files of somebody: of every length around that of a piece, some that can be
/// packed, some that are there twice, and names that are not simple.
fn files() -> Memory {
    let mut rng = Rng::new(1);
    let mut files = Memory::default();
    let long_ago = NOW - 30 * DAY;
    files.put("/Home/empty", b"", long_ago);
    files.put("/Home/note.txt", b"short", long_ago + 1);
    files.put("/Home/Pictures/one piece.raw", &rng.bytes(PIECE), long_ago + 2);
    files.put("/Home/Pictures/a bit more.raw", &rng.bytes(PIECE + 1), long_ago + 3);
    let several = rng.bytes(3 * PIECE - 1);
    files.put("/Home/Pictures/several.raw", &several, long_ago + 4);
    files.put("/Home/Pictures/several (copy).raw", &several, long_ago + 5);
    files.put("/Home/Texts/Übergröße äöü.txt", &rng.text(2500), long_ago + 6);
    files.put("/Home/Texts/ZEROS~1.BIN", &[0; 4000], long_ago + 7);
    files.put("/Home/Texts/zeros and more.bin", &[0; 2345], long_ago + 8);
    files.put_folder("/Home/Nothing in it", long_ago + 9);
    files.put_folder("/Home/Deep/er", long_ago + 10);
    files.put("/Home/Deep/er/x", b"x", long_ago + 11);
    files
}

fn open(volume: &mut dyn FileSystem) -> Store<'_> {
    let mut store = Store::open(volume, HERE);
    store.piece_bytes = PIECE;
    store
}

fn home() -> Vec<String> {
    vec!["/Home".into()]
}

fn back_up_saying(
    source: &mut Memory,
    target: &mut dyn FileSystem,
    at: i64,
    say: &mut dyn FnMut(Progress<'_>) -> bool,
) -> Result<Done, BackupError> {
    let plan = plan(source, &What { paths: &home(), without: &[] })?;
    open(target).back_up(source, &plan, SETTINGS, moment(at), say)
}

fn back_up(source: &mut Memory, target: &mut dyn FileSystem, at: i64) -> Result<Done, BackupError> {
    back_up_saying(source, target, at, &mut |_| true)
}

/// Puts a backup back into `target` and answers every question with `answer`.
fn restore_into(
    volume: &mut dyn FileSystem,
    name: Name,
    wanted: Wanted<'_>,
    target: &mut dyn FileSystem,
    answer: Answer,
) -> (Restored, Result<(), BackupError>) {
    let mut store = open(volume);
    let snapshot = store.read(name).unwrap();
    let mut restored = Restored::default();
    let result = store.restore(&snapshot, &wanted, target, &mut |_| answer, &mut |_| true, &mut restored);
    (restored, result)
}

const EVERYTHING: Wanted<'static> = Wanted { paths: &[], place: Place::Back };

/// Sees to it that a backup gives everything back as it was: contents, names, times,
/// and whose it is.
#[track_caller]
fn assert_gives_back(volume: &mut dyn FileSystem, name: Name, source: &Memory) {
    let mut target = Memory::default();
    let (restored, result) = restore_into(volume, name, EVERYTHING, &mut target, Answer::Stop);
    assert_eq!(result, Ok(()));
    assert_eq!(restored.damaged, []);
    assert_eq!(restored.failed, []);
    assert!(target.tree("/Home") == source.tree("/Home"), "{:?} is not {:?}", target.paths(), source.paths());
    let mut store = open(volume);
    let snapshot = store.read(name).unwrap();
    assert!(snapshot.whole);
    assert_eq!(store.contents(snapshot.get("settings.txt").unwrap()).unwrap(), SETTINGS[0].1);
}

/// Restores a backup of a volume with some damage. Whatever comes back has to be as it
/// was. Says which files did not.
#[track_caller]
fn gives_back_without(volume: &mut dyn FileSystem, name: Name, source: &Memory) -> Vec<String> {
    let mut there = Memory::default();
    let (restored, result) = restore_into(volume, name, EVERYTHING, &mut there, Answer::Stop);
    assert_eq!((result, restored.failed), (Ok(()), vec![]));
    for path in there.paths() {
        assert_eq!(there.get(&path), source.get(&path), "{path}");
    }
    let damaged: Vec<String> = restored.damaged.into_iter().map(|(path, _)| path).collect();
    let missing = sorted(source.paths().into_iter().filter(|path| !there.paths().contains(path)).collect());
    assert!(damaged.iter().all(|path| missing.contains(path)));
    missing
}

fn sorted(mut paths: Vec<String>) -> Vec<String> {
    paths.sort();
    paths
}

/// Sees to it that there is nothing in the folder but the backups with these names, and
/// what they need.
#[track_caller]
fn assert_is_tidy(volume: &mut dyn FileSystem, names: &[Name]) {
    let names: Vec<String> = names.iter().map(|name| format!("{name}.txt")).collect();
    let mut lists: Vec<String> = volume.list(&format!("{HERE}/snapshots")).unwrap().into_iter().map(|file| file.name).collect();
    lists.sort();
    assert_eq!(lists, names);
    let mut top: Vec<String> = volume.list(HERE).unwrap().into_iter().map(|file| file.name).collect();
    top.sort();
    assert_eq!(top, ["objects", "snapshots"]);
    let mut store = open(volume);
    let (finished, _) = store.find().unwrap();
    let (needed, unsure) = store.needed(&finished, &[]).unwrap();
    assert_eq!(unsure, []);
    let pieces = store.load_pieces().unwrap();
    assert_eq!(pieces.strays, Vec::<String>::new());
    let there: BTreeSet<_> = pieces.all().map(|(sum, _)| sum).collect();
    assert!(there == needed, "{} pieces are there and {} are named", there.len(), needed.len());
}

/// The contents of a file on any volume.
fn read(volume: &mut dyn FileSystem, path: &str) -> Vec<u8> {
    let bytes = volume.metadata(path).unwrap().size as usize;
    let mut contents = Vec::new();
    read_file(volume, path, bytes, &mut contents).unwrap();
    contents
}

/// The pieces there are on a volume.
fn pieces(volume: &mut dyn FileSystem) -> Pieces {
    open(volume).load_pieces().unwrap()
}
