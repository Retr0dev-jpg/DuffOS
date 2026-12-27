//! Tests of the parts of the SDK that run on the build machine: the note
//! of an executable, the arguments, the records of a folder.

extern crate std;

use alloc::vec::Vec;
use std::format;
use std::string::String;

use duffos_abi::{ABI_VERSION, Appearance, DateTime, DirEntry, ENTRY_FOLDER};

use crate::appearance::{Accent, Language, Look, Scale, Theme};
use crate::drag::{self, Carried, Effect, Start};
use crate::env::{Arguments, join_arguments, with_variable};
use crate::fs::parse_entries;
use crate::note::{Note, is_id, padded_len, text_len};
use crate::notify;
use crate::registry::{Value, parse_list};

const ENTRIES: &[(&str, &str)] = &[("id", "hello"), ("name", "Hello"), ("version", "0.4.0")];
const LENGTH: usize = padded_len(ENTRIES);
static NOTE: Note<LENGTH> = Note::new(ENTRIES);

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

#[test]
fn the_note_says_what_the_program_is() {
    let text = NOTE.text();
    // The version the program is built against comes first.
    assert_eq!(text, format!("abi = {ABI_VERSION}\nid = hello\nname = Hello\nversion = 0.4.0\nasks = nothing\n"));
    assert_eq!(text.len(), text_len(ENTRIES));
}

/// A program whose maker has not thought of permissions does not count as one from before there were any.
#[test]
fn the_note_always_says_what_the_program_asks_for() {
    const WITH: &[(&str, &str)] = &[("id", "knock"), ("asks", "network, files"), ("name", "Knock")];
    const NEARLY: &[(&str, &str)] = &[("id", "knock"), ("ask", "network"), ("asks2", "files")];
    static NOTE_WITH: Note<{ padded_len(WITH) }> = Note::new(WITH);
    static NOTE_NEARLY: Note<{ padded_len(NEARLY) }> = Note::new(NEARLY);
    let asks = |text: &str| duffos_exe::Manifest::new(text).get("asks").map(String::from);
    assert_eq!(asks(NOTE_WITH.text()).as_deref(), Some("network, files"));
    assert_eq!(NOTE_WITH.text().matches("asks").count(), 1);
    assert_eq!(asks(NOTE_NEARLY.text()).as_deref(), Some("nothing"));
    assert_eq!(asks(NOTE.text()).as_deref(), Some("nothing"));
}

#[test]
fn the_note_is_laid_out_the_way_the_loader_reads_it() {
    let bytes = NOTE.as_bytes();
    let text = NOTE.text();
    assert_eq!(bytes.len() % 4, 0);
    assert_eq!(u32_at(bytes, 0) as usize, duffos_abi::note::NAME.len());
    assert_eq!(u32_at(bytes, 4) as usize, text.len());
    assert_eq!(u32_at(bytes, 8), duffos_abi::note::TYPE);
    assert_eq!(&bytes[12..19], duffos_abi::note::NAME);
    // The name is filled up to four bytes, and the contents begin there.
    let contents = 12 + duffos_abi::note::NAME.len().next_multiple_of(4);
    assert_eq!(&bytes[contents..contents + text.len()], text.as_bytes());
    assert!(bytes[contents + text.len()..].iter().all(|&byte| byte == 0));
    assert_eq!(bytes.len(), contents + text.len().next_multiple_of(4));
}

#[test]
fn the_loader_takes_the_text_of_the_note() {
    let mut file = [0u8; 8192];
    // One instruction that never returns stands in for the program.
    let length = duffos_exe::build(&[0xEB, 0xFE], NOTE.text(), &mut file).expect("the file is large enough");
    let image = duffos_exe::parse(&file[..length]).expect("an executable the loader takes");
    assert_eq!(image.manifest.get("id"), Some("hello"));
    assert_eq!(image.manifest.name(), Some("Hello"));
    assert_eq!(image.manifest.get("version"), Some("0.4.0"));
}

#[test]
fn notes_of_every_length_are_filled_up_to_four_bytes() {
    const A: &[(&str, &str)] = &[("id", "a")];
    const B: &[(&str, &str)] = &[("id", "ab")];
    const C: &[(&str, &str)] = &[("id", "abc")];
    const D: &[(&str, &str)] = &[("id", "abcd"), ("opens", "txt, log")];
    static NOTE_A: Note<{ padded_len(A) }> = Note::new(A);
    static NOTE_B: Note<{ padded_len(B) }> = Note::new(B);
    static NOTE_C: Note<{ padded_len(C) }> = Note::new(C);
    static NOTE_D: Note<{ padded_len(D) }> = Note::new(D);
    assert_eq!(NOTE_A.text(), format!("abi = {ABI_VERSION}\nid = a\nasks = nothing\n"));
    assert_eq!(NOTE_B.text(), format!("abi = {ABI_VERSION}\nid = ab\nasks = nothing\n"));
    assert_eq!(NOTE_C.text(), format!("abi = {ABI_VERSION}\nid = abc\nasks = nothing\n"));
    assert_eq!(NOTE_D.text(), format!("abi = {ABI_VERSION}\nid = abcd\nopens = txt, log\nasks = nothing\n"));
    for bytes in [NOTE_A.as_bytes(), NOTE_B.as_bytes(), NOTE_C.as_bytes(), NOTE_D.as_bytes()] {
        assert_eq!(bytes.len() % 4, 0);
    }
}

#[test]
fn an_id_is_small_letters_digits_and_dashes() {
    for id in ["hello", "notepad", "file-explorer", "a", "clock2", "abcdefghijklmnopqrstuvwxyzabcdef"] {
        assert!(is_id(id), "{id}");
    }
    for id in ["", "Hello", "2clock", "-a", "two words", "a_b", "a/b", "a.b", "caffè", "abcdefghijklmnopqrstuvwxyzabcdefg"] {
        assert!(!is_id(id), "{id}");
    }
}

#[test]
fn arguments_are_texts_ended_by_zero_bytes() {
    let all = |bytes: &'static [u8]| Arguments::new(bytes).collect::<Vec<_>>();
    assert_eq!(all(b""), Vec::<&str>::new());
    assert_eq!(all(b"one\0"), ["one"]);
    assert_eq!(all(b"one\0two words\0"), ["one", "two words"]);
    // An empty argument is one, and a last one without its zero is taken.
    assert_eq!(all(b"\0x\0"), ["", "x"]);
    assert_eq!(all(b"one\0two"), ["one", "two"]);
    // What is not text comes out empty and does not stop the others.
    assert_eq!(all(b"\xFF\xFE\0ok\0"), ["", "ok"]);
}

#[test]
fn arguments_that_were_joined_come_apart_again() {
    let arguments = ["/Home/a file.txt", "", "--exit", "7", "caffè"];
    let joined = join_arguments(&arguments);
    assert_eq!(joined.iter().filter(|&&byte| byte == 0).count(), arguments.len());
    assert_eq!(Arguments::new(&joined).collect::<Vec<_>>(), arguments);
    assert!(join_arguments(&[]).is_empty());
}

#[test]
fn a_variable_of_an_environment_gets_another_value() {
    let one = with_variable(b"", "PATH", "/Home");
    assert_eq!(one, b"PATH=/Home\0");
    let two = with_variable(&one, "NAME", "Anna=Eve");
    let three = with_variable(&two, "PATH", "");
    assert_eq!(three, b"NAME=Anna=Eve\0PATH=\0");
    assert!(duffos_abi::is_environment(&three));
}

fn record(name: &str, size: u64, flags: u32, modified: DateTime) -> Vec<u8> {
    let header = DirEntry {
        size,
        modified,
        flags,
        name_len: name.len() as u32,
    };
    let mut bytes = duffos_abi::bytes_of(&header).to_vec();
    bytes.extend_from_slice(name.as_bytes());
    bytes.resize(DirEntry::record_len(name.len()), 0);
    bytes
}

#[test]
fn the_records_of_a_folder_are_read() {
    let when = DateTime {
        year: 2026,
        month: 12,
        day: 7,
        hour: 5,
        minute: 30,
        second: 2,
        valid: 1,
    };
    let mut bytes = record("notes.txt", 1234, 0, when);
    bytes.extend(record("Pictures", 0, ENTRY_FOLDER, DateTime::default()));
    bytes.extend(record("caffè e tè.txt", 5_000_000_000, 0, when));
    bytes.extend(record("12345678", 1, 0, DateTime::default()));
    let entries = parse_entries(&bytes);
    let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(names, ["notes.txt", "Pictures", "caffè e tè.txt", "12345678"]);
    assert_eq!(entries[0].size, 1234);
    assert_eq!(entries[0].modified, Some(when));
    assert!(!entries[0].is_folder);
    assert!(entries[1].is_folder);
    assert_eq!(entries[1].modified, None);
    assert_eq!(entries[2].size, 5_000_000_000);
    assert!(parse_entries(&[]).is_empty());
}

#[test]
fn records_that_are_cut_short_end_the_list() {
    let mut bytes = record("first.txt", 1, 0, DateTime::default());
    let second = record("second.txt", 2, 0, DateTime::default());
    // Every cut inside the second record leaves the first one alone.
    for cut in 0..second.len() - 1 {
        let mut cut_short = bytes.clone();
        cut_short.extend_from_slice(&second[..cut]);
        let entries = parse_entries(&cut_short);
        let expected = if cut >= DirEntry::HEADER + "second.txt".len() { 2 } else { 1 };
        assert_eq!(entries.len(), expected, "cut at {cut}");
        assert_eq!(entries[0].name, "first.txt");
    }
    // A name that is not text ends the list as well.
    let mut broken = record("ab", 1, 0, DateTime::default());
    broken[DirEntry::HEADER] = 0xFF;
    bytes.extend(broken);
    bytes.extend(record("third.txt", 3, 0, DateTime::default()));
    let entries = parse_entries(&bytes);
    assert_eq!(entries.iter().map(|entry| entry.name.clone()).collect::<Vec<String>>(), ["first.txt"]);
}

#[test]
fn sizes_are_rounded_up_to_whole_pages() {
    use crate::mem::{PAGE_BYTES, whole_pages};
    assert_eq!(whole_pages(0), Some(0));
    assert_eq!(whole_pages(1), Some(PAGE_BYTES));
    assert_eq!(whole_pages(PAGE_BYTES), Some(PAGE_BYTES));
    assert_eq!(whole_pages(PAGE_BYTES + 1), Some(2 * PAGE_BYTES));
    assert_eq!(whole_pages(usize::MAX), None);
}

#[test]
fn a_listing_of_the_registry_is_read_line_by_line() {
    let listing = "apps/clock/places = [Rome, \"Paris, France\"]\n\
                   apps/clock/seconds = yes\n\
                   apps/clock/title = \"a = b\"\n\
                   system/display/screen size = 1024x768\n\
                   system/taskbar/height = 40\n";
    assert_eq!(
        parse_list(listing),
        [
            (String::from("apps/clock/places"), Value::List(std::vec!["Rome".into(), "Paris, France".into()])),
            (String::from("apps/clock/seconds"), Value::YesNo(true)),
            (String::from("apps/clock/title"), Value::Text("a = b".into())),
            (String::from("system/display/screen size"), Value::Text("1024x768".into())),
            (String::from("system/taskbar/height"), Value::Number(40)),
        ]
    );
    assert!(parse_list("").is_empty());
    // What is no line of a listing is passed over, and so is a value that
    // cannot be read; the lines around it count.
    assert_eq!(
        parse_list("# a remark\n\nno sign\nsystem/a = \"open\nsystem/b = 1\n"),
        [(String::from("system/b"), Value::Number(1))]
    );
}

#[test]
fn a_value_goes_to_the_kernel_as_the_text_the_registry_reads_back() {
    for value in [
        Value::Text("Mist".into()),
        Value::Text("yes".into()),
        Value::Text("two\nlines, a \"quote\" and a \\".into()),
        Value::Text(String::new()),
        Value::Number(-7),
        Value::YesNo(false),
        Value::List(std::vec!["a".into(), "b, c".into(), String::new()]),
        Value::List(Vec::new()),
    ] {
        let text = std::format!("{value}");
        assert!(!text.contains('\n'), "{text:?} would not fit a line of a listing");
        assert_eq!(Value::parse(&text), Ok(value), "{text:?}");
    }
}

#[test]
fn what_is_carried_crosses_the_border_and_comes_back() {
    let files = Carried::Files(std::vec!["/Home/Documents/notes.txt".into(), "/Home/My things".into()]);
    let bytes = files.bytes();
    assert_eq!(bytes, b"/Home/Documents/notes.txt\0/Home/My things\0");
    assert_eq!(Carried::from_bytes(duffos_abi::drag::FILES, &bytes), Some(files));
    let text = Carried::Text("two\nlines".into());
    assert_eq!(Carried::from_bytes(duffos_abi::drag::TEXT, &text.bytes()), Some(text));
    // A path that is empty is no path, and nothing at all is not carried.
    assert_eq!(Carried::Files(std::vec![String::new(), "/a".into()]).bytes(), b"/a\0");
    assert!(Carried::Files(Vec::new()).bytes().is_empty());
    assert_eq!(Carried::from_bytes(duffos_abi::drag::FILES, b"\0\0"), None);
    assert_eq!(Carried::from_bytes(duffos_abi::drag::TEXT, b""), None);
    assert_eq!(Carried::from_bytes(duffos_abi::drag::NONE, b"/a\0"), None);
    assert_eq!(Carried::from_bytes(9, b"/a\0"), None);
}

#[test]
fn the_effects_of_a_drop_have_the_numbers_of_the_contract() {
    use duffos_abi::drag::{COPY, MOVE, NOTHING, USE};
    let numbers: Vec<u64> = [Effect::Nothing, Effect::Move, Effect::Copy, Effect::Use]
        .into_iter()
        .map(drag::effect_number)
        .collect();
    assert_eq!(numbers, [NOTHING, MOVE, COPY, USE]);
    // A window that has said nothing takes nothing.
    assert_eq!(drag::effect_number(Effect::default()), NOTHING);
}

#[test]
fn a_label_is_cut_to_whole_characters() {
    assert_eq!(drag::fitted_label("notes.txt"), "notes.txt");
    let long: String = core::iter::repeat_n('\u{20ac}', 40).collect();
    let fitted = drag::fitted_label(&long);
    assert!(fitted.len() <= duffos_abi::drag::MAX_LABEL);
    assert_eq!(fitted.chars().count(), duffos_abi::drag::MAX_LABEL / 3);
    assert!(fitted.chars().all(|character| character == '\u{20ac}'));
}

#[test]
fn a_thing_goes_with_the_pointer_after_six_pixels() {
    let mut start = Start::new();
    // No button is down: the pointer moves as it likes.
    assert!(!start.moved(500, 500));
    start.press(100, 100);
    assert!(start.is_pressed());
    // Six pixels are not enough, in any direction.
    assert!(!start.moved(106, 100));
    assert!(!start.moved(100, 94));
    assert!(!start.moved(106, 106));
    // The seventh is, across or down; and it is said once.
    assert!(start.moved(107, 100));
    assert!(!start.is_pressed());
    assert!(!start.moved(300, 300));
    start.press(10, 10);
    assert!(start.moved(10, 3));
    // A button that is let go before that begins nothing.
    start.press(10, 10);
    start.moved(12, 12);
    start.release();
    assert!(!start.moved(200, 200));
}

#[test]
fn a_program_reads_how_things_are_to_look() {
    let mut language = [0; 16];
    language[..2].copy_from_slice(b"it");
    let record = Appearance { changes: 3, scale: 6, dark: 1, accent: 1, language };
    let look = Look::of(&record);
    assert_eq!(
        look,
        Look {
            theme: Theme::Dark,
            accent: Accent::Teal,
            scale: Scale::from_percent(150).unwrap(),
            language: Language::parse("it").unwrap(),
        }
    );
    assert_eq!(format!("{look}"), "dark, Teal, 150 %, it");
}

#[test]
fn what_was_not_told_or_is_not_known_is_as_if_nothing_was_chosen() {
    // The bytes behind the end of what an older system wrote stay zero, and
    // so does everything if it does not know the call.
    assert_eq!(Look::of(&Appearance::default()), Look::default());
    assert_eq!(format!("{}", Look::default()), "light, Blue, 100 %, en");
    // What a later system may have more of.
    let later = Appearance { changes: 1, scale: 7, dark: 0, accent: 40, language: [b'x'; 16] };
    assert_eq!(Look::of(&later), Look::default());
}

#[test]
fn a_notification_is_its_title_and_its_text() {
    assert_eq!(notify::words("Alarm 07:00", "Wake up"), "Alarm 07:00\nWake up");
    assert_eq!(notify::words("Only a title", ""), "Only a title");
    // The title is one line, whatever is in it.
    assert_eq!(notify::words("two\nlines", "and a text\nof two"), "two lines\nand a text\nof two");
    // Too long: cut between two characters, and no more than the system takes.
    let long = "è".repeat(duffos_abi::notify::MAX_BYTES);
    let cut = notify::words("x", &long);
    assert_eq!(cut.len(), duffos_abi::notify::MAX_BYTES);
    assert!(cut.starts_with("x\nèè") && cut.ends_with('è'));
    let cut = notify::words("xy", &long);
    assert_eq!(cut.len(), duffos_abi::notify::MAX_BYTES - 1);
}
