//! The state of the network, as the kernel tells it and as the Command
//! Prompt, Settings, the Task Manager and the taskbar show it.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_lang::{Plain, Said, Say, Speaker, Word, said, say, t, tf, tr};

use crate::addr::{Ipv4, Mac, mask_of};
use crate::addr6::Ipv6;

/// How far the network has come.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    /// The computer has no network adapter that the system knows.
    #[default]
    NoAdapter,
    /// There is an adapter, and no cable in it.
    NoCable,
    /// There is a cable, and no address yet.
    NoAddress,
    /// The computer has an address.
    Connected,
}

impl State {
    /// The number that stands for the state where it crosses the border
    /// between the kernel and a program.
    pub const fn number(self) -> u32 {
        match self {
            State::NoAdapter => 0,
            State::NoCable => 1,
            State::NoAddress => 2,
            State::Connected => 3,
        }
    }

    pub const fn from_number(number: u32) -> Option<State> {
        Some(match number {
            0 => State::NoAdapter,
            1 => State::NoCable,
            2 => State::NoAddress,
            3 => State::Connected,
            _ => return None,
        })
    }

    /// The state in a word or two, for a list, marked for translation.
    pub const fn words(self) -> &'static str {
        match self {
            State::NoAdapter => t!("no adapter"),
            State::NoCable => t!("no cable"),
            State::NoAddress => t!("no address"),
            State::Connected => t!("connected"),
        }
    }

    /// The state in a sentence, marked for translation, without the stop at
    /// its end, for somebody who asked for the network and cannot have it.
    pub const fn sentence(self) -> &'static str {
        match self {
            State::NoAdapter => t!("This computer has no network adapter that DuffOS knows"),
            State::NoCable => t!("The network cable is not connected"),
            State::NoAddress => t!("The computer has no address on the network yet"),
            State::Connected => t!("The network is connected"),
        }
    }
}

/// Why an adapter for Wi-Fi is not used. The log says it, and so does
/// whatever shows a computer that has no other adapter, in the language in use.
pub const NO_WIFI: &str = t!("DuffOS has no driver for Wi-Fi; it reaches a network over a cable only");

/// Why the adapter that a computer has is not used. The log says it, and so does whatever
/// shows how the network stands, in the same words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unused {
    /// DuffOS has no driver for it.
    NoDriver = 1,
    /// It does not have its registers where the driver expects them.
    NoRegisters,
    /// The registers could not be mapped.
    Map,
    /// It sleeps and could not be woken.
    Asleep,
    /// It would not let its memory be reached or its bus be used.
    Command,
    /// It did not come out of its reset.
    ResetTimeout,
    /// No address of it could be read.
    NoAddress,
    /// No memory for the rings and their buffers.
    NoMemory,
    /// It did not say that it uses the rings it was given.
    Rings,
    /// The task that looks after it could not be started.
    NoTask,
}

impl Unused {
    const ALL: [Unused; 10] = [
        Unused::NoDriver,
        Unused::NoRegisters,
        Unused::Map,
        Unused::Asleep,
        Unused::Command,
        Unused::ResetTimeout,
        Unused::NoAddress,
        Unused::NoMemory,
        Unused::Rings,
        Unused::NoTask,
    ];

    /// The number that stands for it where it crosses the border between the kernel and
    /// a program.
    pub const fn number(self) -> u32 {
        self as u32
    }

    pub fn from_number(number: u32) -> Option<Unused> {
        Self::ALL.into_iter().find(|why| why.number() == number)
    }

    /// The reason in words, about "it", marked for translation.
    pub const fn words(self) -> &'static str {
        match self {
            Unused::NoDriver => t!("DuffOS has no driver for it"),
            Unused::NoRegisters => t!("it has no block of registers in memory where one belongs"),
            Unused::Map => t!("its registers could not be mapped"),
            Unused::Asleep => t!("it sleeps and does not wake"),
            Unused::Command => t!("it does not take the command to answer in memory and to use the bus"),
            Unused::ResetTimeout => t!("it did not come out of its reset"),
            Unused::NoAddress => t!("it has no address (MAC) that can be used"),
            Unused::NoMemory => t!("there is no memory for its rings below 4 GiB"),
            Unused::Rings => t!("it does not take the rings it was given into use"),
            Unused::NoTask => t!("the task of the network could not be started"),
        }
    }
}

/// Who gave the computer its address.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Source {
    /// It has none.
    #[default]
    Nobody,
    /// A DHCP server, for a time.
    Dhcp,
    /// The user, in Settings.
    Manual,
}

impl Source {
    pub const fn number(self) -> u32 {
        match self {
            Source::Nobody => 0,
            Source::Dhcp => 1,
            Source::Manual => 2,
        }
    }

    pub const fn from_number(number: u32) -> Option<Source> {
        Some(match number {
            0 => Source::Nobody,
            1 => Source::Dhcp,
            2 => Source::Manual,
            _ => return None,
        })
    }
}

/// What the cable is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Link {
    pub up: bool,
    /// Megabits a second: 10, 100 or 1000. Zero where it is not known.
    pub speed: u32,
    pub full_duplex: bool,
}

impl Say for Link {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        if !self.up {
            return say!(to, "down");
        }
        let duplex = Word(if self.full_duplex { t!("full duplex") } else { t!("half duplex") });
        match self.speed {
            0 => say!(to, "up, {duplex}", duplex = duplex),
            speed => say!(to, "{speed} Mb/s, {duplex}", speed = Plain(speed), duplex = duplex),
        }
    }
}

impl fmt::Display for Link {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// What went over the cable since the system started.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counters {
    pub sent_frames: u64,
    pub sent_bytes: u64,
    pub received_frames: u64,
    pub received_bytes: u64,
    /// Frames that came in and could not be taken, or went nowhere.
    pub dropped: u64,
}

/// How the clock stands with the network.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Clock {
    /// The switch is off: the clock is the one of the computer.
    #[default]
    Off,
    /// No server has answered yet.
    Waiting,
    /// The clock was set from the network.
    Set {
        /// The server that said the time.
        server: Ipv4,
        /// How long ago, in seconds.
        seconds_ago: u32,
        /// What the clock of the computer is ahead of UTC, in minutes.
        zone_minutes: i32,
    },
}

/// Everything about the network at one moment.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub state: State,
    /// What the adapter is: "Intel 82540EM Gigabit Ethernet". Empty
    /// without one.
    pub adapter: String,
    /// Where it is: "00:02.0".
    pub place: String,
    pub mac: Mac,
    pub link: Link,
    pub source: Source,
    pub address: Option<Ipv4>,
    /// The mask, as the number of bits it leaves standing.
    pub prefix: u8,
    pub gateway: Option<Ipv4>,
    pub dns: Vec<Ipv4>,
    /// The DHCP server that gave the address.
    pub dhcp_server: Option<Ipv4>,
    /// How long the address was given for, and how much of that is left,
    /// in seconds. Zero where the server did not say, or nothing was given.
    pub lease: u32,
    pub lease_left: u32,
    pub computer_name: String,
    pub counters: Counters,
    pub clock: Clock,
    /// The address is asked for from a DHCP server, not set by hand.
    pub automatic: bool,
    /// The address was given back, and none is asked for until the user
    /// has it renewed.
    pub released: bool,
    /// The computer has an adapter for Wi-Fi, which is not used: see
    /// [`NO_WIFI`].
    pub wifi_unused: bool,
    /// Why the adapter is not used, which `adapter` and `place` are about then. The state is
    /// [`State::NoAdapter`], for the computer has no other.
    pub unused: Option<Unused>,
    /// Nobody has looked for an adapter, because the system is in safe mode. The
    /// state is [`State::NoAdapter`] then.
    pub safe_mode: bool,
    /// The firewall blocks everything. It is as if the cable was not there, and the state is
    /// [`State::NoCable`].
    pub blocked: bool,
}

/// An address of sixteen bytes that the computer has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Address6 {
    pub address: Ipv6,
    /// The mask, as the number of bits it leaves standing.
    pub prefix: u8,
    pub state: State6,
    /// For how many seconds more it is good. `None` if there is no end.
    pub valid_left: Option<u32>,
}

/// How far it is with such an address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State6 {
    /// Others are being asked whether one of them has it.
    Checked,
    Used,
    /// Somebody else has it.
    Taken,
    /// It is good for what has begun with it, and for nothing new.
    Old,
}

/// The state of the network where addresses have sixteen bytes. Without a router that offers them there is nothing to say
/// about it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status6 {
    /// The computer has such addresses where a router offers them.
    pub is_on: bool,
    pub addresses: Vec<Address6>,
    pub router: Option<Ipv6>,
    pub dns: Vec<Ipv6>,
    /// The router wants addresses to be asked for from a DHCP server.
    pub wants_dhcp: bool,
}

impl Status6 {
    /// The addresses in use with which the computer can be reached from beyond its cable.
    pub fn given(&self) -> impl Iterator<Item = &Address6> {
        self.in_use().filter(|own| !own.address.is_link_local())
    }

    /// The address in use that is good on this cable only.
    pub fn of_the_cable(&self) -> Option<&Address6> {
        self.in_use().find(|own| own.address.is_link_local())
    }

    /// Whether programs can reach other machines with them, wherever those are.
    pub fn leads_out(&self) -> bool {
        self.router.is_some() && self.given().any(|own| own.state == State6::Used)
    }

    fn in_use(&self) -> impl Iterator<Item = &Address6> {
        self.addresses.iter().filter(|own| matches!(own.state, State6::Used | State6::Old))
    }
}

impl Status {
    /// The mask as an address.
    pub fn mask(&self) -> Ipv4 {
        mask_of(self.prefix)
    }

    /// Whether programs can reach other machines.
    pub fn is_connected(&self) -> bool {
        self.state == State::Connected
    }

    /// Whether the computer has an adapter that DuffOS has a driver for, and it could not be started.
    pub fn has_failed(&self) -> bool {
        self.unused.is_some_and(|why| why != Unused::NoDriver)
    }

    /// How the network stands, in a sentence without the stop at its end, for somebody who asked for it and cannot
    /// have it.
    pub fn sentence(&self) -> &'static str {
        if self.safe_mode {
            t!("The network is not started in safe mode")
        } else if self.blocked {
            t!("The network is blocked by the firewall")
        } else if self.has_failed() {
            t!("The network adapter of this computer could not be started")
        } else {
            self.state.sentence()
        }
    }

    /// Which adapter the computer has that is not used, and why, without a stop at the end. `None` if it has none,
    /// and where one is used.
    pub fn why_unused(&self) -> Option<Said> {
        let adapter = Plain(self.adapter_words());
        match self.unused {
            Some(Unused::NoDriver) => Some(said!("DuffOS has no driver for {adapter}", adapter = adapter)),
            Some(why) => Some(said!("{adapter}: {why}", adapter = adapter, why = Word(why.words()))),
            None if self.state == State::NoAdapter && self.wifi_unused => Some(Said::of(&Word(NO_WIFI))),
            None => None,
        }
    }

    /// The adapter and where it is: "Intel 82540EM Gigabit Ethernet (PCI
    /// 00:02.0)".
    pub fn adapter_words(&self) -> String {
        match (self.adapter.is_empty(), self.place.is_empty()) {
            (true, _) => String::from("none"),
            (false, true) => self.adapter.clone(),
            (false, false) => alloc::format!("{} (PCI {})", self.adapter, self.place),
        }
    }

    /// One line for the sign in the taskbar, in the language in use.
    pub fn hint(&self) -> String {
        let adapter = &self.adapter;
        let words = match (self.state, self.address, self.unused) {
            (State::Connected, Some(address), _) => return tf!("Connected: {address}", address = address),
            (State::Connected, ..) => t!("Connected"),
            (State::NoAddress, ..) if self.released => t!("No address: it was given back"),
            (State::NoAddress, ..) if self.automatic => t!("No address yet: asking a DHCP server"),
            (State::NoAddress, ..) => t!("No address yet"),
            (State::NoCable, ..) if self.blocked => t!("Blocked by the firewall"),
            (State::NoCable, ..) => t!("The network cable is out"),
            (State::NoAdapter, ..) if self.safe_mode => t!("No network in safe mode"),
            (State::NoAdapter, _, Some(Unused::NoDriver)) => {
                return tf!("No network: DuffOS has no driver for {adapter}", adapter = adapter);
            }
            (State::NoAdapter, _, Some(why)) => {
                return tf!("{adapter} could not be started: {why}", adapter = adapter, why = tr(why.words()));
            }
            (State::NoAdapter, ..) if self.wifi_unused => t!("No network: DuffOS has no driver for Wi-Fi"),
            (State::NoAdapter, ..) => t!("No network adapter"),
        };
        String::from(tr(words))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_and_sources_cross_the_border_as_numbers() {
        for state in [State::NoAdapter, State::NoCable, State::NoAddress, State::Connected] {
            assert_eq!(State::from_number(state.number()), Some(state));
            assert!(!state.words().is_empty() && !state.sentence().ends_with('.'));
        }
        assert_eq!(State::from_number(4), None);
        for source in [Source::Nobody, Source::Dhcp, Source::Manual] {
            assert_eq!(Source::from_number(source.number()), Some(source));
        }
        assert_eq!(Source::from_number(3), None);
    }

    #[test]
    fn why_an_adapter_is_not_used() {
        for why in Unused::ALL {
            assert_eq!(Unused::from_number(why.number()), Some(why));
            assert!(!why.words().is_empty() && !why.words().ends_with('.'));
        }
        // Zero is what stands there if nothing is said, and what comes later is not known here.
        assert_eq!((Unused::from_number(0), Unused::from_number(11)), (None, None));

        let adapter = |unused| Status {
            adapter: String::from("Intel 82540EM Gigabit Ethernet"),
            place: String::from("00:02.0"),
            unused,
            // It is not Wi-Fi that this computer would need.
            wifi_unused: true,
            ..Status::default()
        };
        let why = |status: &Status| status.why_unused().map(|why| why.to_string());
        let failed = adapter(Some(Unused::NoAddress));
        assert!(failed.has_failed());
        assert_eq!(failed.sentence(), "The network adapter of this computer could not be started");
        assert_eq!(
            why(&failed).as_deref(),
            Some("Intel 82540EM Gigabit Ethernet (PCI 00:02.0): it has no address (MAC) that can be used")
        );
        assert_eq!(
            failed.hint(),
            "Intel 82540EM Gigabit Ethernet could not be started: it has no address (MAC) that can be used"
        );

        let undriven = adapter(Some(Unused::NoDriver));
        assert!(!undriven.has_failed());
        assert_eq!(undriven.sentence(), "This computer has no network adapter that DuffOS knows");
        assert_eq!(why(&undriven).as_deref(), Some("DuffOS has no driver for Intel 82540EM Gigabit Ethernet (PCI 00:02.0)"));
        assert_eq!(undriven.hint(), "No network: DuffOS has no driver for Intel 82540EM Gigabit Ethernet");

        assert_eq!(why(&Status { wifi_unused: true, ..Status::default() }).as_deref(), Some(NO_WIFI));
        assert_eq!(why(&Status::default()), None);
        assert_eq!(why(&Status { state: State::NoCable, ..adapter(None) }), None);
    }

    #[test]
    fn the_link_in_words() {
        let link = |up, speed, full_duplex| Link { up, speed, full_duplex }.to_string();
        assert_eq!(link(false, 1000, true), "down");
        assert_eq!(link(true, 1000, true), "1000 Mb/s, full duplex");
        assert_eq!(link(true, 10, false), "10 Mb/s, half duplex");
        assert_eq!(link(true, 0, true), "up, full duplex");
    }

    #[test]
    fn the_line_of_the_sign() {
        let mut status = Status::default();
        assert_eq!(status.hint(), "No network adapter");
        assert_eq!(status.adapter_words(), "none");
        assert_eq!(status.sentence(), "This computer has no network adapter that DuffOS knows");
        let safe = Status { safe_mode: true, ..Status::default() };
        assert_eq!((safe.hint().as_str(), safe.sentence()), ("No network in safe mode", "The network is not started in safe mode"));
        let blocked = Status { blocked: true, state: State::NoCable, ..Status::default() };
        assert_eq!((blocked.hint().as_str(), blocked.sentence()), ("Blocked by the firewall", "The network is blocked by the firewall"));
        // A laptop without a socket for a cable. An adapter with a cable
        // that is used says all there is to say, whatever stands beside it.
        status.wifi_unused = true;
        assert_eq!(status.hint(), "No network: DuffOS has no driver for Wi-Fi");
        status.adapter = String::from("Intel 82540EM Gigabit Ethernet");
        status.place = String::from("00:02.0");
        assert_eq!(status.adapter_words(), "Intel 82540EM Gigabit Ethernet (PCI 00:02.0)");
        status.state = State::NoCable;
        assert_eq!(status.hint(), "The network cable is out");
        status.state = State::NoAddress;
        assert_eq!(status.hint(), "No address yet");
        status.automatic = true;
        assert_eq!(status.hint(), "No address yet: asking a DHCP server");
        status.released = true;
        assert_eq!(status.hint(), "No address: it was given back");
        status.released = false;
        status.state = State::Connected;
        status.address = Some(Ipv4::new(10, 77, 0, 50));
        status.prefix = 24;
        assert_eq!(status.hint(), "Connected: 10.77.0.50");
        assert_eq!(status.mask(), Ipv4::new(255, 255, 255, 0));
        assert!(status.is_connected());
    }
}
