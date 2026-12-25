//! `rights`: whose a file is and who may do what with it, and another answer to that.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use duffos_explorer::ops::Halt;
use duffos_explorer::rights::{Can, Change, owner_name};
use duffos_fs::access::SYSTEM;
use duffos_lang::{Word, t};

use super::cp::Through;
use super::{Command, LINES_PER_CHECK, More, ended};
use crate::Shell;
use crate::options::{Options, Told, failed, wrong};
use crate::output::Output;
use crate::walk::Walk;

pub(super) const RIGHTS: Command = Command {
    name: "rights",
    arguments: t!("[-r] [-o <rights>] [-a <rights>] [-u <user>] <path>..."),
    summary: t!("show and change whose files are and who may use them"),
    more: &[
        More::Text(t!(
            "A line for each path: what the owner can do, what all others can, whose it is, and the path. \"r\" is \
             reading and \"w\" changing. Everything in a home folder belongs to its user, and an administrator can \
             use the files of the others."
        )),
        More::Option("-o", t!("from now on the owner can do this: rw, r, w, or - for nothing")),
        More::Option("-a", t!("the same for all others")),
        More::Option("-u", t!("give it to the user with this name; for administrators")),
        More::Option("-r", t!("also everything in the folders")),
    ],
    run: |shell, arguments, output| ended(rights(shell, arguments, output)),
};

fn rights(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    let mut options = Options::new(arguments, "ro:a:u:");
    let (mut change, mut inside) = (Change::default(), false);
    let users = output.env().users();
    while let Some((letter, value)) = options.next(output)? {
        match letter {
            'r' => inside = true,
            'o' => change.owner_can = Some(read(value, output)?),
            'a' => change.others_can = Some(read(value, output)?),
            _ => change.owner = Some(number_of(value, &users, output)?),
        }
    }
    let shown: Vec<&str> = options.words;
    if shown.is_empty() {
        return Err(wrong(output, &Word(t!("missing path"))));
    }
    for shown in shown {
        if output.stopped() {
            break;
        }
        // What is wrong with one is no reason to leave out the others.
        let _ = if change == Change::default() {
            show(shell, shown, inside, &users, output)
        } else {
            change_one(shell, shown, change, inside, output)
        };
    }
    Ok(())
}

/// What stands behind `-o` or `-a`.
fn read(word: &str, output: &mut Output<'_>) -> Result<Can, Told> {
    Can::from_letters(word).ok_or_else(|| failed(output, word, &Word(t!("rights are rw, r, w, or - for nothing"))))
}

/// The number of the user that somebody has named. The system is one of them.
fn number_of(word: &str, users: &[(u32, String)], output: &mut Output<'_>) -> Result<u32, Told> {
    if let Some((number, _)) = users.iter().find(|(_, name)| name.to_lowercase() == word.to_lowercase()) {
        return Ok(*number);
    }
    if word.eq_ignore_ascii_case(&owner_name(SYSTEM, users)) {
        return Ok(SYSTEM);
    }
    Err(failed(output, word, &Word(t!("there is no such user"))))
}

fn show(
    shell: &Shell,
    shown: &str,
    inside: bool,
    users: &[(u32, String)],
    output: &mut Output<'_>,
) -> Result<(), Told> {
    let mut walk = Walk::new(shell, Some(shown), false, output).map_err(|error| failed(output, shown, &error))?;
    if !inside {
        walk.most_depth = 0;
    }
    let mut lines = 0;
    while let Some(thing) = walk.next(output) {
        let shown = thing.shown();
        let access = output.env().access(&thing.path()).map_err(|error| failed(output, &shown, &error))?;
        let (owner, others) = (Can::owner(access).letters(), Can::others(access).letters());
        output.text(&format!("{owner} {others}  {:<16}  {shown}\n", owner_name(access.owner, users)));
        lines += 1;
        if lines % LINES_PER_CHECK == 0 && output.stopped() {
            break;
        }
    }
    Ok(())
}

fn change_one(shell: &Shell, shown: &str, change: Change, inside: bool, output: &mut Output<'_>) -> Result<(), Told> {
    let path = shell.resolve(shown).map_err(|error| failed(output, shown, &error))?;
    let result = {
        let shared = RefCell::new(&mut *output);
        change.apply(&mut Through(&shared), &path, inside, &mut || !shared.borrow_mut().stopped())
    };
    match result {
        Ok(_) | Err((_, Halt::Stopped)) => Ok(()),
        // Of the folder that was named, or of something far down in it.
        Err((what, Halt::Error(error))) => {
            Err(failed(output, if what.eq_ignore_ascii_case(&path) { shown } else { &what }, &error))
        }
    }
}
