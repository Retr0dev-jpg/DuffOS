//! The USB lab: USB devices that the runner plays in a scripted session.
//!
//! QEMU has a keyboard, a mouse and a tablet, all of them plain ones, and it has
//! no touchpad at all. What DuffOS makes of other devices, and of those that lie
//! about themselves, a scenario can only show if somebody plays them. QEMU is
//! started with the device `usb-redir`, a device that is somewhere else: it
//! connects to a port the lab listens on, sends every request of its machine
//! over that connection, and takes the answers and the reports back the same way
//! ([`protocol`]).
//!
//! The lab has one device, on one port of the USB controller, and it can be
//! pulled out and plugged in again while the machine runs. The devices are:
//!
//! - [`keyboard`]: one with a bit for every key and without the boot protocol;
//! - [`touchpad`]: one of the precision kind, for five fingers;
//! - [`echo`]: one for programs, which gives back what it gets;
//! - [`printer`]: one of several printers;
//! - [`headset`]: something that plays, and has a clock of its own;
//! - [`camera`]: one of several cameras, which films bars and counts;
//! - [`bluetooth`]: an adapter for Bluetooth, with keyboards, mice and strangers around it;
//! - [`reader`]: a card reader, whose cards are further disks of the machine;
//! - [`liar`]: a device that is not as it should be, in one of many ways.
//!
//! What the device is told and what it refuses, the lab says in lines that begin
//! with the name of the device. A scenario waits for them with `wait-usb`, and
//! tells the lab what to do with `usb-lab ...`; the steps are described in
//! `script/usb_lab.rs`.
//!
//! What this proves is that the drivers go with **our own reading** of the
//! specifications, and roughly what time the bus takes. A device of the real
//! world can differ from both.
//!
//! A new device is a file with a [`Device`] in it and a line in [`DEVICES`].

mod bluetooth;
mod camera;
mod descriptors;
mod echo;
mod headset;
mod keyboard;
mod liar;
mod printer;
mod protocol;
mod reader;
mod touchpad;

use std::collections::VecDeque;
use std::io::{ErrorKind, Read};
use std::net::{Ipv4Addr, TcpListener};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::lab::send_all;
use crate::{Output, Result};

use descriptors::{Answer, Descriptors, REPORTS, Setup, Tables};
use protocol::{Reader, Reply, Request};

pub use reader::{Card, NAME as CARD_READER};

/// A device that the lab plays.
trait Device: Send {
    /// What it says about itself.
    fn descriptors(&self) -> &Descriptors;

    /// Whether it works at 480 Mbit/s, and not at 12.
    fn is_fast(&self) -> bool {
        false
    }

    /// The cards of the scenario, for one that cards are put into.
    fn has_cards(&mut self, _cards: &[Card]) {}

    /// It is plugged in: it knows nothing any more of what it was told before,
    /// and nobody touches it. `words` are those behind `plug`.
    fn plug(&mut self, words: &[String]) -> Result<()>;

    /// The port was reset: what the machine told it is forgotten, but a key that
    /// is held is still held.
    fn reset(&mut self);

    /// Answers a request that not every device knows. What is worth a line in
    /// the lab's log goes to `said`.
    fn control(&mut self, setup: Setup, data: &[u8], said: &mut Vec<String>) -> Answer;

    /// Answers a request that it has said nothing to yet, after so long, or still says nothing.
    fn answer_later(&mut self, _setup: Setup, _data: &[u8], _waits_for: Duration, _said: &mut Vec<String>) -> Answer {
        Answer::Nothing
    }

    /// An interface is in this setting from now on.
    fn choose(&mut self, _interface: u8, _setting: u8) {}

    /// An endpoint is to forget that it has refused something, whether it has or not.
    fn endpoint_begins_anew(&mut self, _endpoint: u8) {}

    /// Takes bytes over a bulk endpoint. After [`Answer::Nothing`] it is asked again soon, until
    /// the machine does not want to wait any more.
    fn take(&mut self, _endpoint: u8, _data: &[u8]) -> Answer {
        Answer::Stall
    }

    /// Gives up to `most` bytes over a bulk endpoint. [`Answer::Nothing`] as above.
    fn give(&mut self, _endpoint: u8, _most: usize) -> Answer {
        Answer::Stall
    }

    /// Takes a report over an interrupt endpoint. What is worth a line in the lab's log goes to `said`.
    fn be_told(&mut self, _endpoint: u8, _report: &[u8], _said: &mut Vec<String>) {}

    /// Takes a packet of a stream, over an isochronous endpoint.
    fn hear(&mut self, _endpoint: u8, _packet: &[u8]) {}

    /// Gives the next packet of a stream, if its time has come.
    fn speak(&mut self, _endpoint: u8) -> Option<Vec<u8>> {
        None
    }

    /// Whether a packet of a stream without bytes is one that was lost on the way. For most devices
    /// it is one that says that there is nothing to say.
    fn loses_packets(&self) -> bool {
        false
    }

    /// The machine does not wait any more for these bytes to be taken, or for some to be given.
    /// Of the first QEMU tells it that they were taken, all of them. Whether that is worth a
    /// line in the lab's log.
    fn call_off(&mut self, _endpoint: u8, _data: &[u8]) -> bool {
        true
    }

    /// The machine did not wait any more when these bytes were given, and QEMU has dropped them.
    fn take_back(&mut self, _endpoint: u8, _data: &[u8]) {}

    /// Time has passed: for one that does something by itself.
    fn go_on(&mut self, _now: Instant, _said: &mut Vec<String>) {}

    /// The documents that have come since the last time, for one that gets such, or what it
    /// has played.
    fn documents(&mut self) -> Vec<Vec<u8>> {
        Vec::new()
    }

    /// Does what a step of the scenario says: moves a finger, presses a key.
    /// Reports that come of it are given by [`Device::report`].
    fn order(&mut self, words: &[String]) -> Result<()>;

    /// The next report, if there is one and its time has come. This is asked as
    /// long as the machine wants reports.
    fn report(&mut self, now: Instant) -> Option<Vec<u8>>;

    /// Whether everything that the orders asked for is done.
    fn is_at_rest(&self) -> bool;
}

/// The name of a device, and what makes one.
type Kind = (&'static str, fn() -> Box<dyn Device>);

/// The devices by the names scripts use.
const DEVICES: &[Kind] = &[
    (keyboard::NAME, || Box::new(keyboard::Keyboard::new())),
    (touchpad::NAME, || Box::new(touchpad::Touchpad::new())),
    (echo::NAME, || Box::new(echo::Echo::new())),
    (printer::NAME, || Box::new(printer::Printer::new())),
    (headset::NAME, || Box::new(headset::Headset::new())),
    (camera::NAME, || Box::new(camera::Camera::new())),
    (bluetooth::NAME, || Box::new(bluetooth::Bluetooth::new())),
    (reader::NAME, || Box::new(reader::Reader::new())),
    (liar::NAME, || Box::new(liar::Liar::new())),
];

/// A device from the list, as a script asks for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    name: &'static str,
    /// The words behind its name, for plugging it in.
    words: Vec<String>,
    /// The cards that can be put into it. Where they are is known when the disks of the
    /// machine are made.
    pub cards: Vec<Card>,
}

impl Wanted {
    /// Reads the words of `option usb-lab`.
    pub fn parse(words: &[String]) -> Result<Self> {
        let (name, words) = words.split_first().ok_or("usb-lab: which device?")?;
        let (name, make) = DEVICES.iter().find(|(known, _)| known == name).ok_or_else(|| {
            let known: Vec<&str> = DEVICES.iter().map(|(name, _)| *name).collect();
            format!("the USB lab has no {name:?}, only: {}", known.join(", "))
        })?;
        let wanted = Self { name, words: words.to_vec(), cards: Vec::new() };
        if wanted.is_there_from_the_start() {
            make().plug(words)?;
        }
        Ok(wanted)
    }

    fn device(&self) -> Box<dyn Device> {
        let (_, make) = DEVICES.iter().find(|(known, _)| *known == self.name).expect("it is from the list");
        let mut device = make();
        device.has_cards(&self.cards);
        device
    }

    /// What it is, by the name scripts use.
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// The words behind its name.
    pub fn words(&self) -> &[String] {
        &self.words
    }

    /// Whether it is plugged in when the machine starts. A liar is not, unless
    /// it was said in what way it lies.
    fn is_there_from_the_start(&self) -> bool {
        self.name != liar::NAME || !self.words.is_empty()
    }

    /// Whether the device knows the words of a step `usb-lab ...`. They are tried
    /// on one that nobody has, plugged in as the option says.
    pub fn check(&self, words: &[String]) -> Result<()> {
        let mut device = self.device();
        match Order::of(words)? {
            Order::Plug(words) => device.plug(words),
            Order::Unplug => Ok(()),
            Order::Device(words) => {
                if self.is_there_from_the_start() {
                    device.plug(&self.words)?;
                }
                device.order(words)
            }
        }
    }
}

/// What a step `usb-lab ...` is about: the cable, or something the device knows.
enum Order<'a> {
    Plug(&'a [String]),
    Unplug,
    Device(&'a [String]),
}

impl<'a> Order<'a> {
    fn of(words: &'a [String]) -> Result<Self> {
        Ok(match words {
            [] => return Err("usb-lab: a word is missing".into()),
            [first, rest @ ..] if first == "plug" => Order::Plug(rest),
            [first] if first == "unplug" => Order::Unplug,
            words => Order::Device(words),
        })
    }
}

/// Things that are done one after the other, each some time after the one before
/// it.
struct Timetable<T> {
    waiting: VecDeque<(Duration, T)>,
    /// When the last one was done.
    last: Option<Instant>,
}

impl<T> Timetable<T> {
    const fn new() -> Self {
        Self { waiting: VecDeque::new(), last: None }
    }

    /// Adds `what`, to be done so many milliseconds after the one before it.
    fn push(&mut self, after_ms: u64, what: T) {
        self.waiting.push_back((Duration::from_millis(after_ms), what));
    }

    /// The next one, if its time has come.
    fn next(&mut self, now: Instant) -> Option<T> {
        let &(after, _) = self.waiting.front()?;
        if self.last.is_some_and(|last| now < last + after) {
            return None;
        }
        self.last = Some(now);
        self.waiting.pop_front().map(|(_, what)| what)
    }

    fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    fn clear(&mut self) {
        self.waiting.clear();
    }
}

// --- The port --------------------------------------------------------------------

/// A request that has no answer yet.
struct Waiting {
    number: u64,
    what: Request,
    since: Instant,
}

/// The port of the USB controller that the lab's device is on: bytes in, bytes
/// out.
struct Port {
    name: &'static str,
    device: Box<dyn Device>,
    reader: Reader,
    /// What QEMU is to get.
    out: Vec<u8>,
    /// Whether QEMU can be told of a device: it has said what it can do, and has
    /// heard that the one before was pulled out.
    ready: bool,
    /// Whether the device is plugged in.
    plugged: bool,
    /// Whether QEMU was told of it.
    told: bool,
    /// The configuration in use, zero for none.
    configuration: u8,
    /// The interfaces that are in another setting than the first, and in which.
    settings: Vec<(u8, u8)>,
    /// Whether the machine wants to have the reports.
    asked: bool,
    /// The isochronous endpoints over which the machine wants to have packets.
    streams: Vec<u8>,
    /// What the device has not answered yet, in the order in which it came.
    waiting: Vec<Waiting>,
    /// What it gave last over each bulk endpoint, and in answer to which request.
    given: Vec<(u64, u8, Vec<u8>)>,
    /// What the lab has to say.
    said: Vec<String>,
}

impl Port {
    fn new(wanted: &Wanted) -> Result<Self> {
        let mut port = Self {
            name: wanted.name,
            device: wanted.device(),
            reader: Reader::default(),
            out: Vec::new(),
            ready: false,
            plugged: false,
            told: false,
            configuration: 0,
            settings: Vec::new(),
            asked: false,
            streams: Vec::new(),
            waiting: Vec::new(),
            given: Vec::new(),
            said: Vec::new(),
        };
        Reply::Hello.write(0, &mut port.out);
        if wanted.is_there_from_the_start() {
            port.plug(&wanted.words)?;
        }
        Ok(port)
    }

    fn say(&mut self, what: &str) {
        self.said.push(format!("{}: {what}", self.name));
    }

    /// Plugs the device in, after pulling it out if it is there.
    fn plug(&mut self, words: &[String]) -> Result<()> {
        self.unplug();
        self.device.plug(words)?;
        self.plugged = true;
        if self.ready {
            self.connect();
        }
        Ok(())
    }

    fn unplug(&mut self) {
        self.plugged = false;
        if std::mem::take(&mut self.told) {
            Reply::Disconnect.write(0, &mut self.out);
            self.ready = false;
            self.say("unplugged");
        }
        self.waiting.clear();
        self.given.clear();
        self.forget(0);
    }

    /// The device is as it is at the beginning, in this configuration.
    fn forget(&mut self, configuration: u8) {
        (self.configuration, self.asked) = (configuration, false);
        self.streams.clear();
        for (interface, _) in self.settings.drain(..) {
            self.device.choose(interface, 0);
        }
    }

    /// From now on QEMU can be told of a device, and is told of the one that is
    /// plugged in already, if there is one.
    fn make_ready(&mut self) {
        self.ready = true;
        if self.plugged {
            self.connect();
        }
    }

    /// Tells QEMU of the device: first of its interfaces and endpoints, then of
    /// itself.
    fn connect(&mut self) {
        self.told = true;
        let first = self.device.descriptors().configurations.first();
        let tables = Tables::of(first.map_or(&[], Vec::as_slice), &[]);
        self.tell_of(&tables);
        Reply::Connect(&self.device.descriptors().device, self.device.is_fast()).write(0, &mut self.out);
        self.say("plugged in");
    }

    fn tell_of(&mut self, tables: &Tables) {
        Reply::Endpoints(tables).write(0, &mut self.out);
        Reply::Interfaces(tables).write(0, &mut self.out);
    }

    /// Takes what QEMU has sent.
    fn bytes_in(&mut self, bytes: &[u8]) -> Result<()> {
        self.reader.push(bytes);
        while let Some((number, request)) = self.reader.next()? {
            self.take(number, request)?;
        }
        Ok(())
    }

    fn take(&mut self, number: u64, request: Request) -> Result<()> {
        match request {
            Request::Hello | Request::Gone => self.make_ready(),
            Request::Reject => return Err("QEMU does not take the device".into()),
            // What was on its way when the device was pulled out. QEMU does not
            // wait for an answer any more, and it is not for the next device,
            // even if that is plugged in already.
            _ if !self.told => {}
            Request::Reset => {
                self.forget(0);
                self.device.reset();
            }
            Request::SetConfiguration(value) => {
                let configuration = self.device.descriptors().configuration(value);
                let taken = value == 0 || configuration.is_some();
                if taken {
                    let tables = Tables::of(configuration.unwrap_or_default(), &[]);
                    self.tell_of(&tables);
                    self.forget(value);
                    self.say(&format!("configuration {value}"));
                }
                Reply::Configuration { taken, value: self.configuration }.write(number, &mut self.out);
            }
            Request::GetConfiguration => {
                Reply::Configuration { taken: true, value: self.configuration }.write(number, &mut self.out);
            }
            Request::SetSetting { interface, setting } => {
                let taken = self.has_setting(interface, setting);
                if taken {
                    self.settings.retain(|(other, _)| *other != interface);
                    self.settings.push((interface, setting));
                    self.device.choose(interface, setting);
                    let configuration = self.device.descriptors().configuration(self.configuration);
                    let tables = Tables::of(configuration.unwrap_or_default(), &self.settings);
                    self.tell_of(&tables);
                    self.say(&format!("setting {setting} of interface {interface}"));
                }
                Reply::Setting { taken, interface, setting: self.setting(interface) }.write(number, &mut self.out);
            }
            Request::GetSetting(interface) => {
                Reply::Setting { taken: true, interface, setting: self.setting(interface) }.write(number, &mut self.out);
            }
            Request::AskForReports(endpoint) => {
                if endpoint == REPORTS {
                    self.asked = true;
                    self.say("its reports are wanted");
                }
                Reply::AskedForReports(endpoint).write(number, &mut self.out);
            }
            Request::AskNoMore(endpoint) => self.asked &= endpoint != REPORTS,
            Request::StartStream(endpoint) | Request::StopStream(endpoint) => {
                self.streams.retain(|other| *other != endpoint);
                if matches!(request, Request::StartStream(_)) && endpoint & 0x80 != 0 {
                    self.streams.push(endpoint);
                }
                Reply::Stream(endpoint).write(number, &mut self.out);
            }
            Request::Packet { endpoint, data } => {
                self.device.hear(endpoint, &data);
                self.speak();
            }
            Request::Control(setup, data) => {
                let mut said = Vec::new();
                let answer = self.device.descriptors().answer(setup);
                let answer = answer.unwrap_or_else(|| self.device.control(setup, &data, &mut said));
                if setup.what() == descriptors::FORGET_HALT {
                    self.device.endpoint_begins_anew(setup.index as u8);
                }
                if answer == Answer::Stall {
                    let Setup { request_type, request, value, index, .. } = setup;
                    said.push(format!("refused: request {request_type:02x} {request:02x}, value {value:04x}, index {index:04x}"));
                }
                said.iter().for_each(|line| self.say(line));
                if answer == Answer::Nothing {
                    self.waiting.push(Waiting { number, what: Request::Control(setup, data), since: Instant::now() });
                } else {
                    Reply::Control(setup, &answer).write(number, &mut self.out);
                }
            }
            Request::Interrupt { endpoint, data } => {
                let mut said = Vec::new();
                self.device.be_told(endpoint, &data, &mut said);
                said.iter().for_each(|line| self.say(line));
            }
            Request::Bulk { .. } => self.waiting.push(Waiting { number, what: request, since: Instant::now() }),
            Request::Cancel => {
                // The answer may have crossed it.
                if let Some(index) = self.waiting.iter().position(|waiting| waiting.number == number) {
                    self.call_off(index);
                } else if let Some(index) = self.given.iter().position(|(other, ..)| *other == number) {
                    let (_, endpoint, data) = self.given.remove(index);
                    self.device.take_back(endpoint, &data);
                }
            }
        }
        Ok(())
    }

    /// The setting an interface is in.
    fn setting(&self, interface: u8) -> u8 {
        self.settings.iter().find(|(other, _)| *other == interface).map_or(0, |(_, setting)| *setting)
    }

    fn has_setting(&self, interface: u8, setting: u8) -> bool {
        let configuration = self.device.descriptors().configuration(self.configuration).unwrap_or_default();
        Tables::of(configuration, &[(interface, setting)]).interfaces.iter().any(|known| known[0] == interface)
    }

    /// The machine has waited long enough for the answer to this request.
    fn call_off(&mut self, index: usize) {
        let Waiting { number, what, .. } = self.waiting.remove(index);
        let nothing = Answer::Nothing;
        let line = match what {
            Request::Control(setup, _) => {
                Reply::Control(setup, &nothing).write(number, &mut self.out);
                format!("called off: request {:02x} {:02x}", setup.request_type, setup.request)
            }
            Request::Bulk { endpoint, length, data } => {
                Reply::Bulk(endpoint, 0, &nothing).write(number, &mut self.out);
                if !self.device.call_off(endpoint, &data) {
                    return;
                }
                format!("called off: {length} bytes, endpoint {endpoint:02x}")
            }
            _ => return,
        };
        self.say(&line);
    }

    /// Sends the packets of streams whose time has come.
    fn speak(&mut self) {
        for &endpoint in &self.streams {
            while let Some(packet) = self.device.speak(endpoint) {
                let is_lost = packet.is_empty() && self.device.loses_packets();
                let reply = if is_lost { Reply::LostPacket(endpoint) } else { Reply::Packet(endpoint, &packet) };
                reply.write(0, &mut self.out);
            }
        }
    }

    /// Asks the device once more for what it has not answered yet.
    fn go_on(&mut self, now: Instant, said: &mut Vec<String>) {
        let Self { waiting, device, out, given, .. } = self;
        waiting.retain(|Waiting { number, what, since }| {
            if let Request::Control(setup, data) = what {
                let answer = device.answer_later(*setup, data, now.duration_since(*since), said);
                if answer != Answer::Nothing {
                    Reply::Control(*setup, &answer).write(*number, out);
                }
                return answer == Answer::Nothing;
            }
            let Request::Bulk { endpoint, length, data } = what else {
                return true;
            };
            let answer = if endpoint & 0x80 == 0 { device.take(*endpoint, data) } else { device.give(*endpoint, *length) };
            if answer != Answer::Nothing {
                Reply::Bulk(*endpoint, *length, &answer).write(*number, out);
            }
            if let Answer::Data(data) = &answer
                && endpoint & 0x80 != 0
            {
                given.retain(|(_, other, _)| other != endpoint);
                given.push((*number, *endpoint, data.clone()));
            }
            answer == Answer::Nothing
        });
    }

    /// Sends the reports whose time has come, and what the device has an answer for now.
    fn poll(&mut self, now: Instant) {
        let mut said = Vec::new();
        self.device.go_on(now, &mut said);
        self.go_on(now, &mut said);
        said.iter().for_each(|line| self.say(line));
        self.speak();
        while self.asked
            && let Some(report) = self.device.report(now)
        {
            Reply::Report(REPORTS, &report).write(0, &mut self.out);
        }
    }

    /// Whether a step is over: QEMU knows what is plugged in and, if the device is
    /// to be waited for as well, that has done everything it was told.
    fn is_done(&self, with_the_device: bool) -> bool {
        self.ready && (!with_the_device || self.device.is_at_rest())
    }

    /// Does what a step says. What takes time is done when [`Port::is_done`].
    fn order(&mut self, words: &[String]) -> Result<()> {
        match Order::of(words)? {
            Order::Plug(words) => self.plug(words),
            Order::Unplug if self.plugged => {
                self.unplug();
                Ok(())
            }
            Order::Device(words) if self.plugged => self.device.order(words),
            _ => Err(format!("{} is not plugged in", self.name).into()),
        }
    }
}

// --- The lab as the runner has it ------------------------------------------------

/// What the lab has said, a line each.
struct Said {
    lines: Vec<String>,
    /// The documents that a printer has got, or what a headset has played, in their order.
    documents: Vec<Vec<u8>>,
    /// Where they are shown: with the lines of the scenario.
    output: Output,
}

fn locked(said: &Mutex<Said>) -> MutexGuard<'_, Said> {
    said.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn say(said: &Mutex<Said>, line: String) {
    let mut said = locked(said);
    said.output.line(&format!("            usb-lab: {line}"));
    said.lines.push(line);
}

/// A step for the lab, and where to say that it is done, or why it cannot be.
struct Job {
    words: Vec<String>,
    /// Whether the step is over only when the device has done all it was told.
    with_the_device: bool,
    done: Sender<std::result::Result<(), String>>,
}

/// The USB lab of one scripted session. It ends when this is dropped.
pub struct Lab {
    said: Arc<Mutex<Said>>,
    port: u16,
    jobs: Sender<Job>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    /// What the lab said up to this byte, [`Lab::wait`] has taken.
    cursor: usize,
}

impl Lab {
    /// Starts the lab: it listens for QEMU from now on. What it says goes to
    /// `output`, with the lines of its scenario.
    pub fn start(wanted: &Wanted, output: Output) -> Result<Lab> {
        let port = Port::new(wanted)?;
        // Any free port of this computer, and nobody else's business.
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let number = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;
        let said = Arc::new(Mutex::new(Said { lines: Vec::new(), documents: Vec::new(), output }));
        let stop = Arc::new(AtomicBool::new(false));
        let (jobs, to_do) = mpsc::channel();
        let thread = std::thread::Builder::new().name("usb-lab".into()).spawn({
            let (said, stop) = (said.clone(), stop.clone());
            move || {
                if let Err(error) = run(&listener, port, &to_do, &said, &stop) {
                    say(&said, format!("the USB lab has stopped: {error}"));
                }
            }
        })?;
        Ok(Lab {
            said,
            port: number,
            jobs,
            stop,
            thread: Some(thread),
            cursor: 0,
        })
    }

    /// The port of this computer QEMU connects to.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Does a step, and waits until QEMU has got all the reports that come of it;
    /// it keeps them until its machine fetches them. A device that is plugged in
    /// or pulled out is not waited for any longer than until QEMU knows of it:
    /// whether the machine then wants reports is what the scenario may be about.
    /// What the lab has to say about the step it has said by then.
    pub fn order(&self, words: &[String], timeout: Duration) -> Result<()> {
        let with_the_device = matches!(Order::of(words)?, Order::Device(_));
        let (done, answer) = mpsc::channel();
        let gone = "the USB lab has stopped";
        self.jobs.send(Job { words: words.to_vec(), with_the_device, done }).map_err(|_| gone)?;
        match answer.recv_timeout(timeout) {
            Ok(result) => Ok(result?),
            Err(RecvTimeoutError::Timeout) => {
                let what = if with_the_device { "the machine has not taken the reports" } else { "QEMU has not heard of it" };
                Err(format!("{what} within {} s", timeout.as_secs()).into())
            }
            Err(RecvTimeoutError::Disconnected) => Err(gone.into()),
        }
    }

    /// The document that came to the printer as the so-manyth, counted from 1, or what the
    /// headset played for the so-manyth time.
    pub fn document(&self, number: usize) -> Option<Vec<u8>> {
        locked(&self.said).documents.get(number.checked_sub(1)?).cloned()
    }

    /// All the lab has said, a line each.
    pub fn said(&self) -> String {
        let mut said = locked(&self.said).lines.join("\n");
        said.push('\n');
        said
    }

    /// Waits until `look` finds what it looks for in what the lab has said
    /// after what the wait before this one found: it is given that, and
    /// returns where in it its text ends. Returns whether it did in time.
    pub fn wait(&mut self, timeout: Duration, mut look: impl FnMut(&str) -> Option<usize>) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            let said = self.said();
            if let Some(end) = said.get(self.cursor..).and_then(&mut look) {
                self.cursor += end;
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The lab's thread: waits for QEMU, then carries requests and answers between it
/// and the device until it is told to stop or QEMU is gone.
fn run(listener: &TcpListener, mut port: Port, to_do: &Receiver<Job>, said: &Mutex<Said>, stop: &AtomicBool) -> Result<()> {
    let mut stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(error) if error.kind() == ErrorKind::WouldBlock => {
                if stop.load(Ordering::Relaxed) {
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(error) => return Err(format!("QEMU could not be listened for ({error})").into()),
        }
    };
    // It is asked again and again and not waited for, as in the lab for the
    // network: on Windows such a wait ends half a second later than it was told to,
    // and every report would be as late.
    stream.set_nonblocking(true)?;
    stream.set_nodelay(true)?;
    let mut buffer = vec![0u8; 64 * 1024];
    // The step whose end somebody waits for.
    let mut current: Option<Job> = None;
    while !stop.load(Ordering::Relaxed) {
        let mut busy = true;
        match stream.read(&mut buffer) {
            // QEMU has ended.
            Ok(0) => return Ok(()),
            Ok(length) => port.bytes_in(&buffer[..length])?,
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => busy = false,
            Err(error) if is_the_end(error.kind()) => return Ok(()),
            Err(error) => return Err(format!("the connection to QEMU broke ({error})").into()),
        }
        if current.is_none()
            && let Ok(job) = to_do.try_recv()
        {
            match port.order(&job.words) {
                Ok(()) => current = Some(job),
                // Whoever asked may have given up waiting.
                Err(error) => drop(job.done.send(Err(error.to_string()))),
            }
        }
        port.poll(Instant::now());
        // Whoever reads that one has come finds it.
        locked(said).documents.append(&mut port.device.documents());
        match send_all(&mut stream, &port.out, stop) {
            Ok(()) => port.out.clear(),
            Err(error) if is_the_end(error.kind()) => return Ok(()),
            Err(error) => return Err(format!("the connection to QEMU broke ({error})").into()),
        }
        port.said.drain(..).for_each(|line| say(said, line));
        if let Some(job) = current.take_if(|job| port.is_done(job.with_the_device)) {
            let _ = job.done.send(Ok(()));
        }
        if !busy {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    Ok(())
}

/// QEMU has ended, in the middle of something.
fn is_the_end(kind: ErrorKind) -> bool {
    matches!(kind, ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted | ErrorKind::BrokenPipe)
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::net::TcpStream;

    use super::*;

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(String::from).collect()
    }

    fn port(device: &str) -> Port {
        Port::new(&Wanted::parse(&words(device)).unwrap()).unwrap()
    }

    /// A packet as QEMU sends it, whose number has four bytes or eight.
    fn packet(kind: u32, number: u64, wide: bool, body: &[u8]) -> Vec<u8> {
        let number = number.to_le_bytes();
        let number = if wide { &number[..] } else { &number[..4] };
        [&kind.to_le_bytes()[..], &(body.len() as u32).to_le_bytes(), number, body].concat()
    }

    /// QEMU has heard that the device is gone.
    fn gone() -> Vec<u8> {
        packet(24, 0, true, &[])
    }

    fn hello(abilities: u32) -> Vec<u8> {
        packet(0, 0, false, &[&[b'Q'; 64][..], &abilities.to_le_bytes()].concat())
    }

    /// The other end, reduced to the packets: takes them apart by the numbers
    /// in the description of the protocol, and not by what the lab has for that.
    fn packets(bytes: &[u8]) -> Vec<(u32, u64, Vec<u8>)> {
        let mut packets = Vec::new();
        let mut rest = bytes;
        while !rest.is_empty() {
            let word = |at: usize| u32::from_le_bytes(rest[at..at + 4].try_into().unwrap());
            let (kind, length) = (word(0), word(4) as usize);
            let wide = kind != 0;
            let number = if wide { u64::from(word(12)) << 32 | u64::from(word(8)) } else { word(8).into() };
            let header = if wide { 16 } else { 12 };
            packets.push((kind, number, rest[header..header + length].to_vec()));
            rest = &rest[header + length..];
        }
        packets
    }

    /// What the port sends when it has got `bytes`.
    fn answers(port: &mut Port, bytes: &[u8]) -> Vec<(u32, u64, Vec<u8>)> {
        port.bytes_in(bytes).unwrap();
        packets(&std::mem::take(&mut port.out))
    }

    fn control(number: u64, request_type: u8, request: u8, value: u16, length: u16, data: &[u8]) -> Vec<u8> {
        let mut body = vec![request_type & 0x80, request, request_type, 0];
        body.extend([value, 0, length].iter().flat_map(|part| part.to_le_bytes()));
        body.extend(data);
        packet(100, number, true, &body)
    }

    /// A port whose device QEMU knows.
    fn known(device: &str) -> Port {
        let mut port = port(device);
        answers(&mut port, &hello(u32::MAX));
        port
    }

    #[test]
    fn a_device_is_shown_to_qemu() {
        let mut port = port("nkro-keyboard");
        let first = answers(&mut port, &[]);
        assert_eq!((first.len(), first[0].0, first[0].2.len()), (1, 0, 68));
        assert_eq!(first[0].2[64..], (1u32 << 1 | 1 << 2 | 1 << 3 | 1 << 4 | 1 << 5 | 1 << 6).to_le_bytes());

        // Only when QEMU has said what it can do it is told of the device: the
        // endpoints, the interfaces, and then that it is there.
        let told = answers(&mut port, &hello(0xFF));
        assert_eq!(told.iter().map(|packet| packet.0).collect::<Vec<_>>(), [5, 4, 1]);
        let endpoints = &told[0].2;
        assert_eq!(endpoints.len(), 32 * 5);
        // The control endpoint in both directions, and one that sends.
        let there: Vec<(usize, u8)> = (0..32).map(|at| (at, endpoints[at])).filter(|(_, kind)| *kind != 255).collect();
        assert_eq!(there, [(0, 0), (16, 0), (17, 3)]);
        assert_eq!((endpoints[32 + 17], endpoints[64 + 17], &endpoints[96 + 34..96 + 36]), (4, 0, &[64, 0][..]));
        let interfaces = &told[1].2;
        assert_eq!((interfaces.len(), &interfaces[..5]), (132, &[1, 0, 0, 0, 0][..]));
        assert_eq!((interfaces[36], interfaces[68], interfaces[100]), (3, 0, 0));
        assert_eq!(told[2].2, [1, 0, 0, 0, 0x09, 0x12, 1, 0, 0, 1]);

        assert_eq!(port.said, ["nkro-keyboard: plugged in"]);
        port.order(&words("unplug")).unwrap();
        assert_eq!(answers(&mut port, &[]), [(2, 0, vec![])]);
        assert!(port.order(&words("unplug")).is_err() && port.order(&words("key a")).is_err());
        // The next one waits until QEMU has heard of that, which it says by
        // itself; another one can take its place meanwhile.
        port.order(&words("plug")).unwrap();
        port.order(&words("plug")).unwrap();
        assert!(answers(&mut port, &[]).is_empty() && !port.is_done(false));
        let kinds = |told: Vec<(u32, u64, Vec<u8>)>| told.iter().map(|packet| packet.0).collect::<Vec<_>>();
        assert_eq!(kinds(answers(&mut port, &gone())), [5, 4, 1]);
        assert!(port.is_done(false));
        // Pulled out and plugged in at once.
        port.order(&words("plug")).unwrap();
        assert_eq!(kinds(answers(&mut port, &[])), [2]);
        assert_eq!(kinds(answers(&mut port, &gone())), [5, 4, 1]);
        assert_eq!(port.said.len(), 5);
        port.order(&words("unplug")).unwrap();
        assert_eq!(kinds(answers(&mut port, &gone())), [2]);
        assert!(port.is_done(false));
    }

    #[test]
    fn what_was_asked_of_a_device_does_not_reach_the_next_one() {
        let mut port = known("nkro-keyboard");
        port.order(&words("plug")).unwrap();
        answers(&mut port, &[]);
        port.said.clear();
        // On their way when the first one was pulled out: a configuration, its
        // reports, and one more request.
        let late = [packet(6, 2, true, &[1]), packet(15, 0, true, &[0x81]), control(3, 0x80, 6, 0x0100, 18, &[])].concat();
        assert!(answers(&mut port, &late).is_empty());
        assert_eq!((port.configuration, port.asked, port.said.len()), (0, false, 0));
        answers(&mut port, &gone());
        assert_eq!((port.configuration, port.asked, &port.said[..]), (0, false, &["nkro-keyboard: plugged in".to_string()][..]));
        // What comes after that is for the one that is there now.
        assert_eq!(answers(&mut port, &packet(7, 4, true, &[])), [(8, 4, vec![0, 0])]);
        answers(&mut port, &[packet(6, 5, true, &[1]), packet(15, 0, true, &[0x81])].concat());
        assert_eq!((port.configuration, port.asked), (1, true));
    }

    #[test]
    fn requests_are_answered_under_their_number() {
        let mut port = known("nkro-keyboard");
        // The device descriptor, of which the first eight bytes are wanted.
        let number = 0x1_0000_0007;
        let answer = answers(&mut port, &control(number, 0x80, 6, 0x0100, 8, &[]));
        assert_eq!(answer, [(100, number, [&[0x80, 6, 0x80, 0, 0, 1, 0, 0, 8, 0][..], &[18, 1, 0, 2, 0, 0, 0, 64]].concat())]);
        // The lights: the data comes with the request.
        let answer = answers(&mut port, &control(8, 0x21, 9, 0x0201, 2, &[1, 2]));
        assert_eq!(answer, [(100, 8, vec![0, 9, 0x21, 0, 1, 2, 0, 0, 2, 0])]);
        // A protocol, which it does not have.
        let answer = answers(&mut port, &control(9, 0x21, 0x0B, 0, 0, &[]));
        assert_eq!(answer, [(100, 9, vec![0, 0x0B, 0x21, 4, 0, 0, 0, 0, 0, 0])]);
        assert_eq!(
            port.said[1..],
            ["nkro-keyboard: lights: Caps Lock", "nkro-keyboard: refused: request 21 0b, value 0000, index 0000"]
        );

        // Configurations: one that is not there, the one that is, and which.
        assert_eq!(answers(&mut port, &packet(6, 1, true, &[2])), [(8, 1, vec![4, 0])]);
        let kinds: Vec<_> = answers(&mut port, &packet(6, 2, true, &[1])).into_iter().map(|(kind, ..)| kind).collect();
        assert_eq!(kinds, [5, 4, 8]);
        assert_eq!(answers(&mut port, &packet(7, 3, true, &[])), [(8, 3, vec![0, 1])]);
        assert_eq!(answers(&mut port, &packet(9, 4, true, &[0, 1])), [(11, 4, vec![4, 0, 0])]);
        assert_eq!(answers(&mut port, &packet(10, 5, true, &[0])), [(11, 5, vec![0, 0, 0])]);
        // After a reset it has none.
        assert_eq!(answers(&mut port, &packet(3, 0, true, &[])), []);
        assert_eq!(answers(&mut port, &packet(7, 6, true, &[])), [(8, 6, vec![0, 0])]);
        // What comes for a device that is gone has no answer.
        port.unplug();
        assert_eq!(answers(&mut port, &packet(7, 7, true, &[])), [(2, 0, vec![])]);
    }

    #[test]
    fn packets_come_in_pieces() {
        let bytes = [hello(0x7F), control(1, 0x80, 6, 0x0100, 18, &[]), packet(6, 2, true, &[1]), packet(21, 1, true, &[])].concat();
        let whole = answers(&mut port("touchpad"), &bytes);
        assert_eq!(whole.len(), 8);
        for cut in 0..bytes.len() {
            let mut port = port("touchpad");
            let mut parts = answers(&mut port, &bytes[..cut]);
            parts.extend(answers(&mut port, &bytes[cut..]));
            assert_eq!(parts, whole, "{cut}");
        }
    }

    #[test]
    fn what_makes_no_sense_ends_the_lab() {
        // No numbers of eight bytes, and nothing about what it can do.
        assert!(port("touchpad").bytes_in(&hello(0xFF & !(1 << 5))).is_err());
        assert!(port("touchpad").bytes_in(&packet(0, 0, false, &[b'Q'; 64])).is_err());
        for wrong in [
            // A bulk transfer without its length, a packet of a kind that is not known,
            // a configuration without its number, a packet of 2 GiB, a refusal.
            packet(101, 1, true, &[1, 0, 0, 0]),
            packet(77, 1, true, &[]),
            packet(6, 1, true, &[]),
            [&6u32.to_le_bytes()[..], &0x8000_0000u32.to_le_bytes(), &[0; 8]].concat(),
            packet(22, 0, true, &[]),
        ] {
            assert!(known("touchpad").bytes_in(&wrong).is_err(), "{wrong:?}");
        }
    }

    /// A bulk transfer: up to so many bytes from the device, or these for it.
    fn bulk(number: u64, endpoint: u8, length: u32, data: &[u8]) -> Vec<u8> {
        let [l0, l1, l2, l3] = length.to_le_bytes();
        packet(101, number, true, &[&[endpoint, 0, l0, l1, 0, 0, 0, 0, l2, l3][..], data].concat())
    }

    #[test]
    fn bytes_go_to_a_device_and_come_back() {
        let mut port = known("echo");
        answers(&mut port, &packet(6, 1, true, &[1]));
        let now = Instant::now();
        // It is asked before it has anything, and answers when it has.
        assert_eq!(answers(&mut port, &bulk(2, 0x82, 64, &[])), []);
        port.poll(now);
        assert_eq!(answers(&mut port, &bulk(3, 0x02, 3, &[7, 8, 9])), []);
        port.poll(now);
        port.poll(now);
        assert_eq!(
            answers(&mut port, &[]),
            [(101, 3, vec![0x02, 0, 3, 0, 0, 0, 0, 0, 0, 0]), (101, 2, vec![0x82, 0, 3, 0, 0, 0, 0, 0, 0, 0, 7, 8, 9])]
        );
        // One that is not waited for any longer, and is not answered twice.
        answers(&mut port, &bulk(4, 0x82, 64, &[]));
        port.poll(now);
        assert_eq!(answers(&mut port, &packet(21, 4, true, &[])), [(101, 4, vec![0x82, 1, 0, 0, 0, 0, 0, 0, 0, 0])]);
        assert_eq!(answers(&mut port, &packet(21, 4, true, &[])), []);
        assert_eq!(port.said.last().unwrap(), "echo: called off: 64 bytes, endpoint 82");
        // What waits when the device is pulled out is forgotten.
        answers(&mut port, &bulk(5, 0x82, 64, &[]));
        port.order(&words("plug silent")).unwrap();
        answers(&mut port, &gone());
        assert!(port.waiting.is_empty());
        answers(&mut port, &control(6, 0xC1, 1, 0, 4, &[]));
        assert_eq!(answers(&mut port, &packet(21, 6, true, &[]))[0].2[..4], [0x80, 1, 0xC1, 1]);
        port.order(&words("plug stalls")).unwrap();
        answers(&mut port, &[gone(), bulk(7, 0x02, 1, &[1])].concat());
        port.poll(now);
        assert_eq!(answers(&mut port, &[]), [(101, 7, vec![0x02, 4, 0, 0, 0, 0, 0, 0, 0, 0])]);
    }

    #[test]
    fn an_interface_goes_into_the_settings_it_has() {
        let mut port = known("echo");
        // Not without a configuration.
        assert_eq!(answers(&mut port, &packet(9, 1, true, &[0, 1])), [(11, 1, vec![4, 0, 0])]);
        answers(&mut port, &packet(6, 2, true, &[1]));
        let told = answers(&mut port, &packet(9, 3, true, &[0, 1]));
        assert_eq!(told.iter().map(|packet| packet.0).collect::<Vec<_>>(), [5, 4, 11]);
        // The packets are smaller there.
        assert_eq!((told[0].2[96 + 4], &told[2].2[..]), (32, &[0, 0, 1][..]));
        assert_eq!(answers(&mut port, &packet(10, 4, true, &[0])), [(11, 4, vec![0, 0, 1])]);
        assert_eq!(answers(&mut port, &packet(9, 5, true, &[0, 2])), [(11, 5, vec![4, 0, 1])]);
        assert_eq!(answers(&mut port, &packet(9, 6, true, &[7, 0])), [(11, 6, vec![4, 7, 0])]);
        answers(&mut port, &packet(6, 7, true, &[1]));
        assert_eq!(answers(&mut port, &packet(10, 8, true, &[0])), [(11, 8, vec![0, 0, 0])]);
    }

    #[test]
    fn reports_wait_until_they_are_wanted() {
        let mut port = known("nkro-keyboard");
        let now = Instant::now();
        port.order(&words("key a down")).unwrap();
        port.poll(now);
        assert!(answers(&mut port, &[]).is_empty() && !port.device.is_at_rest());
        // Another endpoint is none of its business.
        assert_eq!(answers(&mut port, &packet(15, 0, true, &[0x82])), [(17, 0, vec![0, 0x82])]);
        port.poll(now);
        assert!(answers(&mut port, &[]).is_empty());
        assert_eq!(answers(&mut port, &packet(15, 0, true, &[0x81])), [(17, 0, vec![0, 0x81])]);
        port.poll(now);
        let report = [&[0x81, 0, 22, 0, 1, 0, 0x10][..], &[0; 19]].concat();
        assert_eq!(answers(&mut port, &[]), [(103, 0, report)]);
        port.poll(now + Duration::from_secs(1));
        assert!(port.device.is_at_rest());

        // And no more when they are not.
        port.order(&words("key a up")).unwrap();
        answers(&mut port, &packet(16, 0, true, &[0x81]));
        port.poll(now + Duration::from_secs(2));
        assert!(answers(&mut port, &[]).is_empty());
    }

    #[test]
    fn a_liar_is_plugged_in_when_it_has_something_to_lie_about() {
        let told = |device: &str| {
            let mut port = port(device);
            answers(&mut port, &hello(0xFF)).len()
        };
        assert_eq!((told("liar"), told("liar no-configuration")), (1, 4));
        let mut port = known("liar");
        port.order(&words("plug length-zero")).unwrap();
        assert_eq!(answers(&mut port, &[]).len(), 3);
        // The next one takes its place.
        port.order(&words("plug many-configurations")).unwrap();
        assert_eq!(answers(&mut port, &gone()).len(), 4);
        assert!(port.order(&words("plug")).is_err());
    }

    #[test]
    fn the_lab_is_on_a_port_of_this_computer() {
        let mut lab = Lab::start(&Wanted::parse(&words("nkro-keyboard")).unwrap(), Output::kept()).unwrap();
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, lab.port())).unwrap();
        let mut bytes = Vec::new();
        // Reads until so many packets are there.
        let mut read = |stream: &mut TcpStream, count: usize| {
            let mut buffer = [0; 4096];
            while bytes.is_empty() || packets_so_far(&bytes) < count {
                let length = stream.read(&mut buffer).unwrap();
                assert!(length > 0);
                bytes.extend_from_slice(&buffer[..length]);
            }
            packets(&std::mem::take(&mut bytes))
        };
        stream.write_all(&hello(0xFF)).unwrap();
        assert_eq!(read(&mut stream, 4).len(), 4);
        assert!(lab.wait(Duration::from_secs(10), |said| said.find("plugged in")));

        // Nobody asks for the reports: the step says so.
        let error = lab.order(&words("key b"), Duration::from_millis(50)).unwrap_err().to_string();
        assert!(error.contains("has not taken the reports"), "{error}");
        stream.write_all(&packet(15, 0, true, &[0x81])).unwrap();
        // The key goes down and up, and then the step after it can come.
        lab.order(&words("key ctrl-c"), Duration::from_secs(10)).unwrap();
        let reports: Vec<Vec<u8>> = read(&mut stream, 5).into_iter().skip(1).map(|(_, _, body)| body[4..8].to_vec()).collect();
        assert_eq!(reports, [[1, 0, 0x20, 0], [1, 0, 0, 0], [1, 1, 0x40, 0], [1, 0, 0, 0]]);
        assert!(lab.order(&words("tap"), Duration::from_secs(10)).is_err());
        assert!(lab.wait(Duration::from_secs(10), |said| said.find("its reports are wanted")));

        // Pulling it out is over when QEMU has heard of it, and by then the lab has
        // said so.
        let error = lab.order(&words("unplug"), Duration::from_millis(50)).unwrap_err().to_string();
        assert!(error.contains("QEMU has not heard of it"), "{error}");
        assert_eq!(read(&mut stream, 1), [(2, 0, vec![])]);
        stream.write_all(&gone()).unwrap();
        lab.order(&words("plug"), Duration::from_secs(10)).unwrap();
        assert!(lab.said().ends_with("nkro-keyboard: unplugged\nnkro-keyboard: plugged in\n"));
        assert_eq!(read(&mut stream, 3).len(), 3);
        // QEMU ends, and the lab with it. Until then it says that this is nothing for
        // a keyboard.
        drop(stream);
        let started = Instant::now();
        while !lab.order(&words("tap"), Duration::from_secs(10)).unwrap_err().to_string().contains("has stopped") {
            assert!(started.elapsed() < Duration::from_secs(10));
        }
        assert_eq!(
            lab.said(),
            "nkro-keyboard: plugged in\nnkro-keyboard: its reports are wanted\nnkro-keyboard: unplugged\n\
             nkro-keyboard: plugged in\n"
        );
    }

    /// How many whole packets there are in what has come so far.
    fn packets_so_far(bytes: &[u8]) -> usize {
        let mut at = 0;
        let mut count = 0;
        while let Some(start) = bytes.get(at..at + 8) {
            let header = if start[..4] == [0; 4] { 12 } else { 16 };
            at += header + u32::from_le_bytes(start[4..].try_into().unwrap()) as usize;
            count += usize::from(at <= bytes.len());
        }
        count
    }

    #[test]
    fn what_is_called_off_a_printer_still_gets_and_what_it_said_is_not_lost() {
        let bulk = |number, endpoint: u8, length: u32, data: &[u8]| {
            let body = [&[endpoint, 0][..], &(length as u16).to_le_bytes(), &[0; 6], data].concat();
            packet(101, number, true, &body)
        };
        let mut port = known("printer");
        answers(&mut port, &packet(6, 2, true, &[1]));
        for order in ["paper out", "say hello"] {
            port.order(&words(order)).unwrap();
        }
        // It takes what it has room for, and then nothing. The machine does not want to wait.
        let now = Instant::now();
        for number in 0..3 {
            port.bytes_in(&bulk(10 + number, 0x02, 40_000, &[7; 40_000])).unwrap();
            (0..3).for_each(|_| port.poll(now));
        }
        assert_eq!(port.waiting.len(), 2);
        for number in [11, 12] {
            port.bytes_in(&packet(21, number, true, &[])).unwrap();
        }
        assert!(port.waiting.is_empty() && !port.said.iter().any(|line| line.contains("called off")), "{:?}", port.said);
        port.order(&words("paper in")).unwrap();
        port.poll(now);
        let mut said = Vec::new();
        port.device.control(Setup { request_type: 0x21, request: 2, value: 0, index: 0, length: 0 }, &[], &mut said);
        assert_eq!(said, ["forgets 118 KiB of a document"]);

        // The first answer has crossed the word that nobody waits for it.
        port.order(&words("say hello")).unwrap();
        port.out.clear();
        for number in [20, 21] {
            port.bytes_in(&bulk(number, 0x82, 64, &[])).unwrap();
            port.poll(now);
            assert!(port.out.ends_with(b"hello\r\n"), "{number}");
            port.out.clear();
            port.bytes_in(&packet(21, number, true, &[])).unwrap();
        }
    }
}
