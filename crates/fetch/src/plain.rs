//! The way to a server that is not encrypted.

use alloc::vec::Vec;

use duffos_lang::said;
use duffos_net::IpAddress;
use duffos_net::tries::patience_ms;

use crate::{Wire, WireError};

/// How long a name may take: long enough for the second name server to be
/// asked when the first one is silent.
const NAME_MS: u64 = 12_000;
/// How long a server may take to accept a few hundred bytes.
const SEND_MS: u64 = 30_000;

/// The network of the computer, as the system gives it: names, and
/// connections (TCP). A wait that is over without a result ends with
/// [`WireError::Quiet`].
pub trait Network {
    /// A connection.
    type Socket;

    /// Why there is no network, in a sentence without the stop at its end
    /// ([`duffos_net::Status::sentence`]); nothing if there is one.
    fn offline(&mut self) -> Option<&'static str>;
    /// The addresses of a name, in the order in which they are to be tried. One that is an address is its own. The port is the one that is to be connected to there:
    /// the system may ask the user about it.
    fn resolve(&mut self, name: &str, port: u16, ms: u64) -> Result<Vec<IpAddress>, WireError>;
    fn connect(&mut self, address: IpAddress, port: u16, ms: u64) -> Result<Self::Socket, WireError>;
    /// Sends bytes and says how many were taken, at least one.
    fn send(&mut self, socket: &mut Self::Socket, bytes: &[u8], ms: u64) -> Result<usize, WireError>;
    /// Waits until the other side has everything that was sent, and says nothing if
    /// it does. [`WireError::Quiet`]: it did not within this many milliseconds.
    fn flush(&mut self, socket: &mut Self::Socket, ms: u64) -> Result<(), WireError>;
    /// Receives bytes and says how many. Zero: the other side has ended the
    /// connection in good order.
    fn receive(&mut self, socket: &mut Self::Socket, buffer: &mut [u8], ms: u64) -> Result<usize, WireError>;
    /// Ends the connection in good order.
    fn close(&mut self, socket: Self::Socket);
    /// Ends it in the middle of something ([`Wire::give_up`]).
    fn give_up(&mut self, socket: Self::Socket) {
        self.close(socket);
    }
    /// Ends it before the answer has come ([`Wire::leave`]).
    fn leave(&mut self, socket: Self::Socket) {
        self.close(socket);
    }
    /// The answer to [`Wire::ends`].
    fn ends(&self) -> bool {
        true
    }
    /// Milliseconds since some moment in the past. The clock stands still while the user is asked whether the program may
    /// go there: nothing here is to be given up because he takes his time.
    fn now_ms(&mut self) -> u64;
}

/// A [`Wire`] that sends everything as it is.
pub struct PlainWire<N: Network> {
    network: N,
    socket: Option<N::Socket>,
}

impl<N: Network> PlainWire<N> {
    pub fn new(network: N) -> Self {
        Self { network, socket: None }
    }

    /// Sends what there is room for within the time, at least one byte, and says how much
    /// that was.
    pub(crate) fn send_some(&mut self, bytes: &[u8], ms: u64) -> Result<usize, WireError> {
        let socket = self.socket.as_mut().ok_or_else(not_open)?;
        self.network.send(socket, bytes, ms).map(|sent| sent.min(bytes.len()))
    }

    /// Connects to the first of the addresses that answers. All of them
    /// together have until `end_ms`, and none can use up the time of those
    /// behind it ([`patience_ms`]).
    fn connect(&mut self, addresses: &[IpAddress], port: u16, end_ms: u64) -> Result<N::Socket, WireError> {
        let mut failure = WireError::Failed(said!("no computer of that name is known"));
        for (at, &address) in addresses.iter().enumerate() {
            let left_ms = end_ms.saturating_sub(self.network.now_ms());
            match self.network.connect(address, port, patience_ms(left_ms, addresses.len() - 1 - at)) {
                Ok(socket) => return Ok(socket),
                Err(WireError::Stopped) => return Err(WireError::Stopped),
                Err(WireError::Quiet) => failure = no_answer(),
                Err(error) => failure = error,
            }
        }
        Err(failure)
    }
}

fn no_answer() -> WireError {
    WireError::Failed(said!("the server does not answer"))
}

/// The connection of a wire on which none was opened is over.
fn not_open() -> WireError {
    WireError::Failed(said!("the connection is closed"))
}

impl<N: Network> Wire for PlainWire<N> {
    fn open(&mut self, secure: bool, host: &str, port: u16, ms: u64) -> Result<(), WireError> {
        self.close();
        if secure {
            return Err(WireError::NoSecure);
        }
        if let Some(why) = self.network.offline() {
            return Err(WireError::Offline(why));
        }
        // An address of IPv6 has brackets in one of the web, for it has colons itself. To the network it is the same without.
        let host = host.strip_prefix('[').and_then(|host| host.strip_suffix(']')).unwrap_or(host);
        let end_ms = self.network.now_ms().saturating_add(ms);
        let addresses = match self.network.resolve(host, port, ms.min(NAME_MS)) {
            Ok(addresses) => addresses,
            Err(WireError::Quiet) => return Err(WireError::Failed(said!("no name server answered"))),
            Err(error) => return Err(error),
        };
        self.socket = Some(self.connect(&addresses, port, end_ms)?);
        Ok(())
    }

    fn send(&mut self, mut bytes: &[u8]) -> Result<(), WireError> {
        let end_ms = self.network.now_ms().saturating_add(SEND_MS);
        while !bytes.is_empty() {
            let left_ms = end_ms.saturating_sub(self.network.now_ms());
            match self.send_some(bytes, left_ms) {
                Ok(sent) => bytes = &bytes[sent..],
                Err(WireError::Quiet) => return Err(no_answer()),
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    fn flush(&mut self, ms: u64) -> Result<(), WireError> {
        let socket = self.socket.as_mut().ok_or_else(not_open)?;
        self.network.flush(socket, ms)
    }

    fn receive(&mut self, buffer: &mut [u8], ms: u64) -> Result<usize, WireError> {
        let socket = self.socket.as_mut().ok_or_else(not_open)?;
        self.network.receive(socket, buffer, ms)
    }

    fn close(&mut self) {
        if let Some(socket) = self.socket.take() {
            self.network.close(socket);
        }
    }

    fn give_up(&mut self) {
        if let Some(socket) = self.socket.take() {
            self.network.give_up(socket);
        }
    }

    fn leave(&mut self) {
        if let Some(socket) = self.socket.take() {
            self.network.leave(socket);
        }
    }

    fn ends(&self) -> bool {
        self.network.ends()
    }

    fn now_ms(&mut self) -> u64 {
        self.network.now_ms()
    }
}

impl<N: Network> Drop for PlainWire<N> {
    fn drop(&mut self) {
        self.close();
    }
}
