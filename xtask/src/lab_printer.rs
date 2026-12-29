//! The printers of the lab.
//!
//! One computer has several of them, each at a path of its own behind port 631, where they
//! speak IPP; `lab.rs` gives it the address 10.77.0.1. Another one, 10.77.0.9, has a
//! single printer, which prints whatever comes to port 9100 and says nothing.
//!
//! ```text
//! /ipp/print       "Lab Printer 400": reads PWG raster and PDF, in colour, on both sides
//! /ipp/air         "Lab Air 7": reads URF only, one side, no colour
//! /ipp/laser       "Lab Laser 5": reads PCL only, on both sides
//! /ipp/studio      "Lab Studio": reads PostScript only, in colour
//! /ipp/secret      reads a language of its own only
//! /ipp/refuses     wants a password before it prints
//! /ipp/busy        has no room for the first two documents
//! /ipp/vanishes    hangs up in the middle of every document
//! /ipp/silent      takes every question and answers none
//! /ipp/rubbish     says that its answer is IPP, which it is not
//! /ipp/endless     its answer has no end
//! ```
//!
//! With `lab https <name>` they encrypt for whoever wants it, on the same port. A step of the
//! scenario takes the paper out of all of them and puts it in again. Without paper a printer
//! still answers, but takes no more than [`WITHOUT_PAPER`] bytes of a document. Another step
//! has them think for a while before each answer, as many a real one does.
//!
//! What they have got they keep. `lab-pages` reads it: with the reader of the crate `print` what
//! is PWG raster or PDF, and with those of its tests, which know nothing of the writers, what is
//! PCL, PostScript or URF.
//!
//! The first of them is also behind a USB cable, for the USB lab ([`OverCable`]).

#[path = "../../crates/print/tests/pages/pcl.rs"]
mod pcl;
#[path = "../../crates/print/tests/pages/ps.rs"]
mod ps;
#[path = "../../crates/print/tests/pages/urf.rs"]
mod urf;

use std::net::Ipv4Addr;
use std::panic::catch_unwind;
use std::sync::Arc;
use std::time::Instant;

use duffos_net::http::{Body, Framing, Head, HttpError};
use duffos_print::address::RAW_PORT;
use duffos_print::ipp::{Attribute, CONTENT_TYPE, Group, Message, PORT, Value, group, kind};
use duffos_print::page::{Colours, Paper};
use duffos_print::pwg;
use rustls::ServerConfig;
use smoltcp::iface::{SocketHandle, SocketSet};
use smoltcp::socket::tcp;
use smoltcp::wire::{IpAddress, IpEndpoint, IpListenEndpoint};

use crate::{Result, lab_tls};

/// The address of the printer that only listens.
pub const LISTENER: Ipv4Addr = Ipv4Addr::new(10, 77, 0, 9);
/// How many connections each computer takes at once.
const LINES: usize = 4;
/// What a printer takes of a document while it has no paper.
const WITHOUT_PAPER: usize = 64 * 1024;
/// How much of a document has come when the one that vanishes does so.
const VANISHES_AFTER: usize = 50 * 1024;
/// How long a page takes.
const PAGE_MS: u64 = 700;
/// How long a printer that has answered waits for the other side to close.
const LINGER_MS: u64 = 1000;
/// The answer without an end is made of pieces of this length.
const PIECE: usize = 4096;

/// What a printer does that does not do as it should.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Manner {
    Good,
    Refuses,
    Busy,
    Vanishes,
    Silent,
    Rubbish,
    Endless,
}

struct Model {
    path: &'static str,
    name: &'static str,
    formats: &'static [&'static str],
    colour: bool,
    both_sides: bool,
    manner: Manner,
}

const fn model(path: &'static str, name: &'static str, format: &'static [&'static str], manner: Manner) -> Model {
    Model { path, name, formats: format, colour: true, both_sides: true, manner }
}

const RASTER: &[&str] = &["image/pwg-raster", "application/pdf"];
const MODELS: [Model; 11] = [
    model("/ipp/print", "Lab Printer 400", RASTER, Manner::Good),
    Model { colour: false, both_sides: false, ..model("/ipp/air", "Lab Air 7", &["image/urf"], Manner::Good) },
    Model { colour: false, ..model("/ipp/laser", "Lab Laser 5", &["application/vnd.hp-pcl"], Manner::Good) },
    Model { both_sides: false, ..model("/ipp/studio", "Lab Studio", &["application/postscript"], Manner::Good) },
    model("/ipp/secret", "Lab Secret", &["application/vnd.lab-secret"], Manner::Good),
    model("/ipp/refuses", "Lab Refuses", RASTER, Manner::Refuses),
    model("/ipp/busy", "Lab Busy", RASTER, Manner::Busy),
    model("/ipp/vanishes", "Lab Vanishes", RASTER, Manner::Vanishes),
    model("/ipp/silent", "Lab Silent", RASTER, Manner::Silent),
    model("/ipp/rubbish", "Lab Rubbish", RASTER, Manner::Rubbish),
    model("/ipp/endless", "Lab Endless", RASTER, Manner::Endless),
];

/// A document that is to be printed.
struct Job {
    number: i32,
    /// The path of its printer.
    printer: &'static str,
    title: String,
    /// For how long there are pages to print, and for how long some were printed.
    takes_ms: u64,
    printed_ms: u64,
    is_cancelled: bool,
}

impl Job {
    fn is_over(&self) -> bool {
        self.is_cancelled || self.printed_ms >= self.takes_ms
    }
}

/// What the printers and the scenario both look at.
pub struct Stock {
    has_paper: bool,
    jobs: Vec<Job>,
    /// The documents that have come, in their order.
    documents: Vec<Vec<u8>>,
    /// How often the busy one still says that it is.
    busy: u32,
    /// How long all of them take for an answer.
    thinks_ms: u64,
    /// Up to when the jobs were printed.
    now_ms: u64,
    /// What they have to say for the log of the lab.
    pub said: Vec<String>,
}

/// An answer to a request.
#[derive(Debug, PartialEq, Eq)]
enum Reply {
    Whole(Vec<u8>),
    /// It goes on for ever.
    Endless,
    Nothing,
}

fn words(all: &[&str]) -> Vec<Value> {
    all.iter().map(|word| Value::keyword(word)).collect()
}

fn whole(status: &str, body: &[u8]) -> Reply {
    let head = format!(
        "HTTP/1.1 {status}\r\nServer: DuffOS lab\r\nContent-Type: {CONTENT_TYPE}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    Reply::Whole([head.as_bytes(), body].concat())
}

impl Stock {
    pub fn new() -> Self {
        Self { has_paper: true, jobs: Vec::new(), documents: Vec::new(), busy: 2, thinks_ms: 0, now_ms: 0, said: Vec::new() }
    }

    /// Takes the paper out of every printer, or puts it in.
    pub fn paper(&mut self, is_in: bool) {
        self.has_paper = is_in;
        self.said.push(format!("print: the paper is {}", if is_in { "in" } else { "out" }));
    }

    /// Has every printer take so long for an answer from now on.
    pub fn think(&mut self, thinks_ms: u64) {
        self.thinks_ms = thinks_ms;
        self.said.push(format!("print: an answer takes {thinks_ms} ms"));
    }

    /// The document that came as the so-manyth, counted from 1.
    pub fn document(&self, number: usize) -> Option<Vec<u8>> {
        self.documents.get(number.checked_sub(1)?).cloned()
    }

    /// Every printer prints for a while: the first of its documents.
    fn pass(&mut self, now_ms: u64) {
        let passed = now_ms.saturating_sub(self.now_ms);
        self.now_ms = now_ms;
        if !self.has_paper {
            return;
        }
        for model in &MODELS {
            let Some(job) = self.jobs.iter_mut().find(|job| job.printer == model.path && !job.is_over()) else { continue };
            job.printed_ms += passed;
            if job.is_over() {
                self.said.push(format!("print: {} has printed \"{}\"", model.path, job.title));
            }
        }
    }

    // --- Answers ---------------------------------------------------------------

    fn answer(&mut self, model: &'static Model, request: &[u8], from: &str) -> Reply {
        match model.manner {
            Manner::Silent => return Reply::Nothing,
            Manner::Rubbish => return whole("200 OK", b"\x02\x00\x00\x00\x00\x00\x00\x01\x04PC LOAD LETTER"),
            Manner::Endless => return Reply::Endless,
            _ => {}
        }
        let Ok((message, length)) = Message::read(request) else {
            self.said.push(format!("print: {from} sent {} what is no IPP", model.path));
            return whole("400 Bad Request", b"");
        };
        let number = message.number(group::OPERATION, "job-id").unwrap_or(0);
        let (code, answer) = match message.code {
            0x000B => {
                self.said.push(format!("print: {from} asked {} what it is", model.path));
                (0, vec![self.about(model)])
            }
            0x0002 => self.print(model, &message, &request[length..], from),
            0x0009 => match self.jobs.iter().find(|job| job.number == number) {
                Some(job) => (0, vec![self.job(job)]),
                None => (0x0406, vec![]),
            },
            0x0008 => match self.jobs.iter_mut().find(|job| job.number == number && !job.is_over()) {
                Some(job) => {
                    job.is_cancelled = true;
                    self.said.push(format!("print: {} was told to cancel \"{}\"", model.path, job.title));
                    (0, vec![])
                }
                None => (0x0404, vec![]),
            },
            _ => (0x0501, vec![]),
        };
        let mut body = Vec::new();
        let of_operation = [("attributes-charset", vec![Value::Text(kind::CHARSET, "utf-8".into())])];
        let groups = std::iter::once(attributes(group::OPERATION, &of_operation)).chain(answer).collect();
        Message { version: message.version, code, number: message.number, groups }.write(&mut body);
        whole("200 OK", &body)
    }

    fn about(&self, model: &Model) -> Group {
        let (state, reason) = if self.has_paper { (3, "none") } else { (5, "media-empty-error") };
        let is_raster = model.formats == RASTER;
        let mut all = vec![
            ("printer-state", vec![Value::Enum(state)]),
            ("printer-state-reasons", words(&[reason])),
            ("printer-is-accepting-jobs", vec![Value::Boolean(true)]),
            ("printer-make-and-model", vec![Value::Text(kind::TEXT, model.name.into())]),
            ("document-format-supported", model.formats.iter().map(|format| Value::Text(kind::FORMAT, (*format).into())).collect()),
            ("color-supported", vec![Value::Boolean(model.colour)]),
            ("media-supported", words(&["iso_a4_210x297mm", "iso_a5_148x210mm", "na_letter_8.5x11in"])),
            ("sides-supported", words(if model.both_sides { &["one-sided", "two-sided-long-edge"] } else { &["one-sided"] })),
        ];
        // The others make no copies by themselves.
        if is_raster {
            all.push(("copies-supported", vec![Value::Range(1, 99)]));
            all.push(("pwg-raster-document-resolution-supported", vec![Value::Resolution(300, 300, 3)]));
            all.push(("pwg-raster-document-type-supported", words(&["sgray_8", "srgb_8"])));
            all.push(("pwg-raster-document-sheet-back", words(&["rotated"])));
            all.push(("print-color-mode-supported", words(&["auto", "color", "monochrome"])));
        }
        if model.formats == ["image/urf"] {
            all.push(("urf-supported", words(&["V1.4", "CP1", "W8", "RS300"])));
        }
        attributes(group::PRINTER, &all)
    }

    fn print(&mut self, model: &'static Model, message: &Message, document: &[u8], from: &str) -> (u16, Vec<Group>) {
        let title = message.text(group::OPERATION, "job-name").unwrap_or_default().to_string();
        if model.manner == Manner::Refuses {
            self.said.push(format!("print: {} refuses \"{title}\"", model.path));
            return (0x0402, vec![]);
        }
        if model.manner == Manner::Busy && self.busy > 0 {
            self.busy -= 1;
            self.said.push(format!("print: {} has no room for \"{title}\"", model.path));
            return (0x0507, vec![]);
        }
        let format = message.text(group::OPERATION, "document-format").unwrap_or_default().to_string();
        if !model.formats.contains(&&format[..]) {
            self.said.push(format!("print: {} cannot read \"{title}\", which is {format}", model.path));
            return (0x040A, vec![]);
        }
        let copies = message.number(group::JOB, "copies").unwrap_or(1);
        let sides = message.text(group::JOB, "sides").unwrap_or("one-sided");
        self.said.push(format!(
            "print: {} got \"{title}\" from {from}: {format}, {} KiB, {copies} times, {sides}",
            model.path,
            document.len().div_ceil(1024)
        ));
        self.documents.push(document.into());
        let pages = read(document).map_or(1, |read| read.lines().count() as u64 - 1);
        self.jobs.push(Job {
            number: self.jobs.len() as i32 + 1,
            printer: model.path,
            title,
            takes_ms: pages.max(1) * copies.max(1) as u64 * PAGE_MS,
            printed_ms: 0,
            is_cancelled: false,
        });
        (0, self.jobs.last().map(|job| self.job(job)).into_iter().collect())
    }

    fn job(&self, job: &Job) -> Group {
        let is_first = self.jobs.iter().find(|other| other.printer == job.printer && !other.is_over()).is_some_and(|first| first.number == job.number);
        let (state, reason) = match job {
            Job { is_cancelled: true, .. } => (7, "job-canceled-by-user"),
            job if job.is_over() => (9, "job-completed-successfully"),
            _ if !is_first => (3, "none"),
            _ if !self.has_paper => (6, "printer-stopped"),
            _ => (5, "job-printing"),
        };
        let all = [
            ("job-id", vec![Value::Integer(job.number)]),
            ("job-state", vec![Value::Enum(state)]),
            ("job-state-reasons", words(&[reason])),
            ("job-impressions-completed", vec![Value::Integer((job.printed_ms / PAGE_MS) as i32)]),
        ];
        attributes(group::JOB, &all)
    }
}

fn attributes(kind: u8, all: &[(&str, Vec<Value>)]) -> Group {
    let attributes = all.iter().map(|(name, values)| Attribute { name: (*name).into(), values: values.clone() });
    Group { kind, attributes: attributes.collect() }
}

// --- Behind a cable ---------------------------------------------------------------

/// "Lab Printer 400" behind a USB cable, over which it speaks IPP on several lines. On each comes one
/// request after the other, and nobody hangs up.
pub struct OverCable {
    /// Whether its lines are there for that now. (`usblab/printer.rs`)
    pub is_in_use: bool,
    stock: Stock,
    lines: [Visit; 2],
    /// What the machine believes to be taken already, for each line.
    late: [Vec<u8>; 2],
    began: Option<Instant>,
}

impl OverCable {
    pub fn new() -> Self {
        Self { is_in_use: false, stock: Stock::new(), lines: Default::default(), late: Default::default(), began: None }
    }

    /// Takes the paper out, or puts it in.
    pub fn paper(&mut self, is_in: bool) {
        self.stock.has_paper = is_in;
    }

    fn has_room(&self, line: usize) -> bool {
        self.stock.has_paper || self.lines[line].has_room(false)
    }

    fn read(&mut self, line: usize, bytes: &[u8]) {
        let visit = &mut self.lines[line];
        if visit.is_over && visit.sent == visit.outgoing.len() {
            *visit = Visit::default();
        }
        visit.take(&mut self.stock, bytes, None);
    }

    /// Takes bytes, if there is room for them.
    pub fn take(&mut self, line: usize, bytes: &[u8]) -> bool {
        let has_room = self.late[line].is_empty() && self.has_room(line);
        if has_room {
            self.read(line, bytes);
        }
        has_room
    }

    /// Keeps bytes for which there is no room yet.
    pub fn take_late(&mut self, line: usize, bytes: &[u8]) {
        self.late[line].extend(bytes);
    }

    /// Gives up to `most` bytes of the answer.
    pub fn give(&mut self, line: usize, most: usize) -> Vec<u8> {
        let visit = &mut self.lines[line];
        let rest = &visit.outgoing[visit.sent..];
        let given = rest[..rest.len().min(most)].to_vec();
        visit.sent += given.len();
        given
    }

    /// What was given last nobody has got.
    pub fn take_back(&mut self, line: usize, bytes: &[u8]) {
        self.lines[line].sent = self.lines[line].sent.saturating_sub(bytes.len());
    }

    /// Everything that is not whole yet is of no use any more.
    pub fn forget(&mut self) {
        self.late = Default::default();
        for visit in &mut self.lines {
            visit.end(&mut self.stock);
        }
    }

    /// Prints for a while, and hands on what there is to say and what has come.
    pub fn go_on(&mut self, now: Instant, said: &mut Vec<String>, documents: &mut Vec<Vec<u8>>) {
        for line in 0..self.lines.len() {
            if !self.late[line].is_empty() && self.has_room(line) {
                let late = std::mem::take(&mut self.late[line]);
                self.read(line, &late);
            }
        }
        let began = *self.began.get_or_insert(now);
        self.stock.pass(now.duration_since(began).as_millis() as u64);
        said.append(&mut self.stock.said);
        documents.append(&mut self.stock.documents);
    }
}

// --- What has come ----------------------------------------------------------------

/// What is on the pages of a document: how many there are, and a line about each.
pub fn read(document: &[u8]) -> Result<String> {
    // The readers of the tests end with a panic at what they do not know.
    let panicked = |_| format!("a reader does not understand the {} bytes", document.len());
    let is = |begin: &[u8]| document.starts_with(begin);
    let (name, pages) = if is(b"RaS2") {
        ("PWG raster", pwg_pages(document)?)
    } else if is(b"%PDF-") {
        ("PDF", pdf_pages(document)?)
    } else if is(b"UNIRAST\0") {
        ("URF", catch_unwind(|| urf_pages(document)).map_err(panicked)?)
    } else if is(b"%!PS") {
        ("PostScript", catch_unwind(|| ps_pages(document)).map_err(panicked)?)
    } else if is(b"\x1b") {
        ("PCL", catch_unwind(|| pcl_pages(document)).map_err(panicked)?)
    } else {
        return Err(format!("nobody knows what the {} bytes are", document.len()).into());
    };
    let mut said = format!("{name}, {} {}\n", pages.len(), if pages.len() == 1 { "page" } else { "pages" });
    for (number, page) in (1..).zip(pages) {
        said += &format!("page {number}: {page}\n");
    }
    Ok(said)
}

fn name_of(paper: Option<Paper>) -> &'static str {
    paper.map_or("paper of another size", Paper::name)
}

/// How many dots are not white.
fn inked(dots: &[u8], bytes: usize, white: u8) -> usize {
    dots.chunks_exact(bytes).filter(|dot| dot.iter().any(|&byte| byte != white)).count()
}

/// A line about a page, `inked` dots of which are not white.
fn told(paper: Option<Paper>, colours: &str, (width, height): (usize, usize), inked: usize, more: &str) -> String {
    let drawn = inked * 1000 / (width * height).max(1);
    format!("{}, {colours}, {width} x {height} dots, {drawn} of 1000 drawn{more}", name_of(paper))
}

fn both_sides(are: bool) -> &'static str {
    if are { ", both sides" } else { "" }
}

/// Whether dots of three bytes have no colour, any of them.
fn is_grey(dots: &[u8]) -> bool {
    dots.as_chunks::<3>().0.iter().all(|[red, green, blue]| red == green && green == blue)
}

/// The same with the colours a page can have, and with what they are for if it has none.
fn coloured(paper: Option<Paper>, bytes: usize, size: (usize, usize), dots: &[u8], more: &str) -> String {
    let colours = if bytes == 1 { "grey" } else { "colour" };
    let more = if bytes > 1 && is_grey(dots) { format!("{more}, all of it grey") } else { more.into() };
    told(paper, colours, size, inked(dots, bytes, 0xFF), &more)
}

fn pwg_pages(document: &[u8]) -> Result<Vec<String>> {
    let mut reader = pwg::Reader::new(document).map_err(|error| error.to_string())?;
    let mut pages = Vec::new();
    while let Some(shape) = reader.next_page().map_err(|error| error.to_string())? {
        let mut dots = Vec::new();
        while let Some(line) = reader.line().map_err(|error| error.to_string())? {
            dots.extend_from_slice(line);
        }
        let size = (shape.width as usize, shape.height as usize);
        pages.push(coloured(Some(shape.paper), shape.colours.bytes(), size, &dots, ""));
    }
    Ok(pages)
}

fn pdf_pages(document: &[u8]) -> Result<Vec<String>> {
    let pages = duffos_print::pdf::pages(document).map_err(|error| error.to_string())?;
    let told = pages.iter().map(|page| {
        // The size is in hundredths of a point, of which an inch has 72.
        let is_that = |&(width, height): &(u32, u32)| page.page == (width.into(), height.into());
        let paper = Paper::ALL.into_iter().find(|paper| is_that(&paper.size_in(7200)));
        coloured(paper, page.colours.bytes(), (page.width, page.height), &page.dots, "")
    });
    Ok(told.collect())
}

fn urf_pages(document: &[u8]) -> Vec<String> {
    let (count, sheets) = urf::read(document);
    assert_eq!(count as usize, sheets.len());
    let page = |sheet: &urf::Sheet| {
        let paper = Paper::ALL.into_iter().find(|paper| paper.size_in(sheet.dpi) == (sheet.width, sheet.height));
        // 0 is grey with a gamma of 2.2, and 1 is sRGB.
        assert!(matches!((sheet.space, sheet.bits), (0, 8) | (1, 24)));
        let size = (sheet.width as usize, sheet.height as usize);
        coloured(paper, usize::from(sheet.bits / 8), size, &sheet.dots, both_sides(sheet.sides != 1))
    };
    sheets.iter().map(page).collect()
}

fn pcl_pages(document: &[u8]) -> Vec<String> {
    let page = |sheet: &pcl::Sheet| {
        let paper = [(26, Paper::A4), (25, Paper::A5), (2, Paper::Letter), (3, Paper::Legal)];
        let paper = paper.into_iter().find(|(number, _)| *number == sheet.paper).map(|(_, paper)| paper);
        let kind = format!("black at {} dpi", sheet.dpi);
        told(paper, &kind, (sheet.width, sheet.height), inked(&sheet.dots, 1, 0), both_sides(sheet.both_sides))
    };
    pcl::print(document, 26).iter().map(page).collect()
}

fn ps_pages(document: &[u8]) -> Vec<String> {
    let page = |sheet: &ps::Sheet| {
        let size = (sheet.size.0.round() as u32, sheet.size.1.round() as u32);
        let paper = Paper::ALL.into_iter().find(|paper| paper.size_in(72) == size);
        // A page is a stack of bands, all of them as wide as the paper.
        let height = sheet.pictures.iter().map(|picture| picture.height).sum();
        let width = sheet.pictures.first().map_or(0, |picture| picture.width);
        assert!(sheet.pictures.iter().all(|picture| picture.width == width && picture.place[0] == sheet.pictures[0].place[0]));
        let bytes = |picture: &ps::Picture| picture.dots.len() / (picture.width * picture.height).max(1);
        let has_colour = sheet.pictures.iter().any(|picture| bytes(picture) == Colours::Rgb.bytes() && !is_grey(&picture.dots));
        let inked = sheet.pictures.iter().map(|picture| inked(&picture.dots, bytes(picture).max(1), 0xFF)).sum();
        told(paper, if has_colour { "colour" } else { "grey" }, (width, height), inked, both_sides(sheet.both_sides))
    };
    ps::print(document, false).iter().map(page).collect()
}

// --- The connections --------------------------------------------------------------

/// A connection to one of the computers.
struct Line {
    handle: SocketHandle,
    /// It is to the port where nothing is said.
    is_raw: bool,
    visit: Visit,
}

/// What was said on a connection.
#[derive(Default)]
struct Visit {
    from: Option<IpEndpoint>,
    tls: Option<lab_tls::Server>,
    /// The first bytes have shown whether it is encrypted.
    is_known: bool,
    /// What has come and is not understood yet: the head of a request.
    waiting: Vec<u8>,
    model: Option<&'static Model>,
    body: Option<Body>,
    /// The request, or the document at the other port.
    come: Vec<u8>,
    is_over: bool,
    is_endless: bool,
    /// The printer hangs up without a word.
    vanishes: bool,
    outgoing: Vec<u8>,
    sent: usize,
    /// When the answer was ready, and when all of it was sent.
    ready_ms: Option<u64>,
    done_ms: Option<u64>,
}

/// The computers with the printers.
pub struct Printers(Vec<Line>);

impl Visit {
    fn from(&self) -> String {
        self.from.map_or_else(|| "somebody".into(), |end| end.addr.to_string())
    }

    /// Whether it is a document that is coming.
    fn is_document(&self) -> bool {
        self.come.get(2..4) == Some(&[0, 2])
    }

    /// Whether a printer without paper takes more of what is coming.
    fn has_room(&self, is_raw: bool) -> bool {
        !(is_raw || self.is_document()) || self.come.len() < WITHOUT_PAPER
    }

    /// Takes what has come of a request.
    fn take(&mut self, stock: &mut Stock, bytes: &[u8], https: Option<&Arc<ServerConfig>>) {
        if !self.is_known {
            self.is_known = true;
            // Whoever wants it encrypted begins with a record of a handshake.
            if bytes[0] == 0x16 {
                match https.cloned().map(lab_tls::Server::new) {
                    Some(Ok(tls)) => self.tls = Some(tls),
                    _ => {
                        stock.said.push(format!("print: {} wants to encrypt, and nobody here can", self.from()));
                        self.vanishes = true;
                        return;
                    }
                }
            }
        }
        let plain;
        let bytes = match &mut self.tls {
            None => bytes,
            Some(tls) => {
                let agreed = tls.agreed;
                let taken = tls.take(bytes);
                self.outgoing.append(&mut tls.outgoing);
                if tls.agreed && !agreed {
                    stock.said.push(format!("print: {} speaks in secret", self.from.map_or_else(|| "somebody".into(), |end| end.addr.to_string())));
                }
                match taken {
                    Ok(taken) => {
                        plain = taken;
                        &plain[..]
                    }
                    Err(why) => {
                        stock.said.push(format!("print: {} and the lab do not agree: {why}", self.from()));
                        self.is_over = true;
                        return;
                    }
                }
            }
        };
        if let Err(why) = self.read(stock, bytes) {
            stock.said.push(format!("print: {} sent what is no request: {why}", self.from()));
            self.say(whole("400 Bad Request", b""));
        }
    }

    fn read(&mut self, stock: &mut Stock, bytes: &[u8]) -> std::result::Result<(), HttpError> {
        let rest;
        let bytes = if self.body.is_none() {
            self.waiting.extend_from_slice(bytes);
            let Some(end) = self.waiting.windows(4).position(|window| window == b"\r\n\r\n") else { return Ok(()) };
            let head = String::from_utf8_lossy(&self.waiting[..end]).into_owned();
            rest = self.waiting.split_off(end + 4);
            let first: Vec<&str> = head.lines().next().unwrap_or_default().split(' ').collect();
            self.model = MODELS.iter().find(|model| first[..] == ["POST", model.path, "HTTP/1.1"]);
            if self.model.is_none() {
                stock.said.push(format!("print: {} asked for {}: 404", self.from(), first.join(" ")));
                self.say(whole("404 Not Found", b""));
                return Ok(());
            }
            // The framing is written the same way in both directions.
            let as_answer = format!("HTTP/1.1 200 OK\r\n{}\r\n\r\n", head.split_once("\r\n").map_or("", |(_, fields)| fields));
            let framing = Head::parse(as_answer.as_bytes())?.map_or(Framing::Length(0), |(head, _)| head.framing);
            self.body = Some(Body::new(framing));
            &rest[..]
        } else {
            bytes
        };
        let (Some(body), Some(model)) = (&mut self.body, self.model) else { return Ok(()) };
        let come = &mut self.come;
        body.feed(bytes, &mut |piece| come.extend_from_slice(piece))?;
        let is_done = body.is_done();
        if model.manner == Manner::Vanishes && self.is_document() && self.come.len() > VANISHES_AFTER {
            stock.said.push(format!("print: {} hangs up", model.path));
            self.vanishes = true;
        } else if is_done {
            let come = std::mem::take(&mut self.come);
            let reply = stock.answer(model, &come, &self.from());
            self.say(reply);
        }
        Ok(())
    }

    fn say(&mut self, reply: Reply) {
        self.is_over = true;
        let bytes = match reply {
            Reply::Whole(bytes) => bytes,
            Reply::Endless => {
                self.is_endless = true;
                format!("HTTP/1.1 200 OK\r\nContent-Type: {CONTENT_TYPE}\r\n\r\n").into_bytes()
            }
            Reply::Nothing => return,
        };
        self.put(&bytes);
    }

    /// Lets something go out, encrypted if the rest is.
    fn put(&mut self, bytes: &[u8]) {
        match &mut self.tls {
            None => self.outgoing.extend_from_slice(bytes),
            Some(tls) => {
                if tls.send(bytes).is_err() {
                    self.vanishes = true;
                }
                self.outgoing.append(&mut tls.outgoing);
            }
        }
    }

    /// Whoever was there is gone.
    fn end(&mut self, stock: &mut Stock) {
        if self.is_document() && !self.is_over && !self.vanishes {
            let path = self.model.map_or("", |model| model.path);
            stock.said.push(format!("print: {path} lost a document after {} KiB", self.come.len().div_ceil(1024)));
        }
        *self = Visit::default();
    }
}

impl Printers {
    pub fn new(sockets: &mut SocketSet<'static>, mut socket: impl FnMut() -> tcp::Socket<'static>) -> Self {
        let line = |at| {
            let mut socket = socket();
            // A printer without paper says nothing by itself, and is never tired of waiting. It is
            // the one who sends that has to ask again and again whether there is room.
            socket.set_keep_alive(None);
            socket.set_timeout(None);
            Line { handle: sockets.add(socket), is_raw: at >= LINES, visit: Visit::default() }
        };
        Self((0..2 * LINES).map(line).collect())
    }

    /// One look at every connection. `here` is where the printers are that can be asked.
    pub fn serve(&mut self, sockets: &mut SocketSet<'static>, stock: &mut Stock, here: Ipv4Addr, https: Option<&Arc<ServerConfig>>, now_ms: u64) {
        stock.pass(now_ms);
        for line in &mut self.0 {
            let socket = sockets.get_mut::<tcp::Socket>(line.handle);
            line.serve(socket, stock, here, https, now_ms);
        }
    }
}

impl Line {
    fn serve(&mut self, socket: &mut tcp::Socket<'static>, stock: &mut Stock, here: Ipv4Addr, https: Option<&Arc<ServerConfig>>, now_ms: u64) {
        let visit = &mut self.visit;
        match socket.state() {
            tcp::State::Closed => {
                if self.is_raw && !visit.come.is_empty() {
                    stock.said.push(format!("print: port {RAW_PORT} lost a document after {} KiB", visit.come.len().div_ceil(1024)));
                    visit.come.clear();
                }
                visit.end(stock);
                let (address, port) = if self.is_raw { (LISTENER, RAW_PORT) } else { (here, PORT) };
                let _ = socket.listen(IpListenEndpoint { addr: Some(IpAddress::Ipv4(address)), port });
                return;
            }
            // `smoltcp` keeps the socket for ten seconds more otherwise.
            tcp::State::TimeWait => return socket.abort(),
            tcp::State::Established | tcp::State::CloseWait => {}
            _ => return,
        }
        visit.from = socket.remote_endpoint();
        let mut buffer = [0u8; 4096];
        // Without paper there is soon no room for more, and the other side is told so by the size
        // of the window.
        while (stock.has_paper || visit.has_room(self.is_raw))
            && !visit.is_over
            && !visit.vanishes
            && let Ok(length) = socket.recv_slice(&mut buffer)
            && length > 0
        {
            if self.is_raw {
                visit.come.extend_from_slice(&buffer[..length]);
            } else {
                visit.take(stock, &buffer[..length], https);
            }
        }
        if visit.vanishes {
            visit.come.clear();
            return socket.abort();
        }
        let has_ended = socket.state() == tcp::State::CloseWait && socket.recv_queue() == 0;
        if self.is_raw {
            if has_ended {
                if !visit.come.is_empty() {
                    let document = std::mem::take(&mut visit.come);
                    stock.said.push(format!("print: port {RAW_PORT} got {} KiB from {}", document.len().div_ceil(1024), visit.from()));
                    stock.documents.push(document);
                }
                socket.close();
            }
            return;
        }
        if visit.is_over && !has_ended && now_ms < *visit.ready_ms.get_or_insert(now_ms) + stock.thinks_ms {
            return;
        }
        if visit.is_endless && visit.outgoing.len() - visit.sent < PIECE {
            visit.outgoing.drain(..visit.sent);
            visit.sent = 0;
            visit.put(&[1; PIECE]);
        }
        if visit.sent < visit.outgoing.len()
            && let Ok(sent) = socket.send_slice(&visit.outgoing[visit.sent..])
        {
            visit.sent += sent;
        }
        if visit.sent < visit.outgoing.len() && !has_ended {
            return;
        }
        let is_silent = visit.is_over && visit.model.is_some_and(|model| model.manner == Manner::Silent);
        if has_ended && (!visit.is_over || is_silent || visit.is_endless) {
            // Gone without having asked, or tired of waiting.
            visit.end(stock);
            socket.close();
        } else if visit.is_over && !is_silent && socket.send_queue() == 0 {
            let done_ms = *visit.done_ms.get_or_insert(now_ms);
            if has_ended || now_ms >= done_ms + LINGER_MS {
                socket.close();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use duffos_net::http::Url;
    use duffos_print::Language;
    use duffos_print::ipp::{Asker, Job as Known, JobState, Printer, Refusal, Ticket};
    use duffos_print::page::{Document as Written, Shape};
    use duffos_print::trouble::Trouble;

    use super::*;

    const GUEST: &str = "10.77.0.50";

    /// A page with a black corner, in a language.
    fn page(language: Language, colours: Colours) -> Vec<u8> {
        let shape = Shape::new(Paper::A5, 300, colours);
        let mut out = Vec::new();
        let mut writer = language.writer(&Written { title: "corner", pages: 1, both_sides: None }, &mut out);
        writer.begin_page(&shape, &mut out);
        for line in 0..shape.height as usize {
            let black = if line < 248 { shape.line_bytes() } else { 0 };
            writer.lines(&[vec![0; black], vec![0xFF; shape.line_bytes() - black]].concat(), &mut out);
        }
        writer.end_page(&mut out);
        writer.finish(&mut out);
        out
    }

    /// What a printer of the lab answers to a message with something behind it.
    fn ask(stock: &mut Stock, path: &str, message: &Message, document: &[u8]) -> Message {
        let mut request = duffos_net::http::post(&Url::parse(&format!("http://10.77.0.1:631{path}")).unwrap(), "test", CONTENT_TYPE, None, true).into_bytes();
        let mut body = Vec::new();
        message.write(&mut body);
        duffos_net::http::put_piece(&body, &mut request);
        document.chunks(10_000).for_each(|piece| duffos_net::http::put_piece(piece, &mut request));
        duffos_net::http::put_piece(&[], &mut request);
        let mut visit = Visit::default();
        request.chunks(1460).for_each(|piece| visit.take(stock, piece, None));
        assert!(visit.is_over);
        let (head, length) = Head::parse(&visit.outgoing).unwrap().unwrap();
        assert_eq!((head.status, head.framing), (200, Framing::Length((visit.outgoing.len() - length) as u64)));
        Message::read(&visit.outgoing[length..]).unwrap().0
    }

    #[test]
    fn every_language_is_read_back() {
        for (language, says) in [
            (Language::Pwg, "PWG raster, 1 page\npage 1: A5, colour, 1748 x 2480 dots, 100 of 1000 drawn, all of it grey\n"),
            (Language::Pdf, "PDF, 1 page\npage 1: A5, colour, 1748 x 2480 dots, 100 of 1000 drawn, all of it grey\n"),
            (Language::Urf, "URF, 1 page\npage 1: A5, colour, 1748 x 2480 dots, 100 of 1000 drawn, all of it grey\n"),
            (Language::PostScript, "PostScript, 1 page\npage 1: A5, grey, 1748 x 2480 dots, 100 of 1000 drawn\n"),
        ] {
            assert_eq!(read(&page(language, Colours::Rgb)).unwrap(), says, "{language:?}");
        }
        // Such a printer leaves the edges of the paper white.
        assert_eq!(read(&page(Language::Pcl, Colours::Grey)).unwrap(), "PCL, 1 page\npage 1: A5, black at 300 dpi, 1748 x 2480 dots, 91 of 1000 drawn\n");
        assert!(read(b"hello").is_err());
    }

    #[test]
    fn a_printed_file_says_what_is_on_its_pages() {
        let mut file = Vec::new();
        let document = Written { title: "two pages", pages: 2, both_sides: None };
        let mut writer = Language::Pdf.writer(&document, &mut file);
        for (paper, colours, ink) in [(Paper::A4, Colours::Grey, 0x80), (Paper::Legal, Colours::Rgb, 0xFF)] {
            let shape = Shape { width: 10, height: 10, dpi: 300, colours, paper };
            writer.begin_page(&shape, &mut file);
            let mut dots = vec![0xFF; 10 * shape.line_bytes()];
            dots[..shape.colours.bytes()].fill(ink);
            writer.lines(&dots, &mut file);
            writer.end_page(&mut file);
        }
        writer.finish(&mut file);
        let said = "PDF, 2 pages\npage 1: A4, grey, 10 x 10 dots, 10 of 1000 drawn\npage 2: Legal, colour, 10 x 10 dots, 0 of 1000 drawn, all of it grey\n";
        assert_eq!(read(&file).unwrap(), said);
        assert!(read(b"%PDF-1.4\n").is_err());
    }

    #[test]
    fn a_printer_of_the_lab_prints() {
        let (mut stock, mut asker) = (Stock::new(), Asker::new("ipp://10.77.0.1/ipp/print", "test"));
        let printer = Printer::read(&ask(&mut stock, "/ipp/print", &asker.about(), b"")).unwrap();
        assert_eq!((printer.name.as_str(), printer.colour, printer.both_sides), ("Lab Printer 400", true, true));
        let way = printer.way(Colours::Rgb).unwrap();
        let ticket = Ticket { title: "corner", way: &way, paper: Paper::A5, copies: 2, both_sides: true };
        let document = page(way.language, Colours::Rgb);
        let answer = ask(&mut stock, "/ipp/print", &asker.print(&printer, &ticket), &document);
        assert_eq!(Refusal::read(&answer), Ok(()));
        let job = Known::read(&answer).unwrap();
        assert!(!job.state.is_over());
        assert!(read(&stock.document(1).unwrap()).unwrap().starts_with("PWG raster, 1 page\n"));
        assert!(stock.document(2).is_none() && stock.document(0).is_none());

        stock.pass(0);
        stock.paper(false);
        stock.pass(10_000);
        let how = |stock: &mut Stock, asker: &mut Asker| Known::read(&ask(stock, "/ipp/print", &asker.job(job.number), b"")).unwrap().state;
        assert_eq!(how(&mut stock, &mut asker), JobState::Stopped);
        assert_eq!(Printer::read(&ask(&mut stock, "/ipp/print", &asker.about(), b"")).unwrap().trouble(), Some(Trouble::NoPaper));
        stock.paper(true);
        stock.pass(10_000 + 2 * PAGE_MS);
        assert_eq!(how(&mut stock, &mut asker), JobState::Printed);
        assert_eq!(stock.said.last().unwrap(), "print: /ipp/print has printed \"corner\"");
        // What is printed cannot be cancelled.
        assert!(Refusal::read(&ask(&mut stock, "/ipp/print", &asker.cancel(job.number), b"")).is_err());
        assert!(stock.said.contains(&format!("print: /ipp/print got \"corner\" from {}: image/pwg-raster, {} KiB, 2 times, two-sided-long-edge", "somebody", document.len().div_ceil(1024))));
    }

    #[test]
    fn the_others_do_what_they_are_there_for() {
        let mut stock = Stock::new();
        let mut asker = Asker::new("ipp://10.77.0.1/", "test");
        let languages: Vec<_> = MODELS
            .iter()
            .filter(|model| model.manner == Manner::Good)
            .map(|model| Printer::read(&ask(&mut stock, model.path, &asker.about(), b"")).unwrap().way(Colours::Rgb).map(|way| way.language))
            .collect();
        assert_eq!(languages, [Some(Language::Pwg), Some(Language::Urf), Some(Language::Pcl), Some(Language::PostScript), None]);

        let printer = Printer::read(&ask(&mut stock, "/ipp/refuses", &asker.about(), b"")).unwrap();
        let way = printer.way(Colours::Rgb).unwrap();
        let ticket = Ticket { title: "corner", way: &way, paper: Paper::A5, copies: 1, both_sides: false };
        let print = asker.print(&printer, &ticket);
        let mut outcomes = Vec::new();
        for path in ["/ipp/refuses", "/ipp/busy", "/ipp/busy", "/ipp/busy"] {
            outcomes.push(ask(&mut stock, path, &print, b"RaS2").code);
        }
        assert_eq!(outcomes, [0x0402, 0x0507, 0x0507, 0]);
        let of = |path: &str| MODELS.iter().find(|model| model.path == path).unwrap();
        assert_eq!(stock.answer(of("/ipp/silent"), b"", GUEST), Reply::Nothing);
        assert_eq!(stock.answer(of("/ipp/endless"), b"", GUEST), Reply::Endless);
        let Reply::Whole(rubbish) = stock.answer(of("/ipp/rubbish"), b"", GUEST) else { panic!("an answer") };
        assert!(Message::read(&rubbish[rubbish.windows(4).position(|window| window == b"\r\n\r\n").unwrap() + 4..]).is_err());
    }
}
