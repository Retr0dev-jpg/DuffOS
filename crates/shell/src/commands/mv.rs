//! `mv`: gives files and folders another name or another place. To another volume nothing
//! can go by a new name: there it is copied and then removed, one after the other of what
//! was named.

use alloc::format;
use alloc::string::String;
use core::cell::RefCell;

use duffos_explorer::ops::{self, LeftOut};
use duffos_fs::{FsError, path};
use duffos_lang::{Word, t};

use super::cp::{Through, Wish, may_replace, read_wish, tell, tell_of_unread};
use super::rm::{RemoveError, has_no_name, must_stay};
use super::{Command, More, ended};
use crate::Shell;
use crate::options::{Told, failed, refused};
use crate::output::Output;

pub(super) const MV: Command = Command {
    name: "mv",
    arguments: t!("[-inv] <path>... <to>"),
    summary: t!("give files and folders another name or another place"),
    more: &[
        More::Text(t!(
            "If the last path is a folder, they go into it. A file that is there already is replaced; a folder \
             never is."
        )),
        More::Text(t!(
            "To another volume they are copied, and removed once the copy is safe on its disk. That takes as long \
             as a copy does."
        )),
        More::Option("-i", t!("ask before a file is replaced")),
        More::Option("-n", t!("replace none")),
        More::Option("-v", t!("print what is moved")),
    ],
    run: |shell, arguments, output| ended(mv(shell, arguments, output)),
};

fn mv(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    let mut wish = read_wish(shell, arguments, "infv", output)?;
    for shown in core::mem::take(&mut wish.sources) {
        if output.stopped() {
            break;
        }
        // What is wrong with one is no reason to leave out the others.
        let _ = move_one(shell, shown, &mut wish, output);
    }
    Ok(())
}

fn move_one(shell: &Shell, shown: &str, wish: &mut Wish<'_>, output: &mut Output<'_>) -> Result<(), Told> {
    let way = wish.to.way(shell, shown, output)?;
    if let Some(why) = must_stay(shell, &way.from).filter(|_| way.is_folder) {
        return Err(failed(output, shown, &why));
    }
    if has_no_name(shown) {
        return Err(failed(output, shown, &RemoveError::NoName));
    }
    wish.refuse_second(&way, shown, output)?;
    let moved = match &way.there {
        // The same name with other letters large and small is another one,
        // and there is nothing in its way.
        Some(entry) if way.is_the_same => {
            if path::file_name(&way.to) == Some(&entry.name) {
                return Err(failed(output, shown, &Word(t!("is there already"))));
            }
            output.env().rename(&way.from, &way.to)
        }
        Some(entry) if entry.is_dir && way.is_folder => Err(FsError::AlreadyExists),
        Some(entry) if entry.is_dir => Err(FsError::IsAFolder),
        Some(_) if way.is_folder => Err(FsError::NotAFolder),
        Some(_) if !may_replace(wish.replace, &way.to_shown, output) => return Ok(()),
        Some(_) => output.env().replace(&way.from, &way.to),
        None => output.env().rename(&way.from, &way.to),
    };
    match moved {
        Err(FsError::OtherVolume) => {
            let shared = RefCell::new(&mut *output);
            let go_on = &mut || !shared.borrow_mut().stopped();
            let mut left_out = LeftOut::default();
            let moved = ops::move_across(&mut Through(&shared), &way.from, &way.to, &mut left_out, go_on);
            if !left_out.is_empty() {
                // What cannot be read would be gone with the rest.
                tell_of_unread(&left_out, &way.from, shown, output);
                return Err(failed(output, shown, &Word(t!("stays where it is, because not all of it can be read (cp -r copies the rest)"))));
            }
            moved.map_err(|halt| tell(shown, &way.to_shown, halt, output))?;
        }
        moved => moved.map_err(|error| {
            // What is in the way is not what was to be moved, nor is it the name.
            let there = way.there.is_some() || error == FsError::InvalidName;
            let subject = if there { way.to_shown.as_str() } else { shown };
            refused(output, subject, error)
        })?,
    }
    wish.done(&way);
    if wish.verbose {
        output.text(&format!("{shown} -> {}\n", way.to_shown));
    }
    Ok(())
}
