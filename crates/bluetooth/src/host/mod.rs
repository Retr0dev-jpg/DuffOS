//! The computer's end of Bluetooth: everything that is decided, as a function
//! of what comes in.

mod link;
mod pairing;
mod scan;
mod start;

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_hid::Role;
use zeroize::Zeroizing;

use crate::address::Address;
use crate::bond::Bond;
use crate::hci::{self, Buffers, Command, Event, Features, Status, Version};
use crate::hidp::Protocol;
use crate::pieces::{Header, Pieces};

pub use link::{MAX_KNOWN, Why};
use link::{Known, Link};
use pairing::Pairing;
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
    /// This device was paired some time ago. The adapter may be off.
    Know(Bond),
    /// Pairs a device. `chance` is a random number nobody else knows: a code is
    /// made of it, should the device need one. [`News::Paired`] or
    /// [`News::NotPaired`] follows, and before that perhaps [`News::Confirm`] or
    /// [`News::Type`].
    Pair { address: Address, chance: u32 },
    /// The number that [`News::Confirm`] has told is the same on the device.
    Confirm(Address),
    /// It is not, or the device is not to be paired any more.
    Refuse(Address),
    /// Ends the connection to a device and deletes its key.
    Forget(Address),
    /// Calls a paired device now, whether it would come by itself or not.
    /// [`News::Connected`] or [`News::NotUsed`] follows.
    Connect(Address),
    /// Ends the connection to a device, which stays paired. It is not called any more
    /// until [`Order::Connect`]; when it calls itself, it is let in.
    Disconnect(Address),
    /// Sends a report to a device that is connected: the lights of a keyboard as
    /// `duffos_hid::KeyMap::light_report` makes them, with the number of the
    /// report if it has one.
    Send { address: Address, report: Vec<u8> },
}

/// Something for the adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Out {
    /// A command: over USB a control transfer to the adapter, request type 0x20.
    Command(Vec<u8>),
    /// Data for a device: over USB a bulk transfer.
    Data(Vec<u8>),
}

/// What there is to report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    /// The adapter works. This comes again if it has failed and was started
    /// anew; whatever was connected was lost before that.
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
    /// The user is to say whether the device shows this number, of six digits,
    /// with [`Order::Confirm`] or [`Order::Refuse`].
    Confirm { address: Address, number: u32 },
    /// The user is to type these digits on the device, and Enter.
    Type { address: Address, digits: String },
    /// The device can type and has shown no number and taken none, so that nobody
    /// can say whether it is the one that the user means. He is to say whether it
    /// is to be used all the same, with [`Order::Confirm`] or [`Order::Refuse`].
    Unproven(Address),
    /// The device is paired. All of this is to be kept, and handed over with
    /// [`Order::Know`] when the system starts the next time. It comes again if
    /// something about it has changed, such as its key.
    Paired(Bond),
    /// Whatever the user was asked about the device does not matter any more.
    NotPaired { address: Address, why: Why },
    /// The device can be used from now on. What to make readers for its reports
    /// of are the `roles`.
    Connected {
        address: Address,
        protocol: Protocol,
        roles: Vec<Role>,
    },
    /// A report of a device that is connected, as it would come over USB: with
    /// its number in front if it has one.
    Report { address: Address, bytes: Vec<u8> },
    /// A device that was connected is not any more. Whatever was held down on it
    /// is to be let go.
    Lost { address: Address, why: Why },
    /// A paired device was there and is not used, for the safety of the user or
    /// because it does not do what it has to. This is not told more often than
    /// once a minute. Or it was called because the user wanted it, and did not come.
    NotUsed { address: Address, why: Why },
    /// The device has ended it for good, by its own wish. Its key is worth
    /// nothing any more.
    Forgotten(Address),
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
    /// Something it said was lost on the way, see [`Host::missed`].
    Missed,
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
            Self::Missed => f.write_str("it says more than there is time to read"),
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
/// called about ten times a second while the adapter starts, something is looked for,
/// paired or called, and while [`Host::is_connecting`]; once a second is enough otherwise.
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
    data: Pieces,
    /// The adapter gets one command at a time.
    waiting: VecDeque<Command>,
    sent: Option<Sent>,
    /// The adapter has no room for a command; until when that is believed.
    no_room_until: Option<u64>,
    out: VecDeque<Out>,
    news: VecDeque<News>,

    scan: Scan,
    sightings: Vec<Sighting>,

    known: Vec<Known>,
    /// Whether the adapter was told that devices may call.
    may_call: bool,
    /// It can be told when a connection is over from which nothing is heard.
    ends_after_silence: bool,
    links: Vec<Link>,
    pairing: Option<Pairing>,
    /// How much room the adapter has for data, and for how many packets it has
    /// room now.
    buffers: Buffers,
    room: usize,
    /// Data for connections that are not there yet.
    early: Vec<Zeroizing<Vec<u8>>>,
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
            data: Pieces::new(Header::Data),
            waiting: VecDeque::new(),
            sent: None,
            no_room_until: None,
            out: VecDeque::new(),
            news: VecDeque::new(),
            scan: Scan::default(),
            sightings: Vec::new(),
            known: Vec::new(),
            may_call: false,
            ends_after_silence: true,
            links: Vec::new(),
            pairing: None,
            buffers: Buffers::default(),
            room: 0,
            early: Vec::new(),
        }
    }

    pub fn order(&mut self, order: Order, now_ms: u64) {
        self.at(now_ms);
        match order {
            Order::On => self.turn_on(),
            Order::Off => self.turn_off(),
            Order::Scan => self.begin_scan(),
            Order::Stop => self.stop_scan(),
            Order::Know(bond) => self.know(bond),
            Order::Pair { address, chance } => self.pair(address, chance),
            Order::Confirm(address) => self.confirm(address),
            Order::Refuse(address) => self.refuse(address),
            Order::Forget(address) => self.forget(address),
            Order::Connect(address) => self.connect(address),
            Order::Disconnect(address) => self.disconnect(address),
            Order::Send { address, report } => self.send(address, &report),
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

    /// Takes data that the adapter hands over: a packet, several, or a piece.
    pub fn data(&mut self, bytes: &[u8], now_ms: u64) {
        self.at(now_ms);
        if !self.is_running() {
            return;
        }
        self.data.add(bytes, self.now);
        while let Some(packet) = self.data.next() {
            self.on_packet(packet);
        }
        self.go_on();
    }

    /// Lets time pass: waits come to their end, and what was put off is done.
    pub fn tick(&mut self, now_ms: u64) {
        self.at(now_ms);
        self.go_on();
    }

    /// Some of what the adapter has said was lost. Nobody knows any more what is
    /// connected and whether it is encrypted, so everything begins anew.
    pub fn missed(&mut self, now_ms: u64) {
        self.at(now_ms);
        self.on_trouble(Trouble::Missed);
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
            _ if !self.is_running() => {}
            Event::Found(all) => all.into_iter().for_each(|found| self.on_found(found)),
            Event::Heard(all) => all.into_iter().for_each(|heard| self.on_heard(heard)),
            Event::InquiryOver => self.on_inquiry_over(),
            Event::Name { address, name } => self.on_name(address, name),
            Event::Called { address, is_for_data } => self.on_called(address, is_for_data),
            Event::Connected {
                address,
                is_for_data,
                handle,
                is_encrypted,
            } => self.on_connected(address, is_for_data, handle, is_encrypted),
            Event::Disconnected { handle, why } => self.on_disconnected(handle, why),
            Event::PlacesChanged { address, is_leading } => self.on_places_changed(address, is_leading),
            Event::Proven { handle, result } => self.on_proven(handle, result),
            Event::Encrypted { handle, result } => self.on_encrypted(handle, result),
            Event::Sent(all) => self.on_sent(all),
            Event::KeyWanted(address) => self.on_key_wanted(address),
            Event::CodeWanted(address) => self.on_code_wanted(address),
            Event::NewKey { address, key, kind } => self.on_new_key(address, key, kind),
            Event::AbilitiesWanted(address) => self.on_abilities_wanted(address),
            Event::Abilities { address, input_and_output } => self.on_abilities(address, input_and_output),
            Event::ConfirmationWanted { address, number } => self.on_confirmation_wanted(address, number),
            // This computer has said that it cannot do either.
            Event::NumberWanted(address) => self.tell(Command::NoNumber(address)),
            Event::SomethingElseWanted(address) => self.tell(Command::NothingElse(address)),
            Event::NumberToType { address, number } => self.on_number_to_type(address, number),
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
            Power::Off => {}
            Power::Starting(step) => self.on_start_answer(step, result),
            Power::On { .. } | Power::Stopping { .. } => self.on_command_done(sent.command, result),
            Power::Silencing => self.stopped(),
        }
    }

    /// What came of a command while the adapter is on.
    fn on_command_done(&mut self, command: Command, result: Result<&[u8], Status>) {
        match (command, result) {
            (Command::Inquiry, Err(_)) => self.on_inquiry_refused(),
            (Command::SetLowEnergySearch | Command::SearchLowEnergy(true), Err(_)) => self.on_no_low_energy(),
            (Command::AskName { address, .. }, Err(_)) => self.on_name(address, None),
            (call @ Command::Call { address, .. }, Err(status)) => self.on_call_refused(address, status, call),
            (Command::CallCancel(address), Err(_)) => self.on_nothing_to_cancel(address),
            (Command::Accept { address, .. }, Err(status)) => self.on_no_connection(address, status),
            (Command::Disconnect { handle, .. }, Err(_)) => self.on_not_ended(handle),
            (Command::Prove { handle }, Err(status)) => self.on_proven(handle, Err(status)),
            (Command::Encrypt { handle }, Err(status)) => self.on_encrypted(handle, Err(status)),
            (Command::ReadKeySize { handle }, Ok(answer)) => {
                // What makes no sense is as bad as a key without a secret.
                let size = hci::read_key_size(answer).filter(|&(which, _)| which == handle).map_or(0, |(_, size)| size);
                self.on_key_size(handle, Some(size));
            }
            (Command::ReadKeySize { handle }, Err(Status::UNKNOWN_COMMAND)) => self.on_key_size(handle, None),
            (Command::ReadKeySize { handle }, Err(_)) => self.on_key_size(handle, Some(0)),
            _ => {}
        }
    }

    /// Does what is due, and sends what can be sent.
    fn go_on(&mut self) {
        if let Some(sent) = self.sent.take_if(|sent| sent.until <= self.now) {
            if sent.command.is_low_energy() {
                self.on_no_low_energy();
            } else if matches!(sent.command, Command::EndAfterSilence { .. }) {
                self.on_no_end_after_silence();
            } else {
                self.on_silence();
            }
        }
        if self.waiting.len() > MAX_WAITING_COMMANDS {
            self.on_trouble(Trouble::Flood);
        }
        if self.is_running() {
            self.end_stages();
        }
        self.stop_on();
        if self.is_on() {
            self.links_on();
            self.scan_on();
        }
        self.send_packets();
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
