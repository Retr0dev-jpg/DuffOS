//! USB keyboards and mice, in the boot protocol.
//!
//! A keyboard or mouse has an interrupt endpoint that delivers a report
//! whenever something changed. The controller driver passes each report on
//! to [`on_report`], which turns it into the same events the PS/2 driver
//! produces and puts them into the input queue. That happens while the
//! controllers are looked at, usually because one has interrupted.
//!
//! What cannot be done there is left to the USB task ([`Interface::service`]):
//! the lights of the lock keys are set with a request of their own, and an
//! endpoint whose transfer failed has to be put back into use.
//!
//! A USB keyboard does not repeat a key that is held down; the driver does
//! that. Each keyboard keeps its own lock keys, as each has its own lights.

use alloc::boxed::Box;
use alloc::format;
use alloc::vec;
use alloc::vec::Vec;

use duffos_kcore::hid::{self as layout, BootKeyboard, Typematic};
use duffos_kcore::keyboard::Keyboard;
use duffos_kcore::mouse::{Buttons, MousePacket};
use duffos_kcore::usb::configuration::Group;
use duffos_kcore::usb::{self, TransferType};
use duffos_kcore::xhci::completion;

use crate::input::{self, Event};
use crate::klog::{log_info, log_ok, log_warn};
use crate::sync::SpinLock;
use crate::time;

use super::class::{Claim, ClassDriver, DeviceInfo, Function, Stage, StartError};
use super::topology;
use super::xhci::{self, DeviceId, EndpointSpec, UsbError};

/// How often in a row the reports of a device may fail before the driver
/// gives the device up.
const MAX_FAILURES: u8 = 3;

/// The two kinds of devices this driver knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Keyboard,
    Mouse,
}

/// The driver for keyboards and mice.
pub struct Driver;

impl ClassDriver for Driver {
    fn claim(&self, device: &DeviceInfo, group: &Group) -> Option<Claim> {
        let number = group.only_interface()?;
        let interface = device.interface(number)?;
        // By what the interface says it is. A device can put a single one into
        // a group, and say something else about that.
        let kind = match interface.header.code.kind() {
            usb::Kind::Keyboard => Kind::Keyboard,
            usb::Kind::Mouse => Kind::Mouse,
            _ => return None,
        };
        let endpoint = interface.find_endpoint(TransferType::Interrupt, true)?;
        // One packet holds a whole report of the boot protocol.
        let endpoint = EndpointSpec::reports(device.speed, &endpoint, endpoint.packet_size() as usize);
        Some(Claim {
            interfaces: vec![number],
            endpoints: vec![endpoint],
            function: Box::new(Interface {
                kind,
                number,
                endpoint: endpoint.index(),
            }),
        })
    }
}

/// A keyboard or mouse interface of a device.
#[derive(Debug, Clone, Copy)]
struct Interface {
    kind: Kind,
    /// The number of the interface, which requests to it carry.
    number: u8,
    /// The interrupt endpoint, as the controller driver names it.
    endpoint: u8,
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

impl KeyboardState {
    /// The lights the keyboard has to be told to show, if they have changed.
    fn lights_to_show(&self) -> Option<u8> {
        let wanted = self.layout.leds();
        (!self.no_lights && self.lights != Some(wanted)).then_some(wanted)
    }
}

struct Device {
    id: DeviceId,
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

/// The keyboards and mice that are in use. Whoever holds the lock does not ask
/// the controllers for anything: their reports come in with their lock held.
static DEVICES: SpinLock<Vec<Device>> = SpinLock::new("usb-input", Vec::new());

/// Takes a report of an interrupt endpoint and turns it into input events.
/// Returns whether the USB task has to do something about the device.
fn on_report(id: DeviceId, endpoint: u8, report: &[u8]) -> bool {
    let mut devices = DEVICES.lock();
    let Some(device) = devices.iter_mut().find(|device| device.id == id && device.interface.endpoint == endpoint) else {
        return false;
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
            keyboard.lights_to_show().is_some()
        }
        None => {
            if let Some(packet) = layout::parse_boot_mouse(report) {
                let moved = packet.dx != 0 || packet.dy != 0 || packet.wheel != 0;
                if moved || packet.buttons != device.buttons {
                    device.buttons = packet.buttons;
                    input::push(Event::Mouse(packet));
                }
            }
            false
        }
    }
}

/// Presses the keys again that are held down long enough to repeat. Called by
/// the system tick.
pub fn repeat_keys() {
    let now = time::uptime_ms();
    for keyboard in DEVICES.lock().iter_mut().filter_map(|device| device.keyboard.as_mut()) {
        if let Some(usage) = keyboard.typematic.due(now)
            && let Some(event) = keyboard.layout.key_by_usage(usage, true)
        {
            input::push(Event::Key(event));
        }
    }
}

/// How many keyboards and how many mice are in use.
pub fn count() -> (usize, usize) {
    count_kinds(DEVICES.lock().iter().map(|device| device.interface.kind))
}

fn count_kinds(kinds: impl Iterator<Item = Kind>) -> (usize, usize) {
    kinds.fold((0, 0), |(keyboards, mice), kind| match kind {
        Kind::Keyboard => (keyboards + 1, mice),
        Kind::Mouse => (keyboards, mice + 1),
    })
}

/// Stops using every keyboard and mouse. Returns how many keyboards and
/// how many mice were in use.
pub fn stop_all() -> (usize, usize) {
    let devices: Vec<Device> = {
        let mut devices = DEVICES.lock();
        devices.iter_mut().for_each(Device::release_all);
        core::mem::take(&mut *devices)
    };
    for device in &devices {
        xhci::stop_listening(device.id, device.interface.endpoint);
    }
    count_kinds(devices.iter().map(|device| device.interface.kind))
}

impl Function for Interface {
    fn description(&self) -> &'static str {
        match self.kind {
            Kind::Keyboard => "keyboard",
            Kind::Mouse => "mouse",
        }
    }

    fn stage(&self) -> Stage {
        Stage::Input
    }

    fn start(&mut self, device: &DeviceInfo) -> Result<(), StartError> {
        let id = device.id;
        xhci::control(id, layout::set_boot_protocol(self.number), &[], &mut [])
            .map_err(|error| StartError::Failed(format!("it did not switch to the boot protocol: {error}")))?;
        let keyboard = (self.kind == Kind::Keyboard).then(|| KeyboardState {
            boot: BootKeyboard::new(),
            layout: Keyboard::new(),
            typematic: Typematic::new(),
            // The USB task sets them when it comes by.
            lights: None,
            no_lights: false,
        });
        if keyboard.is_some() {
            // A keyboard is to report when a key changes, not all the time.
            // One that does not know the request does that anyway.
            let _ = xhci::control(id, layout::set_idle(self.number), &[], &mut []);
        }
        DEVICES.lock().push(Device {
            id,
            interface: *self,
            keyboard,
            buttons: Buttons::default(),
            failures: 0,
        });
        if let Err(error) = xhci::listen(id, self.endpoint, on_report) {
            self.forget(id);
            return Err(StartError::Failed(format!("its reports cannot be asked for: {error}")));
        }
        log_ok!(
            "Started USB {} driver for the device on port {} (boot protocol, US layout)",
            self.name(),
            device.place
        );
        Ok(())
    }

    /// Sets the lights of the lock keys, and puts the endpoint back into use if
    /// its last transfer failed.
    fn service(&mut self, device: &DeviceInfo) {
        let (id, place, kind) = (device.id, device.place, self.name());
        let lights = self.with(id, |device| device.keyboard.as_ref().and_then(KeyboardState::lights_to_show));
        // Nothing is known of one that did not start or was given up.
        let Some(lights) = lights else {
            return;
        };
        if let Some(lights) = lights {
            let result = xhci::control(id, layout::set_leds(self.number), &[layout::led_report(lights)], &mut []);
            // Whatever came of it, it is not tried again until the lock
            // keys change; a keyboard that refuses is not asked again.
            self.with(id, |device| {
                if let Some(keyboard) = device.keyboard.as_mut() {
                    keyboard.lights = Some(lights);
                    keyboard.no_lights = result == Err(UsbError::Stall);
                }
            });
            match result {
                Ok(_) | Err(UsbError::Removed | UsbError::Controller) => {}
                Err(UsbError::Stall) => {
                    log_info!("USB keyboard on port {place} has no lights for its lock keys (it refused to be told their state)");
                }
                Err(error) => log_warn!("USB keyboard on port {place} — the lights of its lock keys cannot be set: {error}"),
            }
        }

        let Ok(Some(code)) = xhci::report_failure(id, self.endpoint) else {
            return;
        };
        if !topology::port_connected(place, device.hub) {
            // Unplugged; the device is taken out of use by the port scan.
            return;
        }
        let failures = self.with(id, |device| {
            device.failures += 1;
            device.failures
        });
        let reason = completion::name(code);
        let restored = if failures.is_some_and(|failures| failures <= MAX_FAILURES) {
            xhci::restore_endpoint(id, self.endpoint).and_then(|()| xhci::listen(id, self.endpoint, on_report))
        } else {
            Err(UsbError::Endpoint)
        };
        match restored {
            Ok(()) => log_warn!("USB {kind} on port {place} — a report failed ({reason}); asking for the next one"),
            Err(UsbError::Removed | UsbError::Controller) => {}
            Err(error) => {
                self.forget(id);
                log_warn!("USB {kind} on port {place} — its reports fail ({reason}) and it is not used any more: {error}");
            }
        }
    }

    fn removed(&mut self, device: &DeviceInfo) {
        self.forget(device.id);
    }
}

impl Interface {
    /// Runs `f` on what is kept about the interface, if it is in use.
    fn with<R>(&self, id: DeviceId, f: impl FnOnce(&mut Device) -> R) -> Option<R> {
        let mut devices = DEVICES.lock();
        devices.iter_mut().find(|device| device.id == id && device.interface.number == self.number).map(f)
    }

    /// Lets go of what is held down, and keeps nothing about the interface. Both
    /// in one go: a report that came in between would press a key that nobody
    /// lets go of any more.
    fn forget(&self, id: DeviceId) {
        DEVICES.lock().retain_mut(|device| {
            let forgotten = device.id == id && device.interface.number == self.number;
            if forgotten {
                device.release_all();
            }
            !forgotten
        });
    }
}
