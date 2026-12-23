//! USB keyboards and mice, in the boot protocol.
//!
//! A keyboard or mouse has an interrupt endpoint that delivers a report
//! whenever something changed. The controller driver passes each report on
//! to [`State::on_report`], which turns it into the same events the PS/2
//! driver produces and puts them into the input queue. That happens while
//! the controllers are looked at, usually because one has interrupted.
//!
//! What cannot be done there is left to the USB task ([`service`]): the
//! lights of the lock keys are set with a request of their own, and an
//! endpoint whose transfer failed has to be put back into use.
//!
//! A USB keyboard does not repeat a key that is held down; the driver does
//! that. Each keyboard keeps its own lock keys, as each has its own lights.

use alloc::vec::Vec;
use core::fmt;

use duffos_kcore::hid::{self as layout, BootKeyboard, Typematic};
use duffos_kcore::keyboard::Keyboard;
use duffos_kcore::mouse::{Buttons, MousePacket};
use duffos_kcore::xhci::completion;

use crate::input::{self, Event};
use crate::klog::{log_info, log_warn};
use crate::time;

use super::PortName;
use super::xhci::{self, DeviceId, UsbError};

/// How often in a row the reports of a device may fail before the driver
/// gives the device up.
const MAX_FAILURES: u8 = 3;

/// The two kinds of devices this driver knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Keyboard,
    Mouse,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Keyboard => "keyboard",
            Kind::Mouse => "mouse",
        }
    }
}

/// A keyboard or mouse interface of a device.
#[derive(Debug, Clone, Copy)]
pub struct Interface {
    pub kind: Kind,
    /// The number of the interface, which requests to it carry.
    pub number: u8,
    /// The interrupt endpoint, as the controller driver names it.
    pub endpoint: u8,
}

/// What is kept about a keyboard.
struct KeyboardState {
    /// The keys that are down, from the last report.
    boot: BootKeyboard,
    /// Modifier and lock keys, and the layout.
    layout: Keyboard,
    typematic: Typematic,
    /// The lights the keyboard was last told to show; `None` before the
    /// first time.
    lights: Option<u8>,
    /// Set when the keyboard refused to be told: it has no lights.
    no_lights: bool,
}

struct Device {
    id: DeviceId,
    port: PortName,
    interface: Interface,
    /// `None` for a mouse.
    keyboard: Option<KeyboardState>,
    /// The mouse buttons that are down.
    buttons: Buttons,
    /// Failed reports since the last good one.
    failures: u8,
}

impl Device {
    /// Lets go of everything that is held down, so that nothing stays
    /// pressed when the device is no longer heard from.
    fn release_all(&mut self) {
        match self.keyboard.as_mut() {
            Some(keyboard) => {
                keyboard.typematic.stop();
                for change in keyboard.boot.release_all().as_slice() {
                    if let Some(event) = keyboard.layout.key_by_usage(change.usage, false) {
                        input::push(Event::Key(event));
                    }
                }
            }
            None if self.buttons != Buttons::default() => {
                self.buttons = Buttons::default();
                input::push(Event::Mouse(MousePacket::default()));
            }
            None => {}
        }
    }
}

/// The keyboards and mice that are in use.
pub struct State {
    devices: Vec<Device>,
    /// Set when the USB task has something to do here.
    attention: bool,
}

impl State {
    pub const fn new() -> Self {
        Self {
            devices: Vec::new(),
            attention: false,
        }
    }

    /// Whether the USB task has to look at the keyboards.
    pub fn take_attention(&mut self) -> bool {
        core::mem::take(&mut self.attention)
    }

    /// Takes a report of an interrupt endpoint and turns it into input
    /// events.
    pub fn on_report(&mut self, id: DeviceId, endpoint: u8, report: &[u8]) {
        let Some(device) = self
            .devices
            .iter_mut()
            .find(|device| device.id == id && device.interface.endpoint == endpoint)
        else {
            return;
        };
        device.failures = 0;
        match device.keyboard.as_mut() {
            Some(keyboard) => {
                let now = time::uptime_ms();
                for change in keyboard.boot.report(report).as_slice() {
                    keyboard.typematic.change(*change, now);
                    if let Some(event) = keyboard.layout.key_by_usage(change.usage, change.pressed) {
                        input::push(Event::Key(event));
                    }
                }
                // A lock key was pressed: the lights have to follow.
                self.attention |= !keyboard.no_lights && keyboard.lights != Some(keyboard.layout.leds());
            }
            None => {
                let Some(packet) = layout::parse_boot_mouse(report) else {
                    return;
                };
                let moved = packet.dx != 0 || packet.dy != 0 || packet.wheel != 0;
                if moved || packet.buttons != device.buttons {
                    device.buttons = packet.buttons;
                    input::push(Event::Mouse(packet));
                }
            }
        }
    }

    /// Presses the keys again that are held down long enough to repeat.
    pub fn repeat_keys(&mut self, now_ms: u64) {
        for keyboard in self.devices.iter_mut().filter_map(|device| device.keyboard.as_mut()) {
            if let Some(usage) = keyboard.typematic.due(now_ms)
                && let Some(event) = keyboard.layout.key_by_usage(usage, true)
            {
                input::push(Event::Key(event));
            }
        }
    }
}

/// Why a keyboard or mouse could not be started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HidError {
    /// The device did not switch to the boot protocol.
    Protocol(UsbError),
    /// Its interrupt endpoint could not be asked for reports.
    Listen(UsbError),
}

impl fmt::Display for HidError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HidError::Protocol(error) => write!(f, "it did not switch to the boot protocol: {error}"),
            HidError::Listen(error) => write!(f, "its reports cannot be asked for: {error}"),
        }
    }
}

/// Starts to use a keyboard or mouse interface of the device `id` on the
/// port `port`.
pub fn start(id: DeviceId, port: PortName, interface: Interface) -> Result<(), HidError> {
    xhci::control(id, layout::set_boot_protocol(interface.number), &[], &mut []).map_err(HidError::Protocol)?;
    let keyboard = (interface.kind == Kind::Keyboard).then(|| KeyboardState {
        boot: BootKeyboard::new(),
        layout: Keyboard::new(),
        typematic: Typematic::new(),
        lights: None,
        no_lights: false,
    });
    if keyboard.is_some() {
        // A keyboard is to report when a key changes, not all the time.
        // One that does not know the request does that anyway.
        let _ = xhci::control(id, layout::set_idle(interface.number), &[], &mut []);
    }
    super::poll(|usb| {
        usb.hid.devices.push(Device {
            id,
            port,
            interface,
            keyboard,
            buttons: Buttons::default(),
            failures: 0,
        });
        // The lights of a new keyboard are set by the USB task.
        usb.hid.attention = true;
    });
    if let Err(error) = xhci::listen(id, interface.endpoint) {
        super::poll(|usb| usb.hid.devices.retain(|device| device.id != id || device.interface.number != interface.number));
        return Err(HidError::Listen(error));
    }
    Ok(())
}

/// Takes the keyboards and mice of a device that is gone out of use.
pub fn remove(id: DeviceId) {
    super::poll(|usb| {
        usb.hid.devices.retain_mut(|device| {
            if device.id != id {
                return true;
            }
            device.release_all();
            false
        });
    });
}

/// Stops using every keyboard and mouse. Returns how many keyboards and
/// how many mice were in use.
pub fn stop_all() -> (usize, usize) {
    let devices: Vec<(DeviceId, Interface)> = super::poll(|usb| {
        for device in &mut usb.hid.devices {
            device.release_all();
        }
        usb.hid.devices.drain(..).map(|device| (device.id, device.interface)).collect()
    });
    let mut counts = (0, 0);
    for (id, interface) in devices {
        xhci::stop_listening(id, interface.endpoint);
        match interface.kind {
            Kind::Keyboard => counts.0 += 1,
            Kind::Mouse => counts.1 += 1,
        }
    }
    counts
}

/// The work of the USB task for keyboards and mice: sets the lights of the
/// lock keys, and puts endpoints back into use whose last transfer failed.
pub fn service() {
    let devices: Vec<(DeviceId, PortName, Interface, Option<u8>)> = super::poll(|usb| {
        let devices = usb.hid.devices.iter();
        devices
            .map(|device| {
                let lights = device.keyboard.as_ref().filter(|keyboard| !keyboard.no_lights).and_then(|keyboard| {
                    let wanted = keyboard.layout.leds();
                    (keyboard.lights != Some(wanted)).then_some(wanted)
                });
                (device.id, device.port, device.interface, lights)
            })
            .collect()
    });
    for (id, port, interface, lights) in devices {
        let kind = interface.kind.name();
        if let Some(lights) = lights {
            let result = xhci::control(id, layout::set_leds(interface.number), &[layout::led_report(lights)], &mut []);
            // Whatever came of it, it is not tried again until the lock
            // keys change; a keyboard that refuses is not asked again.
            with_device(id, interface, |device| {
                if let Some(keyboard) = device.keyboard.as_mut() {
                    keyboard.lights = Some(lights);
                    keyboard.no_lights = result == Err(UsbError::Stall);
                }
            });
            match result {
                Ok(_) | Err(UsbError::Removed | UsbError::Controller) => {}
                Err(UsbError::Stall) => {
                    log_info!("USB keyboard on port {port} has no lights for its lock keys (it refused to be told their state)");
                }
                Err(error) => log_warn!("USB keyboard on port {port} — the lights of its lock keys cannot be set: {error}"),
            }
        }

        let Ok(Some(code)) = xhci::report_failure(id, interface.endpoint) else {
            continue;
        };
        if !super::port_connected(port) {
            // Unplugged; the device is taken out of use by the port scan.
            continue;
        }
        let failures = with_device(id, interface, |device| {
            device.failures += 1;
            device.failures
        });
        let reason = completion::name(code);
        let restored = if failures.is_some_and(|failures| failures <= MAX_FAILURES) {
            xhci::restore_endpoint(id, interface.endpoint).and_then(|()| xhci::listen(id, interface.endpoint))
        } else {
            Err(UsbError::Endpoint)
        };
        match restored {
            Ok(()) => log_warn!("USB {kind} on port {port} — a report failed ({reason}); asking for the next one"),
            Err(UsbError::Removed | UsbError::Controller) => {}
            Err(error) => {
                super::poll(|usb| {
                    usb.hid.devices.retain_mut(|device| {
                        if device.id != id || device.interface.number != interface.number {
                            return true;
                        }
                        device.release_all();
                        false
                    });
                });
                log_warn!("USB {kind} on port {port} — its reports fail ({reason}) and it is not used any more: {error}");
            }
        }
    }
}

/// Runs `f` on the entry of an interface, if it is still in use.
fn with_device<R>(id: DeviceId, interface: Interface, f: impl FnOnce(&mut Device) -> R) -> Option<R> {
    super::poll(|usb| {
        usb.hid
            .devices
            .iter_mut()
            .find(|device| device.id == id && device.interface.number == interface.number)
            .map(f)
    })
}
