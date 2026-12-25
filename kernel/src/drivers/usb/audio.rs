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
//! The task `sound` does everything with it; the USB task only finds it, and says when it
//! is gone. Between two sounds the interface is in its silent setting, in which it takes
//! nothing of the bus.
//!
//! What a headset is spoken into is found and not used yet, since no program can record
//! anything. Its buttons are another interface, which [`super::hid`] looks after.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

use duffos_audio::codec::Place;
use duffos_audio::{Frame, device};
use duffos_audio::lap::frames_in;
use duffos_audio::mix::Gain;
use duffos_audio::mixer::STEP;
use duffos_audio::pace::{Line, Pace};
use duffos_audio::uac::{self, Wire};
use duffos_kcore::usb::configuration::Group;
use duffos_kcore::usb::{Setup, Speed};

use crate::audio::{self, Device, Fault, Output};
use crate::boot;
use crate::klog::{log_info, log_ok};
use crate::time::{self, Deadline};

use super::class::{Claim, ClassDriver, DeviceInfo, Function, Stage, StartError};
use super::xhci::limited::Limit;
use super::xhci::stream::{Stream, StreamSpec};
use super::xhci::{self, DeviceId, EndpointSpec, UsbError};

/// How long a device may take to answer a question about its sound. One that plays has to
/// go on meanwhile.
const ANSWER_MS: u64 = 200;
/// How often in a row it may say nothing before it is not asked any more.
const MOST_SILENT: u8 = 3;
/// How long all its answers together may take when it is plugged in. The task that looks after
/// the ports waits for them, and with it whatever is plugged in next.
const START_MS: u64 = 3_000;
/// How long it may take to go into another setting.
const CHANGE_MS: u64 = 1_000;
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
        let mut cable = Cable { device: device.id, silent: 0, until: Some(Deadline::after_ms(START_MS)) };
        let mut count = 0;
        // The engine has the sound go to the one that came last, and that is to be the first
        // of them.
        for path in self.parts.outputs.iter().rev() {
            let Some(parts) = uac::Speaker::new(&self.parts, path, &mut cable) else {
                log_info!("{} of the USB device on port {} is not used: it has no form of sound that DuffOS knows", path.place, device.place);
                continue;
            };
            let device_name = device.name.as_ref().map(|name| name.as_str()).filter(|name| !name.is_empty());
            let speaker = Speaker {
                name: device::name(path.place, device_name.unwrap_or("USB sound device")),
                speed: device.speed,
                parts,
                cable: Cable { until: None, ..cable },
                is_gone: self.is_gone.clone(),
                playing: None,
            };
            log_ok!("Started USB sound on port {} ({}; {})", device.place, speaker.name, self.in_words(&speaker.parts));
            audio::add(Box::new(speaker));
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
    /// Until when it is asked anything.
    until: Option<Deadline>,
}

impl Cable {
    fn request(&mut self, request: Setup, out: &[u8], input: &mut [u8]) -> Option<usize> {
        if self.silent >= MOST_SILENT || self.until.is_some_and(|until| until.expired()) {
            return None;
        }
        let result = xhci::control_within(self.device, request, out, input, &Limit::of_ms(ANSWER_MS));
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

/// One output of a device.
struct Speaker {
    name: String,
    speed: Speed,
    parts: uac::Speaker,
    cable: Cable,
    is_gone: Arc<AtomicBool>,
    playing: Option<Playing>,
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
    Fault { words, is_final }
}

impl Speaker {
    fn interface(&self) -> u8 {
        self.parts.path().interface
    }

    /// Puts the interface into the setting in which it takes nothing.
    fn silence(&self) {
        if !self.is_gone() {
            let limit = Limit::of_ms(CHANGE_MS);
            // If it stays in the other one, it has nothing to play there.
            let _ = xhci::set_interface_within(self.cable.device, self.interface(), 0, &[], &limit);
        }
    }

    /// Has the device play in the best form that it has left.
    fn play(&mut self) -> Result<Playing, UsbError> {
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
        let mut playing = Playing {
            stream: Stream::open(self.cable.device, &spec, on_packets, 0)?,
            // A device that is not listened to plays all the same.
            feedback: feedback.and_then(|(spec, bytes)| self.listen(&spec, bytes).ok()),
            line,
            places: places as usize,
            began: 0,
            bytes: Vec::new(),
            lengths: Vec::new(),
        };
        playing.send()?;
        playing.stream.start()?;
        playing.began = time::stamp();
        Ok(playing)
    }

    /// Has the device say how fast it is.
    fn listen(&self, spec: &EndpointSpec, packet_bytes: u16) -> Result<Stream, UsbError> {
        let spec = StreamSpec { endpoint: spec.index(), packets: FEEDBACK_PLACES, packet_bytes };
        // The engine reads it whenever it looks.
        let mut stream = Stream::open(self.cable.device, &spec, |_, _| {}, 0)?;
        stream.start()?;
        Ok(stream)
    }
}

impl Playing {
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
        let played = self.line.played(settled, time).map_err(|wrong| Fault { words: wrong.to_string(), is_final: false })?;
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
            is_headphones: self.parts.path().place == Place::Headphones,
            is_empty: false,
        }]
    }

    fn prefer(&mut self, _device: Option<usize>) -> bool {
        false
    }

    fn begin(&mut self) -> Result<(), Fault> {
        self.end();
        loop {
            match self.play() {
                Ok(playing) => {
                    self.playing = Some(playing);
                    return Ok(());
                }
                Err(UsbError::Bandwidth) if self.parts.need_less() => {
                    log_info!("{}: the bus has no room for that; it plays with {} Hz and {} bits", self.name, self.parts.way().rate, self.parts.setting().bits);
                }
                Err(error) => {
                    self.silence();
                    return Err(fault(error));
                }
            }
        }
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
        if self.playing.take().is_some() {
            self.silence();
        }
    }

    fn set_level(&mut self, percent: u8, is_muted: bool) -> Gain {
        self.parts.set_level(&mut self.cable, percent, is_muted)
    }

    fn look_after(&mut self) -> Result<bool, Fault> {
        Ok(false)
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
    }
}
