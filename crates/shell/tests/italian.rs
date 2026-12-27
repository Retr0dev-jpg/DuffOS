//! The shell in Italian, from the files of the language as they are in the
//! repository. The language is one for the whole process, so this test has a
//! process of its own: the others of this crate are about English.

mod common;

use std::fs;
use std::path::Path;

use common::{Step, TestEnv, writes};
use duffos_lang::{Loaded, files};
use duffos_shell::{Outcome, ProgramEnd, Shell};

/// Reads the file that is at `path` on the volume where the repository has it.
fn read(path: &str) -> Option<String> {
    let languages = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../languages");
    fs::read_to_string(languages.join(path.strip_prefix(files::FOLDER)?.trim_start_matches('/'))).ok()
}

/// The names in a list of `help`: what stands behind two blanks, and is no
/// summary below a call that is too long for its column.
fn names(help: &str) -> Vec<&str> {
    help.lines().filter_map(|line| line.strip_prefix("  ")?.split(' ').next().filter(|name| !name.is_empty())).collect()
}

#[test]
fn the_shell_speaks_italian() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    let english = env.run(&mut shell, "help");
    let texts = [files::path("it", files::COMMON), files::path("it", "prompt")];
    Loaded::read("it", &texts, read).expect("Italian is in the repository").use_from_now_on();

    // The list has the same names, and every line has room in the window: the
    // 75 columns it has on the smallest screen.
    let help = env.run(&mut shell, "help");
    assert_eq!(names(&help), names(&english));
    assert!(help.contains("\nComandi:\n  help [comando]       elenca i comandi, o dice di pi\u{f9} su uno\n"), "{help}");
    assert!(help.contains("  ls [percorso]        elenca una cartella\n"), "{help}");
    let too_long = |text: &str| -> Vec<String> {
        text.lines().filter(|line| line.chars().count() > 75).map(String::from).collect()
    };
    assert_eq!(too_long(&help), [""; 0]);
    for name in names(&english) {
        let about = env.run(&mut shell, &format!("help {name}"));
        assert!(about.starts_with(name), "{about}");
        assert_eq!(too_long(&about), [""; 0], "{name}");
    }
    let about = env.run(&mut shell, "head --help");
    assert_eq!(about.lines().next(), Some("head [-n <numero>] [file]..."));

    // Errors: of a command, of the system, of the language, of a pattern.
    for (line, words) in [
        ("dir", "dir: comando sconosciuto (scrivi \"help\" per l'elenco)"),
        ("cat", "cat: manca il nome del file (uso: cat <file>...)"),
        ("cat no.txt", "cat: no.txt: nessun file o cartella con questo nome"),
        ("cat a b > x/y", "cat: x/y: nessun file o cartella con questo nome"),
        ("sort -y", "sort: opzione sconosciuta -y (uso: sort [-nrufb] [-k <parola>] [file]...)"),
        ("cd a b", "cd: troppi argomenti (uso: cd [percorso])"),
        ("pwd now", "pwd: argomento imprevisto \"now\" (uso: pwd)"),
        ("if true; fi", "errore di sintassi: \"fi\" qui non pu\u{f2} stare"),
        ("echo $((1 / 0))", "1 / 0: un numero non si pu\u{f2} dividere per zero"),
        ("echo a | grep '['", "grep: \"[\" nel modello \u{e8} da solo"),
        ("calc 5 / 0", "calc: Divisione per zero: \"/ 0\""),
        ("type ls", "ls \u{e8} un comando della shell"),
        ("ping a.lab", "ping: Questo computer non ha una scheda di rete che DuffOS conosca"),
    ] {
        assert_eq!(env.run(&mut shell, line), format!("{words}\n"), "{line}");
    }
    // A program is called what it is called everywhere else.
    env.notepad_refuses = true;
    assert_eq!(env.run(&mut shell, "notepad"), "notepad: Blocco note: there are too many windows\n");
    env.put("/s.sh", b"echo one\ncat no.txt\n");
    assert_eq!(env.run(&mut shell, "s.sh"), "one\ns.sh: riga 2: cat: no.txt: nessun file o cartella con questo nome\n");

    // What became of a program is said, and what it writes is its own.
    env.put("/a.app", b"\x7fELF");
    env.script = writes("done\n", 3);
    assert_eq!(env.run(&mut shell, "a.app"), "done\na.app: terminato con il codice 3\n");
    env.script = vec![Step::Reads("Anna"), Step::End(ProgramEnd::Exited(3))];
    assert_eq!(env.run(&mut shell, "a.app"), "Anna\na.app: terminato con il codice 3\n");
    env.script = vec![Step::Quiet, Step::End(ProgramEnd::Killed)];
    assert_eq!(env.run(&mut shell, "a.app"), "a.app: \u{e8} stato terminato dall'esterno\n");
    env.script = vec![Step::Hang];
    env.interrupt_after = Some(3);
    assert_eq!(env.run(&mut shell, "a.app"), "^C\n");
    // In the background as well.
    env.script = vec![Step::Hang];
    env.run(&mut shell, "a.app &");
    assert_eq!(env.run(&mut shell, "jobs"), "[1] in corso  a.app\n");
    assert_eq!(env.run(&mut shell, "kill %1; fg %2"), "fg: %2: questo lavoro non esiste\n[1] \u{e8} stato terminato  a.app\n");
    env.script = writes("", 3);
    assert!(env.run(&mut shell, "a.app & wait").ends_with("[1] terminato con il codice 3  a.app\n"));
    assert_eq!(
        env.run(&mut shell, "ls &"),
        "in secondo piano possono girare solo i programmi, non i comandi della shell\n"
    );

    // What a script reads is the same as ever.
    env.quiet(&mut shell, "mkdir a; x='a b'; export y=1");
    assert!(env.run(&mut shell, "ls").contains("     <DIR>  a\n"));
    assert!(env.run(&mut shell, "set").contains("x='a b'\n"));
    assert!(env.run(&mut shell, "export").ends_with("export y='1'\n"));
    assert_eq!(env.run(&mut shell, "calc 1 / 4"), "0.25\n");
    env.quiet(&mut shell, "calc 1 / 8 > eighth");
    assert_eq!(env.get("/eighth"), b"0.125\n");
    assert_eq!(env.run(&mut shell, "date"), "2026-03-14 15:09:26\n");
    // Only a name is what the language calls it.
    assert_eq!(env.run(&mut shell, "date '+%a %A %e %b %B'"), "sab sabato 14 mar marzo\n");

    // A question is answered in Italian, and a "yes" is one everywhere.
    let answers = [("s\u{ec}", true), ("S", true), ("si", true), ("y", true), ("Yes", true), ("n", false), ("sicuro", false)];
    for (answer, yes) in answers {
        env.quiet(&mut shell, "mkdir b; echo x > b/c");
        env.typed = vec![answer.into()];
        assert_eq!(shell.execute("rm -r b", &mut env), Outcome::Continue);
        assert_eq!(std::mem::take(&mut env.screen), "rm: eliminare \"b\" con tutto il contenuto? (s/n) ");
        assert_eq!(env.exists("/b"), !yes, "{answer}");
        env.quiet(&mut shell, "rm -rf b");
    }
    env.check();
}
