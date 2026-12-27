//! The commands for files and text, held against the programs of the same
//! name that GNU makes.

use std::path::PathBuf;

use duffos_fs::{FileSystem, Timestamp, WriteMode};
use duffos_pack::install::Installed;
use duffos_shell::{Outcome, Shell};

use crate::cases::{answer_of, cases, dash, hold_against_dash};
use crate::common::{TestEnv, writes};
use crate::counting::most_during;

/// Scripts with what they write and the number they end with.
const CASES: &str = include_str!("../tools.txt");

/// What stands in the folder every script begins in. A folder ends in a /.
fn files() -> Vec<(&'static str, Vec<u8>)> {
    let texts: [(&str, &[u8]); 20] = [
        (
            "words.txt",
            b"pear\napple\nbanana\nApple\ncherry\napple\napple\nfig\nPear\norange\nmango\nan\nbanana\nAPPLE\n",
        ),
        ("noend.txt", b"first line\nan end\nno end"),
        ("empty.txt", b""),
        ("numbers.txt", b"10\n9\n2\n33\n-5\n2.5\n2.25\n0\n007\n10\n1000\n-50\n"),
        (
            "table.txt",
            b"bee   red 10\nant blue 9\ncat  red 10\ndog green 100\nant red 2\nfox blue 33\n",
        ),
        ("colons.txt", b"root:x:0:Root\nbee:x:100:Bee B\nant:X:20:\nyak:y:3:Yak\nant:a:100:Ant\n"),
        ("blanks.txt", b"  b\na\n\n\t c\n d\n\nb\n   a\n"),
        ("latin.txt", b"caf\xe9 one\ngr\xfcn two\n\xff\xfe\nplain\n"),
        ("utf8.txt", "gr\u{fc}n\nGR\u{dc}N\ncaf\u{e9}\n\u{65e5}\u{672c}\u{8a9e} text\n".as_bytes()),
        ("win.txt", b"one\r\ntwo\r\n"),
        ("dots.txt", b"a.b\naxb\na..b\nab\n"),
        ("brackets.txt", b"a\n]\n[a]\na{\n*a\n^\na^b\na$b\n\\\na(\na{x}\n*\n"),
        ("text.txt", b"the cat sat\nconcatenate\ncat\nmy cats  too\ntomcat\nmail eve@example.org now\n"),
        ("dashes.txt", b"-x\nx\n--\n"),
        ("sub/a.txt", b"one\ntwo\n"),
        ("sub/deep/b.txt", b"three\none\n"),
        ("sub/deep/a.txt", b"other\n"),
        ("sub/nothing", b""),
        ("sub/deep/empty/", b""),
        ("long.txt", b""),
    ];
    let mut files: Vec<_> = texts.into_iter().map(|(name, text)| (name, text.to_vec())).collect();
    // One line of this many letters, and one without an end.
    files.last_mut().unwrap().1 = ["x".repeat(100_000), "y".repeat(50_000)].join("\n").into();
    let lines = (0..10_000).map(|line| format!("{line:05} line {}\n", line * 7919 % 1000));
    files.push(("big.txt", lines.collect::<String>().into()));
    files
}

/// Lets a script run in a new folder with the files, and returns what it
/// writes, the number it ends with, and what it complains about.
fn run(env: &mut TestEnv, script: &str) -> (Vec<u8>, String, String) {
    let mut shell = Shell::new();
    env.quiet(&mut shell, "mkdir w w/sub w/sub/deep w/sub/deep/empty");
    for (name, text) in files().iter().filter(|(name, _)| !name.ends_with('/')) {
        env.put(&format!("/w/{name}"), text);
    }
    env.put("/case.sh", script.as_bytes());
    env.quiet(&mut shell, "cd w");
    env.quiet(&mut shell, "../case.sh > /output 2> /errors");
    let status = env.run(&mut shell, "echo $?");
    let errors = String::from_utf8_lossy(&env.get("/errors")).into_owned();
    env.quiet(&mut Shell::new(), "rm -rf w");
    (env.get("/output"), status.trim_end().into(), errors)
}

#[test]
fn the_commands_do_what_those_of_gnu_do() {
    let mut wrong = 0;
    let mut env = TestEnv::new();
    let cases = cases(CASES);
    assert!(cases.len() >= 530, "{} cases", cases.len());
    for case in cases {
        let (output, status, errors) = run(&mut env, &case.script);
        let output = String::from_utf8_lossy(&output);
        if output != case.output || status != case.status.to_string() {
            wrong += 1;
            println!(
                "{}--- is {output:?}, {status}\n--- not {:?}, {}\n--- errors: {errors}",
                case.script, case.output, case.status,
            );
        }
    }
    assert_eq!(wrong, 0);
    env.check();
}

/// Whether the programs of GNU are here. Where they are not, what they do
/// has been seen elsewhere.
fn gnu_is_here() -> bool {
    let is_gnu = |program| answer_of(program, "--version").is_some_and(|answer| answer.contains("GNU"));
    let is_here = answer_of("dash", "-c").is_some() && ["sort", "grep", "find"].into_iter().all(is_gnu);
    if !is_here {
        println!("there are no programs of GNU here");
    }
    is_here
}

fn folder(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("duffos-{name}-{}", std::process::id()))
}

/// The file is right only if the programs of GNU agree with it.
#[test]
fn the_programs_of_gnu_agree() {
    if !gnu_is_here() {
        return;
    }
    let files = files();
    let files: Vec<_> = files.iter().map(|(name, text)| (*name, text.as_slice())).collect();
    for case in cases(CASES) {
        hold_against_dash(&case, &files, &folder("tools"));
    }
}

/// Numbers that look like chance, and are the same ones every time.
struct Chance(u64);

impl Chance {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % limit
    }

    fn one_of<'a>(&mut self, all: &[&'a str]) -> &'a str {
        all[self.below(all.len())]
    }

    /// Up to `most` of these, one behind the other.
    fn some_of(&mut self, all: &[&str], most: usize) -> String {
        let count = self.below(most + 1);
        (0..count).map(|_| self.one_of(all)).collect()
    }

    fn text(&mut self, pieces: &[&str]) -> Vec<u8> {
        let lines = self.below(12);
        let mut text: String = (0..lines).map(|_| self.some_of(pieces, 7) + "\n").collect();
        if self.below(3) == 0 {
            text.push_str(&self.some_of(pieces, 7));
        }
        text.into()
    }

    /// A pattern for `grep`. What repeats something has something in front of
    /// it, which not even the two parts of the `grep` of GNU agree about
    /// otherwise.
    fn pattern(&mut self, extended: bool, most: usize) -> String {
        const SIGNS: [&str; 17] =
            ["a", "a", "b", "b", "c", "A", "\u{e9}", ".", "[ab]", "[^a]", "[a-c]", "[[:upper:]]", "\\w", "\\W", " ", "\\.", "ab"];
        const PLACES: [&str; 6] = ["^", "$", "\\b", "\\<", "\\>", "\\B"];
        const OTHERS: [&str; 5] = ["*", "+", "?", "{2}", "{"];
        const TIMES: [&str; 7] = ["*", "*", "+", "?", "{2}", "{,1}", "{1,}"];
        let mut pattern = String::new();
        let mut repeats = false;
        for _ in 0..self.below(most + 1) {
            match self.below(20) {
                0 => pattern += self.one_of(&PLACES),
                1 => pattern += if extended { "|" } else { "\\|" },
                // With a ")" alone, which can also come of a "[]" in front of
                // it, the `grep` of GNU stumbles over -w.
                2 if extended => pattern += self.one_of(&["(", "\\(", "\\)", "\n", "]", "}", "-"]),
                2 => pattern += self.one_of(&["(", ")", "\\(", "\\)", "[]", "\n", "}", "-"]),
                3 if !extended => pattern += self.one_of(&OTHERS),
                4..=8 if repeats => {
                    let times = self.one_of(&TIMES);
                    if extended || times == "*" {
                        pattern += times;
                    } else {
                        pattern += &format!("\\{}", times.replace('}', "\\}"));
                    }
                    continue;
                }
                _ => {
                    pattern += self.one_of(&SIGNS);
                    repeats = true;
                    continue;
                }
            }
            repeats = false;
        }
        pattern
    }

    /// A call of one of the commands, without its files.
    fn call(&mut self) -> String {
        let letters = |chance: &mut Self, all: &[&str], most| {
            let letters = chance.some_of(all, most);
            if letters.is_empty() { letters } else { format!("-{letters} ") }
        };
        match self.below(9) {
            0..=3 => {
                let way = self.one_of(&["", "", "-E ", "-E ", "-F "]);
                let mut pattern = self.pattern(way == "-E ", 6);
                if way == "-E " {
                    // Two brackets that belong together are rare otherwise.
                    let inside = self.pattern(true, 4);
                    let behind = self.one_of(&["", "", "*", "+", "?", "{2}", "{1,3}"]);
                    pattern = format!("{pattern}({inside}){behind}");
                }
                let mut letters = letters(self, &["i", "v", "n", "c", "o", "w", "x", "h", "l"], 3);
                if pattern.is_empty() || letters.contains('o') {
                    // No line at all is left then, and GNU makes less of that.
                    letters = letters.replace('v', "i");
                }
                if letters.contains('x') || pattern.contains(['\n', '|', '*', '?', '{']) {
                    // GNU gives up on a word where the longest that fits is
                    // none, but nothing at all fits as well.
                    letters = letters.replace('w', "n");
                }
                let lines = self.one_of(&["", "", "", "-m 2 ", "-A 1 ", "-B 1 ", "-C 2 "]);
                format!("grep {way}{letters}{lines}-e '{pattern}'")
            }
            4 | 5 => {
                let mut call = format!("sort {}", letters(self, &["n", "r", "u", "f", "b", "s"], 3));
                for _ in 0..self.below(3) {
                    let (first, last) = (self.below(4) + 1, self.below(4) + 1);
                    let (start, end) = (self.below(3) + 1, self.below(4));
                    let how = [self.some_of(&["n", "r", "f", "b"], 2), self.some_of(&["b"], 1)];
                    call += &match self.below(4) {
                        0 => format!("-k {first} "),
                        1 => format!("-k {first}{} ", how[0]),
                        2 => format!("-k {first},{last}{} ", how[0]),
                        _ => format!("-k {first}.{start}{},{last}.{end}{} ", how[1], how[0]),
                    };
                }
                call + self.one_of(&["", "", "", "-t a", "-t ' '"])
            }
            6 => {
                let count = self.below(4);
                let what = self.one_of(&["-f ", "-s ", "-w ", ""]);
                let count = if what.is_empty() { String::new() } else { count.to_string() };
                format!("uniq {}{what}{count}", letters(self, &["c", "d", "u", "i"], 2))
            }
            7 => {
                let command = self.one_of(&["head", "tail"]);
                let sign = if command == "head" { self.one_of(&["", "-"]) } else { self.one_of(&["", "+", "-"]) };
                // For the last no lines at all GNU does not even look at files.
                format!("{command} {} {sign}{}", self.one_of(&["-n", "-c"]), self.below(30) + 1)
            }
            _ => format!("wc {}", letters(self, &["l", "w", "c", "m"], 3)),
        }
    }

    /// A call of one of the commands that have no files.
    fn small_call(&mut self) -> String {
        const NUMBERS: [&str; 14] =
            ["0", "1", "-1", "42", "-300", "7", "255", "-0", "+5", "0x1F", "010", "4096", "1234567890", "9223372036854775807"];
        match self.below(6) {
            0..=2 => {
                let mut form = String::new();
                let mut words = String::new();
                for _ in 0..self.below(3) + 1 {
                    let kind = self.one_of(&["d", "i", "u", "x", "X", "o", "s", "s", "c", "f", "f", "b"]);
                    let word = match kind {
                        "s" | "c" | "b" => self.one_of(&["a", "abc", "two words", "-n", "a\\tb"]).into(),
                        // Halves are a matter of how a number is kept.
                        "f" => format!("{}{}.{}3", self.one_of(&["", "-"]), self.below(2000), self.below(100)),
                        _ => String::from(self.one_of(&NUMBERS)),
                    };
                    let flags = self.some_of(&["-", "0", "+", " ", "#"][..if kind == "s" || kind == "c" || kind == "b" { 1 } else { 5 }], 2);
                    // A "#" only means something for these.
                    let flags = if ["x", "X", "o"].contains(&kind) { flags } else { flags.replace('#', "") };
                    let width = self.one_of(&["", "", "3", "8", "12"]);
                    let places = if kind == "c" { "" } else { self.one_of(&["", "", "", ".0", ".2", ".5", "."]) };
                    let behind = self.one_of(&["|", " ", "\\n", "\\101", "%%"]);
                    // GNU has no form for a %b.
                    form += &if kind == "b" { format!("%b{behind}") } else { format!("%{flags}{width}{places}{kind}{behind}") };
                    words += &format!(" '{word}'");
                }
                format!("printf '{form}'{words}")
            }
            3 => {
                let mut number = || {
                    let sign = self.one_of(&["", "", "-"]);
                    format!("{sign}{}{}", self.below(12), self.one_of(&["", "", "", ".5", ".25", ".10", ".0"]))
                };
                let (first, step, last) = (number(), number(), number());
                let options = self.one_of(&["", "", "-w ", "-s , ", "-w -s : "]);
                match self.below(4) {
                    0 => format!("seq {options}-- {last}"),
                    1 => format!("seq {options}-- {first} {last}"),
                    _ => format!("seq {options}-- {first} {step} {last}"),
                }
            }
            4 => {
                let path = self.some_of(&["/", "/", "//", "a", "b.c", ".", "..", " "], 5);
                let ending = self.one_of(&["", "", " .c", " c", " a"]);
                if self.below(2) == 0 { format!("dirname '{path}'") } else { format!("basename '{path}'{ending}") }
            }
            _ => String::from("date"),
        }
    }
}

#[test]
fn small_calls_by_chance_end_like_those_of_gnu() {
    if !gnu_is_here() {
        return;
    }
    // What is written behind the date stands for all of it.
    const FORM: &str = "+%Y %C %y %m %d %e %H %k %I %l %M %S %p %a %A %b %B %h %j %U %V %G %g %u %w %s %F %D %T %R %r %-d %_m %^a";
    let mut chance = Chance(0x1234_5678_9abc_def1);
    let (mut ours, mut theirs, mut calls) = (Vec::new(), Vec::new(), Vec::new());
    let mut env = TestEnv::new();
    let mut shell = Shell::new();
    for _ in 0..2_000 {
        let mut call = chance.small_call();
        let mut gnu = call.clone();
        if call == "date" {
            let time = Timestamp {
                year: 1980 + chance.below(120) as u16,
                month: 1 + chance.below(12) as u8,
                day: 1 + chance.below(28) as u8,
                hour: chance.below(24) as u8,
                minute: chance.below(60) as u8,
                second: chance.below(60) as u8,
            };
            env.clock = Some(time);
            let Timestamp { year, month, day, hour, minute, second } = time;
            call = format!("date -u '{FORM}'");
            // The clock of these tests is an hour ahead.
            gnu = format!("date -u -d '{year}-{month}-{day} {hour}:{minute}:{second} 1 hour ago' '{FORM}'");
        }
        env.quiet(&mut shell, &format!("{call} > /output 2> /errors || echo '= wrong' >> /output"));
        ours.push(String::from_utf8(env.get("/output")).unwrap());
        theirs.push(format!("/usr/bin/env {gnu} || echo '= wrong'; echo '>>>'\n"));
        calls.push(gnu);
    }
    let (gnu, _) = dash(&theirs.concat(), &[("empty", b"")], &folder("small-calls"));
    let gnu = String::from_utf8(gnu).unwrap();
    let gnu: Vec<_> = gnu.split_terminator(">>>\n").collect();
    assert_eq!(gnu.len(), calls.len());
    let mut wrong = 0;
    for ((call, ours), gnu) in calls.iter().zip(&ours).zip(gnu) {
        if ours != gnu {
            wrong += 1;
            println!("{call}\n--- is {ours:?}\n--- not {gnu:?}");
        }
    }
    assert_eq!(wrong, 0);
}

/// The one call of a hundred thousand in which GNU is wrong: in "cc-Bb1" it
/// takes the place behind the "B" for the end of a word, and does so only
/// because nothing at all would fit as well.
const WRONG_THERE: &str = r"grep -E -oi -e '|\w([[:upper:]]\>.){2}' 1.txt ";

/// Lets as many calls as wanted run here and there.
fn hold_calls_against_gnu(calls: usize, chance: &mut Chance, name: &str) {
    if !gnu_is_here() {
        return;
    }
    let mut env = TestEnv::new();
    let pieces = [
        "\u{e9}", "a", "a", "a", "b", "b", "c", "A", "B", " ", " ", "\t", "1", "2", "10", "-", ".", "0", "_", "[", "*", "\\", "^", "$", "(",
        "+", "{", "?", "|",
    ];
    let mut wrong = 0;
    for _ in 0..calls.div_ceil(100) {
        let pieces = if chance.below(2) == 0 { &pieces[..] } else { &pieces[1..] };
        let texts: Vec<_> = (0..4).map(|_| chance.text(pieces)).collect();
        let names = ["1.txt", "2.txt", "3.txt", "4.txt"];
        let files: Vec<_> = names.iter().zip(&texts).map(|(name, text)| (*name, text.as_slice())).collect();
        let calls: Vec<_> = (0..100)
            .map(|_| {
                let mut call = chance.call();
                if !texts.iter().all(|text| text.is_ascii()) {
                    // Those of GNU count bytes here, and not characters.
                    if call.starts_with("uniq") {
                        call = call.replace("-s ", "-f ").replace("-w ", "-f ");
                    } else if call.starts_with("sort") {
                        call = call.replace('.', "");
                    }
                }
                let more = !call.starts_with("uniq") && chance.below(4) == 0;
                let second = if more { chance.one_of(&names) } else { "" };
                match chance.below(3) {
                    0 => format!("cat {} | {call} {}", chance.one_of(&names), if more { format!("- {second}") } else { second.into() }),
                    _ => format!("{call} {} {second}", chance.one_of(&names)),
                }
            })
            .collect();
        let script: String = calls.iter().map(|call| format!("{call} || echo \"= $?\"\necho '>>>'\n")).collect();
        let (gnu, _) = dash(&script, &files, &folder(name));
        let mut shell = Shell::new();
        env.quiet(&mut shell, "mkdir w");
        for (name, text) in &files {
            env.put(&format!("/w/{name}"), text);
        }
        env.put("/case.sh", script.as_bytes());
        env.quiet(&mut shell, "cd w");
        env.quiet(&mut shell, "../case.sh > /output 2> /errors");
        env.quiet(&mut Shell::new(), "rm -rf w");
        let ours = env.get("/output");
        let split = |text: &[u8]| -> Vec<String> {
            String::from_utf8_lossy(text).split_inclusive(">>>\n").map(String::from).collect()
        };
        let (gnu, ours) = (split(&gnu), split(&ours));
        assert_eq!((gnu.len(), ours.len()), (100, 100));
        for ((call, gnu), ours) in calls.iter().zip(gnu).zip(ours) {
            if gnu != ours && call != WRONG_THERE {
                wrong += 1;
                println!("{call}\n--- is {ours:?}\n--- not {gnu:?}");
                for (name, text) in files.iter().filter(|(name, _)| call.contains(name)) {
                    println!("    {name}: {:?}", String::from_utf8_lossy(text));
                }
            }
        }
    }
    assert_eq!(wrong, 0);
}

#[test]
fn calls_by_chance_end_like_those_of_gnu() {
    hold_calls_against_gnu(1_500, &mut Chance(0x2545_f491_4f6c_dd1d), "calls");
}

#[test]
#[ignore = "takes minutes"]
fn a_hundred_thousand_calls_by_chance_end_like_those_of_gnu() {
    hold_calls_against_gnu(100_000, &mut Chance(0x9e37_79b9_7f4a_7c15), "many-calls");
}

impl Chance {
    /// A question for `find`.
    fn question(&mut self, depth: usize) -> String {
        let below = self.below(if depth == 0 { 7 } else { 12 });
        match below {
            0 | 1 => {
                let name = self.one_of(&["a.txt", "*.txt", "?.*", "[a-d]*", "n*", "sub", "deep", "*e*", "*"]);
                format!("{} '{name}'", self.one_of(&["-name", "-iname"]))
            }
            2 => format!("-path '{}'", self.one_of(&["*deep*", "./sub/*", "*/a*", "*.txt", "."])),
            3 => format!("-type {}", self.one_of(&["f", "d"])),
            // Folders have a size on other systems.
            4 => {
                let size = self.one_of(&["0", "1", "100c", "8c", "1k", "2k", "4", "9", "10k", "1M"]);
                format!("'(' -type f -size {}{size} ')'", self.one_of(&["", "+", "-"]))
            }
            5 => "-empty".into(),
            6 => self
                .one_of(&["-print", "-prune", "-prune", "-empty", "-exec grep -q one {} ';'", "-exec echo '<{}>' ';'", "-exec false ';'"])
                .into(),
            7 => format!("! {}", self.question(depth - 1)),
            8 => format!("'(' {} ')'", self.question(depth - 1)),
            9 => format!("{} -o {}", self.question(depth - 1), self.question(depth - 1)),
            10 => format!("{} -a {}", self.question(depth - 1), self.question(depth - 1)),
            _ => format!("{} {}", self.question(depth - 1), self.question(depth - 1)),
        }
    }
}

#[test]
fn questions_by_chance_are_answered_like_those_of_gnu() {
    if !gnu_is_here() {
        return;
    }
    let mut chance = Chance(0x0bad_cafe_0bad_cafe);
    let mut script = String::new();
    for _ in 0..1_500 {
        let limits = chance.one_of(&["", "", "", "-maxdepth 1 ", "-mindepth 1 ", "-mindepth 2 -maxdepth 2 ", "-depth ", "-maxdepth 0 "]);
        let paths = chance.one_of(&[".", "sub", "sub empty.txt", "./sub/", ". sub/deep"]);
        script += &format!("find {paths} {limits}{} | sort; echo '>>>'\n", chance.question(3));
    }
    let files = files();
    let files: Vec<_> = files.iter().map(|(name, text)| (*name, text.as_slice())).collect();
    let (gnu, _) = dash(&script, &files, &folder("questions"));
    let (ours, ..) = run(&mut TestEnv::new(), &script);
    let split = |text: Vec<u8>| -> Vec<String> {
        String::from_utf8(text).unwrap().split_terminator(">>>\n").map(String::from).collect()
    };
    let (gnu, ours) = (split(gnu), split(ours));
    assert_eq!((gnu.len(), ours.len()), (1_500, 1_500));
    let mut wrong = 0;
    for ((call, gnu), ours) in script.lines().zip(gnu).zip(ours) {
        if gnu != ours {
            wrong += 1;
            println!("{call}\n--- is {ours:?}\n--- not {gnu:?}");
        }
    }
    assert_eq!(wrong, 0);
}

impl Chance {
    /// A command that changes something in a folder.
    fn change(&mut self) -> String {
        const PATHS: [&str; 20] = [
            "a", "a", "b", "b", "one", "one", "one/a", "one/in", "one/in/c", "two", "two", "two/a", "two/one", "new", "new",
            "new/x", "two/", ".", "one/.", "one/in/",
        ];
        let from = self.one_of(&PATHS);
        let more = if self.below(5) == 0 { self.one_of(&PATHS) } else { "" };
        let to = self.one_of(&PATHS);
        // A folder that is to go into itself is copied by GNU as far as it
        // gets, and only then refused.
        let plain = |path: &str| match path.trim_end_matches(['.', '/']) {
            "" => String::new(),
            path => format!("{path}/"),
        };
        let circle = [from, more].iter().any(|from| !from.is_empty() && plain(to).starts_with(&plain(from)));
        // A thing that is named twice, or once more with what it is in, is
        // told from two things there by its number in the file system.
        let is_twice = plain(from).starts_with(&plain(more)) || plain(more).starts_with(&plain(from));
        let more = if is_twice { "" } else { more };
        match self.below(12) {
            0..=2 => format!("cp {} {from} {more} {to}", self.one_of(&["", "", "-n", "-f"])),
            3..=6 if !circle => format!("cp -r {} {from} {more} {to}", self.one_of(&["", "", "-f"])),
            7..=9 => format!("mv {} {from} {more} {to}", self.one_of(&["", "", "-f"])),
            // Without "-r" an empty folder goes here, and there it stays.
            10 if self.below(2) == 0 => format!("[ -d {from} ] || rm {} {from}", self.one_of(&["", "-f"])),
            10 => format!("rm {} {from}", self.one_of(&["-r", "-rf"])),
            11 => format!("mkdir {}", from.trim_end_matches("/.")),
            // Folders do not get another time here.
            _ => {
                let path = self.one_of(&["a", "b", "one/a", "new", "new/x"]);
                format!("[ -d {path} ] || {} {path}", self.one_of(&["touch", "touch -c"]))
            }
        }
    }
}

#[test]
fn files_go_where_gnu_puts_them() {
    if !gnu_is_here() {
        return;
    }
    let mut chance = Chance(0x5eed_5eed_5eed_5eed);
    let mut script = String::new();
    let mut calls = Vec::new();
    for _ in 0..1_000 {
        let some = chance.below(4) + 1;
        let changes: Vec<_> = (0..some).map(|_| chance.change()).collect();
        script += "mkdir w w/one w/one/in w/two; cd w\n";
        script += "echo a > a; echo b > b; echo one > one/a; echo c > one/in/c; echo two > two/a\n";
        for change in &changes {
            script += &format!("{change} && echo well\n");
        }
        script += "find . | sort; grep -r . . | sort; cd ..; rm -rf w; echo '>>>'\n";
        calls.push(changes.join("\n"));
    }
    let (gnu, _) = dash(&script, &[("empty", b"")], &folder("changes"));
    let (ours, ..) = run(&mut TestEnv::new(), &script);
    let split = |text: Vec<u8>| -> Vec<String> {
        String::from_utf8(text).unwrap().split_terminator(">>>\n").map(String::from).collect()
    };
    let (gnu, ours) = (split(gnu), split(ours));
    assert_eq!((gnu.len(), ours.len()), (1_000, 1_000));
    let mut wrong = 0;
    for ((call, gnu), ours) in calls.iter().zip(gnu).zip(ours) {
        if gnu != ours {
            wrong += 1;
            println!("{call}\n--- is {ours:?}\n--- not {gnu:?}");
        }
    }
    assert_eq!(wrong, 0);
}

/// Whatever stands behind the name of a command, it ends, and the volume is
/// as sound as before.
#[test]
fn no_call_is_too_odd() {
    const NAMES: [&str; 22] = [
        "cp", "mv", "touch", "find", "grep", "head", "tail", "sort", "uniq", "wc", "tee", "basename", "dirname", "printf",
        "seq", "date", "sleep", "which", "type", "zip", "unzip", "rm",
    ];
    const WORDS: [&str; 64] = [
        "a", "a", "a", "b", "b", "sub", "sub", "sub/a", "sub/deep", ".", "..", "/", "//", "", "-", "--", "A", "new", "none/x",
        "'*'", "'x?'", "\u{e9}", "'a b'", "'\\'", "'[a'", "'%'", "'%s %d'", "'%*.*f'", "'\\0'", "'+%Y%'", "'+%-'", "0", "1", "-1", "2",
        "99999999999999999999", "0.5", "-.5", "1k", "-r", "-R", "-f", "-i", "-n", "-v", "-c", "-a", "-k", "1.2,3n", "-t", "-u",
        "-d", "-w", "-e", "-A", "-name", "-type", "-size", "-exec", "';'", "'{}'", "'('", "')'", "'!'",
    ];
    let mut env = TestEnv::new();
    let mut chance = Chance(0x0dd0_0dd0_0dd0_0dd1);
    for round in 0..40_000 {
        let mut shell = Shell::new();
        if round % 20 == 0 {
            env.interrupt_after = None;
            env.quiet(&mut shell, "rm -rf w; mkdir w w/sub w/sub/deep");
            env.put("/w/a", b"one\ntwo\n\xff\xfe\0\nthree");
            env.put("/w/b", b"");
            env.put("/w/sub/a", &[b"x".repeat(5000), b"\n".to_vec()].concat());
        }
        env.quiet(&mut shell, "cd w");
        let words: Vec<_> = (0..chance.below(6)).map(|_| chance.one_of(&WORDS)).collect();
        let mut line = format!("{} {}", chance.one_of(&NAMES), words.join(" "));
        match chance.below(4) {
            0 => line = format!("cat a | {line}"),
            1 => line = format!("{line} | {}", chance.one_of(&NAMES)),
            _ => {}
        }
        // Some wait without an end, and some ask.
        env.interrupt_after = Some(50);
        env.typed = ["n", "y"].map(String::from).into();
        assert_eq!(shell.execute(&line, &mut env), Outcome::Continue, "{line}");
        env.screen.clear();
    }
    env.check();
}

#[test]
fn a_wrong_call_is_told_and_ends_with_two() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    for (line, words) in [
        ("head -n", "something has to stand behind -n (usage: head [-n <count>] [file]...)"),
        ("head -n x", "-n: \"x\" is no count (usage: head [-n <count>] [file]...)"),
        ("head -z", "unknown option -z (usage: head [-n <count>] [file]...)"),
        ("head", "missing file name (usage: head [-n <count>] [file]...)"),
        ("tail", "missing file name (usage: tail [-f] [-n <count>] [file]...)"),
        ("wc", "missing file name (usage: wc [-lwmc] [file]...)"),
        ("sort -k 0 x", "-k: \"0\" names no words (usage: sort [-nrufb] [-k <word>] [file]...)"),
        ("sort -k 2x x", "-k: \"2x\" names no words (usage: sort [-nrufb] [-k <word>] [file]...)"),
        ("sort -t ab x", "-t: \"ab\" is not one sign (usage: sort [-nrufb] [-k <word>] [file]...)"),
        ("uniq a b c", "unexpected argument \"c\" (usage: uniq [-cdui] [file [to]])"),
        ("grep", "missing pattern (usage: grep [-ivnrlc] <pattern> [file]...)"),
        ("grep a", "missing file name (usage: grep [-ivnrlc] <pattern> [file]...)"),
        ("grep '[a' x", "\"[\" stands alone in the pattern"),
        ("grep -E '(a' x", "\"(\" stands alone in the pattern"),
        ("grep 'a\\)' x", "\"\\)\" stands alone in the pattern"),
        ("grep '\\(a\\)\\1' x", "\"\\1\" is not known here"),
        ("grep '[b-a]' x", "a range in [ ] has its end in front of its beginning"),
        ("grep '[[:no:]]' x", "there is no [:no:]"),
        ("grep 'a\\{x\\}' x", "what stands in { } is no count"),
        ("grep 'a\\' x", "nothing stands behind the \"\\\" at the end of the pattern"),
        ("grep -E 'a{99999}' x", "the pattern is too long"),
        ("basename", "missing path (usage: basename <path> [ending])"),
        ("basename a b c", "unexpected argument \"c\" (usage: basename <path> [ending])"),
        ("seq", "missing number (usage: seq [-w] [-s <text>] [first [step]] <last>)"),
        ("seq x", "\"x\" is no number (usage: seq [-w] [-s <text>] [first [step]] <last>)"),
        ("seq 1 0 2", "the step cannot be zero (usage: seq [-w] [-s <text>] [first [step]] <last>)"),
        ("printf", "missing form (usage: printf <form> [word]...)"),
        ("printf %q a", "%q is not known here (usage: printf <form> [word]...)"),
        ("printf %99999d 1", "no word is made longer than 4096 characters (usage: printf <form> [word]...)"),
        ("printf %*d -5000 1", "no word is made longer than 4096 characters (usage: printf <form> [word]...)"),
        ("sleep", "missing time (usage: sleep <seconds>)"),
        ("sleep x", "\"x\" is no time (usage: sleep <seconds>)"),
        ("sleep -1", "unknown option -1 (usage: sleep <seconds>)"),
        ("date x", "\"x\" is no form: one begins with a \"+\" (usage: date [-u] [-r <file>] [+<form>])"),
        ("which", "missing name (usage: which <name>...)"),
        ("zip", "missing archive (usage: zip <archive> <path>...)"),
        ("zip a.zip", "missing path (usage: zip <archive> <path>...)"),
        ("unzip", "missing archive (usage: unzip [-l] <archive> [-d <folder>])"),
        ("unzip a b", "unexpected argument \"b\" (usage: unzip [-l] <archive> [-d <folder>])"),
    ] {
        let name = line.split(' ').next().unwrap();
        assert_eq!(env.run(&mut shell, line), format!("{name}: {words}\n"), "{line}");
        assert_eq!(env.run(&mut shell, "echo $?"), "2\n", "{line}");
    }
}

#[test]
fn files_of_windows_and_files_that_are_no_text() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.put("/win.txt", b"one\r\ntwo\r\n\r\n");
    env.put("/latin.txt", b"caf\xe9\ngr\xfcn\n\xff\n");
    env.put("/binary", b"\x7fELF\0\0\x01one\n\0two\n");
    // Nobody sees what stands at the end of the lines, so it is not in the
    // way of a pattern. It is still printed.
    env.quiet(&mut shell, "grep 'one$' win.txt > out");
    assert_eq!(env.get("/out"), b"one\r\n");
    assert_eq!(env.run(&mut shell, "grep -c '^$' win.txt; grep -xc two win.txt"), "1\n1\n");
    // Bytes that are no text are no characters, but they are kept.
    env.quiet(&mut shell, "sort -r latin.txt | grep -v two > out; head -c 4 latin.txt > out2; tail -n 1 latin.txt > out3");
    assert_eq!(env.get("/out"), b"\xff\ngr\xfcn\ncaf\xe9\n");
    assert_eq!(env.get("/out2"), b"caf\xe9");
    assert_eq!(env.get("/out3"), b"\xff\n");
    assert_eq!(env.run(&mut shell, "grep -c caf. latin.txt; grep -c caf latin.txt"), "0\n1\n");
    assert_eq!(env.run(&mut shell, "wc latin.txt"), " 3  3 12 latin.txt\n");
    // The terminal is no place for a program.
    assert_eq!(
        env.run(&mut shell, "grep one binary win.txt"),
        "grep: binary: it is no text, but there is what you look for\nwin.txt:one\r\n"
    );
    assert_eq!(env.run(&mut shell, "grep -c two binary; grep -l one binary"), "1\nbinary\n");
    env.check();
}

#[test]
fn what_is_added_to_a_file_is_followed() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.put("/log", b"a\nb\nc\n");
    env.later = [("/log", "g\n"), ("/log", "f\n"), ("/other", "x"), ("/log", "d\ne\n")]
        .map(|(path, text)| (path.into(), text.into(), WriteMode::Append))
        .into();
    // It begins again with a file that somebody has written anew.
    env.later[0].2 = WriteMode::Replace;
    env.interrupt_after = Some(16);
    assert_eq!(env.run(&mut shell, "tail -f -n 1 log"), "c\nd\ne\nf\ntail: log: it was written anew\ng\n^C\n");
    assert!(env.waited > 0);
    // Several, with their names where another one has something new.
    env.put("/log", b"a\n");
    env.later = [("/other", "z\n"), ("/log", "c\n"), ("/log", "b\n")]
        .map(|(path, text)| (path.into(), text.into(), WriteMode::Append))
        .into();
    env.interrupt_after = Some(24);
    assert_eq!(
        env.run(&mut shell, "tail -f log other"),
        "==> log <==\na\n\n==> other <==\nx\n==> log <==\nb\nc\n\n==> other <==\nz\n^C\n"
    );
    // It ends when nothing is left to be followed.
    env.quiet(&mut shell, "echo a > gone; gone() { rm gone; tail -f gone; }");
    assert_eq!(env.run(&mut shell, "tail -f none; echo $?"), "tail: none: no such file or folder\n1\n");
    env.check();
}

#[test]
fn time_goes_by() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.quiet(&mut shell, "sleep 1.5 2s");
    assert_eq!(env.waited, 3_500);
    env.waited = 0;
    env.quiet(&mut shell, "sleep 1m .25");
    assert_eq!(env.waited, 60_250);
    // Ctrl+C ends it, and does so at once.
    env.waited = 0;
    env.interrupt_after = Some(3);
    assert_eq!(env.run(&mut shell, "sleep 1d"), "^C\n");
    assert!(env.waited < 1_000, "{}", env.waited);

    // The clock shows 15:09:26 on 14 March 2026, and it is an hour earlier
    // where the time is counted from.
    for (line, words) in [
        ("date", "2026-03-14 15:09:26"),
        ("date -u", "2026-03-14 14:09:26"),
        ("date '+%a %A %b %B %d %e %j %V %u'", "Sat Saturday Mar March 14 14 073 11 6"),
        ("date '+%H.%M.%S %I %p %y %-d %z %s'", "15.09.26 03 PM 26 14 +0100 1773497366"),
        ("date -u '+%H %z'", "14 +0000"),
        ("date +%T%n%D", "15:09:26\n03/14/26"),
    ] {
        assert_eq!(env.run(&mut shell, line), format!("{words}\n"), "{line}");
    }
    env.put("/file", b"");
    assert_eq!(env.run(&mut shell, "date -r file '+%F %T'"), "2026-03-14 15:09:26\n");
    env.clock = None;
    assert_eq!(env.run(&mut shell, "date"), "date: the clock of the computer cannot be read\n");
}

#[test]
fn names_are_explained() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.put("/hello.app", b"\x7fELF");
    env.put("/script.sh", b"echo hello\n");
    env.quiet(&mut shell, "f() { true; }; PATH=/");
    for (line, words) in [
        ("type if", "if is a word of the language\n"),
        ("type f", "f is a function\n"),
        ("type cp", "cp is a command of the shell\n"),
        ("type hello.app", "hello.app is the program /hello.app\n"),
        ("which hello.app ./script.sh", "/hello.app\n/script.sh\n"),
    ] {
        assert_eq!(env.run(&mut shell, line), words, "{line}");
    }
    assert_eq!(env.run(&mut shell, "which nothing || echo $?"), "which: nothing: nothing is started by this name\n1\n");
    assert_eq!(env.run(&mut shell, "type nothing"), "type: nothing: nothing is started by this name\n");
}

/// What was installed is started by its id, but never in the place of a command or a function.
#[test]
fn an_installed_program_is_started_by_its_name() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    let program = |id: &str, program: &str| Installed { id: id.into(), program: program.into(), ..Installed::default() };
    env.installed = vec![program("lua", "/apps/lua/lua.app"), program("sort", "/Apps/Sort/sort.app"), program("lost", "")];
    env.quiet(&mut shell, "mkdir Apps Apps/Lua Apps/Sort Home; cd Home");
    env.put("/Apps/Lua/lua.app", b"\x7fELF");
    env.put("/Apps/Sort/sort.app", b"\x7fELF");
    env.script = writes("hello\n", 3);
    assert_eq!(env.run(&mut shell, "Lua a.lua 'b c'; echo $?"), "hello\nLua: ended with code 3\n3\n");
    assert_eq!(env.started, [("/Apps/Lua/lua.app".into(), vec!["a.lua".into(), "b c".into()])]);
    assert_eq!(env.started_in, ["/Home"]);
    assert_eq!(env.run(&mut shell, "which lua; type lua"), "/Apps/Lua/lua.app\nlua is the program /Apps/Lua/lua.app\n");
    // The command, and the function that somebody has made.
    assert_eq!(env.run(&mut shell, "echo b | sort; type sort"), "b\nsort is a command of the shell\n");
    assert_eq!(env.run(&mut shell, "lua() { echo mine; }; lua; unset -f lua"), "mine\n");
    // The registry does not say where its file is, or the file is gone.
    let unknown = "unknown command (type \"help\" for the list)\n";
    assert_eq!(env.run(&mut shell, "lost"), format!("lost: {unknown}"));
    env.quiet(&mut shell, "rm /Apps/Lua/lua.app");
    assert_eq!(env.run(&mut shell, "lua || echo $?"), "lua: no such file or folder\n127\n");
    env.installed.clear();
    assert_eq!(env.run(&mut shell, "lua || echo $?"), format!("lua: {unknown}127\n"));
    assert_eq!(env.started.len(), 1);
}

/// The script that the scenario a9-shell-commands runs on the system itself.
#[test]
fn the_script_of_the_scenario_is_right() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.quiet(&mut shell, "mkdir tmp docs samples");
    env.put("/samples/commands.sh", include_bytes!("../../../../tests/scripts/commands.sh"));
    env.put("/samples/hello.app", b"\x7fELF");
    env.put("/docs/shell.txt", include_bytes!("../../../../rootfs/docs/shell.txt"));
    let shown = env.run(&mut shell, "/samples/commands.sh");
    assert_eq!(shown, "25 are right, 0 are wrong\n");
    assert!(env.volume.list("/tmp").unwrap().is_empty());
    env.check();
}

#[test]
fn the_program_for_archives_is_started() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    let missing = "/System/Apps/archive.app: the program that does this is not on this computer\n";
    assert_eq!(env.run(&mut shell, "zip a.zip file"), format!("zip: {missing}"));
    assert_eq!(env.run(&mut shell, "echo $?; unzip a.zip"), format!("1\nunzip: {missing}"));
    env.quiet(&mut shell, "mkdir System System/Apps 'my folder'");
    env.put("/System/Apps/archive.app", b"\x7fELF");
    env.quiet(&mut shell, "zip -r 'my files.zip' 'my folder' '$x'");
    env.quiet(&mut shell, "unzip 'my files.zip'; unzip a.zip -d 'my folder'; unzip -l a.zip");
    let started: Vec<_> = env.started.iter().map(|(path, words)| format!("{path} {}", words.join("|"))).collect();
    assert_eq!(
        started,
        [
            "/System/Apps/archive.app -c|my files.zip|my folder|$x",
            "/System/Apps/archive.app -x|my files.zip|.",
            "/System/Apps/archive.app -x|a.zip|my folder",
            "/System/Apps/archive.app -l|a.zip",
        ]
    );
}

#[test]
fn ctrl_c_stops_them_all() {
    let mut env = TestEnv::new();
    let mut shell = Shell::new();
    for (name, text) in files().iter().filter(|(name, _)| !name.contains('/')) {
        env.put(&format!("/{name}"), text);
    }
    for line in [
        "sort big.txt",
        "uniq big.txt",
        "wc big.txt big.txt big.txt",
        "grep line big.txt",
        "grep -c line big.txt big.txt big.txt",
        "head -n 100000 big.txt",
        "tail -n 9000 big.txt",
        "tail -c +5 big.txt",
        "find / /",
        "grep -r nothing / /",
        // One line of 100,000 letters.
        "grep -o x long.txt",
        "grep -oE 'x(.*z)?' long.txt",
        "grep -vE '(x?){500}z' long.txt",
        "find / -exec true \\;",
        "seq 1000000",
        "cp big.txt long.txt",
        "yes=1; while true; do :; done",
        "cat big.txt | tee x y | wc",
    ] {
        env.quiet(&mut shell, "true");
        // A file of this size is copied in one piece.
        env.interrupt_after = Some(if line.starts_with("cp") { 1 } else { 3 });
        let shown = env.run(&mut shell, line);
        assert!(shown.ends_with("^C\n"), "{line}: {shown}");
        assert_eq!(env.interrupt_after, None);
        assert_eq!(env.run(&mut shell, "echo $?"), "130\n", "{line}");
    }
    env.check();
}

/// However large a file is and however long its lines, a command takes no
/// more memory than the shell may have, or says that it is not enough.
#[test]
fn large_files_do_not_take_all_memory() {
    const ENOUGH: &str = "";
    const NO_MEMORY: &str = ": this takes more memory than there is for it\n";
    let mut env = TestEnv::new();
    let mut shell = Shell::new();
    env.memory = 8 << 20;
    // Six million bytes: in one line, and in many.
    env.put("/line", &b"0123456789".repeat(600_000));
    let lines: String = (0..500_000u64).map(|number| format!("{:011}\n", number * 7919 % 500_000)).collect();
    env.put("/lines", lines.as_bytes());
    let long = |shell: &mut Shell, env: &mut TestEnv, name: &str, first: &str| {
        env.quiet(shell, &format!("{name}='{first}'; while [ ${{#{name}}} -lt 250000 ]; do {name}=${name}${name}; done"));
    };
    long(&mut shell, &mut env, "long", "a");
    long(&mut shell, &mut env, "empty", "\n");
    long(&mut shell, &mut env, "dates", "%c");
    for (line, answer) in [
        ("head -n 1 line", ENOUGH),
        ("tail -n 1 line", ENOUGH),
        ("wc line lines", ENOUGH),
        ("cp line copy", ENOUGH),
        ("tee copy < line", ENOUGH),
        ("tail -n 3 < lines", ENOUGH),
        ("grep -c 9 lines", ENOUGH),
        ("grep -B 100 00000499999 lines", ENOUGH),
        ("uniq -c lines", ENOUGH),
        ("grep 9 line", NO_MEMORY),
        ("uniq line", NO_MEMORY),
        ("sort line", NO_MEMORY),
        ("sort lines", NO_MEMORY),
        ("head -n -400000 lines", ENOUGH),
        ("head -n -400000 < lines", NO_MEMORY),
        ("tail -n 400000 < lines", NO_MEMORY),
        ("grep -B 1000000 nothing lines", NO_MEMORY),
        // What stands in the words of a command can be a million characters.
        ("grep -F \"$long\" lines", ": the pattern is too long\n"),
        ("grep -e a -e \"$empty\" lines", ": the pattern is too long\n"),
        ("grep -E \"[$long]\" lines", ": the pattern is too long\n"),
        ("find line -name \"$long\"", ENOUGH),
        ("find line -name \"$long*\"", ": the pattern is too long (more than 1024 characters)\n"),
        ("find line -name \"[$long]\"", ": the pattern is too long (more than 1024 characters)\n"),
        ("date \"+$dates\"", ENOUGH),
        ("printf \"$dates\"", ENOUGH),
        ("case x in \"$long\") echo no;; esac", ENOUGH),
    ] {
        let call = format!("{line} > out 2> errors");
        let (_, most) = most_during(|| env.quiet(&mut shell, &call));
        let errors = String::from_utf8(env.get("/errors")).unwrap();
        assert!(errors.ends_with(answer) && errors.is_empty() == answer.is_empty(), "{line}: {errors}");
        // A quarter is what the shell counts, and what grows is there twice
        // while it does.
        assert!(most < (4 << 20) + (64 << 10), "{line} took {most} bytes");
    }
    // With enough of it all of that works.
    env.memory = 256 << 20;
    env.quiet(&mut shell, "sort lines > sorted; sort -c sorted; uniq sorted copy");
    assert_eq!(env.run(&mut shell, "wc -l copy; head -n 1 sorted; grep -c 9 line"), "500000 copy\n00000000000\n1\n");
    env.check();
}

#[test]
fn calc_works_out_a_term() {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    for (term, result) in [
        ("1+2", "3"),
        ("'2 * (3 + 4)'", "14"),
        // The words are one term.
        ("2 + 3", "5"),
        ("0.1 + 0.2", "0.3"),
        ("200 + 10%", "220"),
        ("7 mod 4", "3"),
        // A term can begin with a "-", and so can what follows "-d".
        ("-3 + 5", "2"),
        ("-d 'sin(30)'", "0.5"),
        ("-d -3", "-3"),
        ("'2^0.5'", "1.414213562373095048801688724209698"),
        ("'cos(pi)'", "-1"),
        // In no language the point is anything else.
        ("1/4", "0.25"),
    ] {
        assert_eq!(env.run(&mut shell, &format!("calc {term}")), format!("{result}\n"), "{term}");
    }
    assert_eq!(env.run(&mut shell, "x=$(calc 6 / 4); echo \"<$x>\" $?"), "<1.5> 0\n");
    for (term, words) in [
        ("5 / 0", "calc: Division by zero: \"/ 0\""),
        ("'5 +'", "calc: A number is missing"),
        ("2 + apples and pears and plums", "calc: Unknown word: \"apples and pears and\""),
        ("'(1'", "calc: A bracket is missing"),
        ("''", "calc: Nothing to calculate"),
    ] {
        assert_eq!(env.run(&mut shell, &format!("calc {term}; echo $?")), format!("{words}\n1\n"), "{term}");
    }
    assert_eq!(env.run(&mut shell, "calc; echo $?"), "calc: missing term (usage: calc [-d] <term>)\n2\n");
    assert_eq!(env.run(&mut shell, "calc -d; echo $?"), "calc: missing term (usage: calc [-d] <term>)\n2\n");
    assert_eq!(env.run(&mut shell, "calc --hex 5"), "calc: unknown option --hex (usage: calc [-d] <term>)\n");
}
