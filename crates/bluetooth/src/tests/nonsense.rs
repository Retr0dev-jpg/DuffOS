//! Devices and adapters that say anything at all.

use std::collections::BTreeSet;

use super::{AN_A, World, address_of, keyboard, mouse};
use crate::address::Address;
use crate::played::adapter::Make;
use crate::played::{Device, Dice, Fault, Way};
use crate::{Host, MAX_NEIGHBOURS, News, Order, Out};

/// What has to be true of the news whatever happens: a report comes only from a
/// device that is connected, only one that is known is connected, and only one
/// that the user has asked for becomes known.
#[derive(Default)]
struct Rules {
    wanted: Option<Address>,
    known: BTreeSet<Address>,
    connected: BTreeSet<Address>,
}

impl Rules {
    fn check(&mut self, news: &News) {
        match news {
            News::Paired(bond) => {
                assert!(self.wanted == Some(bond.address) || self.known.contains(&bond.address), "{news:?}");
                self.wanted = self.wanted.filter(|&wanted| wanted != bond.address);
                self.known.insert(bond.address);
            }
            News::NotPaired { address, .. } => {
                assert_eq!(self.wanted.take(), Some(*address));
            }
            News::Connected { address, roles, .. } => {
                assert!(self.known.contains(address) && !roles.is_empty());
                assert!(self.connected.insert(*address), "twice");
            }
            News::Lost { address, .. } => assert!(self.connected.remove(address)),
            News::Report { address, bytes } => assert!(self.connected.contains(address) && !bytes.is_empty()),
            News::Confirm { address, number } => assert!(self.wanted == Some(*address) && *number < 1_000_000),
            News::Unproven(address) => assert_eq!(self.wanted, Some(*address)),
            News::Type { address, digits } => assert!(self.wanted == Some(*address) && digits.len() == 6),
            News::Forgotten(address) => assert!(self.known.remove(address)),
            News::NotUsed { address, .. } => assert!(self.known.contains(address)),
            _ => {}
        }
    }
}

/// A device that garbles what it says is paired, or not, and calls. Afterwards a
/// good one is paired in the same world.
fn garbling_devices(tries: u64, first: u64) -> [u64; 2] {
    let mut ends = [0; 2];
    for seed in first..first + tries {
        let mut device = if seed % 2 == 0 { keyboard() } else { mouse() };
        device.way = Way::Plain;
        // Some do it often, some rarely, so that they get further.
        device.fault = Some(Fault::Garbles {
            seed,
            one_in: [12, 50, 200][seed as usize / 2 % 3],
        });
        let mut world = World::on(Make::modern(), vec![device.clone()]);
        world.pair(&device);
        world.run(3000);
        // Somebody who takes everything, for otherwise no keyboard gets any further.
        world.order(Order::Confirm(address_of(&device)));
        world.run(1000);
        world.adapter.call_from(device.address);
        for _ in 0..20 {
            world.adapter.far(device.address).map(|far| far.report(&AN_A));
            world.adapter.settle();
            world.run(100);
        }
        world.run(60_000);
        let mut rules = Rules {
            wanted: Some(address_of(&device)),
            ..Rules::default()
        };
        world.news.iter().for_each(|news| rules.check(news));
        assert_eq!(rules.wanted, None, "{seed}: it has not ended");
        ends[usize::from(world.has(|news| matches!(news, News::Connected { .. })))] += 1;

        let mut good = keyboard();
        good.address[0] = 200;
        world.adapter.devices.push(good.clone());
        world.pair_well(&good);
        assert!(world.report(&good, &AN_A), "{seed}");
    }
    ends
}

#[test]
fn devices_that_garble_what_they_say() {
    let [failed, connected] = garbling_devices(300, 1);
    assert!(failed > 30 && connected > 30, "{failed} {connected}");
}

/// An adapter that answers as one would, mostly: what it was told leads to what
/// should come of it, but some of that is left out, comes twice, too early or too
/// late, or says something else.
struct Mimic {
    dice: Dice,
    /// It does something wrong once in so many times.
    one_in: usize,
    /// What it will say: an event, or data.
    due: Vec<(bool, Vec<u8>)>,
    /// The connections: the number and the address.
    lines: Vec<(u8, [u8; 6])>,
    next: u8,
    /// Channels: the number here and there.
    channels: Vec<(u16, u16)>,
    records: Vec<u8>,
}

impl Mimic {
    fn event(&mut self, code: u8, parameters: &[&[u8]]) {
        let parameters = parameters.concat();
        self.due.push((true, [&[code, parameters.len() as u8], &parameters[..]].concat()));
    }

    fn data(&mut self, handle: u8, channel: u16, content: &[u8]) {
        let packets = crate::acl::packets(handle.into(), channel, content, 1021);
        self.due.push((false, packets.flatten().collect()));
    }

    /// Mostly zero, and an error now and then.
    fn status(&mut self) -> u8 {
        if self.dice.below(self.one_in) == 0 { self.dice.roll() as u8 } else { 0 }
    }

    fn command(&mut self, bytes: &[u8]) {
        let opcode = u16::from_le_bytes([bytes[0], bytes[1]]);
        let status = self.status();
        let rest = &bytes[3..];
        let handle = rest.first().copied().unwrap_or(0);
        let address: [u8; 6] = rest.first_chunk().copied().unwrap_or_default();
        let of_line = self.lines.iter().find(|line| line.0 == handle).map_or(address, |line| line.1);
        let line_of = self.lines.iter().find(|line| line.1 == address).map_or(0, |line| line.0);
        if matches!(opcode, 0x0401 | 0x0405 | 0x0406 | 0x0409 | 0x040A | 0x0411 | 0x0413 | 0x0419) {
            self.event(0x0F, &[&[status, 1, bytes[0], bytes[1]]]);
        } else {
            let size = if self.dice.below(self.one_in) == 0 { 1 } else { 16 };
            self.event(0x0E, &[&[1, bytes[0], bytes[1], status, handle, 0, size]]);
        }
        let worse = self.status();
        match opcode {
            0x0405 | 0x0409 => {
                self.next = self.next % 6 + 1;
                self.lines.retain(|line| line.0 != self.next && line.1 != address);
                self.lines.push((self.next, address));
                self.event(0x03, &[&[worse, self.next, 0], &address, &[1, 0]]);
            }
            0x0406 => {
                self.lines.retain(|line| line.0 != handle);
                self.event(0x05, &[&[0, handle, 0, 0x16]]);
            }
            0x0408 | 0x040A => self.event(0x03, &[&[2, 0, 0], &address, &[1, 0]]),
            0x0411 => self.event(0x17, &[&of_line]),
            0x040B => self.event(0x06, &[&[worse, line_of, 0]]),
            0x040C => {
                let code = [0x16, 0x31, 0x31][self.dice.below(3)];
                self.event(code, &[&address]);
            }
            0x040D | 0x042C => {
                let kind = [0, 3, 4, 5, 5, 5, 6][self.dice.below(7)];
                self.event(0x18, &[&address, &[7; 16], &[kind]]);
                self.event(0x06, &[&[worse, line_of, 0]]);
            }
            0x040E | 0x042D | 0x0434 => self.event(0x06, &[&[5, line_of, 0]]),
            0x042B => {
                let can = self.dice.below(4) as u8;
                self.event(0x32, &[&address, &[can, 0, 5]]);
                let number = (self.dice.below(1_050_000) as u32).to_le_bytes();
                if can == 2 {
                    self.event(0x3B, &[&address, &number]);
                    self.event(0x18, &[&address, &[7; 16], &[5]]);
                    self.event(0x06, &[&[worse, line_of, 0]]);
                } else {
                    self.event(0x33, &[&address, &number]);
                }
            }
            0x0413 => self.event(0x08, &[&[worse, handle, 0, 1]]),
            0x0419 => self.event(0x07, &[&[worse], &address, b"Name\0"]),
            0x0401 => self.event(0x01, &[&[0]]),
            0x200C => {
                let keyboard = Device::low_energy(self.dice.below(9) as u8, 0x03C1, "Keys");
                for content in keyboard.low_energy.iter().flatten() {
                    self.event(0x3E, &[&[2, 1, 0, 0], &keyboard.address, &[content.len() as u8], content, &[200]]);
                }
            }
            _ => {}
        }
    }

    /// Hears a frame: whatever fits into one packet, which here is all.
    fn frame(&mut self, bytes: &[u8]) {
        let (handle, channel, content) = (bytes[0], u16::from_le_bytes([bytes[6], bytes[7]]), &bytes[8..]);
        self.event(0x13, &[&[1, handle, 0, 1, 0]]);
        let word = |at: usize| u16::from_le_bytes([content[at], content[at + 1]]);
        let theirs = |mimic: &Self, ours: u16| mimic.channels.iter().rev().find(|both| both.1 == ours).map_or(0, |both| both.0);
        match (channel, content) {
            (1, [0x02, question, 4, 0, ..]) => {
                let there = 0x70 + self.dice.below(200) as u16;
                self.channels.push((word(6), there));
                self.channels.drain(..self.channels.len().saturating_sub(6));
                let answer = [there, word(6), 0, 0].map(u16::to_le_bytes).concat();
                self.data(handle, 1, &[&[0x03, *question, 8, 0], &answer[..]].concat());
            }
            (1, [0x04, question, 4, 0, ..]) => {
                let here = theirs(self, word(4)).to_le_bytes();
                self.data(handle, 1, &[0x05, *question, 6, 0, here[0], here[1], 0, 0, 0, 0]);
                self.data(handle, 1, &[0x04, 77, 4, 0, here[0], here[1], 0, 0]);
            }
            (1, [0x06, question, 4, 0, a, b, c, d]) => self.data(handle, 1, &[0x07, *question, 4, 0, *a, *b, *c, *d]),
            // Perhaps a question for records, and perhaps something for a mouse.
            (1, _) => {}
            (_, [0x06, a, b, ..]) => {
                let here = theirs(self, channel);
                let length = self.records.len() as u16;
                let head = [&[0x07, *a, *b][..], &(length + 3).to_be_bytes(), &length.to_be_bytes()].concat();
                self.data(handle, here, &[&head, &self.records[..], &[0]].concat());
            }
            (_, [0x70]) => {
                let here = theirs(self, channel);
                self.data(handle, here, &[0]);
            }
            _ => {}
        }
    }

    /// Something nobody has asked for: a call, the end of a connection or of its
    /// encryption, a report, a question, a signal.
    fn begin_something(&mut self, addresses: &[[u8; 6]]) {
        let address = addresses[self.dice.below(addresses.len())];
        // Mostly one there is.
        let line = self.dice.below(self.lines.len() + 1);
        let handle = self.lines.get(line).map_or(1, |line| line.0);
        let channel = self.dice.below(self.channels.len() + 1);
        let number = self.channels.get(channel).map_or(0x40, |channel| channel.0);
        let [low, high] = number.to_le_bytes();
        let any = self.dice.roll() as u8;
        let question = [0x16, 0x17, 0x31, 0x34, 0x35][usize::from(any) % 5];
        match self.dice.below(16) {
            0..=2 => self.event(0x04, &[&address, &[0x40, 0x25, 0, 1]]),
            3 => self.event(0x05, &[&[0, handle, 0, any]]),
            4 => self.event(0x08, &[&[0, handle, 0, any & 1]]),
            5 => self.event(question, &[&address]),
            6 => self.event(0x18, &[&address, &[any; 16], &[any % 9]]),
            7 => self.event(0x33, &[&address, &[any, 0, 0, 0]]),
            8..=10 => self.data(handle, number, &[0xA1, 1, 0, 0, any]),
            11 => self.data(handle, number, &[any % 0x20]),
            12 => self.data(handle, 1, &[0x02, any, 4, 0, 0x11 | any & 2, 0, 0x80, 0]),
            13 => self.data(handle, 1, &[0x06, any, 4, 0, low, high, 0x80, 0]),
            14 => self.event(0x03, &[&[0, handle, 0], &address, &[1, 0]]),
            _ => self.event(0x10, &[&[any]]),
        }
    }

    /// What it says next, which is mostly what comes next.
    fn say(&mut self) -> Option<(bool, Vec<u8>)> {
        if self.due.is_empty() {
            // A key is pressed, on whatever is the last channel there is.
            let (&(handle, _), &(channel, _)) = (self.lines.last()?, self.channels.last()?);
            self.data(handle, channel, &[0xA1, 1, 0, 0, 4]);
        }
        let mut place = 0;
        match self.dice.below(4 * self.one_in) {
            0 => drop(self.due.remove(0)),
            1 => place = self.dice.below(self.due.len()),
            2 => self.due.insert(0, self.due[0].clone()),
            3 => {
                let at = self.dice.below(self.due[0].1.len());
                self.due[0].1[at] = self.dice.roll() as u8;
            }
            _ => {}
        }
        (place < self.due.len()).then(|| self.due.remove(place))
    }
}

/// From here on the adapter takes every command and says nothing else. Whatever was
/// begun ends by itself, and Bluetooth can be switched off.
fn all_ends(host: &mut Host, now: u64, rules: &mut Rules) {
    let mut run = |host: &mut Host, from: u64, ms: u64| {
        let mut has_stopped = false;
        for now in (from..from + ms).step_by(100) {
            host.tick(now);
            while let Some(out) = host.next_out() {
                let Out::Command(bytes) = out else { continue };
                // Enough for whatever is asked while an adapter is started.
                let answer = match u16::from_le_bytes([bytes[0], bytes[1]]) {
                    0x0401 | 0x0405 | 0x0406 | 0x0409 | 0x040A | 0x0411 | 0x0413 | 0x0419 => vec![0x0F, 4, 0, 1, bytes[0], bytes[1]],
                    0x1005 => vec![0x0E, 11, 1, 0x05, 0x10, 0, 54, 1, 64, 10, 0, 8, 0],
                    _ => vec![0x0E, 12, 1, bytes[0], bytes[1], 0, 1, 1, 1, 1, 1, 1, 1, 1],
                };
                host.event(&answer, now);
            }
            while let Some(news) = host.next_news() {
                has_stopped |= news == News::Stopped;
                rules.check(&news);
            }
        }
        has_stopped
    };
    // Ninety seconds: the longest wait is for somebody who types a number.
    run(host, now, 90_000);
    host.order(Order::Off, now + 90_000);
    let has_stopped = run(host, now + 90_000, 10_000);
    assert_eq!(rules.wanted, None, "a pairing has not ended");
    assert!(has_stopped && rules.connected.is_empty());
}

/// The user wants this and that from an adapter that does not quite do what it
/// should. Returns how often a device was paired, how many reports came, and how
/// often a paired device came back.
fn adapters_without_sense(tries: usize, seed: u64) -> [usize; 3] {
    let mut dice = Dice(seed);
    let mut seen = [0; 3];
    let addresses: Vec<[u8; 6]> = (1..4).map(|last| Device::new(last, 0x2540, "").address).collect();
    for _ in 0..tries {
        let mut world = World::on(Make::modern(), Vec::new());
        let (mut now, mut rules) = (world.now, Rules::default());
        let host: &mut Host = &mut world.host;
        // Some go wrong at every step, others only now and then, and get further.
        let one_in = [10, 50, 400][dice.below(3)];
        let mut mimic = Mimic {
            dice: Dice(dice.roll() | 1),
            one_in,
            due: Vec::new(),
            lines: Vec::new(),
            next: 0,
            channels: Vec::new(),
            records: if dice.below(2) == 0 { keyboard().habits.records } else { mouse().habits.records },
        };
        for _ in 0..400 {
            now += if dice.below(3 * one_in) == 0 { 3000 } else { [0, 0, 0, 1, 10, 100][dice.below(6)] };
            let address = Address::from_bytes(addresses[dice.below(addresses.len())]);
            if dice.below(one_in) == 0 {
                mimic.begin_something(&addresses);
            }
            // Orders that end something are as rare as mistakes.
            let is_calm = dice.below(one_in) != 0;
            match dice.below(100) {
                0..=5 if rules.wanted.is_none() => {
                    rules.wanted = Some(address);
                    host.order(Order::Pair { address, chance: 5 }, now);
                }
                6..=18 => host.order(Order::Confirm(address), now),
                19 => host.order(Order::Connect(address), now),
                20 if !is_calm => host.order(Order::Disconnect(address), now),
                20 if dice.below(one_in) == 0 => host.missed(now),
                21..=25 if is_calm => {
                    let report = vec![1; dice.below(300)];
                    host.order(Order::Send { address, report }, now);
                }
                21 => host.order(Order::Refuse(address), now),
                22 | 23 => {
                    host.order(Order::Forget(address), now);
                    while let Some(news) = host.next_news() {
                        rules.check(&news);
                    }
                    rules.known.remove(&address);
                }
                24 => host.order(Order::Scan, now),
                25 => host.order(Order::Stop, now),
                26 | 27 => mimic.begin_something(&[address.to_bytes()]),
                28..=30 => host.tick(now),
                _ => match mimic.say() {
                    Some((true, event)) => host.event(&event, now),
                    Some((false, data)) => host.data(&data, now),
                    None => host.tick(now),
                },
            }
            let mut said = 0;
            while let Some(out) = host.next_out() {
                said += 1;
                assert!(said < 200, "it never stops");
                match out {
                    Out::Command(bytes) => mimic.command(&bytes),
                    Out::Data(bytes) => mimic.frame(&bytes),
                }
            }
            while let Some(news) = host.next_news() {
                seen[0] += usize::from(matches!(news, News::Paired(_)));
                seen[1] += usize::from(matches!(news, News::Report { .. }));
                seen[2] += usize::from(matches!(news, News::Connected { .. }));
                rules.check(&news);
            }
            assert!(host.neighbours().count() <= MAX_NEIGHBOURS);
        }
        all_ends(host, now, &mut rules);
    }
    seen
}

#[test]
fn an_adapter_that_says_anything_about_devices() {
    let seen = adapters_without_sense(4000, 41);
    println!("paired, reports, connected: {seen:?}");
    assert!(seen[0] > 1000 && seen[1] > 1000 && seen[2] > 1000, "little was tried: {seen:?}");
}

/// The two of above for longer; run by hand with `cargo test -p duffos-bluetooth
/// --release -- --ignored`.
#[test]
#[ignore = "takes minutes"]
fn nonsense_for_long() {
    println!("{:?}", garbling_devices(20_000, 1_000_000));
    println!("{:?}", adapters_without_sense(400_000, 43));
}
