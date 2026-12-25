//! The check, on two small repositories.

use std::{env, process};

use super::*;

/// Two repositories in a folder of their own, which goes when the test ends.
struct Two(PathBuf);

impl Two {
    fn new(test: &str) -> Self {
        let two = Self(env::temp_dir().join(format!("duffos-lang-{}-{test}", process::id())));
        // The system: a kernel with what it shows before the desktop, a crate that
        // everything is made of, and one that only the prompt is made of.
        two.write("DuffOS/Cargo.toml", "[workspace]\n");
        two.write(
            "DuffOS/kernel/Cargo.toml",
            "[dependencies]\nduffos-fs = { path = \"../crates/fs\" }\nduffos-bootui = { path = \"../crates/bootui\" }\n",
        );
        two.write("DuffOS/crates/bootui/Cargo.toml", "[dependencies]\n");
        two.write("DuffOS/crates/bootui/src/lib.rs", "t!(\"Turn off\");");
        two.write("DuffOS/kernel/src/main.rs", "mod menu;");
        two.write("DuffOS/kernel/src/menu.rs", "tr(\"Shut down\");");
        two.write("DuffOS/crates/fs/Cargo.toml", "[dependencies]\n");
        two.write("DuffOS/crates/fs/src/lib.rs", "#[cfg(test)]\nmod tests;\n\nt!(\"no space left\");");
        two.write("DuffOS/crates/fs/src/tests.rs", "tr(\"of a test\");");
        two.write("DuffOS/crates/shell/Cargo.toml", "[dependencies]\nduffos-fs = { path = \"../fs\" }\n");
        two.write(
            "DuffOS/crates/shell/src/lib.rs",
            "tf!(\"{count} files\", count = 2);\npub const ID: &str = \"prompt\";",
        );
        // The programs: the prompt, whose id is a constant, and two that share
        // a library and nothing else; one is built from the source of another.
        two.write(
            "Apps/Cargo.toml",
            "[workspace.dependencies]\nduffos-shell = { path = \"../DuffOS/crates/shell\" }\nfiles = { path = \"files\" }\n",
        );
        two.write(
            "Apps/programs.txt",
            "# The programs, and a library.\nterminal /System/Apps/prompt.app\npeek\npeek-more\nclock /samples/clock.duff\n\
             shapes /System/Libraries/shapes.dlib\n",
        );
        two.write("Apps/terminal/Cargo.toml", "[dependencies]\nduffos-shell.workspace = true\n");
        two.write("Apps/terminal/src/main.rs", "program! { id: shell::ID, name: \"Prompt\", }");
        for id in ["peek", "clock"] {
            two.write(&format!("Apps/{id}/Cargo.toml"), "[dependencies]\nfiles = { workspace = true }\n");
            let source = format!("program! {{ id: \"{id}\", name: \"{id}\" }} tr(\"Of {id}\");");
            two.write(&format!("Apps/{id}/src/main.rs"), &source);
        }
        two.write(
            "Apps/peek-more/Cargo.toml",
            "[dependencies]\nfiles.workspace = true\n\n[[bin]]\npath = \"../peek/src/main.rs\"\n",
        );
        two.write("Apps/files/Cargo.toml", "[dependencies]\n");
        two.write("Apps/files/src/lib.rs", "\ntr(\"Open|state\");");
        two
    }

    fn write(&self, file: &str, text: &str) {
        let path = self.0.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn check(&self) -> Report {
        check(&self.0.join("DuffOS"), &self.0.join("Apps")).unwrap()
    }

    /// Translates everything there is.
    fn translate(&self) {
        self.write("DuffOS/languages/it/language.txt", include_str!("../../../../languages/it/language.txt"));
        self.write("DuffOS/languages/it/common.txt", "\"no space left\" = \"non c'è più spazio\"\n");
        self.write("DuffOS/languages/it/system.txt", "\"Shut down\" = \"Spegni\"\n\"clock\" = \"Orologio\"\n");
        self.write("DuffOS/languages/it/boot.txt", "\"Turn off\" = \"Spegni\"\n");
        self.write("DuffOS/languages/it/prompt.txt", "\"{count} files\" = \"{count} file\"\n");
        self.write("Apps/languages/it/common.txt", "\"Open|state\" = \"Aperto\"\n");
        self.write("Apps/languages/it/peek.txt", "\"Of peek\" = \"Di peek\"\n");
        self.write("Apps/languages/it/clock.txt", "\"Of clock\" = \"Di clock\"\n");
    }
}

impl Drop for Two {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The findings in Italian, as `file:line what`.
fn found(report: &Report) -> Vec<String> {
    let [italian] = report.languages.as_slice() else { panic!("{report}") };
    // Whichever way the build machine writes paths.
    let line = |finding: &Finding| format!("{}:{} {}", finding.file.replace('\\', "/"), finding.line, finding.what.replace('\\', "/"));
    italian.findings.iter().map(line).collect()
}

#[test]
fn a_language_that_has_everything_is_complete() {
    let two = Two::new("complete");
    let report = two.check();
    assert_eq!((report.texts, report.is_complete()), (7, true), "without any language there is nothing to do");
    two.translate();
    let report = two.check();
    assert_eq!(found(&report), [""; 0]);
    assert!(report.is_complete());
    assert_eq!(report.to_string(), "7 texts marked for translation.\nItaliano (it): complete.\n");
}

#[test]
fn a_new_language_gets_the_lines_it_has_to_fill_in() {
    let two = Two::new("new");
    two.write("DuffOS/languages/it/language.txt", include_str!("../../../../languages/it/language.txt"));
    let report = two.check();
    assert!(!report.is_complete());
    assert_eq!(
        found(&report),
        [
            "Apps/languages/it/clock.txt:0 # Apps/clock/src/main.rs:1\n\"Of clock\" = \"\"",
            // Several programs are made of the library.
            "Apps/languages/it/common.txt:0 # Apps/files/src/lib.rs:2\n\"Open|state\" = \"\"",
            // Built twice, but one program.
            "Apps/languages/it/peek.txt:0 # Apps/peek/src/main.rs:1\n\"Of peek\" = \"\"",
            "DuffOS/languages/it/boot.txt:0 # DuffOS/crates/bootui/src/lib.rs:1\n\"Turn off\" = \"\"",
            "DuffOS/languages/it/common.txt:0 # DuffOS/crates/fs/src/lib.rs:4\n\"no space left\" = \"\"",
            // Only the prompt is made of the shell.
            "DuffOS/languages/it/prompt.txt:0 # DuffOS/crates/shell/src/lib.rs:1\n\"{count} files\" = \"\"",
            "DuffOS/languages/it/system.txt:0 # DuffOS/kernel/src/menu.rs:1\n\"Shut down\" = \"\"",
        ]
    );
    let shown = report.to_string();
    assert!(shown.starts_with("7 texts marked for translation.\nItaliano (it): 7 things to do.\n\nApps"), "{shown}");
}

#[test]
fn a_text_has_to_be_where_everybody_who_shows_it_looks() {
    let two = Two::new("where");
    two.translate();
    // Peek has it now and Clock has not.
    two.write("Apps/languages/it/common.txt", "");
    two.write("Apps/languages/it/peek.txt", "\"Of peek\" = \"Di peek\"\n\"Open|state\" = \"Aperto\"\n");
    assert_eq!(found(&two.check()), ["Apps/languages/it/common.txt:0 # Apps/files/src/lib.rs:2\n\"Open|state\" = \"\""]);
    two.write("Apps/languages/it/clock.txt", "\"Of clock\" = \"Di clock\"\n\"Open|state\" = \"Aperto\"\n");
    assert!(two.check().is_complete());
    // What the system has for everybody, the programs need not have.
    two.write("Apps/peek/src/main.rs", "program! { id: \"peek\", name: \"peek\" } tr(\"no space left\");");
    two.write("Apps/languages/it/peek.txt", "\"Open|state\" = \"Aperto\"\n");
    assert!(two.check().is_complete());
    // The system does not count on the programs.
    two.write("DuffOS/languages/it/common.txt", "");
    two.write("Apps/languages/it/common.txt", "\"no space left\" = \"non c'è più spazio\"\n");
    assert_eq!(
        found(&two.check()),
        [
            "DuffOS/languages/it/common.txt:0 # DuffOS/crates/fs/src/lib.rs:4\n\"no space left\" = \"\"",
        ]
    );
}

#[test]
fn a_program_that_reads_the_texts_of_another_one_needs_none_of_its_own() {
    let two = Two::new("shared");
    two.translate();
    // Both are made of the crate that sets up a disk, and nobody else is.
    let programs = "terminal /System/Apps/prompt.app\npeek\nclock /samples/clock.duff\nrecovery\nsetup\n";
    two.write("Apps/programs.txt", programs);
    for id in ["recovery", "setup"] {
        two.write(&format!("Apps/{id}/Cargo.toml"), "[dependencies]\nshared = { path = \"../shared\" }\n");
        let source = format!("program! {{ id: \"{id}\", name: \"{id}\" }} tr(\"Of {id}\");");
        two.write(&format!("Apps/{id}/src/main.rs"), &source);
    }
    two.write("Apps/shared/Cargo.toml", "[dependencies]\n");
    two.write("Apps/shared/src/lib.rs", "t!(\"on the disk\");");
    // It belongs to the one whose file both of them read.
    assert_eq!(
        found(&two.check()),
        [
            "Apps/languages/it/recovery.txt:0 # Apps/recovery/src/main.rs:1\n\"Of recovery\" = \"\"",
            "Apps/languages/it/setup.txt:0 # Apps/setup/src/main.rs:1\n\"Of setup\" = \"\"",
            "Apps/languages/it/setup.txt:0 # Apps/shared/src/lib.rs:1\n\"on the disk\" = \"\"",
        ]
    );
    let of_setup = "\"Of setup\" = \"Di setup\"\n\"on the disk\" = \"sul disco\"\n";
    two.write("Apps/languages/it/setup.txt", of_setup);
    two.write("Apps/languages/it/recovery.txt", "\"Of recovery\" = \"Di recovery\"\n");
    assert_eq!(found(&two.check()), [""; 0]);
    // Once is enough, and the other way round it is not shared.
    two.write("Apps/languages/it/recovery.txt", "\"Of recovery\" = \"Di recovery\"\n\"on the disk\" = \"sul disco\"\n");
    assert_eq!(found(&two.check()), ["Apps/languages/it/recovery.txt:2 \"on the disk\" is in setup.txt already"]);
    two.write("Apps/languages/it/setup.txt", "\"Of setup\" = \"Di setup\"\n");
    let found = found(&two.check());
    assert_eq!(found, ["Apps/languages/it/setup.txt:0 # Apps/shared/src/lib.rs:1\n\"on the disk\" = \"\""]);
}

#[test]
fn a_text_that_everybody_has_stands_in_no_other_file() {
    let two = Two::new("doubled");
    two.translate();
    two.write("DuffOS/languages/it/prompt.txt", "\"{count} files\" = \"{count} file\"\n\"no space left\" = \"pieno\"\n");
    two.write("Apps/languages/it/common.txt", "\n\"no space left\" = \"pieno\"\n\"Open|state\" = \"Aperto\"\n");
    two.write("Apps/languages/it/peek.txt", "\"Of peek\" = \"Di peek\"\n\"Open|state\" = \"Aperta\"\n");
    two.write("Apps/files/src/lib.rs", "tr(\"Open|state\");\ntr(\"no space left\");");
    assert_eq!(
        found(&two.check()),
        [
            "Apps/languages/it/common.txt:2 \"no space left\" is in common.txt already",
            "Apps/languages/it/peek.txt:2 \"Open|state\" is in common.txt already",
            "DuffOS/languages/it/prompt.txt:2 \"no space left\" is in common.txt already",
        ]
    );
}

#[test]
fn what_is_shown_before_the_desktop_has_a_file_of_its_own() {
    let two = Two::new("boot");
    two.translate();
    // The kernel shows it as well, and finds it with what everybody has.
    two.write("DuffOS/kernel/src/lib.rs", "t!(\"Turn off\");");
    two.write("DuffOS/languages/it/common.txt", "\"no space left\" = \"pieno\"\n\"Turn off\" = \"Spegni\"\n");
    assert_eq!(found(&two.check()), [""; 0]);
    // Which the boot does not.
    two.write("DuffOS/languages/it/boot.txt", "");
    assert_eq!(found(&two.check()), ["DuffOS/languages/it/boot.txt:0 # DuffOS/crates/bootui/src/lib.rs:1, DuffOS/kernel/src/lib.rs:1\n\"Turn off\" = \"\""]);
}

#[test]
fn a_hint_of_more_than_one_word_is_told() {
    let two = Two::new("hint");
    two.translate();
    // "Set|a value" would stand on the button as it is, and only in English.
    two.write("Apps/files/src/lib.rs", "tr(\"Set|a value\");\ntr(\"yes | no\");\ntr(\"Open|state\");");
    two.write(
        "Apps/languages/it/common.txt",
        "\"Set|a value\" = \"Imposta\"\n\"yes | no\" = \"sì | no\"\n\"Open|state\" = \"Aperto\"\n",
    );
    assert_eq!(
        found(&two.check()),
        [
            "Apps/languages/it/common.txt:1 the \"|\" of \"Set|a value\" is shown as it is in English: what tells a text apart \
             is one word"
        ]
    );
}

#[test]
fn what_is_wrong_in_a_file_is_told_with_its_line() {
    let two = Two::new("wrong");
    two.translate();
    two.write(
        "DuffOS/languages/it/prompt.txt",
        "# The prompt.\n\"{count} files\" = \"{numero} file\"\n\"no space left\" = \"pieno\"\n\"Gone\" = \"Via\"\nnonsense\n\
         \"{count} files\" = \"{count} file\"\n",
    );
    two.write("Apps/languages/it/common.txt", "\"Open|state\" = \"Aperto|state\"\n");
    two.write("Apps/languages/it/nobody.txt", "\"Open\" = \"Apri\"\n");
    two.write("DuffOS/languages/it/common.txt", "\"no space left\" = \"non c'è più spazio\"\n\"Of peek\" = \"Di peek\"\n");
    two.write("DuffOS/languages/it/language.txt", "name = Italiano\nmonths = gennaio\n");
    let report = two.check();
    let mut found = found(&report);
    let lacks: Vec<String> = found.extract_if(.., |line| line.contains("there is no line")).collect();
    assert_eq!(lacks.len(), locale::NAMES.len() - 2, "{lacks:?}");
    assert!(lacks.contains(&"DuffOS/languages/it/language.txt:0 there is no line \"short days = ...\"".to_string()));
    assert_eq!(
        found,
        [
            "Apps/languages/it/common.txt:1 the translation of \"Open|state\" is shown as it is, and what follows the \"|\" does not \
             belong in it",
            "Apps/languages/it/nobody.txt:0 nobody reads this file: there is no program with this id",
            "Apps/languages/it/peek.txt:1 \"Of peek\" is in common.txt already",
            // Which is a text of the programs, and has its place there.
            "DuffOS/languages/it/common.txt:2 nobody shows \"Of peek\"",
            "DuffOS/languages/it/language.txt:2 a year has 12 months and a week 7 days, with blanks between them",
            "DuffOS/languages/it/prompt.txt:2 the translation of \"{count} files\" does not have the same names in braces",
            "DuffOS/languages/it/prompt.txt:3 \"no space left\" is in common.txt already",
            "DuffOS/languages/it/prompt.txt:4 whoever reads this file does not show \"Gone\"",
            "DuffOS/languages/it/prompt.txt:5 a text has to stand in quotes",
            "DuffOS/languages/it/prompt.txt:6 \"{count} files\" is there twice",
        ]
    );
}

#[test]
fn a_language_of_the_programs_alone_has_no_name() {
    let two = Two::new("alone");
    two.translate();
    two.write("Apps/languages/de/peek.txt", "\"Of peek\" = \"Von Peek\"\n");
    let report = two.check();
    let german = &report.languages[0];
    assert_eq!((german.tag.as_str(), german.name.as_str()), ("de", "de"));
    assert!(german.findings.iter().any(|finding| finding.what.starts_with("this file is not there")), "{report}");
    assert!(report.languages[1].findings.is_empty(), "{report}");
}

#[test]
fn a_text_that_cannot_be_found_is_told() {
    let two = Two::new("hidden");
    two.translate();
    two.write("DuffOS/kernel/src/power.rs", "\n\ntr(if off { \"Off\" } else { \"On\" });");
    let report = two.check();
    assert!(!report.is_complete());
    let shown = report.to_string().replace('\\', "/");
    assert!(shown.contains("DuffOS/kernel/src/power.rs:3: this text is handed to tr() in a way that nobody finds it"), "{shown}");
}

/// A `|` tells two meanings apart only if one word follows it. A sentence that
/// lists the characters a name cannot have ends with one, and so does its
/// translation.
#[test]
fn a_translation_has_the_signs_of_the_text() {
    let two = Two::new("signs");
    two.translate();
    two.write("DuffOS/kernel/src/menu.rs", "tr(\"None of these:  < > |\");\ntf!(\"{count} files|heading\", count = 2);");
    let translated = |list: &str, files: &str| {
        let texts = format!("\"None of these:  < > |\" = \"{list}\"\n\"{{count}} files|heading\" = \"{files}\"\n");
        two.write("DuffOS/languages/it/system.txt", &texts);
        found(&two.check())
    };
    assert_eq!(translated("Nessuno di questi:  < > |", "{count} file"), [""; 0]);
    let apart = "DuffOS/languages/it/system.txt:2 the translation of \"{count} files|heading\" is shown as it is, and what \
                 follows the \"|\" does not belong in it";
    // Taken over, and translated.
    assert_eq!(translated("Nessuno |", "{count} file|heading"), [apart]);
    assert_eq!(translated("Nessuno |", "{count} file|titolo"), [apart]);
    assert_eq!(
        translated("Nessuno { |", "{count} file }"),
        [
            "DuffOS/languages/it/system.txt:1 the translation of \"None of these:  < > |\" has a brace that belongs to no name",
            "DuffOS/languages/it/system.txt:2 the translation of \"{count} files|heading\" has a brace that belongs to no name",
        ]
    );
}

#[test]
fn a_program_that_is_not_there_is_an_error() {
    let two = Two::new("error");
    two.write("Apps/programs.txt", "gone\n");
    let error = check(&two.0.join("DuffOS"), &two.0.join("Apps")).unwrap_err();
    assert!(error.starts_with("cannot find ") && error.contains("gone"), "{error}");
    assert!(check(&two.0.join("nowhere"), &two.0.join("Apps")).is_err());
}

#[test]
fn a_text_is_written_as_it_is_read() {
    for text in ["Open", "a \"b\" \\ c\n\td", "«è»"] {
        let line = format!("{} = {}", Quoted(text), Quoted(text));
        assert_eq!(catalogue::line(&line), Ok((text.to_string(), text.to_string())), "{line}");
    }
}
