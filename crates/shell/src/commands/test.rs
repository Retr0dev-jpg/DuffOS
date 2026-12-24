//! `test`, which is also written `[ ... ]`: compares texts and numbers and
//! looks at files, for `if` and `while`.

use alloc::string::String;

use duffos_fs::Metadata;
use duffos_lang::{Plain, Word, said, t};

use super::Command;
use crate::output::{FAILED, Output, WRONG_CALL};
use crate::{Outcome, Shell};

pub(super) const TEST: Command = Command {
    name: "test",
    arguments: t!("<question>"),
    summary: t!("compare texts and numbers, look at files"),
    more: &[],
    run: test,
};

pub(super) const BRACKET: Command = Command {
    name: "[",
    arguments: t!("<question> ]"),
    summary: t!("the same as \"test\""),
    more: &[],
    run: bracket,
};

/// The most brackets that can stand inside of each other.
const MAX_DEPTH: usize = 32;

/// The signs between two words.
const BETWEEN: [&str; 10] = ["=", "!=", "-eq", "-ne", "-lt", "-le", "-gt", "-ge", "-nt", "-ot"];

/// A question that has no answer. It was told why.
struct NoAnswer;

struct Question<'a, 'o> {
    words: &'a [String],
    shell: &'a Shell,
    output: &'a mut Output<'o>,
    depth: usize,
}

impl Question<'_, '_> {
    /// Whether the next word is this one, which is taken then.
    fn take(&mut self, wanted: &str) -> bool {
        let there = self.words.first().is_some_and(|word| word == wanted);
        if there {
            self.words = &self.words[1..];
        }
        there
    }

    /// Questions with `-o` between them: whether the answer to one is yes.
    fn any(&mut self) -> Result<bool, NoAnswer> {
        let mut answer = self.all()?;
        while self.take("-o") {
            answer |= self.all()?;
        }
        Ok(answer)
    }

    /// Questions with `-a` between them: whether all answers are yes.
    fn all(&mut self) -> Result<bool, NoAnswer> {
        let mut answer = self.one()?;
        while self.take("-a") {
            answer &= self.one()?;
        }
        Ok(answer)
    }

    fn one(&mut self) -> Result<bool, NoAnswer> {
        let mut not = false;
        loop {
            match self.words {
                // What stands on both sides of a sign is text, whatever it
                // looks like.
                [left, sign, right, rest @ ..] if BETWEEN.contains(&sign.as_str()) => {
                    self.words = rest;
                    return Ok(self.compare(left, sign, right)? != not);
                }
                [sign, _, ..] if sign == "!" => {
                    self.words = &self.words[1..];
                    not = !not;
                }
                [open, _, ..] if open == "(" => {
                    self.words = &self.words[1..];
                    if self.depth == MAX_DEPTH {
                        self.output.failure(&Word(t!("too many brackets stand inside of each other")));
                        return Err(NoAnswer);
                    }
                    self.depth += 1;
                    let answer = self.any()?;
                    self.depth -= 1;
                    if !self.take(")") {
                        self.output.failure(&Word(t!("missing )")));
                        return Err(NoAnswer);
                    }
                    return Ok(answer != not);
                }
                [sign, word, rest @ ..] if sign.len() == 2 && sign.starts_with('-') => {
                    self.words = rest;
                    return Ok(self.about_one(sign, word)? != not);
                }
                [word, rest @ ..] => {
                    self.words = rest;
                    return Ok(word.is_empty() == not);
                }
                [] => {
                    self.output.failure(&Word(t!("something is missing at the end")));
                    return Err(NoAnswer);
                }
            }
        }
    }

    fn entry(&mut self, name: &str) -> Option<Metadata> {
        let path = self.shell.resolve(name).ok()?;
        self.output.env().metadata(&path).ok()
    }

    fn about_one(&mut self, sign: &str, word: &str) -> Result<bool, NoAnswer> {
        Ok(match sign {
            "-n" => !word.is_empty(),
            "-z" => word.is_empty(),
            "-e" => self.entry(word).is_some(),
            "-f" => self.entry(word).is_some_and(|entry| !entry.is_dir),
            "-d" => self.entry(word).is_some_and(|entry| entry.is_dir),
            "-s" => self.entry(word).is_some_and(|entry| entry.is_dir || entry.size > 0),
            _ => {
                self.output.error(sign, &Word(t!("there is no such test")));
                return Err(NoAnswer);
            }
        })
    }

    fn compare(&mut self, left: &str, sign: &str, right: &str) -> Result<bool, NoAnswer> {
        match sign {
            "=" => return Ok(left == right),
            "!=" => return Ok(left != right),
            "-nt" | "-ot" => {
                let (first, second) = if sign == "-nt" { (left, right) } else { (right, left) };
                let first = self.entry(first).map(|entry| entry.modified);
                let second = self.entry(second).map(|entry| entry.modified);
                // A file that is there is newer than one that is not.
                return Ok(first > second);
            }
            _ => {}
        }
        let (left, right) = (self.number(left)?, self.number(right)?);
        Ok(match sign {
            "-eq" => left == right,
            "-ne" => left != right,
            "-lt" => left < right,
            "-le" => left <= right,
            "-gt" => left > right,
            _ => left >= right,
        })
    }

    fn number(&mut self, text: &str) -> Result<i64, NoAnswer> {
        // Here a number is decimal, also with a zero in front of it.
        text.trim().parse().map_err(|_| {
            self.output.failure(&said!("\"{text}\" is no number", text = Plain(text)));
            NoAnswer
        })
    }
}

/// Answers the question in these words: well if yes, badly if no, and worse
/// if there is no answer.
fn answer(words: &[String], shell: &Shell, output: &mut Output<'_>) {
    if words.is_empty() {
        output.set_status(FAILED);
        return;
    }
    let mut question = Question {
        words,
        shell,
        output,
        depth: 0,
    };
    let mut answer = question.any();
    if let (Ok(_), Some(extra)) = (&answer, question.words.first()) {
        question.output.failure(&said!("unexpected word \"{word}\"", word = Plain(extra)));
        answer = Err(NoAnswer);
    }
    output.set_status(match answer {
        Ok(true) => 0,
        Ok(false) => FAILED,
        Err(NoAnswer) => WRONG_CALL,
    });
}

fn test(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    answer(arguments, shell, output);
    Outcome::Continue
}

fn bracket(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    match arguments.split_last() {
        Some((last, words)) if last == "]" => answer(words, shell, output),
        _ => {
            output.failure(&Word(t!("missing ]")));
            output.set_status(WRONG_CALL);
        }
    }
    Outcome::Continue
}
