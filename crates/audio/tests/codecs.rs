//! Whole codecs, by what they answer: what is found in them, and whether sound
//! would go where it should.
//!
//! The answers are in `tests/dumps`. **Those of QEMU are the numbers QEMU has.
//! The others are made up**, each after another way in which codecs are built;
//! no answer of a real codec is among them, because none was at hand. So these
//! tests show that the ways are found and set as they are meant to be, and not
//! that a loudspeaker makes a sound.

use std::collections::{BTreeMap, BTreeSet};

use duffos_audio::codec::{
    Amp, Ask, Colour, Connection, Direction, Fault, Graph, Kind, Route, Use, commands, read, routes, silence,
};
use duffos_audio::hda::Formats;
use duffos_audio::level;

macro_rules! dump {
    ($name:literal) => {
        Codec::new(include_str!(concat!("dumps/", $name, ".txt")))
    };
}

/// The number of a node has seven bits. With the eighth a command means something
/// else, and nobody answers it.
const NAMED: u8 = 0x80;

/// What a pin does that was never told anything: it plays and records.
const UNTOLD: u8 = 0x60;

/// A codec that answers what is in a dump. It also remembers what it is told,
/// and knows from that what is heard where: [`Codec::heard`]. It works that out
/// from the answers alone and shares no code with what it tests.
#[derive(Default, Clone)]
struct Codec {
    answers: BTreeMap<(u8, u32), u32>,
    /// It falls silent after so many questions.
    patience: Option<usize>,
    asked: usize,
    selected: BTreeMap<u8, usize>,
    /// Node, whether it is at the output, input, side: step and whether muted.
    amplifiers: BTreeMap<(u8, bool, usize, usize), (u8, bool)>,
    awake: BTreeSet<u8>,
    pins: BTreeMap<u8, u8>,
    outside: BTreeSet<u8>,
}

impl Ask for Codec {
    fn ask(&mut self, node: u8, verb: u32) -> Option<u32> {
        assert!(verb < 1 << 20, "{verb:X} is no verb");
        if node >= NAMED {
            return None;
        }
        self.asked += 1;
        if self.patience.is_some_and(|patience| self.asked > patience) {
            return None;
        }
        Some(self.answer(node, verb))
    }
}

impl Codec {
    fn new(dump: &str) -> Self {
        let mut answers = BTreeMap::new();
        for line in dump.lines().filter(|line| !line.starts_with('#')) {
            let mut words = line.split_whitespace();
            let mut number = || u32::from_str_radix(words.next().unwrap(), 16).unwrap();
            let (node, verb, answer) = (number() as u8, number(), number());
            assert_eq!(answers.insert((node, verb), answer), None, "twice: {line}");
        }
        Self { answers, ..Self::default() }
    }

    fn answer(&self, node: u8, verb: u32) -> u32 {
        self.answers.get(&(node, verb)).copied().unwrap_or(0)
    }

    fn parameter(&self, node: u8, which: u32) -> u32 {
        self.answer(node, 0xF_0000 | which)
    }

    fn has(&self, node: u8, bit: u32) -> bool {
        self.parameter(node, 0x09) >> bit & 1 != 0
    }

    fn group(&self) -> u8 {
        (1..=255).find(|&node| self.parameter(node, 0x05) & 0xFF == 1).unwrap()
    }

    fn nodes(&self) -> impl Iterator<Item = u8> {
        let below = self.parameter(self.group(), 0x04);
        let first = below >> 16 & 0xFF;
        (first.max(1)..(first + (below & 0xFF)).min(NAMED.into())).map(|node| node as u8)
    }

    fn inputs(&self, node: u8) -> Vec<u8> {
        if !self.has(node, 8) {
            return Vec::new();
        }
        let length = self.parameter(node, 0x0E);
        let (bits, each) = if length & 0x80 != 0 { (16, 2) } else { (8, 4) };
        let mut inputs = vec![];
        for number in 0..length & 0x7F {
            let entry = self.answer(node, 0xF_0200 | (number / each * each)) >> (number % each * bits) & ((1 << bits) - 1);
            let number = entry & !(1 << (bits - 1));
            let node = if number < 0x100 { number as u8 } else { 0 };
            if entry == number {
                inputs.push(node);
            } else if let Some(&first) = inputs.last().filter(|&&first| first > 0 && first < node) {
                inputs.extend(first + 1..=node);
            } else {
                break;
            }
        }
        inputs.truncate(64);
        inputs
    }

    fn tell(&mut self, (node, verb): (u8, u32)) {
        let value = verb & 0xFF;
        match verb >> 8 {
            0x300..0x400 => {
                let (gain, input) = ((value as u8 & 0x7F, value & 0x80 != 0), (verb >> 8 & 0xF) as usize);
                assert!(verb >> 14 & 3 != 0 && verb >> 12 & 3 != 0, "{verb:X} sets nothing");
                for side in (0..2).filter(|side| verb >> (13 - side) & 1 != 0) {
                    if verb >> 15 & 1 != 0 {
                        self.amplifiers.insert((node, true, 0, side), gain);
                    }
                    if verb >> 14 & 1 != 0 {
                        self.amplifiers.insert((node, false, input, side), gain);
                    }
                }
            }
            0x701 => assert_ne!(self.selected.insert(node, value as usize), Some(usize::MAX)),
            0x705 if value == 0 => assert!(self.awake.insert(node), "{node:02X} was awake"),
            0x707 => assert_ne!(self.pins.insert(node, value as u8), Some(0xFF)),
            0x70C if value == 2 => {
                self.outside.insert(node);
            }
            _ => panic!("nobody should tell {verb:X} to {node:02X}"),
        }
    }

    fn tell_all(&mut self, told: Vec<(u8, u32)>) {
        self.awake.clear();
        told.into_iter().for_each(|told| self.tell(told));
    }

    /// What an amplifier does to a sound, in quarters of a decibel. `None` if it
    /// lets nothing through. One that was never told anything is open, as is
    /// everything else here that could let a wrong sound through.
    fn gain(&self, node: u8, is_out: bool, input: usize, side: usize) -> Option<i32> {
        if !self.has(node, if is_out { 2 } else { 1 }) {
            return Some(0);
        }
        let owner = if self.has(node, 3) { node } else { self.group() };
        let caps = self.parameter(owner, if is_out { 0x12 } else { 0x0D });
        let (zero, steps) = (caps & 0x7F, caps >> 8 & 0x7F);
        let (step, is_muted) = *self.amplifiers.get(&(node, is_out, input, side)).unwrap_or(&(zero.min(steps) as u8, false));
        assert!(u32::from(step) <= steps, "{node:02X} has no step {step}");
        let size = (caps >> 16 & 0x7F) as i32 + 1;
        (!is_muted || caps >> 31 == 0).then_some((i32::from(step) - zero as i32) * size)
    }

    fn is_awake(&self, node: u8) -> bool {
        let mut sources = self.nodes().filter(|&source| self.parameter(source, 0x09) >> 20 & 0xF == 5);
        self.awake.contains(&self.group())
            && (!self.has(node, 10) || self.awake.contains(&node))
            && sources.all(|source| !self.inputs(source).contains(&node) || self.awake.contains(&source))
    }

    /// Every converter or microphone that is heard at the output of a node, and
    /// how loud.
    fn heard_out_of(&self, node: u8, side: usize, trail: &[u8]) -> Vec<(u8, i32)> {
        if trail.contains(&node) || !self.nodes().any(|there| there == node) || !self.is_awake(node) {
            return Vec::new();
        }
        let trail = [trail, &[node]].concat();
        let mut heard = match self.parameter(node, 0x09) >> 20 & 0xF {
            0 => vec![(node, 0)],
            2 => (0..self.inputs(node).len()).flat_map(|input| self.heard_by(node, input, side, &trail)).collect(),
            3 => self.heard_by(node, self.selected.get(&node).copied().unwrap_or(0), side, &trail),
            4 if self.pins.get(&node).unwrap_or(&UNTOLD) & 0x20 != 0 => {
                return self.gain(node, false, 0, side).map(|gain| (node, gain)).into_iter().collect();
            }
            _ => Vec::new(),
        };
        let gain = self.gain(node, true, 0, side);
        heard.retain_mut(|(_, loud)| gain.map(|gain| *loud += gain).is_some());
        heard
    }

    fn heard_by(&self, node: u8, input: usize, side: usize, trail: &[u8]) -> Vec<(u8, i32)> {
        let Some(&from) = self.inputs(node).get(input) else {
            return Vec::new();
        };
        // The input of a pin is the socket: its amplifier is not on this way.
        let is_pin = self.parameter(node, 0x09) >> 20 & 0xF == 4;
        let Some(gain) = (if is_pin { Some(0) } else { self.gain(node, false, input, side) }) else {
            return Vec::new();
        };
        self.heard_out_of(from, side, trail).into_iter().map(|(source, loud)| (source, loud + gain)).collect()
    }

    /// What is heard at a pin that plays, or by a converter that records.
    fn heard(&self, node: u8) -> Vec<(u8, i32)> {
        let is_pin = self.parameter(node, 0x09) >> 20 & 0xF == 4;
        let is_open = self.pins.get(&node).unwrap_or(&UNTOLD) & 0x40 != 0;
        let needs_outside = self.parameter(node, 0x0C) >> 16 & 1 != 0;
        if !self.is_awake(node) || (is_pin && (!is_open || (needs_outside && !self.outside.contains(&node)))) {
            return Vec::new();
        }
        let [left, right] = [0, 1].map(|side| {
            let mut heard = self.heard_by(node, self.selected.get(&node).copied().unwrap_or(0), side, &[node]);
            let gain = if is_pin { self.gain(node, true, 0, side) } else { Some(0) };
            heard.retain_mut(|(_, loud)| gain.map(|gain| *loud += gain).is_some());
            heard
        });
        assert_eq!(left, right, "left and right of {node:02X}");
        left
    }
}

/// A way in words, so that it can be compared with what was made out by hand.
fn in_words(graph: &Graph, route: &Route) -> String {
    let is_output = graph.node(route.converter).unwrap().kind == Kind::Dac;
    let steps: Vec<_> = route.steps.iter().map(|step| format!("{:02X}:{}", step.node, step.input)).collect();
    let level = route.level.map_or("no level".into(), |level| {
        let at = match level.direction {
            Direction::Output => "out".into(),
            Direction::Input(input) => format!("in{input}"),
        };
        format!("level {:02X} {at} {}", level.node, level.highest)
    });
    format!(
        "{} {:02X} {} {:02X} by {}, {level}{}",
        graph.pin(route.pin).unwrap().place,
        route.pin,
        if is_output { "from" } else { "to" },
        route.converter,
        steps.join(" "),
        if route.detect { ", tells" } else { "" },
    )
}

/// Compares the ways that are found, uses one after the other, and listens.
fn check(mut codec: Codec, vendor: u32, outputs: &[&str], inputs: &[&str], digital: &[u8]) {
    let graph = read(&mut codec).unwrap();
    assert_eq!(graph.vendor, vendor);
    let found = routes(&graph);
    let words = |routes: &[Route]| routes.iter().map(|route| in_words(&graph, route)).collect::<Vec<_>>();
    assert_eq!(words(&found.outputs), outputs);
    assert_eq!(words(&found.inputs), inputs);
    assert_eq!(found.digital, digital);

    // Every pin that plays, also the sockets that are left out, and microphones.
    let players = graph.nodes.iter().filter(|node| node.pin.is_some_and(|pin| pin.caps.can_play()) && !node.caps.is_digital());
    let players: Vec<u8> = players.map(|node| node.id).collect();
    codec.tell_all(silence(&graph));
    for from in &found.outputs {
        for to in &found.outputs {
            codec.tell_all(commands(&graph, from, Use::On));
            codec.tell_all(commands(&graph, from, Use::Silent));
            codec.tell_all(commands(&graph, to, Use::On));
            for route in &found.outputs {
                let is_used = route == to;
                listen(&codec, route, is_used, route.pin, route.converter, 0);
            }
            if let Some(level) = to.level {
                codec.tell(level.command(100, false));
            }
            let heard = players.iter().filter(|&&pin| !codec.heard(pin).is_empty());
            assert_eq!(heard.collect::<Vec<_>>(), [&to.pin]);
            codec.tell_all(commands(&graph, to, Use::Silent));
        }
    }
    for route in &found.inputs {
        codec.tell_all(commands(&graph, route, Use::On));
        let amp = |id: u8| graph.node(id).unwrap().amp_in;
        // At 100 % what a microphone gives is as loud as can be, and two steps
        // of its own amplifier are added.
        let more = route.level.map_or(0, |level| i32::from(level.highest - level.amp.zero_db) * i32::from(level.amp.quarter_db));
        let is_microphone = graph.pin(route.pin).unwrap().place.to_string() == "Microphone";
        let boost = amp(route.pin).filter(|_| is_microphone).map_or(0, |amp| 2 * i32::from(amp.quarter_db));
        listen(&codec, route, true, route.converter, route.pin, more + boost);
        codec.tell_all(commands(&graph, route, Use::Silent));
        codec.awake.extend(graph.nodes.iter().map(|node| node.id).chain([graph.group]));
        assert_eq!(codec.heard(route.converter), []);
    }
}

/// Listens at one end of a way: only what is at the other end may be heard.
fn listen(codec: &Codec, route: &Route, is_used: bool, at: u8, to: u8, full: i32) {
    let Some(level) = route.level else {
        assert_eq!(codec.heard(at), if is_used { vec![(to, full)] } else { vec![] });
        return;
    };
    // A level that cannot be muted begins at its lowest step.
    let lowest = i32::from(level.highest) * i32::from(level.amp.quarter_db);
    let quiet = if is_used && !level.amp.can_mute { vec![(to, full - lowest)] } else { vec![] };
    assert_eq!(codec.heard(at), quiet);
    for percent in 1..=100 {
        let mut codec = codec.clone();
        codec.tell(level.command(percent, false));
        let heard = codec.heard(at);
        if !is_used {
            assert_eq!(heard, []);
            continue;
        }
        assert!(heard.len() == 1 && heard[0].0 == to, "{heard:X?} instead of {to:02X}");
        // Never further than half a step from what the percents say, unless
        // the amplifier cannot go so far down.
        let (is, wanted) = (heard[0].1 * 25, full * 25 + level::hundredths(percent).unwrap());
        let is_near = is <= full * 25 && (is - wanted).abs() * 2 <= i32::from(level.amp.quarter_db) * 25;
        assert!(is_near || (is == (full - lowest) * 25 && wanted < is), "{percent} %: {is} and not {wanted}");
        codec.tell(level.command(percent, true));
        assert_eq!(codec.heard(at), quiet);
        codec.tell(level.command(0, false));
        assert_eq!(codec.heard(at), quiet);
    }
}

#[test]
fn the_codecs_of_qemu() {
    let output = "Line output 03 from 02 by 03:0, level 02 out 74";
    let microphone = "Microphone 05 to 04 by 04:0, level 04 in0 74";
    check(dump!("qemu-output"), 0x1AF4_0012, &[output], &[], &[]);
    check(dump!("qemu-duplex"), 0x1AF4_0022, &[output], &["Line input 05 to 04 by 04:0, level 04 in0 74"], &[]);
    check(dump!("qemu-micro"), 0x1AF4_0032, &["Speaker 03 from 02 by 03:0, level 02 out 74"], &[microphone], &[]);
}

#[test]
fn the_codecs_of_qemu_without_amplifiers() {
    let output = "Line output 03 from 02 by 03:0, no level";
    check(dump!("qemu-output-without-mixer"), 0x1AF4_0011, &[output], &[], &[]);
    check(dump!("qemu-duplex-without-mixer"), 0x1AF4_0021, &[output], &["Line input 05 to 04 by 04:0, no level"], &[]);
    let (speaker, microphone) = ("Speaker 03 from 02 by 03:0, no level", "Microphone 05 to 04 by 04:0, no level");
    check(dump!("qemu-micro-without-mixer"), 0x1AF4_0031, &[speaker], &[microphone], &[]);
}

#[test]
fn a_laptop() {
    check(
        dump!("made-up-laptop"),
        0xFFFF_0001,
        &["Speaker 14 from 02 by 14:0 0C:0, level 02 out 87", "Headphones 21 from 03 by 21:1 0D:0, level 03 out 87, tells"],
        &["Microphone 12 to 08 by 08:0 23:6, level 08 in0 63", "Microphone 18 to 08 by 08:0 23:0, level 08 in0 63, tells"],
        &[],
    );
}

/// Of the four sockets for eight channels only the front is used.
#[test]
fn a_desktop_computer() {
    check(
        dump!("made-up-desktop"),
        0xFFFF_0002,
        &[
            "Headphones 1B from 02 by 1B:0 0C:0, level 02 out 64, tells",
            "Line output 14 from 03 by 14:1 0D:0, level 03 out 64, tells",
        ],
        &[
            "Microphone 18 to 08 by 08:0 23:0, level 08 in0 46, tells",
            "Microphone 19 to 08 by 08:0 23:1, level 08 in0 46, tells",
            "Line input 1A to 08 by 08:0 23:2, level 08 in0 46, tells",
        ],
        &[0x1E],
    );
}

/// Three outputs and two converters: the last one shares.
#[test]
fn long_ways() {
    check(
        dump!("made-up-switches"),
        0xFFFF_0003,
        &[
            "Speaker 13 from 04 by 13:0 2D:0 2E:0, level 04 out 39",
            "Headphones 11 from 03 by 11:0 07:0 37:0, level 03 out 39, tells",
            "Line output 12 from 03 by 12:0 29:0 36:0, level 03 out 39, tells",
        ],
        &[
            "Microphone 15 to 08 by 08:0 0C:1 39:0, level 0C out 54",
            "Microphone 14 to 08 by 08:0 0C:0 38:0, level 0C out 54, tells",
            "Line input 16 to 08 by 08:0 0C:2 3A:0, level 0C out 54, tells",
        ],
        &[],
    );
}

/// The maker says that the socket with the microphone cannot tell.
#[test]
fn a_small_codec() {
    check(
        dump!("made-up-small"),
        0xFFFF_0004,
        &["Speaker 1F from 10 by 1F:0, level 10 out 74", "Headphones 19 from 11 by 19:1, level 11 out 74, tells"],
        &["Microphone 1A to 14 by 14:1, level 14 in1 80", "Microphone 1B to 14 by 14:2, level 14 in2 80"],
        &[],
    );
}

/// The socket in the dock can only have converter 13, so the loudspeaker takes
/// the other one. The amplifiers at the pins go above 0 dB, which is not used.
/// Those for recording do too little to be used at all.
#[test]
fn amplifiers_at_the_pins() {
    check(
        dump!("made-up-ports"),
        0xFFFF_0005,
        &[
            "Speaker 0D from 14 by 0D:1, level 0D out 95",
            "Headphones 0A from 13 by 0A:0, level 0A out 95, tells",
            "Line output 0F from 13 by 0F:0, level 0F out 95, tells",
        ],
        &["Microphone 11 to 18 by 18:0 17:6, no level", "Microphone 0B to 18 by 18:0 17:1, no level, tells"],
        &[],
    );
}

#[test]
fn only_screens_or_no_sound_at_all() {
    check(dump!("made-up-screens"), 0xFFFF_0006, &[], &[], &[5, 6, 7]);
    assert_eq!(read(&mut dump!("made-up-modem")), Err(Fault::NoSound));
    assert_eq!(read(&mut Codec::default()), Err(Fault::NoSound));
    assert_eq!(Fault::NoSound.to_string(), "it has no part for sound");
}

/// What the nodes say of themselves, besides the ways.
#[test]
fn what_is_known_of_the_nodes() {
    let laptop = read(&mut dump!("made-up-laptop")).unwrap();
    assert_eq!((laptop.revision, laptop.subsystem, laptop.group, laptop.nodes.len()), (0x10_0001, 0xFFFF_1001, 1, 35));
    assert!(laptop.node(1).is_none() && laptop.node(0x25).is_none() && laptop.pin(2).is_none());
    let node = |id: u8| laptop.node(id).unwrap();
    let kinds = [2, 8, 0xB, 0x23, 0x12, 0x20].map(|id| node(id).kind);
    assert_eq!(kinds, [Kind::Dac, Kind::Adc, Kind::Mixer, Kind::Selector, Kind::Pin, Kind::Other]);
    assert_eq!(node(2).amp_out, Some(Amp { steps: 87, zero_db: 87, quarter_db: 3, can_mute: false }));
    assert_eq!((node(2).amp_in, node(0xC).amp_out), (None, None));
    assert_eq!(node(0xC).amp_in, Some(Amp { steps: 0, zero_db: 0, quarter_db: 1, can_mute: true }));
    // Converter 6 has forms of its own, converter 2 those of all.
    assert_eq!((node(2).formats, node(6).formats, node(0xC).formats), (Some(Formats(0xE_0560)), Some(Formats(0x1E_0560)), None));
    assert!(node(0x18).caps.can_report() && !node(0x12).caps.can_report());
    assert!(node(0x18).caps.is_stereo() && !node(0x20).caps.is_stereo());
    let headphones = laptop.pin(0x21).unwrap();
    assert_eq!((headphones.connection, headphones.colour), (Connection::Jack, Colour::Black));
    assert_eq!((headphones.association, headphones.sequence), (1, 15));
    assert!(!headphones.caps.has_to_look() && !headphones.caps.is_for_screens());
    assert_eq!(laptop.pin(0x12).unwrap().connection, Connection::Fixed);
    assert_eq!(laptop.pin(0x1E).unwrap().connection, Connection::None);

    let ports = read(&mut dump!("made-up-ports")).unwrap();
    // Two amplifiers that are described in the group; the first can do more
    // than leave the sound as it is.
    assert_eq!(ports.node(0x0A).unwrap().amp_out, Some(Amp { steps: 127, zero_db: 95, quarter_db: 3, can_mute: true }));
    assert_eq!(ports.node(0x18).unwrap().amp_in, Some(Amp { steps: 48, zero_db: 16, quarter_db: 2, can_mute: true }));
    assert_eq!(ports.node(0x17).unwrap().inputs, [0x0A, 0x0B, 0x0C, 0x0D, 0x0E, 0x0F, 0x11, 0x1B]);
    assert_eq!(ports.node(0x1B).unwrap().inputs, [0x0A, 0x0B, 0x0C, 0x0D, 0x0E, 0x0F]);
    assert_eq!(ports.node(0x1E).unwrap().kind, Kind::Knob);
    assert!(ports.pin(0x0B).unwrap().caps.has_to_look());
    assert_eq!(read(&mut dump!("made-up-switches")).unwrap().node(0x1A).unwrap().kind, Kind::Power);
    assert!(read(&mut dump!("made-up-screens")).unwrap().pin(5).unwrap().caps.is_for_screens());
}

/// The last words before sound comes out, for a pin with everything.
#[test]
fn what_a_pin_is_told() {
    let mut laptop = dump!("made-up-laptop");
    let graph = read(&mut laptop).unwrap();
    let found = routes(&graph);
    let told = commands(&graph, &found.outputs[1], Use::On);
    assert_eq!(told[..5], [(1, 0x7_0500), (3, 0x7_0500), (0x0D, 0x7_0500), (0x21, 0x7_0500), (0x21, 0x7_0101)]);
    // The mixer lets nothing in but the converter, which is muted itself, as
    // far as it can be; then the pin with its amplifier for headphones, and
    // the one outside.
    assert_eq!(told[5..], [(0x0D, 0x3_7180), (0x21, 0x3_B000), (0x0D, 0x3_7000), (3, 0x3_B080), (0x21, 0x7_07C0), (0x21, 0x7_0C02)]);
    assert_eq!(commands(&graph, &found.outputs[1], Use::Silent), [(0x21, 0x3_B080), (0x21, 0x7_0700)]);
    // A microphone: its amplifier two steps up, and 80 % of the voltage. The
    // converter has only one input, so there is nothing to choose.
    let told = commands(&graph, &found.inputs[1], Use::On);
    assert_eq!(told[..4], [(1, 0x7_0500), (8, 0x7_0500), (0x18, 0x7_0500), (0x23, 0x7_0500)]);
    assert_eq!(told[4..], [(0x23, 0x7_0100), (8, 0x3_7080), (0x18, 0x3_7002), (0x18, 0x7_0724)]);
    assert_eq!(commands(&graph, &found.inputs[1], Use::Silent), [(0x18, 0x7_0700)]);
    // At the start all pins are off, also those that nothing hangs on.
    let told = silence(&graph);
    assert_eq!(told[..4], [(1, 0x7_0500), (0x12, 0x7_0700), (0x14, 0x3_B080), (0x14, 0x7_0700)]);
    assert_eq!(told.iter().filter(|told| told.1 == 0x7_0700).count(), 9);
    // A way that belongs to another codec does no harm.
    let other = read(&mut dump!("qemu-output")).unwrap();
    assert!(commands(&other, &found.outputs[1], Use::On).is_empty());
}

/// Whatever number of answers a codec gives before it falls silent.
#[test]
fn a_codec_that_falls_silent() {
    for dump in [dump!("made-up-desktop"), dump!("made-up-ports"), dump!("qemu-micro")] {
        let mut whole = dump.clone();
        let graph = read(&mut whole).unwrap();
        for patience in 0..whole.asked {
            let mut codec = Codec { patience: Some(patience), ..dump.clone() };
            let fault = read(&mut codec).unwrap_err();
            assert!(matches!(fault, Fault::Silent { node } if node == 0 || node == graph.group || graph.node(node).is_some()));
        }
        assert_eq!(read(&mut Codec { patience: Some(whole.asked), ..dump }), Ok(graph));
    }
    assert_eq!(Fault::Silent { node: 9 }.to_string(), "node 0x09 does not answer");
}

/// A codec put together by a test: node, kind, inputs. Its lists are long ones,
/// so that every number of a node fits.
fn made(nodes: &[(u8, u32, &[u8])]) -> Codec {
    const PLAYS: u32 = 0x10;
    let mut codec = Codec::default();
    let mut set = |node: u8, verb: u32, answer: u32| {
        codec.answers.insert((node, verb), answer);
    };
    set(0, 0xF_0004, 0x0001_0001);
    set(1, 0xF_0005, 1);
    let last = nodes.iter().map(|node| u32::from(node.0)).max().unwrap();
    set(1, 0xF_0004, 0x0002_0000 | (last - 1));
    for &(node, kind, inputs) in nodes {
        set(node, 0xF_0009, kind << 20 | 0x101);
        set(node, 0xF_000C, PLAYS);
        set(node, 0xF_1C00, 0x9010_0110);
        set(node, 0xF_000E, 0x80 | inputs.len() as u32);
        for (part, two) in inputs.chunks(2).enumerate() {
            let word = two.iter().rev().fold(0, |word, &input| word << 16 | u32::from(input));
            set(node, 0xF_0200 | (2 * part as u32), word);
        }
    }
    codec
}

const DAC: u32 = 0;
const MIXER: u32 = 2;
const SELECTOR: u32 = 3;
const PIN: u32 = 4;

fn found(nodes: &[(u8, u32, &[u8])]) -> Vec<String> {
    let mut codec = made(nodes);
    let graph = read(&mut codec).unwrap();
    routes(&graph).outputs.iter().map(|route| in_words(&graph, route)).collect()
}

/// The shortest way wins, also if the longer one is found first, and nothing
/// goes around in a circle.
#[test]
fn circles_and_dead_ends() {
    let way = found(&[(2, DAC, &[]), (3, SELECTOR, &[4, 5]), (4, MIXER, &[2]), (5, MIXER, &[3, 5, 2]), (9, PIN, &[3])]);
    assert_eq!(way, ["Speaker 09 from 02 by 09:0 03:0 04:0, no level"]);
    let way = found(&[(2, DAC, &[]), (3, SELECTOR, &[4]), (4, MIXER, &[3, 2]), (9, PIN, &[9, 0, 200, 3, 4])]);
    assert_eq!(way, ["Speaker 09 from 02 by 09:4 04:1, no level"]);
    // Only a circle, a pin that leads to itself, to a pin, to nothing.
    assert!(found(&[(2, DAC, &[]), (3, SELECTOR, &[4]), (4, MIXER, &[3]), (9, PIN, &[3])]).is_empty());
    assert!(found(&[(2, DAC, &[]), (9, PIN, &[9])]).is_empty());
    assert!(found(&[(2, DAC, &[]), (8, PIN, &[2]), (9, PIN, &[8])]).len() == 1);
    assert!(found(&[(2, DAC, &[]), (9, PIN, &[])]).is_empty());
}

/// The front of a set of sockets leads nowhere: the next one is used. The pins
/// of [`made`] all belong to one set.
#[test]
fn the_first_socket_with_a_way() {
    let way = found(&[(2, DAC, &[]), (7, PIN, &[]), (8, PIN, &[2]), (9, PIN, &[2])]);
    assert_eq!(way, ["Speaker 08 from 02 by 08:0, no level"]);
}

/// In the sets 15 and 0 every pin is alone; elsewhere one is enough.
#[test]
fn sockets_that_belong_to_no_other() {
    let outputs = |association: u32| {
        let mut codec = made(&[(2, DAC, &[]), (8, PIN, &[2]), (9, PIN, &[2])]);
        for node in [8, 9] {
            codec.answers.insert((node, 0xF_1C00), 0x9010_0100 | association << 4);
        }
        routes(&read(&mut codec).unwrap()).outputs.len()
    };
    assert_eq!([0, 1, 14, 15].map(outputs), [2, 1, 1, 2]);
}

/// An amplifier for one of its inputs can only be named up to the sixteenth. A
/// node without amplifiers can have more, and the amplifier at a pin is not for
/// these inputs.
#[test]
fn inputs_without_a_name() {
    let input = |from: usize, amplifiers_of: u8| {
        let mut inputs = [0; 17];
        inputs[from] = 2;
        let mut codec = made(&[(2, DAC, &[]), (3, MIXER, &inputs), (8, PIN, &inputs), (9, PIN, &[3])]);
        // The two pins do not belong together.
        codec.answers.insert((8, 0xF_1C00), 0x9010_01F0);
        *codec.answers.get_mut(&(amplifiers_of, 0xF_0009)).unwrap() |= 0b1010;
        codec.answers.insert((amplifiers_of, 0xF_000D), 0x8000_0000);
        let graph = read(&mut codec).unwrap();
        let mut found = Vec::new();
        for route in routes(&graph).outputs {
            codec.tell_all(commands(&graph, &route, Use::On));
            assert_eq!(codec.heard(route.pin), [(2, 0)]);
            found.push((route.pin, route.steps.last().unwrap().input));
        }
        found
    };
    assert_eq!(input(15, 3), [(9, 15), (8, 15)]);
    assert_eq!(input(16, 3), [(8, 16)]);
    assert_eq!(input(16, 8), [(9, 16), (8, 16)]);
}

/// The other way into a mixer is closed, wherever it stands in the list: here
/// the first one, with a converter that plays something else behind it.
#[test]
fn only_one_way_into_a_mixer() {
    let mut codec = made(&[(2, DAC, &[]), (3, MIXER, &[4, 2]), (4, SELECTOR, &[5]), (5, DAC, &[]), (9, PIN, &[3])]);
    *codec.answers.get_mut(&(3, 0xF_0009)).unwrap() |= 0b1010;
    codec.answers.insert((3, 0xF_000D), 0x8000_0000);
    let graph = read(&mut codec).unwrap();
    let route = &routes(&graph).outputs[0];
    assert_eq!(in_words(&graph, route), "Speaker 09 from 02 by 09:0 03:1, no level");
    codec.awake.extend([1]);
    codec.pins.insert(9, 0x40);
    assert_eq!(codec.heard(9), [(5, 0), (2, 0)]);
    codec.tell_all(commands(&graph, route, Use::On));
    assert_eq!(codec.heard(9), [(2, 0)]);
}

/// With 40 dB an amplifier is the volume, with a little less it is not.
#[test]
fn amplifiers_that_do_too_little() {
    let has_level = |steps: u32| {
        let mut codec = made(&[(2, DAC, &[]), (9, PIN, &[2])]);
        codec.answers.insert((2, 0xF_0009), 0xD);
        codec.answers.insert((2, 0xF_0012), 0x8001_0000 | steps << 8 | steps);
        routes(&read(&mut codec).unwrap()).outputs[0].level.is_some()
    };
    assert_eq!([79, 80].map(has_level), [false, true]);
}

/// A modem in front of the part for sound, and another part for sound behind.
#[test]
fn the_first_part_for_sound() {
    let mut codec = dump!("made-up-small");
    codec.answers.extend([((0, 0xF_0004), 0x0002_0003), ((2, 0xF_0005), 2), ((3, 0xF_0005), 1), ((4, 0xF_0005), 1)]);
    codec.answers.insert((3, 0xF_0004), 0x0010_0010);
    let graph = read(&mut codec).unwrap();
    assert_eq!((graph.group, graph.nodes.len()), (3, 16));
}

/// As many nodes in a row as there are numbers: every one of them is on the way.
#[test]
fn the_longest_way_there_is() {
    const LAST: u8 = NAMED - 1;
    let before: Vec<[u8; 1]> = (0..=LAST).map(|node| [node.wrapping_sub(1)]).collect();
    let mut nodes: Vec<(u8, u32, &[u8])> = (3..LAST).map(|node| (node, SELECTOR, &before[usize::from(node)][..])).collect();
    nodes.push((2, DAC, &[]));
    nodes.push((LAST, PIN, &before[usize::from(LAST)]));
    let mut codec = made(&nodes);
    let graph = read(&mut codec).unwrap();
    let route = &routes(&graph).outputs[0];
    assert_eq!((route.steps.len(), route.converter), (125, 2));
    codec.tell_all(commands(&graph, route, Use::On));
    assert_eq!(codec.heard(LAST), [(2, 0)]);
}

/// A codec that says it has more nodes than there are numbers for them. Those
/// that exist are found; one that is asked for behind them would not answer.
#[test]
fn more_nodes_than_numbers() {
    let mut whole = dump!("made-up-laptop");
    let laptop = read(&mut whole).unwrap();
    for below in [0x0002_007E, 0x0002_00FF, 0x0002_FFFF, 0x0000_00FF] {
        let mut codec = dump!("made-up-laptop");
        codec.answers.insert((1, 0xF_0004), below);
        let graph = read(&mut codec).unwrap();
        assert_eq!(graph.nodes.last().unwrap().id, 0x7F);
        assert_eq!(routes(&graph), routes(&laptop));
    }
    // All of them behind the last number, and the group as well.
    for (node, below) in [(1, 0x0080_0010), (1, 0x00FF_00FF)] {
        let mut codec = dump!("made-up-laptop");
        codec.answers.insert((node, 0xF_0004), below);
        assert_eq!(read(&mut codec).map(|graph| graph.nodes), Ok(vec![]));
    }
    whole.answers.insert((0, 0xF_0004), 0x0080_0001);
    assert_eq!(read(&mut whole), Err(Fault::NoSound));
}

#[test]
fn lists_of_inputs_that_make_no_sense() {
    let inputs = |length: u32, words: &[u32]| {
        let mut codec = made(&[(9, PIN, &[])]);
        codec.answers.insert((9, 0xF_000E), length);
        let each = if length & 0x80 != 0 { 2 } else { 4 };
        for (part, &word) in words.iter().enumerate() {
            codec.answers.insert((9, 0xF_0200 | (each * part as u32)), word);
        }
        read(&mut codec).unwrap().node(9).unwrap().inputs.clone()
    };
    assert_eq!(inputs(6, &[0x8605_0302, 0x9010]), [2, 3, 5, 6, 0x10], "a range that goes nowhere");
    assert_eq!(inputs(4, &[0x8404_8502]), [2, 3, 4, 5, 4]);
    // The first would be the end of a range that has not begun.
    assert_eq!(inputs(3, &[0x0003_0285]), []);
    // Backwards, or after nothing.
    assert_eq!(inputs(3, &[0x0003_8205]), [5]);
    assert_eq!(inputs(3, &[0x0003_8500]), [0]);
    assert_eq!(inputs(3, &[0x0003_8505]), [5]);
    // Long ones: 0x100 and more cannot be asked for anything.
    assert_eq!(inputs(0x83, &[0x0102_0005, 0x8007]), [5, 0]);
    assert_eq!(inputs(0x82, &[0x8007_0005]), [5, 6, 7]);
    // A list as long as can be, out of ranges as long as can be.
    assert_eq!(inputs(127, &[0xFF01_FF01; 32]).len(), 64);
    assert_eq!(inputs(127, &[0; 32]), [0; 64]);
}

/// Numbers that look random and are the same in every run.
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as u32
    }

    fn below(&mut self, end: u32) -> u32 {
        self.next() % end
    }
}

/// Whatever was read: the ways lead where they say, and if the codec is told
/// what it should be, sound takes them. Whether something else is heard as well
/// cannot be asked of a codec that has no switch for it.
fn look_at(mut codec: Codec) -> usize {
    let Ok(graph) = read(&mut codec) else {
        return 0;
    };
    assert!(codec.asked < 12_000, "{} questions", codec.asked);
    let found = routes(&graph);
    for route in found.outputs.iter().chain(&found.inputs) {
        let is_output = graph.node(route.converter).unwrap().kind == Kind::Dac;
        let (from, to) = if is_output { (route.pin, route.converter) } else { (route.converter, route.pin) };
        assert_eq!(route.steps[0].node, from);
        let nexts = route.steps[1..].iter().map(|step| step.node).chain([to]);
        for (step, next) in route.steps.iter().zip(nexts) {
            assert_eq!(graph.node(step.node).unwrap().inputs[usize::from(step.input)], next);
        }
        let mut nodes: Vec<u8> = route.steps.iter().map(|step| step.node).collect();
        nodes.sort_unstable();
        nodes.dedup();
        assert_eq!(nodes.len(), route.steps.len());

        let mut codec = codec.clone();
        codec.tell_all(commands(&graph, route, Use::On));
        if let Some(level) = route.level {
            codec.tell(level.command(100, false));
        }
        assert!(codec.heard(from).iter().any(|&(source, _)| source == to), "{}", in_words(&graph, route));
        codec.tell_all(commands(&graph, route, Use::Silent));
        codec.awake.extend(0..=255);
        assert!(!codec.heard(from).iter().any(|&(source, _)| source == to));
    }
    found.outputs.len() + found.inputs.len()
}

/// The dumps with some bits the other way round.
fn broken(rounds: usize) {
    let dumps = [
        dump!("made-up-laptop"),
        dump!("made-up-desktop"),
        dump!("made-up-switches"),
        dump!("made-up-small"),
        dump!("made-up-ports"),
        dump!("made-up-screens"),
        dump!("qemu-duplex"),
    ];
    let mut noise = Noise(1);
    for _ in 0..rounds {
        for dump in &dumps {
            let mut codec = dump.clone();
            for _ in 0..=noise.below(8) {
                let at = noise.below(codec.answers.len() as u32) as usize;
                *codec.answers.values_mut().nth(at).unwrap() ^= 1 << noise.below(32);
            }
            look_at(codec);
        }
    }
}

/// Codecs whose nodes are what they are by chance, connected as it comes.
fn without_sense(rounds: usize) {
    let mut noise = Noise(2);
    let mut ways = 0;
    for _ in 0..rounds {
        let mut codec = Codec::default();
        let most = if noise.below(50) == 0 { 124 } else { 30 };
        let count = 2 + noise.below(most);
        let mut set = |node: u8, verb: u32, answer: u32| {
            codec.answers.insert((node, verb), answer);
        };
        set(0, 0xF_0004, 0x0001_0001);
        set(1, 0xF_0005, 1);
        set(1, 0xF_0004, 0x0002_0000 | count);
        for which in [0x0D, 0x12] {
            set(1, 0xF_0000 | which, noise.next() << 1);
        }
        for node in 2..=(count + 1) as u8 {
            // Mostly what a way is made of, now and then anything.
            let kind = if noise.below(8) == 0 { noise.below(16) } else { [0, 1, 2, 3, 4, 4][noise.below(6) as usize] };
            let digital = u32::from(noise.below(8) == 0) << 9;
            set(node, 0xF_0009, noise.next() & 0x000F_FCFF | digital | kind << 20 | 0x100);
            for which in [0x0C, 0x0D, 0x12] {
                set(node, 0xF_0000 | which, noise.next() << 1);
            }
            let place = [0, 1, 2, 8, 0xA, 0xA][noise.below(6) as usize];
            set(node, 0xF_1C00, (noise.next() << 1) & 0xBF0F_FFFF | place << 20);
            let length = if noise.below(20) == 0 { noise.below(256) } else { noise.below(6) };
            set(node, 0xF_000E, length);
            for first in 0..length & 0x7F {
                let mut entry = || if noise.below(30) == 0 { noise.below(256) } else { (2 + noise.below(count)) & 0x7F };
                let word = [entry(), entry(), entry(), entry()].into_iter().fold(0, |word, entry| word << 8 | entry);
                set(node, 0xF_0200 | first, word);
            }
        }
        ways += look_at(codec);
    }
    // Otherwise the test looks at nothing.
    assert!(ways > rounds / 4, "{ways}");
}

/// Anything at all, for every question another number.
fn anything(rounds: usize) {
    struct Anything(Noise, usize);
    impl Ask for Anything {
        fn ask(&mut self, _: u8, verb: u32) -> Option<u32> {
            self.1 += 1;
            assert!(self.1 < 12_000);
            Some(match (verb, self.0.below(4)) {
                (0xF_0005, 0..3) => 1,
                (_, 0) => u32::MAX,
                _ => self.0.next() << 1,
            })
        }
    }
    let mut noise = Noise(3);
    for _ in 0..rounds {
        let mut codec = Anything(Noise(noise.next().into()), 0);
        if let Ok(graph) = read(&mut codec) {
            let found = routes(&graph);
            for route in found.outputs.iter().chain(&found.inputs) {
                commands(&graph, route, Use::On);
                commands(&graph, route, Use::Silent);
            }
        }
    }
}

#[test]
fn codecs_that_are_broken() {
    broken(3_000);
}

#[test]
fn codecs_without_sense() {
    without_sense(4_000);
}

#[test]
fn answers_without_sense() {
    anything(300);
}

/// The same for longer: `cargo test -p duffos-audio --release -- --ignored longer`.
#[test]
#[ignore = "takes some minutes"]
fn broken_codecs_for_longer() {
    broken(300_000);
    without_sense(1_000_000);
    anything(50_000);
}
