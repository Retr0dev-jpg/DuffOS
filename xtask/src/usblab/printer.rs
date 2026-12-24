//! A printer, as the "USB Device Class Definition for Printing Devices" describes it, and
//! "IPP over USB". No version of QEMU has one.
//!
//! It takes a document through its one bulk endpoint and has something to say through the other,
//! tells who it is (`GET_DEVICE_ID`) and how it is (`GET_PORT_STATUS`), and forgets what it has got
//! of a document when it is told to (`SOFT_RESET`). What it has got the scenario reads with
//! `usb-pages`.
//!
//! How the device is plugged in says which printer it is:
//!
//! - with nothing behind `plug`: "Lab Laser 500", which reads PCL and PostScript, and PJL
//!   around both;
//! - `postscript`: "Lab Script 20", which reads PostScript only, and talks while it does;
//! - `ipp`: "Lab Printer 400" of `lab_printer.rs`, on two lines, which also takes PWG
//!   raster the other way;
//! - `old`: "Lab Dot 3", which reads PCL, has nothing to say, and wants to be told to forget in the way
//!   of the first version of the standard;
//! - `secret`: "Lab Host 1", which knows a language of its maker only;
//! - `rubbish`: what it says about itself, how it is and what it has to say, all makes no sense;
//! - `moody`: "Lab Laser 50", which reads PCL, says all the time that something is wrong with it and
//!   prints nevertheless, and answers at once with nothing when it is listened to.
//!
//! Behind that can stand `slow`, for one that takes [`SLOW_BYTES`] bytes in a second, and
//! `no-serial` or `another`, for one without a serial number, or with a second one.
//!
//! A printer has a power supply of its own. When the cable is pulled out and plugged in again,
//! with the same words, it still has the half of a document, and takes what comes for the
//! other half. Only another printer has nothing.
//!
//! When the machine does not want to wait any more for bytes to be taken, QEMU tells it that all of
//! them were. So this printer takes them as well, as soon as it can: no byte is lost here that
//! would not be lost with a real one. But that a printer takes nothing for a long time, the
//! machine never hears from QEMU.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::Result;
use crate::lab_printer::{self, OverCable};

use super::Device;
use super::descriptors::{Answer, BULK, Descriptors, Setup, configuration, device, endpoint, interface_of, text};

pub const NAME: &str = "printer";
/// The product number of the first kind; the others have those behind it.
const PRODUCT: u16 = 5;
const CLASS_PRINTER: u8 = 7;
/// The class of what only a program of its maker knows.
const CLASS_OF_ITS_OWN: u8 = 0xFF;
/// Protocols of a printer: a pipe to it, one in each direction, IPP.
const ONE_WAY: u8 = 1;
const BOTH_WAYS: u8 = 2;
const IPP: u8 = 4;
/// The endpoints of the first interface; those of the second have the numbers behind them.
const TO_IT: u8 = 0x02;
const FROM_IT: u8 = 0x82;
/// The bytes of a packet, at full speed.
const PACKET: u16 = 64;
/// In the device descriptor: where the number of the text with the serial number is, and where that with
/// the name.
const SERIAL_AT: usize = 16;
const PRODUCT_AT: usize = 15;

/// What a printer without paper takes of a document.
const WITHOUT_PAPER: usize = 32 * 1024;
/// What a slow one takes in a second, and how often it does. (The lab looks more than once in a
/// millisecond, and all those that were not whole would be lost.)
const SLOW_BYTES: usize = 32 * 1024;
const SLOW_STEP: Duration = Duration::from_millis(50);
/// What it has room for that it has not looked at yet.
const ROOM: usize = 4096;

/// Begins and ends a document for a printer that knows PJL.
const UNIVERSAL_EXIT: &[u8] = b"\x1b%-12345X";
const PCL_RESET: &[u8] = b"\x1bE";
const END_OF_FILE: u8 = 0x04;

const READY: u8 = 0x18;
const NO_PAPER: u8 = 0x30;
/// The same as [`READY`] without the bit for "no error".
const MOODY: u8 = 0x10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Laser,
    Script,
    Ipp,
    Old,
    Secret,
    Rubbish,
    Moody,
}

const KINDS: [(&str, Kind); 6] = [
    ("postscript", Kind::Script),
    ("ipp", Kind::Ipp),
    ("old", Kind::Old),
    ("secret", Kind::Secret),
    ("rubbish", Kind::Rubbish),
    ("moody", Kind::Moody),
];

impl Kind {
    /// The name of the product, and what it answers when it is asked who it is.
    fn says(self) -> (&'static str, &'static str) {
        match self {
            Kind::Laser => ("Lab Laser 500", "MFG:Lab;MDL:Laser 500;CMD:PJL,PCL,PCLXL,POSTSCRIPT;CLS:PRINTER;"),
            Kind::Script => ("Lab Script 20", "MANUFACTURER:Lab;MODEL:Lab Script 20;COMMAND SET:POSTSCRIPT LEVEL 2;"),
            Kind::Ipp => ("Lab Printer 400", "MFG:Lab;MDL:Printer 400;CMD:PWGRaster,URF;CLS:PRINTER;"),
            Kind::Old => ("Lab Dot 3", "MFG:Lab;MDL:Dot 3;CMD:PCL;"),
            Kind::Secret => ("Lab Host 1", "MFG:Lab;MDL:Host 1;CMD:GDI,ZJS;CLS:PRINTER;"),
            Kind::Moody => ("Lab Laser 50", "MFG:Lab;MDL:Laser 50;CMD:PJL,PCL;CLS:PRINTER;"),
            Kind::Rubbish => ("", "MFG:\u{1}\u{2}\u{3};MDL;CMD: ,,,;;;:::CMD:\u{7};\u{1b}[2J"),
        }
    }
}

pub struct Printer {
    /// The words it was plugged in with.
    words: Vec<String>,
    kind: Kind,
    is_slow: bool,
    descriptors: Descriptors,
    has_paper: bool,
    /// What has come and was not looked at yet.
    coming: VecDeque<u8>,
    /// When it looked at the last of it.
    looked: Option<Instant>,
    /// What there is of a document.
    half: Vec<u8>,
    /// What it has to say.
    saying: VecDeque<u8>,
    /// What there is to tell of it, and the documents it has got.
    said: Vec<String>,
    documents: Vec<Vec<u8>>,
    /// What answers over the lines for IPP.
    ipp: Option<OverCable>,
}

/// An interface of a printer with its two endpoints, which have the number of the interface behind
/// theirs.
fn interface(number: u8, setting: u8, class: u8, protocol: u8) -> Vec<u8> {
    let is_two_way = protocol != ONE_WAY;
    let mut bytes = interface_of(class, number, setting, 1 + u8::from(is_two_way));
    (bytes[6], bytes[7]) = (1, protocol);
    bytes.extend(endpoint(TO_IT + number, BULK, PACKET, 0));
    if is_two_way {
        bytes.extend(endpoint(FROM_IT + number, BULK, PACKET, 0));
    }
    bytes
}

fn described(kind: Kind, serial: Option<&str>) -> Descriptors {
    let configuration = match kind {
        Kind::Ipp => {
            let settings = [
                interface(0, 0, CLASS_PRINTER, BOTH_WAYS),
                interface(0, 1, CLASS_PRINTER, IPP),
                interface(1, 0, CLASS_OF_ITS_OWN, BOTH_WAYS),
                interface(1, 1, CLASS_PRINTER, IPP),
            ];
            configuration(1, 2, &settings.concat())
        }
        Kind::Old => configuration(1, 1, &interface(0, 0, CLASS_PRINTER, ONE_WAY)),
        _ => configuration(1, 1, &interface(0, 0, CLASS_PRINTER, BOTH_WAYS)),
    };
    let mut device = device(PRODUCT + kind as u16, 1);
    let mut texts = Vec::new();
    if let Some(serial) = serial {
        device[SERIAL_AT] = 3;
        texts.push((3, text(serial)));
    }
    if kind == Kind::Rubbish {
        // Texts that say that they are shorter than the front of one.
        (device[PRODUCT_AT], device[SERIAL_AT]) = (4, 5);
        texts = vec![(4, vec![0, 3, b'x', 0]), (5, vec![1, 3])];
    }
    Descriptors { device, configurations: vec![configuration], product: kind.says().0, texts, report: None }
}

impl Printer {
    pub fn new() -> Self {
        Self {
            words: Vec::new(),
            kind: Kind::Laser,
            is_slow: false,
            descriptors: described(Kind::Laser, None),
            has_paper: true,
            coming: VecDeque::new(),
            looked: None,
            half: Vec::new(),
            saying: VecDeque::new(),
            said: Vec::new(),
            documents: Vec::new(),
            ipp: None,
        }
    }

    /// The line for IPP that an endpoint belongs to, if it does.
    fn line(&mut self, endpoint: u8) -> Option<(&mut OverCable, usize)> {
        Some((self.ipp.as_mut()?, usize::from((endpoint & 0x7F) - TO_IT)))
    }

    /// Looks at what has come, as fast as it can.
    fn look(&mut self, now: Instant) {
        let last = *self.looked.get_or_insert(now);
        if self.is_slow && now - last < SLOW_STEP {
            return;
        }
        let mut most = if self.is_slow { SLOW_BYTES * (now - last).as_millis() as usize / 1000 } else { usize::MAX };
        if !self.has_paper {
            most = most.min(WITHOUT_PAPER.saturating_sub(self.half.len()));
        }
        if self.coming.is_empty() || most > 0 {
            self.looked = Some(now);
        }
        let count = most.min(self.coming.len());
        if count == 0 {
            return;
        }
        if self.half.is_empty() && self.kind == Kind::Script {
            self.saying.extend(b"%%[ status: processing ]%%\r\n");
        }
        self.half.extend(self.coming.drain(..count));
        while let Some(document) = self.whole() {
            self.got(document);
        }
    }

    /// Takes a document out of what has come, if all of it is there.
    fn whole(&mut self) -> Option<Vec<u8>> {
        let mark = UNIVERSAL_EXIT.len();
        // The mark that ends one document is the one that begins the next, if that has none.
        let begin = if self.half.starts_with(UNIVERSAL_EXIT) { Some(mark) } else { self.half.starts_with(b"@PJL").then_some(0) };
        if let Some(begin) = begin {
            let length = self.half[begin..].windows(mark).position(|window| window == UNIVERSAL_EXIT)?;
            let mut document: Vec<u8> = self.half.drain(..begin + length + mark).collect();
            document.truncate(begin + length);
            return Some(document.split_off(begin));
        }
        let (end, begin): (&[u8], &[u8]) = match self.kind {
            Kind::Script => (&[END_OF_FILE], b"%!PS"),
            _ => (PCL_RESET, PCL_RESET),
        };
        // The end alone can also be a part of a picture. It is one where another document begins right
        // behind it, or nothing comes.
        let both = [end, begin].concat();
        let length = match self.half.windows(both.len()).position(|window| window == both) {
            Some(at) if at > 0 => at + end.len(),
            _ if self.half.len() > 2 * end.len() && self.half.ends_with(end) => self.half.len(),
            _ => return None,
        };
        Some(self.half.drain(..length).collect())
    }

    fn got(&mut self, mut document: Vec<u8>) {
        // Between the two marks PJL says what comes.
        let mut wanted = None;
        if document.starts_with(b"@PJL") {
            const ENTER: &[u8] = b"ENTER LANGUAGE=";
            let line_end = document.windows(ENTER.len()).position(|window| window == ENTER).and_then(|at| {
                let line = document[at + ENTER.len()..].windows(2).position(|window| window == b"\r\n")?;
                wanted = String::from_utf8(document[at + ENTER.len()..][..line].to_vec()).ok();
                Some(at + ENTER.len() + line + 2)
            });
            document.drain(..line_end.unwrap_or(0));
        }
        let is_whole = match document.last() {
            Some(&END_OF_FILE) => {
                document.pop();
                document.starts_with(b"%!PS") && document.ends_with(b"%%EOF\n") && wanted.is_none_or(|wanted| wanted == "POSTSCRIPT")
            }
            _ => document.starts_with(PCL_RESET) && document.ends_with(PCL_RESET) && wanted.is_none_or(|wanted| wanted == "PCL"),
        };
        let size = document.len().div_ceil(1024);
        if is_whole {
            let read = lab_printer::read(&document).unwrap_or_else(|error| format!("{error}\n"));
            self.said.push(format!("got {size} KiB: {}", read.lines().next().unwrap_or_default()));
        } else {
            self.said.push(format!("got what is no whole document, {size} KiB"));
        }
        self.documents.push(document);
    }

    /// Forgets what it has of a document.
    fn forget(&mut self) {
        let lost = self.half.len() + self.coming.len();
        self.half.clear();
        self.coming.clear();
        self.saying.clear();
        if let Some(ipp) = &mut self.ipp {
            ipp.forget();
        }
        self.said.push(match lost {
            0 => "is to forget, and has nothing".into(),
            lost => format!("forgets {} KiB of a document", lost.div_ceil(1024)),
        });
    }
}

impl Device for Printer {
    fn descriptors(&self) -> &Descriptors {
        &self.descriptors
    }

    fn plug(&mut self, words: &[String]) -> Result<()> {
        let mut new = Self::new();
        let mut serial = Some("LAB0001");
        for word in words {
            match word.as_str() {
                "slow" => new.is_slow = true,
                "no-serial" => serial = None,
                "another" => serial = Some("LAB0002"),
                word => match KINDS.iter().find(|(name, _)| *name == word) {
                    Some(&(_, kind)) if new.kind == Kind::Laser => new.kind = kind,
                    _ => return Err(format!("{NAME} cannot be plugged in as: {}", words.join(" ")).into()),
                },
            }
        }
        new.descriptors = described(new.kind, serial);
        new.words = words.to_vec();
        if new.kind == Kind::Ipp {
            new.ipp = Some(OverCable::new());
        }
        // What was in the cable is lost.
        if self.words == new.words {
            new.half = std::mem::take(&mut self.half);
            new.has_paper = self.has_paper;
        }
        *self = new;
        Ok(())
    }

    fn reset(&mut self) {}

    fn control(&mut self, setup: Setup, _data: &[u8], said: &mut Vec<String>) -> Answer {
        let [low, high] = setup.index.to_le_bytes();
        let mut answer = match setup.what() {
            // The number of the interface is in the other half here.
            (0xA1, 0) if high < 2 => {
                let says = self.kind.says().1.as_bytes();
                let length = if self.kind == Kind::Rubbish { u16::MAX } else { says.len() as u16 + 2 };
                [&length.to_be_bytes(), says].concat()
            }
            (0xA1, 1) if low < 2 => vec![match self.kind {
                Kind::Rubbish => 0xFF,
                Kind::Moody if self.has_paper => MOODY,
                _ if self.has_paper => READY,
                _ => NO_PAPER,
            }],
            (0x21, 2) if low < 2 && self.kind != Kind::Old => {
                self.forget();
                Vec::new()
            }
            (0x23, 2) if low < 2 && self.kind == Kind::Old => {
                self.forget();
                Vec::new()
            }
            _ => return Answer::Stall,
        };
        said.append(&mut self.said);
        answer.truncate(setup.length.into());
        Answer::Data(answer)
    }

    fn choose(&mut self, interface: u8, setting: u8) {
        if let Some(ipp) = &mut self.ipp
            && interface == 0
        {
            ipp.is_in_use = setting == 1;
        }
    }

    fn take(&mut self, endpoint: u8, data: &[u8]) -> Answer {
        if let Some((ipp, line)) = self.line(endpoint)
            && ipp.is_in_use
        {
            return if ipp.take(line, data) { Answer::DONE } else { Answer::Nothing };
        }
        if self.coming.len() > ROOM {
            return Answer::Nothing;
        }
        self.coming.extend(data);
        Answer::DONE
    }

    fn give(&mut self, endpoint: u8, most: usize) -> Answer {
        if let Some((ipp, line)) = self.line(endpoint)
            && ipp.is_in_use
        {
            return match ipp.give(line, most) {
                bytes if bytes.is_empty() => Answer::Nothing,
                bytes => Answer::Data(bytes),
            };
        }
        if self.kind == Kind::Rubbish {
            return Answer::Data(vec![0xE7; most.min(100)]);
        }
        match self.saying.len().min(most) {
            0 if self.kind == Kind::Moody => Answer::DONE,
            0 => Answer::Nothing,
            count => Answer::Data(self.saying.drain(..count).collect()),
        }
    }

    fn call_off(&mut self, endpoint: u8, data: &[u8]) -> bool {
        if endpoint & 0x80 == 0 {
            match self.line(endpoint) {
                Some((ipp, line)) if ipp.is_in_use => ipp.take_late(line, data),
                _ => self.coming.extend(data),
            }
        }
        // It is asked again and again whether it has something to say.
        false
    }

    fn take_back(&mut self, endpoint: u8, data: &[u8]) {
        match self.line(endpoint) {
            Some((ipp, line)) if ipp.is_in_use => ipp.take_back(line, data),
            _ => data.iter().rev().for_each(|&byte| self.saying.push_front(byte)),
        }
    }

    fn go_on(&mut self, now: Instant, said: &mut Vec<String>) {
        self.look(now);
        if let Some(ipp) = &mut self.ipp {
            ipp.go_on(now, &mut self.said, &mut self.documents);
        }
        said.append(&mut self.said);
    }

    fn documents(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.documents)
    }

    fn order(&mut self, words: &[String]) -> Result<()> {
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        match words[..] {
            ["paper", way @ ("in" | "out")] => {
                self.has_paper = way == "in";
                self.said.push(format!("the paper is {way}"));
                if let Some(ipp) = &mut self.ipp {
                    ipp.paper(self.has_paper);
                }
                if !self.has_paper && self.kind == Kind::Script {
                    self.saying.extend(b"%%[ PrinterError: out of paper ]%%\r\n");
                }
            }
            ["say", text] if self.ipp.is_none() => {
                self.saying.extend(text.as_bytes());
                self.saying.extend(b"\r\n");
            }
            _ => return Err(format!("{NAME} does not know what to do with: {}", words.join(" ")).into()),
        }
        Ok(())
    }

    fn report(&mut self, _now: Instant) -> Option<Vec<u8>> {
        None
    }

    fn is_at_rest(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use duffos_print::Language;
    use duffos_print::cable::{Road, Roads};
    use duffos_print::id::Identity;
    use duffos_print::page::{Colours, Document, Paper, Shape};

    use super::*;

    fn plugged(words: &str) -> Printer {
        let mut printer = Printer::new();
        let words: Vec<String> = words.split_whitespace().map(String::from).collect();
        printer.plug(&words).unwrap();
        printer
    }

    /// A page with nothing on it.
    fn page(language: Language) -> Vec<u8> {
        let shape = Shape::new(Paper::A5, 300, Colours::Grey);
        let mut out = Vec::new();
        let mut writer = language.writer(&Document { title: "nothing", pages: 1, both_sides: None }, &mut out);
        writer.begin_page(&shape, &mut out);
        writer.lines(&vec![0xFF; shape.line_bytes() * shape.height as usize], &mut out);
        writer.end_page(&mut out);
        writer.finish(&mut out);
        out
    }

    fn with_pjl(language: &str, document: &[u8]) -> Vec<u8> {
        [UNIVERSAL_EXIT, format!("@PJL\r\n@PJL ENTER LANGUAGE={language}\r\n").as_bytes(), document, UNIVERSAL_EXIT].concat()
    }

    /// Has the printer take it, and returns what there is to tell of that.
    fn send(printer: &mut Printer, bytes: &[u8]) -> Vec<String> {
        let mut said = Vec::new();
        for piece in bytes.chunks(3000) {
            assert_eq!(printer.take(TO_IT, piece), Answer::DONE);
            printer.go_on(Instant::now(), &mut said);
        }
        said
    }

    fn ask(printer: &mut Printer, request_type: u8, request: u8, index: u16) -> (Answer, Vec<String>) {
        let mut said = Vec::new();
        let setup = Setup { request_type, request, value: 0, index, length: 1024 };
        (printer.control(setup, &[], &mut said), said)
    }

    #[test]
    fn a_printer_says_who_it_is_as_duffos_reads_it() {
        for (words, name, language, roads) in [
            ("", "Lab Laser 500", Some(Language::Pcl), (Some((0, 0)), &[][..])),
            ("postscript another slow", "Lab Script 20", Some(Language::PostScript), (Some((0, 0)), &[])),
            ("ipp", "Lab Printer 400", Some(Language::Pwg), (Some((0, 0)), &[(0, 1), (1, 1)])),
            ("old", "Lab Dot 3", Some(Language::Pcl), (Some((0, 0)), &[])),
            ("secret no-serial", "Lab Host 1", None, (Some((0, 0)), &[])),
            ("rubbish", "", None, (Some((0, 0)), &[])),
            ("moody", "Lab Laser 50", Some(Language::Pcl), (Some((0, 0)), &[])),
        ] {
            let mut printer = plugged(words);
            let (Answer::Data(id), _) = ask(&mut printer, 0xA1, 0, 0) else { panic!("{words}") };
            let identity = Identity::from_usb(&id);
            assert_eq!((identity.name().as_str(), identity.language()), (name, language), "{words}");
            let road = |(interface, setting)| Road { interface, setting };
            let expected = Roads { raw: roads.0.map(road), ipp: roads.1.iter().copied().map(road).collect() };
            assert_eq!(Roads::of(&printer.descriptors().configurations[0]), expected, "{words}");
        }
        assert!(Printer::new().plug(&["ipp".into(), "old".into()]).is_err());
        assert_eq!(ask(&mut plugged("rubbish"), 0xA1, 1, 0).0, Answer::Data(vec![0xFF]));
        assert_eq!(ask(&mut plugged("moody"), 0xA1, 1, 0).0, Answer::Data(vec![MOODY]));
        // The number of the interface is in the other half of the first request, and only there.
        assert_eq!(ask(&mut plugged(""), 0xA1, 0, 0x0200).0, Answer::Stall);
        assert_eq!(ask(&mut plugged(""), 0xA1, 1, 0x0002).0, Answer::Stall);
    }

    #[test]
    fn documents_are_told_from_each_other() {
        let (pcl, ps) = (page(Language::Pcl), page(Language::PostScript));
        let mut printer = plugged("");
        assert_eq!(send(&mut printer, &with_pjl("PCL", &pcl)), [format!("got {} KiB: PCL, 1 page", pcl.len().div_ceil(1024))]);
        let said = send(&mut printer, &with_pjl("POSTSCRIPT", &[&ps[..], &[END_OF_FILE]].concat()));
        assert!(said[0].ends_with("KiB: PostScript, 1 page"), "{said:?}");
        assert_eq!(printer.documents(), [pcl.clone(), ps.clone()]);
        // One that is announced as the other.
        assert!(send(&mut printer, &with_pjl("POSTSCRIPT", &pcl))[0].contains("no whole document"));

        for (words, document) in [("old", pcl), ("postscript", [&ps[..], &[END_OF_FILE]].concat())] {
            let mut printer = plugged(words);
            assert_eq!((send(&mut printer, &document).len(), printer.documents().len()), (1, 1), "{words}");
            // One right behind the other.
            printer.coming.extend(document.iter().chain(&document));
            let mut said = Vec::new();
            printer.go_on(Instant::now(), &mut said);
            assert_eq!((said.len(), printer.documents().len(), printer.half.len()), (2, 2, 0), "{words}: {said:?}");
        }
    }

    #[test]
    fn half_a_document_spoils_the_next_unless_it_is_forgotten() {
        let whole = with_pjl("PCL", &page(Language::Pcl));
        let mut printer = plugged("");
        assert!(send(&mut printer, &whole[..whole.len() / 2]).is_empty());
        // It is pulled out and plugged in again.
        printer.plug(&[]).unwrap();
        assert!(send(&mut printer, &whole)[0].contains("no whole document"));

        let mut printer = plugged("");
        send(&mut printer, &whole[..whole.len() / 2]);
        assert_eq!(ask(&mut printer, 0x23, 2, 0).0, Answer::Stall);
        let (answer, said) = ask(&mut printer, 0x21, 2, 0);
        assert_eq!((answer, &said[..]), (Answer::DONE, &["forgets 1 KiB of a document".to_string()][..]));
        assert_eq!(ask(&mut printer, 0x21, 2, 0).1, ["is to forget, and has nothing"]);
        assert!(send(&mut printer, &whole)[0].contains("PCL, 1 page"));
        let mut old = plugged("old");
        assert_eq!((ask(&mut old, 0x21, 2, 0).0, ask(&mut old, 0x23, 2, 0).0), (Answer::Stall, Answer::DONE));
    }

    #[test]
    fn without_paper_or_when_it_is_slow_it_takes_no_more_than_it_can() {
        let begin = Instant::now();
        let mut said = Vec::new();
        let mut printer = plugged("");
        printer.order(&["paper".into(), "out".into()]).unwrap();
        assert_eq!(ask(&mut printer, 0xA1, 1, 0).0, Answer::Data(vec![NO_PAPER]));
        assert_eq!(printer.take(TO_IT, &[7; WITHOUT_PAPER + 5000]), Answer::DONE);
        printer.go_on(begin, &mut said);
        assert_eq!((printer.half.len(), printer.take(TO_IT, &[8])), (WITHOUT_PAPER, Answer::Nothing));
        // The machine has lost its patience and was told that it was taken.
        assert!(!printer.call_off(TO_IT, &[8]));
        printer.order(&["paper".into(), "in".into()]).unwrap();
        printer.go_on(begin, &mut said);
        assert_eq!((printer.half.len(), printer.half.last()), (WITHOUT_PAPER + 5001, Some(&8)));

        let mut slow = plugged("slow");
        slow.go_on(begin, &mut said);
        assert_eq!(slow.take(TO_IT, &[7; 32 * 1024]), Answer::DONE);
        (0..1000).for_each(|step| slow.go_on(begin + Duration::from_micros(step * 501), &mut said));
        // The last step may not be over yet.
        assert!((SLOW_BYTES / 2 - 2000..=SLOW_BYTES / 2).contains(&slow.half.len()), "{}", slow.half.len());
        assert_eq!(slow.take(TO_IT, &[7]), Answer::Nothing);
        slow.go_on(begin + Duration::from_millis(1100), &mut said);
        assert_eq!(slow.take(TO_IT, &[7]), Answer::DONE);
    }

    #[test]
    fn what_it_has_to_say_is_not_lost() {
        let mut printer = plugged("");
        printer.order(&["say".into(), "hello".into()]).unwrap();
        assert_eq!(printer.give(FROM_IT, 4), Answer::Data(b"hell".to_vec()));
        printer.take_back(FROM_IT, b"hell");
        assert_eq!(printer.give(FROM_IT, 64), Answer::Data(b"hello\r\n".to_vec()));
        assert_eq!(printer.give(FROM_IT, 64), Answer::Nothing);
        assert!(printer.order(&["say".into()]).is_err() && printer.order(&["ring".into()]).is_err());
        assert!(matches!(plugged("rubbish").give(FROM_IT, 64), Answer::Data(rubbish) if rubbish.len() == 64));
        assert_eq!(plugged("moody").give(FROM_IT, 64), Answer::DONE);
    }
}
