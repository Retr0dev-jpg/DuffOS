//! A camera: it films eight coloured bars, and below them a row of eight squares that count the
//! pictures in ones and zeros, white for a one, the highest at the left. So whoever looks at a
//! picture sees whether its colours are right, whether something in it has moved, whether left
//! and right are where they belong, and whether it goes on.
//!
//! It has four sizes: 640 x 480 and 320 x 240 as photographs, 320 x 240 and 160 x 120 in YUY2, and 176 x
//! 144 in NV12. How it is plugged in says what is different about it:
//!
//! - `fast`: it is connected at 480 Mbit/s and has 640 x 480 in YUY2, ten a second, in packets of 3,072
//!   bytes eight times a millisecond. It speaks version 1.1 of the specification, the others 1.0;
//! - `bulk`: its pictures come over a bulk endpoint. It speaks version 1.5;
//! - `slow`: 160 x 120 in YUY2, and one picture in two seconds;
//! - `torn`: every fiftieth packet is lost on the way, and it says how many of its pictures that were;
//! - `rubbish`: it agrees to everything, and what comes is nothing that anybody could read;
//! - `silent`: it agrees to everything, and nothing comes;
//! - `refuses`: it agrees to nothing;
//! - `h264`: it sends H.264 and nothing else;
//! - `two`: it has a second eye, as notebooks have one for the dark. That one is a camera of its own with
//!   interfaces and an endpoint of its own, films in shades of grey, and has 176 x 144 in NV12 only.
//!
//! It says which picture it was told to send, when it is switched on, and when it is switched off again
//! and how many pictures it has sent until then.

use std::time::{Duration, Instant};

use crate::Result;

use super::Device;
use super::descriptors::{Answer, BULK, Descriptors, Setup, configuration, device, endpoint};

pub const NAME: &str = "camera";
const PRODUCT: u16 = 0x20;
const CLASS_VIDEO: u8 = 0x0E;
/// The interfaces that the pictures of its eyes come over. In front of each stands one that controls the
/// eye, which nobody has to use.
const PICTURES: u8 = 1;
const PICTURES_IN_THE_DARK: u8 = 3;
/// Requests of the class, and what they are about.
const SET_CUR: (u8, u8) = (0x21, 0x01);
const GET_CUR: (u8, u8) = (0xA1, 0x81);
const PROBE: u16 = 0x0100;
const COMMIT: u16 = 0x0200;
/// How long what each packet says about itself is: with the moment at which the picture was taken.
const HEADER_BYTES: usize = 12;
/// The bits of its second byte.
const PICTURE: u8 = 0x01;
const END: u8 = 0x02;
const HAS_TIMES: u8 = 0x8C;
/// The most bytes of a packet in each of its settings, and over the bulk endpoint.
const PACKETS: [u16; 2] = [256, 1023];
const PACKETS_FAST: [u16; 2] = [512, 3072];
/// The latter is no multiple of a packet of the bus: 16 KiB of the picture, and the header.
const PIECE: u32 = 16 * 1024 + HEADER_BYTES as u32;
/// If it was late, it makes up for so many milliseconds and no more: QEMU throws away what it has no
/// place for.
const MAKES_UP_MS: u32 = 40;
/// Units of time in a second, as the specification counts.
const UNITS: u32 = 10_000_000;
/// The colours of the bars: white, yellow, cyan, green, magenta, red, blue and black.
pub const BARS: [[u8; 3]; 8] =
    [[235, 235, 235], [235, 235, 16], [16, 235, 235], [16, 235, 16], [235, 16, 235], [235, 16, 16], [16, 16, 235], [16, 16, 16]];
/// Those of the squares below them.
const ZERO: [u8; 3] = [60, 60, 60];
const ONE: [u8; 3] = [235, 235, 235];

/// How a picture is packed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    Yuy2,
    Nv12,
    /// The same without a colour in it.
    Grey,
    Photograph,
    H264,
}

impl Form {
    fn name(self) -> &'static str {
        match self {
            Form::Yuy2 => "YUY2",
            Form::Nv12 | Form::Grey => "NV12",
            Form::Photograph => "MJPEG",
            Form::H264 => "H264",
        }
    }
}

/// A form, with the sizes that it has in it and how many of each come in a second.
type Format = (Form, &'static [(u16, u16, &'static [u32])]);

const USUAL: &[Format] = &[
    (Form::Yuy2, &[(160, 120, &[10, 5]), (320, 240, &[5])]),
    (Form::Photograph, &[(320, 240, &[10, 5]), (640, 480, &[5])]),
    (Form::Nv12, &[(176, 144, &[10])]),
];
const FAST: &[Format] = &[(Form::Yuy2, &[(640, 480, &[10])])];
const IN_THE_DARK: &[Format] = &[(Form::Grey, &[(176, 144, &[10])])];
const H264: &[Format] = &[(Form::H264, &[(640, 480, &[30])])];

/// What is different about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Manner {
    Good,
    Torn,
    Rubbish,
    Silent,
    Refuses,
}

pub struct Camera {
    descriptors: Descriptors,
    eyes: Vec<Eye>,
    manner: Manner,
    is_fast: bool,
    is_bulk: bool,
    /// The time from one picture to the next, if that is not what was agreed on.
    interval: Option<Duration>,
    said: Vec<String>,
}

/// One that films. Most cameras have one.
struct Eye {
    /// The interface that its pictures come over.
    interface: u8,
    formats: &'static [Format],
    /// The block of numbers that it was told last, and what it was told to go by.
    probed: Vec<u8>,
    agreed: Option<Agreed>,
    filming: Option<Filming>,
}

/// What it was told to send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Agreed {
    form: Form,
    size: (usize, usize),
    a_second: u32,
}

/// While it is switched on.
struct Filming {
    what: Agreed,
    /// The most bytes of a packet, and how many of them the bus has in a millisecond.
    packet_bytes: usize,
    packets_per_ms: u32,
    /// When the next picture is due, and until when the packets were counted that may go.
    next: Instant,
    since: Instant,
    may_go: u32,
    /// The packets of the picture that is under way, the next one last. One without bytes gets lost.
    packets: Vec<Vec<u8>>,
    /// The packets that were made, and the pictures.
    made: u32,
    pictures: u32,
    torn: u32,
}

/// Which colour a point of its picture has.
fn colour((width, height): (usize, usize), x: usize, y: usize, number: u32) -> [u8; 3] {
    let column = x * 8 / width;
    match (y * 5 / height == 4, number >> (7 - column) & 1) {
        (false, _) => BARS[column],
        (true, 0) => ZERO,
        (true, _) => ONE,
    }
}

/// Brightness, blue and red, as a television has them (ITU-R BT.601).
fn for_television([red, green, blue]: [u8; 3]) -> [u8; 3] {
    let [red, green, blue] = [red, green, blue].map(i32::from);
    [
        ((66 * red + 129 * green + 25 * blue + 128) >> 8) + 16,
        ((-38 * red - 74 * green + 112 * blue + 128) >> 8) + 128,
        ((112 * red - 94 * green - 18 * blue + 128) >> 8) + 128,
    ]
    .map(|value| value as u8)
}

fn yuy2(size: (usize, usize), number: u32) -> Vec<u8> {
    let two = |x: usize, y: usize| {
        let [first, second] = [x, x + 1].map(|x| for_television(colour(size, x, y, number)));
        [first[0], first[1], second[0], first[2]]
    };
    (0..size.1).flat_map(|y| (0..size.0).step_by(2).flat_map(move |x| two(x, y))).collect()
}

fn nv12(size: (usize, usize), number: u32, is_grey: bool) -> Vec<u8> {
    let at = |x: usize, y: usize| for_television(colour(size, x, y, number));
    let brightness = (0..size.1).flat_map(|y| (0..size.0).map(move |x| at(x, y)[0]));
    let colours = (0..size.1).step_by(2).flat_map(|y| (0..size.0).step_by(2).flat_map(move |x| [at(x, y)[1], at(x, y)[2]]));
    brightness.chain(colours.map(|colour| if is_grey { 128 } else { colour })).collect()
}

/// Bits one behind the other, as a photograph has them: the highest first, and a zero behind each byte that
/// is full of ones.
#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    held: u32,
    count: u32,
}

impl Bits {
    fn push(&mut self, value: u32, count: u32) {
        for bit in (0..count).rev() {
            self.held = self.held << 1 | value >> bit & 1;
            self.count += 1;
            if self.count == 8 {
                self.bytes.push(self.held as u8);
                if self.held == 0xFF {
                    self.bytes.push(0);
                }
                (self.held, self.count) = (0, 0);
            }
        }
    }
}

/// A word of a photograph: its bits, and how many there are.
type Word = (u32, u32);

/// A photograph of squares of eight pixels, each in one colour. As many cameras do, it leaves out the
/// tables that everybody knows (ISO 10918-1, annex K).
fn photograph(size: (usize, usize), number: u32) -> Vec<u8> {
    /// The words for how many bits a difference has: that of the brightness, and that of a colour. And the
    /// word for "nothing else in this square".
    const WORDS: [([Word; 9], Word); 2] = [
        ([(0, 2), (2, 3), (3, 3), (4, 3), (5, 3), (6, 3), (14, 4), (30, 5), (62, 6)], (0b1010, 4)),
        ([(0, 2), (1, 2), (2, 2), (6, 3), (14, 4), (30, 5), (62, 6), (126, 7), (254, 8)], (0b00, 2)),
    ];
    let ([w0, w1], [h0, h1]) = ((size.0 as u16).to_be_bytes(), (size.1 as u16).to_be_bytes());
    let mut file = vec![0xFF, 0xD8];
    // With eight for every divisor, what stands for the whole square is its value less 128.
    file.extend([0xFF, 0xDB, 0, 67, 0].into_iter().chain([8; 64]));
    file.extend([0xFF, 0xC0, 0, 17, 8, h0, h1, w0, w1, 3, 1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0]);
    file.extend([0xFF, 0xDA, 0, 12, 3, 1, 0x00, 2, 0x11, 3, 0x11, 0, 63, 0]);
    let mut bits = Bits::default();
    let mut before = [0; 3];
    for y in (0..size.1).step_by(8) {
        for x in (0..size.0).step_by(8) {
            let [red, green, blue] = colour(size, x + 4, y + 4, number).map(i32::from);
            // With the whole range of a byte, as photographs have it.
            let values = [
                ((77 * red + 150 * green + 29 * blue + 128) >> 8) - 128,
                (-43 * red - 85 * green + 128 * blue + 128) >> 8,
                (128 * red - 107 * green - 21 * blue + 128) >> 8,
            ];
            for (part, value) in values.into_iter().enumerate() {
                let (words, end) = &WORDS[part.min(1)];
                let difference = value - std::mem::replace(&mut before[part], value);
                let count = 32 - difference.unsigned_abs().leading_zeros();
                let (word, length) = words[count as usize];
                bits.push(word, length);
                // One below zero is written as what is missing to the next power of two.
                bits.push(if difference < 0 { (difference - 1) as u32 } else { difference as u32 }, count);
                bits.push(end.0, end.1);
            }
        }
    }
    bits.push(0x7F, (8 - bits.count) % 8);
    file.extend(bits.bytes);
    file.extend([0xFF, 0xD9]);
    file
}

/// Bytes that mean nothing, other ones for each number.
fn rubbish(number: u32, count: usize) -> Vec<u8> {
    let mut state = number.wrapping_mul(0x9E37_79B9) | 1;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        (state >> 8) as u8
    };
    (0..count).map(|_| next()).collect()
}

impl Filming {
    fn new(what: Agreed, packet_bytes: usize, packets_per_ms: u32, now: Instant) -> Self {
        Self {
            what,
            packet_bytes,
            packets_per_ms,
            next: now,
            since: now,
            may_go: 0,
            packets: Vec::new(),
            made: 0,
            pictures: 0,
            torn: 0,
        }
    }

    /// Takes the next picture and cuts it into packets.
    fn take_picture(&mut self, manner: Manner) {
        let (Agreed { form, size, .. }, number) = (self.what, self.pictures);
        let picture = match form {
            // Every other one is a photograph as far as the first bytes go.
            _ if manner == Manner::Rubbish => [&[0xFF, 0xD8][..], &rubbish(number, 9000)].concat(),
            Form::Yuy2 => yuy2(size, number),
            Form::Nv12 | Form::Grey => nv12(size, number, form == Form::Grey),
            Form::Photograph => photograph(size, number),
            Form::H264 => rubbish(number, 9000),
        };
        let data_bytes = self.packet_bytes - HEADER_BYTES;
        let count = picture.len().div_ceil(data_bytes);
        let mut is_torn = false;
        for (index, data) in picture.chunks(data_bytes).enumerate() {
            self.made += 1;
            if manner == Manner::Torn && self.made.is_multiple_of(50) {
                is_torn = true;
                self.packets.push(Vec::new());
                continue;
            }
            let end = if index + 1 == count { END } else { 0 };
            let mut header = [0; HEADER_BYTES];
            (header[0], header[1]) = (HEADER_BYTES as u8, HAS_TIMES | end | number as u8 & PICTURE);
            header[2..6].copy_from_slice(&number.to_le_bytes());
            let mut packet = [&header[..], data].concat();
            if manner == Manner::Rubbish && number % 2 == 1 {
                packet = rubbish(self.made, packet.len());
            }
            self.packets.push(packet);
        }
        self.packets.reverse();
        self.pictures += 1;
        self.torn += u32::from(is_torn);
    }

    /// Lets the time go on: another picture may be due, and there is a turn on the bus for more packets.
    fn go_on(&mut self, now: Instant, manner: Manner, interval: Duration) {
        let passed = now.saturating_duration_since(self.since).as_millis() as u32;
        if passed > 0 {
            self.since = now;
            self.may_go = (self.may_go + passed.min(MAKES_UP_MS) * self.packets_per_ms).min(MAKES_UP_MS * self.packets_per_ms);
        }
        if self.packets.is_empty() && now >= self.next && manner != Manner::Silent {
            self.take_picture(manner);
            // One that was late does not take two at once.
            self.next = (self.next + interval).max(now);
        }
    }

    fn describe(&self) -> String {
        let torn = match self.torn {
            0 => String::new(),
            torn => format!(", {torn} of them torn"),
        };
        format!("off after {} pictures{torn}", self.pictures)
    }
}

/// A descriptor of the class behind an interface.
fn of_interface(kind: u8, body: &[u8]) -> Vec<u8> {
    [&[body.len() as u8 + 3, 0x24, kind], body].concat()
}

/// The interface for the pictures in one of its settings, without what stands behind it.
fn interface(number: u8, setting: u8, endpoints: u8, subclass: u8) -> Vec<u8> {
    vec![9, 4, number, setting, endpoints, CLASS_VIDEO, subclass, 0, 0]
}

/// What stands behind the interface about one form: itself, and its sizes.
fn describe_format(index: u8, (form, sizes): &Format) -> Vec<u8> {
    let sizes_count = sizes.len() as u8;
    let number_of = |name: &[u8; 4]| [&name[..], &[0, 0, 0x10, 0, 0x80, 0, 0, 0xAA, 0, 0x38, 0x9B, 0x71]].concat();
    let uncompressed = |name, bits: u8| of_interface(4, &[&[index, sizes_count], &number_of(name)[..], &[bits, 1, 0, 0, 0, 0]].concat());
    let (mut bytes, kind) = match form {
        Form::Yuy2 => (uncompressed(b"YUY2", 16), 5),
        Form::Nv12 | Form::Grey => (uncompressed(b"NV12", 12), 5),
        Form::Photograph => (of_interface(6, &[index, sizes_count, 1, 1, 0, 0, 0, 0]), 7),
        Form::H264 => (of_interface(0x10, &[&[index, sizes_count], &number_of(b"H264")[..], &[16, 1, 0, 0, 0, 0, 1]].concat()), 0x11),
    };
    for (&(width, height, a_second), number) in sizes.iter().zip(1..) {
        let intervals: Vec<u8> = a_second.iter().flat_map(|a_second| (UNITS / a_second).to_le_bytes()).collect();
        let most = u32::from(width) * u32::from(height) * 2;
        let body = [
            &[number, 0][..],
            &width.to_le_bytes(),
            &height.to_le_bytes(),
            &most.to_le_bytes(),
            &(most * 8).to_le_bytes(),
            &most.to_le_bytes(),
            &intervals[..4],
            &[a_second.len() as u8],
            &intervals,
        ];
        bytes.extend(of_interface(kind, &body.concat()));
    }
    // The colours are those of BT.601.
    bytes.extend(of_interface(0x0D, &[1, 1, 4]));
    bytes
}

/// Which version of the class it speaks, and how long the block of numbers is in it.
fn version(is_fast: bool, is_bulk: bool) -> ([u8; 2], usize) {
    match (is_bulk, is_fast) {
        (true, _) => ([0x50, 1], 48),
        (_, true) => ([0x10, 1], 34),
        _ => ([0x00, 1], 26),
    }
}

/// The most bytes of a packet in each of its settings.
fn packets(is_fast: bool) -> [u16; 2] {
    if is_fast { PACKETS_FAST } else { PACKETS }
}

impl Eye {
    fn new(interface: u8, formats: &'static [Format]) -> Self {
        Self { interface, formats, probed: Vec::new(), agreed: None, filming: None }
    }

    /// Its endpoint has the number behind that of the interface.
    fn endpoint(&self) -> u8 {
        0x80 | (self.interface + 1)
    }

    /// What stands in the configuration about it: the interface that controls it, and the one for the
    /// pictures.
    fn describe(&self, is_fast: bool, is_bulk: bool) -> Vec<u8> {
        let [low, high] = version(is_fast, is_bulk).0;
        let formats: Vec<u8> = self.formats.iter().zip(1..).flat_map(|(format, index)| describe_format(index, format)).collect();
        let (own, control) = (self.interface, self.interface - 1);
        let count = self.formats.len();
        let mut body = [
            &[8, 11, control, 2, CLASS_VIDEO, 3, 0, 0][..],
            &interface(control, 0, 0, 1),
            &of_interface(1, &[low, high, 13 + 18 + 9, 0, 0x80, 0x8D, 0x5B, 0, 1, own]),
            // The eye, and the way from there to the computer.
            &of_interface(2, &[1, 0x01, 0x02, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0]),
            &of_interface(3, &[2, 0x01, 0x01, 0, 1, 0]),
            &interface(own, 0, u8::from(is_bulk), 2),
            &of_interface(1, &[&[count as u8, 0, 0, self.endpoint(), 0, 2, 0, 0, 0, 1], &vec![0; count][..]].concat()),
            &formats,
        ]
        .concat();
        if is_bulk {
            body.extend(endpoint(self.endpoint(), BULK, 64, 0));
            return body;
        }
        for (packet, setting) in packets(is_fast).into_iter().zip(1..) {
            body.extend(interface(own, setting, 1, 2));
            // Three packets of 1,024 bytes at each turn are written as two more than one.
            let packet = if packet > 1024 { 1024 | (packet / 1024 - 1) << 11 } else { packet };
            // It has its own clock. Its turn comes as often as the bus has any.
            body.extend(endpoint(self.endpoint(), 0x05, packet, 1));
        }
        body
    }

    /// Fills in what it makes of the block of numbers that it is told.
    fn consider(&self, data: &[u8], is_fast: bool, is_bulk: bool) -> Vec<u8> {
        let mut block = data.to_vec();
        // What it does not have it does not send: then it is the first.
        let has = |format: u8, frame: u8| {
            let sizes = self.formats.get(usize::from(format).wrapping_sub(1)).map_or(0, |(_, sizes)| sizes.len());
            (1..=sizes).contains(&usize::from(frame))
        };
        if !has(block[2], block[3]) {
            (block[2], block[3]) = (1, 1);
        }
        let (form, sizes) = &self.formats[usize::from(block[2]) - 1];
        let (width, height, a_second) = sizes[usize::from(block[3]) - 1];
        let intervals = a_second.iter().map(|a_second| UNITS / a_second);
        let wished = u32::from_le_bytes([block[4], block[5], block[6], block[7]]);
        let interval = intervals.min_by_key(|interval| interval.abs_diff(wished)).unwrap_or(UNITS);
        block[4..8].copy_from_slice(&interval.to_le_bytes());
        let most = u32::from(width) * u32::from(height) * 2;
        block[18..22].copy_from_slice(&most.to_le_bytes());
        // A photograph is small enough for the smaller packets.
        let [small, large] = packets(is_fast);
        let packet = match form {
            _ if is_bulk => PIECE,
            Form::Photograph => small.into(),
            _ => large.into(),
        };
        block[22..26].copy_from_slice(&packet.to_le_bytes());
        block
    }

    /// Goes by what it was told last.
    fn agree(&mut self) -> String {
        let block = &self.probed;
        let (form, sizes) = &self.formats[usize::from(block[2]) - 1];
        let (width, height, _) = sizes[usize::from(block[3]) - 1];
        let a_second = UNITS / u32::from_le_bytes([block[4], block[5], block[6], block[7]]);
        self.agreed = Some(Agreed { form: *form, size: (width.into(), height.into()), a_second });
        format!("is to send {}, {width} x {height}, {a_second} a second", form.name())
    }

    fn switch_on(&mut self, packet_bytes: usize, packets_per_ms: u32, now: Instant) -> Option<String> {
        self.filming = Some(Filming::new(self.agreed?, packet_bytes, packets_per_ms, now));
        Some("on".into())
    }

    fn switch_off(&mut self) -> Option<String> {
        self.filming.take().map(|filming| filming.describe())
    }

    /// Lets the time go on.
    fn go_on(&mut self, now: Instant, manner: Manner, interval: Option<Duration>) {
        if let Some(filming) = &mut self.filming {
            let interval = interval.unwrap_or(Duration::from_secs(1) / filming.what.a_second);
            filming.go_on(now, manner, interval);
        }
    }
}

impl Camera {
    pub fn new() -> Self {
        Self::with(&[]).expect("without a word it can be plugged in")
    }

    fn with(words: &[&str]) -> Result<Self> {
        let descriptors = Descriptors {
            device: device(PRODUCT, 1),
            configurations: Vec::new(),
            product: "Lab Camera",
            texts: Vec::new(),
            report: None,
        };
        let mut camera = Self {
            descriptors,
            eyes: vec![Eye::new(PICTURES, USUAL)],
            manner: Manner::Good,
            is_fast: false,
            is_bulk: false,
            interval: None,
            said: Vec::new(),
        };
        for word in words {
            match *word {
                "fast" => (camera.is_fast, camera.eyes[0].formats) = (true, FAST),
                "bulk" => camera.is_bulk = true,
                "slow" => (camera.interval, camera.eyes[0].formats) = (Some(Duration::from_secs(2)), &USUAL[..1]),
                "torn" => camera.manner = Manner::Torn,
                "rubbish" => camera.manner = Manner::Rubbish,
                "silent" => camera.manner = Manner::Silent,
                "refuses" => camera.manner = Manner::Refuses,
                "h264" => camera.eyes[0].formats = H264,
                "two" => camera.eyes.push(Eye::new(PICTURES_IN_THE_DARK, IN_THE_DARK)),
                _ => return Err(format!("{NAME} cannot be plugged in as: {}", words.join(" ")).into()),
            }
        }
        let body: Vec<u8> = camera.eyes.iter().flat_map(|eye| eye.describe(camera.is_fast, camera.is_bulk)).collect();
        camera.descriptors.configurations = vec![configuration(1, 2 * camera.eyes.len() as u8, &body)];
        Ok(camera)
    }

    fn eye_of(&mut self, endpoint: u8) -> Option<&mut Eye> {
        self.eyes.iter_mut().find(|eye| eye.endpoint() == endpoint)
    }
}

impl Device for Camera {
    fn descriptors(&self) -> &Descriptors {
        &self.descriptors
    }

    fn is_fast(&self) -> bool {
        self.is_fast
    }

    fn plug(&mut self, words: &[String]) -> Result<()> {
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        self.reset();
        *self = Self { said: std::mem::take(&mut self.said), ..Self::with(&words)? };
        Ok(())
    }

    fn reset(&mut self) {
        for eye in &mut self.eyes {
            self.said.extend(eye.switch_off());
            eye.agreed = None;
        }
    }

    fn control(&mut self, setup: Setup, data: &[u8], said: &mut Vec<String>) -> Answer {
        let (is_fast, is_bulk) = (self.is_fast, self.is_bulk);
        let length = version(is_fast, is_bulk).1;
        let refuses = self.manner == Manner::Refuses || usize::from(setup.length) != length;
        let Some(eye) = self.eyes.iter_mut().find(|eye| setup.index == eye.interface.into() && !refuses) else {
            return Answer::Stall;
        };
        match (setup.what(), setup.value) {
            (SET_CUR, PROBE | COMMIT) if data.len() == length => {
                eye.probed = eye.consider(data, is_fast, is_bulk);
                if setup.value == COMMIT {
                    said.push(eye.agree());
                }
                Answer::DONE
            }
            (GET_CUR, PROBE | COMMIT) if eye.probed.len() == length => Answer::Data(eye.probed.clone()),
            _ => Answer::Stall,
        }
    }

    fn choose(&mut self, interface: u8, setting: u8) {
        let (packets, per_ms) = (packets(self.is_fast), if self.is_fast { 8 } else { 1 });
        if let Some(eye) = self.eyes.iter_mut().find(|eye| eye.interface == interface) {
            self.said.extend(eye.switch_off());
            if let Some(&packet) = usize::from(setting).checked_sub(1).and_then(|place| packets.get(place)) {
                self.said.extend(eye.switch_on(packet.into(), per_ms, Instant::now()));
            }
        }
    }

    fn endpoint_begins_anew(&mut self, endpoint: u8) {
        let off = self.eye_of(endpoint).and_then(Eye::switch_off);
        self.said.extend(off);
    }

    fn give(&mut self, endpoint: u8, most: usize) -> Answer {
        let (now, manner, interval) = (Instant::now(), self.manner, self.interval);
        if !self.is_bulk {
            return Answer::Stall;
        }
        let Some(eye) = self.eye_of(endpoint) else { return Answer::Stall };
        let on = if eye.filming.is_none() { eye.switch_on(PIECE as usize, 0, now) } else { None };
        eye.go_on(now, manner, interval);
        let piece = eye.filming.as_mut().and_then(|filming| {
            // There is nothing to be lost on the way here: a piece that is missing was not sent.
            let mut piece = std::iter::from_fn(|| filming.packets.pop()).find(|piece| !piece.is_empty())?;
            // What there is no room for comes the next time.
            let rest = piece.split_off(piece.len().min(most));
            if !rest.is_empty() {
                filming.packets.push(rest);
            }
            Some(piece)
        });
        self.said.extend(on);
        piece.map_or(Answer::Nothing, Answer::Data)
    }

    fn speak(&mut self, endpoint: u8) -> Option<Vec<u8>> {
        let filming = self.eye_of(endpoint)?.filming.as_mut().filter(|filming| filming.may_go > 0)?;
        let packet = filming.packets.pop()?;
        filming.may_go -= 1;
        Some(packet)
    }

    fn loses_packets(&self) -> bool {
        self.manner == Manner::Torn
    }

    fn go_on(&mut self, now: Instant, said: &mut Vec<String>) {
        said.append(&mut self.said);
        if !self.is_bulk {
            self.eyes.iter_mut().for_each(|eye| eye.go_on(now, self.manner, self.interval));
        }
    }

    fn order(&mut self, words: &[String]) -> Result<()> {
        Err(format!("{NAME} does not know what to do with: {}", words.join(" ")).into())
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
    use duffos_kcore::usb::{Setup as KernelSetup, Speed};
    use duffos_uvc::{Assembler, Camera as Seen, Form as SeenForm, Pieces, Way, Wire, agree, draw, read};

    use super::*;

    const EYE: u8 = 0x82;

    fn plugged(words: &str) -> Camera {
        let mut camera = Camera::new();
        let words: Vec<String> = words.split_whitespace().map(String::from).collect();
        camera.plug(&words).unwrap();
        camera
    }

    /// The control endpoint, from the side of the program.
    impl Wire for Camera {
        fn ask(&mut self, question: KernelSetup, answer: &mut [u8]) -> Option<usize> {
            match self.control(taken_over(question), &[], &mut Vec::new()) {
                Answer::Data(data) => {
                    answer[..data.len()].copy_from_slice(&data);
                    Some(data.len())
                }
                _ => None,
            }
        }

        fn tell(&mut self, request: KernelSetup, data: &[u8]) -> bool {
            self.control(taken_over(request), data, &mut Vec::new()) == Answer::DONE
        }
    }

    fn taken_over(setup: KernelSetup) -> Setup {
        let KernelSetup { request_type, request, value, index, length } = setup;
        Setup { request_type, request, value, index, length }
    }

    fn seen_by(camera: &Camera, interface: u8) -> Seen {
        let configuration = &camera.descriptors.configurations[0];
        assert_eq!(usize::from(u16::from_le_bytes([configuration[2], configuration[3]])), configuration.len());
        read(configuration, interface, if camera.is_fast { Speed::High } else { Speed::Full }).expect("it is a camera")
    }

    fn seen(camera: &Camera) -> Seen {
        seen_by(camera, PICTURES)
    }

    /// Lets it film until so many pictures were put together, and returns the last one.
    fn film(camera: &mut Camera, eye: u8, assembler: &mut Assembler, mut pieces: Option<Pieces>, pictures: usize) -> Vec<u8> {
        let mut now = Instant::now();
        let mut count = 0;
        while count < pictures {
            now += Duration::from_millis(1);
            let is_new = match &mut pieces {
                None => {
                    camera.go_on(now, &mut Vec::new());
                    std::iter::from_fn(|| camera.speak(eye)).filter(|packet| assembler.packet(packet)).count() > 0
                }
                Some(pieces) => {
                    let asked = pieces.to_read(5000);
                    match camera.give(eye, asked) {
                        Answer::Data(piece) => assembler.piece(&piece, pieces.have_come(asked, piece.len(), true)),
                        _ => false,
                    }
                }
            };
            count += usize::from(is_new);
        }
        assembler.picture().to_vec()
    }

    /// The program reads what it says, agrees with it, and sees the bars and the count in every size.
    #[test]
    fn the_program_understands_it() {
        for (words, sizes, usual) in [
            ("", &[(640, 480), (320, 240), (176, 144), (160, 120)][..], (320, 240)),
            ("bulk", &[(640, 480), (320, 240), (176, 144), (160, 120)], (320, 240)),
            ("fast", &[(640, 480)], (640, 480)),
        ] {
            let mut camera = plugged(words);
            let seen = seen(&camera);
            assert_eq!((&seen.sizes()[..], seen.usual_size()), (sizes, Some(usual)), "{words}");
            for &size in sizes {
                let mode = seen.best(size).unwrap();
                let agreed = agree(&seen, mode, &mut camera).unwrap();
                assert_eq!((agreed.mode.size, agreed.mode.form), (size, mode.form));
                let pieces = match &agreed.way {
                    Way::Packets(setting) => {
                        camera.choose(PICTURES, setting.number);
                        assert_eq!(usize::from(setting.packet_bytes), camera.eyes[0].filming.as_ref().unwrap().packet_bytes);
                        None
                    }
                    Way::Bulk(pieces) => Some(pieces.clone()),
                };
                let mut assembler = Assembler::new(&agreed);
                let bytes = film(&mut camera, EYE, &mut assembler, pieces, 6);
                assert_eq!(assembler.counts(), (6, 0));
                let picture = draw(agreed.mode.form, size, &bytes, Vec::new()).unwrap();
                assert_eq!((picture.width, picture.height), size);
                let near = |x: u32, y: u32, wanted: [u8; 3]| {
                    let [_, red, green, blue] = picture.pixels[(y * size.0 + x) as usize].to_be_bytes();
                    let far = [red, green, blue].into_iter().zip(wanted).map(|(one, other)| one.abs_diff(other)).max();
                    assert!(far <= Some(4), "{words} {size:?}, {:?} at {x}, {y}: {red} {green} {blue} for {wanted:?}", mode.form);
                };
                for (column, bar) in (0..8).zip(BARS) {
                    let x = size.0 * (2 * column + 1) / 16;
                    near(x, 1, bar);
                    near(x, size.1 / 2, bar);
                    // The sixth picture has the number five.
                    near(x, size.1 - 2, if column == 5 || column == 7 { ONE } else { ZERO });
                }
                camera.choose(PICTURES, 0);
                camera.endpoint_begins_anew(EYE);
                assert_eq!(camera.said.pop().as_deref(), Some("off after 6 pictures"));
            }
        }
    }

    /// One with two eyes is two cameras, and each films for itself.
    #[test]
    fn the_second_eye_sees_no_colours() {
        let mut camera = plugged("two");
        for (interface, eye, size) in [(PICTURES, EYE, (320, 240)), (PICTURES_IN_THE_DARK, 0x84, (176, 144))] {
            let seen = seen_by(&camera, interface);
            assert_eq!(seen.usual_size(), Some(size));
            let agreed = agree(&seen, seen.best(size).unwrap(), &mut camera).unwrap();
            let Way::Packets(setting) = agreed.way else { panic!("over packets") };
            assert_eq!(setting.endpoint, eye);
            camera.choose(interface, setting.number);
            let bytes = film(&mut camera, eye, &mut Assembler::new(&agreed), None, 2);
            let picture = draw(agreed.mode.form, size, &bytes, Vec::new()).unwrap();
            let [_, red, green, blue] = picture.pixels[size.0 as usize * 5 / 16].to_be_bytes();
            assert_eq!((red == green, green == blue), (eye != EYE, eye != EYE), "{red} {green} {blue}");
        }
        assert_eq!(camera.eyes.iter().filter(|eye| eye.filming.is_some()).count(), 2);
        camera.reset();
        assert_eq!(camera.said.iter().filter(|said| said.starts_with("off after ")).count(), 2);
    }

    #[test]
    fn those_that_make_trouble() {
        let modes = |words: &str| seen(&plugged(words)).modes.iter().map(|mode| mode.form).collect::<Vec<_>>();
        assert_eq!(modes("h264"), []);
        assert_eq!(seen(&plugged("h264")).others, ["H264"]);
        assert_eq!(modes("slow"), [SeenForm::Yuy2; 2]);
        let mut refuses = plugged("refuses");
        let its = seen(&refuses);
        assert!(agree(&its, &its.modes[0], &mut refuses).is_err());

        for (words, whole) in [("torn", true), ("rubbish", false), ("silent", false)] {
            let mut camera = plugged(words);
            let its = seen(&camera);
            let agreed = agree(&its, &its.modes[0], &mut camera).unwrap();
            let mut assembler = Assembler::new(&agreed);
            camera.choose(PICTURES, 2);
            let mut now = Instant::now();
            for _ in 0..5000 {
                now += Duration::from_millis(1);
                camera.go_on(now, &mut Vec::new());
                while let Some(packet) = camera.speak(EYE) {
                    if packet.is_empty() {
                        assembler.lost();
                    } else {
                        assembler.packet(&packet);
                    }
                }
            }
            let (good, bad) = assembler.counts();
            camera.choose(PICTURES, 0);
            let end = camera.said.pop().unwrap();
            match words {
                "torn" => {
                    assert!(good > 5 && bad > 5, "{good} and {bad}");
                    assert_eq!(end, format!("off after {} pictures, {bad} of them torn", good + bad));
                }
                _ => assert_eq!((good > 0, bad > 5), (whole, words == "rubbish"), "{words}: {good} and {bad}"),
            }
        }
        assert!(Camera::with(&["asleep"]).is_err());
    }

    /// QEMU has a place for so many packets, and no picture comes twice because it was late.
    #[test]
    fn it_does_not_make_up_for_much() {
        let mut camera = plugged("");
        let its = seen(&camera);
        agree(&its, its.best((160, 120)).unwrap(), &mut camera).unwrap();
        camera.choose(PICTURES, 2);
        let mut now = Instant::now();
        camera.go_on(now, &mut Vec::new());
        assert_eq!(std::iter::from_fn(|| camera.speak(EYE)).count(), 0);
        now += Duration::from_secs(3);
        let mut come = 0;
        for _ in 0..10 {
            camera.go_on(now, &mut Vec::new());
            come += std::iter::from_fn(|| camera.speak(EYE)).count();
        }
        // One picture of 38 packets, and the beginning of the next.
        assert_eq!(come, MAKES_UP_MS as usize);
    }
}
