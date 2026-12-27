//! The channels between this computer and a device.
//!
//! One connection carries several channels (Logical Link Control and Adaptation
//! Protocol, volume 3, part A of the specification). A service of a device has a
//! number; whoever wants to use it asks for a channel to it, and both ends say how
//! long the frames are that they take. All of that is said on a channel of its own
//! that is always there.
//!
//! A device may ask for a channel as well: a keyboard that is woken up by a key
//! comes back by itself. But it gets none before it has shown who it is
//! ([`Channels::trust`]); until then it is told to wait. Without that, anybody
//! could type on this computer from the street.

use alloc::vec::Vec;

use crate::acl::MAX_FRAME_BYTES;
use crate::bytes::Reader;

/// The channel on which the others are spoken about.
const SIGNALS: u16 = 0x0001;
/// The first number that a channel can have which was asked for.
const FIRST_CHANNEL: u16 = 0x0040;
/// The shortest frames a device must be able to take, on any channel.
const LEAST_MOST: u16 = 48;
/// How many bytes of options are sent back as unknown: with the ten bytes in front of
/// them they fit into such a frame.
const MAX_UNKNOWN_BYTES: usize = LEAST_MOST as usize - 10;

/// What can be said about channels.
mod signal {
    pub const REJECT: u8 = 0x01;
    pub const CONNECT: u8 = 0x02;
    pub const CONNECT_ANSWER: u8 = 0x03;
    pub const CONFIGURE: u8 = 0x04;
    pub const CONFIGURE_ANSWER: u8 = 0x05;
    pub const DISCONNECT: u8 = 0x06;
    pub const DISCONNECT_ANSWER: u8 = 0x07;
    pub const ECHO: u8 = 0x08;
    pub const ECHO_ANSWER: u8 = 0x09;
    pub const INFORMATION: u8 = 0x0A;
    pub const INFORMATION_ANSWER: u8 = 0x0B;
}

/// Why something said was rejected.
const NOT_UNDERSTOOD: u16 = 0;
const NO_SUCH_CHANNEL: u16 = 2;

/// Answers to somebody who asks for a channel.
mod connect {
    pub const DONE: u16 = 0;
    pub const PENDING: u16 = 1;
    pub const NO_SUCH_SERVICE: u16 = 2;
    pub const NO_ROOM: u16 = 4;
    pub const BAD_NUMBER: u16 = 6;
    pub const NUMBER_IN_USE: u16 = 7;
    /// What is pending is that the other end shows who it is.
    pub const UNTIL_PROVEN: u16 = 1;
}

/// Answers to somebody who says how he wants to use a channel.
mod configure {
    pub const DONE: u16 = 0;
    pub const NOT_ACCEPTABLE: u16 = 1;
    pub const REJECTED: u16 = 2;
    pub const UNKNOWN: u16 = 3;
    pub const PENDING: u16 = 4;
    /// In the flags: more of it follows.
    pub const CONTINUES: u16 = 1;
}

/// How a channel can be set up. The number of an option that does not matter if
/// it is not understood has its upper bit set.
mod option {
    pub const LONGEST: u8 = 0x01;
    pub const FLUSH_TIME: u8 = 0x02;
    pub const QUALITY: u8 = 0x03;
    pub const REPETITION: u8 = 0x04;
    pub const CHECKSUM: u8 = 0x05;
    pub const HINT: u8 = 0x80;
}

/// What a channel is for, with the number that the specification gave the
/// service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Service {
    /// Asking a device what it can do (see [`crate::sdp`]).
    Discovery = 0x0001,
    /// Speaking to a keyboard or a mouse (see [`crate::hidp`]).
    Control = 0x0011,
    /// Its reports.
    Interrupt = 0x0013,
}

/// What came of a frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Happened {
    Opened(Service),
    /// It is not there any more, or it did not come about.
    Closed(Service),
    Data(Service, Vec<u8>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// The device was asked for it.
    Asked,
    /// The device has asked for it, with this number, and has to wait.
    Held { question: u8 },
    /// It is there, and the two ends say how they want to use it. A flag for
    /// each end that has agreed to what the other one said.
    Configuring { device_agreed: bool, we_agreed: bool },
    Open,
    /// The device was told that it is over.
    Closing,
}

#[derive(Debug)]
struct Channel {
    service: Service,
    /// Its number here, and its number there: zero as long as it is not known.
    ours: u16,
    theirs: u16,
    state: State,
    /// The number of what was said last about it and is not answered yet.
    question: u8,
    /// The longest frame the device takes.
    most: u16,
    /// The device did not like how it is to be used, and was asked once more.
    asked_again: bool,
}

/// The channels to one device. There is one for each service at most.
#[derive(Debug)]
pub(crate) struct Channels {
    all: Vec<Channel>,
    is_trusted: bool,
    next_number: u16,
    next_question: u8,
    /// Frames to be sent: the number of the channel, and what goes into it.
    out: Vec<(u16, Vec<u8>)>,
}

impl Channels {
    pub(crate) fn new() -> Self {
        Self {
            all: Vec::new(),
            is_trusted: false,
            next_number: FIRST_CHANNEL,
            next_question: 1,
            out: Vec::new(),
        }
    }

    /// Takes the frames that are to be sent.
    pub(crate) fn take_out(&mut self) -> Vec<(u16, Vec<u8>)> {
        core::mem::take(&mut self.out)
    }

    /// Asks the device for a channel, unless there is one already.
    pub(crate) fn open(&mut self, service: Service) {
        if self.is_there(service) {
            return;
        }
        let ours = self.new_number();
        let question = self.ask(signal::CONNECT, &[(service as u16).to_le_bytes(), ours.to_le_bytes()].concat());
        self.all.push(Channel::new(service, ours, 0, State::Asked, question));
    }

    pub(crate) fn is_there(&self, service: Service) -> bool {
        self.all.iter().any(|channel| channel.service == service)
    }

    pub(crate) fn is_open(&self, service: Service) -> bool {
        self.all.iter().any(|channel| channel.service == service && channel.state == State::Open)
    }

    /// Ends a channel that is open.
    pub(crate) fn close(&mut self, service: Service) {
        if let Some(index) = self.all.iter().position(|channel| channel.service == service && channel.state == State::Open) {
            self.disconnect(index);
        }
    }

    /// Sends something. Says whether that is possible: the channel must be open
    /// and the device must take that much.
    pub(crate) fn send(&mut self, service: Service, content: Vec<u8>) -> bool {
        let open = self.all.iter().find(|channel| channel.service == service && channel.state == State::Open);
        let Some(channel) = open.filter(|channel| content.len() <= channel.most.into()) else {
            return false;
        };
        self.out.push((channel.theirs, content));
        true
    }

    /// The device has shown who it is, and the connection is encrypted. It gets
    /// the channels that it has asked for.
    pub(crate) fn trust(&mut self) {
        self.is_trusted = true;
        for index in 0..self.all.len() {
            if let State::Held { question } = self.all[index].state {
                self.accept(index, question);
            }
        }
    }

    /// Takes a frame.
    pub(crate) fn frame(&mut self, number: u16, content: Vec<u8>) -> Vec<Happened> {
        let mut happened = Vec::new();
        if number == SIGNALS {
            self.signals(&content, &mut happened);
        } else if let Some(channel) = self.all.iter().find(|channel| channel.ours == number && channel.state == State::Open) {
            happened.push(Happened::Data(channel.service, content));
        }
        happened
    }

    /// A number for a channel that no other had lately, so that what comes late
    /// for an old one does not end in a new one.
    fn new_number(&mut self) -> u16 {
        loop {
            let number = self.next_number;
            self.next_number = number.checked_add(1).unwrap_or(FIRST_CHANNEL);
            if self.all.iter().all(|channel| channel.ours != number) {
                return number;
            }
        }
    }

    fn say(&mut self, code: u8, question: u8, content: &[u8]) {
        let [low, high] = (content.len() as u16).to_le_bytes();
        self.out.push((SIGNALS, [&[code, question, low, high], content].concat()));
    }

    /// Says something that has to be answered. Returns the number the answer
    /// will have.
    fn ask(&mut self, code: u8, content: &[u8]) -> u8 {
        let question = self.next_question;
        // Zero is not used.
        self.next_question = question.checked_add(1).unwrap_or(1);
        self.say(code, question, content);
        question
    }

    fn disconnect(&mut self, index: usize) {
        let (ours, theirs) = (self.all[index].ours, self.all[index].theirs);
        let question = self.ask(signal::DISCONNECT, &[theirs.to_le_bytes(), ours.to_le_bytes()].concat());
        let channel = &mut self.all[index];
        (channel.state, channel.question) = (State::Closing, question);
    }

    /// Reads what is said about channels, one thing after the other.
    fn signals(&mut self, content: &[u8], happened: &mut Vec<Happened>) {
        let mut reader = Reader::new(content);
        while let Some([code, question]) = reader.array()
            && let Some(length) = reader.number()
            && let Some(content) = reader.take(length.into())
        {
            let closed = match code {
                signal::REJECT | signal::CONNECT_ANSWER | signal::CONFIGURE_ANSWER | signal::DISCONNECT_ANSWER => {
                    self.on_answer(code, question, content, happened)
                }
                signal::CONNECT => {
                    self.on_connect(question, content);
                    None
                }
                signal::CONFIGURE => {
                    self.on_configure(question, content, happened);
                    None
                }
                signal::DISCONNECT => self.on_disconnect(question, content),
                signal::ECHO => {
                    self.say(signal::ECHO_ANSWER, question, content);
                    None
                }
                signal::INFORMATION => {
                    self.on_information(question, content);
                    None
                }
                // Answers to what is never asked.
                signal::ECHO_ANSWER | signal::INFORMATION_ANSWER => None,
                _ => {
                    self.say(signal::REJECT, question, &NOT_UNDERSTOOD.to_le_bytes());
                    None
                }
            };
            if let Some(index) = closed {
                happened.push(Happened::Closed(self.all.remove(index).service));
            }
        }
    }

    /// The device has answered something. Returns the channel that is over with
    /// that.
    ///
    /// An answer counts only if it has the number of what was asked last about a
    /// channel, and fits to that: all others are answers to nothing.
    fn on_answer(&mut self, code: u8, question: u8, content: &[u8], happened: &mut Vec<Happened>) -> Option<usize> {
        let is_waiting = |state| matches!(state, State::Asked | State::Configuring { .. } | State::Closing);
        let index = self.all.iter().position(|channel| channel.question == question && is_waiting(channel.state))?;
        let mut reader = Reader::new(content);
        match (code, self.all[index].state) {
            (signal::REJECT, _) => Some(index),
            (signal::CONNECT_ANSWER, State::Asked) => {
                let (theirs, ours, result) = (reader.number()?, reader.number()?, reader.number()?);
                if ours != self.all[index].ours {
                    return None;
                }
                match result {
                    connect::DONE if theirs >= FIRST_CHANNEL && self.all.iter().all(|channel| channel.theirs != theirs) => {
                        self.all[index].theirs = theirs;
                        self.configure(index);
                        None
                    }
                    connect::PENDING => None,
                    _ => Some(index),
                }
            }
            (signal::CONFIGURE_ANSWER, State::Configuring { device_agreed: false, we_agreed }) => {
                let (ours, flags, result) = (reader.number()?, reader.number()?, reader.number()?);
                if ours != self.all[index].ours {
                    return None;
                }
                match result {
                    configure::PENDING => None,
                    // There is more of the answer than has room in it. The rest comes
                    // when it is asked for again.
                    _ if flags & configure::CONTINUES != 0 => {
                        self.configure(index);
                        None
                    }
                    configure::DONE => {
                        self.set_configured(index, true, we_agreed, happened);
                        None
                    }
                    // Nothing special was asked for, so there is nothing to give
                    // way in. Some devices still want to hear it twice.
                    _ if !self.all[index].asked_again => {
                        self.all[index].asked_again = true;
                        self.configure(index);
                        None
                    }
                    _ => Some(index),
                }
            }
            (signal::DISCONNECT_ANSWER, State::Closing) => Some(index),
            _ => None,
        }
    }

    /// Says how this end wants to use a channel: as it is without a word. That
    /// takes frames of 672 bytes and does not repeat anything, since the
    /// connection itself loses nothing.
    fn configure(&mut self, index: usize) {
        // The flags are zero: there is no more.
        let question = self.ask(signal::CONFIGURE, &[self.all[index].theirs.to_le_bytes(), [0, 0]].concat());
        let channel = &mut self.all[index];
        channel.question = question;
        if !matches!(channel.state, State::Configuring { .. }) {
            channel.state = State::Configuring {
                device_agreed: false,
                we_agreed: false,
            };
        }
    }

    fn set_configured(&mut self, index: usize, device_agreed: bool, we_agreed: bool, happened: &mut Vec<Happened>) {
        let channel = &mut self.all[index];
        if device_agreed && we_agreed {
            channel.state = State::Open;
            happened.push(Happened::Opened(channel.service));
        } else {
            channel.state = State::Configuring { device_agreed, we_agreed };
        }
    }

    /// The device asks for a channel.
    fn on_connect(&mut self, question: u8, content: &[u8]) {
        let mut reader = Reader::new(content);
        let (Some(service), Some(theirs)) = (reader.number(), reader.number()) else {
            return self.say(signal::REJECT, question, &NOT_UNDERSTOOD.to_le_bytes());
        };
        let service = match service {
            // Nothing here answers a device that asks what this computer can do.
            number if number == Service::Control as u16 => Service::Control,
            number if number == Service::Interrupt as u16 => Service::Interrupt,
            _ => return self.answer_connect(question, 0, theirs, connect::NO_SUCH_SERVICE),
        };
        if theirs < FIRST_CHANNEL {
            return self.answer_connect(question, 0, theirs, connect::BAD_NUMBER);
        }
        if self.all.iter().any(|channel| channel.theirs == theirs) {
            return self.answer_connect(question, 0, theirs, connect::NUMBER_IN_USE);
        }
        // Also if both ends ask for the same one at the same time: the one that
        // was asked for from here goes on.
        if self.is_there(service) {
            return self.answer_connect(question, 0, theirs, connect::NO_ROOM);
        }
        let ours = self.new_number();
        self.all.push(Channel::new(service, ours, theirs, State::Held { question }, 0));
        if self.is_trusted {
            self.accept(self.all.len() - 1, question);
        } else {
            self.answer_connect(question, ours, theirs, connect::PENDING);
        }
    }

    fn accept(&mut self, index: usize, question: u8) {
        self.answer_connect(question, self.all[index].ours, self.all[index].theirs, connect::DONE);
        self.configure(index);
    }

    fn answer_connect(&mut self, question: u8, ours: u16, theirs: u16, result: u16) {
        let status = if result == connect::PENDING { connect::UNTIL_PROVEN } else { 0 };
        let content = [ours, theirs, result, status].map(u16::to_le_bytes).concat();
        self.say(signal::CONNECT_ANSWER, question, &content);
    }

    /// The device says how it wants to use a channel. It may do so again at any
    /// time.
    fn on_configure(&mut self, question: u8, content: &[u8], happened: &mut Vec<Happened>) {
        let mut reader = Reader::new(content);
        let (Some(ours), Some(flags)) = (reader.number(), reader.number()) else {
            return self.say(signal::REJECT, question, &NOT_UNDERSTOOD.to_le_bytes());
        };
        let can_be = |state| matches!(state, State::Configuring { .. } | State::Open);
        let Some(index) = self.all.iter().position(|channel| channel.ours == ours && can_be(channel.state)) else {
            return self.reject_channel(question, ours, 0);
        };
        let wishes = Wishes::read(reader.rest());
        let (result, options) = wishes.answer();
        let continues = flags & configure::CONTINUES;
        let head = [self.all[index].theirs, continues, result].map(u16::to_le_bytes).concat();
        self.say(signal::CONFIGURE_ANSWER, question, &[head, options].concat());
        if result != configure::DONE {
            return;
        }
        if let Some(most) = wishes.longest {
            self.all[index].most = most;
        }
        if continues == 0
            && let State::Configuring { device_agreed, .. } = self.all[index].state
        {
            self.set_configured(index, device_agreed, true, happened);
        }
    }

    fn reject_channel(&mut self, question: u8, ours: u16, theirs: u16) {
        self.say(signal::REJECT, question, &[NO_SUCH_CHANNEL, ours, theirs].map(u16::to_le_bytes).concat());
    }

    /// The device ends a channel. Returns which one.
    fn on_disconnect(&mut self, question: u8, content: &[u8]) -> Option<usize> {
        let mut reader = Reader::new(content);
        let (ours, theirs) = (reader.number()?, reader.number()?);
        let Some(index) = self.all.iter().position(|channel| channel.ours == ours) else {
            self.reject_channel(question, ours, theirs);
            return None;
        };
        // One that names only this end rightly gets no answer at all. So the
        // specification wants it.
        if self.all[index].theirs != theirs {
            return None;
        }
        self.say(signal::DISCONNECT_ANSWER, question, content.get(..4)?);
        Some(index)
    }

    /// The device asks what this end can do. It can do what everybody can.
    fn on_information(&mut self, question: u8, content: &[u8]) {
        const FEATURES: u16 = 2;
        const NOT_SUPPORTED: u16 = 1;
        let Some(what) = Reader::new(content).number() else {
            return self.say(signal::REJECT, question, &NOT_UNDERSTOOD.to_le_bytes());
        };
        let answer = match what {
            // Done, and four bytes without a bit set.
            FEATURES => [what, 0, 0, 0].map(u16::to_le_bytes).concat(),
            _ => [what, NOT_SUPPORTED].map(u16::to_le_bytes).concat(),
        };
        self.say(signal::INFORMATION_ANSWER, question, &answer);
    }
}

impl Channel {
    fn new(service: Service, ours: u16, theirs: u16, state: State, question: u8) -> Self {
        Self {
            service,
            ours,
            theirs,
            state,
            question,
            most: MAX_FRAME_BYTES as u16,
            asked_again: false,
        }
    }
}

/// How a device wants to use a channel.
#[derive(Debug, Default)]
struct Wishes {
    /// The longest frame it takes.
    longest: Option<u16>,
    /// It wants frames to be numbered and repeated.
    repeats: bool,
    /// The options that are not known here, as they came.
    unknown: Vec<u8>,
    /// An option is not as long as it must be, or ends too soon: nothing can be
    /// said about it but no.
    is_damaged: bool,
}

impl Wishes {
    fn read(options: &[u8]) -> Self {
        let mut wishes = Self::default();
        let mut reader = Reader::new(options);
        while let Some(kind) = reader.byte() {
            let Some(value) = reader.byte().and_then(|length| reader.take(length.into())) else {
                wishes.is_damaged = true;
                break;
            };
            match (kind & !option::HINT, value) {
                (option::LONGEST, &[low, high]) => wishes.longest = Some(u16::from_le_bytes([low, high])),
                (option::REPETITION, &[mode, ..]) => wishes.repeats = mode != 0,
                (option::LONGEST | option::REPETITION, _) => wishes.is_damaged = true,
                // How long it keeps what it cannot send, how evenly it sends,
                // and a sum over frames, which only numbered ones have: its own
                // business.
                (option::FLUSH_TIME | option::QUALITY | option::CHECKSUM, _) => {}
                _ if kind & option::HINT != 0 => {}
                // All of them are named. If there is no room for one, the device hears of
                // it when it asks again; if there is none for the very first, the answer is
                // the plain no.
                _ if wishes.unknown.len() + 2 + value.len() <= MAX_UNKNOWN_BYTES => {
                    wishes.unknown.extend([kind, value.len() as u8]);
                    wishes.unknown.extend_from_slice(value);
                }
                _ => wishes.is_damaged |= wishes.unknown.is_empty(),
            }
        }
        wishes
    }

    /// The answer: the result, and the options that belong to it.
    fn answer(&self) -> (u16, Vec<u8>) {
        if self.is_damaged {
            return (configure::REJECTED, Vec::new());
        }
        if !self.unknown.is_empty() {
            return (configure::UNKNOWN, self.unknown.clone());
        }
        let mut better = Vec::new();
        if self.longest.is_some_and(|longest| longest < LEAST_MOST) {
            let [low, high] = LEAST_MOST.to_le_bytes();
            better.extend([option::LONGEST, 2, low, high]);
        }
        if self.repeats {
            // The plain mode, in which the other eight bytes mean nothing.
            better.extend([option::REPETITION, 9, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        }
        let result = if better.is_empty() { configure::DONE } else { configure::NOT_ACCEPTABLE };
        (result, better)
    }
}
