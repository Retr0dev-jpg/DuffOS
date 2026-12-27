//! What the words of a command stand for: the values of variables, the
//! output of other commands, sums, and the names of files that a pattern
//! describes.
//!
//! What was not in quotes is taken apart at the blanks a value has in it, so
//! that a list of names in a variable is several words. What was in quotes
//! stays one word, whatever is in it.

use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::mem;

use duffos_fs::{Listing, path};
use duffos_lang::{self as lang, Plain, Say, t};

use crate::arith::{self, SumError};
use crate::glob::{Letters, Pattern, escape_into, makes_a_pattern};
use crate::io::{Io, Target};
use crate::lex::{How, Name, Part, Word};
use crate::memory::{Memory, Room};
use crate::output::{About, NotAll};
use crate::run::{Leave, Run};
use crate::syntax::Node;
use crate::vars::{FOLDER, MAX_TEXT};

/// The most words one command can have, and the most text in them.
const MAX_WORDS: usize = 64 * 1024;
const MAX_WORDS_TEXT: usize = 4 * MAX_TEXT;
/// What values are taken apart at, unless `IFS` says something else.
const BLANKS: &str = " \t\n";
/// What is said of a variable that is needed and not there.
const NO_VALUE: lang::Word = lang::Word(t!("it has no value"));

/// A word that is being put together.
#[derive(Default)]
struct Field {
    text: String,
    /// The same as a pattern, from the first character on that makes one
    /// of it.
    pattern: Option<String>,
}

impl Field {
    /// Adds text that stands for itself.
    fn quoted(&mut self, text: &str) {
        if let Some(pattern) = &mut self.pattern {
            escape_into(pattern, text);
        }
        self.text.push_str(text);
    }

    /// Adds text in which the signs of a pattern have their meaning.
    fn live(&mut self, text: &str) {
        if self.pattern.is_none() && makes_a_pattern(text) {
            let mut pattern = String::new();
            escape_into(&mut pattern, &self.text);
            self.pattern = Some(pattern);
        }
        if let Some(pattern) = &mut self.pattern {
            // A `\` that got here stands for itself: one that takes a
            // meaning away was seen when the word was read.
            pattern.push_str(&text.replace('\\', "\\\\"));
        }
        self.text.push_str(text);
    }

    fn into_pattern(self) -> String {
        self.pattern.unwrap_or_else(|| {
            let mut pattern = String::new();
            escape_into(&mut pattern, &self.text);
            pattern
        })
    }
}

/// The words that come out of one or more words of a command.
struct Fields {
    /// The characters at which values are taken apart. `None`: they are not,
    /// and everything becomes one word.
    apart_at: Option<String>,
    done: Vec<Field>,
    current: Option<Field>,
    /// The last word was ended by a blank. A sign other than a blank that
    /// comes now, like the comma in `a , b`, belongs to that same end.
    after_blank: bool,
    /// How much text there is in all of them.
    bytes: usize,
    room: Room,
}

impl Fields {
    fn new(apart_at: Option<String>, memory: &Memory) -> Self {
        Self {
            apart_at,
            done: Vec::new(),
            current: None,
            after_blank: false,
            bytes: 0,
            room: memory.hold(0),
        }
    }

    fn current(&mut self) -> &mut Field {
        self.after_blank = false;
        self.current.get_or_insert_default()
    }

    fn quoted(&mut self, text: &str) {
        self.bytes += text.len();
        self.current().quoted(text);
    }

    fn live(&mut self, text: &str) {
        self.bytes += text.len();
        self.current().live(text);
    }

    /// Ends the word that is being put together, if there is one.
    fn end_word(&mut self) {
        self.done.extend(self.current.take());
    }

    /// Adds a value that was not in quotes.
    fn value(&mut self, value: &str) {
        let Some(apart_at) = self.apart_at.clone() else {
            if !value.is_empty() {
                self.live(value);
            }
            return;
        };
        let mut rest = value;
        while !rest.is_empty() {
            let length = rest.find(|ch| apart_at.contains(ch)).unwrap_or(rest.len());
            if length > 0 {
                self.live(&rest[..length]);
                rest = &rest[length..];
            }
            let Some(sign) = rest.chars().next() else {
                break;
            };
            rest = &rest[sign.len_utf8()..];
            let blank = BLANKS.contains(sign);
            if self.current.is_some() {
                self.end_word();
                self.after_blank = blank;
            } else if !blank && !mem::take(&mut self.after_blank) {
                // Between two such signs is a word with nothing in it.
                self.done.push(Field::default());
            }
            if self.done.len() > MAX_WORDS {
                break;
            }
        }
    }

    fn add(&mut self, value: &str, quoted: bool) {
        if quoted { self.quoted(value) } else { self.value(value) }
    }

    fn too_much(&self) -> bool {
        let one = if self.apart_at.is_some() { MAX_WORDS_TEXT } else { MAX_TEXT };
        self.bytes > one || self.done.len() > MAX_WORDS
    }

    /// Everything as one word.
    fn whole(mut self) -> Field {
        self.end_word();
        self.done.into_iter().next().unwrap_or_default()
    }
}

/// A word with the `~` it begins with, if that stands for the folder of the
/// user: alone, or in front of a `/`.
fn begins_at_home(word: &Word) -> Option<&str> {
    match &word.parts[..] {
        [Part::Plain(text), rest @ ..] => text
            .strip_prefix('~')
            .filter(|behind| behind.starts_with('/') || behind.is_empty() && rest.is_empty()),
        _ => None,
    }
}

impl Run<'_> {
    /// The words of a command, as it gets them.
    pub fn words(&mut self, words: &[Word], io: &Io) -> Result<Vec<String>, Leave> {
        let mut result = Vec::with_capacity(words.len());
        let mut bytes = 0;
        for word in words {
            let apart_at = String::from(self.shell.variables.get("IFS").unwrap_or(BLANKS));
            let mut fields = Fields::new(Some(apart_at), &self.shell.memory);
            fields.bytes = bytes;
            self.word(word, &mut fields, io)?;
            fields.end_word();
            bytes = fields.bytes;
            for field in fields.done {
                match field.pattern {
                    Some(pattern) if !self.shell.switches.no_patterns => {
                        let before = result.len();
                        self.names(&pattern, &mut result, io)?;
                        // A pattern that matches nothing stays as it is.
                        if result.len() == before {
                            result.push(field.text);
                        }
                    }
                    _ => result.push(field.text),
                }
            }
            if result.len() > MAX_WORDS {
                return Err(self.too_long(io));
            }
        }
        Ok(result)
    }

    /// A word as one text: nothing is taken apart, and patterns are text.
    /// So are the name of a file behind `>` and the value of a variable
    /// read.
    pub fn text(&mut self, word: &Word, io: &Io) -> Result<String, Leave> {
        let mut fields = Fields::new(None, &self.shell.memory);
        self.word(word, &mut fields, io)?;
        Ok(fields.whole().text)
    }

    /// A word as a pattern for a text.
    pub fn pattern(&mut self, word: &Word, io: &Io) -> Result<Pattern, Leave> {
        let mut fields = Fields::new(None, &self.shell.memory);
        self.word(word, &mut fields, io)?;
        Pattern::new(&fields.whole().into_pattern(), Letters::Exact).map_err(|error| self.fail(io, &error))
    }

    fn too_long(&mut self, io: &Io) -> Leave {
        self.fail(io, &lang::Word(t!("the words of the command are too long")))
    }

    fn word(&mut self, word: &Word, fields: &mut Fields, io: &Io) -> Result<(), Leave> {
        let Some(behind) = begins_at_home(word) else {
            return self.parts(&word.parts, fields, false, io);
        };
        let home = String::from(self.shell.variables.get("HOME").unwrap_or("~"));
        fields.quoted(&home);
        if !behind.is_empty() {
            fields.live(behind);
        }
        self.parts(&word.parts[1..], fields, false, io)
    }

    /// Adds what the parts of a word stand for. With `of_a_value` they stand
    /// in a `${x:-...}` and are taken apart like the value they replace.
    fn parts(&mut self, parts: &[Part], fields: &mut Fields, of_a_value: bool, io: &Io) -> Result<(), Leave> {
        for part in parts {
            match part {
                Part::Plain(text) if of_a_value => fields.value(text),
                Part::Plain(text) => fields.live(text),
                Part::Quoted(text) => fields.quoted(text),
                Part::Value { of, how, quoted } => self.value(of, how, *quoted, fields, io)?,
                Part::Output { of, quoted } => {
                    let output = match of {
                        Some(commands) => self.output_of(commands, io)?,
                        None => String::new(),
                    };
                    fields.add(&output, *quoted);
                }
                Part::Sum { term, quoted } => {
                    // There can be sums in the term of a sum.
                    let term = self.deeper(io, |run| run.text(term, io))?;
                    let sum = arith::work_out(&term, Rc::make_mut(&mut self.shell.variables), self.state.stack);
                    match sum {
                        Ok(sum) => fields.add(&sum.to_string(), *quoted),
                        Err(error) => {
                            let shown: String = term.trim().chars().take(60).collect();
                            let leave = self.fail(io, &About(&shown, &error));
                            // What starts itself in a sum would go on
                            // trying, as in `deeper`.
                            return Err(if error == SumError::TooDeep { Leave::Stopped } else { leave });
                        }
                    }
                }
            }
            // The next part can have commands in it, with words of their own.
            fields.room = self.shell.memory.hold(fields.bytes);
            if fields.too_much() {
                return Err(match fields.apart_at {
                    Some(_) => self.too_long(io),
                    None => self.fail(io, &lang::Word(t!("the text is too long (more than 1 MiB)"))),
                });
            }
        }
        Ok(())
    }

    /// Adds the value of a variable, or what is to be made of it.
    fn value(&mut self, of: &Name, how: &How, quoted: bool, fields: &mut Fields, io: &Io) -> Result<(), Leave> {
        // The words inside of `${ }` can have the same in them.
        self.deeper(io, |run| run.value_there(of, how, quoted, fields, io))
    }

    fn value_there(&mut self, of: &Name, how: &How, quoted: bool, fields: &mut Fields, io: &Io) -> Result<(), Leave> {
        if let (Name::Each | Name::All, How::Plain) = (of, how) {
            self.arguments(matches!(of, Name::Each), quoted, fields);
            return Ok(());
        }
        let value = self.value_of(of);
        let _room = self.shell.memory.hold(value.as_ref().map_or(0, String::len));
        let there = |empty: bool| value.as_ref().is_some_and(|value| !empty || !value.is_empty());
        let added = |fields: &mut Fields, value: &str| fields.add(value, quoted);
        match how {
            How::Default { empty, word } if !there(*empty) => self.in_its_place(word, quoted, fields, io)?,
            How::Instead { empty, word } if there(*empty) => self.in_its_place(word, quoted, fields, io)?,
            How::Instead { .. } => added(fields, ""),
            How::Assign { empty, word } if !there(*empty) => {
                let new = self.text(word, io)?;
                let Name::Variable(name) = of else {
                    let why = lang::Word(t!("only a variable can be given a value with := and ="));
                    return Err(self.fail(io, &why));
                };
                self.set(name, new.clone(), io)?;
                added(fields, &new);
            }
            How::Complain { empty, word } if !there(*empty) => {
                let words = self.text(word, io)?;
                let words = Plain(words);
                let why: &dyn Say = if words.0.is_empty() { &NO_VALUE } else { &words };
                return Err(self.fail(io, &About(&shown(of), why)));
            }
            How::Default { .. } | How::Assign { .. } | How::Complain { .. } => {
                added(fields, value.as_deref().unwrap_or(""));
            }
            _ => {
                if value.is_none() && self.shell.switches.unset_is_an_error {
                    return Err(self.fail(io, &About(&shown(of), &NO_VALUE)));
                }
                let value = value.as_deref().unwrap_or("");
                match how {
                    How::Length => added(fields, &value.chars().count().to_string()),
                    How::Cut { end, longest, pattern } => {
                        let pattern = self.pattern(pattern, io)?;
                        added(fields, pattern.cut(value, *end, *longest));
                    }
                    _ => added(fields, value),
                }
            }
        }
        Ok(())
    }

    /// Adds the word of a `${x:-word}` or `${x:+word}`.
    fn in_its_place(&mut self, word: &Word, quoted: bool, fields: &mut Fields, io: &Io) -> Result<(), Leave> {
        // In quotes it is a word, even if nothing is in it.
        fields.add("", quoted);
        self.parts(&word.parts, fields, !quoted, io)
    }

    /// Adds `$@` or `$*`.
    fn arguments(&mut self, each: bool, quoted: bool, fields: &mut Fields) {
        let arguments = self.shell.arguments.clone();
        if quoted && !each || fields.apart_at.is_none() {
            let between = match self.shell.variables.get("IFS") {
                Some(signs) if !each => signs.chars().next().map(String::from).unwrap_or_default(),
                _ => String::from(" "),
            };
            fields.add(&arguments.words.join(&between), quoted);
            return;
        }
        for (index, argument) in arguments.words.iter().enumerate() {
            if index > 0 {
                fields.end_word();
            }
            fields.add(argument, quoted);
        }
    }

    /// The value of what stands behind a `$`, if it has one.
    fn value_of(&mut self, name: &Name) -> Option<String> {
        let shell = &self.shell;
        Some(match name {
            Name::Variable(name) => {
                let folder = (name == FOLDER).then_some(shell.cwd.as_str());
                return shell.variables.get(name).or(folder).map(String::from);
            }
            Name::Argument(0) => String::from(&*shell.name),
            Name::Argument(number) => return shell.arguments.words.get(number - 1).cloned(),
            Name::Each | Name::All => {
                if shell.arguments.words.is_empty() {
                    return None;
                }
                shell.arguments.words.join(" ")
            }
            Name::Count => shell.arguments.words.len().to_string(),
            Name::Status => shell.status.to_string(),
            Name::Program => self.env.program_number().to_string(),
            // There is none yet.
            Name::Background => return None,
            Name::Switches => shell.switches.letters(),
        })
    }

    /// What commands write, without the ends of the lines at the end.
    fn output_of(&mut self, commands: &Node, io: &Io) -> Result<String, Leave> {
        let (out, kept) = Target::kept(&self.state.kept, &self.shell.memory);
        let io = Io {
            out,
            fed: false,
            ..io.clone()
        };
        self.apart(commands, &io, false)?;
        self.state.substituted = true;
        if io.out.failed() {
            // What is not whole is nothing to go on with, and it was told.
            return Err(Leave::Failed);
        }
        let mut bytes = kept.borrow_mut().take();
        // A text cannot have zeros in it.
        bytes.retain(|&byte| byte != 0);
        let mut text = match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(error) => String::from_utf8_lossy(error.as_bytes()).into_owned(),
        };
        text.truncate(text.trim_end_matches('\n').len());
        Ok(text)
    }

    /// Adds the names of files that a pattern describes, in the order of the
    /// alphabet. Nothing if there are none.
    fn names(&mut self, pattern: &str, names: &mut Vec<String>, io: &Io) -> Result<(), Leave> {
        let first = names.len();
        // What was found so far, as it will stand in the word.
        let mut found = alloc::vec![String::new()];
        let mut pieces = pattern.split(path::SEPARATOR).peekable();
        // Whether a pattern was among the pieces: from there on, what is
        // put together may not be there.
        let mut looked_up = false;
        while let Some(piece) = pieces.next() {
            let last = pieces.peek().is_none();
            let piece = Pattern::new(piece, Letters::Any).map_err(|error| self.fail(io, &error))?;
            if let Some(fixed) = piece.fixed() {
                for name in &mut found {
                    name.push_str(fixed);
                    if !last {
                        name.push(path::SEPARATOR);
                    }
                }
                if looked_up {
                    found.retain(|name| self.is_there(name));
                }
            } else {
                looked_up = true;
                let mut deeper = Vec::new();
                for before in &found {
                    self.look_up()?;
                    self.names_in(before, &piece, last, &mut deeper, io);
                    if names.len() + deeper.len() > MAX_WORDS {
                        return Err(self.too_long(io));
                    }
                }
                found = deeper;
            }
            if found.is_empty() {
                return Ok(());
            }
        }
        names.append(&mut found);
        let small = |name: &str| name.chars().flat_map(char::to_lowercase).collect::<String>();
        names[first..].sort_by_cached_key(|name| (small(name), name.clone()));
        Ok(())
    }

    /// Adds what is in the folder `before` and fits the pattern. Unless it
    /// is the last piece of a path, only folders count.
    fn names_in(&mut self, before: &str, pattern: &Pattern, last: bool, names: &mut Vec<String>, io: &Io) {
        let folder = path::normalize(&self.shell.cwd, before);
        // A folder that cannot be read has nothing to offer. The command
        // gets the pattern, and says what is wrong with it.
        let Ok(Listing { entries, missing }) = self.env.list_readable(&folder) else {
            return;
        };
        // `cp *.jpg` would seem to have copied all of them.
        if let Some(why) = missing {
            self.tell(io, &About(&folder, &NotAll(why)));
        }
        for entry in entries {
            // Names that begin with a dot are left alone unless they are
            // asked for.
            let hidden = entry.name.starts_with('.') && !pattern.begins_with('.');
            if hidden || !(last || entry.is_dir) || !pattern.matches(&entry.name) {
                continue;
            }
            let end = if last { "" } else { "/" };
            names.push(format!("{before}{}{end}", entry.name));
        }
    }

    fn is_there(&mut self, name: &str) -> bool {
        let path = path::normalize(&self.shell.cwd, name);
        path == path::ROOT || self.env.metadata(&path).is_ok()
    }
}

/// How a name is shown in an error message.
fn shown(name: &Name) -> String {
    match name {
        Name::Variable(name) => name.clone(),
        Name::Argument(number) => number.to_string(),
        Name::Each => "@".into(),
        Name::All => "*".into(),
        Name::Count => "#".into(),
        Name::Status => "?".into(),
        Name::Program => "$".into(),
        Name::Background => "!".into(),
        Name::Switches => "-".into(),
    }
}
