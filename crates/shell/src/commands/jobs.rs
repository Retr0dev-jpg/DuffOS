//! `jobs`, `fg`, `wait` and `kill`: the programs that were started in the
//! background.

use alloc::format;
use alloc::string::String;

use duffos_lang::{Word, t};

use super::{Command, More, ended};
use crate::Shell;
use crate::options::{Options, Told, wrong};
use crate::output::Output;
use crate::run::{INTERRUPTED, NOT_FOUND};

/// How a job is named, for whoever asks about one of these commands.
const NAMES: More = More::Text(t!(
    "A job is named by its number in the list (%1), by how it begins (%curl), or by the number of its program ($!). %% is the last one, %- the one before."
));

pub(super) const JOBS: Command = Command {
    name: "jobs",
    arguments: t!("[-p]"),
    summary: t!("list the programs in the background"),
    more: &[
        More::Option("-p", t!("only the numbers of the programs")),
        More::Text(t!("A program is started in the background with a \"&\" behind it. Commands of the shell cannot run there.")),
    ],
    run: |shell, arguments, output| ended(jobs(shell, arguments, output)),
};

pub(super) const FG: Command = Command {
    name: "fg",
    arguments: t!("[job]"),
    summary: t!("wait for a job as if it had no \"&\""),
    more: &[NAMES, More::Text(t!("Ctrl+C ends it then."))],
    run: |shell, arguments, output| ended(fg(shell, arguments, output)),
};

pub(super) const WAIT: Command = Command {
    name: "wait",
    arguments: t!("[job]..."),
    summary: t!("wait until jobs are over, or all of them"),
    more: &[NAMES, More::Text(t!("It ends like the last of them. Ctrl+C ends only the wait."))],
    run: |shell, arguments, output| ended(wait(shell, arguments, output)),
};

pub(super) const KILL: Command = Command {
    name: "kill",
    arguments: t!("<job>..."),
    summary: t!("end jobs, such as %1"),
    more: &[NAMES],
    run: |shell, arguments, output| ended(kill(shell, arguments, output)),
};

/// The words behind a command without options.
fn words<'a>(arguments: &'a [String], output: &mut Output<'_>) -> Result<alloc::vec::Vec<&'a str>, Told> {
    let mut options = Options::new(arguments, "");
    while options.next(output)?.is_some() {}
    Ok(options.words)
}

/// Finds the job that somebody has named. `None` if there is none, which has
/// been told then.
fn find(shell: &Shell, name: &str, output: &mut Output<'_>) -> Option<u32> {
    let jobs = output.jobs();
    let found = jobs.find(&jobs.of_shells(&shell.numbers), name);
    if found.is_none() {
        output.error(name, &Word(t!("there is no such job")));
    }
    found
}

fn jobs(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    let mut options = Options::new(arguments, "p");
    let mut only_numbers = false;
    while options.next(output)?.is_some() {
        only_numbers = true;
    }
    if let Some(extra) = options.words.first() {
        output.unexpected(extra);
        return Err(Told);
    }
    // Some may be over by now.
    output.stopped();
    let jobs = output.jobs();
    for id in jobs.of_shells(&shell.numbers) {
        if only_numbers {
            output.text(&jobs.program(id).map_or_else(String::new, |program| format!("{program}\n")));
            continue;
        }
        output.text(&jobs.line(id).unwrap_or_default());
        if jobs.is_over(id) {
            // Nobody has to be told twice.
            jobs.remove(id);
        }
    }
    Ok(())
}

fn fg(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    let words = words(arguments, output)?;
    if let Some(extra) = words.get(1) {
        output.unexpected(extra);
        return Err(Told);
    }
    let id = find(shell, words.first().unwrap_or(&"%%"), output).ok_or(Told)?;
    if let Some(text) = output.jobs().bring_to_front(id) {
        output.line(&text);
    }
    output.wait_for_job(id, true);
    let status = output.close_job(id, false);
    output.set_status(status);
    Ok(())
}

fn wait(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    let words = words(arguments, output)?;
    if words.is_empty() {
        for id in output.jobs().of_shells(&[shell.number()]) {
            wait_for(id, output)?;
        }
        output.set_status(0);
    }
    for word in words {
        let status = match find(shell, word, output) {
            Some(id) => wait_for(id, output)?,
            None => NOT_FOUND,
        };
        output.set_status(status);
    }
    Ok(())
}

/// Waits for one job and answers how it has ended.
fn wait_for(id: u32, output: &mut Output<'_>) -> Result<i32, Told> {
    if !output.wait_for_job(id, false) {
        output.set_status(INTERRUPTED);
        return Err(Told);
    }
    let status = output.jobs().status(id);
    // At the prompt it is told what has become of it, before the next line.
    if !output.can_ask() {
        output.close_job(id, true);
    }
    Ok(status)
}

fn kill(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    let words = words(arguments, output)?;
    if words.is_empty() {
        return Err(wrong(output, &Word(t!("missing job"))));
    }
    for word in words {
        if let Some(id) = find(shell, word, output) {
            output.end_job(id);
            // No program can say no to that, so this takes a moment only.
            output.wait_for_job(id, false);
        }
    }
    Ok(())
}
