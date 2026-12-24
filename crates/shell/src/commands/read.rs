//! `read`: puts a line into variables.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_lang::{Plain, Word, said, t};

use super::Command;
use crate::lex::is_name;
use crate::output::{FAILED, Output};
use crate::vars::MAX_TEXT;
use crate::{Outcome, Shell};

pub(super) const READ: Command = Command {
    name: "read",
    arguments: t!("[-r] <name>..."),
    summary: t!("read a line into variables, one word into each"),
    more: &[],
    run: read,
};

/// A line as it was read, and where in it a character stands that had a `\`
/// in front of it, in bytes.
#[derive(Default)]
struct Line {
    text: String,
    fixed: Vec<usize>,
    /// The line has an end, and is not only what was left.
    whole: bool,
}

/// Reads one line. With `joins`, a `\` takes the meaning from the character
/// behind it, and at the end of a line joins the next one to it.
fn read_line(joins: bool, output: &mut Output<'_>) -> Line {
    let mut line = Line::default();
    loop {
        let bytes = output.read_line(MAX_TEXT - line.text.len().min(MAX_TEXT));
        let piece = String::from_utf8_lossy(&bytes);
        let piece = match piece.strip_suffix('\n') {
            Some(piece) => {
                line.whole = true;
                piece
            }
            None => {
                line.whole = false;
                &piece
            }
        };
        // Files that were written on Windows have one character more there.
        let piece = if line.whole { piece.strip_suffix('\r').unwrap_or(piece) } else { piece };
        if !joins {
            line.text.push_str(piece);
            return line;
        }
        let mut chars = piece.chars();
        let mut goes_on = false;
        while let Some(ch) = chars.next() {
            if ch != '\\' {
                line.text.push(ch);
            } else if let Some(ch) = chars.next() {
                line.fixed.push(line.text.len());
                line.text.push(ch);
            } else {
                goes_on = line.whole;
            }
        }
        if !goes_on {
            return line;
        }
    }
}

/// Takes the line apart into as many words as there are names. The last one
/// gets everything that is left.
fn words<'a>(line: &'a Line, apart_at: &str, count: usize) -> Vec<&'a str> {
    let text = line.text.as_str();
    let ends = |at: usize, ch: char| apart_at.contains(ch) && line.fixed.binary_search(&at).is_err();
    let blank = |at: usize, ch: char| ends(at, ch) && " \t\n".contains(ch);
    // The place behind the blanks that begin at `from`.
    let behind_blanks = |from: usize| {
        let mut rest = text[from..].char_indices();
        rest.find(|&(at, ch)| !blank(from + at, ch)).map_or(text.len(), |(at, _)| from + at)
    };
    // The first word from `from` on, and where the next one begins.
    let word = |from: usize| {
        let mut rest = text[from..].char_indices();
        let Some((end, sign)) = rest.find(|&(at, ch)| ends(from + at, ch)) else {
            return (&text[from..], text.len());
        };
        let mut next = behind_blanks(from + end);
        // Around one other sign there can be blanks as well.
        if let Some(ch) = text[next..].chars().next()
            && blank(from + end, sign)
            && ends(next, ch)
        {
            next = behind_blanks(next + ch.len_utf8());
        } else if !blank(from + end, sign) {
            next = behind_blanks(from + end + sign.len_utf8());
        }
        (&text[from..from + end], next)
    };
    let mut from = behind_blanks(0);
    let mut words = Vec::with_capacity(count);
    for _ in 1..count {
        let (found, next) = word(from);
        words.push(found);
        from = next;
    }
    // One word that is ended by a sign is that word; of several, the signs
    // between them stay.
    let (last, next) = word(from);
    if next == text.len() {
        words.push(last);
    } else {
        let mut end = text.len();
        while let Some((at, ch)) = text[from..end].char_indices().next_back()
            && blank(from + at, ch)
        {
            end = from + at;
        }
        words.push(&text[from..end]);
    }
    words
}

fn read(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    let (joins, names) = match arguments {
        [option, names @ ..] if option == "-r" => (false, names),
        names => (true, names),
    };
    if names.is_empty() {
        output.usage_error(&Word(t!("missing name")));
        return Outcome::Continue;
    }
    if let Some(name) = names.iter().find(|name| !is_name(name)) {
        output.usage_error(&said!("\"{name}\" cannot be the name of a variable", name = Plain(name)));
        return Outcome::Continue;
    }
    let line = read_line(joins, output);
    if !line.whole {
        // Whoever reads line after line learns that this is the end.
        output.set_status(FAILED);
    }
    let apart_at = String::from(shell.variables.get("IFS").unwrap_or(" \t\n"));
    for (name, word) in names.iter().zip(words(&line, &apart_at, names.len())) {
        if let Err(error) = Rc::make_mut(&mut shell.variables).set(name, word.into()) {
            output.error(name, &error);
        }
    }
    Outcome::Continue
}
