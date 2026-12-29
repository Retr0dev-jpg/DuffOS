//! Intel HD Audio: what makes the sound in most computers since 2004, whoever has made
//! them.
//!
//! * [`controller`] resets the controller and speaks to the codecs behind it,
//! * [`playing`] is the stream that plays,
//! * here is what is done with the codecs: which there are, which way the sound takes
//!   through one of them, and what happens when somebody plugs something in.
//!
//! What a register or an answer means, and how a way is found through a codec that
//! nobody here has seen, is in the crate `duffos-audio`, with the tests for it.
//!
//! **Nothing that a device says is believed.** Every wait has an end, a codec that has not
//! answered a command three times is left alone, one that answers slowly has three seconds,
//! and a controller that is gone or says impossible things is an [`HdaError`]. The engine
//! begins anew a few times and gives it up then.

mod controller;
mod playing;

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::Write;

use duffos_audio::codec::{self, Graph, Pin, Place, Route, Use};
use duffos_audio::device;
use duffos_audio::hda::{SYSTEM_FORMAT, reg, verb};
use duffos_audio::mix::{Gain, middle};
use duffos_audio::mixer::STEP;
use duffos_audio::{Frame, RATE};

use self::controller::{Codec, Controller, HdaError};
pub use self::playing::hush;
use self::playing::{NUMBER, Playing};
use crate::audio::{Device, Fault, Output, software_level};
use crate::drivers::pci;
use crate::irq::Mode;
use crate::klog::{log_info, log_ok, log_warn};
use crate::task;
use crate::time::{self, Deadline};

/// How long one codec may take to say what is in it, in milliseconds. A quick one needs
/// 20.
const READ_MS: u64 = 3_000;
/// How long a codec may take to wake.
const WAKE_MS: u64 = 100;
/// So long after somebody has plugged something in or pulled it out the sockets are looked
/// at: until then a plug scrapes along the contacts and says this and that.
const SETTLE_MS: u64 = 200;
/// How often the sockets are looked at that do not say by themselves when something
/// changes.
const LOOK_MS: u64 = 1_000;
/// How long the engine may sleep as long as nothing has to be looked at.
const REST_MS: u64 = 60_000;

/// A codec with something to hear with.
struct Known {
    address: u8,
    graph: Graph,
}

/// One place where the sound can go.
struct Way {
    /// Its codec, by its place in the list of them.
    codec: usize,
    route: Route,
    pin: Pin,
    /// It plays only one of the two sides.
    is_mono: bool,
    /// Whether something is in the socket, if it can tell.
    is_plugged: Option<bool>,
}

/// A controller with its codecs.
pub struct Card {
    controller: Controller,
    playing: Playing,
    codecs: Vec<Known>,
    ways: Vec<Way>,
    /// The way the sound takes.
    used: Option<usize>,
    /// The one that the user has chosen, by its codec and its pin: the list of the ways
    /// becomes shorter when a codec does not answer any more.
    wanted: Option<(usize, u8)>,
    /// 0 to 100, or nothing at all.
    level: (u8, bool),
    /// When the sockets are to be looked at next.
    look_at: Option<Deadline>,
    has_played: bool,
}

/// Looks for controllers, asks what is behind them, and returns those that can play.
pub fn find() -> Vec<Box<dyn Output>> {
    let mut found: Vec<Box<dyn Output>> = Vec::new();
    for device in pci::devices().iter().filter(|device| device.is_hd_audio()) {
        let place = device.location;
        match Card::new(device) {
            Ok(Some(card)) => found.push(Box::new(card)),
            Ok(None) => log_info!("The sound controller at {place} has nothing that could be heard; it is left alone"),
            Err(error) => log_warn!("Sound controller at {place} — {error}; it is left alone"),
        }
    }
    found
}

impl Card {
    /// `None` if there is no codec that something can be heard with.
    fn new(device: &pci::Device) -> Result<Option<Self>, HdaError> {
        let mut controller = Controller::new(device)?;
        let version: (u8, u8) = (controller.registers.read(reg::VMAJ), controller.registers.read(reg::VMIN));
        log_ok!(
            "Detected sound controller at {} (Intel HD Audio {}.{}, {:04x}:{:04x}, {} output and {} input streams)",
            device.location,
            version.0,
            version.1,
            device.vendor_id,
            device.device_id,
            controller.has.outputs,
            controller.has.inputs
        );
        let addresses: Vec<u8> = controller.codecs().collect();
        let Some(&first) = addresses.first() else {
            log_info!("No codec has reported to the sound controller at {}", device.location);
            return Ok(None);
        };
        let playing = Playing::new(&controller)?;
        controller.attach(first);
        let codecs: Vec<Known> = addresses.into_iter().filter_map(|address| meet(&mut controller, address)).collect();
        if controller.is_gone() {
            return Err(HdaError::Gone);
        }
        let mut card = Self {
            controller,
            playing,
            codecs,
            ways: Vec::new(),
            used: None,
            wanted: None,
            level: (0, true),
            look_at: None,
            has_played: false,
        };
        card.prepare();
        card.choose();
        match card.used {
            Some(_) => Ok(Some(card)),
            None if card.controller.is_gone() => Err(HdaError::Gone),
            None => Ok(None),
        }
    }

    /// Tells a codec things. `false` if it does not answer.
    fn tell(&mut self, codec: usize, told: impl IntoIterator<Item = (u8, u32)>) -> bool {
        let address = self.codecs[codec].address;
        told.into_iter().all(|(node, verb)| self.controller.ask(address, node, verb).is_some())
    }

    /// Makes every codec silent, and finds the ways through them.
    fn prepare(&mut self) {
        for codec in 0..self.codecs.len() {
            let graph = &self.codecs[codec].graph;
            let (group, silence, routes) = (graph.group, codec::silence(graph), codec::routes(graph));
            if !self.tell(codec, silence) || !self.wait_until_awake(codec, group) {
                self.say_silent(codec);
                continue;
            }
            for route in routes.outputs {
                let graph = &self.codecs[codec].graph;
                let (Some(node), Some(&pin)) = (graph.node(route.pin), graph.pin(route.pin)) else {
                    continue;
                };
                let formats = graph.node(route.converter).and_then(|converter| converter.formats);
                if !formats.is_some_and(|formats| formats.has_rate(RATE) && formats.has_bits(16)) {
                    log_info!("{pin} is not used: its converter cannot play {RATE} frames of 16 bits a second");
                    continue;
                }
                // The number a socket gives when it says that something has changed. It is not
                // looked at which one it was.
                let is_mono = !node.caps.is_stereo();
                let reports = (route.detect && node.caps.can_report()).then(|| (route.pin, verb::report(1)));
                log_info!("{}", way_in_words(&route, &pin, is_mono));
                let converter = route.converter;
                self.tell(codec, reports);
                self.tell(codec, [(converter, verb::stream(0, 0))]);
                self.ways.push(Way { codec, route, pin, is_mono, is_plugged: None });
            }
        }
        self.look_at_sockets();
        self.look_at = self.has_to_be_asked().then(|| Deadline::after_ms(LOOK_MS));
    }

    /// Whether there is a socket that does not say by itself when something changes, or
    /// whose word would not arrive.
    fn has_to_be_asked(&self) -> bool {
        let reports = |way: &Way| {
            let node = self.codecs[way.codec].graph.node(way.route.pin);
            self.controller.mode() != Mode::Polled && node.is_some_and(|node| node.caps.can_report())
        };
        self.ways.iter().any(|way| way.route.detect && !reports(way))
    }

    fn wait_until_awake(&mut self, codec: usize, node: u8) -> bool {
        let address = self.codecs[codec].address;
        let deadline = Deadline::after_ms(WAKE_MS);
        loop {
            // The state it is in lies above the one it was told to go to.
            match self.controller.ask(address, node, verb::POWER) {
                None => return false,
                Some(state) if state >> 4 & 0xF == 0 => return true,
                // One that never says so is awake or not. It is tried.
                Some(_) if deadline.expired() => return true,
                Some(_) => task::wait_timeout(time::MS_PER_TICK),
            }
        }
    }

    /// Asks every socket that can tell whether something is in it.
    fn look_at_sockets(&mut self) {
        let mut has_to_wait = false;
        for way in self.ways.iter().filter(|way| way.route.detect && way.pin.caps.has_to_look()) {
            self.controller.ask(self.codecs[way.codec].address, way.route.pin, verb::LOOK);
            has_to_wait = true;
        }
        // Once for all of them: something may be playing, and nobody mixes meanwhile.
        if has_to_wait {
            task::wait_timeout(time::MS_PER_TICK);
        }
        for way in self.ways.iter_mut().filter(|way| way.route.detect) {
            let sense = self.controller.ask(self.codecs[way.codec].address, way.route.pin, verb::SENSE);
            way.is_plugged = sense.map(verb::is_plugged);
        }
    }

    /// The way that the sound takes by itself.
    fn first_choice(&self) -> Option<usize> {
        codec::preferred(self.ways.iter().map(|way| (way.pin.place, way.pin.connection, way.is_plugged)))
    }

    /// Sends the sound where it should go now: where the user wants it, unless nothing is in
    /// that socket. Returns whether that is somewhere else than before.
    fn choose(&mut self) -> bool {
        loop {
            self.leave_out_silent();
            let is_wanted = |way: &Way| self.wanted == Some((way.codec, way.route.pin)) && way.is_plugged != Some(false);
            let Some(best) = self.ways.iter().position(is_wanted).or_else(|| self.first_choice()) else {
                self.used = None;
                return true;
            };
            if self.used == Some(best) {
                return false;
            }
            // If that fails its codec does not answer any more, and there may be another one.
            if self.go_by(best) {
                return true;
            }
        }
    }

    /// Whether the codec that the sound goes through does not answer any more.
    fn is_silent(&self) -> bool {
        self.used.is_some_and(|used| self.controller.is_silent(self.codecs[self.ways[used].codec].address))
    }

    /// Forgets the ways through codecs that do not answer any more.
    fn leave_out_silent(&mut self) {
        for codec in 0..self.codecs.len() {
            let is_known = self.ways.iter().any(|way| way.codec == codec);
            if is_known && self.controller.is_silent(self.codecs[codec].address) {
                self.say_silent(codec);
                self.ways.retain(|way| way.codec != codec);
                self.used = None;
            }
        }
    }

    fn say_silent(&self, codec: usize) {
        let (address, place) = (self.codecs[codec].address, self.controller.location());
        log_warn!("Codec {address} at {place} — it does not answer any more; it is not used");
    }

    /// Has the sound take one way, and the one it took before be silent.
    fn go_by(&mut self, new: usize) -> bool {
        let told = |card: &Self, at: usize, use_it: Use| {
            let way = &card.ways[at];
            codec::commands(&card.codecs[way.codec].graph, &way.route, use_it)
        };
        if let Some(old) = self.used {
            let (codec, converter, commands) = (self.ways[old].codec, self.ways[old].route.converter, told(self, old, Use::Silent));
            self.tell(codec, commands);
            self.tell(codec, [(converter, verb::stream(0, 0))]);
        }
        let (codec, converter, commands) = (self.ways[new].codec, self.ways[new].route.converter, told(self, new, Use::On));
        let is_told = self.tell(codec, commands)
            && self.wait_until_awake(codec, converter)
            && self.tell(codec, [(converter, verb::format(SYSTEM_FORMAT)), (converter, verb::stream(NUMBER, 0))]);
        if is_told {
            self.used = Some(new);
            self.send_level();
        }
        is_told
    }

    /// Tells the amplifier how loud it should be, if there is one for that.
    fn send_level(&mut self) -> bool {
        let Some(way) = self.used.map(|used| &self.ways[used]) else {
            return false;
        };
        let Some(level) = way.route.level else {
            return false;
        };
        let (codec, (percent, is_muted)) = (way.codec, self.level);
        self.tell(codec, [level.command(percent, is_muted)])
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        self.playing.end();
        // Its memory goes back when nothing can move there any more.
        if !self.controller.switch_off() {
            self.playing.abandon();
        }
    }
}

impl Output for Card {
    fn name(&self) -> String {
        match self.used {
            Some(used) => name_of(&self.ways[used]),
            None => String::from("Intel HD Audio"),
        }
    }

    fn devices(&self) -> Vec<Device> {
        let first_choice = self.first_choice();
        let device = |(at, way): (usize, &Way)| Device {
            name: name_of(way),
            is_in_use: self.used == Some(at),
            is_first_choice: first_choice == Some(at),
            is_headphones: way.pin.place == Place::Headphones,
            is_empty: way.is_plugged == Some(false),
        };
        self.ways.iter().enumerate().map(device).collect()
    }

    fn prefer(&mut self, device: Option<usize>) -> bool {
        self.wanted = device.and_then(|at| self.ways.get(at)).map(|way| (way.codec, way.route.pin));
        self.choose()
    }

    fn begin(&mut self) -> Result<bool, Fault> {
        self.playing.begin()?;
        if !self.has_played {
            self.has_played = true;
            log_info!(
                "The sound controller at {} plays for the first time since the start; it reads {} bytes ahead",
                self.controller.location(),
                self.playing.taken_early()
            );
        }
        Ok(true)
    }

    fn played(&mut self) -> Result<u64, Fault> {
        Ok(self.playing.played()?)
    }

    fn put(&mut self, at: u64, frames: &[Frame; STEP]) {
        match self.used.is_some_and(|used| self.ways[used].is_mono) {
            true => self.playing.put(at, &frames.map(middle)),
            false => self.playing.put(at, frames),
        }
    }

    fn end(&mut self) {
        self.playing.end();
    }

    fn set_level(&mut self, percent: u8, is_muted: bool) -> Gain {
        self.level = (percent, is_muted);
        // Whether an amplifier can be silent or only quiet differs. The sound itself can.
        match self.send_level() && percent > 0 && !is_muted {
            true => Gain::FULL,
            false => software_level(percent, is_muted),
        }
    }

    fn look_after(&mut self) -> Result<bool, Fault> {
        if !self.controller.reports().is_empty() {
            self.look_at = Some(Deadline::after_ms(SETTLE_MS));
        }
        let is_due = self.look_at.is_some_and(|deadline| deadline.expired());
        if !is_due && self.used.is_some() && !self.is_silent() {
            return Ok(false);
        }
        let plugged = |ways: &[Way]| ways.iter().map(|way| way.is_plugged).collect::<Vec<_>>();
        let before = plugged(&self.ways);
        self.look_at_sockets();
        self.look_at = self.has_to_be_asked().then(|| Deadline::after_ms(LOOK_MS));
        let is_elsewhere = self.choose();
        match self.used {
            Some(_) => Ok(is_elsewhere || plugged(&self.ways) != before),
            None if self.controller.is_gone() => Err(HdaError::Gone.into()),
            None => Err(Fault { words: String::from("none of its codecs answers any more"), is_final: true, has_no_room: false }),
        }
    }

    fn rest_ms(&self) -> u64 {
        match self.look_at.is_some() || self.controller.has_reports() {
            // Whoever looks once a second need not be there on time.
            true if self.has_to_be_asked() => LOOK_MS,
            true => SETTLE_MS,
            false => REST_MS,
        }
    }
}

/// Asks a codec what is in it, and says so in the log. `None` if there is nothing to hear
/// with.
fn meet(controller: &mut Controller, address: u8) -> Option<Known> {
    let place = controller.location();
    let read = codec::read(&mut Codec {
        controller,
        address,
        until: Deadline::after_ms(READ_MS),
    });
    let graph = match read {
        Ok(graph) => graph,
        Err(codec::Fault::NoSound) => {
            log_info!("Codec {address} at {place} has nothing to do with sound");
            return None;
        }
        Err(fault) => {
            log_warn!("Codec {address} at {place} — {fault}; it is not used");
            return None;
        }
    };
    let routes = codec::routes(&graph);
    let name = format!("Codec {address} at {place} is {:04x}:{:04x}", graph.vendor >> 16, graph.vendor & 0xFFFF);
    let usable = routes.outputs.iter().chain(&routes.inputs).filter_map(|route| graph.pin(route.pin));
    let words = listed(usable.map(ToString::to_string));
    match (words.is_empty(), routes.digital.len()) {
        (false, _) => log_info!("{name}: {words}"),
        (true, 0) => log_info!("{name}: nothing to hear with or to speak into"),
        (true, _) => log_info!("{name}: only digital outputs, for screens or by a cable; they are not used"),
    }
    // For whoever looks at the log of a computer that stays silent: what its maker says
    // about it.
    let pins = graph.nodes.iter().filter_map(|node| Some((node.id, node.pin?)));
    let pins = pins.filter(|(_, pin)| pin.connection != codec::Connection::None);
    log_info!(
        "Codec {address} at {place} has {} nodes, revision {:#x}, in the computer {:04x}:{:04x}; its pins: {}",
        graph.nodes.len(),
        graph.revision,
        graph.subsystem >> 16,
        graph.subsystem & 0xFFFF,
        listed(pins.map(|(id, pin)| format!("{id:#04x} {:08x}", pin.configuration)))
    );
    (!routes.outputs.is_empty()).then_some(Known { address, graph })
}

fn name_of(way: &Way) -> String {
    device::name(way.pin.place, "Intel HD Audio")
}

fn listed(entries: impl Iterator<Item = String>) -> String {
    entries.collect::<Vec<String>>().join(", ")
}

/// How the sound goes, from the converter to the pin, and what makes it louder and
/// quieter: for the log.
fn way_in_words(route: &Route, pin: &Pin, is_mono: bool) -> String {
    let mut words = format!("{}: converter {:#04x}", pin.place, route.converter);
    for step in route.steps.iter().rev() {
        let kind = if step.node == route.pin { "pin" } else { "node" };
        let _ = write!(words, ", {kind} {:#04x}", step.node);
    }
    let _ = match &route.level {
        Some(level) => {
            let size = u32::from(level.amp.quarter_db) * 25;
            write!(words, "; volume at node {:#04x} in {} steps of {}.{:02} dB", level.node, level.highest, size / 100, size % 100)
        }
        None => write!(words, "; no amplifier for the volume, which the mixer does then"),
    };
    if is_mono {
        words.push_str("; one side only, which plays both");
    }
    words
}
