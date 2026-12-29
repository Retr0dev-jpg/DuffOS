//! Libraries: code that programs share, in files of its own.
//!
//! What several programs carry with them and is large is worth a file that each of them uses:
//! it is on the disk once, in memory once, and a mistake in it is put right in one place.
//! A library is an executable like a program, with a note like that of a program, in
//! which one more line stands: `library = yes`. Its `id` is the name that programs ask for.
//!
//! It is the file `/System/Libraries/tls.dlib`; nothing else is looked at.
//! [`crate::call::LIBRARY_OPEN`] puts it into the memory of the program,
//! somewhere else in each one as everything there, and answers the address of a table: what begins with a
//! [`LibraryHead`], followed by the addresses of its functions. The table is where the
//! executable says that it starts.
//!
//! The functions have the calling convention of this processor (`extern "sysv64"`) and take
//! whole numbers and addresses, because Rust promises nothing about any other way in which two files can
//! call each other. They run in the program, with its rights and on the stack of whoever calls
//! them. What they keep they have asked the system for, as the program does, so nobody
//! gives back what the other one has asked for. They never call back into the program.
//!
//! What is said here of a table is a promise like that about the system calls: a function that is there
//! does the same for good, and further ones are only added at its end. Then the number
//! [`LibraryHead::interface`] goes up by one. A program names the one it needs at least, and gets that or a later one.

use crate::Plain;

/// How libraries are found, and what their tables say.
pub mod library {
    /// The longest name one can have. It is of small letters, digits and `-`.
    pub const MAX_NAME_BYTES: usize = 32;
    /// What the table of a library begins with: "DuffLib" and a zero.
    pub const MAGIC: u64 = u64::from_le_bytes(*b"DuffLib\0");

    /// The library `tls`: see [`super::TlsTable`].
    pub mod tls {
        /// Nobody is trusted.
        pub const TRUST_NOBODY: u64 = 0;
        /// Those are whom everybody trusts.
        pub const TRUST_EVERYBODYS: u64 = 1;

        /// The two have not agreed yet.
        pub const AGREEING: u64 = 0;
        /// Both can say something.
        pub const OPEN: u64 = 1;
        /// The server has said that nothing more comes.
        pub const ENDED: u64 = 2;
        /// There is no going on. [`super::super::TlsTable::trouble`] says why.
        pub const FAILED: u64 = 3;

        /// Nobody who is trusted has signed the certificate of the server.
        pub const TROUBLE_NOT_TRUSTED: u32 = 1;
        /// The certificate is for others. The texts are the names of some of them.
        pub const TROUBLE_WRONG_NAME: u32 = 2;
        /// The certificate has run out. The numbers: until when it was good, and what time it is.
        pub const TROUBLE_EXPIRED: u32 = 3;
        /// The certificate is not good yet. The numbers: from when on it is, and what time it is.
        pub const TROUBLE_NOT_YET: u32 = 4;
        /// The certificate rests on a key that is too short. The number: how many bits it has.
        pub const TROUBLE_SHORT_KEY: u32 = 5;
        /// The first certificate that the server sends is not its own.
        pub const TROUBLE_WRONG_ORDER: u32 = 6;
        /// The certificate is not for a server.
        pub const TROUBLE_WRONG_PURPOSE: u32 = 7;
        /// The certificate is one for signing others.
        pub const TROUBLE_FOR_SIGNING: u32 = 8;
        /// A signature is not one of the key it should be of.
        pub const TROUBLE_WRONG_SIGNATURE: u32 = 9;
        /// The certificate is none, or damaged.
        pub const TROUBLE_UNREADABLE: u32 = 10;
        /// Something else rules the certificate out.
        pub const TROUBLE_UNFIT: u32 = 11;
        /// The clock cannot be right. The number: what it says.
        pub const TROUBLE_CLOCK: u32 = 12;
        /// There are no random numbers yet that nobody can guess.
        pub const TROUBLE_NO_RANDOM: u32 = 13;
        /// The two have no way of encrypting in common.
        pub const TROUBLE_NO_COMMON_GROUND: u32 = 14;
        /// What answers does not speak TLS.
        pub const TROUBLE_NOT_TLS: u32 = 15;
        /// The server ends it. The text is what it calls the reason.
        pub const TROUBLE_REFUSED: u32 = 16;
        /// The connection was cut off while the two were agreeing.
        pub const TROUBLE_CUT_OFF: u32 = 17;
        /// Somebody does not keep to the rules. The text is for a programmer.
        pub const TROUBLE_BROKEN: u32 = 18;
        /// Whoever has signed for the server is known by a certificate that was added to the list, and
        /// that one has run out. The numbers: until when it was good, and what time it is.
        pub const TROUBLE_SIGNER_EXPIRED: u32 = 19;
        /// The same, and it is not good yet. The numbers: from when on it is, and what time it is.
        pub const TROUBLE_SIGNER_NOT_YET: u32 = 20;
    }
}

/// What the table of every library begins with.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LibraryHead {
    /// [`library::MAGIC`].
    pub magic: u64,
    /// The version of the table.
    pub interface: u32,
    /// How long the table is, with this.
    pub bytes: u32,
}

// SAFETY: whole numbers without a gap between them.
unsafe impl Plain for LibraryHead {}

/// What is wrong with a connection or a certificate.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TlsTrouble {
    /// One of [`library::tls::TROUBLE_NOT_TRUSTED`] and those behind it; 0 if nothing is wrong. A
    /// later library may have others, for which there is always a sentence
    /// ([`TlsTable::text`]).
    pub code: u32,
    /// How many texts there are, besides that sentence.
    pub texts: u32,
    /// What belongs to the code.
    pub numbers: [u64; 2],
}

// SAFETY: whole numbers without a gap between them.
unsafe impl Plain for TlsTrouble {}

/// The library `tls`, interface 1: encrypted connections, for whoever has a connection.
///
/// It has nothing to do with the network. The program hands it what has come from the server
/// (`give`), and sends to the server what it finds there for that (`take`): after each of the other calls
/// there can be something to send, also when one has said that there is no going on. That is
/// then what the server is told about it.
///
/// `trust` and `session` are what `trust_new` and `open` have answered. A connection is used by one
/// thread at a time. An address and a number behind it are a buffer.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct TlsTable {
    pub head: LibraryHead,
    /// `(whom)`: a list of those whose word is taken for who a server is, which begins with
    /// [`library::tls::TRUST_NOBODY`] or [`library::tls::TRUST_EVERYBODYS`].
    pub trust_new: extern "sysv64" fn(u64) -> u64,
    /// `(trust, certificate, bytes, trouble)`: adds one more, by a certificate in the form DER.
    /// Answers 1; or 0, and writes down why not. Connections that are open are not changed by it.
    pub trust_add: unsafe extern "sysv64" fn(u64, *const u8, u64, *mut TlsTrouble) -> u64,
    /// `(trust)`: the list is not needed any more. Connections that are open keep it.
    pub trust_drop: unsafe extern "sysv64" fn(u64),
    /// `(trust, name, bytes, seconds)`: begins a connection to the server of this name, or this
    /// address in digits. The last number is the time, in seconds since the start of 1970. If something is wrong
    /// already, the connection says so ([`library::tls::FAILED`]).
    pub open: unsafe extern "sysv64" fn(u64, *const u8, u64, u64) -> u64,
    /// `(session)`: how it stands: [`library::tls::AGREEING`] and those behind it.
    pub state: unsafe extern "sysv64" fn(u64) -> u64,
    /// `(session, bytes, count)`: takes what has come from the server, and answers how it
    /// stands then.
    pub give: unsafe extern "sysv64" fn(u64, *const u8, u64) -> u64,
    /// `(session, room, bytes)`: writes down what is to be sent to the server next, and answers how
    /// much that is. 0: there is nothing more.
    pub take: unsafe extern "sysv64" fn(u64, *mut u8, u64) -> u64,
    /// `(session, bytes, count)`: encrypts something for the server, and answers how it stands
    /// then.
    pub write: unsafe extern "sysv64" fn(u64, *const u8, u64) -> u64,
    /// `(session, room, bytes)`: writes down what the server has said, and answers how much
    /// that is. 0: there is nothing more yet. What came before something went wrong is there still.
    pub read: unsafe extern "sysv64" fn(u64, *mut u8, u64) -> u64,
    /// `(session)`: the server is to be told that nothing more comes. Answers how it stands then.
    pub end: unsafe extern "sysv64" fn(u64) -> u64,
    /// `(session, trouble)`: what is wrong.
    pub trouble: unsafe extern "sysv64" fn(u64, *mut TlsTrouble),
    /// `(session, which, room, bytes)`: a text of what is wrong. Writes as much of it as there is room for,
    /// and answers how long the whole is. Number 0 is a sentence in English, for whoever does not know the code; the texts
    /// that belong to the code begin with 1.
    pub text: unsafe extern "sysv64" fn(u64, u64, *mut u8, u64) -> u64,
    /// `(session)`: the connection is not needed any more.
    pub close: unsafe extern "sysv64" fn(u64),
}
