//! An adapter for Bluetooth, and what is in the air around it.
//!
//! The adapter and the devices are those that `duffos-bluetooth` tests itself against (`played` in
//! that crate). Here they get the plugs of USB, a clock, and hands: somebody who switches a keyboard on, types the
//! number on it that he reads on the screen, and works with it. The commands of the machine come over the
//! control endpoint, what the adapter says goes out over the interrupt endpoint in packets of 16
//! bytes, as nearly all of them have it, and data goes over two bulk endpoints.
//!
//! How it is plugged in says which adapter it is:
//!
//! - with nothing behind `plug`: one with Bluetooth 4.0;
//! - `old`: one with Bluetooth 2.0, for which every device has a code;
//! - `another`: like the first, with another address: no device knows it;
//! - `vague`: like the first, but only the device as a whole says that it is an adapter, and its interfaces say
//!   that they are something of their maker;
//! - `needs-file`: one that waits for its program, which its maker keeps in a file;
//! - `low-energy`: one that knows nothing but Bluetooth Low Energy;
//! - `silent`: one that does not answer.
//!
//! The devices are in [`DEVICES`]. The keyboard and the mouse are switched on, the others are not
//! yet. What was paired stays paired when the adapter is unplugged, for a device does not notice that.
//!
//! What this proves is what the lab as a whole proves: that everything goes together by our own reading of the
//! specifications. No real keyboard was ever near it.

use std::collections::VecDeque;
use std::time::Instant;

use duffos_bluetooth::played::adapter::{self, Make, Manner};
use duffos_bluetooth::played::far::record;
use duffos_bluetooth::played::{self, Fault, KEYS, POINTER, Said, Way};

use crate::Result;

use super::descriptors::{Answer, BULK, Descriptors, INTERRUPT, REPORTS, Setup, configuration, device, endpoint, interface_of};
use super::keyboard::{FIRST_MODIFIER, HOLD_MS, Key, LIGHTS, REST_MS, keys};
use super::{Device, Timetable};

pub const NAME: &str = "bluetooth";
const PRODUCT: u16 = 0x30;
const CLASS_WIRELESS: u8 = 0xE0;
const CLASS_OF_ITS_MAKER: u8 = 0xFF;
/// How many bytes of an event go into a packet, and of data.
const EVENT_PACKET: usize = 16;
const DATA_PACKET: u16 = 64;
const DATA_OUT: u8 = 0x02;
const DATA_IN: u8 = 0x82;
/// The endpoints for speech, which nobody uses.
const SPEECH_OUT: u8 = 0x03;
const SPEECH_IN: u8 = 0x83;
const ISOCHRONOUS: u8 = 1;
/// How long a key that wakes its keyboard waits for the connection.
const WAKES_FOR_MS: u128 = 15_000;

const KEYBOARD: u32 = 0x00_2540;
const MOUSE: u32 = 0x00_2580;
const HEADPHONES: u32 = 0x24_0404;
/// What a mouse for Low Energy says that it looks like.
const LOOKS_LIKE_A_MOUSE: u16 = 0x03C2;
/// The last byte of the address of somebody who is in no list.
const STRANGER: u8 = 0x66;
/// The key that every pairing makes, so that a script can look whether it stands anywhere: in a log,
/// a file, or the memory of the machine. In hexadecimal it is 446F206E6F742074656C6C20616E796F.
const KEY: [u8; 16] = *b"Do not tell anyo";
/// The key of somebody who has not been told the right one.
const WRONG_KEY: [u8; 16] = [0x5A; 16];

/// The name of a device around the adapter, as scripts use it, and what makes one.
type Known = (&'static str, fn() -> played::Device);

/// The devices around the adapter.
const DEVICES: [Known; 8] = [
    // A number is typed on it, and it calls by itself when somebody types.
    ("keyboard", || with_reports(1, KEYBOARD, "Lab Keyboard", Way::Types, KEYS, true)),
    // Nothing is asked about it, and it has to be called.
    ("mouse", || with_reports(2, MOUSE, "Lab Mouse", Way::Plain, POINTER, false)),
    // It has a display and shows the number itself.
    ("console", || with_reports(3, KEYBOARD, "Lab Console", Way::Compares, KEYS, true)),
    // From before Bluetooth 2.1: a code is typed on it.
    ("old-keyboard", || with_reports(4, KEYBOARD, "Old Keyboard", Way::TypedCode, KEYS, true)),
    ("headphones", || played::Device::new(5, HEADPHONES, "Lab Headphones")),
    ("small-mouse", || played::Device::low_energy(6, LOOKS_LIKE_A_MOUSE, "Small Mouse")),
    // One that says that it can neither show a number nor take one.
    ("plain-keyboard", || with_reports(7, KEYBOARD, "Plain Keyboard", Way::Plain, KEYS, true)),
    // It calls itself a mouse, and has keys.
    ("disguised", || with_reports(8, MOUSE, "Nice Mouse", Way::Plain, KEYS, true)),
];
/// Those that are switched on at the start.
const ARE_THERE: [&str; 2] = ["keyboard", "mouse"];

fn with_reports(last: u8, class: u32, name: &str, way: Way, reports: &[u8], calls: bool) -> played::Device {
    let mut device = played::Device::new(last, class, name);
    device.way = way;
    device.habits.records = record::of(reports, true, calls, true);
    device
}

/// What is done with the devices, one thing after the other.
#[derive(Debug)]
enum Step {
    /// The device sends a report. If it is asleep, it calls the computer first.
    Report([u8; 6], Vec<u8>),
    /// Nothing happens for a while.
    Rest,
}

pub struct Bluetooth {
    descriptors: Descriptors,
    adapter: adapter::Adapter,
    began: Instant,
    /// The packets that the adapter has to say, over the two endpoints.
    events: VecDeque<Vec<u8>>,
    data: VecDeque<Vec<u8>>,
    /// The device that is worked with.
    in_hand: [u8; 6],
    down: Vec<Key>,
    buttons: u8,
    steps: Timetable<Step>,
    /// A report that waits for its device to be connected, and since when.
    waiting: Option<([u8; 6], Vec<u8>, Instant)>,
    /// The lights that were last said to be on.
    lights: Vec<([u8; 6], u8)>,
    said: Vec<String>,
}

impl Bluetooth {
    pub fn new() -> Self {
        let devices = DEVICES.map(|(name, make)| {
            let mut device = make();
            device.is_there = ARE_THERE.contains(&name);
            device
        });
        Self {
            descriptors: descriptors(CLASS_WIRELESS),
            in_hand: devices[0].address,
            adapter: adapter_of(Make::modern(), devices.into()),
            began: Instant::now(),
            events: VecDeque::new(),
            data: VecDeque::new(),
            down: Vec::new(),
            buttons: 0,
            steps: Timetable::new(),
            waiting: None,
            lights: Vec::new(),
            said: Vec::new(),
        }
    }

    fn device(&mut self, name: &str) -> Result<&mut played::Device> {
        let index = DEVICES.iter().position(|(known, _)| *known == name).ok_or_else(|| {
            let known: Vec<&str> = DEVICES.iter().map(|(name, _)| *name).collect();
            format!("there is no {name:?} around the adapter, only: {}", known.join(", "))
        })?;
        Ok(&mut self.adapter.devices[index])
    }

    fn name_of(&self, address: &[u8]) -> String {
        let device = self.adapter.devices.iter().find(|device| device.address == address);
        device.map_or_else(|| "nobody".into(), |device| String::from_utf8_lossy(&device.name).into_owned())
    }

    fn say(&mut self, what: String) {
        self.said.push(what);
    }

    /// Says what the machine has the adapter do, where that is worth a line.
    fn look_at(&mut self, command: &[u8]) {
        let [low, high, _, rest @ ..] = command else { return };
        let whom = |this: &Self| rest.get(..6).map(|address| this.name_of(address)).unwrap_or_default();
        let line = match u16::from_le_bytes([*low, *high]) {
            0x0C03 => "is reset".into(),
            0x0405 => format!("calls {}", whom(self)),
            0x0409 => format!("answers {}", whom(self)),
            0x040A => format!("turns {} away", whom(self)),
            0x0C1A => format!("listens to those who call: {}", if rest == [0] { "no" } else { "yes" }),
            _ => return,
        };
        self.say(line);
    }

    /// The report with the keys that are down, and the one with those for the volume.
    fn keys_down(&self) -> Vec<u8> {
        let mut report = vec![1, 0, 0];
        for key in &self.down {
            match *key {
                Key::Ordinary(key @ FIRST_MODIFIER..) => report[1] |= 1 << (key - FIRST_MODIFIER),
                Key::Ordinary(key) => report.push(key),
                Key::Media(_) => {}
            }
        }
        report.resize(9, 0);
        report
    }

    fn media_keys_down(&self) -> Vec<u8> {
        let bit_of = |key: &Key| match key {
            Key::Media(0xE9) => 1,
            Key::Media(0xEA) => 2,
            Key::Media(0xE2) => 4,
            _ => 0,
        };
        vec![3, self.down.iter().map(bit_of).fold(0, |all, bit| all | bit)]
    }

    fn change(&mut self, keys: &[Key], down: bool, after_ms: u64) {
        self.down.retain(|key| !keys.contains(key));
        if down {
            self.down.extend(keys);
        }
        let is_media = keys.iter().any(|key| matches!(key, Key::Media(_)));
        let report = if is_media { self.media_keys_down() } else { self.keys_down() };
        self.steps.push(after_ms, Step::Report(self.in_hand, report));
    }

    /// The mouse goes so far, or its wheel turns.
    fn point(&mut self, [x, y]: [i16; 2], wheel: i8, after_ms: u64) {
        let ([a, b], [c, d]) = (x.to_le_bytes(), y.to_le_bytes());
        self.steps.push(after_ms, Step::Report(self.in_hand, vec![2, self.buttons, a, b, c, d, wheel as u8]));
    }

    /// Sends what waits, if its device is connected. If not, a device that knows the computer calls it.
    fn send(&mut self, now: Instant) {
        let Some((address, report, since)) = self.waiting.take() else { return };
        let is_sent = self.adapter.far(address).is_some_and(|far| far.report(&report));
        if is_sent {
            return self.adapter.settle();
        }
        if now.duration_since(since).as_millis() > WAKES_FOR_MS {
            let line = format!("{} could not send what was done on it: it is not connected", self.name_of(&address));
            return self.say(line);
        }
        let knows_us = self.adapter.devices.iter().any(|device| device.address == address && device.key.is_some());
        if knows_us && !self.adapter.is_connected(address) {
            self.adapter.call_from(address);
        }
        self.waiting = Some((address, report, since));
    }

    /// Somebody sends a report without having asked anybody: on the connection of the device, if there is one, or
    /// on one that is not there. He does not know which channel the computer has for reports, so he tries them all.
    fn intrude(&mut self, address: [u8; 6]) {
        let handle = if self.adapter.is_connected(address) { self.adapter.handle(address) } else { 0x0EEE };
        for channel in 0x40u16..0x60 {
            for key in [0x1B, 0] {
                let report = [0xA1, 1, 0, 0, key, 0, 0, 0, 0, 0];
                let frame = [&(report.len() as u16).to_le_bytes()[..], &channel.to_le_bytes(), &report].concat();
                let head = [(handle | 0x2000).to_le_bytes(), (frame.len() as u16).to_le_bytes()].concat();
                self.adapter.say_in(1, Said::Data([head, frame].concat()));
            }
        }
    }

    /// Says which lights a keyboard was told to show, if they have changed.
    fn look_at_the_lights(&mut self) {
        for index in 0..self.adapter.devices.len() {
            let address = self.adapter.devices[index].address;
            let Some(&[_, lights]) = self.adapter.far(address).and_then(|far| far.was_sent.take()).as_deref() else {
                continue;
            };
            self.lights.retain(|(other, _)| *other != address);
            self.lights.push((address, lights));
            let on: Vec<&str> = (0..).zip(LIGHTS).filter(|(bit, _)| lights & 1 << bit != 0).map(|(_, name)| name).collect();
            let line = format!("lights of {}: {}", self.name_of(&address), if on.is_empty() { "none".into() } else { on.join(", ") });
            self.say(line);
        }
    }
}

/// What the adapter says of itself: an interface for everything but speech, and one for speech. They are
/// of this class, and the device is always an adapter.
fn descriptors(class: u8) -> Descriptors {
    let interface = |number, setting, endpoints| {
        let mut bytes = interface_of(class, number, setting, endpoints);
        (bytes[6], bytes[7]) = (1, 1);
        bytes
    };
    let speech = |bytes| [endpoint(SPEECH_OUT, ISOCHRONOUS, bytes, 1), endpoint(SPEECH_IN, ISOCHRONOUS, bytes, 1)].concat();
    let body = [
        interface(0, 0, 3),
        endpoint(REPORTS, INTERRUPT, EVENT_PACKET as u16, 1),
        endpoint(DATA_OUT, BULK, DATA_PACKET, 0),
        endpoint(DATA_IN, BULK, DATA_PACKET, 0),
        interface(1, 0, 2),
        speech(0),
        interface(1, 1, 2),
        speech(9),
    ]
    .concat();
    let mut device = device(PRODUCT, 1);
    device[4..7].copy_from_slice(&[CLASS_WIRELESS, 1, 1]);
    Descriptors {
        device,
        configurations: vec![configuration(1, 2, &body)],
        product: "Lab Bluetooth",
        texts: Vec::new(),
        report: None,
    }
}

fn adapter_of(make: Make, devices: Vec<played::Device>) -> adapter::Adapter {
    let mut adapter = adapter::Adapter::new(make, devices);
    adapter.key = Some(KEY);
    adapter
}

/// The adapter that the words behind `plug` mean.
fn make_of(words: &[String]) -> Result<Make> {
    const UNKNOWN_COMMAND: u8 = 0x01;
    const RESET: u16 = 0x0C03;
    const VERSION: u16 = 0x1001;
    const INTEL: u16 = 2;
    /// The bit of an adapter that does not speak what this is all about.
    const NOT_CLASSIC: u64 = 1 << 37;
    let modern = Make::modern();
    Ok(match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => modern,
        ["old"] => Make::old(),
        ["vague"] => modern,
        ["another"] => Make { address: [0x14, 0x71, 0xDA, 0x7D, 0x1A, 0x00], ..modern },
        ["needs-file"] => Make { maker: INTEL, knows_only: Some((vec![RESET, VERSION], Manner::Refuses(UNKNOWN_COMMAND))), ..modern },
        ["low-energy"] => Make { features: modern.features | NOT_CLASSIC, ..modern },
        ["silent"] => Make { knows_only: Some((Vec::new(), Manner::Silent)), ..modern },
        _ => return Err(format!("there is no adapter like this: {}", words.join(" ")).into()),
    })
}

impl Device for Bluetooth {
    fn descriptors(&self) -> &Descriptors {
        &self.descriptors
    }

    fn plug(&mut self, words: &[String]) -> Result<()> {
        let devices = std::mem::take(&mut self.adapter.devices);
        self.adapter = adapter_of(make_of(words)?, devices);
        self.descriptors = descriptors(if words == ["vague"] { CLASS_OF_ITS_MAKER } else { CLASS_WIRELESS });
        self.reset();
        (self.steps, self.waiting) = (Timetable::new(), None);
        self.down.clear();
        self.buttons = 0;
        Ok(())
    }

    fn reset(&mut self) {
        self.events.clear();
        self.data.clear();
    }

    fn control(&mut self, setup: Setup, data: &[u8], _said: &mut Vec<String>) -> Answer {
        if setup.what() != (0x20, 0) || setup.value != 0 || setup.index != 0 {
            return Answer::Stall;
        }
        self.look_at(data);
        self.adapter.command(data);
        Answer::DONE
    }

    fn take(&mut self, endpoint: u8, data: &[u8]) -> Answer {
        if endpoint != DATA_OUT {
            return Answer::Stall;
        }
        self.adapter.data(data);
        self.look_at_the_lights();
        Answer::DONE
    }

    fn give(&mut self, endpoint: u8, most: usize) -> Answer {
        if endpoint != DATA_IN {
            return Answer::Stall;
        }
        let Some(mut packet) = self.data.pop_front() else {
            return Answer::Nothing;
        };
        if packet.len() > most {
            self.data.push_front(packet.split_off(most));
        }
        Answer::Data(packet)
    }

    /// The machine waits for the next packet all the time, so that is nothing to talk about.
    fn call_off(&mut self, _endpoint: u8, _data: &[u8]) -> bool {
        false
    }

    fn go_on(&mut self, now: Instant, said: &mut Vec<String>) {
        self.adapter.set_time(now.duration_since(self.began).as_millis() as u64);
        self.send(now);
        while self.waiting.is_none()
            && let Some(step) = self.steps.next(now)
        {
            if let Step::Report(address, report) = step {
                self.waiting = Some((address, report, now));
                self.send(now);
            }
        }
        while let Some(what) = self.adapter.say() {
            match what {
                Said::Event(bytes) => self.events.extend(bytes.chunks(EVENT_PACKET).map(<[u8]>::to_vec)),
                Said::Data(bytes) => self.data.extend(bytes.chunks(DATA_PACKET.into()).map(<[u8]>::to_vec)),
            }
        }
        said.append(&mut self.said);
    }

    fn order(&mut self, words: &[String]) -> Result<()> {
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        match words[..] {
            // Who is there.
            ["near", name] => self.device(name)?.is_there = true,
            ["away", name] => {
                let device = self.device(name)?;
                device.is_there = false;
                let address = device.address;
                self.adapter.go_out_of_reach(address);
            }
            ["sleep", name] => {
                const BY_ITSELF: u8 = 0x13;
                let address = self.device(name)?.address;
                self.adapter.lose(address, BY_ITSELF);
            }
            ["wake", name] => {
                let address = self.device(name)?.address;
                if !self.adapter.is_connected(address) && !self.adapter.call_from(address) {
                    let line = format!("{} is not heard", self.name_of(&address));
                    self.say(line);
                }
            }

            // Hands.
            ["take", name] => {
                self.in_hand = self.device(name)?.address;
                self.down.clear();
                self.buttons = 0;
            }
            ["key", names] => {
                let keys = keys(names)?;
                self.change(&keys, true, 0);
                self.change(&keys, false, HOLD_MS);
            }
            ["key", names, "down"] => self.change(&keys(names)?, true, 0),
            ["key", names, "up"] => self.change(&keys(names)?, false, 0),
            ["move", way] => {
                let way = way.split_once(',').and_then(|(x, y)| Some([x.parse().ok()?, y.parse().ok()?]));
                self.point(way.ok_or("the mouse goes so far to the right and down: move 40,-20")?, 0, 0);
            }
            ["wheel", turns] => self.point([0, 0], turns.parse()?, 0),
            ["click"] => {
                self.buttons = 1;
                self.point([0, 0], 0, 0);
                self.buttons = 0;
                self.point([0, 0], 0, HOLD_MS);
            }
            ["button", how @ ("down" | "up")] => {
                self.buttons = u8::from(how == "down");
                self.point([0, 0], 0, 0);
            }

            // Pairing.
            ["type-the-number"] | ["type-the-number", _] => {
                let address = self.in_hand;
                let Some(right) = self.adapter.digits_for(address) else {
                    self.say("there is no number to type".into());
                    return Ok(());
                };
                let digits = words.get(1).map_or_else(|| String::from_utf8_lossy(&right).into_owned(), |digits| digits.to_string());
                self.adapter.type_on(address, &digits);
                let what = if digits.as_bytes() == right { "the number" } else { "another number" };
                let line = format!("{what} was typed on {}", self.name_of(&address));
                self.say(line);
            }
            ["show-the-number"] => {
                let address = self.in_hand;
                let shown = self.adapter.digits_for(address).map(|digits| String::from_utf8_lossy(&digits).into_owned());
                let line = format!("{} shows {}", self.name_of(&address), shown.as_deref().unwrap_or("nothing"));
                self.say(line);
            }

            // What a device does that is not as it should be.
            ["good", name] => {
                let device = self.device(name)?;
                (device.fault, device.key_bytes) = (None, 16);
            }
            ["refuses", name] => self.device(name)?.way = Way::Refuses,
            // There are five ways to do it, so nothing that it says is as it should be.
            ["garbles", name] => self.device(name)?.fault = Some(Fault::Garbles { seed: 5, one_in: 5 }),
            ["falls-silent", name] => self.device(name)?.fault = Some(Fault::FallsSilent { after: 2 }),
            // Its key is too short to be worth anything.
            ["short-keys", name] => self.device(name)?.key_bytes = 5,
            // It has been paired with somebody else since, or reset.
            ["forgets", name] => self.device(name)?.key = None,
            // Somebody else has its address and its name, and not its key.
            ["impostor", name] => self.device(name)?.key = Some(WRONG_KEY),
            // From now on everybody can read what it says.
            ["decrypts", name] => {
                let address = self.device(name)?.address;
                if self.adapter.is_connected(address) {
                    let [low, high] = self.adapter.handle(address).to_le_bytes();
                    self.adapter.event_in(1, 0x08, &[0, low, high, 0]);
                }
            }
            ["intrudes", name] => {
                let address = self.device(name)?.address;
                self.intrude(address);
            }
            // A keyboard that nobody has paired calls, and types.
            ["stranger"] => {
                let mut stranger = with_reports(STRANGER, KEYBOARD, "Stranger", Way::Plain, KEYS, true);
                stranger.key = Some(WRONG_KEY);
                self.adapter.devices.retain(|device| device.address != stranger.address);
                let address = stranger.address;
                self.adapter.devices.push(stranger);
                if !self.adapter.call_from(address) {
                    self.say("Stranger is not heard".into());
                }
                self.intrude(address);
            }

            // What the adapter does that is not as it should be.
            ["dies"] => self.adapter.make.dies_after = Some(self.adapter.heard.len()),
            ["fails"] => self.adapter.event_in(1, 0x10, &[7]),
            ["babbles"] => {
                // Less than a thousand packets in all: QEMU keeps no more, and drops what is too much.
                for number in 0..60 {
                    let mut event = vec![0xFF, 250];
                    event.resize(252, number);
                    self.adapter.say_in(1, Said::Event(event));
                }
            }
            _ => return Err(format!("{NAME} does not know what to do with: {}", words.join(" ")).into()),
        }
        self.steps.push(REST_MS, Step::Rest);
        Ok(())
    }

    fn report(&mut self, _now: Instant) -> Option<Vec<u8>> {
        self.events.pop_front()
    }

    fn is_at_rest(&self) -> bool {
        self.steps.is_empty() && self.waiting.is_none() && self.data.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use duffos_bluetooth::{Address, Host, News, Order, Out, Trouble, Why};

    use super::*;

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(String::from).collect()
    }

    /// The end of the computer, with the lab's adapter on its cable.
    struct Computer {
        host: Host,
        lab: Bluetooth,
        ms: u64,
        news: Vec<News>,
        said: Vec<String>,
    }

    impl Computer {
        fn with(adapter: &str) -> Self {
            let mut lab = Bluetooth::new();
            lab.plug(&words(adapter)).unwrap();
            let mut computer = Self { host: Host::new("DuffOS"), lab, ms: 0, news: Vec::new(), said: Vec::new() };
            computer.order(Order::On);
            computer
        }

        fn order(&mut self, order: Order) {
            self.host.order(order, self.ms);
        }

        /// Lets a hundredth of a second pass.
        fn step(&mut self) {
            self.ms += 10;
            self.host.tick(self.ms);
            while let Some(out) = self.host.next_out() {
                let answer = match out {
                    Out::Command(bytes) => {
                        let setup = Setup { request_type: 0x20, request: 0, value: 0, index: 0, length: bytes.len() as u16 };
                        self.lab.control(setup, &bytes, &mut Vec::new())
                    }
                    Out::Data(bytes) => self.lab.take(DATA_OUT, &bytes),
                };
                assert_eq!(answer, Answer::DONE);
            }
            let now = self.lab.began + Duration::from_millis(self.ms);
            self.lab.go_on(now, &mut self.said);
            while let Some(packet) = self.lab.report(now) {
                assert!(packet.len() <= EVENT_PACKET);
                self.host.event(&packet, self.ms);
            }
            while let Answer::Data(packet) = self.lab.give(DATA_IN, 64) {
                self.host.data(&packet, self.ms);
            }
            self.news.extend(std::iter::from_fn(|| self.host.next_news()));
        }

        /// Waits for a piece of news and throws away what was before it.
        fn wait(&mut self, is_it: impl Fn(&News) -> bool) -> News {
            for _ in 0..4000 {
                if let Some(index) = self.news.iter().position(&is_it) {
                    return self.news.drain(..=index).next_back().unwrap();
                }
                self.step();
            }
            panic!("it did not come; there was {:?}", self.news);
        }

        fn address(&mut self, name: &str) -> Address {
            Address::from_bytes(self.lab.device(name).unwrap().address)
        }

        fn lab(&mut self, step: &str) {
            self.lab.order(&words(step)).unwrap();
        }

        fn find(&mut self, name: &str) -> Address {
            let address = self.address(name);
            self.order(Order::Scan);
            self.wait(|news| matches!(news, News::Seen(seen) if seen.address == address));
            self.order(Order::Stop);
            address
        }

        /// The reports of a step.
        fn reports(&mut self, step: &str) -> Vec<Vec<u8>> {
            self.news.clear();
            self.lab(step);
            for _ in 0..100 {
                self.step();
            }
            let bytes = |news| if let News::Report { bytes, .. } = news { Some(bytes) } else { None };
            self.news.drain(..).filter_map(bytes).collect()
        }
    }

    #[test]
    fn a_keyboard_is_paired_typed_on_and_comes_back() {
        let mut computer = Computer::with("");
        computer.wait(|news| matches!(news, News::Ready(_)));
        let keyboard = computer.find("keyboard");
        computer.order(Order::Pair { address: keyboard, chance: 1 });
        computer.wait(|news| matches!(news, News::Type { .. }));
        computer.lab("type-the-number");
        computer.wait(|news| matches!(news, News::Connected { .. }));
        let (a, nothing) = (vec![1, 0, 0, 4, 0, 0, 0, 0, 0], vec![1, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(computer.reports("key a"), [a.clone(), nothing.clone()]);
        assert_eq!(computer.reports("key volumeup"), [vec![3, 1], vec![3, 0]]);
        computer.order(Order::Send { address: keyboard, report: vec![1, 2] });
        computer.step();
        assert!(computer.said.contains(&"the number was typed on Lab Keyboard".into()) && computer.lab.said.is_empty());
        computer.step();
        assert!(computer.said.contains(&"lights of Lab Keyboard: Caps Lock".into()), "{:?}", computer.said);

        // It goes to sleep, and the next key wakes it.
        computer.lab("sleep keyboard");
        computer.wait(|news| matches!(news, News::Lost { .. }));
        assert_eq!(computer.reports("key a"), [a, nothing]);
        assert!(computer.said.contains(&"answers Lab Keyboard".into()), "{:?}", computer.said);
        // It is carried away, which is noticed soon, and is back.
        computer.lab("away keyboard");
        let since = computer.ms;
        computer.wait(|news| matches!(news, News::Lost { .. }));
        assert!((1900..2500).contains(&(computer.ms - since)), "{}", computer.ms - since);
        // The adapter is plugged in again, and the keyboard still has the key; another one does
        // not know it.
        assert!(computer.lab.device("keyboard").unwrap().key.is_some());
        computer.lab.plug(&words("another")).unwrap();
        assert!(computer.lab.device("keyboard").unwrap().key.is_some());
    }

    #[test]
    fn who_was_not_asked_gets_nothing_across() {
        let mut computer = Computer::with("");
        computer.wait(|news| matches!(news, News::Ready(_)));
        let mouse = computer.find("mouse");
        computer.order(Order::Pair { address: mouse, chance: 1 });
        computer.wait(|news| matches!(news, News::Connected { .. }));
        computer.lab("take mouse");
        assert_eq!(computer.reports("move 5,-1"), [[2, 0, 5, 0, 0xFF, 0xFF, 0]]);
        // Whoever stands beside it, and nobody has paired.
        assert_eq!(computer.reports("intrudes keyboard"), [] as [Vec<u8>; 0]);
        assert_eq!(computer.reports("stranger"), [] as [Vec<u8>; 0]);
        assert!(computer.said.iter().any(|line| line == "turns Stranger away"), "{:?}", computer.said);
        // On the connection of the mouse, with another number of a report than its own: that is a
        // report of the mouse, for all anybody can tell, and one that the computer does not know.
        computer.lab("decrypts mouse");
        computer.wait(|news| matches!(news, News::Lost { why: Why::NotEncrypted, .. }));
    }

    #[test]
    fn adapters_that_are_of_no_use_say_why() {
        for (words, is_it) in [
            ("needs-file", (|news| matches!(news, News::NeedsFirmware { maker: Some(2) })) as fn(&News) -> bool),
            ("low-energy", |news| matches!(news, News::Failed(Trouble::NotClassic))),
            ("silent", |news| matches!(news, News::Failed(Trouble::NoAnswer))),
            ("old", |news| matches!(news, News::Ready(_))),
            ("vague", |news| matches!(news, News::Ready(_))),
        ] {
            Computer::with(words).wait(is_it);
        }
        assert!(make_of(&words("old another")).is_err());
        let mut lab = Bluetooth::new();
        for wrong in ["near nobody", "move 5", "wheel much", "key f99", "type-the-number 1 2", "dance"] {
            assert!(lab.order(&words(wrong)).is_err(), "{wrong}");
        }
        assert!(lab.order(&words("type-the-number")).is_ok());
    }
}
