//! The patterns of `grep`.
//!
//! They are those of POSIX, in both ways to write them, with what the `grep`
//! of GNU adds: `\w`, `\s`, `\b`, `\<` and `\>`, and `\+`, `\?` and `\|` in
//! basic ones. What is not there is a `\1` that asks for the same text again:
//! with it, a short pattern can take hours.
//!
//! A pattern becomes a list of steps, and a line is followed through it on
//! all ways at once, character by character. So the time it takes grows with
//! the length of the line and with that of the pattern, and with nothing
//! else. Of all places that fit, the one that begins first is found, and of
//! those the longest.

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::ops::Range;
use core::str::Chars as Signs;

use duffos_lang::{Plain, Say, Speaker, say};

use crate::chars::{Chars, last_character};
use crate::glob::{Letters, small};

/// The most brackets that can stand inside of each other.
const MAX_DEPTH: usize = 32;
/// The most that can stand inside of each other when `a**` counts as well.
const MAX_HEIGHT: usize = 4 * MAX_DEPTH;
/// The most steps of a pattern. `{100}` writes out what is in front of it a
/// hundred times.
const MAX_STEPS: usize = 8192;
/// The most bytes all patterns can have together. More than this is more
/// steps than that as well, unless it is all in `[ ]`. It is looked at first
/// because what a pattern is taken apart into is many times as large.
const MAX_BYTES: usize = 4 * MAX_STEPS;
/// After so many characters it is asked whether to go on.
const CHARACTERS_PER_CHECK: usize = 1024;

/// How a pattern is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Way {
    /// Brackets, `{`, `|`, `+` and `?` mean something with a `\` in front.
    Basic,
    /// They mean something without.
    Extended,
    /// Nothing means anything.
    Text,
}

/// What has to stand around the place that fits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Around {
    Anything,
    /// No letter, digit or `_`.
    NoWord,
    /// Nothing: it is the whole line.
    Nothing,
}

/// Somebody does not want to know any more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stopped;

/// What is wrong with a pattern.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PatternError {
    /// This has no counterpart.
    Alone(&'static str),
    NotInTheOrder,
    NoSuchClass(String),
    NoCount,
    NothingBehind,
    SameAgain(char),
    TooDeep,
    TooLong,
}

impl Say for PatternError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            PatternError::Alone(sign) => say!(to, "\"{sign}\" stands alone in the pattern", sign = Plain(sign)),
            PatternError::NotInTheOrder => say!(to, "a range in [ ] has its end in front of its beginning"),
            PatternError::NoSuchClass(name) => say!(to, "there is no [:{name}:]", name = Plain(name)),
            PatternError::NoCount => say!(to, "what stands in {{ }} is no count"),
            PatternError::NothingBehind => say!(to, "nothing stands behind the \"\\\" at the end of the pattern"),
            PatternError::SameAgain(digit) => say!(to, "\"\\{digit}\" is not known here", digit = Plain(digit)),
            PatternError::TooDeep => say!(to, "too many brackets stand inside of each other in the pattern"),
            PatternError::TooLong => say!(to, "the pattern is too long"),
        }
    }
}

/// A kind of characters.
type Class = fn(char) -> bool;

/// What can stand between `[:` and `:]`.
const CLASSES: [(&str, Class); 12] = [
    ("alnum", char::is_alphanumeric),
    ("alpha", char::is_alphabetic),
    ("blank", |ch| matches!(ch, ' ' | '\t')),
    ("cntrl", char::is_control),
    ("digit", |ch| ch.is_ascii_digit()),
    ("graph", |ch| !ch.is_control() && !ch.is_whitespace()),
    ("lower", char::is_lowercase),
    ("print", |ch| !ch.is_control()),
    ("punct", |ch| !ch.is_control() && !ch.is_whitespace() && !ch.is_alphanumeric()),
    ("space", char::is_whitespace),
    ("upper", char::is_uppercase),
    ("xdigit", |ch| ch.is_ascii_hexdigit()),
];

/// Whether a character can stand in a word.
fn in_a_word(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

#[derive(Debug)]
struct Set {
    not: bool,
    ranges: Vec<(char, char)>,
    classes: Vec<Class>,
}

impl Set {
    fn of(class: Class, not: bool) -> Sign {
        Sign::Set(Rc::new(Self {
            not,
            ranges: Vec::new(),
            classes: alloc::vec![class],
        }))
    }

    fn holds(&self, ch: char, letters: Letters) -> bool {
        let within = |ch: char| {
            self.ranges.iter().any(|&(from, to)| (from..=to).contains(&ch)) || self.classes.iter().any(|class| class(ch))
        };
        let found = within(ch)
            || letters == Letters::Any && (ch.to_lowercase().any(within) || ch.to_uppercase().any(within));
        found != self.not
    }
}

/// What one character of the text is compared with.
#[derive(Clone, Debug)]
enum Sign {
    One(char),
    Anything,
    Set(Rc<Set>),
}

impl Sign {
    fn fits(&self, ch: char, letters: Letters) -> bool {
        match self {
            Sign::One(wanted) => *wanted == ch || letters == Letters::Any && small(*wanted) == small(ch),
            Sign::Anything => true,
            Sign::Set(set) => set.holds(ch, letters),
        }
    }
}

/// Something that is true for a place between two characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Start,
    End,
    WordStart,
    WordEnd,
    WordEdge,
    NoWordEdge,
    /// What is in front does not belong to a word.
    BehindNoWord,
    BeforeNoWord,
}

/// A pattern as it was read.
enum Node {
    Sign(Sign),
    Place(Place),
    Row(Vec<Node>),
    Either(Vec<Node>),
    Times { node: Box<Node>, least: u32, most: Option<u32> },
}

/// The signs of a pattern that mean something.
enum Token {
    Sign(Sign),
    Place(Place),
    /// `^` and `$`, which in a basic pattern only mean something at its
    /// beginning and at its end.
    Caret,
    Dollar,
    Open,
    Close,
    Or,
    /// `*`, `+`, `?` and `{ }`, with the character that is meant where there
    /// is nothing to be repeated.
    Times(char, u32, Option<u32>),
}

struct Reader<'a> {
    rest: Signs<'a>,
    extended: bool,
    depth: usize,
}

impl Reader<'_> {
    /// Whether this comes next, which is taken then.
    fn take(&mut self, text: &str) -> bool {
        match self.rest.as_str().strip_prefix(text) {
            Some(rest) => {
                self.rest = rest.chars();
                true
            }
            None => false,
        }
    }

    fn next(&mut self) -> Result<Option<Token>, PatternError> {
        let Some(ch) = self.rest.next() else {
            return Ok(None);
        };
        Ok(Some(match ch {
            '\\' => self.behind_a_backslash()?,
            '.' => Token::Sign(Sign::Anything),
            '[' => Token::Sign(self.set()?),
            '*' => Token::Times(ch, 0, None),
            '^' => Token::Caret,
            '$' => Token::Dollar,
            ch if self.extended => self.with_meaning(ch)?,
            ch => Token::Sign(Sign::One(ch)),
        }))
    }

    /// The signs that mean something with a `\` in front of them in one kind
    /// of pattern, and without in the other.
    fn with_meaning(&mut self, ch: char) -> Result<Token, PatternError> {
        Ok(match ch {
            '(' => Token::Open,
            ')' => Token::Close,
            '|' => Token::Or,
            '+' => Token::Times(ch, 1, None),
            '?' => Token::Times(ch, 0, Some(1)),
            '{' => match self.count() {
                Some((least, most)) => Token::Times(ch, least, most),
                None if self.extended => Token::Sign(Sign::One(ch)),
                None => return Err(PatternError::NoCount),
            },
            ch => Token::Sign(Sign::One(ch)),
        })
    }

    /// Reads what stands behind a `{` up to the `}`: `3`, `3,`, `,5`, `3,5`.
    fn count(&mut self) -> Option<(u32, Option<u32>)> {
        let (inside, rest) = self.rest.as_str().split_once(if self.extended { "}" } else { "\\}" })?;
        let number = |text: &str| {
            let is_number = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
            // What is too long for a number is too long for a pattern.
            is_number.then(|| text.parse().unwrap_or(u32::MAX))
        };
        let count = match inside.split_once(',') {
            None => number(inside).map(|count| (count, Some(count)))?,
            Some((least, most)) => {
                let least = if least.is_empty() { 0 } else { number(least)? };
                let most = if most.is_empty() { None } else { Some(number(most)?) };
                (least, most)
            }
        };
        if count.1.is_some_and(|most| most < count.0) {
            return None;
        }
        self.rest = rest.chars();
        Some(count)
    }

    fn behind_a_backslash(&mut self) -> Result<Token, PatternError> {
        let ch = self.rest.next().ok_or(PatternError::NothingBehind)?;
        Ok(match ch {
            'w' => Token::Sign(Set::of(in_a_word, false)),
            'W' => Token::Sign(Set::of(in_a_word, true)),
            's' => Token::Sign(Set::of(char::is_whitespace, false)),
            'S' => Token::Sign(Set::of(char::is_whitespace, true)),
            'b' => Token::Place(Place::WordEdge),
            'B' => Token::Place(Place::NoWordEdge),
            '<' => Token::Place(Place::WordStart),
            '>' => Token::Place(Place::WordEnd),
            '`' => Token::Place(Place::Start),
            '\'' => Token::Place(Place::End),
            '1'..='9' => return Err(PatternError::SameAgain(ch)),
            ch if self.extended => Token::Sign(Sign::One(ch)),
            ch => self.with_meaning(ch)?,
        })
    }

    /// Reads a set behind its `[`. A `\` means nothing in it.
    fn set(&mut self) -> Result<Sign, PatternError> {
        const NO_END: PatternError = PatternError::Alone("[");
        let mut set = Set {
            not: self.take("^"),
            ranges: Vec::new(),
            classes: Vec::new(),
        };
        let mut first = true;
        loop {
            if self.take("[:") {
                let (name, rest) = self.rest.as_str().split_once(":]").ok_or(NO_END)?;
                let class = CLASSES.iter().find(|(known, _)| *known == name);
                let (_, class) = class.ok_or_else(|| PatternError::NoSuchClass(name.into()))?;
                set.classes.push(*class);
                self.rest = rest.chars();
                first = false;
                continue;
            }
            if !first && self.take("]") {
                return Ok(Sign::Set(Rc::new(set)));
            }
            first = false;
            let from = self.end_of_a_range()?.ok_or(NO_END)?;
            let rest = self.rest.as_str();
            let mut to = from;
            if rest.starts_with('-') && !rest.starts_with("-]") {
                self.take("-");
                to = self.end_of_a_range()?.ok_or(NO_END)?;
            }
            if to < from {
                return Err(PatternError::NotInTheOrder);
            }
            set.ranges.push((from, to));
        }
    }

    /// One character of a set, which can be written as `[.x.]` or `[=x=]`.
    fn end_of_a_range(&mut self) -> Result<Option<char>, PatternError> {
        for (open, close) in [("[.", ".]"), ("[=", "=]")] {
            if self.take(open) {
                let ch = self.rest.next();
                return if self.take(close) { Ok(ch) } else { Err(PatternError::Alone("[")) };
            }
        }
        Ok(self.rest.next())
    }

    /// Reads what stands between `|`s, up to the end or to a `)` that closes
    /// what is around it, which is taken. Also answers how much stands inside
    /// of each other in it.
    fn either(&mut self) -> Result<(Node, usize), PatternError> {
        let mut rows = Vec::new();
        let mut height = 0;
        loop {
            let (row, height_of_row, last) = self.row()?;
            rows.push(row);
            height = height.max(height_of_row);
            if last {
                return Ok((Node::Either(rows), height + 1));
            }
        }
    }

    /// Reads what stands behind each other. `true` if it is the last row.
    fn row(&mut self) -> Result<(Node, usize, bool), PatternError> {
        let mut row: Vec<Node> = Vec::new();
        // Of the last thing that was read, and the most of all.
        let mut height = 0;
        let mut highest = 0;
        loop {
            let mut height_of_node = 1;
            let closed = |row, last| Ok((Node::Row(row), highest + 1, last));
            let mut before = self.rest.clone();
            let node = match self.next()? {
                None if self.depth > 0 => return Err(PatternError::Alone(if self.extended { "(" } else { "\\(" })),
                None => return closed(row, true),
                Some(Token::Or) => return closed(row, false),
                Some(Token::Close) if self.depth > 0 => return closed(row, true),
                Some(Token::Close) if self.extended => Node::Sign(Sign::One(')')),
                Some(Token::Close) => return Err(PatternError::Alone("\\)")),
                Some(Token::Open) => {
                    if self.depth == MAX_DEPTH {
                        return Err(PatternError::TooDeep);
                    }
                    self.depth += 1;
                    let (node, height) = self.either()?;
                    self.depth -= 1;
                    height_of_node = height;
                    node
                }
                Some(Token::Sign(sign)) => Node::Sign(sign),
                Some(Token::Place(place)) => Node::Place(place),
                Some(Token::Caret) if self.extended || row.is_empty() => Node::Place(Place::Start),
                Some(Token::Caret) => Node::Sign(Sign::One('^')),
                Some(Token::Dollar) => {
                    let rest = self.rest.as_str();
                    let last = rest.is_empty() || rest.starts_with("\\)") || rest.starts_with("\\|");
                    if self.extended || last { Node::Place(Place::End) } else { Node::Sign(Sign::One('$')) }
                }
                Some(Token::Times(sign, least, most)) => {
                    let nothing = row.is_empty() || !self.extended && matches!(row[..], [Node::Place(Place::Start)]);
                    match row.pop() {
                        Some(node) if !nothing => {
                            height_of_node = height + 1;
                            Node::Times {
                                node: Box::new(node),
                                least,
                                most,
                            }
                        }
                        // At the beginning of an extended pattern it repeats
                        // nothing at all, and in a basic one it is a sign
                        // like any other.
                        _ if self.extended => continue,
                        first => {
                            row.extend(first);
                            if sign == '{' {
                                // So is all that has been read as a count.
                                before.nth(1);
                                self.rest = before;
                            }
                            Node::Sign(Sign::One(sign))
                        }
                    }
                }
            };
            row.push(node);
            height = height_of_node;
            highest = highest.max(height);
            if height > MAX_HEIGHT {
                return Err(PatternError::TooDeep);
            }
        }
    }
}

#[derive(Debug)]
enum Step {
    /// A character like this, and then the next step.
    Sign(Sign),
    /// The next step, if this is true here.
    Place(Place),
    /// Both this step and that one.
    Fork(usize, usize),
    Go(usize),
    /// The pattern fits.
    Done,
}

/// The steps while they are written down.
struct Writer(Vec<Step>);

impl Writer {
    fn push(&mut self, step: Step) -> Result<usize, PatternError> {
        if self.0.len() == MAX_STEPS {
            return Err(PatternError::TooLong);
        }
        self.0.push(step);
        Ok(self.0.len() - 1)
    }

    fn node(&mut self, node: &Node) -> Result<(), PatternError> {
        match node {
            Node::Sign(sign) => self.push(Step::Sign(sign.clone())).map(|_| ()),
            Node::Place(place) => self.push(Step::Place(*place)).map(|_| ()),
            Node::Row(row) => row.iter().try_for_each(|node| self.node(node)),
            Node::Either(rows) => {
                let mut ends = Vec::new();
                for (index, row) in rows.iter().enumerate() {
                    if index + 1 == rows.len() {
                        self.node(row)?;
                        break;
                    }
                    let fork = self.push(Step::Fork(0, 0))?;
                    self.node(row)?;
                    ends.push(self.push(Step::Go(0))?);
                    self.0[fork] = Step::Fork(fork + 1, self.0.len());
                }
                for end in ends {
                    self.0[end] = Step::Go(self.0.len());
                }
                Ok(())
            }
            Node::Times { node, least, most } => {
                for _ in 0..*least {
                    self.written_once_more(node)?;
                }
                let Some(most) = most else {
                    let fork = self.push(Step::Fork(0, 0))?;
                    self.node(node)?;
                    self.push(Step::Go(fork))?;
                    self.0[fork] = Step::Fork(fork + 1, self.0.len());
                    return Ok(());
                };
                let mut forks = Vec::new();
                for _ in *least..*most {
                    forks.push(self.push(Step::Fork(0, 0))?);
                    self.node(node)?;
                }
                for fork in forks {
                    self.0[fork] = Step::Fork(fork + 1, self.0.len());
                }
                Ok(())
            }
        }
    }

    /// Writes down what is there a certain number of times. An empty one
    /// takes no step, so that no limit would end a count of billions.
    fn written_once_more(&mut self, node: &Node) -> Result<(), PatternError> {
        let before = self.0.len();
        self.node(node)?;
        if self.0.len() == before {
            self.push(Step::Go(before + 1))?;
        }
        Ok(())
    }
}

/// A way through the pattern that is still open: where it is, and where in
/// the line it has begun.
struct Open {
    step: usize,
    start: usize,
}

/// A pattern that lines are held against.
pub(crate) struct Regex {
    steps: Vec<Step>,
    letters: Letters,
    /// The one text the pattern describes, if nothing in it has a meaning.
    /// It is found faster.
    text: Option<Vec<u8>>,
    /// The first byte of whatever fits, if there is only one.
    first: Option<u8>,
    // What following a line takes, kept for the next one.
    here: Vec<Open>,
    next: Vec<Open>,
    /// For each step the last place at which it was reached.
    seen: Vec<usize>,
    turns: usize,
    to_do: Vec<usize>,
}

impl Regex {
    /// A pattern that fits where one of these does. Each line of one is a
    /// pattern of its own.
    pub fn new(patterns: &[&str], way: Way, letters: Letters, around: Around) -> Result<Self, PatternError> {
        if patterns.iter().map(|pattern| pattern.len() + 1).sum::<usize>() > MAX_BYTES {
            return Err(PatternError::TooLong);
        }
        let mut nodes = Vec::new();
        for pattern in patterns.iter().flat_map(|pattern| pattern.split('\n')) {
            if way == Way::Text {
                nodes.push(Node::Row(pattern.chars().map(|ch| Node::Sign(Sign::One(ch))).collect()));
                continue;
            }
            let mut reader = Reader {
                rest: pattern.chars(),
                extended: way == Way::Extended,
                depth: 0,
            };
            match reader.either()?.0 {
                Node::Either(mut rows) => nodes.append(&mut rows),
                node => nodes.push(node),
            }
        }
        let text = match &nodes[..] {
            [Node::Row(row)] if letters == Letters::Exact && around == Around::Anything => row
                .iter()
                .map(|node| match node {
                    Node::Sign(Sign::One(ch)) => Some(*ch),
                    _ => None,
                })
                .collect::<Option<String>>()
                .map(String::into_bytes),
            _ => None,
        };
        let mut steps = Writer(Vec::new());
        let (before, behind) = match around {
            Around::Anything => (None, None),
            Around::NoWord => (Some(Place::BehindNoWord), Some(Place::BeforeNoWord)),
            Around::Nothing => (Some(Place::Start), Some(Place::End)),
        };
        if let Some(place) = before {
            steps.push(Step::Place(place))?;
        }
        steps.node(&Node::Either(nodes))?;
        if let Some(place) = behind {
            steps.push(Step::Place(place))?;
        }
        steps.push(Step::Done)?;
        let steps = steps.0;
        let first = match steps.first() {
            Some(Step::Sign(Sign::One(ch))) if letters == Letters::Exact => {
                let mut bytes = [0; 4];
                Some(ch.encode_utf8(&mut bytes).as_bytes()[0])
            }
            _ => None,
        };
        Ok(Self {
            seen: alloc::vec![0; steps.len()],
            steps,
            letters,
            text,
            first,
            here: Vec::new(),
            next: Vec::new(),
            turns: 0,
            to_do: Vec::new(),
        })
    }

    /// Whether the pattern fits anywhere in the line. A long line can take
    /// its time, so `stop` is asked now and then whether that is enough.
    pub fn is_in(&mut self, line: &[u8], stop: &mut dyn FnMut() -> bool) -> Result<bool, Stopped> {
        match &self.text {
            Some(text) => Ok(find_text(line, text).is_some()),
            None => Ok(self.follow(line, 0, false, stop)?.is_some()),
        }
    }

    /// The first place in the line that fits, at `from` or behind it.
    pub fn find(
        &mut self,
        line: &[u8],
        from: usize,
        stop: &mut dyn FnMut() -> bool,
    ) -> Result<Option<Range<usize>>, Stopped> {
        match &self.text {
            Some(text) => Ok(find_text(&line[from..], text).map(|at| from + at..from + at + text.len())),
            None => self.follow(line, from, true, stop),
        }
    }

    /// Follows the line. Without `whole`, the first place that fits will do,
    /// and nobody asks how long it is.
    fn follow(
        &mut self,
        line: &[u8],
        from: usize,
        whole: bool,
        stop: &mut dyn FnMut() -> bool,
    ) -> Result<Option<Range<usize>>, Stopped> {
        self.here.clear();
        let mut left = CHARACTERS_PER_CHECK;
        let mut found: Option<Range<usize>> = None;
        let mut before = last_character(&line[..from]);
        let mut at = from;
        let mut chars = Chars(&line[from..]);
        loop {
            left -= 1;
            if left == 0 {
                if stop() {
                    return Err(Stopped);
                }
                left = CHARACTERS_PER_CHECK;
            }
            if self.here.is_empty() {
                if found.is_some() {
                    return Ok(found);
                }
                // Nothing is open: what does not begin like the pattern can
                // be passed over.
                if let Some(first) = self.first {
                    let Some(skip) = chars.0.iter().position(|&byte| byte == first) else {
                        return Ok(None);
                    };
                    if skip > 0 {
                        at += skip;
                        chars = Chars(&chars.0[skip..]);
                        before = last_character(&line[..at]);
                    }
                }
            }
            let character = chars.next();
            let behind = character.and_then(|(ch, _)| ch);
            let edge = Edge {
                before,
                behind,
                at_start: at == 0,
                at_end: character.is_none(),
            };
            // The ways stand in the order in which they have begun, so where
            // two meet, the one that is there already began first.
            self.next.clear();
            self.turns += 1;
            for index in 0..self.here.len() {
                let Open { step, start } = self.here[index];
                self.arrive(step, start, at, &edge, &mut found);
            }
            if found.is_none() {
                self.arrive(0, at, at, &edge, &mut found);
            }
            if let Some(found) = &found {
                if !whole {
                    return Ok(Some(found.clone()));
                }
                self.next.retain(|open| open.start <= found.start);
            }
            let Some((ch, bytes)) = character else {
                return Ok(found);
            };
            // What waits for a character takes this one.
            self.here.clear();
            for open in &self.next {
                if let (Step::Sign(sign), Some(ch)) = (&self.steps[open.step], ch)
                    && sign.fits(ch, self.letters)
                {
                    self.here.push(Open {
                        step: open.step + 1,
                        start: open.start,
                    });
                }
            }
            before = ch;
            at += bytes.len();
        }
    }

    /// Goes to a step, and on from there as long as that takes no character.
    fn arrive(&mut self, step: usize, start: usize, at: usize, edge: &Edge, found: &mut Option<Range<usize>>) {
        self.to_do.push(step);
        while let Some(step) = self.to_do.pop() {
            if core::mem::replace(&mut self.seen[step], self.turns) == self.turns {
                continue;
            }
            match &self.steps[step] {
                Step::Sign(_) => self.next.push(Open { step, start }),
                Step::Place(place) => {
                    if edge.is(*place) {
                        self.to_do.push(step + 1);
                    }
                }
                Step::Fork(first, second) => self.to_do.extend([*second, *first]),
                Step::Go(to) => self.to_do.push(*to),
                Step::Done => {
                    if found.as_ref().is_none_or(|found| start <= found.start) {
                        *found = Some(start..at);
                    }
                }
            }
        }
    }
}

/// The place between two characters.
struct Edge {
    before: Option<char>,
    behind: Option<char>,
    at_start: bool,
    at_end: bool,
}

impl Edge {
    fn is(&self, place: Place) -> bool {
        let before = self.before.is_some_and(in_a_word);
        let behind = self.behind.is_some_and(in_a_word);
        match place {
            Place::Start => self.at_start,
            Place::End => self.at_end,
            Place::WordStart => !before && behind,
            Place::WordEnd => before && !behind,
            Place::WordEdge => before != behind,
            Place::NoWordEdge => before == behind,
            Place::BehindNoWord => !before,
            Place::BeforeNoWord => !behind,
        }
    }
}

/// Where a text stands in a line.
fn find_text(line: &[u8], text: &[u8]) -> Option<usize> {
    let Some(&first) = text.first() else {
        return Some(0);
    };
    let mut from = 0;
    while let Some(skip) = line[from..].iter().position(|&byte| byte == first) {
        from += skip;
        if line[from..].starts_with(text) {
            return Some(from);
        }
        from += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::*;

    fn found<'a>(pattern: &str, line: &'a str) -> Option<&'a str> {
        let mut regex = Regex::new(&[pattern], Way::Extended, Letters::Exact, Around::Anything).unwrap();
        let range = regex.find(line.as_bytes(), 0, &mut || false).unwrap();
        assert_eq!(regex.is_in(line.as_bytes(), &mut || false), Ok(range.is_some()));
        range.map(|range| &line[range])
    }

    #[test]
    fn the_first_and_longest_is_found() {
        for (pattern, line, result) in [
            ("a|ab|abc", "xxabcabc", Some("abc")),
            ("b*", "abb", Some("")),
            ("(a|b)*c|(a|ab)*c", "abc", Some("abc")),
            ("x*y", "xxxz xy", Some("xy")),
            ("(ab|cd){2}", "ab abcd", Some("abcd")),
            ("^b", "ab", None),
            ("\\bc.t\\b", "cats cut", Some("cut")),
            ("日.語", "das ist 日本語", Some("日本語")),
        ] {
            assert_eq!(found(pattern, line), result, "{pattern}");
        }
    }

    /// There are patterns that take others longer than the world will be
    /// there.
    #[test]
    fn no_pattern_takes_for_ever() {
        let line = "a".repeat(20_000);
        assert_eq!(found("(a*)*b", &line), None);
        assert_eq!(found("(a|aa)+$", &line), Some(line.as_str()));
        assert_eq!(found("(a?){100}b", &line), None);
    }

    #[test]
    fn a_long_line_can_be_left() {
        let mut regex = Regex::new(&["(a*)*b"], Way::Extended, Letters::Exact, Around::Anything).unwrap();
        let line = "a".repeat(20_000);
        let mut asked = 0;
        let mut stop = || {
            asked += 1;
            asked == 3
        };
        assert_eq!(regex.is_in(line.as_bytes(), &mut stop), Err(Stopped));
        assert_eq!(asked, 3);
        // What was left has no part in the next line.
        assert_eq!(regex.find(b"xaab", 0, &mut || true), Ok(Some(1..4)));
    }

    #[test]
    fn there_is_an_end_to_the_size_of_a_pattern() {
        for (pattern, words) in [
            ("(".repeat(100) + &")".repeat(100), "too many brackets stand inside of each other in the pattern"),
            ("a".to_string() + &"*".repeat(200), "too many brackets stand inside of each other in the pattern"),
            ("((a{100}){100}){100}".into(), "the pattern is too long"),
            ("a{4000000000}".into(), "the pattern is too long"),
            ("a".repeat(100_000), "the pattern is too long"),
        ] {
            let error = Regex::new(&[&pattern], Way::Extended, Letters::Exact, Around::Anything).err().unwrap();
            assert_eq!(duffos_lang::shown(&error).to_string(), words);
        }
    }
}
