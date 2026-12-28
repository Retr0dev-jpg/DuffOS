//! `uninstall`: takes a program off the system that was installed from a package.
//!
//! What goes with it is what goes with it in Settings, for it is done by the same
//! code. What other programs need stays, unless the user means it, and so do the files
//! that the program has kept for him.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_lang::{Name, Plain, Word, said, shown, t, tf};
use duffos_pack::install::Installed;
use duffos_pack::needs::left_without;

use super::{Command, More, ended};
use crate::options::{Options, Told, wrong};
use crate::output::Output;

pub(super) const UNINSTALL: Command = Command {
    name: "uninstall",
    arguments: t!("[-f] [-d] <program>..."),
    summary: t!("take programs off the system that you have installed"),
    more: &[
        More::Option("-f", t!("do not ask, and take off what other programs need too")),
        More::Option("-d", t!("delete the files it has kept in AppData as well")),
        More::Text(t!(
            "The folder of the program goes with everything in it, and so do its shortcuts on the desktop and what it has kept in the registry. \"reg system/installed\" shows what is installed."
        )),
    ],
    run: |_, arguments, output| ended(uninstall(arguments, output)),
};

/// What a program is called in the language of the user.
fn called(program: &Installed) -> String {
    format!("{}", shown(&Name(&program.name)))
}

/// Takes one program off, with the files it has kept for the user if `deletes_files`. `subject` is what the
/// user calls it: its name, or that of its keys in the registry.
fn take_off(output: &mut Output<'_>, subject: &str, force: bool, deletes_files: bool) {
    // The one before may have been needed by this one.
    let installed = output.env().installed();
    // An id belongs to one program and is what the registry shows. A program can be called
    // what another one has as its id, so names come second.
    let has_id = |program: &&Installed| program.id.eq_ignore_ascii_case(subject);
    let is_called = |program: &&Installed| {
        [program.name.to_lowercase(), called(program).to_lowercase()].contains(&subject.to_lowercase())
    };
    let Some(program) = installed.iter().find(has_id).or_else(|| installed.iter().find(is_called)) else {
        output.error(subject, &Word(t!("no program with this name was installed from a package")));
        return;
    };
    if !force {
        let (name, version) = (called(program), &program.version);
        let others: Vec<String> = left_without(&installed, &program.id, None).into_iter().map(called).collect();
        let others = others.join(", ");
        if output.can_ask() {
            if !others.is_empty() {
                output.line(&tf!("{name} is needed by {programs}.", name = name, programs = others));
            }
            let question = match output.env().kept_by(program).filter(|_| !deletes_files) {
                Some(folder) => {
                    output.line(&tf!("What it has kept in {folder} stays (-d deletes that as well).", folder = folder));
                    tf!("take {name} {version} off the system?", name = name, version = version)
                }
                None => tf!("take {name} {version} off the system, with all it has kept?", name = name, version = version),
            };
            if !output.ask(&question) {
                return;
            }
        } else if !others.is_empty() {
            output.error(subject, &said!("it is needed by {programs} (-f takes it off all the same)", programs = Plain(others)));
            return;
        }
    }
    if let Err(reason) = output.env().uninstall(program, deletes_files) {
        output.error(subject, &Plain(reason));
    }
}

fn uninstall(arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    let mut options = Options::new(arguments, "fd");
    let (mut force, mut deletes_files) = (false, false);
    while let Some((option, _)) = options.next(output)? {
        match option {
            'd' => deletes_files = true,
            _ => force = true,
        }
    }
    if options.words.is_empty() {
        return Err(wrong(output, &Word(t!("missing name"))));
    }
    for subject in options.words {
        if output.stopped() {
            break;
        }
        take_off(output, subject, force, deletes_files);
    }
    Ok(())
}
