//! What the machine plays its sound on, and listening to what it has played:
//!
//! ```text
//! option sound [<device>...]    write what the machine plays into sound.wav, in the
//!                               folder of the machine, and give it these devices to
//!                               play on: hda (a controller for Intel HD Audio, with a
//!                               codec that plays and records), hda-line (the same
//!                               without interrupts by message), hda-ich9 (a newer
//!                               one, with a codec that only plays), hda-micro (a codec
//!                               with a loudspeaker and a microphone), hda-empty (a
//!                               controller without a codec), usb (the loudspeaker of
//!                               `option usb`). None of them has to be there: the
//!                               loudspeaker can be plugged in later, or be on a port
//!                               that `option usb` names
//!
//! wait-sound <ms> [secs]        wait until the machine has played for so much longer, for 30 s at
//!                               most: a pause as long as `sleep`, but by the time of the machine
//!                               and not of this computer. While no device plays nothing is
//!                               written, and it goes on to wait
//! host-sound <Hz> <ms> [alone] [left | right]
//!                               fail unless the machine has played this tone (after
//!                               exit) for at least so long, on both sides; of ten
//!                               pieces of 50 ms one may be without it, because the
//!                               machine is an emulated one. 440+1000 are two tones at
//!                               once. With `alone` nothing else may be heard with
//!                               them, and with a side they are heard there and not on
//!                               the other. Each looks behind the place that the one before
//!                               it has found, so several of them say in which order
//!                               something was heard. It says where the tone was, and
//!                               what was played instead if it was not
//! host-silence [<ms>]           fail if the machine has played anything but silence;
//!                               or, with a time, unless there was silence for so long
//!                               behind the place that the step before has found, while
//!                               a device was playing: QEMU writes nothing otherwise
//! host-played-at-most <ms>      fail if a device has played for longer than so long,
//!                               silence included: for one that should have stopped
//! ```

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::Result;
use crate::qemu::{sound, usb};
use crate::sound::{Recording, Side, Wanted, ms_of as sound_ms};

use super::{Area, Runner, ScriptOptions, Words};

pub(super) const AREA: Area = Area {
    options: &[("sound", option)],
    steps: &[
        ("wait-sound", wait_sound),
        ("host-sound", host_sound),
        ("host-silence", host_silence),
        ("host-played-at-most", host_played_at_most),
    ],
    check_options,
    check_step,
};

/// What the runner needs to listen.
pub(super) struct Heard {
    /// The file with what the machine plays.
    file: PathBuf,
    /// The piece of it that the next step begins with.
    from: usize,
}

impl Heard {
    /// For the machine in this folder, before it starts. QEMU makes the file with the
    /// first thing that is played, so one that an earlier machine has left is
    /// removed: it would be listened to.
    pub(super) fn prepare(folder: &Path) -> Result<Self> {
        let file = folder.join(sound::RECORDING);
        if file.exists() {
            fs::remove_file(&file)?;
        }
        Ok(Self { file, from: 0 })
    }
}

fn option(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    options.config.sound.recorded = true;
    for name in &words.words {
        if name == "usb" {
            options.config.usb.devices.get_or_insert_default().push(usb::LOUDSPEAKER.into());
        } else if sound::is_controller(name) && !options.config.sound.controllers.contains(name) {
            options.config.sound.controllers.push(name.clone());
        } else {
            return Err(format!("no sound device {name:?}, or there is one already (use: {}, usb)", sound::controllers()).into());
        }
    }
    Ok(())
}

fn check_options(options: &ScriptOptions) -> Result<()> {
    let is_loudspeaker = |name: &String| usb::name_and_port(name).is_some_and(|(what, _)| what == usb::LOUDSPEAKER);
    if !options.config.sound.recorded && options.config.usb.devices.iter().flatten().any(is_loudspeaker) {
        return Err("a loudspeaker needs a file that it is written to: `option sound`".into());
    }
    Ok(())
}

/// The tone a step looks for. It is in the words from this one on.
pub(super) fn wanted(words: &Words, from: usize) -> Result<Wanted> {
    let mut wanted = Wanted::parse(words.text(from)?, words.number(from + 1)?)?;
    for word in words.words.iter().skip(from + 2) {
        match word.as_str() {
            "alone" => wanted.alone = true,
            "left" => wanted.side = Some(Side::Left),
            "right" => wanted.side = Some(Side::Right),
            other => {
                return Err(format!("{} takes `alone`, `left` or `right` behind the time, not {other:?}", words.name).into());
            }
        }
    }
    Ok(wanted)
}

fn check_step(options: &ScriptOptions, words: &Words) -> Result<()> {
    if !options.config.sound.recorded {
        return Err(format!("{} needs a machine whose sound is written down (option sound)", words.name).into());
    }
    match words.name.as_str() {
        "host-sound" => wanted(words, 0).map(drop),
        "host-silence" => silent_for(words).map(drop),
        _ => words.number::<u32>(0).map(drop),
    }
}

/// How long there has to be silence, if not all the time.
fn silent_for(words: &Words) -> Result<Option<u32>> {
    if words.words.is_empty() {
        return Ok(None);
    }
    match words.number(0)? {
        0 => Err("silence lasts longer than nothing".into()),
        ms => Ok(Some(ms)),
    }
}

fn wait_sound(runner: &mut Runner, words: &Words) -> Result<()> {
    let (ms, timeout) = (words.number::<u64>(0)?, runner.time_to_wait(words, 1, 30)?);
    let deadline = Instant::now() + timeout;
    // Before anything is played there is no file.
    let played = |runner: &Runner| fs::metadata(&runner.heard.file).map_or(0, |file| sound_ms(file.len()));
    let before = played(runner);
    while played(runner) < before + ms {
        if runner.vm.has_exited() {
            return Err("QEMU has exited".into());
        }
        if Instant::now() >= deadline {
            let heard = played(runner) - before;
            return Err(format!("the machine has played for {heard} ms of {ms} within {} s", timeout.as_secs()).into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

/// What the machine has played. It must have ended: QEMU keeps the last moments for
/// itself until then.
fn recording(runner: &mut Runner) -> Result<Recording> {
    if !runner.vm.has_exited() {
        return Err("host-* commands need QEMU to have exited (use wait-exit or quit first)".into());
    }
    Recording::read(&runner.heard.file)
}

fn host_sound(runner: &mut Runner, words: &Words) -> Result<()> {
    let wanted = wanted(words, 0)?;
    let found = recording(runner)?.find(&wanted, runner.heard.from)?;
    runner.heard.from = found.pieces.end;
    runner.say(&format!("  {}", found.describe(&wanted)));
    Ok(())
}

fn host_silence(runner: &mut Runner, words: &Words) -> Result<()> {
    let recording = recording(runner)?;
    match silent_for(words)? {
        None => recording.is_silent(),
        Some(ms) => {
            runner.heard.from = recording.find_silence(ms, runner.heard.from)?.end;
            Ok(())
        }
    }
}

fn host_played_at_most(runner: &mut Runner, words: &Words) -> Result<()> {
    recording(runner)?.is_over_after(words.number(0)?)
}

#[cfg(test)]
mod tests {
    use super::super::parse;

    #[test]
    fn a_machine_has_the_sound_devices_its_script_names() {
        let machine = |script: &str| parse(script).unwrap().0.config;
        assert!(!machine("sleep 5\n").sound.recorded);
        let two = machine("option sound hda-empty\noption sound hda\nquit\nhost-sound 440 2000\nhost-silence 50\nhost-silence\nhost-played-at-most 9000\nwait-sound 500\nwait-sound 500 90\n");
        assert!(two.sound.recorded);
        assert_eq!(two.sound.controllers, ["hda-empty", "hda"]);
        assert_eq!(two.usb.devices, None);
        let usb = machine("option usb mouse\noption sound hda usb\nhost-sound 440+1000 50 alone\n");
        assert_eq!(usb.sound.controllers, ["hda"]);
        assert_eq!(usb.usb.devices.unwrap(), ["mouse", "loudspeaker"]);
        assert!(machine("option sound\noption usb loudspeaker@1\n").sound.recorded);
    }

    #[test]
    fn what_cannot_be_heard_is_said_before_the_start() {
        for wrong in [
            "option sound trumpet\n",
            "option sound hda hda\n",
            "host-silence\n",
            "host-sound 440 2000\n",
            "wait-sound 500\n",
            "option sound hda\nwait-sound\n",
            "option sound hda\nhost-sound\n",
            "option sound hda\nhost-sound 440\n",
            "option sound hda\nhost-sound A 2000\n",
            "option sound hda\nhost-sound 440 2000 loudly\n",
            "option sound hda\nhost-sound 440 0\n",
            "option sound hda\nhost-silence 0\n",
            "option sound hda\nhost-silence long\n",
            "option sound hda\nhost-played-at-most\n",
            // Three devices are what the controller takes.
            "option sound usb\noption usb mouse keyboard tablet\n",
            "option usb loudspeaker@1\n",
        ] {
            assert!(parse(wrong).is_err(), "{wrong:?}");
        }
    }
}
