//! A connection to a device, from the call to its end.

use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::fmt;

use duffos_hid::Role;
use zeroize::Zeroizing;

use crate::acl::{self, Frames};
use crate::address::Address;
use crate::bond::Bond;
use crate::hci::{Command, Features, Paging, Status};
use crate::hidp::{self, Protocol, Word};
use crate::l2cap::{Channels, Happened, Service};
use crate::sdp::{Question, Record, Step};

use super::pairing::Verdict;
use super::{Host, News, Out};

/// The most devices that can be connected. The radio has no room for more.
const MAX_LINKS: usize = 7;
/// The most devices that are remembered.
pub const MAX_KNOWN: usize = 32;

/// How long the steps of a connection may take, in milliseconds. A device that
/// does not go on in this time is let go.
///
/// The adapter calls for about five seconds and says then that nobody answers.
const CALL_MS: u64 = 20_000;
const ACCEPT_MS: u64 = 10_000;
/// Somebody may have to find six digits on a keyboard. The adapters end it after
/// thirty seconds.
const PROVE_MS: u64 = 60_000;
const ENCRYPT_MS: u64 = 10_000;
const ASK_MS: u64 = 20_000;
const OPEN_MS: u64 = 15_000;
/// How long a device that has called gets to open its channels itself, as it
/// should.
const OPEN_ITSELF_MS: u64 = 3000;
/// How long to wait for the end of a connection: until it is ended if the channels are
/// closed first, one after the other, and until it is forgotten. A device that sleeps
/// between two reports hears of it only when it wakes up.
const SAY_GOODBYE_MS: u64 = 2000;
/// How long the last answer gets to reach the device before the connection is ended.
const LAST_ANSWER_MS: u64 = 200;
const LEAVE_MS: u64 = 5000;

/// If both ends begin with the same at the same moment, both may have to stop. How
/// often it is tried again, and after what time.
const MAX_COLLISIONS: u8 = 5;
const COLLISION_MS: u64 = 200;
/// A device that is busy is told again after this time.
const BUSY_MS: u64 = 200;
/// Both ends have begun it, or the other one is at it: it encrypts already, or the
/// two are just changing places. The first one also comes if the adapter itself has not
/// yet ended what it did before.
const COLLISIONS: [Status; 5] = [Status(0x0C), Status(0x23), Status(0x24), Status(0x2A), Status(0x32)];

/// The shortest key that is taken, in bytes. Somebody on the way can talk two
/// adapters into using fewer, down to one.
const LEAST_KEY_BYTES: u8 = 7;

/// A device that does not come back by itself is called: at once, and then after
/// pauses that become longer.
const FIRST_PAUSE_MS: u64 = 2000;
const LONGEST_PAUSE_MS: u64 = 5 * 60 * 1000;
/// That a device is not who it says it is, or cannot be used, is told once in this
/// time. Somebody can try it again and again.
const TOLD_FOR_MS: u64 = 60_000;

/// After how long without a sign of a device the connection is over, in units of
/// 0.625 ms: two seconds, unless the device wishes something else, within limits. An
/// adapter waits for twenty by itself, and all that time a key would repeat that was
/// down when the device went out of reach.
const LOST_AFTER: u16 = 3200;
const LOST_AFTER_AT_LEAST: u16 = 1600;
const LOST_AFTER_AT_MOST: u16 = 16_000;

/// More packets than this do not wait to be sent to a device. One that asks and
/// asks and takes no answers gets there.
const MAX_WAITING_PACKETS: usize = 64;
/// Data can be handed over before the adapter has said that there is a
/// connection, since the two come on different ways. So many packets of it are
/// kept.
const MAX_EARLY_PACKETS: usize = 8;

/// Why a device was not paired, or why a connection was ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// It does not answer, or has stopped in the middle.
    NoAnswer,
    /// The connection is gone: the device is too far away, or has no power.
    Lost,
    /// The device has ended it, mostly because it was switched off.
    Ended,
    /// The device refuses.
    Declined,
    /// The number typed on it was wrong, or the two numbers were not the same, or
    /// the device did not go along.
    WrongCode,
    /// It says that it does not know this computer any more. It has to be
    /// forgotten here, too, and paired again.
    ForgotUs,
    /// It does not have the key: it is not the device that it says it is.
    Impostor,
    /// The connection cannot be encrypted, or not well enough.
    NotEncrypted,
    /// It is no keyboard, no mouse and nothing of that kind.
    NoInputDevice,
    /// Nobody can tell what its reports mean, or it does not follow the rules.
    NotUsable,
    /// The user did not want it.
    ByUser,
    /// The adapter is off, or was started again.
    AdapterOff,
    /// Another device is being paired.
    Busy,
    /// It is paired already.
    AlreadyPaired,
    /// There are as many devices as there can be.
    TooMany,
    /// It only speaks Bluetooth Low Energy, which this computer does not.
    LowEnergy,
    /// Something else, in the words of the adapter.
    Other(Status),
}

impl Why {
    /// What an error of the adapter means for a device.
    fn from_status(status: Status, is_pairing: bool) -> Self {
        match status.0 {
            0x04 | 0x10 | 0x22 | 0x3E => Self::NoAnswer,
            0x05 | 0x06 if is_pairing => Self::WrongCode,
            0x05 => Self::Impostor,
            0x06 => Self::ForgotUs,
            0x08 => Self::Lost,
            0x0D..=0x0F | 0x17 | 0x18 | 0x37 | 0x38 => Self::Declined,
            0x13..=0x15 => Self::Ended,
            0x25 | 0x2F => Self::NotEncrypted,
            _ => Self::Other(status),
        }
    }

    /// What the device is told when the connection is ended for this reason.
    fn status(self) -> Status {
        match self {
            Self::WrongCode | Self::ForgotUs | Self::Impostor | Self::NotEncrypted => Status::NOT_PROVEN,
            _ => Status::ENDED,
        }
    }

    /// Whether the user should hear of it even if nothing was lost with it. The
    /// others pass by themselves: a device is far away, or asleep.
    fn is_to_be_told(self) -> bool {
        matches!(self, Self::ForgotUs | Self::Impostor | Self::NotEncrypted | Self::NotUsable)
    }
}

impl fmt::Display for Why {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoAnswer => "it does not answer",
            Self::Lost => "the connection was lost",
            Self::Ended => "it has ended the connection",
            Self::Declined => "it refuses",
            Self::WrongCode => "the number was not the right one, or it refuses",
            Self::ForgotUs => "it does not know this computer any more",
            Self::Impostor => "it does not have the key, so it is another device",
            Self::NotEncrypted => "the connection cannot be encrypted",
            Self::NoInputDevice => "it is no keyboard and no mouse",
            Self::NotUsable => "nobody can tell what its reports mean",
            Self::ByUser => "the user did not want it",
            Self::AdapterOff => "the adapter is off",
            Self::Busy => "another device is being paired",
            Self::AlreadyPaired => "it is paired already",
            Self::TooMany => "there are too many devices",
            Self::LowEnergy => "it only speaks Bluetooth Low Energy",
            Self::Other(status) => return status.fmt(f),
        })
    }
}

/// How far a connection has come. The steps follow each other in this order, and
/// nothing a device says makes it skip one: before [`Stage::Asking`] it has not
/// shown who it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Stage {
    /// The adapter calls the device.
    Calling,
    /// The device has called and was accepted.
    Accepting,
    /// The two ends show each other that they have the same key, or make one.
    Proving,
    Encrypting,
    /// The adapter was asked how long the key is.
    Measuring,
    /// The device is asked what it is.
    Asking,
    /// The device is known, and the user is asked whether it is to be used although
    /// nobody can say whether it is the right one.
    Doubted,
    /// The two channels of a keyboard or a mouse come about, asked for by this end
    /// or by the device. Between the two the device is told to send plain reports, if it
    /// is used with those.
    Opening { by_us: bool },
    Working,
    /// It is over, and that was told. Now the connection has to go: first the channels,
    /// if somebody closes them one after the other, and then all of it.
    Leaving { is_ending: bool },
}

/// How often something was tried again that the device can begin as well, or for which
/// the adapter was not free. A keyboard that has called mostly begins by itself.
#[derive(Debug, Default)]
struct Attempt {
    collisions: u8,
    /// When it is tried again, and what the adapter is told then.
    again: Option<(u64, Command)>,
}

impl Attempt {
    /// Whether it is tried again after this error.
    fn is_repeated(&mut self, status: Status, now: u64, command: Command) -> bool {
        let is_collision = COLLISIONS.contains(&status) && self.collisions < MAX_COLLISIONS;
        if is_collision {
            self.collisions += 1;
            self.again = Some((now.saturating_add(COLLISION_MS), command));
        }
        is_collision
    }
}

/// Whether a device has agreed to send plain reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Plain {
    /// It is to be told so, not before this time.
    From(u64),
    Asked,
    Agreed,
}

/// A connection.
#[derive(Debug)]
pub(super) struct Link {
    pub(super) address: Address,
    /// How the adapter calls it, as soon as it is there.
    pub(super) handle: Option<u16>,
    pub(super) stage: Stage,
    /// When this stage has to be over.
    until: u64,
    /// What is tried again in this stage.
    attempt: Attempt,
    /// The device was called from here, and did not call.
    is_ours: bool,
    is_encrypted: bool,
    /// It was encrypted and is not for the moment. Until when it has to be again.
    /// Nothing is said or heard on it before that.
    encrypted_by: Option<u64>,
    /// The adapter will report that a connection has failed which nobody waits for: a
    /// call from the device that was refused while it was being called from here, or the
    /// call from here that was given up because the device called itself.
    is_failure_expected: bool,
    plain: Plain,
    /// The device has ended it for good and waits for this end to close the channels.
    is_unplugged: bool,
    frames: Frames,
    channels: Channels,
    question: Question,
    /// Packets that wait until the adapter has room, and how many it has.
    waiting: VecDeque<Vec<u8>>,
    in_adapter: usize,
}

impl Link {
    fn new(address: Address, stage: Stage, until: u64) -> Self {
        Self {
            address,
            handle: None,
            is_ours: stage == Stage::Calling,
            stage,
            until,
            attempt: Attempt::default(),
            is_encrypted: false,
            encrypted_by: None,
            is_failure_expected: false,
            plain: Plain::From(0),
            is_unplugged: false,
            frames: Frames::default(),
            channels: Channels::new(),
            question: Question::default(),
            waiting: VecDeque::new(),
            in_adapter: 0,
        }
    }

    pub(super) fn is_leaving(&self) -> bool {
        matches!(self.stage, Stage::Leaving { .. })
    }
}

/// A device that was paired, and when it is to be called.
#[derive(Debug)]
pub(super) struct Known {
    pub(super) bond: Bond,
    call_at: u64,
    pause: u64,
    /// Nothing is told about it before this time.
    told_until: u64,
    /// The user has ended the connection and does not want it for now.
    is_put_away: bool,
    /// The user wants it now, and hears what becomes of that.
    is_asked_for: bool,
}

impl Known {
    pub(super) fn new(bond: Bond, now: u64) -> Self {
        Self {
            bond,
            call_at: now,
            pause: FIRST_PAUSE_MS,
            told_until: 0,
            is_put_away: false,
            is_asked_for: false,
        }
    }
}

impl Host {
    /// The devices that were paired.
    pub fn bonds(&self) -> impl Iterator<Item = &Bond> {
        self.known.iter().map(|known| &known.bond)
    }

    /// Whether a device is connected and its reports come.
    pub fn is_connected(&self, address: Address) -> bool {
        self.link_to(address).is_some_and(|index| self.links[index].stage == Stage::Working)
    }

    /// Whether a connection comes about or goes, or is not encrypted for the moment. Much of
    /// that is tried again after a fifth of a second.
    pub fn is_connecting(&self) -> bool {
        self.links.iter().any(|link| link.stage != Stage::Working || link.encrypted_by.is_some())
    }

    pub(super) fn link_to(&self, address: Address) -> Option<usize> {
        self.links.iter().position(|link| link.address == address)
    }

    fn link_with(&self, handle: u16) -> Option<usize> {
        self.links.iter().position(|link| link.handle == Some(handle))
    }

    pub(super) fn known(&self, address: Address) -> Option<&Known> {
        self.known.iter().find(|known| known.bond.address == address)
    }

    fn known_mut(&mut self, address: Address) -> Option<&mut Known> {
        self.known.iter_mut().find(|known| known.bond.address == address)
    }

    pub(super) fn is_calling(&self) -> bool {
        self.links.iter().any(|link| link.stage == Stage::Calling)
    }

    /// Whether there is room for one connection more.
    pub(super) fn has_room(&self) -> bool {
        self.links.len() < MAX_LINKS
    }

    fn set_stage(&mut self, index: usize, stage: Stage, ms: u64) {
        let until = self.after(ms);
        let link = &mut self.links[index];
        (link.stage, link.until, link.attempt) = (stage, until, Attempt::default());
    }

    /// Remembers a device from an earlier time, or a new key of one. If it is being
    /// paired right now, the key from before is worth nothing.
    pub(super) fn know(&mut self, bond: Bond) {
        let now = self.now;
        if self.is_pairing(bond.address) {
            return;
        }
        if let Some(known) = self.known_mut(bond.address) {
            known.bond = bond;
        } else if self.known.len() < MAX_KNOWN {
            self.known.push(Known::new(bond, now));
        }
    }

    pub(super) fn call(&mut self, address: Address, paging: Paging) {
        self.links.push(Link::new(address, Stage::Calling, self.after(CALL_MS)));
        self.tell(Command::Call {
            address,
            paging,
            may_switch: self.features.has(Features::ROLE_SWITCH),
        });
    }

    /// Lets devices call if there is one that may, and calls those that do not
    /// come by themselves.
    pub(super) fn links_on(&mut self) {
        let may_call = !self.known.is_empty();
        if self.may_call != may_call {
            self.may_call = may_call;
            self.tell(Command::AllowCalls(may_call));
        }
        // An adapter does one after the other: it cannot look for devices and call
        // one.
        if self.is_busy_with_radio() || !self.has_room() {
            return;
        }
        if self.scan.is_next() && !self.known.iter().any(|known| known.is_asked_for) {
            return;
        }
        let is_due = |known: &&Known| {
            let comes_by_itself = known.bond.record.calls_back || known.is_put_away;
            (known.is_asked_for || !comes_by_itself && self.is_past(known.call_at)) && self.link_to(known.bond.address).is_none()
        };
        // The one that the user wants, or else the one that has waited longest: the
        // others may be away, and one of them is always due.
        let next = self.known.iter().filter(is_due).min_by_key(|known| (!known.is_asked_for, known.call_at));
        if let Some(address) = next.map(|known| known.bond.address) {
            self.scan.put_off();
            self.call(address, Paging::default());
        }
    }

    /// Ends every stage whose time is over.
    pub(super) fn end_stages(&mut self) {
        // From behind, since a link can go while it is looked at.
        for index in (0..self.links.len()).rev() {
            let now = self.now;
            if let Some((_, command)) = self.links[index].attempt.again.take_if(|(at, _)| *at <= now) {
                self.tell(command);
            }
            // It can be time to tell the device something again.
            self.after_channels(index);
            let link = &self.links[index];
            if !link.is_leaving() && link.encrypted_by.is_some_and(|until| self.is_past(until)) {
                self.leave(index, Why::NotEncrypted);
                continue;
            }
            if !self.is_past(link.until) {
                continue;
            }
            match self.links[index].stage {
                Stage::Working => {}
                Stage::Opening { by_us: false } => self.open_channels(index),
                // The channels were to be closed first, and are not.
                Stage::Leaving { is_ending: false } => self.end_link(index, Status::ENDED),
                // The adapter has not said that it is over. That is all that can
                // be done; should it still be there, it is unknown from now on.
                Stage::Leaving { is_ending: true } => self.remove_link(index),
                _ => self.leave(index, Why::NoAnswer),
            }
        }
    }

    /// A device calls. Only one that was paired is let in.
    pub(super) fn on_called(&mut self, address: Address, is_for_data: bool) {
        let there = self.link_to(address);
        let is_called = there.is_some_and(|index| self.links[index].stage == Stage::Calling);
        let refusal = if self.known(address).is_none() || !self.is_on() {
            Some(Status::NOT_WANTED)
        } else if !is_for_data || there.is_some() && !is_called || there.is_none() && !self.has_room() {
            Some(Status::NO_ROOM)
        } else {
            None
        };
        if let Some(why) = refusal {
            if let Some(index) = there {
                self.links[index].is_failure_expected |= is_for_data;
            }
            return self.tell(Command::Refuse { address, why });
        }
        if let Some(index) = there {
            // It is being called, and somebody has used it in the meantime: it calls and
            // does not listen any more. The call from here is given up for the one that is
            // there.
            self.set_stage(index, Stage::Accepting, ACCEPT_MS);
            let link = &mut self.links[index];
            (link.is_ours, link.is_failure_expected) = (false, true);
            self.tell(Command::CallCancel(address));
        } else {
            self.links.push(Link::new(address, Stage::Accepting, self.after(ACCEPT_MS)));
        }
        self.tell(Command::Accept {
            address,
            as_central: self.features.has(Features::ROLE_SWITCH),
        });
    }

    pub(super) fn on_connected(&mut self, address: Address, is_for_data: bool, handle: Result<u16, Status>, is_encrypted: bool) {
        let expected = self.links.iter().position(|link| link.address == address && link.handle.is_none());
        match (expected, handle) {
            (Some(index), Err(_)) if core::mem::take(&mut self.links[index].is_failure_expected) => {}
            (_, Err(status)) => self.on_no_connection(address, status),
            (Some(index), Ok(handle)) if is_for_data => {
                // An adapter gives a number to another connection only after the
                // first one has gone.
                if let Some(old) = self.link_with(handle) {
                    self.tell_end(old, Why::Lost);
                    self.links[old].handle = None;
                    self.set_stage(old, Stage::Leaving { is_ending: true }, 0);
                }
                self.links[index].handle = Some(handle);
                // Devices of the old kind can see to that before they are done.
                self.links[index].is_encrypted = is_encrypted;
                if self.links[index].is_leaving() {
                    // It was not wanted any more, and came about all the same.
                    return self.end_link(index, Status::ENDED);
                }
                self.prove(index, handle);
                self.on_early_packets(handle);
            }
            // Nobody has asked for this one.
            (_, Ok(handle)) => self.tell(Command::Disconnect {
                handle,
                why: Status::ENDED,
            }),
        }
    }

    /// The call for a device was given up too late, or was never begun: no failure of it
    /// will be reported.
    pub(super) fn on_nothing_to_cancel(&mut self, address: Address) {
        if let Some(index) = self.link_to(address) {
            self.links[index].is_failure_expected = false;
        }
    }

    /// The adapter does not begin a call.
    pub(super) fn on_call_refused(&mut self, address: Address, status: Status, call: Command) {
        let now = self.now;
        let link = self.link_to(address).map(|index| &mut self.links[index]);
        let is_repeated = link.is_some_and(|link| link.stage == Stage::Calling && link.attempt.is_repeated(status, now, call));
        if !is_repeated {
            self.on_no_connection(address, status);
        }
    }

    /// Somebody has to type something on a device before its connection is there.
    pub(super) fn give_time_to_type(&mut self, address: Address) {
        if let Some(index) = self.link_to(address).filter(|&index| self.links[index].stage == Stage::Calling) {
            self.set_stage(index, Stage::Calling, PROVE_MS);
        }
    }

    /// Has the two ends show who they are. The adapter asks for the key then.
    fn prove(&mut self, index: usize, handle: u16) {
        self.set_stage(index, Stage::Proving, PROVE_MS);
        self.tell(Command::Prove { handle });
    }

    pub(super) fn on_proven(&mut self, handle: u16, result: Result<(), Status>) {
        let Some(index) = self.link_with(handle) else { return };
        let link = &mut self.links[index];
        if link.stage != Stage::Proving {
            return;
        }
        let address = link.address;
        match result {
            Err(status) if link.attempt.is_repeated(status, self.now, Command::Prove { handle }) => {}
            Err(status) => self.leave(index, Why::from_status(status, self.is_pairing(address))),
            // A device that is being paired and no key was made: the adapter had
            // one from before, which nobody here knows.
            Ok(()) if self.is_pairing(address) && !self.has_new_key() => self.leave(index, Why::WrongCode),
            Ok(()) if self.links[index].is_encrypted => self.measure(index),
            Ok(()) => {
                self.set_stage(index, Stage::Encrypting, ENCRYPT_MS);
                self.tell(Command::Encrypt { handle });
            }
        }
    }

    pub(super) fn on_encrypted(&mut self, handle: u16, result: Result<bool, Status>) {
        let Some(index) = self.link_with(handle) else { return };
        let is_on = match result {
            Ok(is_on) => is_on,
            Err(status) => {
                // Only the wish from here has failed, and nothing was changed. The device can have
                // begun it, too, and perhaps it is encrypted already.
                let link = &mut self.links[index];
                if link.stage == Stage::Encrypting && !link.attempt.is_repeated(status, self.now, Command::Encrypt { handle }) {
                    self.leave(index, Why::NotEncrypted);
                }
                return;
            }
        };
        self.links[index].is_encrypted = is_on;
        match self.links[index].stage {
            Stage::Encrypting if is_on => self.measure(index),
            Stage::Encrypting => self.leave(index, Why::NotEncrypted),
            // The device has begun it. It has not shown yet who it is.
            Stage::Proving | Stage::Leaving { .. } => {}
            // Two ends of which one is older than Bluetooth 2.1 have to stop it to
            // change places, and nobody says that this is why.
            _ if !is_on => {
                self.links[index].encrypted_by = Some(self.after(ENCRYPT_MS));
                self.drop_early_packets(handle);
            }
            // The key can be another one now, and a shorter one.
            _ if self.links[index].encrypted_by.is_some() => self.tell(Command::ReadKeySize { handle }),
            _ => {}
        }
    }

    fn measure(&mut self, index: usize) {
        if let Some(handle) = self.links[index].handle {
            self.set_stage(index, Stage::Measuring, ENCRYPT_MS);
            self.tell(Command::ReadKeySize { handle });
        }
    }

    /// The adapter has said how many bytes of the key are secret. `None` if it
    /// does not know the question, which came up with Bluetooth 3.0.
    pub(super) fn on_key_size(&mut self, handle: u16, bytes: Option<u8>) {
        let Some(index) = self.link_with(handle) else { return };
        let link = &mut self.links[index];
        if link.is_leaving() || !link.is_encrypted {
            return;
        }
        if bytes.is_some_and(|bytes| bytes < LEAST_KEY_BYTES) {
            return self.leave(index, Why::NotEncrypted);
        }
        link.encrypted_by = None;
        if link.stage == Stage::Measuring {
            self.on_proven_and_encrypted(index);
        }
        self.on_early_packets(handle);
    }

    /// From here on a device is who it says it is, and nobody can listen.
    fn on_proven_and_encrypted(&mut self, index: usize) {
        self.links[index].channels.trust();
        if self.is_pairing(self.links[index].address) {
            self.set_stage(index, Stage::Asking, ASK_MS);
            self.links[index].channels.open(Service::Discovery);
            self.ask_for_missing_name();
        } else if self.links[index].is_ours {
            self.open_channels(index);
        } else {
            self.let_open(index);
        }
    }

    /// Whether a device is connected that has shown its key.
    pub(super) fn has_proven(&self, address: Address) -> bool {
        let is_after = |stage: &Stage| matches!(stage, Stage::Opening { .. } | Stage::Working);
        self.link_to(address).is_some_and(|index| is_after(&self.links[index].stage))
    }

    /// Changes what is remembered of a device, and tells it.
    pub(super) fn change_bond(&mut self, address: Address, change: impl FnOnce(&mut Bond)) {
        if let Some(known) = self.known_mut(address) {
            change(&mut known.bond);
            let bond = known.bond.clone();
            self.news.push_back(News::Paired(bond));
        }
    }

    /// Asks for the two channels.
    fn open_channels(&mut self, index: usize) {
        self.set_stage(index, Stage::Opening { by_us: true }, OPEN_MS);
        self.after_channels(index);
    }

    /// Gives the device time to open the two channels itself, or to close the one on
    /// which it was asked what it is.
    fn let_open(&mut self, index: usize) {
        self.set_stage(index, Stage::Opening { by_us: false }, OPEN_ITSELF_MS);
        self.after_channels(index);
    }

    /// Goes on with the channels: the one for speaking first; on that one the device is
    /// told to send plain reports, if it is used with those; and then the one for reports
    /// (Human Interface Device Profile, 5.2.2).
    fn after_channels(&mut self, index: usize) {
        let Stage::Opening { by_us } = self.links[index].stage else { return };
        let Some((protocol, _)) = self.use_of(self.links[index].address) else {
            return self.leave(index, Why::NotUsable);
        };
        let now = self.now;
        let link = &mut self.links[index];
        let next = if !link.channels.is_open(Service::Control) {
            Service::Control
        } else if protocol == Protocol::Boot && link.plain != Plain::Agreed {
            if matches!(link.plain, Plain::From(at) if at <= now) {
                link.plain = Plain::Asked;
                link.channels.send(Service::Control, hidp::use_boot_protocol());
            }
            return;
        } else if !link.channels.is_open(Service::Interrupt) {
            Service::Interrupt
        } else {
            return self.work(index);
        };
        if by_us {
            link.channels.open(next);
        }
    }

    /// What a device that was paired is used as.
    fn use_of(&self, address: Address) -> Option<(Protocol, Vec<Role>)> {
        let bond = &self.known(address)?.bond;
        hidp::choose(&bond.record, bond.class.kind())
    }

    /// The device can be used from now on.
    fn work(&mut self, index: usize) {
        let address = self.links[index].address;
        let Some((protocol, roles)) = self.use_of(address) else {
            return self.leave(index, Why::NotUsable);
        };
        self.set_stage(index, Stage::Working, 0);
        if let Some(known) = self.known_mut(address) {
            known.pause = FIRST_PAUSE_MS;
            known.told_until = 0;
            (known.is_put_away, known.is_asked_for) = (false, false);
        }
        self.news.push_back(News::Connected { address, protocol, roles });
        self.end_after_silence(index);
    }

    /// Tells the adapter after how long without a sign of a device the connection is
    /// over. Only the end that leads may do that; the adapter refuses it otherwise.
    fn end_after_silence(&mut self, index: usize) {
        let Link { address, handle: Some(handle), .. } = self.links[index] else { return };
        if self.ends_after_silence {
            let wish = self.known(address).and_then(|known| known.bond.record.lost_after).filter(|&slots| slots != 0);
            let slots = wish.map_or(LOST_AFTER, |slots| slots.clamp(LOST_AFTER_AT_LEAST, LOST_AFTER_AT_MOST));
            self.tell(Command::EndAfterSilence { handle, slots });
        }
    }

    /// The adapter says nothing to that. It is not told again.
    pub(super) fn on_no_end_after_silence(&mut self) {
        self.ends_after_silence = false;
        self.waiting.retain(|command| !matches!(command, Command::EndAfterSilence { .. }));
    }

    /// The two ends have changed places. With that the time is the usual one again.
    pub(super) fn on_places_changed(&mut self, address: Address, is_leading: bool) {
        if let Some(index) = self.link_to(address).filter(|&index| is_leading && self.links[index].stage == Stage::Working) {
            self.end_after_silence(index);
        }
    }

    /// Takes a packet of data.
    pub(super) fn on_packet(&mut self, packet: Zeroizing<Vec<u8>>) {
        let Some(read) = acl::read(&packet) else { return };
        let Some(index) = self.link_with(read.handle) else {
            // Perhaps it belongs to a connection that comes about right now.
            if self.early.len() < MAX_EARLY_PACKETS && self.links.iter().any(|link| link.handle.is_none()) {
                self.early.push(packet);
            }
            return;
        };
        let link = &mut self.links[index];
        if link.stage == (Stage::Leaving { is_ending: true }) {
            return;
        }
        if link.encrypted_by.is_some() {
            // It is encrypted again, and the adapter is being asked how long the key is. What
            // is said until it answers must not be lost: it can be that a key was let go.
            if link.is_encrypted && self.early.len() < MAX_EARLY_PACKETS {
                self.early.push(packet);
            }
            return;
        }
        let Some((channel, content)) = link.frames.add(&read) else { return };
        let happened = link.channels.frame(channel, content);
        for what in happened {
            // Any of it can be the end of the connection.
            match self.link_with(read.handle) {
                Some(index) if !self.links[index].is_leaving() => self.on_channel(index, what),
                _ => break,
            }
        }
        if let Some(index) = self.link_with(read.handle) {
            self.say_goodbye(index);
        }
    }

    /// Goes on with the end of a connection whose channels are closed first: the one for
    /// reports, and then the other. Whoever was told that it is over closes them, and
    /// the device waits for that if it was the one who said so.
    fn say_goodbye(&mut self, index: usize) {
        let soon = self.after(LAST_ANSWER_MS);
        let link = &mut self.links[index];
        if link.stage != (Stage::Leaving { is_ending: false }) {
            return;
        }
        let left = [Service::Interrupt, Service::Control].into_iter().find(|&service| link.channels.is_there(service));
        match left {
            Some(service) if link.is_unplugged => link.channels.close(service),
            Some(_) => {}
            None => link.until = link.until.min(soon),
        }
    }

    /// Takes what came for a connection before it was announced, or before it was known
    /// that it is encrypted well.
    fn on_early_packets(&mut self, handle: u16) {
        for packet in self.drop_early_packets(handle) {
            self.on_packet(packet);
        }
    }

    /// Takes them out.
    fn drop_early_packets(&mut self, handle: u16) -> Vec<Zeroizing<Vec<u8>>> {
        let is_for_it = |packet: &Zeroizing<Vec<u8>>| acl::read(packet).is_some_and(|read| read.handle == handle);
        let (early, others) = core::mem::take(&mut self.early).into_iter().partition(is_for_it);
        self.early = others;
        early
    }

    fn on_channel(&mut self, index: usize, happened: Happened) {
        let address = self.links[index].address;
        let link = &mut self.links[index];
        match (&link.stage, happened) {
            (Stage::Asking, Happened::Opened(Service::Discovery)) => {
                let question = link.question.begin();
                link.channels.send(Service::Discovery, question);
            }
            (Stage::Asking, Happened::Data(Service::Discovery, answer)) => match link.question.on_answer(&answer) {
                Some(Step::Ask(question)) => {
                    link.channels.send(Service::Discovery, question);
                }
                Some(Step::Done(record)) => {
                    link.channels.close(Service::Discovery);
                    match record {
                        Some(record) => self.on_record(index, record),
                        None => self.leave(index, Why::NoInputDevice),
                    }
                }
                None => {}
            },
            (Stage::Asking, Happened::Closed(Service::Discovery)) => self.leave(index, Why::NoInputDevice),
            (Stage::Opening { .. }, Happened::Opened(_)) => self.after_channels(index),
            // The device was asked what it is, and has room for the other channels now. Some
            // have none before that (Human Interface Device Profile, 5.3.4.9).
            (Stage::Opening { by_us: false }, Happened::Closed(Service::Discovery)) => self.open_channels(index),
            // One of the two it does not want, or not any more. A device that
            // goes to sleep closes them, too.
            (Stage::Opening { .. } | Stage::Working, Happened::Closed(service)) if service != Service::Discovery => {
                self.leave(index, Why::Ended);
            }
            (Stage::Opening { .. } | Stage::Working, Happened::Data(Service::Control, content)) => {
                // The only thing it is ever asked for is to send plain reports.
                let is_asked = link.plain == Plain::Asked;
                match hidp::read_word(&content) {
                    Some(Word::Unplugged) => self.on_unplugged(index),
                    Some(Word::Done) if is_asked => {
                        link.plain = Plain::Agreed;
                        self.after_channels(index);
                    }
                    Some(Word::NotReady) if is_asked => link.plain = Plain::From(self.now.saturating_add(BUSY_MS)),
                    Some(Word::Refused) if is_asked => self.leave(index, Why::NotUsable),
                    _ => {}
                }
            }
            (Stage::Working, Happened::Data(Service::Interrupt, content)) => {
                let content = Zeroizing::new(content);
                if let Some(report) = hidp::read_report(&content) {
                    let bytes = report.to_vec();
                    self.news.push_back(News::Report { address, bytes });
                }
            }
            _ => {}
        }
    }

    /// The device has ended it for good. It is this end that closes the channels then.
    fn on_unplugged(&mut self, index: usize) {
        let address = self.links[index].address;
        self.tell_end(index, Why::Ended);
        self.known.retain(|known| known.bond.address != address);
        self.news.push_back(News::Forgotten(address));
        self.links[index].is_unplugged = true;
        self.set_stage(index, Stage::Leaving { is_ending: false }, SAY_GOODBYE_MS);
    }

    /// The device that is being paired has said what it is.
    fn on_record(&mut self, index: usize, record: Record) {
        match self.look_at(record) {
            Verdict::Use => self.keep_new(index),
            Verdict::Ask => {
                self.set_stage(index, Stage::Doubted, PROVE_MS);
                self.news.push_back(News::Unproven(self.links[index].address));
            }
            Verdict::Useless => self.leave(index, Why::NotUsable),
        }
    }

    /// The device that is being paired is to be used.
    pub(super) fn keep_new(&mut self, index: usize) {
        let Some(bond) = self.finish_pairing() else {
            return self.leave(index, Why::NotUsable);
        };
        self.known.push(Known::new(bond.clone(), self.now));
        self.news.push_back(News::Paired(bond));
        if self.links[index].channels.is_there(Service::Discovery) {
            self.let_open(index);
        } else {
            self.open_channels(index);
        }
    }

    /// Calls a paired device because the user wants it.
    pub(super) fn connect(&mut self, address: Address) {
        let is_there = self.link_to(address).is_some_and(|index| self.links[index].stage == Stage::Working);
        let refusal = if !self.is_on() { Some(Why::AdapterOff) } else { None };
        if let Some(known) = self.known_mut(address).filter(|_| !is_there) {
            known.is_put_away = false;
            known.is_asked_for = refusal.is_none();
            if let Some(why) = refusal {
                self.news.push_back(News::NotUsed { address, why });
            } else {
                self.break_off_scan();
            }
        }
    }

    /// Lets a paired device go because the user does not want it now.
    pub(super) fn disconnect(&mut self, address: Address) {
        if let Some(known) = self.known_mut(address) {
            known.is_put_away = true;
            known.is_asked_for = false;
            if let Some(index) = self.link_to(address) {
                self.leave(index, Why::ByUser);
            }
        }
    }

    /// Sends a report to a device, such as the lights of a keyboard.
    pub(super) fn send(&mut self, address: Address, report: &[u8]) {
        if let Some(index) = self.link_to(address)
            && self.links[index].stage == Stage::Working
        {
            self.links[index].channels.send(Service::Interrupt, hidp::output(report));
        }
    }

    /// Forgets a device, and has it forget this computer if it can.
    pub(super) fn forget(&mut self, address: Address) {
        let place = self.known.iter().position(|known| known.bond.address == address);
        let known = place.map(|place| self.known.remove(place));
        let Some(index) = self.link_to(address) else { return };
        let link = &mut self.links[index];
        if link.is_leaving() {
            return;
        }
        let can_hear = link.stage == Stage::Working && known.is_some_and(|known| known.bond.record.has_virtual_cable);
        if can_hear && link.channels.send(Service::Control, hidp::unplug()) {
            // It closes the channels and ends the connection itself once it has read that.
            self.tell_end(index, Why::ByUser);
            self.set_stage(index, Stage::Leaving { is_ending: false }, SAY_GOODBYE_MS);
        } else {
            self.leave(index, Why::ByUser);
        }
    }

    /// Ends a connection for a reason, which is told.
    pub(super) fn leave(&mut self, index: usize, why: Why) {
        if self.links[index].is_leaving() {
            return;
        }
        self.tell_end(index, why);
        self.end_link(index, why.status());
    }

    /// Has the adapter end a connection, or the call for it.
    fn end_link(&mut self, index: usize, why: Status) {
        let link = &mut self.links[index];
        link.waiting.clear();
        let (address, handle) = (link.address, link.handle);
        self.set_stage(index, Stage::Leaving { is_ending: true }, LEAVE_MS);
        self.tell(match handle {
            Some(handle) => Command::Disconnect { handle, why },
            None => Command::CallCancel(address),
        });
    }

    /// Tells that a connection is over, in the way that fits to what it was.
    fn tell_end(&mut self, index: usize, why: Why) {
        let (address, stage) = (self.links[index].address, self.links[index].stage.clone());
        let now = self.now;
        if self.links[index].is_leaving() {
            return;
        }
        if self.is_pairing(address) {
            self.pairing = None;
            self.news.push_back(News::NotPaired { address, why });
        } else if stage == Stage::Working {
            self.news.push_back(News::Lost { address, why });
        } else if let Some(known) = self.known_mut(address)
            && (core::mem::take(&mut known.is_asked_for) || (why.is_to_be_told() && known.told_until <= now))
        {
            known.told_until = now.saturating_add(TOLD_FOR_MS);
            self.news.push_back(News::NotUsed { address, why });
        }
        if let Some(known) = self.known_mut(address) {
            known.call_at = now.saturating_add(known.pause);
            known.pause = (known.pause * 2).min(LONGEST_PAUSE_MS);
        }
    }

    pub(super) fn on_disconnected(&mut self, handle: u16, why: Status) {
        if let Some(index) = self.link_with(handle) {
            let is_pairing = self.is_pairing(self.links[index].address);
            self.tell_end(index, Why::from_status(why, is_pairing));
            self.remove_link(index);
        }
    }

    /// The adapter does not want to end a connection. It is gone already, as a
    /// rule.
    pub(super) fn on_not_ended(&mut self, handle: u16) {
        if let Some(index) = self.link_with(handle).filter(|&index| self.links[index].is_leaving()) {
            self.remove_link(index);
        }
    }

    /// A connection did not come about, or was not even begun.
    pub(super) fn on_no_connection(&mut self, address: Address, status: Status) {
        if let Some(index) = self.links.iter().position(|link| link.address == address && link.handle.is_none()) {
            self.tell_end(index, Why::from_status(status, self.is_pairing(address)));
            self.remove_link(index);
        }
    }

    /// Takes a connection out. What the adapter had for it, it has thrown away.
    fn remove_link(&mut self, index: usize) {
        let link = self.links.remove(index);
        self.room += link.in_adapter;
        if let Some(handle) = link.handle {
            self.drop_early_packets(handle);
        }
        // Nobody is left who could be meant by a number that is not known.
        if self.links.iter().all(|link| link.handle.is_some()) {
            let links = &self.links;
            let is_known = |handle| links.iter().any(|link| link.handle == Some(handle));
            self.early.retain(|packet| acl::read(packet).is_some_and(|read| is_known(read.handle)));
        }
    }

    /// The adapter is off, or begins anew: no connection is there any more.
    pub(super) fn forget_links(&mut self) {
        for index in 0..self.links.len() {
            self.tell_end(index, Why::AdapterOff);
        }
        self.links.clear();
        self.early.clear();
        self.may_call = false;
        let now = self.now;
        for known in &mut self.known {
            (known.call_at, known.pause) = (now, FIRST_PAUSE_MS);
        }
    }

    pub(super) fn leave_all(&mut self) {
        (0..self.links.len()).for_each(|index| self.leave(index, Why::AdapterOff));
    }

    /// The adapter has got rid of packets and has room again.
    pub(super) fn on_sent(&mut self, all: Vec<(u16, u16)>) {
        for (handle, count) in all {
            if let Some(index) = self.link_with(handle) {
                let link = &mut self.links[index];
                // It cannot have sent more than it had.
                let count = usize::from(count).min(link.in_adapter);
                link.in_adapter -= count;
                self.room += count;
            }
        }
    }

    /// Hands the adapter as many packets as it has room for, one for each
    /// connection in turns.
    pub(super) fn send_packets(&mut self) {
        let size = self.buffers.size;
        for index in (0..self.links.len()).rev() {
            let link = &mut self.links[index];
            let out = link.channels.take_out();
            let Some(handle) = link.handle.filter(|_| link.stage != Stage::Leaving { is_ending: true }) else {
                continue;
            };
            for (channel, content) in out {
                link.waiting.extend(acl::packets(handle, channel, &content, size));
            }
            if link.waiting.len() > MAX_WAITING_PACKETS {
                self.leave(index, Why::NotUsable);
            }
        }
        while self.room > 0 {
            let mut has_sent = false;
            for link in &mut self.links {
                if self.room > 0
                    && link.encrypted_by.is_none()
                    && let Some(packet) = link.waiting.pop_front()
                {
                    link.in_adapter += 1;
                    self.room -= 1;
                    self.out.push_back(Out::Data(packet));
                    has_sent = true;
                }
            }
            if !has_sent {
                break;
            }
        }
    }
}
