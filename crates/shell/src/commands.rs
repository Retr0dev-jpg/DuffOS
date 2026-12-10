//! The built-in commands.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use duffos_fs::{FsError, path};

use crate::output::Output;
use crate::{Env, Outcome, Shell, net};

/// One entry of the command table.
pub(crate) struct Command {
    pub name: &'static str,
    /// The arguments, the way `help` and usage messages show them.
    pub arguments: &'static str,
    /// One line for `help`.
    pub summary: &'static str,
    run: fn(&mut Shell, &[String], &mut Output<'_>) -> Outcome,
}

/// All commands, in the order `help` lists them.
pub(crate) const COMMANDS: &[Command] = &[
    Command {
        name: "help",
        arguments: "",
        summary: "list the commands",
        run: help,
    },
    Command {
        name: "ls",
        arguments: "[path]",
        summary: "list a folder",
        run: ls,
    },
    Command {
        name: "cd",
        arguments: "[path]",
        summary: "change the current folder (\"cd\" alone goes to \"/\")",
        run: cd,
    },
    Command {
        name: "pwd",
        arguments: "",
        summary: "print the current folder",
        run: pwd,
    },
    Command {
        name: "cat",
        arguments: "<file>...",
        summary: "print the contents of files",
        run: cat,
    },
    Command {
        name: "mkdir",
        arguments: "<folder>...",
        summary: "create folders",
        run: mkdir,
    },
    Command {
        name: "rm",
        arguments: "[-r] <path>...",
        summary: "remove files and empty folders (-r: also non-empty ones)",
        run: rm,
    },
    Command {
        name: "echo",
        arguments: "[text]",
        summary: "print text",
        run: echo,
    },
    Command {
        name: "notepad",
        arguments: "[file]",
        summary: "open Notepad, with a file if one is named",
        run: notepad,
    },
    Command {
        name: "clear",
        arguments: "",
        summary: "clear the window",
        run: clear,
    },
    Command {
        name: "dmesg",
        arguments: "",
        summary: "print the kernel log",
        run: dmesg,
    },
    Command {
        name: "reg",
        arguments: "[key]",
        summary: "show the registry: the settings of system and programs",
        run: reg,
    },
    Command {
        name: "ipconfig",
        arguments: "[/all | /renew | /release]",
        summary: "show the network; renew the address or give it back",
        run: net::ipconfig,
    },
    Command {
        name: "ping",
        arguments: "[-n <count>] [-t] <name or address>",
        summary: "ask a computer whether it answers (-t: until Ctrl+C)",
        run: net::ping,
    },
    Command {
        name: "nslookup",
        arguments: "<name>",
        summary: "ask the name servers for the addresses of a name",
        run: net::nslookup,
    },
    Command {
        name: "arp",
        arguments: "[-a]",
        summary: "list the machines heard on the cable",
        run: net::arp,
    },
    Command {
        name: "netstat",
        arguments: "",
        summary: "list the sockets of the programs",
        run: net::netstat,
    },
    Command {
        name: "curl",
        arguments: "[-o <file>] <address>",
        summary: "fetch what an http:// address names (-o: into a file)",
        run: net::curl,
    },
    Command {
        name: "reboot",
        arguments: "",
        summary: "restart the computer",
        run: reboot,
    },
    Command {
        name: "shutdown",
        arguments: "",
        summary: "turn the computer off",
        run: shutdown,
    },
];

/// Looks a command up by its name. Like file names, command names are
/// matched without regard to case.
pub(crate) fn find(name: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|command| command.name.eq_ignore_ascii_case(name))
}

impl Command {
    /// Runs the command with the given arguments (the command name is not
    /// one of them).
    pub fn run(&self, shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
        (self.run)(shell, arguments, output)
    }
}

/// Files are read in pieces of this size.
const READ_BYTES: usize = 4096;
/// `rm -r` gives up on folders nested deeper than this many levels. Sound
/// volumes never get there; a damaged one whose folders form a circle would
/// otherwise keep the command busy forever.
const MAX_DEPTH: usize = 64;
/// The width of the column of `help` that shows how a command is called.
const HELP_COLUMN: usize = 20;
/// Long listings look for Ctrl+C every this many lines.
const LINES_PER_CHECK: usize = 32;

/// For commands that take no arguments: complains if there are any.
pub(crate) fn no_arguments(arguments: &[String], output: &mut Output<'_>) -> bool {
    match arguments.first() {
        Some(argument) => {
            output.usage_error(format_args!("unexpected argument \"{argument}\""));
            false
        }
        None => true,
    }
}

/// Spells a normalized absolute path the way its names are stored on the
/// volume (names are matched without regard to case, so `/DOCS` may really
/// be `/docs`), and tells whether it is a folder.
pub(crate) fn stored_path(env: &mut dyn Env, path: &str) -> Result<(String, bool), FsError> {
    let mut stored = String::from(path::ROOT);
    let mut is_dir = true;
    for component in path::components(path) {
        if !is_dir {
            return Err(FsError::NotAFolder);
        }
        let entry = env.metadata(&path::join(&stored, component))?;
        stored = path::join(&stored, &entry.name);
        is_dir = entry.is_dir;
    }
    Ok((stored, is_dir))
}

fn help(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    if !no_arguments(arguments, output) {
        return Outcome::Continue;
    }
    output.text("Commands:\n");
    for command in COMMANDS {
        let call = match command.arguments {
            "" => String::from(command.name),
            arguments => format!("{} {arguments}", command.name),
        };
        if call.len() > HELP_COLUMN {
            // A call that is too long for its column gets a line of its own.
            output.text(&format!("  {call}\n  {:<HELP_COLUMN$} {}\n", "", command.summary));
        } else {
            output.text(&format!("  {call:<HELP_COLUMN$} {}\n", command.summary));
        }
    }
    Outcome::Continue
}

fn ls(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    let target = match arguments {
        [] => ".",
        [path] => path.as_str(),
        _ => {
            output.usage_error("too many arguments");
            return Outcome::Continue;
        }
    };
    let listing = shell.resolve(target).and_then(|path| {
        match output.env().metadata(&path)? {
            // A file is listed by itself.
            entry if !entry.is_dir => Ok(vec![entry]),
            _ => output.env().list(&path),
        }
    });
    let mut entries = match listing {
        Ok(entries) => entries,
        Err(error) => {
            output.error(target, error);
            return Outcome::Continue;
        }
    };
    duffos_fs::sort_entries(&mut entries);
    for (index, entry) in entries.iter().enumerate() {
        if index % LINES_PER_CHECK == 0 && output.stopped() {
            break;
        }
        let line = if entry.is_dir {
            format!("{:>10}  {}\n", "<DIR>", entry.name)
        } else {
            format!("{:>10}  {}\n", entry.size, entry.name)
        };
        output.text(&line);
    }
    Outcome::Continue
}

fn cd(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    let target = match arguments {
        [] => path::ROOT,
        [path] => path.as_str(),
        _ => {
            output.usage_error("too many arguments");
            return Outcome::Continue;
        }
    };
    match shell.resolve(target).and_then(|path| stored_path(output.env(), &path)) {
        Ok((stored, true)) => shell.cwd = stored,
        Ok((_, false)) => output.error(target, FsError::NotAFolder),
        Err(error) => output.error(target, error),
    }
    Outcome::Continue
}

fn pwd(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    if no_arguments(arguments, output) {
        output.text(&format!("{}\n", shell.cwd));
    }
    Outcome::Continue
}

fn cat(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    if arguments.is_empty() {
        output.usage_error("missing file name");
        return Outcome::Continue;
    }
    let mut buffer = vec![0u8; READ_BYTES];
    for argument in arguments {
        let path = match shell.resolve(argument) {
            Ok(path) => path,
            Err(error) => {
                output.error(argument, error);
                continue;
            }
        };
        // Only what the file holds right now is printed. That keeps
        // "cat file >> file" from chasing the end of a file that grows as
        // fast as it is read.
        let size = match output.env().metadata(&path) {
            Ok(entry) if entry.is_dir => {
                output.error(argument, FsError::IsAFolder);
                continue;
            }
            Ok(entry) => entry.size,
            Err(error) => {
                output.error(argument, error);
                continue;
            }
        };
        let mut offset = 0;
        while offset < size {
            if output.stopped() {
                return Outcome::Continue;
            }
            let wanted = (size - offset).min(READ_BYTES as u64) as usize;
            match output.env().read_at(&path, offset, &mut buffer[..wanted]) {
                Ok(0) => break,
                Ok(count) => {
                    output.bytes(&buffer[..count]);
                    offset += count as u64;
                }
                Err(error) => {
                    output.error(argument, error);
                    break;
                }
            }
        }
        output.end_of_bytes();
    }
    Outcome::Continue
}

fn mkdir(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    if arguments.is_empty() {
        output.usage_error("missing folder name");
        return Outcome::Continue;
    }
    for argument in arguments {
        let created = shell.resolve(argument).and_then(|path| output.env().create_dir(&path));
        if let Err(error) = created {
            output.error(argument, error);
        }
    }
    Outcome::Continue
}

/// Why `rm` did not remove something.
enum RemoveError {
    Fs(FsError),
    CurrentFolder,
    ContainsCurrentFolder,
    TooDeep,
}

impl fmt::Display for RemoveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RemoveError::Fs(error) => error.fmt(f),
            RemoveError::CurrentFolder => f.write_str("is the current folder"),
            RemoveError::ContainsCurrentFolder => f.write_str("contains the current folder"),
            RemoveError::TooDeep => f.write_str("folders are nested too deeply"),
        }
    }
}

impl From<FsError> for RemoveError {
    fn from(error: FsError) -> Self {
        RemoveError::Fs(error)
    }
}

/// A failed removal: the path it failed on, and why.
type RemoveFailure = (String, RemoveError);

/// Removes the folder `root` with everything inside it.
fn remove_tree(output: &mut Output<'_>, root: &str) -> Result<(), RemoveFailure> {
    // The folders still to deal with. A folder is visited twice: first its
    // files are removed and its subfolders are put on top of it; when it
    // comes up again (marked `true`), it is empty and is removed itself.
    let mut pending: Vec<(String, bool)> = vec![(root.into(), false)];
    while let Some((folder, emptied)) = pending.pop() {
        if output.stopped() {
            return Ok(());
        }
        if emptied {
            if let Err(error) = output.env().remove(&folder) {
                return Err((folder, error.into()));
            }
            continue;
        }
        if path::components(&folder).count() > MAX_DEPTH {
            return Err((folder, RemoveError::TooDeep));
        }
        let entries = match output.env().list(&folder) {
            Ok(entries) => entries,
            Err(error) => return Err((folder, error.into())),
        };
        pending.push((folder.clone(), true));
        for (index, entry) in entries.iter().enumerate() {
            let child = path::join(&folder, &entry.name);
            if entry.is_dir {
                pending.push((child, false));
                continue;
            }
            if index % LINES_PER_CHECK == 0 && output.stopped() {
                return Ok(());
            }
            if let Err(error) = output.env().remove(&child) {
                return Err((child, error.into()));
            }
        }
    }
    Ok(())
}

/// Removes what the argument `shown` names.
fn remove(shell: &Shell, output: &mut Output<'_>, shown: &str, recursive: bool) -> Result<(), RemoveFailure> {
    let fail = |error: RemoveError| (String::from(shown), error);
    let path = shell.resolve(shown).map_err(|error| fail(error.into()))?;
    if path == path::ROOT {
        return Err(fail(FsError::RootFolder.into()));
    }
    let (path, is_dir) = stored_path(output.env(), &path).map_err(|error| fail(error.into()))?;
    if is_dir {
        // The current folder must stay: every relative path depends on it.
        if shell.cwd == path {
            return Err(fail(RemoveError::CurrentFolder));
        }
        if shell.cwd.strip_prefix(path.as_str()).is_some_and(|rest| rest.starts_with(path::SEPARATOR)) {
            return Err(fail(RemoveError::ContainsCurrentFolder));
        }
        if recursive {
            return remove_tree(output, &path);
        }
    }
    output.env().remove(&path).map_err(|error| fail(error.into()))
}

fn rm(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    let mut recursive = false;
    let mut targets = Vec::new();
    for argument in arguments {
        match argument.as_str() {
            "-r" => recursive = true,
            // A name that starts with "-" can be given as "./-name".
            option if option.len() > 1 && option.starts_with('-') => {
                output.usage_error(format_args!("unknown option {option}"));
                return Outcome::Continue;
            }
            _ => targets.push(argument.as_str()),
        }
    }
    if targets.is_empty() {
        output.usage_error("missing path");
        return Outcome::Continue;
    }
    for target in targets {
        if output.stopped() {
            break;
        }
        if let Err((subject, error)) = remove(shell, output, target, recursive) {
            output.error(&subject, error);
        }
    }
    Outcome::Continue
}

fn echo(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    let mut line = arguments.join(" ");
    line.push('\n');
    output.text(&line);
    Outcome::Continue
}

fn notepad(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    let path = match arguments {
        [] => None,
        [file] => {
            let resolved = shell.resolve(file).and_then(|path| match stored_path(output.env(), &path) {
                Ok((_, true)) => Err(FsError::IsAFolder),
                Ok((stored, false)) => Ok(stored),
                // A file that is not there yet: Notepad starts it, in a
                // folder that has to be there.
                Err(FsError::NotFound) => match stored_path(output.env(), path::parent(&path)) {
                    Ok((folder, true)) => Ok(path::join(&folder, path::file_name(&path).unwrap_or_default())),
                    Ok((_, false)) => Err(FsError::NotAFolder),
                    Err(error) => Err(error),
                },
                Err(error) => Err(error),
            });
            match resolved {
                Ok(path) => Some(path),
                Err(error) => {
                    output.error(file, error);
                    return Outcome::Continue;
                }
            }
        }
        [_, extra, ..] => {
            output.usage_error(format_args!("unexpected argument \"{extra}\""));
            return Outcome::Continue;
        }
    };
    if let Err(reason) = output.env().open_notepad(path.as_deref()) {
        output.error("Notepad", reason);
    }
    Outcome::Continue
}

fn clear(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    if no_arguments(arguments, output) {
        output.clear_screen();
    }
    Outcome::Continue
}

fn dmesg(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    if !no_arguments(arguments, output) {
        return Outcome::Continue;
    }
    let log = output.env().kernel_log();
    for (index, line) in log.split_inclusive('\n').enumerate() {
        if index % LINES_PER_CHECK == 0 && output.stopped() {
            break;
        }
        output.text(line);
    }
    Outcome::Continue
}

/// What follows `reg set`: a key, `=`, and a value. Keys have blanks in
/// them, so the words are put together again and taken apart at the sign.
fn reg_set(words: &[String], output: &mut Output<'_>) {
    let line = words.join(" ");
    let Some((key, value)) = line.split_once('=').map(|(key, value)| (key.trim(), value.trim())) else {
        output.failure("a value is stored with \"reg set <key> = <value>\"");
        return;
    };
    if key.is_empty() {
        output.failure("a value is stored with \"reg set <key> = <value>\"");
    } else if let Err(reason) = output.env().registry_set(key, value) {
        output.error(key, reason);
    }
}

/// What follows `reg rm`: a key.
fn reg_remove(words: &[String], output: &mut Output<'_>) {
    let key = words.join(" ");
    let key = key.trim();
    if key.is_empty() {
        output.failure("a value is removed with \"reg rm <key>\"");
        return;
    }
    match output.env().registry_remove(key) {
        Ok(true) => {}
        Ok(false) => output.error(key, "nothing is stored at this key"),
        Err(reason) => output.error(key, reason),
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
                    output.text("The registry holds nothing: everything is as it is when nothing was set.\n");
                }
                Ok(entries) if entries.is_empty() => output.error(key, "nothing is stored at or below this key"),
                Ok(entries) => {
                    for (index, (key, value)) in entries.iter().enumerate() {
                        if index % LINES_PER_CHECK == 0 && output.stopped() {
                            break;
                        }
                        output.text(&format!("{key} = {value}\n"));
                    }
                }
                Err(reason) => output.error(key, reason),
            }
        }
    }
    Outcome::Continue
}

fn reboot(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    if no_arguments(arguments, output) {
        Outcome::Reboot
    } else {
        Outcome::Continue
    }
}

fn shutdown(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    if no_arguments(arguments, output) {
        Outcome::Shutdown
    } else {
        Outcome::Continue
    }
}
