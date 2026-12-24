//! PS/2 controller (8042) with its keyboard and mouse.
//!
//! The controller sits at I/O ports 0x60 (data) and 0x64 (status and
//! commands) and has up to two device ports: the first one for the keyboard
//! (interrupt line IRQ 1), the second one for the mouse (IRQ 12).
//!
//! Bringing it up happens in three steps, each reported on its own by the
//! boot sequence: [`init_controller`], then [`setup_keyboard`] and
//! [`setup_mouse`], which talk to the devices by polling while everything is
//! still quiet, and finally [`start`], which turns the interrupts on. From
//! then on the interrupt handler decodes what the devices send and hands
//! key and mouse events to the input subsystem.
//!
//! The keyboard is used with scan code set 2 and the controller's
//! translation switched on, so the bytes that arrive here are scan code set
//! 1, which is what [`duffos_kcore::keyboard`] decodes.

use core::fmt;

use duffos_kcore::keyboard::{Events, Keyboard};
use duffos_kcore::mouse::MouseDecoder;

use crate::arch::{cpu, port};
use crate::input::{self, Event};
use crate::irq::{self, Irq, IrqError, Mode};
use crate::sync::SpinLock;
use crate::time::{self, Deadline};

const DATA_PORT: u16 = 0x60;
/// Status register when read, command register when written.
const COMMAND_PORT: u16 = 0x64;

const KEYBOARD_IRQ: u32 = 1;
const MOUSE_IRQ: u32 = 12;

/// A byte from a device is waiting in the data port.
const STATUS_OUTPUT_FULL: u8 = 1 << 0;
/// The controller has not yet taken the last byte written to it.
const STATUS_INPUT_FULL: u8 = 1 << 1;
/// The waiting byte comes from the second port.
const STATUS_SECOND_PORT: u8 = 1 << 5;
const STATUS_TIMEOUT: u8 = 1 << 6;
const STATUS_PARITY: u8 = 1 << 7;

const CMD_READ_CONFIG: u8 = 0x20;
const CMD_WRITE_CONFIG: u8 = 0x60;
const CMD_DISABLE_SECOND: u8 = 0xA7;
const CMD_ENABLE_SECOND: u8 = 0xA8;
const CMD_TEST_SECOND: u8 = 0xA9;
const CMD_SELF_TEST: u8 = 0xAA;
const CMD_TEST_FIRST: u8 = 0xAB;
const CMD_DISABLE_FIRST: u8 = 0xAD;
const CMD_ENABLE_FIRST: u8 = 0xAE;
/// The next data byte goes to the device on the second port.
const CMD_WRITE_SECOND: u8 = 0xD4;
/// Pulses the reset line of the CPU.
const CMD_PULSE_RESET: u8 = 0xFE;

const CONFIG_FIRST_IRQ: u8 = 1 << 0;
const CONFIG_SECOND_IRQ: u8 = 1 << 1;
/// The first port is switched off (no clock for the device).
const CONFIG_FIRST_CLOCK_OFF: u8 = 1 << 4;
/// The second port is switched off.
const CONFIG_SECOND_CLOCK_OFF: u8 = 1 << 5;
/// Translate what the keyboard sends from scan code set 2 to set 1.
const CONFIG_TRANSLATION: u8 = 1 << 6;

const SELF_TEST_PASSED: u8 = 0x55;

// Commands and answers of the devices themselves.
const DEV_SET_LEDS: u8 = 0xED;
const DEV_SCAN_CODE_SET: u8 = 0xF0;
const DEV_IDENTIFY: u8 = 0xF2;
const DEV_SAMPLE_RATE: u8 = 0xF3;
const DEV_ENABLE: u8 = 0xF4;
const DEV_DISABLE: u8 = 0xF5;
const DEV_DEFAULTS: u8 = 0xF6;
const DEV_RESET: u8 = 0xFF;
const DEV_ACK: u8 = 0xFA;
const DEV_RESEND: u8 = 0xFE;
const DEV_TEST_PASSED: u8 = 0xAA;
/// Identifier of a mouse that reports its wheel in a fourth byte.
const MOUSE_ID_WHEEL: u8 = 0x03;

/// How long the controller may take to accept a byte.
const WRITE_TIMEOUT_MS: u64 = 100;
/// How long the controller or a device may take to answer a command.
const REPLY_TIMEOUT_MS: u64 = 250;
/// How long a device may take to reset and test itself.
const RESET_TIMEOUT_MS: u64 = 2000;
/// Most bytes taken from the controller in one go. Keeps a controller that
/// claims to have data forever from blocking the system.
const MAX_BYTES_PER_PASS: usize = 32;
/// A mouse packet whose bytes are further apart than this many ticks has
/// lost bytes; the decoder then starts over.
const MOUSE_RESYNC_TICKS: u64 = 10;
/// An LED update the keyboard has not confirmed after this many ticks is
/// given up.
const LED_TIMEOUT_TICKS: u64 = 50;

/// Why the controller could not be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ps2Error {
    /// Nothing answers at the controller's ports.
    NotPresent,
    /// The controller does not accept commands.
    NotResponding,
    /// The controller did not answer a command.
    NoReply(u8),
    /// The controller's self-test returned something else than "passed".
    SelfTestFailed(u8),
}

impl fmt::Display for Ps2Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Ps2Error::NotPresent => f.write_str("not present"),
            Ps2Error::NotResponding => f.write_str("it does not accept commands"),
            Ps2Error::NoReply(command) => write!(f, "no answer to command {command:#04x}"),
            Ps2Error::SelfTestFailed(result) => write!(f, "self-test failed (result {result:#04x})"),
        }
    }
}

/// Why a keyboard or mouse could not be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceError {
    /// The controller has no working port for the device.
    NoPort,
    /// The port did not pass the controller's test.
    PortTestFailed(u8),
    /// Nothing answered: no device is connected.
    NoDevice,
    /// The device did not acknowledge a command.
    NoAcknowledge(u8),
    /// The device's self-test after a reset did not report success.
    SelfTestFailed(Option<u8>),
    /// The controller stopped accepting bytes.
    Controller(Ps2Error),
    /// The interrupt line could not be routed.
    Interrupt(IrqError),
}

impl fmt::Display for DeviceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DeviceError::NoPort => f.write_str("the controller has no port for it"),
            DeviceError::PortTestFailed(result) => write!(f, "the port is faulty (test result {result:#04x})"),
            DeviceError::NoDevice => f.write_str("no device answers"),
            DeviceError::NoAcknowledge(command) => write!(f, "command {command:#04x} was not acknowledged"),
            DeviceError::SelfTestFailed(Some(result)) => write!(f, "device self-test failed (result {result:#04x})"),
            DeviceError::SelfTestFailed(None) => f.write_str("device did not finish its self-test"),
            DeviceError::Controller(error) => write!(f, "controller error: {error}"),
            DeviceError::Interrupt(error) => write!(f, "interrupt line: {error}"),
        }
    }
}

impl From<Ps2Error> for DeviceError {
    fn from(error: Ps2Error) -> Self {
        DeviceError::Controller(error)
    }
}

/// What [`init_controller`] found out.
#[derive(Debug, Clone, Copy)]
pub struct Controller {
    /// Whether there is a second port (for the mouse).
    pub two_ports: bool,
    /// Result of the controller's test of the first port; zero means good.
    pub first_port_test: u8,
    /// Result of the test of the second port, if there is one.
    pub second_port_test: Option<u8>,
}

/// What [`setup_mouse`] found out.
#[derive(Debug, Clone, Copy)]
pub struct MouseInfo {
    /// Whether the mouse reports wheel movement.
    pub has_wheel: bool,
}

/// What [`start`] did.
pub struct Started {
    /// How the keyboard interrupts.
    pub keyboard: Option<Result<Mode, DeviceError>>,
    /// How the mouse does.
    pub mouse: Option<Result<Mode, DeviceError>>,
}

/// What [`stop`] did.
pub struct Stopped {
    /// Whether the keyboard driver was running.
    pub keyboard: bool,
    /// Whether the mouse driver was running.
    pub mouse: bool,
    /// Whether the controller confirmed that it no longer raises
    /// interrupts. The lines are masked at the interrupt controller in any
    /// case.
    pub controller_quiet: bool,
}

/// Progress of sending the lock key lights to the keyboard, which takes two
/// bytes that the keyboard acknowledges one by one.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LedUpdate {
    Idle,
    CommandSent,
    ValueSent,
}

struct State {
    /// Whether [`init_controller`] found a working controller.
    initialized: bool,
    /// The configuration byte last written to the controller.
    config: u8,
    keyboard: Option<Keyboard>,
    mouse: Option<MouseDecoder>,
    /// The interrupts of both.
    keyboard_irq: Option<Irq>,
    mouse_irq: Option<Irq>,
    /// Tick at which the last byte from the mouse arrived.
    last_mouse_byte: u64,
    led_update: LedUpdate,
    /// Tick at which the running LED update began.
    led_update_started: u64,
    /// The lights being sent by the running update.
    leds_in_transit: u8,
    /// The lights the keyboard is known to show.
    leds_shown: u8,
}

static STATE: SpinLock<State> = SpinLock::new(
    "ps2",
    State {
        initialized: false,
        config: 0,
        keyboard: None,
        mouse: None,
        keyboard_irq: None,
        mouse_irq: None,
        last_mouse_byte: 0,
        led_update: LedUpdate::Idle,
        led_update_started: 0,
        leds_in_transit: 0,
        leds_shown: 0,
    },
);

fn status() -> u8 {
    // SAFETY: reading the 8042 status register has no side effects.
    unsafe { port::inb(COMMAND_PORT) }
}

fn read_data() -> u8 {
    // SAFETY: reading the 8042 data port takes the waiting byte out of the
    // controller, which is what every caller wants.
    unsafe { port::inb(DATA_PORT) }
}

/// Waits until the controller can take another byte.
fn wait_until_writable() -> Result<(), Ps2Error> {
    let deadline = Deadline::after_ms(WRITE_TIMEOUT_MS);
    while status() & STATUS_INPUT_FULL != 0 {
        if deadline.expired() {
            return Err(Ps2Error::NotResponding);
        }
        cpu::pause();
    }
    Ok(())
}

fn write_command(command: u8) -> Result<(), Ps2Error> {
    wait_until_writable()?;
    // SAFETY: this driver owns the 8042, and `command` is one of its commands.
    unsafe { port::outb(COMMAND_PORT, command) };
    Ok(())
}

fn write_data(byte: u8) -> Result<(), Ps2Error> {
    wait_until_writable()?;
    // SAFETY: this driver owns the 8042; the byte is the argument of a
    // controller command or goes on to a device.
    unsafe { port::outb(DATA_PORT, byte) };
    Ok(())
}

/// Waits for a byte and returns it with the status that came with it.
fn read_byte(timeout_ms: u64) -> Option<(u8, u8)> {
    let deadline = Deadline::after_ms(timeout_ms);
    loop {
        let status = status();
        if status & STATUS_OUTPUT_FULL != 0 {
            return Some((read_data(), status));
        }
        if deadline.expired() {
            return None;
        }
        cpu::pause();
    }
}

/// Throws away whatever is waiting in the controller.
fn discard_pending() {
    for _ in 0..MAX_BYTES_PER_PASS {
        if read_byte(1).is_none() {
            break;
        }
    }
}

/// Sends a controller command that is answered with one byte.
fn command_with_reply(command: u8) -> Result<u8, Ps2Error> {
    write_command(command)?;
    read_byte(REPLY_TIMEOUT_MS)
        .map(|(byte, _)| byte)
        .ok_or(Ps2Error::NoReply(command))
}

fn write_config(config: u8) -> Result<(), Ps2Error> {
    write_command(CMD_WRITE_CONFIG)?;
    write_data(config)
}

/// The two device ports of the controller.
#[derive(Clone, Copy, PartialEq, Eq)]
enum DevicePort {
    First,
    Second,
}

fn device_write(port: DevicePort, byte: u8) -> Result<(), Ps2Error> {
    if port == DevicePort::Second {
        write_command(CMD_WRITE_SECOND)?;
    }
    write_data(byte)
}

/// Waits for a byte from a device. While the second port is talked to, the
/// keyboard may already be in use, so bytes from the first port are skipped.
fn device_read(port: DevicePort, timeout_ms: u64) -> Option<u8> {
    let deadline = Deadline::after_ms(timeout_ms);
    loop {
        let status = status();
        if status & STATUS_OUTPUT_FULL != 0 {
            let byte = read_data();
            if port == DevicePort::First || status & STATUS_SECOND_PORT != 0 {
                return Some(byte);
            }
        } else if deadline.expired() {
            return None;
        } else {
            cpu::pause();
        }
    }
}

/// Sends one byte to a device and waits for the acknowledgement.
fn device_command(port: DevicePort, byte: u8) -> Result<(), DeviceError> {
    // A device may ask for the byte again if it arrived damaged.
    for _ in 0..3 {
        device_write(port, byte)?;
        match device_read(port, REPLY_TIMEOUT_MS) {
            Some(DEV_ACK) => return Ok(()),
            Some(DEV_RESEND) => continue,
            Some(_) | None => break,
        }
    }
    Err(DeviceError::NoAcknowledge(byte))
}

/// Resets a device and waits for the result of its self-test.
fn device_reset(port: DevicePort) -> Result<(), DeviceError> {
    device_write(port, DEV_RESET)?;
    match device_read(port, REPLY_TIMEOUT_MS) {
        Some(DEV_ACK) => {}
        Some(_) => return Err(DeviceError::NoAcknowledge(DEV_RESET)),
        None => return Err(DeviceError::NoDevice),
    }
    match device_read(port, RESET_TIMEOUT_MS) {
        Some(DEV_TEST_PASSED) => Ok(()),
        other => Err(DeviceError::SelfTestFailed(other)),
    }
}

/// Finds and tests the controller. Both device ports are left switched off.
pub fn init_controller() -> Result<Controller, Ps2Error> {
    // A bus without a controller reads as all ones.
    if status() == 0xFF {
        return Err(Ps2Error::NotPresent);
    }
    // Nothing may talk while the controller is being set up.
    write_command(CMD_DISABLE_FIRST)?;
    write_command(CMD_DISABLE_SECOND)?;
    discard_pending();

    // The configuration that is kept from here on: no interrupts yet, both
    // ports off (each is switched on when its device has been set up) and
    // scan codes translated.
    let config = command_with_reply(CMD_READ_CONFIG)?;
    let config = (config & !(CONFIG_FIRST_IRQ | CONFIG_SECOND_IRQ))
        | CONFIG_FIRST_CLOCK_OFF
        | CONFIG_SECOND_CLOCK_OFF
        | CONFIG_TRANSLATION;
    write_config(config)?;

    match command_with_reply(CMD_SELF_TEST)? {
        SELF_TEST_PASSED => {}
        other => return Err(Ps2Error::SelfTestFailed(other)),
    }
    // Some controllers forget their configuration during the self-test.
    write_config(config)?;

    // If switching the second port on changes its clock bit, the port exists.
    write_command(CMD_ENABLE_SECOND)?;
    let two_ports = command_with_reply(CMD_READ_CONFIG)? & CONFIG_SECOND_CLOCK_OFF == 0;
    write_command(CMD_DISABLE_SECOND)?;

    let first_port_test = command_with_reply(CMD_TEST_FIRST)?;
    let second_port_test = if two_ports { Some(command_with_reply(CMD_TEST_SECOND)?) } else { None };
    discard_pending();

    {
        let mut state = STATE.lock();
        state.initialized = true;
        state.config = config;
    }
    Ok(Controller {
        two_ports,
        first_port_test,
        second_port_test,
    })
}

/// Switches a port of the controller on, lets `setup` configure the device
/// behind it and switches the port off again if that fails.
fn with_port<R>(
    port: DevicePort,
    setup: impl FnOnce() -> Result<R, DeviceError>,
) -> Result<R, DeviceError> {
    let (enable, disable, clock_off) = match port {
        DevicePort::First => (CMD_ENABLE_FIRST, CMD_DISABLE_FIRST, CONFIG_FIRST_CLOCK_OFF),
        DevicePort::Second => (CMD_ENABLE_SECOND, CMD_DISABLE_SECOND, CONFIG_SECOND_CLOCK_OFF),
    };
    write_command(enable)?;
    discard_pending();
    let result = setup();
    match result {
        // The configuration written later must keep the port switched on.
        Ok(_) => STATE.lock().config &= !clock_off,
        Err(_) => {
            // Nothing more can be done if this fails as well.
            let _ = write_command(disable);
        }
    }
    discard_pending();
    result
}

/// Resets and configures the keyboard. It stays silent until [`start`].
pub fn setup_keyboard(controller: &Controller) -> Result<(), DeviceError> {
    if controller.first_port_test != 0 {
        return Err(DeviceError::PortTestFailed(controller.first_port_test));
    }
    with_port(DevicePort::First, configure_keyboard)
}

fn configure_keyboard() -> Result<(), DeviceError> {
    device_reset(DevicePort::First)?;
    device_command(DevicePort::First, DEV_DISABLE)?;
    discard_pending();
    // Scan code set 2 is the one every keyboard has; the controller turns it
    // into set 1 (see the module documentation).
    device_command(DevicePort::First, DEV_SCAN_CODE_SET)?;
    device_command(DevicePort::First, 2)?;
    // Show the lock states the decoder starts with.
    let leds = Keyboard::new().leds();
    device_command(DevicePort::First, DEV_SET_LEDS)?;
    device_command(DevicePort::First, leds)?;
    STATE.lock().leds_shown = leds;
    Ok(())
}

/// Resets and configures the mouse. It stays silent until [`start`].
pub fn setup_mouse(controller: &Controller) -> Result<MouseInfo, DeviceError> {
    match controller.second_port_test {
        None => return Err(DeviceError::NoPort),
        Some(0) => {}
        Some(result) => return Err(DeviceError::PortTestFailed(result)),
    }
    with_port(DevicePort::Second, configure_mouse)
}

fn configure_mouse() -> Result<MouseInfo, DeviceError> {
    device_reset(DevicePort::Second)?;
    // After its self-test a mouse sends its identifier.
    let _ = device_read(DevicePort::Second, REPLY_TIMEOUT_MS);
    device_command(DevicePort::Second, DEV_DEFAULTS)?;

    // Setting the sample rate to 200, 100 and 80 in a row tells a wheel
    // mouse to report the wheel; it then identifies itself differently.
    for rate in [200, 100, 80] {
        device_command(DevicePort::Second, DEV_SAMPLE_RATE)?;
        device_command(DevicePort::Second, rate)?;
    }
    device_command(DevicePort::Second, DEV_IDENTIFY)?;
    let has_wheel = device_read(DevicePort::Second, REPLY_TIMEOUT_MS) == Some(MOUSE_ID_WHEEL);
    device_command(DevicePort::Second, DEV_SAMPLE_RATE)?;
    device_command(DevicePort::Second, 100)?;
    Ok(MouseInfo { has_wheel })
}

/// Routes an interrupt line of the controller to the driver's handler and
/// tells the device on `port` to start reporting.
fn start_device(port: DevicePort) -> Result<Irq, DeviceError> {
    let (what, number) = match port {
        DevicePort::First => ("PS/2 keyboard", KEYBOARD_IRQ),
        DevicePort::Second => ("PS/2 mouse", MOUSE_IRQ),
    };
    // The lines of the old PC interrupt by going up.
    let irq = irq::attach_line(what, number, false, false, on_interrupt, 0).map_err(DeviceError::Interrupt)?;
    match device_command(port, DEV_ENABLE) {
        Ok(()) => Ok(irq),
        Err(error) => {
            irq::detach(irq);
            Err(error)
        }
    }
}

/// Lets the devices that were set up successfully report, and turns their
/// interrupts on.
pub fn start(keyboard: bool, mouse: Option<MouseInfo>) -> Started {
    // The controller does not raise interrupts yet, so the acknowledgements
    // of the devices can still be read by polling.
    let keyboard = keyboard.then(|| start_device(DevicePort::First));
    let mouse_irq = mouse.map(|_| start_device(DevicePort::Second));
    let mode = |started: &Result<Irq, DeviceError>| started.as_ref().map(Irq::mode).map_err(|error| *error);
    let mut started = Started {
        keyboard: keyboard.as_ref().map(mode),
        mouse: mouse_irq.as_ref().map(mode),
    };
    let config = {
        let mut state = STATE.lock();
        let mut config = state.config;
        if let Some(Ok(irq)) = keyboard {
            state.keyboard = Some(Keyboard::new());
            state.keyboard_irq = Some(irq);
            config |= CONFIG_FIRST_IRQ;
        }
        if let (Some(Ok(irq)), Some(info)) = (mouse_irq, mouse) {
            state.mouse = Some(MouseDecoder::new(info.has_wheel));
            state.mouse_irq = Some(irq);
            config |= CONFIG_SECOND_IRQ;
        }
        config
    };
    if let Err(error) = write_config(config) {
        // Without the interrupt enable bits nothing will ever arrive.
        let error = DeviceError::Controller(error);
        started.keyboard = started.keyboard.map(|_| Err(error));
        started.mouse = started.mouse.map(|_| Err(error));
        return started;
    }
    STATE.lock().config = config;
    // A byte that arrived before the interrupts were on has not raised one,
    // and would block everything behind it.
    poll();
    started
}

/// Starts sending the lock key lights to the keyboard, unless the
/// controller is busy; in that case the next key press tries again.
fn begin_led_update(state: &mut State, leds: u8, now: u64) {
    if status() & STATUS_INPUT_FULL != 0 {
        return;
    }
    // SAFETY: the controller is ready for a byte, which goes to the keyboard.
    unsafe { port::outb(DATA_PORT, DEV_SET_LEDS) };
    state.led_update = LedUpdate::CommandSent;
    state.led_update_started = now;
    state.leds_in_transit = leds;
}

fn keyboard_byte(state: &mut State, byte: u8, now: u64) -> Events {
    // While the lights are being set, the keyboard's acknowledgements are
    // mixed in with the scan codes. No key has the same code.
    match (state.led_update, byte) {
        (LedUpdate::CommandSent, DEV_ACK) => {
            if status() & STATUS_INPUT_FULL == 0 {
                // SAFETY: the controller is ready for a byte; the keyboard
                // expects the lights after the command it just acknowledged.
                unsafe { port::outb(DATA_PORT, state.leds_in_transit) };
                state.led_update = LedUpdate::ValueSent;
            } else {
                state.led_update = LedUpdate::Idle;
            }
            return Events::default();
        }
        (LedUpdate::ValueSent, DEV_ACK) => {
            state.led_update = LedUpdate::Idle;
            state.leds_shown = state.leds_in_transit;
            return Events::default();
        }
        (LedUpdate::CommandSent | LedUpdate::ValueSent, DEV_RESEND) => {
            state.led_update = LedUpdate::Idle;
            return Events::default();
        }
        _ => {}
    }
    let Some(keyboard) = state.keyboard.as_mut() else {
        return Events::default();
    };
    let events = keyboard.feed(byte);
    let leds = keyboard.leds();
    input::set_lights(leds);
    if state.led_update == LedUpdate::Idle && leds != state.leds_shown {
        begin_led_update(state, leds, now);
    }
    events
}

fn mouse_byte(state: &mut State, byte: u8, status: u8, now: u64) -> Option<Event> {
    let last = core::mem::replace(&mut state.last_mouse_byte, now);
    let decoder = state.mouse.as_mut()?;
    if status & (STATUS_TIMEOUT | STATUS_PARITY) != 0 {
        // The byte was damaged on its way; the packet it belongs to is lost.
        decoder.reset();
        return None;
    }
    if decoder.is_mid_packet() && now.saturating_sub(last) > MOUSE_RESYNC_TICKS {
        decoder.reset();
    }
    decoder.feed(byte).map(Event::Mouse)
}

/// Takes everything that is waiting out of the controller and passes the
/// resulting events on.
///
/// This is the interrupt handler's work. The desktop also calls it a few
/// times per second: should an interrupt ever get lost, the byte that caused
/// it would otherwise sit in the controller and hold back all later ones.
///
/// Returns whether anything was waiting.
pub fn poll() -> bool {
    let mut state = STATE.lock();
    let now = time::ticks();
    if state.led_update != LedUpdate::Idle && now.saturating_sub(state.led_update_started) > LED_TIMEOUT_TICKS {
        state.led_update = LedUpdate::Idle;
    }
    // Counted also where no event comes of a byte, to bound the loop.
    for count in 0..MAX_BYTES_PER_PASS {
        let status = status();
        if status & STATUS_OUTPUT_FULL == 0 {
            return count > 0;
        }
        let byte = read_data();
        // Passed on with the lock held. The desktop may do this on one processor
        // while the interrupt does it on another: if one of them let go of the
        // lock with an event in its hands, the next one could be in the queue
        // before it, and what somebody types would change places.
        if status & STATUS_SECOND_PORT != 0 {
            mouse_byte(&mut state, byte, status, now).into_iter().for_each(input::push);
        } else {
            keyboard_byte(&mut state, byte, now).map(Event::Key).for_each(input::push);
            state.keyboard.iter_mut().for_each(input::push_special);
        }
    }
    true
}

fn on_interrupt(_context: usize) -> bool {
    poll()
}

/// Stops the keyboard and mouse drivers: their interrupt lines are masked
/// and the controller is told not to raise interrupts any more. Returns
/// `None` if there is no controller.
pub fn stop() -> Option<Stopped> {
    let (config, keyboard, mouse, interrupts) = {
        let mut state = STATE.lock();
        if !state.initialized {
            return None;
        }
        state.led_update = LedUpdate::Idle;
        state.config &= !(CONFIG_FIRST_IRQ | CONFIG_SECOND_IRQ);
        (
            state.config,
            state.keyboard.take().is_some(),
            state.mouse.take().is_some(),
            [state.keyboard_irq.take(), state.mouse_irq.take()],
        )
    };
    for irq in interrupts.into_iter().flatten() {
        irq::detach(irq);
    }
    let controller_quiet = write_config(config).is_ok();
    discard_pending();
    Some(Stopped {
        keyboard,
        mouse,
        controller_quiet,
    })
}

/// Asks the controller to pulse the CPU's reset line: the classic way to
/// restart a PC. Returns `false` if there is no controller to ask; if it
/// returns `true`, the pulse was requested and had no effect.
pub fn pulse_reset() -> bool {
    if status() == 0xFF || write_command(CMD_PULSE_RESET).is_err() {
        return false;
    }
    time::delay_us(500_000);
    true
}
