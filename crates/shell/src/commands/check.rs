//! `check`: looks for damage on a volume.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::FsError;
use duffos_lang::{Word, t, tr};

use super::{Command, More, ended};
use crate::Shell;
use crate::options::{Options, Told, failed, refused, unexpected, wrong};
use crate::output::Output;
use crate::volumes::{all, called};

pub(super) const CHECK: Command = Command {
    name: "check",
    arguments: t!("[--repair] <name>"),
    summary: t!("look for damage on a volume"),
    more: &[
        More::Text(t!(
            "It is opened for that if it is not open. Nobody can use its files meanwhile, which can take some \
             minutes. The volume that the system runs from is checked when the computer starts, if it has to be."
        )),
        More::Option(LONG_REPAIR, t!("repair what is damaged; what cannot be saved is lost")),
    ],
    run: |shell, arguments, output| ended(check(shell, arguments, output)),
};

/// The option is written out: it can cost files.
const LONG_REPAIR: &str = "--repair";
/// How long the command waits before it asks how far the check is, and looks at the keyboard.
const STEP_MS: u64 = 100;

fn check(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    let repair = arguments.iter().any(|argument| argument == LONG_REPAIR);
    let arguments: Vec<String> = arguments.iter().filter(|argument| *argument != LONG_REPAIR).cloned().collect();
    let mut options = Options::new(&arguments, "");
    while options.next(output)?.is_some() {}
    let word = match options.words[..] {
        [word] => word,
        [] => return Err(wrong(output, &Word(t!("missing name of a volume")))),
        [_, second, ..] => return Err(unexpected(output, second)),
    };
    let volume = called(shell, word, output)?;
    if volume.path.is_none() {
        output.env().open_volume(volume.id).map_err(|error| failed(output, word, &error))?;
    }
    output.env().check_volume(volume.id, repair).map_err(|error| refused(output, word, error))?;
    loop {
        let now = all(output)?.into_iter().find(|other| other.id == volume.id);
        let Some(now) = now else {
            // Somebody has closed it, or its disk was pulled out, and that the system knows.
            let report = output.env().volume_report(volume.id);
            return Err(match report {
                Err(error @ FsError::Disk(_)) => failed(output, word, &error),
                _ => failed(output, word, &Word(t!("there is no such volume"))),
            });
        };
        if now.progress.is_none() {
            if now.is_damaged {
                output.set_status(1);
            }
            break;
        }
        if output.stopped() {
            output.line(tr("The check goes on by itself; \"disks\" shows how far it is."));
            return Ok(());
        }
        output.env().wait_ms(STEP_MS);
    }
    let report = output.env().volume_report(volume.id).map_err(|error| failed(output, word, &error))?;
    output.text(&report);
    Ok(())
}
