//! Fetching a file over HTTP: the address taken apart, the request
//! written, the answer read.
//!
//! Plain HTTP/1.1, one request on one connection that the server closes.
//! The body of an answer comes with its length, in chunks, or until the
//! server closes the connection.

use alloc::format;
use alloc::string::{String, ToString};
use core::fmt;

use crate::addr::{Ipv4, name_ok};

/// The port a web server listens on.
pub const PORT: u16 = 80;
/// The head of an answer (its first line and its headers) is not longer
/// than this.
pub const MAX_HEAD: usize = 16 * 1024;

/// An address such as `http://files.lab:8080/docs/a.txt?x=1`, taken apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Url {
    /// The name of the server, or its address as text.
    pub host: String,
    pub port: u16,
    /// What is asked of the server, from the first `/` on.
    pub path: String,
}

/// Why a text is no address that can be fetched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UrlError {
    /// It asks for HTTPS, which DuffOS cannot do.
    Https,
    /// It names another way than HTTP (`ftp://`).
    Scheme,
    /// No server is named, or what is named cannot be a server.
    Host,
    /// The port is no number from 1 to 65535.
    Port,
    /// It has a blank or another sign that cannot be in an address.
    Sign,
}

impl fmt::Display for UrlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            UrlError::Https => "DuffOS cannot do HTTPS yet; only addresses that begin with http:// can be fetched",
            UrlError::Scheme => "only addresses that begin with http:// can be fetched",
            UrlError::Host => "the address names no server",
            UrlError::Port => "the port in the address is not a number from 1 to 65535",
            UrlError::Sign => "the address has a sign in it that cannot be in an address",
        })
    }
}

impl Url {
    /// Takes an address apart. `http://` may be left out.
    pub fn parse(text: &str) -> Result<Url, UrlError> {
        if text.is_empty() || text.bytes().any(|byte| byte <= b' ' || byte >= 0x7F) {
            return Err(if text.is_empty() { UrlError::Host } else { UrlError::Sign });
        }
        let rest = match text.split_once("://") {
            Some((scheme, rest)) if scheme.eq_ignore_ascii_case("http") => rest,
            Some((scheme, _)) if scheme.eq_ignore_ascii_case("https") => return Err(UrlError::Https),
            Some(_) => return Err(UrlError::Scheme),
            None => text,
        };
        // What comes behind `#` is for the one who reads the page.
        let rest = rest.split_once('#').map_or(rest, |(before, _)| before);
        let end = rest.find(['/', '?']).unwrap_or(rest.len());
        let (server, path) = rest.split_at(end);
        if server.contains('@') {
            return Err(UrlError::Host);
        }
        let (host, port) = match server.rsplit_once(':') {
            Some((host, port)) => {
                let plain = !port.is_empty() && port.len() <= 5 && port.bytes().all(|byte| byte.is_ascii_digit());
                let port = if plain { port.parse::<u16>().ok().filter(|&port| port != 0) } else { None };
                (host, port.ok_or(UrlError::Port)?)
            }
            None => (server, PORT),
        };
        if !name_ok(host) {
            return Err(UrlError::Host);
        }
        let path = match path.as_bytes().first() {
            None => String::from("/"),
            Some(b'?') => format!("/{path}"),
            Some(_) => path.to_string(),
        };
        Ok(Url {
            host: host.to_ascii_lowercase(),
            port,
            path,
        })
    }

    /// The address of the server, if the address names it by its numbers.
    pub fn address(&self) -> Option<Ipv4> {
        Ipv4::parse(&self.host)
    }

    /// The server as a request names it: with its port unless that is 80.
    pub fn server(&self) -> String {
        if self.port == PORT { self.host.clone() } else { format!("{}:{}", self.host, self.port) }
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
        write!(f, "http://{}{}", self.server(), self.path)
    }
}

/// The request for what an address names, as it is sent to the server.
/// `agent` says who asks ("DuffOS/0.6.0").
pub fn request(url: &Url, agent: &str) -> String {
    format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: {agent}\r\nAccept: */*\r\nConnection: close\r\n\r\n",
        url.path,
        url.server()
    )
}

/// Why an answer cannot be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HttpError {
    /// What came is not the answer of a web server.
    NotHttp,
    /// The head of the answer is longer than [`MAX_HEAD`].
    HeadTooLong,
    /// A header or the size of a chunk cannot be read.
    Garbled,
    /// The server closed the connection before the answer was whole.
    CutShort,
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            HttpError::NotHttp => "what the server sent is not the answer of a web server",
            HttpError::HeadTooLong => "the head of the answer is too long",
            HttpError::Garbled => "the answer of the server cannot be read",
            HttpError::CutShort => "the server closed the connection before the answer was whole",
        })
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
        let text = core::str::from_utf8(&bytes[..end]).map_err(|_| HttpError::Garbled)?;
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
        let status: u16 = status.parse().map_err(|_| HttpError::NotHttp)?;
        let reason = words.next().unwrap_or("").trim().to_string();

        let mut length = None;
        let mut chunked = false;
        let mut location = None;
        let mut content_type = None;
        for line in lines {
            let (name, value) = line.split_once(':').ok_or(HttpError::Garbled)?;
            let value = value.trim();
            if name.eq_ignore_ascii_case("content-length") {
                let plain = !value.is_empty() && value.len() <= 18 && value.bytes().all(|byte| byte.is_ascii_digit());
                if !plain {
                    return Err(HttpError::Garbled);
                }
                length = Some(value.parse::<u64>().map_err(|_| HttpError::Garbled)?);
            } else if name.eq_ignore_ascii_case("transfer-encoding") {
                chunked = value.rsplit(',').next().is_some_and(|last| last.trim().eq_ignore_ascii_case("chunked"));
            } else if name.eq_ignore_ascii_case("location") {
                location = Some(value.to_string());
            } else if name.eq_ignore_ascii_case("content-type") {
                content_type = Some(value.to_string());
            }
        }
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
    /// Behind the last chunk, in the lines that may follow it: how many
    /// bytes the line has so far.
    Trailer(u32),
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
                            self.chunk = match byte {
                                b'\n' if digits == 0 => return Err(HttpError::Garbled),
                                b'\n' if size == 0 => Chunk::Trailer(0),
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
                            let left = left - take as u64;
                            self.chunk = if left == 0 { Chunk::DataEnd } else { Chunk::Data(left) };
                        }
                        Chunk::DataEnd => {
                            let byte = input[0];
                            input = &input[1..];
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
                        Chunk::Trailer(length) => {
                            let byte = input[0];
                            input = &input[1..];
                            match byte {
                                b'\r' => {}
                                // An empty line ends the answer.
                                b'\n' if length == 0 => self.done = true,
                                b'\n' => self.chunk = Chunk::Trailer(0),
                                _ if length as usize >= MAX_HEAD => return Err(HttpError::HeadTooLong),
                                _ => self.chunk = Chunk::Trailer(length + 1),
                            }
                        }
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
    use alloc::vec::Vec;

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap_or_else(|error| panic!("{text:?}: {error}"))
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
            ("https://example.org/", UrlError::Https),
            ("HTTPS://example.org", UrlError::Https),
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
        ] {
            assert_eq!(Url::parse(text), Err(error), "{text:?}");
        }
        assert!(UrlError::Https.to_string().contains("HTTPS"));
    }

    #[test]
    fn the_request() {
        assert_eq!(
            request(&url("http://files.lab/docs/a.txt"), "DuffOS/0.6.0"),
            "GET /docs/a.txt HTTP/1.1\r\nHost: files.lab\r\nUser-Agent: DuffOS/0.6.0\r\nAccept: */*\r\nConnection: close\r\n\r\n"
        );
        assert!(request(&url("files.lab:8080"), "x").contains("GET / HTTP/1.1\r\nHost: files.lab:8080\r\n"));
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

        let (chunked, _) = head("HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip, Chunked\r\nContent-Length: 5\r\n\r\n");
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
    }
}
