//! Scripted QEMU sessions: boot DuffOS headless, drive it with keyboard and
//! mouse input, take screenshots and check the serial log and the disk image.
//!
//! A script is a text file with one command per line; `#` starts a comment.
//! A line `option <name> ...` says something about the machine before it
//! starts. Every other line is a step, and the steps are done in their
//! order. Double quotes keep words together; `\"`, `\\` and `\n` stand for a
//! quote, a backslash and the end of a line inside them.
//!
//! What the system says about its volume depends on the file system, which the
//! command line can choose for all scenarios. A step behind the word `on-fat32` or
//! `on-duff` is only done if the volume of the system is that one, which on a live
//! medium is always FAT32:
//!
//! ```text
//! on-fat32 expect-serial "Mounted FAT32 volume"
//! on-duff expect-serial "Mounted DuffFS volume"
//! ```
//!
//! What is to be done many times stands once, between `repeat <times>` and `end`. A
//! `sleep` in there can say a second number: that many milliseconds more each time, so
//! that something else is interrupted at every round:
//!
//! ```text
//! repeat 100
//!   usb-plug target
//!   sleep 100 7
//!   usb-unplug target
//! end
//! ```
//!
//! The options and the steps are described at the top of the file they are
//! in, one for each area:
//!
//! | File | Options | Steps |
//! |---|---|---|
//! | [`options`] | the processor, the memory, the kernel's features, what the scenario needs of QEMU | |
//! | [`firmware`] | the firmware, its variables, what the kernel is told at its start | |
//! | [`disk`] | what the machine starts from, its disks, what is done to them beforehand | looking at the disks from the host |
//! | [`packages`] | packages that somebody has signed | |
//! | [`archives`] | | what this computer's own programs say about an archive |
//! | [`foreign`] | | what they say about a partition table and a FAT32 volume |
//! | [`backups`] | | what they make of the backups on a disk |
//! | [`input`] | the USB ports | keyboard, mouse, plugging and unplugging |
//! | [`network`] | the network | the cable, the lab |
//! | [`usb_lab`] | a USB device that the runner plays | what somebody does with it |
//! | [`sound`] | what the machine plays its sound on | listening to what it has played |
//! | [`memory`] | | what lies in the memory |
//! | [`expect`] | | what the system says and shows, waiting, the end |
//!
//! An area adds an option or a step in its file: a function, and a line in
//! the table `AREA` at its top. A new area is a file and a line in [`AREAS`].

use std::fs;
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::Child;
use std::str::FromStr;
use std::time::{Duration, Instant};

use duffos_fs::VolumeKind;
use duffos_kcore::keyboard::layout::{self, Layout};

use crate::disks::files;
use crate::lab::Lab;
use crate::qemu::disk::Target;
use crate::qemu::{self, Qmp};
use crate::scenarios::{self, Built};
use crate::usblab;
use crate::{Output, Paths, Result};

mod archives;
mod backups;
mod disk;
mod expect;
mod firmware;
mod foreign;
mod input;
mod memory;
mod network;
mod options;
mod packages;
mod sound;
mod usb_lab;

pub use disk::{PortToMake, sector_bytes_of};
pub use options::{ForAll, ScriptOptions};

/// What one area adds to the scripts.
struct Area {
    /// The options by their names. An option is asked for in the order of
    /// the script, before anything is built.
    options: &'static [(&'static str, SetOption)],
    /// The steps by their names.
    steps: &'static [(&'static str, Step)],
    /// Whether the options of the whole script go together.
    check_options: fn(&ScriptOptions) -> Result<()>,
    /// Whether a step of this area can be done on the machine the options
    /// describe. It is asked before anything is built or started, so that a
    /// mistake is not found after a minute of waiting.
    check_step: fn(&ScriptOptions, &Words) -> Result<()>,
}

type SetOption = fn(&mut ScriptOptions, &Words) -> Result<()>;
type Step = fn(&mut Runner, &Words) -> Result<()>;

/// The areas. No name of an option or of a step comes twice in them.
const AREAS: &[&Area] = &[
    &options::AREA,
    &firmware::AREA,
    &disk::AREA,
    &packages::AREA,
    &archives::AREA,
    &backups::AREA,
    &foreign::AREA,
    &input::AREA,
    &network::AREA,
    &usb_lab::AREA,
    &sound::AREA,
    &memory::AREA,
    &expect::AREA,
];

/// The steps that do something to the machine, along with those whose name
/// begins with `mouse-`. A wait behind one of them is for what comes of it:
/// text that was in the log before it says nothing about that, and the
/// runner remarks on it.
const ACTIONS: &[&str] =
    &["key", "key-down", "key-up", "type", "line", "usb-plug", "usb-unplug", "usb-in-and-out", "usb-lab", "cable", "lab", "monitor"];

/// The words of one option or step.
#[derive(Clone)]
struct Words {
    /// The first one, which says what it is.
    name: String,
    /// The others.
    words: Vec<String>,
}

impl Words {
    /// The word behind the name with this index, counted from 0.
    fn text(&self, index: usize) -> Result<&str> {
        self.words
            .get(index)
            .map(String::as_str)
            .ok_or_else(|| format!("{}: missing argument {}", self.name, index + 1).into())
    }

    /// The same as a number.
    fn number<T: FromStr>(&self, index: usize) -> Result<T> {
        let text = self.text(index)?;
        text.parse().map_err(|_| format!("{}: {text:?} is not a number it takes", self.name).into())
    }

    /// The same as a time in seconds, or `default` if there is no such word.
    fn seconds(&self, index: usize, default: u64) -> Result<Duration> {
        let seconds = if index < self.words.len() { self.number(index)? } else { default };
        Ok(Duration::from_secs(seconds))
    }
}

/// A step of a script, and the line it is on.
struct Command {
    line_number: usize,
    /// The step is about a system on this file system, and left out on another.
    only_on: Option<VolumeKind>,
    step: Step,
    words: Words,
}

/// Splits a line into words; double quotes group words and `\"`, `\\` and
/// `\n` are recognized inside them.
fn tokenize(line: &str) -> Result<Vec<String>> {
    let mut tokens = Vec::new();
    let mut chars = line.chars().peekable();
    while let Some(&ch) = chars.peek() {
        if ch.is_whitespace() {
            chars.next();
        } else if ch == '#' {
            break;
        } else if ch == '"' {
            chars.next();
            let mut token = String::new();
            loop {
                match chars.next() {
                    None => return Err("unterminated string".into()),
                    Some('"') => break,
                    Some('\\') => match chars.next() {
                        Some('n') => token.push('\n'),
                        Some(other) => token.push(other),
                        None => return Err("unterminated escape".into()),
                    },
                    Some(other) => token.push(other),
                }
            }
            tokens.push(token);
        } else {
            let mut token = String::new();
            while let Some(&ch) = chars.peek() {
                if ch.is_whitespace() {
                    break;
                }
                token.push(ch);
                chars.next();
            }
            tokens.push(token);
        }
    }
    Ok(tokens)
}

/// Steps that are done many times.
struct Repeated {
    /// The line it begins on.
    line_number: usize,
    times: u64,
    /// The index of the first step.
    from: usize,
}

impl Repeated {
    fn new(line_number: usize, words: &Words, from: usize) -> Result<Self> {
        let times = words.number(0)?;
        if times == 0 { Err("repeat: 0 times is not at all".into()) } else { Ok(Self { line_number, times, from }) }
    }

    /// Puts the steps for every round there, which has them for one.
    fn write_out(&self, commands: &mut Vec<Command>) -> Result<()> {
        let once = commands.split_off(self.from);
        for round in 0..self.times {
            for command in &once {
                let again = command.in_round(round).map_err(|error| format!("line {}: {error}", command.line_number))?;
                commands.push(again);
            }
        }
        Ok(())
    }
}

impl Command {
    /// The same step for one of many rounds: a `sleep` can be longer each time.
    fn in_round(&self, round: u64) -> Result<Self> {
        let mut words = self.words.clone();
        if words.name == "sleep" && words.words.len() > 1 {
            let (first, more): (u64, u64) = (words.number(0)?, words.number(1)?);
            words.words = vec![(first + round * more).to_string()];
        }
        Ok(Self { words, ..*self })
    }
}

/// Reads a script: its options, and its steps. What is wrong with it is
/// said here, with the number of the line, before anything is built.
fn parse(text: &str) -> Result<(ScriptOptions, Vec<Command>)> {
    let mut options = ScriptOptions::default();
    let mut commands = Vec::new();
    let mut repeated: Option<Repeated> = None;
    for (index, line) in text.lines().enumerate() {
        let line_number = index + 1;
        let on_line = |error| -> Box<dyn std::error::Error> { format!("line {line_number}: {error}").into() };
        let mut words = tokenize(line).map_err(on_line)?;
        if words.is_empty() {
            continue;
        }
        let mut name = words.remove(0);
        let only_on = name.strip_prefix("on-").map(files::kind_of).transpose().map_err(on_line)?;
        if only_on.is_some() {
            if words.is_empty() {
                return Err(on_line(format!("{name} needs a step").into()));
            }
            name = words.remove(0);
        }
        if name == "option" && only_on.is_none() {
            if words.is_empty() {
                return Err(on_line("which option?".into()));
            }
            let words = Words { name: words.remove(0), words };
            let known = AREAS.iter().flat_map(|area| area.options).find(|(name, _)| *name == words.name);
            let Some((_, set)) = known else {
                return Err(on_line(format!("unknown option {:?}", words.name).into()));
            };
            set(&mut options, &words).map_err(on_line)?;
        } else if name == "repeat" && only_on.is_none() {
            if repeated.is_some() {
                return Err(on_line("one repeat cannot stand in another".into()));
            }
            let words = Words { name, words };
            repeated = Some(Repeated::new(line_number, &words, commands.len()).map_err(on_line)?);
        } else if name == "end" && only_on.is_none() {
            let steps = repeated.take().ok_or_else(|| on_line("there is no repeat that ends here".into()))?;
            steps.write_out(&mut commands)?;
        } else {
            let known = AREAS.iter().flat_map(|area| area.steps).find(|(step, _)| *step == name);
            let Some(&(_, step)) = known else {
                return Err(on_line(format!("unknown command {name:?}").into()));
            };
            commands.push(Command { line_number, only_on, step, words: Words { name, words } });
        }
    }
    if let Some(repeated) = repeated {
        return Err(format!("line {}: repeat has no end", repeated.line_number).into());
    }
    options.config.check()?;
    for area in AREAS {
        (area.check_options)(&options)?;
        for command in &commands {
            if area.steps.iter().any(|(name, _)| *name == command.words.name) {
                (area.check_step)(&options, &command.words).map_err(|e| format!("line {}: {e}", command.line_number))?;
            }
        }
    }
    Ok((options, commands))
}

/// Kills the virtual machine when the script ends, however it ends.
struct Vm {
    child: Child,
}

impl Vm {
    fn has_exited(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(Some(_)))
    }

    fn end(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Vm {
    fn drop(&mut self) {
        self.end();
    }
}

/// A script while its machine runs.
struct Runner {
    vm: Vm,
    qmp: Qmp,
    /// Where the lines of the scenario go.
    output: Output,
    /// The folder of the screenshots, `build/shots`.
    shots: PathBuf,
    started: Instant,
    /// What the system says on the serial port.
    log: expect::SerialLog,
    /// The numbers the texts have given names.
    numbers: expect::Numbers,
    /// The guest's screen and pointer.
    pointer: input::Pointer,
    /// The layout of the keyboard that is typed on.
    keyboard: &'static Layout,
    /// The disks, for the host to look at.
    disks: disk::FromTheHost,
    /// The further ones, for those that are plugged in and pulled out.
    further_disks: Vec<Target>,
    /// The other end of the network cable, if the runner plays it.
    lab: Option<Lab>,
    /// The USB device that the runner plays, if the machine has one.
    usb_lab: Option<usblab::Lab>,
    /// What the machine plays, if it is written down.
    heard: sound::Heard,
    /// How many times as long as the script says a step waits.
    patience: u32,
}

impl Runner {
    fn say(&self, text: &str) {
        self.output.line(&format!("[{:7.2}s] {text}", self.started.elapsed().as_secs_f64()));
    }

    /// How long a step waits at most: the seconds that are the word with this
    /// index, or `default` without one, times the patience of the runner.
    fn time_to_wait(&self, words: &Words, index: usize, default: u64) -> Result<Duration> {
        Ok(words.seconds(index, default)?.saturating_mul(self.patience))
    }

    /// Runs a monitor command that says nothing unless something is wrong.
    fn monitor_quietly(&mut self, command: &str) -> Result<()> {
        let output = self.qmp.hmp(command)?;
        // A few say that it is done.
        if [r#""return": """#, r#""return": "OK\r\n""#].iter().any(|done| output.contains(done)) {
            Ok(())
        } else {
            Err(format!("QEMU did not do {command:?}: {}", output.trim()).into())
        }
    }
}

fn pause(milliseconds: u64) {
    std::thread::sleep(Duration::from_millis(milliseconds));
}

/// What a script asks for before its machine starts: its options, read the
/// way the script is run, so that a script that cannot be read is said
/// before anything starts.
pub fn options(script: &Path) -> Result<ScriptOptions> {
    let text = read(script)?;
    Ok(parse(&text).map_err(|e| format!("{}: {e}", script.display()))?.0)
}

/// The options of a script that is given as its text.
#[cfg(test)]
pub fn options_of(text: &str) -> Result<ScriptOptions> {
    Ok(parse(text)?.0)
}

fn read(script: &Path) -> Result<String> {
    fs::read_to_string(script).map_err(|e| format!("cannot read script {}: {e}", script.display()).into())
}

/// Runs a script file on its own, as `cargo xtask script` does: builds what
/// it needs and starts the machine in `build/`, and shows every step as it
/// happens. Returns an error describing the first failed step.
pub fn run_script(paths: &Paths, script: &Path, for_all: &ForAll) -> Result<()> {
    let options = options(script)?;
    for (accel, need) in options.asked_of_qemu() {
        if let Some(reason) = scenarios::obstacle(paths, accel, need)? {
            return Err(reason.into());
        }
    }
    let built = Built::build(paths, [&options])?;
    run_in(paths, script, &paths.build, &built, for_all, &Output::live())
}

/// Runs a script file in the machine whose folder is `folder` (`build/`,
/// or `build/machines/<number>` when several run at once), with the disk
/// image and the ISO image made from what `built` holds; the steps go to
/// `output`. Returns an error describing the first failed step.
pub fn run_in(
    paths: &Paths,
    script: &Path,
    folder: &Path,
    built: &Built,
    for_all: &ForAll,
    output: &Output,
) -> Result<()> {
    let (mut options, commands) = parse(&read(script)?)?;
    for_all.apply_to(&mut options);
    let disks = disk::prepare(&options, paths, folder, built, output)?;
    let shots = paths.build.join("shots");
    fs::create_dir_all(&shots)?;
    let log = expect::SerialLog::new(folder);
    let heard = sound::Heard::prepare(folder)?;
    options.network.serve(packages::make_for_the_lab(&options.packages, paths, built, options.wanted())?);
    // The lab listens before QEMU is there to connect to it.
    let lab = network::prepare(&mut options, output)?;
    let usb_lab = usb_lab::prepare(&mut options, folder, output)?;
    // So does the runner, on a port the system chooses: QEMU connects to
    // it as it starts.
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    options.config.console.qmp_port = Some(listener.local_addr()?.port());
    let child = qemu::spawn(folder, &options.config)?;
    let mut vm = Vm { child };
    let qmp = Qmp::accept(&listener, Duration::from_secs(20), || vm.has_exited())?;
    let mut runner = Runner {
        vm,
        qmp,
        output: output.clone(),
        shots,
        started: Instant::now(),
        log,
        numbers: expect::Numbers::default(),
        pointer: input::Pointer::new(&options),
        keyboard: layout::in_use(),
        disks,
        further_disks: options.config.disks.targets.clone(),
        lab,
        usb_lab,
        heard,
        patience: for_all.patience.unwrap_or(1),
    };

    for Command { line_number, only_on, step, words } in &commands {
        if only_on.is_some_and(|kind| kind != options.root_is_on()) {
            continue;
        }
        runner.say(&format!("{} {}", words.name, words.words.join(" ")));
        if ACTIONS.contains(&words.name.as_str()) || words.name.starts_with("mouse-") {
            runner.log.action();
        }
        if let Err(error) = step(&mut runner, words) {
            return Err(format!("{}:{line_number}: {} failed: {error}", script.display(), words.name).into());
        }
    }
    // A machine that still runs ends here, as if its power went.
    runner.vm.end();
    disk::look_at_what_is_left(&runner, &options).map_err(|error| format!("{}: {error}", script.display()))?;
    runner.say("script finished");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizer_handles_quotes_and_comments() {
        assert_eq!(tokenize(r#"line "ls /docs" # list"#).unwrap(), ["line", "ls /docs"]);
        assert_eq!(tokenize(r#"type "say \"hi\"""#).unwrap(), ["type", "say \"hi\""]);
        assert_eq!(tokenize("   ").unwrap(), Vec::<String>::new());
        assert!(tokenize(r#"type "open"#).is_err());
    }

    #[test]
    fn options_are_separated_from_steps() {
        let (options, commands) = parse("option cpu qemu64\n\noption no-reboot\nsleep 5 # a while\n").unwrap();
        assert_eq!(options.config.machine.cpu.as_deref(), Some("qemu64"));
        assert!(options.config.console.no_reboot);
        assert!(options.config.console.headless);
        assert_eq!(commands.len(), 1);
        assert_eq!((commands[0].line_number, commands[0].words.name.as_str()), (4, "sleep"));
        assert_eq!(commands[0].words.words, ["5"]);
    }

    #[test]
    fn a_step_can_be_for_one_file_system_only() {
        let (_, commands) = parse("sleep 1\non-fat32 sleep 2\non-duff type \"on-duff\"\n").unwrap();
        let steps: Vec<_> = commands.iter().map(|command| (command.only_on, command.words.name.as_str())).collect();
        assert_eq!(steps, [(None, "sleep"), (Some(VolumeKind::Fat32), "sleep"), (Some(VolumeKind::Duff), "type")]);
    }

    #[test]
    fn steps_can_be_done_many_times() {
        let steps = |script: &str| -> Vec<String> {
            let (_, commands) = parse(script).unwrap();
            commands.iter().map(|Command { words, .. }| format!("{} {}", words.name, words.words.join(" "))).collect()
        };
        assert_eq!(
            steps("sleep 1\nrepeat 3\n  sleep 10 5\n  type a\nend\nsleep 2\n"),
            ["sleep 1", "sleep 10", "type a", "sleep 15", "type a", "sleep 20", "type a", "sleep 2"]
        );
        assert_eq!(steps("repeat 2\nend\n"), Vec::<String>::new());
    }

    #[test]
    fn what_is_wrong_with_a_script_is_said_with_its_line() {
        for (script, wanted) in [
            ("option bogus\n", "line 1: unknown option \"bogus\""),
            ("option\n", "line 1: which option?"),
            ("sleep 5\ndance\n", "line 2: unknown command \"dance\""),
            ("\noption cpu\n", "line 2: cpu: missing argument 1"),
            ("option memory much\n", "line 1: memory: \"much\" is not a number it takes"),
            ("type \"open\n", "line 1: unterminated string"),
            ("sleep 5\ncable out\n", "line 2: cable needs a network (option network)"),
            ("option media iso\nquit\nhost-ls /\n", "line 3: host-ls looks at a disk, which this machine does not have"),
            ("on-ntfs sleep 5\n", "line 1: the file systems are fat32 and duff, not \"ntfs\""),
            ("on-duff\n", "line 1: on-duff needs a step"),
            ("on-duff option no-reboot\n", "line 1: unknown command \"option\""),
            ("sleep 1\nrepeat 2\nsleep 1\n", "line 2: repeat has no end"),
            ("repeat 2\nrepeat 2\n", "line 2: one repeat cannot stand in another"),
            ("sleep 1\nend\n", "line 2: there is no repeat that ends here"),
            ("repeat 0\n", "line 1: repeat: 0 times is not at all"),
            ("repeat often\n", "line 1: repeat: \"often\" is not a number it takes"),
            ("repeat 2\nsleep 5 long\nend\n", "line 2: sleep: \"long\" is not a number it takes"),
            // More devices than the machine has ports for.
            (
                "option disk-bus usb\noption target-disk 64 usb\noption usb keyboard mouse\n",
                "the USB controller takes 3 devices and no more: QEMU would put a hub in between",
            ),
            (&"option target-disk 64\n".repeat(5), "no SATA port is left for the disk target5"),
        ] {
            assert_eq!(parse(script).map(drop).unwrap_err().to_string(), wanted);
        }
    }

    /// The file of each area, for what it says about its options and steps.
    const FILES: [&str; 13] = [
        include_str!("options.rs"),
        include_str!("firmware.rs"),
        include_str!("disk.rs"),
        include_str!("packages.rs"),
        include_str!("archives.rs"),
        include_str!("backups.rs"),
        include_str!("foreign.rs"),
        include_str!("input.rs"),
        include_str!("network.rs"),
        include_str!("usb_lab.rs"),
        include_str!("sound.rs"),
        include_str!("memory.rs"),
        include_str!("expect.rs"),
    ];

    #[test]
    fn every_option_and_step_is_described_and_there_once() {
        assert_eq!(AREAS.len(), FILES.len());
        for (area, file) in AREAS.iter().zip(FILES) {
            let described: Vec<&str> = file.lines().map_while(|line| line.strip_prefix("//!")).collect();
            let says = |start: &str| {
                described.iter().flat_map(|line| line.split('|')).any(|part| {
                    part.trim_start().strip_prefix(start).is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
                })
            };
            for (name, _) in area.options {
                assert!(says(&format!("option {name}")), "option {name} is not described at the top of its file");
            }
            for (name, _) in area.steps {
                assert!(says(name), "{name} is not described at the top of its file");
            }
        }
        for names in [
            AREAS.iter().flat_map(|area| area.options).map(|(name, _)| *name).collect::<Vec<_>>(),
            AREAS.iter().flat_map(|area| area.steps).map(|(name, _)| *name).collect(),
        ] {
            let mut once = names.clone();
            once.sort_unstable();
            once.dedup();
            assert_eq!(once.len(), names.len(), "a name comes twice in {names:?}");
        }
    }
}
