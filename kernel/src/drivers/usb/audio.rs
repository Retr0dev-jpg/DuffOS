//! Sound over USB: headsets, headphones and loudspeakers with a plug of this kind, and
//! the small boxes that make a socket out of it.
//!
//! What such a device says about itself, and what it has to be told, is in the crate
//! `duffos-audio` (`uac`), and so is what goes into each packet (`pace`); both are tested
//! there with devices that are made up. Here is what carries that: requests over the
//! control endpoint, and a [`Stream`] of packets that are handed to the controller some 40
//! ms ahead.
//!
//! The device is an [`Output`] for the engine of the sound, like that of Intel HD Audio.
//! The USB task only finds it, and says when it is gone. Between two sounds the interface is
//! in its silent setting, in which it takes nothing of the bus.
//!
//! **Who asks the device.** It answers one request at a time, and may take as long as it likes.
//! Its buttons ask over the same endpoint, and so does a program that has another interface of
//! it: whoever comes next waits for up to five seconds. The engine is some 30 ms ahead of what is
//! heard, so it never asks for anything. Each output has a task for that, [`Asker`]: it tells the
//! device how loud it should be, has everything ready to play, and takes it down again. The
//! engine leaves word what it wants, and finds the answer when it looks again ([`Talk`]). All it
//! does itself is to hand over packets, for which no device is asked.
//!
//! What a headset is spoken into is found and not used yet, since no program can record
//! anything. Its buttons are another interface, which [`super::hid`] looks after.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use duffos_audio::codec::Place;
use duffos_audio::{Frame, device};
use duffos_audio::lap::frames_in;
use duffos_audio::level::{Follower, Told};
use duffos_audio::mix::Gain;
use duffos_audio::mixer::STEP;
use duffos_audio::pace::{Line, Pace};
use duffos_audio::uac::{self, Way, Wire};
use duffos_kcore::usb::configuration::Group;
use duffos_kcore::usb::{Setup, Speed};

use crate::audio::{self, Device, Fault, Output};
use crate::boot;
use crate::klog::{log_info, log_ok, log_warn};
use crate::settings;
use crate::sync::{Signal, SpinLock};
use crate::task::{self, Level};
use crate::time::{self, Deadline};

use super::class::{Claim, ClassDriver, DeviceInfo, Function, Stage, StartError};
use super::xhci::limited::Limit;
use super::xhci::stream::{Stream, StreamSpec};
use super::xhci::{self, DeviceId, EndpointSpec, UsbError};

/// How long a device may take to answer a question about its sound when it is plugged in, and
/// afterwards, when nobody waits for that but its own task.
const FIRST_ANSWER_MS: u64 = 200;
const ANSWER_MS: u64 = 1_000;
/// How often in a row it may say nothing before it is not asked any more.
const MOST_SILENT: u8 = 3;
/// How long all its answers together may take when it is plugged in. The task that looks after
/// the ports waits for them, and with it whatever is plugged in next.
const START_MS: u64 = 3_000;
/// How long it may take to go into another setting.
const CHANGE_MS: u64 = 1_000;
/// How long it is waited for what another output still has of the bus, and how often that is looked
/// at. Somebody else may be talking to that device, which takes five seconds at the most.
const FREE_MS: u64 = 6_000;
const FREE_LOOK_MS: u64 = 10;
/// So long the sound stays as loud as it was if the device has not said yet that it is less loud
/// now. Then the mixer sees to that. Mostly the device is faster, and the sound would be too
/// quiet for a moment if both did it.
const PATIENCE_MS: u64 = 100;
/// How much sound can be on its way to a device, in milliseconds. The engine is 30 to 40
/// ahead. At 480 Mbit/s that are more packets than a stream has; what does not fit goes
/// with the next look.
const UNDER_WAY_MS: u32 = 60;
const PLACES: core::ops::RangeInclusive<u32> = 8..=240;
/// How many packets with what a device says about how fast it is can be on their way.
const FEEDBACK_PLACES: u16 = 32;
/// Nobody has to look at a device that does not play: it is said if it is gone.
const REST_MS: u64 = 60_000;

/// The driver.
pub struct Driver;

impl ClassDriver for Driver {
    fn claim(&self, device: &DeviceInfo, group: &Group) -> Option<Claim> {
        // The test driver for streams wants the loudspeaker for itself.
        if boot::safe_mode() || cfg!(feature = "stream-test") {
            return None;
        }
        let parts = uac::read(&device.configuration, group, device.speed)?;
        if parts.outputs.is_empty() {
            return None;
        }
        Some(Claim {
            interfaces: parts.interfaces(),
            // In their first setting the interfaces have none that would be used.
            endpoints: Vec::new(),
            function: Box::new(Sound { parts, is_gone: Arc::new(AtomicBool::new(false)) }),
        })
    }
}

/// A device for sound.
struct Sound {
    parts: uac::Function,
    /// Set when it is unplugged, for what the engine has of it.
    is_gone: Arc<AtomicBool>,
}

impl Function for Sound {
    fn description(&self) -> &'static str {
        "sound"
    }

    fn stage(&self) -> Stage {
        Stage::Sound
    }

    fn start(&mut self, device: &DeviceInfo) -> Result<(), StartError> {
        let mut cable = Cable {
            device: device.id,
            silent: 0,
            answer_ms: FIRST_ANSWER_MS,
            until: Some(Deadline::after_ms(START_MS)),
        };
        let mut count = 0;
        // The engine has the sound go to the one that came last, and that is to be the first
        // of them.
        for path in self.parts.outputs.iter().rev() {
            let Some(mut parts) = uac::Speaker::new(&self.parts, path, &mut cable) else {
                log_info!("{} of the USB device on port {} is not used: it has no form of sound that DuffOS knows", path.place, device.place);
                continue;
            };
            let device_name = device.name.as_ref().map(|name| name.as_str()).filter(|name| !name.is_empty());
            let name = device::name(path.place, device_name.unwrap_or("USB sound device"));
            let words = self.in_words(&parts);
            // It is as loud as it should be before anything is heard of it.
            let percent = settings::get().sound.level(path.place == Place::Headphones);
            let told = tell_level(&mut parts, &mut cable, percent);
            let talk = Arc::new(Talk::new(told));
            let asker = Asker {
                name: name.clone(),
                speed: device.speed,
                played_as: parts.way(),
                parts,
                cable: Cable { until: None, answer_ms: ANSWER_MS, ..cable },
                is_gone: self.is_gone.clone(),
                talk: talk.clone(),
            };
            if let Err(error) = super::run_aside_at("USB sound", Level::Urgent, move || asker.run()) {
                log_warn!("USB sound on port {} ({name}) — {error}; it is not used", device.place);
                continue;
            }
            log_ok!("Started USB sound on port {} ({name}; {words})", device.place);
            audio::add(Box::new(Speaker {
                name,
                place: path.place,
                is_gone: self.is_gone.clone(),
                talk,
                playing: None,
                volume: Follower::new(percent, PATIENCE_MS),
            }));
            count += 1;
        }
        if count == 0 {
            return Err(StartError::NotUsed("nothing of it could be played on".into()));
        }
        if let Some(input) = self.parts.inputs.first() {
            log_info!("{} of the USB device on port {} is not used yet: nothing can be recorded", input.place, device.place);
        }
        Ok(())
    }

    fn removed(&mut self, _device: &DeviceInfo) {
        self.is_gone.store(true, Ordering::Release);
        audio::remove_gone();
    }
}

impl Sound {
    /// How an output plays, for the log.
    fn in_words(&self, speaker: &uac::Speaker) -> String {
        let (setting, version) = (speaker.setting(), self.parts.version.name());
        format!(
            "USB audio {version}, {} Hz, {} bits, {} in {} packets a second{}{}",
            speaker.way().rate,
            setting.bits,
            match setting.channels {
                1 => "1 channel".to_string(),
                channels => format!("{channels} channels"),
            },
            setting.packets_per_second,
            if setting.feedback.is_some() { "; it says how fast it is" } else { "" },
            if speaker.has_level() { "" } else { "; no volume of its own" }
        )
    }
}

/// Carries requests to a device.
struct Cable {
    device: DeviceId,
    /// How often in a row it has said nothing.
    silent: u8,
    /// How long it gets for an answer.
    answer_ms: u64,
    /// Until when it is asked anything.
    until: Option<Deadline>,
}

impl Cable {
    fn request(&mut self, request: Setup, out: &[u8], input: &mut [u8]) -> Option<usize> {
        if self.silent >= MOST_SILENT || self.until.is_some_and(|until| until.expired()) {
            return None;
        }
        let result = xhci::control_within(self.device, request, out, input, &Limit::of_ms(self.answer_ms));
        self.silent = if result == Err(UsbError::Timeout) { self.silent + 1 } else { 0 };
        result.ok()
    }
}

impl Wire for Cable {
    fn ask(&mut self, question: Setup, answer: &mut [u8]) -> Option<usize> {
        self.request(question, &[], answer)
    }

    fn tell(&mut self, request: Setup, data: &[u8]) -> bool {
        self.request(request, data, &mut []).is_some()
    }
}

/// Tells a device how loud it should be, and returns what has come of it.
fn tell_level(parts: &mut uac::Speaker, cable: &mut Cable, percent: u8) -> Told {
    let rest = parts.set_level(cable, percent, false);
    Told { percent, rest, is_by_device: parts.has_level() }
}

/// What the engine wants of a device, and what the task that asks it has for the engine.
struct Talk {
    state: SpinLock<State>,
    /// There is something new to do for the task.
    signal: Signal,
}

struct State {
    /// How loud the device should be, until the task sees to it. Only the last wish counts.
    level: Option<u8>,
    /// How loud it is.
    told: Told,
    wish: Wish,
    /// What it plays with from now on, or why it cannot, until the engine takes it.
    begun: Option<Result<Playing, Fault>>,
    /// What it has played with, until the task takes it down. There is one such thing at a time,
    /// either here, or in `begun`, or with the engine.
    over: Option<(Playing, Leaving)>,
    /// There is something in here that the engine has not seen.
    is_new: bool,
}

/// What the engine wants a device to do.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Wish {
    Rest,
    /// To have everything ready to play.
    Play,
    /// That is so.
    Plays,
    /// Nothing any more: the engine has let go of it.
    Nothing,
}

/// How many outputs have played and are not taken down yet. Until then they have their part of the
/// bus, and may miss it where another one begins.
static LEAVING: AtomicUsize = AtomicUsize::new(0);

/// One of [`LEAVING`].
struct Leaving;

impl Leaving {
    fn new() -> Self {
        LEAVING.fetch_add(1, Ordering::AcqRel);
        Self
    }
}

impl Drop for Leaving {
    fn drop(&mut self) {
        LEAVING.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Talk {
    fn new(told: Told) -> Self {
        let state = State { level: None, told, wish: Wish::Rest, begun: None, over: None, is_new: false };
        Self { state: SpinLock::new("usb-sound", state), signal: Signal::new() }
    }
}

/// The task that asks one output of a device for everything.
struct Asker {
    name: String,
    speed: Speed,
    parts: uac::Speaker,
    /// How it has played last, as far as the log knows.
    played_as: Way,
    cable: Cable,
    is_gone: Arc<AtomicBool>,
    talk: Arc<Talk>,
}

/// One output of a device, as the engine has it.
struct Speaker {
    name: String,
    place: Place,
    is_gone: Arc<AtomicBool>,
    talk: Arc<Talk>,
    playing: Option<Playing>,
    /// What the mixer does for the volume until the device has done it.
    volume: Follower,
}

/// What there is while it plays.
struct Playing {
    stream: Stream,
    /// What the device says about how fast it is.
    feedback: Option<Stream>,
    line: Line,
    /// How many packets can be on their way.
    places: usize,
    /// When it began, by the time-stamp counter.
    began: u64,
    /// The packets that are handed over next, and how long each is. Kept, so that no memory
    /// is wanted for them each time.
    bytes: Vec<u8>,
    lengths: Vec<u16>,
}

/// Called while the controllers are locked. The engine looks at the stream a hundred times a
/// second by itself, but if there was nothing to play every moment counts.
fn on_packets(_: usize, packets: u16) {
    if packets == 0 {
        audio::look_again();
    }
}

fn fault(error: UsbError) -> Fault {
    let is_final = matches!(error, UsbError::Removed | UsbError::Controller | UsbError::Misuse | UsbError::Bandwidth);
    let words = match error {
        UsbError::Bandwidth => String::from("it needs more of the bus than is left"),
        error => error.to_string(),
    };
    Fault { words, is_final, has_no_room: error == UsbError::Bandwidth }
}

impl Asker {
    fn run(mut self) {
        while !super::is_stopping() {
            let (over, level, wish) = {
                let mut state = self.talk.state.lock();
                (state.over.take(), state.level.take(), state.wish)
            };
            if let Some((playing, _leaving)) = over {
                // The controller stops with that.
                drop(playing);
                self.silence();
            }
            if wish == Wish::Nothing {
                break;
            }
            if let Some(percent) = level {
                let told = tell_level(&mut self.parts, &mut self.cable, percent);
                let mut state = self.talk.state.lock();
                (state.told, state.is_new) = (told, true);
                drop(state);
                audio::look_again();
            } else if wish == Wish::Play {
                self.begin();
            } else {
                self.talk.signal.wait(REST_MS);
            }
        }
        // The USB task cleans up behind this one.
        super::request_attention();
    }

    /// Has the device ready to play, and leaves it to the engine, if that still wants it.
    fn begin(&mut self) {
        let begun = self.play();
        let mut state = self.talk.state.lock();
        let unwanted = if state.wish == Wish::Play {
            state.wish = if begun.is_ok() { Wish::Plays } else { Wish::Rest };
            (state.begun, state.is_new) = (Some(begun), true);
            None
        } else {
            begun.ok()
        };
        drop(state);
        if unwanted.is_some() {
            let _leaving = Leaving::new();
            drop(unwanted);
            self.silence();
        }
        audio::look_again();
    }

    /// Has it play in the best form that the bus has room for now: what was not free the last
    /// time may be by now.
    fn play(&mut self) -> Result<Playing, Fault> {
        self.parts.want_best();
        let best = self.parts.way();
        let free_by = Deadline::after_ms(FREE_MS);
        let playing = loop {
            let is_one_leaving = LEAVING.load(Ordering::Acquire) > 0;
            match self.prepare() {
                Ok(playing) => break playing,
                // What the one before this had of the bus is free in a moment.
                Err(UsbError::Bandwidth) if is_one_leaving && self.is_wanted() && !free_by.expired() => {
                    task::sleep_ms(FREE_LOOK_MS);
                }
                Err(UsbError::Bandwidth) if self.parts.need_less() => {}
                Err(error) => {
                    self.silence();
                    return Err(fault(error));
                }
            }
        };
        let way = self.parts.way();
        if way != self.played_as {
            self.played_as = way;
            let why = if way == best { "the bus has room again" } else { "the bus has no room for that" };
            log_info!("{}: {why}; it plays with {} Hz and {} bits", self.name, way.rate, self.parts.setting().bits);
        }
        Ok(playing)
    }

    /// Whether the engine still waits for it to begin.
    fn is_wanted(&self) -> bool {
        !super::is_stopping() && self.talk.state.lock().wish == Wish::Play
    }

    fn interface(&self) -> u8 {
        self.parts.path().interface
    }

    /// Puts the interface into the setting in which it takes nothing.
    fn silence(&self) {
        if !self.is_gone.load(Ordering::Acquire) {
            let limit = Limit::of_ms(CHANGE_MS);
            // If it stays in the other one, it has nothing to play there.
            let _ = xhci::set_interface_within(self.cable.device, self.interface(), 0, &[], &limit);
        }
    }

    /// Has everything ready to play in the form that is chosen. Nothing moves yet.
    fn prepare(&mut self) -> Result<Playing, UsbError> {
        let rate = self.parts.before_setting(&mut self.cable);
        let (interface, setting) = (self.interface(), self.parts.setting());
        let data = EndpointSpec::new(self.speed, interface, &setting.endpoint).ok_or(UsbError::Misuse)?;
        let feedback = setting.feedback.and_then(|endpoint| {
            Some((EndpointSpec::new(self.speed, interface, &endpoint)?, endpoint.period_bytes(self.speed)))
        });
        let specs: Vec<EndpointSpec> = [data].into_iter().chain(feedback.map(|(spec, _)| spec)).collect();
        let limit = Limit::of_ms(CHANGE_MS);
        xhci::set_interface_within(self.cable.device, interface, setting.number, &specs, &limit)?;
        self.parts.after_setting(&mut self.cable);

        let is_fast = matches!(self.speed, Speed::High | Speed::Super);
        let pace = Pace::new(rate, setting.packets_per_second, is_fast);
        let line = Line::new(pace, setting.layout, setting.packet_bytes).ok_or(UsbError::Misuse)?;
        let places = (setting.packets_per_second * UNDER_WAY_MS / 1000).clamp(*PLACES.start(), *PLACES.end());
        let spec = StreamSpec { endpoint: data.index(), packets: places as u16, packet_bytes: line.packet_bytes() };
        Ok(Playing {
            stream: Stream::open(self.cable.device, &spec, on_packets, 0)?,
            // A device that is not listened to plays all the same.
            feedback: feedback.and_then(|(spec, bytes)| self.listen(&spec, bytes).ok()),
            line,
            places: places as usize,
            began: 0,
            bytes: Vec::new(),
            lengths: Vec::new(),
        })
    }

    /// What the device says about how fast it is goes there.
    fn listen(&self, spec: &EndpointSpec, packet_bytes: u16) -> Result<Stream, UsbError> {
        let spec = StreamSpec { endpoint: spec.index(), packets: FEEDBACK_PLACES, packet_bytes };
        // The engine reads it whenever it looks.
        Stream::open(self.cable.device, &spec, |_, _| {}, 0)
    }
}

impl Playing {
    /// Lets it play. From here on somebody has to look every few hundredths of a second.
    fn begin(&mut self) -> Result<(), UsbError> {
        if self.feedback.as_mut().is_some_and(|feedback| feedback.start().is_err()) {
            self.feedback = None;
        }
        self.send()?;
        self.stream.start()?;
        self.began = time::stamp();
        Ok(())
    }

    /// Hands over what waits, as far as there is room.
    fn send(&mut self) -> Result<(), UsbError> {
        self.bytes.clear();
        self.lengths.clear();
        self.line.cut(self.places, &mut self.bytes, &mut self.lengths);
        if !self.lengths.is_empty() {
            self.stream.push_all(&self.bytes, &self.lengths)?;
        }
        Ok(())
    }

    /// Takes what the device has said about how fast it is.
    fn listen(&mut self) {
        let mut said = [0; 4];
        // No more than can have come since the last look: the device decides how much it says.
        for _ in 0..FEEDBACK_PLACES {
            let Some(feedback) = &mut self.feedback else {
                return;
            };
            match feedback.pop(&mut said) {
                Ok(Some(Ok(length))) => self.line.told(&said[..length]),
                Ok(Some(Err(_))) => {}
                Ok(None) => return,
                Err(_) => self.feedback = None,
            }
        }
    }

    fn played(&mut self) -> Result<u64, Fault> {
        self.listen();
        // This looks at what the controller has reported, which the counters have then.
        self.stream.queued().map_err(fault)?;
        let counters = self.stream.counters();
        let settled = counters.moved + counters.missed + counters.failed;
        let time = frames_in(time::stamp().saturating_sub(self.began), time::tsc_hz());
        let played = self.line.played(settled, time).map_err(|wrong| Fault { words: wrong.to_string(), is_final: false, has_no_room: false })?;
        self.send().map_err(fault)?;
        Ok(played)
    }
}

impl Output for Speaker {
    fn name(&self) -> String {
        self.name.clone()
    }

    fn devices(&self) -> Vec<Device> {
        alloc::vec![Device {
            name: self.name.clone(),
            is_in_use: true,
            is_first_choice: true,
            is_headphones: self.place == Place::Headphones,
            is_empty: false,
        }]
    }

    fn prefer(&mut self, _device: Option<usize>) -> bool {
        false
    }

    fn begin(&mut self) -> Result<bool, Fault> {
        if self.playing.is_some() {
            self.end();
        }
        let mut state = self.talk.state.lock();
        let Some(begun) = state.begun.take() else {
            let is_asked = state.wish == Wish::Rest;
            if is_asked {
                state.wish = Wish::Play;
            }
            drop(state);
            if is_asked {
                self.talk.signal.raise();
            }
            return Ok(false);
        };
        drop(state);
        let begins = self.playing.insert(begun?).begin();
        begins.inspect_err(|_| self.end()).map_err(fault)?;
        Ok(true)
    }

    fn played(&mut self) -> Result<u64, Fault> {
        self.playing.as_mut().ok_or(UsbError::Misuse).map_err(fault)?.played()
    }

    fn put(&mut self, at: u64, frames: &[Frame; STEP]) {
        if let Some(playing) = &mut self.playing {
            playing.line.put(at, frames);
            // What is wrong is said at the next look, which finds it as well.
            let _ = playing.send();
        }
    }

    fn end(&mut self) {
        self.volume.is_silenced();
        let mut state = self.talk.state.lock();
        // Why it could not begin says nothing about the next time.
        let begun = state.begun.take();
        if state.wish == Wish::Rest {
            // What was taken is given back outside the lock.
            drop(state);
            return;
        }
        state.wish = Wish::Rest;
        // It may have been ready before anybody took it. If it was not, the one before may still
        // wait to be taken down.
        let unused = begun.and_then(Result::ok);
        if let Some(playing) = self.playing.take().or(unused) {
            state.over = Some((playing, Leaving::new()));
        }
        drop(state);
        self.talk.signal.raise();
    }

    fn set_level(&mut self, percent: u8, is_muted: bool) -> Gain {
        let mut state = self.talk.state.lock();
        let told = state.told;
        if self.volume.want(percent, told, time::uptime_ms()) {
            state.level = Some(percent);
            drop(state);
            self.talk.signal.raise();
        }
        if percent == 0 || is_muted {
            self.volume.is_silenced();
            return Gain::SILENT;
        }
        self.volume.gain(told)
    }

    fn look_after(&mut self) -> Result<bool, Fault> {
        let is_late = self.volume.is_late(time::uptime_ms());
        Ok(core::mem::take(&mut self.talk.state.lock().is_new) || is_late)
    }

    fn is_gone(&self) -> bool {
        self.is_gone.load(Ordering::Acquire)
    }

    fn rest_ms(&self) -> u64 {
        REST_MS
    }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        self.end();
        self.talk.state.lock().wish = Wish::Nothing;
        self.talk.signal.raise();
    }
}
