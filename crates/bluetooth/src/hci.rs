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

use crate::address::Address;
use crate::bytes::Reader;
use crate::class::Class;
use crate::name;

/// How a command ended, or why something came to its end: zero for well, or the
/// number of an error (volume 1, part F).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status(pub u8);

impl Status {
    pub(crate) const GOOD: Self = Self(0x00);
    pub(crate) const UNKNOWN_COMMAND: Self = Self(0x01);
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
        const NAMES: [&str; 15] = [
            "1.0b", "1.1", "1.2", "2.0", "2.1", "3.0", "4.0", "4.1", "4.2", "5.0", "5.1", "5.2", "5.3", "5.4", "6.0",
        ];
        match NAMES.get(usize::from(self.0)) {
            Some(name) => f.write_str(name),
            None => write!(f, "version {}", self.0),
        }
    }
}

/// What an adapter can do, a bit for each thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Features(pub(crate) u64);

impl Features {
    /// It says how strong the signal of a device is that it has found.
    pub(crate) const STRENGTH: u32 = 30;
    /// It only knows Bluetooth Low Energy.
    pub(crate) const NOT_CLASSIC: u32 = 37;
    /// It hands on what a device says of itself while it is being looked for,
    /// such as its name.
    pub(crate) const EXTENDED_INQUIRY: u32 = 48;
    pub(crate) const SIMPLE_PAIRING: u32 = 51;

    pub(crate) fn has(self, bit: u32) -> bool {
        self.0 >> bit & 1 != 0
    }
}

/// How a device is called that was found: it answers in turns, and whoever knows
/// when the next one is gets to it sooner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Paging {
    pub(crate) mode: u8,
    /// How far its clock is ahead, without the bit that says whether this is
    /// known.
    pub(crate) clock: Option<u16>,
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
    ReadAddress,
    /// Which events it is to report: those of [`Event`].
    ChooseEvents,
    AllowSimplePairing,
    ReportFound(Detail),
    SetName(String),
    SetClass(Class),
    /// Looks for devices, for a little more than five seconds.
    Inquiry,
    InquiryCancel,
    AskName { address: Address, paging: Paging },
    AskNameCancel(Address),
}

/// The general inquiry: every device that wants to be found answers to this
/// number.
const EVERYBODY: [u8; 3] = [0x33, 0x8B, 0x9E];
/// How long an inquiry takes, in units of 1.28 s. There are two trains of
/// frequencies to call on; in this time each has had its turn once.
const INQUIRY_UNITS: u8 = 4;
/// The same in milliseconds.
pub(crate) const INQUIRY_MS: u64 = INQUIRY_UNITS as u64 * 1280;

/// The number of a command: its group and its place in it.
const fn opcode(group: u16, command: u16) -> u16 {
    group << 10 | command
}

impl Command {
    pub(crate) fn opcode(&self) -> u16 {
        /// Groups of commands.
        const LINK: u16 = 1;
        const BASEBAND: u16 = 3;
        const INFORMATION: u16 = 4;
        match self {
            Self::Inquiry => opcode(LINK, 0x01),
            Self::InquiryCancel => opcode(LINK, 0x02),
            Self::AskName { .. } => opcode(LINK, 0x19),
            Self::AskNameCancel(_) => opcode(LINK, 0x1A),
            Self::ChooseEvents => opcode(BASEBAND, 0x01),
            Self::Reset => opcode(BASEBAND, 0x03),
            Self::SetName(_) => opcode(BASEBAND, 0x13),
            Self::SetClass(_) => opcode(BASEBAND, 0x24),
            Self::ReportFound(_) => opcode(BASEBAND, 0x45),
            Self::AllowSimplePairing => opcode(BASEBAND, 0x56),
            Self::ReadVersion => opcode(INFORMATION, 0x01),
            Self::ReadFeatures => opcode(INFORMATION, 0x03),
            Self::ReadAddress => opcode(INFORMATION, 0x09),
        }
    }

    /// Whether the first answer only says that it was begun. What comes of it is
    /// told by an event of its own.
    pub(crate) fn takes_long(&self) -> bool {
        matches!(self, Self::Inquiry | Self::AskName { .. })
    }

    fn parameters(&self) -> Vec<u8> {
        match self {
            Self::Reset
            | Self::ReadVersion
            | Self::ReadFeatures
            | Self::ReadAddress
            | Self::InquiryCancel => Vec::new(),
            Self::ChooseEvents => event::mask().to_le_bytes().to_vec(),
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
            Self::AskNameCancel(address) => address.to_bytes().to_vec(),
        }
    }

    /// The command as the adapter gets it.
    pub(crate) fn packet(&self) -> Vec<u8> {
        let parameters = self.parameters();
        let [low, high] = self.opcode().to_le_bytes();
        // The longest parameters are the name with 248 bytes.
        let mut packet = vec![low, high, parameters.len() as u8];
        packet.extend(parameters);
        packet
    }
}

/// The length of the field for a name.
const NAME_BYTES: usize = 248;

/// The numbers of the events that are understood here.
mod event {
    pub const INQUIRY_COMPLETE: u8 = 0x01;
    pub const INQUIRY_RESULT: u8 = 0x02;
    pub const REMOTE_NAME: u8 = 0x07;
    pub const COMMAND_COMPLETE: u8 = 0x0E;
    pub const COMMAND_STATUS: u8 = 0x0F;
    pub const HARDWARE_ERROR: u8 = 0x10;
    pub const INQUIRY_RESULT_WITH_STRENGTH: u8 = 0x22;
    pub const EXTENDED_INQUIRY_RESULT: u8 = 0x2F;

    const ALL: [u8; 8] = [
        INQUIRY_COMPLETE,
        INQUIRY_RESULT,
        REMOTE_NAME,
        COMMAND_COMPLETE,
        COMMAND_STATUS,
        HARDWARE_ERROR,
        INQUIRY_RESULT_WITH_STRENGTH,
        EXTENDED_INQUIRY_RESULT,
    ];

    /// A bit for each of them: the event with the number one is bit zero.
    pub fn mask() -> u64 {
        ALL.iter().fold(0, |mask, code| mask | 1 << (code - 1))
    }
}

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
    InquiryOver,
    /// The name of a device that was asked for.
    Name { address: Address, name: Option<String> },
    /// The adapter says that it has failed, with a number of its maker.
    Failure(u8),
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
            event::INQUIRY_COMPLETE => Self::InquiryOver,
            event::INQUIRY_RESULT => Self::Found(read_all_found(reader, false)?),
            event::INQUIRY_RESULT_WITH_STRENGTH => Self::Found(read_all_found(reader, true)?),
            event::EXTENDED_INQUIRY_RESULT => {
                // There is only ever one device in it, and what it says of itself
                // comes behind.
                reader.byte()?;
                let found = read_found(&mut reader, true)?;
                let name = name_in(reader.rest());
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
            _ => return None,
        })
    }
}

/// Reads the devices of an inquiry, as many as are there whole.
///
/// If there are several, the specification can be read as if all addresses came
/// first, then all classes and so on. Adapters send one device after the other,
/// and nearly always a single one.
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

/// Looks for the name in what a device says of itself (volume 3, part C,
/// section 8): pieces with a length, a type and their bytes.
fn name_in(bytes: &[u8]) -> Option<String> {
    /// A name that was cut off to fit, and one that was not.
    const SHORTENED: u8 = 0x08;
    const COMPLETE: u8 = 0x09;
    let mut reader = Reader::new(bytes);
    let mut shortened = None;
    // A piece with the length zero is the end.
    while let Some(length @ 1..) = reader.byte() {
        match reader.take(length.into()) {
            Some([COMPLETE, name @ ..]) => return name::clean(name),
            Some([SHORTENED, name @ ..]) => shortened = name::clean(name),
            Some(_) => {}
            None => break,
        }
    }
    shortened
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

pub(crate) fn read_address(answer: &[u8]) -> Option<Address> {
    Reader::new(answer).array().map(Address::from_bytes)
}
