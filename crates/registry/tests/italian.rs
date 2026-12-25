//! What the kinds of files are called in Italian, from the files of the
//! language as they are in the repository. The language is one for the whole
//! process, so this test has a process of its own.

use std::fs;
use std::path::Path;

use duffos_lang::{Loaded, files, shown, tr};
use duffos_registry::Value;
use duffos_registry::types::{self, Content};

/// Reads the file that is at `path` on the volume where the repository has it.
fn read(path: &str) -> Option<String> {
    let languages = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../languages");
    fs::read_to_string(languages.join(path.strip_prefix(files::FOLDER)?.trim_start_matches('/'))).ok()
}

#[test]
fn a_kind_has_a_name_in_italian() {
    let texts = [files::path("it", files::COMMON)];
    Loaded::read("it", &texts, read).expect("Italian is in the repository").use_from_now_on();

    let nothing = |_: &str| None;
    for (ending, english, italian) in [
        (types::PROGRAM, "Program", "Programma"),
        (types::PACKAGE, "Package", "Pacchetto"),
        (types::UPDATE, "Update", "Aggiornamento"),
        (types::SHORTCUT, "Shortcut", "Collegamento"),
        ("txt", "Text file", "File di testo"),
        ("png", "Picture", "Immagine"),
        ("", "File", "File"),
        // An ending nobody knows stands where the language wants it.
        ("xyz", "XYZ file", "File XYZ"),
    ] {
        let name = types::of(ending, nothing).name;
        assert_eq!((name.to_string().as_str(), shown(&name).to_string().as_str()), (english, italian));
    }
    assert_eq!(shown(&types::FOLDER).to_string(), "Cartella");

    // What the registry calls a kind is somebody's own word, also where the
    // system has a translation of it.
    let stored = |key: &str| (key == "types/xyz/kind").then(|| Value::Text("Folder".into()));
    let name = types::of("xyz", stored).name;
    assert_eq!((name.to_string().as_str(), shown(&name).to_string().as_str()), ("Folder", "Folder"));

    // "It holds text, not a program."
    let contents = [Content::Any, Content::Text, Content::Program, Content::Package, Content::Shortcut];
    assert_eq!(
        contents.map(|content| tr(content.words())),
        ["qualcos'altro", "testo", "un programma", "un pacchetto", "un collegamento"],
    );
}
