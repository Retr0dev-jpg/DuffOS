//! What an adapter is told, and what it says.
//!
//! An adapter is spoken to through the Host Controller Interface (Bluetooth Core
//! Specification, volume 4, part E). It is told what to do with commands and
//! answers with events. A command that takes long, such as looking for devices,
//! is answered twice: at once with whether it was begun, and later with what
//! came of it.
//!
//! A few commands are not used on purpose, because cheap copies of common
//! adapters stop working on them: deleting the keys an adapter keeps by itself,
//! clearing its filter for events, and reading how it reports damaged data.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use zeroize::Zeroizing;

use crate::address::Address;
use crate::bond::LinkKey;
use crate::bytes::Reader;
use crate::class::{Class, Kind};
use crate::name;

/// How a command ended, or why something came to its end: zero for well, or the
/// number of an error (volume 1, part F).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status(pub u8);

impl Status {
    pub(crate) const GOOD: Self = Self(0x00);
    pub(crate) const UNKNOWN_COMMAND: Self = Self(0x01);
    /// The device refuses what it was asked for because it has no room.
    pub(crate) const NO_ROOM: Self = Self(0x0D);
    pub(crate) const NOT_WANTED: Self = Self(0x0F);
    /// What whoever ends a connection says, and what he says if the other end has not
    /// shown who it is.
    pub(crate) const ENDED: Self = Self(0x13);
    pub(crate) const NOT_PROVEN: Self = Self(0x05);
    pub(crate) const PAIRING_NOT_ALLOWED: Self = Self(0x18);
    /// An answer that makes no sense counts as this one.
    pub(crate) const UNSPECIFIED: Self = Self(0x1F);

    pub(crate) fn is_good(self) -> bool {
        self == Self::GOOD
    }

    /// Good or not, as something that `?` understands.
    pub(crate) fn check(self) -> Result<(), Self> {
        if self.is_good() { Ok(()) } else { Err(self) }
    }

    fn words(self) -> &'static str {
        match self.0 {
            0x00 => "no error",
            0x01 => "the command is unknown",
            0x02 => "there is no such connection",
            0x03 => "the hardware has failed",
            0x04 => "the device does not answer",
            0x05 => "the key or the code is not the right one",
            0x06 => "the device has no key",
            0x07 => "the memory of the adapter is full",
            0x08 => "the connection was lost",
            0x09 => "there are too many connections",
            0x0B => "there is a connection already",
            0x0C => "not possible now",
            0x0D => "the device has no room for a connection",
            0x0E => "the device refuses for its safety",
            0x0F => "the device does not want this computer",
            0x10 => "the connection was not accepted in time",
            0x11 => "the adapter cannot do that",
            0x12 => "the command makes no sense",
            0x13 => "the device has ended the connection",
            0x14 => "the device has no memory left",
            0x15 => "the device was switched off",
            0x16 => "this computer has ended the connection",
            0x17 => "tried too often",
            0x18 => "the device does not want to be paired",
            0x1A => "the device cannot do that",
            0x22 => "the device has stopped answering",
            0x23 | 0x2A => "both ends wanted something at the same time",
            0x24 | 0x32 => "not possible as long as the other end is at something else",
            0x25 => "the encryption is not possible",
            0x37 => "the device cannot be paired in this way",
            0x38 => "the device is being paired with another one",
            0x3E => "no connection came about",
            _ => "unspecified error",
        }
    }
}

/// Written as `the device does not answer (error 0x04)`.
impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (error {:#04x})", self.words(), self.0)
    }
}

/// The version of the specification that an adapter follows, as it numbers them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Version(pub u8);

/// Written as `4.0`.
impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const NAMES: [&str; 18] = [
            "1.0b", "1.1", "1.2", "2.0", "2.1", "3.0", "4.0", "4.1", "4.2", "5.0", "5.1", "5.2", "5.3", "5.4", "6.0", "6.1", "6.2",
            "6.3",
        ];
        match NAMES.get(usize::from(self.0)) {
            Some(name) => f.write_str(name),
            None => write!(f, "version {}", self.0),
        }
    }
}

/// The names of the companies that make most of the adapters there are, by their numbers.
pub fn maker_name(maker: u16) -> Option<&'static str> {
    Some(match maker {
        2 => "Intel",
        10 => "Cambridge Silicon Radio",
        13 => "Texas Instruments",
        15 => "Broadcom",
        29 => "Qualcomm",
        70 => "MediaTek",
        93 => "Realtek",
        _ => return None,
    })
}

/// What an adapter can do, a bit for each thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Features(pub(crate) u64);

impl Features {
    /// The two ends of a connection can change places.
    pub(crate) const ROLE_SWITCH: u32 = 5;
    /// A device can sleep between two reports.
    pub(crate) const SNIFF: u32 = 7;
    /// It says how strong the signal of a device is that it has found.
    pub(crate) const STRENGTH: u32 = 30;
    /// It only knows Bluetooth Low Energy.
    pub(crate) const NOT_CLASSIC: u32 = 37;
    /// It knows that one, too.
    pub(crate) const LOW_ENERGY: u32 = 38;
    /// It hands on what a device says of itself while it is being looked for,
    /// such as its name.
    pub(crate) const EXTENDED_INQUIRY: u32 = 48;
    pub(crate) const SIMPLE_PAIRING: u32 = 51;

    pub(crate) fn has(self, bit: u32) -> bool {
        self.0 >> bit & 1 != 0
    }

    pub(crate) fn without(self, bit: u32) -> Self {
        Self(self.0 & !(1 << bit))
    }
}

/// How a device is called that was found: it answers in turns, and whoever knows
/// when the next one is gets to it sooner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Paging {
    pub(crate) mode: u8,
    /// How far its clock is ahead, without the bit that says whether this is
    /// known.
    pub(crate) clock: Option<u16>,
}

/// Nothing is known, so the longest pauses are reckoned with.
impl Default for Paging {
    fn default() -> Self {
        Self { mode: 2, clock: None }
    }
}

impl Paging {
    fn clock_bytes(self) -> [u8; 2] {
        /// The clock is known.
        const VALID: u16 = 1 << 15;
        self.clock.map_or(0, |clock| clock | VALID).to_le_bytes()
    }
}

/// How devices that were found are reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Detail {
    WithStrength = 1,
    Extended = 2,
}

/// Something an adapter is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Command {
    Reset,
    ReadVersion,
    ReadFeatures,
    ReadBuffers,
    ReadAddress,
    /// Which events it is to report: those of [`Event`] that an adapter with these
    /// abilities knows. An old one can refuse all of them for one that is not.
    ChooseEvents(Features),
    AllowSimplePairing,
    ReportFound(Detail),
    SetName(String),
    SetClass(Class),
    /// Looks for devices, for about ten seconds.
    Inquiry,
    InquiryCancel,
    AskName { address: Address, paging: Paging },
    AskNameCancel(Address),
    /// What the devices may do on a connection: change places with this end,
    /// and sleep.
    AllowOnLinks { switching: bool, sleeping: bool },
    /// Whether devices that know this computer can call it. It never lets itself
    /// be found by others.
    AllowCalls(bool),
    /// Calls a device.
    Call { address: Address, paging: Paging, may_switch: bool },
    CallCancel(Address),
    /// Answers a device that calls: takes the connection, and leads it if the two
    /// ends can change places. The end that has called leads otherwise, and a
    /// computer that has to follow one device cannot serve a second one.
    Accept { address: Address, as_central: bool },
    Refuse { address: Address, why: Status },
    Disconnect { handle: u16, why: Status },
    /// After how long without a sign of the device the connection is over, in units of
    /// 0.625 ms. Only the end that leads may say that.
    EndAfterSilence { handle: u16, slots: u16 },
    /// Has the two ends show that they have the same key, or make one.
    Prove { handle: u16 },
    Encrypt { handle: u16 },
    ReadKeySize { handle: u16 },
    /// The key of a device, or that there is none.
    Key { address: Address, key: LinkKey },
    NoKey(Address),
    /// The code of a device that is paired in the old way: digits.
    Code { address: Address, digits: String },
    NoCode(Address),
    /// What this computer has to pair with: it can show a number, and the user
    /// can say yes or no to it.
    CanShowAndConfirm(Address),
    MayNotPair(Address),
    /// The number is the same at both ends, or is not.
    Same(Address),
    NotSame(Address),
    /// No number is typed here.
    NoNumber(Address),
    /// Nothing was exchanged by another way than the radio.
    NothingElse(Address),
    /// How it listens to devices that speak Bluetooth Low Energy, and that it does
    /// so or stops.
    SetLowEnergySearch,
    SearchLowEnergy(bool),
}

/// The general inquiry: every device that wants to be found answers to this
/// number.
const EVERYBODY: [u8; 3] = [0x33, 0x8B, 0x9E];
/// How long an inquiry takes, in units of 1.28 s. There are two trains of
/// frequencies to call on, each for 2.56 s at a time, and a device may listen for
/// nothing but a moment in that time. In this one each train has had two turns, as the
/// specification wants it (volume 3, part C, 6.1).
const INQUIRY_UNITS: u8 = 8;
/// The same in milliseconds.
pub(crate) const INQUIRY_MS: u64 = INQUIRY_UNITS as u64 * 1280;

/// How long devices that speak Bluetooth Low Energy are listened to. Those that
/// want to be paired say who they are many times in a second.
pub(crate) const LISTEN_MS: u64 = 1500;

/// Packets of one, three and five slots, at the plain speed; the faster ones are
/// allowed too, since the bits for those forbid.
const PACKET_KINDS: u16 = 0xCC18;

/// The number of a command: its group and its place in it.
const fn opcode(group: u16, command: u16) -> u16 {
    group << 10 | command
}

impl Command {
    pub(crate) fn opcode(&self) -> u16 {
        /// Groups of commands.
        const LINK: u16 = 1;
        const POLICY: u16 = 2;
        const BASEBAND: u16 = 3;
        const INFORMATION: u16 = 4;
        const STATE: u16 = 5;
        const LOW_ENERGY: u16 = 8;
        match self {
            Self::Inquiry => opcode(LINK, 0x01),
            Self::InquiryCancel => opcode(LINK, 0x02),
            Self::Call { .. } => opcode(LINK, 0x05),
            Self::Disconnect { .. } => opcode(LINK, 0x06),
            Self::CallCancel(_) => opcode(LINK, 0x08),
            Self::Accept { .. } => opcode(LINK, 0x09),
            Self::Refuse { .. } => opcode(LINK, 0x0A),
            Self::Key { .. } => opcode(LINK, 0x0B),
            Self::NoKey(_) => opcode(LINK, 0x0C),
            Self::Code { .. } => opcode(LINK, 0x0D),
            Self::NoCode(_) => opcode(LINK, 0x0E),
            Self::Prove { .. } => opcode(LINK, 0x11),
            Self::Encrypt { .. } => opcode(LINK, 0x13),
            Self::AskName { .. } => opcode(LINK, 0x19),
            Self::AskNameCancel(_) => opcode(LINK, 0x1A),
            Self::CanShowAndConfirm(_) => opcode(LINK, 0x2B),
            Self::Same(_) => opcode(LINK, 0x2C),
            Self::NotSame(_) => opcode(LINK, 0x2D),
            Self::NoNumber(_) => opcode(LINK, 0x2F),
            Self::NothingElse(_) => opcode(LINK, 0x33),
            Self::MayNotPair(_) => opcode(LINK, 0x34),
            Self::AllowOnLinks { .. } => opcode(POLICY, 0x0F),
            Self::ChooseEvents(_) => opcode(BASEBAND, 0x01),
            Self::Reset => opcode(BASEBAND, 0x03),
            Self::SetName(_) => opcode(BASEBAND, 0x13),
            Self::AllowCalls(_) => opcode(BASEBAND, 0x1A),
            Self::SetClass(_) => opcode(BASEBAND, 0x24),
            Self::EndAfterSilence { .. } => opcode(BASEBAND, 0x37),
            Self::ReportFound(_) => opcode(BASEBAND, 0x45),
            Self::AllowSimplePairing => opcode(BASEBAND, 0x56),
            Self::ReadVersion => opcode(INFORMATION, 0x01),
            Self::ReadFeatures => opcode(INFORMATION, 0x03),
            Self::ReadBuffers => opcode(INFORMATION, 0x05),
            Self::ReadAddress => opcode(INFORMATION, 0x09),
            Self::ReadKeySize { .. } => opcode(STATE, 0x08),
            Self::SetLowEnergySearch => opcode(LOW_ENERGY, 0x0B),
            Self::SearchLowEnergy(_) => opcode(LOW_ENERGY, 0x0C),
        }
    }

    /// Whether the first answer only says that it was begun. What comes of it is
    /// told by an event of its own.
    pub(crate) fn takes_long(&self) -> bool {
        matches!(
            self,
            Self::Inquiry
                | Self::AskName { .. }
                | Self::Call { .. }
                | Self::Accept { .. }
                | Self::Refuse { .. }
                | Self::Disconnect { .. }
                | Self::Prove { .. }
                | Self::Encrypt { .. }
        )
    }

    /// Whether it is about Bluetooth Low Energy, without which everything else
    /// works.
    pub(crate) fn is_low_energy(&self) -> bool {
        matches!(self, Self::SetLowEnergySearch | Self::SearchLowEnergy(_))
    }

    fn parameters(&self) -> Vec<u8> {
        match self {
            Self::Reset
            | Self::ReadVersion
            | Self::ReadFeatures
            | Self::ReadBuffers
            | Self::ReadAddress
            | Self::InquiryCancel => Vec::new(),
            Self::ChooseEvents(features) => event::mask(*features).to_le_bytes().to_vec(),
            Self::AllowSimplePairing => vec![1],
            Self::ReportFound(detail) => vec![*detail as u8],
            Self::SetName(name) => {
                // Always as long as the longest name, filled up with zeros. The
                // last byte stays a zero.
                let mut bytes = vec![0; NAME_BYTES];
                let bytes_of_name = name.as_bytes();
                let length = bytes_of_name.len().min(NAME_BYTES - 1);
                bytes[..length].copy_from_slice(&bytes_of_name[..length]);
                bytes
            }
            Self::SetClass(class) => class.to_bytes().to_vec(),
            // Zero: any number of devices.
            Self::Inquiry => [EVERYBODY.as_slice(), &[INQUIRY_UNITS, 0]].concat(),
            Self::AskName { address, paging } => {
                [address.to_bytes().as_slice(), &[paging.mode, 0], &paging.clock_bytes()].concat()
            }
            Self::AskNameCancel(address)
            | Self::CallCancel(address)
            | Self::NoKey(address)
            | Self::NoCode(address)
            | Self::Same(address)
            | Self::NotSame(address)
            | Self::NoNumber(address)
            | Self::NothingElse(address) => address.to_bytes().to_vec(),
            Self::AllowOnLinks { switching, sleeping } => {
                let policy = u16::from(*switching) | u16::from(*sleeping) << 2;
                policy.to_le_bytes().to_vec()
            }
            // Bit 0 would let others find it, bit 1 lets them call.
            Self::AllowCalls(yes) => vec![u8::from(*yes) << 1],
            Self::Call { address, paging, may_switch } => {
                let packets = PACKET_KINDS.to_le_bytes();
                let clock = paging.clock_bytes();
                [&address.to_bytes()[..], &packets, &[paging.mode, 0], &clock, &[u8::from(*may_switch)]].concat()
            }
            // Zero is the end that leads, one stays what it is.
            Self::Accept { address, as_central } => [&address.to_bytes()[..], &[u8::from(!*as_central)]].concat(),
            Self::Refuse { address, why } => [&address.to_bytes()[..], &[why.0]].concat(),
            Self::Disconnect { handle, why } => [&handle.to_le_bytes()[..], &[why.0]].concat(),
            Self::EndAfterSilence { handle, slots } => [handle.to_le_bytes(), slots.to_le_bytes()].concat(),
            Self::Prove { handle } | Self::ReadKeySize { handle } => handle.to_le_bytes().to_vec(),
            Self::Encrypt { handle } => [&handle.to_le_bytes()[..], &[1]].concat(),
            Self::Key { address, key } => [&address.to_bytes()[..], key.bytes()].concat(),
            Self::Code { address, digits } => {
                let mut code = [0; MAX_CODE_BYTES];
                let length = digits.len().min(code.len());
                code[..length].copy_from_slice(&digits.as_bytes()[..length]);
                [&address.to_bytes()[..], &[length as u8], &code].concat()
            }
            Self::CanShowAndConfirm(address) => {
                /// A display, and two keys for yes and no.
                const DISPLAY_AND_YES_NO: u8 = 1;
                /// To be paired for good, for whatever services, and in a way in
                /// which nobody can stand between the two ends, if the device can
                /// do that.
                const FOR_GOOD_AND_PROTECTED: u8 = 5;
                [&address.to_bytes()[..], &[DISPLAY_AND_YES_NO, 0, FOR_GOOD_AND_PROTECTED]].concat()
            }
            Self::MayNotPair(address) => [&address.to_bytes()[..], &[Status::PAIRING_NOT_ALLOWED.0]].concat(),
            Self::SetLowEnergySearch => {
                /// Every device is asked for the rest of what it says of itself: its
                /// name mostly stands there.
                const ACTIVE: u8 = 1;
                /// How often it listens and for how long, in units of 0.625 ms:
                /// all the time.
                const ALWAYS: [u8; 2] = 0x0060_u16.to_le_bytes();
                // With its own address, and to everybody.
                [&[ACTIVE][..], &ALWAYS, &ALWAYS, &[0, 0]].concat()
            }
            // Bit by bit the same from one device is told once.
            Self::SearchLowEnergy(yes) => vec![u8::from(*yes), 1],
        }
    }

    /// The command as the adapter gets it.
    pub(crate) fn packet(&self) -> Vec<u8> {
        let parameters = Zeroizing::new(self.parameters());
        let [low, high] = self.opcode().to_le_bytes();
        // The longest parameters are the name with 248 bytes.
        [&[low, high, parameters.len() as u8], parameters.as_slice()].concat()
    }
}

/// The length of the field for a name, and for a code.
const NAME_BYTES: usize = 248;
const MAX_CODE_BYTES: usize = 16;

/// The numbers of the events that are understood here.
mod event {
    use super::Features;

    pub const INQUIRY_COMPLETE: u8 = 0x01;
    pub const INQUIRY_RESULT: u8 = 0x02;
    pub const CONNECTED: u8 = 0x03;
    pub const CALLED: u8 = 0x04;
    pub const DISCONNECTED: u8 = 0x05;
    pub const PROVEN: u8 = 0x06;
    pub const REMOTE_NAME: u8 = 0x07;
    pub const ENCRYPTED: u8 = 0x08;
    pub const COMMAND_COMPLETE: u8 = 0x0E;
    pub const COMMAND_STATUS: u8 = 0x0F;
    pub const HARDWARE_ERROR: u8 = 0x10;
    pub const PLACES_CHANGED: u8 = 0x12;
    pub const PACKETS_SENT: u8 = 0x13;
    pub const CODE_WANTED: u8 = 0x16;
    pub const KEY_WANTED: u8 = 0x17;
    pub const NEW_KEY: u8 = 0x18;
    pub const INQUIRY_RESULT_WITH_STRENGTH: u8 = 0x22;
    pub const EXTENDED_INQUIRY_RESULT: u8 = 0x2F;
    pub const ABILITIES_WANTED: u8 = 0x31;
    pub const ABILITIES: u8 = 0x32;
    pub const CONFIRMATION_WANTED: u8 = 0x33;
    pub const NUMBER_WANTED: u8 = 0x34;
    pub const SOMETHING_ELSE_WANTED: u8 = 0x35;
    pub const NUMBER_TO_TYPE: u8 = 0x3B;
    pub const LOW_ENERGY: u8 = 0x3E;

    /// Those that an adapter has to be asked for. What becomes of a command, and that packets
    /// have left, it says in any case: their bits have to stay zero.
    const ON_REQUEST: [u8; 22] = [
        INQUIRY_COMPLETE,
        INQUIRY_RESULT,
        CONNECTED,
        CALLED,
        DISCONNECTED,
        PROVEN,
        REMOTE_NAME,
        ENCRYPTED,
        HARDWARE_ERROR,
        PLACES_CHANGED,
        CODE_WANTED,
        KEY_WANTED,
        NEW_KEY,
        INQUIRY_RESULT_WITH_STRENGTH,
        EXTENDED_INQUIRY_RESULT,
        ABILITIES_WANTED,
        ABILITIES,
        CONFIRMATION_WANTED,
        NUMBER_WANTED,
        SOMETHING_ELSE_WANTED,
        NUMBER_TO_TYPE,
        LOW_ENERGY,
    ];

    /// The ability without which an adapter does not know an event.
    fn needs(code: u8) -> Option<u32> {
        match code {
            INQUIRY_RESULT_WITH_STRENGTH => Some(Features::STRENGTH),
            EXTENDED_INQUIRY_RESULT => Some(Features::EXTENDED_INQUIRY),
            ABILITIES_WANTED | ABILITIES | CONFIRMATION_WANTED | NUMBER_WANTED | SOMETHING_ELSE_WANTED | NUMBER_TO_TYPE => {
                Some(Features::SIMPLE_PAIRING)
            }
            LOW_ENERGY => Some(Features::LOW_ENERGY),
            _ => None,
        }
    }

    /// A bit for each of them that the adapter knows: the event with the number one
    /// is bit zero.
    pub fn mask(features: Features) -> u64 {
        let known = ON_REQUEST.iter().filter(|&&code| needs(code).is_none_or(|bit| features.has(bit)));
        known.fold(0, |mask, code| mask | 1 << (code - 1))
    }
}

/// The kind of a connection that carries data and not speech.
const FOR_DATA: u8 = 1;

/// A device that has answered an inquiry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    pub(crate) address: Address,
    pub(crate) class: Class,
    pub(crate) paging: Paging,
    /// In dBm: the more below zero, the weaker.
    pub(crate) strength: Option<i8>,
    pub(crate) name: Option<String>,
}

/// What a device that speaks Bluetooth Low Energy tells everybody.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Heard {
    pub(crate) address: Address,
    /// The device says that it speaks nothing else.
    pub(crate) is_only_low_energy: bool,
    /// What kind of input device it is, if it is one.
    pub(crate) kind: Option<Kind>,
    pub(crate) name: Option<String>,
    pub(crate) strength: Option<i8>,
}

/// Something an adapter says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Event<'a> {
    /// What came of a command, or whether one that takes long was begun; and how
    /// many commands the adapter has room for now.
    Answer {
        opcode: u16,
        room: u8,
        result: Result<&'a [u8], Status>,
        /// A command that takes long gets this answer first and is not done.
        is_begun: bool,
    },
    Found(Vec<Found>),
    Heard(Vec<Heard>),
    InquiryOver,
    /// The name of a device that was asked for.
    Name { address: Address, name: Option<String> },
    /// The adapter says that it has failed, with a number of its maker.
    Failure(u8),
    /// A device calls. Only a connection for data is of use here, not one for
    /// speech.
    Called { address: Address, is_for_data: bool },
    /// A connection is there, or did not come about.
    Connected {
        address: Address,
        is_for_data: bool,
        handle: Result<u16, Status>,
        /// The two ends have shown who they are before that, and what they say is
        /// encrypted.
        is_encrypted: bool,
    },
    Disconnected { handle: u16, why: Status },
    /// The two ends have changed places. Whether this one leads now.
    PlacesChanged { address: Address, is_leading: bool },
    /// Both ends have shown that they have the same key, or one has not.
    Proven { handle: u16, result: Result<(), Status> },
    /// The connection is encrypted from now on, or not any more.
    Encrypted { handle: u16, result: Result<bool, Status> },
    /// So many packets have left the adapter, for each connection.
    Sent(Vec<(u16, u16)>),
    KeyWanted(Address),
    CodeWanted(Address),
    NewKey { address: Address, key: LinkKey, kind: u8 },
    /// What this computer has to pair with is wanted, and what the device has.
    AbilitiesWanted(Address),
    Abilities { address: Address, input_and_output: u8 },
    /// Whether this number is the same at both ends.
    ConfirmationWanted { address: Address, number: u32 },
    NumberWanted(Address),
    SomethingElseWanted(Address),
    /// This number is to be typed on the device.
    NumberToType { address: Address, number: u32 },
}

impl<'a> Event<'a> {
    /// Reads an event: its number and its parameters. `None` for one that is not
    /// known, or that is shorter than it must be.
    pub(crate) fn read(code: u8, parameters: &'a [u8]) -> Option<Self> {
        let mut reader = Reader::new(parameters);
        Some(match code {
            event::COMMAND_COMPLETE => {
                let (room, opcode) = (reader.byte()?, reader.number()?);
                // An adapter that only wants to say that it has room again
                // answers a command with the number zero, without a status.
                let status = reader.byte().map_or(Status::UNSPECIFIED, Status);
                Self::Answer {
                    opcode,
                    room,
                    result: status.check().map(|()| reader.rest()),
                    is_begun: false,
                }
            }
            event::COMMAND_STATUS => {
                let (status, room, opcode) = (Status(reader.byte()?), reader.byte()?, reader.number()?);
                Self::Answer {
                    opcode,
                    room,
                    result: status.check().map(|()| reader.rest()),
                    is_begun: true,
                }
            }
            event::LOW_ENERGY => {
                /// What there is about Low Energy has numbers of its own. This is a
                /// device that says something to everybody; the others belong to
                /// connections, of which there are none.
                const SOMEBODY_SPEAKS: u8 = 0x02;
                (reader.byte()? == SOMEBODY_SPEAKS).then_some(())?;
                Self::Heard(read_all_heard(reader)?)
            }
            event::INQUIRY_COMPLETE => Self::InquiryOver,
            event::INQUIRY_RESULT => Self::Found(read_all_found(reader, false)?),
            event::INQUIRY_RESULT_WITH_STRENGTH => Self::Found(read_all_found(reader, true)?),
            event::EXTENDED_INQUIRY_RESULT => {
                // There is only ever one device in it, and what it says of itself
                // comes behind.
                reader.byte()?;
                let found = read_found(&mut reader, true)?;
                let name = About::read(reader.rest()).name;
                Self::Found(vec![Found { name, ..found }])
            }
            event::REMOTE_NAME => {
                let status = Status(reader.byte()?);
                let address = Address::from_bytes(reader.array()?);
                Self::Name {
                    address,
                    name: status.is_good().then(|| name::clean(reader.rest())).flatten(),
                }
            }
            event::HARDWARE_ERROR => Self::Failure(reader.byte()?),
            event::CALLED => {
                let address = Address::from_bytes(reader.array()?);
                // Its class says what it claims to be, which is known already.
                reader.take(3)?;
                Self::Called {
                    address,
                    is_for_data: reader.byte()? == FOR_DATA,
                }
            }
            event::CONNECTED => {
                let (status, handle) = (Status(reader.byte()?), reader.number()?);
                Self::Connected {
                    address: Address::from_bytes(reader.array()?),
                    is_for_data: reader.byte()? == FOR_DATA,
                    handle: status.check().map(|()| handle),
                    is_encrypted: reader.byte()? != 0,
                }
            }
            event::DISCONNECTED => {
                // Were it not good, the connection would still be there.
                Status(reader.byte()?).check().ok()?;
                Self::Disconnected {
                    handle: reader.number()?,
                    why: Status(reader.byte()?),
                }
            }
            event::PLACES_CHANGED => {
                Status(reader.byte()?).check().ok()?;
                Self::PlacesChanged {
                    address: Address::from_bytes(reader.array()?),
                    is_leading: reader.byte()? == 0,
                }
            }
            event::PROVEN => {
                let result = Status(reader.byte()?).check();
                Self::Proven {
                    handle: reader.number()?,
                    result,
                }
            }
            event::ENCRYPTED => {
                let (status, handle, is_on) = (Status(reader.byte()?), reader.number()?, reader.byte()? != 0);
                Self::Encrypted {
                    handle,
                    result: status.check().map(|()| is_on),
                }
            }
            event::PACKETS_SENT => {
                let count = reader.byte()?;
                Self::Sent((0..count).map_while(|_| Some((reader.number()?, reader.number()?))).collect())
            }
            event::KEY_WANTED => Self::KeyWanted(Address::from_bytes(reader.array()?)),
            event::CODE_WANTED => Self::CodeWanted(Address::from_bytes(reader.array()?)),
            event::NEW_KEY => Self::NewKey {
                address: Address::from_bytes(reader.array()?),
                key: LinkKey::copy_of(reader.take(16)?.try_into().ok()?),
                kind: reader.byte()?,
            },
            event::ABILITIES_WANTED => Self::AbilitiesWanted(Address::from_bytes(reader.array()?)),
            event::ABILITIES => Self::Abilities {
                address: Address::from_bytes(reader.array()?),
                input_and_output: reader.byte()?,
            },
            event::CONFIRMATION_WANTED => Self::ConfirmationWanted {
                address: Address::from_bytes(reader.array()?),
                number: u32::from_le_bytes(reader.array()?),
            },
            event::NUMBER_WANTED => Self::NumberWanted(Address::from_bytes(reader.array()?)),
            event::SOMETHING_ELSE_WANTED => Self::SomethingElseWanted(Address::from_bytes(reader.array()?)),
            event::NUMBER_TO_TYPE => Self::NumberToType {
                address: Address::from_bytes(reader.array()?),
                number: u32::from_le_bytes(reader.array()?),
            },
            _ => return None,
        })
    }
}

/// Reads the devices of an inquiry, as many as are there whole. If there are several,
/// one comes after the other, with everything that belongs to it.
fn read_all_found(mut reader: Reader, has_strength: bool) -> Option<Vec<Found>> {
    let count = reader.byte()?;
    Some((0..count).map_while(|_| read_found(&mut reader, has_strength)).collect())
}

fn read_found(reader: &mut Reader, has_strength: bool) -> Option<Found> {
    let address = Address::from_bytes(reader.array()?);
    let mode = reader.byte()?;
    // One byte that means nothing any more. Before there was a strength there
    // were two.
    reader.take(if has_strength { 1 } else { 2 })?;
    Some(Found {
        address,
        class: Class::from_bytes(reader.array()?),
        paging: Paging {
            mode,
            clock: Some(reader.number()? & 0x7FFF),
        },
        strength: if has_strength { Some(reader.byte()? as i8) } else { None },
        name: None,
    })
}

/// Reads the devices that were heard, as many as are there whole. As above, one
/// comes after the other.
fn read_all_heard(mut reader: Reader) -> Option<Vec<Heard>> {
    let count = reader.byte()?;
    Some((0..count).map_while(|_| read_heard(&mut reader)).collect())
}

fn read_heard(reader: &mut Reader) -> Option<Heard> {
    /// No strength is told.
    const UNKNOWN: i8 = 127;
    // Whether it lets itself be called, and whether its address is one of its
    // maker's or one that it has thought of.
    reader.take(2)?;
    let address = Address::from_bytes(reader.array()?);
    let length = reader.byte()?;
    let about = About::read(reader.take(length.into())?);
    Some(Heard {
        address,
        is_only_low_energy: about.is_only_low_energy,
        kind: about.kind,
        name: about.name,
        strength: Some(reader.byte()? as i8).filter(|&strength| strength != UNKNOWN),
    })
}

/// What a device says of itself without being asked.
#[derive(Debug, Default)]
struct About {
    name: Option<String>,
    is_only_low_energy: bool,
    kind: Option<Kind>,
}

impl About {
    /// Reads pieces with a length, a type and their bytes (volume 3, part C,
    /// section 8, and the supplement for the types).
    fn read(bytes: &[u8]) -> Self {
        const FLAGS: u8 = 0x01;
        const SOME_SERVICES: u8 = 0x02;
        const ALL_SERVICES: u8 = 0x03;
        /// A name that was cut off to fit, and one that was not.
        const SHORTENED: u8 = 0x08;
        const COMPLETE: u8 = 0x09;
        const APPEARANCE: u8 = 0x19;
        /// A bit of the flags: it does not know the classic Bluetooth.
        const NOT_CLASSIC: u8 = 1 << 2;
        /// The service of everything that somebody types or points with.
        const INPUT_DEVICE: [u8; 2] = 0x1812_u16.to_le_bytes();

        let mut reader = Reader::new(bytes);
        let mut about = Self::default();
        let mut shortened = None;
        // A piece with the length zero is the end.
        while let Some(length @ 1..) = reader.byte() {
            match reader.take(length.into()) {
                Some([COMPLETE, name @ ..]) => about.name = about.name.or_else(|| name::clean(name)),
                Some([SHORTENED, name @ ..]) => shortened = name::clean(name),
                Some([FLAGS, flags, ..]) => about.is_only_low_energy = flags & NOT_CLASSIC != 0,
                Some(&[APPEARANCE, low, high]) => about.kind = Kind::from_appearance(u16::from_le_bytes([low, high])).or(about.kind),
                Some([SOME_SERVICES | ALL_SERVICES, services @ ..]) if services.as_chunks().0.contains(&INPUT_DEVICE) => {
                    about.kind = about.kind.or(Some(Kind::OtherInput));
                }
                Some(_) => {}
                None => break,
            }
        }
        about.name = about.name.or(shortened);
        about
    }
}

/// Reads the answer to [`Command::ReadVersion`]: the version, and the number of
/// the maker.
pub(crate) fn read_version(answer: &[u8]) -> Option<(Version, u16)> {
    let mut reader = Reader::new(answer);
    let version = Version(reader.byte()?);
    // The number of its build, and the version and build of the radio part.
    reader.take(3)?;
    Some((version, reader.number()?))
}

pub(crate) fn read_features(answer: &[u8]) -> Option<Features> {
    Reader::new(answer).array().map(|bytes| Features(u64::from_le_bytes(bytes)))
}

/// How much room an adapter has for data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Buffers {
    /// The most bytes in one packet, without its header.
    pub(crate) size: usize,
    /// How many packets it takes until it has got rid of one.
    pub(crate) count: usize,
}

/// Reads the answer to [`Command::ReadBuffers`]. An adapter whose packets are
/// smaller than the smallest there can be has none for this.
pub(crate) fn read_buffers(answer: &[u8]) -> Option<Buffers> {
    const SMALLEST: usize = 27;
    let mut reader = Reader::new(answer);
    let size = reader.number()?.into();
    // The size of a packet with speech.
    reader.byte()?;
    let count = reader.number()?.into();
    (size >= SMALLEST && count > 0).then_some(Buffers { size, count })
}

/// Reads the answer to [`Command::ReadKeySize`]: which connection, and how many
/// bytes of its key are really secret.
pub(crate) fn read_key_size(answer: &[u8]) -> Option<(u16, u8)> {
    let mut reader = Reader::new(answer);
    Some((reader.number()?, reader.byte()?))
}

pub(crate) fn read_address(answer: &[u8]) -> Option<Address> {
    Reader::new(answer).array().map(Address::from_bytes)
}
