//! Why a system call did not do what it was asked, and how the kernel says so.

use duffos_lang::{Say, Speaker, Word, t};

/// Why a system call did not do what it was asked.
///
/// An error that stands under the next version of the contract in the tables
/// of [`crate::contract`] is planned: its code is given out and has its words,
/// and what it is for may not be built yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Error {
    /// There is no call with this number.
    BadCall = 1,
    /// A pointer or a length does not lie in memory the program may use
    /// that way.
    BadAddress = 2,
    /// A text is not valid UTF-8.
    BadText = 3,
    /// An argument has a value the call cannot work with.
    BadArgument = 4,
    /// There is no memory left, or the program has all it may have.
    NoMemory = 5,
    /// The program may not do this. Of a file, [`crate::call::ERROR_DETAIL`]
    /// says why.
    NotAllowed = 6,
    /// The program is being ended; the call was cut short.
    Interrupted = 7,
    /// The time limit ran out.
    TimedOut = 8,
    /// It is over: the program that was asked about has ended and there is
    /// nothing more to read.
    Ended = 9,
    /// There is no such program, or it is not one this program started.
    NoSuchProgram = 10,
    /// The file is not a program the system can start.
    NotAProgram = 11,
    /// No more programs can be started right now.
    TooManyPrograms = 12,
    /// The program has no window.
    NoWindow = 13,
    /// No more windows can be opened right now.
    TooManyWindows = 14,
    /// The user was asked and said no, or closed the question.
    Cancelled = 15,
    /// Too much was asked for in a short time. It can be tried again later.
    Busy = 16,
    /// The program has as many threads as a program can have, or the system
    /// as many tasks as it can.
    TooManyThreads = 17,
    /// It is there, but older than the version that was asked for.
    WrongVersion = 18,
    /// The computer, its firmware, or the way this system was started has no
    /// such thing.
    NotOffered = 19,
    /// The firmware did not do it; [`crate::call::ERROR_DETAIL`] says what it
    /// answered.
    FirmwareError = 20,

    // Files. The first fifteen mirror the errors of the file system.
    NotFound = 32,
    NotAFolder = 33,
    IsAFolder = 34,
    AlreadyExists = 35,
    FolderNotEmpty = 36,
    InvalidName = 37,
    NameTooLong = 38,
    RootFolder = 39,
    IntoItself = 40,
    NoSpace = 41,
    FileTooLarge = 42,
    /// The volume is damaged; [`crate::call::ERROR_DETAIL`] says how.
    Corrupt = 43,
    /// The volume is of a kind the system cannot use;
    /// [`crate::call::ERROR_DETAIL`] says why.
    Unsupported = 44,
    NotMounted = 45,
    DiskOutOfRange = 46,
    DiskDeviceError = 47,
    DiskTimeout = 48,
    DiskRemoved = 49,
    /// Somebody else has it: a part of a disk that was claimed or belongs to
    /// a mounted volume, a file that is open, an interface of a device.
    InUse = 50,
    /// The two places lie on different volumes. A file cannot be renamed from
    /// one to the other, only copied.
    OtherVolume = 51,
    /// Nothing can be changed on the volume; [`crate::call::ERROR_DETAIL`]
    /// says why.
    ReadOnlyVolume = 52,
    /// The volume is encrypted, and its password was not given yet.
    VolumeLocked = 53,
    /// The program has no handle with this number, or the handle stands for
    /// something that cannot do this. A claim of a part of a disk is a handle, too.
    BadHandle = 54,
    /// The program has as many handles of this kind as a program can have.
    TooManyOpen = 55,
    /// The end of the pipe that is read from is closed: nobody would ever
    /// read what is written.
    BrokenPipe = 56,
    /// The volume has room, but as many files and folders as it can have.
    TooManyFiles = 57,

    // The registry.
    /// The text is not a key of the registry.
    BadKey = 64,
    /// The text is not a value the registry can hold.
    BadValue = 65,
    /// The branch of the registry holds as many values as a branch can.
    BranchFull = 66,

    // The network.
    /// There is no adapter, no cable, or no address yet.
    NoNetwork = 80,
    /// The name servers know no machine of that name.
    NameNotKnown = 81,
    /// No name server is known to ask.
    NoNameServer = 82,
    /// The other machine does not take connections on that port.
    Refused = 83,
    /// The connection is over: the other side has ended it, or it broke.
    ConnectionClosed = 84,
    /// Another socket has the port.
    PortInUse = 85,
    /// The program has as many sockets as a program can have, or the
    /// system as many as it can.
    TooManySockets = 86,
    /// The program has no socket of that number.
    NoSuchSocket = 87,
    /// The socket is not connected, or not in the state the call needs.
    NotConnected = 88,
    /// The firewall does not let the program reach the other machine.
    Blocked = 89,

    // Devices.
    /// There is no such device.
    NoSuchDevice = 96,
    /// The device was there and was taken away.
    DeviceGone = 97,
    /// The device answered that it does not do this.
    DeviceRefused = 98,
    /// The device needs more of the bus at a steady pace than is left.
    NoBandwidth = 99,

    /// A code this version of the contract does not know.
    Unknown = 0xFFFF,
}

impl Error {
    /// The error with the given code.
    pub const fn from_code(code: u32) -> Self {
        match code {
            1 => Error::BadCall,
            2 => Error::BadAddress,
            3 => Error::BadText,
            4 => Error::BadArgument,
            5 => Error::NoMemory,
            6 => Error::NotAllowed,
            7 => Error::Interrupted,
            8 => Error::TimedOut,
            9 => Error::Ended,
            10 => Error::NoSuchProgram,
            11 => Error::NotAProgram,
            12 => Error::TooManyPrograms,
            13 => Error::NoWindow,
            14 => Error::TooManyWindows,
            15 => Error::Cancelled,
            16 => Error::Busy,
            17 => Error::TooManyThreads,
            18 => Error::WrongVersion,
            19 => Error::NotOffered,
            20 => Error::FirmwareError,
            32 => Error::NotFound,
            33 => Error::NotAFolder,
            34 => Error::IsAFolder,
            35 => Error::AlreadyExists,
            36 => Error::FolderNotEmpty,
            37 => Error::InvalidName,
            38 => Error::NameTooLong,
            39 => Error::RootFolder,
            40 => Error::IntoItself,
            41 => Error::NoSpace,
            42 => Error::FileTooLarge,
            43 => Error::Corrupt,
            44 => Error::Unsupported,
            45 => Error::NotMounted,
            46 => Error::DiskOutOfRange,
            47 => Error::DiskDeviceError,
            48 => Error::DiskTimeout,
            49 => Error::DiskRemoved,
            50 => Error::InUse,
            51 => Error::OtherVolume,
            52 => Error::ReadOnlyVolume,
            53 => Error::VolumeLocked,
            54 => Error::BadHandle,
            55 => Error::TooManyOpen,
            56 => Error::BrokenPipe,
            57 => Error::TooManyFiles,
            64 => Error::BadKey,
            65 => Error::BadValue,
            66 => Error::BranchFull,
            80 => Error::NoNetwork,
            81 => Error::NameNotKnown,
            82 => Error::NoNameServer,
            83 => Error::Refused,
            84 => Error::ConnectionClosed,
            85 => Error::PortInUse,
            86 => Error::TooManySockets,
            87 => Error::NoSuchSocket,
            88 => Error::NotConnected,
            89 => Error::Blocked,
            96 => Error::NoSuchDevice,
            97 => Error::DeviceGone,
            98 => Error::DeviceRefused,
            99 => Error::NoBandwidth,
            _ => Error::Unknown,
        }
    }

    /// What the register holds that answers a failed call.
    pub const fn to_answer(self) -> u64 {
        (-(self as u32 as i64)) as u64
    }

    /// The error in a few words, in English: for the log, and for what a
    /// program compares. A message to the user has `shown(&error)`, which says
    /// them in the language in use.
    pub const fn message(self) -> &'static str {
        match self {
            Error::BadCall => t!("the system has no such call"),
            Error::BadAddress => t!("the memory named is not the program's to use"),
            Error::BadText => t!("the text is not valid UTF-8"),
            Error::BadArgument => t!("a value makes no sense here"),
            Error::NoMemory => t!("not enough memory"),
            Error::NotAllowed => t!("not allowed"),
            Error::Interrupted => t!("the program is being ended"),
            Error::TimedOut => t!("it took too long"),
            Error::Ended => t!("it has ended"),
            Error::NoSuchProgram => t!("no such program"),
            Error::NotAProgram => t!("not a program the system can start"),
            Error::TooManyPrograms => t!("too many programs are running"),
            Error::NoWindow => t!("the program has no window"),
            Error::TooManyWindows => t!("too many windows are open"),
            Error::Cancelled => t!("it was called off"),
            Error::Busy => t!("too much at once"),
            Error::TooManyThreads => t!("too many threads are running"),
            Error::WrongVersion => t!("the version that is there is too old"),
            Error::NotOffered => t!("this computer does not offer it"),
            Error::FirmwareError => t!("the firmware reported an error"),
            Error::NotFound => t!("no such file or folder"),
            Error::NotAFolder => t!("not a folder"),
            Error::IsAFolder => t!("is a folder"),
            Error::AlreadyExists => t!("already exists"),
            Error::FolderNotEmpty => t!("folder is not empty"),
            Error::InvalidName => t!("invalid name"),
            Error::NameTooLong => t!("name is too long"),
            Error::RootFolder => t!("not possible for the root folder"),
            Error::IntoItself => t!("a folder cannot be moved into itself"),
            Error::NoSpace => t!("no space left"),
            Error::FileTooLarge => t!("file would be larger than 4 GiB"),
            Error::Corrupt => t!("file system is damaged"),
            Error::Unsupported => t!("unsupported volume"),
            Error::NotMounted => t!("no file system is mounted"),
            Error::DiskOutOfRange => t!("disk error (access outside of the device)"),
            Error::DiskDeviceError => t!("disk error (device reported an error)"),
            Error::DiskTimeout => t!("disk error (device did not respond)"),
            Error::DiskRemoved => t!("disk error (device is no longer connected)"),
            Error::InUse => t!("it is in use"),
            Error::OtherVolume => t!("it is on another volume"),
            Error::ReadOnlyVolume => t!("the volume can only be read"),
            Error::VolumeLocked => t!("the volume is locked"),
            Error::BadHandle => t!("nothing is open under that number"),
            Error::TooManyOpen => t!("too many are in use at once"),
            Error::BrokenPipe => t!("nobody reads from the pipe any more"),
            Error::TooManyFiles => t!("the volume has as many files as it can have"),
            Error::BadKey => t!("not a key of the registry"),
            Error::BadValue => t!("not a value the registry can hold"),
            Error::BranchFull => t!("the branch of the registry is full"),
            Error::NoNetwork => t!("the network is not connected"),
            Error::NameNotKnown => t!("no computer of that name is known"),
            Error::NoNameServer => t!("no name server is known to ask"),
            Error::Refused => t!("the other computer refused the connection"),
            Error::ConnectionClosed => t!("the connection is closed"),
            Error::PortInUse => t!("the port is in use"),
            Error::TooManySockets => t!("too many connections are open"),
            Error::NoSuchSocket => t!("no such connection"),
            Error::NotConnected => t!("not connected"),
            Error::Blocked => t!("the firewall does not let this program connect there"),
            Error::NoSuchDevice => t!("no such device"),
            Error::DeviceGone => t!("the device is no longer connected"),
            Error::DeviceRefused => t!("the device refused"),
            Error::NoBandwidth => t!("the bus has no room for it"),
            Error::Unknown => t!("an error this program does not know"),
        }
    }
}

impl Say for Error {
    fn say(&self, to: &mut Speaker<'_>) -> core::fmt::Result {
        Word(self.message()).say(to)
    }
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.message())
    }
}

/// Reads the answer of a system call: the result, or the error.
pub const fn decode(answer: u64) -> Result<u64, Error> {
    let signed = answer as i64;
    if signed >= 0 {
        Ok(answer)
    } else if signed >= -0xFFFF {
        Err(Error::from_code((-signed) as u32))
    } else {
        Err(Error::Unknown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout;

    #[test]
    fn answers_carry_results_and_errors() {
        assert_eq!(decode(0), Ok(0));
        assert_eq!(decode(4096), Ok(4096));
        assert_eq!(decode(Error::BadAddress.to_answer()), Err(Error::BadAddress));
        assert_eq!(decode(Error::DiskRemoved.to_answer()), Err(Error::DiskRemoved));
        // The highest address a program can be handed is far from negative.
        assert_eq!(decode(layout::USER_END - 1), Ok(layout::USER_END - 1));
        assert_eq!(decode(u64::MAX - 0x1_0000), Err(Error::Unknown));
    }

    #[test]
    fn every_error_has_its_own_code_and_words() {
        for code in 0..256u32 {
            let error = Error::from_code(code);
            if error != Error::Unknown {
                assert_eq!(error as u32, code);
                assert!(!error.message().is_empty());
            }
        }
        assert_eq!(Error::from_code(0), Error::Unknown);
    }

    /// Some errors are the answer for things of several kinds. A user who wants to hear a ninth
    /// sound is not to be told of files.
    #[test]
    fn an_error_names_no_thing_that_it_may_not_be_about() {
        const THINGS: [&str; 10] =
            ["file", "folder", "pipe", "lock", "library", "libraries", "interface", "sound", "disk", "volume"];
        let used_for_many = [
            // Files, pipes, libraries, locks, interfaces of USB devices, parts of disks, sounds.
            Error::TooManyOpen,
            Error::BadHandle,
            Error::Busy,
            Error::NotOffered,
            Error::NotAllowed,
        ];
        for error in used_for_many {
            let words = error.message();
            assert!(!THINGS.iter().any(|thing| words.contains(thing)), "{error:?}: {words}");
        }
    }
}
