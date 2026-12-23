//! Test builds only: runs the streams of the controller driver on devices that
//! QEMU has, for the test scenarios `b-usb-stream*`. The drivers for sound over
//! USB and for network adapters, which will use them, come later.
//!
//! A loudspeaker gets three seconds of packets with their numbers in them, one a
//! millisecond, and is then played to until it is pulled out. A network adapter is
//! asked for answers in bursts, which arrive while others are on their way, and is
//! listened to for as long. What has become of the packets is in the log.
//!
//! With the feature `stream-test` this is a driver like the others. Without it, it
//! takes no device.

use alloc::boxed::Box;
use alloc::format;
use alloc::vec;
use alloc::vec::Vec;

use duffos_kcore::usb::configuration::{self, Group};
use duffos_kcore::usb::{Setup, TransferType};

use crate::klog::{log_fail, log_info, log_ok};
use crate::mm::dma::DmaBuffer;
use crate::sync::Signal;
use crate::task::{self, TaskId};
use crate::time;

use super::class::{Claim, ClassDriver, DeviceInfo, Function, Stage, StartError};
use super::topology::Place;
use super::xhci::stream::{Stream, StreamSpec};
use super::xhci::{self, DeviceId, EndpointSpec, UsbError};

/// The class of loudspeakers and microphones, and the part of one that carries
/// the sound.
const AUDIO_STREAMING: (u8, u8) = (0x01, 0x02);
/// QEMU's network adapter, and those of Linux that speak RNDIS like it.
const NETWORK_ADAPTER: (u16, u16) = (0x0525, 0xA4A2);
/// The class of the interface of such an adapter that carries the frames.
const COMMUNICATION_DATA: u8 = 0x0A;

/// How many packets are played and counted.
const SOUND_PACKETS: u32 = 3000;
/// How many of them are on their way at a time: a few times as many as are played
/// before somebody looks at a controller that does not interrupt.
const SOUND_PACKETS_UNDER_WAY: u16 = 64;
/// How often a stream is stopped as soon as it was started.
const QUICK_STOPS: usize = 16;
/// How many answers are asked for at a time, and how often.
const BURST: u32 = 8;
const BURSTS: u32 = 32;
/// Longest time without anything happening.
const PATIENCE_MS: u64 = 5000;

/// Raised when something has happened to a stream. The place of a signal is what
/// the stream is opened with.
static HAPPENED: [Signal; 2] = [Signal::new(), Signal::new()];
const SOUND: usize = 0;
const NETWORK: usize = 1;

fn on_packets(stream: usize, _: u16) {
    HAPPENED[stream].raise();
}

/// The driver.
pub struct Driver;

impl ClassDriver for Driver {
    fn claim(&self, device: &DeviceInfo, group: &Group) -> Option<Claim> {
        if !cfg!(feature = "stream-test") {
            return None;
        }
        let number = group.only_interface()?;
        let code = device.interface(number)?.header.code;
        let (endpoints, test) = if (code.class, code.subclass) == AUDIO_STREAMING {
            (vec![], Test::Sound { interface: number })
        } else if (device.vendor, device.product) == NETWORK_ADAPTER && code.class == COMMUNICATION_DATA {
            let interface = device.interface(number)?;
            let answers = EndpointSpec::new(device.speed, number, &interface.find_endpoint(TransferType::Bulk, true)?)?;
            let requests = EndpointSpec::new(device.speed, number, &interface.find_endpoint(TransferType::Bulk, false)?)?;
            let test = Test::Network {
                answers: answers.index(),
                requests: requests.index(),
            };
            (vec![answers, requests], test)
        } else {
            return None;
        };
        Some(Claim {
            interfaces: vec![number],
            endpoints,
            function: Box::new(Tried { test, task: None }),
        })
    }
}

/// What is tried on an interface.
#[derive(Clone, Copy)]
enum Test {
    Sound { interface: u8 },
    Network { answers: u8, requests: u8 },
}

/// A test, and the task that carries it out.
struct Tried {
    test: Test,
    task: Option<TaskId>,
}

impl Drop for Tried {
    fn drop(&mut self) {
        // The device is gone by now, and the task has been told. A task that has
        // ended keeps its stack until somebody has waited for it.
        if let Some(task) = self.task {
            task::join(task, PATIENCE_MS);
        }
    }
}

impl Function for Tried {
    fn description(&self) -> &'static str {
        match self.test {
            Test::Sound { .. } => "sound test",
            Test::Network { .. } => "network test",
        }
    }

    fn stage(&self) -> Stage {
        Stage::Input
    }

    fn start(&mut self, device: &DeviceInfo) -> Result<(), StartError> {
        let (id, place) = (device.id, device.place);
        let started = match self.test {
            Test::Sound { interface } => {
                let speaker = Speaker::find(device, interface).ok_or_else(|| {
                    StartError::Unusable("it has no setting in which it takes sound".into())
                })?;
                task::spawn("usb-sound-test", move || say_the_end(SOUND, place, speaker.test(place)))
            }
            Test::Network { answers, requests } => {
                let adapter = Adapter { id, answers, requests };
                task::spawn("usb-network-test", move || say_the_end(NETWORK, place, adapter.test(place)))
            }
        };
        self.task = Some(started.map_err(|error| StartError::Failed(format!("{error}")))?);
        Ok(())
    }

    fn removed(&mut self, _device: &DeviceInfo) {}
}

/// Every test ends with an error: that the device or the controller is gone, if
/// all is well.
fn say_the_end(test: usize, place: Place, end: UsbError) {
    let what = ["sound", "network"][test];
    if matches!(end, UsbError::Removed | UsbError::Controller) {
        log_ok!("Ended USB {what} test on port {place} ({end})");
    } else {
        log_fail!("USB {what} test on port {place} — {end}");
    }
}

/// Waits until something happens to a stream, for as long as `is_over` says no.
fn wait_for(test: usize, mut is_over: impl FnMut() -> Result<bool, UsbError>) -> Result<(), UsbError> {
    while !is_over()? {
        if !HAPPENED[test].wait(PATIENCE_MS) && !is_over()? {
            return Err(UsbError::Timeout);
        }
    }
    Ok(())
}

/// A loudspeaker.
struct Speaker {
    id: DeviceId,
    interface: u8,
    /// The number of the setting in which it takes sound, and its endpoint there.
    setting: u8,
    endpoint: EndpointSpec,
    packet_bytes: u16,
}

impl Speaker {
    fn find(device: &DeviceInfo, interface: u8) -> Option<Self> {
        configuration::settings(&device.configuration).filter(|setting| setting.header.number == interface).find_map(|setting| {
            let endpoint = setting.find_endpoint(TransferType::Isochronous, false)?;
            Some(Self {
                id: device.id,
                interface,
                setting: setting.header.setting,
                endpoint: EndpointSpec::new(device.speed, interface, &endpoint)?,
                packet_bytes: endpoint.period_bytes(device.speed),
            })
        })
    }

    fn open(&self) -> Result<Stream, UsbError> {
        let spec = StreamSpec {
            endpoint: self.endpoint.index(),
            packets: SOUND_PACKETS_UNDER_WAY,
            packet_bytes: self.packet_bytes,
        };
        Stream::open(self.id, &spec, on_packets, SOUND)
    }

    /// Fills the stream from the packet with the number `next` on, until all places
    /// are taken or there are `end` packets.
    ///
    /// Every packet has its number in it, for whoever looks at what has arrived: two
    /// digits to the base of 100, one for each side. The volume of the device does
    /// something to the values, so they are far apart.
    fn fill(&self, stream: &mut Stream, next: &mut u32, end: u32) -> Result<(), UsbError> {
        while *next < end {
            let digit = |digit: u32| ((digit % 100) as i16 - 50) * 256;
            let [a, b] = digit(*next / 100).to_le_bytes();
            let [c, d] = digit(*next).to_le_bytes();
            let packet: Vec<u8> = [a, b, c, d].into_iter().cycle().take(self.packet_bytes as usize).collect();
            if !stream.push(&packet)? {
                break;
            }
            *next += 1;
        }
        Ok(())
    }

    fn test(&self, place: Place) -> UsbError {
        self.play_and_go_on(place).unwrap_or_else(|error| error)
    }

    /// Returns why the sound has ended.
    fn play_and_go_on(&self, place: Place) -> Result<UsbError, UsbError> {
        // A setting that it does not have: the controller has been told of the
        // endpoint by the time the device says no.
        match xhci::set_interface(self.id, self.interface, u8::MAX, &[self.endpoint]) {
            Err(UsbError::Stall) => log_ok!("USB sound test on port {place}: refuses setting {}, as it should", u8::MAX),
            Err(error) => return Err(error),
            Ok(()) => log_fail!("USB sound test on port {place} — takes setting {}, which it does not have", u8::MAX),
        }
        if !matches!(self.open(), Err(UsbError::Misuse)) {
            log_fail!("USB sound test on port {place} — there is an endpoint that belongs to no setting");
        }

        xhci::set_interface(self.id, self.interface, self.setting, &[self.endpoint])?;
        let mut stream = self.open()?;
        // The endpoint is in use.
        if !matches!(self.open(), Err(UsbError::Misuse))
            || xhci::set_interface(self.id, self.interface, 0, &[]) != Err(UsbError::Misuse)
        {
            log_fail!("USB sound test on port {place} — something else can have the endpoint of a stream");
        }
        let mut next = 0;
        self.fill(&mut stream, &mut next, SOUND_PACKETS)?;
        let begin = time::uptime_ms();
        stream.start()?;
        wait_for(SOUND, || {
            self.fill(&mut stream, &mut next, SOUND_PACKETS)?;
            Ok(next == SOUND_PACKETS && stream.queued()? == 0)
        })?;
        let took = time::uptime_ms() - begin;
        let counters = stream.counters();
        log_ok!(
            "USB sound test on port {place}: {SOUND_PACKETS} packets of {} bytes, {} played, {} late, {} lost",
            self.packet_bytes,
            counters.moved,
            counters.missed,
            counters.failed
        );
        log_info!("They took {took} ms; the loudspeaker had nothing to play {} times", counters.empty);

        // A stream that has stopped begins with what is put into it next.
        self.fill(&mut stream, &mut 0, SOUND_PACKETS_UNDER_WAY as u32)?;
        stream.stop()?;
        if stream.queued()? != 0 {
            log_fail!("USB sound test on port {place} — a stream that was stopped has something left to play");
        }
        // Also one that has only just begun.
        let silence = vec![0; self.packet_bytes as usize];
        for _ in 0..QUICK_STOPS {
            while stream.push(&silence)? {}
            stream.start()?;
            stream.stop()?;
            if stream.queued()? != 0 {
                log_fail!("USB sound test on port {place} — a stream that was stopped at once has something left to play");
            }
        }
        drop(stream);
        xhci::set_interface(self.id, self.interface, 0, &[])?;
        xhci::set_interface(self.id, self.interface, self.setting, &[self.endpoint])?;
        let mut stream = self.open()?;
        stream.start()?;
        log_ok!("USB sound test on port {place}: goes on until the device is pulled out");
        let mut next = 0;
        let end = wait_for(SOUND, || {
            self.fill(&mut stream, &mut next, u32::MAX)?;
            Ok(false)
        });
        let counters = stream.counters();
        if counters.moved > next as u64 {
            log_fail!("USB sound test on port {place} — more was played than there is");
        }
        log_info!(
            "USB sound test on port {place}: played {} of {next} packets, {} late, {} lost",
            counters.moved,
            counters.missed,
            counters.failed
        );
        Ok(end.err().unwrap_or(UsbError::Timeout))
    }
}

/// A network adapter that takes the frames inside of messages of a protocol called
/// RNDIS.
struct Adapter {
    id: DeviceId,
    answers: u8,
    requests: u8,
}

/// The interface that the adapter is told on what to do, and the request for that.
const RNDIS_CONTROL: u8 = 0;
const SEND_ENCAPSULATED_COMMAND: u8 = 0;
/// The size of what is before a frame, and the longest message.
const RNDIS_HEADER_BYTES: usize = 44;
const RNDIS_MESSAGE_BYTES: u16 = 2048;
/// "Who has the address 10.0.2.2? Tell 10.0.2.15", which QEMU answers itself, and
/// how the answer begins.
const QUESTION: [u8; 42] = [
    0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x52, 0x54, 0x00, 0x12, 0x34, 0x99, 0x08, 0x06, // to everybody, from us: ARP
    0x00, 0x01, 0x08, 0x00, 0x06, 0x04, 0x00, 0x01, // a question about an address of IPv4
    0x52, 0x54, 0x00, 0x12, 0x34, 0x99, 10, 0, 2, 15, // from
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 10, 0, 2, 2, // to
];
const ANSWER: [u8; 10] = [0x08, 0x06, 0x00, 0x01, 0x08, 0x00, 0x06, 0x04, 0x00, 0x02];

impl Adapter {
    fn test(&self, place: Place) -> UsbError {
        self.ask_and_listen(place).unwrap_or_else(|error| error)
    }

    /// Sends a message of 32-bit words to the adapter itself.
    fn tell(&self, words: &[u32]) -> Result<(), UsbError> {
        let message: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
        let request = Setup::class_interface(false, SEND_ENCAPSULATED_COMMAND, 0, RNDIS_CONTROL, message.len() as u16);
        xhci::control(self.id, request, &message, &mut []).map(drop)
    }

    /// Returns why nothing can be heard any more.
    fn ask_and_listen(&self, place: Place) -> Result<UsbError, UsbError> {
        // "Initialize", and "let all frames through".
        self.tell(&[2, 24, 1, 1, 0, RNDIS_MESSAGE_BYTES as u32])?;
        self.tell(&[5, 32, 2, 0x0001_010E, 4, 20, 0, 0x0F])?;

        let spec = StreamSpec {
            endpoint: self.answers,
            packets: BURST as u16,
            packet_bytes: RNDIS_MESSAGE_BYTES,
        };
        let mut stream = Stream::open(self.id, &spec, on_packets, NETWORK)?;
        stream.start()?;

        let length = RNDIS_HEADER_BYTES + QUESTION.len();
        let mut question = DmaBuffer::new(length).ok_or(UsbError::OutOfMemory)?;
        // A frame: where it begins, counted from the third word, and its length.
        for (index, word) in [1, length as u32, RNDIS_HEADER_BYTES as u32 - 8, QUESTION.len() as u32].into_iter().enumerate() {
            question.write_word(index * 4, word);
        }
        question.write(RNDIS_HEADER_BYTES, &QUESTION);

        let (mut answers, mut others) = (0, 0);
        for burst in 1..=BURSTS {
            for _ in 0..BURST {
                let sent = xhci::transfer(self.id, self.requests, question.phys(), length, PATIENCE_MS);
                if matches!(sent, Err(UsbError::Endpoint | UsbError::Removed | UsbError::Controller)) {
                    question.abandon();
                }
                sent?;
            }
            wait_for(NETWORK, || {
                listen(&mut stream, &mut answers, &mut others)?;
                Ok(answers >= burst * BURST)
            })?;
        }
        let counters = stream.counters();
        log_ok!(
            "USB network test on port {place}: {} questions, {answers} answers, {} messages lost",
            BURST * BURSTS,
            counters.failed
        );
        log_info!("USB network test on port {place}: listens until the device is pulled out ({others} other messages)");
        let end = loop {
            match listen(&mut stream, &mut answers, &mut others) {
                Ok(()) => HAPPENED[NETWORK].wait(PATIENCE_MS),
                Err(error) => break error,
            };
        };
        Ok(end)
    }
}

/// Counts the messages that have arrived.
fn listen(stream: &mut Stream, answers: &mut u32, others: &mut u32) -> Result<(), UsbError> {
    let mut message = [0; RNDIS_MESSAGE_BYTES as usize];
    while let Some(arrived) = stream.pop(&mut message)? {
        // Behind the header and two addresses.
        let is_answer = message[..arrived?].get(RNDIS_HEADER_BYTES + 12..).is_some_and(|frame| frame.starts_with(&ANSWER));
        *(if is_answer { &mut *answers } else { &mut *others }) += 1;
    }
    Ok(())
}
