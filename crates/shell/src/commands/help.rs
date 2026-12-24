//! `help`: the list of the commands, made from their table, and what there
//! is to know about each.

use alloc::format;
use alloc::string::String;

use duffos_lang::{Word, t, tr};

use super::{COMMANDS, Command, LANGUAGE, More, TOOLS, by_name};
use crate::output::Output;
use crate::{Outcome, Shell};

/// The width of the column of `help` that shows how a command is called.
const HELP_COLUMN: usize = 20;
/// No line of the text about one command is longer: so many characters have room
/// on the smallest screen. A window that has room for its own size has 80. (The
/// lines of the list are not broken: the tests say when a summary is too long.)
const LINE: usize = 75;
/// The blanks in front of all that stands below the first two lines, and
/// between an option and what is said about it.
const BLANKS: usize = 2;
/// An option that is longer than this does not make the column of the
/// options wider.
const MAX_OPTION: usize = 18;

pub(super) const HELP: Command = Command {
    name: "help",
    arguments: t!("[command]"),
    summary: t!("list the commands, or say more about one"),
    more: &[],
    run: help,
};

fn help(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    match arguments {
        [] => {
            // The whole is longer than the window, which shows the end of it:
            // what most people look for comes last.
            output.line(tr("For scripts and lines with more than one command (see /docs/shell.txt):"));
            list(LANGUAGE, output);
            output.line(tr("For files and text (\"help sort\" says more about \"sort\"):"));
            list(TOOLS, output);
            output.line(tr("Commands:"));
            list(COMMANDS, output);
        }
        [name] => match by_name(name) {
            Some(command) => output.text(&all_about(command)),
            None => output.error(name, &Word(t!("there is no such command"))),
        },
        [_, extra, ..] => output.unexpected(extra),
    }
    Outcome::Continue
}

fn list(commands: &[Command], output: &mut Output<'_>) {
    for command in commands {
        let call = command.call();
        let summary = tr(command.summary);
        if call.chars().count() > HELP_COLUMN {
            // A call that is too long for its column gets a line of its own.
            output.line(&format!("  {call}\n  {:<HELP_COLUMN$} {summary}", ""));
        } else {
            output.line(&format!("  {call:<HELP_COLUMN$} {summary}"));
        }
    }
}

/// All there is to say about a command.
pub(crate) fn all_about(command: &Command) -> String {
    let mut text = format!("{}\n{}\n", command.call(), tr(command.summary));
    let options = command.more.iter().filter_map(|more| match more {
        More::Option(option, _) => Some(tr(option).chars().count()).filter(|&length| length <= MAX_OPTION),
        More::Text(_) => None,
    });
    let column = 2 * BLANKS + options.max().unwrap_or(0);
    for more in command.more {
        match more {
            More::Option(option, about) => {
                add_lines(&format!("{:BLANKS$}{}", "", tr(option)), column, tr(about), &mut text);
            }
            More::Text(about) => add_lines("", BLANKS, tr(about), &mut text),
        }
    }
    text
}

/// Adds a text in lines that are not too long. `first` is what the first line
/// begins with; the others begin at `column`.
fn add_lines(first: &str, column: usize, words: &str, text: &mut String) {
    text.push_str(first);
    // What stands in the line so far, and whether words are among it.
    let mut length = first.chars().count();
    let mut has_words = false;
    let mut words = words.split(' ').peekable();
    while let Some(word) = words.next() {
        let wide = word.chars().count();
        // An option stays with what belongs to it: "-k 2,2".
        let next = words.peek().filter(|_| wide == 2 && word.starts_with('-'));
        let needed = wide + next.map_or(0, |next| 1 + next.chars().count());
        if has_words && length + 1 + needed > LINE {
            text.push('\n');
            (length, has_words) = (0, false);
        }
        let blanks = if has_words {
            1
        } else {
            // What the line begins with can be wider than its column.
            column.saturating_sub(length).max(BLANKS)
        };
        text.extend(core::iter::repeat_n(' ', blanks));
        text.push_str(word);
        length += blanks + wide;
        has_words = true;
    }
    text.push('\n');
}
