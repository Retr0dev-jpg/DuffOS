//! The network: one adapter, the stack on top of it, and the task that
//! keeps both going.
//!
//! * [`adapter`] finds the adapter and says what the stack needs of one,
//! * [`rings`] hands frames between an adapter and its driver,
//! * [`interrupt`] has the adapter say when one has come in,
//! * `port` hands frames between the adapter and the stack,
//! * `address` gets the computer its address (DHCP, or set by hand) and
//!   follows the cable,
//! * [`six`] gets it those of IPv6,
//! * `names` asks the name servers,
//! * [`clock`] sets the clock from a time server,
//! * [`firewall`] keeps what comes of the rules about who may go where,
//! * [`whereabouts`] knows which network it is in, and whether that is one at home,
//! * [`zone`] knows the zone it stands in, and when the clocks change there,
//! * [`sockets`] is the network of the programs.
//!
//! The stack is the crate `smoltcp`. It is driven from one place: the task
//! `network`, which holds the lock on everything here while it lets the
//! stack look at what came in and send what is due. A system call takes
//! the same lock to put bytes into a socket or take them out, wakes the
//! task, and waits for it.
//!
//! **What wakes the task.** An adapter that can interrupts when a frame has
//! come in ([`adapter::Adapter::interrupts`]). For one that cannot (see its
//! driver for why) the timer, a hundred times a second, looks at one byte of
//! memory: the place where the adapter marks the next frame as received.
//! If it is marked, the task is woken. The task also wakes by itself when
//! the stack has something due, and a few times a second to look at the
//! cable. After it has sent or received something it stays awake for a
//! moment, so that an answer that comes at once is taken at once.
//!
//! What the rest of the kernel asks goes through [`info`], which reads a
//! copy that the task leaves after every look: nobody waits for the lock
//! to learn whether there is a network.

pub mod adapter;
pub mod address;
pub mod clock;
pub mod firewall;
pub mod interrupt;
pub mod names;
mod port;
pub mod rings;
pub mod six;
pub mod sockets;
pub mod whereabouts;
pub mod zone;

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering};

use duffos_guard::firewall::Mode;
use duffos_net::status::Clock as ClockStatus;
use duffos_net::time::Zone;
use duffos_net::{Counters, IpAddress, Ipv4, Link, Mac, Source, State, Status, Unused};
use duffos_registry::network::{Address, Network};
use smoltcp::iface::{Config, Interface, SocketHandle, SocketSet};
use smoltcp::socket::{dhcpv4, dns};
use smoltcp::time::Instant;
use smoltcp::wire::{EthernetAddress, HardwareAddress};

use self::adapter::{ADAPTER_BYTES, NotUsed, Peek, Place};
use self::port::Port;
use crate::boot;
use crate::gui::desktop::guard;
use crate::irq;
use crate::klog::{log_fail, log_info, log_ok, log_warn};
use crate::random;
use crate::rights::entrance::Door;
use crate::room::{self, NoMemory};
use crate::sync::{Mutex, SpinLock, WaitList};
use crate::task::{self, Level, TaskId};
use crate::time;
use crate::util::FixedString;

use self::firewall::{Attempt, Program};
use self::six::{Secret, Subnets};
use self::whereabouts::{Said, Whereabouts};

/// The version of `smoltcp`, for the log. `kernel/Cargo.toml` pins it.
const STACK: &str = "smoltcp 0.14.0";
/// How often the cable is looked at, in milliseconds.
const LINK_CHECK_MS: u64 = 250;
/// The longest the task sleeps, in milliseconds.
const MAX_SLEEP_MS: u64 = 250;
/// How long the settings have to stay as they are before they are read
/// again. An address by hand is four values, written one after the other:
/// they are taken together, not each with the old ones of the others.
const SETTLE_MS: u64 = 150;
/// How long the task stays awake after a frame was sent or taken, in
/// microseconds.
const LINGER_US: u64 = 2000;
/// How long the start of the system waits for the cable, for an address
/// and for the time, so that the boot log can say how it went.
const LINK_WAIT_MS: u64 = 3000;
const ADDRESS_WAIT_MS: u64 = 5000;
const TIME_WAIT_MS: u64 = 2000;
/// How long the shutdown waits for the task to end.
const STOP_WAIT_MS: u64 = 2000;
/// How often the firewall is told who was kept from coming in: somebody can knock ten thousand times a second.
const KNOCKS_MS: u64 = 250;
/// How many name queries can be under way at once.
const NAME_QUERIES: usize = 6;

/// The address the computer has, and what came with it.
#[derive(Clone)]
struct Lease {
    address: Ipv4,
    prefix: u8,
    gateway: Option<Ipv4>,
    dns: Vec<Ipv4>,
    source: Source,
    /// The DHCP server that gave it.
    server: Option<Ipv4>,
    /// How long it was given for, in seconds; zero for one set by hand.
    seconds: u32,
    /// When it was given or last renewed, in milliseconds since the start.
    since_ms: u64,
    /// The time servers the DHCP server named.
    time_servers: Vec<Ipv4>,
}

/// Everything about the network. One lock holds it.
struct Net {
    port: Port,
    iface: Interface,
    sockets: SocketSet<'static>,
    dns: SocketHandle,
    /// How many name servers that one asks.
    servers: usize,
    /// What the addresses of IPv6 are made from.
    secret: Secret,
    /// The DHCP client, while it is at work.
    dhcp: Option<SocketHandle>,
    /// The DHCP client, while it is not: the address is set by hand, or
    /// was given back.
    parked_dhcp: Option<dhcpv4::Socket<'static>>,
    settings: Network,
    /// Whether the settings have been read at all.
    settled: bool,
    lease: Option<Lease>,
    link: Link,
    link_checked_ms: u64,
    /// What went over the cable, as of the last look at the link.
    counters: Counters,
    /// The cable was in at some time since the start.
    link_seen: bool,
    /// Since when a DHCP server is being asked without an answer.
    asking_since_ms: Option<u64>,
    told_no_answer: bool,
    /// Until when an address is kept that the user asked to renew.
    renew_by_hand_ms: Option<u64>,
    /// The address was given back; nobody is asked until told to.
    released: bool,
    /// How often a DHCP server has given or renewed the address.
    grants: u64,
    told_unusable: String,
    /// The computer has an adapter for Wi-Fi as well, which nobody drives.
    wifi_unused: bool,
    /// The firewall blocks everything: it is as if the cable was out. And it was so when the cable was last found out.
    is_blocked: bool,
    was_blocked: bool,
    time: clock::Sync,
    table: sockets::Table,
    names: Vec<names::Kept>,
    whereabouts: Whereabouts,
    /// When the firewall was told last who was kept out.
    knocks_told_ms: u64,
}

/// How the clock stands with the network, as [`Snapshot`] carries it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ClockNow {
    Off,
    Waiting,
    /// No server could be asked, or none answered; it is tried again later.
    Failed,
    Set {
        server: Ipv4,
        at_ms: u64,
        zone: Zone,
    },
}

/// The state of the network at one moment, as [`info`] hands it out.
#[derive(Clone, Copy)]
pub struct Snapshot {
    pub state: State,
    pub source: Source,
    pub adapter: FixedString<ADAPTER_BYTES>,
    pub place: Option<Place>,
    pub mac: Mac,
    pub link: Link,
    pub address: Option<Ipv4>,
    pub prefix: u8,
    pub gateway: Option<Ipv4>,
    pub dns: [Ipv4; 3],
    pub dns_count: usize,
    pub dhcp_server: Option<Ipv4>,
    pub subnets: Subnets,
    /// A router hands on what is sent to addresses of sixteen bytes.
    pub six_leads_out: bool,
    pub lease: u32,
    pub lease_since_ms: u64,
    pub counters: Counters,
    pub clock: ClockNow,
    pub name: FixedString<64>,
    /// The address is asked for from a DHCP server (it is not set by hand).
    pub automatic: bool,
    /// The address was given back and nobody is asked for one.
    pub released: bool,
    /// The computer has an adapter for Wi-Fi, which nobody drives.
    pub wifi_unused: bool,
    /// Why the adapter is not used that `adapter` and `place` are about.
    pub unused: Option<Unused>,
    /// Nobody has looked for an adapter, because the system is in safe mode.
    pub safe_mode: bool,
    /// The firewall blocks everything.
    pub blocked: bool,
}

impl Snapshot {
    const NONE: Snapshot = Snapshot {
        state: State::NoAdapter,
        source: Source::Nobody,
        adapter: FixedString::new(),
        place: None,
        mac: Mac([0; 6]),
        link: Link {
            up: false,
            speed: 0,
            full_duplex: false,
        },
        address: None,
        prefix: 0,
        gateway: None,
        dns: [Ipv4::UNSPECIFIED; 3],
        dns_count: 0,
        dhcp_server: None,
        subnets: Subnets::NONE,
        six_leads_out: false,
        lease: 0,
        lease_since_ms: 0,
        counters: Counters {
            sent_frames: 0,
            sent_bytes: 0,
            received_frames: 0,
            received_bytes: 0,
            dropped: 0,
        },
        clock: ClockNow::Off,
        name: FixedString::new(),
        automatic: true,
        released: false,
        wifi_unused: false,
        unused: None,
        safe_mode: false,
        blocked: false,
    };

    /// Of a computer that has an adapter which is not used.
    fn without(adapter: NotUsed) -> Self {
        Self { adapter: adapter.name, place: Some(adapter.place), unused: Some(adapter.why), ..Self::NONE }
    }

    /// Whether there is a way to an address. Where nobody knows it yet, because it is that of a name, one of either kind will do.
    pub fn leads_to(&self, address: Option<IpAddress>) -> bool {
        match address {
            None => self.state == State::Connected,
            Some(IpAddress::V4(_)) => self.link.up && self.address.is_some(),
            Some(IpAddress::V6(address)) => self.link.up && self.subnets.lead_to(address, self.six_leads_out),
        }
    }

    /// How much of the lease is left, in seconds.
    pub fn lease_left(&self) -> u32 {
        let passed = millis().saturating_sub(self.lease_since_ms) / 1000;
        (self.lease as u64).saturating_sub(passed) as u32
    }

    /// The same as a [`Status`], which has the words for it.
    pub fn status(&self) -> Status {
        use core::fmt::Write;
        let mut place = String::new();
        if let Some(at) = self.place {
            let _ = write!(place, "{at}");
        }
        Status {
            state: self.state,
            adapter: String::from(self.adapter.as_str()),
            place,
            mac: self.mac,
            link: self.link,
            source: self.source,
            address: self.address,
            prefix: self.prefix,
            gateway: self.gateway,
            dns: self.dns[..self.dns_count].to_vec(),
            dhcp_server: self.dhcp_server,
            lease: self.lease,
            lease_left: self.lease_left(),
            computer_name: String::from(self.name.as_str()),
            automatic: self.automatic,
            released: self.released,
            wifi_unused: self.wifi_unused,
            unused: self.unused,
            safe_mode: self.safe_mode,
            blocked: self.blocked,
            counters: self.counters,
            clock: match self.clock {
                ClockNow::Off => ClockStatus::Off,
                ClockNow::Waiting | ClockNow::Failed => ClockStatus::Waiting,
                ClockNow::Set { server, at_ms, zone } => ClockStatus::Set {
                    server,
                    seconds_ago: (millis().saturating_sub(at_ms) / 1000) as u32,
                    zone_minutes: zone.0,
                },
            },
        }
    }
}

static NET: Mutex<Option<Net>> = Mutex::new("network", None);
static SNAPSHOT: SpinLock<Snapshot> = SpinLock::new("network-state", Snapshot::NONE);
static TASK: SpinLock<Option<TaskId>> = SpinLock::new("network-task", None);
/// Where the timer sees that a frame waits; zero while there is no adapter.
static PEEK_ADDRESS: AtomicU64 = AtomicU64::new(0);
/// What it looks for there: `mask` and `wanted` of the [`Peek`], a byte
/// each. Written before the address, and the same for every frame of an
/// adapter, so that the timer never holds one against what belongs to the
/// other.
static PEEK_BITS: AtomicU16 = AtomicU16::new(0);
/// The settings of the network in the registry have changed.
static SETTINGS_CHANGED: AtomicBool = AtomicBool::new(false);
/// When they last did, in milliseconds since the network was started.
static SETTINGS_CHANGED_MS: AtomicU64 = AtomicU64::new(0);
static STOPPING: AtomicBool = AtomicBool::new(false);
/// Set once the start has written the line that says the network has
/// started. The task waits for it, so that its own first lines (the link,
/// then the address) come after that one: on a slow machine the task could
/// otherwise run between its own start and that line.
static ANNOUNCED: AtomicBool = AtomicBool::new(false);
/// What the time-stamp counter said when the network was started.
static BASE_TSC: AtomicU64 = AtomicU64::new(0);
/// The latest answer of [`micros`].
static LATEST_US: AtomicU64 = AtomicU64::new(0);
/// The tasks that wait for something to happen to a socket.
static WAITERS: WaitList = WaitList::new();

/// Microseconds since the network was started. The stack counts its time
/// with this; a tick of the timer would be a hundred times too coarse. It never
/// goes back, wherever the stack is asked next: the counters of two processors
/// are known to be together only as closely as a message goes from one to the
/// other.
pub fn micros() -> u64 {
    let hz = time::tsc_hz();
    if hz == 0 {
        return time::uptime_ms() * 1000;
    }
    let passed = time::stamp().saturating_sub(BASE_TSC.load(Ordering::Relaxed));
    let now = (passed as u128 * 1_000_000 / hz as u128) as u64;
    now.max(LATEST_US.fetch_max(now, Ordering::Relaxed))
}

/// Milliseconds since the network was started.
pub fn millis() -> u64 {
    micros() / 1000
}

fn instant(now_us: u64) -> Instant {
    Instant::from_micros(now_us as i64)
}

/// The state of the network. Never waits.
pub fn info() -> Snapshot {
    *SNAPSHOT.lock()
}

/// Whether the system has a network adapter that runs.
pub fn is_available() -> bool {
    PEEK_ADDRESS.load(Ordering::Relaxed) != 0
}

/// Called by the system tick, a hundred times a second, in interrupt
/// context: wakes the task if the adapter has taken a frame.
pub fn on_tick() {
    let address = PEEK_ADDRESS.load(Ordering::Acquire);
    if address == 0 || interrupt::arrives() {
        return;
    }
    // SAFETY: the address is a byte of a ring of the adapter, in memory
    // that is mapped where it lies and never given back while the address
    // is published. The adapter may write it at any time, so it is read as
    // device memory; nothing is concluded from it but "look now".
    let mark = unsafe { core::ptr::read_volatile(address as *const u8) };
    let [mask, wanted] = PEEK_BITS.load(Ordering::Relaxed).to_le_bytes();
    if mark & mask == wanted {
        kick();
    }
}

/// Whether [`on_tick`] has something to look at.
pub fn wants_the_tick() -> bool {
    is_available() && !interrupt::arrives()
}

/// Wakes the network's task: there is something to send, or to look at.
pub fn kick() {
    let task = *TASK.lock();
    if let Some(task) = task {
        task::wake(task);
    }
}

/// Wakes the network's task like [`kick`], for a program that has sent or received
/// something and most likely goes on with more of it. The program need not make room for
/// that: the task looks once it waits, or at the next tick.
fn kick_soon() {
    let task = *TASK.lock();
    if let Some(task) = task {
        task::wake_soon(task);
    }
}

/// Called by the registry service after a change to the system's branch.
pub fn settings_changed() {
    zone::settings_changed();
    if is_available() {
        SETTINGS_CHANGED_MS.store(millis(), Ordering::Relaxed);
        SETTINGS_CHANGED.store(true, Ordering::Relaxed);
        kick();
    }
}

/// Runs `f` with the network, if there is one.
fn with<T>(f: impl FnOnce(&mut Net) -> T) -> Option<T> {
    NET.lock().as_mut().map(f)
}

/// What one look of the task came to.
struct Turn {
    /// How long the task may sleep, in milliseconds.
    sleep_ms: u64,
    /// A frame was sent or taken.
    busy: bool,
    /// Something may have happened to a socket.
    changed: bool,
    /// Who was kept from coming to a program, and how often.
    kept_out: Vec<(Arc<Program>, Attempt, u32)>,
    /// To be written to the volume.
    secret: Option<Secret>,
}

impl Net {
    fn new(adapter: alloc::boxed::Box<dyn adapter::Adapter>, wifi_unused: bool) -> Net {
        let mac = adapter.mac();
        let mut port = Port::new(adapter);
        let mut config = Config::new(HardwareAddress::Ethernet(EthernetAddress(mac.0)));
        // Port numbers and the numbers of DHCP exchanges are drawn from
        // this: different on every machine and at every start.
        random::add_from_machine(&mac.0);
        config.random_seed = random::u64();
        let iface = Interface::new(config, &mut port, instant(micros()));
        // Room for all there can be, so that the list need not grow.
        let mut sockets = SocketSet::new(room::list(sockets::MOST_SOCKETS + sockets::OWN_SOCKETS).unwrap_or_default());
        let queries: Vec<Option<dns::DnsQuery>> = (0..NAME_QUERIES).map(|_| None).collect();
        let dns = sockets.add(dns::Socket::new(&[], queries));
        Net {
            port,
            iface,
            sockets,
            dns,
            servers: 0,
            secret: Secret::read(),
            dhcp: None,
            parked_dhcp: None,
            settings: Network::default(),
            settled: false,
            lease: None,
            link: Link::default(),
            link_checked_ms: 0,
            counters: Counters::default(),
            link_seen: false,
            asking_since_ms: None,
            told_no_answer: false,
            renew_by_hand_ms: None,
            released: false,
            grants: 0,
            told_unusable: String::new(),
            wifi_unused,
            is_blocked: firewall::mode() == Mode::Blocked,
            was_blocked: false,
            time: clock::Sync::new(),
            table: sockets::Table::new(),
            names: Vec::new(),
            whereabouts: Whereabouts::default(),
            knocks_told_ms: 0,
        }
    }

    fn state(&self) -> State {
        if !self.link.up {
            State::NoCable
        } else if self.lease.is_none() && !self.six_leads_out().0 {
            State::NoAddress
        } else {
            State::Connected
        }
    }

    /// One look: what has come in, what is due, what has changed.
    fn turn(&mut self) -> Turn {
        let now_us = micros();
        let now_ms = now_us / 1000;
        // Changed settings are read once they have stood for a moment.
        let unsettled = SETTINGS_CHANGED.load(Ordering::Relaxed);
        let settle_in = (SETTINGS_CHANGED_MS.load(Ordering::Relaxed) + SETTLE_MS).saturating_sub(now_ms);
        if (unsettled && settle_in == 0) || !self.settled {
            SETTINGS_CHANGED.store(false, Ordering::Relaxed);
            self.read_settings(now_ms);
        }
        if now_ms.saturating_sub(self.link_checked_ms) >= LINK_CHECK_MS || !self.link_seen && !self.link.up {
            self.check_link(now_ms);
        }
        self.port.begin(now_us);
        // Before anything is sent or taken: the judge of the frames goes by these.
        let is_elsewhere = self.find_out_where(now_ms);
        self.tell_ports();
        let result = self.iface.poll(instant(now_us), &mut self.port, &mut self.sockets);
        self.dhcp_events(now_ms);
        self.address_upkeep(now_ms);
        let (secret, has_six_changed) = self.six_turn(now_ms);
        self.clock_turn(now_ms);
        self.table_upkeep(now_ms);
        self.names_upkeep(now_ms);
        self.publish();
        let has_changed = self.sockets_changed();
        let due = self.iface.poll_delay(instant(now_us), &self.sockets);
        let is_time_to_tell = now_ms.saturating_sub(self.knocks_told_ms) >= KNOCKS_MS;
        let kept_out = if is_time_to_tell { self.kept_out(now_ms) } else { Vec::new() };
        let sleep_ms = due
            .map_or(MAX_SLEEP_MS, |delay| delay.total_millis())
            .min(if unsettled && settle_in > 0 { settle_in } else { MAX_SLEEP_MS })
            .min(self.six_sleep(now_ms));
        Turn {
            kept_out,
            secret,
            // What the registry says about another network is read at once.
            sleep_ms: if is_elsewhere || has_six_changed { 0 } else { sleep_ms },
            busy: self.port.sent || self.port.received,
            changed: has_changed || result == smoltcp::iface::PollResult::SocketStateChanged || self.port.received,
        }
    }

    /// Leaves a copy of the state for [`info`], and tells the timer where
    /// the adapter marks the next frame.
    fn publish(&mut self) {
        let Peek { address, mask, wanted } = self.port.adapter.peek();
        PEEK_BITS.store(u16::from_le_bytes([mask, wanted]), Ordering::Relaxed);
        PEEK_ADDRESS.store(address, Ordering::Release);

        let mut name = FixedString::new();
        name.push_str(&self.settings.computer_name);
        let mut snapshot = Snapshot {
            state: self.state(),
            adapter: self.port.adapter.name().into(),
            place: Some(self.port.adapter.place()),
            mac: self.port.adapter.mac(),
            link: self.link,
            counters: self.counters,
            clock: self.time.now(self.settings.time_from_network),
            name,
            automatic: !matches!(self.settings.address, Address::Manual(_)),
            released: self.released,
            wifi_unused: self.wifi_unused,
            blocked: self.is_blocked,
            subnets: self.subnets(),
            six_leads_out: self.six_leads_out().0,
            ..Snapshot::NONE
        };
        if let Some(lease) = &self.lease {
            snapshot.source = lease.source;
            snapshot.address = Some(lease.address);
            snapshot.prefix = lease.prefix;
            snapshot.gateway = lease.gateway;
            snapshot.dns_count = lease.dns.len().min(snapshot.dns.len());
            snapshot.dns[..snapshot.dns_count].copy_from_slice(&lease.dns[..snapshot.dns_count]);
            snapshot.dhcp_server = lease.server;
            snapshot.lease = lease.seconds;
            snapshot.lease_since_ms = lease.since_ms;
        }
        let changed = {
            let mut current = SNAPSHOT.lock();
            // What the sign in the taskbar shows and says.
            let changed = current.state != snapshot.state
                || current.blocked != snapshot.blocked
                || current.address != snapshot.address
                || current.automatic != snapshot.automatic
                || current.released != snapshot.released;
            *current = snapshot;
            changed
        };
        if changed {
            crate::gui::desktop::signs_changed();
        }
    }
}

/// Judges again what the programs have open, because something has changed that the rules depend on. What is not allowed
/// any more ends.
fn look_again() {
    // Before everything that is judged: whatever changes from here on is another change.
    let change = firewall::changes();
    let is_blocked = firewall::mode() == Mode::Blocked;
    let Some(place) = with(|net| {
        if net.is_blocked != is_blocked {
            net.is_blocked = is_blocked;
            net.check_link(millis());
        }
        net.whereabouts.place
    }) else {
        return;
    };
    // Without the lock: whoever judges reads the registry, and that can be slow.
    let said = Said::about(place);
    let found = with(|net| {
        net.has_read(&said);
        Ok((net.judged()?, net.doors()?))
    });
    let (judged, doors) = match found {
        None => return,
        Some(Err(NoMemory)) => return firewall::look_later(),
        Some(Ok(found)) => found,
    };
    for line in judged.iter().filter(|line| !line.may_stay()) {
        if with(|net| net.cut(line)) == Some(true) {
            line.tell();
        }
    }
    for waits in &doors {
        let door = Door { open: waits.is_open_to(), change };
        with(|net| net.set_door(waits, door));
    }
    // Whoever is asked what kind of network this is may be asked about another one than it is by now.
    guard::ask_whether_it_is_over();
}

/// The task of the network.
fn run() {
    while !ANNOUNCED.load(Ordering::Acquire) && !STOPPING.load(Ordering::Relaxed) {
        task::wait_timeout(1);
    }
    let mut awake_until_us = 0;
    while !STOPPING.load(Ordering::Relaxed) {
        if firewall::is_to_look() {
            look_again();
        }
        let Some(turn) = with(Net::turn) else {
            break;
        };
        if turn.changed {
            WAITERS.wake_all();
        }
        firewall::kept_out(turn.kept_out);
        if let Some(secret) = turn.secret {
            secret.write();
        }
        let now_us = micros();
        if turn.busy {
            awake_until_us = now_us + LINGER_US;
        }
        if now_us < awake_until_us {
            // Stays awake: whoever was woken runs now, also those of a lower
            // level, and if nobody else can run, this returns at once and the
            // next look follows.
            task::yield_now();
        } else {
            task::wait_timeout(turn.sleep_ms.max(1));
        }
    }
}

/// Waits until `done` says so, `timeout_ms` at the longest.
fn wait_until(timeout_ms: u64, mut done: impl FnMut() -> bool) -> bool {
    let end = millis() + timeout_ms;
    loop {
        if done() {
            return true;
        }
        if millis() >= end {
            return false;
        }
        task::wait_timeout(20);
    }
}

/// Finds the adapter and starts the network. A computer without an
/// adapter that the system knows goes on without a network; the log says
/// so in one line.
pub fn start() {
    BASE_TSC.store(time::stamp(), Ordering::Relaxed);
    // The clock stands in a zone with and without a network.
    zone::settings_changed();
    if boot::safe_mode() {
        SNAPSHOT.lock().safe_mode = true;
        log_info!("Network: not started (safe mode)");
        return;
    }
    let found = adapter::probe();
    let Some(mut adapter) = found.adapter else {
        // Nothing else is ever said about the network of this computer.
        let snapshot = found.unused.map_or(Snapshot::NONE, Snapshot::without);
        *SNAPSHOT.lock() = Snapshot { wifi_unused: found.wifi_unused, ..snapshot };
        return;
    };
    let (receive, transmit) = adapter.rings();
    let mode = adapter.interrupts();
    let mut net = Net::new(adapter, found.wifi_unused);
    // The settings are read here, so that the line about the start can say
    // what was read; the cable is looked at by the task.
    net.read_settings(millis());
    let name = net.settings.computer_name.clone();
    let by_hand = matches!(net.settings.address, Address::Manual(_));
    net.publish();
    *NET.lock() = Some(net);
    let woken = match mode {
        irq::Mode::Polled => alloc::format!("polled {} times a second; no interrupt line", time::TICK_HZ),
        mode => alloc::format!("interrupts by {mode}"),
    };
    log_ok!("Started network adapter ({receive} receive and {transmit} transmit descriptors, {woken})");
    match task::spawn_at("network", Level::System, run) {
        Ok(task) => *TASK.lock() = Some(task),
        Err(error) => {
            log_fail!("Network — the task of the network could not be started ({error})");
            PEEK_ADDRESS.store(0, Ordering::Relaxed);
            // The adapter runs. It has to stand still before its memory is
            // given back.
            if let Some(mut net) = NET.lock().take() {
                let adapter = &mut net.port.adapter;
                adapter.stop();
                let unused = NotUsed { name: adapter.name().into(), place: adapter.place(), why: Unused::NoTask };
                *SNAPSHOT.lock() = Snapshot::without(unused);
            }
            return;
        }
    }
    log_ok!(
        "Started network ({STACK}; computer name {name}; address {})",
        if by_hand { "set by hand" } else { "from DHCP" }
    );
    firewall::log_start();
    ANNOUNCED.store(true, Ordering::Release);

    if info().blocked {
        return;
    }
    // The rest comes by itself. The start waits a little for it, so that
    // the log on the screen says how it went. Where there were several
    // adapters it has waited for a cable before, to choose one of them.
    let link_wait_ms = if found.without_cable { 0 } else { LINK_WAIT_MS };
    if !wait_until(link_wait_ms, || info().link.up) {
        log_info!("Network cable is not connected; the network starts when it is");
        return;
    }
    if !wait_until(ADDRESS_WAIT_MS, || info().address.is_some()) {
        log_info!("No address from a DHCP server yet; the network goes on asking");
        return;
    }
    if !wait_until(TIME_WAIT_MS, || !matches!(info().clock, ClockNow::Waiting)) {
        log_info!("No answer from a time server yet; the clock of the computer is used until one comes");
    }
}

/// Stops the network for a shutdown: ends the task, closes what programs
/// had open, and stops the adapter. Does nothing where there is none.
pub fn stop() {
    let task = TASK.lock().take();
    let Some(task) = task else {
        return;
    };
    STOPPING.store(true, Ordering::Relaxed);
    task::wake(task);
    let ended = task::join(task, STOP_WAIT_MS);
    // The timer no longer looks at the adapter's memory.
    PEEK_ADDRESS.store(0, Ordering::Relaxed);
    let Some(mut net) = NET.lock().take() else {
        return;
    };
    let closed = net.table.abort_all(&mut net.sockets);
    // One last look, so that the other ends are told.
    let now_us = micros();
    net.port.begin(now_us);
    let _ = net.iface.poll(instant(now_us), &mut net.port, &mut net.sockets);
    let counters = net.port.adapter.counters();
    let place = net.port.adapter.place();
    let stopped = net.port.adapter.stop();
    *SNAPSHOT.lock() = Snapshot::NONE;
    clock::forget();
    let sockets = match closed {
        0 => String::from("no socket of a program was open"),
        1 => String::from("1 socket of a program closed"),
        count => alloc::format!("{count} sockets of programs closed"),
    };
    if ended {
        log_ok!(
            "Stopped network ({sockets}; {} sent, {} received)",
            duffos_net::words::count(counters.sent_frames, "frame", "frames"),
            duffos_net::words::count(counters.received_frames, "frame", "frames")
        );
    } else {
        log_warn!("Network — its task did not end in {STOP_WAIT_MS} ms; the adapter is stopped under it ({sockets})");
    }
    firewall::log_stop();
    if stopped {
        log_ok!("Stopped network adapter at {place}");
    } else {
        adapter::warn_of_reset(place);
    }
    // The memory of the rings is not given back: whatever the adapter
    // still does, it does to memory nobody else uses.
    core::mem::forget(net);
}
