//! Fetching from the web: what an address names goes into memory or into a
//! file. (The feature `web`.)
//!
//! ```ignore
//! use duffos_sdk::lang::shown;
//! use duffos_sdk::web::{self, Options};
//!
//! let options = Options::up_to(64 * 1024);
//! match web::to_memory("https://example.org/news.txt", &options, &mut |_| true) {
//!     Ok((_, news)) => show(&news),
//!     Err(error) => println!("{}", shown(&error)),
//! }
//! ```
//!
//! What a server sends is not to be trusted, and is not trusted here: the
//! module [`duffos_fetch`] says what is held against it. The one thing the
//! program has to say itself is how long the thing may be.
//!
//! Every call returns when all has come, or when something is wrong. On the
//! way it asks the program, ten times a second at the least, whether to go on,
//! also while the server is looked for and connected to. (Only while the user
//! is asked whether the program may go there it waits for his answer.) A program
//! with a window handles there what waits for it. What was given up leaves
//! nothing behind: no question to a name server and no connection. A request to
//! end the program ends the fetching as well, with [`FetchError::Stopped`], and
//! so does Ctrl+C. A program that fetches in a thread of its own says so with
//! [`Options::beside`]: those two are for the thread that looks after the window,
//! then.
//!
//! # HTTPS
//!
//! An address that begins with `https://` is fetched over an encrypted
//! connection, and only from a server that shows who it is: the module
//! [`duffos_tls`] says what is looked at. There is no option to go on anyway.
//! Trusted is whom Mozilla trusts, and besides whoever has a certificate in
//! `/System/Certificates`, one in each file `<name>.der`; only the user and the
//! programs of the system can put one there. The clock of the computer has to
//! be right to the day.
//!
//! The first bytes come a moment later than without encryption. What
//! encrypts is not in the program: it is the library `tls` of the system
//! ([`crate::library`]), which is opened with the first such address. If it is not there, or is
//! older than what this SDK was made for, what is not encrypted is fetched all the same, and the
//! error for the rest says why.

use alloc::boxed::Box;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

use duffos_abi::{Error, TlsTable};
pub use duffos_fetch::{Done, FetchError, Trouble, Wire, WireError};
use duffos_fetch::{About, Network, PatientWire, PlainWire, Sink, Stop, Store, Wanted};
use duffos_lang::{Said, said};
use duffos_net::IpAddress;
use duffos_tls::{Computer, Library, Seconds, SecureWire, TlsError};

use crate::net::{self, Tcp};
use crate::{fs, library, process, time};

/// Who fetches, as the servers are told.
pub const AGENT: &str = concat!("DuffOS/", env!("CARGO_PKG_VERSION"));

/// How something is fetched.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// What has more bytes than this is not taken.
    pub limit: u64,
    /// How often the server may send on to another address.
    pub redirects: u8,
    /// Nothing is fetched over a connection that is not encrypted.
    pub secure_only: bool,
    /// Goes on with what an earlier attempt has left of a file
    /// ([`to_file`]).
    pub resume: bool,
    /// Another thread looks after the window of the program meanwhile. What the
    /// user wants of that window, Ctrl+C or to close it, does not end the
    /// fetching: perhaps the program asks first, or the keys were for a text.
    /// Only `watch` does.
    pub beside: bool,
}

impl Options {
    /// The usual ones: five other addresses at the most, encrypted or not as
    /// the address says, and an earlier attempt is gone on with.
    pub const fn up_to(limit: u64) -> Self {
        Self { limit, redirects: 5, secure_only: false, resume: true, beside: false }
    }

    fn wanted<'a>(&self, url: &'a str) -> Wanted<'a> {
        Wanted {
            redirects: self.redirects,
            limit: self.limit,
            secure_only: self.secure_only,
            ..Wanted::new(url, AGENT)
        }
    }
}

/// How far something has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    /// This many bytes are there.
    pub done: u64,
    /// This many there will be, if the server has said so.
    pub total: Option<u64>,
    /// So many milliseconds ago it began.
    pub since_ms: u64,
}

/// Fetches what an address names into memory. `watch` is told how far it has
/// come; `false` ends the fetching.
pub fn to_memory(
    url: &str,
    options: &Options,
    watch: &mut dyn FnMut(&Progress) -> bool,
) -> Result<(Done, Vec<u8>), FetchError> {
    let watched = Watched::new(watch);
    let mut memory = Memory { bytes: Vec::new(), watched: &watched };
    let done = duffos_fetch::fetch(&mut watched.wire(options), &mut memory, &options.wanted(url))?;
    Ok((done, memory.bytes))
}

/// Fetches what an address names into the file at `path`. It has that name
/// only when it is whole; what was there before stays until then. On the way,
/// and after an attempt that failed, it is called `<path>.part`, and the next
/// attempt goes on where that one ended, if [`Options::resume`] says so and
/// the server still has the same.
///
/// `watch` is told how far it has come; `false` ends the fetching.
pub fn to_file(
    url: &str,
    path: &str,
    options: &Options,
    watch: &mut dyn FnMut(&Progress) -> bool,
) -> Result<Done, FetchError> {
    let watched = Watched::new(watch);
    duffos_fetch::to_file(
        &mut watched.wire(options),
        &mut Files,
        &options.wanted(url),
        path,
        options.resume,
        &mut |done, total| watched.tell(done, total),
    )
}

/// Fetches what an address names and hands on every piece as it comes,
/// however many there are. `false` from `sink` ends the fetching.
pub fn fetch(url: &str, sink: &mut dyn FnMut(&[u8]) -> bool) -> Result<Done, FetchError> {
    struct Pieces<'a>(&'a mut dyn FnMut(&[u8]) -> bool);

    impl Sink for Pieces<'_> {
        fn start(&mut self, _: &About<'_>) -> Result<(), Stop> {
            Ok(())
        }

        fn data(&mut self, bytes: &[u8]) -> Result<(), Stop> {
            if (self.0)(bytes) { Ok(()) } else { Err(Stop::ByUser) }
        }

        fn progress(&mut self, _: u64, _: Option<u64>) -> Result<(), Stop> {
            Ok(())
        }
    }

    duffos_fetch::fetch(&mut Connection::new(), &mut Pieces(sink), &Wanted::new(url, AGENT))
}

/// Whoever looks on: he is told how far it is by what takes the bytes, and asked by what waits for them.
struct Watched<'a> {
    watch: RefCell<&'a mut dyn FnMut(&Progress) -> bool>,
    /// What was told last: the bytes that are there, and how many there will be.
    far: Cell<(u64, Option<u64>)>,
    started_ms: u64,
}

impl<'a> Watched<'a> {
    fn new(watch: &'a mut dyn FnMut(&Progress) -> bool) -> Self {
        Self { watch: RefCell::new(watch), far: Cell::new((0, None)), started_ms: time::uptime_ms() }
    }

    /// Tells how far it is, and says whether to go on.
    fn tell(&self, done: u64, total: Option<u64>) -> bool {
        self.far.set((done, total));
        self.goes_on()
    }

    fn goes_on(&self) -> bool {
        let (done, total) = self.far.get();
        let since_ms = time::uptime_ms().saturating_sub(self.started_ms);
        (self.watch.borrow_mut())(&Progress { done, total, since_ms })
    }

    /// The way to the server, which asks in all its waits.
    fn wire(&self, options: &Options) -> SecureWire<PlainWire<Sockets<'_>>, ThisComputer> {
        let sockets = Sockets { beside: options.beside, ..Sockets::asking(|| self.goes_on()) };
        SecureWire::new(PlainWire::new(sockets), ThisComputer)
    }
}

/// Keeps what comes.
struct Memory<'a> {
    bytes: Vec<u8>,
    watched: &'a Watched<'a>,
}

impl Sink for Memory<'_> {
    fn start(&mut self, _: &About<'_>) -> Result<(), Stop> {
        Ok(())
    }

    fn data(&mut self, bytes: &[u8]) -> Result<(), Stop> {
        // The room is taken as the bytes come. How many there will be is only
        // what the server says.
        if self.bytes.try_reserve(bytes.len()).is_err() {
            return Err(Stop::Because(Said::of(&Error::NoMemory)));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }

    fn progress(&mut self, done: u64, total: Option<u64>) -> Result<(), Stop> {
        if self.watched.tell(done, total) { Ok(()) } else { Err(Stop::ByUser) }
    }
}

/// A connection to a server, for a program that speaks something else than
/// HTTP with it: [`Wire`] has what it can do, encrypted or not. It ends when it
/// goes out of scope.
pub struct Connection(SecureWire<PlainWire<Sockets<'static>>, ThisComputer>);

impl Connection {
    /// One that is connected to nothing yet. Its waits end when the window of the program is to be
    /// closed, and with Ctrl+C.
    pub fn new() -> Self {
        Self::with(Sockets::new())
    }

    /// The same, and while it waits for anything it asks `goes_on` ten times a second whether to go
    /// on. If not, that is [`WireError::Stopped`].
    pub fn asking(goes_on: impl FnMut() -> bool + 'static) -> Self {
        Self::with(Sockets::asking(goes_on))
    }

    fn with(sockets: Sockets<'static>) -> Self {
        Self(SecureWire::new(PlainWire::new(sockets), ThisComputer))
    }
}

impl Default for Connection {
    fn default() -> Self {
        Self::new()
    }
}

impl Wire for Connection {
    fn open(&mut self, secure: bool, host: &str, port: u16, ms: u64) -> Result<(), WireError> {
        self.0.open(secure, host, port, ms)
    }

    fn send(&mut self, bytes: &[u8]) -> Result<(), WireError> {
        self.0.send(bytes)
    }

    fn flush(&mut self, ms: u64) -> Result<(), WireError> {
        self.0.flush(ms)
    }

    fn receive(&mut self, buffer: &mut [u8], ms: u64) -> Result<usize, WireError> {
        self.0.receive(buffer, ms)
    }

    fn close(&mut self) {
        self.0.close();
    }

    fn now_ms(&mut self) -> u64 {
        self.0.now_ms()
    }
}

/// A connection to a machine that takes its time: a printer that has to print what it has got
/// before there is room for more. While it waits it asks `goes_on` a few times a second whether to
/// go on. [`PatientWire`] says what else is different.
pub fn patient<'a>(goes_on: impl FnMut() -> bool + 'a) -> impl Wire + 'a {
    // It asks between its own waits, and the way to the network in the middle of them.
    let goes_on = Rc::new(RefCell::new(goes_on));
    let asks = goes_on.clone();
    let sockets = Sockets::asking(move || (asks.borrow_mut())());
    SecureWire::new(PatientWire::new(sockets, move || (goes_on.borrow_mut())()), ThisComputer)
}

/// What the encryption needs of the system.
struct ThisComputer;

/// The certificates of those who are trusted on this computer, beside those
/// whom everybody trusts.
const CERTIFICATES: &str = "/System/Certificates";
/// A certificate has some thousand bytes. A longer file is none, and is not
/// read.
const MAX_CERTIFICATE_BYTES: u64 = 16 * 1024;
/// No more of them are read.
const MAX_CERTIFICATES: usize = 64;

impl Computer for ThisComputer {
    fn library(&mut self) -> Result<Library, TlsError> {
        let table = library::open::<TlsTable>().map_err(|error| match error {
            Error::WrongVersion => TlsError::OldLibrary,
            error => TlsError::NoLibrary(process::describe(error)),
        })?;
        // SAFETY: it is the table of the library `tls`, which keeps to what the contract says of it.
        Ok(unsafe { Library::new(table) })
    }

    fn utc(&mut self) -> Option<Seconds> {
        time::utc()
    }

    fn certificates(&mut self) -> Vec<(String, Vec<u8>)> {
        // Without the folder there are none. If a part of it cannot be read, those that are left
        // count.
        let entries = fs::list_readable(CERTIFICATES).map(|listing| listing.entries).unwrap_or_default().into_iter();
        let files = entries.filter(|entry| !entry.is_folder && entry.name.to_ascii_lowercase().ends_with(".der"));
        let read = |entry: fs::Entry| {
            let path = format!("{CERTIFICATES}/{}", entry.name);
            // One that cannot be read is no certificate, and is named as such
            // when somebody is missed.
            let bytes = if entry.size <= MAX_CERTIFICATE_BYTES { fs::read(&path).unwrap_or_default() } else { Vec::new() };
            (path, bytes)
        };
        files.take(MAX_CERTIFICATES).map(read).collect()
    }
}

/// So long the thread of the window has for taking an event out of the queue, before a call that
/// ended because of it is made again.
const TAKEN_MS: u64 = 10;
/// How often it is asked whether to go on.
const ASKED_MS: u64 = 100;
/// What a call takes beyond its time is the user's if it is more than this. Less is the computer's, which is busy.
const LATE_MS: u64 = 500;

/// The network as the system calls have it.
struct Sockets<'a> {
    /// [`Options::beside`].
    beside: bool,
    /// Whether to go on, if there is somebody who can be asked for it.
    goes_on: Option<Box<dyn FnMut() -> bool + 'a>>,
    /// How long the user has taken to say whether the program may go somewhere.
    asked_ms: u64,
}

impl<'a> Sockets<'a> {
    fn new() -> Self {
        Self { beside: false, goes_on: None, asked_ms: 0 }
    }

    fn asking(goes_on: impl FnMut() -> bool + 'a) -> Self {
        Self { goes_on: Some(Box::new(goes_on)), ..Self::new() }
    }

    /// Waits so long for something, with a system call that is made again and again for a short time, and asks in between
    /// whether to go on. `call` says `None` if it has not happened yet. [`Error::Interrupted`]: it is not wanted any more.
    ///
    /// The system cuts every such call of a program short while a request to close its window, or Ctrl+C, is among the
    /// events; beside the window it is made again then. (In a program that is being ended no thread comes back from the
    /// sleep.)
    ///
    /// A call takes no longer than it is told, but for one thing: the firewall asks the user first. What it took beyond
    /// its time was his.
    fn wait<T>(&mut self, ms: u64, mut call: impl FnMut(u64) -> Result<Option<T>, Error>) -> Result<T, Error> {
        let end_ms = self.now_ms().saturating_add(ms);
        loop {
            let left_ms = end_ms.saturating_sub(self.now_ms());
            let step_ms = left_ms.min(ASKED_MS);
            let began_ms = time::uptime_ms();
            let result = call(step_ms);
            let late_ms = time::uptime_ms().saturating_sub(began_ms).saturating_sub(step_ms);
            if late_ms > LATE_MS {
                self.asked_ms += late_ms;
            }
            let was_cut_short = match result {
                Ok(Some(value)) => return Ok(value),
                Ok(None) => false,
                Err(Error::Interrupted) if self.beside => true,
                Err(error) => return Err(error),
            };
            // A last step that was cut short has some of its time left still.
            if left_ms == 0 || left_ms == step_ms && !was_cut_short {
                return Err(Error::TimedOut);
            }
            if self.goes_on.as_mut().is_some_and(|goes_on| !goes_on()) {
                return Err(Error::Interrupted);
            }
            if was_cut_short {
                time::sleep_ms(TAKEN_MS)?;
            }
        }
    }
}

/// What a call says that can be made again as if nothing had been, once its time is over.
fn or_not_yet<T>(result: Result<T, Error>) -> Result<Option<T>, Error> {
    match result {
        Err(Error::TimedOut) => Ok(None),
        other => other.map(Some),
    }
}

fn wire_error(error: Error) -> WireError {
    match error {
        Error::TimedOut => WireError::Quiet,
        Error::Interrupted => WireError::Stopped,
        error => WireError::Failed(Said::of(&error)),
    }
}

impl Network for Sockets<'_> {
    type Socket = Tcp;

    fn offline(&mut self) -> Option<&'static str> {
        let status = net::status();
        (!status.is_connected()).then(|| status.sentence())
    }

    fn resolve(&mut self, name: &str, port: u16, ms: u64) -> Result<Vec<IpAddress>, WireError> {
        let found = self.wait(ms, |ms| net::look_for(name, port, ms));
        if matches!(found, Err(Error::TimedOut | Error::Interrupted)) {
            net::give_up_name(name);
        }
        found.map_err(wire_error)
    }

    fn connect(&mut self, address: IpAddress, port: u16, ms: u64) -> Result<Tcp, WireError> {
        // One that is given up on the way goes with its socket.
        let mut socket = None;
        let connected = self.wait(ms, |ms| {
            let mut opened = match socket.take() {
                Some(opened) => opened,
                None => Tcp::open()?,
            };
            let stands = opened.go_on_to(address, port, ms);
            socket = Some(opened);
            Ok(if stands? { socket.take() } else { None })
        });
        connected.map_err(|error| match error {
            // There is a network, and the computer has no address of that kind in it.
            Error::NoNetwork if net::status().is_connected() => {
                WireError::Failed(said!("this network has no way to an address of that kind"))
            }
            error => wire_error(error),
        })
    }

    fn send(&mut self, socket: &mut Tcp, bytes: &[u8], ms: u64) -> Result<usize, WireError> {
        self.wait(ms, |ms| or_not_yet(socket.send(bytes, ms))).map_err(wire_error)
    }

    fn flush(&mut self, socket: &mut Tcp, ms: u64) -> Result<(), WireError> {
        self.wait(ms, |ms| or_not_yet(socket.flush(ms))).map_err(wire_error)
    }

    fn receive(&mut self, socket: &mut Tcp, buffer: &mut [u8], ms: u64) -> Result<usize, WireError> {
        match self.wait(ms, |ms| or_not_yet(socket.receive(buffer, ms))) {
            Err(Error::ConnectionClosed) => Err(WireError::Failed(said!("the connection was cut before the end"))),
            other => other.map_err(wire_error),
        }
    }

    fn close(&mut self, socket: Tcp) {
        drop(socket);
    }

    fn now_ms(&mut self) -> u64 {
        time::uptime_ms().saturating_sub(self.asked_ms)
    }
}

/// The files as the system calls have them, for whoever fetches into one with
/// [`duffos_fetch`] itself.
pub struct Files;

fn words(error: Error) -> Said {
    Said::of(&fs::describe(error))
}

impl Store for Files {
    fn size(&mut self, path: &str) -> Result<Option<u64>, Said> {
        match fs::metadata(path) {
            Ok(entry) if entry.is_folder => Err(words(Error::IsAFolder)),
            Ok(entry) => Ok(Some(entry.size)),
            Err(Error::NotFound) => Ok(None),
            Err(error) => Err(words(error)),
        }
    }

    fn read(&mut self, path: &str) -> Result<Vec<u8>, Said> {
        fs::read(path).map_err(words)
    }

    fn write(&mut self, path: &str, bytes: &[u8]) -> Result<(), Said> {
        fs::write(path, bytes).map_err(words)
    }

    fn append(&mut self, path: &str, bytes: &[u8]) -> Result<(), Said> {
        fs::append(path, bytes).map_err(words)
    }

    fn replace(&mut self, from: &str, to: &str) -> Result<(), Said> {
        fs::replace(from, to).map_err(words)
    }

    fn remove(&mut self, path: &str) -> Result<(), Said> {
        fs::remove(path).map_err(words)
    }
}
