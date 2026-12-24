//! The state of the network, as the kernel tells it and as the Command
//! Prompt, Settings, the Task Manager and the taskbar show it.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_lang::{Plain, Say, Speaker, Word, say, t, tf, tr};

use crate::addr::{Ipv4, Mac, mask_of};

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

    /// The state in a sentence, marked for translation, without the stop at its end, for somebody who
    /// asked for the network and cannot have it.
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
    /// Nobody has looked for an adapter, because the system is in safe mode. The
    /// state is [`State::NoAdapter`] then.
    pub safe_mode: bool,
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

    /// How the network stands, in a sentence without the stop at its end, for somebody who asked for it and cannot
    /// have it.
    pub fn sentence(&self) -> &'static str {
        if self.safe_mode { t!("The network is not started in safe mode") } else { self.state.sentence() }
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
        let words = match (self.state, self.address) {
            (State::Connected, Some(address)) => return tf!("Connected: {address}", address = address),
            (State::Connected, None) => t!("Connected"),
            (State::NoAddress, _) if self.released => t!("No address: it was given back"),
            (State::NoAddress, _) if self.automatic => t!("No address yet: asking a DHCP server"),
            (State::NoAddress, _) => t!("No address yet"),
            (State::NoCable, _) => t!("The network cable is out"),
            (State::NoAdapter, _) if self.safe_mode => t!("No network in safe mode"),
            (State::NoAdapter, _) if self.wifi_unused => t!("No network: DuffOS has no driver for Wi-Fi"),
            (State::NoAdapter, _) => t!("No network adapter"),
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
