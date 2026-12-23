//! What the explorer says in Italian, from the files of the language as they
//! are in the repository. The language is one for the whole process, so this
//! test has a process of its own: the others of this crate are about English.

use std::fs;
use std::path::Path;

use duffos_explorer::ops::Measure;
use duffos_explorer::{Place, names, several, title_of, words};
use duffos_fs::Timestamp;
use duffos_lang::{Loaded, Plain, files, said, shown, tr};

/// Reads the file that is at `path` on the volume where the repository has it.
fn read(path: &str) -> Option<String> {
    let languages = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../languages");
    fs::read_to_string(languages.join(path.strip_prefix(files::FOLDER)?.trim_start_matches('/'))).ok()
}

#[test]
fn the_explorer_speaks_italian() {
    let texts = [files::path("it", files::COMMON)];
    Loaded::read("it", &texts, read).expect("Italian is in the repository").use_from_now_on();

    // Sizes and dates.
    let now = Timestamp { year: 2026, month: 12, day: 6, hour: 12, minute: 0, second: 0 };
    let changed = Timestamp { day: 5, hour: 8, minute: 15, ..now };
    assert_eq!(words::size(1_468_006), "1,4 MB");
    assert_eq!(words::exact_size(57_654), "57.654 byte");
    assert_eq!(words::date(Some(changed), now), "Ieri 08:15");
    assert_eq!(words::date(Some(Timestamp { month: 1, ..changed }), now), "5 gen 08:15");
    assert_eq!(words::long_date(Some(now)), "6 dicembre 2026, 12:00");

    // The places have a name in the language, the folders theirs on the disk.
    assert_eq!(Place::ALL.map(|place| tr(place.label())), ["Home", "Documenti", "Immagini", "Computer", "Cestino"]);
    assert_eq!(title_of("/Home/Documents"), "Documents");
    assert_eq!(title_of(Place::Bin.path()), "Cestino");

    // The names of new files, and what stands in the way of one.
    assert_eq!(names::copy_of("Note.txt", &mut |_| false), "Note - copia.txt");
    assert_eq!(names::copy_of("Note.txt", &mut |name| name == "Note - copia.txt"), "Note - copia 2.txt");
    assert_eq!(names::restored("Lavori", &mut |_| false), "Lavori - ripristinato");
    assert_eq!(names::check(".."), Err("Un nome non può essere fatto di soli punti."));

    // Whole sentences, for one thing and for several.
    let held = Measure { files: 2, folders: 1, ..Measure::default() };
    let question = several::delete_question(&[("Lavori", true)], held);
    assert_eq!(question.title, "Eliminare questa cartella?");
    assert_eq!(
        question.text,
        "Vuoi eliminare la cartella Lavori e tutto quello che contiene (2 file, 1 cartella)? Non si potrà recuperare.",
    );
    assert_eq!(several::listed(&["a", "b", "c", "d", "e"]), "a, b, c e altri 2");
    assert_eq!(
        several::name_taken("a.txt", "on the desktop").text,
        "C'è già qualcosa di nome a.txt on the desktop. Scegli un altro nome.",
        "where the thing is, is a text of the program that says it",
    );

    // What a status line says is English for the log, a size in it as well.
    let done = several::binned(&["a.txt", "b.txt"]);
    assert_eq!(shown(&done).to_string(), "Spostati 2 elementi nel Cestino.");
    assert_eq!(done.to_string(), "Moved 2 things to the Recycle Bin.");
    let sized = said!("{names} and {last}", names = Plain("a.txt"), last = words::Size(1_468_006));
    assert_eq!(shown(&sized).to_string(), "a.txt e 1,4 MB");
    assert_eq!(sized.to_string(), "a.txt and 1.4 MB");

    // It has one line, and on a screen of 640x480 room for 62 characters
    // beside "3 elementi".
    for text in [
        several::NOTHING_TO_PASTE,
        several::NOTHING_CHOSEN,
        several::ONE_NAME_AT_A_TIME,
        several::BIN_IS_EMPTY,
        several::RESTORE_IT_FIRST,
        several::BIN_TAKES_DELETED,
    ] {
        assert!(tr(text).chars().count() <= 62, "{}", tr(text));
    }
}
