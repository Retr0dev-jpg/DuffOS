//! The computer's end of Bluetooth: everything that is decided, as a function
//! of what comes in.

mod scan;
mod start;

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::address::Address;
use crate::hci::{Command, Event, Features, Status, Version};
use crate::pieces::{Header, Pieces};

pub use scan::{MAX_NEIGHBOURS, Neighbour};
use scan::{Scan, Sighting};
use start::Power;

/// How long an adapter may take to answer a command. It does so at once; what
/// takes long is told by an event later.
const ANSWER_MS: u64 = 3000;
/// How long to wait for an adapter that says that it has no room for a command.
/// Some never say that they have room again.
const NO_ROOM_MS: u64 = 2000;
/// More commands than this do not wait for their turn. It takes an adapter that
/// asks and asks and never answers to get there.
const MAX_WAITING_COMMANDS: usize = 64;

/// What the user wants, or the system for him.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Order {
    /// Starts the adapter. [`News::Ready`] or an error follows.
    On,
    /// Ends everything. [`News::Stopped`] follows, after two seconds at the
    /// latest if the adapter answers.
    Off,
    /// Looks for devices until [`Order::Stop`].
    Scan,
    Stop,
}

/// Something for the adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Out {
    /// A command: over USB a control transfer to the adapter, request type 0x20.
    Command(Vec<u8>),
}

/// What there is to report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    Ready(Adapter),
    /// The adapter does not know what every adapter knows: it waits for its
    /// program, which its maker keeps in a file. `maker` is the number of the
    /// company, if it said that much.
    NeedsFirmware { maker: Option<u16> },
    /// The adapter does not work and is not used any more until [`Order::On`].
    Failed(Trouble),
    /// The adapter is off, as it was told to be.
    Stopped,
    /// A device was found, or more is known about one. [`Host::neighbours`] has
    /// all of them.
    Seen(Neighbour),
}

/// An adapter that works.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Adapter {
    pub address: Address,
    pub version: Version,
    /// The number of the company that made it.
    pub maker: u16,
}

/// Why an adapter is not used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// It has stopped answering, or never did.
    NoAnswer,
    /// It does not do something that it must.
    Refused(Status),
    /// It only knows Bluetooth Low Energy.
    NotClassic,
    /// It has no address of its own.
    NoAddress,
    /// It has said itself that it has failed, with a number of its maker.
    Hardware(u8),
    /// It asks for more than it lets itself be answered.
    Flood,
}

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAnswer => f.write_str("it does not answer"),
            Self::Refused(status) => write!(f, "it does not start: {status}"),
            Self::NotClassic => f.write_str("it only knows Bluetooth Low Energy"),
            Self::NoAddress => f.write_str("it has no address of its own"),
            Self::Hardware(number) => write!(f, "it says that it has failed (number {number})"),
            Self::Flood => f.write_str("it asks and does not listen"),
        }
    }
}

/// A command the adapter has not answered yet.
#[derive(Debug)]
struct Sent {
    command: Command,
    /// When there is no more waiting for the answer.
    until: u64,
}

/// The computer's end of Bluetooth.
///
/// After every call, whatever there is in [`Host::next_out`] and
/// [`Host::next_news`] is to be taken out until nothing is left. The time counts in
/// milliseconds from any beginning and never goes back. [`Host::tick`] is to be
/// called about ten times a second.
#[derive(Debug)]
pub struct Host {
    /// How this computer calls itself.
    name: String,
    now: u64,
    power: Power,
    /// How often it was started without having worked for a while.
    starts: u8,
    /// What the adapter has said of itself while it was started.
    adapter: Adapter,
    features: Features,

    events: Pieces,
    /// The adapter gets one command at a time.
    waiting: VecDeque<Command>,
    sent: Option<Sent>,
    /// The adapter has no room for a command; until when that is believed.
    no_room_until: Option<u64>,
    out: VecDeque<Out>,
    news: VecDeque<News>,

    scan: Scan,
    sightings: Vec<Sighting>,
}

impl Host {
    /// Bluetooth that is off. `name` is what other devices see of this computer.
    pub fn new(name: &str) -> Self {
        Self {
            name: String::from(name),
            now: 0,
            power: Power::Off,
            starts: 0,
            adapter: Adapter {
                address: Address::from_bytes([0; 6]),
                version: Version(0),
                maker: 0,
            },
            features: Features::default(),
            events: Pieces::new(Header::Event),
            waiting: VecDeque::new(),
            sent: None,
            no_room_until: None,
            out: VecDeque::new(),
            news: VecDeque::new(),
            scan: Scan::default(),
            sightings: Vec::new(),
        }
    }

    pub fn order(&mut self, order: Order, now_ms: u64) {
        self.at(now_ms);
        match order {
            Order::On => self.turn_on(),
            Order::Off => self.turn_off(),
            Order::Scan => self.begin_scan(),
            Order::Stop => self.stop_scan(),
        }
        self.go_on();
    }

    /// Takes what the adapter says: an event, several of them, or a piece of one.
    pub fn event(&mut self, bytes: &[u8], now_ms: u64) {
        self.at(now_ms);
        if self.power == Power::Off {
            return;
        }
        self.events.add(bytes, self.now);
        while let Some(packet) = self.events.next() {
            if let [code, _, parameters @ ..] = packet.as_slice()
                && let Some(event) = Event::read(*code, parameters)
            {
                self.on_event(event);
            }
        }
        self.go_on();
    }

    /// Lets time pass: waits come to their end, and what was put off is done.
    pub fn tick(&mut self, now_ms: u64) {
        self.at(now_ms);
        self.go_on();
    }

    pub fn next_out(&mut self) -> Option<Out> {
        self.out.pop_front()
    }

    pub fn next_news(&mut self) -> Option<News> {
        self.news.pop_front()
    }

    fn at(&mut self, now_ms: u64) {
        self.now = self.now.max(now_ms);
    }

    /// Whether `until` has come.
    fn is_past(&self, until: u64) -> bool {
        until <= self.now
    }

    fn after(&self, ms: u64) -> u64 {
        self.now.saturating_add(ms)
    }

    fn on_event(&mut self, event: Event) {
        match event {
            Event::Answer {
                opcode,
                room,
                result,
                is_begun,
            } => self.on_answer(opcode, room, result, is_begun),
            Event::Failure(number) => self.on_trouble(Trouble::Hardware(number)),
            // What was still on its way from before the adapter was started
            // means nothing.
            _ if !self.is_on() => {}
            Event::Found(all) => all.into_iter().for_each(|found| self.on_found(found)),
            Event::InquiryOver => self.on_inquiry_over(),
            Event::Name { address, name } => self.on_name(address, name),
        }
    }

    /// Puts a command behind those that wait.
    fn tell(&mut self, command: Command) {
        self.waiting.push_back(command);
    }

    fn on_answer(&mut self, opcode: u16, room: u8, result: Result<&[u8], Status>, is_begun: bool) {
        self.no_room_until = (room == 0).then(|| self.after(NO_ROOM_MS));
        let Some(sent) = self.sent.take_if(|sent| {
            // That a quick command was begun says nothing yet.
            sent.command.opcode() == opcode && (result.is_err() || !is_begun || sent.command.takes_long())
        }) else {
            return;
        };
        match self.power {
            Power::Off | Power::Stopping { .. } => {}
            Power::Starting(step) => self.on_start_answer(step, result),
            Power::On { .. } => self.on_command_done(sent.command, result),
            Power::Silencing => self.stopped(),
        }
    }

    /// What came of a command while the adapter is on.
    fn on_command_done(&mut self, command: Command, result: Result<&[u8], Status>) {
        match (command, result) {
            (Command::Inquiry, Err(_)) => self.on_inquiry_refused(),
            (Command::AskName { address, .. }, Err(_)) => self.on_name(address, None),
            _ => {}
        }
    }

    /// Does what is due, and sends what can be sent.
    fn go_on(&mut self) {
        if self.sent.as_ref().is_some_and(|sent| self.is_past(sent.until)) {
            self.sent = None;
            self.on_silence();
        }
        if self.waiting.len() > MAX_WAITING_COMMANDS {
            self.on_trouble(Trouble::Flood);
        }
        self.stop_on();
        if self.is_on() {
            self.scan_on();
        }
        if self.no_room_until.is_some_and(|until| self.is_past(until)) {
            self.no_room_until = None;
        }
        if self.sent.is_none()
            && self.no_room_until.is_none()
            && let Some(command) = self.waiting.pop_front()
        {
            self.out.push_back(Out::Command(command.packet()));
            self.sent = Some(Sent {
                command,
                until: self.after(ANSWER_MS),
            });
        }
    }
}
