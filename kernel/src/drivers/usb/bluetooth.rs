//! Adapters for Bluetooth: how what they are told gets to them, and what they say back.
//!
//! USB has a kind of interface of its own for them (class E0, subclass 01, protocol 01),
//! and nearly every adapter is one, in a computer as well as on a stick. Some say it only of
//! themselves as a whole, and their interfaces say something else. Commands go over the
//! control endpoint, what the adapter says about them and about the devices comes on an
//! interrupt endpoint, and data for the devices and from them goes over two bulk endpoints. A second
//! interface is for speech, which nobody uses here.
//!
//! What all of it means is not known here: [`crate::bluetooth`] has a task that hands it to the
//! crate `duffos-bluetooth`. An adapter that is found is given to it ([`crate::bluetooth::add`]).
//! What the adapter says comes while the controllers are looked at, usually in an interrupt, and waits in
//! a [`Mailbox`] until the task takes it. Among it is what is typed on a keyboard. So nothing is said about
//! it here, and nothing of it is left behind.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

use duffos_kcore::usb::configuration::{self, Group};
use duffos_kcore::usb::{ClassCode, Setup, TransferType, class};
use duffos_kcore::xhci::completion;
use zeroize::Zeroize;

use crate::klog::log_warn;
use crate::sync::SpinLock;
use crate::{bluetooth, boot, room};

use super::class::{Claim, ClassDriver, DeviceInfo, Function, Stage, StartError};
use super::topology;
use super::xhci::limited::{self, Limit};
use super::xhci::{self, DeviceId, EndpointSpec, UsbError};

/// What an interface says that belongs to an adapter for Bluetooth, or the adapter itself. The
/// adapter has to, its interfaces only should (Core Specification, volume 4, part B, 3.1).
const ADAPTER: ClassCode = ClassCode { class: class::WIRELESS, subclass: 0x01, protocol: 0x01 };
/// How long an adapter may take to take a command or data. It says what came of a command later.
const TAKE_MS: u64 = 1_000;
/// How many bytes of what an adapter says can wait for the task: what comes over the air
/// in a fifth of a second at the most.
const MAILBOX_BYTES: usize = 64 * 1024;
/// How often in a row what an adapter says may fail to come before it is given up.
const MAX_FAILURES: u8 = 3;

/// The driver.
pub struct Driver;

impl ClassDriver for Driver {
    fn claim(&self, device: &DeviceInfo, group: &Group) -> Option<Claim> {
        if boot::safe_mode() {
            return None;
        }
        // The one that has the endpoints for everything but speech.
        let number = group.only_interface()?;
        let interface = device.interface(number)?;
        if interface.header.code != ADAPTER && (device.code != ADAPTER || number != 0) {
            return None;
        }
        let of_kind = |kind, is_in| EndpointSpec::new(device.speed, number, &interface.find_endpoint(kind, is_in)?);
        // It says as much at a time as goes into a packet: what is longer comes in pieces, and
        // there is no way to say before that how many.
        let heard = |kind| {
            let packet = interface.find_endpoint(kind, true)?.packet_size() as usize;
            Some(of_kind(kind, true)?.with_reports(packet))
        };
        let events = heard(TransferType::Interrupt)?;
        let data = heard(TransferType::Bulk)?;
        let out = of_kind(TransferType::Bulk, false)?;
        // The one for speech says the same of itself.
        let code = interface.header.code;
        let of_the_adapter = configuration::interfaces(&device.configuration).filter(|setting| setting.header.code == code);
        let mut interfaces: Vec<u8> = of_the_adapter.map(|setting| setting.header.number).collect();
        interfaces.dedup();
        Some(Claim {
            interfaces,
            endpoints: [events, data, out].into(),
            function: Box::new(Radio {
                ends: Ends { events: events.index(), data: data.index(), out: out.index() },
                is_gone: Arc::new(AtomicBool::new(false)),
                failures: 0,
            }),
        })
    }
}

/// The endpoints of an adapter, as the controller driver names them.
#[derive(Clone, Copy)]
struct Ends {
    events: u8,
    data: u8,
    out: u8,
}

/// An adapter, as the task that looks after the ports knows it.
struct Radio {
    ends: Ends,
    /// Set when it is unplugged or does not work, for what the task has of it.
    is_gone: Arc<AtomicBool>,
    /// How often in a row it could not be heard.
    failures: u8,
}

impl Function for Radio {
    fn description(&self) -> &'static str {
        "Bluetooth"
    }

    fn name(&self) -> &'static str {
        "Bluetooth adapter"
    }

    fn stage(&self) -> Stage {
        Stage::Input
    }

    fn start(&mut self, device: &DeviceInfo) -> Result<(), StartError> {
        let id = device.id;
        let mailbox = Mailbox::new(id, self.ends).ok_or_else(|| StartError::Failed("there is no memory for it".into()))?;
        MAILBOXES.lock().push(mailbox);
        for index in [self.ends.events, self.ends.data] {
            if let Err(error) = xhci::listen(id, index, on_report) {
                self.removed(device);
                return Err(StartError::Failed(format!("it cannot be listened to: {error}")));
            }
        }
        let name = device.name.as_ref().map(|name| name.as_str().trim()).unwrap_or_default();
        bluetooth::add(Adapter {
            id,
            ends: self.ends,
            place: device.place.to_string(),
            name: name.into(),
            label: device.label(),
            is_gone: self.is_gone.clone(),
        });
        Ok(())
    }

    /// Puts an endpoint back into use whose last transfer has failed.
    fn service(&mut self, device: &DeviceInfo) {
        let (id, place) = (device.id, device.place);
        if self.is_gone.load(Ordering::Acquire) {
            return;
        }
        for index in [self.ends.events, self.ends.data] {
            let Ok(Some(code)) = xhci::report_failure(id, index) else {
                continue;
            };
            if !topology::is_still_there(place, device.hub) {
                // Unplugged; the device is taken out of use when the ports are looked at.
                return;
            }
            let reason = completion::name(code);
            let is_heard = with(id, |mailbox| core::mem::take(&mut mailbox.is_heard)).unwrap_or(false);
            self.failures = if is_heard { 1 } else { self.failures + 1 };
            let restored = if self.failures <= MAX_FAILURES {
                xhci::restore_endpoint(id, index).and_then(|()| xhci::listen(id, index, on_report))
            } else {
                Err(UsbError::Endpoint)
            };
            match restored {
                Ok(()) => {
                    log_warn!("Bluetooth adapter on port {place} — some of what it said was lost ({reason}); it is started again");
                    with(id, |mailbox| mailbox.has_lost = true);
                }
                Err(UsbError::Removed | UsbError::Controller) => return,
                Err(error) => {
                    log_warn!("Bluetooth adapter on port {place} — it cannot be heard ({reason}) and is not used any more: {error}");
                    self.removed(device);
                    return;
                }
            }
            bluetooth::look_again();
        }
    }

    fn removed(&mut self, device: &DeviceInfo) {
        self.is_gone.store(true, Ordering::Release);
        let mailbox = {
            let mut mailboxes = MAILBOXES.lock();
            mailboxes.iter().position(|mailbox| mailbox.id == device.id).map(|index| mailboxes.swap_remove(index))
        };
        drop(mailbox);
        bluetooth::look_again();
    }
}

/// What an adapter has said and nobody has taken yet.
struct Mailbox {
    id: DeviceId,
    ends: Ends,
    /// One piece behind the other, each with a [`HEAD`] in front. It has room for
    /// [`MAILBOX_BYTES`] from the beginning: there is no memory to be had in an interrupt.
    waiting: Vec<u8>,
    /// Something did not fit, or got lost on the way.
    has_lost: bool,
    /// Something has come since the last failure was looked at.
    is_heard: bool,
}

/// How many bytes stand in front of a piece: one that says what it is, and two that say how long it is.
const HEAD: usize = 3;
const EVENT: u8 = 0;
const DATA: u8 = 1;

/// The mailboxes of the adapters that are there. Whoever holds the lock does not ask the controllers
/// for anything: what is put in here comes with their lock held.
static MAILBOXES: SpinLock<Vec<Mailbox>> = SpinLock::new("bluetooth-mail", Vec::new());

impl Mailbox {
    fn new(id: DeviceId, ends: Ends) -> Option<Self> {
        Some(Self { id, ends, waiting: room::list(MAILBOX_BYTES).ok()?, has_lost: false, is_heard: false })
    }

    /// Puts a piece in, if there is room for it.
    fn put(&mut self, kind: u8, bytes: &[u8]) {
        self.is_heard = true;
        if self.waiting.len() + HEAD + bytes.len() > MAILBOX_BYTES {
            self.has_lost = true;
            return;
        }
        // A piece is a packet, and those have 1024 bytes at the most.
        let [low, high] = (bytes.len() as u16).to_le_bytes();
        self.waiting.extend_from_slice(&[kind, low, high]);
        self.waiting.extend_from_slice(bytes);
    }
}

impl Drop for Mailbox {
    fn drop(&mut self) {
        wipe(&mut self.waiting);
    }
}

/// Empties a list of bytes and writes over what was in it.
fn wipe(bytes: &mut Vec<u8>) {
    bytes.as_mut_slice().zeroize();
    bytes.clear();
}

/// Runs `f` on the mailbox of an adapter, if it is there.
fn with<R>(id: DeviceId, f: impl FnOnce(&mut Mailbox) -> R) -> Option<R> {
    MAILBOXES.lock().iter_mut().find(|mailbox| mailbox.id == id).map(f)
}

/// Takes what an adapter has said and wakes the task. The one that looks after the ports has nothing to do
/// with it.
fn on_report(id: DeviceId, endpoint: u8, bytes: &[u8]) -> bool {
    // An adapter that has nothing to say may send an empty packet.
    if !bytes.is_empty() {
        with(id, |mailbox| mailbox.put(if endpoint == mailbox.ends.events { EVENT } else { DATA }, bytes));
        bluetooth::look_again();
    }
    false
}

/// A piece of what an adapter says.
pub enum Said<'a> {
    Event(&'a [u8]),
    Data(&'a [u8]),
}

/// An adapter, for the task that uses it.
pub struct Adapter {
    id: DeviceId,
    ends: Ends,
    /// The port it is on.
    pub place: String,
    /// What it calls itself. Empty if it does not say.
    pub name: String,
    /// The same with the numbers of its maker and its kind, for the log.
    pub label: String,
    is_gone: Arc<AtomicBool>,
}

impl Adapter {
    /// Whether it was unplugged, or does not work any more.
    pub fn is_gone(&self) -> bool {
        self.is_gone.load(Ordering::Acquire)
    }

    /// Room for what [`Adapter::take`] hands over.
    pub fn room() -> Option<Vec<u8>> {
        room::list(MAILBOX_BYTES).ok()
    }

    /// Hands over what the adapter has said since the last time, one piece after the other, and leaves nothing of it
    /// behind. `letters` is what [`Adapter::room`] has made. Returns whether something was lost.
    pub fn take(&self, letters: &mut Vec<u8>, mut read: impl FnMut(Said<'_>)) -> bool {
        let has_lost = with(self.id, |mailbox| {
            core::mem::swap(&mut mailbox.waiting, letters);
            core::mem::take(&mut mailbox.has_lost)
        });
        let mut rest = letters.as_slice();
        while let Some((&[kind, low, high], behind)) = rest.split_first_chunk::<HEAD>() {
            let (bytes, others) = behind.split_at(u16::from_le_bytes([low, high]) as usize);
            read(if kind == EVENT { Said::Event(bytes) } else { Said::Data(bytes) });
            rest = others;
        }
        wipe(letters);
        has_lost.unwrap_or(false)
    }

    /// Gives the adapter a command. What comes of it, it says itself.
    pub fn command(&self, bytes: &[u8]) -> Result<(), UsbError> {
        const TO_THE_DEVICE_OF_ITS_CLASS: u8 = 0x20;
        let length = u16::try_from(bytes.len()).map_err(|_| UsbError::Misuse)?;
        let setup = Setup { request_type: TO_THE_DEVICE_OF_ITS_CLASS, request: 0, value: 0, index: 0, length };
        xhci::control_within(self.id, setup, bytes, &mut [], &Limit::of_ms(TAKE_MS)).map(drop)
    }

    /// Gives the adapter data for a device.
    pub fn data(&self, bytes: &[u8]) -> Result<(), UsbError> {
        match limited::send(self.id, self.ends.out, bytes, &Limit::of_ms(TAKE_MS))? {
            sent if sent == bytes.len() => Ok(()),
            _ => Err(UsbError::Timeout),
        }
    }
}
