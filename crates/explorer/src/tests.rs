//! Tests of the explorer on a real FAT32 volume in memory.

use std::cell::Cell;
use std::io::Cursor;

use duffos_fs::block::{MemoryDisk, SECTOR_SIZE};
use duffos_fs::fat32::Fat32;
use duffos_fs::{FsError, Timestamp, WriteMode};

use super::ops::{self, Halt, LeftOut, Measure, Unpasted};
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
    // The longest names have no room for a number, and lose as much as it takes.
    for (name, number, expected) in [
        ("notes.txt", 1, "notes.txt".to_string()),
        ("notes.txt", 2, "notes 2.txt".to_string()),
        ("notes", 12, "notes 12".to_string()),
        ("a.very long ending of it", 2, "a 2.very long ending of it".to_string()),
        (&("n".repeat(251) + ".txt"), 1, "n".repeat(251) + ".txt"),
        (&("n".repeat(251) + ".txt"), 2, "n".repeat(249) + " 2.txt"),
        (&("n".repeat(255) + ".part"), 1, "n".repeat(250) + ".part"),
        // No half of a character that takes two units.
        (&"\u{1F600}".repeat(127), 3, "\u{1F600}".repeat(126) + " 3"),
        // There is no room for an ending like that.
        (&("v1.".to_string() + &"x".repeat(252)), 2, "v1.".to_string() + &"x".repeat(250) + " 2"),
    ] {
        let found = names::numbered(name, number);
        assert_eq!(found, expected);
        assert!(found.encode_utf16().count() <= 255);
    }
    assert_eq!(names::free(&names::of_a_copy("Welcome.txt"), &mut is_taken), "Welcome - copy 2.txt");
    assert_eq!(names::free(&names::of_a_copy("thing"), &mut is_taken), "thing - copy");
}

// --- The list -----------------------------------------------------------------

#[test]
fn a_folder_is_listed_folders_first() {
    let mut disk = sample();
    let explorer = Explorer::new("/Home", 10, &mut disk);
    assert_eq!(explorer.folder(), "/Home");
    assert_eq!(explorer.title(), "Home");
    assert_eq!(names(&explorer), ["Documents", "Pictures", "apple.md", "notes.txt", "Zebra.TXT"]);
    assert_eq!(explorer.status().to_string(), "5 items");
    assert_eq!((explorer.selected(), explorer.top(), explorer.error()), (None, 0, None));
    assert!(explorer.can_go_up() && !explorer.can_go_back());

    let top = Explorer::new("/", 10, &mut disk);
    assert_eq!(top.title(), "Computer");
    assert_eq!(names(&top), ["Home", "readme.txt"]);
    assert!(!top.can_go_up());
    assert_eq!(Explorer::new("/Home/Pictures", 10, &mut disk).status().to_string(), "1 item");

    // A folder that is not there: the nearest one above it that is.
    let lost = Explorer::new("/Home/Missing/Deeper", 10, &mut disk);
    assert_eq!(lost.folder(), "/Home");
    assert_eq!(Place::of("/home/documents"), Some(Place::Documents));
    assert_eq!(Place::of("/"), Some(Place::Computer));
    // The folder of the desktop is no place of its own: it lies in Home.
    assert_eq!(Place::of("/Home/Desktop"), None);
    assert_eq!(Place::ALL.len(), 5);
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
    assert_eq!(explorer.status().to_string(), "4 of 5 items");
    assert_eq!(explorer.selected_entry().unwrap().name, "Zebra.TXT");
    explorer.set_search(".txt");
    assert_eq!(names(&explorer), ["notes.txt", "Zebra.TXT"]);
    explorer.set_search("nothing like this");
    assert_eq!(names(&explorer), [] as [&str; 0]);
    assert_eq!(explorer.status().to_string(), "0 of 5 items");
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

// --- Several at once -----------------------------------------------------------

/// The names of the chosen entries.
fn chosen(explorer: &Explorer) -> Vec<&str> {
    explorer.chosen_entries().into_iter().map(|entry| entry.name.as_str()).collect()
}

#[test]
fn several_entries_are_chosen_with_ctrl_and_with_shift() {
    let mut disk = sample();
    let mut explorer = Explorer::new("/Home", 10, &mut disk);
    assert_eq!(names(&explorer), ["Documents", "Pictures", "apple.md", "notes.txt", "Zebra.TXT"]);
    assert_eq!(explorer.told_selection(), "nothing");
    // A click, then Ctrl and two clicks.
    explorer.select(Some(1));
    explorer.toggle(3);
    explorer.toggle(4);
    assert_eq!(chosen(&explorer), ["Pictures", "notes.txt", "Zebra.TXT"]);
    assert_eq!(explorer.chosen(), [1, 3, 4]);
    assert!(explorer.is_chosen(3) && !explorer.is_chosen(2));
    assert_eq!(explorer.mark(), Some(4));
    assert_eq!(
        explorer.chosen_paths(),
        ["/Home/Pictures", "/Home/notes.txt", "/Home/Zebra.TXT"]
    );
    assert_eq!(explorer.told_selection(), "3 things (Pictures, notes.txt, Zebra.TXT), the mark on Zebra.TXT");
    // What acts on one entry has none to act on.
    assert_eq!((explorer.selected(), explorer.selected_path()), (None, None));
    // One out again.
    explorer.toggle(3);
    assert_eq!(chosen(&explorer), ["Pictures", "Zebra.TXT"]);
    // Shift and a click: from the last one to this, and nothing else.
    explorer.select(Some(1));
    explorer.extend_to(3);
    assert_eq!(chosen(&explorer), ["Pictures", "apple.md", "notes.txt"]);
    explorer.extend_to(0);
    assert_eq!(chosen(&explorer), ["Documents", "Pictures"]);
    // A click chooses one alone again; an entry the list has not is none.
    explorer.select(Some(2));
    assert_eq!((chosen(&explorer), explorer.selected()), (vec!["apple.md"], Some(2)));
    explorer.toggle(99);
    explorer.extend_to(99);
    explorer.mark_at(99);
    assert_eq!((chosen(&explorer), explorer.mark()), (vec!["apple.md"], Some(2)));
    // All, and none.
    explorer.select_all();
    assert_eq!(explorer.chosen().len(), 5);
    explorer.select(None);
    assert_eq!((explorer.chosen().len(), explorer.mark()), (0, None));
}

#[test]
fn the_keys_choose_several() {
    let mut disk = disk();
    for index in 0..20 {
        write(&mut disk, &format!("/file {index:02}.txt"), b"x");
    }
    let mut explorer = Explorer::new("/", 5, &mut disk);
    // Shift and the arrow keys, from nothing: the first entry, and on.
    explorer.extend_selection(1);
    explorer.extend_selection(1);
    explorer.extend_selection(1);
    assert_eq!((explorer.chosen(), explorer.mark()), (&[0, 1, 2][..], Some(2)));
    explorer.extend_selection(-1);
    assert_eq!(explorer.chosen(), [0, 1]);
    // Ctrl and the arrow keys move the mark alone, and the view with it.
    explorer.move_mark(6);
    assert_eq!((explorer.chosen(), explorer.mark(), explorer.top()), (&[0, 1][..], Some(7), 3));
    assert_eq!(explorer.told_selection(), "2 things (file 00.txt, file 01.txt), the mark on file 07.txt");
    // The space bar takes the marked entry in, and out.
    explorer.toggle_mark();
    assert_eq!(explorer.chosen(), [0, 1, 7]);
    explorer.move_mark(2);
    explorer.toggle_mark();
    explorer.move_mark(-2);
    explorer.toggle_mark();
    assert_eq!((explorer.chosen(), explorer.mark()), (&[0, 1, 9][..], Some(7)));
    // A Shift starts from the entry the space bar touched last; this one
    // goes to the end of the list.
    explorer.extend_selection(100);
    assert_eq!((explorer.chosen().len(), explorer.mark(), explorer.top()), (13, Some(19), 15));
    // An arrow key alone chooses one entry again.
    explorer.move_selection(-1);
    assert_eq!((explorer.chosen(), explorer.selected()), (&[18][..], Some(18)));
    // With nothing chosen and no mark, the space bar does nothing.
    explorer.select(None);
    explorer.toggle_mark();
    assert_eq!(explorer.chosen().len(), 0);
    // In an empty list nothing moves.
    let mut empty = self::disk();
    let mut explorer = Explorer::new("/", 5, &mut empty);
    explorer.move_selection(1);
    explorer.move_mark(1);
    explorer.extend_selection(1);
    explorer.select_all();
    assert_eq!((explorer.chosen().len(), explorer.mark()), (0, None));
}

#[test]
fn what_is_chosen_stays_chosen_by_name() {
    let mut disk = sample();
    let mut explorer = Explorer::new("/Home", 10, &mut disk);
    explorer.select(Some(1));
    explorer.toggle(2);
    explorer.toggle(4);
    explorer.mark_at(3);
    assert_eq!(chosen(&explorer), ["Pictures", "apple.md", "Zebra.TXT"]);
    // Another order: the same names, at other numbers.
    explorer.sort_by(Column::Size);
    explorer.sort_by(Column::Size);
    assert_eq!(names(&explorer), ["Pictures", "Documents", "Zebra.TXT", "notes.txt", "apple.md"]);
    assert_eq!(explorer.chosen(), [0, 2, 4]);
    assert_eq!(explorer.mark(), Some(3));
    explorer.sort_by(Column::Name);
    // The folder is read again: something came, something chosen went.
    write(&mut disk, "/Home/berry.txt", b"new");
    FileSystem::remove(&mut disk, "/Home/apple.md").unwrap();
    explorer.refresh(&mut disk);
    assert_eq!(names(&explorer), ["Documents", "Pictures", "berry.txt", "notes.txt", "Zebra.TXT"]);
    assert_eq!(chosen(&explorer), ["Pictures", "Zebra.TXT"]);
    assert_eq!(explorer.entries()[explorer.mark().unwrap()].name, "notes.txt");
    // A search that does not show a chosen entry takes it out for good.
    explorer.set_search("e");
    assert_eq!(names(&explorer), ["Documents", "Pictures", "berry.txt", "notes.txt", "Zebra.TXT"]);
    explorer.set_search("zeb");
    assert_eq!((names(&explorer), chosen(&explorer)), (vec!["Zebra.TXT"], vec!["Zebra.TXT"]));
    explorer.set_search("");
    assert_eq!(chosen(&explorer), ["Zebra.TXT"]);
    // What was pasted is chosen, whatever was chosen before.
    let pasted = [String::from("BERRY.txt"), String::from("Documents"), String::from("gone.txt")];
    assert_eq!(explorer.select_names(&pasted), 2);
    assert_eq!(chosen(&explorer), ["Documents", "berry.txt"]);
    assert_eq!(explorer.select_names(&[]), 0);
    assert_eq!((explorer.chosen().len(), explorer.mark()), (0, None));
    // Another folder: nothing is chosen there.
    explorer.select_all();
    explorer.go_to("/Home/Documents", &mut disk);
    assert_eq!((explorer.chosen().len(), explorer.mark()), (0, None));
}

// --- Doing things with files ----------------------------------------------------

#[test]
fn files_and_folders_are_copied() {
    let mut disk = sample();
    // So large that it is copied in three pieces.
    const BIG: usize = 2_500_000;
    let big: Vec<u8> = (0..BIG).map(|index| (index % 251) as u8).collect();
    write(&mut disk, "/Home/big.bin", &big);
    write(&mut disk, "/Home/empty", b"");
    let mut pieces = 0;
    let mut counted = || {
        pieces += 1;
        true
    };
    ops::copy(&mut disk, "/Home/big.bin", "/big copy.bin", &mut LeftOut::default(), &mut counted).unwrap();
    assert_eq!(pieces, 3);
    assert_eq!(read(&mut disk, "/big copy.bin"), big);
    ops::copy(&mut disk, "/Home/empty", "/Home/Documents/empty too", &mut LeftOut::default(), &mut always()).unwrap();
    assert_eq!(read(&mut disk, "/Home/Documents/empty too"), b"");

    ops::copy(&mut disk, "/Home", "/Home again", &mut LeftOut::default(), &mut always()).unwrap();
    assert_eq!(read(&mut disk, "/Home again/big.bin"), big);
    assert_eq!(read(&mut disk, "/Home again/Documents/letter.txt"), vec![b'x'; 2000]);
    assert_eq!(read(&mut disk, "/Home again/Pictures/sun.bmp").len(), 70_000);
    assert_eq!(ops::measure(&mut disk, "/Home again"), ops::measure(&mut disk, "/Home"));
    assert_eq!(
        ops::measure(&mut disk, "/Home").unwrap(),
        Measure {
            bytes: 300 + 5000 + 10 + 2000 + 70_000 + BIG as u64,
            files: 8,
            folders: 2,
            ..Measure::default()
        }
    );
    assert_eq!(ops::measure(&mut disk, "/readme.txt").unwrap(), Measure { bytes: 40, files: 1, ..Measure::default() });
    let mut folders = 0;
    let mut once = || {
        folders += 1;
        folders < 2
    };
    assert_eq!(ops::measure_while(&mut disk, "/Home", &mut once), Err(Halt::Stopped));

    // Not into itself, not over something, not from nowhere.
    assert_eq!(
        ops::copy(&mut disk, "/Home", "/home/Documents/Home", &mut LeftOut::default(), &mut always()),
        Err(Halt::Error(FsError::IntoItself))
    );
    assert_eq!(
        ops::copy(&mut disk, "/Home", "/Home again", &mut LeftOut::default(), &mut always()),
        Err(Halt::Error(FsError::AlreadyExists))
    );
    assert_eq!(ops::copy(&mut disk, "/missing", "/x", &mut LeftOut::default(), &mut always()), Err(Halt::Error(FsError::NotFound)));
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

/// The answer when the first thing that could not be put anywhere is still where it was.
fn unpasted(source: &str, halt: Halt) -> Unpasted {
    Unpasted { source: source.into(), halt, has_arrived: false }
}

#[test]
fn pasting_copies_or_moves() {
    let mut disk = sample();
    let letter = [String::from("/Home/Documents/letter.txt")];

    // A copy into another folder keeps its name.
    assert_eq!(ops::paste(&mut disk, &letter, false, "/Home", &mut LeftOut::default(), &mut always()).unwrap(), ["letter.txt"]);
    assert_eq!(read(&mut disk, "/Home/letter.txt").len(), 2000);
    assert!(ops::exists(&mut disk, "/Home/Documents/letter.txt"));
    // A copy next to the thing itself, and another one, get names of their own.
    assert_eq!(ops::paste(&mut disk, &letter, false, "/Home/Documents", &mut LeftOut::default(), &mut always()).unwrap(), ["letter - copy.txt"]);
    assert_eq!(
        ops::paste(&mut disk, &letter, false, "/Home/Documents", &mut LeftOut::default(), &mut always()).unwrap(),
        ["letter - copy 2.txt"]
    );
    // A folder, with what is in it; several things at once.
    let two = [String::from("/Home/Documents"), String::from("/readme.txt")];
    assert_eq!(
        ops::paste(&mut disk, &two, false, "/Home/Pictures", &mut LeftOut::default(), &mut always()).unwrap(),
        ["Documents", "readme.txt"]
    );
    assert_eq!(FileSystem::list(&mut disk, "/Home/Pictures/Documents").unwrap().len(), 3);

    // Moving takes the thing away from where it was.
    assert_eq!(ops::paste(&mut disk, &letter, true, "/", &mut LeftOut::default(), &mut always()).unwrap(), ["letter.txt"]);
    assert!(!ops::exists(&mut disk, "/Home/Documents/letter.txt"));
    assert_eq!(read(&mut disk, "/letter.txt").len(), 2000);
    // To where it is already: nothing happens.
    let moved = [String::from("/letter.txt")];
    assert_eq!(ops::paste(&mut disk, &moved, true, "/", &mut LeftOut::default(), &mut always()).unwrap(), ["letter.txt"]);
    // Not over something else.
    assert_eq!(
        ops::paste(&mut disk, &moved, true, "/Home", &mut LeftOut::default(), &mut always()),
        Err(unpasted("/letter.txt", Halt::Error(FsError::AlreadyExists)))
    );
    assert!(ops::exists(&mut disk, "/letter.txt"));
    // A folder with its contents, but not into itself, copied or moved.
    let home = [String::from("/Home")];
    for cut in [false, true] {
        assert_eq!(
            ops::paste(&mut disk, &home, cut, "/Home/Pictures", &mut LeftOut::default(), &mut always()),
            Err(unpasted("/Home", Halt::Error(FsError::IntoItself)))
        );
    }
    let pictures = [String::from("/Home/Pictures")];
    assert_eq!(ops::paste(&mut disk, &pictures, true, "/", &mut LeftOut::default(), &mut always()).unwrap(), ["Pictures"]);
    assert_eq!(read(&mut disk, "/Pictures/sun.bmp").len(), 70_000);
    assert_eq!(read(&mut disk, "/Pictures/Documents/letter - copy.txt").len(), 2000);
    // What is gone cannot be pasted.
    assert_eq!(
        ops::paste(&mut disk, &pictures, false, "/", &mut LeftOut::default(), &mut always()),
        Err(unpasted("/Home/Pictures", Halt::Error(FsError::NotFound)))
    );
}

#[test]
fn what_is_not_all_there_is_known_by_its_name() {
    for number in [1, 2, 13] {
        assert!(ops::is_unfinished(&names::numbered(ops::UNFINISHED, number)));
    }
    for name in [".copyright", ".copy 2.txt", ".copy ", ".copy  2", ".copy two", "a.copy", "copy", ""] {
        assert!(!ops::is_unfinished(name), "{name}");
    }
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
        ops::paste(&mut disk, &home, false, "/", &mut LeftOut::default(), &mut three_times),
        Err(unpasted("/Home", Halt::Stopped))
    );
    // The copy would have been "/Home - copy".
    assert_eq!(FileSystem::list(&mut disk, "/").unwrap().len(), 2);
    assert_eq!(ops::measure(&mut disk, "/Home").unwrap().files, 5);
}

// --- The words for one thing and for several ------------------------------------

#[test]
fn things_are_called_by_name_or_by_number() {
    use super::several::{called, contents, listed};
    assert_eq!(called(&["notes.txt"]).to_string(), "notes.txt");
    assert_eq!(called(&["a", "b", "c"]).to_string(), "3 things");
    assert_eq!(listed(&[]), "nothing");
    assert_eq!(listed(&["a"]), "a");
    assert_eq!(listed(&["a", "b"]), "a and b");
    assert_eq!(listed(&["a", "b", "c"]), "a, b and c");
    assert_eq!(listed(&["a", "b", "c", "d"]), "a, b, c and d");
    // From five on the sentence would be longer than its window.
    assert_eq!(listed(&["a", "b", "c", "d", "e"]), "a, b, c and 2 more");
    assert_eq!(listed(&["a", "b", "c", "d", "e", "f", "g"]), "a, b, c and 4 more");
    let measure = |files, folders| Measure {
        bytes: 0,
        files,
        folders,
        ..Measure::default()
    };
    assert_eq!(contents(measure(0, 0)), "Nothing");
    assert_eq!(contents(measure(1, 0)), "1 file");
    assert_eq!(contents(measure(0, 2)), "2 folders");
    assert_eq!(contents(measure(3, 1)), "3 files, 1 folder");
}

#[test]
fn the_question_before_deleting_names_what_goes() {
    use super::several::{Words, delete_question};
    let measure = |files, folders| Measure {
        bytes: 0,
        files,
        folders,
        ..Measure::default()
    };
    // One thing: the words there were before several could be chosen.
    assert_eq!(
        delete_question(&[("notes.txt", false)], measure(1, 0)),
        Words::new(
            "Delete this file?",
            String::from("Do you want to delete notes.txt? It cannot be brought back.")
        )
    );
    assert_eq!(
        delete_question(&[("Documents", true)], measure(0, 0)).text,
        "Do you want to delete the folder Documents? It cannot be brought back."
    );
    assert_eq!(
        delete_question(&[("Documents", true)], measure(3, 1)),
        Words::new(
            "Delete this folder?",
            String::from(
                "Do you want to delete the folder Documents and everything in it (3 files, 1 folder)? It cannot be \
                 brought back."
            )
        )
    );
    // Several files: they are named, and that is all there is to say.
    assert_eq!(
        delete_question(&[("a.txt", false), ("b.txt", false)], measure(2, 0)),
        Words::new(
            "Delete these 2 things?",
            String::from("Do you want to delete a.txt and b.txt? They cannot be brought back.")
        )
    );
    // Folders among them: what they hold goes too, and is counted without
    // the files that are named.
    assert_eq!(
        delete_question(&[("a.txt", false), ("Documents", true), ("Empty", true)], measure(4, 1)).text,
        "Do you want to delete a.txt, Documents and Empty, and what the folders among them hold (3 files, 1 folder)? \
         They cannot be brought back."
    );
    // Empty folders hold nothing to speak of.
    assert_eq!(
        delete_question(&[("a.txt", false), ("Empty", true)], measure(1, 0)).text,
        "Do you want to delete a.txt and Empty? They cannot be brought back."
    );
    let six = [("a", false), ("b", false), ("c", false), ("d", false), ("e", false), ("f", true)];
    assert_eq!(
        delete_question(&six, measure(5, 0)),
        Words::new(
            "Delete these 6 things?",
            String::from("Do you want to delete a, b, c and 3 more? They cannot be brought back.")
        )
    );
}

#[test]
fn what_was_done_is_said_for_one_and_for_several() {
    use super::several::{copied, deleted, name_taken, not_deleted, pasted, too_many_to_open};
    assert_eq!(deleted(&["notes.txt"]).to_string(), "Deleted notes.txt.");
    assert_eq!(deleted(&["a", "b", "c"]).to_string(), "Deleted 3 things.");
    assert_eq!(copied(&["notes.txt"], false).to_string(), "Copied notes.txt. Paste it where you want the copy.");
    assert_eq!(copied(&["notes.txt"], true).to_string(), "notes.txt moves to where you paste it.");
    assert_eq!(copied(&["a", "b"], false).to_string(), "Copied 2 things. Paste them where you want the copies.");
    assert_eq!(copied(&["a", "b"], true).to_string(), "2 things move to where you paste them.");
    assert_eq!(pasted(&["notes - copy.txt"], false).to_string(), "Pasted notes - copy.txt.");
    assert_eq!(pasted(&["notes.txt"], true).to_string(), "Moved notes.txt here.");
    assert_eq!(pasted(&["a", "b", "c"], false).to_string(), "Pasted 3 things.");
    assert_eq!(pasted(&["a", "b", "c"], true).to_string(), "Moved 3 things here.");
    let words = not_deleted("locked.txt", "The disk does not answer.");
    assert_eq!(words.title, "Not everything was deleted");
    assert_eq!(words.text, "locked.txt could not be deleted. The disk does not answer.");
    assert_eq!(
        name_taken("Notes", "on the desktop").text,
        "There is already something called Notes on the desktop. Choose another name."
    );
    assert_eq!(
        too_many_to_open(12, 8).text,
        "12 things are selected. Select 8 or fewer to open them together."
    );
}

#[test]
fn what_letting_go_over_a_folder_would_do() {
    use super::drop::{Dropping, Wish, into_folder};
    let paths = |paths: &[&str]| -> Vec<String> { paths.iter().map(|path| String::from(*path)).collect() };
    let notes = paths(&["/Home/Documents/notes.txt"]);
    // Into another folder: moved, and copied with the key for it.
    assert_eq!(into_folder(&notes, "/Home/Pictures", Wish::None), Dropping::Move);
    assert_eq!(into_folder(&notes, "/Home/Pictures", Wish::Copy), Dropping::Copy);
    assert_eq!(into_folder(&notes, "/", Wish::None), Dropping::Move);
    // Where it lies already: nothing to move. A copy gets a name of its
    // own there.
    assert_eq!(into_folder(&notes, "/Home/Documents", Wish::None), Dropping::Nothing);
    assert_eq!(into_folder(&notes, "/home/documents", Wish::None), Dropping::Nothing);
    assert_eq!(into_folder(&notes, "/Home/Documents", Wish::Copy), Dropping::Copy);
    // A folder onto itself and into a folder inside it, moved or copied.
    let work = paths(&["/Home/Work"]);
    for wish in [Wish::None, Wish::Move, Wish::Copy] {
        assert_eq!(into_folder(&work, "/Home/Work", wish), Dropping::Nothing);
        assert_eq!(into_folder(&work, "/HOME/WORK", wish), Dropping::Nothing);
        assert_eq!(into_folder(&work, "/Home/Work/2026/Plans", wish), Dropping::Nothing);
    }
    // A folder whose name only begins the same is another folder.
    assert_eq!(into_folder(&work, "/Home/Workshop", Wish::None), Dropping::Move);
    assert_eq!(into_folder(&work, "/Home", Wish::None), Dropping::Nothing);
    assert_eq!(into_folder(&work, "/Home", Wish::Copy), Dropping::Copy);
    // Several together: onto one of them, nothing.
    let three = paths(&["/Home/a.txt", "/Home/Work", "/Home/b.txt"]);
    assert_eq!(into_folder(&three, "/Home/Work", Wish::None), Dropping::Nothing);
    assert_eq!(into_folder(&three, "/Home/Work", Wish::Copy), Dropping::Nothing);
    assert_eq!(into_folder(&three, "/Home/Documents", Wish::None), Dropping::Move);
    assert_eq!(into_folder(&three, "/Home", Wish::None), Dropping::Nothing);
    // Things from several folders, as a search shows them: the folder one
    // of them lies in takes the others.
    let found = paths(&["/Home/a.txt", "/Home/Documents/b.txt"]);
    assert_eq!(into_folder(&found, "/Home", Wish::None), Dropping::Move);
    assert_eq!(into_folder(&found, "/Home/Documents", Wish::None), Dropping::Move);
    // Nothing at all is nothing.
    assert_eq!(into_folder(&[], "/Home", Wish::None), Dropping::Nothing);
    assert_eq!(into_folder(&[], "/Home", Wish::Copy), Dropping::Nothing);
}

#[test]
fn what_is_dragged_to_another_volume_is_copied() {
    use super::drop::{Dropping, Wish, into_folder};
    let paths = |paths: &[&str]| -> Vec<String> { paths.iter().map(|path| String::from(*path)).collect() };
    let here = paths(&["/Home/a.txt", "/Home/Work"]);
    let there = paths(&["/Volumes/STICK/a.txt"]);
    for (sources, into) in [
        (&here, "/Volumes/STICK"),
        (&here, "/Volumes/STICK/Photos"),
        (&there, "/Home"),
        (&there, "/Volumes/STICK 2"),
    ] {
        assert_eq!(into_folder(sources, into, Wish::None), Dropping::Copy, "{into}");
        assert_eq!(into_folder(sources, into, Wish::Copy), Dropping::Copy, "{into}");
        assert_eq!(into_folder(sources, into, Wish::Move), Dropping::Move, "{into}");
    }
    // On one volume nothing is different, whichever it is.
    assert_eq!(into_folder(&there, "/volumes/stick/Photos", Wish::None), Dropping::Move);
    assert_eq!(into_folder(&there, "/Volumes/STICK", Wish::None), Dropping::Nothing);
    assert_eq!(into_folder(&there, "/Volumes/STICK", Wish::Move), Dropping::Nothing);
    assert_eq!(into_folder(&here, "/Home/Documents", Wish::Move), Dropping::Move);
    // The keys, and both of them.
    assert_eq!([(false, false), (false, true), (true, false), (true, true)].map(|(ctrl, shift)| Wish::of(ctrl, shift)), [
        Wish::None,
        Wish::Move,
        Wish::Copy,
        Wish::Copy
    ]);
}

#[test]
fn a_list_can_have_an_order_of_its_own() {
    /// Disks, which are listed as they are to stand.
    struct Disks;
    impl Files for Disks {
        fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
            let names: &[&str] = if path == "/disks" { &["SYSTEM", "music", "ARCHIVE"] } else { return Err(FsError::NotFound) };
            Ok(names.iter().map(|name| Metadata { name: String::from(*name), is_dir: true, size: 0, modified: None }).collect())
        }
        fn is_in_order(&self, path: &str) -> bool {
            path == "/disks"
        }
        fn metadata(&mut self, _: &str) -> Result<Metadata, FsError> {
            Err(FsError::NotFound)
        }
        fn read_at(&mut self, _: &str, _: u64, _: &mut [u8]) -> Result<usize, FsError> {
            Err(FsError::NotFound)
        }
        fn write(&mut self, _: &str, _: &[u8], _: WriteMode) -> Result<(), FsError> {
            Err(FsError::NotFound)
        }
        fn create_dir(&mut self, _: &str) -> Result<(), FsError> {
            Err(FsError::NotFound)
        }
        fn remove(&mut self, _: &str) -> Result<(), FsError> {
            Err(FsError::NotFound)
        }
        fn rename(&mut self, _: &str, _: &str) -> Result<(), FsError> {
            Err(FsError::NotFound)
        }
        fn sync(&mut self, _: &str) -> Result<(), FsError> {
            Ok(())
        }
    }
    let names = |explorer: &Explorer| explorer.entries().iter().map(|entry| entry.name.clone()).collect::<Vec<_>>();
    let mut explorer = Explorer::new("/", 10, &mut Disks);
    explorer.go_to("/disks", &mut Disks);
    assert_eq!(names(&explorer), ["SYSTEM", "music", "ARCHIVE"]);
    explorer.sort_by(Column::Name);
    explorer.set_search("m");
    assert_eq!(names(&explorer), ["SYSTEM", "music"]);
    // A folder on a volume that is gone stays what it is, with the reason:
    // the folder above it is one of all volumes, which nobody has asked for.
    explorer.go_to("/Volumes/STICK/Photos/2026", &mut Disks);
    assert_eq!((explorer.folder(), explorer.error()), ("/Volumes/STICK", Some(FsError::NotFound)));
    explorer.go_to("/disks", &mut Disks);
    explorer.go_to("/Volumes/STICK/Music", &mut Disks);
    explorer.leave("/Volumes/STICK", "/disks", &mut Disks);
    assert_eq!((explorer.folder(), explorer.entries().len()), ("/disks", 3));
    // Back leads to what was shown before, and neither to the volume nor from the
    // disks to the disks.
    assert!(explorer.go_back(&mut Disks));
    assert_eq!(explorer.folder(), "/");
    assert!(!explorer.go_back(&mut Disks));
}

#[test]
fn a_move_that_a_drop_would_make_is_one_that_pasting_makes() {
    use super::drop::{Dropping, Wish, into_folder};
    // The rule and the work agree: what the rule calls a move changes the
    // disk, and what it calls nothing would not have.
    let mut disk = sample();
    FileSystem::create_dir(&mut disk, "/Target").unwrap();
    write(&mut disk, "/loose.txt", b"loose");
    let loose = vec![String::from("/loose.txt")];
    assert_eq!(into_folder(&loose, "/", Wish::None), Dropping::Nothing);
    assert_eq!(ops::paste(&mut disk, &loose, true, "/", &mut LeftOut::default(), &mut always()), Ok(vec![String::from("loose.txt")]));
    assert_eq!(read(&mut disk, "/loose.txt"), b"loose");
    assert_eq!(into_folder(&loose, "/Target", Wish::None), Dropping::Move);
    assert_eq!(ops::paste(&mut disk, &loose, true, "/Target", &mut LeftOut::default(), &mut always()), Ok(vec![String::from("loose.txt")]));
    assert_eq!(read(&mut disk, "/Target/loose.txt"), b"loose");
    assert_eq!(FileSystem::metadata(&mut disk, "/loose.txt"), Err(FsError::NotFound));
    // A folder into itself is nothing by the rule, and refused by the work.
    let target = vec![String::from("/Target")];
    assert_eq!(into_folder(&target, "/Target", Wish::Copy), Dropping::Nothing);
    assert_eq!(
        ops::paste(&mut disk, &target, false, "/Target", &mut LeftOut::default(), &mut always()),
        Err(unpasted("/Target", Halt::Error(FsError::IntoItself)))
    );
}

#[test]
fn what_was_let_go_over_a_folder_is_said() {
    use super::several::dropped;
    assert_eq!(dropped(&["notes.txt"], true, None).to_string(), "Moved notes.txt here.");
    assert_eq!(dropped(&["notes - copy.txt"], false, None).to_string(), "Copied notes - copy.txt here.");
    assert_eq!(dropped(&["a", "b", "c"], true, None).to_string(), "Moved 3 things here.");
    assert_eq!(dropped(&["notes.txt"], true, Some("Documents")).to_string(), "Moved notes.txt to Documents.");
    assert_eq!(dropped(&["a", "b"], false, Some("Pictures")).to_string(), "Copied 2 things to Pictures.");
}

#[test]
fn the_recycle_bin_is_a_place_with_a_name_of_its_own() {
    assert_eq!(Place::ALL[4], Place::Bin);
    assert_eq!(Place::Bin.label(), "Recycle Bin");
    assert_eq!(Place::of("/system/recycle"), Some(Place::Bin));
    assert_eq!(title_of("/System/Recycle"), "Recycle Bin");
    // What lies in it is a folder like any other.
    assert_eq!(title_of("/System/Recycle/3"), "3");
    assert_eq!(title_of("/Home/Desktop"), "Desktop");
    assert_eq!(title_of("/"), "Computer");
}

/// A folder whose list is not what lies in it, but things that lie in
/// folders of their own below it: what the Recycle Bin shows.
struct Deep;

impl Files for Deep {
    fn list(&mut self, _: &str) -> Result<Vec<Metadata>, FsError> {
        let entry = |name: &str, is_dir: bool, size: u64| Metadata {
            name: String::from(name),
            is_dir,
            size,
            modified: None,
        };
        Ok(vec![
            entry("10/apple.txt", false, 5),
            entry("2/Zebra.txt", false, 1),
            entry("3/apple.txt", false, 9),
            entry("1/Box", true, 0),
            entry("7/3 wishes.txt", false, 2),
        ])
    }

    fn metadata(&mut self, _: &str) -> Result<Metadata, FsError> {
        Err(FsError::NotFound)
    }

    fn read_at(&mut self, _: &str, _: u64, _: &mut [u8]) -> Result<usize, FsError> {
        Err(FsError::NotFound)
    }

    fn write(&mut self, _: &str, _: &[u8], _: WriteMode) -> Result<(), FsError> {
        Err(FsError::NotFound)
    }

    fn create_dir(&mut self, _: &str) -> Result<(), FsError> {
        Err(FsError::NotFound)
    }

    fn remove(&mut self, _: &str) -> Result<(), FsError> {
        Err(FsError::NotFound)
    }

    fn rename(&mut self, _: &str, _: &str) -> Result<(), FsError> {
        Err(FsError::NotFound)
    }

    fn sync(&mut self, _: &str) -> Result<(), FsError> {
        Err(FsError::NotFound)
    }
}

#[test]
fn entries_that_lie_deeper_are_read_by_what_they_are_called() {
    assert_eq!(label_of("letter.txt"), "letter.txt");
    assert_eq!(label_of("7/letter.txt"), "letter.txt");
    assert_eq!(label_of(""), "");

    let mut explorer = Explorer::new("/System/Recycle", 10, &mut Deep);
    assert_eq!(explorer.title(), "Recycle Bin");
    // In the order of what they are called; two of one name by the whole.
    assert_eq!(names(&explorer), ["1/Box", "7/3 wishes.txt", "10/apple.txt", "3/apple.txt", "2/Zebra.txt"]);
    explorer.sort_by(Column::Size);
    assert_eq!(names(&explorer), ["1/Box", "2/Zebra.txt", "7/3 wishes.txt", "10/apple.txt", "3/apple.txt"]);
    explorer.sort_by(Column::Name);
    // The search looks at what a thing is called, not at where it lies.
    explorer.set_search("APP");
    assert_eq!(names(&explorer), ["10/apple.txt", "3/apple.txt"]);
    explorer.set_search("3");
    assert_eq!(names(&explorer), ["7/3 wishes.txt"]);
    explorer.set_search("");
    // The two of one name are two things: each is chosen by itself, and
    // its path is where it lies.
    explorer.select(Some(3));
    assert_eq!(explorer.selected_path().as_deref(), Some("/System/Recycle/3/apple.txt"));
    explorer.toggle(2);
    assert_eq!(explorer.chosen_paths(), ["/System/Recycle/10/apple.txt", "/System/Recycle/3/apple.txt"]);
    explorer.refresh(&mut Deep);
    assert_eq!(explorer.chosen(), [2, 3]);
}

#[test]
fn a_name_for_what_comes_back_beside_its_namesake() {
    let mut taken = |name: &str| name == "letter - restored.txt" || name == "Box - restored";
    assert_eq!(names::restored("letter.txt", &mut taken), "letter - restored 2.txt");
    assert_eq!(names::restored("Box", &mut taken), "Box - restored 2");
    assert_eq!(names::restored("notes.md", &mut taken), "notes - restored.md");
}

#[test]
fn the_words_about_the_recycle_bin() {
    assert_eq!(several::binned(&["a.txt"]).to_string(), "Moved a.txt to the Recycle Bin.");
    assert_eq!(several::binned(&["a.txt", "b.txt", "c"]).to_string(), "Moved 3 things to the Recycle Bin.");
    assert_eq!(several::restored(&["a.txt"]).to_string(), "Restored a.txt.");
    assert_eq!(several::restored(&["a.txt", "b.txt"]).to_string(), "Restored 2 things.");
    let full = several::bin_full_question(&["a.txt"]);
    assert_eq!(full.title, "The volume is full");
    assert_eq!(full.text, "a.txt cannot go to the Recycle Bin. Delete it for good?");
    assert_eq!(
        several::bin_full_question(&["a.txt", "b.txt"]).text,
        "a.txt and b.txt cannot go to the Recycle Bin. Delete them for good?"
    );
    let nowhere = several::nowhere_question(
        "This shortcut leads nowhere",
        "Gone.link leads to /Home/later.txt, and that is not there any more.",
    );
    assert_eq!(nowhere.title, "This shortcut leads nowhere");
    assert_eq!(
        nowhere.text,
        "Gone.link leads to /Home/later.txt, and that is not there any more. Delete the shortcut? It goes to the \
         Recycle Bin."
    );
    let taken = several::restore_taken("letter.txt", "Computer > Home > Documents", "letter - restored.txt");
    assert_eq!(taken.title, "This name is taken");
    assert_eq!(
        taken.text,
        "There is already something called letter.txt in Computer > Home > Documents. Keep both? The one that comes \
         back is then called letter - restored.txt."
    );
    let later = Timestamp { minute: NOON.minute + 1, ..NOON };
    assert!(!several::may_lose_newer(Some(NOON), Some(later)));
    let same_step = Timestamp { second: 1, ..NOON };
    assert_eq!(NOON.second, 0);
    let pairs = [(Some(later), Some(NOON)), (Some(NOON), Some(NOON)), (Some(NOON), Some(same_step))];
    for (there, new) in pairs.into_iter().chain([(None, Some(NOON)), (Some(NOON), None), (None, None)]) {
        assert!(several::may_lose_newer(there, new), "{there:?} {new:?}");
    }
    let inside = Measure {
        bytes: 5000,
        files: 4,
        folders: 1,
        ..Measure::default()
    };
    let question = several::empty_question(3, inside);
    assert_eq!(question.title, "Empty the Recycle Bin?");
    assert_eq!(
        question.text,
        "Do you want to delete the 3 things in the Recycle Bin for good (4 files, 1 folder, 5 KB)? They cannot be \
         brought back."
    );
    let one = Measure {
        bytes: 10,
        files: 1,
        folders: 0,
        ..Measure::default()
    };
    assert_eq!(
        several::empty_question(1, one).text,
        "Do you want to delete the one thing in the Recycle Bin for good (1 file, 1 KB)? It cannot be brought back."
    );
    assert_eq!(several::emptied(1).to_string(), "Emptied the Recycle Bin: 1 thing is gone.");
    assert_eq!(several::emptied(4).to_string(), "Emptied the Recycle Bin: 4 things are gone.");
    assert_eq!(
        several::not_binned("a.txt", "The disk reported an error.").text,
        "a.txt could not be moved to the Recycle Bin. The disk reported an error."
    );
    assert_eq!(several::not_restored("a.txt", "Why.").title, "Not everything was restored");
}

#[test]
fn the_words_about_a_shortcut_on_the_desktop() {
    assert_eq!(several::shortcut_made("Clock", "Clock"), "A shortcut to Clock is on the desktop now.");
    assert_eq!(
        several::shortcut_made("notes.txt", "notes.txt 2"),
        "A shortcut to notes.txt is on the desktop now, called notes.txt 2."
    );
    let failed = several::no_shortcut("Clock", "The volume is full.");
    assert_eq!(failed.title, "The shortcut was not made");
    assert_eq!(failed.text, "A shortcut to Clock could not be put on the desktop. The volume is full.");
}
