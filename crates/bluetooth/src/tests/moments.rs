//! What an adapter says at the wrong moment, word by word. The played adapter
//! answers everything at once, so that some moments do not come up with it.

use super::{CHANCE, World, address_of, keyboard, mouse};
use crate::address::Address;
use crate::played::Device;
use crate::played::adapter::Make;
use crate::{Bond, Host, MAX_NEIGHBOURS, News, Order, Out, Why};

/// The computer with an adapter that is on and says only what is written here.
struct ByHand {
    host: Host,
    now: u64,
    /// The data that the adapter was given.
    data: Vec<Vec<u8>>,
}

const INQUIRY: u16 = 0x0401;
const DISCONNECT: u16 = 0x0406;
const RESET: u16 = 0x0C03;
/// How devices that speak Low Energy are listened to, and that they are.
const HOW_TO_LISTEN: u16 = 0x200B;
const LISTEN: u16 = 0x200C;
const KEY_SIZE: u16 = 0x1408;
/// After how long a device is lost.
const LOST_AFTER: u16 = 0x0C37;

impl ByHand {
    fn new(known: &[Bond]) -> Self {
        let mut world = World::on(Make::modern(), Vec::new());
        for bond in known {
            world.host.order(Order::Know(bond.clone()), world.now);
        }
        Self {
            host: world.host,
            now: world.now,
            data: Vec::new(),
        }
    }

    fn event(&mut self, code: u8, parameters: &[&[u8]]) {
        let parameters = parameters.concat();
        let event = [&[code, parameters.len() as u8], &parameters[..]].concat();
        self.host.event(&event, self.now);
    }

    /// Takes the next command, and does not answer it yet.
    fn next_command(&mut self) -> Option<Vec<u8>> {
        while let Some(out) = self.host.next_out() {
            match out {
                Out::Command(bytes) => return Some(bytes),
                Out::Data(bytes) => self.data.push(bytes),
            }
        }
        None
    }

    fn answer(&mut self, command: &[u8], status: u8) {
        let opcode = u16::from_le_bytes([command[0], command[1]]);
        if matches!(opcode, INQUIRY | 0x0405 | DISCONNECT | 0x0409 | 0x040A | 0x0411 | 0x0413 | 0x0419) {
            self.event(0x0F, &[&[status, 1], &command[..2]]);
        } else if opcode == KEY_SIZE {
            self.event(0x0E, &[&[1], &command[..2], &[status], &command[3..5], &[16]]);
        } else {
            self.event(0x0E, &[&[1], &command[..2], &[status]]);
        }
    }

    /// Everything the adapter is told, and all of it is done. Returns the numbers
    /// of the commands.
    fn told(&mut self) -> Vec<u16> {
        let mut told = Vec::new();
        while let Some(command) = self.next_command() {
            told.push(u16::from_le_bytes([command[0], command[1]]));
            self.answer(&command, 0);
        }
        told
    }

    /// The next command, which is done. Those behind it are not taken yet.
    fn told_first(&mut self) -> u16 {
        let command = self.next_command().unwrap();
        self.answer(&command, 0);
        u16::from_le_bytes([command[0], command[1]])
    }

    /// Lets time pass, a tenth of a second after the other.
    fn run(&mut self, ms: u64) {
        for _ in 0..ms / 100 {
            self.now += 100;
            self.host.tick(self.now);
        }
    }

    fn news(&mut self) -> Vec<News> {
        core::iter::from_fn(|| self.host.next_news()).collect()
    }

    fn connected(&mut self, device: &Device, handle: u8) {
        self.event(0x03, &[&[0, handle, 0], &device.address, &[1, 0]]);
    }

    /// The user wants a device, and it is there.
    fn pairing(&mut self, device: &Device, handle: u8) {
        let address = address_of(device);
        self.host.order(Order::Pair { address, chance: CHANCE }, self.now);
        assert_eq!(self.told(), [0x0405]);
        self.connected(device, handle);
        assert_eq!(self.told(), [0x0411]);
    }

    /// A device that is known calls and shows that it has the key, up to where the
    /// connection is encrypted and as good as it has to be.
    fn let_in(&mut self, device: &Device, handle: u8) {
        self.event(0x04, &[&device.address, &[0x40, 0x25, 0, 1]]);
        assert_eq!(self.told(), [0x0409]);
        self.connected(device, handle);
        assert_eq!(self.told(), [0x0411]);
        self.event(0x06, &[&[0, handle, 0]]);
        assert_eq!(self.told(), [0x0413]);
        self.event(0x08, &[&[0, handle, 0, 1]]);
        assert_eq!(self.told(), [KEY_SIZE]);
    }

    /// A device says something on a channel.
    fn hears(&mut self, handle: u8, channel: u16, content: &[u8]) {
        let packets: Vec<u8> = crate::acl::packets(handle.into(), channel, content, 1021).flatten().collect();
        self.host.data(&packets, self.now);
    }

    fn signal(&mut self, handle: u8, signal: &[u8]) {
        self.hears(handle, 1, signal);
        assert_eq!(self.told(), []);
    }

    /// The device asks for its two channels, 0x40 and 0x41 here, and is used.
    fn open_channels(&mut self, handle: u8) {
        self.open_channels_and_tell(handle, &[LOST_AFTER]);
    }

    /// The same, and the adapter is told this then.
    fn open_channels_and_tell(&mut self, handle: u8, told: &[u16]) {
        for (service, here) in [(0x11, 0x40), (0x13, 0x41)] {
            self.data.clear();
            self.signal(handle, &[0x02, 1, 4, 0, service, 0, here + 0x30, 0]);
            let question = self.data.last().unwrap()[9];
            self.signal(handle, &[0x05, question, 6, 0, here, 0, 0, 0, 0, 0]);
            self.hears(handle, 1, &[0x04, 2, 4, 0, here, 0, 0, 0]);
        }
        assert_eq!(self.told(), told);
        self.event(0x13, &[&[1, handle, 0, 10, 0]]);
        self.data.clear();
    }
}

/// What is kept of the keyboard and the mouse.
fn bonds() -> [Bond; 2] {
    let mut world = World::on(Make::modern(), vec![keyboard(), mouse()]);
    [world.pair_well(&keyboard()), world.pair_well(&mouse())]
}

fn is_connected(news: &[News], wanted: Address) -> bool {
    news.iter().any(|news| matches!(news, News::Connected { address, .. } if *address == wanted))
}

/// Questions about the keys of the device that the user has chosen, before there
/// is a connection to it, and after the key was made. Only a code can be wanted so
/// early.
#[test]
fn keys_are_exchanged_only_while_it_is_time() {
    let device = mouse();
    let address = address_of(&device);
    let mut world = ByHand::new(&[]);
    world.host.order(Order::Pair { address, chance: CHANCE }, world.now);
    assert_eq!(world.told(), [0x0405]);
    let ask_too_early_or_too_late = |world: &mut ByHand, code: u16, key: u16| {
        world.event(0x16, &[&device.address]);
        world.event(0x31, &[&device.address]);
        world.event(0x3B, &[&device.address, &[1, 0, 0, 0]]);
        world.event(0x18, &[&device.address, &[9; 16], &[4]]);
        world.event(0x17, &[&device.address]);
        assert_eq!(world.told(), [code, 0x0434, key]);
        assert_eq!(world.news(), []);
    };
    ask_too_early_or_too_late(&mut world, 0x040D, 0x040C);
    world.connected(&device, 5);
    world.event(0x18, &[&device.address, &[7; 16], &[4]]);
    world.event(0x06, &[&[0, 5, 0]]);
    world.event(0x08, &[&[0, 5, 0, 1]]);
    assert_eq!(world.told(), [0x0411, 0x0413, KEY_SIZE, 0x0419]);
    ask_too_early_or_too_late(&mut world, 0x040E, 0x040B);
}

/// The key of a device is told to an adapter that has a connection to it, and
/// otherwise to none.
#[test]
fn a_key_is_told_only_for_a_connection() {
    let bonds = bonds();
    let mut world = ByHand::new(&bonds[..1]);
    assert_eq!(world.told(), [0x0C1A]);
    for device in [keyboard(), mouse()] {
        world.event(0x17, &[&device.address]);
        assert_eq!(world.told(), [0x040C]);
    }
    world.event(0x04, &[&keyboard().address, &[0x40, 0x25, 0, 1]]);
    world.event(0x17, &[&keyboard().address]);
    assert_eq!(world.told(), [0x0409, 0x040B]);
}

#[test]
fn a_number_is_asked_twice() {
    let device = keyboard();
    let address = address_of(&device);
    let mut world = ByHand::new(&[]);
    world.pairing(&device, 5);
    world.event(0x33, &[&device.address, &[1, 0, 0, 0]]);
    assert_eq!(world.news(), [News::Confirm { address, number: 1 }]);
    world.event(0x33, &[&device.address, &[2, 0, 0, 0]]);
    assert_eq!(world.told(), [0x042D, DISCONNECT]);
    assert_eq!(world.news(), [News::NotPaired { address, why: Why::WrongCode }]);
    // The user says yes to the first one, which is too late.
    world.host.order(Order::Confirm(address), world.now);
    assert_eq!(world.told(), []);
}

/// The adapter has a key from before, of which nobody here knows.
#[test]
fn a_device_shows_a_key_that_was_not_made_now() {
    let device = mouse();
    let address = address_of(&device);
    let mut world = ByHand::new(&[]);
    world.pairing(&device, 5);
    world.event(0x06, &[&[0, 5, 0]]);
    assert_eq!(world.told(), [DISCONNECT]);
    assert_eq!(world.news(), [News::NotPaired { address, why: Why::WrongCode }]);
}

/// The user changes his mind while the adapter looks how long the key is.
#[test]
fn an_answer_about_a_key_that_comes_too_late() {
    let device = mouse();
    let address = address_of(&device);
    let mut world = ByHand::new(&[]);
    world.pairing(&device, 5);
    world.event(0x18, &[&device.address, &[7; 16], &[4]]);
    world.event(0x06, &[&[0, 5, 0]]);
    world.event(0x08, &[&[0, 5, 0, 1]]);
    let encrypt = world.next_command().unwrap();
    world.answer(&encrypt, 0);
    let key_size = world.next_command().unwrap();
    assert_eq!(key_size[..2], KEY_SIZE.to_le_bytes());
    world.host.order(Order::Refuse(address), world.now);
    world.answer(&key_size, 0);
    assert_eq!(world.told(), [DISCONNECT]);
    assert_eq!(world.news(), [News::NotPaired { address, why: Why::ByUser }]);
    world.event(0x05, &[&[0, 5, 0, 0x16]]);
    assert!(world.data.is_empty() && world.news().is_empty());
}

/// It was encrypted before the device had shown its key, and then not any more.
#[test]
fn encryption_that_comes_and_goes() {
    let bonds = bonds();
    let device = keyboard();
    let mut world = ByHand::new(&bonds[..1]);
    world.event(0x04, &[&device.address, &[0x40, 0x25, 0, 1]]);
    world.connected(&device, 5);
    world.told();
    for is_on in [1, 0] {
        world.event(0x08, &[&[0, 5, 0, is_on]]);
    }
    assert_eq!(world.told(), []);
    world.event(0x06, &[&[0, 5, 0]]);
    assert_eq!(world.told(), [0x0413], "it has to be encrypted now");
}

/// A connection that nobody wanted is ended. While that is on its way it goes by
/// itself, and its number is given to one that was wanted.
#[test]
fn a_number_that_was_ended_for_another_connection() {
    let bonds = bonds();
    let (device, stranger) = (keyboard(), mouse());
    let mut world = ByHand::new(&bonds[..1]);
    world.told();
    world.connected(&stranger, 5);
    let end = world.next_command().unwrap();
    assert_eq!(end, [0x06, 0x04, 3, 5, 0, 0x13]);
    world.event(0x05, &[&[0, 5, 0, 0x13]]);
    world.event(0x04, &[&device.address, &[0x40, 0x25, 0, 1]]);
    world.connected(&device, 5);
    world.answer(&end, 0x02);
    assert_eq!(world.told(), [0x0409, 0x0411]);
    world.event(0x06, &[&[0, 5, 0]]);
    assert_eq!(world.told(), [0x0413], "it goes on");
}

/// That a connection has ended was not said, and its number is given to another.
#[test]
fn a_number_that_is_there_twice() {
    let bonds = bonds();
    let mut world = ByHand::new(&bonds[..1]);
    world.told();
    world.let_in(&keyboard(), 5);
    world.open_channels(5);
    let (first, second) = (bonds[0].address, bonds[1].address);
    assert!(is_connected(&world.news(), first));
    // The mouse is called as soon as it is known.
    world.host.order(Order::Know(bonds[1].clone()), world.now);
    assert_eq!(world.told(), [0x0405]);
    world.connected(&mouse(), 5);
    assert_eq!(world.told(), [0x0411]);
    let why = Why::Lost;
    assert_eq!(world.news(), [News::Lost { address: first, why }]);
    world.event(0x06, &[&[0, 5, 0]]);
    world.event(0x08, &[&[0, 5, 0, 1]]);
    assert_eq!(world.told(), [0x0413, KEY_SIZE]);
    assert!(!world.host.is_connected(first) && !world.host.is_connected(second));
    assert_eq!(world.data.last().unwrap()[8], 0x02, "it is asked for a channel");
}

/// What an adapter had for a device that is gone it does not count as sent.
#[test]
fn room_that_comes_back_with_the_end_of_a_connection() {
    let bonds = bonds();
    let address = bonds[0].address;
    let mut world = ByHand::new(&bonds[..1]);
    world.told();
    for round in 0..30 {
        world.let_in(&keyboard(), 5);
        world.open_channels(5);
        world.host.order(Order::Send { address, report: vec![1, 2] }, world.now);
        assert_eq!(world.told(), []);
        assert_eq!(world.data.len(), 1, "{round}");
        world.event(0x05, &[&[0, 5, 0, 0x13]]);
    }
}

/// Data for a connection that is not there yet is kept, but not all of it.
#[test]
fn a_lot_that_comes_too_early() {
    let bonds = bonds();
    let mut world = ByHand::new(&bonds[..1]);
    world.told();
    world.event(0x04, &[&keyboard().address, &[0x40, 0x25, 0, 1]]);
    for question in 1..50 {
        // The device asks whether anybody is there.
        world.hears(5, 1, &[0x08, question, 0, 0]);
    }
    world.connected(&keyboard(), 5);
    world.told();
    assert_eq!(world.data.len(), 8);
    assert_eq!(world.data[7][9], 8, "in their order");
}

/// A device that can be found, by the last byte of its address.
fn found(world: &mut ByHand, last: u8, strength: i8) {
    let device = Device::new(last, 0x00_2580, "");
    world.event(0x22, &[&[1], &device.address, &[1, 0, 0x80, 0x25, 0, 0, 0, strength as u8]]);
}

/// Takes the next command, which must ask for a name, and says which one: the last
/// byte of the address.
fn name_asked(world: &mut ByHand) -> Option<u8> {
    let command = world.next_command()?;
    assert_eq!(command[..2], [0x19, 0x04]);
    world.answer(&command, 0);
    Some(command[3])
}

#[test]
fn a_search_word_by_word() {
    let mut world = ByHand::new(&[]);
    found(&mut world, 9, -50);
    assert_eq!(world.news(), [], "nobody looks");
    world.host.order(Order::Scan, world.now);
    assert_eq!(world.told(), [INQUIRY]);
    for (last, strength) in [(1, -70), (2, -30), (3, -90), (4, -50), (5, -60)] {
        found(&mut world, last, strength);
    }
    assert_eq!(world.news().len(), 5);
    world.event(0x01, &[&[0]]);
    world.run(300);
    // Then come those that do not answer to an inquiry, for a while.
    assert_eq!(world.told(), [HOW_TO_LISTEN, LISTEN]);
    world.run(1400);
    assert_eq!(world.told(), []);
    world.run(100);
    assert_eq!(world.told_first(), LISTEN);
    // The nearest first, and one after the other. The name of another one is
    // welcome, but is not what was asked for.
    for (last, other) in [(2, 3), (4, 3), (5, 3), (1, 3)] {
        assert_eq!(name_asked(&mut world), Some(last));
        world.event(0x07, &[&[4], &Device::new(other, 0, "").address]);
        assert_eq!(name_asked(&mut world), None);
        world.event(0x07, &[&[0], &Device::new(last, 0, "").address, b"Name\0"]);
    }
    assert_eq!(world.told(), [INQUIRY], "the fifth has to wait");
    // The adapter does not say that it is over.
    world.run(15_000);
    assert_eq!(world.told(), []);
    world.run(1000);
    assert_eq!(world.told(), [0x0402, HOW_TO_LISTEN, LISTEN]);
    world.run(1500);
    assert_eq!(world.told(), [LISTEN, 0x0419]);
    // And the user has seen enough.
    world.host.order(Order::Stop, world.now);
    assert_eq!(world.told(), [0x041A]);
    world.news();
    found(&mut world, 9, -50);
    assert_eq!(world.news(), []);
}

/// There are as many as can be shown. Another one takes the place of the weakest,
/// if it is stronger.
#[test]
fn a_place_for_the_nearest() {
    let mut world = ByHand::new(&[]);
    world.host.order(Order::Scan, world.now);
    for last in 0..MAX_NEIGHBOURS as u8 {
        found(&mut world, last, if last == 7 { -90 } else { -60 });
    }
    let has = |world: &ByHand, last: u8| world.host.neighbours().any(|one| one.address.to_bytes()[0] == last);
    found(&mut world, 200, -95);
    assert!(!has(&world, 200) && has(&world, 7));
    found(&mut world, 201, -80);
    assert!(has(&world, 201) && !has(&world, 7));
    assert_eq!(world.host.neighbours().count(), MAX_NEIGHBOURS);
}

/// Which words of an adapter are the answer to a command, and when the next
/// command may come.
#[test]
fn one_command_after_the_other() {
    let mut world = ByHand {
        host: Host::new("DuffOS"),
        now: 0,
        data: Vec::new(),
    };
    world.host.order(Order::On, 0);
    assert_eq!(world.next_command().unwrap(), [0x03, 0x0C, 0]);
    // Somebody calls while the adapter is started; it does not matter any more.
    // Another command was done, and this one is only begun.
    world.event(0x04, &[&keyboard().address, &[0x40, 0x25, 0, 1]]);
    world.event(0x0E, &[&[1, 0x01, 0x10, 0]]);
    world.event(0x0F, &[&[0, 1, 0x03, 0x0C]]);
    assert_eq!(world.next_command(), None);
    // It is done, but there is no room for another one yet.
    world.event(0x0E, &[&[0, 0x03, 0x0C, 0]]);
    assert_eq!(world.next_command(), None);
    world.event(0x0E, &[&[1, 0, 0]]);
    assert_eq!(world.next_command().unwrap(), [0x01, 0x10, 0]);
}

/// Questions come and come, and the adapter takes no answers.
#[test]
fn an_adapter_that_asks_and_does_not_listen() {
    let mut world = ByHand::new(&[]);
    for _ in 0..100 {
        world.event(0x17, &[&mouse().address]);
    }
    let first = world.next_command().unwrap();
    assert_eq!(first[..2], [0x0C, 0x04]);
    assert_eq!(world.next_command().unwrap(), [0x03, 0x0C, 0], "it is started again");
}

/// How long the key of another connection is does not matter for this one.
#[test]
fn an_answer_about_another_key() {
    let bonds = bonds();
    let device = keyboard();
    let mut world = ByHand::new(&bonds[..1]);
    world.told();
    world.event(0x04, &[&device.address, &[0x40, 0x25, 0, 1]]);
    world.connected(&device, 5);
    world.event(0x06, &[&[0, 5, 0]]);
    world.event(0x08, &[&[0, 5, 0, 1]]);
    assert_eq!(world.next_command().unwrap()[..2], [0x09, 0x04]);
    world.event(0x0F, &[&[0, 1, 0x09, 0x04]]);
    for opcode in [0x0411_u16, 0x0413] {
        let command = world.next_command().unwrap();
        assert_eq!(command[..2], opcode.to_le_bytes());
        world.answer(&command, 0);
    }
    assert_eq!(world.next_command().unwrap(), [0x08, 0x14, 2, 5, 0]);
    world.event(0x0E, &[&[1, 0x08, 0x14, 0, 6, 0, 16]]);
    assert_eq!(world.told(), [DISCONNECT]);
    let (address, why) = (bonds[0].address, Why::NotEncrypted);
    assert_eq!(world.news(), [News::NotUsed { address, why }]);
}

/// Bluetooth is switched off while a device is connected. That waits for the end of
/// the connection, but not for ever.
#[test]
fn off_with_a_device() {
    let bonds = bonds();
    for says_so in [true, false] {
        let mut world = ByHand::new(&bonds[..1]);
        world.told();
        world.let_in(&keyboard(), 5);
        world.open_channels(5);
        world.news();
        world.host.order(Order::Off, world.now);
        assert_eq!(world.told(), [DISCONNECT]);
        world.run(1000);
        assert_eq!(world.told(), []);
        if says_so {
            world.event(0x05, &[&[0, 5, 0, 0x16]]);
        } else {
            world.run(900);
            // The beginning of something, whose end does not come any more.
            world.host.event(&[0x0E, 9, 1], world.now);
            world.run(100);
        }
        assert_eq!(world.told(), [RESET]);
        let (address, why) = (bonds[0].address, Why::AdapterOff);
        assert_eq!(world.news(), [News::Lost { address, why }, News::Stopped]);
    }
}

/// Both ends begin to encrypt at the same moment, as a keyboard likes to do that
/// has called: the wish from here is refused, and it is encrypted all the same.
#[test]
fn encryption_that_both_ends_begin() {
    let bonds = bonds();
    let device = keyboard();
    let address = bonds[0].address;
    let proven = |world: &mut ByHand| {
        world.told();
        world.event(0x04, &[&device.address, &[0x40, 0x25, 0, 1]]);
        world.connected(&device, 5);
        world.event(0x06, &[&[0, 5, 0]]);
        for opcode in [0x0409_u16, 0x0411] {
            let command = world.next_command().unwrap();
            assert_eq!(command[..2], opcode.to_le_bytes());
            world.answer(&command, 0);
        }
        let encrypt = world.next_command().unwrap();
        assert_eq!(encrypt[..2], [0x13, 0x04]);
        encrypt
    };
    // The device was faster, and the adapter does not take the command any more.
    let mut world = ByHand::new(&bonds[..1]);
    let encrypt = proven(&mut world);
    world.event(0x08, &[&[0, 5, 0, 1]]);
    world.answer(&encrypt, 0x0C);
    assert_eq!(world.told(), [KEY_SIZE]);
    // It has taken the command, and the two have met on the way.
    let mut world = ByHand::new(&bonds[..1]);
    let encrypt = proven(&mut world);
    world.answer(&encrypt, 0);
    world.event(0x08, &[&[0x23, 5, 0, 0]]);
    world.event(0x08, &[&[0, 5, 0, 1]]);
    assert_eq!(world.told(), [KEY_SIZE]);
    world.run(1000);
    assert_eq!(world.told(), []);
    world.open_channels(5);
    assert!(is_connected(&world.news(), address));
    // A wish that was refused changes nothing later on either.
    world.event(0x08, &[&[0x2A, 5, 0, 0]]);
    assert_eq!((world.told(), world.news()), (vec![], vec![]));
    // The device gives way, too: it is tried again, but not for ever.
    let mut world = ByHand::new(&bonds[..1]);
    let encrypt = proven(&mut world);
    world.answer(&encrypt, 0);
    for _ in 0..5 {
        world.event(0x08, &[&[0x23, 5, 0, 0]]);
        assert_eq!(world.told(), []);
        world.run(200);
        assert_eq!(world.told(), [0x0413]);
    }
    world.event(0x08, &[&[0x23, 5, 0, 0]]);
    assert_eq!(world.told(), [DISCONNECT]);
    assert_eq!(world.news(), [News::NotUsed { address, why: Why::NotEncrypted }]);
    // Any other error is the end of it.
    let mut world = ByHand::new(&bonds[..1]);
    let encrypt = proven(&mut world);
    world.answer(&encrypt, 0);
    world.event(0x08, &[&[0x25, 5, 0, 0]]);
    assert_eq!(world.told(), [DISCONNECT]);
    assert_eq!(world.news(), [News::NotUsed { address, why: Why::NotEncrypted }]);
}

/// What was paired before is handed over while the same device is being paired.
#[test]
fn a_device_that_is_known_twice() {
    let bonds = bonds();
    let device = mouse();
    let mut world = World::on(Make::modern(), vec![device.clone()]);
    world.pair(&device);
    world.order(Order::Know(bonds[1].clone()));
    world.wait_connected(&device);
    assert_eq!(world.host.bonds().count(), 1);
    assert_eq!(Some(*world.host.bonds().next().unwrap().key.bytes()), world.adapter.devices[0].key, "the newer key counts");
}

/// The device has shown its key on a connection that it has encrypted already.
#[test]
fn encryption_that_was_there_before() {
    let bonds = bonds();
    let mut world = ByHand::new(&bonds[..1]);
    world.told();
    world.event(0x04, &[&keyboard().address, &[0x40, 0x25, 0, 1]]);
    world.connected(&keyboard(), 5);
    world.event(0x08, &[&[0, 5, 0, 1]]);
    assert_eq!(world.told(), [0x0409, 0x0411]);
    world.event(0x06, &[&[0, 5, 0]]);
    assert_eq!(world.told(), [KEY_SIZE], "nothing has to be encrypted any more");
}

/// The mouse calls while it is being called to be paired. It gets a no, for nobody has
/// paired it yet, and the adapter says of its call that nothing came of it, in the words it
/// also has for the call from here.
#[test]
fn two_calls_at_once() {
    let bonds = bonds();
    let device = mouse();
    let address = address_of(&device);
    let mut world = ByHand::new(&[]);
    world.host.order(Order::Pair { address, chance: CHANCE }, world.now);
    assert_eq!(world.told(), [0x0405]);
    world.event(0x04, &[&device.address, &[0x80, 0x25, 0, 1]]);
    let refusal = world.next_command().unwrap();
    assert_eq!(refusal, [&[0x0A, 0x04, 7], &device.address[..], &[0x0F]].concat());
    world.answer(&refusal, 0);
    world.event(0x03, &[&[0x0F, 0, 0], &device.address, &[1, 0]]);
    assert_eq!((world.told(), world.news()), (vec![], vec![]));
    world.connected(&device, 5);
    assert_eq!(world.told(), [0x0411], "the call from here goes on");
    // Without a refusal the same words mean that nothing came of it.
    let mut world = ByHand::new(&bonds[1..]);
    world.told();
    world.event(0x03, &[&[0x0D, 0, 0], &device.address, &[1, 0]]);
    world.connected(&device, 5);
    assert_eq!(world.told(), [DISCONNECT], "nobody waits for it");
}

/// An adapter cannot have got rid of more than it had, whatever it says.
#[test]
fn more_room_than_there_is() {
    let bonds = bonds();
    let mut world = ByHand::new(&bonds[..1]);
    world.told();
    world.let_in(&keyboard(), 5);
    world.open_channels(5);
    world.event(0x13, &[&[1, 5, 0, 200, 0]]);
    for _ in 0..15 {
        let address = bonds[0].address;
        world.host.order(Order::Send { address, report: vec![1, 2] }, world.now);
    }
    world.told();
    assert_eq!(world.data.len(), 10);
    world.event(0x13, &[&[1, 5, 0, 3, 0]]);
    world.told();
    assert_eq!(world.data.len(), 13);
}

/// The adapter never says that a connection has ended.
#[test]
fn an_end_that_nobody_hears_of() {
    let device = mouse();
    let address = address_of(&device);
    let mut world = ByHand::new(&[]);
    world.pairing(&device, 5);
    world.host.order(Order::Refuse(address), world.now);
    assert_eq!(world.told(), [DISCONNECT]);
    let news = |why| vec![News::NotPaired { address, why }];
    assert_eq!(world.news(), news(Why::ByUser));
    let pair = Order::Pair { address, chance: CHANCE };
    world.run(4000);
    world.host.order(pair.clone(), world.now);
    assert_eq!((world.told(), world.news()), (vec![], news(Why::Busy)));
    world.run(1000);
    world.host.order(pair, world.now);
    assert_eq!((world.told(), world.news()), (vec![0x0405], vec![]));
}

/// Keys that everybody has, one of them with its secret in the specification.
#[test]
fn a_new_key_that_is_none() {
    for kind in [1, 2, 3, 6, 9] {
        let device = mouse();
        let address = address_of(&device);
        let mut world = ByHand::new(&[]);
        world.pairing(&device, 5);
        world.event(0x18, &[&device.address, &[7; 16], &[kind]]);
        assert_eq!(world.told(), [DISCONNECT]);
        assert_eq!(world.news(), [News::NotPaired { address, why: Why::NotEncrypted }]);
    }
}

/// A device calls while Bluetooth is being switched off.
#[test]
fn a_call_that_comes_too_late() {
    let bonds = bonds();
    let mut world = ByHand::new(&bonds[..1]);
    world.told();
    world.let_in(&keyboard(), 5);
    world.host.order(Order::Off, world.now);
    assert_eq!(world.told(), [DISCONNECT]);
    world.host.order(Order::Know(bonds[1].clone()), world.now);
    world.event(0x04, &[&mouse().address, &[0x80, 0x25, 0, 1]]);
    assert_eq!(world.told(), [0x040A]);
}

/// The keyboard calls and has to show its key while the mouse is being paired. What
/// is asked about the one has nothing to do with the other.
#[test]
fn another_device_while_one_is_paired() {
    let bonds = bonds();
    let (device, other) = (mouse(), keyboard());
    let address = address_of(&device);
    let mut world = ByHand::new(&bonds[..1]);
    world.told();
    world.pairing(&device, 5);
    world.event(0x04, &[&other.address, &[0x40, 0x25, 0, 1]]);
    world.connected(&other, 6);
    assert_eq!(world.told(), [0x0409, 0x0411]);
    world.event(0x16, &[&other.address]);
    world.event(0x31, &[&other.address]);
    world.event(0x32, &[&other.address, &[3, 0, 5]]);
    world.event(0x33, &[&other.address, &[1, 0, 0, 0]]);
    world.event(0x3B, &[&other.address, &[1, 0, 0, 0]]);
    world.event(0x18, &[&other.address, &[9; 16], &[4]]);
    assert_eq!(world.told(), [0x040E, 0x0434, 0x042D]);
    assert_eq!(world.news(), []);
    // The key of the other one is not one for this.
    world.event(0x06, &[&[0, 5, 0]]);
    assert_eq!(world.told(), [DISCONNECT]);
    assert_eq!(world.news(), [News::NotPaired { address, why: Why::WrongCode }]);
}

/// Only a device that has neither a display nor keys is taken without a question.
#[test]
fn who_can_show_a_number_is_compared() {
    let device = mouse();
    let address = address_of(&device);
    for (input_and_output, is_asked) in [(Some(0), true), (Some(1), true), (Some(2), true), (Some(3), false), (Some(9), true), (None, true)] {
        let mut world = ByHand::new(&[]);
        world.pairing(&device, 5);
        world.event(0x31, &[&device.address]);
        assert_eq!(world.told(), [0x042B]);
        if let Some(what) = input_and_output {
            world.event(0x32, &[&device.address, &[what, 0, 5]]);
        }
        world.event(0x33, &[&device.address, &[7, 0, 0, 0]]);
        assert_eq!(world.told().is_empty(), is_asked, "{input_and_output:?}");
        assert_eq!(world.news() == [News::Confirm { address, number: 7 }], is_asked);
    }
}

/// The user has changed his mind, or it is a connection for speech.
#[test]
fn a_connection_that_is_not_wanted() {
    let device = mouse();
    let address = address_of(&device);
    let mut world = ByHand::new(&[]);
    world.host.order(Order::Pair { address, chance: CHANCE }, world.now);
    assert_eq!(world.told(), [0x0405]);
    world.host.order(Order::Refuse(address), world.now);
    assert_eq!(world.told(), [0x0408]);
    world.connected(&device, 5);
    assert_eq!(world.told(), [DISCONNECT]);
    assert_eq!(world.news(), [News::NotPaired { address, why: Why::ByUser }]);
    // It is on its way out already, and that is said once.
    world.host.order(Order::Off, world.now);
    assert_eq!(world.told(), []);
    world.event(0x05, &[&[0, 5, 0, 0x16]]);
    assert_eq!((world.told(), world.news()), (vec![RESET], vec![News::Stopped]));

    let mut world = ByHand::new(&[]);
    world.host.order(Order::Pair { address, chance: CHANCE }, world.now);
    world.told();
    world.event(0x03, &[&[0, 5, 0], &device.address, &[0, 0]]);
    assert_eq!(world.told(), [DISCONNECT]);
}

/// A keyboard that is connected asks for a connection for speech. The no to that
/// comes back with its address.
#[test]
fn a_no_does_not_end_what_is_there() {
    let bonds = bonds();
    let device = keyboard();
    let mut world = ByHand::new(&bonds[..1]);
    world.told();
    world.let_in(&device, 5);
    world.open_channels(5);
    world.event(0x04, &[&device.address, &[0x40, 0x25, 0, 0]]);
    assert_eq!(world.told(), [0x040A]);
    world.event(0x03, &[&[0x0D, 0, 0], &device.address, &[0, 0]]);
    assert!(world.host.is_connected(bonds[0].address));
}

/// The adapter does not begin what it was told about a connection.
#[test]
fn a_call_that_is_not_begun() {
    let bonds = bonds();
    // It does not take the call of the keyboard, which then calls again.
    let mut world = ByHand::new(&bonds[..1]);
    world.told();
    for _ in 0..3 {
        world.event(0x04, &[&keyboard().address, &[0x40, 0x25, 0, 1]]);
        let accept = world.next_command().unwrap();
        assert_eq!(accept[..2], [0x09, 0x04]);
        world.answer(&accept, 0x0C);
    }
    // It does not call the mouse, and is told so again after a while.
    let mut world = ByHand::new(&bonds[1..]);
    let allow = world.next_command().unwrap();
    world.answer(&allow, 0);
    for pause in [2000, 4000] {
        let call = world.next_command().unwrap();
        assert_eq!(call[..2], [0x05, 0x04]);
        world.answer(&call, 0x09);
        world.run(pause - 100);
        assert_eq!(world.next_command(), None);
        world.run(100);
    }
}

/// How long it takes until a mouse is called again begins to count when its
/// connection is given up. That the adapter has ended it does not count again.
#[test]
fn an_end_counts_once() {
    let bonds = bonds();
    let mut world = ByHand::new(&bonds[1..]);
    world.told();
    world.connected(&mouse(), 5);
    world.event(0x06, &[&[0, 5, 0]]);
    world.event(0x08, &[&[0, 5, 0, 1]]);
    assert_eq!(world.told(), [0x0411, 0x0413, KEY_SIZE]);
    world.event(0x08, &[&[0, 5, 0, 0]]);
    world.run(10_000);
    assert_eq!(world.told(), [DISCONNECT]);
    world.event(0x05, &[&[0, 5, 0, 0x16]]);
    world.run(1900);
    assert_eq!(world.told(), []);
    world.run(100);
    assert_eq!(world.told(), [0x0405]);
}

/// Nothing is sent any more on a connection that is being ended.
#[test]
fn what_waits_for_an_ended_connection() {
    let bonds = bonds();
    let address = bonds[0].address;
    let mut world = ByHand::new(&bonds[..1]);
    world.told();
    world.let_in(&keyboard(), 5);
    world.open_channels(5);
    for _ in 0..15 {
        world.host.order(Order::Send { address, report: vec![1, 2] }, world.now);
    }
    assert_eq!((world.told(), world.data.len()), (vec![], 10));
    world.event(0x08, &[&[0, 5, 0, 0]]);
    world.event(0x13, &[&[1, 5, 0, 10, 0]]);
    assert_eq!((world.told(), world.data.len()), (vec![], 10));
    world.run(10_000);
    assert_eq!((world.told(), world.data.len()), (vec![DISCONNECT], 10));
}

/// Data that comes before its connection belongs to that one and to no other.
#[test]
fn data_that_comes_early_for_whom() {
    let bonds = bonds();
    let (first, second) = (keyboard(), mouse());
    let echo = |world: &mut ByHand, handle: u8| world.hears(handle, 1, &[0x08, handle, 0, 0]);
    let answered = |world: &mut ByHand| {
        world.told();
        world.data.drain(..).map(|packet| packet[0]).collect::<Vec<u8>>()
    };
    // Nobody is expected.
    let mut world = ByHand::new(&bonds[..1]);
    world.told();
    echo(&mut world, 5);
    world.event(0x04, &[&first.address, &[0x40, 0x25, 0, 1]]);
    world.connected(&first, 5);
    assert_eq!(answered(&mut world), []);
    // The one that was expected did not come.
    let mut world = ByHand::new(&bonds[..1]);
    world.told();
    world.event(0x04, &[&first.address, &[0x40, 0x25, 0, 1]]);
    echo(&mut world, 5);
    world.event(0x03, &[&[0x10, 0, 0], &first.address, &[1, 0]]);
    world.event(0x04, &[&first.address, &[0x40, 0x25, 0, 1]]);
    world.connected(&first, 5);
    assert_eq!(answered(&mut world), []);
    // Two come, and each gets its own.
    let mut world = ByHand::new(&bonds);
    world.told();
    world.event(0x04, &[&first.address, &[0x40, 0x25, 0, 1]]);
    echo(&mut world, 5);
    echo(&mut world, 6);
    world.connected(&first, 5);
    assert_eq!(answered(&mut world), [5]);
    world.connected(&second, 6);
    assert_eq!(answered(&mut world), [6]);
}

/// A device that has no records at all, and one that has none of use.
#[test]
fn a_device_without_records() {
    let device = mouse();
    let address = address_of(&device);
    for has_channel in [false, true] {
        let mut world = ByHand::new(&[]);
        world.pairing(&device, 5);
        world.event(0x18, &[&device.address, &[7; 16], &[4]]);
        world.event(0x06, &[&[0, 5, 0]]);
        world.event(0x08, &[&[0, 5, 0, 1]]);
        // It is asked for its name, too.
        assert_eq!(world.told(), [0x0413, KEY_SIZE, 0x0419]);
        assert_eq!(world.data.pop().unwrap()[8..], [0x02, 1, 4, 0, 0x01, 0, 0x40, 0]);
        if has_channel {
            world.signal(5, &[0x03, 1, 8, 0, 0x71, 0, 0x40, 0, 0, 0, 0, 0]);
            world.signal(5, &[0x05, 2, 6, 0, 0x40, 0, 0, 0, 0, 0]);
            world.signal(5, &[0x04, 9, 4, 0, 0x40, 0, 0, 0]);
            world.data.clear();
            // An empty list of records.
            world.hears(5, 0x40, &[0x07, 0, 1, 0, 5, 0, 2, 0x35, 0, 0]);
        } else {
            world.hears(5, 1, &[0x03, 1, 8, 0, 0, 0, 0x40, 0, 2, 0, 0, 0]);
        }
        assert_eq!(world.told(), [DISCONNECT]);
        assert!(world.data.is_empty(), "no word more");
        assert_eq!(world.news(), [News::NotPaired { address, why: Why::NoInputDevice }]);
    }
}

/// Lights wait until the keyboard sends plain reports, and everything can come.
#[test]
fn lights_that_come_too_early() {
    let mut bond = bonds()[0].clone();
    bond.record.descriptor.clear();
    let address = bond.address;
    let mut world = ByHand::new(&[bond]);
    world.told();
    world.let_in(&keyboard(), 5);
    world.open_channels_and_tell(5, &[]);
    let lights = Order::Send { address, report: vec![1, 2] };
    world.host.order(lights.clone(), world.now);
    assert!(world.told().is_empty() && world.data.is_empty() && !world.host.is_connected(address));
    world.hears(5, 0x40, &[0]);
    world.host.order(lights, world.now);
    world.told();
    assert!(world.host.is_connected(address));
    assert_eq!(world.data, [[5, 0x20, 7, 0, 3, 0, 0x71, 0, 0xA2, 1, 2]]);
}

/// The clock of a device goes on, so the last word about it counts. And a new search
/// begins with nothing.
#[test]
fn what_was_found_before() {
    let mut world = ByHand::new(&[]);
    world.host.order(Order::Scan, world.now);
    world.told();
    for clock in [1, 2] {
        world.event(0x22, &[&[1], &mouse().address, &[1, 0, 0x80, 0x25, 0, clock, 0, 200]]);
    }
    world.event(0x01, &[&[0]]);
    world.run(300);
    world.told();
    world.run(1500);
    assert_eq!(world.told_first(), LISTEN);
    let command = world.next_command().unwrap();
    assert_eq!(command, [&[0x19, 0x04, 10], &mouse().address[..], &[1, 0, 2, 0x80]].concat());
    world.host.order(Order::Stop, world.now);
    assert_eq!(world.host.neighbours().count(), 1);
    world.host.order(Order::Scan, world.now);
    assert_eq!(world.host.neighbours().count(), 0);
}

/// Anybody can say any name. The one a device had when it was paired stays.
#[test]
fn a_name_that_somebody_says_later() {
    let bonds = bonds();
    let mut world = ByHand::new(&bonds[..1]);
    world.told();
    world.event(0x07, &[&[0], &keyboard().address, b"Another\0"]);
    assert_eq!(world.news(), []);
    assert_eq!(world.host.bonds().next().unwrap().name.as_deref(), Some("K480"));
}

/// An adapter that refuses to encrypt says why. If it only is not possible at this
/// moment, it is told again.
#[test]
fn a_connection_that_an_adapter_does_not_encrypt() {
    let bonds = bonds();
    let address = bonds[0].address;
    for status in [0x0C, 0x12] {
        let mut world = ByHand::new(&bonds[..1]);
        world.told();
        world.event(0x04, &[&keyboard().address, &[0x40, 0x25, 0, 1]]);
        world.connected(&keyboard(), 5);
        assert_eq!(world.told(), [0x0409, 0x0411]);
        world.event(0x06, &[&[0, 5, 0]]);
        let encrypt = world.next_command().unwrap();
        world.answer(&encrypt, status);
        if status == 0x0C {
            assert_eq!(world.told(), []);
            world.run(200);
            assert_eq!(world.told(), [0x0413]);
        } else {
            assert_eq!(world.told(), [DISCONNECT]);
            assert_eq!(world.news(), [News::NotUsed { address, why: Why::NotEncrypted }]);
        }
    }
}

/// A connection is gone before the adapter is told to end it. Its device can be
/// paired again at once.
#[test]
fn an_end_that_comes_too_late() {
    let device = mouse();
    let address = address_of(&device);
    let mut world = ByHand::new(&[]);
    world.pairing(&device, 5);
    world.host.order(Order::Refuse(address), world.now);
    let end = world.next_command().unwrap();
    assert_eq!(end[..2], [0x06, 0x04]);
    world.answer(&end, 0x02);
    world.host.order(Order::Pair { address, chance: CHANCE }, world.now);
    assert_eq!(world.told(), [0x0405]);
}

/// The adapter fails while it is being switched off, or is wanted again.
#[test]
fn off_means_off() {
    let bonds = bonds();
    let mut world = ByHand::new(&bonds[..1]);
    world.told();
    world.let_in(&keyboard(), 5);
    world.host.order(Order::Off, world.now);
    assert_eq!(world.told(), [DISCONNECT]);
    world.event(0x10, &[&[7]]);
    assert_eq!(world.news(), [News::Stopped]);
    world.run(10_000);
    assert_eq!((world.told(), world.news()), (vec![], vec![]));

    let mut world = World::on(Make::modern(), vec![mouse()]);
    world.pair_well(&mouse());
    for wait in [0, 5, 10] {
        world.news.clear();
        world.order(Order::Off);
        world.run(wait);
        world.order(Order::On);
        world.wait_connected(&mouse());
        assert!(world.has(|news| matches!(news, News::Ready(_))));
    }
}

/// Half a packet of data is there when the adapter fails and is started again. What
/// comes afterwards does not belong to it.
#[test]
fn half_a_packet_from_before() {
    let bonds = bonds();
    let mut world = World::on(Make::modern(), vec![keyboard()]);
    world.adapter.devices[0].key = Some(*bonds[0].key.bytes());
    world.order(Order::Know(bonds[0].clone()));
    world.host.data(&[0x47, 0x20, 200, 0, 1], world.now);
    world.adapter.event_in(1, 0x10, &[7]);
    world.wait_for(300, |news| matches!(news, News::Ready(_)));
    world.run(10);
    assert!(world.adapter.call_from(keyboard().address));
    let wanted = bonds[0].address;
    world.wait_for(700, |news| matches!(news, News::Connected { address, .. } if *address == wanted));
}
