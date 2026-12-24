//! `reg`: shows the registry, and with `set` and `rm` changes it.

use alloc::format;
use alloc::string::String;

use duffos_lang::{Plain, Word, t, tr};

use super::{Command, LINES_PER_CHECK};
use crate::output::Output;
use crate::{Outcome, Shell};

pub(super) const REG: Command = Command {
    name: "reg",
    arguments: t!("[key]"),
    summary: t!("show the registry: the settings of system and programs"),
    more: &[],
    run: reg,
};

/// What follows `reg set`: a key, `=`, and a value. Keys have blanks in
/// them, so the words are put together again and taken apart at the sign.
fn reg_set(words: &[String], output: &mut Output<'_>) {
    let line = words.join(" ");
    let Some((key, value)) = line.split_once('=').map(|(key, value)| (key.trim(), value.trim())) else {
        output.failure(&Word(t!("a value is stored with \"reg set <key> = <value>\"")));
        return;
    };
    if key.is_empty() {
        output.failure(&Word(t!("a value is stored with \"reg set <key> = <value>\"")));
    } else if let Err(reason) = output.env().registry_set(key, value) {
        output.error(key, &Plain(reason));
    }
}

/// What follows `reg rm`: a key.
fn reg_remove(words: &[String], output: &mut Output<'_>) {
    let key = words.join(" ");
    let key = key.trim();
    if key.is_empty() {
        output.failure(&Word(t!("a value is removed with \"reg rm <key>\"")));
        return;
    }
    match output.env().registry_remove(key) {
        Ok(true) => {}
        Ok(false) => output.error(key, &Word(t!("nothing is stored at this key"))),
        Err(reason) => output.error(key, &Plain(reason)),
    }
}

fn reg(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    match arguments.split_first() {
        // No key begins with one of these words: every key begins with the
        // name of a branch.
        Some((word, rest)) if word.eq_ignore_ascii_case("set") => reg_set(rest, output),
        Some((word, rest)) if word.eq_ignore_ascii_case("rm") => reg_remove(rest, output),
        _ => {
            let key = arguments.join(" ");
            let key = key.trim();
            match output.env().registry_list(key) {
                Ok(entries) if entries.is_empty() && key.is_empty() => {
                    output.line(tr("The registry holds nothing: everything is as it is when nothing was set."));
                }
                Ok(entries) if entries.is_empty() => output.error(key, &Word(t!("nothing is stored at or below this key"))),
                Ok(entries) => {
                    for (index, (key, value)) in entries.iter().enumerate() {
                        if index % LINES_PER_CHECK == 0 && output.stopped() {
                            break;
                        }
                        output.text(&format!("{key} = {value}\n"));
                    }
                }
                Err(reason) => output.error(key, &Plain(reason)),
            }
        }
    }
    Outcome::Continue
}
