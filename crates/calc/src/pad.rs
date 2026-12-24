//! What the keys of a calculator do.
//!
//! A term is typed on a line that somebody else keeps: the text field of the
//! program. A [`Pad`] is told which key was pressed and what is on the line, and
//! answers with what comes in the place of which part of it ([`Put`]). It knows
//! what was worked out last, what the memory holds, and the terms before.
//!
//! The keys try to do what is meant where a line of text would be in the way:
//!
//! * `√` behind a number is the root of that number, and `±` turns its sign.
//! * Behind a result, an operator goes on with it, and a digit begins a new term.
//! * `pi` behind a 2 is two times pi.
//! * `=` closes the brackets that are still open.
//!
//! What is typed on the keyboard is taken as it is; only a result it goes on
//! with too.

use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use duffos_lang::locale;

use crate::line::{self, Kind, Piece};
use crate::programmer::{self, Base};
use crate::text::sign_of;
use crate::{Angle, CalcError, Decimal, State, eval};

/// So many terms are remembered; older ones are forgotten.
pub const MAX_TERMS: usize = 100;

/// What kind of calculator it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Standard,
    Scientific,
    /// Whole numbers of 64 bits, in four bases.
    Programmer,
}

/// A key of a calculator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key<'a> {
    /// A digit, `A` to `F` among them.
    Digit(char),
    /// The decimal sign.
    Point,
    /// "times ten to the".
    Exponent,
    /// A number by its name: `pi`.
    Name(&'static str),
    /// What stands behind a value: `+`, `^2`, ` mod `.
    Operator(&'static str),
    /// What a value is given to, by its name.
    Function(&'static str),
    Open,
    Close,
    /// What stands between the two values of a function.
    Separator,
    /// Turns the sign.
    Negate,
    /// Takes the last character away.
    Back,
    /// Takes everything away.
    Clear,
    Equals,
    /// A character from the keyboard.
    Typed(char),
    /// A text from the clipboard.
    Pasted(&'a str),
    /// What the memory holds.
    Recall,
}

/// What is done to the memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Memory {
    Clear,
    Store,
    Plus,
    Minus,
}

/// What a key makes of the line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Put {
    /// The bytes of the line that go.
    pub range: Range<usize>,
    /// What comes in their place.
    pub text: String,
    /// Where the caret is then: a byte of the line as it is with the text.
    pub caret: usize,
}

impl Put {
    /// Puts a text on the line, with the caret behind it.
    fn new(range: Range<usize>, text: String) -> Self {
        let caret = range.start + text.len();
        Self { range, text, caret }
    }

    /// The line with the text.
    fn on(&self, line: &str) -> String {
        let mut changed = String::from(&line[..self.range.start]);
        changed.push_str(&self.text);
        changed.push_str(&line[self.range.end..]);
        changed
    }
}

/// A result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value {
    Number(Decimal),
    /// Of the calculator for programmers.
    Whole(i64),
}

/// What is shown below the line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    /// The line is empty, or its term is not ready yet.
    Nothing,
    /// What the term would come to.
    Preview(Value),
    /// `=` was pressed, and this is the result.
    Result(Value),
    /// `=` was pressed, and there is none.
    Error(CalcError),
}

/// A term that was worked out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worked {
    pub term: String,
    pub value: Value,
    /// What its numbers and angles were measured in.
    pub base: Base,
    pub angle: Angle,
}

impl Worked {
    /// The result, as it is shown.
    pub fn result(&self) -> String {
        shown_in(self.value, self.base)
    }

    /// Whether the result is another one when angles are measured in something
    /// else.
    pub fn has_angles(&self) -> bool {
        const OF_ANGLES: [&str; 6] = ["sin", "cos", "tan", "asin", "acos", "atan"];
        let pieces = line::pieces(&self.term, matches!(self.value, Value::Whole(_)));
        pieces.iter().any(|piece| {
            piece.kind == Kind::Function && OF_ANGLES.iter().any(|name| self.term[piece.from..piece.to].eq_ignore_ascii_case(name))
        })
    }
}

/// What the keys of a calculator know of each other.
#[derive(Clone, Debug, Default)]
pub struct Pad {
    mode: Mode,
    base: Base,
    state: State,
    /// The last result of the calculator for programmers.
    whole_ans: i64,
    /// Whether the memory holds something.
    remembers: bool,
    /// The line as `=` left it, and what came of it. It holds as long as nothing
    /// on the line is changed.
    last: Option<(String, Result<Value, CalcError>)>,
    /// The terms that were worked out, the oldest first.
    terms: Vec<Worked>,
    /// The one of them that was brought back, and what was on the line before.
    back: Option<(usize, String)>,
}

/// A value as it is written: a number in the language in use, a whole number in
/// a base.
fn shown_in(value: Value, base: Base) -> String {
    match value {
        Value::Number(number) => number.shown(locale()),
        Value::Whole(number) => base.written(number),
    }
}

impl Pad {
    pub fn new() -> Self {
        Self::default()
    }

    // --- What kind of calculator it is -------------------------------------------

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn base(&self) -> Base {
        self.base
    }

    pub fn angle(&self) -> Angle {
        self.state.angle
    }

    fn whole(&self) -> bool {
        self.mode == Mode::Programmer
    }

    /// Makes it another calculator. Between the one for numbers and the one for
    /// whole numbers only the value on the line goes along, because each knows
    /// words and signs that the other does not have.
    pub fn set_mode(&mut self, mode: Mode, line: &str) -> Option<Put> {
        let value = self.value(line);
        let was_whole = self.whole();
        self.mode = mode;
        if self.whole() == was_whole {
            return None;
        }
        let value = match value {
            Some(Value::Number(number)) => number.whole_part().map(Value::Whole),
            Some(Value::Whole(number)) => Some(Value::Number(Decimal::from(number))),
            None => None,
        };
        self.back = None;
        self.last = None;
        let text = value.map(|value| self.text_of(value)).unwrap_or_default();
        if let Some(value) = value {
            self.set_ans(value);
            self.last = Some((text.clone(), Ok(value)));
        }
        Some(Put::new(0..line.len(), text))
    }

    /// Measures angles in something else.
    pub fn set_angle(&mut self, angle: Angle) {
        if angle != self.state.angle {
            self.state.angle = angle;
            self.last = None;
        }
    }

    /// Writes whole numbers in another base, those on the line as well.
    pub fn set_base(&mut self, base: Base, line: &str) -> Option<Put> {
        let from = core::mem::replace(&mut self.base, base);
        if from == base || !self.whole() {
            return None;
        }
        let text = programmer::rewritten(line, from, base);
        if let Some((last, _)) = self.last.as_mut().filter(|(last, _)| last == line) {
            last.clone_from(&text);
        }
        Some(Put::new(0..line.len(), text))
    }

    // --- What is on the line -------------------------------------------------------

    /// What there is to show below the line.
    pub fn shown(&self, line: &str) -> Shown {
        match &self.last {
            Some((last, Ok(value))) if last == line => return Shown::Result(*value),
            Some((last, Err(error))) if last == line => return Shown::Error(*error),
            _ => {}
        }
        match self.work_out(&self.closed(line)) {
            Ok(value) => Shown::Preview(value),
            Err(_) => Shown::Nothing,
        }
    }

    /// The value of the line, ready or not.
    fn value(&self, line: &str) -> Option<Value> {
        match self.shown(line) {
            Shown::Preview(value) | Shown::Result(value) => Some(value),
            Shown::Nothing | Shown::Error(_) => None,
        }
    }

    /// What the value of the line looks like, for the screen and the clipboard.
    pub fn written(&self, value: Value) -> String {
        shown_in(value, self.base)
    }

    fn pieces(&self, line: &str) -> Vec<Piece> {
        line::pieces(line, self.whole())
    }

    /// The line with the brackets closed that are still open.
    fn closed(&self, line: &str) -> String {
        let mut closed = String::from(line);
        closed.extend(core::iter::repeat_n(')', line::open_brackets(&self.pieces(line))));
        closed
    }

    fn work_out(&self, term: &str) -> Result<Value, CalcError> {
        if self.whole() {
            programmer::eval(term, self.base, self.whole_ans).map(Value::Whole)
        } else {
            eval(term, &self.state).map(Value::Number)
        }
    }

    fn set_ans(&mut self, value: Value) {
        match value {
            Value::Number(number) => self.state.ans = number,
            Value::Whole(number) => self.whole_ans = number,
        }
    }

    /// A value as a text that means the same when it is worked out again. A
    /// number has more digits than are shown, and a third of one times three
    /// is to stay one: it goes by its name then.
    fn text_of(&self, value: Value) -> String {
        let text = self.written(value);
        match value {
            Value::Number(number) if eval(&text, &self.state) != Ok(number) => {
                let name = if number == self.state.ans { "ans" } else { "mem" };
                String::from(name)
            }
            _ => text,
        }
    }

    // --- Keys ------------------------------------------------------------------------

    /// The line was changed by something else than a key of the pad: it says this
    /// now.
    pub fn changed(&mut self, line: &str) {
        if self.last.as_ref().is_some_and(|(last, _)| last != line) {
            self.last = None;
        }
    }

    /// A key was pressed. `selected` are the bytes of the line that are chosen,
    /// or the place of the caret. `None` if the key changes nothing.
    pub fn press(&mut self, key: Key<'_>, line: &str, selected: Range<usize>) -> Option<Put> {
        match key {
            Key::Equals => return self.equals(line),
            Key::Clear => {
                self.last = None;
                return (!line.is_empty()).then(|| Put::new(0..line.len(), String::new()));
            }
            _ => {}
        }
        // Behind a result a key goes on with it, or begins a new term.
        let put = if let Shown::Result(value) = self.shown(line)
            && selected == (line.len()..line.len())
            && !matches!(key, Key::Back | Key::Close | Key::Separator)
        {
            let front = if goes_on(key) { self.front_of(key, value) } else { String::new() };
            let put = self.put(key, &front, front.len()..front.len())?;
            Put::new(0..line.len(), put.on(&front))
        } else {
            self.put(key, line, selected)?
        };
        self.changed(&put.on(line));
        Some(put)
    }

    /// A result, as what a key goes on with.
    fn front_of(&self, key: Key<'_>, value: Value) -> String {
        let text = self.text_of(value);
        let is_power = matches!(key, Key::Typed('^')) || matches!(key, Key::Operator(sign) if sign.starts_with('^'));
        // -5^2 is -25, and here the square of -5 is meant.
        if is_power && text.starts_with('-') { alloc::format!("({text})") } else { text }
    }

    /// What a key does to a line that somebody is typing.
    fn put(&self, key: Key<'_>, line: &str, selected: Range<usize>) -> Option<Put> {
        let before = &line[..selected.start];
        let pieces = self.pieces(before);
        let value = line::last_value(&pieces).map(|value| (value.start, pieces[value.start].from));
        let last = pieces.last().map(|piece| (piece.kind, &before[piece.from..]));
        let nothing_chosen = selected.is_empty();
        let chosen = &line[selected.clone()];
        // What goes between a value and one that follows it.
        let times = |needed: bool| if needed { "\u{d7}" } else { "" };
        // A name, between the value in front of it and the one behind it.
        let named = |name: &str| {
            let behind = line[selected.end..].starts_with(|ch: char| ch.is_alphanumeric() || matches!(ch, '(' | '.' | ','));
            alloc::format!("{}{name}{}", times(value.is_some()), times(behind))
        };
        let text = match key {
            Key::Equals | Key::Clear => return None,
            Key::Back => {
                let from = if nothing_chosen { before.char_indices().next_back()?.0 } else { selected.start };
                return Some(Put::new(from..selected.end, String::new()));
            }
            Key::Digit(digit) => {
                let behind = matches!(last, Some((Kind::Close | Kind::Name | Kind::Percent, _)));
                alloc::format!("{}{digit}", times(behind))
            }
            Key::Point => {
                let sign = sign_of(locale());
                match last {
                    // One is enough.
                    Some((Kind::Begun, _)) => return None,
                    Some((Kind::Number, number)) if number.contains(['.', ',', 'e', 'E']) => return None,
                    Some((Kind::Number, number)) if !number.ends_with(' ') => sign,
                    _ => alloc::format!("{}0{sign}", times(value.is_some())),
                }
            }
            Key::Exponent => match last {
                Some((Kind::Begun, _)) => return None,
                Some((Kind::Number, number)) if number.contains(['e', 'E']) => return None,
                Some((Kind::Number, _)) => String::from("e"),
                _ => alloc::format!("{}1e", times(value.is_some())),
            },
            Key::Name(name) => named(name),
            Key::Recall => named(&self.memory()?),
            Key::Open => alloc::format!("{}(", times(value.is_some())),
            Key::Close => String::from(")"),
            Key::Separator => String::from("; "),
            // Blanks around a word, but not two of them.
            Key::Operator(sign) if before.is_empty() || before.ends_with(' ') => String::from(sign.trim_start()),
            Key::Operator(sign) => String::from(sign),
            Key::Function(name) if nothing_chosen => match value {
                Some((_, from)) => return Some(Put::new(from..selected.end, given_to(name, &before[from..]))),
                None if name == "not" => String::from("not "),
                None => alloc::format!("{name}("),
            },
            Key::Function(name) => given_to(name, chosen),
            Key::Negate if !nothing_chosen => alloc::format!("-({chosen})"),
            // That of the power of ten.
            Key::Negate if matches!(last, Some((Kind::Begun, _))) => {
                let digits = before.trim_end_matches(['+', '-']);
                let sign = if before.ends_with('-') { "" } else { "-" };
                return Some(Put::new(digits.len()..selected.end, String::from(sign)));
            }
            Key::Negate => {
                let (place, from) = value.unwrap_or((pieces.len(), before.len()));
                let sign = place.checked_sub(1).map(|place| pieces[place]).filter(|piece| {
                    piece.kind == Kind::Sign && !before[piece.from..].starts_with('+')
                });
                let (from, front) = sign.map_or((from, "-"), |sign| (sign.from, ""));
                let behind = sign.map_or(from, |sign| sign.to);
                return Some(Put::new(from..selected.end, alloc::format!("{front}{}", &before[behind..])));
            }
            Key::Typed(ch) => String::from(ch),
            Key::Pasted(text) => pasted(text, self.whole().then_some(self.base)),
        };
        Some(Put::new(selected, text))
    }

    /// `=`: the term is worked out, and what comes of it is remembered.
    fn equals(&mut self, line: &str) -> Option<Put> {
        if line.trim().is_empty() || self.last.as_ref().is_some_and(|(last, _)| last == line) {
            return None;
        }
        let closed = self.closed(line);
        let outcome = self.work_out(&closed);
        let caret = match outcome {
            Ok(value) => {
                self.set_ans(value);
                self.remember(Worked { term: closed.clone(), value, base: self.base, angle: self.state.angle });
                closed.len()
            }
            Err(error) => error.at,
        };
        self.last = Some((closed.clone(), outcome));
        self.back = None;
        Some(Put { range: line.len()..line.len(), text: String::from(&closed[line.len()..]), caret })
    }

    // --- The terms before ----------------------------------------------------------------

    fn remember(&mut self, worked: Worked) {
        if self.terms.last() == Some(&worked) {
            return;
        }
        if self.terms.len() == MAX_TERMS {
            self.terms.remove(0);
        }
        self.terms.push(worked);
    }

    /// The terms that were worked out by a calculator of this kind, the oldest
    /// first: a term of whole numbers says nothing to the other one.
    pub fn terms(&self) -> impl DoubleEndedIterator<Item = &Worked> {
        let whole = self.whole();
        self.terms.iter().filter(move |worked| matches!(worked.value, Value::Whole(_)) == whole)
    }

    pub fn forget_terms(&mut self) {
        self.terms.clear();
        self.back = None;
    }

    /// Brings back one of [`Self::terms`], with its result, and with the base or
    /// the angles it was worked out in.
    pub fn bring_back(&mut self, index: usize, line: &str) -> Option<Put> {
        let worked = self.terms().nth(index)?.clone();
        let before = self.back.take().map_or_else(|| String::from(line), |(_, before)| before);
        self.back = Some((index, before));
        self.base = worked.base;
        self.state.angle = worked.angle;
        self.set_ans(worked.value);
        self.last = Some((worked.term.clone(), Ok(worked.value)));
        Some(Put::new(0..line.len(), worked.term))
    }

    /// Goes to the term before the one that is on the line, or to the one after
    /// it, and behind the last one to what was being typed.
    pub fn step(&mut self, earlier: bool, line: &str) -> Option<Put> {
        let is_there = |index: usize| self.terms().nth(index).is_some_and(|worked| worked.term == line);
        let count = self.terms().count();
        let brought_back = self.back.as_ref().map(|(index, _)| *index).filter(|&index| is_there(index));
        let here = brought_back.or_else(|| {
            // The one that was worked out just now is on the line already.
            count.checked_sub(1).filter(|&last| is_there(last) && matches!(self.shown(line), Shown::Result(_)))
        });
        if brought_back.is_none() {
            self.back = None;
        }
        match (here, earlier) {
            (Some(here), true) => self.bring_back(here.checked_sub(1)?, line),
            (None, true) => self.bring_back(count.checked_sub(1)?, line),
            (Some(here), false) if here + 1 < count => self.bring_back(here + 1, line),
            (_, false) => {
                let (_, before) = self.back.take()?;
                self.last = None;
                Some(Put::new(0..line.len(), before))
            }
        }
    }

    // --- The memory ------------------------------------------------------------------------

    /// What the memory holds; `None` if it holds nothing, or nothing that this
    /// calculator has a number for.
    pub fn held(&self) -> Option<Value> {
        let number = self.remembers.then_some(self.state.mem)?;
        Some(if self.whole() { Value::Whole(number.whole_part()?) } else { Value::Number(number) })
    }

    /// What the memory holds, as it is put on the line.
    fn memory(&self) -> Option<String> {
        self.held().map(|value| self.text_of(value))
    }

    /// Does something to the memory, with the value of the line. Returns whether
    /// it could be done.
    pub fn remember_value(&mut self, what: Memory, line: &str) -> bool {
        if what == Memory::Clear {
            self.state.mem = Decimal::ZERO;
            return core::mem::take(&mut self.remembers);
        }
        let number = match self.value(line) {
            Some(Value::Number(number)) => number,
            Some(Value::Whole(number)) => Decimal::from(number),
            None => return false,
        };
        let sum = match what {
            Memory::Plus => self.state.mem.plus(number),
            Memory::Minus => self.state.mem.minus(number),
            _ => Ok(number),
        };
        if let Ok(sum) = sum {
            self.state.mem = sum;
            self.remembers = true;
        }
        sum.is_ok()
    }
}

/// Whether a key goes on with the result that is shown.
fn goes_on(key: Key<'_>) -> bool {
    let is_operator =
        |ch: char| matches!(ch, '+' | '-' | '*' | '/' | '%' | '^' | '<' | '>' | ' ' | '\u{d7}' | '\u{f7}' | '\u{2212}');
    match key {
        Key::Operator(_) | Key::Function(_) | Key::Negate => true,
        Key::Typed(ch) => is_operator(ch),
        _ => false,
    }
}

/// A value, given to a function. One that takes two waits for the second.
fn given_to(name: &str, value: &str) -> String {
    let value = value.trim();
    match name {
        "root" => alloc::format!("root({value}; "),
        "not" if value.contains(' ') && !value.starts_with('(') => alloc::format!("not ({value})"),
        "not" => alloc::format!("not {value}"),
        // The brackets that are there will do.
        _ if in_brackets(value) => alloc::format!("{name}{value}"),
        _ => alloc::format!("{name}({value})"),
    }
}

/// Whether one pair of brackets is around all of a text.
fn in_brackets(text: &str) -> bool {
    let mut open = 0;
    let closed = text.char_indices().find_map(|(at, ch)| {
        match ch {
            '(' => open += 1,
            ')' => open -= 1,
            _ => {}
        }
        (open == 0).then_some(at)
    });
    text.starts_with('(') && closed == Some(text.len() - 1)
}

/// A text from the clipboard. A number that has its digits in groups comes
/// without them: `1,234.50` and `1.234,50` are the same number, and which sign is
/// which can be seen. With a single sign that cannot be seen, and it is the
/// decimal one, as it is when it is typed. `base` is that of whole numbers, whose
/// groups have blanks between them.
fn pasted(text: &str, base: Option<Base>) -> String {
    let text = text.trim();
    let is_blank = |ch: char| ch.is_whitespace() || matches!(ch, '\'' | '\u{2019}' | '_');
    let plain = |groups: &[char]| text.chars().filter(|&ch| !is_blank(ch) && !groups.contains(&ch)).collect::<String>();
    if let Some(base) = base {
        let digits = plain(&[]);
        let is_number = programmer::eval(&digits, base, 0).is_ok() && digits.chars().all(|ch| ch.is_ascii_alphanumeric());
        return if is_number { digits } else { String::from(text) };
    }
    let places = |sign: char| text.matches(sign).count();
    // The sign between the groups, if there is one: the one that comes first of
    // two, or the only one if it is there more than once.
    let group = match (text.find('.'), text.find(',')) {
        (Some(point), Some(comma)) => Some(if point < comma { '.' } else { ',' }),
        (Some(_), None) if places('.') > 1 => Some('.'),
        (None, Some(_)) if places(',') > 1 => Some(','),
        _ => None,
    };
    let unsigned = text.trim_start_matches(['+', '-', '\u{2212}']).trim_start();
    let whole = match group {
        Some('.') => unsigned.split(',').next(),
        Some(_) => unsigned.split('.').next(),
        None => unsigned.split(['.', ',']).next(),
    };
    // Between one to three digits and groups of three, and nowhere else.
    let mut groups = whole.unwrap_or_default().split(|ch: char| is_blank(ch) || Some(ch) == group);
    let first = groups.next().unwrap_or_default();
    let mut count = 0;
    let fit = first.len() <= 3
        && groups.all(|digits| {
            count += 1;
            digits.len() == 3 && digits.bytes().all(|byte| byte.is_ascii_digit())
        });
    let digits = plain(group.as_slice());
    let is_number = digits.trim_start_matches(['+', '-', '\u{2212}']).starts_with(|ch: char| ch.is_ascii_digit())
        && digits.chars().all(|ch| ch.is_ascii_digit() || matches!(ch, '.' | ',' | '+' | '-' | '\u{2212}' | 'e' | 'E'))
        && eval(&digits, &State::default()).is_ok();
    if count > 0 && fit && is_number { digits } else { String::from(text) }
}

// --- Where the keys are -------------------------------------------------------------------

/// A key as it stands in a [`layout`]: what is written on it, and what it does.
pub type Labelled = (&'static str, Key<'static>);

use Key::{Clear, Close, Digit, Equals, Exponent, Function, Name, Negate, Open, Operator, Point, Separator};

const STANDARD: [&[Labelled]; 6] = [
    &[("AC", Clear), ("(", Open), (")", Close), ("", Key::Back)],
    &[("%", Operator("%")), ("x\u{b2}", Operator("^2")), ("\u{221a}", Function("sqrt")), ("\u{f7}", Operator("\u{f7}"))],
    &[("7", Digit('7')), ("8", Digit('8')), ("9", Digit('9')), ("\u{d7}", Operator("\u{d7}"))],
    &[("4", Digit('4')), ("5", Digit('5')), ("6", Digit('6')), ("\u{2013}", Operator("-"))],
    &[("1", Digit('1')), ("2", Digit('2')), ("3", Digit('3')), ("+", Operator("+"))],
    &[("\u{b1}", Negate), ("0", Digit('0')), (".", Point), ("=", Equals)],
];

const SCIENTIFIC: [&[Labelled]; 7] = [
    &[
        ("sin", Function("sin")),
        ("cos", Function("cos")),
        ("tan", Function("tan")),
        ("ln", Function("ln")),
        ("log", Function("log")),
        ("exp", Function("exp")),
    ],
    &[
        ("asin", Function("asin")),
        ("acos", Function("acos")),
        ("atan", Function("atan")),
        ("\u{221a}", Function("sqrt")),
        ("\u{b3}\u{221a}", Function("cbrt")),
        ("\u{207f}\u{221a}", Function("root")),
    ],
    &[
        ("x\u{b2}", Operator("^2")),
        ("x\u{207f}", Operator("^")),
        ("EE", Exponent),
        ("\u{3c0}", Name("pi")),
        ("e", Name("e")),
        ("ans", Name("ans")),
    ],
    &[("7", Digit('7')), ("8", Digit('8')), ("9", Digit('9')), ("(", Open), (")", Close), ("AC", Clear)],
    &[
        ("4", Digit('4')),
        ("5", Digit('5')),
        ("6", Digit('6')),
        ("\u{d7}", Operator("\u{d7}")),
        ("\u{f7}", Operator("\u{f7}")),
        ("", Key::Back),
    ],
    &[
        ("1", Digit('1')),
        ("2", Digit('2')),
        ("3", Digit('3')),
        ("+", Operator("+")),
        ("\u{2013}", Operator("-")),
        ("mod", Operator(" mod ")),
    ],
    &[("\u{b1}", Negate), ("0", Digit('0')), (".", Point), ("%", Operator("%")), (";", Separator), ("=", Equals)],
];

const PROGRAMMER: [&[Labelled]; 6] = [
    &[
        ("D", Digit('D')),
        ("E", Digit('E')),
        ("F", Digit('F')),
        ("and", Operator(" and ")),
        ("or", Operator(" or ")),
        ("xor", Operator(" xor ")),
    ],
    &[
        ("A", Digit('A')),
        ("B", Digit('B')),
        ("C", Digit('C')),
        ("<<", Operator(" << ")),
        (">>", Operator(" >> ")),
        ("not", Function("not")),
    ],
    &[("7", Digit('7')), ("8", Digit('8')), ("9", Digit('9')), ("(", Open), (")", Close), ("AC", Clear)],
    &[
        ("4", Digit('4')),
        ("5", Digit('5')),
        ("6", Digit('6')),
        ("\u{d7}", Operator("\u{d7}")),
        ("\u{f7}", Operator("\u{f7}")),
        ("", Key::Back),
    ],
    &[
        ("1", Digit('1')),
        ("2", Digit('2')),
        ("3", Digit('3')),
        ("+", Operator("+")),
        ("\u{2013}", Operator("-")),
        ("mod", Operator(" mod ")),
    ],
    // The last one is as wide as three.
    &[("\u{b1}", Negate), ("0", Digit('0')), ("ans", Name("ans")), ("=", Equals)],
];

/// The keys of a calculator in rows, from the top: the digits below on the left,
/// the operators on the right, `=` in the lower right corner. The key that takes
/// a character away has a picture and no words. Where a row has fewer keys than
/// the others, its last one takes the room of those that are missing.
pub fn layout(mode: Mode) -> &'static [&'static [Labelled]] {
    match mode {
        Mode::Standard => &STANDARD,
        Mode::Scientific => &SCIENTIFIC,
        Mode::Programmer => &PROGRAMMER,
    }
}

/// What is written on a key. The decimal sign is that of the language in use.
pub fn label(key: &Labelled) -> String {
    match key {
        (_, Point) => sign_of(locale()),
        (label, _) => String::from(*label),
    }
}

impl Pad {
    /// Whether a key can be used: a digit is one of the base, and the memory
    /// holds something to recall.
    pub fn is_usable(&self, key: Key<'_>) -> bool {
        match key {
            Digit(digit) if self.whole() => self.base.has_digit(digit),
            Key::Recall => self.memory().is_some(),
            _ => true,
        }
    }
}

#[cfg(test)]
mod tests;
