//! Sound over USB: what a loudspeaker, a headset or a microphone says about itself, and
//! how it is told what to do. Both versions of the class, 1.0 and 2.0.
//!
//! Such a device has one interface that it is controlled by, and one more for each stream
//! of sound. Behind the first stand descriptors of its units, each with a number, and with
//! the numbers of those that the sound comes from: a terminal at each end, and between
//! them what makes the sound louder, mixes it or chooses. An interface for a stream has
//! several settings: the first is silent, and each of the others is one form of the sound.
//!
//! [`read`] finds the ways of the sound through that ([`Path`]). [`Speaker`] is one of
//! them that can be played on: it has asked the device what it left open, and knows what
//! to tell it. Who carries the requests is a [`Wire`], so that all of this can be tried
//! without a device.
//!
//! Version 2 differs in little that matters here: the rate belongs to a clock with a
//! number of its own, and not to the endpoint, and is asked for instead of being written in
//! the descriptors. Version 3 is not known here. A device of version 3 has another
//! configuration of version 1 or 2 for whoever does not know it.
//!
//! **A device is a stranger.** What it says about itself can be wrong or made to do harm.
//! Its descriptors are only read as far as they go, a way through its units goes through
//! each of them once, and what it answers to a question is taken for what it is: a number
//! that has to make sense, or is not used.

use alloc::vec;
use alloc::vec::Vec;

use duffos_kcore::usb::configuration::{self, Descriptor, Group, Setting as Described};
use duffos_kcore::usb::{Endpoint, Setup, Speed, TransferType, class};
use duffos_kcore::xhci::isochronous_interval;

use crate::codec::Place;
use crate::convert::{Layout, Sample};
use crate::level;
use crate::mix::Gain;
use crate::resample::{LEAST_RATE, MOST_RATE};

/// The parts of the class: the interface that controls, and one for a stream.
const CONTROL: u8 = 1;
const STREAMING: u8 = 2;
/// The protocol of the interfaces of versions 2 and 3. Version 1 has none, which is zero;
/// that of QEMU says 4 all the same.
const PROTOCOL_2: u8 = 0x20;
const PROTOCOL_3: u8 = 0x30;
/// The descriptors of the class, behind an interface and behind an endpoint.
const OF_INTERFACE: u8 = 0x24;
const OF_ENDPOINT: u8 = 0x25;
/// What a terminal is at which the sound goes over the cable to or from the computer.
const OVER_USB: u16 = 0x0101;
/// The only form of a stream that is used: every sample as it is.
const FORMAT_TYPE_I: u8 = 1;
const PCM: u16 = 1;

/// The requests of version 1. A question has the highest bit set.
const SET_CUR: u8 = 0x01;
const GET_MIN: u8 = 0x82;
const GET_MAX: u8 = 0x83;
const GET_RES: u8 = 0x84;
/// Those of version 2; which way they go says whether they ask or tell. Telling is the same
/// number in both.
const CUR: u8 = 0x01;
const RANGE: u8 = 0x02;

/// What of a unit is meant, in the upper half of the value of a request.
const MUTE: u16 = 0x0100;
const VOLUME: u16 = 0x0200;
const CLOCK_RATE: u16 = 0x0100;
const CLOCK_CHOICE: u16 = 0x0100;
const UNIT_CHOICE: u16 = 0x0100;
const ENDPOINT_RATE: u16 = 0x0100;

/// The most spans of rates or of volumes that a device is asked for.
const MOST_SPANS: usize = 64;
/// The most streams of a device that are looked at, there and back together. A headset has two,
/// and a box for musicians a few. One could say that it has 255.
const MOST_PATHS: usize = 16;
/// A stream has at least so many packets in a second. With fewer the sound would come in
/// pieces that are longer than what is mixed ahead.
const LEAST_PACKETS: u32 = 125;

/// The version of the class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Version {
    One,
    Two,
}

impl Version {
    /// As the specifications are called.
    pub const fn name(self) -> &'static str {
        match self {
            Self::One => "1.0",
            Self::Two => "2.0",
        }
    }
}

/// Whose clock a stream goes by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sync {
    /// That of the device, which says how fast it is if it has an endpoint for that.
    Device,
    /// The device follows what it gets.
    Adaptive,
    /// That of the bus.
    Bus,
}

/// Something in a device that makes sound louder and quieter, or silent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unit {
    pub id: u8,
    /// A bit for each channel that can be told: the lowest for all of them together. If
    /// that is set, no other is.
    pub channels: u16,
}

impl Unit {
    fn new(id: u8, channels: u16) -> Option<Self> {
        let channels = if channels & 1 != 0 { 1 } else { channels };
        (channels != 0).then_some(Self { id, channels })
    }

    fn channels(self) -> impl Iterator<Item = u16> {
        (0..u16::BITS as u16).filter(move |channel| self.channels & 1 << channel != 0)
    }
}

/// Rates from one to another, each so much more than the one before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Span {
    least: u32,
    most: u32,
    /// Zero if every rate in between is one of them.
    step: u32,
}

/// The rates that a device can play at.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Rates(Vec<Span>);

impl Rates {
    /// The rates in the order in which they are liked. The first needs no change of the
    /// sound; the others that are higher lose nothing of it.
    const LIKED: [u32; 13] =
        [48_000, 44_100, 96_000, 88_200, 192_000, 176_400, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025, 8_000];

    /// These and no others.
    pub fn of(rates: &[u32]) -> Self {
        Self(rates.iter().map(|&rate| Span { least: rate, most: rate, step: 0 }).collect())
    }

    pub fn has(&self, rate: u32) -> bool {
        self.0.iter().any(|&Span { least, most, step }| {
            (least..=most).contains(&rate) && (step == 0 || (rate - least).is_multiple_of(step))
        })
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Those that the system can make, the best first: the usual ones, and if it has none
    /// of them the ends of what it can do.
    fn liked(&self) -> impl Iterator<Item = u32> {
        let usual = Self::LIKED.into_iter().filter(|&rate| self.has(rate));
        let ends = self.0.iter().flat_map(|span| [span.most, span.least]);
        usual.chain(ends.filter(|rate| (LEAST_RATE..=MOST_RATE).contains(rate)))
    }
}

/// One form in which a stream can be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setting {
    /// What the interface is told for it.
    pub number: u8,
    /// Where the sound goes, and where the device says how fast it is.
    pub endpoint: Endpoint,
    pub feedback: Option<Endpoint>,
    pub layout: Layout,
    pub channels: u8,
    /// How many bits of a sample count.
    pub bits: u8,
    /// The rates of version 1. In version 2 the clock has them.
    pub rates: Rates,
    /// Whether the endpoint is told the rate. If not, it has only one.
    pub takes_rate: bool,
    pub sync: Sync,
    /// How often the stream has its turn on the bus, and how much it may move then.
    pub packets_per_second: u32,
    pub packet_bytes: u16,
}

impl Setting {
    /// Whether the bus has enough turns for this rate.
    fn has_room_for(&self, rate: u32) -> bool {
        let frames = rate.div_ceil(self.packets_per_second) as usize;
        frames * self.layout.frame_bytes() <= usize::from(self.packet_bytes)
    }
}

/// The way of a sound from the computer to where it is heard, or from where it is made to
/// the computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Path {
    /// The interface of its stream.
    pub interface: u8,
    /// What is at its end.
    pub place: Place,
    pub level: Option<Unit>,
    pub mute: Option<Unit>,
    /// The units on the way that choose between several sounds, and the input that is
    /// this one.
    pub choices: Vec<(u8, u8)>,
    /// In version 2, the clock of the stream.
    pub clock: Option<u8>,
    pub settings: Vec<Setting>,
}

/// A device for sound, or a part of a device that is one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Function {
    pub version: Version,
    /// The interface that it is controlled by.
    pub control: u8,
    pub outputs: Vec<Path>,
    pub inputs: Vec<Path>,
    clocks: Vec<(u8, ClockKind)>,
}

impl Function {
    /// The interfaces that belong to it: the one it is controlled by, and those of its
    /// streams that can be used.
    pub fn interfaces(&self) -> Vec<u8> {
        let mut interfaces = vec![self.control];
        for path in self.outputs.iter().chain(&self.inputs) {
            if !interfaces.contains(&path.interface) {
                interfaces.push(path.interface);
            }
        }
        interfaces
    }
}

/// What a unit does.
enum Part {
    /// Where sound comes in, or goes out: what is there, and the clock.
    Input { terminal: u16, clock: Option<u8> },
    Output { terminal: u16, source: u8, clock: Option<u8> },
    /// Volume and mute, a bit for each channel.
    Feature { source: u8, volume: u16, mute: u16 },
    /// It takes one of its sources.
    Selector { sources: Vec<u8> },
    /// It mixes, or does something else with the sound.
    Other { sources: Vec<u8> },
}

impl Part {
    fn sources(&self) -> &[u8] {
        match self {
            Self::Input { .. } => &[],
            Self::Output { source, .. } | Self::Feature { source, .. } => core::slice::from_ref(source),
            Self::Selector { sources } | Self::Other { sources } => sources,
        }
    }
}

/// What a unit of version 2 is that has to do with time.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ClockKind {
    Source { can_be_set: bool },
    Selector { sources: Vec<u8> },
    /// It is as many times as fast as another one. It is taken for the same: what is asked
    /// and told is about the source.
    Multiplier { source: u8 },
}

/// The numbers of the sources in a descriptor that says how many there are first.
fn sources_in(bytes: &[u8]) -> Vec<u8> {
    let [count, rest @ ..] = bytes else {
        return Vec::new();
    };
    rest.iter().take(usize::from(*count)).copied().collect()
}

/// The channels of a feature unit whose entry in `controls`, of `size` bytes, has both of
/// `bits` in it that are set in `wanted`. Behind them is the number of its name.
fn channels_with(controls: &[u8], size: usize, wanted: u8) -> u16 {
    let entries = controls.get(..controls.len().saturating_sub(1)).unwrap_or_default().chunks_exact(size);
    entries.take(u16::BITS as usize).enumerate().fold(0, |channels, (at, entry)| {
        if entry[0] & wanted == wanted { channels | 1 << at } else { channels }
    })
}

impl Part {
    fn read(version: Version, bytes: &[u8]) -> Option<(u8, Self)> {
        let word = |low, high| u16::from_le_bytes([low, high]);
        let &[_, _, kind, id, ref rest @ ..] = bytes else {
            return None;
        };
        let part = match (version, kind, rest) {
            (Version::One, 2, &[a, b, ..]) => Self::Input { terminal: word(a, b), clock: None },
            (Version::Two, 2, &[a, b, _, clock, ..]) => Self::Input { terminal: word(a, b), clock: Some(clock) },
            (Version::One, 3, &[a, b, _, source, ..]) => Self::Output { terminal: word(a, b), source, clock: None },
            (Version::Two, 3, &[a, b, _, source, clock, ..]) => {
                Self::Output { terminal: word(a, b), source, clock: Some(clock) }
            }
            (_, 4, rest) => Self::Other { sources: sources_in(rest) },
            (_, 5, rest) => Self::Selector { sources: sources_in(rest) },
            (Version::One, 6, &[source, size @ 1..=u8::MAX, ref controls @ ..]) => {
                let with = |wanted| channels_with(controls, usize::from(size), wanted);
                Self::Feature { source, mute: with(0b01), volume: with(0b10) }
            }
            // Two bits for each: whether it is there, and whether it can be changed.
            (Version::Two, 6, &[source, ref controls @ ..]) => {
                let with = |wanted| channels_with(controls, 4, wanted);
                Self::Feature { source, mute: with(0b0011), volume: with(0b1100) }
            }
            (Version::Two, 7, &[_, _, source, ..]) | (Version::Two, 0x0D, &[source, ..]) => {
                Self::Other { sources: vec![source] }
            }
            (Version::One, 7 | 8, &[_, _, ref rest @ ..]) | (Version::Two, 8 | 9, &[_, _, ref rest @ ..]) => {
                Self::Other { sources: sources_in(rest) }
            }
            _ => return None,
        };
        Some((id, part))
    }
}

impl ClockKind {
    fn read(bytes: &[u8]) -> Option<(u8, Self)> {
        let &[_, _, kind, id, ref rest @ ..] = bytes else {
            return None;
        };
        let clock = match (kind, rest) {
            (0x0A, &[_, controls, ..]) => Self::Source { can_be_set: controls & 0b11 == 0b11 },
            (0x0B, rest) => Self::Selector { sources: sources_in(rest) },
            (0x0C, &[source, ..]) => Self::Multiplier { source },
            _ => return None,
        };
        Some((id, clock))
    }
}

/// All units of a device.
struct Units {
    /// In the order in which the device names them, each number once.
    all: Vec<(u8, Part)>,
    /// Where each of them is.
    places: [Option<u8>; 256],
}

impl Units {
    /// If two have the same number, the second is left out.
    fn new(parts: impl Iterator<Item = (u8, Part)>) -> Self {
        let mut units = Self { all: Vec::new(), places: [None; 256] };
        for (id, part) in parts {
            let place = &mut units.places[usize::from(id)];
            if place.is_none() {
                *place = u8::try_from(units.all.len()).ok();
                units.all.push((id, part));
            }
        }
        units
    }

    fn get(&self, id: u8) -> Option<&Part> {
        self.places[usize::from(id)].map(|place| &self.all[usize::from(place)].1)
    }

    /// The way from a unit back to where its sound comes from, if that is `to`: the
    /// numbers of the units on it, with both ends. The shortest there is.
    fn way_back(&self, from: u8, is_end: impl Fn(u8, &Part) -> bool) -> Option<Vec<u8>> {
        // Each that was reached, and which of these it was reached from. None is
        // reached twice, so it ends, however they hang together.
        let mut reached = vec![(from, None)];
        let mut is_reached = [false; 256];
        is_reached[usize::from(from)] = true;
        let mut at = 0;
        while let Some(&(id, _)) = reached.get(at) {
            let Some(part) = self.get(id) else {
                at += 1;
                continue;
            };
            if is_end(id, part) {
                let mut way = Vec::new();
                let mut next = Some(at);
                while let Some((id, before)) = next.map(|at: usize| reached[at]) {
                    way.push(id);
                    next = before;
                }
                way.reverse();
                return Some(way);
            }
            for &source in part.sources() {
                if !core::mem::replace(&mut is_reached[usize::from(source)], true) {
                    reached.push((source, Some(at)));
                }
            }
            at += 1;
        }
        None
    }

    /// The way of a sound between the terminal of a stream and the best place at the
    /// other end: the place, and the units on the way, from where it is heard or from the
    /// computer back to where it comes from.
    fn way_of(&self, link: u8, is_output: bool) -> Option<(Place, Vec<u8>)> {
        if !is_output {
            let is_source = |_: u8, part: &Part| matches!(part, Part::Input { terminal, .. } if *terminal != OVER_USB);
            let way = self.way_back(link, is_source)?;
            let Part::Input { terminal, .. } = self.get(*way.last()?)? else {
                return None;
            };
            return Some((place(*terminal, false), way));
        }
        let ways = self.all.iter().filter_map(|(id, part)| {
            let Part::Output { terminal, .. } = part else {
                return None;
            };
            let way = (*terminal != OVER_USB).then(|| self.way_back(*id, |id, _| id == link))??;
            Some((place(*terminal, true), way))
        });
        ways.min_by_key(|(place, _)| match place {
            Place::Headphones => 0,
            Place::Speaker => 1,
            Place::LineOut => 2,
            _ => 3,
        })
    }

    fn clock_of(&self, link: u8) -> Option<u8> {
        match self.get(link)? {
            Part::Input { clock, .. } | Part::Output { clock, .. } => *clock,
            _ => None,
        }
    }
}

/// What a terminal of this type is. The same type can stand at both ends of a device: a
/// headset is heard with and spoken into.
fn place(terminal: u16, is_output: bool) -> Place {
    match (terminal, is_output) {
        (0x0605..=0x0607 | 0x0602, _) => Place::Digital,
        (0x0302 | 0x0303 | 0x0401 | 0x0402, true) => Place::Headphones,
        (0x0301..=0x03FF | 0x0403..=0x04FF, true) => Place::Speaker,
        (_, true) => Place::LineOut,
        (0x0200..=0x02FF | 0x0400..=0x04FF, false) => Place::Microphone,
        (_, false) => Place::LineIn,
    }
}

/// What a device says about its sound, in the interfaces of a group. `None` if the group has
/// none by which sound is controlled, or one of a version that is not known here.
///
/// In version 1 the interfaces are mostly not said to belong together; the one that controls
/// has a list of the others.
pub fn read(configuration: &[u8], group: &Group, speed: Speed) -> Option<Function> {
    let find = |number| configuration::interfaces(configuration).find(|setting| setting.header.number == number);
    let controls = |setting: &Described| (setting.header.code.class, setting.header.code.subclass) == (class::AUDIO, CONTROL);
    let control = group.interfaces().filter_map(find).find(controls)?;
    let version = match control.header.code.protocol {
        PROTOCOL_2 => Version::Two,
        PROTOCOL_3 => return None,
        _ => Version::One,
    };
    let own = || configuration::descriptors(control.bytes).filter(|descriptor| descriptor.kind == OF_INTERFACE);
    let units = Units::new(own().filter_map(|descriptor| Part::read(version, descriptor.bytes)));
    let clocks = match version {
        Version::One => Vec::new(),
        Version::Two => own().filter_map(|descriptor| ClockKind::read(descriptor.bytes)).collect(),
    };
    let listed = match version {
        Version::One => own().find_map(|descriptor| match descriptor.bytes {
            [_, _, 1, _, _, _, _, list @ ..] => Some(sources_in(list)),
            _ => None,
        }),
        Version::Two => None,
    };
    let streams = match (listed, group.only_interface()) {
        (Some(list), _) => list,
        (None, None) => group.interfaces().collect(),
        // Nothing says what belongs to it: those that follow, up to the next that controls.
        (None, Some(_)) => configuration::interfaces(configuration)
            .skip_while(|setting| setting.header.number != control.header.number)
            .skip(1)
            .take_while(|setting| !controls(setting))
            .map(|setting| setting.header.number)
            .collect(),
    };
    let mut function = Function {
        version,
        control: control.header.number,
        outputs: Vec::new(),
        inputs: Vec::new(),
        clocks,
    };
    for (at, &interface) in streams.iter().enumerate() {
        if streams[..at].contains(&interface) {
            continue;
        }
        if function.outputs.len() + function.inputs.len() == MOST_PATHS {
            break;
        }
        // The sound goes one way in each. What comes the other way in one that plays is how
        // fast the device is.
        let find = |is_output| path(configuration, version, &units, interface, is_output, speed);
        if let Some(output) = find(true) {
            function.outputs.push(output);
        } else if let Some(input) = find(false) {
            function.inputs.push(input);
        }
    }
    Some(function)
}

/// The way of the sound of one interface, in one direction. `None` if there is none.
fn path(configuration: &[u8], version: Version, units: &Units, interface: u8, is_output: bool, speed: Speed) -> Option<Path> {
    let streams = (class::AUDIO, STREAMING);
    let settings = configuration::settings(configuration)
        .filter(|one| one.header.number == interface && (one.header.code.class, one.header.code.subclass) == streams);
    let mut all = Vec::new();
    let mut link = None;
    for (terminal, setting) in settings.filter_map(|described| setting(version, &described, is_output, speed)) {
        // All of them belong to one terminal; one that does not has another way.
        if *link.get_or_insert(terminal) == terminal {
            all.push(setting);
        }
    }
    let link = link?;
    // One whose units make no sense can be played on all the same.
    let (place, way) = units.way_of(link, is_output).unwrap_or((place(0, is_output), Vec::new()));
    let feature = |of: fn(u8, &Part) -> Option<Unit>| way.iter().find_map(|&id| of(id, units.get(id)?));
    let choice = |pair: &[u8]| match (units.get(pair[0])?, pair[1]) {
        (Part::Selector { sources }, source) => {
            let at = sources.iter().position(|other| *other == source)?;
            Some((pair[0], u8::try_from(at + 1).ok()?))
        }
        _ => None,
    };
    Some(Path {
        interface,
        place,
        level: feature(|id, part| match part {
            Part::Feature { volume, .. } => Unit::new(id, *volume),
            _ => None,
        }),
        mute: feature(|id, part| match part {
            Part::Feature { mute, .. } => Unit::new(id, *mute),
            _ => None,
        }),
        choices: way.windows(2).filter_map(choice).collect(),
        clock: units.clock_of(link),
        settings: all,
    })
}

/// One setting of a stream, and the terminal it belongs to. `None` if it is silent, or has
/// a form that is not known here.
fn setting(version: Version, described: &Described, is_output: bool, speed: Speed) -> Option<(u8, Setting)> {
    let of_class = |kind: u8, subtype: u8| {
        let is_it = move |descriptor: &Descriptor| descriptor.kind == kind && descriptor.bytes.get(2) == Some(&subtype);
        configuration::descriptors(described.bytes).find(is_it).map(|descriptor| descriptor.bytes)
    };
    let (general, format) = (of_class(OF_INTERFACE, 1)?, of_class(OF_INTERFACE, 2)?);
    let is_isochronous = |endpoint: &Endpoint| endpoint.transfer_type() == TransferType::Isochronous;
    let is_feedback = |endpoint: &Endpoint| endpoint.attributes >> 4 & 0b11 == 1;
    let endpoint = described
        .endpoints()
        .find(|endpoint| is_isochronous(endpoint) && endpoint.is_in() != is_output && !is_feedback(endpoint))?;

    let (link, channels, bytes, bits, rates) = match (version, general, format) {
        (Version::One, &[_, _, _, link, _, tag_low, tag_high, ..], &[_, _, _, FORMAT_TYPE_I, channels, bytes, bits, ref rates @ ..]) => {
            (u16::from_le_bytes([tag_low, tag_high]) == PCM).then_some(())?;
            (link, channels, bytes, bits, rates_in(rates))
        }
        (Version::Two, &[_, _, _, link, _, FORMAT_TYPE_I, forms, _, _, _, channels, ..], &[_, _, _, FORMAT_TYPE_I, bytes, bits, ..]) => {
            (forms & 1 != 0).then_some(())?;
            (link, channels, bytes, bits, Rates::default())
        }
        _ => return None,
    };
    let sample = match bytes {
        2 => Sample::I16,
        3 => Sample::I24,
        4 => Sample::I32,
        _ => return None,
    };
    let interval = isochronous_interval(speed, endpoint.interval);
    let setting = Setting {
        number: described.header.setting,
        endpoint,
        feedback: described.endpoints().find(|other| {
            // In version 1 nothing says so but its size: three bytes, or four.
            let is_small = version == Version::One && other.packet_size() <= 4;
            let is_it = is_isochronous(other) && other.is_in() && (is_feedback(other) || is_small);
            is_output && is_it && other.packet_size() >= 3
        }),
        layout: Layout::new(sample, channels)?,
        channels,
        bits: (1..=bytes * 8).contains(&bits).then_some(bits)?,
        rates,
        takes_rate: version == Version::One
            && of_class(OF_ENDPOINT, 1).is_some_and(|general| general.get(3).is_some_and(|attributes| attributes & 1 != 0)),
        sync: match endpoint.attributes >> 2 & 0b11 {
            1 => Sync::Device,
            2 => Sync::Adaptive,
            _ => Sync::Bus,
        },
        packets_per_second: 8000 >> interval,
        packet_bytes: endpoint.period_bytes(speed),
    };
    (setting.packets_per_second >= LEAST_PACKETS).then_some((link, setting))
}

/// The rates in a descriptor of version 1: how many there are, and each of them in three
/// bytes. If there are none, the lowest and the highest.
fn rates_in(bytes: &[u8]) -> Rates {
    let [count, rest @ ..] = bytes else {
        return Rates::default();
    };
    let (rates, _) = rest.as_chunks::<3>();
    let rate = |&[a, b, c]: &[u8; 3]| u32::from_le_bytes([a, b, c, 0]);
    match (count, rates) {
        (0, [least, most, ..]) => Rates(vec![Span { least: rate(least), most: rate(most), step: 0 }]),
        (0, _) => Rates::default(),
        (&count, rates) => Rates::of(&rates.iter().take(count.into()).map(rate).collect::<Vec<_>>()),
    }
}

// --- What is said to it -------------------------------------------------------------------

/// Carries the requests to a device.
pub trait Wire {
    /// Asks something, and says how many bytes of the answer came. `None` if the device
    /// does not know the question, or says nothing.
    fn ask(&mut self, question: Setup, answer: &mut [u8]) -> Option<usize>;

    /// Tells it something. `false` if it refuses, or says nothing.
    fn tell(&mut self, request: Setup, data: &[u8]) -> bool;
}

/// Asks for a number of two or four bytes.
fn ask_number<const N: usize>(wire: &mut dyn Wire, question: Setup) -> Option<[u8; N]> {
    let mut answer = [0; N];
    (wire.ask(Setup { length: N as u16, ..question }, &mut answer)? == N).then_some(answer)
}

impl Function {
    /// A request about one of its units.
    fn about(&self, to_host: bool, request: u8, value: u16, unit: u8, length: u16) -> Setup {
        let request = Setup::class_interface(to_host, request, value, self.control, length);
        Setup { index: u16::from_le_bytes([self.control, unit]), ..request }
    }

    /// Asks version 2 for the spans of what a unit can do: the lowest, the highest and the
    /// step of each, as numbers of `N` bytes.
    fn ask_spans<const N: usize>(&self, wire: &mut dyn Wire, value: u16, unit: u8) -> Vec<[[u8; N]; 3]> {
        let question = self.about(true, RANGE, value, unit, 0);
        // How many there are first: some devices do not take it well if they are asked for
        // more than they have.
        let Some(count) = ask_number::<2>(wire, question).map(|count| usize::from(u16::from_le_bytes(count))) else {
            return Vec::new();
        };
        let mut answer = vec![0; 2 + count.min(MOST_SPANS) * 3 * N];
        let Some(length) = wire.ask(Setup { length: answer.len() as u16, ..question }, &mut answer) else {
            return Vec::new();
        };
        let numbers = answer[..length.min(answer.len())].get(2..).unwrap_or_default().as_chunks::<N>().0;
        numbers.as_chunks::<3>().0.to_vec()
    }

    /// Finds the clock behind `id`, and the rates it can have.
    fn clock(&self, wire: &mut dyn Wire, mut id: u8) -> Option<Clock> {
        // Each is looked at once at the most.
        for _ in 0..self.clocks.len() {
            let (_, clock) = self.clocks.iter().find(|(other, _)| *other == id)?;
            id = match clock {
                ClockKind::Multiplier { source } => *source,
                ClockKind::Selector { sources } => {
                    let question = self.about(true, CUR, CLOCK_CHOICE, id, 0);
                    let chosen = ask_number::<1>(wire, question).map(|[pin]| usize::from(pin));
                    let chosen = chosen.and_then(|pin| sources.get(pin.checked_sub(1)?));
                    *chosen.or(sources.first())?
                }
                ClockKind::Source { can_be_set } => {
                    let spans = self.ask_spans::<4>(wire, CLOCK_RATE, id).into_iter().map(|span| {
                        let [least, most, step] = span.map(u32::from_le_bytes);
                        Span { least, most, step }
                    });
                    let mut rates = Rates(spans.collect());
                    let now = self.clock_rate(wire, id);
                    if let Some(now) = now
                        && (rates.is_empty() || !can_be_set)
                    {
                        rates = Rates::of(&[now]);
                    }
                    return Some(Clock { id, rates, can_be_set: *can_be_set });
                }
            };
        }
        None
    }

    fn clock_rate(&self, wire: &mut dyn Wire, id: u8) -> Option<u32> {
        ask_number(wire, self.about(true, CUR, CLOCK_RATE, id, 0)).map(u32::from_le_bytes)
    }
}

/// What gives a device of version 2 its time.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Clock {
    id: u8,
    rates: Rates,
    can_be_set: bool,
}

/// How loud a device can be, in 256ths of a decibel, as all devices count it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Range {
    least: i32,
    /// What 100 % is: the sound as it is, also if the device could make it louder.
    most: i32,
    step: i32,
}

impl Range {
    /// `None` if the numbers make no sense, or leave no room for quieter and louder.
    fn new(least: i16, most: i16, step: i16) -> Option<Self> {
        // The lowest number of all does not count decibels: it is silence.
        let least = i32::from(least.max(i16::MIN + 1));
        let range = Self { least, most: i32::from(most).min(0), step: i32::from(step).max(1) };
        const LEAST_ROOM: i32 = 6 * 256;
        (range.most - range.least >= LEAST_ROOM).then_some(range)
    }

    /// What to tell the device for a volume in percent, which is not zero, and what the
    /// mixer has to do beside that: something if the device cannot be so quiet.
    fn setting(self, percent: u8) -> (i16, Gain) {
        let below = level::hundredths(percent).unwrap_or(0) * 256 / 100;
        let wanted = self.most + below;
        // From the lowest in whole steps, to the nearest.
        let steps = (wanted.max(self.least) - self.least + self.step / 2) / self.step;
        let told = (self.least + steps * self.step).min(self.most);
        // The percents of the system are steps of half a decibel, which are asked for
        // backwards here.
        let missing = (self.least - wanted).max(0) * 100 / 256;
        let quieter = missing * 99 / 5000;
        (told as i16, level::gain(100 - quieter.clamp(0, 99) as u8))
    }
}

/// A form in which a device could play: which of the settings of its stream, and the rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Way {
    pub setting: usize,
    pub rate: u32,
}

/// One output of a device, which has said all that has to be known to play on it.
#[derive(Debug, Clone)]
pub struct Speaker {
    /// Without its paths.
    function: Function,
    path: Path,
    clock: Option<Clock>,
    range: Option<Range>,
    /// Whether the device has done what it was told about how loud it should be.
    has_obeyed: bool,
    ways: Vec<Way>,
    /// Which of them it is to play in.
    chosen: usize,
}

impl Speaker {
    /// Asks a device what it can do. `None` if there is no form of sound that both know.
    pub fn new(function: &Function, path: &Path, wire: &mut dyn Wire) -> Option<Self> {
        let clock = path.clock.and_then(|id| function.clock(wire, id));
        let mut speaker = Self {
            function: Function { outputs: Vec::new(), inputs: Vec::new(), clocks: function.clocks.clone(), ..*function },
            path: path.clone(),
            clock,
            range: None,
            has_obeyed: false,
            ways: Vec::new(),
            chosen: 0,
        };
        speaker.ways = speaker.find_ways();
        if speaker.ways.is_empty() {
            return None;
        }
        for &(unit, choice) in &path.choices {
            let value = if function.version == Version::One { 0 } else { UNIT_CHOICE };
            wire.tell(function.about(false, SET_CUR, value, unit, 1), &[choice]);
        }
        speaker.range = path.level.and_then(|unit| speaker.ask_range(wire, unit));
        // The mixer sees to it that nothing is heard when nothing should be. What the device
        // has for that is only switched off.
        if let Some(unit) = path.mute {
            speaker.tell_channels(wire, unit, MUTE, &[0]);
        }
        Some(speaker)
    }

    /// The forms in which it can play, the best first: two channels, then 48,000 frames a
    /// second, then 16 bits, which is what the system has.
    fn find_ways(&self) -> Vec<Way> {
        let mut ways: Vec<((u8, usize, u8), Way)> = Vec::new();
        for (at, setting) in self.path.settings.iter().enumerate() {
            let rates = self.clock.as_ref().map_or(&setting.rates, |clock| &clock.rates);
            let Some((order, rate)) = rates.liked().enumerate().find(|&(_, rate)| setting.has_room_for(rate)) else {
                continue;
            };
            let order = Rates::LIKED.iter().position(|liked| *liked == rate).unwrap_or(Rates::LIKED.len() + order);
            let channels = match setting.channels {
                2 => 0,
                1 => 2,
                _ => 1,
            };
            ways.push(((channels, order, setting.bits.abs_diff(16)), Way { setting: at, rate }));
        }
        ways.sort_by_key(|(order, _)| *order);
        ways.into_iter().map(|(_, way)| way).collect()
    }

    /// The form in which it is to play: the best one, unless the bus had no room for that.
    pub fn way(&self) -> Way {
        self.ways[self.chosen]
    }

    /// Goes back to the best form. Whoever begins to play tries that first: what else was on the
    /// bus the last time may be gone.
    pub fn want_best(&mut self) {
        self.chosen = 0;
    }

    /// Goes over to a form that needs less of the bus. `false` if there is none.
    pub fn need_less(&mut self) -> bool {
        let bytes = |way: &Way| {
            let setting = &self.path.settings[way.setting];
            u32::from(setting.packet_bytes) * setting.packets_per_second
        };
        let now = bytes(&self.way());
        let next = (self.chosen..self.ways.len()).find(|&at| bytes(&self.ways[at]) < now);
        self.chosen = next.unwrap_or(self.chosen);
        next.is_some()
    }

    pub fn setting(&self) -> &Setting {
        &self.path.settings[self.way().setting]
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether the device can be made louder and quieter itself.
    pub fn has_level(&self) -> bool {
        self.range.is_some()
    }

    /// What has to be told before the interface is put into its setting. Returns the rate
    /// at which the device will play: it has the last word.
    pub fn before_setting(&self, wire: &mut dyn Wire) -> u32 {
        let rate = self.way().rate;
        let Some(clock) = &self.clock else {
            return rate;
        };
        if clock.can_be_set {
            wire.tell(self.function.about(false, CUR, CLOCK_RATE, clock.id, 4), &rate.to_le_bytes());
        }
        let now = self.function.clock_rate(wire, clock.id);
        now.filter(|&now| (LEAST_RATE..=MOST_RATE).contains(&now) && self.setting().has_room_for(now)).unwrap_or(rate)
    }

    /// What has to be told after that.
    pub fn after_setting(&self, wire: &mut dyn Wire) {
        if self.setting().takes_rate {
            let [a, b, c, _] = self.way().rate.to_le_bytes();
            let address = self.setting().endpoint.address;
            wire.tell(Setup::class_endpoint(false, SET_CUR, ENDPOINT_RATE, address, 3), &[a, b, c]);
        }
    }

    /// Tells the device how loud it should be. Returns what the mixer has to do for that.
    pub fn set_level(&mut self, wire: &mut dyn Wire, percent: u8, is_muted: bool) -> Gain {
        let software = if is_muted { Gain::SILENT } else { level::gain(percent) };
        let (Some(unit), Some(range)) = (self.path.level, self.range) else {
            return software;
        };
        if software == Gain::SILENT {
            return software;
        }
        let (told, rest) = range.setting(percent);
        if self.tell_channels(wire, unit, VOLUME, &told.to_le_bytes()) {
            self.has_obeyed = true;
            return rest;
        }
        if !self.has_obeyed {
            // It cannot do what it says it can. One of its sides may have done it all the same,
            // and would be quieter than the other for good.
            self.range = None;
            let full = (range.most as i16).to_le_bytes();
            for channel in unit.channels() {
                self.tell_channels(wire, Unit { channels: 1 << channel, ..unit }, VOLUME, &full);
            }
        }
        // One that has always done it does it again the next time. Until then it is as loud as it
        // was, and the mixer makes that quieter: it can be too quiet for once, but not too loud.
        software
    }

    /// Tells a unit the same for each of its channels.
    fn tell_channels(&self, wire: &mut dyn Wire, unit: Unit, what: u16, data: &[u8]) -> bool {
        unit.channels().all(|channel| {
            let request = self.function.about(false, SET_CUR, what | channel, unit.id, data.len() as u16);
            wire.tell(request, data)
        })
    }

    fn ask_range(&self, wire: &mut dyn Wire, unit: Unit) -> Option<Range> {
        // All channels of a device are the same.
        let value = VOLUME | unit.channels().next()?;
        if self.function.version == Version::Two {
            let spans = self.function.ask_spans::<2>(wire, value, unit.id);
            let spans = spans.into_iter().map(|span| span.map(i16::from_le_bytes));
            let (least, most, step) = spans.map(|[least, most, step]| (least, most, step)).reduce(|one, other| {
                (one.0.min(other.0), one.1.max(other.1), one.2.max(other.2))
            })?;
            return Range::new(least, most, step);
        }
        let [least, most, step] = [GET_MIN, GET_MAX, GET_RES]
            .map(|request| ask_number(wire, self.function.about(true, request, value, unit.id, 0)).map(i16::from_le_bytes));
        // One that does not say how far a step is takes every number.
        Range::new(least?, most?, step.unwrap_or(1))
    }
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeMap;

    use super::*;

    /// A configuration with these descriptors behind its header.
    fn configuration(interfaces: u8, body: &[&[u8]]) -> Vec<u8> {
        let body = body.concat();
        let [low, high] = (9 + body.len() as u16).to_le_bytes();
        [&[9, 2, low, high, interfaces, 1, 0, 0x80, 50][..], &body].concat()
    }

    fn interface(number: u8, setting: u8, subclass: u8, protocol: u8, endpoints: u8) -> [u8; 9] {
        [9, 4, number, setting, endpoints, 1, subclass, protocol, 0]
    }

    /// An endpoint as version 1 describes it, with where it is told how fast to be.
    fn endpoint(address: u8, attributes: u8, bytes: u16, interval: u8, refresh: u8, feedback: u8) -> [u8; 9] {
        let [low, high] = bytes.to_le_bytes();
        [9, 5, address, attributes, low, high, interval, refresh, feedback]
    }

    /// The loudspeaker of QEMU, as its source has it.
    fn of_qemu() -> Vec<u8> {
        configuration(2, &[
            &interface(0, 0, CONTROL, 4, 0),
            &[9, 0x24, 1, 0, 1, 0x2B, 0, 1, 1],
            &[12, 0x24, 2, 1, 1, 1, 0, 2, 3, 0, 0, 6],
            &[13, 0x24, 6, 2, 1, 2, 1, 0, 2, 0, 2, 0, 7],
            &[9, 0x24, 3, 3, 1, 3, 0, 2, 8],
            &interface(1, 0, STREAMING, 0, 0),
            &interface(1, 1, STREAMING, 0, 1),
            &[7, 0x24, 1, 1, 0, 1, 0],
            &[11, 0x24, 2, 1, 2, 2, 16, 1, 0x80, 0xBB, 0],
            &endpoint(0x01, 0x0D, 192, 1, 0, 0),
            &[7, 0x25, 1, 0, 0, 0, 0],
        ])
    }

    /// A headset of version 1 that is made up of what many have: the way to its ears goes
    /// through a mixer, which adds what is spoken into it, and through a choice. Its
    /// streams are at 48,000, 44,100 and in between, with 16 and 24 bits, and it says how
    /// fast it is. A button is on the interface behind them.
    fn headset() -> Vec<u8> {
        configuration(4, &[
            &interface(0, 0, CONTROL, 0, 0),
            &[10, 0x24, 1, 0, 1, 100, 0, 2, 1, 2],
            // From the computer, and from the microphone.
            &[12, 0x24, 2, 1, 1, 1, 0, 2, 3, 0, 0, 0],
            &[12, 0x24, 2, 2, 2, 4, 0, 1, 0, 0, 0, 0],
            // Volume and mute for all channels; for both sides only; for the microphone.
            &[10, 0x24, 6, 9, 15, 1, 1, 2, 2, 0],
            &[9, 0x24, 6, 10, 2, 1, 3, 0, 0],
            // The mixer, what chooses, and the ears.
            &[13, 0x24, 4, 14, 2, 10, 1, 2, 3, 0, 0, 0, 0],
            &[8, 0x24, 5, 15, 2, 10, 14, 0],
            &[9, 0x24, 3, 6, 2, 4, 0, 9, 0],
            // To the computer.
            &[9, 0x24, 3, 7, 1, 1, 0, 10, 0],
            &interface(1, 0, STREAMING, 0, 0),
            &interface(1, 1, STREAMING, 0, 2),
            &[7, 0x24, 1, 1, 1, 1, 0],
            &[14, 0x24, 2, 1, 2, 3, 24, 2, 0x44, 0xAC, 0, 0x80, 0xBB, 0],
            &endpoint(0x01, 0x05, 294, 1, 0, 0x81),
            &[7, 0x25, 1, 1, 0, 0, 0],
            &endpoint(0x81, 0x01, 3, 1, 5, 0),
            &interface(1, 2, STREAMING, 0, 1),
            &[7, 0x24, 1, 1, 1, 1, 0],
            &[14, 0x24, 2, 1, 2, 2, 16, 0, 0x40, 0x1F, 0, 0x80, 0xBB, 0],
            &endpoint(0x01, 0x09, 196, 1, 0, 0),
            &[7, 0x25, 1, 1, 0, 0, 0],
            &interface(2, 0, STREAMING, 0, 0),
            &interface(2, 1, STREAMING, 0, 1),
            &[7, 0x24, 1, 7, 1, 1, 0],
            &[11, 0x24, 2, 1, 1, 2, 16, 1, 0x80, 0x3E, 0],
            &endpoint(0x82, 0x0D, 32, 1, 0, 0),
            &[7, 0x25, 1, 0, 0, 0, 0],
            &[9, 4, 3, 0, 1, 3, 0, 0, 0],
            &[7, 5, 0x83, 3, 4, 0, 10],
        ])
    }

    /// A box with a socket, version 2, at 480 Mbit/s: its clock is chosen from two, and
    /// it says how fast it is with four bytes.
    fn converter() -> Vec<u8> {
        configuration(2, &[
            &[8, 11, 0, 2, 1, 0, PROTOCOL_2, 0],
            &interface(0, 0, CONTROL, PROTOCOL_2, 0),
            &[9, 0x24, 1, 0, 2, 8, 70, 0, 0],
            &[8, 0x24, 0x0A, 41, 3, 0b0111, 0, 0],
            &[8, 0x24, 0x0A, 42, 0, 0b0101, 0, 0],
            &[9, 0x24, 0x0B, 40, 2, 41, 42, 3, 0],
            &[17, 0x24, 2, 2, 1, 1, 0, 40, 2, 3, 0, 0, 0, 0, 0, 0, 0],
            &[18, 0x24, 6, 10, 2, 0b1111, 0, 0, 0, 0b1100, 0, 0, 0, 0b1100, 0, 0, 0, 0],
            &[12, 0x24, 3, 20, 3, 6, 0, 10, 40, 0, 0, 0],
            &interface(1, 0, STREAMING, PROTOCOL_2, 0),
            &interface(1, 1, STREAMING, PROTOCOL_2, 2),
            &[16, 0x24, 1, 2, 0, 1, 1, 0, 0, 0, 2, 3, 0, 0, 0, 0],
            &[6, 0x24, 2, 1, 4, 24],
            &[7, 5, 0x01, 0x05, 0x00, 0x02, 1],
            &[8, 0x25, 1, 0, 0, 0, 0, 0],
            &[7, 5, 0x81, 0x11, 4, 0, 4],
            &interface(1, 2, STREAMING, PROTOCOL_2, 2),
            &[16, 0x24, 1, 2, 0, 1, 1, 0, 0, 0, 2, 3, 0, 0, 0, 0],
            &[6, 0x24, 2, 1, 2, 16],
            &[7, 5, 0x01, 0x05, 0x00, 0x01, 1],
            &[8, 0x25, 1, 0, 0, 0, 0, 0],
            &[7, 5, 0x81, 0x11, 4, 0, 4],
        ])
    }

    /// What the driver finds: the groups are asked in their order.
    fn found(configuration: &[u8], speed: Speed) -> Option<Function> {
        configuration::groups(configuration).find_map(|group| read(configuration, &group, speed))
    }

    #[test]
    fn the_loudspeaker_of_qemu() {
        let function = found(&of_qemu(), Speed::Full).unwrap();
        assert_eq!((function.version, function.control, function.interfaces()), (Version::One, 0, vec![0, 1]));
        assert!(function.inputs.is_empty());
        let [path] = &function.outputs[..] else { panic!("{function:?}") };
        assert_eq!((path.interface, path.place, path.clock), (1, Place::Speaker, None));
        // Mute for both sides together, and the volume for each.
        assert_eq!(path.mute, Some(Unit { id: 2, channels: 0b001 }));
        assert_eq!(path.level, Some(Unit { id: 2, channels: 0b110 }));
        let [setting] = &path.settings[..] else { panic!("{path:?}") };
        assert_eq!((setting.number, setting.channels, setting.bits), (1, 2, 16));
        assert_eq!((setting.packets_per_second, setting.packet_bytes), (1000, 192));
        assert_eq!((setting.sync, setting.feedback, setting.takes_rate), (Sync::Bus, None, false));
        assert_eq!(setting.rates, Rates::of(&[48_000]));
    }

    #[test]
    fn a_headset_with_a_mixer_and_a_choice() {
        let function = found(&headset(), Speed::Full).unwrap();
        // The one with the button is for somebody else.
        assert_eq!(function.interfaces(), [0, 1, 2]);
        let ([ears], [voice]) = (&function.outputs[..], &function.inputs[..]) else { panic!("{function:?}") };
        assert_eq!((ears.place, voice.place), (Place::Headphones, Place::Microphone));
        assert_eq!((ears.level, ears.mute), (Some(Unit { id: 9, channels: 0b110 }), Some(Unit { id: 9, channels: 1 })));
        assert_eq!((voice.level, voice.mute), (Some(Unit { id: 10, channels: 1 }), Some(Unit { id: 10, channels: 1 })));
        // The choice stands on what the mixer has made, which is its second input.
        assert_eq!((&ears.choices[..], &voice.choices[..]), (&[(15, 2)][..], &[][..]));
        let [first, second] = &ears.settings[..] else { panic!("{ears:?}") };
        assert_eq!((first.bits, first.sync, first.feedback.unwrap().address), (24, Sync::Device, 0x81));
        assert_eq!((second.bits, second.sync, second.feedback), (16, Sync::Adaptive, None));
        assert!(first.takes_rate && second.takes_rate);
        assert!(first.rates.has(44_100) && first.rates.has(48_000) && !first.rates.has(45_000));
        assert!(second.rates.has(45_000) && !second.rates.has(7_999) && !second.rates.has(48_001));
        assert_eq!((voice.settings[0].channels, voice.settings[0].endpoint.address), (1, 0x82));
    }

    #[test]
    fn a_converter_of_version_2() {
        let function = found(&converter(), Speed::High).unwrap();
        assert_eq!((function.version, function.interfaces()), (Version::Two, vec![0, 1]));
        let [path] = &function.outputs[..] else { panic!("{function:?}") };
        assert_eq!((path.place, path.clock), (Place::LineOut, Some(40)));
        assert_eq!((path.level, path.mute), (Some(Unit { id: 10, channels: 1 }), Some(Unit { id: 10, channels: 1 })));
        let forms: Vec<_> = path.settings.iter().map(|one| (one.number, one.bits, one.layout.frame_bytes())).collect();
        assert_eq!(forms, [(1, 24, 8), (2, 16, 4)]);
        assert_eq!((path.settings[0].packets_per_second, path.settings[0].packet_bytes), (8000, 512));
        assert_eq!(path.settings[0].feedback.unwrap().address, 0x81);
        // The same interfaces without the word that they belong together.
        let mut alone = converter();
        alone[10] = 0x55;
        assert_eq!(found(&alone, Speed::High), Some(function));
        // Version 3 is not known, and neither is a device without anything that controls.
        let changed = |from: usize, to: u8| {
            let mut changed = of_qemu();
            changed[from] = to;
            found(&changed, Speed::Full)
        };
        assert_eq!((changed(16, PROTOCOL_3), changed(15, STREAMING)), (None, None));
        assert_eq!(changed(16, 0).unwrap().outputs.len(), 1);
    }

    /// A device that answers what it is asked, out of a table, and writes down what it is
    /// told.
    #[derive(Default)]
    struct Made {
        /// By the request, its value and its index.
        answers: BTreeMap<(u8, u16, u16), Vec<u8>>,
        told: Vec<(u8, u8, u16, u16, Vec<u8>)>,
        refuses: Option<(u8, u16, u16)>,
    }

    impl Made {
        fn with(answers: &[(u8, u16, u16, &[u8])]) -> Self {
            let answers = answers.iter().map(|&(request, value, index, answer)| ((request, value, index), answer.to_vec()));
            Self { answers: answers.collect(), ..Self::default() }
        }
    }

    impl Wire for Made {
        fn ask(&mut self, question: Setup, answer: &mut [u8]) -> Option<usize> {
            assert!(question.is_in() && usize::from(question.length) == answer.len());
            let known = self.answers.get(&(question.request, question.value, question.index))?;
            let length = known.len().min(answer.len());
            answer[..length].copy_from_slice(&known[..length]);
            Some(length)
        }

        fn tell(&mut self, request: Setup, data: &[u8]) -> bool {
            assert!(!request.is_in() && usize::from(request.length) == data.len());
            self.told.push((request.request_type, request.request, request.value, request.index, data.to_vec()));
            self.refuses != Some((request.request, request.value, request.index))
        }
    }

    fn speaker(configuration: &[u8], speed: Speed, wire: &mut Made) -> Option<Speaker> {
        let function = found(configuration, speed)?;
        Speaker::new(&function, function.outputs.first()?, wire)
    }

    #[test]
    fn a_volume_for_each_side() {
        // From -20 dB to 10, in steps of one.
        let mut wire = Made::with(&[
            (GET_MIN, 0x0201, 0x0200, &(-20_i16 * 256).to_le_bytes()),
            (GET_MAX, 0x0201, 0x0200, &(10_i16 * 256).to_le_bytes()),
            (GET_RES, 0x0201, 0x0200, &256_i16.to_le_bytes()),
        ]);
        let mut speaker = speaker(&of_qemu(), Speed::Full, &mut wire).unwrap();
        assert_eq!(speaker.way(), Way { setting: 0, rate: 48_000 });
        assert!(speaker.has_level());
        // It is not mute, whatever it was before.
        assert_eq!(wire.told, [(0x21, SET_CUR, 0x0100, 0x0200, vec![0])]);
        let mut level = |percent, is_muted| {
            wire.told.clear();
            let gain = speaker.set_level(&mut wire, percent, is_muted);
            let volumes: Vec<i16> = wire.told.iter().map(|told| i16::from_le_bytes([told.4[0], told.4[1]])).collect();
            assert!(wire.told.iter().map(|told| told.2).eq([0x0201, 0x0202].into_iter().take(volumes.len())));
            (gain, volumes)
        };
        // All of it is what the sound is, not more.
        assert_eq!(level(100, false), (Gain::FULL, vec![0, 0]));
        // 19.7 dB less, to the nearest step.
        assert_eq!(level(61, false), (Gain::FULL, vec![-20 * 256; 2]));
        assert_eq!(level(70, false), (Gain::FULL, vec![-15 * 256; 2]));
        // It cannot be quieter: the mixer does the other 30.
        let (gain, volumes) = level(1, false);
        assert_eq!(volumes, [-20 * 256; 2]);
        assert!((gain.parts() as i32 - level::gain(41).parts() as i32).abs() < 60, "{gain:?}");
        // Silence is made by the mixer alone.
        assert_eq!((level(0, false), level(50, true)), ((Gain::SILENT, vec![]), (Gain::SILENT, vec![])));
        // It does not do it for once. The mixer does, and the next time it is told again.
        wire.refuses = Some((SET_CUR, 0x0202, 0x0200));
        assert_eq!(speaker.set_level(&mut wire, 50, false), level::gain(50));
        wire.refuses = None;
        wire.told.clear();
        assert_eq!(speaker.set_level(&mut wire, 100, false), Gain::FULL);
        assert_eq!(volumes_told(&wire), [(0x0201, 0), (0x0202, 0)]);
    }

    /// The volumes that a device was told, and for which channel.
    fn volumes_told(wire: &Made) -> Vec<(u16, i16)> {
        wire.told.iter().map(|told| (told.2, i16::from_le_bytes([told.4[0], told.4[1]]))).collect()
    }

    /// It says that both of its sides can be told how loud to be, and the right one cannot. The
    /// left one is as loud as the right one then, and the mixer does it for both.
    #[test]
    fn a_volume_that_only_one_side_has() {
        let mut wire = Made::with(&[
            (GET_MIN, 0x0201, 0x0200, &(-40_i16 * 256).to_le_bytes()),
            (GET_MAX, 0x0201, 0x0200, &(-2_i16 * 256).to_le_bytes()),
            (GET_RES, 0x0201, 0x0200, &256_i16.to_le_bytes()),
        ]);
        let mut speaker = speaker(&of_qemu(), Speed::Full, &mut wire).unwrap();
        wire.refuses = Some((SET_CUR, 0x0202, 0x0200));
        wire.told.clear();
        assert_eq!(speaker.set_level(&mut wire, 50, false), level::gain(50));
        assert_eq!(volumes_told(&wire), [(0x0201, -27 * 256), (0x0202, -27 * 256), (0x0201, -2 * 256), (0x0202, -2 * 256)]);
        // It is not told again.
        wire.told.clear();
        assert_eq!(speaker.set_level(&mut wire, 40, false), level::gain(40));
        assert!(wire.told.is_empty() && !speaker.has_level());
    }

    /// Every percent is louder than the one before it, whatever the device says it can do,
    /// and together with the mixer as loud as it should be.
    #[test]
    fn all_volumes_are_in_order() {
        for (least, most, step) in [(-32767, 0, 1), (-12800, 2048, 0x88), (i16::MIN, -1536, 0), (-9472, 0, 128), (-3000, 30000, -7)] {
            let range = Range::new(least, most, step).unwrap();
            let loudness = |percent: u8| {
                let (told, gain) = range.setting(percent);
                assert!(told >= least.max(-32767) && told <= most.min(0));
                f64::from(told) / 256.0 + 20.0 * (f64::from(gain.parts()) / 32768.0).log10()
            };
            for percent in 1..=100 {
                let wanted = f64::from(level::hundredths(percent).unwrap()) / 100.0 + f64::from(most.min(0)) / 256.0;
                assert!((loudness(percent) - wanted).abs() < 0.9, "{percent} % of {range:?}: {} for {wanted}", loudness(percent));
                assert!(percent == 1 || loudness(percent) >= loudness(percent - 1) - 0.01, "{percent} % of {range:?}");
            }
        }
        // Numbers that say nothing.
        for (least, most) in [(0, 0), (10, -10), (-1000, 0), (0, 0x7FFF), (i16::MIN, i16::MIN)] {
            assert_eq!(Range::new(least, most, 1), None);
        }
    }

    #[test]
    fn the_best_form_and_what_needs_less() {
        let mut wire = Made::default();
        let mut speaker = speaker(&headset(), Speed::Full, &mut wire).unwrap();
        // 48,000 in both; 16 bits are what the system has.
        assert_eq!((speaker.way(), speaker.setting().number), (Way { setting: 1, rate: 48_000 }, 2));
        assert!(!speaker.has_level());
        // The choice was told, and that it is not mute.
        assert_eq!(wire.told, [(0x21, SET_CUR, 0, 0x0F00, vec![2]), (0x21, SET_CUR, 0x0100, 0x0900, vec![0])]);
        wire.told.clear();
        assert_eq!(speaker.before_setting(&mut wire), 48_000);
        assert!(wire.told.is_empty());
        speaker.after_setting(&mut wire);
        assert_eq!(wire.told, [(0x22, SET_CUR, 0x0100, 0x0001, vec![0x80, 0xBB, 0])]);
        // The other one takes more of the bus.
        assert!(!speaker.need_less() && speaker.setting().number == 2);

        // One with 24 bits first, because it is the only one with two channels.
        let mut mono = headset();
        let at = mono.windows(7).position(|part| part == [14, 0x24, 2, 1, 2, 2, 16]).unwrap();
        mono[at + 4] = 1;
        let function = found(&mono, Speed::Full).unwrap();
        let mut speaker = Speaker::new(&function, &function.outputs[0], &mut Made::default()).unwrap();
        assert_eq!((speaker.setting().number, speaker.setting().channels), (1, 2));
        let best = speaker.way();
        assert!(speaker.need_less());
        assert_eq!((speaker.setting().number, speaker.setting().channels), (2, 1));
        assert!(!speaker.need_less() && speaker.setting().number == 2);
        // The next time there may be room for the best one again.
        speaker.want_best();
        assert_eq!((speaker.way(), speaker.setting().number), (best, 1));
        assert!(speaker.need_less() && speaker.way() != best);
    }

    #[test]
    fn rates_that_are_liked() {
        let best = |rates: &Rates| rates.liked().next();
        assert_eq!(best(&Rates::of(&[8_000, 44_100, 96_000])), Some(44_100));
        assert_eq!(best(&Rates::of(&[96_000, 32_000])), Some(96_000));
        assert_eq!(best(&Rates::of(&[37_800])), Some(37_800));
        assert_eq!(best(&Rates::of(&[0, 3_000, 1_000_000])), None);
        assert_eq!(best(&Rates::default()), None);
        let in_steps = Rates(vec![Span { least: 8_000, most: 50_000, step: 4_100 }]);
        assert!(in_steps.has(8_000) && in_steps.has(12_100) && !in_steps.has(12_000));
        // A span that ends before it begins has nothing in it.
        assert!(!Rates(vec![Span { least: 48_000, most: 44_100, step: 0 }]).has(48_000));
        // 48,000 frames of two channels and 24 bits do not go into packets of 192 bytes.
        let mut small = headset();
        let at = small.windows(3).position(|part| part == [9, 5, 1]).unwrap();
        small[at + 4..at + 6].copy_from_slice(&[192, 0]);
        let function = found(&small, Speed::Full).unwrap();
        assert!(!function.outputs[0].settings[0].has_room_for(48_000));
        assert!(function.outputs[0].settings[0].has_room_for(32_000));
    }

    /// The answer of a clock that has these rates.
    fn spans(rates: &[u32]) -> Vec<u8> {
        let one = |rate: &u32| [rate.to_le_bytes(), rate.to_le_bytes(), [0; 4]].concat();
        [&(rates.len() as u16).to_le_bytes()[..], &rates.iter().flat_map(one).collect::<Vec<_>>()].concat()
    }

    #[test]
    fn the_clock_of_version_2() {
        let volume = [&[1, 0][..], &(-100_i16 * 256).to_le_bytes(), &0_i16.to_le_bytes(), &128_i16.to_le_bytes()].concat();
        let rates = spans(&[44_100, 48_000, 96_000]);
        let answers: [(u8, u16, u16, &[u8]); 4] = [
            (CUR, CLOCK_CHOICE, 0x2800, &[1]),
            (RANGE, CLOCK_RATE, 0x2900, &rates),
            (CUR, CLOCK_RATE, 0x2900, &48_000_u32.to_le_bytes()),
            (RANGE, 0x0200, 0x0A00, &volume),
        ];
        let mut wire = Made::with(&answers);
        let mut converter_speaker = speaker(&converter(), Speed::High, &mut wire).unwrap();
        assert_eq!((converter_speaker.setting().number, converter_speaker.way().rate), (2, 48_000));
        assert_eq!(wire.told, [(0x21, CUR, 0x0100, 0x0A00, vec![0])]);
        wire.told.clear();
        assert_eq!(converter_speaker.before_setting(&mut wire), 48_000);
        converter_speaker.after_setting(&mut wire);
        assert_eq!(wire.told, [(0x21, CUR, 0x0100, 0x2900, 48_000_u32.to_le_bytes().to_vec())]);
        wire.told.clear();
        assert_eq!(converter_speaker.set_level(&mut wire, 50, false), Gain::FULL);
        // 25.26 dB below, in steps of half a decibel.
        assert_eq!(wire.told, [(0x21, CUR, 0x0200, 0x0A00, (-25_i16 * 256 - 128).to_le_bytes().to_vec())]);

        // A clock that goes on at another rate than it was told is believed, if that can be.
        wire.answers.insert((CUR, CLOCK_RATE, 0x2900), 44_100_u32.to_le_bytes().to_vec());
        assert_eq!(converter_speaker.before_setting(&mut wire), 44_100);
        wire.answers.insert((CUR, CLOCK_RATE, 0x2900), 0_u32.to_le_bytes().to_vec());
        assert_eq!(converter_speaker.before_setting(&mut wire), 48_000);

        // The other clock comes from outside: it cannot be told, and has the rate it has.
        let other = 96_000_u32.to_le_bytes();
        let mut wire = Made::with(&[(CUR, CLOCK_CHOICE, 0x2800, &[2]), (CUR, CLOCK_RATE, 0x2A00, &other), (RANGE, CLOCK_RATE, 0x2A00, &rates)]);
        let outside = speaker(&converter(), Speed::High, &mut wire).unwrap();
        assert_eq!(outside.way().rate, 96_000);
        wire.told.clear();
        assert_eq!(outside.before_setting(&mut wire), 96_000);
        assert!(wire.told.is_empty());

        // One that says nothing about its rates cannot be used, and one whose choice is none
        // has its first clock.
        assert!(speaker(&converter(), Speed::High, &mut Made::default()).is_none());
        let mut wire = Made::with(&[answers[1], (CUR, CLOCK_CHOICE, 0x2800, &[9])]);
        assert!(speaker(&converter(), Speed::High, &mut wire).is_some());
    }

    /// Answers whatever comes to its mind.
    struct Raving(u32);

    impl Raving {
        fn next(&mut self) -> u32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 17;
            self.0 ^= self.0 << 5;
            self.0
        }
    }

    impl Wire for Raving {
        fn ask(&mut self, _question: Setup, answer: &mut [u8]) -> Option<usize> {
            answer.fill_with(|| self.next() as u8);
            match self.next() % 4 {
                0 => None,
                1 => Some(self.next() as usize % (answer.len() + 1)),
                // More than there is room for.
                2 => Some(answer.len() + 100),
                _ => Some(answer.len()),
            }
        }

        fn tell(&mut self, _request: Setup, _data: &[u8]) -> bool {
            self.next().is_multiple_of(2)
        }
    }

    /// Does with a device all that a driver does.
    fn use_it(configuration: &[u8], speed: Speed, wire: &mut Raving) {
        let Some(function) = found(configuration, speed) else {
            return;
        };
        for path in &function.outputs {
            let Some(mut speaker) = Speaker::new(&function, path, wire) else {
                continue;
            };
            for percent in [0, 1, 60, 100] {
                speaker.set_level(wire, percent, false);
            }
            loop {
                let rate = speaker.before_setting(wire);
                assert!((LEAST_RATE..=MOST_RATE).contains(&rate) && speaker.setting().has_room_for(rate));
                speaker.after_setting(wire);
                if !speaker.need_less() {
                    break;
                }
            }
        }
    }

    /// Cut off at every byte, and with any byte changed: nothing is read outside of it, and
    /// everything ends.
    #[test]
    fn descriptors_that_are_damaged() {
        let mut wire = Raving(0x1234_5678);
        for (whole, speed) in [(of_qemu(), Speed::Full), (headset(), Speed::Full), (converter(), Speed::High)] {
            for length in 0..whole.len() {
                use_it(&whole[..length], speed, &mut wire);
            }
            for at in 0..whole.len() {
                for value in 0..=u8::MAX {
                    let mut changed = whole.clone();
                    changed[at] = value;
                    use_it(&changed, speed, &mut wire);
                }
            }
            for _ in 0..200_000 {
                let mut changed = whole.clone();
                for _ in 0..1 + wire.next() % 8 {
                    let at = wire.next() as usize % changed.len();
                    changed[at] = wire.next() as u8;
                }
                use_it(&changed, speed, &mut wire);
            }
        }
    }

    /// A device that says as much as it may, and all of it to make work: many streams, many
    /// terminals, and units between them that have all the others as their sources. Whoever
    /// plugs it in does not have the system stand still for it.
    #[test]
    fn a_device_that_makes_work() {
        const STREAMS: u8 = 100;
        // No unit leads to it.
        const LINK: u8 = 255;
        let streams: Vec<u8> = (1..=STREAMS).collect();
        let mut body = vec![interface(0, 0, CONTROL, 0, 0).to_vec()];
        body.push([&[8 + STREAMS, 0x24, 1, 0, 1, 0, 0, STREAMS], &streams[..]].concat());
        body.push(vec![12, 0x24, 2, LINK, 1, 1, 0, 2, 3, 0, 0, 0]);
        for unit in 2..30 {
            let sources: Vec<u8> = (0..249).map(|at| at ^ unit).collect();
            body.push([&[254, 0x24, 4, unit, 249], &sources[..]].concat());
        }
        for terminal in 0..500_u16 {
            body.push(vec![9, 0x24, 3, 30 + (terminal % 220) as u8, 1, 3, 0, 2 + (terminal % 28) as u8, 0]);
        }
        for &stream in &streams {
            body.push(interface(stream, 1, STREAMING, 0, 1).to_vec());
            body.push(vec![7, 0x24, 1, LINK, 1, 1, 0]);
            body.push(vec![11, 0x24, 2, 1, 2, 2, 16, 1, 0x80, 0xBB, 0]);
            body.push(vec![7, 5, 1, 9, 192, 0, 1]);
        }
        let whole = configuration(STREAMS + 1, &body.iter().map(Vec::as_slice).collect::<Vec<_>>());
        assert!((14_000..configuration::MAX_CONFIGURATION_BYTES).contains(&whole.len()));
        let began = std::time::Instant::now();
        let function = found(&whole, Speed::Full).unwrap();
        // It was a minute before each unit was found by its number at once, and before the
        // streams had an end; now it is a second at the most, however slow this computer is.
        assert!(began.elapsed().as_secs() < 10, "{:?}", began.elapsed());
        assert_eq!((function.outputs.len(), function.interfaces().len()), (MOST_PATHS, MOST_PATHS + 1));
        // What one of them keeps does not have the others in it.
        let speaker = Speaker::new(&function, &function.outputs[0], &mut Made::default()).unwrap();
        assert!(speaker.function.outputs.is_empty() && speaker.function.inputs.is_empty());
    }

    /// Units that lead to each other in a circle, and clocks that do.
    #[test]
    fn units_in_a_circle() {
        let mut circle = headset();
        let at = circle.windows(5).position(|part| part == [12, 0x24, 2, 1, 1]).unwrap();
        // The terminal of the computer is gone, and the choice leads to itself.
        circle[at + 2] = 0xFF;
        let at = circle.windows(7).position(|part| part == [8, 0x24, 5, 15, 2, 10, 14]).unwrap();
        circle[at + 5] = 15;
        let function = found(&circle, Speed::Full).unwrap();
        // It can still be played on, without a name and without a volume.
        assert_eq!((function.outputs[0].place, function.outputs[0].level), (Place::LineOut, None));

        let mut circle = converter();
        let at = circle.windows(6).position(|part| part == [9, 0x24, 0x0B, 40, 2, 41]).unwrap();
        circle[at + 5] = 40;
        let mut wire = Made::with(&[(CUR, CLOCK_CHOICE, 0x2800, &[1])]);
        assert!(speaker(&circle, Speed::High, &mut wire).is_none());
    }
}
