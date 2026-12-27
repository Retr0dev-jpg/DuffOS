//! Bluetooth: keyboards and mice without a cable.
//!
//! What has to be known about Bluetooth is in the crate `duffos-bluetooth`: how an adapter is started,
//! how devices are found, paired and let in again, and whom not to believe. It has no hardware
//! and no clock. This is the task that gives it both. It takes what an adapter says out of its mailbox
//! ([`Adapter`]), carries out what the crate wants, and hands on what comes of it:
//!
//! * reports of keyboards and mice go to the driver for those on USB ([`paired`]), which
//!   makes the same of them as of its own,
//! * the keys of paired devices go into the registry, below [`BONDS`],
//! * how it stands is kept for the page in Settings ([`info`], [`list`]), which says what the user wants
//!   ([`ask`]).
//!
//! There is a task only if there is an adapter. One that is plugged in later starts it. If there are several,
//! the first that works is used, and the next one when that is pulled out or fails.
//!
//! # Whose the devices are
//!
//! A device is paired with the computer and not with a user. A keyboard has to work before
//! anybody has signed in, or nobody could: his name and his password are typed on it. So its key is with
//! what the computer keeps for itself, and it is there from the start, at the screen where somebody signs in
//! and at the one that is locked. In exchange, only an administrator pairs a device or forgets it.
//!
//! The key of a device is as good as the device. Whoever has it can listen to what is typed, or type himself. It is
//! in the branch `secret` of the registry, where no program gets at it, not even one of the system with an administrator
//! behind it (`duffos_guard::rules`), and the log never has it: **what an adapter is told is not
//! logged at all**, for one of the commands has a key in it, and what it says is not either, for that is what is typed.
//!
//! A pairing is with one adapter: another one has another address, and no device knows it. So the
//! keys are kept below the address of the adapter.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::sync::atomic::{AtomicBool, Ordering};

use duffos_abi::bluetooth as abi;
use duffos_abi::{BluetoothInfo, BluetoothRecord, Error};
use duffos_bluetooth::{Address, Bond, Class, Host, Kind, News, Order, Out, Trouble, Why, maker_name};
use duffos_net::addr::DEFAULT_COMPUTER_NAME;
use duffos_registry::Value;
use duffos_registry::network::COMPUTER_NAME;
use zeroize::Zeroize;

use crate::drivers::usb::bluetooth::{Adapter, Said};
use crate::drivers::usb::hid::paired;
use crate::klog::{log_info, log_ok, log_warn};
use crate::sync::{Mutex, Signal};
use crate::task::{self, Level, TaskId};
use crate::{boot, random, registry, settings, time};

/// Where the paired devices are in the registry: a list for each, below the address of the adapter
/// and with its own as the name.
const BONDS: &str = "secret/bluetooth";
/// The most that all of them together take there. The file with the branch must not get too large to be
/// read again, and a device decides itself how much it says about its reports.
const MAX_BOND_BYTES: usize = 128 * 1024;
/// How often the crate wants to know what time it is while something is under way, and otherwise.
const TICK_MS: u64 = 100;
const REST_MS: u64 = 1_000;
/// How long the adapter may take to say good-bye to the devices.
const STOP_MS: u64 = 2_500;
/// How long the shutdown waits for the task to end.
const JOIN_MS: u64 = 5_000;

/// The task, once there was an adapter.
static TASK: Mutex<Option<TaskId>> = Mutex::new("bluetooth-task", None);
/// Something has come that the task should look at.
static SIGNAL: Signal = Signal::new();
static STOPPING: AtomicBool = AtomicBool::new(false);
/// The registry has been read ([`start`]).
static HAS_REGISTRY: AtomicBool = AtomicBool::new(false);
/// The adapters that were found, on their way to the task.
static FOUND: Mutex<Vec<Adapter>> = Mutex::new("bluetooth-adapters", Vec::new());
/// What the task and the calls of the programs have in common.
static DESK: Mutex<Desk> = Mutex::new("bluetooth", Desk { orders: Vec::new(), info: BluetoothInfo::empty(), devices: Vec::new() });

struct Desk {
    /// What the user wants, as [`ask`] has got it, until the task takes it.
    orders: Vec<(u64, Address)>,
    info: BluetoothInfo,
    devices: Vec<BluetoothRecord>,
}

/// An address as the programs have it.
fn number_of(address: Address) -> u64 {
    let mut bytes = [0; 8];
    bytes[..6].copy_from_slice(&address.to_bytes());
    u64::from_le_bytes(bytes)
}

/// The address that a program means. `None` for a number that is none.
fn address_of(number: u64) -> Option<Address> {
    let [bytes @ .., 0, 0] = number.to_le_bytes() else {
        return None;
    };
    Some(Address::from_bytes(bytes))
}

/// Called by the driver of an adapter that was found.
pub fn add(adapter: Adapter) {
    if STOPPING.load(Ordering::Acquire) {
        return;
    }
    let mut task = TASK.lock();
    FOUND.lock().push(adapter);
    look_after_them(&mut task);
}

/// Called once the registry has been read. The drivers for input can have found an adapter
/// before: a disk that is encrypted asks for its password first of all. That adapter has waited,
/// for only the registry knows who is paired with it and whether Bluetooth is on.
pub fn start() {
    let mut task = TASK.lock();
    HAS_REGISTRY.store(true, Ordering::Release);
    if !FOUND.lock().is_empty() {
        look_after_them(&mut task);
    }
}

/// Whether an adapter was found that waits for the registry. No keyboard behind it works until then.
pub fn is_waiting() -> bool {
    !HAS_REGISTRY.load(Ordering::Acquire) && !FOUND.lock().is_empty()
}

/// Has the task take the adapters that were found, and starts it if there is none yet.
fn look_after_them(task: &mut Option<TaskId>) {
    if !HAS_REGISTRY.load(Ordering::Acquire) {
        return;
    }
    if task.is_none() {
        match task::spawn_at("bluetooth", Level::System, run) {
            Ok(new) => *task = Some(new),
            Err(error) => return log_warn!("Bluetooth — its task cannot be started: {error}"),
        }
    }
    SIGNAL.raise();
}

/// Called by the driver, also in an interrupt: an adapter has said something, or is gone.
pub fn look_again() {
    SIGNAL.raise();
}

/// Called after every change to the settings.
pub fn settings_changed() {
    SIGNAL.raise();
}

/// Whether a device that was paired may still come: there is an adapter, and the registry has the key of one.
pub fn may_bring_a_keyboard() -> bool {
    if TASK.lock().is_none() || !settings::get().bluetooth {
        return false;
    }
    let mut kept = registry::list(BONDS).unwrap_or_default();
    // The registry hands out copies. Nothing of a key is left in memory that is given back.
    kept.iter_mut().for_each(|entry| entry.value.wipe());
    !kept.is_empty()
}

/// Part of a shutdown, as long as the registry can be written to: the devices are told, and the
/// adapter is off afterwards.
pub fn stop() {
    STOPPING.store(true, Ordering::Release);
    let Some(task) = TASK.lock().take() else {
        return;
    };
    SIGNAL.raise();
    if !task::join(task, JOIN_MS) {
        log_warn!("Bluetooth — its task did not end in {JOIN_MS} ms");
    }
}

/// How it stands, for a program.
pub fn info() -> BluetoothInfo {
    if boot::safe_mode() {
        return BluetoothInfo { state: abi::ADAPTER_SAFE_MODE, ..BluetoothInfo::empty() };
    }
    DESK.lock().info
}

/// The paired devices and those that were found, for a program.
pub fn list() -> Vec<BluetoothRecord> {
    DESK.lock().devices.clone()
}

/// Does what a program wants: `what` is [`abi::SCAN`] or one of those after it.
pub fn ask(what: u64, address: u64) -> Result<(), Error> {
    let is_about_all = matches!(what, abi::SCAN | abi::STOP_SCAN);
    if what > abi::FORGET || (is_about_all && address != 0) {
        return Err(Error::BadArgument);
    }
    let device = address_of(address).ok_or(Error::BadArgument)?;
    let mut desk = DESK.lock();
    if desk.info.state != abi::ADAPTER_ON {
        return Err(Error::NoSuchDevice);
    }
    let Desk { orders, info, devices } = &mut *desk;
    let record = devices.iter_mut().find(|record| record.address == address);
    let state = record.as_ref().map(|record| record.state);
    let is_known = state.is_some_and(|state| state >= abi::DEVICE_AWAY);
    let is_pairing = matches!(info.step, abi::PAIRING_BEGUN..=abi::PAIRING_UNPROVEN);
    match what {
        abi::PAIR => {
            if state.is_none() {
                return Err(Error::NoSuchDevice);
            }
            if is_known {
                return Err(Error::AlreadyExists);
            }
            if is_pairing {
                return Err(Error::Busy);
            }
            // From here on the program sees this one and not how the one before has ended.
            info.pairing = address;
            (info.step, info.why, info.number) = (abi::PAIRING_BEGUN, abi::WHY_NOTHING, 0);
        }
        abi::CONFIRM | abi::REFUSE => {
            if !is_pairing || info.pairing != address {
                return Err(Error::NotFound);
            }
            (info.step, info.number) = (abi::PAIRING_BEGUN, 0);
        }
        abi::CONNECT | abi::DISCONNECT | abi::FORGET => {
            let Some(record) = record.filter(|_| is_known) else {
                return Err(Error::NoSuchDevice);
            };
            if what == abi::CONNECT && record.state == abi::DEVICE_AWAY {
                (record.state, record.why) = (abi::DEVICE_CONNECTING, abi::WHY_NOTHING);
            }
        }
        _ => {}
    }
    if orders.len() >= MOST_ORDERS || orders.try_reserve(1).is_err() {
        return Err(Error::Busy);
    }
    orders.push((what, device));
    drop(desk);
    SIGNAL.raise();
    Ok(())
}

/// How many wishes can wait. The task takes them within a moment.
const MOST_ORDERS: usize = 32;

/// An adapter, and why it is not used.
struct Owned {
    adapter: Adapter,
    /// [`abi::ADAPTER_NEEDS_FILE`] or one of those after it, if it has turned out that it cannot be used.
    verdict: Option<u8>,
}

/// What the task has.
struct Keeper {
    adapters: Vec<Owned>,
    /// The one that is used.
    used: Option<Used>,
    /// Room for what an adapter says.
    letters: Vec<u8>,
    /// Bluetooth was off the last time the setting was looked at.
    was_off: bool,
}

/// An adapter that is used, and everything about it.
struct Used {
    adapter: Adapter,
    host: Host,
    /// Its address, once it has started for the first time.
    address: Option<Address>,
    /// How it stands: [`abi::ADAPTER_STARTING`] or [`abi::ADAPTER_ON`].
    state: u8,
    /// Until when devices are looked for.
    scan_until: Option<u64>,
    /// The device that is called because somebody wants it.
    called: Option<Address>,
    /// The device that is being paired, or was the last to be, and how that stands.
    pairing: Option<Address>,
    step: u8,
    why: u8,
    number: u32,
    /// Why a paired device was not used the last time.
    whys: BTreeMap<Address, u8>,
    /// A command could not be given to it. That is said once.
    has_failed: bool,
}

/// The task.
fn run() {
    let Some(letters) = Adapter::room() else {
        log_warn!("Bluetooth — there is no memory for it; not used");
        // The next adapter begins it again.
        *TASK.lock() = None;
        return;
    };
    let mut keeper = Keeper { adapters: Vec::new(), used: None, letters, was_off: false };
    while !STOPPING.load(Ordering::Acquire) {
        let found = core::mem::take(&mut *FOUND.lock());
        keeper.adapters.extend(found.into_iter().map(|adapter| Owned { adapter, verdict: None }));
        keeper.look();
        SIGNAL.wait(if keeper.is_at_work() { TICK_MS } else { REST_MS });
    }
    if let Some(used) = keeper.used.take() {
        used.stop(&mut keeper.letters, true);
    }
}

impl Keeper {
    /// Whether something is under way that has a time to be over.
    fn is_at_work(&self) -> bool {
        let is_idle = |used: &Used| {
            let is_pairing = matches!(used.step, abi::PAIRING_BEGUN..=abi::PAIRING_UNPROVEN);
            let is_quiet = !is_pairing && used.scan_until.is_none() && !used.host.is_connecting();
            used.state == abi::ADAPTER_ON && is_quiet && used.called.is_none()
        };
        self.used.as_ref().is_some_and(|used| !is_idle(used))
    }

    /// Does what there is to do.
    fn look(&mut self) {
        self.adapters.retain(|owned| !owned.adapter.is_gone());
        let is_on = settings::get().bluetooth;
        if let Some(used) = self.used.take_if(|used| !is_on || used.adapter.is_gone()) {
            if used.adapter.is_gone() {
                used.let_go("the adapter is gone");
            } else {
                let adapter = used.stop(&mut self.letters, false);
                self.adapters.insert(0, Owned { adapter, verdict: None });
            }
        }
        if is_on && core::mem::take(&mut self.was_off) {
            // Whoever switches it on again wants it to be tried again.
            self.adapters.iter_mut().for_each(|owned| owned.verdict = None);
        }
        self.was_off |= !is_on;
        if is_on
            && self.used.is_none()
            && let Some(index) = self.adapters.iter().position(|owned| owned.verdict.is_none())
        {
            self.used = Some(Used::new(self.adapters.remove(index).adapter));
        }
        if let Some(verdict) = self.used.as_mut().and_then(|used| used.go_on(&mut self.letters))
            && let Some(used) = self.used.take()
        {
            let adapter = used.let_go("the adapter has failed");
            log_not_used(&adapter, &verdict);
            self.adapters.push(Owned { adapter, verdict: Some(verdict.state()) });
            // The next one, if there is one.
            SIGNAL.raise();
        }
        self.tell(is_on);
    }

    /// Notes how it stands, for the programs that ask.
    fn tell(&self, is_on: bool) {
        let mut info = BluetoothInfo::empty();
        let mut devices = Vec::new();
        match (&self.used, self.adapters.first()) {
            (Some(used), _) => (info, devices) = used.in_records(),
            (None, Some(owned)) => {
                info.state = if is_on { owned.verdict.unwrap_or(abi::ADAPTER_STARTING) } else { abi::ADAPTER_OFF };
                info.set_texts(&owned.adapter.place, &owned.adapter.name);
            }
            (None, None) => {}
        }
        let mut desk = DESK.lock();
        if self.used.is_none() {
            // Nobody is there to carry it out.
            desk.orders.clear();
        }
        // What was asked for meanwhile holds until the task has got it.
        if desk.orders.is_empty() {
            (desk.info, desk.devices) = (info, devices);
        }
    }
}

/// Why an adapter is not used.
enum Verdict {
    NeedsFile(Option<u16>),
    Trouble(Trouble),
}

impl Verdict {
    fn state(&self) -> u8 {
        match self {
            Verdict::NeedsFile(_) => abi::ADAPTER_NEEDS_FILE,
            Verdict::Trouble(Trouble::NotClassic) => abi::ADAPTER_LOW_ENERGY,
            Verdict::Trouble(_) => abi::ADAPTER_FAILED,
        }
    }
}

fn log_not_used(adapter: &Adapter, verdict: &Verdict) {
    let (place, label) = (&adapter.place, &adapter.label);
    match verdict {
        Verdict::NeedsFile(maker) => log_info!(
            "Bluetooth adapter on port {place} ({label}) needs a file of its maker{} to work, which DuffOS does not have; not used",
            maker.and_then(maker_name).map(|name| format!(", {name},")).unwrap_or_default()
        ),
        Verdict::Trouble(trouble @ Trouble::NotClassic) => {
            log_info!("Bluetooth adapter on port {place} ({label}) is not used: {trouble}");
        }
        Verdict::Trouble(trouble) => log_warn!("Bluetooth adapter on port {place} ({label}) — {trouble}; not used"),
    }
}

/// A device in a line of the log: `keyboard K480 (34:88:5D:00:00:01)`.
struct Named<'a> {
    kind: Kind,
    name: Option<&'a str>,
    address: Address,
}

impl fmt::Display for Named<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.kind {
            Kind::Keyboard => "keyboard",
            Kind::Mouse => "mouse",
            Kind::KeyboardAndMouse => "keyboard and mouse",
            Kind::OtherInput => "input device",
            Kind::Other => "device",
        })?;
        match self.name {
            Some(name) => write!(f, " {name} ({})", self.address),
            None => write!(f, " {}", self.address),
        }
    }
}

fn why_number(why: Why) -> u8 {
    match why {
        Why::NoAnswer => abi::WHY_NO_ANSWER,
        Why::Lost => abi::WHY_LOST,
        Why::Ended => abi::WHY_ENDED,
        Why::Declined => abi::WHY_DECLINED,
        Why::WrongCode => abi::WHY_WRONG_CODE,
        Why::ForgotUs => abi::WHY_FORGOT_US,
        Why::Impostor => abi::WHY_IMPOSTOR,
        Why::NotEncrypted => abi::WHY_NOT_ENCRYPTED,
        Why::NoInputDevice => abi::WHY_NO_INPUT_DEVICE,
        Why::NotUsable => abi::WHY_NOT_USABLE,
        Why::ByUser => abi::WHY_BY_USER,
        Why::AdapterOff => abi::WHY_ADAPTER_OFF,
        Why::Busy => abi::WHY_BUSY,
        Why::AlreadyPaired => abi::WHY_PAIRED_ALREADY,
        Why::TooMany => abi::WHY_TOO_MANY,
        Why::LowEnergy => abi::WHY_LOW_ENERGY,
        Why::Other(_) => abi::WHY_OTHER,
    }
}

fn kind_number(class: Class) -> u8 {
    match class.kind() {
        Kind::Keyboard => abi::KIND_KEYBOARD,
        Kind::Mouse => abi::KIND_MOUSE,
        Kind::KeyboardAndMouse => abi::KIND_BOTH,
        Kind::OtherInput => abi::KIND_INPUT,
        Kind::Other => abi::KIND_OTHER,
    }
}

impl Used {
    /// Begins to use an adapter.
    fn new(adapter: Adapter) -> Self {
        let name = registry::read(COMPUTER_NAME).ok().flatten().and_then(|value| value.as_text().map(String::from));
        let mut host = Host::new(name.as_deref().unwrap_or(DEFAULT_COMPUTER_NAME));
        host.order(Order::On, time::uptime_ms());
        Self {
            adapter,
            host,
            address: None,
            state: abi::ADAPTER_STARTING,
            scan_until: None,
            called: None,
            pairing: None,
            step: abi::PAIRING_NONE,
            why: abi::WHY_NOTHING,
            number: 0,
            whys: BTreeMap::new(),
            has_failed: false,
        }
    }

    fn order(&mut self, order: Order) {
        self.host.order(order, time::uptime_ms());
    }

    /// Hands on what the adapter has said and what the user wants, and has everything done that comes
    /// of it. Returns why the adapter cannot be used, if that has turned out.
    fn go_on(&mut self, letters: &mut Vec<u8>) -> Option<Verdict> {
        self.listen(letters);
        for (what, address) in core::mem::take(&mut DESK.lock().orders) {
            self.carry_out(what, address);
        }
        if self.scan_until.is_some_and(|until| until <= time::uptime_ms()) {
            self.scan_until = None;
            self.order(Order::Stop);
        }
        self.host.tick(time::uptime_ms());
        self.hand_out()
    }

    fn listen(&mut self, letters: &mut Vec<u8>) {
        let (host, now) = (&mut self.host, time::uptime_ms());
        let has_lost = self.adapter.take(letters, |said| match said {
            Said::Event(bytes) => host.event(bytes, now),
            Said::Data(bytes) => host.data(bytes, now),
        });
        if has_lost {
            host.missed(now);
        }
    }

    /// Does what a program wants. It was looked at in [`ask`] whether that can be.
    fn carry_out(&mut self, what: u64, address: Address) {
        match what {
            abi::SCAN => {
                self.scan_until = Some(time::uptime_ms() + abi::SCAN_MS);
                self.order(Order::Scan);
            }
            abi::STOP_SCAN => {
                self.scan_until = None;
                self.order(Order::Stop);
            }
            abi::PAIR => {
                self.pairing = Some(address);
                (self.step, self.why, self.number) = (abi::PAIRING_BEGUN, abi::WHY_NOTHING, 0);
                self.order(Order::Pair { address, chance: random::u64() as u32 });
            }
            abi::CONFIRM => {
                (self.step, self.number) = (abi::PAIRING_BEGUN, 0);
                self.order(Order::Confirm(address));
            }
            abi::REFUSE => {
                (self.step, self.number) = (abi::PAIRING_BEGUN, 0);
                self.order(Order::Refuse(address));
            }
            abi::CONNECT => {
                self.called = Some(address);
                self.whys.remove(&address);
                self.order(Order::Connect(address));
            }
            abi::DISCONNECT => {
                self.whys.remove(&address);
                self.order(Order::Disconnect(address));
            }
            _ => self.forget(address),
        }
    }

    /// Carries out what the crate wants, until it wants nothing more.
    fn hand_out(&mut self) -> Option<Verdict> {
        loop {
            while let Some(news) = self.host.next_news() {
                if let Some(verdict) = self.on_news(news) {
                    return Some(verdict);
                }
            }
            // Not a word about what it is told, whatever comes of it: one of the commands has a key in it.
            let (result, mut bytes) = match self.host.next_out()? {
                Out::Command(bytes) => (self.adapter.command(&bytes), bytes),
                Out::Data(bytes) => (self.adapter.data(&bytes), bytes),
            };
            bytes.zeroize();
            if let Err(error) = result
                && !core::mem::replace(&mut self.has_failed, true)
                && !self.adapter.is_gone()
            {
                log_warn!("Bluetooth adapter on port {} — it does not take what it is told: {error}", self.adapter.place);
            }
        }
    }

    /// What is known about a device, for the log.
    fn named(&self, address: Address) -> Named<'_> {
        let bond = self.host.bonds().find(|bond| bond.address == address).map(|bond| (bond.class, bond.name.as_deref()));
        let seen = || self.host.neighbours().find(|seen| seen.address == address).map(|seen| (seen.class, seen.name.as_deref()));
        let (class, name) = bond.or_else(seen).unwrap_or_default();
        Named { kind: class.kind(), name, address }
    }

    fn on_news(&mut self, news: News) -> Option<Verdict> {
        match news {
            News::Ready(ready) => {
                self.state = abi::ADAPTER_ON;
                self.has_failed = false;
                log_ok!(
                    "Started Bluetooth adapter on port {} (Bluetooth {}, address {})",
                    self.adapter.place,
                    ready.version,
                    ready.address
                );
                if self.address.replace(ready.address) != Some(ready.address) {
                    self.remember(ready.address);
                }
            }
            News::NeedsFirmware { maker } => return Some(Verdict::NeedsFile(maker)),
            News::Failed(trouble) => return Some(Verdict::Trouble(trouble)),
            News::Stopped => self.state = abi::ADAPTER_OFF,
            News::Seen(_) => {}
            News::Confirm { address, number } => self.ask_about(address, abi::PAIRING_COMPARE, number),
            News::Type { address, digits } => {
                self.ask_about(address, abi::PAIRING_TYPE, digits.parse().unwrap_or(0));
                // As good as the key of an old device while it is being paired.
                digits.into_bytes().zeroize();
            }
            News::Unproven(address) => self.ask_about(address, abi::PAIRING_UNPROVEN, 0),
            News::Paired(bond) => self.on_paired(&bond),
            News::NotPaired { address, why } => {
                if self.pairing == Some(address) {
                    (self.step, self.why, self.number) = (abi::PAIRING_FAILED, why_number(why), 0);
                }
                log_info!("Bluetooth {} was not paired: {why}", self.named(address));
            }
            News::Connected { address, roles, .. } => {
                self.called.take_if(|called| *called == address);
                self.whys.remove(&address);
                log_ok!("Connected Bluetooth {}", self.named(address));
                let lights = paired::add(number_of(address), roles);
                self.send(address, lights);
            }
            News::Report { address, mut bytes } => {
                let lights = paired::report(number_of(address), &bytes);
                bytes.zeroize();
                self.send(address, lights);
            }
            News::Lost { address, why } => {
                paired::remove(number_of(address));
                // Whoever ends it wanted that, or his battery to last: it is no trouble to tell of.
                if !matches!(why, Why::ByUser | Why::Ended) {
                    self.whys.insert(address, why_number(why));
                }
                match why {
                    // Somebody may be at work here.
                    Why::NotEncrypted | Why::Impostor => {
                        log_warn!("Bluetooth {} — {why}; not connected any more", self.named(address));
                    }
                    _ => log_info!("Bluetooth {} is not connected any more: {why}", self.named(address)),
                }
            }
            News::NotUsed { address, why } => {
                self.called.take_if(|called| *called == address);
                self.whys.insert(address, why_number(why));
                match why {
                    Why::NoAnswer | Why::ByUser => log_info!("Bluetooth {} cannot be connected: {why}", self.named(address)),
                    _ => log_warn!("Bluetooth {} — {why}; not used", self.named(address)),
                }
            }
            News::Forgotten(address) => {
                log_info!("Bluetooth {} has ended the pairing for good", self.named(address));
                self.throw_away(address);
            }
        }
        None
    }

    fn ask_about(&mut self, address: Address, step: u8, number: u32) {
        self.pairing = Some(address);
        (self.step, self.why, self.number) = (step, abi::WHY_NOTHING, number);
    }

    /// Sends a keyboard the state of its lights, if there is something to be sent.
    fn send(&mut self, address: Address, report: Option<Vec<u8>>) {
        if let Some(report) = report {
            self.order(Order::Send { address, report });
        }
    }

    /// Where the key of a device is in the registry.
    fn key_of(&self, address: Address) -> Option<String> {
        Some(format!("{BONDS}/{:012X}/{:012X}", number_of(self.address?), number_of(address)))
    }

    /// Tells the crate which devices were paired with this adapter.
    fn remember(&mut self, adapter: Address) {
        let folder = format!("{BONDS}/{:012X}", number_of(adapter));
        let mut damaged = 0;
        for mut entry in registry::list(&folder).unwrap_or_default() {
            let bond = match &entry.value {
                Value::List(lines) => Bond::from_lines(lines.iter().map(String::as_str)),
                _ => None,
            };
            entry.value.wipe();
            match bond.filter(|bond| self.key_of(bond.address).as_deref() == Some(entry.key.as_str())) {
                Some(bond) => self.order(Order::Know(bond)),
                None => damaged += 1,
            }
        }
        if damaged > 0 {
            let whose = if damaged == 1 { "a paired device" } else { "some paired devices" };
            log_warn!("Bluetooth — what the registry has about {whose} is damaged; pair again what does not connect");
        }
    }

    /// Keeps the key of a device.
    fn on_paired(&mut self, bond: &Bond) {
        let is_new = self.pairing == Some(bond.address) && matches!(self.step, abi::PAIRING_BEGUN..=abi::PAIRING_UNPROVEN);
        if is_new {
            (self.step, self.why, self.number) = (abi::PAIRING_DONE, abi::WHY_NOTHING, 0);
            log_ok!("Paired Bluetooth {}", self.named(bond.address));
        }
        // The user can have removed it, or the device itself, since that was said. Its key must not
        // come back then.
        let is_known = self.host.bonds().any(|known| known.address == bond.address);
        let Some(key) = self.key_of(bond.address).filter(|_| is_known) else {
            return;
        };
        let lines = bond.to_lines();
        let bytes_of = |value: &Value| match value {
            Value::List(lines) => lines.iter().map(String::len).sum(),
            _ => 0,
        };
        let mut others = registry::list(BONDS).unwrap_or_default();
        let taken: usize = others.iter().filter(|entry| entry.key != key).map(|entry| bytes_of(&entry.value)).sum();
        others.iter_mut().for_each(|entry| entry.value.wipe());
        let mut value = Value::List(lines);
        if taken + bytes_of(&value) > MAX_BOND_BYTES {
            value.wipe();
            log_warn!("Bluetooth — there is no room left for the key of {}; it is paired until the shutdown", self.named(bond.address));
            return;
        }
        // The registry says itself if it cannot be written to the disk.
        if let Err(error) = registry::write(&key, value) {
            log_warn!("Bluetooth — the key of {} cannot be kept: {error}", self.named(bond.address));
        }
    }

    /// Ends the pairing of a device because the user wants it.
    fn forget(&mut self, address: Address) {
        log_ok!("Removed Bluetooth {}", self.named(address));
        self.order(Order::Forget(address));
        self.throw_away(address);
    }

    /// Keeps nothing about a device any more.
    fn throw_away(&mut self, address: Address) {
        paired::remove(number_of(address));
        self.called.take_if(|called| *called == address);
        self.whys.remove(&address);
        if let Some(key) = self.key_of(address)
            && let Err(error) = registry::remove(&key)
        {
            log_warn!("Bluetooth — the key of a removed device cannot be deleted: {error}");
        }
    }

    /// Switches the adapter off and returns it. `is_shutdown`: it is said in the log as part of that.
    fn stop(mut self, letters: &mut Vec<u8>, is_shutdown: bool) -> Adapter {
        let connected = self.host.bonds().filter(|bond| self.host.is_connected(bond.address)).count();
        self.order(Order::Off);
        let end = time::uptime_ms() + STOP_MS;
        while self.hand_out().is_none() && self.state != abi::ADAPTER_OFF && !self.adapter.is_gone() && time::uptime_ms() < end {
            SIGNAL.wait(TICK_MS);
            self.listen(letters);
            self.host.tick(time::uptime_ms());
        }
        let devices = match connected {
            0 => String::from("no device was connected"),
            1 => String::from("1 device was connected"),
            _ => format!("{connected} devices were connected"),
        };
        match (self.state, is_shutdown) {
            (abi::ADAPTER_OFF, true) => log_ok!("Stopped Bluetooth ({devices})"),
            (abi::ADAPTER_OFF, false) => log_ok!("Switched off Bluetooth ({devices})"),
            _ => log_warn!("Bluetooth — the adapter on port {} did not switch itself off", self.adapter.place),
        }
        self.let_go("Bluetooth is off")
    }

    /// Uses the adapter no more, and lets go of what is held down on the devices behind it.
    fn let_go(self, why: &str) -> Adapter {
        for bond in self.host.bonds().filter(|bond| self.host.is_connected(bond.address)) {
            log_info!("Bluetooth {} is not connected any more: {why}", self.named(bond.address));
        }
        for bond in self.host.bonds() {
            paired::remove(number_of(bond.address));
        }
        self.adapter
    }

    /// How it stands, for the programs.
    fn in_records(&self) -> (BluetoothInfo, Vec<BluetoothRecord>) {
        let mut info = BluetoothInfo {
            adapter: self.address.map_or(0, number_of),
            pairing: self.pairing.map_or(0, number_of),
            number: self.number,
            state: self.state,
            is_scanning: self.scan_until.is_some().into(),
            step: self.step,
            why: self.why,
            ..BluetoothInfo::empty()
        };
        info.set_texts(&self.adapter.place, &self.adapter.name);

        let record = |address, class, name: Option<&str>, state, why, strength: Option<i8>| {
            let mut record = BluetoothRecord {
                address: number_of(address),
                kind: kind_number(class),
                state,
                why,
                strength: strength.unwrap_or(0) as u8,
                ..BluetoothRecord::empty()
            };
            record.set_name(name.unwrap_or_default());
            record
        };
        let strength_of = |address| self.host.neighbours().find(|seen| seen.address == address).and_then(|seen| seen.strength);
        let paired = self.host.bonds().map(|bond| {
            let address = bond.address;
            let state = if self.host.is_connected(address) {
                abi::DEVICE_CONNECTED
            } else if self.called == Some(address) {
                abi::DEVICE_CONNECTING
            } else {
                abi::DEVICE_AWAY
            };
            let why = self.whys.get(&address).copied().unwrap_or(abi::WHY_NOTHING);
            record(address, bond.class, bond.name.as_deref(), state, why, strength_of(address))
        });
        let is_paired = |address| self.host.bonds().any(|bond| bond.address == address);
        let nearby = self.host.neighbours().filter(|seen| !is_paired(seen.address)).map(|seen| {
            let state = if seen.is_low_energy { abi::DEVICE_LOW_ENERGY } else { abi::DEVICE_NEARBY };
            record(seen.address, seen.class, seen.name.as_deref(), state, abi::WHY_NOTHING, seen.strength)
        });
        (info, paired.chain(nearby).collect())
    }
}
