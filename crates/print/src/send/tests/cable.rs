//! The same over a cable, with printers that only listen, some that talk, and some that speak
//! IPP over it.

use std::cell::Cell;

use duffos_fetch::Network;
use duffos_net::Ipv4;

use super::*;
use crate::cable::{Cable, Line as OverCable, Lines};
use crate::id::Identity;

const READY: u8 = 0x18;
const NO_PAPER: u8 = 0x38;
const NOT_READY: u8 = 0x00;

const LASER: &str = "MFG:Lab;MDL:Laser 5;CMD:PJL,PCL,POSTSCRIPT;";

/// A printer behind a cable: what it does, and what it has got.
struct Behind {
    now_ms: Cell<u64>,
    /// So many bytes it takes in a second.
    speed: usize,
    /// How it is at a moment.
    status: fn(u64) -> Option<u8>,
    /// What it says as soon as it has got so many bytes.
    says: RefCell<VecDeque<(usize, &'static [u8])>>,
    /// It answers at once and without a byte when it has nothing to say, instead of not at all.
    is_empty_at_once: bool,
    /// How often it was listened to.
    heard: Cell<u32>,
    /// It is pulled out when it has got so many.
    pulled_after: usize,
    got: RefCell<Vec<u8>>,
    resets: Cell<u32>,
}

impl Behind {
    fn new() -> Self {
        Self {
            now_ms: Cell::new(1000),
            speed: 1_000_000,
            status: |_| Some(READY),
            says: RefCell::default(),
            is_empty_at_once: false,
            heard: Cell::new(0),
            pulled_after: usize::MAX,
            got: RefCell::default(),
            resets: Cell::new(0),
        }
    }

    fn wait(&self, ms: u64) {
        self.now_ms.set(self.now_ms.get() + ms);
    }

    fn has_paper(&self) -> bool {
        (self.status)(self.now_ms.get()) != Some(NO_PAPER)
    }
}

impl Cable for Behind {
    fn write(&self, bytes: &[u8], ms: u64) -> Result<usize, WireError> {
        assert!(ms > 0 && !bytes.is_empty());
        if !self.is_there() {
            return Err(failed("the device is gone"));
        }
        let most = self.speed * ms as usize / 1000;
        if !self.has_paper() || most == 0 {
            self.wait(ms);
            return Err(WireError::Quiet);
        }
        let count = bytes.len().min(most);
        self.wait((count * 1000 / self.speed) as u64);
        self.got.borrow_mut().extend(&bytes[..count]);
        Ok(count)
    }

    fn read(&self, buffer: &mut [u8], ms: u64) -> Result<usize, WireError> {
        assert_eq!(buffer.len() % 1024, 0);
        if !self.is_there() {
            return Err(failed("the device is gone"));
        }
        self.heard.set(self.heard.get() + 1);
        let mut says = self.says.borrow_mut();
        match says.front() {
            Some((from, words)) if self.got.borrow().len() >= *from => {
                buffer[..words.len()].copy_from_slice(words);
                let count = words.len();
                says.pop_front();
                Ok(count)
            }
            _ if self.is_empty_at_once => Ok(0),
            _ => {
                self.wait(ms);
                Err(WireError::Quiet)
            }
        }
    }

    fn status(&self) -> Option<u8> {
        self.wait(1);
        if self.is_there() { (self.status)(self.now_ms.get()) } else { None }
    }

    fn reset(&self) {
        self.resets.set(self.resets.get() + 1);
    }

    fn is_there(&self) -> bool {
        self.got.borrow().len() < self.pulled_after
    }

    fn now_ms(&self) -> u64 {
        self.now_ms.get()
    }
}

/// Whoever waits at a cable.
struct AtCable<'a> {
    cable: &'a dyn Cable,
    wait: &'a dyn Fn(u64),
    until_ms: u64,
    news: Vec<News>,
    notes: Vec<String>,
}

impl Watch for AtCable<'_> {
    fn news(&mut self, news: News) {
        self.news.push(news);
    }

    fn note(&mut self, note: &str) {
        self.notes.push(note.into());
    }

    fn pause(&mut self, ms: u64) -> bool {
        (self.wait)(ms);
        self.cable.now_ms() < self.until_ms
    }
}

fn errand<'a>(printer: &'a Address, language: Option<Language>, copies: u8) -> Errand<'a> {
    Errand { printer, language, title: "notes.txt", user: "anna", copies, both_sides: false, colours: Colours::Rgb, paper: Paper::A4 }
}

fn plug() -> Address {
    Address::parse("usb:03f0:1234:VNB3K00001").unwrap()
}

/// What is left of printing: the outcome, and what whoever waited has heard.
struct Heard {
    result: Result<Sent, Unsent>,
    news: Vec<News>,
    notes: Vec<String>,
}

fn print_until(printer: &Behind, id: &str, wanted: Option<Language>, copies: u8, mut document: &[u8], until_ms: u64) -> Heard {
    let wait = |ms| printer.wait(ms);
    let mut watch = AtCable { cable: printer, wait: &wait, until_ms, news: Vec::new(), notes: Vec::new() };
    let result = by_cable(&errand(&plug(), wanted, copies), &mut document, &Identity::parse(id.as_bytes()), printer, &mut watch);
    Heard { result, news: watch.news, notes: watch.notes }
}

fn print(printer: &Behind, id: &str, document: &[u8]) -> Heard {
    print_until(printer, id, None, 1, document, u64::MAX)
}

/// How often something stands in what a printer got.
fn count(got: &[u8], what: &[u8]) -> usize {
    got.windows(what.len()).filter(|window| *window == what).count()
}

#[test]
fn a_document_goes_over_a_cable_in_a_language_of_the_printer() {
    let printer = Behind::new();
    let done = print_until(&printer, LASER, None, 2, &pages(2), u64::MAX);
    let sent = done.result.unwrap();
    assert_eq!((sent.is_printed, sent.language, sent.pages), (false, Language::Pcl, Some(2)));
    let page = |page| News::Sending { page, pages: 2 };
    assert_eq!(done.news, [News::Asking, page(1), page(2), page(1), page(2), News::Printing]);
    let got = printer.got.borrow();
    assert_eq!(sent.bytes, got.len() as u64);
    // Each copy is a document, of which the printer hears where it begins and ends.
    let front = b"\x1b%-12345X@PJL\r\n@PJL ENTER LANGUAGE=PCL\r\n\x1bE";
    assert!(got.starts_with(front) && got.ends_with(b"\x1bE\x1b%-12345X"));
    assert_eq!((count(&got, front), count(&got, b"\x1b%-12345X")), (2, 4));
    assert_eq!(printer.resets.get(), 0);

    // Its owner wants PostScript.
    let printer = Behind::new();
    let done = print_until(&printer, LASER, Some(Language::PostScript), 1, &pages(1), u64::MAX);
    assert_eq!(done.result.unwrap().language, Language::PostScript);
    let got = printer.got.borrow();
    assert!(got.starts_with(b"\x1b%-12345X@PJL\r\n@PJL ENTER LANGUAGE=POSTSCRIPT\r\n%!PS") && got.ends_with(b"%%EOF\n\x04\x1b%-12345X"));

    // Without PJL there is nothing but the document.
    for (id, front, end) in [("CMD:PCL;", &b"\x1bE"[..], &b"\x1bE"[..]), ("CMD:PS;", b"%!PS", b"%%EOF\n\x04"), ("CMD:PWG;", b"RaS2", b"")] {
        let printer = Behind::new();
        assert!(print(&printer, id, &pages(1)).result.is_ok());
        let got = printer.got.borrow();
        assert!(got.starts_with(front) && got.ends_with(end) && count(&got, b"PJL") == 0, "{id}");
    }
}

#[test]
fn a_printer_that_reads_nothing_known_gets_nothing() {
    for (id, wanted, document, why) in [
        ("MFG:Lab;MDL:Host 1;CMD:GDI;", Some(Language::Pcl), pages(1), Unsent::NoLanguageByCable),
        ("MFG:Lab;", None, pages(1), Unsent::NotSaid),
        (LASER, None, b"%PDF-1.4".to_vec(), Unsent::NoPdf),
        ("", Some(Language::Pcl), b"%PDF-1.4".to_vec(), Unsent::NoPdf),
    ] {
        let printer = Behind::new();
        let done = print_until(&printer, id, wanted, 1, &document, u64::MAX);
        assert_eq!((done.result, printer.got.borrow().len(), printer.resets.get()), (Err(why), 0, 0));
    }
    // But the owner may know better than one that says nothing, and one reads PDF.
    let printer = Behind::new();
    assert_eq!(print_until(&printer, "", Some(Language::Pcl), 1, &pages(1), u64::MAX).result.unwrap().language, Language::Pcl);
    let printer = Behind::new();
    let done = print(&printer, "CMD:PJL,PDF;", b"%PDF-1.4");
    assert_eq!(done.news, [News::Asking, News::Handing, News::Printing]);
    assert!(printer.got.borrow().ends_with(b"LANGUAGE=PDF\r\n%PDF-1.4\x1b%-12345X"));
}

#[test]
fn a_slow_printer_is_waited_for_and_one_without_paper_too() {
    // Two seconds for a piece: slow, but it goes on.
    let printer = Behind { speed: 8000, ..Behind::new() };
    let done = print(&printer, LASER, &pages(1));
    let whole = done.result.unwrap().bytes;
    assert_eq!(done.news, [News::Asking, News::Sending { page: 1, pages: 1 }, News::Printing]);

    // The paper is out for half an hour, from the middle of the document on.
    let printer = Behind { status: |now_ms| Some(if (1010..1_800_000).contains(&now_ms) { NO_PAPER } else { READY }), ..Behind::new() };
    let done = print(&printer, LASER, &pages(1));
    let page = News::Sending { page: 1, pages: 1 };
    assert_eq!(done.news, [News::Asking, page, News::Trouble(Trouble::NoPaper), page, News::Printing]);
    assert_eq!(done.result.unwrap().bytes, whole);
    // Nobody asks it more than about once a second.
    assert!(printer.now_ms.get() > 1_800_000);

    // It has everything and finds then that there is none.
    let printer = Behind { status: |now_ms| Some(if (1500..60_000).contains(&now_ms) { NO_PAPER } else { READY }), ..Behind::new() };
    let done = print(&printer, LASER, &pages(1));
    assert_eq!(done.news, [News::Asking, page, News::Trouble(Trouble::NoPaper), News::Printing]);
    assert!(done.result.is_ok() && printer.now_ms.get() > 60_000);

    // It takes nothing, and has no reason for that.
    let printer = Behind { speed: 0, ..Behind::new() };
    let done = print_until(&printer, LASER, None, 1, &pages(1), 60_000);
    assert_eq!((done.news, done.result), (vec![News::Asking, News::Stalled], Err(Unsent::Cancelled)));
}

#[test]
fn a_printer_that_always_says_the_same_is_not_waited_for() {
    for status in [|_| Some(NOT_READY), |_| None, |_| Some(0xFF)] {
        let printer = Behind { status, ..Behind::new() };
        let done = print(&printer, LASER, &pages(1));
        assert_eq!(done.news, [News::Asking, News::Sending { page: 1, pages: 1 }, News::Printing]);
        assert!(done.result.is_ok() && printer.now_ms.get() < 10_000);
    }
    // Nor when it takes its time: there is nothing to wait for, and nothing to tell.
    let slow = Behind { status: |_| Some(NOT_READY), speed: 8000, ..Behind::new() };
    let done = print(&slow, LASER, &pages(1));
    assert_eq!(done.news, [News::Asking, News::Sending { page: 1, pages: 1 }, News::Printing]);
    let needed_ms = done.result.unwrap().bytes * 1000 / 8000;
    assert!(slow.now_ms.get() < needed_ms + 10_000, "{} of {needed_ms} ms", slow.now_ms.get());
    // One that takes nothing at all may have meant it from the beginning.
    let stuck = Behind { status: |_| Some(NOT_READY), speed: 0, ..Behind::new() };
    let done = print_until(&stuck, LASER, None, 1, &pages(1), 60_000);
    assert_eq!((done.news, done.result), (vec![News::Asking, News::Trouble(Trouble::Other)], Err(Unsent::Cancelled)));
    // One that was ready before means it.
    let printer = Behind { status: |now_ms| Some(if (1500..60_000).contains(&now_ms) { NOT_READY } else { READY }), ..Behind::new() };
    assert!(print(&printer, LASER, &pages(1)).news.contains(&News::Trouble(Trouble::Other)));
}

#[test]
fn what_a_printer_says_is_written_down_and_an_error_of_postscript_is_the_end() {
    let printer = Behind::new();
    *printer.says.borrow_mut() = [(100, &b"@PJL USTATUS DEV"[..]), (100, b"ICE\r\nCODE=10001\r\n\x0C"), (200, b"\x00\xFF\x07 \r\n%%[ PrinterError: out of paper ]%%")].into();
    let done = print(&printer, LASER, &pages(1));
    assert!(done.result.is_ok());
    let says = ["the printer says @PJL USTATUS DEVICE", "the printer says CODE=10001", "the printer says %%[ PrinterError: out of paper ]%%"];
    assert_eq!(done.notes, says);

    let printer = Behind { says: RefCell::new([(100, &b"%%[ Error: rangecheck; OffendingCommand: image ]%%\n"[..])].into()), ..Behind::new() };
    let done = print(&printer, LASER, &pages(2));
    assert_eq!((done.result, printer.resets.get()), (Err(Unsent::GivenUp), 1));

    // One that never stops talking fills no log.
    let line: (usize, &'static [u8]) = (0, b"all is well\n");
    let printer = Behind { says: RefCell::new([line; 200].into()), ..Behind::new() };
    assert_eq!(print(&printer, LASER, &pages(1)).notes.len(), 20);
}

#[test]
fn a_printer_that_answers_without_a_word_is_not_asked_all_the_time() {
    // It has no paper for a minute when it has everything.
    let status = |now_ms| Some(if (1500..60_000).contains(&now_ms) { NO_PAPER } else { READY });
    let printer = Behind { is_empty_at_once: true, status, ..Behind::new() };
    assert!(print(&printer, LASER, &pages(1)).result.is_ok());
    assert!(printer.now_ms.get() > 60_000 && printer.heard.get() < 200, "{}", printer.heard.get());
}

#[test]
fn a_document_that_is_cut_off_is_forgotten_by_the_printer() {
    // Somebody thinks better of it.
    let printer = Behind { speed: 8000, ..Behind::new() };
    let done = print_until(&printer, LASER, None, 1, &pages(1), 4000);
    assert_eq!((done.result, printer.resets.get()), (Err(Unsent::Cancelled), 1));
    assert!(!printer.got.borrow().is_empty());
    // The document has no end.
    let printer = Behind::new();
    let whole = pages(1);
    let done = print(&printer, LASER, &whole[..whole.len() / 2]);
    assert!(matches!(done.result, Err(Unsent::Document(_))) && printer.resets.get() == 1);
    // Whoever is gone cannot be told.
    let printer = Behind { pulled_after: 5000, ..Behind::new() };
    let done = print(&printer, LASER, &whole);
    assert_eq!((done.result, printer.resets.get()), (Err(Unsent::Unplugged), 0));
}

/// A printer that speaks IPP over a cable, at a path of its own.
struct IppBehind {
    printer: Shared,
    path: &'static str,
    request: RefCell<Vec<u8>>,
    answer: RefCell<VecDeque<u8>>,
    /// It takes so long for an answer, and the last one is there at this moment.
    slow_ms: u64,
    ready_ms: Cell<u64>,
    resets: Cell<u32>,
}

impl IppBehind {
    fn new(printer: &Shared, path: &'static str) -> Self {
        Self {
            printer: printer.clone(),
            path,
            request: RefCell::default(),
            answer: RefCell::default(),
            slow_ms: 0,
            ready_ms: Cell::new(0),
            resets: Cell::new(0),
        }
    }
}

impl Cable for IppBehind {
    fn write(&self, bytes: &[u8], ms: u64) -> Result<usize, WireError> {
        if !self.is_there() {
            return Err(failed("the device is gone"));
        }
        let mut request = self.request.borrow_mut();
        let mut printer = self.printer.borrow_mut();
        if printer.has_no_paper() && request.windows(18).any(|window| window == b"Transfer-Encoding:") {
            printer.now_ms += ms;
            return Err(WireError::Quiet);
        }
        let count = bytes.len().min(7000);
        printer.now_ms += 1;
        request.extend(&bytes[..count]);
        let Some((head, body, true)) = taken_apart(&request) else { return Ok(count) };
        // The cable stays when the answer is there, and so nobody is told to hang up.
        assert!(head.contains("\r\nHost: localhost:631\r\n") && !head.contains("Connection"), "{head}");
        let is_here = head.starts_with(&format!("POST {} HTTP/1.1\r\n", self.path));
        let answer = if is_here { printer.answer(&body).unwrap() } else { with_head("404 Not Found", b"nothing") };
        self.answer.borrow_mut().extend(answer);
        self.ready_ms.set(printer.now_ms + self.slow_ms);
        request.clear();
        Ok(count)
    }

    fn read(&self, buffer: &mut [u8], ms: u64) -> Result<usize, WireError> {
        let mut answer = self.answer.borrow_mut();
        let now_ms = self.printer.borrow().now_ms;
        if answer.is_empty() || now_ms + ms < self.ready_ms.get() {
            self.printer.borrow_mut().now_ms += ms;
            return Err(WireError::Quiet);
        }
        self.printer.borrow_mut().now_ms = now_ms.max(self.ready_ms.get());
        let count = answer.len().min(buffer.len()).min(512);
        buffer.iter_mut().zip(answer.drain(..count)).for_each(|(to, from)| *to = from);
        Ok(count)
    }

    fn status(&self) -> Option<u8> {
        None
    }

    fn reset(&self) {
        self.resets.set(self.resets.get() + 1);
        self.request.borrow_mut().clear();
        self.answer.borrow_mut().clear();
    }

    fn is_there(&self) -> bool {
        !self.printer.borrow().is_gone
    }

    fn now_ms(&self) -> u64 {
        self.printer.borrow().now_ms
    }
}

fn print_with_ipp(manner: Manner, path: &'static str, lines: usize, until_ms: u64) -> (Heard, Shared, u32) {
    let printer = Rc::new(RefCell::new(MadeUp::new(manner)));
    let cables: Vec<_> = (0..lines).map(|_| IppBehind::new(&printer, path)).collect();
    print_with_cables(printer, &cables, until_ms)
}

fn print_with_cables(printer: Shared, cables: &[IppBehind], until_ms: u64) -> (Heard, Shared, u32) {
    let lines: Vec<_> = cables.iter().map(|cable| OverCable::new(cable)).collect();
    let wait = |ms| printer.borrow_mut().now_ms += ms;
    let mut watch = AtCable { cable: &cables[0], wait: &wait, until_ms, news: Vec::new(), notes: Vec::new() };
    let document = pages(2);
    let mut goes_on = || printer.borrow().now_ms < until_ms;
    let result = by_ipp_cable(&errand(&plug(), None, 1), &mut &document[..], AGENT, &lines, &mut goes_on, &mut watch);
    let heard = Heard { result, news: watch.news, notes: watch.notes };
    let resets = cables.iter().map(|cable| cable.resets.get()).sum();
    (heard, printer, resets)
}

#[test]
fn ipp_goes_over_a_cable_as_over_a_network() {
    // What is at the first path of the last one is a page for a browser. It is read to its end, and
    // so the cable need not begin anew.
    for (path, lines) in [("/ipp/print", 1), ("/ipp/print", 2), ("/", 1)] {
        let (heard, printer, resets) = print_with_ipp(Manner::Good, path, lines, u64::MAX);
        let sent = heard.result.unwrap();
        assert_eq!((sent.is_printed, sent.language, sent.pages, resets), (true, Language::Pwg, Some(2), 0), "{path}, {lines}");
        assert_eq!(heard.news.last(), Some(&News::PrintingPage { page: 2, pages: 2 }));
        assert_eq!(read(&printer.borrow().jobs[0].1).len(), 2);
        assert_eq!(printer.borrow().jobs[0].0.text(group::OPERATION, "printer-uri"), Some(format!("ipp://localhost{path}").as_str()));
    }
    let (heard, _, _) = print_with_ipp(Manner::Good, "/elsewhere", 2, u64::MAX);
    assert_eq!(heard.result.unwrap_err().note(), "the printer answers 404 Not Found");
}

#[test]
fn with_two_lines_one_asks_why_the_other_goes_no_further() {
    let (heard, _, _) = print_with_ipp(Manner::NoPaper(1100, 1_800_000), "/ipp/print", 1, u64::MAX);
    assert!(heard.result.is_ok() && heard.news.contains(&News::Stalled), "{:?}", heard.news);
    // Cancelled in the middle of the document: the half of it is of no use.
    let (heard, printer, resets) = print_with_ipp(Manner::NoPaper(1100, 1_800_000), "/ipp/print", 1, 20_000);
    assert_eq!((heard.result, resets, printer.borrow().jobs.len()), (Err(Unsent::Cancelled), 1, 0));
    // Cancelled when the printer has it: it is told so, and there is nothing to forget.
    let (heard, printer, resets) = print_with_ipp(Manner::StopsWithAll(0, 1_800_000), "/ipp/print", 1, 20_000);
    assert_eq!((heard.result, resets, &printer.borrow().cancelled[..]), (Err(Unsent::Cancelled), 0, &[1][..]));
}

fn connect<'a>(network: &mut Lines<'a>) -> Option<&'a OverCable<'a>> {
    network.connect(Ipv4::new(127, 0, 0, 1).into(), 631, 0).ok()
}

#[test]
fn an_answer_that_comes_late_is_not_taken_for_the_next_and_no_document_is_forgotten_for_it() {
    // How it is the printer says after ten seconds only, and it has no paper in the middle of a document.
    // Nobody waits that long, and nobody tells it to forget anything.
    let printer = Rc::new(RefCell::new(MadeUp::new(Manner::NoPaper(1100, 120_000))));
    let cables = [IppBehind::new(&printer, "/ipp/print"), IppBehind { slow_ms: 10_000, ..IppBehind::new(&printer, "/ipp/print") }];
    let (heard, printer, resets) = print_with_cables(printer, &cables, u64::MAX);
    assert_eq!((heard.result.map(|sent| sent.is_printed), resets), (Ok(true), 0));
    assert_eq!(read(&printer.borrow().jobs[0].1).len(), 2);

    // The same line by line. A printer that is asked something and then left has an answer.
    let cables = [Behind::new(), Behind { says: RefCell::new([(0, &b"HTTP/1.1 "[..]), (0, b"200 OK\r\n")].into()), ..Behind::new() }];
    let lines: Vec<_> = cables.iter().map(|cable| OverCable::new(cable)).collect();
    let mut network = Lines(&lines);
    let resets = || cables.iter().map(|cable| cable.resets.get()).sum::<u32>();
    let (main, other) = (connect(&mut network).unwrap(), connect(&mut network).unwrap());
    assert!(connect(&mut network).is_none());
    network.leave(other);
    let other = connect(&mut network).unwrap();
    assert!(cables[1].says.borrow().is_empty() && resets() == 0);
    // This one never answers. As long as the other line is in use it is left alone.
    network.leave(other);
    assert!((0..20).all(|_| connect(&mut network).is_none()) && resets() == 0);
    // A line on which nothing is late goes first, and only then the printer has to begin anew.
    network.close(main);
    let main = connect(&mut network).unwrap();
    network.leave(main);
    assert!((0..20).any(|_| connect(&mut network).is_some()));
    assert_eq!(resets(), 1);
}

#[test]
fn a_printer_with_ipp_is_asked_who_it_is() {
    let printer = Rc::new(RefCell::new(MadeUp::new(Manner::Good)));
    let cable = IppBehind::new(&printer, "/ipp/print");
    let found = ask_by_cable(&[OverCable::new(&cable)], "anna", AGENT, &mut || true).unwrap();
    assert_eq!(found.printer.unwrap().name, "Office");
    printer.borrow_mut().is_gone = true;
    assert_eq!(ask_by_cable(&[OverCable::new(&cable)], "anna", AGENT, &mut || true).unwrap_err(), Unsent::Unplugged);
}
