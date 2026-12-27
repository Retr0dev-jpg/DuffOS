//! Devices that were paired: how they come back, and who does not get in.

use super::{A_BIT_RIGHT, AN_A, World, address_of, keyboard, mouse};
use crate::address::Address;
use crate::bond::{Bond, LinkKey};
use crate::played::Device;
use crate::played::adapter::Make;
use crate::{News, Order, Trouble, Why};

/// The two devices, connected.
fn both() -> (World, Device, Device) {
    let (keyboard, mouse) = (keyboard(), mouse());
    let mut world = World::on(Make::modern(), vec![keyboard.clone(), mouse.clone()]);
    world.pair_well(&keyboard);
    world.pair_well(&mouse);
    world.news.clear();
    (world, keyboard, mouse)
}

/// A keyboard that is paired, and gone for now.
fn away() -> (World, Device, Bond) {
    let device = keyboard();
    let mut world = World::on(Make::modern(), vec![device.clone()]);
    let bond = world.pair_well(&device);
    world.adapter.lose(device.address, 0x13);
    world.run(100);
    world.news.clear();
    (world, device, bond)
}

#[test]
fn two_devices_at_once() {
    let (mut world, keyboard, mouse) = both();
    assert!(world.report(&keyboard, &AN_A));
    assert!(world.report(&mouse, &A_BIT_RIGHT));
    // One goes, the other stays.
    world.news.clear();
    world.adapter.lose(keyboard.address, 0x08);
    world.run(100);
    let address = address_of(&keyboard);
    assert_eq!(world.news, [News::Lost { address, why: Why::Lost }]);
    assert!(!world.host.is_connected(address));
    assert!(world.report(&mouse, &A_BIT_RIGHT));
}

#[test]
fn a_keyboard_comes_back_by_itself() {
    let (mut world, device, bond) = away();
    // It is not called: it sleeps, and would not answer.
    let calls = world.adapter.heard.iter().filter(|&&opcode| opcode == 0x0405).count();
    world.run(600_000);
    assert_eq!(world.adapter.heard.iter().filter(|&&opcode| opcode == 0x0405).count(), calls);
    assert!(world.adapter.call_from(device.address));
    world.wait_connected(&device);
    assert!(!world.has(|news| matches!(news, News::Paired(_) | News::Confirm { .. } | News::Type { .. })));
    assert!(world.report(&device, &AN_A));
    assert_eq!(world.adapter.devices[0].key, Some(*bond.key.bytes()));

    // It goes to sleep by closing a channel, and comes back.
    world.news.clear();
    world.adapter.far(device.address).unwrap().close();
    world.adapter.settle();
    world.run(100);
    let address = bond.address;
    assert_eq!(world.news, [News::Lost { address, why: Why::Ended }]);
    assert!(world.adapter.call_from(device.address));
    world.wait_connected(&device);
}

#[test]
fn a_device_that_calls_and_opens_nothing() {
    let (mut world, device, _) = away();
    world.adapter.devices[0].habits.opens_itself = false;
    assert!(world.adapter.call_from(device.address));
    world.wait_connected(&device);
    assert_eq!(world.adapter.far(device.address).unwrap().was_asked_for, [0x11, 0x13]);
}

/// A key is pressed on a keyboard that is asleep, while the user has it called: it calls,
/// and is let in. The call from here would have taken five seconds and led to nothing.
#[test]
fn a_keyboard_that_is_being_called_and_calls() {
    let (mut world, device, _) = away();
    let address = address_of(&device);
    world.adapter.devices[0].answers = false;
    for after in [10, 500, 4000] {
        world.news.clear();
        world.order(Order::Connect(address));
        world.run(after);
        assert!(world.adapter.call_from(device.address));
        world.run(1000);
        assert!(matches!(world.news[..], [News::Connected { .. }]), "{:?}", world.news);
        assert!(world.report(&device, &AN_A));
        world.adapter.lose(device.address, 0x13);
        world.run(100);
    }
}

/// A device that goes away is missed after two seconds and not after twenty, or a key that
/// was down on it would repeat for so long.
#[test]
fn a_device_goes_out_of_reach() {
    let (mut world, keyboard, mouse) = both();
    let is_lost = |world: &World, device: &Device| {
        let lost = News::Lost {
            address: address_of(device),
            why: Why::Lost,
        };
        world.news.contains(&lost)
    };
    world.adapter.go_out_of_reach(keyboard.address);
    world.run(1900);
    assert!(!is_lost(&world, &keyboard));
    world.run(200);
    assert!(is_lost(&world, &keyboard));
    // The device leads for a while, and the adapter has begun anew with the time then.
    world.adapter.change_places(mouse.address, true);
    world.run(100);
    world.adapter.change_places(mouse.address, false);
    world.run(100);
    world.adapter.go_out_of_reach(mouse.address);
    world.run(2100);
    assert!(is_lost(&world, &mouse));
    // One that leads from the beginning: only it could change the time.
    let mut old = Make::modern();
    old.features &= !(1 << 5);
    let mut world = World::on(old, vec![keyboard.clone()]);
    world.pair_well(&keyboard);
    world.adapter.lose(keyboard.address, 0x13);
    world.run(100);
    world.news.clear();
    assert!(world.adapter.call_from(keyboard.address));
    world.wait_connected(&keyboard);
    world.adapter.go_out_of_reach(keyboard.address);
    world.run(19_000);
    assert!(!is_lost(&world, &keyboard));
    world.run(1100);
    assert!(is_lost(&world, &keyboard));
}

#[test]
fn a_mouse_that_has_to_be_called() {
    let device = mouse();
    let mut world = World::on(Make::modern(), vec![device.clone()]);
    world.pair_well(&device);
    world.adapter.devices[0].is_there = false;
    world.adapter.lose(device.address, 0x08);
    world.news.clear();
    // Nobody hears of the calls that lead to nothing, and they become rarer.
    let heard = world.adapter.heard.len();
    world.run(3_600_000);
    assert_eq!(world.news.len(), 1, "{:?}", world.news);
    let calls = world.adapter.heard[heard..].iter().filter(|&&opcode| opcode == 0x0405).count();
    assert!((12..25).contains(&calls), "{calls}");
    world.adapter.devices[0].is_there = true;
    world.news.clear();
    let wanted = address_of(&device);
    let is_back = |news: &News| matches!(news, News::Connected { address, .. } if *address == wanted);
    world.wait_for(310_000, is_back);
    // From here on they are frequent again.
    world.adapter.lose(device.address, 0x08);
    world.wait_for(100, |news| matches!(news, News::Lost { .. }));
    world.news.clear();
    world.wait_for(4000, is_back);
}

#[test]
fn after_a_restart() {
    let (world, keyboard, mouse) = both();
    let bonds: Vec<Bond> = world.host.bonds().cloned().collect();
    let devices = world.adapter.devices.clone();
    let mut world = World::new(Make::modern(), devices);
    for bond in bonds {
        let lines = bond.to_lines();
        world.order(Order::Know(Bond::from_lines(lines.iter().map(String::as_str)).unwrap()));
    }
    world.order(Order::On);
    // The mouse is called at once, the keyboard comes when a key is pressed.
    world.wait_connected(&mouse);
    assert!(world.adapter.call_from(keyboard.address));
    world.wait_connected(&keyboard);
    assert!(!world.has(|news| matches!(news, News::Paired(_))));
    assert_eq!(world.adapter.far(mouse.address).unwrap().was_asked_for, [0x11, 0x13], "what it is was kept");
}

#[test]
fn who_is_not_known_does_not_get_in() {
    // Without a device that is known nobody can call at all.
    let mut world = World::on(Make::modern(), vec![keyboard()]);
    assert!(!world.adapter.call_from(keyboard().address));
    // With one, only that one.
    let (mut world, _, _) = away();
    let stranger = mouse();
    world.adapter.devices.push(stranger.clone());
    world.adapter.heard.clear();
    assert!(world.adapter.call_from(stranger.address));
    world.run(1000);
    assert_eq!(world.adapter.heard, [0x040A], "it is turned away at once");
    assert!(!world.adapter.is_connected(stranger.address));
    assert_eq!(world.news, []);
    // And no connection for speech from the one that is known.
    let address = keyboard().address;
    world.adapter.event_in(1, 0x04, &[&address[..], &[0x40, 0x25, 0, 0]].concat());
    world.run(100);
    assert_eq!(world.adapter.heard.last(), Some(&0x040A));
}

#[test]
fn somebody_with_the_address_of_a_keyboard() {
    for (key, why) in [(Some([9; 16]), Why::Impostor), (None, Why::ForgotUs)] {
        let (mut world, device, bond) = away();
        world.adapter.devices[0].key = key;
        for _ in 0..10 {
            assert!(world.adapter.call_from(device.address));
            world.run(1000);
            assert!(!world.adapter.is_connected(device.address));
        }
        // It is told once, the key stays, and nothing was asked or paired.
        let address = bond.address;
        assert_eq!(world.news, [News::NotUsed { address, why }]);
        assert_eq!(world.host.bonds().collect::<Vec<_>>(), [&bond]);
        world.run(60_000);
        assert!(world.adapter.call_from(device.address));
        world.run(1000);
        assert_eq!(world.news.len(), 2);
        // The real one still gets in.
        world.adapter.devices[0].key = Some(*bond.key.bytes());
        assert!(world.adapter.call_from(device.address));
        world.wait_connected(&device);
        // After it was there, the other one is worth a word again.
        world.adapter.lose(device.address, 0x13);
        world.run(100);
        world.news.clear();
        world.adapter.devices[0].key = key;
        assert!(world.adapter.call_from(device.address));
        world.run(1000);
        assert_eq!(world.news, [News::NotUsed { address, why }]);
    }
}

/// Everything that an adapter can be made to ask by a device that nobody wants to
/// pair gets a no, whether it is known, connected or neither.
#[test]
fn nobody_is_paired_who_was_not_asked_for() {
    let (mut world, device, _) = away();
    for is_connected in [false, true] {
        if is_connected {
            assert!(world.adapter.call_from(device.address));
            world.wait_connected(&device);
            world.news.clear();
        }
        for address in [device.address, mouse().address] {
            world.adapter.heard.clear();
            world.adapter.event_in(1, 0x16, &address);
            world.adapter.event_in(2, 0x31, &address);
            world.adapter.event_in(3, 0x33, &[&address[..], &[1, 0, 0, 0]].concat());
            world.adapter.event_in(4, 0x34, &address);
            world.adapter.event_in(5, 0x35, &address);
            world.adapter.event_in(6, 0x3B, &[&address[..], &[1, 0, 0, 0]].concat());
            for kind in 0..=8 {
                // A key that the two have agreed on anew has the kind 6.
                if kind != 6 {
                    world.adapter.event_in(7, 0x18, &[&address[..], &[1; 16], &[kind]].concat());
                }
            }
            // The played adapter does not expect answers to questions of its own.
            world.now += 100;
            world.adapter.set_time(world.now);
            while let Some(crate::played::Said::Event(bytes)) = world.adapter.say() {
                world.host.event(&bytes, world.now);
                while let Some(crate::Out::Command(command)) = world.host.next_out() {
                    world.adapter.heard.push(u16::from_le_bytes([command[0], command[1]]));
                    let done = [0x0E, 4, 1, command[0], command[1], 0];
                    world.host.event(&done, world.now);
                }
            }
            assert_eq!(world.adapter.heard, [0x040E, 0x0434, 0x042D, 0x042F, 0x0433]);
            assert_eq!(world.host.next_news(), None);
        }
    }
}

#[test]
fn a_key_that_was_changed() {
    let (mut world, device, bond) = away();
    let changed = [&device.address[..], &[1; 16], &[6]].concat();
    // Not while it is away.
    world.adapter.event_in(1, 0x18, &changed);
    world.run(100);
    assert_eq!(world.news, []);
    assert!(world.adapter.call_from(device.address));
    world.wait_connected(&device);
    world.news.clear();
    world.adapter.event_in(1, 0x18, &changed);
    world.run(100);
    let key = LinkKey::copy_of(&[1; 16]);
    assert_eq!(world.news, [News::Paired(Bond { key, ..bond })]);
}

#[test]
fn a_connection_that_is_not_encrypted_any_more() {
    let (mut world, device, _) = away();
    assert!(world.adapter.call_from(device.address));
    world.wait_connected(&device);
    world.news.clear();
    let [low, high] = world.adapter.handle(device.address).to_le_bytes();
    world.adapter.event_in(1, 0x08, &[0, low, high, 0]);
    // The two ends may be changing places, which takes a moment.
    world.run(9000);
    assert_eq!(world.news, []);
    world.run(1100);
    let address = address_of(&device);
    assert_eq!(world.news, [News::Lost { address, why: Why::NotEncrypted }]);
    assert!(!world.adapter.is_connected(device.address));
    // One that comes back and wants a key with one secret byte.
    world.adapter.devices[0].key_bytes = 1;
    world.news.clear();
    assert!(world.adapter.call_from(device.address));
    world.run(1000);
    assert_eq!(world.news, [News::NotUsed { address, why: Why::NotEncrypted }]);
}

#[test]
fn a_device_is_forgotten() {
    // The keyboard can be told, the mouse only goes.
    let (mut world, keyboard, mouse) = both();
    for (index, device) in [&keyboard, &mouse].into_iter().enumerate() {
        world.news.clear();
        let address = address_of(device);
        world.order(Order::Forget(address));
        assert_eq!(world.news, [News::Lost { address, why: Why::ByUser }]);
        world.run(100);
        assert!(!world.adapter.is_connected(device.address));
        assert_eq!(world.adapter.devices[index].key.is_none(), index == 0);
    }
    assert_eq!((world.host.bonds().count(), world.adapter.scan_enable), (0, 0), "nobody may call any more");
    // It can be paired again, and be forgotten while it is away.
    world.pair_well(&keyboard);
    world.adapter.lose(keyboard.address, 0x13);
    world.run(100);
    world.order(Order::Forget(address_of(&keyboard)));
    assert_eq!(world.host.bonds().count(), 0);
}

#[test]
fn a_device_that_was_told_to_go_and_stays() {
    let (mut world, keyboard, _) = both();
    // It does not hear that it is forgotten.
    let frames = crate::played::Fault::FallsSilent { after: 0 };
    world.adapter.devices[0].fault = Some(frames);
    world.order(Order::Forget(address_of(&keyboard)));
    // It gets time to end it itself.
    world.run(1900);
    assert!(world.adapter.is_connected(keyboard.address));
    world.run(200);
    assert!(!world.adapter.is_connected(keyboard.address));
}

#[test]
fn a_device_ends_it_for_good() {
    let (mut world, keyboard, _) = both();
    let address = address_of(&keyboard);
    assert!(world.adapter.far(keyboard.address).unwrap().send(0x11, &[0x15]));
    world.adapter.settle();
    world.run(100);
    assert_eq!(world.news, [News::Lost { address, why: Why::Ended }, News::Forgotten(address)]);
    // It is this end that closes the channels, and the device that looks whether it does
    // so in the right order.
    assert!(world.adapter.far(keyboard.address).unwrap().is_done());
    world.run(300);
    assert!(!world.adapter.is_connected(keyboard.address));
    assert_eq!(world.host.bonds().count(), 1);
}

#[test]
fn as_many_as_the_radio_has_room_for() {
    let devices: Vec<Device> = (0..9)
        .map(|index| {
            let mut device = keyboard();
            device.address[1] = index;
            device
        })
        .collect();
    let mut world = World::on(Make::modern(), devices.clone());
    for device in &devices {
        let bond = Bond {
            address: address_of(device),
            ..away().2
        };
        world.order(Order::Know(bond.clone()));
        world.adapter.devices.iter_mut().for_each(|device| device.key = Some(*bond.key.bytes()));
    }
    world.run(100);
    for (index, device) in devices.iter().enumerate() {
        assert!(world.adapter.call_from(device.address));
        world.run(1000);
        assert_eq!(world.host.is_connected(address_of(device)), index < 7);
    }
    assert!(devices[..7].iter().all(|device| world.report(device, &AN_A)));
    world.news.clear();
    let address = address_of(&mouse());
    world.order(Order::Pair { address, chance: 0 });
    assert_eq!(world.news, [News::NotPaired { address, why: Why::TooMany }]);
}

#[test]
fn an_adapter_that_fails_with_devices_on_it() {
    let (mut world, keyboard, mouse) = both();
    world.adapter.event_in(1, 0x10, &[7]);
    world.wait_for(2000, |news| matches!(news, News::Ready(_)));
    let adapter_off = |news: &News| match news {
        News::Lost { address, why: Why::AdapterOff } => Some(*address),
        _ => None,
    };
    let lost: Vec<Address> = world.news.iter().filter_map(adapter_off).collect();
    assert_eq!(lost, [address_of(&keyboard), address_of(&mouse)]);
    world.news.clear();
    world.wait_connected(&mouse);
    assert!(world.adapter.call_from(keyboard.address));
    world.wait_connected(&keyboard);
    // Off: they are let go in order.
    world.news.clear();
    world.order(Order::Off);
    assert_eq!(world.news.len(), 2);
    world.wait_for(1000, |news| *news == News::Stopped);
    assert!(world.adapter.heard.ends_with(&[0x0406, 0x0406, 0x0C03]));
    assert!(!world.has(|news| matches!(news, News::Failed(Trouble::NoAnswer))));
}

#[test]
fn a_device_that_asks_and_does_not_listen() {
    let (mut world, keyboard, mouse) = both();
    let handle = world.adapter.handle(keyboard.address);
    // Two hundred questions in one frame, over and over.
    let echoes: Vec<u8> = (0..160).flat_map(|index| [0x08, index as u8 + 1, 0, 0]).collect();
    let packets: Vec<Vec<u8>> = crate::acl::packets(handle, 1, &echoes, 1000).collect();
    for packet in &packets {
        world.host.data(packet, world.now);
    }
    world.adapter.devices[0].fault = Some(crate::played::Fault::FallsSilent { after: 0 });
    world.run(100);
    let address = address_of(&keyboard);
    assert!(world.news.contains(&News::Lost { address, why: Why::NotUsable }));
    assert!(world.report(&mouse, &A_BIT_RIGHT));
}

#[test]
fn a_search_goes_on_beside_devices() {
    let (mut world, keyboard, mouse) = both();
    world.order(Order::Scan);
    for _ in 0..30 {
        world.run(1000);
        assert!(world.report(&keyboard, &AN_A) && world.report(&mouse, &A_BIT_RIGHT));
    }
    // The mouse is gone and called between two searches.
    world.news.clear();
    world.adapter.lose(mouse.address, 0x08);
    world.wait_for(1000, |news| matches!(news, News::Lost { .. }));
    let wanted = address_of(&mouse);
    world.wait_for(20_000, |news| matches!(news, News::Connected { address, .. } if *address == wanted));
}

/// Mice that were paired and have to be called, of which only the last is there.
fn mice(count: u8) -> (World, Vec<Device>) {
    let (world, _, mouse) = both();
    let bond = world.host.bonds().find(|bond| bond.address == address_of(&mouse)).unwrap().clone();
    let mice: Vec<Device> = (0..count)
        .map(|index| {
            let mut mouse = mouse.clone();
            (mouse.address[1], mouse.key, mouse.is_there) = (index, Some(*bond.key.bytes()), index == count - 1);
            mouse
        })
        .collect();
    let mut world = World::new(Make::modern(), mice.clone());
    for mouse in &mice {
        world.order(Order::Know(Bond {
            address: address_of(mouse),
            ..bond.clone()
        }));
    }
    (world, mice)
}

#[test]
fn the_one_that_waits_longest_is_called_first() {
    let (mut world, mice) = mice(5);
    world.order(Order::On);
    // An adapter calls for five seconds until it gives up.
    world.run(4 * 5500 + 1500);
    assert!(world.host.is_connected(address_of(&mice[4])), "{:?}", world.news);
}

#[test]
fn a_search_does_not_wait_for_those_that_are_away() {
    let (mut world, _) = mice(6);
    world.adapter.devices[5].is_there = false;
    world.adapter.devices.push(keyboard());
    world.order(Order::On);
    world.run(100);
    world.order(Order::Scan);
    world.run(7500);
    assert!(world.neighbour("K480").is_some());
    // And they are still called in between.
    let calls = |world: &World| world.adapter.heard.iter().filter(|&&opcode| opcode == 0x0405).count();
    let before = calls(&world);
    world.run(60_000);
    assert!(calls(&world) >= before + 4);
}

/// Somebody chooses a device while the search goes on, asks for a name, or a mouse
/// that is away is being called. The radio does one thing at a time, and afterwards
/// the search goes on.
#[test]
fn a_device_is_chosen_while_the_radio_is_busy() {
    for wait in (100..13_000).step_by(700) {
        let (mut world, _) = mice(1);
        world.adapter.devices[0].is_there = false;
        let mut slow = keyboard();
        (slow.address, slow.tells_name) = ([9; 6], false);
        world.adapter.devices.extend([keyboard(), slow]);
        world.order(Order::On);
        world.run(100);
        world.order(Order::Scan);
        world.run(wait);
        let (address, before) = (address_of(&keyboard()), world.adapter.heard.len());
        world.order(Order::Pair { address, chance: 0 });
        let News::Type { digits, .. } = world.wait_for(5000, |news| matches!(news, News::Type { .. })) else { unreachable!() };
        world.adapter.type_on(keyboard().address, &digits);
        world.wait_connected(&keyboard());
        world.run(15_000);
        assert!(world.adapter.heard[before..].contains(&0x0401), "{wait}");
    }
}

#[test]
fn everything_is_called_anew_after_a_pause() {
    let (mut world, mice) = mice(1);
    world.adapter.devices[0].is_there = false;
    world.order(Order::On);
    world.run(3_600_000);
    world.adapter.devices[0].is_there = true;
    world.order(Order::Off);
    world.run(100);
    world.order(Order::On);
    world.run(2000);
    assert!(world.host.is_connected(address_of(&mice[0])), "not in five minutes");
}

/// The user lets a mouse go, and it stays away until he wants it again. Everything
/// else about it is kept.
#[test]
fn a_device_that_is_not_wanted_for_now() {
    let (mut world, _, mouse) = both();
    let address = address_of(&mouse);
    world.order(Order::Disconnect(address));
    world.run(100);
    assert_eq!(world.news, [News::Lost { address, why: Why::ByUser }]);
    assert!(!world.adapter.is_connected(mouse.address));
    world.run(3_600_000);
    assert!(!world.host.is_connected(address), "nobody calls it");
    assert_eq!(world.host.bonds().count(), 2);
    world.order(Order::Connect(address));
    world.wait_connected(&mouse);
    // From here on it is called again when it is gone.
    world.adapter.lose(mouse.address, 0x08);
    world.run(100);
    world.news.clear();
    world.wait_connected(&mouse);
    // One that calls itself is let in all the same.
    world.order(Order::Disconnect(address));
    world.run(1000);
    world.news.clear();
    assert!(world.adapter.call_from(mouse.address));
    world.wait_connected(&mouse);
}

/// The user wants a device now: also one that comes by itself as a rule, in the
/// middle of a search, and before all others. If it does not come he hears of it,
/// each time.
#[test]
fn a_device_that_is_wanted_now() {
    let (mut world, device, bond) = away();
    let address = bond.address;
    world.order(Order::Scan);
    world.run(1000);
    world.order(Order::Connect(address));
    world.wait_connected(&device);
    world.order(Order::Connect(address));
    world.adapter.lose(device.address, 0x08);
    world.adapter.devices[0].is_there = false;
    world.run(100);
    world.news.clear();
    for _ in 0..2 {
        world.order(Order::Connect(address));
        let not_used = world.wait_for(10_000, |news| matches!(news, News::NotUsed { .. }));
        assert_eq!(not_used, News::NotUsed { address, why: Why::NoAnswer });
        world.run(100);
        world.news.clear();
    }
    world.run(60_000);
    assert!(!world.has(|news| matches!(news, News::NotUsed { .. })), "it was wanted once");

    let (mut world, mut all) = mice(6);
    all[5].is_there = true;
    world.order(Order::On);
    world.wait_for(1000, |news| matches!(news, News::Ready(_)));
    world.order(Order::Connect(address_of(&all[5])));
    // The one that is being called has its time.
    world.run(6500);
    assert!(world.host.is_connected(address_of(&all[5])), "{:?}", world.news);

    // Nobody can be called without an adapter, and nobody that is not known.
    let mut world = World::new(Make::modern(), vec![device.clone()]);
    world.order(Order::Connect(address));
    world.order(Order::Know(bond));
    world.order(Order::Connect(address));
    assert_eq!(world.news, [News::NotUsed { address, why: Why::AdapterOff }]);
}

/// Some of what the adapter has said is gone, so that nobody knows what holds any
/// more. Nothing of what was there is used from then on.
#[test]
fn something_was_missed() {
    let (mut world, keyboard, mouse) = both();
    world.host.missed(world.now);
    world.settle();
    assert!(!world.host.is_connected(address_of(&keyboard)) && !world.host.is_connected(address_of(&mouse)));
    world.wait_for(1000, |news| matches!(news, News::Ready(_)));
    world.wait_connected(&mouse);
    assert!(world.report(&mouse, &A_BIT_RIGHT));
    for _ in 0..3 {
        world.host.missed(world.now);
        world.settle();
    }
    assert!(world.has(|news| *news == News::Failed(Trouble::Missed)), "not for ever");
}
