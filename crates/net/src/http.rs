//! Fetching a file over HTTP: the address taken apart, the request
//! written, the answer read.
//!
//! HTTP/1.1, one request on one connection that the server closes. The body
//! of an answer comes with its length, in chunks, or until the server closes
//! the connection. Whether the connection is encrypted makes no difference
//! here: the scheme of the address says whether it has to be.
//!
//! A request can also bring something ([`post`]): that is how a printer is spoken to.
//!
//! Nothing a server sends is trusted. What has no end is given up after
//! [`MAX_HEAD`] bytes, and an answer that contradicts itself is an error.
//! `duffos-fetch` does the fetching with this.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;
use core::net::Ipv6Addr;

use duffos_lang::{Say, Speaker, Word, t};

use crate::addr::{Ipv4, name_ok};

/// The head of an answer (its first line and its headers) is not longer
/// than this, and neither is what a body in chunks has beside its bytes.
pub const MAX_HEAD: usize = 16 * 1024;
/// A tag that is longer is of no use, and is not kept.
const MAX_TAG: usize = 256;

/// How a server is spoken to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    /// As it is, for everybody on the way to read.
    Http,
    /// Encrypted, with a server that shows who it is.
    Https,
}

impl Scheme {
    fn of(name: &str) -> Option<Scheme> {
        [Scheme::Http, Scheme::Https].into_iter().find(|scheme| scheme.name().eq_ignore_ascii_case(name))
    }

    /// What stands in front of `://`.
    pub const fn name(self) -> &'static str {
        match self {
            Scheme::Http => "http",
            Scheme::Https => "https",
        }
    }

    /// The port such a server listens on, unless the address names another.
    pub const fn port(self) -> u16 {
        match self {
            Scheme::Http => 80,
            Scheme::Https => 443,
        }
    }
}

/// An address such as `http://files.lab:8080/docs/a.txt?x=1`, taken apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Url {
    pub scheme: Scheme,
    /// The name of the server, or its address as text; one of IPv6 with its
    /// square brackets.
    pub host: String,
    pub port: u16,
    /// What is asked of the server, from the first `/` on.
    pub path: String,
}

/// Why a text is no address that can be fetched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UrlError {
    /// It names another way than HTTP (`ftp://`).
    Scheme,
    /// No server is named, or what is named cannot be a server.
    Host,
    /// The port is no number from 1 to 65535.
    Port,
    /// It has a blank or another sign that cannot be in an address.
    Sign,
}

impl UrlError {
    /// The error in a few words, in English.
    pub const fn message(self) -> &'static str {
        match self {
            UrlError::Scheme => t!("only addresses that begin with http:// or https:// can be fetched"),
            UrlError::Host => t!("the address names no server"),
            UrlError::Port => t!("the port in the address is not a number from 1 to 65535"),
            UrlError::Sign => t!("the address has a sign in it that cannot be in an address"),
        }
    }
}

impl Say for UrlError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        Word(self.message()).say(to)
    }
}

impl fmt::Display for UrlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

/// Whether every sign of a text can be in an address.
fn signs_ok(text: &str) -> Result<(), UrlError> {
    if text.bytes().any(|byte| byte <= b' ' || byte >= 0x7F) { Err(UrlError::Sign) } else { Ok(()) }
}

/// What stands in front of the first `:`, if it can be the name of a scheme,
/// and what follows.
fn scheme_in(text: &str) -> Option<(&str, &str)> {
    let (name, rest) = text.split_once(':')?;
    let named = name.starts_with(|first: char| first.is_ascii_alphabetic())
        && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"+-.".contains(&byte));
    named.then_some((name, rest))
}

/// A path without the steps `.` and `..`, which do not lead out of the root.
/// What follows a `?` is no path and stays as it is.
fn tidy(path: &str) -> String {
    let (path, query) = path.split_at(path.find('?').unwrap_or(path.len()));
    let mut kept: Vec<&str> = Vec::new();
    let mut parts = path.split('/').skip(1).peekable();
    while let Some(part) = parts.next() {
        if part == ".." {
            kept.pop();
        }
        if part != "." && part != ".." {
            kept.push(part);
        } else if parts.peek().is_none() {
            // A step at the end names a folder.
            kept.push("");
        }
    }
    format!("/{}{query}", kept.join("/"))
}

impl Url {
    /// Takes an address apart. `http://` may be left out.
    pub fn parse(text: &str) -> Result<Url, UrlError> {
        signs_ok(text)?;
        match scheme_in(text).and_then(|(name, rest)| Some((name, rest.strip_prefix("//")?))) {
            Some((name, rest)) => Url::at(Scheme::of(name).ok_or(UrlError::Scheme)?, rest),
            None => Url::at(Scheme::Http, text),
        }
    }

    /// The address that `location` stands for when this one led to it: a
    /// server says so where something is now. It is a whole address, or what
    /// is different from this one: `//other.lab/a`, `/docs/a.txt`, `a.txt`,
    /// `../a.txt`, `?page=2`.
    pub fn join(&self, location: &str) -> Result<Url, UrlError> {
        signs_ok(location)?;
        let location = location.split_once('#').map_or(location, |(before, _)| before);
        let mut url = if let Some((name, rest)) = scheme_in(location) {
            let scheme = Scheme::of(name).ok_or(UrlError::Scheme)?;
            Url::at(scheme, rest.strip_prefix("//").ok_or(UrlError::Host)?)?
        } else if let Some(rest) = location.strip_prefix("//") {
            Url::at(self.scheme, rest)?
        } else {
            let own = self.path.split_once('?').map_or(self.path.as_str(), |(before, _)| before);
            let folder = own.rfind('/').map_or("/", |end| &own[..=end]);
            let path = match location.as_bytes().first() {
                None => self.path.clone(),
                Some(b'/') => String::from(location),
                Some(b'?') => format!("{own}{location}"),
                Some(_) => format!("{folder}{location}"),
            };
            Url { path, ..self.clone() }
        };
        url.path = tidy(&url.path);
        Ok(url)
    }

    /// Reads what follows `://`.
    fn at(scheme: Scheme, rest: &str) -> Result<Url, UrlError> {
        // What comes behind `#` is for the one who reads the page.
        let rest = rest.split_once('#').map_or(rest, |(before, _)| before);
        let end = rest.find(['/', '?']).unwrap_or(rest.len());
        let (server, path) = rest.split_at(end);
        if server.contains('@') {
            return Err(UrlError::Host);
        }
        let (host, port) = if let Some(inside) = server.strip_prefix('[') {
            let (address, behind) = inside.split_once(']').ok_or(UrlError::Host)?;
            let address: Ipv6Addr = address.parse().map_err(|_| UrlError::Host)?;
            let port = match behind {
                "" => None,
                port => Some(port.strip_prefix(':').ok_or(UrlError::Host)?),
            };
            (format!("[{address}]"), port)
        } else {
            let (host, port) = server.rsplit_once(':').map_or((server, None), |(host, port)| (host, Some(port)));
            if !name_ok(host) {
                return Err(UrlError::Host);
            }
            (host.to_ascii_lowercase(), port)
        };
        let port = match port {
            None => scheme.port(),
            Some(port) => {
                let plain = !port.is_empty() && port.len() <= 5 && port.bytes().all(|byte| byte.is_ascii_digit());
                let port = if plain { port.parse::<u16>().ok().filter(|&port| port != 0) } else { None };
                port.ok_or(UrlError::Port)?
            }
        };
        let path = match path.as_bytes().first() {
            None => String::from("/"),
            Some(b'?') => format!("/{path}"),
            Some(_) => path.to_string(),
        };
        Ok(Url { scheme, host, port, path })
    }

    /// The address of the server, if the address names it by its numbers.
    pub fn address(&self) -> Option<Ipv4> {
        Ipv4::parse(&self.host)
    }

    /// The server as a request names it: with its port unless that is the
    /// usual one.
    pub fn server(&self) -> String {
        if self.port == self.scheme.port() { self.host.clone() } else { format!("{}:{}", self.host, self.port) }
    }

    /// The name of the file the address ends in, if it ends in one that
    /// can be the name of a file on the volume: `a.txt` for
    /// `http://files.lab/docs/a.txt?x=1`.
    pub fn file_name(&self) -> Option<&str> {
        let path = self.path.split_once('?').map_or(self.path.as_str(), |(before, _)| before);
        let name = path.rsplit('/').next()?;
        let usable = !name.is_empty()
            && name != "."
            && name != ".."
            && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._-+~()".contains(&byte));
        usable.then_some(name)
    }
}

impl fmt::Display for Url {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}://{}{}", self.scheme.name(), self.server(), self.path)
    }
}

/// The request for what an address names. Its `Display` is what is sent to
/// the server.
#[derive(Clone, Copy, Debug)]
pub struct Request<'a> {
    pub url: &'a Url,
    /// Who asks ("DuffOS/0.6.0").
    pub agent: &'a str,
    /// Only what follows this many bytes, which are there already; and only if
    /// the thing still has this tag (one that is [`tag_ok`]). If it has
    /// another one by now, the server sends all of it.
    pub range: Option<(u64, Option<&'a str>)>,
    /// Only the head of the answer is wanted, and nothing of the thing.
    pub only_head: bool,
}

impl fmt::Display for Request<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: {}\r\nAccept: */*\r\nAccept-Encoding: identity\r\n",
            if self.only_head { "HEAD" } else { "GET" },
            self.url.path,
            self.url.server(),
            self.agent
        )?;
        if let Some((from, tag)) = self.range {
            write!(f, "Range: bytes={from}-\r\n")?;
            if let Some(tag) = tag {
                write!(f, "If-Range: {tag}\r\n")?;
            }
        }
        f.write_str("Connection: close\r\n\r\n")
    }
}

/// The head of a request that brings something: bytes of the kind `kind`, which follow it.
/// Either it is said how many they are, or they come in pieces ([`put_piece`]). With `ends` the
/// server is to hang up after its answer.
pub fn post(url: &Url, agent: &str, kind: &str, length: Option<u64>, ends: bool) -> String {
    let framing = match length {
        Some(length) => format!("Content-Length: {length}"),
        None => String::from("Transfer-Encoding: chunked"),
    };
    let end = if ends { "Connection: close\r\n" } else { "" };
    format!(
        "POST {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: {agent}\r\nAccept: {kind}\r\nContent-Type: {kind}\r\n{framing}\r\n{end}\r\n",
        url.path,
        url.server()
    )
}

/// Puts a piece of what a request brings behind `out`, with its size in front. One without
/// any bytes is the end.
pub fn put_piece(bytes: &[u8], out: &mut Vec<u8>) {
    out.extend(format!("{:x}\r\n", bytes.len()).into_bytes());
    out.extend_from_slice(bytes);
    out.extend_from_slice(b"\r\n");
}

/// Whether a text can be the tag of a thing, which goes back to the server as
/// it is: signs that can be printed, and not too many.
pub fn tag_ok(tag: &str) -> bool {
    !tag.is_empty() && tag.len() <= MAX_TAG && tag.bytes().all(|byte| (b' '..=b'~').contains(&byte))
}

/// Why an answer cannot be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HttpError {
    /// What came is not the answer of a web server.
    NotHttp,
    /// The head of the answer is longer than [`MAX_HEAD`].
    HeadTooLong,
    /// A header or the size of a chunk cannot be read, or the answer
    /// contradicts itself.
    Garbled,
    /// The answer is packed in a way nobody has asked for.
    Packed,
    /// The server closed the connection before the answer was whole.
    CutShort,
}

impl HttpError {
    /// The error in a few words, in English.
    pub const fn message(self) -> &'static str {
        match self {
            HttpError::NotHttp => t!("what the server sent is not the answer of a web server"),
            HttpError::HeadTooLong => t!("the head of the answer is too long"),
            HttpError::Garbled => t!("the answer of the server cannot be read"),
            HttpError::Packed => t!("the server sent the answer packed, which nobody asked for"),
            HttpError::CutShort => t!("the server closed the connection before the answer was whole"),
        }
    }
}

impl Say for HttpError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        Word(self.message()).say(to)
    }
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

/// How the body of an answer comes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Framing {
    /// That many bytes.
    Length(u64),
    /// In chunks, each with its size in front.
    Chunked,
    /// Until the server closes the connection.
    UntilClose,
}

/// Which part of a thing an answer has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentRange {
    /// From one byte to another, both of them included, and how long the whole
    /// thing is if the server knows.
    Part { first: u64, last: u64, total: Option<u64> },
    /// None: what was asked for lies behind its end.
    Behind { total: u64 },
}

impl ContentRange {
    /// Reads `bytes 100-299/300`, `bytes 100-299/*` or `bytes */300`. `None`
    /// for anything else, and for a part that cannot be.
    fn parse(value: &str) -> Option<ContentRange> {
        let (unit, rest) = value.split_once(' ')?;
        let (part, total) = rest.trim().split_once('/')?;
        if !unit.eq_ignore_ascii_case("bytes") {
            return None;
        }
        if part == "*" {
            return Some(ContentRange::Behind { total: number(total)? });
        }
        let (first, last) = part.split_once('-')?;
        let (first, last) = (number(first)?, number(last)?);
        let total = if total == "*" { None } else { Some(number(total)?) };
        let sound = first <= last && total.is_none_or(|total| last < total);
        sound.then_some(ContentRange::Part { first, last, total })
    }
}

/// A number of bytes in a header: digits and nothing else, and no more of them
/// than any thing can have bytes.
fn number(text: &str) -> Option<u64> {
    let plain = !text.is_empty() && text.len() <= 18 && text.bytes().all(|byte| byte.is_ascii_digit());
    if plain { text.parse().ok() } else { None }
}

/// The first line and the headers of an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    /// 200, 404 and so on.
    pub status: u16,
    /// The words the server put beside the number ("Not Found").
    pub reason: String,
    pub framing: Framing,
    /// Where the server says the thing is now, for an answer from 300 on.
    pub location: Option<String>,
    /// What the server says the body is ("text/plain").
    pub content_type: Option<String>,
    /// Which part of the thing the body is.
    pub content_range: Option<ContentRange>,
    /// What the thing is known by as long as it does not change: its ETag, or
    /// else when it was last changed. An ETag that the server calls weak only
    /// says that two things mean the same, not that they are the same bytes.
    pub tag: Option<String>,
}

impl Head {
    /// Reads the head from the first bytes of an answer. `Ok(None)` while
    /// its end has not come yet; otherwise the head and how many bytes it
    /// took: the body begins behind them.
    pub fn parse(bytes: &[u8]) -> Result<Option<(Head, usize)>, HttpError> {
        // Enough has come to tell an answer from something else.
        let begins = &bytes[..bytes.len().min(5)];
        if !b"HTTP/".starts_with(begins) && !begins.starts_with(b"HTTP/") {
            return Err(HttpError::NotHttp);
        }
        let Some(end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") else {
            return if bytes.len() > MAX_HEAD { Err(HttpError::HeadTooLong) } else { Ok(None) };
        };
        if end > MAX_HEAD {
            return Err(HttpError::HeadTooLong);
        }
        // The headers that count here have nothing but ASCII; what else is in
        // another one does not matter.
        let text = String::from_utf8_lossy(&bytes[..end]);
        let mut lines = text.split("\r\n");
        let first = lines.next().ok_or(HttpError::NotHttp)?;
        let mut words = first.splitn(3, ' ');
        let version = words.next().unwrap_or("");
        if !version.starts_with("HTTP/1.") {
            return Err(HttpError::NotHttp);
        }
        let status = words.next().unwrap_or("");
        if status.len() != 3 || !status.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(HttpError::NotHttp);
        }
        // A line that has the end of another line in it, for whoever reads
        // it that way, is none.
        if text.split("\r\n").any(|line| line.bytes().any(|byte| byte.is_ascii_control() && byte != b'\t')) {
            return Err(HttpError::Garbled);
        }
        let status: u16 = status.parse().map_err(|_| HttpError::NotHttp)?;
        let reason = words.next().unwrap_or("").trim().to_string();

        let mut length = None;
        let mut chunked = false;
        let mut location = None;
        let mut content_type = None;
        let mut content_range = None;
        let mut etag = None;
        let mut modified = None;
        for line in lines {
            let (name, value) = line.split_once(':').ok_or(HttpError::Garbled)?;
            let value = value.trim();
            let is = |other: &str| name.eq_ignore_ascii_case(other);
            if is("content-length") {
                let said = number(value).ok_or(HttpError::Garbled)?;
                // Two lengths, and nobody knows which of them holds.
                if length.replace(said).is_some_and(|other| other != said) {
                    return Err(HttpError::Garbled);
                }
            } else if is("transfer-encoding") {
                for coding in value.split(',').map(str::trim) {
                    if coding.eq_ignore_ascii_case("chunked") {
                        chunked = true;
                    } else if !coding.eq_ignore_ascii_case("identity") {
                        return Err(HttpError::Packed);
                    }
                }
            } else if is("location") {
                location = Some(value.to_string());
            } else if is("content-type") {
                content_type = Some(value.to_string());
            } else if is("content-range") {
                content_range = ContentRange::parse(value);
            } else if is("etag") {
                etag = Some(value.to_string()).filter(|tag| !tag.starts_with("W/"));
            } else if is("last-modified") {
                modified = Some(value.to_string());
            }
        }
        let tag = etag.or(modified).filter(|tag| tag_ok(tag));
        let framing = if status / 100 == 1 || status == 204 || status == 304 {
            // Answers that never have a body.
            Framing::Length(0)
        } else if chunked {
            Framing::Chunked
        } else {
            length.map_or(Framing::UntilClose, Framing::Length)
        };
        Ok(Some((
            Head {
                status,
                reason,
                framing,
                location,
                content_type,
                content_range,
                tag,
            },
            end + 4,
        )))
    }

    /// Whether the server gave what was asked for.
    pub fn is_ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// The number and the words of the answer: "404 Not Found".
    pub fn status_words(&self) -> String {
        if self.reason.is_empty() { self.status.to_string() } else { format!("{} {}", self.status, self.reason) }
    }
}

/// Where the reading of a body in chunks stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Chunk {
    /// In the line with the size of the next chunk: its digits so far, and
    /// whether the digits are over (what follows on the line is passed
    /// over).
    Size { size: u64, digits: u8, over: bool },
    /// Inside a chunk, with that many bytes to come.
    Data(u64),
    /// Behind a chunk: the end of its line is to come.
    DataEnd,
    /// Behind the last chunk, in the lines that may follow it: whether the
    /// line has something in it.
    Trailer(bool),
}

/// Takes the body out of what comes behind the head of an answer.
#[derive(Clone, Debug)]
pub struct Body {
    framing: Framing,
    /// For a body with a length: what is still to come.
    left: u64,
    chunk: Chunk,
    done: bool,
    /// How many bytes of the body have been handed on.
    taken: u64,
    /// How many bytes have been passed over since the last one that was
    /// handed on: remarks behind the size of a chunk, lines behind the last
    /// one. A server could go on with them for ever.
    passed: usize,
}

impl Body {
    pub fn new(framing: Framing) -> Body {
        Body {
            framing,
            left: match framing {
                Framing::Length(length) => length,
                _ => 0,
            },
            chunk: Chunk::Size {
                size: 0,
                digits: 0,
                over: false,
            },
            done: framing == Framing::Length(0),
            taken: 0,
            passed: 0,
        }
    }

    /// Whether the whole body has come. A body that runs until the server
    /// closes the connection is never done by itself: see [`Body::end`].
    pub fn is_done(&self) -> bool {
        self.done
    }

    /// How many bytes of the body have been handed on so far.
    pub fn taken(&self) -> u64 {
        self.taken
    }

    /// How long the whole body is, where the server said so.
    pub fn length(&self) -> Option<u64> {
        match self.framing {
            Framing::Length(length) => Some(length),
            _ => None,
        }
    }

    /// Takes the next bytes from the connection and hands the bytes of the
    /// body among them to `sink`. What comes after the end of the body is
    /// passed over.
    pub fn feed(&mut self, mut input: &[u8], sink: &mut dyn FnMut(&[u8])) -> Result<(), HttpError> {
        let mut hand_on = |taken: &mut u64, bytes: &[u8]| {
            if !bytes.is_empty() {
                *taken += bytes.len() as u64;
                sink(bytes);
            }
        };
        match self.framing {
            Framing::UntilClose => hand_on(&mut self.taken, input),
            Framing::Length(_) => {
                let take = (self.left.min(input.len() as u64)) as usize;
                hand_on(&mut self.taken, &input[..take]);
                self.left -= take as u64;
                self.done = self.left == 0;
            }
            Framing::Chunked => {
                while !self.done && !input.is_empty() {
                    match self.chunk {
                        Chunk::Size { size, digits, over } => {
                            let byte = input[0];
                            input = &input[1..];
                            self.passed += 1;
                            self.chunk = match byte {
                                b'\n' if digits == 0 => return Err(HttpError::Garbled),
                                b'\n' if size == 0 => Chunk::Trailer(false),
                                b'\n' => Chunk::Data(size),
                                _ if over => self.chunk,
                                b'\r' | b';' | b' ' | b'\t' => Chunk::Size { size, digits, over: true },
                                _ => {
                                    let digit = (byte as char).to_digit(16).ok_or(HttpError::Garbled)?;
                                    if digits >= 15 {
                                        return Err(HttpError::Garbled);
                                    }
                                    Chunk::Size {
                                        size: size * 16 + digit as u64,
                                        digits: digits + 1,
                                        over: false,
                                    }
                                }
                            };
                        }
                        Chunk::Data(left) => {
                            let take = (left.min(input.len() as u64)) as usize;
                            hand_on(&mut self.taken, &input[..take]);
                            input = &input[take..];
                            self.passed = 0;
                            let left = left - take as u64;
                            self.chunk = if left == 0 { Chunk::DataEnd } else { Chunk::Data(left) };
                        }
                        Chunk::DataEnd => {
                            let byte = input[0];
                            input = &input[1..];
                            self.passed += 1;
                            match byte {
                                b'\r' => {}
                                b'\n' => {
                                    self.chunk = Chunk::Size {
                                        size: 0,
                                        digits: 0,
                                        over: false,
                                    }
                                }
                                _ => return Err(HttpError::Garbled),
                            }
                        }
                        Chunk::Trailer(begun) => {
                            let byte = input[0];
                            input = &input[1..];
                            self.passed += 1;
                            match byte {
                                b'\r' => {}
                                // An empty line ends the answer.
                                b'\n' if !begun => self.done = true,
                                b'\n' => self.chunk = Chunk::Trailer(false),
                                _ => self.chunk = Chunk::Trailer(true),
                            }
                        }
                    }
                    if self.passed > MAX_HEAD {
                        return Err(HttpError::Garbled);
                    }
                }
            }
        }
        Ok(())
    }

    /// The server has closed the connection: says whether the body was
    /// whole by then.
    pub fn end(&self) -> Result<(), HttpError> {
        if self.done || self.framing == Framing::UntilClose { Ok(()) } else { Err(HttpError::CutShort) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap_or_else(|error| panic!("{text:?}: {error}"))
    }

    /// What a request brings is put into pieces as an answer comes in them.
    #[test]
    fn what_is_brought_says_how_long_it_is_or_comes_in_pieces() {
        let printer = Url { port: 631, ..url("http://printer.lab/ipp/print") };
        let head = post(&printer, "DuffOS/1", "application/ipp", Some(300), true);
        assert!(head.starts_with("POST /ipp/print HTTP/1.1\r\nHost: printer.lab:631\r\n"));
        assert!(head.contains("\r\nContent-Type: application/ipp\r\nContent-Length: 300\r\n") && head.ends_with("\r\nConnection: close\r\n\r\n"));
        let head = post(&printer, "DuffOS/1", "application/ipp", None, false);
        assert!(head.contains("\r\nTransfer-Encoding: chunked\r\n") && !head.contains("Length"));
        // The other side is not to hang up where there is only one connection for everything.
        assert!(!head.contains("Connection") && head.ends_with("chunked\r\n\r\n"));

        let mut pieces = Vec::new();
        for piece in [&[7; 300][..], b"end", b""] {
            put_piece(piece, &mut pieces);
        }
        let (mut body, mut come) = (Body::new(Framing::Chunked), Vec::new());
        body.feed(&pieces, &mut |bytes| come.extend_from_slice(bytes)).unwrap();
        assert!(body.is_done());
        assert_eq!(come, [&[7; 300][..], b"end"].concat());
    }

    #[test]
    fn addresses_taken_apart() {
        let plain = url("http://files.lab/docs/a.txt");
        assert_eq!((plain.host.as_str(), plain.port, plain.path.as_str()), ("files.lab", 80, "/docs/a.txt"));
        assert_eq!(plain.to_string(), "http://files.lab/docs/a.txt");
        assert_eq!(plain.file_name(), Some("a.txt"));
        assert_eq!(plain.address(), None);

        let bare = url("files.lab");
        assert_eq!((bare.host.as_str(), bare.port, bare.path.as_str()), ("files.lab", 80, "/"));
        assert_eq!(bare.file_name(), None);

        let port = url("HTTP://Files.Lab:8080/a?x=1&y=2#top");
        assert_eq!((port.host.as_str(), port.port, port.path.as_str()), ("files.lab", 8080, "/a?x=1&y=2"));
        assert_eq!(port.server(), "files.lab:8080");
        assert_eq!(port.file_name(), Some("a"));

        let numbers = url("http://10.77.0.1/big.bin");
        assert_eq!(numbers.address(), Some(Ipv4::new(10, 77, 0, 1)));

        let query = url("http://files.lab?list");
        assert_eq!(query.path, "/?list");
        assert_eq!(query.file_name(), None);
        assert_eq!(url("http://files.lab/docs/").file_name(), None);
        assert_eq!(url("http://files.lab/a%20b.txt").file_name(), None);
        assert_eq!(url("http://files.lab/..").file_name(), None);
    }

    #[test]
    fn what_is_no_address() {
        for (text, error) in [
            ("", UrlError::Host),
            ("https://", UrlError::Host),
            ("ftp://example.org/a", UrlError::Scheme),
            ("http://", UrlError::Host),
            ("http:///a.txt", UrlError::Host),
            ("http://user@example.org/", UrlError::Host),
            ("http://exa mple.org/", UrlError::Sign),
            ("http://example.org/a b", UrlError::Sign),
            ("http://caf\u{e9}.example/", UrlError::Sign),
            ("http://example.org:0/", UrlError::Port),
            ("http://example.org:65536/", UrlError::Port),
            ("http://example.org:/", UrlError::Port),
            ("http://example.org:8o/", UrlError::Port),
            ("http://exam$ple.org/", UrlError::Host),
            ("http://[::1/", UrlError::Host),
            ("http://[10.0.0.1]/", UrlError::Host),
            ("http://[fe80::1%eth0]/", UrlError::Host),
            ("http://[::1]8080/", UrlError::Host),
            ("http://[::1]:80800/", UrlError::Port),
        ] {
            assert_eq!(Url::parse(text), Err(error), "{text:?}");
        }
    }

    #[test]
    fn an_address_with_a_scheme() {
        let safe = url("https://Example.org/a");
        assert_eq!((safe.scheme, safe.port, safe.server().as_str()), (Scheme::Https, 443, "example.org"));
        assert_eq!(safe.to_string(), "https://example.org/a");
        // The usual port of the other scheme is not the usual one here.
        assert_eq!(url("HTTPS://example.org:80").to_string(), "https://example.org:80/");
        assert_eq!(url("http://example.org:443").to_string(), "http://example.org:443/");
        assert_eq!(url("https://example.org:443").to_string(), "https://example.org/");
        // Another address inside of one does not make it one of that scheme.
        assert_eq!(url("example.org/go?to=ftp://other.org/").host, "example.org");
        // A name with a port is not a scheme.
        assert_eq!(url("files.lab:8080/a").port, 8080);

        let six = url("http://[2001:DB8:0:0::1]:8080/a");
        assert_eq!((six.host.as_str(), six.port, six.address()), ("[2001:db8::1]", 8080, None));
        assert_eq!(six.server(), "[2001:db8::1]:8080");
        assert_eq!(url("https://[::1]").to_string(), "https://[::1]/");
    }

    /// The examples of RFC 3986, 5.4, with a server that can be one.
    #[test]
    fn an_address_led_to_by_another() {
        let base = url("http://a.lab/b/c/d;p?q");
        for (location, wanted) in [
            ("g", "http://a.lab/b/c/g"),
            ("./g", "http://a.lab/b/c/g"),
            ("g/", "http://a.lab/b/c/g/"),
            ("/g", "http://a.lab/g"),
            ("//g", "http://g/"),
            ("?y", "http://a.lab/b/c/d;p?y"),
            ("g?y", "http://a.lab/b/c/g?y"),
            ("#s", "http://a.lab/b/c/d;p?q"),
            ("g#s", "http://a.lab/b/c/g"),
            ("g?y#s", "http://a.lab/b/c/g?y"),
            (";x", "http://a.lab/b/c/;x"),
            ("g;x", "http://a.lab/b/c/g;x"),
            ("", "http://a.lab/b/c/d;p?q"),
            (".", "http://a.lab/b/c/"),
            ("./", "http://a.lab/b/c/"),
            ("..", "http://a.lab/b/"),
            ("../", "http://a.lab/b/"),
            ("../g", "http://a.lab/b/g"),
            ("../..", "http://a.lab/"),
            ("../../", "http://a.lab/"),
            ("../../g", "http://a.lab/g"),
            // More steps up than there are folders.
            ("../../../g", "http://a.lab/g"),
            ("../../../../g", "http://a.lab/g"),
            ("/./g", "http://a.lab/g"),
            ("/../g", "http://a.lab/g"),
            ("g.", "http://a.lab/b/c/g."),
            (".g", "http://a.lab/b/c/.g"),
            ("g..", "http://a.lab/b/c/g.."),
            ("..g", "http://a.lab/b/c/..g"),
            ("./../g", "http://a.lab/b/g"),
            ("./g/.", "http://a.lab/b/c/g/"),
            ("g/./h", "http://a.lab/b/c/g/h"),
            ("g/../h", "http://a.lab/b/c/h"),
            ("g;x=1/./y", "http://a.lab/b/c/g;x=1/y"),
            ("g;x=1/../y", "http://a.lab/b/c/y"),
            // Behind the `?` nothing is a step.
            ("g?y/./x", "http://a.lab/b/c/g?y/./x"),
            ("g?y/../x", "http://a.lab/b/c/g?y/../x"),
            ("g#s/../x", "http://a.lab/b/c/g"),
            // Whole addresses.
            ("https://b.lab:8443/x/../y", "https://b.lab:8443/y"),
            ("HTTP://b.lab", "http://b.lab/"),
            ("//b.lab:81/x?y", "http://b.lab:81/x?y"),
            // An empty name of a folder is one too.
            ("/a//b/../c", "http://a.lab/a//c"),
        ] {
            assert_eq!(base.join(location).map(|url| url.to_string()).as_deref(), Ok(wanted), "{location:?}");
        }
        // The scheme goes along to another server.
        assert_eq!(url("https://a.lab/x").join("//b.lab/y").unwrap().to_string(), "https://b.lab/y");
        assert_eq!(url("https://a.lab:444/x?y").join("z").unwrap().to_string(), "https://a.lab:444/z");
        for (location, error) in [
            ("g:h", UrlError::Scheme),
            ("ftp://a.lab/", UrlError::Scheme),
            ("file:///System/registry", UrlError::Scheme),
            ("javascript:alert(1)", UrlError::Scheme),
            ("http:g", UrlError::Host),
            ("http://", UrlError::Host),
            ("//", UrlError::Host),
            ("//user@b.lab/", UrlError::Host),
            ("//b.lab:0/", UrlError::Port),
            ("a b", UrlError::Sign),
            ("/a\r\nHost: b.lab", UrlError::Sign),
            ("/caf\u{e9}", UrlError::Sign),
        ] {
            assert_eq!(base.join(location), Err(error), "{location:?}");
        }
    }

    #[test]
    fn the_request() {
        let whole = |url: &Url| Request { url, agent: "DuffOS/0.6.0", range: None, only_head: false }.to_string();
        assert_eq!(
            whole(&url("http://files.lab/docs/a.txt")),
            "GET /docs/a.txt HTTP/1.1\r\nHost: files.lab\r\nUser-Agent: DuffOS/0.6.0\r\nAccept: */*\r\n\
             Accept-Encoding: identity\r\nConnection: close\r\n\r\n"
        );
        assert!(whole(&url("files.lab:8080")).starts_with("GET / HTTP/1.1\r\nHost: files.lab:8080\r\n"));

        let url = url("http://files.lab/a");
        let head = Request { url: &url, agent: "x", range: None, only_head: true }.to_string();
        assert!(head.starts_with("HEAD /a HTTP/1.1\r\nHost: files.lab\r\n"));
        let rest = |range| Request { url: &url, agent: "x", range, only_head: false }.to_string();
        assert!(rest(Some((300, Some("\"v1\"")))).ends_with("\r\nRange: bytes=300-\r\nIf-Range: \"v1\"\r\nConnection: close\r\n\r\n"));
        assert!(rest(Some((300, None))).ends_with("identity\r\nRange: bytes=300-\r\nConnection: close\r\n\r\n"));
    }

    fn head(text: &str) -> (Head, usize) {
        Head::parse(text.as_bytes()).unwrap().unwrap()
    }

    #[test]
    fn the_head_of_an_answer() {
        let text = "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\ncontent-LENGTH: 12\r\n\r\nhello, world";
        let (read, taken) = head(text);
        assert_eq!(read.status, 200);
        assert_eq!(read.reason, "OK");
        assert_eq!(read.framing, Framing::Length(12));
        assert_eq!(read.content_type.as_deref(), Some("text/plain"));
        assert_eq!(&text[taken..], "hello, world");
        assert!(read.is_ok());
        assert_eq!(read.status_words(), "200 OK");

        let (chunked, _) = head("HTTP/1.1 200 OK\r\nTransfer-Encoding: identity, Chunked\r\nContent-Length: 5\r\n\r\n");
        assert_eq!(chunked.framing, Framing::Chunked);

        let (open, _) = head("HTTP/1.0 200 OK\r\nServer: old\r\n\r\n");
        assert_eq!(open.framing, Framing::UntilClose);

        let (moved, _) = head("HTTP/1.1 301 Moved Permanently\r\nLocation: https://example.org/\r\nContent-Length: 0\r\n\r\n");
        assert_eq!(moved.location.as_deref(), Some("https://example.org/"));
        assert!(!moved.is_ok());
        assert_eq!(moved.status_words(), "301 Moved Permanently");

        let (missing, _) = head("HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\n\r\n");
        assert_eq!((missing.status, missing.framing), (404, Framing::Length(9)));

        // Answers that never have a body, whatever their headers say.
        let (nothing, _) = head("HTTP/1.1 204 No Content\r\nContent-Length: 7\r\n\r\n");
        assert_eq!(nothing.framing, Framing::Length(0));
        let (bare, _) = head("HTTP/1.1 500\r\n\r\n");
        assert_eq!(bare.status_words(), "500");
    }

    #[test]
    fn what_a_thing_is_known_by() {
        let tag = |headers: &str| head(&format!("HTTP/1.1 200 OK\r\n{headers}\r\n")).0.tag;
        let changed = "Last-Modified: Tue, 01 Dec 2026 10:00:00 GMT\r\n";
        assert_eq!(tag("ETag: \"abc\"\r\n").as_deref(), Some("\"abc\""));
        assert_eq!(tag(&format!("{changed}etag: \"abc\"\r\n")).as_deref(), Some("\"abc\""));
        assert_eq!(tag(changed).as_deref(), Some("Tue, 01 Dec 2026 10:00:00 GMT"));
        // A weak one does not say that the bytes are the same.
        assert_eq!(tag("ETag: W/\"abc\"\r\n"), None);
        assert_eq!(tag(&format!("ETag: W/\"abc\"\r\n{changed}")).as_deref(), Some("Tue, 01 Dec 2026 10:00:00 GMT"));
        assert_eq!(tag(""), None);
        assert_eq!(tag("ETag:\r\n"), None);
        assert_eq!(tag("ETag: \"caf\u{e9}\"\r\n"), None);
        assert_eq!(tag(&format!("ETag: \"{}\"\r\n", "a".repeat(MAX_TAG))), None);
        assert!(!tag_ok("a\r\nb") && !tag_ok("") && tag_ok("\"a b\""));
    }

    #[test]
    fn which_part_of_a_thing_came() {
        let part = |value: &str| head(&format!("HTTP/1.1 206 Partial Content\r\nContent-Range: {value}\r\n\r\n")).0.content_range;
        assert_eq!(part("bytes 100-299/300"), Some(ContentRange::Part { first: 100, last: 299, total: Some(300) }));
        assert_eq!(part("Bytes 0-0/*"), Some(ContentRange::Part { first: 0, last: 0, total: None }));
        assert_eq!(part("bytes */300"), Some(ContentRange::Behind { total: 300 }));
        for wrong in [
            "", "bytes", "bytes 1-2", "bytes 2-1/3", "bytes 1-3/3", "bytes 1-/3", "bytes -2/3", "bytes */*", "lines 1-2/3",
            "bytes 1-2/x", "bytes +1-2/3", "bytes 1-2/0", "bytes 1-9999999999999999999/*",
        ] {
            assert_eq!(part(wrong), None, "{wrong:?}");
        }
        assert_eq!(head("HTTP/1.1 206 Partial Content\r\n\r\n").0.content_range, None);
    }

    #[test]
    fn answers_that_contradict_themselves() {
        let read = |headers: &str| Head::parse(format!("HTTP/1.1 200 OK\r\n{headers}\r\n").as_bytes()).map(|read| read.unwrap().0.framing);
        assert_eq!(read("Content-Length: 5\r\nContent-Length: 5\r\n"), Ok(Framing::Length(5)));
        assert_eq!(read("Content-Length: 5\r\nContent-Length: 6\r\n"), Err(HttpError::Garbled));
        assert_eq!(read("Content-Length: 5, 5\r\n"), Err(HttpError::Garbled));
        assert_eq!(read("Content-Length: 9999999999999999999\r\n"), Err(HttpError::Garbled));
        assert_eq!(read("Content-Length:\r\n"), Err(HttpError::Garbled));
        // Packed in a way nobody asked for: what came would not be the thing.
        assert_eq!(read("Transfer-Encoding: gzip, chunked\r\n"), Err(HttpError::Packed));
        assert_eq!(read("Transfer-Encoding: gzip\r\nContent-Length: 5\r\n"), Err(HttpError::Packed));
        assert_eq!(read("Transfer-Encoding: identity\r\nContent-Length: 5\r\n"), Ok(Framing::Length(5)));
        assert_eq!(read("Transfer-Encoding: chunked\r\nTransfer-Encoding: identity\r\n"), Ok(Framing::Chunked));
        // A line inside of another one, for whoever takes these signs as its end.
        assert_eq!(read("X: a\nContent-Length: 5\r\n"), Err(HttpError::Garbled));
        assert_eq!(read("X: a\rContent-Length: 5\r\n"), Err(HttpError::Garbled));
        assert_eq!(read("X: \u{1b}[2J\r\n"), Err(HttpError::Garbled));
        assert_eq!(read("X: a\tb\r\nContent-Length: 5\r\n"), Ok(Framing::Length(5)));
        // What is not UTF-8 in a header that does not count.
        let old = b"HTTP/1.1 200 OK\r\nServer: Caf\xe9\r\nContent-Length: 5\r\n\r\n";
        assert_eq!(Head::parse(old).unwrap().unwrap().0.framing, Framing::Length(5));
    }

    #[test]
    fn a_head_that_comes_in_pieces() {
        let text = b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc";
        for cut in 0..text.len() - 3 {
            assert_eq!(Head::parse(&text[..cut]), Ok(None), "after {cut} bytes");
        }
        assert!(Head::parse(&text[..text.len() - 3]).unwrap().is_some());
    }

    #[test]
    fn what_is_no_head() {
        assert_eq!(Head::parse(b"SSH-2.0-OpenSSH\r\n"), Err(HttpError::NotHttp));
        assert_eq!(Head::parse(b"HT"), Ok(None));
        assert_eq!(Head::parse(b"HX"), Err(HttpError::NotHttp));
        assert_eq!(Head::parse(b"HTTP/2 200\r\n\r\n"), Err(HttpError::NotHttp));
        assert_eq!(Head::parse(b"HTTP/1.1 20 OK\r\n\r\n"), Err(HttpError::NotHttp));
        assert_eq!(Head::parse(b"HTTP/1.1 abc OK\r\n\r\n"), Err(HttpError::NotHttp));
        assert_eq!(Head::parse(b"HTTP/1.1 200 OK\r\nno colon here\r\n\r\n"), Err(HttpError::Garbled));
        assert_eq!(Head::parse(b"HTTP/1.1 200 OK\r\nContent-Length: -1\r\n\r\n"), Err(HttpError::Garbled));
        assert_eq!(Head::parse(b"HTTP/1.1 200 OK\r\nContent-Length: 1 2\r\n\r\n"), Err(HttpError::Garbled));
        let mut long = Vec::from(&b"HTTP/1.1 200 OK\r\nX: "[..]);
        long.resize(MAX_HEAD + 100, b'a');
        assert_eq!(Head::parse(&long), Err(HttpError::HeadTooLong));
        long.extend_from_slice(b"\r\n\r\n");
        assert_eq!(Head::parse(&long), Err(HttpError::HeadTooLong));
    }

    /// Feeds `input` in pieces of `piece` bytes and gathers the body.
    fn body_of(framing: Framing, input: &[u8], piece: usize) -> (Result<(), HttpError>, Vec<u8>, Body) {
        let mut body = Body::new(framing);
        let mut out = Vec::new();
        for part in input.chunks(piece.max(1)) {
            if let Err(error) = body.feed(part, &mut |bytes| out.extend_from_slice(bytes)) {
                return (Err(error), out, body);
            }
        }
        (body.end(), out, body)
    }

    #[test]
    fn a_body_with_a_length() {
        for piece in [1, 2, 5, 100] {
            let (end, out, body) = body_of(Framing::Length(5), b"hello and more", piece);
            assert_eq!(end, Ok(()));
            assert_eq!(out, b"hello");
            assert!(body.is_done());
            assert_eq!(body.taken(), 5);
            assert_eq!(body.length(), Some(5));
        }
        let (end, out, body) = body_of(Framing::Length(9), b"hello", 2);
        assert_eq!(end, Err(HttpError::CutShort));
        assert_eq!(out, b"hello");
        assert!(!body.is_done());
        let empty = Body::new(Framing::Length(0));
        assert!(empty.is_done());
        assert_eq!(empty.end(), Ok(()));
    }

    #[test]
    fn a_body_until_the_connection_closes() {
        let (end, out, body) = body_of(Framing::UntilClose, b"all of it", 4);
        assert_eq!(end, Ok(()));
        assert_eq!(out, b"all of it");
        assert!(!body.is_done());
        assert_eq!(body.length(), None);
    }

    #[test]
    fn a_body_in_chunks() {
        let input = b"5\r\nhello\r\n1;note=1\r\n,\r\nA\r\n world and\r\n0\r\nExpires: never\r\n\r\nrest";
        for piece in 1..=input.len() {
            let (end, out, body) = body_of(Framing::Chunked, input, piece);
            assert_eq!(end, Ok(()), "pieces of {piece}");
            assert_eq!(out, b"hello, world and", "pieces of {piece}");
            assert!(body.is_done());
            assert_eq!(body.taken(), 16);
        }
        // Lines that end without a carriage return are taken as well.
        let (end, out, _) = body_of(Framing::Chunked, b"3\nabc\n0\n\n", 2);
        assert_eq!((end, out.as_slice()), (Ok(()), &b"abc"[..]));
    }

    #[test]
    fn chunks_that_cannot_be_read() {
        assert_eq!(body_of(Framing::Chunked, b"5\r\nhel", 3).0, Err(HttpError::CutShort));
        assert_eq!(body_of(Framing::Chunked, b"5\r\nhello\r\n0\r\n", 3).0, Err(HttpError::CutShort));
        assert_eq!(body_of(Framing::Chunked, b"xyz\r\n", 3).0, Err(HttpError::Garbled));
        assert_eq!(body_of(Framing::Chunked, b"\r\n", 3).0, Err(HttpError::Garbled));
        assert_eq!(body_of(Framing::Chunked, b"3\r\nabcdef", 3).0, Err(HttpError::Garbled));
        assert_eq!(body_of(Framing::Chunked, b"1234567890abcdef0\r\n", 3).0, Err(HttpError::Garbled));
        assert_eq!(body_of(Framing::Chunked, b"-5\r\nhello\r\n", 3).0, Err(HttpError::Garbled));
    }

    /// What a server could send for ever without a byte of the body in it.
    #[test]
    fn chunks_with_no_end_beside_them() {
        let endless = |begin: &str, more: &str| {
            let input = [begin.as_bytes(), &more.as_bytes().repeat(MAX_HEAD + 1)].concat();
            body_of(Framing::Chunked, &input, 1000)
        };
        assert_eq!(endless("5;", "x").0, Err(HttpError::Garbled));
        assert_eq!(endless("5", " ").0, Err(HttpError::Garbled));
        assert_eq!(endless("1\r\na", "\r").0, Err(HttpError::Garbled));
        assert_eq!(endless("0\r\n", "X: y\r\n").0, Err(HttpError::Garbled));
        assert_eq!(endless("0\r\n", "x").0, Err(HttpError::Garbled));
        assert_eq!(endless("0\r\n", "\r").0, Err(HttpError::Garbled));
        // Small chunks with a remark behind each size are slow, and go on.
        let (end, out, _) = endless("", "1;x\r\na\r\n");
        assert_eq!((end, out.len()), (Err(HttpError::CutShort), MAX_HEAD + 1));
    }
}
