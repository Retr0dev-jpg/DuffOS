//! Test builds only: plays the I2C controllers that a table of the test describes, and the touchpads
//! and keyboards on them, for no emulator has any of these.
//!
//! What is played is what the tests of `duffos-kcore` play ([`duffos_kcore::i2c_played`]): the
//! registers of a DesignWare controller and a touchpad that speaks HID over I2C. Everything else is
//! as on a laptop. The tables describe the devices and switch them on, the driver finds the
//! controller by them and writes its registers, and the reports go the way of all others until
//! the pointer moves.
//!
//! A controller is played if there is something with the name `PLAY` in its scope:
//!
//! ```text
//! Name (PLAY, Package () { 64, 64, 5, 0, Package () { 0x2C, 0, 0 } })
//!                          |   |   |  |                |     |  +-- what is wrong with the pad, see [`pad`]
//!                          |   |   |  |                |     +----- the interrupt line of the pad, or 0
//!                          |   |   |  |                +----------- its address
//!                          |   |   |  +-- what is wrong with the controller, see [`Stage::set`]
//!                          |   |   +----- the interrupt line of the controller, or 0
//!                          +---+--------- how deep its queues are
//! ```
//!
//! The rest goes by the test device of QEMU (`pc-testdev`), which every machine with a further
//! table has. It pulls the lines of the old PC when a port is written ([`LINES`]), and it has four ports
//! that keep what is written there ([`STATE`]). The methods `_PS0` of the table set the lowest two
//! bits of the first: a controller or a pad without its bit is dark. The scenario writes the others from
//! outside: what goes wrong from now on, and where the hand is. A finger goes there at the speed
//! of a slow one, and the log says when it has arrived. Or the hand types on the keyboard: a key is
//! pressed for a moment when its number is written, and the log says that and when it is let go.

use alloc::vec::Vec;

use duffos_aml::Value;
use duffos_hid::samples::{BOOT_KEYBOARD, TOUCHPAD};
use duffos_kcore::designware::register;
use duffos_kcore::i2c_hid::Trust;
use duffos_kcore::i2c_played::{Habits, Hand, Pad, Played, Trouble};

use super::{MOST, is_stopping};
use crate::acpi::firmware::DeviceRef;
use crate::arch::port::{inb, outb};
use crate::klog::{log_info, log_warn};
use crate::sync::{InitCell, Signal, SpinLock};
use crate::task::{self, Level};
use crate::time;

/// The four ports: what is switched on and what goes wrong, where the hand is in millimetres from the left
/// and from above, and what it does.
const STATE: u16 = 0xE0;
const ACROSS: u16 = 0xE1;
const DOWN: u16 = 0xE2;
const HAND: u16 = 0xE3;
/// Bits of the first: the two that the tables set; the bus is held; the pad answers nonsense, as many times in a
/// row as its driver bears; the line of the pad is broken; the pad begins anew by itself, once.
const CONTROLLER_IS_ON: u8 = 1 << 0;
const PAD_IS_ON: u8 = 1 << 1;
const BUS_IS_HELD: u8 = 1 << 4;
const PAD_BABBLES: u8 = 1 << 5;
const LINE_IS_BROKEN: u8 = 1 << 6;
const PAD_BEGINS_ANEW: u8 = 1 << 7;
/// Bits of the last: how many fingers, whether they press the pad, whether they go ten times as fast,
/// and whether they touch it for a moment only, once. And whether the two ports before it say what is
/// typed instead: the number of a key, and the modifier keys with it. It is held down then as long as the
/// bit of a pad that is pressed is there.
const FINGERS: u8 = 0b11;
const PRESSED: u8 = 1 << 2;
const FAST: u8 = 1 << 3;
const TAP: u8 = 1 << 4;
const TYPES: u8 = 1 << 5;
/// Behind this port there is one for each of the sixteen lines: one that is written pulls it.
const LINES: u16 = 0x2000;

/// A byte takes this long on a bus of 400 kHz, in microseconds.
const BYTE_US: u64 = 23;
/// How often the pad looks where the fingers are, and how far a finger goes meanwhile, in hundredths of a
/// millimetre: twelve millimetres in a second.
const LOOK_MS: u64 = 10;
const STEP: u32 = 12;
/// For so many looks the pad is touched for a click, and a key is pressed.
const TAP_LOOKS: u32 = 6;

struct State {
    model: Played,
    /// When the bus was looked at last, by the counter of the processor.
    looked: u64,
    /// The lines of the pads, and those that are pulled at the moment.
    pad_lines: Vec<u8>,
    pulled: u32,
    /// The first port as it was then.
    port: u8,
}

/// A controller that is played.
pub struct Stage {
    /// Its line.
    line: u8,
    /// What is always wrong with it.
    trouble: Trouble,
    state: SpinLock<State>,
}

static STAGES: [InitCell<Stage>; MOST] = [const { InitCell::new() }; MOST];

fn read_port(port: u16) -> u8 {
    // SAFETY: a port of the test device, which does nothing but to keep what is written there. Without the
    // device nobody answers.
    unsafe { inb(port) }
}

/// The touchpad at `address` with this habit: 0 for a good one, 1 for one that is not there, 2 for one that
/// speaks another version of the protocol, 3 for one that answers nonsense, 4 for one that
/// takes no reports, 5 for one that is as forgetful as some real ones are, and 6 for one that needs some time
/// after it was told to begin anew, is misunderstood once, and does not listen as long as it has no news.
/// With 7 it is a keyboard.
fn pad(address: u16, habit: u64) -> Pad {
    if habit == 7 {
        return Pad::keyboard(address, BOOT_KEYBOARD);
    }
    let good = Habits::default();
    Pad::new(address, TOUCHPAD).with(match habit {
        1 => Habits { is_missing: true, ..good },
        2 => Habits { version: 0x0200, ..good },
        3 => Habits { rubbish: usize::MAX, ..good },
        4 => Habits { refuses: Some(8), ..good },
        5 => Habits { sleeps: 1, is_busy: 2, no_news: 0xFF, forgets_reset: true, ..good },
        6 => Habits { is_slow: 3, garbles: 1, is_deaf: true, ..good },
        _ => good,
    })
}

impl Stage {
    /// Sets the stage for a controller, if it is one that is played. What is wrong with it: 1 if it
    /// is another kind of controller, and 2 if somebody holds its bus.
    pub fn set(controller: &DeviceRef) -> Option<&'static Self> {
        let Value::Package(said) = controller.evaluate("PLAY", &[]).ok()?? else {
            return None;
        };
        let number = |at: usize| said.get(at).and_then(Value::integer).unwrap_or(0);
        let mut model = Played::new(number(0) as usize, number(1) as usize);
        let mut pad_lines = Vec::new();
        for described in said.iter().skip(4) {
            if let Value::Package(described) = described {
                let number = |at: usize| described.get(at).and_then(Value::integer).unwrap_or(0);
                model = model.with(pad(number(0) as u16, number(2)));
                pad_lines.push(number(1) as u8);
            }
        }
        let trouble = match number(3) {
            1 => Trouble::Another,
            2 => Trouble::Held,
            _ => Trouble::None,
        };
        let state = SpinLock::new("i2c-played", State { model, looked: time::stamp(), pad_lines, pulled: 0, port: 0 });
        let mut stage = Self { line: number(2) as u8, trouble, state };
        // The first that is free.
        for place in &STAGES {
            match place.set(stage) {
                Ok(()) => {
                    let stage = place.get()?;
                    if let Err(error) = task::spawn_at("played hand", Level::System, || stage.play_the_hand()) {
                        log_warn!("The hand on the played touchpad — {error}");
                    }
                    return Some(stage);
                }
                Err(back) => stage = back,
            }
        }
        None
    }

    /// What is on, and what goes wrong at the moment. `before` is the first port as it was.
    fn follow_the_test(&self, model: &mut Played, before: u8, port: u8) {
        model.trouble = if port & CONTROLLER_IS_ON == 0 {
            Trouble::Asleep
        } else if port & BUS_IS_HELD != 0 {
            Trouble::Held
        } else {
            self.trouble
        };
        for pad in &mut model.pads {
            pad.is_dark = port & PAD_IS_ON == 0;
            if port & !before & PAD_BABBLES != 0 {
                pad.habits.rubbish = Trust::MOST as usize;
            }
            if port & !before & PAD_BEGINS_ANEW != 0 {
                pad.reset();
            }
        }
    }

    /// Runs `f` on the controller as it is now: what has gone over the bus meanwhile has gone. Afterwards
    /// the lines are pulled as it and the pads want it.
    fn with<R>(&self, f: impl FnOnce(&mut Played) -> R) -> R {
        let mut state = self.state.lock();
        let State { model, looked, pad_lines, pulled, port } = &mut *state;
        let before = core::mem::replace(port, read_port(STATE));
        self.follow_the_test(model, before, *port);
        let bytes = time::microseconds(time::stamp().saturating_sub(*looked)) / BYTE_US;
        if bytes > 0 {
            *looked = time::stamp();
        }
        for _ in 0..bytes {
            if !model.go_on() {
                break;
            }
        }
        let answer = f(model);
        let mut wanted = if model.interrupts() { 1 << self.line } else { 0 };
        for (pad, line) in model.pads.iter().zip(pad_lines.iter()) {
            if pad.pulls() && *port & LINE_IS_BROKEN == 0 {
                wanted |= 1 << line;
            }
        }
        // The line with the number 0 is nobody's.
        for line in 1..16u8 {
            let bit = 1 << line;
            if (wanted ^ *pulled) & bit != 0 {
                // SAFETY: the test device pulls or lets go of the line that the table has given to what is
                // played here. Its handler is ready for it, or nobody has let the line through.
                unsafe { outb(LINES + u16::from(line), u8::from(wanted & bit != 0)) };
            }
        }
        *pulled = wanted & !1;
        answer
    }

    pub fn read(&self, register: usize) -> u32 {
        self.with(|model| model.read(register))
    }

    pub fn write(&self, register: usize, value: u32) {
        self.with(|model| {
            model.write(register, value);
            // Somebody is about to wait for an interrupt. Nobody would notice here when it is time for it,
            // so the bus is as quick as it can be.
            if register == register::INTERRUPT_MASK && value != 0 {
                while !model.interrupts() && model.go_on() {}
            }
        });
    }

    /// The hand on the pads. A task of its own, and the time that the pads tell is how often it has looked,
    /// as the clock of a real pad is its own: if the machine stands still for a while, so do the fingers.
    fn play_the_hand(&self) {
        let mut hand = Hand::default();
        let (mut has_arrived, mut touched, mut scan) = (true, 0, 0u16);
        let mut typist = Typist::default();
        // Nobody raises it. A task that sleeps does so for longer than it is asked to.
        let clock = Signal::new();
        while !is_stopping() {
            clock.wait(LOOK_MS);
            let wanted = read_port(HAND);
            typist.go_on(wanted, |modifiers, key| {
                self.with(|model| {
                    model.pads.iter_mut().for_each(|pad| pad.press(modifiers, key));
                    model.pads.iter().find_map(Pad::lights)
                })
            });
            if wanted & TYPES != 0 {
                continue;
            }
            let to = (u32::from(read_port(ACROSS)) * 100, u32::from(read_port(DOWN)) * 100);
            touched = if wanted & TAP != 0 { touched + 1 } else { 0 };
            let fingers = if touched > TAP_LOOKS { 0 } else { usize::from(wanted & FINGERS) };
            // Fingers that were not there come down where they are to be.
            let step = if wanted & FAST != 0 { STEP * 10 } else { STEP };
            let at = if hand.fingers == 0 { to } else { (go(hand.at.0, to.0, step), go(hand.at.1, to.1, step)) };
            let now = Hand { fingers, at, is_pressed: wanted & PRESSED != 0 };
            if now != hand {
                has_arrived = false;
            }
            scan = scan.wrapping_add(LOOK_MS as u16 * 10);
            self.with(|model| model.pads.iter_mut().for_each(|pad| pad.look(now, scan)));
            hand = now;
            if !has_arrived && at == to {
                has_arrived = true;
                log_info!("The played hand has {fingers} fingers at {} x {} mm", at.0 / 100, at.1 / 100);
            }
        }
    }
}

/// The hand on the keyboards.
#[derive(Default)]
struct Typist {
    /// The key that is wanted, zero for none, and for how many looks it has been.
    key: u8,
    looks: u32,
    is_down: bool,
    /// The lights that the keyboard shows.
    lights: Option<u8>,
}

impl Typist {
    /// Looks once at what is wanted. `press` presses the modifier keys and this key, or lets go of all of
    /// them if both are zero, and returns the lights.
    fn go_on(&mut self, wanted: u8, press: impl FnOnce(u8, u8) -> Option<u8>) {
        let key = if wanted & TYPES != 0 { read_port(ACROSS) } else { 0 };
        self.looks = if key == self.key { self.looks.saturating_add(1) } else { 0 };
        let before = core::mem::replace(&mut self.key, key);
        let is_down = key != 0 && (wanted & PRESSED != 0 || self.looks < TAP_LOOKS);
        let lights = if is_down { press(read_port(DOWN), key) } else { press(0, 0) };
        if core::mem::replace(&mut self.is_down, is_down) != is_down {
            let (what, key) = if is_down { ("presses", key) } else { ("has let go of", before) };
            log_info!("The played hand {what} the key {key}");
        }
        if core::mem::replace(&mut self.lights, lights) != lights
            && let Some(lights) = lights
        {
            log_info!("The played keyboard shows the lights {lights:#07b}");
        }
    }
}

/// A step from one place towards another.
fn go(from: u32, to: u32, step: u32) -> u32 {
    if from < to { (from + step).min(to) } else { from.saturating_sub(step).max(to) }
}
