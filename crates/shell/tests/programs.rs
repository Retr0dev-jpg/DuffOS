//! Programs that run at the same time: joined with each other and with
//! commands of the shell, and in the background. They are made up, and the
//! pipes between them are those of the system (`tests/common/machine.rs`).

#[path = "common/cases.rs"]
mod cases;
mod common;

use cases::{answer_of, cases, dash, hold_against_dash};
use common::machine::FOLDER;
use common::{Step, TestEnv, writes};
use duffos_shell::{Env, Outcome, Passed, ProgramEnd, Shell, Stream, Woken};

/// Scripts with what they write and the number they end with.
const CASES: &str = include_str!("programs.txt");

const TEXT: &[u8] = b"one\ntwo words\nthree\n";

/// What the programs are for `dash`.
const PROGRAMS: [(&str, &[u8]); 8] = [
    ("say.app", b"#!/bin/sh\nprintf '%s\\n' \"$*\"\n"),
    ("grumble.app", b"#!/bin/sh\nprintf '%s\\n' \"$*\" >&2\n"),
    ("cat.app", b"#!/bin/sh\nexec cat\n"),
    ("line.app", b"#!/bin/sh\nif IFS= read -r x; then printf '%s\\n' \"$x\"; else printf %s \"$x\"; fi\n"),
    ("count.app", b"#!/bin/sh\nexec wc -c\n"),
    ("yes.app", b"#!/bin/sh\nexec yes\n"),
    ("value.app", b"#!/bin/sh\nprintenv \"$1\" || echo '(none)'\n"),
    ("exit.app", b"#!/bin/sh\nexit $1\n"),
];

/// How much a pipe holds, and who goes first: nothing may depend on it.
const WAYS: [(usize, bool); 5] = [(64 * 1024, false), (64 * 1024, true), (4, false), (4, true), (1000, false)];

/// A system with the programs on it, and a shell in their folder.
fn system() -> (TestEnv, Shell) {
    let mut env = TestEnv::new();
    env.create_dir(FOLDER).unwrap();
    for name in PROGRAMS.map(|(name, _)| name).iter().chain(&["hang.app", "leave.app", "crash.app"]) {
        env.put(&format!("{FOLDER}/{name}"), b"\x7fELF");
    }
    (env, Shell::in_folder(FOLDER))
}

/// Runs a script in the folder of the programs with nothing to read, and
/// answers what it writes, how it ends, and what it says went wrong.
fn run_script(env: &mut TestEnv, text: &str) -> (String, i32, String) {
    env.put("/case.sh", text.as_bytes());
    let mut shell = Shell::in_folder(FOLDER);
    env.quiet(&mut shell, "/case.sh < /dev/null > /output 2> /errors");
    let status = env.run(&mut shell, "echo $?");
    let mut text = |path| String::from_utf8(env.get(path)).unwrap();
    (text("/output"), status.trim_end().parse().unwrap(), text("/errors"))
}

#[test]
fn it_is_as_in_other_shells() {
    let mut wrong = 0;
    for (pipe_bytes, is_backwards) in WAYS {
        for case in cases(CASES) {
            let (mut env, _) = system();
            env.put(&format!("{FOLDER}/a.txt"), TEXT);
            (env.machine.pipe_bytes, env.machine.is_backwards) = (pipe_bytes, is_backwards);
            let (output, status, errors) = run_script(&mut env, &case.script);
            if (&output, status) != (&case.output, case.status) {
                wrong += 1;
                println!("pipes of {pipe_bytes}, backwards {is_backwards}\n{}--- is {output:?}, {status}", case.script);
                println!("--- not {:?}, {}\n--- errors: {errors}", case.output, case.status);
            }
            assert_eq!(env.machine.runs(), 0, "{}", case.script);
        }
    }
    assert_eq!(wrong, 0);
}

#[test]
fn the_other_shell_agrees() {
    if answer_of("dash", "-c").is_none() {
        println!("there is no dash here");
        return;
    }
    let mut files = PROGRAMS.to_vec();
    files.push(("a.txt", TEXT));
    let folder = std::env::temp_dir().join(format!("duffos-programs-{}", std::process::id()));
    for case in cases(CASES) {
        hold_against_dash(&case, &files, &folder);
    }
}

/// Makes pipelines of these parts, the same ones each time: number 0 has two of
/// them, and the longest have `most`.
fn pipelines(mut seed: u64, first: &[&str], next: &[&str], most: usize) -> impl FnMut(usize) -> String {
    let mut any = move |count: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as usize % count
    };
    move |number| {
        let mut line = String::from(first[any(first.len())]);
        for _ in 0..1 + number % (most - 1) {
            line = line + " | " + next[any(next.len())];
        }
        line
    }
}

/// Pipelines that nobody has thought of.
#[test]
fn any_pipeline_is_as_in_the_other_shell() {
    const FIRST: [&str; 11] = [
        "{ yes.app; } | line.app", "(cat a.txt; yes.app) | line.app | cat.app", "say.app 1 2", "printf '1\\n2\\n3\\n4\\n'", "cat a.txt", "cat.app < long", "cat < long", "yes.app | line.app", "exit.app 3",
        "{ say.app 1; echo 2; say.app 3; }", "yes.app | cat.app | { line.app; line.app; }",
    ];
    const NEXT: [&str; 21] = [
        "env a=1 cat.app", "say.app \"$(cat)\"", "a=$(line.app) cat.app", "{ say.app 1; cat.app; }",
        "cat.app", "cat.app", "cat", "line.app", "count.app", "wc -c", "{ line.app; cat; }", "{ read x; cat.app; echo \"$x\"; }",
        "while read x; do echo \"<$x>\"; done", "while read x; do say.app \"$x\"; line.app; done", "(cat.app; say.app e)", "head -n 2",
        "grep 1", "true", "exit.app 2", "{ line.app; line.app; } 2> /dev/null", "f",
    ];
    if answer_of("dash", "-c").is_none() {
        println!("there is no dash here");
        return;
    }
    let mut next = pipelines(928, &FIRST, &NEXT, 6);
    let mut script = String::from("f() { cat | cat.app; }\n");
    let mut lines = vec![String::new()];
    for number in 0..300 {
        let line = next(number);
        script += &format!("echo '== {number}'\n{line}\necho $?\n");
        lines.push(line);
    }
    let long: String = (0..400).map(|line| format!("line {line} of many\n")).collect();
    let mut files = PROGRAMS.to_vec();
    files.extend([("a.txt", TEXT), ("long", long.as_bytes())]);
    let folder = std::env::temp_dir().join(format!("duffos-pipelines-{}", std::process::id()));
    let (expected, _) = dash(&script, &files, &folder);
    let expected = String::from_utf8(expected).unwrap();
    for (pipe_bytes, is_backwards) in WAYS {
        let (mut env, _) = system();
        for (name, text) in &files[PROGRAMS.len()..] {
            env.put(&format!("{FOLDER}/{name}"), text);
        }
        (env.machine.pipe_bytes, env.machine.is_backwards) = (pipe_bytes, is_backwards);
        let (output, ..) = run_script(&mut env, &script);
        for ((is, should), line) in output.split("== ").zip(expected.split("== ")).zip(&lines) {
            assert_eq!(is, should, "{line}, pipes of {pipe_bytes}, backwards {is_backwards}");
        }
        assert_eq!(output.len(), expected.len());
    }
}

/// Whatever runs there, and whoever waits for whom, Ctrl+C ends all of it. It is
/// pressed only once.
#[test]
fn ctrl_c_ends_any_pipeline_at_any_time() {
    const FIRST: [&str; 9] = [
        "say.app 1 2", "seq 300", "cat a.txt", "yes.app", "hang.app", "(yes.app)", "while true; do echo a; done",
        "{ say.app a; yes.app; } 2>&1", "cat.app < a.txt",
    ];
    const NEXT: [&str; 15] = [
        "cat.app", "cat", "line.app", "hang.app", "{ line.app; cat; }", "(cat.app; say.app e)", "say.app \"$(cat)\"",
        "while read x; do say.app \"$x\"; line.app; done", "head -n 2", "a=$(cat.app) cat.app", "{ line.app; hang.app; }",
        "sleep 1", "env a=1 cat.app", "f", "{ cat.app; } > o 2>&1",
    ];
    let next = pipelines(77, &FIRST, &NEXT, 5);
    // The shell still has something of these that nobody will ever read.
    let known = ["(yes.app) | hang.app", "(yes.app) | cat.app | hang.app | cat"].map(String::from);
    for (number, line) in known.into_iter().chain((0..100).map(next)).enumerate() {
        for after in [0, 1, 3, 8, 20, 50] {
            let (mut env, mut shell) = system();
            env.machine.pipe_bytes = if number % 2 == 0 { 100 } else { 65536 };
            env.put("/bin/a.txt", TEXT);
            env.quiet(&mut shell, "f() { cat | cat.app; }");
            env.interrupt_after = Some(after);
            let shown = env.run(&mut shell, &line);
            let is_stopped = env.interrupt_after.is_none();
            assert_eq!(shown.ends_with("^C\n"), is_stopped, "{line}, {after}: {shown}");
            assert_eq!(env.machine.runs(), 0, "{line}, {after}");
            env.interrupt_after = None;
            assert_eq!(env.run(&mut shell, "say.app fine | cat.app"), "fine\n", "{line}, {after}");
        }
    }
}

#[test]
fn what_is_shown_comes_from_all_of_them() {
    let (mut env, mut shell) = system();
    for (line, shown) in [
        // The words about a program are for the user, and not for the next
        // program.
        ("exit.app 3 | cat.app", "exit.app: ended with code 3\n"),
        ("crash.app | count.app; echo $?", "0\ncrash.app: the system ended it: divided by zero\n0\n"),
        ("say.app a | crash.app; echo $?", "crash.app: the system ended it: divided by zero\n139\n"),
        ("if exit.app 3; then echo a; fi", ""),
        // One that was ended because nobody reads any more did nothing wrong.
        ("yes.app | line.app", "y\n"),
        ("grumble.app a | count.app", "a\n0\n"),
        ("set -x; say.app a | cat.app > /dev/null; set +x", "+ say.app a\n+ cat.app\n+ set +x\n"),
        // One that is not there. The others still find an end.
        (
            "say.app a | none.app | count.app; echo $?",
            "none.app: no such file or folder\n0\n0\n",
        ),
        ("none.app | cat; echo $?", "none.app: no such file or folder\n0\n"),
        ("say.app a | none; echo $?", "none: unknown command (type \"help\" for the list)\n127\n"),
        ("cat.app < none | count.app; echo $?", "none: no such file or folder\n0\n0\n"),
        ("say.app a > none/b | count.app", "none/b: no such file or folder\n0\n"),
        ("cat.app < /", "/: is a folder\n"),
        // They can go to a file as well.
        ("exit.app 3 2> why | cat.app; crash.app 2>> why | exit.app 4 2>> why; cat why", concat!(
            "exit.app: ended with code 3\ncrash.app: the system ended it: divided by zero\n", "exit.app: ended with code 4\n",
        )),
        // What stands in the words is looked up in front of everything.
        ("x=cat.app; say.app a | $x | \"$x\"", "a\n"),
        ("say.app a | say.app $(cat)", "a\n"),
        // For what is to run in the background, all that is done before it is there.
        ("say.app a | say.app \"<$(cat)>\" & wait", "[1] 129\n<>\n[1] done  say.app a | say.app \"<$(cat)>\"\n"),
        // The name of one that is made by a command is that of a program, too.
        ("say.app a | $(echo cat.app) | cat.app", "a\n"),
    ] {
        assert_eq!(env.run(&mut shell, line), shown, "{line}");
        assert_eq!(env.machine.runs(), 0, "{line}");
    }
}

#[test]
fn the_user_types_for_the_first_of_a_pipeline() {
    let (mut env, mut shell) = system();
    env.put("/bin/ask.app", b"\x7fELF");
    env.script = vec![Step::Write(b"Name? ".to_vec()), Step::Quiet, Step::Reads("Anna"), Step::Write(b"Anna\n".to_vec())];
    assert_eq!(env.run(&mut shell, "ask.app | cat.app | cat"), "Name? Anna\nAnna\n");
    env.script = vec![Step::Write(b"Name? ".to_vec()), Step::Quiet, Step::Reads("Bruno"), Step::Write(b"Hello\n".to_vec())];
    assert_eq!(env.run(&mut shell, "ask.app"), "Name? Bruno\nHello\n");
    // Nobody types for one that nobody waits for.
    env.script = vec![Step::Copy, Step::Write(b"over\n".to_vec())];
    assert_eq!(env.run(&mut shell, "ask.app & wait"), "[1] 104\nover\n[1] done  ask.app\n");
}

#[test]
fn ctrl_c_ends_what_is_in_front() {
    let (mut env, mut shell) = system();
    assert_eq!(env.run(&mut shell, "hang.app &"), "[1] 101\n");
    for line in [
        "hang.app",
        "hang.app | cat.app",
        "hang.app | cat",
        "cat.app < a.txt | hang.app | count.app; echo never",
        "yes.app | cat.app | hang.app",
        "yes.app | while read x; do true; done",
        "yes.app > /dev/null; echo never",
        "x=$(hang.app); echo never",
        "for i in 1 2 3; do hang.app; echo never; done",
    ] {
        env.put("/bin/a.txt", TEXT);
        env.interrupt_after = Some(20);
        assert_eq!(env.run(&mut shell, line), "^C\n", "{line}");
        assert_eq!(env.interrupt_after, None);
        assert_eq!(env.machine.runs(), 1, "{line}");
        assert_eq!(env.run(&mut shell, "echo $?"), "130\n", "{line}");
    }
    // It still runs, and Ctrl+C ends it once it is in front.
    assert_eq!(env.run(&mut shell, "jobs"), "[1] running  hang.app\n");
    env.interrupt_after = Some(3);
    assert_eq!(env.run(&mut shell, "wait %1; echo never"), "^C\n");
    assert_eq!((env.run(&mut shell, "echo $?"), env.machine.runs()), ("130\n".into(), 1));
    env.interrupt_after = Some(3);
    assert_eq!(env.run(&mut shell, "fg"), "hang.app\n^C\n");
    assert_eq!((env.run(&mut shell, "jobs"), env.machine.runs()), (String::new(), 0));
}

#[test]
fn programs_in_the_background() {
    let (mut env, mut shell) = system();
    // What one writes is shown, and once it is over that is told.
    assert_eq!(env.run(&mut shell, "say.app a b &"), "[1] 101\n");
    assert_eq!(env.run(&mut shell, "sleep 1"), "a b\n[1] done  say.app a b\n");
    env.quiet(&mut shell, "jobs");
    // They have numbers, and a text that is as it was typed.
    assert_eq!(env.run(&mut shell, "hang.app   'a b' & hang.app|cat.app&hang.app > x &"), "[1] 102\n[2] 104\n[3] 105\n");
    let all = "[1] running  hang.app   'a b'\n[2] running  hang.app|cat.app\n[3] running  hang.app > x\n";
    assert_eq!(env.run(&mut shell, "jobs"), all);
    assert_eq!(env.run(&mut shell, "jobs -p | cat"), "102\n104\n105\n");
    assert_eq!(env.run(&mut shell, "echo $!; $(true); (jobs) | wc -l"), "105\n3\n");
    // The list says it, and nobody is told twice.
    assert_eq!(env.run(&mut shell, "exit.app 0 & sleep 1; jobs"), format!("[4] 106\n{all}[4] done  exit.app 0\n"));
    // Ending them.
    assert_eq!(env.run(&mut shell, "kill %2"), "[2] was ended  hang.app|cat.app\n");
    assert_eq!(env.run(&mut shell, "kill 102; wait %1; echo $?"), "137\n[1] was ended  hang.app   'a b'\n");
    assert_eq!(env.run(&mut shell, "exit.app 3 &"), "[4] 107\n");
    assert_eq!(env.run(&mut shell, "wait %exit; echo $?"), "3\n[4] ended with code 3  exit.app 3\n");
    assert_eq!(env.run(&mut shell, "crash.app & wait %%"), "[4] 108\n[4] the system ended it: divided by zero  crash.app\n");
    assert_eq!(env.run(&mut shell, "exit.app 3 & kill %%; echo $?"), "[4] 109\n0\n[4] was ended  exit.app 3\n");
    // Those who ask for one that is not there.
    for (line, shown) in [
        ("fg %7", "fg: %7: there is no such job\n"),
        ("wait %7 102; echo $?", "wait: %7: there is no such job\nwait: 102: there is no such job\n127\n"),
        ("kill %none x", "kill: %none: there is no such job\nkill: x: there is no such job\n"),
    ] {
        assert_eq!(env.run(&mut shell, line), shown, "{line}");
    }
    // In front again: how it ends is what the command ends with.
    env.quiet(&mut shell, "kill %3 > /dev/null; jobs > /dev/null");
    assert_eq!(env.run(&mut shell, "wait; fg"), "fg: %%: there is no such job\n");
    assert_eq!(env.machine.runs(), 0);
    assert_eq!(env.run(&mut shell, "exit.app 3 | exit.app 4 & fg; echo $?"), "[1] 111\nexit.app 3 | exit.app 4\nexit.app: ended with code 3\nexit.app: ended with code 4\n4\n");
}

#[test]
fn only_programs_run_in_the_background() {
    let (mut env, mut shell) = system();
    env.put("/bin/a.sh", b"echo a\n");
    let no = "only programs can run in the background, and no commands of the shell\n";
    for line in [
        "echo a &", "(say.app a) &", "{ say.app a; } > x &", "say.app a | cat &", "a.sh &", "say.app a && say.app b &", "! say.app a &",
        "for i in 1; do say.app a; done &", "f() { say.app a; }; f &", "x=1 &", "> x &",
    ] {
        assert_eq!(env.run(&mut shell, line), no, "{line}");
        assert_eq!(env.run(&mut shell, "echo $?"), "126\n", "{line}");
    }
    assert!(env.started.is_empty() && !env.exists("/bin/x"));
    assert_eq!(env.run(&mut shell, "none.app & echo $?"), "none.app: no such file or folder\n127\n");
    assert_eq!(env.run(&mut shell, "say.app a > none/a & echo $?"), "none/a: no such file or folder\n1\n");
    assert_eq!(env.run(&mut shell, "jobs; echo \"[$!]\""), "[]\n");
}

#[test]
fn commands_that_a_program_does_the_work_of() {
    let (mut env, mut shell) = system();
    env.quiet(&mut shell, "mkdir /System /System/Apps");
    for name in ["curl", "archive"] {
        env.put(&format!("/System/Apps/{name}.app"), b"\x7fELF");
    }
    env.script = writes("one\ntwo\n", 0);
    assert_eq!(env.run(&mut shell, "curl http://files.lab/ | line.app"), "one\n");
    env.script = writes("one\ntwo\n", 0);
    assert_eq!(env.run(&mut shell, "curl $(echo http://files.lab/) | cat | count.app"), "8\n");
    // They say themselves what is wrong.
    env.script = vec![Step::Complain("curl: no\n".into()), Step::End(ProgramEnd::Exited(1))];
    assert_eq!(env.run(&mut shell, "curl x | cat.app"), "curl: no\n");
    let wrong = "zip: missing path (usage: zip <archive> <path>...)\n";
    assert_eq!(env.run(&mut shell, "zip a | cat.app"), wrong);
    assert_eq!(env.run(&mut shell, "zip a & echo $?"), format!("{wrong}2\n"));
    assert_eq!(env.run(&mut shell, "unzip --help | line.app"), "unzip [-l] <archive> [-d <folder>]\n");
    // The list has what was typed, and the program what stands for that.
    env.script = writes("", 1);
    assert_eq!(env.run(&mut shell, "x=http://files.lab/; curl -I $x &"), "[1] 109\n");
    assert_eq!(env.started.last().unwrap(), &("/System/Apps/curl.app".into(), vec!["-I".into(), "http://files.lab/".into()]));
    assert_eq!(env.run(&mut shell, "sleep 1"), "[1] ended with code 1  curl -I $x\n");
    assert_eq!(env.run(&mut shell, "unzip a.zip -d b & wait"), "[1] 110\n[1] done  unzip a.zip -d b\n");
    assert_eq!(env.started.last().unwrap().1, ["-x", "a.zip", "b"]);
    env.check();
}

/// What the prompt does while it waits for a line and nothing is typed.
fn wait_at_the_prompt(env: &mut TestEnv, shell: &Shell) -> String {
    let jobs = shell.jobs();
    loop {
        let mut things = jobs.awaited();
        if things.is_empty() {
            return std::mem::take(&mut env.screen);
        }
        assert!(env.wait(&mut things, true) == Woken::Up);
        jobs.go_on(&things, env);
        assert!(env.screen.is_empty() || env.screen.ends_with('\n'));
    }
}

#[test]
fn they_go_on_while_the_prompt_waits() {
    let (mut env, mut shell) = system();
    env.machine.pipe_bytes = 8;
    env.put("/bin/long", &b"0123456789\n".repeat(10));
    assert_eq!(env.run(&mut shell, "cat.app < long | cat.app | count.app &"), "[1] 103\n");
    assert_eq!(wait_at_the_prompt(&mut env, &shell), "110\n");
    assert_eq!(env.run(&mut shell, ""), "[1] done  cat.app < long | cat.app | count.app\n");
    // What does not end a line does not get the prompt behind it.
    env.put("/bin/a.app", b"\x7fELF");
    env.script = writes("no end", 0);
    env.run(&mut shell, "a.app &");
    assert_eq!(wait_at_the_prompt(&mut env, &shell), "no end\n");
    // What goes to a file gets there without the shell.
    assert_eq!(env.run(&mut shell, "cat.app < long > out & say.app a >> other &"), "[2] 105\n[3] 106\n[1] done  a.app\n");
    assert_eq!(wait_at_the_prompt(&mut env, &shell), "");
    assert_eq!((env.get("/bin/out"), env.get("/bin/other")), (env.get("/bin/long"), b"a\n".to_vec()));
}

#[test]
fn a_shell_with_streams_instead_of_a_terminal() {
    /// Everything that comes out of a pipe whose other end is closed.
    fn all_of(stream: &dyn Stream) -> String {
        let mut buffer = [0; 1000];
        let mut text = String::new();
        while let Passed::Bytes(count) = stream.read(&mut buffer) {
            text += std::str::from_utf8(&buffer[..count]).unwrap();
        }
        assert!(stream.read(&mut buffer) == Passed::Over);
        text
    }
    let (mut env, _) = system();
    for (commands, code, out, err, left) in [
        ("read x; echo \"$1 $x\"; line.app; say.app b >&2; exit 5", 5, "first one\ntwo words\n", "b\n", "three\n"),
        ("cat.app | count.app; none", 127, "20\n", "none: unknown command (type \"help\" for the list)\n", ""),
        ("exit.app 3", 3, "", "exit.app: ended with code 3\n", "one\ntwo words\nthree\n"),
        ("true | exit.app 4 2> /dev/null", 4, "", "", "one\ntwo words\nthree\n"),
        ("cat; false", 1, "one\ntwo words\nthree\n", "", ""),
        ("say.app a & wait; echo b", 0, "a\nb\n", "", "one\ntwo words\nthree\n"),
        ("if", 2, "", "syntax error: \"if\" in line 1 has no \"fi\"\n", "one\ntwo words\nthree\n"),
    ] {
        let ((input, give), (out_reads, out_writes), (err_reads, err_writes)) =
            (env.machine.pipe(), env.machine.pipe(), env.machine.pipe());
        assert!(give.write(TEXT) == Passed::Bytes(TEXT.len()));
        drop(give);
        let mut shell = Shell::in_folder(FOLDER);
        let streams = Some([input.clone(), out_writes, err_writes]);
        assert_eq!(shell.run_commands(commands, &["first".into()], streams, &mut env), Outcome::Exit(code), "{commands}");
        // Nothing was read that nobody has asked for.
        assert_eq!((all_of(&*out_reads).as_str(), all_of(&*err_reads).as_str()), (out, err), "{commands}");
        assert_eq!(all_of(&*input), left, "{commands}");
        assert_eq!(std::mem::take(&mut env.screen), "", "{commands}");
    }
    // Whoever has read its output is gone. A program is ended for that as well.
    for (commands, code) in [("while true; do echo a; done", 1), ("yes.app", 137), ("yes.app | cat.app", 137), ("f() { yes.app; }; f; exit 5", 5)] {
        let ((input, _), (reads, out), err) = (env.machine.pipe(), env.machine.pipe(), env.machine.file("/errors", 0));
        drop(reads);
        let mut shell = Shell::in_folder(FOLDER);
        let outcome = shell.run_commands(commands, &[], Some([input, out, err]), &mut env);
        assert_eq!((outcome, env.machine.runs()), (Outcome::Exit(code), 0), "{commands}");
    }
}

/// `env` belongs to the shell here, and knows its commands as well.
#[test]
fn other_variables_for_one_command() {
    let (mut env, mut shell) = system();
    env.put("/bin/a.sh", b"echo \"[$A] $1\"; cd /; exit 3\n");
    for (line, shown) in [
        ("env A=1 ./a.sh b; echo $? $PWD", "[1] b\n3 /bin\n"),
        ("A=1; ./a.sh; env -i A=2 ./a.sh", "[] \n[2] \n"),
        ("env -i", ""),
        ("export A=1; env", "A=1\nHOME=/Home\n"),
        ("env cd /; env exit 3; echo $? $PWD", "3 /bin\n"),
        ("env A=1 none.app; echo $?", "none.app: no such file or folder\n127\n"),
        ("say.app a | env A=1 none.app", "none.app: no such file or folder\n"),
        ("env 1x=2 say.app a; echo $?", "env: 1x: this cannot be the name of a variable\n1\n"),
        ("say.app a | env 1x=2 cat.app", "env: 1x: this cannot be the name of a variable\n"),
        ("env -x; echo $?", "env: unknown option -x (usage: env [-i] [-u <name>] [name=value]... [command])\n2\n"),
        ("env say.app a &", "[1] 103\n"),
        ("wait", "a\n[1] done  env say.app a\n"),
        ("env A=1 echo a & echo $?", "only programs can run in the background, and no commands of the shell\n126\n"),
        ("env A=1 none.app & echo $?", "none.app: no such file or folder\n127\n"),
        ("set -x; a=1 env A=2 value.app a & wait", "+ a=1\n+ env A=2 value.app a\n+ value.app a\n[1] 104\n+ wait\n1\n[1] done  a=1 env A=2 value.app a\n"),
        ("env A=2 value.app A | cat.app; set +x", "+ cat.app\n+ env A=2 value.app A\n+ value.app A\n2\n+ set +x\n"),
    ] {
        assert_eq!(env.run(&mut shell, line), shown, "{line}");
    }
    // One in the other, and more of them than there is room for.
    let many = |count: usize| "env ".repeat(count) + "say.app a";
    assert_eq!(env.run(&mut shell, &many(5)), "a\n");
    assert_eq!(env.run(&mut shell, &(many(5) + " | cat.app")), "a\n");
    assert_eq!(env.run(&mut shell, &(many(5000) + "; echo never")), "too many things stand inside of each other: does something start itself?\n");
    env.check();
}

/// A program can leave another one behind that has its output from it, and
/// writes faster than the shell reads.
#[test]
fn whoever_goes_on_writing_for_a_program_that_is_over() {
    let (mut env, mut shell) = system();
    for (line, shown) in [
        ("leave.app > out; echo $?", "0\n"),
        ("leave.app | head -c 2", "bb\n"),
        ("leave.app | head -c 2; echo a", "bba\n"),
        ("(leave.app) | count.app > out", ""),
        ("x=$(leave.app); echo $?", "0\n"),
    ] {
        assert_eq!(env.run(&mut shell, line), shown, "{line}");
    }
}

#[test]
fn the_environment_of_the_prompt_is_handed_on() {
    let (mut env, mut shell) = system();
    shell.take_variables([("ANNA", "a b"), ("PWD", "/elsewhere"), ("1x", "no name"), ("HOME", "/x")].into_iter());
    assert_eq!(env.run(&mut shell, "echo \"$ANNA $PWD $HOME\"; value.app ANNA; value.app 1x; value.app HOME"), "a b /bin /x\na b\n(none)\n/x\n");
    assert_eq!(env.run(&mut shell, "export NAME=value; value.app NAME; other=1; value.app other"), "value\n(none)\n");
}

#[test]
fn what_there_is_no_room_for() {
    let (mut env, mut shell) = system();
    // The system of the tests runs eight at a time. Those that were started
    // find out that nobody reads.
    let many = ["cat.app"; 8].join(" | ");
    let shown = env.run(&mut shell, &format!("yes.app | {many}; echo $?"));
    assert_eq!(shown, "cat.app: too many programs are running\n126\n");
    assert_eq!(env.machine.runs(), 0);
    // A command gets all of what is in front of it, so that has to fit.
    let too_long = "the output is too long to be handed on";
    assert_eq!(env.run(&mut shell, "yes.app | cat | cat"), format!("cat: {too_long}\n"));
    assert_eq!(env.run(&mut shell, "yes.app | cat | cat.app | line.app"), "y\n");
    assert_eq!(env.run(&mut shell, "x=$(yes.app); echo never"), format!("yes.app: {too_long}\n"));
    // The first command may need the program to go on, so what that writes is
    // kept until its reader begins.
    env.put("/bin/long", &[b'a'; 70_000]);
    let shown = env.run(&mut shell, "cat long | yes.app | { read x; echo $x; }; echo never");
    assert_eq!(shown, format!("yes.app: {too_long}\n"));
    // The disk is full.
    env.writes_left = Some(1);
    assert_eq!(env.run(&mut shell, "yes.app > out; echo $?"), "yes.app: out: no space left\n1\n");
    env.writes_left = None;
    // Many that are over, and nobody asks.
    env.put("/many.sh", b"i=0; while [ $i -lt 200 ]; do exit.app 1 & i=$((i + 1)); sleep 0.001; done; jobs | wc -l");
    assert_eq!(env.run(&mut shell, "/many.sh; jobs"), "65\n");
    env.check();
}
