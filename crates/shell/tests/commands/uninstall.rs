//! `uninstall`: a program that others need stays, unless somebody means it.

use duffos_pack::install::Installed;
use duffos_shell::{Outcome, Shell};

use crate::common::TestEnv;

fn program(id: &str, name: &str, needs: &str) -> Installed {
    Installed {
        id: id.into(),
        name: name.into(),
        version: "1.0".into(),
        folder: format!("/Apps/{name}"),
        needs: needs.into(),
        ..Installed::default()
    }
}

/// A computer with a dictionary that two programs need.
fn computer() -> TestEnv {
    let mut env = TestEnv::new();
    env.installed = vec![
        program("dictionary", "Big Dictionary", ""),
        program("letters", "Letters", "dictionary"),
        program("words", "Words", "dictionary >= 1.0, system"),
    ];
    env
}

/// Runs a command that asks, and returns what it showed: the answer ends the line.
fn asks(env: &mut TestEnv, shell: &mut Shell, line: &str) -> String {
    assert_eq!(shell.execute(line, env), Outcome::Continue);
    std::mem::take(&mut env.screen)
}

fn left(env: &TestEnv) -> Vec<&str> {
    env.installed.iter().map(|program| program.id.as_str()).collect()
}

#[test]
fn a_program_is_taken_off_after_a_question() {
    let (mut env, mut shell) = (computer(), Shell::new());
    let question = "uninstall: take Words 1.0 off the system, with all it has kept? (y/n) ";
    env.typed = vec!["y".into(), "n".into()];
    assert_eq!(asks(&mut env, &mut shell, "uninstall words"), question);
    assert_eq!(left(&env), ["dictionary", "letters", "words"]);
    assert_eq!(asks(&mut env, &mut shell, "uninstall WORDS"), question);
    assert_eq!(left(&env), ["dictionary", "letters"]);

    // By its name too. Who needs it stands in front of the question.
    env.typed = vec!["y".into()];
    let shown = asks(&mut env, &mut shell, "uninstall 'big dictionary'");
    assert_eq!(
        shown,
        "Big Dictionary is needed by Letters.\nuninstall: take Big Dictionary 1.0 off the system, with all it has kept? (y/n) "
    );
    assert_eq!(left(&env), ["letters"]);
}

/// What a program has kept in AppData stays unless the user says otherwise, and he is told so before.
#[test]
fn the_files_of_a_program_stay_unless_they_are_to_go() {
    let (mut env, mut shell) = (computer(), Shell::new());
    env.with_files = vec!["words".into(), "letters".into()];
    env.typed = vec!["y".into(), "y".into()];
    assert_eq!(
        asks(&mut env, &mut shell, "uninstall words"),
        "What it has kept in /Home/AppData/words stays (-d deletes that as well).\nuninstall: take Words 1.0 off the system? (y/n) "
    );
    assert_eq!(env.with_files, ["words", "letters"]);
    assert_eq!(
        asks(&mut env, &mut shell, "uninstall -d letters"),
        "uninstall: take Letters 1.0 off the system, with all it has kept? (y/n) "
    );
    assert_eq!(env.with_files, ["words"]);
    env.quiet(&mut shell, "uninstall -fd dictionary");
    assert_eq!(left(&env), [""; 0]);
}

/// A program is called what another one has as its id, and comes first in the list.
#[test]
fn an_id_goes_before_a_name() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.installed = vec![program("tricks", "Clock", ""), program("clock", "Watch", "")];
    env.quiet(&mut shell, "uninstall -f clock");
    assert_eq!(left(&env), ["tricks"]);
    env.quiet(&mut shell, "uninstall -f clock");
    assert_eq!(left(&env), [""; 0]);
}

#[test]
fn a_script_is_not_asked() {
    let (mut env, mut shell) = (computer(), Shell::new());
    env.put("/off.sh", b"uninstall $*; echo $?\n");
    let refused = "off.sh: line 1: uninstall: dictionary: it is needed by Letters, Words (-f takes it off all the same)\n1\n";
    assert_eq!(env.run(&mut shell, "off.sh dictionary"), refused);
    // The one that needed it is gone when its turn comes.
    assert_eq!(env.run(&mut shell, "off.sh letters words dictionary"), "0\n");
    assert_eq!(left(&env), [""; 0]);
    let mut env = computer();
    env.quiet(&mut shell, "uninstall -f dictionary");
    assert_eq!(left(&env), ["letters", "words"]);
}

#[test]
fn what_cannot_be_taken_off_is_a_sentence() {
    let (mut env, mut shell) = (computer(), Shell::new());
    env.installed[2].folder.clear();
    for (line, said) in [
        ("uninstall", "uninstall: missing name (usage: uninstall [-f] [-d] <program>...)\n"),
        ("uninstall -r words", "uninstall: unknown option -r (usage: uninstall [-f] [-d] <program>...)\n"),
        ("uninstall notepad", "uninstall: notepad: no program with this name was installed from a package\n"),
        ("uninstall -f words", "uninstall: words: its folder is not known\n"),
    ] {
        assert_eq!(env.run(&mut shell, line), said);
    }
    assert_eq!(left(&env), ["dictionary", "letters", "words"]);
}
