//! A web and a disk that are made up, for the tests of this crate.
//!
//! The servers are a function from a request to an answer. The answer comes in
//! pieces of any size, and it ends as it is told to: in good order, broken, or
//! not at all.

use std::collections::BTreeMap;

use duffos_fetch::{Store, Wire, WireError};
use duffos_lang::{Said, said};

/// A request, as the server gets it.
#[derive(Clone, Debug)]
pub struct Asked {
    pub secure: bool,
    pub host: String,
    pub port: u16,
    pub request: String,
}

impl Asked {
    pub fn path(&self) -> &str {
        self.request.split(' ').nth(1).unwrap()
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.request.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix(": "))
    }
}

/// How a connection ends after the answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// The server closes it.
    Closed,
    /// It breaks.
    Broken,
    /// Nothing more comes, and it stays open.
    Silent,
}

#[derive(Clone, Debug)]
pub struct Answer {
    pub bytes: Vec<u8>,
    pub end: End,
}

impl Answer {
    pub fn new(head: &str, body: &[u8]) -> Self {
        Self {
            bytes: [head.replace('\n', "\r\n").as_bytes(), b"\r\n", body].concat(),
            end: End::Closed,
        }
    }

    pub fn ending(mut self, end: End) -> Self {
        self.end = end;
        self
    }

    pub fn cut(mut self, at: usize) -> Self {
        self.bytes.truncate(at);
        self
    }
}

/// `200 OK` with a body and its length.
pub fn ok(body: &[u8]) -> Answer {
    Answer::new(&format!("HTTP/1.1 200 OK\nContent-Length: {}\n", body.len()), body)
}

pub fn moved(status: u16, to: &str) -> Answer {
    Answer::new(&format!("HTTP/1.1 {status} Moved\nLocation: {to}\nContent-Length: 5\n"), b"moved")
}

/// A server that knows how to send the rest of a thing, as RFC 9110 has it.
pub fn with_ranges(asked: &Asked, body: &[u8], tag: &str) -> Answer {
    let from = asked.header("Range").map(|range| range.strip_prefix("bytes=").unwrap().strip_suffix('-').unwrap().parse().unwrap());
    let same = asked.header("If-Range").is_none_or(|known| known == tag);
    match from.filter(|_| same) {
        None => Answer::new(&format!("HTTP/1.1 200 OK\nETag: {tag}\nContent-Length: {}\n", body.len()), body),
        Some(from) if from < body.len() => {
            let (length, last, total) = (body.len() - from, body.len() - 1, body.len());
            Answer::new(
                &format!(
                    "HTTP/1.1 206 Partial Content\nETag: {tag}\nContent-Length: {length}\nContent-Range: bytes {from}-{last}/{total}\n"
                ),
                &body[from..],
            )
        }
        Some(_) => Answer::new(
            &format!("HTTP/1.1 416 Range Not Satisfiable\nETag: {tag}\nContent-Length: 0\nContent-Range: bytes */{}\n", body.len()),
            b"",
        ),
    }
}

type Serve = Box<dyn FnMut(&Asked) -> Answer>;

/// The web, and the way to it.
pub struct Web {
    serve: Serve,
    /// Bytes come in pieces no larger than this.
    pub piece: usize,
    /// Each piece takes this long.
    pub piece_ms: u64,
    /// Whether this way can encrypt.
    pub secure: bool,
    /// Why no server can be reached.
    pub closed: Option<WireError>,
    pub now_ms: u64,
    /// Every request, in their order.
    pub asked: Vec<Asked>,
    connection: Option<Connection>,
    pub opened: usize,
}

struct Connection {
    asked: Asked,
    answer: Option<Answer>,
    at: usize,
}

impl Web {
    pub fn new(serve: impl FnMut(&Asked) -> Answer + 'static) -> Self {
        Self {
            serve: Box::new(serve),
            piece: usize::MAX,
            piece_ms: 0,
            secure: true,
            closed: None,
            now_ms: 1000,
            asked: Vec::new(),
            connection: None,
            opened: 0,
        }
    }

    pub fn is_open(&self) -> bool {
        self.connection.is_some()
    }
}

impl Wire for Web {
    fn open(&mut self, secure: bool, host: &str, port: u16, _: u64) -> Result<(), WireError> {
        assert!(self.connection.is_none(), "a connection is open still");
        if secure && !self.secure {
            return Err(WireError::NoSecure);
        }
        if let Some(why) = &self.closed {
            return Err(why.clone());
        }
        let asked = Asked { secure, host: host.into(), port, request: String::new() };
        self.connection = Some(Connection { asked, answer: None, at: 0 });
        self.opened += 1;
        Ok(())
    }

    fn send(&mut self, bytes: &[u8]) -> Result<(), WireError> {
        let connection = self.connection.as_mut().expect("nothing is connected");
        connection.asked.request.push_str(std::str::from_utf8(bytes).unwrap());
        if connection.asked.request.ends_with("\r\n\r\n") {
            // One request, and nothing in it that would be read as another.
            assert_eq!(connection.asked.request.matches("\r\n\r\n").count(), 1);
            assert!(!connection.asked.request.replace("\r\n", "").contains(['\r', '\n']));
            self.asked.push(connection.asked.clone());
            connection.answer = Some((self.serve)(&connection.asked));
        }
        Ok(())
    }

    fn flush(&mut self, _: u64) -> Result<(), WireError> {
        Ok(())
    }

    fn receive(&mut self, buffer: &mut [u8], ms: u64) -> Result<usize, WireError> {
        assert!(ms <= 100, "whoever looks on would wait for {ms} ms");
        let connection = self.connection.as_mut().expect("nothing is connected");
        let answer = connection.answer.as_ref().expect("the request was not sent whole");
        let left = &answer.bytes[connection.at..];
        if left.is_empty() {
            return match answer.end {
                End::Closed => Ok(0),
                End::Broken => Err(WireError::Failed(said!("the connection was cut before the end"))),
                End::Silent => {
                    self.now_ms += ms;
                    Err(WireError::Quiet)
                }
            };
        }
        let count = left.len().min(buffer.len()).min(self.piece);
        buffer[..count].copy_from_slice(&left[..count]);
        connection.at += count;
        self.now_ms += self.piece_ms;
        Ok(count)
    }

    fn close(&mut self) {
        self.connection = None;
    }

    fn now_ms(&mut self) -> u64 {
        self.now_ms
    }
}

/// The files of a disk that is made up. As on the volume of DuffOS, adding to a
/// file makes one that is not there, and a disk that is full has taken what
/// fitted.
#[derive(Default)]
pub struct Disk {
    pub files: BTreeMap<String, Vec<u8>>,
    /// How many bytes all files may have together.
    pub room: Option<usize>,
    /// The path that cannot take the place of anything.
    pub locked: Option<String>,
    /// How often something was added to a file.
    pub appended: usize,
    /// What somebody else does to the files, and after how many times that
    /// something was added to one.
    pub meddler: Option<(usize, Meddler)>,
}

pub type Meddler = fn(&mut BTreeMap<String, Vec<u8>>);

impl Disk {
    pub fn text(&self, path: &str) -> Option<&str> {
        self.files.get(path).map(|bytes| std::str::from_utf8(bytes).unwrap())
    }

    pub fn names(&self) -> Vec<&str> {
        self.files.keys().map(String::as_str).collect()
    }

    fn add(&mut self, path: &str, bytes: &[u8]) -> Result<(), Said> {
        let used: usize = self.files.values().map(Vec::len).sum();
        let fits = self.room.map_or(bytes.len(), |room| room.saturating_sub(used).min(bytes.len()));
        self.files.entry(path.into()).or_default().extend_from_slice(&bytes[..fits]);
        if fits < bytes.len() { Err(said!("no space left")) } else { Ok(()) }
    }
}

impl Store for Disk {
    fn size(&mut self, path: &str) -> Result<Option<u64>, Said> {
        if path == "folder" {
            return Err(said!("is a folder"));
        }
        Ok(self.files.get(path).map(|bytes| bytes.len() as u64))
    }

    fn read(&mut self, path: &str) -> Result<Vec<u8>, Said> {
        self.files.get(path).cloned().ok_or_else(|| said!("no such file or folder"))
    }

    fn write(&mut self, path: &str, bytes: &[u8]) -> Result<(), Said> {
        self.files.insert(path.into(), Vec::new());
        self.add(path, bytes)
    }

    fn append(&mut self, path: &str, bytes: &[u8]) -> Result<(), Said> {
        self.appended += 1;
        self.add(path, bytes)?;
        if let Some((_, meddle)) = self.meddler.take_if(|(after, _)| *after == self.appended) {
            meddle(&mut self.files);
        }
        Ok(())
    }

    fn replace(&mut self, from: &str, to: &str) -> Result<(), Said> {
        if self.locked.as_deref() == Some(to) {
            return Err(said!("not allowed"));
        }
        let bytes = self.files.remove(from).ok_or_else(|| said!("no such file or folder"))?;
        self.files.insert(to.into(), bytes);
        Ok(())
    }

    fn remove(&mut self, path: &str) -> Result<(), Said> {
        self.files.remove(path).map(drop).ok_or_else(|| said!("no such file or folder"))
    }
}

/// Bytes that say where they are.
pub fn row(count: usize) -> Vec<u8> {
    (0..count).map(|at| (at * 31 + at / 251) as u8).collect()
}

/// Numbers that look like chance and are the same in every run.
pub struct Chance(pub u64);

impl Chance {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub fn below(&mut self, end: usize) -> usize {
        (self.next() % end as u64) as usize
    }
}
