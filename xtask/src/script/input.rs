//! The keyboard, the mouse and the USB ports they are on:
//!
//! ```text
//! option usb [<device>...]      give the machine a USB controller (xHCI) with these
//!                               devices: keyboard, mouse (full speed), fast-keyboard,
//!                               fast-mouse (high speed), tablet, pen-tablet, hub,
//!                               network; adapter, a network adapter with something at
//!                               its other end, which `option qemu` says: `-netdev
//!                               user,id=usb-net`; and loudspeaker, for which there has
//!                               to be an `option sound`. A machine with a
//!                               USB disk has the controller anyway. It takes three
//!                               devices, the disks included.
//!                               A name can have a port behind it: hub@1 is on the
//!                               first port of the controller (the system calls it 5,
//!                               and 1 for a device of USB 3), keyboard@1.2 on the
//!                               second one of that hub, and so on for hubs behind
//!                               hubs. What is behind a hub does not count for the
//!                               three. Keys and mouse input go to a USB keyboard and a USB
//!                               mouse when there are any, and else to the PS/2 ones
//!                               (`option qemu -machine i8042=off` makes a machine
//!                               without those)
//! option usb-interrupts <how>   how that controller interrupts: by msi-x (default), by
//!                               msi, or by nothing but the line of the old PCI bus
//!                               (line)
//!
//! key <name>                    press a key, QEMU names: ret, esc, up, ctrl-c ...
//! key-down <name>               press one key and leave it down (ctrl, shift, alt),
//!                               for a click or a drag with a key held
//! key-up <name>                 let that key go
//! keyboard <layout>             type from here on as on a keyboard with this layout
//!                               (us, it, de ...): `type` and `line` press the keys
//!                               that have the characters there. What the guest
//!                               makes of the keys is set there, with `reg set` or
//!                               System+Space
//! type "<text>"                 type text, on a US keyboard if nothing else was said
//! line "<text>"                 type text and press Enter. If a Command Prompt was just
//!                               started, this waits until it has the keyboard
//!                               (a window keeps 64 keys for a program that is busy and
//!                               loses the rest: between commands at the prompt, wait
//!                               for the prompt)
//! mouse-move <dx> <dy>          relative mouse movement
//! mouse-to <x> <y>              move the pointer to a point of the screen. The
//!                               runner keeps track of where the pointer is: it
//!                               starts in the middle of the screen, which is
//!                               1280x800 pixels (640x480 with the kernel feature
//!                               small-screen)
//! screen <width> <height>       say that the system has started with a screen of
//!                               this size, as it does after another size was
//!                               chosen in Settings: the pointer is in the middle
//!                               of that screen then
//! resized <width> <height>      say that the screen has got this size while the system
//!                               runs: the pointer stays where it was, or goes to the
//!                               nearest point there still is
//! mouse-down | mouse-up | mouse-click      the left button
//! mouse-double-click            two clicks of the left button in a row
//! mouse-right-click             a click of the right button
//! mouse-drag-to <x> <y>         hold the left button, move to the point, release
//! mouse-wheel <dz>              turn the wheel by one notch: down (towards the end
//!                               of what is shown) if <dz> is negative, up otherwise
//! mouse-side-click <button>     a click of a button at the side of the mouse: back or
//!                               forward. Only a USB mouse has them
//! tablet-to <x> <y>             has the tablet of `option usb tablet` say that the
//!                               pointer is at this point of the screen: it is there
//!                               at once. The clicks and the wheel of the steps for
//!                               the mouse are those of the tablet, if there is one,
//!                               and `mouse-to` goes on from there with the mouse
//! usb-plug <device>             plug a USB device in while the machine runs (the
//!                               devices of `option usb`, with or without a port; not
//!                               the last free socket of four, where QEMU would add a
//!                               hub by itself), or a further disk that is on USB, by its
//!                               name, with a port or without: one that comes later, or
//!                               one that was pulled out before. What was written to it
//!                               is there again
//! usb-unplug <device>           pull a USB device out: one of those, by the name it
//!                               was plugged in with, and a hub with everything behind
//!                               it; `disk`, the disk of `option disk-bus usb`; or a
//!                               further disk that is on USB, by its name without a
//!                               port. `host-on` and the steps behind it look at what
//!                               was on it
//! usb-in-and-out <device> <times> "<text>" "<text>"
//!                               plug it in and pull it out again so many times. Each
//!                               time the log has to say the first text once more
//!                               before it is pulled out, and then the second one
//! ```

use std::time::{Duration, Instant};

use duffos_kcore::keyboard::layout::{Layout, Stroke, by_id};

use crate::Result;
use crate::qemu::disk::Target;
use crate::qemu::usb;

use super::expect::with_numbers;
use super::{Area, Runner, ScriptOptions, Words, pause};

pub(super) const AREA: Area = Area {
    options: &[("usb", usb_devices), ("usb-interrupts", usb_interrupts)],
    steps: &[
        ("key", key),
        ("key-down", |runner, words| hold_key(runner, words, true)),
        ("key-up", |runner, words| hold_key(runner, words, false)),
        ("keyboard", keyboard),
        ("type", type_words),
        ("line", line),
        ("mouse-move", mouse_move),
        ("mouse-to", mouse_to),
        ("screen", screen),
        ("resized", resized),
        ("mouse-down", |runner, _| button(runner, 1, 60)),
        ("mouse-up", |runner, _| button(runner, 0, 60)),
        ("mouse-click", mouse_click),
        ("mouse-double-click", mouse_double_click),
        ("mouse-right-click", mouse_right_click),
        ("mouse-drag-to", mouse_drag_to),
        ("mouse-wheel", mouse_wheel),
        ("mouse-side-click", mouse_side_click),
        ("tablet-to", tablet_to),
        ("usb-plug", usb_plug),
        ("usb-unplug", usb_unplug),
        ("usb-in-and-out", usb_in_and_out),
    ],
    check_options: |_| Ok(()),
    check_step,
};

/// So long the system has to say that a device is there, or gone.
const SAID_AFTER: Duration = Duration::from_secs(20);
const KEY_HOLD_MS: u64 = 30;
/// Between the end of one `sendkey` and the next.
const KEY_REST_MS: u64 = 15;
const KEY_GAP_MS: u64 = 45;
/// How long QEMU may take to clear away a disk that was pulled out.
const CLEARED_AWAY: Duration = Duration::from_secs(10);

fn usb_devices(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    let devices = options.config.usb.devices.get_or_insert_with(Vec::new);
    for name in &words.words {
        if usb::device(name).is_none() {
            return Err(format!("unknown USB device {name:?}").into());
        }
        if devices.contains(name) {
            return Err(format!("there is a USB device {name:?} already").into());
        }
        devices.push(name.clone());
    }
    Ok(())
}

fn usb_interrupts(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    let how = words.text(0)?;
    if !usb::INTERRUPTS.iter().any(|(name, _)| *name == how) {
        return Err(format!("no USB controller interrupts by {how:?}").into());
    }
    options.config.usb.interrupts = Some(how.into());
    Ok(())
}

fn check_step(options: &ScriptOptions, words: &Words) -> Result<()> {
    let known = match words.name.as_str() {
        "screen" | "resized" => return size_of_screen(words).map(drop),
        "keyboard" => return layout_named(words).map(drop),
        "mouse-side-click" => return side_button(words).map(drop),
        "tablet-to" => {
            let there_is_one = options.config.usb.devices.iter().flatten().any(|name| name.starts_with("tablet"));
            return if there_is_one { Ok(()) } else { Err("there is no tablet: `option usb tablet`".into()) };
        }
        "usb-plug" => {
            let name = words.text(0)?;
            disk_named(&options.config.disks.targets, name).is_some() || usb::device(name).is_some()
        }
        "usb-in-and-out" => {
            let _: (usize, &str, &str) = (words.number(1)?, words.text(2)?, words.text(3)?);
            usb::device(words.text(0)?).is_some()
        }
        "usb-unplug" => {
            let name = words.text(0)?;
            let disk = options.config.disks.targets.iter().any(|target| target.is_on_usb() && target.name == name);
            name == usb::DISK || disk || usb::device(name).is_some()
        }
        _ => true,
    };
    if known { Ok(()) } else { Err(format!("unknown USB device {:?}", words.text(0)?).into()) }
}

/// The guest's screen, and where its pointer is as far as the movements
/// sent tell.
#[derive(Debug, Clone, Copy)]
pub(super) struct Pointer {
    /// Size of the screen in pixels.
    screen: (i32, i32),
    at: (i32, i32),
}

impl Pointer {
    /// What the kernel uses of the screen QEMU gives it, with the pointer
    /// in the middle.
    pub(super) fn new(options: &ScriptOptions) -> Self {
        let small = options.features.as_deref().is_some_and(|features| features.contains("small-screen"));
        Self::on_screen(if small { (640, 480) } else { (1280, 800) })
    }

    fn on_screen(screen: (i32, i32)) -> Self {
        Self { screen, at: (screen.0 / 2, screen.1 / 2) }
    }

    /// The same pointer on a screen that has got another size under it.
    fn resized(&self, screen: (i32, i32)) -> Self {
        Self { screen, at: self.at }.moved(0, 0)
    }

    /// Where the pointer is after a movement: the guest does not let it
    /// leave the screen.
    fn moved(self, dx: i32, dy: i32) -> Self {
        let within = |at: i32, length: i32| at.clamp(0, length - 1);
        Self { screen: self.screen, at: (within(self.at.0 + dx, self.screen.0), within(self.at.1 + dy, self.screen.1)) }
    }
}

/// What QEMU calls the key with a usage, the number a USB keyboard has for it.
/// Its names are those of an American keyboard, whatever the guest makes of the
/// key.
fn name_of(usage: u8) -> Option<String> {
    let name = match usage {
        0x04..=0x1D => return Some(((b'a' + usage - 0x04) as char).to_string()),
        0x1E..=0x26 => return Some(((b'1' + usage - 0x1E) as char).to_string()),
        0x27 => "0",
        0x2C => "spc",
        0x2D => "minus",
        0x2E => "equal",
        0x2F => "bracket_left",
        0x30 => "bracket_right",
        0x31 => "backslash",
        0x33 => "semicolon",
        0x34 => "apostrophe",
        0x35 => "grave_accent",
        0x36 => "comma",
        0x37 => "dot",
        0x38 => "slash",
        // The key that American keyboards do not have.
        0x64 => "less",
        _ => return None,
    };
    Some(name.to_string())
}

/// What `sendkey` of QEMU needs, once or twice, to have the guest type a character
/// with this layout.
pub(super) fn keys_for(layout: &Layout, ch: char) -> Option<Vec<String>> {
    match ch {
        '\n' => return Some(vec!["ret".into()]),
        '\t' => return Some(vec!["tab".into()]),
        _ => {}
    }
    let strokes = layout.key_for(ch)?;
    let name = |stroke: Stroke| {
        let held = [(stroke.shift, "shift-"), (stroke.alt_gr, "alt_r-")];
        let held: String = held.into_iter().filter(|(held, _)| *held).map(|(_, name)| name).collect();
        Some(held + &name_of(stroke.usage)?)
    };
    strokes.accent.into_iter().chain([strokes.key]).map(name).collect()
}

/// How long QEMU takes over `sendkey` with keys that are held together, as
/// "ctrl-shift-s": it presses them one after the other, lets them go in the
/// opposite order, and waits for the hold time after each of these.
fn sendkey_ms(key: &str) -> u64 {
    2 * key.split('-').count() as u64 * KEY_HOLD_MS
}

/// Presses a key and waits until it has been let go. QEMU returns at once,
/// and what the script did meanwhile with the mouse or with `key-down` would
/// overtake the keys that are still on their way.
fn send_key(runner: &mut Runner, key: &str) -> Result<()> {
    runner.qmp.hmp(&format!("sendkey {key} {KEY_HOLD_MS}"))?;
    pause(sendkey_ms(key) + KEY_REST_MS);
    Ok(())
}

fn hold_key(runner: &mut Runner, words: &Words, down: bool) -> Result<()> {
    runner.qmp.key_event(words.text(0)?, down)?;
    pause(KEY_GAP_MS);
    Ok(())
}

fn type_text(runner: &mut Runner, text: &str) -> Result<()> {
    for ch in text.chars() {
        let layout = runner.keyboard;
        let keys = keys_for(layout, ch).ok_or_else(|| format!("no key has {ch:?} in the {} layout", layout.name))?;
        for key in keys {
            send_key(runner, &key)?;
        }
    }
    Ok(())
}

/// The layout with this name.
fn layout_named(words: &Words) -> Result<&'static Layout> {
    let id = words.text(0)?;
    by_id(id).ok_or_else(|| format!("there is no keyboard layout {id:?}").into())
}

fn keyboard(runner: &mut Runner, words: &Words) -> Result<()> {
    runner.keyboard = layout_named(words)?;
    Ok(())
}

fn key(runner: &mut Runner, words: &Words) -> Result<()> {
    let key = words.text(0)?;
    if matches!(key, "alt-tab" | "alt-f4") {
        runner.log.switches_windows();
    }
    send_key(runner, key)
}

fn type_words(runner: &mut Runner, words: &Words) -> Result<()> {
    let text = with_numbers(words.text(0)?, &runner.numbers)?;
    type_text(runner, &text)
}

fn line(runner: &mut Runner, words: &Words) -> Result<()> {
    runner.log.wait_for_the_prompt();
    type_words(runner, words)?;
    send_key(runner, "ret")
}

/// Moves the guest's pointer and keeps track of where it is.
fn move_by(runner: &mut Runner, dx: i32, dy: i32) -> Result<()> {
    runner.qmp.hmp(&format!("mouse_move {dx} {dy}"))?;
    runner.pointer = runner.pointer.moved(dx, dy);
    Ok(())
}

/// Makes sure that a point is on the guest's screen.
fn check_point(runner: &Runner, x: i32, y: i32) -> Result<()> {
    let (width, height) = runner.pointer.screen;
    if x < 0 || y < 0 || x >= width || y >= height {
        return Err(format!("({x}, {y}) is not on the screen of {width}x{height} pixels").into());
    }
    Ok(())
}

/// Moves the guest's pointer to a point of the screen, in steps, the way a
/// hand does.
fn move_to(runner: &mut Runner, x: i32, y: i32) -> Result<()> {
    const STEP: i32 = 120;
    check_point(runner, x, y)?;
    while runner.pointer.at != (x, y) {
        let dx = (x - runner.pointer.at.0).clamp(-STEP, STEP);
        let dy = (y - runner.pointer.at.1).clamp(-STEP, STEP);
        move_by(runner, dx, dy)?;
        pause(25);
    }
    pause(60);
    Ok(())
}

/// Presses the buttons in `state` and lets the others go, then waits.
fn button(runner: &mut Runner, state: u8, wait_ms: u64) -> Result<()> {
    runner.qmp.hmp(&format!("mouse_button {state}"))?;
    pause(wait_ms);
    Ok(())
}

fn mouse_move(runner: &mut Runner, words: &Words) -> Result<()> {
    move_by(runner, words.number(0)?, words.number(1)?)?;
    pause(60);
    Ok(())
}

fn mouse_to(runner: &mut Runner, words: &Words) -> Result<()> {
    move_to(runner, words.number(0)?, words.number(1)?)
}

fn screen(runner: &mut Runner, words: &Words) -> Result<()> {
    runner.pointer = Pointer::on_screen(size_of_screen(words)?);
    Ok(())
}

fn resized(runner: &mut Runner, words: &Words) -> Result<()> {
    runner.pointer = runner.pointer.resized(size_of_screen(words)?);
    Ok(())
}

fn size_of_screen(words: &Words) -> Result<(i32, i32)> {
    let (width, height): (i32, i32) = (words.number(0)?, words.number(1)?);
    if width < 1 || height < 1 {
        return Err(format!("{width}x{height} is not the size of a screen").into());
    }
    Ok((width, height))
}

fn mouse_click(runner: &mut Runner, _: &Words) -> Result<()> {
    button(runner, 1, 80)?;
    button(runner, 0, 80)
}

fn mouse_double_click(runner: &mut Runner, _: &Words) -> Result<()> {
    for _ in 0..2 {
        button(runner, 1, 50)?;
        button(runner, 0, 50)?;
    }
    Ok(())
}

fn mouse_right_click(runner: &mut Runner, _: &Words) -> Result<()> {
    button(runner, 2, 80)?;
    button(runner, 0, 80)
}

fn mouse_drag_to(runner: &mut Runner, words: &Words) -> Result<()> {
    let (x, y) = (words.number(0)?, words.number(1)?);
    button(runner, 1, 80)?;
    move_to(runner, x, y)?;
    pause(80);
    button(runner, 0, 80)
}

fn mouse_wheel(runner: &mut Runner, words: &Words) -> Result<()> {
    let dz: i32 = words.number(0)?;
    runner.qmp.hmp(&format!("mouse_move 0 0 {dz}"))?;
    pause(60);
    Ok(())
}

/// The name QEMU has for a button at the side of the mouse.
fn side_button(words: &Words) -> Result<&'static str> {
    match words.text(0)? {
        "back" => Ok("side"),
        "forward" => Ok("extra"),
        other => Err(format!("there is no button {other:?} at the side of a mouse").into()),
    }
}

fn mouse_side_click(runner: &mut Runner, words: &Words) -> Result<()> {
    let button = side_button(words)?;
    for down in [true, false] {
        runner.qmp.button_event(button, down)?;
        pause(80);
    }
    Ok(())
}

fn tablet_to(runner: &mut Runner, words: &Words) -> Result<()> {
    let (x, y) = (words.number(0)?, words.number(1)?);
    check_point(runner, x, y)?;
    runner.qmp.pointer_event((x, y), runner.pointer.screen)?;
    runner.pointer.at = (x, y);
    pause(60);
    Ok(())
}

/// The further disk on USB that a script names, and the port if it says one.
fn disk_named<'a>(disks: &'a [Target], name: &str) -> Option<(&'a Target, Option<usb::Port>)> {
    let (name, port) = usb::name_and_port(name)?;
    let disk = disks.iter().find(|disk| disk.is_on_usb() && disk.name == name)?;
    Some((disk, port))
}

fn usb_plug(runner: &mut Runner, words: &Words) -> Result<()> {
    let name = words.text(0)?;
    if let Some((disk, port)) = disk_named(&runner.further_disks, name) {
        let commands = disk.plug(port)?;
        // One that was pulled out a moment ago may still be there for QEMU, which clears it
        // away once nothing in it is at work on the disk.
        let started = Instant::now();
        while runner.qmp.hmp("info block")?.contains(&format!("{} (#", disk.name)) {
            if started.elapsed() > CLEARED_AWAY * runner.patience {
                return Err(format!("QEMU still has {name:?} from the last time").into());
            }
            pause(10);
        }
        return commands.iter().try_for_each(|command| runner.monitor_quietly(command));
    }
    let device = usb::device(name).ok_or_else(|| format!("unknown USB device {name:?}"))?;
    runner.monitor_quietly(&format!("device_add {device}"))
}

fn usb_unplug(runner: &mut Runner, words: &Words) -> Result<()> {
    runner.monitor_quietly(&format!("device_del {}", usb::device_id(words.text(0)?)))
}

fn usb_in_and_out(runner: &mut Runner, words: &Words) -> Result<()> {
    let times: usize = words.number(1)?;
    let (is_in, is_out) = (words.text(2)?, words.text(3)?);
    for round in 1..=times {
        for (step, text) in [(usb_plug as fn(&mut Runner, &Words) -> Result<()>, is_in), (usb_unplug, is_out)] {
            let before = runner.log.count(text);
            step(runner, words)?;
            let deadline = Instant::now() + SAID_AFTER.saturating_mul(runner.patience);
            while runner.log.count(text) == before {
                if runner.vm.has_exited() || Instant::now() >= deadline {
                    return Err(format!("{round} of {times}: the log does not say {text:?} once more").into());
                }
                pause(20);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::parse;
    use super::*;

    #[test]
    fn every_printable_ascii_character_can_be_typed() {
        for byte in 0x20u8..0x7F {
            assert!(keys_for(us(), byte as char).is_some(), "no key for {:?}", byte as char);
        }
    }

    fn us() -> &'static Layout {
        by_id("us").unwrap()
    }

    #[test]
    fn a_character_is_typed_with_the_keys_of_the_layout() {
        for (layout, character, keys) in [
            ("us", '"', &["shift-apostrophe"][..]),
            ("us", '@', &["shift-2"]),
            ("us", '\n', &["ret"]),
            ("it", '@', &["alt_r-semicolon"]),
            ("it", '{', &["shift-alt_r-bracket_left"]),
            ("it", '<', &["less"]),
            ("it", ' ', &["spc"]),
            ("de", 'z', &["y"]),
            ("es", 'É', &["apostrophe", "shift-e"]),
            ("fr", '1', &["shift-1"]),
            ("fr", '0', &["shift-0"]),
        ] {
            assert_eq!(keys_for(by_id(layout).unwrap(), character).unwrap(), keys, "{layout}: {character:?}");
        }
        assert_eq!(keys_for(us(), 'è'), None);
        assert!(parse("keyboard it\ntype \"è\"\n").is_ok());
        assert!(parse("keyboard klingon\n").is_err());
    }

    #[test]
    fn a_combination_of_keys_takes_longer_than_one_key() {
        assert_eq!(sendkey_ms("ret"), 60);
        assert_eq!(sendkey_ms("meta_l-x"), 120);
        assert_eq!(sendkey_ms(&keys_for(us(), '"').unwrap()[0]), 120);
        assert_eq!(sendkey_ms("ctrl-shift-s"), 180);
    }

    #[test]
    fn usb_devices_are_known_by_name() {
        let devices = |script: &str| parse(script).unwrap().0.config.usb.devices;
        assert_eq!(devices("sleep 5\n"), None);
        // A controller without devices.
        assert_eq!(devices("option usb\n"), Some(Vec::new()));
        let two_lines = "option usb keyboard mouse\noption usb hub\nusb-unplug mouse\n";
        assert_eq!(devices(two_lines).unwrap(), ["keyboard", "mouse", "hub"]);
        assert_eq!(parse(two_lines).unwrap().1.len(), 1);
        let behind_a_hub = "option usb hub@1 mouse@1.1 mouse@1.2\nusb-unplug mouse@1.2\nusb-plug mouse@1.2\nusb-unplug hub@1\n";
        assert_eq!(devices(behind_a_hub).unwrap(), ["hub@1", "mouse@1.1", "mouse@1.2"]);
        for wrong in [
            "option usb joystick\n",
            "option usb-interrupts smoke\n",
            "option usb-interrupts\n",
            "option usb mouse mouse\n",
            "option usb hub@1 mouse@1.1 mouse@1.1\n",
            "option usb mouse@first\n",
            "usb-plug mouse@\n",
            "usb-unplug disk@1\n",
            "usb-plug joystick\n",
            "usb-in-and-out joystick 2 \"here\" \"gone\"\n",
            "usb-in-and-out mouse 2 \"here\"\n",
            "usb-in-and-out mouse often \"here\" \"gone\"\n",
            "usb-plug disk\n",
            "usb-plug\n",
            "usb-unplug target\n",
        ] {
            assert!(parse(wrong).is_err(), "{wrong:?}");
        }
        assert_eq!(parse("option usb-interrupts msi\n").unwrap().0.config.usb.interrupts.as_deref(), Some("msi"));
        assert!(parse("option disk-bus usb\nusb-unplug disk\n").is_ok());
        assert!(parse("option target-disk 64 usb\nusb-unplug target\n").is_ok());
        assert!(parse("option target-disk 64\nusb-unplug target\n").is_err());
        assert!(parse("option target-disk 64 usb later\nusb-plug target\nusb-unplug target\nusb-plug target@3\n").is_ok());
        assert!(parse("option target-disk 64 usb later\nusb-plug target@\n").is_err());
        assert!(parse("option target-disk 64 usb later\nusb-plug target2\n").is_err());
    }

    #[test]
    fn the_pointer_starts_in_the_middle_of_the_screen() {
        let pointer = |script: &str| {
            let Pointer { screen, at } = Pointer::new(&parse(script).unwrap().0);
            (screen, at)
        };
        assert_eq!(pointer("sleep 5\n"), ((1280, 800), (640, 400)));
        assert_eq!(pointer("option features test-mirror,small-screen\n"), ((640, 480), (320, 240)));
    }

    #[test]
    fn the_pointer_does_not_leave_the_screen() {
        let middle = Pointer::on_screen((800, 600));
        assert_eq!(middle.moved(-100, 20).at, (300, 320));
        assert_eq!(middle.moved(-500, 0).at, (0, 300));
        assert_eq!(middle.moved(400, 300).at, (799, 599));
    }

    #[test]
    fn a_tablet_has_to_be_there() {
        for right in [
            "option usb tablet\ntablet-to 10 20\n",
            "option usb hub@1 tablet@1.2\ntablet-to 10 20\n",
            "option usb mouse\nmouse-side-click back\nmouse-side-click forward\n",
        ] {
            assert!(parse(right).is_ok(), "{right:?}");
        }
        for wrong in ["tablet-to 10 20\n", "option usb mouse\ntablet-to 10 20\n", "mouse-side-click left\n", "mouse-side-click\n"] {
            assert!(parse(wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn a_screen_that_gets_another_size_leaves_the_pointer_where_it_is() {
        let pointer = Pointer::on_screen((1280, 800)).moved(500, -300);
        assert_eq!(pointer.at, (1140, 100));
        let larger = pointer.resized((1920, 1080));
        assert_eq!((larger.screen, larger.at), ((1920, 1080), (1140, 100)));
        // On a smaller one it is at the edge, and only as far as it has to.
        let smaller = pointer.resized((800, 600));
        assert_eq!((smaller.screen, smaller.at), ((800, 600), (799, 100)));
        // Back on the large one it stays there.
        assert_eq!(smaller.resized((1280, 800)).at, (799, 100));
        for wrong in ["resized\n", "resized 800\n", "resized 0 600\n", "screen 800 -1\n"] {
            assert!(parse(wrong).is_err(), "{wrong:?}");
        }
    }
}
