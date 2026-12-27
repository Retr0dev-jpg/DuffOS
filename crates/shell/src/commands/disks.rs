//! `disks`: the volumes there are, and opening one.

use alloc::format;
use alloc::string::String;

use duffos_explorer::words;
use duffos_fs::probe::Content;
use duffos_lang::{t, tf, tr};

use super::{Command, More, ended};
use crate::Shell;
use crate::options::{Options, Told, failed, unexpected};
use crate::output::Output;
use crate::volumes::{Volume, all, called};

pub(super) const DISKS: Command = Command {
    name: "disks",
    arguments: t!("[-a] [-o <name>]"),
    summary: t!("list the volumes, or open one (-o)"),
    more: &[
        More::Text(t!(
            "The files of a volume that is open are in the folder that stands behind it. \"/\" is the one the \
             system runs from. A stick that is plugged in is opened at once, if Settings says so; every other \
             volume stays closed until somebody opens it."
        )),
        More::Option("-a", t!("list also what is not for files, or in a format that DuffOS cannot read")),
        More::Option("-o", t!("open the volume with this name")),
    ],
    run: |shell, arguments, output| ended(disks(shell, arguments, output)),
};

fn disks(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    let mut options = Options::new(arguments, "ao:");
    let (mut lists_all, mut opens) = (false, None);
    while let Some((letter, value)) = options.next(output)? {
        match letter {
            'a' => lists_all = true,
            _ => opens = Some(value),
        }
    }
    if let Some(word) = options.words.first() {
        return Err(unexpected(output, word));
    }
    if let Some(name) = opens {
        let volume = called(shell, name, output)?;
        output.env().open_volume(volume.id).map_err(|error| failed(output, name, &error))?;
        let path = called(shell, name, output)?.path.unwrap_or_default();
        output.line(&tf!("{name} is open: {path}", name = volume.name, path = path));
        return Ok(());
    }
    list(lists_all, output)
}

fn list(lists_all: bool, output: &mut Output<'_>) -> Result<(), Told> {
    let mut volumes = all(output)?;
    volumes.retain(|volume| lists_all || volume.can_be_opened() || is_of_somebody(volume));
    // The names say what is what, so none of them is cut short.
    let longest = volumes.iter().map(|volume| volume.name.chars().count()).max().unwrap_or(0);
    let width = longest.max(tr("Name").chars().count()) + 2;
    let row = |name: &str, format: &str, size: &str, free: &str, place: &str| {
        format!("{name:<width$}{format:<11}{size:<11}{free:<11}{place}")
    };
    output.line(&row(tr("Name"), tr("Format"), tr("Size"), tr("Free"), tr("Folder")));
    for volume in &volumes {
        let free = if volume.path.is_some() { words::size(volume.free_bytes) } else { "-".into() };
        output.line(&row(
            &volume.name,
            format_of(volume.content),
            &words::size(volume.total_bytes),
            &free,
            &place_of(volume),
        ));
    }
    Ok(())
}

/// Whether there is something on it that somebody may look for, even if DuffOS has no use
/// for it.
fn is_of_somebody(volume: &Volume) -> bool {
    !volume.is_system && !matches!(volume.content, Content::Empty | Content::Unknown | Content::Swap)
}

/// What the format is called. That is the same in every language, but where there is none.
fn format_of(content: Content) -> &'static str {
    match content {
        Content::Unknown => "?",
        Content::Empty => "-",
        Content::Fat32 => "FAT32",
        Content::Duff => "DuffFS",
        // The remark behind it says that it is locked.
        Content::Encrypted => "DuffFS",
        Content::Fat16 => "FAT16",
        Content::ExFat => "exFAT",
        Content::Ntfs => "NTFS",
        Content::BitLocker => "BitLocker",
        Content::Ext => "ext",
        Content::Luks => "LUKS",
        Content::Swap => "swap",
    }
}

/// Where the files are, or why they are nowhere.
fn place_of(volume: &Volume) -> String {
    let Some(path) = &volume.path else {
        return String::from(match volume.content {
            Content::Encrypted if volume.can_be_opened() => tr("(locked)"),
            _ if volume.can_be_opened() => tr("(not open)"),
            _ => tr("(cannot be opened)"),
        });
    };
    if let Some(progress) = volume.progress {
        return format!("{path} {}", tf!("(is being checked: {count} %)", count = progress / 10));
    }
    let remark = match volume.is_read_only {
        _ if volume.is_damaged => tr("(damaged)"),
        true if volume.is_write_protected => tr("(write-protected)"),
        true => tr("(can only be read)"),
        false => return path.clone(),
    };
    format!("{path} {remark}")
}
