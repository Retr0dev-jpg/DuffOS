//! A USB device that the runner plays, for what QEMU has no device for (see
//! `usblab/`):
//!
//! ```text
//! option usb-lab <device>       give the machine a USB controller with a device that
//!                               the runner plays, mostly at full speed: nkro-keyboard, with a
//!                               bit for every key and keys for the volume, but
//!                               without the boot protocol; touchpad, one for five
//!                               fingers and 105 by 65 mm large; echo, which no driver
//!                               of the system wants, and which gives a program back what
//!                               it gets; printer, one of several printers; headset,
//!                               which plays by a clock of its own; camera, which films
//!                               coloured bars and counts its pictures; bluetooth, an adapter
//!                               with keyboards and mice around it; card-reader, whose
//!                               cards can be changed; or liar, which is not
//!                               as it should be. It is plugged in when the machine
//!                               starts, and gets the port behind the devices of
//!                               `option usb` and counts as one of them. The liar is
//!                               only there from the start with the name of its lie
//!                               behind it. Where QEMU cannot do it, the scenario is
//!                               skipped
//!
//! usb-lab unplug                pull the device out
//! usb-lab plug                  plug it in, after pulling it out if it is there. It
//!                               is as it was at the start: no key is held, and it
//!                               was not told anything
//! usb-lab plug <lie>            the same for the liar, as another device each time.
//!                               The names are at the top of `usblab/liar.rs`
//! usb-lab plug [silent | stalls | full | many | with-keyboard]
//!                               the same for the echo, which behaves as it is told
//!                               here (`usblab/echo.rs`). The words can also stand
//!                               behind its name in `option usb-lab`
//! usb-lab plug [postscript | ipp | old | secret | rubbish | moody] [slow]
//!              [no-serial | another]
//!                               the same for the printer: which one it is
//!                               (`usblab/printer.rs`). One with the same words still has
//!                               what it had of a document. The words can also stand
//!                               behind its name in `option usb-lab`
//! usb-lab plug [converter] [fast | slow] [cd] [nonsense | stalls | silent | late]
//!              [keys]
//!                               the same for the headset (`usblab/headset.rs`). The words
//!                               can also stand behind its name in `option usb-lab`
//! usb-lab plug [fast | bulk] [two] [slow | torn | rubbish | silent | refuses | h264]
//!                               the same for the camera (`usblab/camera.rs`). The words
//!                               can also stand behind its name in `option usb-lab`
//! usb-lab plug [old | another | vague | needs-file | low-energy | silent]
//!                               the same for the adapter for Bluetooth (`usblab/bluetooth.rs`).
//!                               What was paired stays paired. The words can also stand
//!                               behind its name in `option usb-lab`
//! usb-sound <number> <Hz> <ms> [alone]  fail unless the headset has played this tone when it
//!                               played for the so-manyth time, as `host-sound` does it.
//!                               What it plays is over when the machine ends the stream, or
//!                               the headset is pulled out; it says so (`played for ...`)
//! usb-lab plug [hybrid] [stubborn] [without-mouse] [rubbish]
//!                               the same for the touchpad (`usblab/touchpad.rs`): one that
//!                               needs several reports for more than two fingers, one that
//!                               stays a mouse whatever it is told, one that is none, and one
//!                               that also sends what makes no sense. The words can also
//!                               stand behind its name in `option usb-lab`
//! usb-lab paper out | in        take the paper out of the printer, or put it in again
//! usb-lab say "<text>"          the printer says a line to whoever listens
//! usb-pages <number> ["<text>" ...]  read the document that came as the so-manyth to the
//!                               printer, as `lab-pages` does, and fail unless each text
//!                               is in what there is to say about it
//! usb-lab plug [<card> | empty] ... [locked | locked-silently | restless]
//!                               the same for the card reader (`usblab/reader.rs`): what is
//!                               in its slots, one after the other, whether it writes, and
//!                               whether it says of every sector that the card was changed.
//!                               A card is a disk of `option target-disk ... card`, or
//!                               unusable: one that is broken. The words can also stand
//!                               behind its name in `option usb-lab`
//! usb-lab card <card> [in <slot>] [after <n> writes]
//!                               put a card in, for the one that is there, now or when so
//!                               many further writes to that slot were done
//! usb-lab card out [of <slot>]  take the card out
//! usb-lab lock | unlock         move the switch of the cards against writing
//! usb-lab ring                  ring the bell of the echo: its interrupt endpoint says
//!                               how often that was done
//! usb-lab key <name>            press a key of the keyboard, by the names of the step
//!                               `key` (it has no number pad), and by volumeup,
//!                               volumedown, audiomute, audioplay, audiostop,
//!                               audionext, audioprev, brightnessup, brightnessdown.
//!                               Several joined with "-" go down in the same moment
//! usb-lab key <name> down | up  press them and leave them down, or let them go
//! usb-lab type "<text>"         type text on it, on a keyboard with the layout of the
//!                               step `keyboard`
//! usb-lab touch <x>,<y> [to <x>,<y>] in <ms> [pressed] [stays]
//!                               put a finger on the touchpad at this point, in
//!                               millimetres from its upper left corner (40.5,30), and
//!                               lift it after that time, five seconds at most; with
//!                               `to` it moves there meanwhile. With `pressed` it
//!                               presses the pad down before it moves and lets go of
//!                               it at the end, which is a click or a drag. Further
//!                               fingers stand behind `and`:
//!                               touch 40,20 to 40,40 and 60,20 to 60,40 in 300
//!                               With `stays` nobody lifts them at the end, nor lets go
//!                               of the pad: that comes with the next step, or with
//!                               `usb-lab lift` alone
//! usb-lab tap [<fingers>]       touch the pad for a moment, with one finger or several
//!                               beside each other in the middle of it. What stands
//!                               behind `then` follows at once, as a hand does it that
//!                               clicks twice or drags: tap then touch 40,30 to 60,30 in
//!                               400
//! usb-lab near | away | sleep | wake <device>
//!                               switch a Bluetooth device on, take it out of reach, have it
//!                               end its connection by itself, or have it call the computer.
//!                               That it is out of reach the adapter notices after as long as
//!                               it was told to wait for a sign of it, twenty seconds otherwise.
//!                               The devices are at the top of `usblab/bluetooth.rs`: the
//!                               keyboard and the mouse are switched on at the start
//! usb-lab take <device>         take a Bluetooth device into the hands: `key`, `type` and the
//!                               steps below are done with it. At the start it is the
//!                               keyboard. If it is asleep, it wakes up first
//! usb-lab type-the-number [<digits>]  type the number on it that the computer shows, or these
//!                               digits
//! usb-lab show-the-number       have the lab say which number it shows
//! usb-lab move <right>,<down>   move the mouse
//! usb-lab wheel <turns>         turn its wheel
//! usb-lab click                 click with it, or press the button: button down | up
//! usb-lab refuses | garbles | falls-silent | short-keys | forgets | impostor | good <device>
//!                               from now on it does not want to be paired; says rubbish, or
//!                               nothing after a while; has keys that are too short; does not
//!                               know the computer any more; is somebody else with its address
//!                               and its name; or does as it should again
//! usb-lab decrypts | intrudes <device>
//!                               its connection is not encrypted any more; or somebody sends
//!                               the key x for it without being asked
//! usb-lab stranger              a keyboard that nobody has paired calls, and types an x
//! usb-lab dies | fails | babbles  the adapter does not answer any more, says that it has
//!                               failed, or says what nobody understands, without a pause
//! wait-usb "<text>" [secs]      wait until what the USB lab says after the text of the
//!                               previous wait-usb contains <text>
//! expect-usb "<text>"           fail unless the USB lab has said <text>
//! reject-usb "<text>"           fail if the USB lab has said <text>
//! ```
//!
//! A step is over when QEMU has heard of it, and by then the lab has said what it
//! has to say about it. One for the keyboard or the touchpad is over when QEMU has
//! got all its reports. If the machine does not ask for any within ten seconds, the
//! step fails. A slow system may still be busy with them, and those it has not
//! fetched are gone when the device is: before `usb-lab unplug`, wait for what
//! comes of the last one.
//!
//! The lab says, with the name of the device in front: `plugged in`, `unplugged`,
//! `configuration <n>` and `its reports are wanted`, which the firmware makes it
//! say as well; `setting <n> of interface <n>`; `refused: ...` for a request it does not
//! know; `called off: ...` for one that the machine does not wait for any more; `lights: ...`
//! for those of the keyboard; what the touchpad is told to be; and what the printer has got
//! (`got <n> KiB: PCL, 3 pages`) and is told to forget (`forgets <n> KiB of a document`). The
//! card reader says which card is in which slot (`slot 1: target2 instead of target`), and when a
//! card is written to for the first time (`slot 1: the first write to target2`). The
//! headset says how loud and how fast it is to play, and how that went: `played for <n> ms with
//! <n> frames a second; it ran dry: never; it had too much: never; nothing came: never`. The camera says what it is to send,
//! `is to send YUY2, 160 x 120, 10 a second`, and then `on` and `off after <n> pictures`.

use std::path::Path;
use std::time::Duration;

use duffos_kcore::keyboard::layout::Layout;

use crate::sound::Recording;
use crate::usblab::{CARD_READER, Lab, Wanted};
use crate::{Output, Result, lab_printer};

use super::disk::says_all;
use super::expect::Expected;
use super::{Area, Runner, ScriptOptions, Words, disk, input, sound};

pub(super) const AREA: Area = Area {
    options: &[("usb-lab", usb_lab)],
    steps: &[
        ("usb-lab", step),
        ("usb-pages", usb_pages),
        ("usb-sound", usb_sound),
        ("wait-usb", wait_usb),
        ("expect-usb", expect_usb),
        ("reject-usb", reject_usb),
    ],
    check_options,
    check_step,
};

/// So long the machine has to take the reports of one step.
const TAKES_AT_MOST: Duration = Duration::from_secs(10);

fn usb_lab(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    if options.usb_lab.is_some() {
        return Err("the USB lab has one device".into());
    }
    options.usb_lab = Some(Wanted::parse(&words.words)?);
    // The number is known when the lab has started.
    options.config.usb.lab = Some(0);
    Ok(())
}

fn check_options(options: &ScriptOptions) -> Result<()> {
    let reader = options.usb_lab.as_ref().filter(|wanted| wanted.name() == CARD_READER);
    let cards = disk::cards(options, Path::new(""));
    if !cards.is_empty() && reader.is_none() {
        return Err(format!("a disk that is a card needs option usb-lab {CARD_READER}").into());
    }
    reader.map_or(Ok(()), |reader| check_cards(options, reader.words()))
}

/// Fails if the words name a further disk that is no card.
fn check_cards(options: &ScriptOptions, words: &[String]) -> Result<()> {
    let cards = disk::cards(options, Path::new(""));
    let is_none = |word: &&String| word.starts_with("target") && !cards.iter().any(|card| card.name == **word);
    words.iter().find(is_none).map_or(Ok(()), |word| Err(format!("the machine has no card {word:?}").into()))
}

fn check_step(options: &ScriptOptions, words: &Words) -> Result<()> {
    let wanted = options.usb_lab.as_ref().ok_or_else(|| format!("{} needs option usb-lab", words.name))?;
    match words.name.as_str() {
        "usb-lab" if wanted.name() == CARD_READER => check_cards(options, &words.words)?,
        "usb-lab" => {}
        "usb-sound" => return sound::wanted(words, 1).map(drop),
        _ => return Ok(()),
    }
    match words.words.as_slice() {
        // Which characters there are depends on the layout, and that on the
        // steps before this one.
        [first, _] if first == "type" => wanted.check(&["key".into(), "a".into()]),
        words => wanted.check(words),
    }
}

/// Starts the lab if the script asks for one. The disks of the machine are in `folder`.
pub(super) fn prepare(options: &mut ScriptOptions, folder: &Path, output: &Output) -> Result<Option<Lab>> {
    let cards = disk::cards(options, folder);
    let Some(wanted) = &mut options.usb_lab else {
        return Ok(None);
    };
    wanted.cards = cards;
    let lab = Lab::start(wanted, output.clone())?;
    options.config.usb.lab = Some(lab.port());
    Ok(Some(lab))
}

/// What the lab has to do for a step: a text is typed one key after the other.
fn steps_of(words: &Words, layout: &Layout) -> Result<Vec<Vec<String>>> {
    let [first, text] = words.words.as_slice() else {
        return Ok(vec![words.words.clone()]);
    };
    if first != "type" {
        return Ok(vec![words.words.clone()]);
    }
    let mut steps = Vec::new();
    for ch in text.chars() {
        let keys = input::keys_for(layout, ch).ok_or_else(|| format!("no key has {ch:?} in the {} layout", layout.name))?;
        steps.extend(keys.into_iter().map(|key| vec!["key".into(), key]));
    }
    Ok(steps)
}

/// The lab of this machine.
fn lab_of(runner: &mut Runner) -> Result<&mut Lab> {
    runner.usb_lab.as_mut().ok_or_else(|| "this machine has no device of the USB lab (option usb-lab)".into())
}

fn step(runner: &mut Runner, words: &Words) -> Result<()> {
    let timeout = TAKES_AT_MOST.saturating_mul(runner.patience);
    let steps = steps_of(words, runner.keyboard)?;
    let lab = lab_of(runner)?;
    steps.iter().try_for_each(|step| lab.order(step, timeout))
}

fn usb_pages(runner: &mut Runner, words: &Words) -> Result<()> {
    let number: usize = words.number(0)?;
    let document = lab_of(runner)?.document(number).ok_or_else(|| format!("the printer has got no document {number}"))?;
    let said = lab_printer::read(&document).map_err(|error| format!("document {number}: {error}"))?;
    says_all(runner, "the document", &said, &words.words[1..])
}

fn usb_sound(runner: &mut Runner, words: &Words) -> Result<()> {
    let (number, wanted) = (words.number(0)?, sound::wanted(words, 1)?);
    let played = lab_of(runner)?.document(number).ok_or_else(|| format!("the headset has not played for the {number}. time"))?;
    let found = Recording::of(&played).find(&wanted, 0)?;
    runner.say(&format!("  {}", found.describe(&wanted)));
    Ok(())
}

fn wait_usb(runner: &mut Runner, words: &Words) -> Result<()> {
    let (text, timeout) = (words.text(0)?, runner.time_to_wait(words, 1, 30)?);
    let expected = Expected::new(text);
    let known = runner.numbers.clone();
    let mut numbers = None;
    let found = lab_of(runner)?.wait(timeout, |said| {
        let found = expected.find(said, &known)?;
        numbers = Some(found.numbers);
        Some(found.place.end)
    });
    runner.numbers.extend(numbers.into_iter().flatten());
    match found {
        true => Ok(()),
        false if runner.vm.has_exited() => {
            Err(format!("timed out waiting for the USB lab to say {text:?} (QEMU has exited)").into())
        }
        false => Err(format!("timed out waiting for the USB lab to say {text:?}").into()),
    }
}

fn expect_usb(runner: &mut Runner, words: &Words) -> Result<()> {
    let text = words.text(0)?;
    let said = lab_of(runner)?.said();
    let found = Expected::new(text).find(&said, &runner.numbers);
    runner.numbers.extend(found.ok_or_else(|| format!("the USB lab has not said {text:?}"))?.numbers);
    Ok(())
}

fn reject_usb(runner: &mut Runner, words: &Words) -> Result<()> {
    let text = words.text(0)?;
    let said = lab_of(runner)?.said();
    if Expected::new(text).is_in(&said, &runner.numbers) {
        Err(format!("the USB lab has said {text:?}").into())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use duffos_kcore::keyboard::layout::ALL;

    use super::super::{input, parse};

    #[test]
    fn a_machine_has_the_device_its_script_names() {
        let (options, _) = parse("sleep 5\n").unwrap();
        assert!(options.usb_lab.is_none() && options.config.usb.lab.is_none());
        let (options, steps) = parse(
            "option usb mouse\noption usb-lab nkro-keyboard\nusb-lab type \"Is it so? $5!\"\nusb-lab key f13-a down\n\
             usb-lab key volumeup\nusb-lab unplug\nusb-lab plug\nwait-usb \"lights: {n}\" 5\nexpect-usb \"x\"\nreject-usb \"y\"\n",
        )
        .unwrap();
        assert!(options.usb_lab.is_some() && options.config.usb.lab.is_some());
        assert_eq!(steps.len(), 8);
        // Whether QEMU can do it is asked before the machine starts.
        let asked: Vec<Option<&str>> = options.asked_of_qemu().map(|(_, need)| need.map(|need| need.name)).collect();
        assert_eq!(asked, [None, Some("usb-redir")]);

        for right in [
            "option usb-lab touchpad\nusb-lab tap\nusb-lab tap 2\nusb-lab touch 40.0,30.0 to 60.0,30.0 in 200\n",
            "option usb-lab touchpad\nusb-lab touch 40,20 to 40,40 and 60,20 to 60,40 in 300 pressed\n",
            "option usb-lab touchpad hybrid\nusb-lab tap then touch 40,20 in 300 pressed stays\nusb-lab lift\nusb-lab plug stubborn without-mouse\n",
            "option usb-lab liar\nusb-lab plug length-zero\nusb-lab unplug\n",
            "option usb-lab liar length-zero\n",
            "option usb-lab echo\nusb-lab ring\nusb-lab plug full\n",
            "option usb-lab echo with-keyboard\nusb-lab type \"a\"\nusb-lab plug\n",
            "option usb-lab printer\nusb-lab paper out\nusb-lab say \"a word\"\nusb-lab plug ipp slow\nusb-pages 1 \"PCL\"\n",
            "option usb-lab liar\noption usb keyboard mouse\n",
            "option usb-lab bluetooth old\nusb-lab near console\nusb-lab take mouse\nusb-lab move 5,-3\nusb-lab type \"a\"\n",
            "option usb-lab card-reader target empty locked\noption target-disk 48 card\noption target-disk 48 fat32:A card\n\
             usb-lab card target2 in 2\nusb-lab card target2 after 3 writes\nusb-lab card out of 1\nusb-lab unlock\n",
        ] {
            assert!(parse(right).is_ok(), "{right:?}");
        }
    }

    #[test]
    fn the_keyboard_has_the_keys_of_every_layout() {
        let keyboard = parse("option usb-lab nkro-keyboard\n").unwrap().0.usb_lab.unwrap();
        for layout in &ALL {
            for character in (' '..='~').chain('\u{A0}'..='\u{17F}').chain(['\n', '\t', '€']) {
                for key in input::keys_for(layout, character).into_iter().flatten() {
                    assert!(keyboard.check(&["key".into(), key.clone()]).is_ok(), "{}: {character:?} is {key}", layout.name);
                }
            }
        }
    }

    #[test]
    fn what_the_device_cannot_do_is_said_before_the_start() {
        for wrong in [
            "option usb-lab\n",
            "option usb-lab scanner\n",
            "option usb-lab printer ipp old\n",
            "option usb-lab printer\nusb-lab paper wet\n",
            "option usb-lab touchpad large\n",
            "option usb-lab liar the-truth\n",
            "option usb-lab echo loud\n",
            "option usb-lab bluetooth blue\n",
            "option usb-lab bluetooth\nusb-lab near nobody\n",
            "option usb-lab echo\nusb-lab key a\n",
            "option usb-lab touchpad\noption usb-lab liar\n",
            // Three devices, and this would be the fourth.
            "option usb-lab liar\noption usb keyboard mouse tablet\n",
            // Without the lab, and what its device does not know.
            "usb-lab unplug\n",
            "wait-usb \"x\"\n",
            "option usb keyboard\nexpect-usb \"x\"\n",
            "option usb-lab touchpad\nusb-lab key a\n",
            "option usb-lab touchpad\nusb-lab\n",
            "option usb-lab nkro-keyboard\nusb-lab tap\n",
            "option usb-lab nkro-keyboard\nusb-lab type\n",
            "option usb-lab nkro-keyboard\nusb-lab plug length-zero\n",
            "option usb-lab nkro-keyboard\nusb-lab unplug now\n",
            "option usb-lab liar\nusb-lab plug\n",
            "option usb-lab liar\nusb-lab key a\n",
            // Cards that the machine does not have, or no reader for, and slots that are not there.
            "option usb-lab card-reader target\n",
            "option usb-lab card-reader target\noption target-disk 48 usb\n",
            "option target-disk 48 card\n",
            "option usb-lab echo\noption target-disk 48 card\n",
            "option usb-lab card-reader\noption target-disk 48 card\nusb-lab card target2\n",
            "option usb-lab card-reader\noption target-disk 48 card\nusb-lab card target in 2\n",
            "option usb-lab card-reader\noption target-disk 48 card\nusb-lab card target after 0 writes\n",
            "option usb-lab card-reader\noption target-disk 48 card later\n",
            "option usb-lab card-reader\noption target-disk 48 card\noption disk-fault read 5 target\n",
        ] {
            assert!(parse(wrong).is_err(), "{wrong:?}");
        }
    }
}
