//! A line between a client and a server, both in this process: what one sends
//! is there for the other at once. On the way it can be cut off, changed and
//! handed out in pieces.

use std::sync::Arc;

use duffos_fetch::{Wire, WireError};
use duffos_lang::said;
use rustls::ServerConfig;

use crate::lab_tls::Server;

/// What the server does once somebody has asked it something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Sends these bytes and says that it was all.
    Whole(Vec<u8>),
    /// Sends these bytes, and the line ends.
    Cut(Vec<u8>),
    /// Sends back what comes.
    Echo,
    /// Nothing.
    Silent,
}

/// Something is done to what the server sends, before it is there: `at` is how
/// many bytes have come from it before these.
pub type Meddler = Box<dyn FnMut(usize, &mut Vec<u8>)>;

pub struct Line {
    config: Arc<ServerConfig>,
    pub server: Option<Server>,
    pub answer: Answer,
    /// What the server has heard, in the clear.
    pub heard: Vec<u8>,
    /// What the server has against the client.
    pub complaint: Option<String>,
    /// What is on its way to the client.
    coming: Vec<u8>,
    pub meddler: Option<Meddler>,
    /// Bytes are handed out in pieces no larger than this.
    pub piece: usize,
    /// How many have been handed out, and how many the client has sent.
    pub came: usize,
    pub went: usize,
    pub sent_by_server: usize,
    /// The line ends after so many bytes.
    pub cut_after: Option<usize>,
    /// So often something can be sent, and then no more.
    pub sends_left: usize,
    /// So often the server takes nothing at first: the line keeps what is sent, and says so.
    pub stalls: usize,
    kept: Vec<u8>,
    /// The server takes nothing in, and says nothing.
    pub dead: bool,
    pub now_ms: u64,
    /// So long it takes until a piece is there.
    pub piece_ms: u64,
    pub is_open: bool,
}

impl Line {
    pub fn new(config: ServerConfig, answer: Answer) -> Self {
        Self {
            config: Arc::new(config),
            server: None,
            answer,
            heard: Vec::new(),
            complaint: None,
            coming: Vec::new(),
            meddler: None,
            piece: usize::MAX,
            came: 0,
            went: 0,
            sent_by_server: 0,
            cut_after: None,
            sends_left: usize::MAX,
            stalls: 0,
            kept: Vec::new(),
            dead: false,
            now_ms: 1000,
            piece_ms: 0,
            is_open: false,
        }
    }

    /// One that somebody has connected to already.
    pub fn open(config: ServerConfig, answer: Answer) -> Self {
        let mut line = Self::new(config, answer);
        Wire::open(&mut line, false, "files.lab", 443, 1000).unwrap();
        line
    }

    /// Puts bytes on the line that are not of the server.
    pub fn put(&mut self, bytes: &[u8]) {
        self.coming.extend_from_slice(bytes);
    }

    /// The server says something without having been asked.
    pub fn say(&mut self, bytes: &[u8]) {
        self.server.as_mut().unwrap().send(bytes).unwrap();
        self.collect();
    }

    /// The line is over once all that is on its way has come.
    fn is_over(&self) -> bool {
        let Some(server) = &self.server else {
            return true;
        };
        let said_all = !self.heard.is_empty() && matches!(self.answer, Answer::Whole(_) | Answer::Cut(_));
        said_all || server.ended || self.complaint.is_some()
    }

    /// Whatever the server wants to say goes on the line.
    fn collect(&mut self) {
        let server = self.server.as_mut().unwrap();
        let mut bytes = std::mem::take(&mut server.outgoing);
        if let Some(meddler) = &mut self.meddler {
            meddler(self.sent_by_server, &mut bytes);
        }
        self.sent_by_server += bytes.len();
        self.coming.extend(bytes);
    }
}

impl Wire for Line {
    fn open(&mut self, secure: bool, _: &str, _: u16, _: u64) -> Result<(), WireError> {
        assert!(!secure, "nobody asks the lower line to encrypt");
        assert!(!self.is_open, "a connection is open still");
        self.server = Some(Server::new(self.config.clone()).unwrap());
        self.is_open = true;
        Ok(())
    }

    fn send(&mut self, bytes: &[u8]) -> Result<(), WireError> {
        assert!(self.is_open, "nothing is connected");
        self.kept.extend_from_slice(bytes);
        if self.stalls > 0 {
            self.stalls -= 1;
            self.now_ms += 5000;
            return Err(WireError::Quiet);
        }
        let bytes = &std::mem::take(&mut self.kept)[..];
        if bytes.is_empty() {
            return Ok(());
        }
        let Some(left) = self.sends_left.checked_sub(1) else {
            return Err(gone());
        };
        self.sends_left = left;
        self.went += bytes.len();
        if self.dead || self.complaint.is_some() {
            return Ok(());
        }
        let server = self.server.as_mut().unwrap();
        match server.take(bytes) {
            Ok(plain) if !plain.is_empty() => {
                self.heard.extend_from_slice(&plain);
                match &self.answer {
                    Answer::Whole(answer) => {
                        server.send(answer).unwrap();
                        server.end().unwrap();
                    }
                    Answer::Cut(answer) => server.send(answer).unwrap(),
                    Answer::Echo => server.send(&plain).unwrap(),
                    Answer::Silent => {}
                }
            }
            Ok(_) => {}
            Err(complaint) => self.complaint = Some(complaint),
        }
        self.collect();
        Ok(())
    }

    fn flush(&mut self, _: u64) -> Result<(), WireError> {
        self.send(&[])
    }

    fn receive(&mut self, buffer: &mut [u8], ms: u64) -> Result<usize, WireError> {
        assert!(self.is_open, "nothing is connected");
        let left = self.cut_after.map_or(usize::MAX, |cut| cut.saturating_sub(self.came));
        if left == 0 {
            return Ok(0);
        }
        if self.coming.is_empty() {
            if self.is_over() {
                return Ok(0);
            }
            self.now_ms += ms;
            return Err(WireError::Quiet);
        }
        let count = self.coming.len().min(buffer.len()).min(self.piece).min(left);
        buffer[..count].copy_from_slice(&self.coming[..count]);
        self.coming.drain(..count);
        self.came += count;
        self.now_ms += self.piece_ms;
        Ok(count)
    }

    fn close(&mut self) {
        self.is_open = false;
    }

    fn now_ms(&mut self) -> u64 {
        self.now_ms
    }
}

/// What is said of a line that nothing can be sent on any more.
pub fn gone() -> WireError {
    WireError::Failed(said!("the connection was cut before the end"))
}

/// A line that nothing can be sent on.
pub struct Broken;

impl Wire for Broken {
    fn open(&mut self, _: bool, _: &str, _: u16, _: u64) -> Result<(), WireError> {
        Ok(())
    }

    fn send(&mut self, _: &[u8]) -> Result<(), WireError> {
        Err(gone())
    }

    fn flush(&mut self, _: u64) -> Result<(), WireError> {
        Err(gone())
    }

    fn receive(&mut self, _: &mut [u8], _: u64) -> Result<usize, WireError> {
        Err(WireError::Stopped)
    }

    fn close(&mut self) {}

    fn now_ms(&mut self) -> u64 {
        0
    }
}
