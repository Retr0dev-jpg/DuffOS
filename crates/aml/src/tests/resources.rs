//! What a device takes up. The bytes are those that the compiler of Intel
//! makes of the descriptors, unless it says something else.

use super::*;
use crate::resource::{only_interrupt, register, resources};
use crate::{Active, Path, PinInterrupt, Pull, Resource, WindowKind};

fn hex(text: &str) -> Vec<u8> {
    text.split_whitespace().map(|byte| u8::from_str_radix(byte, 16).unwrap()).collect()
}

fn read(text: &str) -> Vec<Resource> {
    resources(&hex(text))
}

fn irq(gsi: u32, level: bool, active_low: bool, shared: bool, wakes: bool) -> Resource {
    Resource::Irq { gsi, level, active_low, shared, wakes }
}

fn path(text: &str) -> Path {
    Path::parse(text).unwrap()
}

/// Everything that is read, one behind the other.
const EVERYTHING: &str = "23 28 04 38  22 00 10  23 02 00 01  2a 44 05  55 18 00 04 00 02
    47 01 f8 03 f8 03 01 08  4b 2e 00 02
    81 09 00 00 23 01 24 01 00 01 02 00
    85 11 00 01 00 00 00 fe ff 0f 00 fe 01 00 00 00 00 10 00 00  86 09 00 00 00 00 d0 fe 00 04 00 00
    88 0d 00 02 0c 00 00 00 10 00 3f 00 00 00 30 00  88 0d 00 01 0c 03 00 00 00 0d ff ff 00 00 00 f3
    87 17 00 01 0d 03 00 00 00 00 00 04 00 00 ff 04 00 00 00 00 00 00 00 01 00 00
    87 17 00 00 0c 01 00 00 00 00 00 00 00 20 ff ff bf fe 00 00 00 00 00 00 c0 de
    8a 2b 00 00 0c 02 00 00 00 00 00 00 00 00 00 00 00 00 01 00 00 00 ff ff ff ff 08 00 00 00 00 00 00 00 10 00 00 00 00 00 00 00 08 00 00 00
    8a 2b 00 00 0d 03 00 00 00 00 00 00 00 00 00 00 00 10 40 00 00 00 ff 0f 00 10 40 00 00 00 00 00 00 00 00 00 00 00 00 10 00 00 00 00 00 00
    8b 35 00 00 0c 03 01 00 00 00 00 00 00 00 00 00 00 00 00 00 50 00 00 00 ff 0f 00 00 50 00 00 00 00 00 00 00 00 00 00 00 00 10 00 00 00 00
        00 00 00 00 00 00 00 00 00 00
    89 0a 00 0d 02 14 00 00 00 15 00 00 00  89 06 00 13 01 28 00 00 00
    8c 20 00 01 00 01 00 12 00 01 00 00 00 00 17 00 00 19 00 23 00 00 00 1b 00 5c 5f 53 42 2e 47 50 49 30 00
    8c 1c 00 01 00 01 00 0d 00 03 00 00 00 00 17 00 00 19 00 1f 00 00 00 03 00 5e 47 50 49 30 00
    8c 22 00 01 01 01 00 02 00 00 00 00 00 00 17 00 00 1b 00 25 00 00 00 55 00 02 01 5c 5f 53 42 2e 47 50 49 30 00
    8e 19 00 02 00 01 02 00 00 01 06 00 80 1a 06 00 15 00 5c 5f 53 42 2e 49 32 43 31 00
    8e 14 00 01 00 01 02 01 00 01 06 00 a0 86 01 00 15 02 49 32 43 31 00
    8e 1c 00 02 00 02 02 00 00 01 09 00 00 12 7a 00 08 01 01 01 00 5c 5f 53 42 2e 49 32 43 31 00
    8e 1d 00 02 00 03 02 35 00 01 0a 00 00 c2 01 00 20 00 40 00 00 c0 5c 5f 53 42 2e 49 32 43 31 00
    79 00";

#[test]
fn every_kind_of_descriptor_is_read() {
    let pin = |level, active, shared, wakes| Some(PinInterrupt { level, active, shared, wakes });
    let expected = [
        irq(3, true, true, true, true),
        irq(5, true, true, true, true),
        irq(10, true, true, true, true),
        // Without the byte that says how it is.
        irq(12, false, false, false, false),
        irq(1, false, false, false, false),
        Resource::Dma { channel: 2, request: None },
        Resource::Dma { channel: 6, request: None },
        Resource::Dma { channel: 4, request: Some(0x18) },
        Resource::Io { base: 0x3f8, length: 8 },
        Resource::Io { base: 0x2e, length: 2 },
        Resource::Memory { base: 0x1_2300, length: 0x200, writable: false },
        Resource::Memory { base: 0xfe00_0000, length: 0x1000, writable: true },
        Resource::Memory { base: 0xfed0_0000, length: 0x400, writable: false },
        Resource::Bus { first: 0x10, count: 0x30 },
        Resource::Window { kind: WindowKind::Io, base: 0xd00, length: 0xf300, translation: 0 },
        Resource::Io { base: 0x400, length: 0x100 },
        Resource::Window { kind: WindowKind::Memory, base: 0x2000_0000, length: 0xdec0_0000, translation: 0 },
        Resource::Window { kind: WindowKind::Memory, base: 0x1_0000_0000, length: 0x8_0000_0000, translation: 0x10_0000_0000 },
        Resource::Memory { base: 0x40_1000_0000, length: 0x1000, writable: true },
        Resource::Window { kind: WindowKind::Memory, base: 0x50_0000_0000, length: 0x1000, translation: 0 },
        irq(20, true, true, true, false),
        irq(21, true, true, true, false),
        irq(40, false, false, false, true),
        Resource::Gpio { pin: 0x1b, interrupt: pin(true, Active::Low, false, true), pull: Pull::Up, controller: path("\\_SB.GPI0") },
        Resource::Gpio { pin: 3, interrupt: pin(false, Active::Both, true, false), pull: Pull::None, controller: path("^GPI0") },
        Resource::Gpio { pin: 0x55, interrupt: None, pull: Pull::Default, controller: path("\\_SB.GPI0") },
        Resource::Gpio { pin: 0x102, interrupt: None, pull: Pull::Default, controller: path("\\_SB.GPI0") },
        Resource::I2c { address: 0x15, speed_hz: 400_000, ten_bit: false, controller: path("\\_SB.I2C1") },
        Resource::I2c { address: 0x215, speed_hz: 100_000, ten_bit: true, controller: path("I2C1") },
        Resource::Spi { selection: 1, speed_hz: 8_000_000, word_bits: 8, idle_high: true, second_edge: true, controller: path("\\_SB.I2C1") },
        Resource::Uart { baud: 115_200, word_bits: 8, controller: path("\\_SB.I2C1") },
    ];
    let found = read(EVERYTHING);
    assert_eq!(found.len(), expected.len());
    for (found, expected) in found.iter().zip(&expected) {
        assert_eq!(found, expected);
    }
}

#[test]
fn the_log_names_every_kind() {
    let named: Vec<String> = read(EVERYTHING).iter().map(ToString::to_string).collect();
    for expected in [
        "interrupt 3 (level, active low)",
        "interrupt 1 (edge, active high)",
        "DMA channel 4 for request 24",
        "ports 0x3f8 to 0x3ff",
        "memory 0xfe000000 to 0xfe000fff",
        "PCI buses 16 to 63",
        "pin 27 of \\_SB.GPI0 as interrupt (level, active low)",
        "address 0x15 on the I2C bus of \\_SB.I2C1 (400 kHz)",
        "line 1 on the SPI bus of \\_SB.I2C1 (8000 kHz)",
        "the serial port of \\_SB.I2C1 (115200 baud)",
    ] {
        assert!(named.iter().any(|name| name == expected), "{expected}: {named:#?}");
    }
    // The end of all addresses is not one too many.
    let last = Resource::Memory { base: u64::MAX, length: 1, writable: true };
    assert_eq!(last.to_string(), "memory 0xffffffffffffffff to 0xffffffffffffffff");
}

#[test]
fn what_is_not_known_is_passed_over() {
    // Choices, and what only the maker understands.
    let choices = "31 04 22 10 00 30 22 08 00 38 73 01 02 03 84 02 00 04 05 22 00 02 79 00";
    assert_eq!(read(choices), [4, 3, 9].map(|gsi| irq(gsi, false, false, false, false)));
    // Behind the end there is nothing. Without an end it ends with the buffer,
    // and with a descriptor that is longer than what is left.
    assert_eq!(read("79 00 22 10 00"), []);
    assert_eq!(read(""), []);
    assert_eq!(read("22 10 00"), [irq(4, false, false, false, false)]);
    assert_eq!(read("22 10 00 47 01 f8 03"), [irq(4, false, false, false, false)]);
    assert_eq!(read("22 10 00 89 ff ff 01 01 01 00 00 00"), [irq(4, false, false, false, false)]);
    // Descriptors that are too short for what they are.
    assert_eq!(read("20 21 10 28 40 88 03 00 01 0c 03 89 00 00 8c 00 00 8e 01 00 01 22 10 00"), [irq(4, false, false, false, false)]);
    // Four interrupts are announced, and there is one.
    assert_eq!(read("89 06 00 01 04 10 00 00 00 79 00"), [irq(16, true, false, false, false)]);
    // Interrupts of another chip are not lines of the computer.
    assert_eq!(read("89 11 00 03 01 07 00 00 00 00 5c 5f 53 42 2e 47 50 49 30 00 79 00"), []);
    // A bus without a name, one of a kind nobody knows, a pin without a chip.
    assert_eq!(read("8e 10 00 02 00 01 02 00 00 01 06 00 80 1a 06 00 15 00 00"), []);
    assert_eq!(read("8e 14 00 01 00 09 02 01 00 01 06 00 a0 86 01 00 15 02 49 32 43 31 00"), []);
    assert_eq!(read("8c 16 00 01 00 01 00 12 00 01 00 00 00 00 17 00 00 19 00 23 00 00 00 1b 00"), []);
}

#[test]
fn a_range_that_is_not_used_or_makes_no_sense_is_none() {
    let window = |first: u32, last: u32, length: u32| {
        let mut bytes = vec![0x87, 0x17, 0, 0, 0xc, 1, 0, 0, 0, 0];
        for number in [first, last, 0, length] {
            bytes.extend(number.to_le_bytes());
        }
        match resources(&bytes).as_slice() {
            [] => None,
            [Resource::Window { base, length, .. }] => Some((*base, *length)),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(window(0x1000, 0x1fff, 0x1000), Some((0x1000, 0x1000)));
    // The firmware has filled in only a part of the numbers.
    assert_eq!(window(0x1000, 0x1fff, 0x8000), Some((0x1000, 0x1000)));
    assert_eq!(window(0x1000, 0xffff, 0x1000), Some((0x1000, 0x1000)));
    assert_eq!(window(0, u32::MAX, u32::MAX), Some((0, 0xffff_ffff)));
    for unused in [window(0, 0, 0), window(0x1000, 0xfff, 0x1000), window(0x2000, 0x1000, 0x1000), window(0x1000, 0x1fff, 0)] {
        assert_eq!(unused, None);
    }
    // All there is, with 64 bits.
    let mut whole = vec![0x8a, 0x2b, 0, 0, 0xd, 1];
    for number in [0, 0, u64::MAX, 0, u64::MAX] {
        whole.extend(number.to_le_bytes());
    }
    assert_eq!(resources(&whole), [Resource::Memory { base: 0, length: u64::MAX, writable: true }]);
    // What goes over the last address: whoever adds the length to the
    // beginning would get to the first one again.
    let quad = |flags: u8, first: u64, last: u64, translation: u64, length: u64| {
        let mut bytes = vec![0x8a, 0x2b, 0, 0, flags, 1];
        for number in [0, first, last, translation, length] {
            bytes.extend(number.to_le_bytes());
        }
        resources(&bytes)
    };
    let top = 0xffff_ffff_ffff_f000;
    assert_eq!((quad(0xd, top, u64::MAX, 0, 0x1000), quad(0xc, top, u64::MAX, 0, 0x1000)), (vec![], vec![]));
    assert_eq!(quad(0xc, 0x1000, 0x1fff, top - 0x1000, 0x1000), []);
    assert_eq!(quad(0xd, top - 0x1000, top - 1, 0, 0x1000), [Resource::Memory { base: top - 0x1000, length: 0x1000, writable: true }]);
    // Below by so much, as a bridge can have it.
    let below = Resource::Window { kind: WindowKind::Memory, base: 0x8000_0000, length: 0x1000, translation: 0u64.wrapping_sub(0x4000_0000) };
    assert_eq!(quad(0xc, 0x8000_0000, 0x8000_0fff, 0u64.wrapping_sub(0x4000_0000), 0x1000), [below]);
    assert_eq!(read("47 01 f8 ff f8 ff 01 08 47 01 f8 ff f8 ff 01 09"), [Resource::Io { base: 0xfff8, length: 8 }]);
    assert_eq!(read("88 0d 00 01 0d 03 00 00 00 ff ff ff 00 02 00 02"), []);
    assert_eq!(read("88 0d 00 02 0c 00 00 00 01 00 ff ff 00 00 ff ff"), []);
    // Ports above the last one, and buses.
    assert_eq!(read("87 17 00 01 0d 03 00 00 00 00 00 00 01 00 ff 00 01 00 00 00 00 00 00 01 00 00"), []);
    assert_eq!(read("87 17 00 02 0d 03 00 00 00 00 00 00 01 00 ff 00 01 00 00 00 00 00 00 01 00 00"), []);
    assert_eq!(read("47 01 f8 03 f8 03 01 00 4b 2e 00 00 86 09 00 00 00 00 d0 fe 00 00 00 00"), []);
}

#[test]
fn one_interrupt_out_of_many_is_set_with_the_descriptor_that_has_it() {
    let possible = hex("31 04 23 28 04 38 30 89 0e 00 0d 03 0a 00 00 00 14 00 00 00 15 00 00 00 38 79 00");
    // Ten is in both, and the first one counts.
    assert_eq!(only_interrupt(&possible, 10), Some(hex("23 00 04 38 79 00")));
    assert_eq!(only_interrupt(&possible, 3), Some(hex("23 08 00 38 79 00")));
    assert_eq!(only_interrupt(&possible, 21), Some(hex("89 06 00 0d 01 15 00 00 00 79 00")));
    assert_eq!(only_interrupt(&possible, 4), None);
    assert_eq!(only_interrupt(&hex("22 00 04 79 00"), 10), Some(hex("22 00 04 79 00")));
    assert_eq!(only_interrupt(&[], 1), None);
    // What comes out is read as what was asked for.
    for gsi in [3, 5, 10, 20, 21] {
        assert_eq!(resources(&only_interrupt(&possible, gsi).unwrap()), [irq(gsi, true, true, true, gsi < 16)]);
    }
}

#[test]
fn no_change_of_a_byte_does_harm() {
    let whole = hex(EVERYTHING);
    let mut most = 0;
    for at in 0..whole.len() {
        resources(&whole[..at]);
        for byte in 0..=255 {
            let mut changed = whole.clone();
            changed[at] = byte;
            most = most.max(resources(&changed).len());
            register(&changed);
            only_interrupt(&changed, u32::from(byte));
        }
    }
    // Never more than there can be in so many bytes.
    assert!(most <= whole.len());
}

#[test]
fn a_long_list_ends_somewhere() {
    // A megabyte of descriptors with sixteen interrupts each.
    let many: Vec<u8> = [0x22, 0xff, 0xff].into_iter().cycle().take(1 << 20).collect();
    assert_eq!(resources(&many).len(), 256);
    // One descriptor with all pins there can be, and one with a long name.
    let gpio = |pins: usize, name: &[u8]| {
        let (end, length) = (23 + 2 * pins, 20 + 2 * pins + name.len());
        let mut bytes = hex("8c 00 00 01 00 01 00 12 00 01 00 00 00 00 17 00 00 00 00 00 00 00 00");
        bytes[1..3].copy_from_slice(&(length as u16).to_le_bytes());
        bytes[17..19].copy_from_slice(&(end as u16).to_le_bytes());
        bytes.extend((0..pins).flat_map(|pin| (pin as u16).to_le_bytes()));
        bytes.extend(name);
        resources(&bytes).len()
    };
    assert_eq!((gpio(3, b"\\_SB.GPI0\0"), gpio(30_000, b"\\_SB.GPI0\0")), (3, 256));
    let long = |segments: usize| [b"A000.".repeat(segments), b"GPIO\0".to_vec()].concat();
    assert_eq!((gpio(3, &long(50)), gpio(3, &long(51)), gpio(3, &long(5000))), (3, 0, 0));
}

#[test]
fn a_device_without_resources_has_none_and_a_wrong_answer_is_a_fault() {
    let template = asm::buffer(&hex("47 01 f8 03 f8 03 01 08 23 10 00 01 79 00"));
    let mut bench = Bench::new(&[
        &asm::device("COM1", &[&asm::def_name("_CRS", &template)]),
        &asm::device("NONE", &[]),
        &asm::device("TEXT", &[&asm::def_name("_CRS", &asm::text("none"))]),
        &asm::device("FAIL", &[&asm::method("_CRS", 0, &[&asm::name("NOPE")])]),
    ]);
    let mut of = |name| {
        let device = bench.machine.find(name).unwrap();
        bench.machine.resources(&mut bench.host, device).map_err(|error| error.why)
    };
    assert_eq!(of("COM1"), Ok(vec![Resource::Io { base: 0x3f8, length: 8 }, irq(4, false, false, false, false)]));
    assert_eq!(of("NONE"), Ok(vec![]));
    assert_eq!(of("TEXT"), Err(Why::WrongKind { wanted: "a buffer", found: "a text" }));
    assert_eq!(of("FAIL"), Err(Why::NotFound(path("NOPE"))));
}
