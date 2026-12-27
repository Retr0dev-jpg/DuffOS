//! The language of the shell, held against what other shells do, and what
//! becomes of texts that are wrong, deep, long or without an end.

#[path = "common/cases.rs"]
mod cases;
mod common;
#[path = "common/counting.rs"]
mod counting;

use cases::{answer_of, cases, hold_against_dash};
use common::{Step, TestEnv, writes};
use counting::most_during;
use duffos_shell::{Outcome, ProgramEnd, Shell, typed_path};

/// Scripts with what they write and the number they end with.
const CASES: &str = include_str!("language.txt");

/// What stands in the folder every script begins in.
const FILES: [(&str, &[u8]); 5] = [
    ("a.txt", b"one\ntwo words\nthree\n"),
    ("b.txt", b"no end"),
    ("c d.txt", b"blank\n"),
    ("sub/x.log", b"x\n"),
    ("sub/y.log", b"y\n"),
];

#[test]
fn the_language_is_that_of_other_shells() {
    let mut wrong = 0;
    let mut env = TestEnv::new();
    let cases = cases(CASES);
    assert!(cases.len() >= 300, "{} cases", cases.len());
    for case in cases {
        let mut shell = Shell::new();
        env.quiet(&mut shell, "mkdir w w/sub");
        for (name, text) in FILES {
            env.put(&format!("/w/{name}"), text);
        }
        env.put("/case.sh", case.script.as_bytes());
        env.quiet(&mut shell, "cd w");
        env.quiet(&mut shell, "../case.sh > /output 2> /errors");
        let status = env.run(&mut shell, "echo $?");
        let output = String::from_utf8(env.get("/output")).unwrap();
        if output != case.output || status != format!("{}\n", case.status) {
            wrong += 1;
            println!(
                "{}--- is {output:?}, {}--- not {:?}, {}\n--- errors: {}",
                case.script,
                status,
                case.output,
                case.status,
                String::from_utf8_lossy(&env.get("/errors"))
            );
        }
        env.quiet(&mut Shell::new(), "rm -rf w");
    }
    assert_eq!(wrong, 0);
    env.check();
}

/// The file is right only if other shells agree with it. Where there is no
/// `dash`, that has been seen elsewhere.
#[test]
fn the_other_shell_agrees() {
    if answer_of("dash", "-c").is_none() {
        println!("there is no dash here");
        return;
    }
    let folder = std::env::temp_dir().join(format!("duffos-shell-{}", std::process::id()));
    for case in cases(CASES) {
        hold_against_dash(&case, &FILES, &folder);
    }
}

/// Runs lines one after the other and returns all they show.
fn shown(env: &mut TestEnv, shell: &mut Shell, lines: &[&str]) -> String {
    lines.iter().map(|line| env.run(shell, line)).collect()
}

#[test]
fn the_prompt_reads_on_until_the_command_is_whole() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    for (lines, output) in [
        (&["if true", "then echo yes", "fi"][..], "yes\n"),
        (&["for i in 1 2; do", "", "echo $i # a remark", "done"], "1\n2\n"),
        (&["echo a |", "cat"], "a\n"),
        (&["true &&", "echo b"], "b\n"),
        (&["false ||", "echo c"], "c\n"),
        (&["(echo d", ")"], "d\n"),
        (&["{ echo e", "echo f; }"], "e\nf\n"),
        (&["f() {", "echo in f", "}; f"], "in f\n"),
        (&["f()", "{ echo again; }; f"], "again\n"),
        (&["echo $(", "echo g)"], "g\n"),
        (&["echo $((1 +", "2))"], "3\n"),
        (&["echo `echo h", "`"], "h\n"),
        (&["cat <<END", "a text", "  END", "END"], "a text\n  END\n"),
        (&["case x in", "x) echo i;;", "esac"], "i\n"),
        (&["while read x; do echo $x; done <<END", "j", "END"], "j\n"),
    ] {
        let (last, first) = lines.split_last().unwrap();
        for line in first {
            env.quiet(&mut shell, line);
            assert_eq!(shell.prompt(), "> ", "{line}");
        }
        assert_eq!(env.run(&mut shell, last), output, "{lines:?}");
        assert_eq!(shell.prompt(), "/> ");
    }
    // Ctrl+C forgets what was typed.
    env.quiet(&mut shell, "if true; then");
    shell.cancel();
    assert_eq!(shell.prompt(), "/> ");
    assert_eq!(env.run(&mut shell, "echo new"), "new\n");
    // So does something that no further line can help.
    for (line, words) in [
        ("echo `if true`", "\"if\" in line 1 has no \"fi\""),
        ("echo $(cat <<END)", "the text after << is not ended by a line \"END\""),
    ] {
        assert_eq!(env.run(&mut shell, line), format!("syntax error: {words}\n"));
        assert_eq!(shell.prompt(), "/> ");
    }
    // A mistake in a later line ends all of it.
    env.quiet(&mut shell, "if true; then");
    assert_eq!(env.run(&mut shell, "echo \"x"), "syntax error: missing closing \"\n");
    assert_eq!(shell.prompt(), "/> ");
}

#[test]
fn mistakes_are_told_with_words() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    for (line, words) in [
        ("fi", "\"fi\" is not expected here"),
        ("echo a; done", "\"done\" is not expected here"),
        ("}", "\"}\" is not expected here"),
        (")", "\")\" is not expected here"),
        ("| cat", "\"|\" is not expected here"),
        ("&& echo", "\"&&\" is not expected here"),
        ("; echo", "\";\" is not expected here"),
        ("echo a;; echo b", "\";;\" is not expected here"),
        ("echo a | | cat", "\"|\" is not expected here"),
        ("echo a(b", "\"(\" is not expected here"),
        ("if then", "\"then\" is not expected here"),
        ("if true; fi", "\"fi\" is not expected here"),
        ("if true; then echo a; done", "\"done\" is not expected here"),
        ("while true; echo; done", "\"done\" is not expected here"),
        ("for 1 in a; do echo; done", "\"1\" cannot be a name"),
        ("for \"i\" in a; do echo; done", "\"\"i\"\" cannot be a name"),
        ("for i in a | b", "\"|\" is not expected here"),
        ("( )", "\")\" is not expected here"),
        ("{ }", "\"}\" is not expected here"),
        ("(echo) x", "\"x\" is not expected here"),
        ("f() echo", "the commands of a function stand between { and }"),
        ("case x y", "\"y\" is not expected here"),
        ("sleep 1 &", "nothing can run in the background yet"),
        ("echo 3> a", "only 0, 1 and 2 can stand in front of < and >, not 3"),
        ("echo 0> a", "\"0>\" is not expected here"),
        ("cat <", "missing file name after <"),
        ("cat <<", "missing file name after <<"),
        ("echo 2>", "missing file name after >"),
        ("echo &>", "missing file name after &>"),
        ("echo >&", "missing file name after >&"),
        ("echo >&3", "\"3\" is not expected here"),
        ("cat < a < b", "the input can only be redirected once"),
        ("echo 2> a 2>&1", "the error messages can only be redirected once"),
        ("echo &> a > b", "the output can only be redirected once"),
        ("echo &> a &> b", "the output can only be redirected once"),
        ("echo ${x", "missing closing }"),
        ("echo \"${x\"", "missing closing }"),
        ("echo ${x//a/b}", "${x//a/b} is not understood"),
        ("echo ${}", "${} is not understood"),
        ("echo ${x y}", "${x y} is not understood"),
        ("echo ${#x-a}", "${#x-a} is not understood"),
        ("echo $(fi)", "\"fi\" is not expected here"),
        ("echo `fi`", "\"fi\" is not expected here"),
        ("echo $(echo 'a)", "missing closing '"),
    ] {
        env.put("/a", b"kept");
        assert_eq!(env.run(&mut shell, line), format!("syntax error: {words}\n"), "{line}");
        assert_eq!(shell.prompt(), "/> ", "{line}");
        assert_eq!(env.get("/a"), b"kept", "{line}");
        assert_eq!(env.run(&mut shell, "echo $?"), "2\n");
    }
    for (line, words) in [
        ("echo $((1/0))", "1/0: a number cannot be divided by zero"),
        ("echo $((1 + ))", "1 +: the term is not finished"),
        ("echo $((a b))", "a b: \"b\" is not expected here"),
        ("echo ${none?}", "none: it has no value"),
        ("echo ${none:?is needed}", "none: is needed"),
        ("echo ${1:=x}", "only a variable can be given a value with := and ="),
    ] {
        assert_eq!(env.run(&mut shell, line), format!("{words}\n"), "{line}");
        // The rest of the line does not run.
        assert_eq!(env.run(&mut shell, &format!("{line}; echo no")), format!("{words}\n"), "{line}");
    }
    env.check();
}

#[test]
fn a_script_names_the_place_of_a_mistake() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.put("/a.sh", b"echo first\n\nnosuch\ncat nothing\n\nls a b\necho last\n");
    assert_eq!(
        env.run(&mut shell, "a.sh"),
        "first\n\
         a.sh: line 3: nosuch: unknown command (type \"help\" for the list)\n\
         a.sh: line 4: cat: nothing: no such file or folder\n\
         a.sh: line 6: ls: too many arguments (usage: ls [path])\n\
         last\n"
    );
    // Nothing of a script with a mistake in the language runs.
    env.put("/b.sh", b"echo first\nif true; then\n  echo a\nfi\nfi\n");
    assert_eq!(env.run(&mut shell, "/b.sh"), "/b.sh: line 5: syntax error: \"fi\" is not expected here\n");
    env.put("/c.sh", b"echo first\n\nif true; then\n  echo a\n");
    assert_eq!(env.run(&mut shell, "./c.sh"), "./c.sh: line 5: syntax error: \"if\" in line 3 has no \"fi\"\n");
    env.put("/d.sh", b"echo \"open\necho a\n");
    assert_eq!(env.run(&mut shell, "d.sh"), "d.sh: line 1: syntax error: missing closing \"\n");
    env.put("/e.sh", b"cat <<END\na\nb\n");
    assert_eq!(
        env.run(&mut shell, "e.sh"),
        "e.sh: line 4: syntax error: the text after << is not ended by a line \"END\"\n"
    );
    // The line is that of the command, whatever ran in between; a function
    // is told by the file it stands in.
    env.put("/lib.sh", b"\n\nwrong() {\n  nosuch\n}\n");
    env.put("/f.sh", b". ./lib.sh\nwrong\nx=$(true\ntrue\n) cat no\nfor i in 1; do\n  cd no\ndone\n");
    assert_eq!(
        env.run(&mut shell, "f.sh"),
        "./lib.sh: line 4: nosuch: unknown command (type \"help\" for the list)\n\
         f.sh: line 3: cat: no: no such file or folder\n\
         f.sh: line 7: cd: no: no such file or folder\n"
    );
    // At the prompt nobody needs a place.
    assert_eq!(env.run(&mut shell, "cat no; cat no"), "cat: no: no such file or folder\n".repeat(2));
    env.check();
}

#[test]
fn a_misspelled_command_empties_no_file() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    let unknown = "ehco: unknown command (type \"help\" for the list)\n";
    env.put("/keep", b"important");
    assert_eq!(env.run(&mut shell, "ehco x > keep"), unknown);
    assert_eq!(env.run(&mut shell, "ehco x > keep 2>&1"), unknown);
    assert_eq!(env.get("/keep"), b"important");
    // Where the messages go was asked for on purpose.
    env.quiet(&mut shell, "ehco x > keep 2> why");
    assert_eq!(env.get("/keep"), b"important");
    assert_eq!(env.get("/why"), unknown.as_bytes());
    env.quiet(&mut shell, "ehco x 2> /dev/null");
    env.quiet(&mut shell, "ehco x > /dev/null 2>&1");
    env.quiet(&mut shell, "ehco x &> /dev/null");
    assert_eq!(env.run(&mut shell, "{ ehco x; } > keep 2>&1; cat keep"), unknown);
    env.check();
}

#[test]
fn names_of_files_match_as_the_volume_does() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.quiet(&mut shell, "mkdir Docs Docs/Deep other");
    for name in ["/Docs/Note.TXT", "/Docs/b.txt", "/Docs/A.txt", "/Docs/.hidden.txt", "/other/note.txt", "/Docs/Deep/x"] {
        env.put(name, b"text\n");
    }
    // Capital letters make no difference, neither for what matches nor for
    // the order. What was typed stays as it was typed.
    assert_eq!(env.run(&mut shell, "echo docs/*.txt"), "docs/A.txt docs/b.txt docs/Note.TXT\n");
    assert_eq!(env.run(&mut shell, "echo /DOCS/[a-b]*"), "/DOCS/A.txt /DOCS/b.txt\n");
    assert_eq!(env.run(&mut shell, "echo */note.txt"), "Docs/Note.TXT other/note.txt\n".replace("Note.TXT", "note.txt"));
    assert_eq!(env.run(&mut shell, "echo */N*"), "Docs/Note.TXT other/note.txt\n");
    assert_eq!(env.run(&mut shell, "echo docs/.*"), "docs/.hidden.txt\n");
    assert_eq!(env.run(&mut shell, "echo */ */*/ /*/*/x"), "Docs/ other/ Docs/Deep/ /Docs/Deep/x\n");
    // What matches nothing stays, also with a file in place of a folder.
    assert_eq!(env.run(&mut shell, "echo docs/a.txt/* no/* desk?top/colour"), "docs/a.txt/* no/* desk?top/colour\n");
    env.quiet(&mut shell, "rm Docs/*.txt Docs/.h* */*/x");
    assert_eq!(env.run(&mut shell, "ls docs"), "     <DIR>  Deep\n");
    // In a comparison they are different letters.
    assert_eq!(env.run(&mut shell, "case A in a) echo a;; *) echo A;; esac"), "A\n");
    env.check();
}

#[test]
fn a_backslash_that_means_nothing_stays() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.quiet(&mut shell, "mkdir docs");
    assert_eq!(env.run(&mut shell, r"echo a\b c:\docs\x \~ a\ b"), "a\\b c:\\docs\\x ~ a b\n");
    // So a path as Windows writes it names nothing else by accident.
    assert_eq!(env.run(&mut shell, r"cd docs\sub"), "cd: docs\\sub: no such file or folder\n");
    assert_eq!(env.run(&mut shell, r"mkdir docs\sub"), "mkdir: docs\\sub: invalid name\n");
    assert_eq!(env.run(&mut shell, r"rm \docs"), "rm: \\docs: no such file or folder\n");
    assert!(env.exists("/docs"));
    assert_eq!(env.run(&mut shell, "echo a\\"), "syntax error: nothing follows the final \\\n");
}

/// The window writes the path of a file that is let go on it.
#[test]
fn a_path_is_typed_as_one_word() {
    assert_eq!(typed_path("/Home/a-b_c.txt"), "/Home/a-b_c.txt");
    assert_eq!(typed_path("/Home/My notes.txt"), "\"/Home/My notes.txt\"");
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.quiet(&mut shell, "mkdir d; x=wrong; set -- wrong");
    for name in [
        "plain", "a b", "$x", "$1 off", "`x`", "a&b", "a;b", "it's", "(1)", "[ab]", "#1", "~", "!", "{a}", "a=b", "%TEMP%", "$(x)",
        "\u{e8} vero", "a,b+c@d^e",
    ] {
        let path = format!("/d/{name}");
        env.put(&path, format!("in {name}\n").as_bytes());
        env.put("/d/a", b"wrong\n");
        let line = format!("cat {0} {0}", typed_path(&path));
        assert_eq!(env.run(&mut shell, &line), format!("in {name}\n").repeat(2), "{line}");
    }
    // These are no paths: words that a program is started with.
    for name in ["a*b", "a\"b", "a\\b", "a|b", "a<b>c", "a?", "#1", "~", "~/a", "", "-e", "print('a', \"b\")", "a=b", "one\ntwo"] {
        assert_eq!(env.run(&mut shell, &format!("echo {}", typed_path(name))), format!("{name}\n"));
    }
}

#[test]
fn the_folder_of_the_user_has_a_short_name() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.quiet(&mut shell, "mkdir Home Home/Documents");
    env.put("/Home/a.txt", b"mine\n");
    assert_eq!(env.run(&mut shell, "cat ~/a.txt; cat ~/*.txt"), "mine\nmine\n");
    env.quiet(&mut shell, "cd ~/Documents");
    assert_eq!(env.run(&mut shell, "pwd; echo $PWD ~ $HOME '~' a~ ~x \"~\""), "/Home/Documents\n/Home/Documents /Home /Home ~ a~ ~x ~\n");
    assert_eq!(env.run(&mut shell, "x=~/b; echo $x; HOME=/docs; echo ~"), "/Home/b\n/docs\n");
    env.quiet(&mut shell, "HOME=/Home; echo new > ~/b.txt");
    assert!(env.exists("/Home/b.txt"));
    // The current folder is always known, also to a script.
    env.put("/a.sh", b"echo $PWD\n");
    let shown = env.run(&mut shell, "cd /Home; export PWD; echo $PWD; /a.sh; PWD=x; echo $PWD; cd ..; echo $PWD; export PWD; cd /Home; /a.sh");
    assert_eq!(shown, "/Home\n/Home\nx\n/\n/Home\n");
}

/// The first bytes of an executable; the tests' system asks for no more.
const EXECUTABLE: &[u8] = b"\x7fELF and the rest of a program";

#[test]
fn programs_and_commands_work_together() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.put("/a.app", EXECUTABLE);
    // How a program ends can be asked for, and needs no words then.
    env.script = writes("", 3);
    assert_eq!(env.run(&mut shell, "a.app || echo no: $?"), "no: 3\n");
    env.script = writes("fine\n", 0);
    assert_eq!(env.run(&mut shell, "if a.app; then echo yes; fi"), "fine\nyes\n");
    env.script = writes("", 3);
    assert_eq!(env.run(&mut shell, "a.app; echo $?"), "a.app: ended with code 3\n3\n");
    env.script = vec![Step::Quiet, Step::End(ProgramEnd::Faulted("it did".into()))];
    assert_eq!(env.run(&mut shell, "a.app; echo $?"), "a.app: the system ended it: it did\n139\n");
    env.script = vec![Step::End(ProgramEnd::Killed)];
    assert_eq!(env.run(&mut shell, "a.app 2> /dev/null; echo $?"), "137\n");
    // What it writes can be read by a command, by a loop, by a variable.
    env.script = writes("one\ntwo\n", 0);
    assert_eq!(env.run(&mut shell, "a.app | cat"), "one\ntwo\n");
    env.script = writes("one\ntwo\n", 0);
    assert_eq!(env.run(&mut shell, "a.app | while read x; do echo \"<$x>\"; done"), "<one>\n<two>\n");
    env.script = writes("a value\n\n", 0);
    assert_eq!(env.run(&mut shell, "x=$(a.app); echo \"[$x]\""), "[a value]\n");
    // What the user types for it is nothing that it writes.
    env.script = vec![Step::Reads("Anna"), Step::Write(b"Hello Anna\n".to_vec()), Step::End(ProgramEnd::Exited(0))];
    assert_eq!(env.run(&mut shell, "x=$(a.app); echo \"[$x]\""), "Anna\n[Hello Anna]\n");
    // It cannot be given anything to read yet, and is not started then.
    let refused = "a.app: a program cannot be given input yet\n";
    let started = env.started.len();
    assert_eq!(env.run(&mut shell, "echo x | a.app"), refused);
    assert_eq!(env.run(&mut shell, "a.app < a.app; echo $?"), format!("{refused}126\n"));
    assert_eq!(env.started.len(), started);
    // The input of a loop around it is not meant for it.
    env.script = writes("ran\n", 0);
    assert_eq!(env.run(&mut shell, "echo x | while read x; do a.app $x; done"), "ran\n");
    assert_eq!(env.started.last().unwrap().1, ["x"]);
    // What stands in quotes is one argument, a pattern is as many as there
    // are files.
    env.put("/b.txt", b"");
    env.put("/c.txt", b"");
    env.script = writes("", 0);
    env.quiet(&mut shell, "x='1 2'; ./a.app $x \"$x\" *.txt ''");
    assert_eq!(env.started.last().unwrap().1, ["1", "2", "1 2", "b.txt", "c.txt", ""]);
}

#[test]
fn a_program_finds_the_file_that_was_written_before_it() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.put("/a.app", EXECUTABLE);
    env.script = writes("after\n", 0);
    env.quiet(&mut shell, "{ echo before; a.app; } > out");
    assert_eq!(env.get("/out"), b"before\nafter\n");
}

#[test]
fn scripts_are_started_like_programs() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.quiet(&mut shell, "mkdir tools");
    env.put("/tools/Hello.sh", b"echo $0 $# \"$1\" $2\ncd /tools\nx=inside\npwd\n");
    assert_eq!(env.run(&mut shell, "x=out; tools/hello.sh 'a  b' c"), "tools/hello.sh 2 a  b c\n/tools\n");
    // What it changes stays with it.
    assert_eq!(env.run(&mut shell, "echo $x; pwd"), "out\n/\n");
    env.quiet(&mut shell, "cd tools");
    assert_eq!(env.run(&mut shell, "HELLO.SH"), "HELLO.SH 0 \n/tools\n");
    // Without the ending its first line can say what it is, and on a line
    // that was written on Windows nothing hangs.
    env.put("/tools/plain", b"#!/bin/sh\r\necho plain\r\nif true; then\r\n  echo yes\r\nfi\r\n");
    assert_eq!(env.run(&mut shell, "./plain | cat"), "plain\nyes\n");
    env.put("/tools/marked.sh", "\u{feff}echo marked\n".as_bytes());
    assert_eq!(env.run(&mut shell, "marked.sh"), "marked\n");
    // Only what is exported gets into it.
    env.put("/tools/show.sh", b"echo [$a] [$b] [$c] [$HOME]; f\nb=changed\n");
    assert_eq!(
        env.run(&mut shell, "f() { echo f; }; a=1; export b=2; c=3 show.sh 2> /dev/null; echo $b $c."),
        "[] [2] [3] [/Home]\n2 .\n"
    );
    // How it ends.
    env.put("/tools/end.sh", b"echo a\nexit 5\necho b\n");
    assert_eq!(env.run(&mut shell, "end.sh; echo $?"), "a\n5\n");
    env.put("/tools/empty.sh", b"");
    assert_eq!(env.run(&mut shell, "false; empty.sh; echo $?"), "0\n");
    // What is no script.
    env.put("/tools/binary.sh", b"echo \xff\xfe");
    assert_eq!(env.run(&mut shell, "binary.sh"), "binary.sh: is no text, so it is no script\n");
    env.put("/tools/long.sh", &vec![b'#'; 1024 * 1024 + 1]);
    assert_eq!(env.run(&mut shell, "long.sh; echo $?"), "long.sh: is too long for a script (more than 1 MiB)\n126\n");
    assert_eq!(env.run(&mut shell, "none.sh; echo $?"), "none.sh: no such file or folder\n127\n");
    env.quiet(&mut shell, "mkdir folder.sh");
    assert_eq!(env.run(&mut shell, "folder.sh"), "folder.sh: is a folder\n");
    assert!(env.started.is_empty());
    env.check();
}

#[test]
fn a_shell_can_run_one_thing_and_be_over() {
    let mut env = TestEnv::new();
    env.put("/a.sh", b"echo $0 $1\nexit 7\n");
    env.put("/b.sh", b"trap 'echo end' EXIT\nfalse\n");
    env.put("/c.sh", b"echo a\nshutdown\necho b\n");
    let words = [String::from("x y")];
    let mut run = |work: &mut dyn FnMut(&mut Shell, &mut TestEnv) -> Outcome| {
        let outcome = work(&mut Shell::in_folder("/"), &mut env);
        (outcome, std::mem::take(&mut env.screen))
    };
    assert_eq!(run(&mut |shell, env| shell.run_script("a.sh", &words, env)), (Outcome::Exit(7), "a.sh x y\n".into()));
    assert_eq!(run(&mut |shell, env| shell.run_script("/b.sh", &[], env)), (Outcome::Exit(1), "end\n".into()));
    assert_eq!(run(&mut |shell, env| shell.run_script("c.sh", &[], env)), (Outcome::Shutdown, "a\n".into()));
    assert_eq!(
        run(&mut |shell, env| shell.run_script("no.sh", &[], env)),
        (Outcome::Exit(126), "no.sh: no such file or folder\n".into())
    );
    assert_eq!(
        run(&mut |shell, env| shell.run_commands("echo $0 $1; trap 'echo end' EXIT; exit 3", &words, env)),
        (Outcome::Exit(3), "prompt x y\nend\n".into())
    );
    assert_eq!(run(&mut |shell, env| shell.run_commands("", &[], env)), (Outcome::Exit(0), "".into()));
    assert_eq!(
        run(&mut |shell, env| shell.run_commands("if", &[], env)),
        (Outcome::Exit(2), "syntax error: \"if\" in line 1 has no \"fi\"\n".into())
    );
    // At the prompt `exit` closes it, with the number of the last command.
    assert_eq!(run(&mut |shell, env| shell.execute("false; exit", env)), (Outcome::Exit(1), "".into()));
    assert_eq!(
        run(&mut |shell, env| shell.execute("trap 'echo end' EXIT; { exit 4; }", env)),
        (Outcome::Exit(4), "end\n".into())
    );
    assert_eq!(run(&mut |shell, env| shell.execute("(exit 4)", env)), (Outcome::Continue, "".into()));
    // An error ends the line, not the prompt.
    assert_eq!(
        run(&mut |shell, env| shell.execute("set -e; false; echo no", env)),
        (Outcome::Continue, "".into())
    );
    assert_eq!(run(&mut |shell, env| shell.execute("echo $(reboot) no", env)), (Outcome::Reboot, "".into()));
}

#[test]
fn the_beginning_of_a_prompt() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    // Without the file nothing happens, and nothing is said.
    assert_eq!(shell.begin(&mut env), Outcome::Continue);
    env.quiet(&mut shell, "mkdir Home");
    env.put("/Home/.profile", b"greet() { echo hello $1; }\nx=1\necho welcome\nnosuch\nexit 3\necho no\n");
    assert_eq!(shell.begin(&mut env), Outcome::Continue);
    let unknown = "/Home/.profile: line 4: nosuch: unknown command (type \"help\" for the list)\n";
    assert_eq!(std::mem::take(&mut env.screen), format!("welcome\n{unknown}"));
    assert_eq!(env.run(&mut shell, "greet you; echo $x"), "hello you\n1\n");
    // One that never ends is ended with Ctrl+C, and the prompt is there.
    env.put("/Home/.profile", b"while true; do x=2; done");
    env.interrupt_after = Some(1000);
    assert_eq!(shell.begin(&mut env), Outcome::Continue);
    assert_eq!(std::mem::take(&mut env.screen), "^C\n");
    env.put("/Home/.profile", b"if");
    assert_eq!(shell.begin(&mut env), Outcome::Continue);
    assert_eq!(env.screen, "/Home/.profile: line 1: syntax error: \"if\" in line 1 has no \"fi\"\n");
}

#[test]
fn what_is_typed_can_be_read() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.typed = vec!["second".into(), "the first  line ".into()];
    assert_eq!(env.run(&mut shell, "read x y; echo \"[$x] [$y]\"; read x; echo $x"), "[the] [first  line]\nsecond\n");
    // Nothing more comes: that is Ctrl+C, and it ends the line.
    assert_eq!(env.run(&mut shell, "read x; echo no"), "^C\n");
    assert_eq!(env.run(&mut shell, "read; read 1; read -r a-b"), "read: missing name (usage: read [-r] <name>...)\n\
        read: \"1\" cannot be the name of a variable (usage: read [-r] <name>...)\n\
        read: \"a-b\" cannot be the name of a variable (usage: read [-r] <name>...)\n");
}

#[test]
fn numbers_and_names_that_belong_to_the_shell() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    assert_eq!(env.run(&mut shell, "echo $$ $0 $# [$!] [$1] [$-]; set -eu; echo $-; set +e; echo $-"), "42 prompt 0 [] [] []\neu\nu\n");
    env.quiet(&mut shell, "set +u; unset HOME; b=\"it's\" a='1  2'; export b");
    assert_eq!(env.run(&mut shell, "set; export"), "a='1  2'\nb='it'\\''s'\nexport b='it'\\''s'\n");
    assert_eq!(env.run(&mut shell, "trap; trap 'echo $x' EXIT; trap; trap - EXIT; trap"), "trap -- 'echo $x' EXIT\n");
    assert_eq!(
        env.run(&mut shell, "trap 'x' INT; trap 'x'; set -k; shift 3; shift x; export 1=2; unset; break 0; return x"),
        "trap: INT: only EXIT can be waited for\n\
         trap: missing EXIT (usage: trap <commands> EXIT)\n\
         set: unknown option -k (usage: set [-efux] [word])\n\
         shift: there are not that many arguments\n\
         shift: \"x\" is no number (usage: shift [count])\n\
         export: 1: this cannot be the name of a variable\n\
         unset: missing name (usage: unset [-f] <name>...)\n\
         break: the count begins at 1 (usage: break [count])\n\
         return: \"x\" is no number (usage: return [number])\n"
    );
    assert_eq!(
        env.run(&mut shell, "[ a = b; [ 1 -eq x ]; [ -q x ]; [ a b ]; [ \\( a ]; test -f; echo $?"),
        "[: missing ]\n[: \"x\" is no number\n[: -q: there is no such test\n[: unexpected word \"b\"\n[: missing )\n0\n"
    );
    // The time of a file is that of its last change.
    env.put("/old", b"");
    assert_eq!(env.run(&mut shell, "[ old -nt none ] && echo newer; [ none -ot old ] && echo older; [ old -nt old ] || echo same"), "newer\nolder\nsame\n");
}

#[test]
fn commands_are_shown_before_they_run() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    assert_eq!(
        shown(&mut env, &mut shell, &["set -x", "x=1; echo $x \"a  b\"", "y=2 pwd 2> log", "set +x", "echo quiet", "cat log"]),
        "+ x=1\n+ echo 1 a  b\n1 a  b\n+ y=2\n+ pwd\n/\n+ set +x\nquiet\n"
    );
}

#[test]
fn ctrl_c_ends_a_loop_at_once() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.put("/loop.sh", b"while true; do x=1; done\necho not here\n");
    env.put("/a.app", EXECUTABLE);
    for line in [
        "while true; do true; done; echo no",
        "while :; do :; done | cat",
        "until false; do (while true; do echo a > /dev/null; done); done",
        "x=$(while true; do :; done); echo no",
        "loop.sh; echo no",
        "./loop.sh || echo no",
        "f() { while true; do f2; done; }; f2() { :; }; f; echo no",
        "for i in 1 2 3; do while true; do continue; done; done",
        "while true; do eval ':'; . ./none 2> /dev/null; done",
        "trap 'x=2' EXIT; while true; do :; done",
        "(trap 'while true; do :; done' EXIT); echo no",
    ] {
        for after in [0, 1, 2, 7, 500] {
            env.interrupt_after = Some(after);
            assert_eq!(env.run(&mut shell, line), "^C\n", "{line} {after}");
            assert_eq!(env.interrupt_after, None);
            assert_eq!(shell.prompt(), "/> ");
        }
        assert_eq!(env.run(&mut shell, "echo $?"), "130\n", "{line}");
    }
    // A program in a loop: Ctrl+C ends both.
    env.script = vec![Step::Write(b"from it\n".to_vec()), Step::Hang];
    env.interrupt_after = Some(5);
    assert_eq!(env.run(&mut shell, "while true; do a.app; done; echo no"), "from it\n^C\n");
    assert_eq!(env.asked_to_end, 1);
    // What was to run at the end does, and what was written is there.
    env.put("/clear.sh", b"trap 'echo cleared; rm part' EXIT\necho x > part\nwhile true; do echo line; done > all\n");
    env.interrupt_after = Some(20);
    assert_eq!(env.run(&mut shell, "clear.sh"), "cleared\n^C\n");
    assert!(!env.exists("/part"));
    assert!(env.get("/all").starts_with(b"line\nline\n"));
    env.check();
}

#[test]
fn a_loop_ends_when_nothing_can_be_written_any_more() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.writes_left = Some(2);
    assert_eq!(
        env.run(&mut shell, "while true; do echo a line; done > full; echo no"),
        "echo: full: no space left\n"
    );
    env.writes_left = Some(0);
    assert_eq!(env.run(&mut shell, "{ echo a; } > full; echo $?"), "full: no space left\n1\n");
    // Between commands there is only so much room.
    env.writes_left = None;
    let begun = std::time::Instant::now();
    assert_eq!(
        env.run(&mut shell, "x=0123456789; x=$x$x$x$x; x=$x$x$x$x; x=$x$x$x$x; while true; do echo $x$x; done | cat; echo no"),
        "echo: the output is too long to be handed on\n"
    );
    assert_eq!(env.run(&mut shell, "echo $(while true; do echo $x$x$x; done); echo no"), "echo: the output is too long to be handed on\n");
    println!("{:?}", begun.elapsed());
    // All of it is free again.
    assert_eq!(env.run(&mut shell, "echo $x | cat").len(), 641);
}

/// `open` many times, something in the middle, and `close` as often.
fn nested(open: &str, middle: &str, close: &str, count: usize) -> String {
    format!("{}{middle}{}", open.repeat(count), close.repeat(count))
}

/// Whatever stands inside of itself, and whatever starts itself, comes to an
/// end with words. A program has 256 KiB of stack; here there is less, so
/// that something is left for what the real system does for a command.
#[test]
fn nothing_goes_past_the_end_of_the_stack() {
    let deep = |count| {
        [
            nested("(", "echo a", ")", count),
            nested("{ ", "echo a", "; }", count),
            nested("if ", "echo a", "; then echo b; fi", count),
            nested("while ! ", "echo a", "; do echo b; done", count),
            nested("case x in x) ", "echo a", ";; esac", count),
            nested("f() { ", "echo a", "; }", count),
            nested("(echo a | ", "cat", ")", count),
            nested("{ ", "echo a", "; } 2> /dev/null", count),
            format!("echo {}", nested("$(echo ", "a", ")", count)),
            format!("echo {}", nested("\"$(echo ", "a", ")\"", count)),
            format!("echo {}", nested("${x:-", "a", "}", count)),
            format!("echo {}", nested("\"${x:-", "a", "}\"", count)),
            format!("echo {}", nested("$((", "1", "))", count)),
            format!("echo {}", nested("$((1+${x:-", "1", "}))", count)),
            format!("echo $(({}))", nested("(", "1", ")", count)),
            format!("echo $(({}1))", "- ".repeat(count)),
            format!("echo $(({}1))", "x=".repeat(count)),
            format!("echo $(({}1{}))", "1?".repeat(count), ":1".repeat(count)),
        ]
    };
    let starting_itself = [
        "f() { f; }",
        "f() { f; f; }",
        "f() { { if true; then { f; }; fi; }; }",
        "f() { echo \"${x:-$(f)}\"; }",
        "f() { echo a | f; }",
        "f() { eval f; }",
        "f() { eval \"\\\"\\$(f)\\\"\"; f; }",
        "f() { case \"$(for i in 1; do while (f); do :; done; done)\" in x) f;; esac; }",
        "f() { echo $((1 + $(f))); }",
        "f() { (trap f EXIT); }",
        "f() { ./s.sh; f; }",
        "f() { . ./u; f; }",
        "f() { ./t.sh; }",
    ];
    let check = move || {
        let mut env = TestEnv::new();
        env.put("/s.sh", b"./s.sh; ./s.sh\n");
        env.put("/t.sh", b"if true; then echo $(./t.sh); fi\n");
        env.put("/u", b". ./u\n");
        for line in deep(20) {
            let shown = env.run(&mut Shell::new(), &line);
            assert!(!shown.contains("inside of each other"), "{line}: {shown}");
        }
        for line in [30, 60, 100, 200, 10_000].map(deep).iter().flatten() {
            env.run(&mut Shell::new(), line);
        }
        for line in deep(10_000) {
            let shown = env.run(&mut Shell::new(), &line);
            assert!(shown.ends_with("too many things stand inside of each other: does something start itself?\n"), "{line:.20}: {shown:.200}");
        }
        for line in starting_itself {
            let mut shell = Shell::new();
            env.quiet(&mut shell, line);
            let shown = env.run(&mut shell, "f; echo no");
            assert!(shown.contains("too many") && !shown.contains("no\n"), "{line}: {shown:.200}");
            assert_eq!(env.run(&mut shell, "echo $?"), "2\n");
        }
        // What is meant to end does, although it takes some room.
        let mut shell = Shell::new();
        env.quiet(&mut shell, "count() { if [ $1 -gt 0 ]; then count $(($1-1)); else echo bottom; fi; }");
        assert_eq!(env.run(&mut shell, "count 20"), "bottom\n");
    };
    std::thread::Builder::new().stack_size(192 * 1024).spawn(check).unwrap().join().unwrap();
}

/// The command that takes the most stack of all, at every depth something
/// that starts itself can come to: here the program has what it really has.
#[test]
fn a_term_with_many_brackets_has_room_wherever_it_is_worked_out() {
    let check = || {
        let mut env = TestEnv::new();
        let mut shell = Shell::new();
        let term = nested("(", "2^0.5", ")", 98);
        env.quiet(&mut shell, &format!("f() {{ calc '{term}' > last; f; }}"));
        // It says so where there is not enough any more, and a function that
        // goes on to call itself comes to its end a little later.
        let shown = env.run(&mut shell, "f");
        assert!(shown.starts_with("calc: too many things stand inside of each other"), "{shown:.200}");
        env.quiet(&mut shell, &format!("g() {{ [ $1 = 0 ] && calc '{term}' > last || g $(($1-1)); }}; g 10"));
        assert!(env.run(&mut shell, "cat last").starts_with("1.4142"));
    };
    std::thread::Builder::new().stack_size(256 * 1024).spawn(check).unwrap().join().unwrap();
}

#[test]
fn what_grows_comes_to_an_end() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    // One variable, and many of them.
    assert_eq!(
        env.run(&mut shell, "x=0123456789abcdef; while true; do x=$x$x; done; echo no"),
        "the text is too long (more than 1 MiB)\n"
    );
    assert_eq!(env.run(&mut shell, "echo ${#x} $?"), "1048576 2\n");
    assert_eq!(
        env.run(&mut shell, "for i in 1 2 3 4 5 6 7 8 9; do eval \"x$i=\\$x\"; done; echo no"),
        "x3: there is no room for a value of this length\n"
    );
    env.quiet(&mut shell, "unset x x1 x2 x3");
    // Words.
    let too_long = "the words of the command are too long\n";
    env.quiet(&mut shell, "x=0123456789abcdef; for i in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16; do x=$x$x; done");
    assert_eq!(env.run(&mut shell, "echo $x$x$x$x$x; echo no"), too_long);
    env.quiet(&mut shell, "x='a a a a a a a a '; for i in 1 2 3 4 5 6 7 8 9 10 11 12; do x=\"$x$x\"; done");
    assert_eq!(env.run(&mut shell, "set $x; echo $#; set $x $x; echo no"), format!("32768\n{too_long}"));
    // What is typed for one command.
    let mut typed = 0;
    env.quiet(&mut shell, "cat <<END");
    let shown = loop {
        typed += 1;
        let shown = env.run(&mut shell, &"a".repeat(1000));
        if !shown.is_empty() {
            break shown;
        }
    };
    assert_eq!(typed, 66);
    assert_eq!(shown, "syntax error: the text after << is not ended by a line \"END\"\n");
    assert_eq!(shell.prompt(), "/> ");
}

/// As much of `text` again and again as a script can hold.
fn filled_with(text: &str) -> String {
    text.repeat((1 << 20) / text.len())
}

/// Scripts that want more and more, each in another way.
fn greedy() -> Vec<String> {
    // Four variables that are as long as they can be together.
    let long = "x=0123456789abcde; while [ ${#x} -lt 900000 ]; do x=$x$x; done; y=$x; z=$x; v=$x; ";
    let words = "a='a a a a a a a a'; for i in 1 2 3 4 5 6 7 8 9 10 11 12; do a=\"$a $a\"; done; ";
    // The tree of a text is many times as large as the text.
    let mut scripts: Vec<String> = [":\n", "$a\n", "$((1))\n", "$(:)", "a''", ">a\n", "a=\n", "`:`", "\\*a", "(:);", "f()(:)\n", "if :;then :;fi;"]
        .map(filled_with)
        .into();
    // What stays.
    scripts.extend([
        "i=0; while :; do i=$((i+1)); eval \"v$i=\"; done".into(),
        "i=0; while :; do i=$((i+1)); eval \"f$i() { :; }\"; done".into(),
        format!("{words} b=\"echo $a\"; i=0; while :; do i=$((i+1)); eval \"f$i() {{ $b; }}\"; done"),
    ]);
    // What each level of something that calls itself has once more.
    scripts.extend(
        [
            "(v=a; f)",
            "(unset v; f)",
            "(: $((1)); f)",
            "f \"$x\" \"$y\" \"$z\" \"$v\"",
            "set -- $x $y; f",
            "v=$x; v=a f",
            "case $x in *) f;; esac",
            "echo \"$x$y$z$(f)\"",
            ": ${x#$(f)}",
            "while :; do f; done <<E\n$x$(:)\nE\n",
            "(trap \"echo $x\" EXIT; f)",
            "eval \": $x; f\"",
            "echo $x$y$z$v | (f)",
        ]
        .map(|body| format!("{long} f() {{ {body}; }}; f").replace("\n;", "\n")),
    );
    // A pattern that is as long as a variable can be.
    scripts.push(format!("{long} case a in $x) ;; [$x) ;; $x*) ;; esac"));
    scripts.push(format!("{long} : ${{y%$x}} ${{y#[$x}}; case a in $x*) ;; esac"));
    scripts.extend(["for i in $a; do f; done", "f $a", "eval \": $a; f\""].map(|body| format!("{words} f() {{ {body}; }}; f")));
    scripts
}

/// A program that asks for more memory than it may have is ended by the
/// system, so the shell has to stop before that, and say why.
#[test]
fn a_script_never_takes_more_than_a_program_may_have() {
    // The stack ends some of them first, as it does in the program.
    let check = || {
        for megabytes in [16, 100] {
            let mut env = TestEnv::new();
            env.memory = megabytes << 20;
            for script in greedy() {
                let mut shell = Shell::new();
                env.put("/s.sh", script.as_bytes());
                // In a script of its own, and at the prompt, where what is
                // made stays.
                for line in ["s.sh > out", ". ./s.sh > out"] {
                    // Ctrl+C ends the ones that go on without growing.
                    env.interrupt_after = Some(2_000_000);
                    let (shown, most) = most_during(|| env.run(&mut shell, line));
                    env.interrupt_after = None;
                    assert!(most < env.memory / 2, "{most} bytes of {megabytes} MiB: {script:.200}\n{shown:.200}");
                    assert!(!shown.contains("^C"), "{script:.200}\n{shown:.200}");
                }
                // There is still room to go on with, and to clear away.
                assert_eq!(env.run(&mut shell, "echo \"still $(echo here)\"; unset -f f1; unset v1"), "still here\n", "{script:.200}");
            }
        }
    };
    std::thread::Builder::new().stack_size(256 * 1024).spawn(check).unwrap().join().unwrap();
}

/// Texts put together at random from everything that means something. They
/// may do anything but panic, hang, or leave the terminal in a line.
#[test]
fn nothing_panics_on_odd_scripts() {
    const PIECES: [&str; 74] = [
        "if ", "then ", "elif ", "else ", "fi", "while ", "until ", "do ", "done", "for ", "in ", "case ", "esac", "{ ", "}",
        "(", ")", "|", "||", "&&", "&", ";", ";;", "\n", " ", " ", " ", "\t", ">", ">>", "<", "<<", "<<-", "2>", "2>&1", "&>",
        "$", "${", "$(", "$((", "))", "`", "'", "\"", "\\", "#", "*", "?", "[", "]", "!", "~", "/", "%", "=", "+", "-", ":-",
        "x", "f", "()", "1", "0", "echo ", "read x", "break", "continue", "return", "eval ", "test ", "set -e", "a.txt", "\u{e9}", "\u{0}",
    ];
    // The same ones every time: xorshift, with a fixed beginning.
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    let mut below = move |most: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % most as u64) as usize
    };
    let mut env = TestEnv::new();
    let mut shell = Shell::new();
    let mut ran = 0;
    for round in 0..40_000 {
        let line: String = (0..1 + below(24)).map(|_| PIECES[below(PIECES.len())]).collect();
        // A loop that would go on is ended.
        env.interrupt_after = Some(200);
        let outcome = shell.execute(&line, &mut env);
        assert!(matches!(outcome, Outcome::Continue | Outcome::Exit(_)), "{line:?}");
        assert!(env.screen.is_empty() || env.screen.ends_with('\n'), "{line:?}");
        ran += usize::from(!env.screen.starts_with("syntax error"));
        env.screen.clear();
        // What earlier ones have left is there for the next ones, up to now
        // and then.
        if round % 1000 == 0 {
            (env, shell) = (TestEnv::new(), Shell::new());
        }
        shell.cancel();
    }
    assert!(ran > 4000, "only {ran} of the texts were commands");
}
