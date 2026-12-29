//! The language of the shell: from text to a tree of commands.
//!
//! It is the language of POSIX shells, without some of its corners:
//!
//! * `a; b`, `a && b`, `a || b`, `! a`, `a | b`, `a &`, `( a )`, `{ a; }`;
//! * `if`, `while`, `until`, `for`, `case` and functions;
//! * `> >> < 2> 2>> 2>&1 &>` and texts behind `<<`.
//!
//! What a word can hold is in [`crate::lex`]. A text is read as a whole
//! before any of it runs: a script with a mistake in it does nothing by
//! half.

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::OnceCell;
use core::fmt;

use duffos_lang::{Plain, Say, Speaker, say};

use crate::lex::{Awaited, MoveSign, Token, Word, is_name};
use crate::memory::{Memory, NO_MEMORY, Room};
use crate::stack::{Stack, TOO_DEEP};

/// What a text was made into, with the room it takes.
#[derive(Debug, PartialEq)]
pub(crate) struct Tree {
    pub node: Node,
    pub room: Room,
}

/// A command, or what is made of several.
#[derive(Debug, PartialEq)]
pub(crate) struct Node {
    /// The line it begins in, counted from one.
    pub line: u32,
    pub kind: Kind,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Kind {
    Simple(Simple),
    /// Commands one after the other. Each says whether it runs, given how
    /// the one before it ended.
    List(Vec<(Join, Node)>),
    /// `a | b`, and `! a`: the output of each stage is the input of the
    /// next one. With `not`, an end that is good counts as a bad one, and
    /// the other way round.
    Pipe { stages: Vec<Node>, not: bool },
    /// `a &`: nobody waits for it. The text is what was written there, for the
    /// list of the jobs.
    Background { body: Box<Node>, text: Rc<str> },
    If {
        /// The conditions behind `if` and `elif`, each with what is done.
        arms: Vec<(Node, Node)>,
        other: Option<Box<Node>>,
    },
    /// `while`, or with `until` the opposite.
    Loop {
        until: bool,
        condition: Box<Node>,
        body: Box<Node>,
    },
    For {
        name: String,
        /// `None`: the arguments of the script, one after the other.
        words: Option<Vec<Word>>,
        body: Box<Node>,
    },
    Case {
        word: Word,
        arms: Vec<(Vec<Word>, Option<Node>)>,
    },
    /// `( a )`: runs in a shell of its own, which this one is copied for.
    Apart(Box<Node>),
    Function { name: String, body: Rc<Tree> },
    /// Something other than a simple command whose input or output goes
    /// somewhere else.
    Moved { body: Box<Node>, moves: Vec<Move> },
}

/// How a command of a list hangs on the one before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Join {
    /// `;`: it runs in any case.
    Then,
    /// `&&`: it runs if the one before ended well.
    And,
    /// `||`: it runs if the one before did not.
    Or,
}

/// A command with its arguments.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Simple {
    /// `name=value` in front of it. Without any words, the shell itself
    /// takes them.
    pub sets: Vec<(String, Word)>,
    pub words: Vec<Word>,
    pub moves: Vec<Move>,
}

/// Input or output that is sent somewhere else.
#[derive(Debug, PartialEq)]
pub(crate) enum Move {
    /// `<`
    From(Word),
    /// `<<`
    Here(Rc<OnceCell<Word>>),
    /// `>`, `>>`, `2>`: the stream, the file, and whether the file keeps
    /// what is in it.
    To { stream: u8, file: Word, append: bool },
    /// `&>`
    BothTo(Word),
    /// `2>&1`: the first goes where the second goes.
    SameAs { stream: u8, other: u8 },
}

impl Move {
    /// Which of the three streams it is about; `None` for both outputs.
    fn stream(&self) -> Option<u8> {
        match self {
            Move::From(_) | Move::Here(_) => Some(0),
            Move::To { stream, .. } | Move::SameAs { stream, .. } => Some(*stream),
            Move::BothTo(_) => None,
        }
    }

    /// The name of the file, or the text.
    fn word(&self) -> Option<&Word> {
        match self {
            Move::From(file) | Move::BothTo(file) | Move::To { file, .. } => Some(file),
            Move::Here(text) => text.get(),
            Move::SameAs { .. } => None,
        }
    }
}

impl Simple {
    /// Whether all its words are harmless ([`Word::is_harmless`]).
    pub fn is_harmless(&self) -> bool {
        let sets = self.sets.iter().map(|(_, value)| value);
        let moves = self.moves.iter().filter_map(Move::word);
        self.words.iter().chain(sets).chain(moves).all(Word::is_harmless)
    }
}

/// Why a text is no command, and in which line of it that was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SyntaxError {
    pub line: u32,
    pub what: What,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum What {
    /// A quote or a `${` that was opened and never closed.
    NotClosed(char),
    /// The text ends with a `\` that has nothing to take a meaning from.
    NothingFollows,
    /// No file is named behind a sign that needs one.
    NoFile(&'static str),
    /// One of the three streams is sent to two places.
    Twice(u8),
    /// A word or a sign where it means nothing.
    Unexpected(String),
    /// A line ends where something else has to come.
    LineEnds,
    /// Something was begun and has no end.
    Open {
        open: &'static str,
        line: u32,
        close: &'static str,
    },
    /// The text ends behind a sign that needs a command.
    NoCommand(&'static str),
    /// The line that ends a text behind `<<` is missing.
    NoHereEnd(String),
    /// A `${` with something in it that the shell does not know.
    NotUnderstood(String),
    /// A word that cannot be the name of a variable or a function.
    NoName(String),
    /// A function of something other than commands in brackets.
    NoBody,
    /// A number in front of `<` or `>` that names no stream.
    Stream(String),
    TooDeep,
    /// The tree would not fit into the memory there is.
    NoMemory,
    /// Something is wrong inside of a text that is over, such as the one
    /// between two `` ` ``, and no further line can help it.
    Inside(Box<What>),
}

impl Say for What {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            What::NotClosed(sign) => say!(to, "missing closing {sign}", sign = Plain(sign)),
            What::NothingFollows => say!(to, "nothing follows the final \\"),
            What::NoFile(sign) => say!(to, "missing file name after {sign}", sign = Plain(sign)),
            What::Twice(0) => say!(to, "the input can only be redirected once"),
            What::Twice(1) => say!(to, "the output can only be redirected once"),
            What::Twice(_) => say!(to, "the error messages can only be redirected once"),
            What::Unexpected(text) => say!(to, "\"{text}\" is not expected here", text = Plain(text)),
            What::LineEnds => say!(to, "the line ends too early"),
            What::Open { open, line, close } => say!(
                to,
                "\"{open}\" in line {line} has no \"{close}\"",
                open = Plain(open),
                line = Plain(line),
                close = Plain(close)
            ),
            What::NoCommand(sign) => say!(to, "a command is missing after {sign}", sign = Plain(sign)),
            What::NoHereEnd(end) => {
                say!(to, "the text after << is not ended by a line \"{end}\"", end = Plain(end))
            }
            What::NotUnderstood(text) => say!(to, "{text} is not understood", text = Plain(text)),
            What::NoName(text) => say!(to, "\"{text}\" cannot be a name", text = Plain(text)),
            What::NoBody => say!(to, "the commands of a function stand between {{ and }}"),
            What::Stream(number) => {
                say!(to, "only 0, 1 and 2 can stand in front of < and >, not {number}", number = Plain(number))
            }
            What::TooDeep => TOO_DEEP.say(to),
            What::NoMemory => NO_MEMORY.say(to),
            What::Inside(what) => what.say(to),
        }
    }
}

impl SyntaxError {
    /// Whether the text is no command *yet*: more lines could make it one,
    /// so the prompt reads on. An open quote is a mistake all the same,
    /// because one that was forgotten would swallow every line after it.
    pub fn is_unfinished(&self) -> bool {
        matches!(self.what, What::Open { .. } | What::NoCommand(_) | What::NoHereEnd(_))
    }
}

/// Reads a text, whose first line has the number `line`. `None`: there is
/// no command in it.
pub(crate) fn parse(text: &str, line: u32, stack: Stack, memory: &Memory) -> Result<Option<Tree>, SyntaxError> {
    let mut parser = Parser::new(text, line, stack, memory.hold(0));
    let node = parser.whole()?;
    Ok(node.map(|node| Tree {
        node,
        room: parser.room,
    }))
}

/// What the parts of a tree take at the most while it is made, in bytes. A
/// list of anything has room for four from the start, and while it grows it
/// is there twice.
const WORD_BYTES: usize = 400;
const SIGN_BYTES: usize = 264;
/// What a `$`, a quote or a `\` adds to a word: a part of its own, and
/// another one for what comes behind it.
pub(crate) const PART_BYTES: usize = 448;

pub(crate) struct Parser<'a> {
    pub text: &'a str,
    /// How much of the text has been read, in bytes.
    pub at: usize,
    pub line: u32,
    pub stack: Stack,
    /// What was made of the text so far takes this much.
    pub room: Room,
    /// A word or sign that was looked at and not taken yet.
    peeked: Option<Token>,
    /// Where the last word or sign began, and the line of that.
    token_at: usize,
    token_line: u32,
    /// Texts that begin in the next line.
    pub awaited: Vec<Awaited>,
}

/// The words that end a list of commands where a command could begin.
const CLOSING: [&str; 8] = ["then", "do", "done", "fi", "elif", "else", "esac", "}"];
/// The words that begin something other than a simple command.
const OPENING: [&str; 7] = ["!", "{", "if", "while", "until", "for", "case"];

/// Whether a word belongs to the language where a command could begin.
pub(crate) fn is_reserved(word: &str) -> bool {
    OPENING.contains(&word) || CLOSING.contains(&word)
}

impl<'a> Parser<'a> {
    pub fn new(text: &'a str, line: u32, stack: Stack, room: Room) -> Self {
        Self {
            text,
            at: 0,
            line,
            stack,
            room,
            peeked: None,
            token_at: 0,
            token_line: line,
            awaited: Vec::new(),
        }
    }

    /// Reads everything there is.
    pub fn whole(&mut self) -> Result<Option<Node>, SyntaxError> {
        let node = self.list()?;
        match self.next_token()? {
            Token::End => Ok(node),
            _ => Err(self.unexpected()),
        }
    }

    /// An error at the place that has been read up to.
    pub fn error(&self, what: What) -> SyntaxError {
        SyntaxError { line: self.line, what }
    }

    /// An error about the last word or sign that was read.
    pub fn unexpected(&self) -> SyntaxError {
        let text = &self.text[self.token_at..self.at];
        SyntaxError {
            line: self.token_line,
            what: if text.starts_with('\n') { What::LineEnds } else { What::Unexpected(text.into()) },
        }
    }

    /// The error about what comes next, where something else has to come:
    /// `end` if the text is over.
    fn unexpected_next(&mut self, end: What) -> SyntaxError {
        match self.peek() {
            Ok(Token::End) => self.error(end),
            Ok(_) => self.unexpected(),
            Err(error) => error,
        }
    }

    /// Reads something that stands inside of what is being read.
    pub fn deeper<T>(&mut self, read: impl FnOnce(&mut Self) -> Result<T, SyntaxError>) -> Result<T, SyntaxError> {
        if self.stack.is_full() {
            return Err(self.error(What::TooDeep));
        }
        self.charge(WORD_BYTES)?;
        read(self)
    }

    /// Counts what is about to be added to the tree.
    pub fn charge(&mut self, bytes: usize) -> Result<(), SyntaxError> {
        if self.room.take(bytes) { Ok(()) } else { Err(self.error(What::NoMemory)) }
    }

    /// Reads a text that was taken out of this one as a whole. Its first
    /// line has the number `line`.
    pub fn inside<T>(
        &mut self,
        text: &str,
        line: u32,
        read: impl FnOnce(&mut Parser<'_>) -> Result<T, SyntaxError>,
    ) -> Result<T, SyntaxError> {
        // The text itself is there as well.
        self.charge(text.len())?;
        let taken = self.room.taken();
        let mut parser = Parser::new(text, line, self.stack, self.room.split(taken));
        let result = read(&mut parser);
        self.room = parser.room;
        result.map_err(|mut error| {
            if error.is_unfinished() {
                error.what = What::Inside(Box::new(error.what));
            }
            error
        })
    }

    fn peek(&mut self) -> Result<&Token, SyntaxError> {
        if self.peeked.is_none() {
            self.skip_blanks();
            let (at, line) = (self.at, self.line);
            let token = self.read_token()?;
            let word = matches!(token, Token::Word(_));
            self.charge(if word { WORD_BYTES } else { SIGN_BYTES } + 2 * (self.at - at))?;
            // Set last: a word can have commands in it, with words of
            // their own.
            (self.token_at, self.token_line) = (at, line);
            self.peeked = Some(token);
        }
        Ok(self.peeked.as_ref().unwrap_or(&Token::End))
    }

    pub fn next_token(&mut self) -> Result<Token, SyntaxError> {
        self.peek()?;
        Ok(self.peeked.take().unwrap_or(Token::End))
    }

    /// Takes a sign if it comes next.
    fn take_sign(&mut self, sign: &Token) -> Result<bool, SyntaxError> {
        let there = self.peek()? == sign;
        if there {
            self.peeked = None;
        }
        Ok(there)
    }

    /// The word that comes next, if it is written without quotes: only
    /// such a word can be one of the language.
    fn peek_word(&mut self) -> Result<Option<&str>, SyntaxError> {
        Ok(match self.peek()? {
            Token::Word(word) => word.plain(),
            _ => None,
        })
    }

    /// Takes a word of the language if it comes next.
    fn take_word(&mut self, wanted: &str) -> Result<bool, SyntaxError> {
        let there = self.peek_word()? == Some(wanted);
        if there {
            self.peeked = None;
        }
        Ok(there)
    }

    fn skip_lines(&mut self) -> Result<(), SyntaxError> {
        while self.take_sign(&Token::Newline)? {}
        Ok(())
    }

    /// Reads commands up to something that cannot go on with them, which is
    /// left where it is. `None` if there are none.
    pub fn list(&mut self) -> Result<Option<Node>, SyntaxError> {
        self.deeper(Self::commands)
    }

    fn commands(&mut self) -> Result<Option<Node>, SyntaxError> {
        let mut list = Vec::new();
        loop {
            self.skip_lines()?;
            if self.list_ends()? {
                break;
            }
            let mut join = Join::Then;
            // Where the commands begin that a `&` behind them is about.
            let (first, at) = (list.len(), self.token_at);
            loop {
                let node = self.pipeline()?;
                list.push((join, node));
                let sign;
                (join, sign) = match self.peek()? {
                    Token::And => (Join::And, "&&"),
                    Token::Or => (Join::Or, "||"),
                    _ => break,
                };
                self.command_after(sign)?;
            }
            if self.list_ends()? {
                break;
            }
            match self.peek()? {
                Token::Semicolon | Token::Newline => self.peeked = None,
                Token::Ampersand => {
                    self.peeked = None;
                    let text = self.text[at..self.token_at].trim_end().replace('\n', " ");
                    self.charge(WORD_BYTES + text.len())?;
                    let body = one_of(list.split_off(first)).ok_or_else(|| self.unexpected())?;
                    let node = Node {
                        line: body.line,
                        kind: Kind::Background {
                            body: Box::new(body),
                            text: text.into(),
                        },
                    };
                    list.push((Join::Then, node));
                }
                _ => return Err(self.unexpected()),
            }
        }
        Ok(one_of(list))
    }

    /// Takes a sign that needs a command behind it, which may stand in a
    /// line further down.
    fn command_after(&mut self, sign: &'static str) -> Result<(), SyntaxError> {
        self.peeked = None;
        self.skip_lines()?;
        match self.peek()? {
            Token::End => Err(self.error(What::NoCommand(sign))),
            _ => Ok(()),
        }
    }

    fn list_ends(&mut self) -> Result<bool, SyntaxError> {
        Ok(match self.peek()? {
            Token::End | Token::Close | Token::DoubleSemicolon => true,
            Token::Word(word) => word.plain().is_some_and(|word| CLOSING.contains(&word)),
            _ => false,
        })
    }

    fn pipeline(&mut self) -> Result<Node, SyntaxError> {
        let not = self.take_word("!")?;
        if not && self.peek()? == &Token::End {
            return Err(self.error(What::NoCommand("!")));
        }
        let first = self.command()?;
        let line = first.line;
        let mut stages = alloc::vec![first];
        while self.peek()? == &Token::Pipe {
            self.command_after("|")?;
            stages.push(self.command()?);
        }
        Ok(match stages.pop() {
            Some(only) if stages.is_empty() && !not => only,
            last => {
                stages.extend(last);
                Node {
                    line,
                    kind: Kind::Pipe { stages, not },
                }
            }
        })
    }

    /// Reads one command: a simple one, or one that has others in it.
    fn command(&mut self) -> Result<Node, SyntaxError> {
        self.peek()?;
        let line = self.token_line;
        let node = if self.take_sign(&Token::Open)? {
            let body = self.commands_between("(", line)?;
            if !self.take_sign(&Token::Close)? {
                return Err(self.unexpected_next(What::Open {
                    open: "(",
                    line,
                    close: ")",
                }));
            }
            Node {
                line,
                kind: Kind::Apart(Box::new(body)),
            }
        } else {
            let kind = match self.peek_word()? {
                Some("{") => {
                    self.peeked = None;
                    let body = self.commands_between("{", line)?;
                    self.closing("}", "{", line)?;
                    // The brackets only hold together what is sent
                    // somewhere as a whole.
                    return self.moved(body, line);
                }
                Some("if") => self.if_command(line)?,
                Some("while") => self.loop_command(false, line)?,
                Some("until") => self.loop_command(true, line)?,
                Some("for") => self.for_command(line)?,
                Some("case") => self.case_command(line)?,
                _ => return self.simple_command(line),
            };
            Node { line, kind }
        };
        self.moved(node, line)
    }

    /// Reads where the input and the output of a whole command go, if that
    /// is said behind it. It began in line `line`.
    fn moved(&mut self, node: Node, line: u32) -> Result<Node, SyntaxError> {
        let mut moves = Vec::new();
        while matches!(self.peek()?, Token::Move { .. }) {
            self.read_move(&mut moves)?;
        }
        Ok(if moves.is_empty() {
            node
        } else {
            Node {
                line,
                kind: Kind::Moved {
                    body: Box::new(node),
                    moves,
                },
            }
        })
    }

    /// Reads the commands inside of what `open` in line `line` began. There
    /// has to be one.
    fn commands_between(&mut self, open: &'static str, line: u32) -> Result<Node, SyntaxError> {
        match self.list()? {
            Some(node) => Ok(node),
            None => Err(self.unexpected_next(What::Open {
                open,
                line,
                close: closing_of(open),
            })),
        }
    }

    /// Takes the word that goes with `open`, which has to come now.
    fn closing(&mut self, word: &'static str, open: &'static str, line: u32) -> Result<(), SyntaxError> {
        if self.take_word(word)? {
            Ok(())
        } else {
            Err(self.unexpected_next(What::Open {
                open,
                line,
                close: closing_of(open),
            }))
        }
    }

    fn if_command(&mut self, line: u32) -> Result<Kind, SyntaxError> {
        self.peeked = None;
        let mut arms = Vec::new();
        let mut other = None;
        loop {
            let condition = self.commands_between("if", line)?;
            self.closing("then", "if", line)?;
            arms.push((condition, self.commands_between("if", line)?));
            if self.take_word("elif")? {
                continue;
            }
            if self.take_word("else")? {
                other = Some(Box::new(self.commands_between("if", line)?));
            }
            self.closing("fi", "if", line)?;
            return Ok(Kind::If { arms, other });
        }
    }

    fn loop_command(&mut self, until: bool, line: u32) -> Result<Kind, SyntaxError> {
        self.peeked = None;
        let open = if until { "until" } else { "while" };
        let condition = Box::new(self.commands_between(open, line)?);
        Ok(Kind::Loop {
            until,
            condition,
            body: self.body(open, line)?,
        })
    }

    /// Reads `do`, the commands of a loop, and `done`.
    fn body(&mut self, open: &'static str, line: u32) -> Result<Box<Node>, SyntaxError> {
        self.closing("do", open, line)?;
        let body = self.commands_between(open, line)?;
        self.closing("done", open, line)?;
        Ok(Box::new(body))
    }

    fn for_command(&mut self, line: u32) -> Result<Kind, SyntaxError> {
        self.peeked = None;
        let open = What::Open {
            open: "for",
            line,
            close: closing_of("for"),
        };
        let name = match self.next_token()? {
            Token::Word(word) => match word.plain() {
                Some(name) if is_name(name) => String::from(name),
                _ => return Err(self.no_name()),
            },
            Token::End => return Err(self.error(open)),
            _ => return Err(self.unexpected()),
        };
        let mut words = None;
        if !self.take_sign(&Token::Semicolon)? {
            self.skip_lines()?;
            if self.take_word("in")? {
                let list = words.insert(Vec::new());
                loop {
                    match self.next_token()? {
                        Token::Word(word) => list.push(word),
                        Token::Semicolon | Token::Newline => break,
                        Token::End => return Err(self.error(open)),
                        _ => return Err(self.unexpected()),
                    }
                }
            }
        }
        self.skip_lines()?;
        Ok(Kind::For {
            name,
            words,
            body: self.body("for", line)?,
        })
    }

    fn case_command(&mut self, line: u32) -> Result<Kind, SyntaxError> {
        self.peeked = None;
        let open = || What::Open {
            open: "case",
            line,
            close: closing_of("case"),
        };
        let word = match self.next_token()? {
            Token::Word(word) => word,
            Token::End => return Err(self.error(open())),
            _ => return Err(self.unexpected()),
        };
        self.skip_lines()?;
        self.closing("in", "case", line)?;
        let mut arms = Vec::new();
        loop {
            self.skip_lines()?;
            if self.take_word("esac")? {
                return Ok(Kind::Case { word, arms });
            }
            self.take_sign(&Token::Open)?;
            let mut patterns = Vec::new();
            loop {
                match self.next_token()? {
                    Token::Word(word) => patterns.push(word),
                    Token::End => return Err(self.error(open())),
                    _ => return Err(self.unexpected()),
                }
                match self.next_token()? {
                    Token::Pipe => {}
                    Token::Close => break,
                    Token::End => return Err(self.error(open())),
                    _ => return Err(self.unexpected()),
                }
            }
            arms.push((patterns, self.list()?));
            if !self.take_sign(&Token::DoubleSemicolon)? {
                // Only the last one can do without.
                self.closing("esac", "case", line)?;
                return Ok(Kind::Case { word, arms });
            }
        }
    }

    /// The error about the last word, which is to be a name.
    fn no_name(&self) -> SyntaxError {
        SyntaxError {
            line: self.token_line,
            what: What::NoName(self.text[self.token_at..self.at].into()),
        }
    }

    fn simple_command(&mut self, line: u32) -> Result<Node, SyntaxError> {
        let mut simple = Simple::default();
        loop {
            match self.peek()? {
                Token::Word(_) => {
                    let Token::Word(word) = self.next_token()? else {
                        return Err(self.unexpected());
                    };
                    if !simple.words.is_empty() {
                        simple.words.push(word);
                        continue;
                    }
                    match word.split_assignment() {
                        Ok(set) => simple.sets.push(set),
                        Err(word) => simple.words.push(word),
                    }
                }
                Token::Move { .. } => self.read_move(&mut simple.moves)?,
                Token::Open if simple.sets.is_empty() && simple.moves.is_empty() => {
                    // Only one word in front of it makes it a function.
                    return match &simple.words[..] {
                        [name] => match name.plain() {
                            Some(name) if is_name(name) => {
                                let name = name.into();
                                self.function(name, line)
                            }
                            _ => Err(self.unexpected()),
                        },
                        _ => Err(self.unexpected()),
                    };
                }
                _ => break,
            }
        }
        if simple == Simple::default() {
            return Err(self.unexpected());
        }
        Ok(Node {
            line,
            kind: Kind::Simple(simple),
        })
    }

    /// Reads a function from the `(` behind its name.
    fn function(&mut self, name: String, line: u32) -> Result<Node, SyntaxError> {
        self.peeked = None;
        if !self.take_sign(&Token::Close)? {
            return Err(self.unexpected_next(What::Open {
                open: "(",
                line,
                close: ")",
            }));
        }
        self.command_after("()")?;
        let in_brackets = self.peek()? == &Token::Open
            || matches!(self.peek_word()?, Some("{" | "if" | "while" | "until" | "for" | "case"));
        if !in_brackets {
            return Err(self.error(What::NoBody));
        }
        let before = self.room.taken();
        let node = self.deeper(Self::command)?;
        // It can be there for longer than what stands around it.
        let room = self.room.split(self.room.taken() - before + 2 * name.len());
        Ok(Node {
            line,
            kind: Kind::Function {
                name,
                body: Rc::new(Tree { node, room }),
            },
        })
    }

    /// Reads a sign that sends input or output somewhere, and where to.
    fn read_move(&mut self, moves: &mut Vec<Move>) -> Result<(), SyntaxError> {
        let Token::Move { stream, sign } = self.next_token()? else {
            return Err(self.unexpected());
        };
        let fitting: &[u8] = match sign {
            MoveSign::From | MoveSign::Here { .. } => &[0],
            MoveSign::To | MoveSign::Append | MoveSign::SameAs => &[1, 2],
            MoveSign::BothTo => &[],
        };
        if stream.is_some_and(|stream| !fitting.contains(&stream)) {
            return Err(self.unexpected());
        }
        let word = match self.peek()? {
            Token::Word(_) => match self.next_token()? {
                Token::Word(word) => word,
                _ => return Err(self.unexpected()),
            },
            _ => {
                return Err(self.error(What::NoFile(match sign {
                    MoveSign::From => "<",
                    MoveSign::Here { .. } => "<<",
                    MoveSign::To | MoveSign::Append => ">",
                    MoveSign::BothTo => "&>",
                    MoveSign::SameAs => ">&",
                })));
            }
        };
        let new = match sign {
            MoveSign::From => Move::From(word),
            MoveSign::Here { tabs } => {
                let Some((end, literal)) = word.fixed() else {
                    return Err(self.unexpected());
                };
                let text = Rc::new(OnceCell::new());
                self.awaited.push(Awaited {
                    end,
                    literal,
                    tabs,
                    text: text.clone(),
                });
                Move::Here(text)
            }
            MoveSign::To | MoveSign::Append => Move::To {
                stream: stream.unwrap_or(1),
                file: word,
                append: sign == MoveSign::Append,
            },
            MoveSign::BothTo => Move::BothTo(word),
            MoveSign::SameAs => {
                let other = match word.plain() {
                    Some("1") => 1,
                    Some("2") => 2,
                    _ => return Err(self.unexpected()),
                };
                Move::SameAs {
                    stream: stream.unwrap_or(1),
                    other,
                }
            }
        };
        // Of two places the output could only go to the second, and the
        // first file would be emptied for nothing.
        for before in moves.iter() {
            match (before.stream(), new.stream()) {
                (Some(one), Some(other)) if one == other => return Err(self.error(What::Twice(one))),
                (None, Some(stream)) | (Some(stream), None) if stream != 0 => {
                    return Err(self.error(What::Twice(stream)));
                }
                (None, None) => return Err(self.error(What::Twice(1))),
                _ => {}
            }
        }
        moves.push(new);
        Ok(())
    }
}

/// Commands one after the other as one, if there are any.
fn one_of(mut list: Vec<(Join, Node)>) -> Option<Node> {
    if list.len() < 2 {
        return list.pop().map(|(_, only)| only);
    }
    Some(Node {
        line: list[0].1.line,
        kind: Kind::List(list),
    })
}

/// What closes something that began with this word or sign.
fn closing_of(open: &str) -> &'static str {
    match open {
        "(" => ")",
        "{" => "}",
        "if" => "fi",
        "case" => "esac",
        _ => "done",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<Option<Node>, SyntaxError> {
        Ok(parse(text, 1, Stack::new(), &Memory::new())?.map(|tree| tree.node))
    }

    /// Writes down which command stands in which: the names of the simple
    /// ones, with the line they are in if that is not the first one.
    fn outline(node: &Node) -> String {
        let all = |words: &[Word]| words.iter().map(|word| word.plain().unwrap_or("?")).collect::<Vec<_>>().join(" ");
        let shape = match &node.kind {
            Kind::Simple(simple) => {
                let sets: String = simple.sets.iter().map(|(name, _)| format!("{name}= ")).collect();
                format!("{sets}{}{}", all(&simple.words), ">".repeat(simple.moves.len()))
            }
            Kind::List(list) => {
                let parts = list.iter().map(|(join, node)| match join {
                    Join::Then => format!("; {}", outline(node)),
                    Join::And => format!(" && {}", outline(node)),
                    Join::Or => format!(" || {}", outline(node)),
                });
                return format!("[{}]", parts.collect::<String>().trim_start_matches("; "));
            }
            Kind::Pipe { stages, not } => {
                let stages: Vec<_> = stages.iter().map(outline).collect();
                return format!("{}<{}>", if *not { "!" } else { "" }, stages.join("|"));
            }
            Kind::Background { body, text } => return format!("{}&{text}&", outline(body)),
            Kind::If { arms, other } => {
                let arms: String = arms.iter().map(|(asks, does)| format!("{}?{}:", outline(asks), outline(does))).collect();
                format!("if({arms}{})", other.as_ref().map_or(String::new(), |node| outline(node)))
            }
            Kind::Loop { until, condition, body } => {
                format!("{}({}, {})", if *until { "until" } else { "while" }, outline(condition), outline(body))
            }
            Kind::For { name, words, body } => {
                format!("for({name}: {}, {})", words.as_ref().map_or("@".into(), |words| all(words)), outline(body))
            }
            Kind::Case { word, arms } => {
                let arms: String = arms
                    .iter()
                    .map(|(patterns, body)| {
                        format!(", {}: {}", all(patterns), body.as_ref().map_or("-".into(), outline))
                    })
                    .collect();
                format!("case({}{arms})", word.plain().unwrap_or("?"))
            }
            Kind::Apart(body) => format!("({})", outline(body)),
            Kind::Function { name, body } => format!("{name}={}", outline(&body.node)),
            Kind::Moved { body, moves } => format!("{{{}}}{}", outline(body), ">".repeat(moves.len())),
        };
        if node.line == 1 { shape } else { format!("{shape}@{}", node.line) }
    }

    #[test]
    fn which_command_stands_in_which() {
        for (text, shape) in [
            ("a b c", "a b c"),
            ("a; b;", "[a; b]"),
            ("a\n\nb\n", "[a; b@3]"),
            ("a && b || c; d", "[a && b || c; d]"),
            ("a | b && c | d", "[<a|b> && <c|d>]"),
            ("! a | b", "!<a|b>"),
            ("! a && b", "[!<a> && b]"),
            ("a &", "a&a&"),
            ("a b  | c& d; e & # f", "[<a b|c>&a b  | c&; d; e&e&]"),
            ("a; b &&\nc &\n(d &)", "[a; [b && c@2]&b && c&; (d@3&d&)@3]"),
            ("if a & then b & fi", "if(a&a&?b&b&:)"),
            ("(a; b) | c", "<([a; b])|c>"),
            ("{ a; b; }; c", "[[a; b]; c]"),
            ("{ a; b; } > x 2> y", "{[a; b]}>>"),
            ("{\n a\n} > x", "{a@2}>"),
            ("x=1 y= a b > z", "x= y= a b>"),
            ("x=1", "x= "),
            ("> x", ">"),
            ("a x=1", "a x=1"),
            ("if a; then b; elif c; d; then e; else f; fi", "if(a?b:[c; d]?e:f)"),
            ("if a\nthen\n b\nfi", "if(a?b@3:)"),
            ("while a; do b; done", "while(a, b)"),
            ("until a; b; do c; d; done > x", "{until([a; b], [c; d])}>"),
            ("for i in 1 2; do a; done", "for(i: 1 2, a)"),
            ("for i; do a; done", "for(i: @, a)"),
            ("for i\ndo\na\ndone", "for(i: @, a@3)"),
            ("for i in; do a; done", "for(i: , a)"),
            ("case x in a|b) c;; (d) ;; e) f\nesac", "case(x, a b: c, d: -, e: f)"),
            ("case x in esac", "case(x)"),
            ("f() { a; }", "f=a"),
            ("f() (a)", "f=(a)"),
            ("f() if a; then b; fi", "f=if(a?b:)"),
            // The words of the language are ordinary ones everywhere else.
            ("echo if then { } fi", "echo if then { } fi"),
            ("'if' a", "? a"),
            ("ifa; x{", "[ifa; x{]"),
        ] {
            let node = read(text).unwrap_or_else(|error| panic!("{text}: {error:?}")).unwrap();
            assert_eq!(outline(&node), shape, "{text}");
        }
        for nothing in ["", "  \n\n", "# a remark", " \\\n "] {
            assert_eq!(read(nothing), Ok(None));
        }
    }

    #[test]
    fn what_could_still_become_a_command() {
        for text in [
            "if", "if a", "if a; then", "if a; then b", "if a; then b; else", "while a; do", "until", "for", "for i",
            "for i in a b", "for i in a; do b", "case", "case x", "case x in", "case x in a", "case x in a)",
            "case x in a) b;;", "(", "(a", "{ a", "{ a; } | {", "f(", "f()", "f() {", "a |", "a &&", "a ||\n\n", "!",
            "echo $(", "echo $(a", "echo \"$(a", "echo $((1", "echo `a", "cat <<b", "cat <<b\nc", "x=$(if",
        ] {
            let error = read(text).unwrap_err();
            assert!(error.is_unfinished(), "{text}: {error:?}");
        }
        // No further line helps these.
        for text in [
            "fi", "a)", "a;;", "if a; fi", "if a then b; fi", "echo 'a", "echo \"a", "echo ${a", "a \\", "a >", "a <", "&", "a & &", "a &;", "a && &",
            "a | & b", "for 1", "case x y", "f() a", "a | | b", "{ }", "( )", "(a) b", "a > b > c",
            // What is not finished in them is over all the same.
            "echo `if a`", "echo `a |`", "echo `echo \\`b`", "echo $(cat <<b)", "cat <<b\n$(c\nb\n", "cat <<b\n`if`\nb\n",
        ] {
            let error = read(text).unwrap_err();
            assert!(!error.is_unfinished(), "{text}: {error:?}");
        }
    }

    #[test]
    fn a_mistake_is_told_with_its_line() {
        let found = |text: &str| {
            let error = read(text).unwrap_err();
            (error.line, format!("{}", duffos_lang::shown(&error.what)))
        };
        assert_eq!(found("a\nb\nfi"), (3, "\"fi\" is not expected here".into()));
        assert_eq!(found("a\nif b\nthen c\n"), (4, "\"if\" in line 2 has no \"fi\"".into()));
        assert_eq!(found("a\necho 'b\nc"), (2, "missing closing '".into()));
        assert_eq!(found("a 'b\nc'\n)"), (3, "\")\" is not expected here".into()));
        assert_eq!(found("a <<b\nc\nb\n)"), (4, "\")\" is not expected here".into()));
        assert_eq!(found("echo $(a\n)\necho \"$(\nfi)\""), (4, "\"fi\" is not expected here".into()));
        assert_eq!(found("(a\n"), (2, "\"(\" in line 1 has no \")\"".into()));
    }
}
