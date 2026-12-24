//! What is in a codec, and the way a sound takes through it.
//!
//! A codec is a net of *nodes*: converters, which make a voltage out of
//! numbers or the other way round, mixers, switches, and the pins with what is
//! soldered to them. Every maker connects them as he likes, and the maker of the
//! computer decides what hangs on which pin. Nothing says "for the loudspeaker
//! use converter 2": that has to be found out.
//!
//! * [`read`] asks the codec for all its nodes and what leads to what: the
//!   [`Graph`].
//! * [`routes`] finds, for everything that can be heard with or spoken into, the
//!   shortest way to a converter: a [`Route`].
//! * [`silence`] says what the codec has to be told at the start so that nothing
//!   is heard, [`commands`] so that sound takes one way and no other, and
//!   [`LevelAt::command`] how loud it should be.
//!
//! The codec itself is behind the trait [`Ask`]. So all of this can be tried
//! with the answers of a codec that is not there.
//!
//! What a codec says can be wrong. Nodes that do not exist, that lead back to
//! themselves or to nothing, and lists longer than any real one are in the
//! tests. They cost a way that could have been found, and nothing else.

use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::fmt;

use duffos_lang::t;

use crate::hda::{END_OF_NODES, Formats, verb};
use crate::level;

/// A codec that can be asked.
pub trait Ask {
    /// Sends a verb to a node and waits for the answer. `None` if there is none;
    /// whoever waits decides for how long, and whether to ask again.
    fn ask(&mut self, node: u8, verb: u32) -> Option<u32>;
}

/// Why nothing is known about a codec.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// It did not answer when this node was asked.
    Silent { node: u8 },
    /// It answers, but nothing in it has to do with sound: a modem.
    NoSound,
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Silent { node } => write!(f, "node {node:#04x} does not answer"),
            Self::NoSound => f.write_str("it has no part for sound"),
        }
    }
}

/// What a node is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Makes a voltage out of numbers.
    Dac,
    /// Makes numbers out of a voltage.
    Adc,
    /// Adds up all its inputs.
    Mixer,
    /// Takes one of its inputs.
    Selector,
    Pin,
    /// Gives power to those that stand in its list of inputs.
    Power,
    /// A wheel for the volume on the case.
    Knob,
    Beep,
    /// Something of the maker, or a kind that did not exist yet.
    Other,
}

/// What a node can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Caps(pub u32);

impl Caps {
    const fn has(self, bit: u32) -> bool {
        self.0 >> bit & 1 != 0
    }

    pub const fn kind(self) -> Kind {
        match self.0 >> 20 & 0xF {
            0x0 => Kind::Dac,
            0x1 => Kind::Adc,
            0x2 => Kind::Mixer,
            0x3 => Kind::Selector,
            0x4 => Kind::Pin,
            0x5 => Kind::Power,
            0x6 => Kind::Knob,
            0x7 => Kind::Beep,
            _ => Kind::Other,
        }
    }

    pub const fn is_stereo(self) -> bool {
        self.has(0)
    }

    /// Whether it says by itself when something changes, such as a plug in a
    /// socket.
    pub const fn can_report(self) -> bool {
        self.has(7)
    }

    /// Whether it carries numbers and no voltage: S/PDIF, HDMI, and microphones
    /// with a converter of their own.
    pub const fn is_digital(self) -> bool {
        self.has(9)
    }

    /// Whether it can be put to sleep alone.
    pub const fn has_power(self) -> bool {
        self.has(10)
    }
}

/// An amplifier. Its steps are all of the same size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Amp {
    /// The highest step; the lowest is 0. With 0 it has nothing to set.
    pub steps: u8,
    /// The step that leaves the sound as it is.
    pub zero_db: u8,
    /// How much a step is, in quarters of a decibel.
    pub quarter_db: u8,
    pub can_mute: bool,
}

impl Amp {
    const fn new(caps: u32) -> Self {
        let steps = (caps >> 8 & 0x7F) as u8;
        let zero_db = (caps & 0x7F) as u8;
        Self {
            steps,
            zero_db: if zero_db < steps { zero_db } else { steps },
            quarter_db: (caps >> 16 & 0x7F) as u8 + 1,
            can_mute: caps >> 31 != 0,
        }
    }
}

/// What a pin leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Place {
    Speaker,
    Headphones,
    LineOut,
    Microphone,
    LineIn,
    /// S/PDIF, HDMI and the like.
    Digital,
    /// A CD drive, a telephone, and what has no name.
    Other,
}

impl Place {
    pub const ALL: [Self; 7] =
        [Self::Speaker, Self::Headphones, Self::LineOut, Self::Microphone, Self::LineIn, Self::Digital, Self::Other];

    /// What it is called, in English: marked for the translators.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Speaker => t!("Speaker"),
            Self::Headphones => t!("Headphones"),
            Self::LineOut => t!("Line output"),
            Self::Microphone => t!("Microphone"),
            Self::LineIn => t!("Line input"),
            Self::Digital => t!("Digital"),
            Self::Other => t!("Other"),
        }
    }
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// How it is connected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    /// A socket: something may be in it, or nothing.
    Jack,
    /// Built in.
    Fixed,
    /// Both at the same pin.
    Both,
    /// Nothing is soldered to the pin.
    None,
}

/// The colour of a socket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Colour {
    Unknown,
    Black,
    Grey,
    Blue,
    Green,
    Red,
    Orange,
    Yellow,
    Purple,
    Pink,
    White,
}

/// What a pin can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PinCaps(pub u32);

impl PinCaps {
    const fn has(self, bit: u32) -> bool {
        self.0 >> bit & 1 != 0
    }

    /// Whether [`verb::SENSE`] is only right after [`verb::LOOK`].
    pub const fn has_to_look(self) -> bool {
        self.has(1)
    }

    /// Whether it knows that something is in the socket.
    pub const fn can_sense(self) -> bool {
        self.has(2)
    }

    pub const fn has_headphone_amplifier(self) -> bool {
        self.has(3)
    }

    pub const fn can_play(self) -> bool {
        self.has(4)
    }

    pub const fn can_record(self) -> bool {
        self.has(5)
    }

    /// HDMI or DisplayPort.
    pub const fn is_for_screens(self) -> bool {
        self.has(7) || self.has(24)
    }

    /// Whether it switches an amplifier outside of the codec.
    pub const fn has_power_amplifier(self) -> bool {
        self.has(16)
    }

    /// The voltage a microphone is fed with, as [`verb::pin`] wants it: 80 % of
    /// the supply if there is a choice, which is what most are made for, or
    /// else the next best.
    const fn microphone_voltage(self) -> u8 {
        const HALF: u8 = 1;
        const EIGHTY: u8 = 4;
        const FULL: u8 = 5;
        if self.has(8 + EIGHTY as u32) {
            EIGHTY
        } else if self.has(8 + HALF as u32) {
            HALF
        } else if self.has(8 + FULL as u32) {
            FULL
        } else {
            0
        }
    }
}

/// A pin, as the maker of the computer has described it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pin {
    /// The description itself: [`verb::CONFIGURATION`].
    pub configuration: u32,
    pub place: Place,
    pub connection: Connection,
    pub colour: Colour,
    pub caps: PinCaps,
    /// Pins with the same number belong together: the sockets for the front, the
    /// back and the sides of one set of loudspeakers. In 0 and 15, each pin is
    /// alone.
    pub association: u8,
    /// The order among them; the front is the lowest.
    pub sequence: u8,
    /// The maker says that the socket cannot tell whether something is in it,
    /// whatever the pin says.
    is_blind: bool,
}

impl Pin {
    const fn new(configuration: u32, caps: PinCaps) -> Self {
        Self {
            configuration,
            place: match configuration >> 20 & 0xF {
                0x0 => Place::LineOut,
                0x1 => Place::Speaker,
                0x2 => Place::Headphones,
                0x4 | 0x5 | 0xC | 0xD => Place::Digital,
                0x8 => Place::LineIn,
                0xA => Place::Microphone,
                _ => Place::Other,
            },
            connection: match configuration >> 30 {
                0 => Connection::Jack,
                1 => Connection::None,
                2 => Connection::Fixed,
                _ => Connection::Both,
            },
            colour: match configuration >> 12 & 0xF {
                0x1 => Colour::Black,
                0x2 => Colour::Grey,
                0x3 => Colour::Blue,
                0x4 => Colour::Green,
                0x5 => Colour::Red,
                0x6 => Colour::Orange,
                0x7 => Colour::Yellow,
                0x8 => Colour::Purple,
                0x9 => Colour::Pink,
                0xE => Colour::White,
                _ => Colour::Unknown,
            },
            caps,
            association: (configuration >> 4 & 0xF) as u8,
            sequence: (configuration & 0xF) as u8,
            is_blind: configuration >> 8 & 1 != 0,
        }
    }

    /// The [`Pin::set`] of those that belong to no other.
    const ALONE: u8 = 15;

    /// Which pins belong together. Zero is not allowed as an association, but
    /// there are computers that have it.
    const fn set(&self) -> u8 {
        if self.association == 0 { Self::ALONE } else { self.association }
    }

    /// Lets the sound out at a pin, or in.
    fn using(&self, id: u8, is_output: bool) -> impl Iterator<Item = (u8, u32)> + use<> {
        let control = match self.place {
            Place::Headphones if is_output && self.caps.has_headphone_amplifier() => verb::PIN_OUT | verb::PIN_HEADPHONES,
            _ if is_output => verb::PIN_OUT,
            Place::Microphone => verb::PIN_IN | self.caps.microphone_voltage(),
            _ => verb::PIN_IN,
        };
        let outside = (is_output && self.caps.has_power_amplifier()).then_some(verb::POWER_AMPLIFIER_ON);
        [verb::pin(control)].into_iter().chain(outside).map(move |verb| (id, verb))
    }

    /// Whether it says that something is in its socket. If there is something
    /// built in at the same pin, that is always there.
    const fn detects(&self) -> bool {
        matches!(self.connection, Connection::Jack) && self.caps.can_sense() && !self.is_blind
    }
}

/// What it is for whoever looks for it on the case.
impl fmt::Display for Pin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let connection = match self.connection {
            Connection::Jack if self.detects() => "socket",
            Connection::Jack => "socket that cannot tell what is in it",
            Connection::Fixed => "built in",
            Connection::Both => "built in, with a socket",
            Connection::None => "not connected",
        };
        write!(f, "{} ({connection})", self.place)
    }
}

/// One node of the net.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    /// What it is called. Zero is none: that is the codec itself.
    pub id: u8,
    pub kind: Kind,
    pub caps: Caps,
    /// Where its sound comes from, in the order of [`verb::select`]. Zero holds
    /// the place of what cannot be.
    pub inputs: Vec<u8>,
    /// The amplifiers at its inputs, one for each and all alike.
    pub amp_in: Option<Amp>,
    pub amp_out: Option<Amp>,
    /// Only for a pin.
    pub pin: Option<Pin>,
    /// Which forms of sound it takes; only for a converter.
    pub formats: Option<Formats>,
}

/// All that is known about a codec.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Graph {
    /// Who has made it (the upper 16 bits), and which one it is.
    pub vendor: u32,
    pub revision: u32,
    /// Which computer it is in, as its maker counts.
    pub subsystem: u32,
    /// The node that all others belong to.
    pub group: u8,
    /// By their numbers.
    pub nodes: Vec<Node>,
}

/// How many inputs of a node are kept. Real ones have about a dozen.
const MOST_INPUTS: usize = 64;

/// How many inputs can have an amplifier: more do not fit into the verb.
const MOST_AMPLIFIERS: usize = 16;

/// Asks a codec for everything that is needed to use it. This takes some
/// hundred questions.
pub fn read(codec: &mut dyn Ask) -> Result<Graph, Fault> {
    let mut asking = Asking(codec);
    let vendor = asking.parameter(0, verb::VENDOR)?;
    let revision = asking.parameter(0, verb::REVISION)?;
    let mut group = None;
    for node in asking.below(0)? {
        // The upper bits say whether the group can report.
        if asking.parameter(node, verb::FUNCTION)? & 0xFF == verb::SOUND {
            group = Some(node);
            break;
        }
    }
    let group = group.ok_or(Fault::NoSound)?;
    let subsystem = asking.ask(group, verb::SUBSYSTEM)?;
    // What holds for every node that says nothing of its own.
    let common = Common {
        amp_in: asking.parameter(group, verb::AMPLIFIER_IN)?,
        amp_out: asking.parameter(group, verb::AMPLIFIER_OUT)?,
        formats: asking.parameter(group, verb::FORMATS)?,
    };
    let nodes = asking.below(group)?.map(|id| asking.node(id, &common)).collect::<Result<_, _>>()?;
    Ok(Graph { vendor, revision, subsystem, group, nodes })
}

struct Common {
    amp_in: u32,
    amp_out: u32,
    formats: u32,
}

struct Asking<'a>(&'a mut dyn Ask);

impl Asking<'_> {
    fn ask(&mut self, node: u8, verb: u32) -> Result<u32, Fault> {
        self.0.ask(node, verb).ok_or(Fault::Silent { node })
    }

    fn parameter(&mut self, node: u8, which: u8) -> Result<u32, Fault> {
        self.ask(node, verb::parameter(which))
    }

    /// The numbers of the nodes below one. Those that no command could name are
    /// left out: asking them would only be answered by silence, and the codec
    /// would seem to be broken. So is zero, which is the codec.
    fn below(&mut self, node: u8) -> Result<impl Iterator<Item = u8> + use<>, Fault> {
        let answer = self.parameter(node, verb::NODES)?;
        let (first, count) = (answer >> 16 & 0xFF, answer & 0xFF);
        Ok((first.max(1)..(first + count).min(END_OF_NODES.into())).map(|id| id as u8))
    }

    fn node(&mut self, id: u8, common: &Common) -> Result<Node, Fault> {
        let caps = Caps(self.parameter(id, verb::WIDGET)?);
        let kind = caps.kind();
        let has_own_amplifiers = caps.has(3);
        let mut amplifier = |is_there: bool, which: u8, common: u32| {
            is_there
                .then(|| if has_own_amplifiers { self.parameter(id, which) } else { Ok(common) })
                .transpose()
                .map(|caps| caps.map(Amp::new))
        };
        let amp_in = amplifier(caps.has(1), verb::AMPLIFIER_IN, common.amp_in)?;
        let amp_out = amplifier(caps.has(2), verb::AMPLIFIER_OUT, common.amp_out)?;
        let formats = match kind {
            Kind::Dac | Kind::Adc => {
                let own = if caps.has(4) { self.parameter(id, verb::FORMATS)? } else { 0 };
                Some(Formats(if own != 0 { own } else { common.formats }))
            }
            _ => None,
        };
        let pin = match kind {
            Kind::Pin => {
                let caps = PinCaps(self.parameter(id, verb::PIN)?);
                Some(Pin::new(self.ask(id, verb::CONFIGURATION)?, caps))
            }
            _ => None,
        };
        let inputs = if caps.has(8) { self.inputs(id)? } else { Vec::new() };
        Ok(Node { id, kind, caps, inputs, amp_in, amp_out, pin, formats })
    }

    /// The list of inputs. An entry with its highest bit set says "all from the
    /// one before up to me".
    fn inputs(&mut self, id: u8) -> Result<Vec<u8>, Fault> {
        let length = self.parameter(id, verb::INPUTS)?;
        let (bits, length) = (if length & 0x80 != 0 { 16 } else { 8 }, length & 0x7F);
        let mut inputs: Vec<u8> = Vec::new();
        let mut answer = 0;
        for number in 0..length {
            if inputs.len() >= MOST_INPUTS {
                break;
            }
            let place = number % (32 / bits);
            if place == 0 {
                answer = self.ask(id, verb::inputs(number as u8))?;
            }
            let entry = answer >> (place * bits) & ((1 << bits) - 1);
            let is_end = entry >> (bits - 1) != 0;
            // A number that does not fit is that of no node.
            let node = u8::try_from(entry & ((1 << (bits - 1)) - 1)).unwrap_or(0);
            match inputs.last() {
                Some(&first) if is_end && first != 0 && first < node => inputs.extend(first + 1..=node),
                // A range without a beginning, or backwards. What comes behind
                // it could be counted wrongly, so the list ends here.
                _ if is_end => break,
                _ => inputs.push(node),
            }
        }
        inputs.truncate(MOST_INPUTS);
        Ok(inputs)
    }
}

/// A node on the way, and which of its inputs the sound comes in by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    pub node: u8,
    pub input: u8,
}

/// Which of the amplifiers of a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// The one at this input.
    Input(u8),
    Output,
}

impl Direction {
    const fn input(self) -> Option<u8> {
        match self {
            Self::Input(input) => Some(input),
            Self::Output => None,
        }
    }
}

/// The amplifier that makes a sound louder and quieter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LevelAt {
    pub node: u8,
    pub direction: Direction,
    /// The step for 100 %. For what is played it is the one that leaves the
    /// sound as it is, also if the amplifier could do more: that would only
    /// distort it. For what is recorded it is the highest.
    pub highest: u8,
    pub amp: Amp,
}

impl LevelAt {
    /// What to tell which node for a volume in percent. As everywhere, a percent
    /// is always the same number of decibels: see [`level`].
    ///
    /// At 0 % the amplifier is muted. If it cannot be ([`Amp::can_mute`]), it is
    /// only as quiet as it can be, and the sound itself has to be silence.
    pub fn command(&self, percent: u8, is_muted: bool) -> (u8, u32) {
        let below = level::hundredths(percent).filter(|_| !is_muted);
        let step = below.map_or(0, |below| {
            // One step in hundredths of a decibel; to the nearest.
            let size = u32::from(self.amp.quarter_db) * 25;
            let down = (below.unsigned_abs() + size / 2) / size;
            u32::from(self.highest).saturating_sub(down) as u8
        });
        (self.node, verb::amplifier(self.direction.input(), step, below.is_none()))
    }
}

/// The way of a sound between a pin and a converter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    pub pin: u8,
    pub converter: u8,
    /// Against the direction of the sound: from the pin back to the converter,
    /// or from the converter back to the microphone. The one it begins with is
    /// the first, the one it ends at is not among them.
    pub steps: Vec<Step>,
    /// `None` if no amplifier on the way is good enough: then the sound has to be
    /// made quieter before it comes here.
    pub level: Option<LevelAt>,
    /// Whether the socket says that something is in it.
    pub detect: bool,
}

/// Everything a codec can be used for, the best first.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Routes {
    /// Loudspeakers, then headphones, then the sockets for an amplifier.
    pub outputs: Vec<Route>,
    /// Built-in microphones, then those with a plug, then line inputs.
    pub inputs: Vec<Route>,
    /// Pins that play, but only for something that takes numbers: S/PDIF and
    /// screens. There is no way for them.
    pub digital: Vec<u8>,
}

/// The least an amplifier must be able to take away to be used as the volume,
/// in quarters of a decibel. 1 % is 50 dB below 100 %, so with less than 40 the
/// quiet end would be missing.
const LEAST_RANGE: u32 = 160;

impl Graph {
    pub fn node(&self, id: u8) -> Option<&Node> {
        self.nodes.binary_search_by_key(&id, |node| node.id).ok().map(|at| &self.nodes[at])
    }

    /// A node that is a pin.
    pub fn pin(&self, id: u8) -> Option<&Pin> {
        self.node(id)?.pin.as_ref()
    }

    /// The shortest way from every node that is wanted to the one where the
    /// sound comes out, the shortest of all first. Sound only passes through
    /// mixers and selectors.
    fn ways(&self, out: &Node, is_wanted: impl Fn(&Node) -> bool) -> Vec<(u8, Vec<Step>)> {
        // For each node the step that led to it.
        let mut came: [Option<Step>; 256] = [None; 256];
        let mut found = Vec::new();
        let mut waiting = VecDeque::from([out]);
        while let Some(node) = waiting.pop_front() {
            for (input, &from) in node.inputs.iter().enumerate() {
                let has_amplifier = node.amp_in.is_some() && node.kind != Kind::Pin;
                if (has_amplifier && input >= MOST_AMPLIFIERS) || from == out.id || came[usize::from(from)].is_some() {
                    continue;
                }
                let Some(next) = self.node(from) else {
                    continue;
                };
                came[usize::from(from)] = Some(Step { node: node.id, input: input as u8 });
                if is_wanted(next) {
                    found.push(from);
                } else if matches!(next.kind, Kind::Mixer | Kind::Selector) && !next.caps.is_digital() {
                    waiting.push_back(next);
                }
            }
        }
        let way = |end: u8| {
            let before = |step: &Step| came[usize::from(step.node)];
            let mut steps: Vec<Step> = core::iter::successors(came[usize::from(end)], before).collect();
            steps.reverse();
            (end, steps)
        };
        found.into_iter().map(way).collect()
    }

    /// The amplifiers on a way, against the direction of the sound. That of a
    /// microphone is not among them: see [`boost`].
    fn amplifiers(&self, steps: &[Step], end: u8) -> Vec<(u8, Direction, Amp)> {
        let mut found = Vec::new();
        for step in steps {
            let Some(node) = self.node(step.node) else {
                continue;
            };
            // What a converter has at its output is numbers, and what a pin has
            // at its input is only for sound that comes in there.
            let out = node.amp_out.filter(|_| node.kind != Kind::Adc);
            let at_input = node.amp_in.filter(|_| node.kind != Kind::Pin);
            found.extend(out.map(|amp| (node.id, Direction::Output, amp)));
            found.extend(at_input.map(|amp| (node.id, Direction::Input(step.input), amp)));
        }
        let converter = self.node(end).filter(|node| node.kind == Kind::Dac);
        found.extend(converter.and_then(|node| Some((end, Direction::Output, node.amp_out?))));
        found
    }

    fn route(&self, pin: &Node, converter: u8, steps: Vec<Step>) -> Route {
        let is_output = steps.first().is_some_and(|step| step.node == pin.id);
        let level = |(node, direction, amp): (u8, Direction, Amp)| {
            let highest = if is_output { amp.zero_db } else { amp.steps };
            let is_enough = u32::from(highest) * u32::from(amp.quarter_db) >= LEAST_RANGE;
            is_enough.then_some(LevelAt { node, direction, highest, amp })
        };
        let amplifiers = self.amplifiers(&steps, if is_output { converter } else { pin.id });
        Route {
            pin: pin.id,
            converter,
            // Of two alike, the last in the list is the first the sound meets.
            level: amplifiers.into_iter().filter_map(level).max_by_key(|level| level.highest),
            detect: pin.pin.is_some_and(|pin| pin.detects()),
            steps,
        }
    }

    /// Wakes everything on the way.
    fn waking(&self, route: &Route) -> Vec<(u8, u32)> {
        let passed: Vec<u8> = route.steps.iter().map(|step| step.node).chain([route.pin, route.converter]).collect();
        let gives_power = |node: &&Node| node.kind == Kind::Power && node.inputs.iter().any(|id| passed.contains(id));
        let sources = self.nodes.iter().filter(gives_power);
        let nodes = self.nodes.iter().filter(|node| node.caps.has_power() && passed.contains(&node.id));
        let ids = [self.group].into_iter().chain(sources.chain(nodes).map(|node| node.id));
        ids.map(|id| (id, verb::POWER_ON)).collect()
    }

    /// Opens the way, and closes what else leads into it.
    fn setting(&self, route: &Route, is_output: bool) -> Vec<(u8, u32)> {
        let mut told = Vec::new();
        for step in &route.steps {
            let Some(node) = self.node(step.node) else {
                continue;
            };
            if node.kind != Kind::Mixer {
                if node.inputs.len() > 1 {
                    told.push((node.id, verb::select(step.input)));
                }
            } else if node.amp_in.is_some() {
                let others = (0..node.inputs.len().min(MOST_AMPLIFIERS) as u8).filter(|&input| input != step.input);
                told.extend(others.map(|input| (node.id, verb::amplifier(Some(input), 0, true))));
            }
        }
        let end = if is_output { route.converter } else { route.pin };
        for (id, direction, amp) in self.amplifiers(&route.steps, end) {
            let is_level = route.level.is_some_and(|level| (level.node, level.direction) == (id, direction));
            let step = if is_level { 0 } else { amp.zero_db };
            told.push((id, verb::amplifier(direction.input(), step, is_level)));
        }
        if !is_output {
            told.extend(self.node(route.pin).and_then(boost));
        }
        told
    }
}

/// The amplifier at a pin that sound comes in by. What a microphone gives is too
/// little for a converter, so it gets two steps more than nothing, which are
/// 20 dB in most codecs. What comes from another device is loud enough.
fn boost(node: &Node) -> Option<(u8, u32)> {
    let (amp, pin) = (node.amp_in?, node.pin.as_ref()?);
    let more = if pin.place == Place::Microphone { 2 } else { 0 };
    Some((node.id, verb::amplifier(Some(0), (amp.zero_db + more).min(amp.steps), false)))
}

/// Finds out what a codec can be used for, and the way for each.
pub fn routes(graph: &Graph) -> Routes {
    let digital = pins(graph, |node, pin| (node.caps.is_digital() && pin.caps.can_play()).then_some(node.id));
    Routes {
        outputs: outputs(graph),
        inputs: inputs(graph),
        digital: digital.into_iter().map(|(node, _)| node.id).collect(),
    }
}

/// The pins something hangs on, in the order of what `rank` says, and without
/// those it says nothing about.
fn pins<Rank: Ord>(graph: &Graph, rank: impl Fn(&Node, &Pin) -> Option<Rank>) -> Vec<(&Node, &Pin)> {
    let mut ranked = Vec::new();
    for node in &graph.nodes {
        let Some(pin) = node.pin.as_ref().filter(|pin| pin.connection != Connection::None) else {
            continue;
        };
        ranked.extend(rank(node, pin).map(|rank| ((rank, pin.set(), pin.sequence), (node, pin))));
    }
    ranked.sort_by(|a, b| a.0.cmp(&b.0));
    ranked.into_iter().map(|(_, pin)| pin).collect()
}

fn outputs(graph: &Graph) -> Vec<Route> {
    let pins = pins(graph, |node, pin| {
        let is_known = matches!(pin.place, Place::Speaker | Place::Headphones | Place::LineOut);
        (is_known && pin.caps.can_play() && !node.caps.is_digital()).then_some(pin.place)
    });
    let is_converter = |node: &Node| node.kind == Kind::Dac && !node.caps.is_digital();
    let ways = pins.into_iter().map(|(node, pin)| (node, pin, graph.ways(node, is_converter)));
    let mut found: Vec<_> = ways.filter(|(.., ways)| !ways.is_empty()).collect();
    // Of the sockets of one set only the front is used: there are two channels.
    found.dedup_by(|(_, later, _), (_, first, _)| {
        later.place == first.place && later.set() == first.set() && first.set() != Pin::ALONE
    });

    // Those that have the least choice choose first. So each gets a converter of
    // its own if there are enough, except in nets where one would have to give
    // way later. Sharing one is no fault: only one output is used at a time.
    let mut order: Vec<usize> = (0..found.len()).collect();
    order.sort_by_key(|&at| found[at].2.len());
    let mut taken = Vec::new();
    let mut routes = Vec::new();
    for at in order {
        let (node, _, ways) = &found[at];
        let own = ways.iter().find(|(converter, _)| !taken.contains(converter));
        if let Some((converter, steps)) = own.or(ways.first()) {
            taken.push(*converter);
            routes.push((at, graph.route(node, *converter, steps.clone())));
        }
    }
    routes.sort_by_key(|route| route.0);
    routes.into_iter().map(|route| route.1).collect()
}

fn inputs(graph: &Graph) -> Vec<Route> {
    let pins = pins(graph, |_, pin| {
        let is_known = matches!(pin.place, Place::Microphone | Place::LineIn);
        (is_known && pin.caps.can_record()).then_some((pin.place, pin.connection == Connection::Jack))
    });
    let converters = graph.nodes.iter().filter(|node| node.kind == Kind::Adc && !node.caps.is_digital());
    let ways: Vec<_> = converters.map(|converter| (converter.id, graph.ways(converter, |node| node.kind == Kind::Pin))).collect();
    let route = |(pin, _): (&Node, &Pin)| {
        let to_pin = ways.iter().flat_map(|(converter, ways)| ways.iter().map(move |(end, steps)| (converter, end, steps)));
        let (&converter, _, steps) = to_pin.filter(|(_, end, _)| **end == pin.id).min_by_key(|(_, _, steps)| steps.len())?;
        Some(graph.route(pin, converter, steps.clone()))
    };
    pins.into_iter().filter_map(route).collect()
}

/// Where a sound goes if nobody has said anything: which of several places, each with
/// how it is connected and whether something is in its socket, if that is known.
///
/// What somebody has plugged in is what he wants to hear with, headphones first. If there
/// is nothing, it is what is built in, then a socket that cannot tell, and at last one that
/// says it is empty.
pub fn preferred(places: impl IntoIterator<Item = (Place, Connection, Option<bool>)>) -> Option<usize> {
    let rank = |(place, connection, is_plugged): (Place, Connection, Option<bool>)| match (is_plugged, connection) {
        (Some(true), _) if place == Place::Headphones => 0,
        (Some(true), _) => 1,
        (_, Connection::Fixed | Connection::Both) => 2,
        (None, _) => 3,
        (Some(false), _) => 4,
    };
    // The first of those that are as good as each other.
    places.into_iter().enumerate().min_by_key(|(_, place)| rank(*place)).map(|(at, _)| at)
}

/// What a codec has to be told before the first of its ways is used, and again
/// after every reset: that it wakes up, and that all of its pins are off.
///
/// What a pin does when power comes is up to the maker of the codec; many play
/// by themselves. That would be heard at the pins no way begins at, such as the
/// sockets for the back and the sides or a second loudspeaker, whenever they
/// hang on the same converter as the pin that is used.
pub fn silence(graph: &Graph) -> Vec<(u8, u32)> {
    let pins = graph.nodes.iter().filter(|node| node.pin.is_some());
    [(graph.group, verb::POWER_ON)].into_iter().chain(pins.flat_map(closing)).collect()
}

/// Switches a pin off, so that nothing goes out or comes in.
fn closing(pin: &Node) -> impl Iterator<Item = (u8, u32)> + use<> {
    let muted = pin.amp_out.filter(|amp| amp.can_mute).map(|_| verb::amplifier(None, 0, true));
    let id = pin.id;
    muted.into_iter().chain([verb::pin(0)]).map(move |verb| (id, verb))
}

/// What to do with a way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Use {
    /// Sound takes it from now on. The amplifier for the level is as quiet as it
    /// can be until [`LevelAt::command`] tells it something else.
    On,
    /// Nothing is heard there any more.
    Silent,
}

/// What a codec has to be told, in this order: a node and a verb each. Which
/// stream the converter takes, and in which form, is not among them; that is up
/// to the driver, and so is the time a codec needs to wake up.
///
/// The ways of a loudspeaker and of headphones often have nodes in common. So
/// the old one has to be made silent before the new one is used. All the other
/// pins are off since [`silence`].
pub fn commands(graph: &Graph, route: &Route, use_it: Use) -> Vec<(u8, u32)> {
    let Some(node) = graph.node(route.pin) else {
        return Vec::new();
    };
    match use_it {
        // Only the pin, because the rest may be on another way as well. Its
        // switch for the amplifier outside of the codec stays, too: in many
        // codecs all pins have one and the same wire for that.
        Use::Silent => closing(node).collect(),
        Use::On => {
            let is_output = route.steps.first().is_some_and(|step| step.node == route.pin);
            let mut told = graph.waking(route);
            told.extend(graph.setting(route, is_output));
            told.extend(node.pin.iter().flat_map(|pin| pin.using(node.id, is_output)));
            told
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_of_nodes() {
        use Kind::{Adc, Beep, Dac, Knob, Mixer, Other, Pin, Power, Selector};
        let kinds = (0..16).map(|kind| Caps(kind << 20).kind()).collect::<Vec<_>>();
        assert_eq!(kinds[..9], [Dac, Adc, Mixer, Selector, Pin, Power, Knob, Beep, Other]);
        assert!(kinds[9..].iter().all(|&kind| kind == Other));
    }

    #[test]
    fn what_a_pin_leads_to() {
        // The loudspeaker of a laptop: built in, the first of the first set.
        let pin = |configuration: u32, caps: u32| Pin::new(configuration, PinCaps(caps));
        let speaker = pin(0x9017_0110, 0);
        assert_eq!((speaker.place, speaker.connection, speaker.colour), (Place::Speaker, Connection::Fixed, Colour::Unknown));
        assert_eq!((speaker.association, speaker.sequence, speaker.is_blind), (1, 0, true));
        let places = (0..16).map(|place| pin(place << 20, 0).place).collect::<Vec<_>>();
        use Place::{Digital, Headphones, LineIn, LineOut, Microphone, Other, Speaker};
        assert_eq!(places[..8], [LineOut, Speaker, Headphones, Other, Digital, Digital, Other, Other]);
        assert_eq!(places[8..], [LineIn, Other, Microphone, Other, Digital, Digital, Other, Other]);
        let connections = [0, 1, 2, 3].map(|connection| pin(connection << 30, 0).connection);
        assert_eq!(connections, [Connection::Jack, Connection::None, Connection::Fixed, Connection::Both]);
        let colours = (0..16).map(|colour| pin(colour << 12, 0).colour).collect::<Vec<_>>();
        use Colour::{Black, Blue, Green, Grey, Orange, Pink, Purple, Red, Unknown, White, Yellow};
        assert_eq!(colours[..8], [Unknown, Black, Grey, Blue, Green, Red, Orange, Yellow]);
        assert_eq!(colours[8..], [Purple, Pink, Unknown, Unknown, Unknown, Unknown, White, Unknown]);
    }

    #[test]
    fn where_a_sound_goes() {
        use super::Connection::{Both, Fixed, Jack};
        use super::Place::{Headphones, LineOut, Speaker};
        let laptop = |headphones| preferred([(Speaker, Fixed, None), (Headphones, Jack, headphones)]);
        assert_eq!((laptop(Some(false)), laptop(Some(true)), laptop(None)), (Some(0), Some(1), Some(0)));
        // A desktop computer: a small loudspeaker in the case, a socket at the front and one
        // at the back.
        let desktop = |front, back| preferred([(Speaker, Fixed, None), (Headphones, Jack, front), (LineOut, Jack, back)]);
        assert_eq!(desktop(Some(false), Some(false)), Some(0));
        assert_eq!(desktop(Some(false), Some(true)), Some(2));
        assert_eq!(desktop(Some(true), Some(true)), Some(1));
        assert_eq!(desktop(None, Some(true)), Some(2));
        // Nothing is built in.
        let sockets = |front, back| preferred([(Headphones, Jack, front), (LineOut, Jack, back)]);
        assert_eq!(sockets(Some(false), Some(false)), Some(0));
        assert_eq!(sockets(Some(false), None), Some(1));
        assert_eq!(preferred([(LineOut, Jack, None), (Speaker, Both, None)]), Some(1));
        assert_eq!(preferred([]), None);
    }

    #[test]
    fn pins_in_words() {
        let words = |configuration: u32| Pin::new(configuration, PinCaps(1 << 2)).to_string();
        assert_eq!(words(0x9017_0110), "Speaker (built in)");
        assert_eq!(words(0x0221_1010), "Headphones (socket)");
        assert_eq!(words(0x0101_4110), "Line output (socket that cannot tell what is in it)");
        assert_eq!(words(0xC221_1010), "Headphones (built in, with a socket)");
        assert_eq!(words(0x4111_1111), "Speaker (not connected)");
    }

    /// Only a socket that can tell and may.
    #[test]
    fn sockets_that_tell() {
        const SENSES: u32 = 1 << 2;
        let detects = |configuration: u32, caps: u32| Pin::new(configuration, PinCaps(caps)).detects();
        assert!(detects(0x0221_1010, SENSES));
        assert!(!detects(0x0221_1010, !SENSES));
        assert!(!detects(0x0221_1110, SENSES));
        assert!(!detects(0x9221_1010, SENSES) && !detects(0xC221_1010, SENSES));
    }

    #[test]
    fn what_a_pin_does() {
        let told = |place: u32, caps: u32, is_output: bool| {
            let told = Pin::new(place << 20, PinCaps(caps)).using(7, is_output).collect::<Vec<_>>();
            assert!(told.iter().all(|told| told.0 == 7));
            told.into_iter().map(|told| told.1).collect::<Vec<_>>()
        };
        const HEADPHONES: u32 = 2;
        const MICROPHONE: u32 = 0xA;
        // The amplifier for headphones only for them, and only if it is there.
        assert_eq!(told(HEADPHONES, 1 << 3, true), [0x7_07C0]);
        assert_eq!(told(HEADPHONES, !(1 << 3 | 1 << 16), true), [0x7_0740]);
        assert_eq!(told(1, 1 << 3, true), [0x7_0740]);
        assert_eq!(told(1, 1 << 16, true), [0x7_0740, 0x7_0C02]);
        // The voltage: 80 %, or half, or all; one of the ground is not taken.
        for (voltages, control) in [(0x37, 0x24), (0x17, 0x24), (0x27, 0x21), (0x25, 0x25), (0x05, 0x20), (0x00, 0x20)] {
            assert_eq!(told(MICROPHONE, voltages << 8, false), [0x7_0700 | control], "{voltages:02X}");
        }
        assert_eq!(told(8, 0x3700 | 1 << 16, false), [0x7_0720]);
    }

    #[test]
    fn amplifiers_in_words() {
        assert_eq!(Amp::new(0x8003_4A4A), Amp { steps: 74, zero_db: 74, quarter_db: 4, can_mute: true });
        // One whose 0 dB is above its highest step.
        assert_eq!(Amp::new(0x0000_057F), Amp { steps: 5, zero_db: 5, quarter_db: 1, can_mute: false });
        assert_eq!(Amp::new(u32::MAX), Amp { steps: 127, zero_db: 127, quarter_db: 128, can_mute: true });
    }

    #[test]
    fn steps_for_a_volume() {
        let level = |highest: u8, quarter_db: u8| LevelAt {
            node: 3,
            direction: Direction::Output,
            highest,
            amp: Amp { steps: 127, zero_db: highest, quarter_db, can_mute: true },
        };
        let step = |level: LevelAt, percent: u8| level.command(percent, false).1 & 0xFF;
        // 0.5 dB: nearly one step for each percent.
        let half = level(100, 2);
        assert_eq!([100, 99, 51, 2, 1].map(|percent| step(half, percent)), [100, 99, 50, 1, 0]);
        // Three quarters of a decibel, as many have it.
        let usual = level(87, 3);
        assert_eq!([100, 60, 1].map(|percent| step(usual, percent)), [87, 60, 20]);
        // Too short for 50 dB: it stays at its lowest step.
        assert_eq!([100, 20, 10, 1].map(|percent| step(level(40, 4), percent)), [40, 0, 0, 0]);
        // Nothing is the lowest step and muted.
        for (percent, is_muted) in [(0, false), (60, true), (0, true)] {
            assert_eq!(half.command(percent, is_muted), (3, 0x3_B080));
        }
        assert_eq!(half.command(255, false), half.command(100, false));
    }
}
