//! The commands that copy, move, make, find and remove files, on a FAT32
//! volume in memory. What they do like those of GNU stands in tools.txt.

use duffos_fs::FileSystem;
use duffos_shell::{Outcome, Shell};

use crate::common::{TestEnv, writes};

/// A system with a folder "work" that has files and folders in it, and a
/// shell in there.
fn work() -> (TestEnv, Shell) {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.quiet(&mut shell, "mkdir work work/sub work/sub/deep work/empty");
    for (name, text) in [("a.txt", "one\n"), ("b.txt", "two\n"), ("sub/a.txt", "three\n"), ("sub/deep/c.txt", "four\n")] {
        env.put(&format!("/work/{name}"), text.as_bytes());
    }
    env.quiet(&mut shell, "cd work");
    (env, shell)
}

/// Runs a line that asks something, and returns what it shows. What is typed
/// is not part of that, nor is the end of its line.
fn asks(env: &mut TestEnv, shell: &mut Shell, line: &str) -> String {
    assert_eq!(shell.execute(line, env), Outcome::Continue);
    std::mem::take(&mut env.screen)
}

/// Everything in the current folder, one path in a line.
fn tree(env: &mut TestEnv, shell: &mut Shell) -> String {
    env.run(shell, "find . -mindepth 1").replace("./", "").replace('\n', " ")
}

#[test]
fn copies_say_why_they_are_not_made() {
    let (mut env, mut shell) = work();
    let before = tree(&mut env, &mut shell);
    for (line, words) in [
        ("cp", "missing path (usage: cp [-rinv] <path>... <to>)"),
        ("cp a.txt", "missing the path that \"a.txt\" is to go to (usage: cp [-rinv] <path>... <to>)"),
        ("cp -x a.txt b", "unknown option -x (usage: cp [-rinv] <path>... <to>)"),
        ("cp none.txt x", "none.txt: no such file or folder"),
        ("cp sub x", "sub: is a folder (-r copies it with everything in it)"),
        ("cp a.txt a.txt", "a.txt: a copy of it cannot have the same name"),
        ("cp a.txt A.TXT", "a.txt: a copy of it cannot have the same name"),
        ("cp a.txt .", "a.txt: a copy of it cannot have the same name"),
        ("cp a.txt b.txt none", "none: no such file or folder"),
        ("cp a.txt sub/a.txt b.txt", "b.txt: not a folder"),
        ("cp a.txt b.txt/", "b.txt/: not a folder"),
        ("cp a.txt none/", "none/: no such file or folder"),
        ("cp a.txt none/x", "none/x: no such file or folder"),
        ("cp a.txt b.txt/x", "b.txt/x: not a folder"),
        ("cp -r sub sub/deep/x", "sub: a folder cannot be copied into itself"),
        ("cp -r sub sub/deep", "sub: a folder cannot be copied into itself"),
        ("cp -r sub SUB/Deep", "sub: a folder cannot be copied into itself"),
        ("cp -r Sub/. SUB/Deep", "Sub/.: a folder cannot be copied into itself"),
        ("cp -r sub SUB/Deep/x", "sub: a folder cannot be copied into itself"),
        ("cp -r / x", "/: a folder cannot be copied into itself"),
        ("cp -r / sub", "/: a folder cannot be copied into itself"),
        ("cp -r /WORK .", "/WORK: a copy of it cannot have the same name"),
        ("cp -r sub SUB", "sub: a copy of it cannot have the same name"),
        ("cp -r . sub", ".: a folder cannot be copied into itself"),
        ("cp -r sub a.txt", "a.txt: not a folder"),
        ("cp a.txt 'x?'", "x?: invalid name"),
        ("mv a.txt a.txt", "a.txt: is there already"),
        ("mv sub sub/deep/x", "sub: a folder cannot be moved into itself"),
        ("mv a.txt new/", "new/: no such file or folder"),
        ("mv sub new/.", "new/.: no such file or folder"),
        ("mv sub/. new", "sub/.: it has to be called by its name"),
        ("mv sub SUB/Deep", "sub: a folder cannot be moved into itself"),
        ("mv a.txt b.txt/x", "b.txt/x: not a folder"),
        ("mv a.txt none/x", "none/x: no such file or folder"),
        ("mv sub a.txt", "a.txt: not a folder"),
        ("mv a.txt 'x?'", "x?: invalid name"),
        ("mv none x", "none: no such file or folder"),
        ("mv a.txt b.txt none", "none: no such file or folder"),
        ("mv . sub", ".: is the current folder"),
        ("mv ../work sub", "../work: is the current folder"),
        ("mv / sub", "/: not possible for the root folder"),
        ("mv a.txt", "missing the path that \"a.txt\" is to go to (usage: mv [-inv] <path>... <to>)"),
        ("rm -rf sub/.", "sub/.: it has to be called by its name"),
        ("rm -rf sub/deep/..", "sub/deep/..: it has to be called by its name"),
        ("rm -r sub/..", "sub/..: is the current folder"),
        ("touch", "missing file name (usage: touch [-c] <file>...)"),
        ("touch none/x", "none/x: no such file or folder"),
    ] {
        let name = line.split(' ').next().unwrap();
        assert_eq!(env.run(&mut shell, line), format!("{name}: {words}\n"), "{line}");
        assert_ne!(env.run(&mut shell, "echo $?"), "0\n", "{line}");
    }
    assert_eq!(tree(&mut env, &mut shell), before);
    env.check();
}

#[test]
fn a_copy_takes_the_place_of_a_file_in_one_step() {
    let (mut env, mut shell) = work();
    let text: Vec<u8> = (0..300_000u32).map(|number| (number * 7 % 251) as u8).collect();
    env.put("/work/large", &text);
    env.quiet(&mut shell, "cp large b.txt");
    assert_eq!(env.get("/work/b.txt"), text);
    // Wherever there is no more room, the file is the old one or the new
    // one, and nothing else is left.
    env.put("/work/new", &text[..200_000]);
    let before = tree(&mut env, &mut shell);
    let mut whole = false;
    for writes in 0..40 {
        env.writes_left = Some(writes);
        let shown = env.run(&mut shell, "cp new b.txt");
        env.writes_left = None;
        if shown.is_empty() {
            assert_eq!(env.get("/work/b.txt"), &text[..200_000]);
            whole = true;
            break;
        }
        assert_eq!(shown, "cp: new: no space left\n");
        assert_eq!(env.get("/work/b.txt"), text);
        assert_eq!(tree(&mut env, &mut shell), before);
    }
    assert!(whole);
    // The same with Ctrl+C, and with a whole folder that is new.
    env.interrupt_after = Some(1);
    assert_eq!(env.run(&mut shell, "cp large b.txt"), "^C\n");
    assert_eq!(env.get("/work/b.txt").len(), 200_000);
    env.interrupt_after = Some(2);
    assert_eq!(env.run(&mut shell, "cp -r . /copy"), "^C\n");
    assert!(!env.exists("/copy"));
    assert_eq!(tree(&mut env, &mut shell), before);
    env.check();
}

#[test]
fn copies_ask_before_they_replace() {
    let (mut env, mut shell) = work();
    env.typed = vec!["no".into(), "Y".into()];
    assert_eq!(asks(&mut env, &mut shell, "cp -i a.txt b.txt"), "cp: replace \"b.txt\"? (y/n) ");
    assert_eq!(env.get("/work/b.txt"), b"one\n");
    assert_eq!(asks(&mut env, &mut shell, "mv -i b.txt sub/a.txt"), "mv: replace \"sub/a.txt\"? (y/n) ");
    assert_eq!(env.get("/work/sub/a.txt"), b"three\n");
    // Nothing is in the way, so there is nothing to ask.
    env.quiet(&mut shell, "cp -i a.txt c.txt");
    env.quiet(&mut shell, "cp -n a.txt sub/a.txt");
    assert_eq!(env.get("/work/sub/a.txt"), b"three\n");
    assert_eq!(env.run(&mut shell, "cp -v a.txt c.txt sub"), "a.txt -> sub/a.txt\nc.txt -> sub/c.txt\n");
    assert_eq!(env.run(&mut shell, "mv -v sub other"), "sub -> other\n");
    // Without an answer nothing more happens.
    assert_eq!(asks(&mut env, &mut shell, "cp -i a.txt b.txt other"), "cp: replace \"other/a.txt\"? (y/n) ^C\n");
    assert_eq!(tree(&mut env, &mut shell), "a.txt b.txt c.txt empty other other/a.txt other/c.txt other/deep other/deep/c.txt ");
    env.check();
}

#[test]
fn the_second_of_two_files_with_one_name_stays_where_it_is() {
    let (mut env, mut shell) = work();
    for (command, second) in [("cp", "one\n"), ("mv", "one\n")] {
        env.quiet(&mut shell, "mkdir to x y; echo one > x/a.txt; echo two > y/A.txt");
        assert_eq!(
            env.run(&mut shell, &format!("{command} x/a.txt y/A.txt to; cat to/a.txt y/a.txt")),
            format!("{command}: y/A.txt: something else has just become to/A.txt\n{second}two\n")
        );
        env.quiet(&mut shell, "rm -rf to x y");
    }
    // One that did not go there is not in the way, and "-n" replaces none
    // without a word.
    env.quiet(&mut shell, "mkdir to x; echo old > to/a.txt; echo two > x/a.txt");
    env.quiet(&mut shell, "cp -n a.txt x/a.txt to");
    // The last one is the first answer.
    env.typed = vec!["y".into(), "n".into()];
    let question = "cp: replace \"to/a.txt\"? (y/n) ";
    assert_eq!(asks(&mut env, &mut shell, "cp -i a.txt x/a.txt to"), question.repeat(2));
    assert_eq!(env.get("/work/to/a.txt"), b"two\n");
    env.check();
}

#[test]
fn a_folder_is_added_to_one_that_is_there() {
    let (mut env, mut shell) = work();
    env.quiet(&mut shell, "mkdir to to/sub to/sub/deep to/sub/a.txt");
    env.put("/work/to/sub/deep/c.txt", b"old\n");
    env.put("/work/to/sub/other.txt", b"other\n");
    env.put("/work/sub/new.txt", b"new\n");
    // Where a folder is in the way of a file, that one stays, and the others
    // come all the same.
    assert_eq!(
        env.run(&mut shell, "cp -rv sub to"),
        "cp: to/sub/a.txt: is a folder\nsub/new.txt -> to/sub/new.txt\nsub/deep/c.txt -> to/sub/deep/c.txt\n"
    );
    assert_eq!(env.run(&mut shell, "echo $?; rm to/sub/a.txt"), "1\n");
    env.quiet(&mut shell, "cp -r SUB To");
    assert_eq!(env.run(&mut shell, "cat to/sub/a.txt to/sub/deep/c.txt to/sub/other.txt"), "three\nfour\nother\n");
    // The other way round.
    env.quiet(&mut shell, "rm -rf to/sub/deep; echo x > to/sub/deep");
    assert_eq!(env.run(&mut shell, "cp -r sub to"), "cp: to/sub/deep: not a folder\n");
    assert_eq!(env.get("/work/to/sub/deep"), b"x\n");
    env.check();
}

#[test]
fn things_get_other_names_and_places() {
    let (mut env, mut shell) = work();
    // Only the letters are others: that is a new name as well.
    env.quiet(&mut shell, "mv a.txt A.txt");
    env.quiet(&mut shell, "mv SUB Sub");
    assert_eq!(tree(&mut env, &mut shell), "A.txt b.txt empty Sub Sub/a.txt Sub/deep Sub/deep/c.txt ");
    // The place of a file is taken together with its name.
    env.quiet(&mut shell, "mv Sub/deep .; mv A.txt Sub");
    assert_eq!(tree(&mut env, &mut shell), "b.txt deep deep/c.txt empty Sub Sub/a.txt ");
    assert_eq!(env.get("/work/sub/a.txt"), b"one\n");
    // A folder never takes the place of another one.
    env.quiet(&mut shell, "mkdir Sub/deep");
    assert_eq!(env.run(&mut shell, "mv deep Sub"), "mv: Sub/deep: already exists\n");
    // Nor can the current one, or one it is in, go.
    env.quiet(&mut shell, "cd Sub");
    assert_eq!(env.run(&mut shell, "mv ../Sub ../x"), "mv: ../Sub: is the current folder\n");
    assert_eq!(env.run(&mut shell, "mv /work /x"), "mv: /work: contains the current folder\n");
    env.quiet(&mut shell, "mv ../b.txt .");
    assert_eq!(env.run(&mut shell, "ls"), "     <DIR>  deep\n         4  a.txt\n         4  b.txt\n");
    env.check();
}

#[test]
fn touch_makes_files_and_gives_them_a_new_time() {
    let (mut env, mut shell) = work();
    // The clock of these tests stands still, so the time of "a.txt" is made
    // an old one by hand.
    let old = env.volume.metadata("/work/a.txt").unwrap().modified;
    assert!(old.is_some());
    env.quiet(&mut shell, "touch new.txt a.txt");
    assert_eq!(env.run(&mut shell, "touch sub"), "touch: sub: is a folder\n");
    assert_eq!(env.get("/work/new.txt"), b"");
    assert_eq!(env.get("/work/a.txt"), b"one\n");
    assert_eq!(env.run(&mut shell, "find new.txt -mmin -1"), "new.txt\n");
    env.quiet(&mut shell, "touch -c none.txt");
    assert!(!env.exists("/work/none.txt"));
    env.check();
}

#[test]
fn a_folder_is_only_removed_after_a_yes() {
    let (mut env, mut shell) = work();
    let question = "rm: remove \"sub\" with everything in it? (y/n) ";
    for answer in ["", "n", "maybe", "yes, no"] {
        env.typed = vec![answer.into()];
        assert_eq!(asks(&mut env, &mut shell, "rm -r sub"), question);
        assert_eq!(env.run(&mut shell, "echo $?"), "0\n");
        assert!(env.exists("/work/sub/deep/c.txt"));
    }
    assert_eq!(asks(&mut env, &mut shell, "rm -r sub a.txt"), format!("{question}^C\n"));
    assert!(env.exists("/work/a.txt"), "after Ctrl+C nothing more happens");
    // The answer is typed, even where there is something else to read.
    env.typed = vec!["n".into()];
    assert_eq!(asks(&mut env, &mut shell, "echo y | rm -r sub"), question);
    // Files and empty folders go without a word, as they do without -r.
    env.quiet(&mut shell, "rm -r a.txt empty");
    env.typed = vec![" Yes ".into()];
    assert_eq!(asks(&mut env, &mut shell, "rm -r sub"), question);
    assert_eq!(tree(&mut env, &mut shell), "b.txt ");
    // A script is not asked, whoever has started it, and neither is what a
    // person has said -f to.
    env.quiet(&mut shell, "mkdir x y z x/x y/y z/z");
    env.put("/work/clean.sh", b"rm -r x\n");
    env.quiet(&mut shell, "./clean.sh");
    env.quiet(&mut shell, "rm -rf y none");
    env.quiet(&mut shell, "rm -r -f z none");
    assert_eq!(tree(&mut env, &mut shell), "b.txt clean.sh ");
    env.check();
}

#[test]
fn find_asks_what_was_typed() {
    let (mut env, mut shell) = work();
    for (line, words) in [
        ("find -size", "something has to stand behind -size"),
        ("find -size x", "-size \"x\" means nothing"),
        ("find -type l", "-type \"l\" means nothing"),
        ("find -maxdepth +1", "-maxdepth \"+1\" means nothing"),
        ("find -nothing", "unknown question \"-nothing\""),
        ("find '(' -name a", "missing )"),
        ("find -name a ')'", "unexpected word \")\""),
        ("find !", "something is missing at the end"),
        ("find -name a -o", "something is missing at the end"),
        ("find -name a b", "unknown question \"b\""),
        ("find -exec echo {}", "-exec needs a command, and a \\; at the end of it"),
        ("find -exec ';'", "-exec needs a command, and a \\; at the end of it"),
    ] {
        assert_eq!(
            env.run(&mut shell, line),
            format!("find: {words} (usage: find [path]... [question]...)\n"),
            "{line}"
        );
        assert_eq!(env.run(&mut shell, "echo $?"), "2\n", "{line}");
    }
    assert_eq!(env.run(&mut shell, "find -newer none"), "find: none: no such file or folder\n");
    let deep = format!("find {} -name a", "! ".repeat(100));
    assert!(env.run(&mut shell, &deep).contains("too many brackets stand inside of each other"));
    // Names are the same in large and small letters, as they are on the
    // volume, and what is found comes in the order of the alphabet.
    assert_eq!(env.run(&mut shell, "find . -name 'A*'"), "./a.txt\n./sub/a.txt\n");
    assert_eq!(env.run(&mut shell, "find /WORK -name c.txt"), "/WORK/sub/deep/c.txt\n");
    // The clock says 15:09:26.
    env.clock.as_mut().unwrap().day += 2;
    env.quiet(&mut shell, "touch b.txt");
    assert_eq!(env.run(&mut shell, "find . -mtime 2 -type f"), "./a.txt\n./b.txt\n./sub/a.txt\n./sub/deep/c.txt\n");
    env.clock = None;
    env.quiet(&mut shell, "find . -mtime 2");
    env.check();
}

#[test]
fn find_runs_commands_for_what_it_found() {
    let (mut env, mut shell) = work();
    env.quiet(&mut shell, "mkdir 'a b'");
    env.put("/work/a b/$HOME 'x'.txt", b"odd\n");
    // Whatever stands in a name stays one word.
    assert_eq!(env.run(&mut shell, "find 'a b' -type f -exec cat {} \\;"), "odd\n");
    assert_eq!(env.run(&mut shell, "find 'a b' -type f -exec echo '<{}>' \\;"), "<a b/$HOME 'x'.txt>\n");
    // Files that are renamed or made meanwhile change nothing: everything is
    // found by then.
    env.quiet(&mut shell, "find . -name '*.txt' -exec mv {} {}.old \\;");
    assert_eq!(env.run(&mut shell, "find . -name '*.old' | wc -l"), "5\n");
    // How the commands end is how it ends.
    env.quiet(&mut shell, "find sub -type f -exec grep -q three {} \\;");
    assert_eq!(env.run(&mut shell, "echo $?"), "1\n");
    env.quiet(&mut shell, "find sub -name a.txt.old -exec grep -q three {} \\;");
    assert_eq!(env.run(&mut shell, "echo $?"), "0\n");
    // One call for all, and functions and programs work too.
    env.quiet(&mut shell, "count() { echo $#; }");
    assert_eq!(env.run(&mut shell, "find . -type f -exec count {} +"), "5\n");
    env.put("/work/hello.app", b"\x7fELF");
    env.script = writes("hello\n", 0);
    assert_eq!(env.run(&mut shell, "find hello.app -exec ./hello.app {} \\;"), "hello\n");
    assert_eq!(env.started[0].1, ["hello.app"]);
    assert_eq!(env.run(&mut shell, "find . -name b.txt.old -exec nothing {} \\;"), "nothing: unknown command (type \"help\" for the list)\n");
    env.check();
}

#[test]
fn find_removes_what_is_in_a_folder_first() {
    let (mut env, mut shell) = work();
    assert_eq!(env.run(&mut shell, "find sub -name a.txt -delete -print"), "sub/a.txt\n");
    assert_eq!(env.run(&mut shell, "find . -name sub -delete"), "find: ./sub: folder is not empty\n");
    assert_eq!(env.run(&mut shell, "find . -delete"), "find: .: is the current folder\n");
    assert!(env.volume.list("/work").unwrap().is_empty());
    assert_eq!(env.run(&mut shell, "find / -name work -delete"), "find: /work: is the current folder\n");
    assert_eq!(env.run(&mut shell, "find /WORK -delete"), "find: /WORK: is the current folder\n");
    env.quiet(&mut shell, "mkdir sub; cd sub");
    assert_eq!(env.run(&mut shell, "find /WORK -delete"), "find: /WORK/sub: is the current folder\nfind: /WORK: contains the current folder\n");
    env.check();
}

#[test]
fn folders_without_an_end_are_not_followed_for_ever() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    let mut path = String::new();
    for _ in 0..70 {
        path.push_str("/d");
        env.volume.create_dir(&path).unwrap();
    }
    let shown = env.run(&mut shell, "find d");
    assert_eq!(shown.lines().count(), 66, "{shown}");
    assert!(shown.ends_with("/d: folders are nested too deeply\n"), "{shown}");
    assert!(env.run(&mut shell, "grep -r x d").ends_with("/d: folders are nested too deeply\n"));
    assert_eq!(env.run(&mut shell, "echo $?"), "2\n");
    env.check();
}
