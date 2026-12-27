//! What a camera says about itself.
//!
//! The pictures come over an interface of the video class with the subclass 2. Behind it stands
//! first which endpoint they come from, and then one descriptor for each form of a picture,
//! followed by one for each size that it has in that form. The settings of the interface differ
//! in how much of the bus they keep for it; the first keeps none, and the camera is off.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_kcore::usb::configuration::{self, Descriptor};
use duffos_kcore::usb::{Speed, TransferType, class};
use duffos_kcore::xhci::isochronous_interval;

use crate::{MOST_PIXELS, MOST_SIDE, Size};

/// The parts of the class: the interface that controls the camera, and the one for the pictures.
const CONTROL: u8 = 1;
const STREAMING: u8 = 2;
/// A descriptor of the class behind an interface.
const OF_INTERFACE: u8 = 0x24;
/// Behind the interface that controls: the version of the class.
const CONTROL_HEADER: u8 = 0x01;
/// Behind the one for the pictures.
const INPUT_HEADER: u8 = 0x01;
const FORMAT_UNCOMPRESSED: u8 = 0x04;
const FRAME_UNCOMPRESSED: u8 = 0x05;
const FORMAT_MJPEG: u8 = 0x06;
const FRAME_MJPEG: u8 = 0x07;
const FORMAT_MPEG2_TS: u8 = 0x0A;
const FORMAT_DV: u8 = 0x0C;
const FORMAT_FRAME_BASED: u8 = 0x10;
const FORMAT_STREAM_BASED: u8 = 0x12;
const FORMAT_H264: u8 = 0x13;
const FORMAT_H264_SIMULCAST: u8 = 0x15;
const FORMAT_VP8: u8 = 0x16;
const FORMAT_VP8_SIMULCAST: u8 = 0x18;

/// What the number of an uncompressed form ends with, behind the four letters it is called by.
const NUMBER_ENDS: [u8; 12] = [0, 0, 0x10, 0, 0x80, 0, 0, 0xAA, 0, 0x38, 0x9B, 0x71];

/// The version that a camera has that does not say which.
const VERSION_1_0: u16 = 0x0100;

/// Units of time in a second: an interval is a number of 100 nanoseconds.
const UNITS: u32 = 10_000_000;
/// The interval if a camera names none that can be: thirty pictures a second.
const USUAL_INTERVAL: u32 = UNITS / 30;
/// So many pictures a second are enough for everything that moves in front of a desk.
const ENOUGH_A_SECOND: u32 = 30;
/// Fewer than that, and one sees the pictures one by one.
const LEAST_A_SECOND: u32 = 10;
/// The size that is taken if nobody has chosen one is not larger than this.
const USUAL_PIXELS: u32 = 640 * 480;

/// How many pictures a second that is, rounded: one at least.
pub fn per_second(interval: u32) -> u32 {
    let interval = interval.max(1);
    (UNITS.saturating_add(interval / 2) / interval).max(1)
}

/// A form in which a picture comes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// Two pixels in four bytes: a brightness for each, and a colour for both.
    Yuy2,
    /// The brightness of all pixels, and behind that a colour for every four.
    Nv12,
    /// A photograph.
    Mjpeg,
}

impl Form {
    /// As the makers of cameras call it.
    pub const fn name(self) -> &'static str {
        match self {
            Form::Yuy2 => "YUY2",
            Form::Nv12 => "NV12",
            Form::Mjpeg => "MJPEG",
        }
    }

    /// How many bytes a picture of this size has. `None` for one that is as long as it
    /// turns out.
    pub const fn bytes(self, (width, height): Size) -> Option<usize> {
        let pixels = width as usize * height as usize;
        match self {
            Form::Yuy2 => Some(pixels * 2),
            Form::Nv12 => Some(pixels + pixels / 2),
            Form::Mjpeg => None,
        }
    }

    /// Whether there can be a picture of this size in it: two pixels have a colour together.
    const fn has(self, (width, height): Size) -> bool {
        match self {
            Form::Yuy2 => width.is_multiple_of(2),
            Form::Nv12 => width.is_multiple_of(2) && height.is_multiple_of(2),
            Form::Mjpeg => true,
        }
    }

    /// Those that are drawn quickly first.
    const fn cost(self) -> u8 {
        match self {
            Form::Yuy2 | Form::Nv12 => 0,
            Form::Mjpeg => 1,
        }
    }
}

/// The times from one picture to the next that a camera offers, in 100 nanoseconds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Intervals {
    /// These and no others. There is one at least, and none is zero.
    Each(Vec<u32>),
    /// Everything from one to another, in steps. Zero is no step at all: every one in between.
    Between { least: u32, most: u32, step: u32 },
}

impl Intervals {
    /// Reads what stands behind the size of a picture. `usual` is the interval that the camera
    /// likes best.
    fn read(count: u8, bytes: &[u8], usual: u32) -> Self {
        let mut numbers = bytes.as_chunks::<4>().0.iter().map(|&number| u32::from_le_bytes(number));
        if count == 0
            && let (Some(least @ 1..), Some(most), Some(step)) = (numbers.next(), numbers.next(), numbers.next())
        {
            return Intervals::Between { least, most: most.max(least), step };
        }
        let mut each: Vec<u32> = numbers.take(count.into()).filter(|&interval| interval != 0).collect();
        if each.is_empty() {
            each.push(if usual == 0 { USUAL_INTERVAL } else { usual });
        }
        Intervals::Each(each)
    }

    /// The shortest one that is not shorter than `wished`, or the longest if all are.
    pub fn at_least(&self, wished: u32) -> u32 {
        match self {
            Intervals::Each(each) => {
                let enough = each.iter().copied().filter(|&interval| interval >= wished).min();
                enough.or(each.iter().copied().max()).unwrap_or(USUAL_INTERVAL)
            }
            &Intervals::Between { least, most, step } => {
                let wished = wished.clamp(least, most);
                match step {
                    0 => wished,
                    // The next step up from there, if there still is one.
                    step => {
                        let steps = (wished - least).div_ceil(step).min((most - least) / step);
                        least + steps * step
                    }
                }
            }
        }
    }
}

/// One of the pictures that a camera can send: a form and a size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mode {
    /// The numbers of the form and of the size, which the camera is told.
    pub format: u8,
    pub frame: u8,
    pub form: Form,
    pub size: Size,
    /// The most bytes a picture has, as the camera says.
    pub most_bytes: u32,
    pub intervals: Intervals,
}

impl Mode {
    /// The interval that is asked for: thirty pictures a second, or as many as there are.
    pub fn interval(&self) -> u32 {
        // The usual ones are written as 333333 and 333334, and thirty is meant by both.
        self.intervals.at_least(USUAL_INTERVAL - USUAL_INTERVAL / 100)
    }

    /// How many pictures a second come with that.
    pub fn per_second(&self) -> u32 {
        per_second(self.interval())
    }

    /// How much one likes it, among those of one size: that much moves is more than that it
    /// is drawn quickly.
    fn rank(&self) -> (u32, u8, u8, u8) {
        (ENOUGH_A_SECOND.saturating_sub(self.per_second()), self.form.cost(), self.format, self.frame)
    }

    fn pixels(&self) -> u32 {
        self.size.0 * self.size.1
    }
}

/// A setting of the interface, in which the camera is on and part of the bus is kept for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Setting {
    pub number: u8,
    /// The address of the endpoint, the most bytes of a packet, and how many packets there are
    /// in a second.
    pub endpoint: u8,
    pub packet_bytes: u16,
    pub packets_per_second: u32,
}

/// A bulk endpoint that the pictures come over: its address, and the most bytes of a packet of the
/// bus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bulk {
    pub endpoint: u8,
    pub packet_bytes: u16,
}

/// A camera: an interface that pictures come over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Camera {
    pub interface: u8,
    /// The version of the class, as in 0x0110.
    pub version: u16,
    /// What it can send of what can be drawn here.
    pub modes: Vec<Mode>,
    /// What it can send besides, by name: H264.
    pub others: Vec<String>,
    /// The settings, the one with the smallest packets first. None if it has a bulk endpoint.
    pub settings: Vec<Setting>,
    /// The bulk endpoint, if the pictures come over one.
    pub bulk: Option<Bulk>,
}

/// Two bytes of a descriptor as a number, and four. Zero if it is not as long as that.
fn word(bytes: &[u8], at: usize) -> u16 {
    bytes.get(at..).and_then(|rest| rest.first_chunk()).map_or(0, |&number| u16::from_le_bytes(number))
}

fn long(bytes: &[u8], at: usize) -> u32 {
    bytes.get(at..).and_then(|rest| rest.first_chunk()).map_or(0, |&number| u32::from_le_bytes(number))
}

/// The version of the class that the control interface before this one speaks of. A device with two
/// cameras has them one behind the other, each with such an interface in front.
fn version_before(configuration: &[u8], interface: u8) -> u16 {
    configuration::settings(configuration)
        .take_while(|setting| setting.header.number != interface)
        .filter(|setting| (setting.header.code.class, setting.header.code.subclass) == (class::VIDEO, CONTROL))
        .filter_map(|setting| {
            configuration::descriptors(setting.bytes)
                .find(|descriptor| matches!(descriptor.bytes, [_, OF_INTERFACE, CONTROL_HEADER, _, _, ..]))
                .map(|header| word(header.bytes, 3))
        })
        .last()
        .unwrap_or(VERSION_1_0)
}

/// The form that a descriptor speaks of, or the name of one that is not drawn here. `None` if the
/// descriptor is of something else.
fn form_of(descriptor: &Descriptor<'_>) -> Option<Result<Form, String>> {
    let known = |name: &str| Some(Err(String::from(name)));
    match *descriptor.bytes.get(2)? {
        FORMAT_UNCOMPRESSED | FORMAT_FRAME_BASED => {
            let number = descriptor.bytes.get(5..21)?;
            let (name, ends) = number.split_first_chunk::<4>()?;
            let is_uncompressed = descriptor.bytes[2] == FORMAT_UNCOMPRESSED && ends == NUMBER_ENDS;
            match name {
                b"YUY2" if is_uncompressed => Some(Ok(Form::Yuy2)),
                b"NV12" if is_uncompressed => Some(Ok(Form::Nv12)),
                name if name.iter().all(u8::is_ascii_graphic) => Some(Err(name.iter().map(|&byte| byte as char).collect())),
                _ => known("?"),
            }
        }
        FORMAT_MJPEG => Some(Ok(Form::Mjpeg)),
        FORMAT_MPEG2_TS => known("MPEG-2"),
        FORMAT_DV => known("DV"),
        FORMAT_STREAM_BASED => known("?"),
        FORMAT_H264 | FORMAT_H264_SIMULCAST => known("H264"),
        FORMAT_VP8 | FORMAT_VP8_SIMULCAST => known("VP8"),
        _ => None,
    }
}

/// Reads one size of a form.
fn mode_of(bytes: &[u8], format: u8, form: Form) -> Option<Mode> {
    let expected = if form == Form::Mjpeg { FRAME_MJPEG } else { FRAME_UNCOMPRESSED };
    // As far as the number of intervals.
    if bytes.len() < 26 || bytes[2] != expected {
        return None;
    }
    let size = (u32::from(word(bytes, 5)), u32::from(word(bytes, 7)));
    let is_possible = size.0.max(size.1) <= MOST_SIDE && (1..=MOST_PIXELS).contains(&(size.0 * size.1));
    (is_possible && form.has(size)).then(|| Mode {
        format,
        frame: bytes[3],
        form,
        size,
        most_bytes: long(bytes, 17),
        intervals: Intervals::read(bytes[25], &bytes[26..], long(bytes, 21)),
    })
}

/// Reads what a camera says about the interface with this number. `None` if no pictures come over
/// that.
pub fn read(configuration: &[u8], interface: u8, speed: Speed) -> Option<Camera> {
    let settings = || configuration::settings(configuration).filter(|setting| setting.header.number == interface);
    let first = settings().find(|setting| (setting.header.code.class, setting.header.code.subclass) == (class::VIDEO, STREAMING))?;
    let mut camera = Camera {
        interface,
        version: version_before(configuration, interface),
        modes: Vec::new(),
        others: Vec::new(),
        settings: Vec::new(),
        bulk: None,
    };

    let mut endpoint = None;
    // The form that the sizes belong to which come next.
    let mut current = None;
    for descriptor in configuration::descriptors(first.bytes).filter(|descriptor| descriptor.kind == OF_INTERFACE) {
        let bytes = descriptor.bytes;
        if endpoint.is_none() && bytes.len() > 6 && bytes[2] == INPUT_HEADER {
            endpoint = Some(bytes[6]);
        }
        match form_of(&descriptor) {
            Some(Ok(form)) => current = Some((bytes.get(3).copied().unwrap_or(0), form)),
            Some(Err(name)) => {
                current = None;
                if !camera.others.contains(&name) {
                    camera.others.push(name);
                }
            }
            None => {
                let mode = current.and_then(|(format, form)| mode_of(bytes, format, form));
                // Of two with the same numbers the camera could not be told which.
                if let Some(mode) = mode
                    && !camera.modes.iter().any(|known| (known.format, known.frame) == (mode.format, mode.frame))
                {
                    camera.modes.push(mode);
                }
            }
        }
    }

    // One that only takes pictures, such as a screen, has no such header.
    let endpoint = endpoint.filter(|address| address & 0x80 != 0)?;
    for setting in settings() {
        for its_own in setting.endpoints().filter(|its_own| its_own.address == endpoint) {
            match its_own.transfer_type() {
                TransferType::Bulk if setting.header.setting == 0 && its_own.packet_size() != 0 => {
                    camera.bulk = Some(Bulk { endpoint, packet_bytes: its_own.packet_size() });
                }
                TransferType::Isochronous if its_own.period_bytes(speed) != 0 => camera.settings.push(Setting {
                    number: setting.header.setting,
                    endpoint,
                    packet_bytes: its_own.period_bytes(speed),
                    // The interval is a power of two of the 125 microseconds that a turn takes.
                    packets_per_second: (8000 >> isochronous_interval(speed, its_own.interval).min(12)).max(1),
                }),
                _ => {}
            }
        }
    }
    camera.settings.sort_by_key(|setting| (setting.packet_bytes, setting.number));
    if !camera.settings.is_empty() {
        camera.bulk = None;
    }
    Some(camera)
}

impl Camera {
    /// The sizes that it has, each once, the largest first.
    pub fn sizes(&self) -> Vec<Size> {
        let mut sizes: Vec<Size> = self.modes.iter().map(|mode| mode.size).collect();
        sizes.sort_by_key(|&(width, height)| (core::cmp::Reverse(width * height), width));
        sizes.dedup();
        sizes
    }

    /// The best that it has in a size.
    pub fn best(&self, size: Size) -> Option<&Mode> {
        self.modes.iter().filter(|mode| mode.size == size).min_by_key(|mode| mode.rank())
    }

    /// The size that is taken if nobody has chosen one: large enough for a window, and one in which
    /// the picture moves.
    pub fn usual_size(&self) -> Option<Size> {
        let sizes = self.sizes();
        let moves = |size: &&Size| self.best(**size).is_some_and(|mode| mode.per_second() >= LEAST_A_SECOND);
        let small = || sizes.iter().filter(|size| size.0 * size.1 <= USUAL_PIXELS);
        small().find(moves).or(small().next()).or(sizes.last()).copied()
    }

    /// What is tried one after the other if this size is wished for: first everything in it, the
    /// best first, and then what is smaller. The bus may have no room for what the camera would
    /// like to send.
    pub fn to_try(&self, size: Size) -> Vec<&Mode> {
        let pixels = size.0 * size.1;
        let mut modes: Vec<&Mode> = self.modes.iter().filter(|mode| mode.size == size || mode.pixels() < pixels).collect();
        modes.sort_by_key(|mode| (mode.size != size, core::cmp::Reverse(mode.pixels()), mode.size.0, mode.rank()));
        modes
    }
}
