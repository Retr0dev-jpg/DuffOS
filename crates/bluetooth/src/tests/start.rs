//! Adapters that start and that do not, and the search for devices.

use super::{HEADPHONES, KEYBOARD, MOUSE, World, address_of};
use crate::address::Address;
use crate::class::Class;
use crate::hci::{Status, Version};
use crate::played::adapter::{Make, Manner};
use crate::played::{Device, Dice};
use crate::{Adapter, Host, Kind, MAX_NEIGHBOURS, News, Order, Out, Trouble, Why};

const RESET: u16 = 0x0C03;
const VERSION: u16 = 0x1001;
const FEATURES: u16 = 0x1003;
const BUFFERS: u16 = 0x1005;
const ADDRESS: u16 = 0x1009;
const INQUIRY: u16 = 0x0401;
const NAME: u16 = 0x0419;

/// Whether it is the end of a start, good or bad.
fn is_the_end(news: &News) -> bool {
    matches!(news, News::Ready(_) | News::NeedsFirmware { .. } | News::Failed(_) | News::Stopped)
}

fn start(make: Make) -> (World, News) {
    let mut world = World::new(make, Vec::new());
    world.order(Order::On);
    let end = world.wait_for(60_000, is_the_end);
    (world, end)
}

#[test]
fn an_adapter_starts() {
    let (world, news) = start(Make::modern());
    let adapter = Adapter {
        address: Address::from_bytes([0x13, 0x71, 0xDA, 0x7D, 0x1A, 0x00]),
        version: Version(6),
        maker: 10,
    };
    assert_eq!(news, News::Ready(adapter));
    assert_eq!(adapter.address.to_string(), "00:1A:7D:DA:71:13");
    let played = &world.adapter;
    assert_eq!(played.heard, [RESET, VERSION, FEATURES, BUFFERS, ADDRESS, 0x0C01, 0x0C56, 0x0C45, 0x0C13, 0x0C24, 0x080F]);
    assert!(played.simple_pairing);
    assert_eq!((played.policy, played.scan_enable), (5, 0), "nobody may call yet");
    assert_eq!((played.inquiry_mode, played.name.as_slice(), played.class), (2, &b"DuffOS"[..], 0x0104));
    assert_eq!(world.news.len(), 1);
}

#[test]
fn an_old_adapter_is_not_asked_for_what_it_cannot_do() {
    let (world, news) = start(Make::old());
    assert!(matches!(news, News::Ready(Adapter { version: Version(3), .. })));
    assert_eq!(world.adapter.heard, [RESET, VERSION, FEATURES, BUFFERS, ADDRESS, 0x0C01, 0x0C13, 0x0C24, 0x080F]);
}

#[test]
fn an_adapter_may_refuse_what_is_not_needed() {
    let mut make = Make::modern().with(0x0C56, Manner::Refuses(0x01)).with(0x0C45, Manner::Silent);
    make = make.with(0x0C13, Manner::Refuses(0x12)).with(0x0C24, Manner::Refuses(0x0C));
    let (world, news) = start(make);
    assert!(matches!(news, News::Ready(_)));
    assert_eq!(world.adapter.heard.iter().filter(|&&opcode| opcode == RESET).count(), 1);
}

#[test]
fn an_adapter_that_waits_for_its_program() {
    // It knows two commands, and says so of all others or says nothing.
    for manner in [Manner::Refuses(0x01), Manner::Silent] {
        let mut make = Make::modern();
        make.maker = 2;
        make.knows_only = Some((vec![RESET, VERSION], manner));
        let (world, news) = start(make);
        assert_eq!(news, News::NeedsFirmware { maker: Some(2) });
        // That it says nothing can have another reason, so that is tried again.
        let starts = world.adapter.heard.iter().filter(|&&opcode| opcode == RESET).count();
        assert_eq!(starts, if manner == Manner::Silent { 3 } else { 1 });
    }
    // It does not even say who made it.
    let mut make = Make::modern();
    make.knows_only = Some((vec![RESET], Manner::Refuses(0x01)));
    assert_eq!(start(make).1, News::NeedsFirmware { maker: None });
}

#[test]
fn adapters_that_are_of_no_use() {
    let (world, news) = start(Make::modern().with(RESET, Manner::Silent));
    assert_eq!(news, News::Failed(Trouble::NoAnswer));
    assert_eq!(world.adapter.heard, [RESET; 3], "it gets three tries");
    assert_eq!(start(Make::modern().with(RESET, Manner::Refuses(3))).1, News::Failed(Trouble::Refused(Status(3))));

    let mut make = Make::modern();
    make.features |= 1 << 37;
    assert_eq!(start(make).1, News::Failed(Trouble::NotClassic));
    let mut make = Make::modern();
    make.address = [0; 6];
    assert_eq!(start(make).1, News::Failed(Trouble::NoAddress));
}

#[test]
fn an_adapter_that_forgets_to_say_that_it_has_room() {
    let mut make = Make::modern();
    make.forgets_room = true;
    assert!(matches!(start(make).1, News::Ready(_)));
}

#[test]
fn an_adapter_that_breaks_down_is_started_again() {
    let mut world = World::on(Make::modern(), Vec::new());
    world.adapter.event_in(1, 0x10, &[7]);
    world.wait_for(1000, |news| matches!(news, News::Ready(_)));
    world.news.clear();
    // Twice in a short time more, and it is enough.
    world.adapter.event_in(1, 0x10, &[7]);
    world.wait_for(1000, |news| matches!(news, News::Ready(_)));
    world.adapter.event_in(1, 0x10, &[7]);
    world.wait_for(1000, |news| *news == News::Failed(Trouble::Hardware(7)));
    // It can be tried again by hand.
    world.news.clear();
    world.order(Order::On);
    world.wait_for(1000, |news| matches!(news, News::Ready(_)));
    // Once an hour is not too often.
    for _ in 0..10 {
        world.run(3_600_000);
        world.news.clear();
        world.adapter.event_in(1, 0x10, &[7]);
        world.wait_for(1000, |news| matches!(news, News::Ready(_)));
    }
}

#[test]
fn an_adapter_that_dies() {
    for after in 0..14 {
        let mut make = Make::modern();
        make.dies_after = Some(after);
        let mut world = World::new(make, Vec::new());
        world.order(Order::On);
        world.order(Order::Scan);
        let news = world.wait_for(60_000, |news| matches!(news, News::Failed(_) | News::NeedsFirmware { .. }));
        // Once it has done what is needed, it seems to work for a while.
        assert_eq!(world.news.iter().any(|news| matches!(news, News::Ready(_))), after >= 6, "{after}: {news:?}");
        world.run(10_000);
        assert_eq!(world.host.next_out(), None, "it is left alone");
    }
}

#[test]
fn switched_off() {
    let mut world = World::on(Make::modern(), vec![Device::new(1, KEYBOARD, "K480")]);
    world.order(Order::Scan);
    world.run(1000);
    world.order(Order::Off);
    world.wait_for(200, |news| *news == News::Stopped);
    assert!(world.adapter.heard.ends_with(&[0x0402, RESET]), "what runs is ended first");
    let heard = world.adapter.heard.len();
    world.run(20_000);
    assert_eq!(world.adapter.heard.len(), heard);
    // Off is off, and on again.
    world.news.clear();
    world.order(Order::Off);
    world.wait_for(1, |news| *news == News::Stopped);
    world.order(Order::On);
    world.wait_for(1000, |news| matches!(news, News::Ready(_)));
}

#[test]
fn switched_off_at_every_moment() {
    for moment in 0..60 {
        let mut world = World::new(Make::modern(), vec![Device::new(1, KEYBOARD, "K480")]);
        world.order(Order::On);
        world.order(Order::Scan);
        world.run(moment * 10);
        world.order(Order::Off);
        world.wait_for(2500, |news| *news == News::Stopped);
        world.run(1000);
        assert_eq!(world.host.next_out(), None);
    }
    // And an adapter that says nothing any more does not hold it up for long.
    let mut world = World::on(Make::modern(), Vec::new());
    world.adapter.make.dies_after = Some(0);
    world.order(Order::Off);
    world.wait_for(5500, |news| *news == News::Stopped);
}

#[test]
fn the_neighbours() {
    for (make, can_tell) in [(Make::modern(), true), (Make::old(), false)] {
        let mut silent = Device::new(3, HEADPHONES, "Ear\u{202E}phones");
        silent.tells_name = false;
        silent.strength = -70;
        let mut hidden = Device::new(4, MOUSE, "Hidden");
        hidden.is_visible = false;
        let devices = vec![Device::new(1, KEYBOARD, "K480"), Device::new(2, MOUSE, "Mouse"), silent, hidden];
        let mut world = World::on(make, devices);
        assert_eq!(world.host.neighbours().count(), 0);
        world.order(Order::Scan);
        world.run(1000);
        assert_eq!(world.host.neighbours().count(), 3);
        // The names of those that do not tell them come after the inquiry.
        assert_eq!(world.neighbour("K480").is_some(), can_tell);
        for name in ["Earphones", "K480"] {
            world.wait_for(15_000, |news| matches!(news, News::Seen(seen) if seen.name.as_deref() == Some(name)));
        }
        let keyboard = world.neighbour("K480").unwrap();
        assert_eq!(keyboard.address.to_string(), "34:88:5D:00:00:01");
        assert_eq!(keyboard.class, Class(KEYBOARD));
        assert_eq!(keyboard.strength, can_tell.then_some(-50));

        // Nothing changes, so there is no news.
        world.news.clear();
        world.run(30_000);
        assert_eq!(world.news, []);
        // One goes, one comes nearer.
        world.adapter.devices.remove(1);
        world.adapter.devices[0].strength = -30;
        world.run(70_000);
        assert!(world.neighbour("Mouse").is_none());
        assert_eq!(world.news.len(), usize::from(can_tell));

        world.order(Order::Stop);
        let heard = world.adapter.heard.len();
        world.run(10_000);
        assert_eq!(world.adapter.heard.len(), heard);
        assert!(world.neighbour("K480").is_some(), "what was found stays");
    }
}

#[test]
fn a_device_that_does_not_say_its_name_is_not_asked_for_ever() {
    let mut device = Device::new(1, KEYBOARD, "");
    device.tells_name = false;
    let mut world = World::on(Make::modern(), vec![device]);
    world.order(Order::Scan);
    world.run(60_000);
    assert_eq!(world.adapter.heard.iter().filter(|&&opcode| opcode == NAME).count(), 3);
    // It was found and has gone: then the inquiry does not wait long either.
    let mut world = World::on(Make::old(), vec![Device::new(1, KEYBOARD, "K480")]);
    world.order(Order::Scan);
    world.run(3000);
    world.adapter.devices[0].is_there = false;
    world.run(60_000);
    assert!(world.adapter.heard.iter().filter(|&&opcode| opcode == INQUIRY).count() >= 5);
}

#[test]
fn a_crowd_does_not_hide_what_is_near() {
    let mut crowd: Vec<Device> = (0..200).map(|index| Device::new(index, HEADPHONES, "Crowd")).collect();
    crowd.iter_mut().for_each(|device| device.strength = -80);
    crowd[150] = Device::new(150, KEYBOARD, "K480");
    let mut world = World::on(Make::modern(), crowd);
    world.order(Order::Scan);
    world.run(5000);
    assert_eq!(world.host.neighbours().count(), MAX_NEIGHBOURS);
    assert!(world.neighbour("K480").is_some());
}

#[test]
fn an_adapter_that_does_not_want_to_look() {
    for manner in [Manner::Refuses(0x0C), Manner::Silent] {
        let mut world = World::on(Make::modern().with(INQUIRY, manner), Vec::new());
        world.order(Order::Scan);
        world.run(9500);
        let tries = world.adapter.heard.iter().filter(|&&opcode| opcode == INQUIRY).count();
        assert!((3..=10).contains(&tries), "{tries}");
    }
}

#[test]
fn an_adapter_that_does_not_ask_for_names() {
    let mut device = Device::new(1, KEYBOARD, "K480");
    device.tells_name = false;
    let mut world = World::on(Make::modern().with(NAME, Manner::Refuses(0x0C)), vec![device]);
    world.order(Order::Scan);
    world.run(40_000);
    let count = |wanted| world.adapter.heard.iter().filter(|&&opcode| opcode == wanted).count();
    assert_eq!((count(NAME), count(INQUIRY)), (3, 4), "that does not hold up the search");
}

#[test]
fn an_event_in_pieces() {
    for piece in [1, 2, 3, 16, 255] {
        let mut world = World::new(Make::modern(), vec![Device::new(1, KEYBOARD, "K480")]);
        world.piece = piece;
        world.order(Order::On);
        world.order(Order::Scan);
        world.run(1000);
        assert!(world.neighbour("K480").is_some(), "{piece}");
    }
    // A piece that never comes does not spoil what follows after a while.
    let mut world = World::on(Make::modern(), vec![Device::new(1, KEYBOARD, "K480")]);
    world.host.event(&[0x2F, 255, 1], world.now);
    world.run(1500);
    world.order(Order::Scan);
    world.run(1000);
    assert!(world.neighbour("K480").is_some());
}

/// An adapter that says anything at all, at any time.
#[test]
fn an_adapter_that_talks_nonsense() {
    let mut dice = Dice(11);
    for _ in 0..200 {
        let mut host = Host::new("DuffOS");
        let mut now = 0;
        host.order(Order::On, now);
        host.order(Order::Scan, now);
        let mut sent = 0u16;
        for _ in 0..2000 {
            now += dice.below(400) as u64;
            while let Some(out) = host.next_out() {
                if let Out::Command(bytes) = out {
                    sent = u16::from_le_bytes([bytes[0], bytes[1]]);
                }
            }
            let mut bytes: Vec<u8> = (0..dice.below(40)).map(|_| dice.roll() as u8).collect();
            match dice.below(8) {
                // An answer to what it was told, with any content.
                0..=3 => {
                    let [low, high] = sent.to_le_bytes();
                    let status = if dice.below(10) == 0 { dice.roll() as u8 } else { 0 };
                    bytes.splice(0..0, [0x0E, bytes.len() as u8 + 4, dice.below(3) as u8, low, high, status]);
                }
                // An event that is understood, with any content.
                4..=6 => {
                    let code = [0x01, 0x02, 0x07, 0x0E, 0x0F, 0x22, 0x2F, 0x3E][dice.below(8)];
                    bytes.splice(0..0, [code, bytes.len() as u8]);
                }
                _ => {}
            }
            host.event(&bytes, now);
            while host.next_news().is_some() {}
            assert!(host.neighbours().count() <= MAX_NEIGHBOURS);
        }
    }
}

/// Adapters of the first years take no choice of events, or none with events
/// that came later.
#[test]
fn an_adapter_that_does_not_let_events_be_chosen() {
    for features in [Make::old().features, Make::modern().features] {
        let mut make = Make::old().with(0x0C01, Manner::Refuses(0x12));
        make.features = features;
        let mut world = World::on(make, vec![Device::new(1, KEYBOARD, "K480")]);
        // What it would not report is not switched on.
        assert!(!world.adapter.simple_pairing && world.adapter.inquiry_mode < 2);
        world.order(Order::Scan);
        world.wait_for(15_000, |news| matches!(news, News::Seen(seen) if seen.name.as_deref() == Some("K480")));
    }
    let world = World::on(Make::old(), Vec::new());
    assert_eq!(world.adapter.event_mask >> 0x2C, 0, "nothing of Bluetooth 2.1");
}

#[test]
fn off_ends_the_search_too() {
    let mut world = World::new(Make::modern(), Vec::new());
    world.order(Order::On);
    world.order(Order::Scan);
    world.order(Order::Off);
    world.wait_for(1000, |news| *news == News::Stopped);
    world.order(Order::On);
    world.run(1000);
    assert!(!world.adapter.heard.contains(&INQUIRY));
}

/// What a device that only speaks Low Energy says it is.
const LOOKS_LIKE_KEYS: u16 = 0x03C1;
const LOOKS_LIKE_A_MOUSE: u16 = 0x03C2;
const LOOKS_LIKE_A_WATCH: u16 = 0x00C0;

#[test]
fn devices_that_only_speak_low_energy() {
    let keys = Device::low_energy(1, LOOKS_LIKE_KEYS, "Modern Keys");
    let watch = Device::low_energy(3, LOOKS_LIKE_A_WATCH, "Watch");
    // One that speaks both is found in the usual way.
    let mut both = Device::new(4, KEYBOARD, "Both");
    both.low_energy = Device::low_energy(4, LOOKS_LIKE_KEYS, "Both").low_energy;
    let devices = vec![keys.clone(), Device::low_energy(2, LOOKS_LIKE_A_MOUSE, "Modern Mouse"), watch, both];
    let mut world = World::on(Make::modern(), devices.clone());
    world.order(Order::Scan);
    world.run(12_000);
    let kind = |world: &World, name: &str| world.neighbour(name).map(|one| (one.class.kind(), one.is_low_energy));
    assert_eq!(kind(&world, "Modern Keys"), Some((Kind::Keyboard, true)));
    assert_eq!(kind(&world, "Modern Mouse"), Some((Kind::Mouse, true)));
    assert_eq!(kind(&world, "Both"), Some((Kind::Keyboard, false)));
    // It does say that it has the service of an input device, and looks like
    // something else that is one.
    assert_eq!(kind(&world, "Watch"), Some((Kind::OtherInput, true)));
    // Nothing is asked about its name, and it cannot be paired.
    assert!(!world.adapter.heard.contains(&NAME));
    let address = address_of(&keys);
    world.news.clear();
    world.order(Order::Pair { address, chance: 0 });
    assert_eq!(world.news, [News::NotPaired { address, why: Why::LowEnergy }]);
    // It goes when it says nothing any more, and nobody listens when nobody looks.
    world.adapter.devices[0].is_there = false;
    world.run(75_000);
    assert!(world.neighbour("Modern Keys").is_none() && world.neighbour("Modern Mouse").is_some());
    world.order(Order::Stop);
    assert_eq!(world.adapter.heard.iter().filter(|&&opcode| opcode == 0x200C).count() % 2, 0);

    // An old adapter does not know any of this.
    let mut world = World::on(Make::old(), devices);
    world.order(Order::Scan);
    world.run(25_000);
    assert_eq!(world.host.neighbours().count(), 1);
}

/// An adapter that says it could and does not do it is not started again for that, and
/// not asked again.
#[test]
fn an_adapter_that_does_not_listen() {
    for (opcode, manner) in [0x200B, 0x200C].into_iter().flat_map(|opcode| [(opcode, Manner::Silent), (opcode, Manner::Refuses(0x01))]) {
        let device = Device::new(1, KEYBOARD, "K480");
        let mut world = World::on(Make::modern().with(opcode, manner), vec![device]);
        world.order(Order::Scan);
        world.run(65_000);
        let count = |wanted| world.adapter.heard.iter().filter(|&&opcode| opcode == wanted).count();
        assert_eq!((count(RESET), count(0x200B)), (1, 1), "{opcode:#x} {manner:?}");
        assert!(count(INQUIRY) >= 5);
        assert!(!world.has(|news| matches!(news, News::Failed(_) | News::Ready(_))));
    }
}

/// Pairing begins while it listens, and so does the end.
#[test]
fn something_else_while_it_listens() {
    let mut world = World::on(Make::modern(), vec![Device::new(1, KEYBOARD, "K480")]);
    world.order(Order::Scan);
    world.run(11_000);
    assert_eq!(world.adapter.heard.last(), Some(&0x200C));
    let address = address_of(&world.adapter.devices[0]);
    world.order(Order::Pair { address, chance: 0 });
    world.run(100);
    assert!(world.adapter.heard.ends_with(&[0x200C, 0x200C, 0x0405]));
    world.wait_for(5000, |news| matches!(news, News::NotPaired { .. } | News::Unproven(_)));
}

/// The makers whose adapters wait for a file are the ones that have a name here.
#[test]
fn makers_have_names() {
    assert_eq!((crate::maker_name(2), crate::maker_name(93)), (Some("Intel"), Some("Realtek")));
    assert_eq!(crate::maker_name(0xFFFF), None);
}
