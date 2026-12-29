//! Asking for a thing, and taking what comes.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_lang::Said;
use duffos_net::http::{Body, ContentRange, Framing, Head, HttpError, Request, Scheme, Url, tag_ok};

use crate::error::short;
use crate::{FetchError, Trouble, Wire, WireError};

/// One wait for the server is this long, so that whoever looks on is asked
/// ten times a second.
const WAIT_MS: u64 = 100;
/// Bytes are taken from the wire in pieces of this size.
const PIECE_BYTES: usize = 8 * 1024;
/// A server may say this often that its answer is still to come.
const MAX_EARLY: usize = 8;

/// What is to be fetched, and how.
#[derive(Clone, Copy, Debug)]
pub struct Wanted<'a> {
    /// The address. `http://` may be left out.
    pub url: &'a str,
    /// Who asks, for the server ("DuffOS/0.6.0").
    pub agent: &'a str,
    /// This many bytes of the thing are there already, from when it had this
    /// tag: only the rest is asked for.
    pub resume: Option<(u64, &'a str)>,
    /// How often the server may send on to another address.
    pub redirects: u8,
    /// The thing has no more bytes than this, or it is not taken.
    pub limit: u64,
    /// Every connection has to be encrypted.
    pub secure_only: bool,
    /// The server is only asked what it would answer ([`Sink::head`]), and
    /// sends nothing of the thing. Whatever it answers is right then: that
    /// there is no such thing as well.
    pub only_head: bool,
    /// How long the server may take to be found and connected to.
    pub connect_ms: u64,
    /// How long the server may take for the head of its answer, and how long
    /// it may send nothing after that.
    pub silence_ms: u64,
}

impl<'a> Wanted<'a> {
    /// The whole thing, however long it is, with the patience there usually
    /// is.
    pub const fn new(url: &'a str, agent: &'a str) -> Self {
        Self {
            url,
            agent,
            resume: None,
            redirects: 5,
            limit: u64::MAX,
            secure_only: false,
            only_head: false,
            connect_ms: 20_000,
            silence_ms: 30_000,
        }
    }
}

/// What the server says about the thing before it sends it.
#[derive(Clone, Copy, Debug)]
pub struct About<'a> {
    /// Where it was found in the end.
    pub url: &'a Url,
    /// How many of its bytes are left out because they are there already.
    /// Zero says that it comes from its beginning, and what is there is to be
    /// thrown away: also where only the rest was asked for.
    pub from: u64,
    /// How many bytes it has altogether, if the server says so.
    pub total: Option<u64>,
    /// What it is ("text/plain").
    pub kind: Option<&'a str>,
    /// What it is known by as long as it does not change.
    pub tag: Option<&'a str>,
}

/// Where the bytes go.
pub trait Sink {
    /// The head of an answer, line by line as the server sent it: first those
    /// that send on to another address, and then that of the thing itself.
    /// There is no control character in it but the ends of the lines.
    fn head(&mut self, _: &str) -> Result<(), Stop> {
        Ok(())
    }

    /// The thing is there and begins to come. Called once, unless the
    /// fetching fails before.
    fn start(&mut self, about: &About<'_>) -> Result<(), Stop>;

    /// The next bytes of it.
    fn data(&mut self, bytes: &[u8]) -> Result<(), Stop>;

    /// How far it has come: this many bytes of the whole are there, with
    /// those that were there before. Called ten times a second at the least,
    /// also while nothing comes and before it begins; while a server is
    /// looked for and connected to only once, before that: who wants to be
    /// asked meanwhile has a [`Wire`] that does it.
    fn progress(&mut self, done: u64, total: Option<u64>) -> Result<(), Stop>;
}

/// Why no more bytes are wanted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// The user does not want to go on.
    ByUser,
    /// There is no going on, and why.
    Because(Said),
}

/// What was fetched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Done {
    /// Where it was found in the end.
    pub url: String,
    /// The number the server answered with: 200; 206 where it sent the rest;
    /// 416 where nothing was missing any more.
    pub status: u16,
    /// How many bytes were there before.
    pub from: u64,
    /// How many bytes of the thing are there, with those that were there
    /// before: all of them, unless only the head was wanted.
    pub bytes: u64,
    /// What it is known by as long as it does not change.
    pub tag: Option<String>,
}

/// What came of one request.
enum Step {
    Done(Done),
    /// The thing is somewhere else.
    Moved(Url),
    /// What is there is no beginning of what the server has now, or the server
    /// does not send the rest of it: all of it has to be fetched.
    FromTheBeginning,
}

/// Fetches a thing: follows where the server sends it, and hands the bytes to
/// `sink`. There is one connection for each request, and none is open when
/// this returns.
pub fn fetch(wire: &mut dyn Wire, sink: &mut dyn Sink, wanted: &Wanted<'_>) -> Result<Done, FetchError> {
    let mut url = Url::parse(wanted.url).map_err(|error| FetchError::Address { address: short(wanted.url), error })?;
    let mut resume = wanted.resume.filter(|&(bytes, tag)| bytes > 0 && tag_ok(tag) && !wanted.only_head);
    let mut moved = 0;
    loop {
        let mut request = Exchange { wire: &mut *wire, sink: &mut *sink, wanted, url: &url, resume };
        let step = request.run();
        wire.close();
        match step? {
            Step::Done(done) => return Ok(done),
            Step::Moved(to) => {
                if moved == wanted.redirects {
                    return Err(failed(&url, Trouble::Around(moved)));
                }
                moved += 1;
                url = to;
            }
            Step::FromTheBeginning => resume = None,
        }
    }
}

fn failed(url: &Url, trouble: Trouble) -> FetchError {
    FetchError::Server { server: url.server(), trouble }
}

fn stopped(stop: Stop) -> FetchError {
    match stop {
        Stop::ByUser => FetchError::Stopped,
        Stop::Because(words) => FetchError::Taker(words),
    }
}

/// One request and its answer.
struct Exchange<'a> {
    wire: &'a mut dyn Wire,
    sink: &'a mut dyn Sink,
    wanted: &'a Wanted<'a>,
    url: &'a Url,
    /// What is there already, if only the rest is asked for.
    resume: Option<(u64, &'a str)>,
}

impl Exchange<'_> {
    fn failed(&self, trouble: Trouble) -> FetchError {
        failed(self.url, trouble)
    }

    fn unreadable(&self, error: HttpError) -> FetchError {
        self.failed(Trouble::Http(error))
    }

    fn broken(&self, error: WireError) -> FetchError {
        match error {
            // Only a wait for bytes can end so, and that is looked at there.
            WireError::Quiet => self.failed(Trouble::Silent(WAIT_MS)),
            WireError::Stopped => FetchError::Stopped,
            WireError::NoSecure => FetchError::NoSecure { address: short(&self.url.to_string()) },
            WireError::Offline(why) => FetchError::Offline(why),
            WireError::Failed(words) => self.failed(Trouble::Wire(words)),
        }
    }

    /// Waits a moment for bytes. `None`: none came.
    fn receive(&mut self, buffer: &mut [u8]) -> Result<Option<usize>, FetchError> {
        match self.wire.receive(buffer, WAIT_MS) {
            Ok(count) => Ok(Some(count.min(buffer.len()))),
            Err(WireError::Quiet) => Ok(None),
            Err(error) => Err(self.broken(error)),
        }
    }

    fn run(&mut self) -> Result<Step, FetchError> {
        let secure = self.url.scheme == Scheme::Https;
        if self.wanted.secure_only && !secure {
            return Err(self.failed(Trouble::NotSecure));
        }
        self.sink.progress(self.resume.map_or(0, |(bytes, _)| bytes), None).map_err(stopped)?;
        self.wire.open(secure, &self.url.host, self.url.port, self.wanted.connect_ms).map_err(|error| self.broken(error))?;
        let request = Request {
            url: self.url,
            agent: self.wanted.agent,
            range: self.resume.map(|(bytes, tag)| (bytes, Some(tag))),
            only_head: self.wanted.only_head,
        };
        self.wire.send(request.to_string().as_bytes()).map_err(|error| self.broken(error))?;

        let (head, first) = self.head()?;
        match (head.status, &head.location, self.resume) {
            (301 | 302 | 303 | 307 | 308, Some(location), _) => self.moved(location).map(Step::Moved),
            _ if self.wanted.only_head => Ok(Step::Done(self.done(&head, 0, 0))),
            (206, _, Some((there, tag))) => match head.content_range {
                Some(ContentRange::Part { first: from, last, total: Some(total) }) if from == there => {
                    if head.tag.as_deref().is_some_and(|now| now != tag) {
                        return Ok(Step::FromTheBeginning);
                    }
                    self.body(&head, &first, Some((from, last, total)))
                }
                // The server does not know its way about parts, or it does not
                // say whether something follows this one. It may know how to
                // send all of it.
                _ => Ok(Step::FromTheBeginning),
            },
            (206, ..) => Err(self.failed(Trouble::OtherPart)),
            // The rest that was asked for has no byte in it.
            (416, _, Some((there, tag))) => {
                let same = head.tag.as_deref().is_none_or(|now| now == tag);
                if !same || head.content_range != Some(ContentRange::Behind { total: there }) {
                    return Ok(Step::FromTheBeginning);
                }
                let about = About {
                    url: self.url,
                    from: there,
                    total: Some(there),
                    kind: head.content_type.as_deref(),
                    tag: Some(tag),
                };
                self.sink.start(&about).map_err(stopped)?;
                Ok(Step::Done(self.done(&head, there, there)))
            }
            _ if head.is_ok() => self.body(&head, &first, None),
            (status, ..) => Err(self.failed(Trouble::Status { status, words: short(&head.status_words()) })),
        }
    }

    /// Where the server sends the request on to, if it may.
    fn moved(&self, location: &str) -> Result<Url, FetchError> {
        let to = self
            .url
            .join(location)
            .map_err(|error| self.failed(Trouble::Elsewhere { address: short(location), error }))?;
        if self.url.scheme == Scheme::Https && to.scheme != Scheme::Https {
            return Err(self.failed(Trouble::Unsafe { address: short(&to.to_string()) }));
        }
        Ok(to)
    }

    fn done(&self, head: &Head, from: u64, bytes: u64) -> Done {
        Done {
            url: self.url.to_string(),
            status: head.status,
            from,
            bytes,
            tag: head.tag.clone(),
        }
    }

    /// Reads the head of the answer, and returns with it what has come of the
    /// body already.
    fn head(&mut self) -> Result<(Head, Vec<u8>), FetchError> {
        let there = self.resume.map_or(0, |(bytes, _)| bytes);
        let asked_ms = self.wire.now_ms();
        let mut buffer = [0u8; PIECE_BYTES];
        let mut come: Vec<u8> = Vec::new();
        let mut early = 0;
        loop {
            match self.receive(&mut buffer)? {
                Some(0) => return Err(self.unreadable(HttpError::CutShort)),
                Some(count) => come.extend_from_slice(&buffer[..count]),
                None => {}
            }
            while let Some((head, length)) = Head::parse(&come).map_err(|error| self.unreadable(error))? {
                let text = String::from_utf8_lossy(&come[..length]).replace("\r\n", "\n");
                come.drain(..length);
                if head.status / 100 != 1 {
                    self.sink.head(text.trim_end()).map_err(stopped)?;
                    return Ok((head, come));
                }
                // "Continue", and hints of what is to come: the answer itself
                // follows.
                early += 1;
                if early > MAX_EARLY {
                    return Err(self.unreadable(HttpError::HeadTooLong));
                }
            }
            self.sink.progress(there, None).map_err(stopped)?;
            // All of the head has this time, and not each of its bytes.
            if self.wire.now_ms().saturating_sub(asked_ms) >= self.wanted.silence_ms {
                return Err(self.failed(Trouble::NoAnswer(self.wanted.silence_ms)));
            }
        }
    }

    /// Takes the body and hands it on. `part` says which bytes of the thing it
    /// is, from the first to the last, and how many the thing has; `None`: it
    /// is all of it. `come` is what has come already.
    fn body(&mut self, head: &Head, come: &[u8], part: Option<(u64, u64, u64)>) -> Result<Step, FetchError> {
        let (from, length) = match part {
            // No number that was read out of a header is near to the largest
            // there is.
            Some((first, last, _)) => (first, Some(last - first + 1)),
            None => (0, None),
        };
        let said = match head.framing {
            Framing::Length(length) => Some(length),
            Framing::Chunked | Framing::UntilClose => None,
        };
        if length.is_some() && said.is_some() && said != length {
            return Err(self.unreadable(HttpError::Garbled));
        }
        let total = match part {
            Some((_, _, total)) => Some(total),
            None => said,
        };
        let limit = self.wanted.limit;
        if total.is_some_and(|total| total > limit) {
            return Err(self.failed(Trouble::TooLong(limit)));
        }
        // More than was said, or than is allowed, is not handed on.
        let (most, too_much) = match length {
            Some(length) => (length, Trouble::OtherPart),
            None => (limit - from, Trouble::TooLong(limit)),
        };
        let about = About {
            url: self.url,
            from,
            total,
            kind: head.content_type.as_deref(),
            tag: head.tag.as_deref(),
        };
        self.sink.start(&about).map_err(stopped)?;

        let mut body = Body::new(head.framing);
        self.feed(&mut body, come, most, &too_much)?;
        let mut buffer = [0u8; PIECE_BYTES];
        let mut heard_ms = self.wire.now_ms();
        loop {
            self.sink.progress(from + body.taken(), total).map_err(stopped)?;
            if body.is_done() {
                break;
            }
            match self.receive(&mut buffer)? {
                Some(0) => {
                    body.end().map_err(|error| self.unreadable(error))?;
                    break;
                }
                Some(count) => {
                    heard_ms = self.wire.now_ms();
                    self.feed(&mut body, &buffer[..count], most, &too_much)?;
                }
                None if self.wire.now_ms().saturating_sub(heard_ms) >= self.wanted.silence_ms => {
                    return Err(self.failed(Trouble::Silent(self.wanted.silence_ms)));
                }
                None => {}
            }
        }
        // The part may be shorter than was said, and it may not be the last
        // one: either way something is missing.
        let bytes = from + body.taken();
        if length.is_some_and(|length| body.taken() < length) || total.is_some_and(|total| bytes < total) {
            return Err(self.unreadable(HttpError::CutShort));
        }
        Ok(Step::Done(self.done(head, from, bytes)))
    }

    /// Takes the bytes of the body out of what has come and hands them on, but
    /// no more than `most` altogether.
    fn feed(&mut self, body: &mut Body, input: &[u8], most: u64, too_much: &Trouble) -> Result<(), FetchError> {
        let mut handed = body.taken();
        let mut failure = None;
        let sink = &mut *self.sink;
        let fed = body.feed(input, &mut |bytes| {
            if failure.is_some() {
                return;
            }
            handed += bytes.len() as u64;
            if handed > most {
                failure = Some(None);
            } else if let Err(stop) = sink.data(bytes) {
                failure = Some(Some(stop));
            }
        });
        match failure {
            Some(None) => Err(self.failed(too_much.clone())),
            Some(Some(stop)) => Err(stopped(stop)),
            None => fed.map_err(|error| self.unreadable(error)),
        }
    }
}
