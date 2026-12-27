//! Pairing, in every way there is, and what goes wrong with it.

use duffos_hid::Role;

use super::{A_BIT_RIGHT, AN_A, CHANCE, HEADPHONES, World, address_of, keyboard, mouse};
use crate::bond::KeyKind;
use crate::played::adapter::Make;
use crate::played::far::record;
use crate::played::{Device, Fault, Way};
use crate::{Host, MAX_KNOWN, News, Order, Protocol, Why};

/// Waits until it has failed, and says why.
fn failure(world: &mut World, ms: u64) -> Why {
    match world.wait_for(ms, |news| matches!(news, News::NotPaired { .. } | News::Paired(_))) {
        News::NotPaired { why, .. } => why,
        news => panic!("{news:?}"),
    }
}

/// Tries to pair a device that does not make it, and says why.
fn try_to_pair(make: Make, device: Device) -> Why {
    let mut world = World::on(make, vec![device.clone()]);
    world.pair(&device);
    let why = failure(&mut world, 70_000);
    world.run(6000);
    assert!(!world.adapter.is_connected(device.address), "nothing is left of it");
    assert_eq!(world.host.bonds().count(), 0);
    assert!(!world.has(|news| matches!(news, News::Connected { .. } | News::Lost { .. })));
    why
}

#[test]
fn a_mouse_that_has_nothing_to_pair_with() {
    let device = mouse();
    let mut world = World::on(Make::modern(), vec![device.clone()]);
    let bond = world.pair_well(&device);
    assert_eq!((bond.address, bond.name.as_deref(), bond.kind), (address_of(&device), Some("Mouse"), KeyKind::Unconfirmed));
    assert_eq!(Some(*bond.key.bytes()), world.adapter.devices[0].key);
    assert!(!world.has(|news| matches!(news, News::Confirm { .. } | News::Type { .. })), "there is nothing to ask");
    let connected = News::Connected {
        address: bond.address,
        protocol: Protocol::Report,
        roles: world.wait_connected(&device),
    };
    assert_eq!(world.news.last(), Some(&connected));
    assert!(matches!(world.wait_connected(&device)[..], [Role::Mouse(_)]));
    assert!(world.report(&device, &A_BIT_RIGHT));
    let far = world.adapter.far(device.address).unwrap();
    assert_eq!(far.was_asked_for, [0x01, 0x11, 0x13]);
    assert!(!far.is_plain);
}

#[test]
fn a_keyboard_on_which_a_number_is_typed() {
    let device = keyboard();
    let mut world = World::on(Make::modern(), vec![device.clone()]);
    let bond = world.pair_well(&device);
    assert_eq!(bond.kind, KeyKind::Confirmed);
    assert!(matches!(world.wait_connected(&device)[..], [Role::Keyboard(_), Role::Controls(_)]));
    assert!(world.report(&device, &AN_A));
    // Its lights.
    let address = bond.address;
    world.order(Order::Send {
        address,
        report: vec![1, 2],
    });
    assert_eq!(world.adapter.far(device.address).unwrap().was_sent, Some(vec![1, 2]));
    // Whoever is known may come back from now on.
    assert_eq!(world.adapter.scan_enable, 2);
}

#[test]
fn a_device_that_shows_a_number_too() {
    let mut device = keyboard();
    device.way = Way::Compares;
    let address = address_of(&device);
    let mut world = World::on(Make::modern(), vec![device.clone()]);
    world.pair(&device);
    let News::Confirm { number, .. } = world.wait_for(5000, |news| matches!(news, News::Confirm { .. })) else { unreachable!() };
    assert_eq!(number, world.adapter.shown_on(device.address));
    // Nothing happens until the user says something, about this device.
    world.order(Order::Confirm(address_of(&mouse())));
    world.run(5000);
    assert_eq!(world.news.len(), 1);
    world.order(Order::Confirm(address));
    // Saying it twice changes nothing.
    world.order(Order::Confirm(address));
    let News::Paired(bond) = world.wait_for(5000, |news| matches!(news, News::Paired(_))) else { unreachable!() };
    assert_eq!(bond.kind, KeyKind::Confirmed);
    assert_eq!(world.adapter.heard.iter().filter(|&&opcode| opcode == 0x042C).count(), 1);
    world.wait_connected(&device);

    // And if the number is another one.
    let mut world = World::on(Make::modern(), vec![device.clone()]);
    world.pair(&device);
    world.wait_for(5000, |news| matches!(news, News::Confirm { .. }));
    world.order(Order::Refuse(address));
    assert_eq!(failure(&mut world, 100), Why::ByUser);
    assert!(world.adapter.heard.contains(&0x042D));
    world.run(100);
    assert!(!world.adapter.is_connected(device.address));
}

#[test]
fn devices_of_the_old_kind() {
    // The code comes from the random number, and has to be typed.
    let mut old_keyboard = keyboard();
    old_keyboard.way = Way::TypedCode;
    let mut world = World::on(Make::modern(), vec![old_keyboard.clone()]);
    assert_eq!(world.pair_well(&old_keyboard).kind, KeyKind::Code);
    let address = address_of(&old_keyboard);
    let digits = "000420".into();
    assert!(world.news.contains(&News::Type { address, digits }));
    // A mouse has the code that all of them have, and nobody hears of it.
    let mut old_mouse = mouse();
    old_mouse.way = Way::FixedCode("0000");
    let mut world = World::on(Make::modern(), vec![old_mouse.clone()]);
    assert_eq!(world.pair_well(&old_mouse).kind, KeyKind::Code);
    assert!(!world.has(|news| matches!(news, News::Type { .. })));
    // An old adapter does it like that with every device.
    let mut device = keyboard();
    let mut world = World::on(Make::old(), vec![device.clone()]);
    device.way = Way::TypedCode;
    assert_eq!(world.pair_well(&device).kind, KeyKind::Code);
}

#[test]
fn a_wrong_code() {
    for way in [Way::Types, Way::TypedCode] {
        let mut device = keyboard();
        device.way = way;
        let mut world = World::on(Make::modern(), vec![device.clone()]);
        world.pair(&device);
        world.wait_for(5000, |news| matches!(news, News::Type { .. }));
        world.adapter.type_on(device.address, "999999");
        assert_eq!(failure(&mut world, 1000), Why::WrongCode);
        assert_eq!(world.adapter.ended_with, Some(0x05), "the device is told why");
        // Another try, with another number.
        world.run(100);
        world.pair_well(&device);
    }
    let mut device = mouse();
    device.way = Way::FixedCode("1234");
    assert_eq!(try_to_pair(Make::modern(), device), Why::WrongCode);
}

#[test]
fn devices_that_are_not_paired() {
    let with = |change: &dyn Fn(&mut Device)| {
        let mut device = mouse();
        change(&mut device);
        try_to_pair(Make::modern(), device)
    };
    assert_eq!(with(&|device| device.way = Way::Refuses), Why::Declined);
    assert_eq!(with(&|device| device.answers = false), Why::NoAnswer);
    // Nobody types anything.
    assert_eq!(with(&|device| device.way = Way::Types), Why::NoAnswer);
    let mut world = World::on(Make::modern(), vec![keyboard()]);
    world.pair(&keyboard());
    world.wait_for(5000, |news| matches!(news, News::Type { .. }));
    let [low, high] = world.adapter.handle(keyboard().address).to_le_bytes();
    world.adapter.event_in(1, 0x06, &[0x22, low, high]);
    assert_eq!(failure(&mut world, 1000), Why::NoAnswer, "the adapter does not wait as long as this computer");
    // Fewer secret bytes in the key than are needed.
    assert_eq!(with(&|device| device.key_bytes = 6), Why::NotEncrypted);
    // Headphones, a device whose reports nobody understands, one that says
    // nothing of itself that can be read.
    assert_eq!(with(&|device| (device.class, device.habits.records) = (HEADPHONES, record::list(&[]))), Why::NoInputDevice);
    assert_eq!(with(&|device| device.habits.records = record::of(&[0xC0], false, true, false)), Why::NotUsable);
    assert_eq!(with(&|device| device.habits.records = vec![0xFF; 50]), Why::NoInputDevice);
    // It stops in the middle.
    assert_eq!(with(&|device| device.fault = Some(Fault::FallsSilent { after: 2 })), Why::NoAnswer);
    assert_eq!(with(&|device| device.fault = Some(Fault::Leaves { after: 2 })), Why::Ended);
}

#[test]
fn a_device_with_plain_reports_only() {
    let mut device = keyboard();
    device.habits.records = record::of(&[], true, true, false);
    let mut world = World::on(Make::modern(), vec![device.clone()]);
    world.pair_well(&device);
    assert!(world.has(|news| matches!(news, News::Connected { protocol: Protocol::Boot, .. })));
    assert!(world.adapter.far(device.address).unwrap().is_plain);
    assert!(world.report(&device, &AN_A));

    // It is busy at first, and then does what it was told.
    device.habits.is_busy = 4;
    let mut world = World::on(Make::modern(), vec![device.clone()]);
    world.pair_well(&device);
    assert!(world.report(&device, &AN_A));
    // When it comes back by itself, it opens both channels at once.
    world.adapter.lose(device.address, 0x13);
    world.run(100);
    world.news.clear();
    assert!(world.adapter.call_from(device.address));
    world.wait_connected(&device);
    let far = world.adapter.far(device.address).unwrap();
    assert!(far.is_plain && far.was_asked_for.is_empty());
    // One that is busy for ever is let go.
    device.habits.is_busy = 255;
    let mut world = World::on(Make::modern(), vec![device.clone()]);
    world.pair(&device);
    let News::Type { digits, .. } = world.wait_for(5000, |news| matches!(news, News::Type { .. })) else { unreachable!() };
    world.adapter.type_on(device.address, &digits);
    world.run(15_000);
    assert!(world.adapter.is_connected(device.address));
    world.run(5000);
    assert!(!world.adapter.is_connected(device.address) && !world.has(|news| matches!(news, News::Connected { .. })));

    // It says that it knows them and does not.
    device.habits.refuses_boot = true;
    let mut world = World::on(Make::modern(), vec![device.clone()]);
    world.pair(&device);
    let News::Type { digits, .. } = world.wait_for(5000, |news| matches!(news, News::Type { .. })) else { unreachable!() };
    world.adapter.type_on(device.address, &digits);
    let not_used = News::NotUsed {
        address: address_of(&device),
        why: Why::NotUsable,
    };
    world.wait_for(5000, |news| *news == not_used);
}

#[test]
fn ways_to_open_a_channel() {
    for dawdles in [false, true] {
        for is_picky in [false, true] {
            let mut device = mouse();
            (device.habits.dawdles, device.habits.is_picky) = (dawdles, is_picky);
            // The records in the smallest pieces there are.
            device.habits.piece = 1 + usize::from(dawdles) * 20;
            let mut world = World::on(Make::modern(), vec![device.clone()]);
            world.pair_well(&device);
        }
    }
}

/// It has room for the channels of its reports only when it is not asked any more what it
/// is, and says so to whoever asks too soon.
#[test]
fn a_device_with_little_room() {
    let mut device = keyboard();
    device.habits.is_narrow = true;
    let mut world = World::on(Make::modern(), vec![device.clone()]);
    world.pair_well(&device);
    let far = world.adapter.far(device.address).unwrap();
    assert_eq!((&far.was_asked_for[..], &far.was_refused[..]), (&[0x01, 0x11, 0x13][..], &[][..]));
}

/// The user chooses a device while the adapter asks another one for its name. It stops
/// that, and is not free for a call at once.
#[test]
fn chosen_while_a_name_is_asked_for() {
    let mut silent = Device::new(3, HEADPHONES, "Earphones");
    silent.tells_name = false;
    let device = mouse();
    let mut world = World::on(Make::modern(), vec![device.clone(), silent]);
    world.order(Order::Scan);
    let is_asked = |world: &World| world.adapter.heard.last() == Some(&0x0419);
    while !is_asked(&world) {
        world.run(10);
    }
    let address = address_of(&device);
    world.order(Order::Pair { address, chance: CHANCE });
    world.order(Order::Stop);
    world.wait_connected(&device);
    assert_eq!(world.adapter.heard.iter().filter(|&&opcode| opcode == 0x0405).count(), 2);
}

#[test]
fn both_ends_begin_at_once() {
    let device = mouse();
    let mut make = Make::modern();
    make.collisions = 3;
    let mut world = World::on(make, vec![device.clone()]);
    world.pair_well(&device);
    // But not for ever.
    let mut make = Make::modern();
    make.collisions = 200;
    assert!(matches!(try_to_pair(make, device), Why::Other(_)));
}

#[test]
fn an_adapter_that_cannot_say_how_long_a_key_is() {
    use crate::played::adapter::Manner;
    let device = mouse();
    let mut world = World::on(Make::modern().with(0x1408, Manner::Refuses(0x01)), vec![device.clone()]);
    world.pair_well(&device);
    // Any other excuse is none.
    assert_eq!(try_to_pair(Make::modern().with(0x1408, Manner::Refuses(0x03)), device), Why::NotEncrypted);
}

#[test]
fn a_name_that_was_not_known_yet() {
    let mut device = mouse();
    device.tells_name = false;
    let mut world = World::on(Make::modern(), vec![device.clone()]);
    world.pair_well(&device);
    world.run(1000);
    assert_eq!(world.host.bonds().next().unwrap().name.as_deref(), Some("Mouse"));
    let last = world.news.iter().rev().find_map(|news| match news {
        News::Paired(bond) => Some(bond.name.clone()),
        _ => None,
    });
    assert_eq!(last, Some(Some("Mouse".into())), "what is kept has it");
}

#[test]
fn what_cannot_be_paired_now() {
    let (first, second) = (keyboard(), mouse());
    let mut host = Host::new("DuffOS");
    let address = address_of(&first);
    host.order(Order::Pair { address, chance: 0 }, 0);
    assert_eq!(host.next_news(), Some(News::NotPaired { address, why: Why::AdapterOff }));

    let mut world = World::on(Make::modern(), vec![first.clone(), second.clone()]);
    world.pair(&first);
    world.wait_for(5000, |news| matches!(news, News::Type { .. }));
    for device in [&first, &second] {
        let address = address_of(device);
        world.news.clear();
        world.order(Order::Pair { address, chance: 0 });
        assert_eq!(world.news, [News::NotPaired { address, why: Why::Busy }]);
    }
    // That did not disturb the one that was at it.
    let number = world.adapter.shown_on(first.address);
    world.adapter.type_on(first.address, &format!("{number:06}"));
    world.wait_connected(&first);
    world.news.clear();
    world.order(Order::Pair { address, chance: 0 });
    assert_eq!(world.news, [News::NotPaired { address, why: Why::AlreadyPaired }]);

    let bond = world.host.bonds().next().unwrap().clone();
    for index in 0..MAX_KNOWN as u8 {
        let mut bond = bond.clone();
        bond.address = crate::Address::from_bytes([index, 9, 9, 9, 9, 9]);
        world.order(Order::Know(bond));
    }
    assert_eq!(world.host.bonds().count(), MAX_KNOWN);
    world.news.clear();
    let address = address_of(&second);
    world.order(Order::Pair { address, chance: 0 });
    assert_eq!(world.news, [News::NotPaired { address, why: Why::TooMany }]);
}

type BreakOff = fn(&mut World, &Device);

/// The user, the device and the adapter each break it off at every moment. It
/// always ends, once, and afterwards everything can be done as before.
#[test]
fn broken_off_at_every_moment() {
    let breaks: [(&str, BreakOff); 5] = [
        ("the user", |world, device| world.order(Order::Refuse(address_of(device)))),
        ("the device", |world, device| world.adapter.lose(device.address, 0x13)),
        ("the radio", |world, device| world.adapter.lose(device.address, 0x08)),
        ("the adapter", |world, _| world.adapter.event_in(0, 0x10, &[1])),
        ("forgotten", |world, device| world.order(Order::Forget(address_of(device)))),
    ];
    for (who, break_off) in breaks {
        let mut ends = [0; 2];
        for moment in 0..130 {
            let device = mouse();
            let mut world = World::on(Make::modern(), vec![device.clone()]);
            world.pair(&device);
            world.run(moment * 10);
            let was_paired = world.has(|news| matches!(news, News::Paired(_)));
            break_off(&mut world, &device);
            world.run(8000);
            let failed = world.news.iter().filter(|news| matches!(news, News::NotPaired { .. })).count();
            let paired = world.news.iter().filter(|news| matches!(news, News::Paired(_))).count();
            assert_eq!(failed + paired, 1, "{who} at {moment}: {:?}", world.news);
            assert!(paired == 1 || !was_paired);
            ends[paired] += 1;
            // What was connected and what was lost fits together.
            let connected = world.news.iter().filter(|news| matches!(news, News::Connected { .. })).count();
            let lost = world.news.iter().filter(|news| matches!(news, News::Lost { .. })).count();
            let is_connected = world.host.is_connected(address_of(&device));
            assert_eq!(connected, lost + usize::from(is_connected), "{who} at {moment}: {:?}", world.news);
            // And it can be paired after that, or is there again by itself.
            if world.host.bonds().count() == 0 {
                world.pair_well(&device);
            } else {
                world.run(5000);
                assert!(world.host.is_connected(address_of(&device)), "{who} at {moment}");
            }
        }
        assert!(ends[1] > 5, "{who} {ends:?}");
        assert!(ends[0] > 20 || who == "the device" || who == "the radio", "{who} {ends:?}");
    }
}

/// A device breaks off after every frame that it has heard, or says nothing more
/// from there on.
#[test]
fn a_device_that_breaks_off_at_every_step() {
    for is_silent in [false, true] {
        for after in 0..24 {
            let mut device = keyboard();
            let mut world = World::on(Make::modern(), vec![device.clone()]);
            let fault = if is_silent { Fault::FallsSilent { after } } else { Fault::Leaves { after } };
            world.adapter.devices[0].fault = Some(fault);
            world.pair(&device);
            let News::Type { digits, .. } = world.wait_for(5000, |news| matches!(news, News::Type { .. })) else { unreachable!() };
            world.adapter.type_on(device.address, &digits);
            world.run(40_000);
            let ends = world.news.iter().filter(|news| matches!(news, News::NotPaired { .. } | News::Paired(_))).count();
            assert_eq!(ends, 1, "{after}: {:?}", world.news);
            // The next time it does what it should.
            world.adapter.devices[0].fault = None;
            if world.host.bonds().count() == 0 {
                device.key = None;
                world.pair_well(&device);
            } else if !world.host.is_connected(address_of(&device)) {
                assert!(world.adapter.call_from(device.address));
                world.news.clear();
                world.wait_connected(&device);
            }
        }
    }
}

/// Data comes before the event that says that there is a connection.
#[test]
fn an_adapter_that_is_hasty() {
    let mut make = Make::modern();
    make.is_hasty = true;
    let device = keyboard();
    let mut world = World::on(make, vec![device.clone()]);
    world.pair_well(&device);
    world.adapter.lose(device.address, 0x13);
    world.run(100);
    world.news.clear();
    assert!(world.adapter.call_from(device.address));
    world.wait_connected(&device);
    assert_eq!(world.adapter.far(device.address).unwrap().was_asked_for, [], "it has opened both channels itself");
}

/// A device that can type and has nothing to pair with: nobody can say whether it is
/// the one that the user means. That holds for one that calls itself a mouse, too.
fn doubtful() -> [Device; 3] {
    let mut plain = keyboard();
    plain.way = Way::Plain;
    let mut false_mouse = mouse();
    false_mouse.habits.records = plain.habits.records.clone();
    let mut old = false_mouse.clone();
    old.way = Way::FixedCode("0000");
    [plain, false_mouse, old]
}

#[test]
fn a_device_that_types_and_proves_nothing() {
    for device in doubtful() {
        let address = address_of(&device);
        let mut world = World::on(Make::modern(), vec![device.clone()]);
        world.pair(&device);
        assert_eq!(world.wait_for(5000, |news| matches!(news, News::Unproven(_))), News::Unproven(address));
        // Until the user has said yes nothing is kept, and nothing is read.
        world.run(10_000);
        assert!(!world.report(&device, &AN_A));
        assert!(!world.has(|news| matches!(news, News::Paired(_) | News::Connected { .. })));
        assert_eq!(world.host.bonds().count(), 0);
        world.order(Order::Confirm(address));
        world.wait_connected(&device);
        assert!(world.report(&device, &AN_A));
        // It is asked once and not every time it comes.
        world.adapter.lose(device.address, 0x08);
        world.run(100);
        world.news.clear();
        world.order(Order::Connect(address));
        world.wait_connected(&device);
        assert!(!world.has(|news| matches!(news, News::Unproven(_))));
    }
}

#[test]
fn a_device_that_proves_nothing_and_is_not_wanted() {
    for device in doubtful() {
        let address = address_of(&device);
        let doubted = || {
            let mut world = World::on(Make::modern(), vec![device.clone()]);
            world.pair(&device);
            world.wait_for(5000, |news| matches!(news, News::Unproven(_)));
            world
        };
        let mut world = doubted();
        world.order(Order::Refuse(address));
        assert_eq!(failure(&mut world, 1000), Why::ByUser);
        // A yes that comes after that is for nothing.
        world.order(Order::Confirm(address));
        world.run(6000);
        assert!(!world.adapter.is_connected(device.address));
        assert_eq!(world.host.bonds().count(), 0);
        // Nobody says anything, or the device goes in the meantime.
        assert_eq!(failure(&mut doubted(), 61_000), Why::NoAnswer);
        let mut world = doubted();
        world.adapter.lose(device.address, 0x08);
        assert_eq!(failure(&mut world, 1000), Why::Lost);
        // The encryption stops while the question is there.
        let mut world = doubted();
        let [low, high] = world.adapter.handle(device.address).to_le_bytes();
        world.adapter.event_in(1, 0x08, &[0, low, high, 0]);
        assert_eq!(failure(&mut world, 11_000), Why::NotEncrypted);
    }
}

/// Who has compared the number is not asked a second time, and neither is he who has
/// typed a code.
#[test]
fn a_question_is_asked_once() {
    for way in [Way::Compares, Way::Types, Way::TypedCode] {
        let mut device = keyboard();
        device.way = way;
        let mut world = World::on(Make::modern(), vec![device.clone()]);
        world.pair_well(&device);
        assert!(!world.has(|news| matches!(news, News::Unproven(_))), "{way:?}");
    }
}
