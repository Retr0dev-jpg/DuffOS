//! Documents for printers that are made up: good ones, busy ones, some that say nonsense and
//! some that say nothing. The time is made up as well, so nobody waits.

mod cable;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use duffos_net::http::{Body, Framing};

use super::*;
use crate::ipp::{Attribute, Group, Value, group, kind};
use crate::page::{Document, Shape};
use crate::pwg;

const AGENT: &str = "DuffOS/test";

/// What a printer does that does not do as it should.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Manner {
    Good,
    /// Nobody answers there.
    Off,
    /// It answers nothing, whatever is asked of it.
    Mute,
    /// It hangs up when somebody has asked something.
    HangsUp,
    /// What it says is no HTTP.
    Rubbish,
    /// It is a web server.
    WebServer,
    /// Its answers say that they are IPP, and are not.
    Garbage,
    /// Its answers have no end.
    Endless,
    /// Its answers come byte by byte, one in a second.
    InDrops,
    /// It knows only the older IPP.
    Old,
    /// It says first that it will answer.
    Polite,
    Refuses(u16),
    /// It is busy up to this moment.
    BusyUntil(u64),
    /// It takes nothing more of a document from the first moment to the second, and has no
    /// paper meanwhile.
    NoPaper(u64, u64),
    /// The same, but takes the whole document before.
    StopsWithAll(u64, u64),
    /// The same, but only the printer says so: the job is being printed, if one asks for it.
    KeepsItToItself(u64, u64),
    /// Up to this moment it has no time to say how far a job is.
    NoTimeUntil(u64),
    /// The connection breaks after so many bytes of a document, and there is nobody any more.
    VanishesAfter(usize),
    /// It does not answer any more when it has a document.
    VanishesWithAll,
    /// It gives up what it gets.
    GivesUp,
    /// It forgets a job when that is printed.
    Forgets,
    /// It refuses a document before it has it all, and hangs up.
    RefusesEarly,
    /// It says this to a document before it has it all, does not hang up, and takes nothing more
    /// up to this moment.
    SaysEarly(u16, u64),
}

struct MadeUp {
    now_ms: u64,
    manner: Manner,
    /// What it says about itself, beside its state.
    about: Vec<(&'static str, Vec<Value>)>,
    /// The documents it has got, with the message in front of each.
    jobs: Vec<(Message, Vec<u8>)>,
    /// When it got the last one.
    got_ms: u64,
    is_gone: bool,
    cancelled: Vec<i32>,
    /// How often somebody has connected.
    connections: usize,
}

type Shared = Rc<RefCell<MadeUp>>;

/// A connection to it.
struct Line {
    printer: Shared,
    is_open: bool,
    request: Vec<u8>,
    answer: VecDeque<u8>,
    has_answered: bool,
    /// Somebody has waited until it had everything.
    has_all: bool,
    /// What this wire is stopped by.
    stop: Rc<RefCell<bool>>,
}

impl Line {
    fn to(printer: &Shared, stop: Rc<RefCell<bool>>) -> Self {
        Self {
            printer: printer.clone(),
            is_open: false,
            request: Vec::new(),
            answer: VecDeque::new(),
            has_answered: false,
            has_all: false,
            stop,
        }
    }
}

fn failed(words: &'static str) -> WireError {
    WireError::Failed(Said::new(words, &[]))
}

fn message_of(code: u16, groups: Vec<Group>) -> Vec<u8> {
    let mut out = Vec::new();
    Message { version: (2, 0), code, number: 1, groups }.write(&mut out);
    out
}

fn attributes(kind: u8, attributes: &[(&str, Vec<Value>)]) -> Group {
    Group { kind, attributes: attributes.iter().map(|(name, values)| Attribute { name: String::from(*name), values: values.clone() }).collect() }
}

fn words(words: &[&str]) -> Vec<Value> {
    words.iter().map(|word| Value::keyword(word)).collect()
}

fn with_head(status: &str, body: &[u8]) -> Vec<u8> {
    let mut out = format!("HTTP/1.1 {status}\r\nContent-Type: application/ipp\r\nContent-Length: {}\r\n\r\n", body.len()).into_bytes();
    out.extend(body);
    out
}

impl MadeUp {
    fn new(manner: Manner) -> Self {
        let about = vec![
            ("printer-info", vec![Value::Text(kind::TEXT, "Office".into())]),
            ("printer-make-and-model", vec![Value::Text(kind::TEXT, "Lab Printer 400".into())]),
            ("document-format-supported", vec![Value::Text(kind::FORMAT, "image/pwg-raster".into()), Value::Text(kind::FORMAT, "application/pdf".into())]),
            ("color-supported", vec![Value::Boolean(true)]),
            ("copies-supported", vec![Value::Range(1, 10)]),
            ("media-supported", words(&["iso_a4_210x297mm", "iso_a5_148x210mm"])),
            ("sides-supported", words(&["one-sided", "two-sided-long-edge"])),
            ("pwg-raster-document-resolution-supported", vec![Value::Resolution(300, 300, 3)]),
            ("pwg-raster-document-type-supported", words(&["sgray_8", "srgb_8"])),
        ];
        Self { now_ms: 1000, manner, about, jobs: Vec::new(), got_ms: 0, is_gone: false, cancelled: Vec::new(), connections: 0 }
    }

    fn has_no_paper(&self) -> bool {
        match self.manner {
            Manner::NoPaper(from, to) => (from..to).contains(&self.now_ms),
            Manner::StopsWithAll(from, to) | Manner::KeepsItToItself(from, to) => !self.jobs.is_empty() && (from..to).contains(&self.now_ms),
            _ => false,
        }
    }

    fn about(&self) -> Vec<u8> {
        let (state, reason) = if self.has_no_paper() { (5, "media-empty-error") } else { (3, "none") };
        let mut all = vec![("printer-state", vec![Value::Enum(state)]), ("printer-state-reasons", words(&[reason]))];
        all.extend(self.about.iter().cloned());
        message_of(0, vec![attributes(group::PRINTER, &all)])
    }

    fn job(&self, number: i32) -> Vec<u8> {
        // A page takes three seconds.
        let passed_ms = self.now_ms - self.got_ms;
        let (state, reason) = match self.manner {
            Manner::KeepsItToItself(_, to) if self.now_ms < to => (5, "none"),
            Manner::NoTimeUntil(end) if self.now_ms < end => return message_of(0x0507, vec![]),
            _ if self.has_no_paper() => (6, "printer-stopped"),
            Manner::GivesUp if passed_ms > 2000 => (8, "document-format-error"),
            Manner::Forgets if passed_ms > 3000 => return message_of(0x0406, vec![]),
            _ if passed_ms < 1000 => (3, "none"),
            _ if passed_ms < 6000 => (5, "none"),
            _ => (9, "job-completed-successfully"),
        };
        let done = (passed_ms / 3000).min(2) as i32;
        let of_it = [
            ("job-id", vec![Value::Integer(number)]),
            ("job-state", vec![Value::Enum(state)]),
            ("job-state-reasons", words(&[reason])),
            ("job-impressions-completed", vec![Value::Integer(done)]),
        ];
        message_of(0, vec![attributes(group::JOB, &of_it)])
    }

    /// What it answers to a whole request; nothing: it says nothing.
    fn answer(&mut self, body: &[u8]) -> Option<Vec<u8>> {
        let (message, length) = Message::read(body).expect("a message of IPP");
        let job = message.number(group::OPERATION, "job-id");
        // A printer whose version is another says so before anything else.
        let answer = match (self.manner, message.code) {
            (Manner::Old, _) if message.version != (1, 1) => message_of(0x0503, vec![]),
            (_, 0x000B) => self.about(),
            (Manner::BusyUntil(end), 0x0002) if self.now_ms < end => message_of(0x0507, vec![]),
            (Manner::Refuses(code), 0x0002) => message_of(code, vec![]),
            (_, 0x0002) => {
                self.jobs.push((message, body[length..].to_vec()));
                self.got_ms = self.now_ms;
                if self.manner == Manner::VanishesWithAll {
                    self.is_gone = true;
                    return None;
                }
                message_of(0, vec![attributes(group::JOB, &[("job-id", vec![Value::Integer(1)]), ("job-state", vec![Value::Enum(3)])])])
            }
            (_, 0x0009) => self.job(job.expect("the number of a job")),
            (_, 0x0008) => {
                self.cancelled.push(job.expect("the number of a job"));
                message_of(0, vec![])
            }
            (_, code) => panic!("nobody asks {code:#x}"),
        };
        Some(with_head("200 OK", &answer))
    }
}

/// The head of a request, and the body if all of it is there.
fn taken_apart(request: &[u8]) -> Option<(String, Vec<u8>, bool)> {
    let end = request.windows(4).position(|window| window == b"\r\n\r\n")? + 4;
    let head = String::from_utf8(request[..end].to_vec()).unwrap();
    let length = head.lines().find_map(|line| line.strip_prefix("Content-Length: ")).map(|length| length.parse().unwrap());
    let mut body = Body::new(length.map_or(Framing::Chunked, Framing::Length));
    let mut come = Vec::new();
    body.feed(&request[end..], &mut |bytes| come.extend_from_slice(bytes)).unwrap();
    Some((head, come, body.is_done()))
}

impl Wire for Line {
    fn open(&mut self, secure: bool, host: &str, port: u16, ms: u64) -> Result<(), WireError> {
        self.close();
        if *self.stop.borrow() {
            return Err(WireError::Stopped);
        }
        let mut printer = self.printer.borrow_mut();
        printer.connections += 1;
        if secure {
            return Err(failed("the server has signed its certificate itself"));
        }
        if printer.manner == Manner::Off || printer.is_gone || host != "printer.lab" {
            printer.now_ms += ms;
            return Err(failed("the server does not answer"));
        }
        if port != 631 && port != 9100 {
            return Err(failed("the other computer refused the connection"));
        }
        self.is_open = true;
        Ok(())
    }

    fn send(&mut self, bytes: &[u8]) -> Result<(), WireError> {
        assert!(self.is_open && bytes.len() <= PIECE_BYTES);
        if *self.stop.borrow() {
            return Err(WireError::Stopped);
        }
        self.request.extend(bytes);
        let mut printer = self.printer.borrow_mut();
        printer.now_ms += 20;
        let is_document = self.request.windows(18).any(|window| window == b"Transfer-Encoding:");
        match printer.manner {
            Manner::NoPaper(..) if is_document && printer.has_no_paper() => {
                printer.now_ms += 5000;
                return Err(WireError::Quiet);
            }
            Manner::VanishesAfter(count) if is_document && self.request.len() > count => {
                printer.is_gone = true;
                return Err(failed("the connection was cut before the end"));
            }
            Manner::RefusesEarly if is_document && self.request.len() > 30_000 => {
                self.answer = with_head("200 OK", &message_of(0x0408, vec![])).into();
                self.has_answered = true;
                return Err(failed("the connection was cut before the end"));
            }
            Manner::SaysEarly(code, until_ms) if is_document && self.request.len() > 30_000 && printer.now_ms < until_ms => {
                if !self.has_answered {
                    let of_it = [("job-id", vec![Value::Integer(1)]), ("job-state", vec![Value::Enum(3)])];
                    self.answer = with_head("200 OK", &message_of(code, vec![attributes(group::JOB, &of_it)])).into();
                    self.has_answered = true;
                }
                printer.now_ms += 5000;
                return Err(WireError::Quiet);
            }
            _ => {}
        }
        Ok(())
    }

    fn flush(&mut self, ms: u64) -> Result<(), WireError> {
        assert!(self.is_open && ms > 0);
        if *self.stop.borrow() {
            return Err(WireError::Stopped);
        }
        let mut printer = self.printer.borrow_mut();
        if printer.has_no_paper() {
            printer.now_ms += ms;
            return Err(WireError::Quiet);
        }
        self.has_all = true;
        Ok(())
    }

    fn receive(&mut self, buffer: &mut [u8], ms: u64) -> Result<usize, WireError> {
        assert!(self.is_open);
        if *self.stop.borrow() {
            return Err(WireError::Stopped);
        }
        let mut printer = self.printer.borrow_mut();
        let manner = printer.manner;
        let (head, body, is_whole) = taken_apart(&self.request).expect("a request");
        // Whoever sends still may look whether there is an answer already.
        if !self.has_answered && !printer.is_gone && manner != Manner::Mute && (is_whole || ms > 0) {
            assert!(head.starts_with("POST /ipp/print HTTP/1.1\r\nHost: printer.lab:631\r\n"), "{head}");
            assert!(is_whole, "nobody waits for an answer before everything is said");
            self.has_answered = true;
            let answer = match manner {
                Manner::HangsUp => Vec::new(),
                Manner::Rubbish => b"@PJL ERROR what is it?\r\n".to_vec(),
                Manner::WebServer => with_head("404 Not Found", b"<html>"),
                Manner::Garbage => with_head("200 OK", b"\x02\x00\x00\x00\x00\x00\x00\x01\x04\x23"),
                Manner::Endless | Manner::InDrops => {
                    b"HTTP/1.1 200 OK\r\nContent-Type: application/ipp\r\n\r\n\x02\x00\x00\x00\x00\x00\x00\x01".to_vec()
                }
                Manner::Polite => [b"HTTP/1.1 100 Continue\r\n\r\n".to_vec(), printer.answer(&body).unwrap()].concat(),
                _ => match printer.answer(&body) {
                    Some(answer) => answer,
                    None => {
                        self.has_answered = false;
                        Vec::new()
                    }
                },
            };
            self.answer = answer.into();
        }
        if !self.has_answered {
            printer.now_ms += ms;
            return Err(WireError::Quiet);
        }
        if manner == Manner::InDrops {
            printer.now_ms += 1000;
            buffer[0] = self.answer.pop_front().unwrap_or(1);
            return Ok(1);
        }
        printer.now_ms += 1;
        if manner == Manner::Endless && self.answer.is_empty() {
            buffer.fill(1);
            return Ok(buffer.len());
        }
        let count = self.answer.len().min(buffer.len());
        buffer.iter_mut().zip(self.answer.drain(..count)).for_each(|(to, from)| *to = from);
        Ok(count)
    }

    fn close(&mut self) {
        let mut printer = self.printer.borrow_mut();
        // What goes to the other port is a document, whenever it ends. Its last part is lost if
        // the printer had no room for it yet.
        if self.is_open && !self.request.is_empty() && !self.request.starts_with(b"POST ") {
            let nothing = Message { version: (0, 0), code: 0, number: 0, groups: vec![] };
            let lost = if self.has_all { 0 } else { self.request.len().min(PIECE_BYTES) };
            printer.jobs.push((nothing, self.request[..self.request.len() - lost].to_vec()));
        }
        drop(printer);
        (self.is_open, self.has_answered, self.has_all) = (false, false, false);
        self.request.clear();
        self.answer.clear();
    }

    fn now_ms(&mut self) -> u64 {
        self.printer.borrow().now_ms
    }
}

/// Whoever waits: keeps what it is told, and thinks better of it at some moment.
struct Waits {
    printer: Shared,
    /// What stops the way of the document, and that of the questions.
    stop: Rc<RefCell<bool>>,
    asks_no_more: Rc<RefCell<bool>>,
    until_ms: u64,
    news: Vec<News>,
    notes: Vec<String>,
}

impl Watch for Waits {
    fn news(&mut self, news: News) {
        if self.news.last() != Some(&news) {
            self.news.push(news);
        }
        self.look();
    }

    fn note(&mut self, note: &str) {
        self.notes.push(note.into());
    }

    fn pause(&mut self, ms: u64) -> bool {
        self.printer.borrow_mut().now_ms += ms;
        self.look();
        !*self.stop.borrow()
    }

    fn tells_the_printer(&mut self) {
        *self.asks_no_more.borrow_mut() = false;
    }
}

impl Waits {
    fn look(&mut self) {
        if self.printer.borrow().now_ms >= self.until_ms {
            *self.stop.borrow_mut() = true;
            *self.asks_no_more.borrow_mut() = true;
        }
    }
}

/// A document of so many pages, each with something else on it.
fn pages(count: u32) -> Vec<u8> {
    let shape = Shape::new(Paper::A5, DPI, Colours::Grey);
    let document = Document { title: "pages", pages: count, both_sides: None };
    let mut out = Vec::new();
    let mut writer = Language::Pwg.writer(&document, &mut out);
    for page in 0..count {
        writer.begin_page(&shape, &mut out);
        // Few enough that the tests are quick, and too many for one piece.
        for line in 0..shape.height {
            let of_it: Vec<u8> = (0..shape.width).map(|at| if line % 8 == 0 { (at * 7 + line + page) as u8 } else { 255 }).collect();
            writer.lines(&of_it, &mut out);
        }
        writer.end_page(&mut out);
    }
    writer.finish(&mut out);
    out
}

struct Outcome {
    result: Result<Sent, Unsent>,
    news: Vec<News>,
    notes: Vec<String>,
    printer: Shared,
}

impl Outcome {
    fn failure(&self) -> String {
        self.result.as_ref().unwrap_err().to_string()
    }
}

/// How somebody prints who thinks better of it at that moment.
struct Wish {
    address: &'static str,
    language: Language,
    copies: u8,
    both_sides: bool,
    until_ms: u64,
}

const USUAL: Wish = Wish { address: "ipp://printer.lab/ipp/print", language: Language::Pcl, copies: 1, both_sides: false, until_ms: u64::MAX };

fn print(printer: MadeUp, document: &[u8], wish: &Wish) -> Outcome {
    let printer = Rc::new(RefCell::new(printer));
    let [stop, asks_no_more] = [(); 2].map(|()| Rc::new(RefCell::new(false)));
    let (mut main, mut other) = (Line::to(&printer, stop.clone()), Line::to(&printer, asks_no_more.clone()));
    let mut waits =
        Waits { printer: printer.clone(), stop, asks_no_more, until_ms: wish.until_ms, news: Vec::new(), notes: Vec::new() };
    let errand = Errand {
        printer: &Address::parse(wish.address).unwrap(),
        language: Some(wish.language),
        title: "notes.txt",
        user: "anna",
        copies: wish.copies,
        both_sides: wish.both_sides,
        colours: Colours::Rgb,
        paper: Paper::A4,
    };
    let mut document = document;
    let result = send(&errand, &mut document, AGENT, (&mut main, &mut other), &mut waits);
    main.close();
    Outcome { result, news: waits.news, notes: waits.notes, printer }
}

/// The pages of a document of PWG raster.
fn read(document: &[u8]) -> Vec<(Shape, Vec<u8>)> {
    let mut reader = pwg::Reader::new(document).unwrap();
    let mut pages = Vec::new();
    while let Some(shape) = reader.next_page().unwrap() {
        let mut dots = Vec::new();
        while let Some(line) = reader.line().unwrap() {
            dots.extend(line);
        }
        pages.push((shape, dots));
    }
    pages
}

#[test]
fn a_document_arrives_as_the_printer_wants_it() {
    let document = pages(2);
    let done = print(MadeUp::new(Manner::Good), &document, &USUAL);
    let sent = done.result.clone().unwrap();
    assert_eq!((sent.is_printed, sent.language, sent.pages), (true, Language::Pwg, Some(2)));
    assert_eq!(
        done.news,
        [
            News::Asking,
            News::Sending { page: 1, pages: 2 },
            News::Sending { page: 2, pages: 2 },
            News::Waiting,
            News::PrintingPage { page: 1, pages: 2 },
            News::PrintingPage { page: 2, pages: 2 },
        ]
    );
    let printer = done.printer.borrow();
    let [(message, got)] = &printer.jobs[..] else { panic!("one job") };
    assert_eq!(sent.bytes, got.len() as u64);
    assert_eq!(message.text(group::OPERATION, "job-name"), Some("notes.txt"));
    assert_eq!(message.text(group::OPERATION, "printer-uri"), Some("ipp://printer.lab/ipp/print"));
    // It was asked for in colour, and has the same on it.
    let (got, original) = (read(got), read(&document));
    assert_eq!(got.len(), 2);
    for ((shape, dots), (_, grey)) in got.iter().zip(&original) {
        assert_eq!((shape.colours, shape.paper), (Colours::Rgb, Paper::A5));
        assert!(dots.as_chunks::<3>().0.iter().zip(grey).all(|(rgb, &grey)| *rgb == [grey; 3]));
    }
}

#[test]
fn the_older_ipp_and_polite_printers_are_understood() {
    for manner in [Manner::Old, Manner::Polite, Manner::Forgets] {
        let done = print(MadeUp::new(manner), &pages(1), &USUAL);
        assert!(done.result.is_ok(), "{manner:?}: {:?}", done.result);
        assert_eq!(done.printer.borrow().jobs.len(), 1);
    }
}

#[test]
fn copies_are_made_by_the_printer_or_one_after_the_other() {
    let wish = Wish { copies: 23, both_sides: true, ..USUAL };
    let done = print(MadeUp::new(Manner::Good), &pages(2), &wish);
    assert!(done.result.is_ok());
    let copies: Vec<_> = done.printer.borrow().jobs.iter().map(|(message, _)| message.number(group::JOB, "copies")).collect();
    assert_eq!(copies, [Some(10), Some(10), Some(3)]);
    assert!(done.printer.borrow().jobs.iter().all(|(message, _)| message.text(group::JOB, "sides") == Some("two-sided-long-edge")));

    // A page has no back, whatever was asked for, and this printer makes no copies.
    let mut printer = MadeUp::new(Manner::Good);
    printer.about.retain(|(name, _)| *name != "copies-supported");
    let done = print(printer, &pages(1), &Wish { copies: 2, both_sides: true, ..USUAL });
    let jobs = &done.printer.borrow().jobs;
    assert_eq!(jobs.len(), 2);
    assert!(jobs.iter().all(|(message, _)| message.get(group::JOB, "copies").is_none() && message.text(group::JOB, "sides") == Some("one-sided")));
}

#[test]
fn the_back_of_a_sheet_is_turned_for_a_printer_that_wants_it() {
    let document = pages(3);
    let original = read(&document);
    let mut printer = MadeUp::new(Manner::Good);
    printer.about.push(("pwg-raster-document-sheet-back", words(&["rotated"])));
    let done = print(printer, &document, &Wish { both_sides: true, ..USUAL });
    let jobs = &done.printer.borrow().jobs;
    let got = read(&jobs[0].1);
    for (number, ((_, dots), (_, grey))) in got.iter().zip(&original).enumerate() {
        let first: Vec<u8> = dots.iter().step_by(3).copied().collect();
        if number == 1 {
            assert!(first.iter().rev().eq(grey));
        } else {
            assert!(first == *grey);
        }
    }
}

#[test]
fn pages_too_large_to_be_turned_go_on_one_side_and_the_printer_knows() {
    let sides = |dpi: i32, colour: bool| {
        let mut printer = MadeUp::new(Manner::Good);
        printer.about.retain(|(name, _)| *name != "pwg-raster-document-resolution-supported");
        printer.about.push(("pwg-raster-document-resolution-supported", vec![Value::Resolution(dpi, dpi, 3)]));
        printer.about.push(("pwg-raster-document-sheet-back", words(&["rotated"])));
        printer.about[3].1 = vec![Value::Boolean(colour)];
        if !colour {
            printer.about.retain(|(name, _)| *name != "pwg-raster-document-type-supported");
            printer.about.push(("pwg-raster-document-type-supported", words(&["sgray_8"])));
        }
        let done = print(printer, &pages(2), &Wish { both_sides: true, ..USUAL });
        assert!(done.result.is_ok(), "{:?}", done.result);
        let is_noted = done.notes.iter().any(|note| note.contains("too large to be turned"));
        let printer = done.printer.borrow();
        let (message, got) = &printer.jobs[0];
        // What stands in front of the first page says the same as the message.
        let duplex = got[4 + 272..][..4] == [0, 0, 0, 1];
        let sides = message.text(group::JOB, "sides").unwrap().to_string();
        assert_eq!((sides.starts_with("two-sided"), is_noted), (duplex, !duplex));
        sides
    };
    assert_eq!(sides(300, true), "two-sided-long-edge");
    assert_eq!(sides(600, false), "two-sided-long-edge");
    assert_eq!(sides(600, true), "one-sided");
}

#[test]
fn a_pdf_goes_to_the_printer_as_it_is() {
    let document = [&b"%PDF-1.4\n"[..], &[7; 40_000]].concat();
    let done = print(MadeUp::new(Manner::Good), &document, &USUAL);
    let sent = done.result.clone().unwrap();
    assert_eq!((sent.language, sent.pages, sent.bytes), (Language::Pdf, None, document.len() as u64));
    assert_eq!(done.news[..2], [News::Asking, News::Handing]);
    let printer = done.printer.borrow();
    assert_eq!(printer.jobs[0].1, document);
    assert_eq!(printer.jobs[0].0.text(group::OPERATION, "document-format"), Some("application/pdf"));
    assert_eq!(printer.jobs[0].0.text(group::JOB, "media"), Some("iso_a4_210x297mm"));

    let mut printer = MadeUp::new(Manner::Good);
    printer.about[2].1.pop();
    let done = print(printer, &document, &USUAL);
    assert_eq!(done.failure(), "The printer does not read PDF documents.");
}

#[test]
fn a_printer_that_only_listens_gets_each_copy_on_a_connection_of_its_own() {
    for (language, begins) in [(Language::Pcl, &b"\x1b"[..]), (Language::PostScript, b"%!PS"), (Language::Pdf, b"%PDF-")] {
        let wish = Wish { address: "socket://printer.lab:9100", language, copies: 2, ..USUAL };
        let done = print(MadeUp::new(Manner::Good), &pages(1), &wish);
        let sent = done.result.clone().unwrap();
        assert_eq!((sent.is_printed, sent.language), (false, language));
        let printer = done.printer.borrow();
        assert_eq!(printer.jobs.len(), 2);
        assert!(printer.jobs.iter().all(|(_, got)| got.starts_with(begins) && got == &printer.jobs[0].1));
        assert_eq!(sent.bytes, 2 * printer.jobs[0].1.len() as u64);
    }
    // One with a language of its own is nobody for a PDF.
    let wish = Wish { address: "socket://printer.lab:9100", ..USUAL };
    assert_eq!(print(MadeUp::new(Manner::Good), b"%PDF-1.4", &wish).result, Err(Unsent::NoPdf));
}

#[test]
fn a_printer_without_paper_is_waited_for() {
    // It stops in the middle of the document, and goes on half an hour later.
    let done = print(MadeUp::new(Manner::NoPaper(1100, 1_800_000)), &pages(1), &USUAL);
    assert!(done.result.is_ok(), "{:?}", done.result);
    assert!(done.news.contains(&News::Trouble(Trouble::NoPaper)));
    assert_eq!(done.notes[0], "the printer says media-empty-error");
    // Or when it has all of it.
    let done = print(MadeUp::new(Manner::StopsWithAll(0, 1_800_000)), &pages(1), &USUAL);
    assert!(done.result.is_ok(), "{:?}", done.result);
    assert_eq!(done.news.iter().filter(|news| matches!(news, News::Trouble(Trouble::NoPaper))).count(), 1);
    // Or says so itself, and of the job only that it is being printed. That is no news every other
    // second.
    let done = print(MadeUp::new(Manner::KeepsItToItself(0, 1_800_000)), &pages(2), &USUAL);
    assert!(done.result.is_ok(), "{:?}", done.result);
    assert_eq!(done.news.iter().filter(|news| matches!(news, News::Trouble(Trouble::NoPaper))).count(), 1, "{:?}", done.news);
}

#[test]
fn the_last_part_of_a_document_is_waited_for_as_well() {
    // A printer behind the other port cannot say what is wrong with it. It takes everything half
    // an hour later.
    let wish = Wish { address: "socket://printer.lab:9100", copies: 2, ..USUAL };
    let whole = print(MadeUp::new(Manner::Good), &pages(1), &wish);
    let done = print(MadeUp::new(Manner::NoPaper(1100, 1_800_000)), &pages(1), &wish);
    let sent = done.result.clone().unwrap();
    assert!(done.news.contains(&News::Stalled));
    let (printer, whole) = (done.printer.borrow(), whole.printer.borrow());
    assert_eq!(sent.bytes, printer.jobs.iter().map(|(_, got)| got.len() as u64).sum::<u64>());
    assert!(printer.jobs == whole.jobs);
    // Who does not want to wait any more need not.
    let done = print(MadeUp::new(Manner::NoPaper(1100, u64::MAX)), &pages(1), &Wish { until_ms: 60_000, ..wish });
    assert_eq!(done.result, Err(Unsent::Cancelled));
}

#[test]
fn a_document_that_is_printed_is_not_given_up_for_an_answer() {
    // The printer has no time to say how far it is.
    let done = print(MadeUp::new(Manner::NoTimeUntil(8000)), &pages(1), &USUAL);
    assert!(done.result.is_ok(), "{:?}", done.result);
    // And if that never ends, whoever waits hears that it may be printed. It was sent once.
    let done = print(MadeUp::new(Manner::NoTimeUntil(u64::MAX)), &pages(1), &USUAL);
    assert_eq!(done.result, Err(Unsent::Lost));
    assert_eq!(done.printer.borrow().jobs.len(), 1);
}

#[test]
fn a_printer_can_answer_before_it_has_the_whole_document() {
    // It does not want it, and would never take the rest.
    let done = print(MadeUp::new(Manner::SaysEarly(0x0408, u64::MAX)), &pages(1), &USUAL);
    assert_eq!(done.failure(), "The printer refuses: it gives the error 0x0408 of IPP.");
    assert!(done.printer.borrow().now_ms < 10_000);
    // It wants it, and goes on with it later.
    let done = print(MadeUp::new(Manner::SaysEarly(0, 100_000)), &pages(1), &USUAL);
    assert!(done.result.is_ok(), "{:?}", done.result);
}

#[test]
fn a_busy_printer_is_asked_again() {
    let done = print(MadeUp::new(Manner::BusyUntil(20_000)), &pages(1), &USUAL);
    assert!(done.result.is_ok());
    assert!(done.news.contains(&News::Busy));
    let done = print(MadeUp::new(Manner::BusyUntil(u64::MAX)), &pages(1), &Wish { until_ms: 60_000, ..USUAL });
    assert_eq!(done.result, Err(Unsent::Cancelled));
}

#[test]
fn whoever_thinks_better_of_it_leaves_no_job_behind() {
    // In the middle of the document, and while the printer has no paper.
    for until_ms in [1050, 1500, 10_000] {
        let done = print(MadeUp::new(Manner::NoPaper(1100, u64::MAX)), &pages(1), &Wish { until_ms, ..USUAL });
        assert_eq!(done.result, Err(Unsent::Cancelled));
        assert!(done.printer.borrow().jobs.is_empty());
    }
    // When it has everything it has to be told.
    let done = print(MadeUp::new(Manner::StopsWithAll(0, u64::MAX)), &pages(1), &Wish { until_ms: 100_000, ..USUAL });
    assert_eq!(done.result, Err(Unsent::Cancelled));
    assert_eq!(done.printer.borrow().cancelled, [1]);
    assert_eq!(done.notes.last().map(String::as_str), Some("the printer has cancelled the job"));
}

#[test]
fn what_is_wrong_is_said_in_words() {
    let wrong = |manner: Manner| print(MadeUp::new(manner), &pages(1), &USUAL);
    for (manner, words) in [
        (Manner::Off, "The printer does not answer. Is it switched on, and is this its address?"),
        (Manner::Mute, "The printer does not answer. Is it switched on, and is this its address?"),
        (Manner::HangsUp, "The connection to the printer broke: it hung up without an answer."),
        (Manner::Rubbish, "What answers at this address is no printer that DuffOS can speak to."),
        (Manner::Garbage, "What answers at this address is no printer that DuffOS can speak to."),
        (Manner::Endless, "What answers at this address is no printer that DuffOS can speak to."),
        (Manner::InDrops, "The printer does not answer. Is it switched on, and is this its address?"),
        (Manner::WebServer, "There is no printer at this address: the answer is 404 Not Found."),
        (Manner::Refuses(0x0403), "The printer refuses: it wants a name and a password, which DuffOS cannot give it."),
        (Manner::RefusesEarly, "The printer refuses: it gives the error 0x0408 of IPP."),
        (Manner::VanishesAfter(30_000), "The connection to the printer broke: the connection was cut before the end."),
        (Manner::GivesUp, "The printer could not print the document, and has given it up."),
    ] {
        let done = wrong(manner);
        assert_eq!(done.failure(), words, "{manner:?}");
        assert!(!done.result.unwrap_err().note().is_empty());
        // None of them keeps anybody for long.
        assert!(done.printer.borrow().now_ms < 60_000, "{manner:?}: {}", done.printer.borrow().now_ms);
    }
    let done = wrong(Manner::VanishesWithAll);
    assert_eq!(done.failure(), "The printer does not answer. Is it switched on, and is this its address?");
    assert!(done.printer.borrow().now_ms < 2 * TAKES_AT_MOST_MS);

    let mut printer = MadeUp::new(Manner::Good);
    printer.about.push(("printer-is-accepting-jobs", vec![Value::Boolean(false)]));
    assert_eq!(print(printer, &pages(1), &USUAL).failure(), "The printer refuses: it takes no documents at the moment.");
    let mut printer = MadeUp::new(Manner::Good);
    printer.about[2].1 = vec![Value::Text(kind::FORMAT, "application/vnd.lab-secret".into())];
    assert_eq!(print(printer, &pages(1), &USUAL).failure(), "The printer speaks a language of its own that DuffOS does not know.");
    let done = print(MadeUp::new(Manner::Good), &pages(1), &Wish { address: "ipps://printer.lab/ipp/print", ..USUAL });
    assert!(done.failure().starts_with("The printer cannot be spoken to in secret: the server has signed its certificate itself."));
}

#[test]
fn a_document_that_is_none_is_not_sent() {
    for document in [&b"RaS2"[..], b"", b"PK\x03\x04", &pages(1)[..3000]] {
        let done = print(MadeUp::new(Manner::Good), document, &USUAL);
        assert!(matches!(done.result, Err(Unsent::Document(_))), "{:?}", done.result);
        assert!(done.printer.borrow().jobs.is_empty());
    }
}

#[test]
fn a_printer_is_found_by_what_people_know_of_it() {
    let look = |manner: Manner, text: &str| {
        let printer = Rc::new(RefCell::new(MadeUp::new(manner)));
        let mut line = Line::to(&printer, Rc::default());
        let found = ask(&Address::guess(text).unwrap(), "anna", AGENT, &mut line);
        (found, printer.borrow().connections)
    };
    let (found, _) = look(Manner::Good, "printer.lab");
    let found = found.unwrap();
    assert_eq!(found.address.to_string(), "ipp://printer.lab/ipp/print");
    assert_eq!(found.printer.unwrap().name, "Office");
    // It can be asked nothing.
    let (found, _) = look(Manner::Good, "printer.lab:9100");
    assert_eq!(found.unwrap(), Found { address: Address::parse("socket://printer.lab:9100").unwrap(), printer: None });
    // Nobody is there: each port is tried once, and no more.
    let (found, tried) = look(Manner::Off, "printer.lab");
    assert_eq!((found, tried), (Err(Unsent::Silent), 2));
    // The one who is there is no printer.
    assert!(matches!(look(Manner::Garbage, "printer.lab").0, Err(Unsent::NoPrinter(_))));
}
