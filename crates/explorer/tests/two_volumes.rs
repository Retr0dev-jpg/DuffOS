//! Moving things from one volume to another, where nothing can go by a new name: whatever
//! comes in between, everything is whole in one of the two places.

use duffos_explorer::Files;
use duffos_explorer::ops::{self, Halt, LeftOut};
use duffos_fs::block::{BlockError, MemoryDisk};
use duffos_fs::duff::{self, Duff, Format};
use duffos_fs::{FileSystem, FsError, Listing, Metadata, Timestamp, WriteMode, path, words};

type Volume = Duff<MemoryDisk>;

const STICK: &str = "/Volumes/STICK";

/// What a disk says about a place that it cannot read.
const WORN: FsError = FsError::Disk(BlockError::DeviceError);

fn volume(mib: u64) -> Volume {
    let mut disk = MemoryDisk::new(mib * 2048);
    let format = Format { label: "x", id: [1; 16], made: Timestamp::EPOCH, owner: 0 };
    duff::format(&mut disk, &format, &mut |_, _| {}).unwrap();
    Duff::mount(disk, || Timestamp::EPOCH).unwrap()
}

/// The root and another volume, as the system hands them to its programs.
struct Two {
    root: Volume,
    stick: Volume,
    /// After so many more calls that change something every call fails, as if the power had
    /// gone.
    left: Option<u32>,
    /// After so many more calls of any kind the stick is pulled out.
    in_place: Option<u32>,
    /// How many calls came for the stick after that.
    in_vain: u32,
    /// Files with a place in them that the disk cannot read.
    bad_files: Vec<&'static str>,
    /// Folders with such a place: the last thing in each of them is not seen.
    bad_folders: Vec<&'static str>,
}

impl Two {
    fn new(stick_mib: u64) -> Self {
        Self { root: volume(16), stick: volume(stick_mib), left: None, in_place: None, in_vain: 0, bad_files: vec![], bad_folders: vec![] }
    }

    /// Whether what is at `path` can be asked for something. Whoever goes on asking for
    /// something on a stick that is not there any more never comes to an end.
    fn reach(&mut self, path: &str) -> Result<(), FsError> {
        let left = self.in_place.map(|left| left.saturating_sub(1));
        if self.in_place == Some(0) && path.starts_with(STICK) {
            self.in_vain += 1;
            assert!(self.in_vain < 100, "asked for {path} again and again");
            return Err(FsError::Disk(BlockError::Removed));
        }
        self.in_place = left;
        Ok(())
    }

    fn at<'a>(&mut self, path: &'a str) -> (&mut Volume, &'a str) {
        match path.strip_prefix(STICK) {
            Some("") => (&mut self.stick, "/"),
            Some(inside) => (&mut self.stick, inside),
            None => (&mut self.root, path),
        }
    }

    fn changes(&mut self) -> Result<(), FsError> {
        match &mut self.left {
            Some(0) => Err(FsError::Disk(BlockError::Removed)),
            Some(left) => {
                *left -= 1;
                Ok(())
            }
            None => Ok(()),
        }
    }

    fn on_one(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        if from.starts_with(STICK) == to.starts_with(STICK) { self.changes() } else { Err(FsError::OtherVolume) }
    }

    fn contents(&mut self, path: &str) -> Result<Vec<u8>, FsError> {
        let size = Files::metadata(self, path)?.size as usize;
        let mut bytes = vec![0; size];
        let count = self.read_at(path, 0, &mut bytes)?;
        assert_eq!(count, size, "{path}");
        Ok(bytes)
    }
}

impl Files for Two {
    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
        Files::list_readable(self, path)?.all()
    }

    fn list_readable(&mut self, path: &str) -> Result<Listing, FsError> {
        self.reach(path)?;
        let is_bad = self.bad_folders.contains(&path);
        let (volume, path) = self.at(path);
        let mut listing = FileSystem::list_readable(volume, path)?;
        if is_bad {
            listing.entries.pop();
            listing.missing = Some(WORN);
        }
        Ok(listing)
    }

    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError> {
        self.reach(path)?;
        let (volume, path) = self.at(path);
        FileSystem::metadata(volume, path)
    }

    fn read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
        self.reach(path)?;
        // The place is not at the beginning, if the file is large.
        if self.bad_files.contains(&path) && offset + buffer.len() as u64 > 9 {
            return Err(WORN);
        }
        let (volume, path) = self.at(path);
        FileSystem::read_at(volume, path, offset, buffer)
    }

    fn write(&mut self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError> {
        self.reach(path)?;
        self.changes()?;
        let (volume, path) = self.at(path);
        FileSystem::write(volume, path, data, mode)
    }

    fn create_dir(&mut self, path: &str) -> Result<(), FsError> {
        self.reach(path)?;
        self.changes()?;
        let (volume, path) = self.at(path);
        FileSystem::create_dir(volume, path)
    }

    fn remove(&mut self, path: &str) -> Result<(), FsError> {
        self.reach(path)?;
        self.changes()?;
        let (volume, path) = self.at(path);
        FileSystem::remove(volume, path)
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        self.on_one(from, to)?;
        self.reach(from)?;
        let to = self.at(to).1;
        let (volume, from) = self.at(from);
        FileSystem::rename(volume, from, to)
    }

    fn replace(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        self.on_one(from, to)?;
        self.reach(from)?;
        let to = self.at(to).1;
        let (volume, from) = self.at(from);
        FileSystem::replace(volume, from, to)
    }

    fn sync(&mut self, path: &str) -> Result<(), FsError> {
        self.reach(path)?;
        self.changes()?;
        FileSystem::sync(self.at(path).0)
    }
}

/// What the tests move: a folder with a folder and files in it, one of several pieces.
const FILES: [(&str, usize); 4] = [("a.txt", 10), ("b.bin", 3_000_000), ("Deep/c.txt", 5_000), ("Deep/Deeper/d.txt", 0)];

fn bytes(name: &str, length: usize) -> Vec<u8> {
    name.bytes().cycle().take(length).collect()
}

fn fill(files: &mut dyn Files, folder: &str) {
    for name in ["", "/Deep", "/Deep/Deeper"] {
        files.create_dir(&format!("{folder}{name}")).unwrap();
    }
    for (name, length) in FILES {
        files.write(&format!("{folder}/{name}"), &bytes(name, length), WriteMode::Replace).unwrap();
    }
}

/// Whether all of it is in this folder.
fn is_whole(files: &mut Two, folder: &str) -> bool {
    FILES.iter().all(|&(name, length)| files.contents(&format!("{folder}/{name}")) == Ok(bytes(name, length)))
}

fn always() -> impl FnMut() -> bool {
    || true
}

#[test]
fn a_folder_goes_to_another_volume_and_back() {
    let mut two = Two::new(16);
    fill(&mut two, "/Trip");
    let there = format!("{STICK}/Trip");
    assert_eq!(ops::paste(&mut two, &["/Trip".into()], true, STICK, &mut LeftOut::default(), &mut always()).unwrap(), ["Trip"]);
    assert!(is_whole(&mut two, &there));
    assert!(!ops::exists(&mut two, "/Trip"));
    assert_eq!(ops::paste(&mut two, std::slice::from_ref(&there), true, "/", &mut LeftOut::default(), &mut always()).unwrap(), ["Trip"]);
    assert!(is_whole(&mut two, "/Trip"));
    assert_eq!(Files::list(&mut two, STICK).unwrap(), []);
}

#[test]
fn a_file_takes_the_place_of_another_one() {
    let mut two = Two::new(16);
    let there = format!("{STICK}/a.txt");
    Files::write(&mut two, "/a.txt", b"new", WriteMode::Replace).unwrap();
    Files::write(&mut two, &there, b"old one", WriteMode::Replace).unwrap();
    ops::move_across(&mut two, "/a.txt", &there, &mut LeftOut::default(), &mut always()).unwrap();
    assert_eq!(two.contents(&there).unwrap(), b"new");
    assert!(!ops::exists(&mut two, "/a.txt"));
    assert_eq!(Files::list(&mut two, STICK).unwrap().len(), 1);
}

/// Wherever it is cut off, what is moved is whole where it was or where it goes to, and
/// what has the name there is never half of it.
#[test]
fn nothing_is_lost_when_it_is_cut_off() {
    let there = format!("{STICK}/Trip");
    let mut done = false;
    let mut cuts = 0;
    while !done {
        let mut two = Two::new(16);
        fill(&mut two, "/Trip");
        two.left = Some(cuts);
        done = ops::move_across(&mut two, "/Trip", &there, &mut LeftOut::default(), &mut always()).is_ok();
        two.left = None;
        let (before, after) = (is_whole(&mut two, "/Trip"), is_whole(&mut two, &there));
        assert!(before || after, "cut off after {cuts} changes");
        assert_eq!(ops::exists(&mut two, &there), after, "cut off after {cuts} changes");
        cuts += 1;
    }
    assert!(cuts > 15, "{cuts}");
}

#[test]
fn a_volume_that_is_full_or_a_stop_leaves_everything_where_it_was() {
    let there = format!("{STICK}/Trip");
    // Eight MiB, a part of which the volume needs for itself.
    let mut two = Two::new(8);
    fill(&mut two, "/Trip");
    Files::write(&mut two, "/Trip/film.bin", &vec![1; 6_000_000], WriteMode::Replace).unwrap();
    let moved = ops::move_across(&mut two, "/Trip", &there, &mut LeftOut::default(), &mut always());
    assert_eq!(moved, Err(Halt::Error(FsError::NoSpace)));
    assert!(is_whole(&mut two, "/Trip"));
    assert_eq!(Files::list(&mut two, STICK).unwrap(), [], "nothing is left of the copy");

    let mut two = Two::new(16);
    fill(&mut two, "/Trip");
    let mut asked = 0;
    let mut twice = || {
        asked += 1;
        asked <= 2
    };
    assert_eq!(ops::move_across(&mut two, "/Trip", &there, &mut LeftOut::default(), &mut twice), Err(Halt::Stopped));
    assert!(is_whole(&mut two, "/Trip"));
    assert_eq!(Files::list(&mut two, STICK).unwrap(), []);
}

/// Whatever it is in the middle of, also between two of several things, it comes to an end
/// and says why: a disk that does not answer is not one on which every name is taken.
#[test]
fn a_stick_that_is_pulled_out_ends_what_is_under_way() {
    let sources: Vec<String> = ["/a.txt", "/b.txt", "/Trip"].map(String::from).into();
    for cut in [false, true] {
        let mut calls = 0;
        loop {
            let mut two = Two::new(16);
            fill(&mut two, "/Trip");
            for (name, folder) in [("a.txt", ""), ("b.txt", ""), ("a.txt", STICK)] {
                Files::write(&mut two, &format!("{folder}/{name}"), b"text", WriteMode::Replace).unwrap();
            }
            if cut {
                Files::remove(&mut two, &format!("{STICK}/a.txt")).unwrap();
            }
            two.in_place = Some(calls);
            let pasted = ops::paste(&mut two, &sources, cut, STICK, &mut LeftOut::default(), &mut always());
            let is_over = two.in_place != Some(0);
            if is_over {
                assert_eq!(pasted.unwrap(), [if cut { "a.txt" } else { "a - copy.txt" }, "b.txt", "Trip"]);
                break;
            }
            // With the last call it may have been done.
            if let Err((_, halt)) = pasted {
                assert_eq!(halt, Halt::Error(FsError::Disk(BlockError::Removed)), "pulled out after {calls} calls, {cut}");
            }
            calls += 1;
        }
        assert!(calls > 20, "{calls}");
    }
}

/// All that is on it would be gone before it turned out that it is no folder.
#[test]
fn a_volume_is_not_removed_like_a_folder() {
    let mut two = Two::new(16);
    fill(&mut two, &format!("{STICK}/Trip"));
    let refused = Err(Halt::Error(FsError::NotAllowed(words::FOLDER_OF_VOLUMES)));
    for target in [STICK, "/Volumes", path::ROOT] {
        assert_eq!(ops::remove(&mut two, target, &mut always()), refused, "{target}");
    }
    assert!(is_whole(&mut two, &format!("{STICK}/Trip")));
}

/// Somebody who saves his files from a disk that is wearing out gets all that can be read,
/// and hears of every thing that is missing.
#[test]
fn what_cannot_be_read_is_left_out_and_named() {
    let mut two = Two::new(16);
    fill(&mut two, "/Trip");
    Files::write(&mut two, "/x.txt", b"a longer text", WriteMode::Replace).unwrap();
    Files::write(&mut two, "/y.txt", b"text", WriteMode::Replace).unwrap();
    two.bad_files = vec!["/Trip/b.bin", "/x.txt"];
    two.bad_folders = vec!["/Trip/Deep/Deeper"];

    let sources = ["/x.txt", "/Trip", "/y.txt"].map(String::from);
    let mut left_out = LeftOut::default();
    let pasted = ops::paste(&mut two, &sources, false, STICK, &mut left_out, &mut always());
    assert_eq!(pasted.unwrap(), ["Trip", "y.txt"]);
    let mut named: Vec<_> = left_out.first().iter().map(|thing| (thing.path.as_str(), thing.is_folder)).collect();
    named.sort_unstable();
    assert_eq!(named, [("/Trip/Deep/Deeper", true), ("/Trip/b.bin", false), ("/x.txt", false)]);
    assert_eq!(left_out.count(), 3);
    assert!(left_out.first().iter().all(|thing| thing.why == WORN));

    // What there is of the copy is whole, and there is no half of a file.
    let there = |name: &str| format!("{STICK}/Trip/{name}");
    assert_eq!(two.contents(&there("a.txt")).unwrap(), bytes("a.txt", 10));
    assert_eq!(two.contents(&there("Deep/c.txt")).unwrap(), bytes("Deep/c.txt", 5_000));
    assert!(!ops::exists(&mut two, &there("b.bin")));
    assert_eq!(Files::list(&mut two, &there("Deep/Deeper")).unwrap(), []);
    assert!(!ops::exists(&mut two, &format!("{STICK}/x.txt")));
}

/// What cannot be read would be gone with the rest.
#[test]
fn what_is_not_whole_is_not_moved() {
    for (bad_files, bad_folders) in [(vec!["/Trip/b.bin"], vec![]), (vec![], vec!["/Trip/Deep"])] {
        let mut two = Two::new(16);
        fill(&mut two, "/Trip");
        (two.bad_files, two.bad_folders) = (bad_files, bad_folders);
        let mut left_out = LeftOut::default();
        let moved = ops::paste(&mut two, &["/Trip".into()], true, STICK, &mut left_out, &mut always());
        assert_eq!(moved, Err(("/Trip".into(), Halt::Error(WORN))));
        assert_eq!(left_out.count(), 1);
        assert_eq!(Files::list(&mut two, STICK).unwrap(), [], "nothing is left of the copy");
        let is_folder_bad = !two.bad_folders.is_empty();
        (two.bad_files, two.bad_folders) = (vec![], vec![]);
        assert!(is_whole(&mut two, "/Trip"));

        // As long as nobody knows what is in a folder it is not deleted either.
        if is_folder_bad {
            two.bad_folders = vec!["/Trip/Deep"];
            assert_eq!(ops::remove(&mut two, "/Trip", &mut always()), Err(Halt::Error(WORN)));
            assert!(ops::exists(&mut two, "/Trip/Deep/c.txt"));
        }
    }
}

/// A folder is measured as far as it can be read.
#[test]
fn a_measure_says_that_there_may_be_more() {
    let mut two = Two::new(16);
    fill(&mut two, "/Trip");
    let whole = ops::measure(&mut two, "/Trip").unwrap();
    assert_eq!((whole.files, whole.folders, whole.missing), (4, 2, None));
    two.bad_folders = vec!["/Trip/Deep/Deeper"];
    let rest = ops::measure(&mut two, "/Trip").unwrap();
    assert_eq!((rest.files, rest.folders, rest.missing), (3, 2, Some(WORN)));
}
