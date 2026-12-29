//! `eject`: closes a volume, so that its disk can be taken out.

use alloc::string::String;

use duffos_lang::{Word, t, tf};

use super::rm::must_stay;
use super::{Command, More, ended};
use crate::Shell;
use crate::options::{Options, Told, failed, refused, wrong};
use crate::output::Output;
use crate::volumes::called;

pub(super) const EJECT: Command = Command {
    name: "eject",
    arguments: t!("<name>..."),
    summary: t!("close a volume, so that its disk can be taken out"),
    more: &[More::Text(t!(
        "Everything that was changed on it is written to it first. If other volumes of the same disk are open, \
         the disk has to stay until they are closed too."
    ))],
    run: |shell, arguments, output| ended(eject(shell, arguments, output)),
};

fn eject(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    let mut options = Options::new(arguments, "");
    while options.next(output)?.is_some() {}
    if options.words.is_empty() {
        return Err(wrong(output, &Word(t!("missing name of a volume"))));
    }
    for word in options.words {
        // What is wrong with one is no reason to leave out the others.
        let _ = eject_one(shell, word, output);
    }
    Ok(())
}

fn eject_one(shell: &Shell, word: &str, output: &mut Output<'_>) -> Result<(), Told> {
    let volume = called(shell, word, output)?;
    if let Some(why) = volume.path.as_deref().and_then(|path| must_stay(shell, path)).filter(|_| volume.id != 0) {
        return Err(failed(output, word, &why));
    }
    output.env().eject_volume(volume.id).map_err(|error| refused(output, word, error))?;
    // A disk that was stopped is not there any more, and with it none of its volumes.
    let is_there = output.env().volumes().is_ok_and(|volumes| volumes.iter().any(|other| other.id == volume.id));
    output.line(&if is_there {
        tf!("{name} is closed.", name = volume.name)
    } else {
        tf!("{name} can be taken out now.", name = volume.name)
    });
    Ok(())
}
