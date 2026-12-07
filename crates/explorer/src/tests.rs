//! Tests of the explorer on a real FAT32 volume in memory.

use std::cell::Cell;
use std::io::Cursor;

use duffos_fs::block::{MemoryDisk, SECTOR_SIZE};
use duffos_fs::fat32::Fat32;
use duffos_fs::{FsError, Timestamp, WriteMode};

use super::ops::{self, Halt, Measure};
use super::words;
use super::*;

type Disk = Fat32<MemoryDisk>;

thread_local! {
    /// The minute it is, for the times of the files a test writes.
    static MINUTE: Cell<u8> = const { Cell::new(0) };
}

const NOON: Timestamp = Timestamp {
    year: 2026,
    month: 12,
    day: 6,
    hour: 12,
    minute: 0,
    second: 0,
};

fn clock() -> Timestamp {
    Timestamp {
        minute: MINUTE.get(),
        ..NOON
    }
}

/// An empty volume.
fn disk() -> Disk {
    // Just large enough to count as FAT32 with clusters of 512 bytes.
    let mut image = vec![0u8; 72 * 1024 * SECTOR_SIZE];
    let options = fatfs::FormatVolumeOptions::new()
        .fat_type(fatfs::FatType::Fat32)
        .bytes_per_cluster(512);
    fatfs::format_volume(Cursor::new(&mut image[..]), options).unwrap();
    Fat32::mount(MemoryDisk::from_vec(image), clock).unwrap()
}

fn write(disk: &mut Disk, path: &str, data: &[u8]) {
    FileSystem::write(disk, path, data, WriteMode::Replace).unwrap();
}

fn read(disk: &mut Disk, path: &str) -> Vec<u8> {
    let size = FileSystem::metadata(disk, path).unwrap().size as usize;
    let mut data = vec![0u8; size];
    let mut done = 0;
    while done < size {
        done += FileSystem::read_at(disk, path, done as u64, &mut data[done..]).unwrap();
    }
    data
}

/// A volume with a few things on it, written one minute after the other.
fn sample() -> Disk {
    let mut disk = disk();
    for (minute, (path, size)) in [
        ("/Home", None),
        ("/Home/Documents", None),
        ("/Home/Pictures", None),
        ("/Home/notes.txt", Some(300)),
        ("/Home/Zebra.TXT", Some(5000)),
        ("/Home/apple.md", Some(10)),
        ("/Home/Documents/letter.txt", Some(2000)),
        ("/Home/Pictures/sun.bmp", Some(70_000)),
        ("/readme.txt", Some(40)),
    ]
    .into_iter()
    .enumerate()
    {
        MINUTE.set(minute as u8);
        match size {
            None => FileSystem::create_dir(&mut disk, path).unwrap(),
            Some(size) => write(&mut disk, path, &vec![b'x'; size]),
        }
    }
    MINUTE.set(30);
    disk
}

fn names(explorer: &Explorer) -> Vec<&str> {
    explorer.entries().iter().map(|entry| entry.name.as_str()).collect()
}

fn always() -> impl FnMut() -> bool {
    || true
}

// --- Words --------------------------------------------------------------------

#[test]
fn sizes_are_said_in_round_numbers() {
    assert_eq!(words::size(0), "0 KB");
    assert_eq!(words::size(1), "1 KB");
    assert_eq!(words::size(1024), "1 KB");
    assert_eq!(words::size(1025), "2 KB");
    assert_eq!(words::size(20 * 1024), "20 KB");
    assert_eq!(words::size(57_654), "57 KB");
    assert_eq!(words::size(1024 * 1024 - 1), "1024 KB");
    assert_eq!(words::size(1024 * 1024), "1.0 MB");
    assert_eq!(words::size(1_500_000), "1.4 MB");
    assert_eq!(words::size(99 * 1024 * 1024 + 990_000), "99.9 MB");
    assert_eq!(words::size(250 * 1024 * 1024), "250 MB");
    assert_eq!(words::size(1024 * 1024 * 1024), "1.0 GB");
    assert_eq!(words::size(u32::MAX as u64), "4.0 GB");

    assert_eq!(words::exact_size(0), "0 bytes");
    assert_eq!(words::exact_size(1), "1 byte");
    assert_eq!(words::exact_size(999), "999 bytes");
    assert_eq!(words::exact_size(1000), "1,000 bytes");
    assert_eq!(words::exact_size(57_654), "57,654 bytes");
    assert_eq!(words::exact_size(1_234_567_890), "1,234,567,890 bytes");
}

#[test]
fn dates_are_said_from_today() {
    let at = |year, month, day, hour, minute| Timestamp {
        year,
        month,
        day,
        hour,
        minute,
        second: 0,
    };
    let now = at(2026, 12, 6, 18, 30);
    assert_eq!(words::date(Some(at(2026, 12, 6, 12, 50)), now), "Today 12:50");
    assert_eq!(words::date(Some(at(2026, 12, 6, 0, 5)), now), "Today 00:05");
    assert_eq!(words::date(Some(at(2026, 12, 5, 23, 59)), now), "Yesterday 23:59");
    assert_eq!(words::date(Some(at(2026, 12, 4, 8, 15)), now), "4 Dec 08:15");
    assert_eq!(words::date(Some(at(2026, 1, 31, 8, 15)), now), "31 Jan 08:15");
    assert_eq!(words::date(Some(at(2025, 12, 6, 12, 50)), now), "6 Dec 2025");
    assert_eq!(words::date(Some(at(1980, 1, 1, 0, 0)), now), "1 Jan 1980");
    // A clock that was ahead once.
    assert_eq!(words::date(Some(at(2026, 12, 7, 9, 0)), now), "7 Dec 09:00");
    assert_eq!(words::date(None, now), "");
    // Yesterday across the ends of months and years, and a leap day.
    assert_eq!(words::date(Some(at(2026, 11, 30, 7, 0)), at(2026, 12, 1, 7, 0)), "Yesterday 07:00");
    assert_eq!(words::date(Some(at(2026, 12, 31, 7, 0)), at(2027, 1, 1, 7, 0)), "Yesterday 07:00");
    assert_eq!(words::date(Some(at(2028, 2, 29, 7, 0)), at(2028, 3, 1, 7, 0)), "Yesterday 07:00");
    assert_eq!(words::date(Some(at(2027, 2, 28, 7, 0)), at(2027, 3, 1, 7, 0)), "Yesterday 07:00");
    assert_eq!(words::date(Some(at(2028, 2, 28, 7, 0)), at(2028, 3, 1, 7, 0)), "28 Feb 07:00");

    assert_eq!(words::long_date(Some(at(2026, 12, 6, 12, 5))), "6 December 2026, 12:05");
    assert_eq!(words::long_date(None), "not known");
}

#[test]
fn text_is_known_by_what_a_file_holds() {
    assert!(words::looks_like_text(b""));
    assert!(words::looks_like_text(b"plain words\r\nand a tab\t"));
    assert!(words::looks_like_text("caf\u{e9} \u{20ac}".as_bytes()));
    // Cut in the middle of a character.
    assert!(words::looks_like_text(&"caf\u{e9}".as_bytes()[..4]));
    assert!(!words::looks_like_text(b"BM\x36\xe1\x00\x00"));
    assert!(!words::looks_like_text(&[0xFF, 0xFE, b'a']));
    assert!(!words::looks_like_text(b"text with a \0 in it"));
}

// --- Names --------------------------------------------------------------------

#[test]
fn names_are_checked() {
    assert_eq!(names::check("Shopping list.txt"), Ok(()));
    assert_eq!(names::check(".hidden"), Ok(()));
    assert!(names::check("").is_err());
    assert!(names::check("   ").is_err());
    assert!(names::check("a/b").is_err());
    assert!(names::check("what?").is_err());
    assert!(names::check("a\\b").is_err());
    assert!(names::check("tab\there").is_err());
    assert!(names::check(".").is_err());
    assert!(names::check("..").is_err());
    assert!(names::check("ends with a dot.").is_err());
    assert!(names::check(&"x".repeat(256)).is_err());
    assert_eq!(names::check(&"x".repeat(255)), Ok(()));
}

#[test]
fn names_for_new_things() {
    assert_eq!(names::split("Welcome.txt"), ("Welcome", ".txt"));
    assert_eq!(names::split("archive.tar.gz"), ("archive.tar", ".gz"));
    assert_eq!(names::split("no ending"), ("no ending", ""));
    assert_eq!(names::split(".hidden"), (".hidden", ""));
    assert_eq!(names::with_text_ending("notes"), "notes.txt");
    assert_eq!(names::with_text_ending(" notes.md "), "notes.md");

    let taken = ["New folder", "New folder 2", "Welcome.txt", "Welcome - copy.txt", "thing"];
    let mut is_taken = |name: &str| taken.iter().any(|other| other.eq_ignore_ascii_case(name));
    assert_eq!(names::free("New text file.txt", &mut is_taken), "New text file.txt");
    assert_eq!(names::free("New folder", &mut is_taken), "New folder 3");
    assert_eq!(names::free("welcome.txt", &mut is_taken), "welcome 2.txt");
    assert_eq!(names::copy_of("Welcome.txt", &mut is_taken), "Welcome - copy 2.txt");
    assert_eq!(names::copy_of("thing", &mut is_taken), "thing - copy");
}

// --- The list -----------------------------------------------------------------

#[test]
fn a_folder_is_listed_folders_first() {
    let mut disk = sample();
    let explorer = Explorer::new("/Home", 10, &mut disk);
    assert_eq!(explorer.folder(), "/Home");
    assert_eq!(explorer.title(), "Home");
    assert_eq!(names(&explorer), ["Documents", "Pictures", "apple.md", "notes.txt", "Zebra.TXT"]);
    assert_eq!(explorer.status(), "5 items");
    assert_eq!((explorer.selected(), explorer.top(), explorer.error()), (None, 0, None));
    assert!(explorer.can_go_up() && !explorer.can_go_back());

    let top = Explorer::new("/", 10, &mut disk);
    assert_eq!(top.title(), "Computer");
    assert_eq!(names(&top), ["Home", "readme.txt"]);
    assert!(!top.can_go_up());
    assert_eq!(Explorer::new("/Home/Pictures", 10, &mut disk).status(), "1 item");

    // A folder that is not there: the nearest one above it that is.
    let lost = Explorer::new("/Home/Missing/Deeper", 10, &mut disk);
    assert_eq!(lost.folder(), "/Home");
    assert_eq!(Place::of("/home/documents"), Some(Place::Documents));
    assert_eq!(Place::of("/"), Some(Place::Computer));
    assert_eq!(Place::of("/tmp"), None);
}

#[test]
fn the_list_is_ordered_by_a_column() {
    let mut disk = sample();
    let mut explorer = Explorer::new("/Home", 10, &mut disk);
    explorer.select_name("notes.txt");
    explorer.sort_by(Column::Size);
    assert_eq!(names(&explorer), ["Documents", "Pictures", "apple.md", "notes.txt", "Zebra.TXT"]);
    // What is selected stays selected.
    assert_eq!(explorer.selected_entry().unwrap().name, "notes.txt");
    explorer.sort_by(Column::Size);
    assert_eq!(names(&explorer), ["Pictures", "Documents", "Zebra.TXT", "notes.txt", "apple.md"]);
    assert_eq!(explorer.sorting(), Sorting { column: Column::Size, ascending: false });
    assert_eq!(explorer.selected(), Some(3));
    // Written in this order: Documents, Pictures, notes, Zebra, apple.
    explorer.sort_by(Column::Modified);
    assert_eq!(names(&explorer), ["Documents", "Pictures", "notes.txt", "Zebra.TXT", "apple.md"]);
    explorer.sort_by(Column::Modified);
    assert_eq!(names(&explorer), ["Pictures", "Documents", "apple.md", "Zebra.TXT", "notes.txt"]);
    explorer.sort_by(Column::Name);
    explorer.sort_by(Column::Name);
    assert_eq!(names(&explorer), ["Pictures", "Documents", "Zebra.TXT", "notes.txt", "apple.md"]);
    // The order stays when another folder is shown.
    explorer.go_to("/", &mut disk);
    assert_eq!(explorer.sorting(), Sorting { column: Column::Name, ascending: false });
}

#[test]
fn the_list_is_ordered_by_what_the_kinds_are_called() {
    let mut disk = sample();
    let mut explorer = Explorer::new("/Home", 10, &mut disk);
    // Until somebody names the kinds there are two, and the names decide.
    explorer.sort_by(Column::Kind);
    assert_eq!(names(&explorer), ["Documents", "Pictures", "apple.md", "notes.txt", "Zebra.TXT"]);

    // The kinds by the ending of the name, whatever its letters.
    fn by_ending(entry: &Metadata) -> String {
        let ending = entry.name.rsplit_once('.').map_or("", |(_, ending)| ending).to_ascii_lowercase();
        match ending.as_str() {
            _ if entry.is_dir => String::from("Folder"),
            "txt" => String::from("Text file"),
            "md" => String::from("Words with marks"),
            _ => String::from("File"),
        }
    }
    explorer.select_name("apple.md");
    explorer.set_kinds(Box::new(by_ending));
    assert_eq!(names(&explorer), ["Documents", "Pictures", "notes.txt", "Zebra.TXT", "apple.md"]);
    assert_eq!(explorer.selected_entry().unwrap().name, "apple.md");
    explorer.sort_by(Column::Kind);
    assert_eq!(names(&explorer), ["Pictures", "Documents", "apple.md", "Zebra.TXT", "notes.txt"]);
    assert_eq!(explorer.sorting(), Sorting { column: Column::Kind, ascending: false });

    // Kinds that are called something else afterwards: the list follows
    // when it is told, and only a list that is ordered by them changes.
    explorer.sort_by(Column::Kind);
    explorer.set_kinds(Box::new(|entry: &Metadata| if entry.name.starts_with('Z') { String::from("A") } else { String::from("B") }));
    assert_eq!(names(&explorer), ["Documents", "Pictures", "Zebra.TXT", "apple.md", "notes.txt"]);
    explorer.sort_by(Column::Name);
    explorer.kinds_changed();
    assert_eq!(names(&explorer), ["Documents", "Pictures", "apple.md", "notes.txt", "Zebra.TXT"]);
}

#[test]
fn the_search_shows_what_matches() {
    let mut disk = sample();
    let mut explorer = Explorer::new("/Home", 10, &mut disk);
    explorer.select_name("Zebra.TXT");
    explorer.set_search("T");
    assert_eq!(names(&explorer), ["Documents", "Pictures", "notes.txt", "Zebra.TXT"]);
    assert_eq!(explorer.status(), "4 of 5 items");
    assert_eq!(explorer.selected_entry().unwrap().name, "Zebra.TXT");
    explorer.set_search(".txt");
    assert_eq!(names(&explorer), ["notes.txt", "Zebra.TXT"]);
    explorer.set_search("nothing like this");
    assert_eq!(names(&explorer), [] as [&str; 0]);
    assert_eq!(explorer.status(), "0 of 5 items");
    assert_eq!(explorer.selected(), None);
    explorer.move_selection(1);
    assert_eq!(explorer.selected(), None);
    explorer.set_search("");
    assert_eq!(explorer.entries().len(), 5);
    // Another folder is shown whole.
    explorer.set_search("doc");
    explorer.select(Some(0));
    explorer.go_to("/Home/Documents", &mut disk);
    assert_eq!(explorer.search(), "");
    assert_eq!(names(&explorer), ["letter.txt"]);
}

#[test]
fn going_into_folders_and_back() {
    let mut disk = sample();
    let mut explorer = Explorer::new("/Home", 10, &mut disk);
    explorer.go_to("/Home/Documents", &mut disk);
    assert_eq!((explorer.folder(), explorer.title()), ("/Home/Documents", "Documents"));
    assert_eq!(explorer.selected(), None);
    assert!(explorer.can_go_back());
    // Up: the folder one comes out of is the selected one.
    assert!(explorer.go_up(&mut disk));
    assert_eq!(explorer.folder(), "/Home");
    assert_eq!(explorer.selected_entry().unwrap().name, "Documents");
    assert_eq!(explorer.selected_path().as_deref(), Some("/Home/Documents"));
    assert!(explorer.go_up(&mut disk));
    assert_eq!(explorer.selected_entry().unwrap().name, "Home");
    assert!(!explorer.go_up(&mut disk));
    // Back the whole way.
    assert!(explorer.go_back(&mut disk));
    assert_eq!(explorer.folder(), "/Home");
    assert!(explorer.go_back(&mut disk));
    assert_eq!(explorer.folder(), "/Home/Documents");
    assert!(explorer.go_back(&mut disk));
    assert_eq!(explorer.folder(), "/Home");
    assert_eq!(explorer.selected_entry().unwrap().name, "Documents");
    assert!(!explorer.go_back(&mut disk));
    // Going to where one is does not count as a step.
    explorer.go_to("/Home", &mut disk);
    assert!(!explorer.can_go_back());
}

#[test]
fn selecting_and_scrolling() {
    let mut disk = disk();
    for index in 0..20 {
        write(&mut disk, &format!("/file {index:02}.txt"), b"x");
    }
    let mut explorer = Explorer::new("/", 5, &mut disk);
    explorer.move_selection(1);
    assert_eq!((explorer.selected(), explorer.top()), (Some(0), 0));
    explorer.move_selection(6);
    assert_eq!((explorer.selected(), explorer.top()), (Some(6), 2));
    explorer.move_selection(100);
    assert_eq!((explorer.selected(), explorer.top()), (Some(19), 15));
    explorer.move_selection(-100);
    assert_eq!((explorer.selected(), explorer.top()), (Some(0), 0));
    explorer.select(None);
    explorer.move_selection(-1);
    assert_eq!(explorer.selected(), Some(19));
    // Scrolling leaves the selection where it is.
    explorer.scroll(-3);
    assert_eq!((explorer.selected(), explorer.top()), (Some(19), 12));
    explorer.scroll(100);
    assert_eq!(explorer.top(), 15);
    explorer.scroll_to(4);
    assert_eq!(explorer.top(), 4);
    explorer.scroll_to(99);
    assert_eq!(explorer.top(), 15);
    // A larger view shows more of the end.
    explorer.set_rows(12);
    assert_eq!((explorer.rows(), explorer.top()), (12, 8));
    explorer.select(Some(99));
    assert_eq!(explorer.selected(), None);
    assert!(explorer.select_name("FILE 03.TXT"));
    assert_eq!((explorer.selected(), explorer.top()), (Some(3), 3));
    assert!(!explorer.select_name("no such file"));
    assert_eq!(explorer.selected(), Some(3));
}

#[test]
fn the_list_follows_the_disk() {
    let mut disk = sample();
    let mut explorer = Explorer::new("/Home/Documents", 10, &mut disk);
    explorer.select_name("letter.txt");
    write(&mut disk, "/Home/Documents/another.txt", b"more");
    explorer.refresh(&mut disk);
    assert_eq!(names(&explorer), ["another.txt", "letter.txt"]);
    assert_eq!(explorer.selected_entry().unwrap().name, "letter.txt");
    assert_eq!(explorer.entries()[0].size, 4);
    // What was selected is gone: nothing is selected.
    FileSystem::remove(&mut disk, "/Home/Documents/letter.txt").unwrap();
    explorer.refresh(&mut disk);
    assert_eq!((names(&explorer), explorer.selected()), (vec!["another.txt"], None));
    // The folder itself is gone: the one above is shown, and there is no
    // way back into it.
    explorer.go_to("/Home", &mut disk);
    explorer.go_to("/Home/Documents", &mut disk);
    FileSystem::remove(&mut disk, "/Home/Documents/another.txt").unwrap();
    FileSystem::remove(&mut disk, "/Home/Documents").unwrap();
    explorer.refresh(&mut disk);
    assert_eq!(explorer.folder(), "/Home");
    assert_eq!(names(&explorer), ["Pictures", "apple.md", "notes.txt", "Zebra.TXT"]);
    assert!(explorer.go_back(&mut disk));
    assert_eq!(explorer.folder(), "/Home");
    assert!(!explorer.go_back(&mut disk));
}

// --- Doing things with files ----------------------------------------------------

#[test]
fn files_and_folders_are_copied() {
    let mut disk = sample();
    let big: Vec<u8> = (0..200_000u32).map(|index| (index % 251) as u8).collect();
    write(&mut disk, "/Home/big.bin", &big);
    write(&mut disk, "/Home/empty", b"");
    ops::copy(&mut disk, "/Home/big.bin", "/big copy.bin", &mut always()).unwrap();
    assert_eq!(read(&mut disk, "/big copy.bin"), big);
    ops::copy(&mut disk, "/Home/empty", "/Home/Documents/empty too", &mut always()).unwrap();
    assert_eq!(read(&mut disk, "/Home/Documents/empty too"), b"");

    ops::copy(&mut disk, "/Home", "/Home again", &mut always()).unwrap();
    assert_eq!(read(&mut disk, "/Home again/big.bin"), big);
    assert_eq!(read(&mut disk, "/Home again/Documents/letter.txt"), vec![b'x'; 2000]);
    assert_eq!(read(&mut disk, "/Home again/Pictures/sun.bmp").len(), 70_000);
    assert_eq!(ops::measure(&mut disk, "/Home again"), ops::measure(&mut disk, "/Home"));
    assert_eq!(
        ops::measure(&mut disk, "/Home").unwrap(),
        Measure {
            bytes: 300 + 5000 + 10 + 2000 + 70_000 + 200_000,
            files: 8,
            folders: 2
        }
    );
    assert_eq!(ops::measure(&mut disk, "/readme.txt").unwrap(), Measure { bytes: 40, files: 1, folders: 0 });

    // Not into itself, not over something, not from nowhere.
    assert_eq!(
        ops::copy(&mut disk, "/Home", "/home/Documents/Home", &mut always()),
        Err(Halt::Error(FsError::IntoItself))
    );
    assert_eq!(
        ops::copy(&mut disk, "/Home", "/Home again", &mut always()),
        Err(Halt::Error(FsError::AlreadyExists))
    );
    assert_eq!(ops::copy(&mut disk, "/missing", "/x", &mut always()), Err(Halt::Error(FsError::NotFound)));
}

#[test]
fn folders_are_removed_with_what_is_in_them() {
    let mut disk = sample();
    FileSystem::create_dir(&mut disk, "/Home/Documents/Deep").unwrap();
    FileSystem::create_dir(&mut disk, "/Home/Documents/Deep/Deeper").unwrap();
    write(&mut disk, "/Home/Documents/Deep/Deeper/bottom.txt", b"down here");
    ops::remove(&mut disk, "/Home/notes.txt", &mut always()).unwrap();
    assert!(!ops::exists(&mut disk, "/Home/notes.txt"));
    ops::remove(&mut disk, "/Home/Documents", &mut always()).unwrap();
    assert!(!ops::exists(&mut disk, "/Home/Documents"));
    assert!(ops::exists(&mut disk, "/Home/Pictures/sun.bmp"));
    assert_eq!(ops::remove(&mut disk, "/Home/Documents", &mut always()), Err(Halt::Error(FsError::NotFound)));
    ops::remove(&mut disk, "/Home", &mut always()).unwrap();
    assert_eq!(FileSystem::list(&mut disk, "/").unwrap().len(), 1);

    // Told to stop: what is left stays.
    let mut disk = sample();
    let mut calls = 0;
    let mut twice = || {
        calls += 1;
        calls <= 2
    };
    assert_eq!(ops::remove(&mut disk, "/Home", &mut twice), Err(Halt::Stopped));
    assert!(ops::exists(&mut disk, "/Home"));
}

#[test]
fn pasting_copies_or_moves() {
    let mut disk = sample();
    let letter = [String::from("/Home/Documents/letter.txt")];

    // A copy into another folder keeps its name.
    assert_eq!(ops::paste(&mut disk, &letter, false, "/Home", &mut always()).unwrap(), ["letter.txt"]);
    assert_eq!(read(&mut disk, "/Home/letter.txt").len(), 2000);
    assert!(ops::exists(&mut disk, "/Home/Documents/letter.txt"));
    // A copy next to the thing itself, and another one, get names of their own.
    assert_eq!(ops::paste(&mut disk, &letter, false, "/Home/Documents", &mut always()).unwrap(), ["letter - copy.txt"]);
    assert_eq!(
        ops::paste(&mut disk, &letter, false, "/Home/Documents", &mut always()).unwrap(),
        ["letter - copy 2.txt"]
    );
    // A folder, with what is in it; several things at once.
    let two = [String::from("/Home/Documents"), String::from("/readme.txt")];
    assert_eq!(
        ops::paste(&mut disk, &two, false, "/Home/Pictures", &mut always()).unwrap(),
        ["Documents", "readme.txt"]
    );
    assert_eq!(FileSystem::list(&mut disk, "/Home/Pictures/Documents").unwrap().len(), 3);

    // Moving takes the thing away from where it was.
    assert_eq!(ops::paste(&mut disk, &letter, true, "/", &mut always()).unwrap(), ["letter.txt"]);
    assert!(!ops::exists(&mut disk, "/Home/Documents/letter.txt"));
    assert_eq!(read(&mut disk, "/letter.txt").len(), 2000);
    // To where it is already: nothing happens.
    let moved = [String::from("/letter.txt")];
    assert_eq!(ops::paste(&mut disk, &moved, true, "/", &mut always()).unwrap(), ["letter.txt"]);
    // Not over something else.
    assert_eq!(
        ops::paste(&mut disk, &moved, true, "/Home", &mut always()),
        Err((String::from("/letter.txt"), Halt::Error(FsError::AlreadyExists)))
    );
    assert!(ops::exists(&mut disk, "/letter.txt"));
    // A folder with its contents, but not into itself, copied or moved.
    let home = [String::from("/Home")];
    for cut in [false, true] {
        assert_eq!(
            ops::paste(&mut disk, &home, cut, "/Home/Pictures", &mut always()),
            Err((String::from("/Home"), Halt::Error(FsError::IntoItself)))
        );
    }
    let pictures = [String::from("/Home/Pictures")];
    assert_eq!(ops::paste(&mut disk, &pictures, true, "/", &mut always()).unwrap(), ["Pictures"]);
    assert_eq!(read(&mut disk, "/Pictures/sun.bmp").len(), 70_000);
    assert_eq!(read(&mut disk, "/Pictures/Documents/letter - copy.txt").len(), 2000);
    // What is gone cannot be pasted.
    assert_eq!(
        ops::paste(&mut disk, &pictures, false, "/", &mut always()),
        Err((String::from("/Home/Pictures"), Halt::Error(FsError::NotFound)))
    );
}

#[test]
fn half_a_copy_is_taken_away_again() {
    let mut disk = sample();
    let mut calls = 0;
    let mut three_times = || {
        calls += 1;
        calls <= 3
    };
    let home = [String::from("/Home")];
    assert_eq!(
        ops::paste(&mut disk, &home, false, "/", &mut three_times),
        Err((String::from("/Home"), Halt::Stopped))
    );
    // The copy would have been "/Home - copy".
    assert_eq!(FileSystem::list(&mut disk, "/").unwrap().len(), 2);
    assert_eq!(ops::measure(&mut disk, "/Home").unwrap().files, 5);
}
