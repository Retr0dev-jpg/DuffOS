//! Takes text apart into words and signs, the way a POSIX shell does.
//!
//! What a word stands for is not found out here: a word is kept in parts,
//! some of which only get their text when the command runs
//! ([`crate::expand`]).
//!
//! * `'...'` takes everything up to the next `'` as it is;
//! * `"..."` does so too, except that `$` and `` ` `` keep their meaning,
//!   and a `\` in front of one of these, of `"` or of `\` takes it away;
//! * outside of quotes, a `\` takes the meaning from a character that has
//!   one. In front of any other it stays, so that a path typed the way
//!   Windows writes it is refused as what it is, and not read as another.

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::OnceCell;
use core::mem;

use crate::syntax::{Node, PART_BYTES, Parser, SyntaxError, What};

/// A word of a command, in the parts it was written in.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Word {
    pub parts: Vec<Part>,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Part {
    /// Text outside of quotes, in which `*`, `?` and `[` make a pattern.
    Plain(String),
    /// Text that stands for itself. It may be empty: `""` is a word.
    Quoted(String),
    /// What `$` or `${` names.
    Value { of: Name, how: How, quoted: bool },
    /// `$(...)`: what these commands write. `None` if there are none.
    Output { of: Option<Rc<Node>>, quoted: bool },
    /// `$((...))`: a term to be worked out.
    Sum { term: Word, quoted: bool },
}

/// What stands behind a `$`.
#[derive(Debug, PartialEq)]
pub(crate) enum Name {
    Variable(String),
    /// `$0`, `$1`...
    Argument(usize),
    /// `$@`: all arguments, each a word of its own.
    Each,
    /// `$*`: all arguments, in quotes one word.
    All,
    /// `$#`: how many arguments there are.
    Count,
    /// `$?`: how the last command ended.
    Status,
    /// `$$`: the number of the program the shell runs in.
    Program,
    /// `$!`: the number of the last program in the background.
    Background,
    /// `$-`: what was switched on with `set`.
    Switches,
}

/// What is done with a value. With `empty`, which is a `:` in the text, an
/// empty value counts as none.
#[derive(Debug, PartialEq)]
pub(crate) enum How {
    Plain,
    /// `${#x}`
    Length,
    /// `${x:-word}`: the word in place of a value that is not there.
    Default { empty: bool, word: Word },
    /// `${x:=word}`: the same, and the variable has it from then on.
    Assign { empty: bool, word: Word },
    /// `${x:?word}`: an error with these words if there is no value.
    Complain { empty: bool, word: Word },
    /// `${x:+word}`: the word if there is a value.
    Instead { empty: bool, word: Word },
    /// `${x#pattern}`, `${x%pattern}`: without what matches at the
    /// beginning or at the end, the shortest piece or the longest.
    Cut { end: bool, longest: bool, pattern: Word },
}

/// A word or a sign.
#[derive(Debug, PartialEq)]
pub(crate) enum Token {
    Word(Word),
    /// `<`, `2>`, `>>`...
    Move { stream: Option<u8>, sign: MoveSign },
    /// `;`
    Semicolon,
    /// `;;`
    DoubleSemicolon,
    /// `&`
    Ampersand,
    /// `&&`
    And,
    /// `||`
    Or,
    /// `|`
    Pipe,
    /// `(`
    Open,
    /// `)`
    Close,
    Newline,
    /// The text is over.
    End,
}

/// The signs that send input or output somewhere else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MoveSign {
    /// `<`
    From,
    /// `<<`, and with `tabs` `<<-`, which leaves out the tabs a line of the
    /// text begins with.
    Here { tabs: bool },
    /// `>`
    To,
    /// `>>`
    Append,
    /// `&>`
    BothTo,
    /// `>&`
    SameAs,
}

/// A text behind `<<` whose lines have not come yet.
pub(crate) struct Awaited {
    /// The line that ends it.
    pub end: String,
    /// That line was written in quotes: nothing in the text has a meaning.
    pub literal: bool,
    pub tabs: bool,
    /// Where the text goes.
    pub text: Rc<OnceCell<Word>>,
}

/// What ends a run of text in which `$` has its meaning and nothing else.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Until {
    /// The closing `"`.
    Quote,
    /// The closing `}` of a `${` that is in quotes itself.
    Brace,
    /// The closing `))` of a term.
    Sum,
    /// The end of the text.
    End,
}

/// The characters from which a `\` in front of them takes a meaning.
const WITH_MEANING: &str = " \t'\"\\$`|&;<>()*?[]#~{}!=";

/// Whether a text can be the name of a variable or of a function.
pub(crate) fn is_name(text: &str) -> bool {
    text.starts_with(begins_a_name) && text.chars().all(belongs_to_a_name)
}

fn begins_a_name(ch: char) -> bool {
    ch.is_ascii_alphabetic() || ch == '_'
}

fn belongs_to_a_name(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

impl Word {
    /// The text of a word without quotes and without anything that is
    /// only known when the command runs. The words of the language have to
    /// be written like that.
    pub fn plain(&self) -> Option<&str> {
        match &self.parts[..] {
            [Part::Plain(text)] => Some(text),
            _ => None,
        }
    }

    /// Whether nobody notices when it is looked up twice what the word stands
    /// for: it runs no command and changes no variable.
    pub fn is_harmless(&self) -> bool {
        let is_harmless = |part: &Part| matches!(part, Part::Plain(_) | Part::Quoted(_) | Part::Value { how: How::Plain, .. });
        self.parts.iter().all(is_harmless)
    }

    /// The text of a word in which nothing is to be put in, and whether any
    /// of it was in quotes.
    pub fn fixed(&self) -> Option<(String, bool)> {
        let mut whole = String::new();
        let mut quoted = false;
        for part in &self.parts {
            match part {
                Part::Plain(text) => whole.push_str(text),
                Part::Quoted(text) => {
                    whole.push_str(text);
                    quoted = true;
                }
                _ => return None,
            }
        }
        Some((whole, quoted))
    }

    /// Takes `name=` off the beginning, if the word begins with that: the
    /// name, and the word that is left.
    pub fn split_assignment(self) -> Result<(String, Word), Word> {
        let sign = match self.parts.first() {
            Some(Part::Plain(text)) => text.find('=').filter(|&sign| is_name(&text[..sign])),
            _ => None,
        };
        let Some(sign) = sign else {
            return Err(self);
        };
        let mut parts = self.parts.into_iter();
        let Some(Part::Plain(text)) = parts.next() else {
            return Err(Word { parts: parts.collect() });
        };
        let mut value = Vec::new();
        push_plain(&mut value, &text[sign + 1..]);
        value.extend(parts);
        Ok((String::from(&text[..sign]), Word { parts: value }))
    }
}

fn push_plain(parts: &mut Vec<Part>, text: &str) {
    if text.is_empty() {
        return;
    }
    match parts.last_mut() {
        Some(Part::Plain(before)) => before.push_str(text),
        _ => parts.push(Part::Plain(text.into())),
    }
}

fn push_quoted(parts: &mut Vec<Part>, text: &str) {
    match parts.last_mut() {
        Some(Part::Quoted(before)) => before.push_str(text),
        _ => parts.push(Part::Quoted(text.into())),
    }
}

fn push_char(parts: &mut Vec<Part>, ch: char, quoted: bool) {
    let mut buffer = [0; 4];
    let text = ch.encode_utf8(&mut buffer);
    if quoted { push_quoted(parts, text) } else { push_plain(parts, text) }
}

impl Parser<'_> {
    fn rest(&self) -> &str {
        &self.text[self.at..]
    }

    fn peek_char(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn next_char(&mut self) -> Option<char> {
        let ch = self.peek_char()?;
        self.at += ch.len_utf8();
        if ch == '\n' {
            self.line += 1;
        }
        Some(ch)
    }

    /// Takes the text if it comes next.
    fn take(&mut self, text: &str) -> bool {
        let there = self.rest().starts_with(text);
        if there {
            self.at += text.len();
            self.line += text.matches('\n').count() as u32;
        }
        there
    }

    /// Passes over what stands between words: blanks, the end of a line
    /// with a `\` in front of it, and a remark.
    pub fn skip_blanks(&mut self) {
        while self.take(" ") || self.take("\t") || self.take("\\\n") {}
        if self.peek_char() == Some('#') {
            self.at += self.rest().find('\n').unwrap_or(self.rest().len());
        }
    }

    /// The next word or sign. What stands in front of it was passed over.
    pub fn read_token(&mut self) -> Result<Token, SyntaxError> {
        let Some(ch) = self.peek_char() else {
            if let Some(awaited) = self.awaited.first() {
                return Err(self.error(What::NoHereEnd(awaited.end.clone())));
            }
            return Ok(Token::End);
        };
        // The longer signs come before those they begin with.
        for (sign, token) in [
            ("\n", Token::Newline),
            (";;", Token::DoubleSemicolon),
            (";", Token::Semicolon),
            ("&&", Token::And),
            ("||", Token::Or),
            ("|", Token::Pipe),
            ("(", Token::Open),
            (")", Token::Close),
        ] {
            if self.take(sign) {
                if token == Token::Newline {
                    self.read_awaited()?;
                }
                return Ok(token);
            }
        }
        // A number belongs to the sign that stands right behind it.
        let digits = self.rest().bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 && self.rest()[digits..].starts_with(['<', '>']) {
            let number = &self.rest()[..digits];
            let stream = match number {
                "0" | "1" | "2" => number.as_bytes()[0] - b'0',
                _ => return Err(self.error(What::Stream(number.into()))),
            };
            self.at += digits;
            return Ok(self.sign_of_move(Some(stream)));
        }
        match ch {
            '<' | '>' => Ok(self.sign_of_move(None)),
            '&' if self.rest().starts_with("&>") => Ok(self.sign_of_move(None)),
            '&' => {
                self.next_char();
                Ok(Token::Ampersand)
            }
            _ => {
                let mut parts = Vec::new();
                self.unquoted(&mut parts, false)?;
                Ok(Token::Word(Word { parts }))
            }
        }
    }

    fn sign_of_move(&mut self, stream: Option<u8>) -> Token {
        for (sign, meaning) in [
            ("&>", MoveSign::BothTo),
            ("<<-", MoveSign::Here { tabs: true }),
            ("<<", MoveSign::Here { tabs: false }),
            (">>", MoveSign::Append),
            (">&", MoveSign::SameAs),
            (">", MoveSign::To),
        ] {
            if self.take(sign) {
                return Token::Move { stream, sign: meaning };
            }
        }
        self.next_char();
        Token::Move {
            stream,
            sign: MoveSign::From,
        }
    }

    /// Reads on to the end of a word, or with `braces` to the `}` that
    /// closes a `${`, between which blanks and signs are text.
    fn unquoted(&mut self, parts: &mut Vec<Part>, braces: bool) -> Result<(), SyntaxError> {
        let line = self.line;
        while let Some(ch) = self.peek_char() {
            match ch {
                '}' if braces => {
                    self.next_char();
                    return Ok(());
                }
                ' ' | '\t' | '\n' | '|' | '&' | ';' | '<' | '>' | '(' | ')' if !braces => return Ok(()),
                '\'' => {
                    self.charge(PART_BYTES)?;
                    self.next_char();
                    let Some(length) = self.rest().find('\'') else {
                        return Err(self.error(What::NotClosed('\'')));
                    };
                    let text = &self.text[self.at..self.at + length];
                    push_quoted(parts, text);
                    self.line += text.matches('\n').count() as u32;
                    self.at += length + 1;
                }
                '"' => {
                    self.charge(PART_BYTES)?;
                    self.next_char();
                    let before = parts.len();
                    self.quoted(parts, Until::Quote)?;
                    // Quotes with nothing in them are a word too.
                    if parts.len() == before {
                        push_quoted(parts, "");
                    }
                }
                '\\' => {
                    self.charge(PART_BYTES)?;
                    self.next_char();
                    match self.next_char() {
                        // The end of a line goes, and the word goes on.
                        Some('\n') => {}
                        Some(ch) => {
                            if !WITH_MEANING.contains(ch) {
                                push_quoted(parts, "\\");
                            }
                            push_char(parts, ch, true);
                        }
                        None => return Err(self.error(What::NothingFollows)),
                    }
                }
                '$' => self.behind_a_dollar(parts, false)?,
                '`' => self.backquoted(parts, false)?,
                ch => {
                    self.next_char();
                    push_char(parts, ch, false);
                }
            }
        }
        if braces { Err(SyntaxError { line, what: What::NotClosed('}') }) } else { Ok(()) }
    }

    /// Reads on to the end of what `until` says. Everything is text but
    /// for `$`, `` ` `` and what a `\` takes the meaning from.
    fn quoted(&mut self, parts: &mut Vec<Part>, until: Until) -> Result<(), SyntaxError> {
        let line = self.line;
        // Brackets inside of a term.
        let mut open = 0usize;
        while let Some(ch) = self.peek_char() {
            match (ch, until) {
                ('"', Until::Quote) | ('}', Until::Brace) => {
                    self.next_char();
                    return Ok(());
                }
                // Quotes inside of quotes: there is nothing left to quote.
                ('"', Until::Brace) => {
                    self.next_char();
                }
                (')', Until::Sum) if open == 0 => {
                    // That there are two of them was looked at before.
                    self.take("))");
                    return Ok(());
                }
                ('(' | ')', Until::Sum) => {
                    self.next_char();
                    open = if ch == '(' { open + 1 } else { open - 1 };
                    push_char(parts, ch, true);
                }
                ('\\', _) => {
                    self.next_char();
                    match self.peek_char() {
                        Some('\n') => {
                            self.next_char();
                        }
                        Some(ch)
                            if matches!(ch, '$' | '`' | '\\')
                                || ch == '"' && matches!(until, Until::Quote | Until::Brace)
                                || ch == '}' && until == Until::Brace =>
                        {
                            self.next_char();
                            push_char(parts, ch, true);
                        }
                        _ => push_quoted(parts, "\\"),
                    }
                }
                ('$', _) => self.behind_a_dollar(parts, true)?,
                ('`', _) => self.backquoted(parts, true)?,
                (ch, _) => {
                    self.next_char();
                    push_char(parts, ch, true);
                }
            }
        }
        let what = match until {
            Until::End => return Ok(()),
            Until::Quote => What::NotClosed('"'),
            Until::Brace => What::NotClosed('}'),
            Until::Sum => What::Open {
                open: "$((",
                line,
                close: "))",
            },
        };
        Err(SyntaxError { line, what })
    }

    /// Whether the `$((` in front of this place begins a term. `$((a); b)`
    /// does not: there the first `(` goes with commands that have one
    /// themselves. The text is only looked over, so that brackets in
    /// brackets are not read again and again. Those in quotes do not count:
    /// they belong to commands in the term.
    fn is_a_term(&self) -> bool {
        let mut open = 0usize;
        let mut chars = self.rest().char_indices();
        while let Some((at, ch)) = chars.next() {
            match ch {
                '\\' => {
                    chars.next();
                }
                '\'' | '"' if open > 0 => {
                    while let Some((_, other)) = chars.next()
                        && other != ch
                    {
                        if (ch, other) == ('"', '\\') {
                            chars.next();
                        }
                    }
                }
                '(' => open += 1,
                ')' if open == 0 => return self.rest()[at..].starts_with("))"),
                ')' => open -= 1,
                _ => {}
            }
        }
        // It is not finished, whatever it is.
        true
    }

    /// Reads what a `$` stands for, or the `$` itself.
    fn behind_a_dollar(&mut self, parts: &mut Vec<Part>, quoted: bool) -> Result<(), SyntaxError> {
        self.charge(PART_BYTES)?;
        self.next_char();
        if self.take("((") {
            if self.is_a_term() {
                let mut term = Vec::new();
                self.deeper(|parser| parser.quoted(&mut term, Until::Sum))?;
                parts.push(Part::Sum {
                    term: Word { parts: term },
                    quoted,
                });
                return Ok(());
            }
            self.at -= 1;
            return self.commands_in_a_word(parts, quoted);
        }
        if self.take("(") {
            return self.commands_in_a_word(parts, quoted);
        }
        if self.take("{") {
            return self.deeper(|parser| parser.in_braces(parts, quoted));
        }
        match self.name() {
            Some(of) => parts.push(Part::Value {
                of,
                how: How::Plain,
                quoted,
            }),
            None => push_char(parts, '$', quoted),
        }
        Ok(())
    }

    /// The name that comes next, as it can stand right behind a `$`.
    fn name(&mut self) -> Option<Name> {
        let ch = self.peek_char()?;
        if begins_a_name(ch) {
            let rest = self.rest();
            let length = rest.find(|ch| !belongs_to_a_name(ch)).unwrap_or(rest.len());
            let name = String::from(&rest[..length]);
            self.at += length;
            return Some(Name::Variable(name));
        }
        let name = match ch {
            '0'..='9' => Name::Argument(ch as usize - '0' as usize),
            '@' => Name::Each,
            '*' => Name::All,
            '#' => Name::Count,
            '?' => Name::Status,
            '$' => Name::Program,
            '!' => Name::Background,
            '-' => Name::Switches,
            _ => return None,
        };
        self.next_char();
        Some(name)
    }

    /// Reads what stands between `${` and `}`.
    fn in_braces(&mut self, parts: &mut Vec<Part>, quoted: bool) -> Result<(), SyntaxError> {
        let begin = self.at;
        // `${#}` is a number of arguments, `${#x}` a length.
        let length = self.rest().starts_with('#') && !self.rest().starts_with("#}");
        if length {
            self.next_char();
        }
        let name = match self.name() {
            // An argument with a number of two digits needs the braces.
            Some(Name::Argument(first)) => {
                let digits = self.rest().bytes().take_while(u8::is_ascii_digit).count();
                let more = &self.rest()[..digits];
                let number = more.bytes().try_fold(first, |number, digit| {
                    number.checked_mul(10)?.checked_add((digit - b'0') as usize)
                });
                self.at += digits;
                number.map(Name::Argument)
            }
            name => name,
        };
        let Some(of) = name else {
            return Err(self.not_understood(begin));
        };
        let how = if self.take("}") {
            if length { How::Length } else { How::Plain }
        } else if length {
            return Err(self.not_understood(begin));
        } else if let Some((end, longest)) = [("%%", true, true), ("%", true, false), ("##", false, true), ("#", false, false)]
            .into_iter()
            .find_map(|(sign, end, longest)| self.take(sign).then_some((end, longest)))
        {
            // A pattern is one inside of quotes too.
            let mut pattern = Vec::new();
            self.unquoted(&mut pattern, true)?;
            How::Cut {
                end,
                longest,
                pattern: Word { parts: pattern },
            }
        } else {
            let empty = self.take(":");
            let sign = self.next_char();
            if !matches!(sign, Some('-' | '=' | '?' | '+')) {
                return Err(self.not_understood(begin));
            }
            let mut word = Vec::new();
            if quoted { self.quoted(&mut word, Until::Brace)? } else { self.unquoted(&mut word, true)? }
            let word = Word { parts: word };
            match sign {
                Some('-') => How::Default { empty, word },
                Some('=') => How::Assign { empty, word },
                Some('?') => How::Complain { empty, word },
                _ => How::Instead { empty, word },
            }
        };
        parts.push(Part::Value { of, how, quoted });
        Ok(())
    }

    /// An error about a `${` whose inside begins at `begin`.
    fn not_understood(&self, begin: usize) -> SyntaxError {
        let rest = &self.text[begin..];
        match rest.find('}') {
            Some(length) => self.error(What::NotUnderstood(alloc::format!("${{{}}}", &rest[..length]))),
            None => self.error(What::NotClosed('}')),
        }
    }

    /// Reads the commands behind `$(` and the `)` that closes them.
    fn commands_in_a_word(&mut self, parts: &mut Vec<Part>, quoted: bool) -> Result<(), SyntaxError> {
        let line = self.line;
        // Texts behind `<<` that the line around waits for do not begin
        // inside of here.
        let awaited = mem::take(&mut self.awaited);
        let commands = self.list()?;
        match self.next_token()? {
            Token::Close => {}
            Token::End => {
                return Err(SyntaxError {
                    line,
                    what: What::Open {
                        open: "$(",
                        line,
                        close: ")",
                    },
                });
            }
            _ => return Err(self.unexpected()),
        }
        if let Some(missing) = self.awaited.first() {
            // Its lines would have to stand in front of the `)`.
            let what = What::NoHereEnd(missing.end.clone());
            return Err(self.error(What::Inside(Box::new(what))));
        }
        self.awaited = awaited;
        parts.push(Part::Output {
            of: commands.map(Rc::new),
            quoted,
        });
        Ok(())
    }

    /// Reads `` `...` ``, the older way to write `$(...)`: the text between
    /// them is taken out first, with a `\` less in front of `$`, `` ` `` and
    /// `\`, and then read as commands.
    fn backquoted(&mut self, parts: &mut Vec<Part>, quoted: bool) -> Result<(), SyntaxError> {
        self.charge(PART_BYTES)?;
        let line = self.line;
        self.next_char();
        let mut text = String::new();
        loop {
            match self.next_char() {
                Some('`') => break,
                Some('\\') => match self.peek_char() {
                    Some(ch) if matches!(ch, '$' | '`' | '\\') || ch == '"' && quoted => {
                        text.push(ch);
                        self.next_char();
                    }
                    _ => text.push('\\'),
                },
                Some(ch) => text.push(ch),
                None => {
                    return Err(SyntaxError {
                        line,
                        what: What::Open {
                            open: "`",
                            line,
                            close: "`",
                        },
                    });
                }
            }
        }
        let commands = self.deeper(|parser| parser.inside(&text, line, |inner| inner.whole()))?;
        parts.push(Part::Output {
            of: commands.map(Rc::new),
            quoted,
        });
        Ok(())
    }

    /// Reads the texts that the line that has just ended waits for.
    fn read_awaited(&mut self) -> Result<(), SyntaxError> {
        for awaited in mem::take(&mut self.awaited) {
            let first = self.line;
            let mut text = String::new();
            loop {
                if self.rest().is_empty() {
                    return Err(self.error(What::NoHereEnd(awaited.end)));
                }
                let length = self.rest().find('\n').map_or(self.rest().len(), |end| end + 1);
                let mut line = &self.text[self.at..self.at + length];
                self.at += length;
                self.line += 1;
                if awaited.tabs {
                    line = line.trim_start_matches('\t');
                }
                if line.strip_suffix('\n').unwrap_or(line) == awaited.end {
                    break;
                }
                text.push_str(line);
            }
            self.charge(2 * text.len())?;
            let mut parts = Vec::new();
            if awaited.literal {
                push_quoted(&mut parts, &text);
            } else {
                self.inside(&text, first, |parser| parser.quoted(&mut parts, Until::End))?;
            }
            // Nobody else has filled it: a sign waits for one text.
            let _ = awaited.text.set(Word { parts });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::Memory;
    use crate::stack::Stack;

    /// All words and signs of a text.
    fn tokens(text: &str) -> Vec<Token> {
        let mut parser = Parser::new(text, 1, Stack::new(), Memory::new().hold(0));
        let mut tokens = Vec::new();
        loop {
            match parser.next_token().unwrap() {
                Token::End => return tokens,
                token => tokens.push(token),
            }
        }
    }

    /// The parts of the one word a text is.
    fn parts(text: &str) -> Vec<Part> {
        let mut tokens = tokens(text);
        match (tokens.pop(), tokens.is_empty()) {
            (Some(Token::Word(word)), true) => word.parts,
            other => panic!("{text}: {other:?} {tokens:?}"),
        }
    }

    fn plain(text: &str) -> Part {
        Part::Plain(text.into())
    }

    fn quoted(text: &str) -> Part {
        Part::Quoted(text.into())
    }

    fn word(text: &str) -> Word {
        Word { parts: vec![plain(text)] }
    }

    fn value(name: &str, how: How, quoted: bool) -> Part {
        Part::Value {
            of: Name::Variable(name.into()),
            how,
            quoted,
        }
    }

    #[test]
    fn signs_end_words() {
        let to = |stream, sign| Token::Move { stream, sign };
        let word = |text| Token::Word(word(text));
        assert_eq!(
            tokens("a;b;;c&d&&e|f||(g)\nh # i"),
            [
                word("a"),
                Token::Semicolon,
                word("b"),
                Token::DoubleSemicolon,
                word("c"),
                Token::Ampersand,
                word("d"),
                Token::And,
                word("e"),
                Token::Pipe,
                word("f"),
                Token::Or,
                Token::Open,
                word("g"),
                Token::Close,
                Token::Newline,
                word("h"),
            ]
        );
        assert_eq!(
            tokens("a>b 2>>c<d 2>&1 &>e"),
            [
                word("a"),
                to(None, MoveSign::To),
                word("b"),
                to(Some(2), MoveSign::Append),
                word("c"),
                to(None, MoveSign::From),
                word("d"),
                to(Some(2), MoveSign::SameAs),
                word("1"),
                to(None, MoveSign::BothTo),
                word("e"),
            ]
        );
        // A number belongs to the sign only if it stands alone.
        assert_eq!(tokens("a2>b")[..2], [word("a2"), to(None, MoveSign::To)]);
        assert_eq!(tokens(" \t \\\n ").len(), 0);
        assert_eq!(tokens("a#b #c"), [word("a#b")]);
    }

    #[test]
    fn a_word_is_kept_in_parts() {
        assert_eq!(parts("abc"), [plain("abc")]);
        assert_eq!(parts("a'b c'\"d\"e"), [plain("a"), quoted("b cd"), plain("e")]);
        assert_eq!(parts("''"), [quoted("")]);
        assert_eq!(parts(r"a\*b\c"), [plain("a"), quoted("*"), plain("b"), quoted(r"\c")]);
        assert_eq!(parts("a\\\nb"), [plain("ab")]);
        assert_eq!(parts(r#""a\"\\\b\$""#), [quoted(r#"a"\\b$"#)]);
        assert_eq!(parts("$x.$y_1"), [value("x", How::Plain, false), plain("."), value("y_1", How::Plain, false)]);
        assert_eq!(parts("\"$x\""), [value("x", How::Plain, true)]);
        // A `$` in front of nothing it could name is one.
        assert_eq!(parts("a$"), [plain("a$")]);
        assert_eq!(parts("$%"), [plain("$%")]);
        // Only one digit, as in every shell.
        let argument = |number| Part::Value { of: Name::Argument(number), how: How::Plain, quoted: false };
        assert_eq!(parts("$12"), [argument(1), plain("2")]);
        assert_eq!(parts("${12}"), [argument(12)]);
    }

    #[test]
    fn what_is_done_with_a_value() {
        for (text, how) in [
            ("${x}", How::Plain),
            ("${#x}", How::Length),
            ("${x-a}", How::Default { empty: false, word: word("a") }),
            ("${x:-a}", How::Default { empty: true, word: word("a") }),
            ("${x:=a}", How::Assign { empty: true, word: word("a") }),
            ("${x?a}", How::Complain { empty: false, word: word("a") }),
            ("${x:+a}", How::Instead { empty: true, word: word("a") }),
            ("${x#a}", How::Cut { end: false, longest: false, pattern: word("a") }),
            ("${x##a}", How::Cut { end: false, longest: true, pattern: word("a") }),
            ("${x%a}", How::Cut { end: true, longest: false, pattern: word("a") }),
            ("${x%%a}", How::Cut { end: true, longest: true, pattern: word("a") }),
        ] {
            assert_eq!(parts(text), [value("x", how, false)], "{text}");
        }
        // What stands in the brackets can have the same in it.
        let inner = Word { parts: vec![value("y", How::Default { empty: true, word: word("z") }, false)] };
        assert_eq!(parts("${x:-${y:-z}}"), [value("x", How::Default { empty: true, word: inner }, false)]);
    }

    #[test]
    fn commands_and_terms_are_told_apart() {
        assert!(matches!(&parts("$(a; b)")[..], [Part::Output { of: Some(_), quoted: false }]));
        assert!(matches!(&parts("`a`")[..], [Part::Output { of: Some(_), quoted: false }]));
        assert!(matches!(&parts("$()")[..], [Part::Output { of: None, .. }]));
        assert!(matches!(&parts("$( (a); b)")[..], [Part::Output { of: Some(_), .. }]));
        assert!(matches!(&parts("$((a) ; b)")[..], [Part::Output { of: Some(_), .. }]));
        let term = Word { parts: vec![quoted("1+(2)")] };
        assert_eq!(parts("$((1+(2)))"), [Part::Sum { term, quoted: false }]);
    }
}
