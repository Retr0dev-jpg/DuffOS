//! `find`: files and folders by what they are.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::Timestamp;
use duffos_lang::{Plain, Word, said, t};
use duffos_net::time::Date;

use super::rm::{self, RemoveError};
use super::{Command, More, by_name, ended};
use crate::glob::{Letters, Pattern};
use crate::memory::{NO_MEMORY, Room, size_of_words};
use crate::options::{Told, count, failed, lacks_a_value, wrong};
use crate::output::{FAILED, Output};
use crate::run::{Leave, Request};
use crate::walk::{Thing, Walk};
use crate::{Shell, file_to_run};

pub(super) const FIND: Command = Command {
    name: "find",
    arguments: t!("[path]... [question]..."),
    summary: t!("find files and folders: find /docs -name '*.txt'"),
    more: &[
        More::Option(t!("-name <pattern>"), t!("the name fits: *.txt, in any letters, large or small")),
        More::Option(t!("-path <pattern>"), t!("the whole path fits, as it is printed")),
        More::Option("-type f, -type d", t!("it is a file, a folder")),
        More::Option(
            t!("-size <n>"),
            t!("it is so large: 10k, 2M, 100c for bytes; +10k is larger than that and -10k is smaller"),
        ),
        More::Option("-empty", t!("there is nothing in it")),
        More::Option(t!("-newer <file>"), t!("it was changed later than this one")),
        More::Option(
            t!("-mtime, -mmin <n>"),
            t!("it was changed so many days or minutes ago; -5 is less, +5 is more"),
        ),
        More::Option(t!("-maxdepth, -mindepth <n>"), t!("go no deeper than this, begin so deep")),
        More::Option("-prune", t!("yes, and what is in this folder is left out")),
        More::Option("! a, a -o b, ( a )", t!("not, or, brackets; without a word between two, both have to be true")),
        More::Text(t!("What is done with what was found, where nothing is printed otherwise:")),
        More::Option("-print", t!("print the path")),
        More::Option("-delete", t!("delete it for good")),
        More::Option(
            t!("-exec <command> {} \\;"),
            t!("run a command for it, {} is the path; that it ends well is the answer, so -exec grep -q a {} \\; \
                -print prints the files with an a in them. With + for \\; there is one command for all, when all \
                are found"),
        ),
    ],
    run: |shell, arguments, output| ended(find(shell, arguments, output)),
};

/// The most brackets and `!` that can stand inside of each other.
const MAX_DEPTH: usize = 32;
/// So many bytes of paths a program gets at once: the system hands over no
/// more than 8 KiB, and the other words of the command have to fit as well.
const MAX_PATHS: usize = 6 * 1024;

/// How something is compared with a number.
#[derive(Clone, Copy)]
enum Than {
    Less(u64),
    Same(u64),
    More(u64),
}

impl Than {
    /// Reads a number with a `+` or a `-` in front of it, or without.
    fn read(text: &str, number: impl Fn(&str) -> Option<u64>) -> Option<Self> {
        match text.as_bytes().first()? {
            b'+' => number(&text[1..]).map(Than::More),
            b'-' => number(&text[1..]).map(Than::Less),
            _ => number(text).map(Than::Same),
        }
    }

    fn holds(self, number: u64) -> bool {
        match self {
            Than::Less(than) => number < than,
            Than::Same(than) => number == than,
            Than::More(than) => number > than,
        }
    }
}

/// A question about something that was found, or something to do with it,
/// which is a question as well: whether it has worked.
enum Question {
    Name(Pattern),
    Path(Pattern),
    Folder(bool),
    /// The size is counted in units of so many bytes, and a part of one is
    /// a whole one.
    Size { than: Than, unit: u64 },
    Empty,
    Newer(Option<Timestamp>),
    /// So long ago it was changed. A day counts when it is over, and a
    /// minute that has begun counts as well unless it is to be less.
    Days(Than),
    Minutes(Than),
    Prune,
    Print,
    Delete,
    /// Runs a command: its number in [`Search::commands`].
    Run(usize),
    Not(Box<Question>),
    Both(Vec<Question>),
    Either(Vec<Question>),
}

/// The command behind one `-exec`.
struct ForEach {
    words: Vec<String>,
    /// There is only one for all paths, which come at its end.
    once: bool,
    /// The paths it has not run for yet.
    paths: Vec<String>,
    room: Room,
    /// The most bytes of them that are handed over at once, and how many
    /// there are.
    most: usize,
    bytes: usize,
}

/// Reads the questions.
struct Reader<'a, 'o> {
    words: &'a [String],
    shell: &'a Shell,
    output: &'a mut Output<'o>,
    depth: usize,
    /// Something is done with what is found, so it is not printed as well.
    does_something: bool,
    limits: Limits,
    commands: Vec<ForEach>,
}

impl Reader<'_, '_> {
    fn take(&mut self, words: &[&str]) -> bool {
        let there = self.words.first().is_some_and(|word| words.contains(&word.as_str()));
        if there {
            self.words = &self.words[1..];
        }
        there
    }

    fn either(&mut self) -> Result<Question, Told> {
        let mut questions = alloc::vec![self.both()?];
        while self.take(&["-o", "-or"]) {
            questions.push(self.both()?);
        }
        Ok(Question::Either(questions))
    }

    fn both(&mut self) -> Result<Question, Told> {
        let mut questions = alloc::vec![self.one()?];
        while !matches!(self.words.first().map(String::as_str), None | Some("-o" | "-or" | ")")) {
            self.take(&["-a", "-and"]);
            questions.push(self.one()?);
        }
        Ok(Question::Both(questions))
    }

    fn one(&mut self) -> Result<Question, Told> {
        if self.depth == MAX_DEPTH {
            return Err(wrong(self.output, &Word(t!("too many brackets stand inside of each other"))));
        }
        self.depth += 1;
        let question = self.one_question();
        self.depth -= 1;
        question
    }

    fn one_question(&mut self) -> Result<Question, Told> {
        if self.take(&["!", "-not"]) {
            return Ok(Question::Not(Box::new(self.one()?)));
        }
        if self.take(&["("]) {
            let question = self.either()?;
            return if self.take(&[")"]) { Ok(question) } else { Err(wrong(self.output, &Word(t!("missing )")))) };
        }
        let [word, rest @ ..] = self.words else {
            return Err(wrong(self.output, &Word(t!("something is missing at the end"))));
        };
        self.words = rest;
        Ok(match word.as_str() {
            "-empty" => Question::Empty,
            "-prune" => Question::Prune,
            "-print" => {
                self.does_something = true;
                Question::Print
            }
            "-delete" => {
                self.does_something = true;
                self.limits.folders_last = true;
                Question::Delete
            }
            "-exec" => {
                self.does_something = true;
                self.command()?
            }
            "-depth" => {
                self.limits.folders_last = true;
                Question::Both(Vec::new())
            }
            "-name" | "-iname" | "-path" | "-ipath" | "-type" | "-size" | "-newer" | "-mtime" | "-mmin" | "-maxdepth"
            | "-mindepth" => {
                let [value, rest @ ..] = self.words else {
                    return Err(lacks_a_value(self.output, word));
                };
                self.words = rest;
                match self.with_value(word, value)? {
                    Some(question) => question,
                    None => return Err(wrong(self.output, &said!("{word} \"{value}\" means nothing", word = Plain(word), value = Plain(value)))),
                }
            }
            word => return Err(wrong(self.output, &said!("unknown question \"{word}\"", word = Plain(word)))),
        })
    }

    /// A question that something belongs to. `None` if that is no answer to
    /// it.
    fn with_value(&mut self, word: &str, value: &str) -> Result<Option<Question>, Told> {
        let number = |text: &str| text.parse().ok().filter(|_| text.bytes().all(|byte| byte.is_ascii_digit()));
        Ok(match word {
            "-name" | "-iname" | "-path" | "-ipath" => {
                let pattern = Pattern::new(value, Letters::Any).map_err(|error| failed(self.output, word, &error))?;
                Some(if word.ends_with("name") { Question::Name(pattern) } else { Question::Path(pattern) })
            }
            "-type" => match value {
                "f" => Some(Question::Folder(false)),
                "d" => Some(Question::Folder(true)),
                _ => None,
            },
            "-size" => {
                // Without a letter it is counted in blocks, as ever.
                let (digits, unit) = match value.as_bytes().last() {
                    Some(b'c') => (&value[..value.len() - 1], 1),
                    Some(b'k' | b'K' | b'm' | b'M' | b'g' | b'G') => {
                        let (digits, unit) = value.split_at(value.len() - 1);
                        (digits, count(&format!("1{unit}")).unwrap_or(1))
                    }
                    _ => (value, 512),
                };
                Than::read(digits, number).map(|than| Question::Size { than, unit })
            }
            "-newer" => {
                let entry = self.shell.resolve(value).and_then(|path| self.output.env().metadata(&path));
                let entry = entry.map_err(|error| failed(self.output, value, &error))?;
                Some(Question::Newer(entry.modified))
            }
            "-mtime" => Than::read(value, number).map(Question::Days),
            "-mmin" => Than::read(value, number).map(Question::Minutes),
            _ => {
                let depth = number(value).map(|depth| usize::try_from(depth).unwrap_or(usize::MAX));
                depth.map(|depth| {
                    let limit = if word == "-maxdepth" { &mut self.limits.most_depth } else { &mut self.limits.least_depth };
                    *limit = depth;
                    Question::Both(Vec::new())
                })
            }
        })
    }

    /// Reads a command up to the `;` or the `+` that ends it.
    fn command(&mut self) -> Result<Question, Told> {
        let end = self.words.iter().enumerate().position(|(index, word)| {
            word == ";" || word == "+" && index > 0 && self.words[index - 1] == "{}"
        });
        let Some(end) = end.filter(|&end| end > 0) else {
            return Err(wrong(self.output, &Word(t!("-exec needs a command, and a \\; at the end of it"))));
        };
        let once = self.words[end] == "+";
        let words = self.words[..if once { end - 1 } else { end }].to_vec();
        self.words = &self.words[end + 1..];
        let is_program = !self.shell.functions.contains_key(&words[0])
            && by_name(&words[0]).is_none()
            && file_to_run(self.shell, &words[0], self.output.env()).is_some();
        self.commands.push(ForEach {
            words,
            once,
            paths: Vec::new(),
            room: self.shell.memory.hold(0),
            most: if is_program { MAX_PATHS } else { usize::MAX },
            bytes: 0,
        });
        Ok(Question::Run(self.commands.len() - 1))
    }
}

/// The seconds from 1970 to when something was changed.
fn seconds(time: Timestamp) -> Option<i64> {
    let date = Date {
        year: time.year,
        month: time.month,
        day: time.day,
        hour: time.hour,
        minute: time.minute,
        second: time.second,
    };
    date.to_seconds()
}

/// What is known on the way, and what is collected.
struct Search<'a> {
    shell: &'a Shell,
    now: Option<i64>,
    commands: Vec<ForEach>,
    /// What is in the folder that is looked at is of no interest.
    prune: bool,
    /// A command has said that nothing else is to run.
    leave: Option<Leave>,
}

impl Search<'_> {
    fn answer(&mut self, question: &Question, thing: &Thing, output: &mut Output<'_>) -> Result<bool, Told> {
        let entry = &thing.entry;
        Ok(match question {
            Question::Name(pattern) => {
                let shown = thing.shown();
                let name = shown.trim_end_matches('/');
                pattern.matches(name.rsplit('/').next().filter(|name| !name.is_empty()).unwrap_or("/"))
            }
            Question::Path(pattern) => pattern.matches(&thing.shown()),
            Question::Folder(wanted) => entry.is_dir == *wanted,
            Question::Size { than, unit } => than.holds(entry.size.div_ceil(*unit)),
            Question::Empty if entry.is_dir => match output.env().list(&thing.path()) {
                Ok(inside) => inside.is_empty(),
                Err(error) => {
                    output.error(&thing.shown(), &error);
                    false
                }
            },
            Question::Empty => entry.size == 0,
            Question::Newer(than) => entry.modified > *than,
            Question::Days(than) => self.age(thing).is_some_and(|age| than.holds(age / (24 * 60 * 60))),
            Question::Minutes(than) => self.age(thing).is_some_and(|age| {
                than.holds(age / 60 + u64::from(!matches!(than, Than::Less(_))))
            }),
            Question::Prune => {
                self.prune = true;
                true
            }
            Question::Print => {
                output.text(&format!("{}\n", thing.shown()));
                true
            }
            Question::Delete => {
                let path = thing.path();
                let deleted = match rm::must_stay(self.shell, &path) {
                    Some(why) => Err(why),
                    None => output.env().remove(&path).map_err(RemoveError::from),
                };
                if let Err(error) = &deleted {
                    output.error(&thing.shown(), &error);
                }
                deleted.is_ok()
            }
            Question::Run(index) => self.run(*index, thing.shown(), output)?,
            Question::Not(question) => !self.answer(question, thing, output)?,
            Question::Both(questions) => {
                for question in questions {
                    if !self.answer(question, thing, output)? {
                        return Ok(false);
                    }
                }
                true
            }
            Question::Either(questions) => {
                for question in questions {
                    if self.answer(question, thing, output)? {
                        return Ok(true);
                    }
                }
                false
            }
        })
    }

    /// How many seconds ago something was changed, as far as that is known.
    fn age(&self, thing: &Thing) -> Option<u64> {
        Some(u64::try_from(self.now? - seconds(thing.entry.modified?)?).unwrap_or(0))
    }

    /// Runs a command for something that was found, or keeps the path for
    /// the one that is there for all. Whether it has ended well, as far as
    /// that is known.
    fn run(&mut self, index: usize, shown: String, output: &mut Output<'_>) -> Result<bool, Told> {
        let command = &mut self.commands[index];
        if !command.once {
            let words: Vec<_> = command.words.iter().map(|word| word.replace("{}", &shown)).collect();
            return Ok(self.start(&words, output)? == 0);
        }
        if command.bytes + shown.len() >= command.most {
            self.run_for_all(index, output)?;
        }
        let command = &mut self.commands[index];
        // One more for the end of the word.
        command.bytes += shown.len() + 1;
        if !command.room.take(size_of_words(core::slice::from_ref(&shown))) {
            output.failure(&NO_MEMORY);
            return Err(Told);
        }
        command.paths.push(shown);
        Ok(true)
    }

    /// Runs a command for the paths that were kept for it.
    fn run_for_all(&mut self, index: usize, output: &mut Output<'_>) -> Result<(), Told> {
        let command = &mut self.commands[index];
        if command.paths.is_empty() {
            return Ok(());
        }
        let mut words = command.words.clone();
        words.append(&mut command.paths);
        command.room = self.shell.memory.hold(0);
        command.bytes = 0;
        // Nobody can ask for the answer, so it is how the search ends.
        if self.start(&words, output)? != 0 {
            output.set_status(FAILED);
        }
        Ok(())
    }

    fn start(&mut self, words: &[String], output: &mut Output<'_>) -> Result<i32, Told> {
        output.run(self.shell, words).map_err(|leave| {
            self.leave = Some(leave);
            Told
        })
    }

    /// Goes through everything at these paths, and in them.
    fn all(&mut self, paths: &[String], question: &Question, limits: &Limits, output: &mut Output<'_>) -> Result<(), Told> {
        for path in paths {
            let mut walk = match Walk::new(self.shell, Some(path), limits.folders_last, output) {
                Ok(walk) => walk,
                Err(error) => {
                    output.error(path, &error);
                    continue;
                }
            };
            walk.most_depth = limits.most_depth;
            while let Some(thing) = walk.next(output) {
                self.prune = false;
                if thing.depth >= limits.least_depth {
                    self.answer(question, &thing, output)?;
                }
                if self.prune {
                    walk.skip();
                }
            }
        }
        for index in 0..self.commands.len() {
            if output.stopped() {
                break;
            }
            self.run_for_all(index, output)?;
        }
        Ok(())
    }
}

/// How the search goes through a folder.
struct Limits {
    folders_last: bool,
    least_depth: usize,
    most_depth: usize,
}

fn find(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    if matches!(arguments, [only] if only == "--help") {
        output.help();
        return Ok(());
    }
    // The paths come first.
    let begins_a_question =
        |word: &String| word.len() > 1 && word.starts_with('-') || matches!(word.as_str(), "(" | ")" | "!");
    let paths = arguments.iter().position(begins_a_question).unwrap_or(arguments.len());
    let (paths, words) = arguments.split_at(paths);
    let mut reader = Reader {
        words,
        shell,
        output: &mut *output,
        depth: 0,
        does_something: false,
        limits: Limits {
            folders_last: false,
            least_depth: 0,
            most_depth: usize::MAX,
        },
        commands: Vec::new(),
    };
    let mut question = if words.is_empty() { Question::Both(Vec::new()) } else { reader.either()? };
    if let Some(extra) = reader.words.first() {
        return Err(wrong(reader.output, &said!("unexpected word \"{word}\"", word = Plain(extra))));
    }
    if !reader.does_something {
        question = Question::Both(alloc::vec![question, Question::Print]);
    }
    let limits = reader.limits;
    let mut search = Search {
        shell,
        commands: reader.commands,
        now: output.env().clock().and_then(seconds),
        prune: false,
        leave: None,
    };
    let here = [String::from(".")];
    let result = search.all(if paths.is_empty() { &here } else { paths }, &question, &limits, output);
    if let Some(leave) = search.leave {
        shell.request = Some(Request::Leave(leave));
    }
    result
}
