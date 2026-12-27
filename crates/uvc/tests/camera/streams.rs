//! Streams of packets, whole and damaged, and the pixels that come out.

use duffos_kcore::usb::Speed;
use duffos_picture::PictureError;
use duffos_uvc::{Agreed, Assembler, Bulk, Form, Mode, Pieces, Size, agree, draw, read};

use super::played::*;

/// The bits of the second byte of a packet.
const PICTURE: u8 = 1;
const END: u8 = 2;

const SMALL: Size = (16, 8);
/// A photograph as a camera sends it, with half as many colours across. It has 61 x 45 pixels.
const PHOTOGRAPH: &[u8] = include_bytes!("../../../picture/tests/samples/422.jpg");

/// What a camera of this form and size agrees to.
fn agreed(form: Form, size: Size) -> Agreed {
    let (format, kind) = match form {
        Form::Yuy2 => (uncompressed(1, b"YUY2"), 5),
        Form::Nv12 => (uncompressed(1, b"NV12"), 5),
        Form::Mjpeg => (mjpeg(1), 7),
    };
    let parts = [interface(PICTURES, 0, 1, 2), input_header(1, ENDPOINT), format, frame(kind, 1, (size.0 as u16, size.1 as u16), 1, &[333_333]), endpoint(ENDPOINT, 2, 512, 0)];
    let camera = read(&configuration(&parts), PICTURES, Speed::High).expect("it is a camera");
    let modes: Vec<Mode> = camera.modes.clone();
    agree(&camera, &modes[0], &mut Played::default()).expect("it says yes")
}

/// Cuts a picture into packets of so many bytes, each with a header of `header` bytes.
fn packets(picture: &[u8], bit: u8, header: usize, bytes: usize) -> Vec<Vec<u8>> {
    let count = picture.len().div_ceil(bytes);
    let packet = |(index, piece): (usize, &[u8])| {
        let mut packet = vec![0; header];
        packet[0] = header as u8;
        packet[1] = 0x80 | bit & PICTURE | if index + 1 == count { END } else { 0 };
        packet.extend(piece);
        packet
    };
    picture.chunks(bytes).enumerate().map(packet).collect()
}

/// Pictures that can be told apart in every byte.
fn pictures(count: u8, bytes: usize) -> Vec<Vec<u8>> {
    (0..count).map(|number| (0..bytes).map(|at| (at as u8).wrapping_mul(31) ^ number.wrapping_mul(73)).collect()).collect()
}

fn stream(pictures: &[Vec<u8>]) -> Vec<Vec<u8>> {
    stream_of(pictures, 40)
}

/// The same with so many bytes of the picture in a packet.
fn stream_of(pictures: &[Vec<u8>], bytes: usize) -> Vec<Vec<u8>> {
    pictures.iter().zip(0..).flat_map(|(picture, number): (_, u8)| packets(picture, number, 12, bytes)).collect()
}

/// Hands packets over, and returns the pictures that come out.
fn received<'a>(assembler: &mut Assembler, packets: impl IntoIterator<Item = &'a Vec<u8>>) -> Vec<Vec<u8>> {
    let mut pictures = Vec::new();
    for packet in packets {
        if assembler.packet(packet) {
            pictures.push(assembler.picture().to_vec());
        }
    }
    pictures
}

fn small() -> (Assembler, Vec<Vec<u8>>) {
    let agreed = agreed(Form::Yuy2, SMALL);
    let pictures = pictures(4, agreed.picture_bytes);
    (Assembler::new(&agreed), pictures)
}

#[test]
fn whole_pictures() {
    let (mut assembler, sent) = small();
    assert_eq!((assembler.picture(), assembler.counts()), (&[][..], (0, 0)));
    assert_eq!(received(&mut assembler, &stream(&sent)), sent);
    assert_eq!(assembler.counts(), (4, 0));
    // Packets with nothing in them stand between those of most cameras.
    let (mut assembler, sent) = small();
    let empty = [vec![], vec![2, 0x80], vec![12, 0x81, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]];
    let sparse: Vec<Vec<u8>> = stream(&sent[..1]).into_iter().flat_map(|packet| [vec![], packet, vec![2, 0x80]]).chain(empty).collect();
    assert_eq!(received(&mut assembler, &sparse), sent[..1]);
    assert_eq!(assembler.counts(), (1, 0));
}

#[test]
fn cameras_that_leave_out_one_of_the_marks() {
    // No packet is the last one: a picture ends when the next one begins.
    let (mut assembler, sent) = small();
    let mut packets = stream(&sent);
    packets.iter_mut().for_each(|packet| packet[1] &= !END);
    assert_eq!(received(&mut assembler, &packets), sent[..3]);
    // All pictures have the same bit.
    let (mut assembler, sent) = small();
    let mut packets = stream(&sent);
    packets.iter_mut().for_each(|packet| packet[1] &= !PICTURE);
    assert_eq!(received(&mut assembler, &packets), sent);
    assert_eq!(assembler.counts(), (4, 0));
}

#[test]
fn one_listens_when_a_picture_has_begun() {
    let (_, sent) = small();
    let packets = stream(&sent);
    for from in 1..packets.len() / 4 {
        let (mut assembler, _) = small();
        assert_eq!(received(&mut assembler, &packets[from..]), sent[1..], "from packet {from} on");
        assert_eq!(assembler.counts(), (3, 1));
    }
}

#[test]
fn every_packet_that_can_be_lost() {
    let (_, sent) = small();
    let packets = stream(&sent);
    let in_each = packets.len() / sent.len();
    for missing in 0..packets.len() {
        for is_known in [false, true] {
            let (mut assembler, _) = small();
            let mut came = Vec::new();
            for (index, packet) in packets.iter().enumerate() {
                if index != missing {
                    came.extend(received(&mut assembler, [packet]));
                } else if is_known {
                    assembler.lost();
                }
            }
            let mut expected = sent.clone();
            expected.remove(missing / in_each);
            assert_eq!(came, expected, "without packet {missing}");
        }
    }
}

#[test]
fn packets_that_come_twice_or_in_the_wrong_order() {
    let (_, sent) = small();
    let packets = stream(&sent);
    let in_each = packets.len() / sent.len();
    for at in 0..packets.len() - 1 {
        let mut twice = packets.clone();
        twice.insert(at, packets[at].clone());
        let (mut assembler, _) = small();
        let came = received(&mut assembler, &twice);
        // The last one twice is the beginning of a picture that never comes.
        let expected: Vec<_> = (0..sent.len()).filter(|&number| number != at / in_each || (at + 1) % in_each == 0).map(|number| sent[number].clone()).collect();
        assert_eq!(came, expected, "with packet {at} twice");

        let mut swapped = packets.clone();
        swapped.swap(at, at + 1);
        let (mut assembler, _) = small();
        let came = received(&mut assembler, &swapped);
        // Nothing in them says that they were swapped, if both are in the middle of one picture. If
        // not, no picture with a gap in it comes out.
        assert!(came.iter().all(|picture| picture.len() == sent[0].len()), "with packet {at} late");
        assert!(came.len() >= sent.len() - 2);
    }
}

#[test]
fn every_bit_of_every_header() {
    let (_, sent) = small();
    let packets = stream(&sent);
    for at in 0..packets.len() {
        for bit in 0..12 * 8 {
            let mut damaged = packets.clone();
            damaged[at][bit / 8] ^= 1 << (bit % 8);
            let (mut assembler, _) = small();
            let came = received(&mut assembler, &damaged);
            assert!(came.iter().all(|picture| sent.contains(picture)), "packet {at}, bit {bit}: a picture that nobody sent");
            assert!(came.len() >= sent.len() - 2, "packet {at}, bit {bit}: only {} came", came.len());
        }
    }
}

#[test]
fn every_length_of_every_packet() {
    let (_, sent) = small();
    let packets = stream(&sent);
    for at in 0..packets.len() {
        for length in 0..packets[at].len() {
            let mut damaged = packets.clone();
            damaged[at].truncate(length);
            let (mut assembler, _) = small();
            let came = received(&mut assembler, &damaged);
            assert!(came.iter().all(|picture| sent.contains(picture)), "packet {at} with {length} bytes");
            assert!(came.len() >= sent.len() - 1, "packet {at} with {length} bytes");
        }
    }
}

#[test]
fn a_camera_that_says_it_has_made_a_mistake() {
    let (mut assembler, sent) = small();
    let mut packets = stream(&sent);
    packets[3][1] |= 0x40;
    assert_eq!(received(&mut assembler, &packets), sent[1..]);
    assert_eq!(assembler.counts(), (3, 1));
}

#[test]
fn rubbish() {
    let (mut assembler, sent) = small();
    let mut number = 77u32;
    let mut next = || {
        number = number.wrapping_mul(1_103_515_245).wrapping_add(12345);
        number >> 16
    };
    for _ in 0..20_000 {
        let packet: Vec<u8> = (0..next() % 80).map(|_| next() as u8).collect();
        assembler.packet(&packet);
        assert!(assembler.picture().is_empty() || assembler.picture().len() == sent[0].len());
    }
    // More and more of one picture: no more than one is kept.
    for _ in 0..1000 {
        assert!(!assembler.packet(&[&[2, 0x80][..], &[7; 100]].concat()));
    }
    // After all of that the first whole one comes out, and those behind it.
    let came = received(&mut assembler, &stream(&sent));
    assert!(came.len() >= 3 && came.iter().all(|picture| sent.contains(picture)));
}

#[test]
fn packets_in_pieces() {
    let (_, sent) = small();
    for size in 1..60 {
        let (mut assembler, _) = small();
        let mut came = Vec::new();
        for packet in stream(&sent) {
            // The first piece has the whole header in it: a device puts no fewer than eight bytes into
            // one, and twelve is what is read at least.
            let (head, rest) = packet.split_at(packet.len().min(size + 12));
            let pieces: Vec<&[u8]> = [head].into_iter().chain(rest.chunks(size)).collect();
            for (index, piece) in pieces.iter().enumerate() {
                if assembler.piece(piece, index + 1 == pieces.len()) {
                    came.push(assembler.picture().to_vec());
                }
            }
        }
        assert_eq!(came, sent, "in pieces of {size}");
    }
}

/// Reads pictures over a bulk endpoint as the program does: `room` bytes at a time, and a transfer ends with a
/// packet of the bus that is not full. A device that has filled one to the last byte says with an empty packet
/// that it has ended, unless it is as long as was agreed on. Every `late`th time the time is over after
/// one packet of the bus.
fn read_in_bulk(sent: &[Vec<u8>], piece_bytes: usize, says: usize, packet_bytes: usize, room: usize, late: usize) -> Vec<Vec<u8>> {
    let (mut assembler, _) = small();
    let mut pieces = Pieces::new(Bulk { endpoint: ENDPOINT, packet_bytes: packet_bytes as u16 }, says);
    let mut came = Vec::new();
    let mut times = 0;
    for packet in stream_of(sent, piece_bytes - 12) {
        let mut on_the_bus: Vec<&[u8]> = packet.chunks(packet_bytes).collect();
        if packet.len().is_multiple_of(packet_bytes) && packet.len() != says {
            on_the_bus.push(&[]);
        }
        let mut on_the_bus = on_the_bus.into_iter().peekable();
        while on_the_bus.peek().is_some() {
            let asked = pieces.to_read(room);
            assert!(asked.is_multiple_of(packet_bytes) && (packet_bytes..=room).contains(&asked), "{asked} of {room}");
            times += 1;
            let is_late = times % late == 0;
            let mut read = Vec::new();
            for bytes in on_the_bus.by_ref() {
                read.extend_from_slice(bytes);
                if bytes.len() < packet_bytes || read.len() == asked || is_late {
                    break;
                }
            }
            let is_last = pieces.have_come(asked, read.len(), !is_late);
            if assembler.piece(&read, is_last) {
                came.push(assembler.picture().to_vec());
            }
        }
    }
    came
}

#[test]
fn over_a_bulk_endpoint() {
    let (_, sent) = small();
    // Not eight, the fewest there are: the header has to be in the first packet of the bus.
    for packet_bytes in [16, 64] {
        for piece_bytes in 16..300 {
            for room in [packet_bytes, 2 * packet_bytes + 5, 200] {
                // One that says nothing about it, too.
                for says in [piece_bytes, usize::MAX] {
                    let what = format!("{piece_bytes} bytes ({says}) in packets of {packet_bytes}, read into {room}");
                    assert_eq!(read_in_bulk(&sent, piece_bytes, says, packet_bytes, room, usize::MAX), sent, "{what}");
                    // The end that comes a moment too late is not seen, and costs a picture or two.
                    let late = read_in_bulk(&sent, piece_bytes, says, packet_bytes, room, 7);
                    assert!(late.iter().all(|picture| sent.contains(picture)), "{what}");
                }
            }
        }
    }
    let pieces = Pieces::new(Bulk { endpoint: ENDPOINT, packet_bytes: 512 }, 614_412);
    assert_eq!((pieces.to_read(65536), pieces.to_read(1000)), (65536, 512));
}

/// Eight bars, the colours of which everybody who repairs a television knows: white, yellow,
/// cyan, green, magenta, red, blue, black. Each as brightness, blue and red, and as it has to look.
const BARS: [([u8; 3], u32); 8] = [
    ([235, 128, 128], 0xFFFF_FFFF),
    ([210, 16, 146], 0xFFFF_FF00),
    ([170, 166, 16], 0xFF00_FFFF),
    ([145, 54, 34], 0xFF00_FF00),
    ([106, 202, 222], 0xFFFF_00FF),
    ([81, 90, 240], 0xFFFF_0000),
    ([41, 240, 110], 0xFF00_00FF),
    ([16, 128, 128], 0xFF00_0000),
];

/// Whether two pixels are the same but for what is lost by rounding.
fn is_near(one: u32, other: u32, most: u8) -> bool {
    one.to_be_bytes().into_iter().zip(other.to_be_bytes()).all(|(one, other)| one.abs_diff(other) <= most)
}

#[test]
fn the_colours_of_the_bars() {
    let across = SMALL.0 as usize;
    let row: Vec<[u8; 3]> = BARS.iter().flat_map(|bar| [bar.0; 2]).collect();
    let yuy2: Vec<u8> = row.chunks(2).flat_map(|two| [two[0][0], two[0][1], two[1][0], two[0][2]]).collect::<Vec<_>>().repeat(SMALL.1 as usize);
    let brightness = row.iter().map(|pixel| pixel[0]).collect::<Vec<_>>().repeat(SMALL.1 as usize);
    let colours = row.chunks(2).flat_map(|two| [two[0][1], two[0][2]]).collect::<Vec<_>>().repeat(SMALL.1 as usize / 2);
    for (form, bytes) in [(Form::Yuy2, yuy2), (Form::Nv12, [brightness, colours].concat())] {
        let picture = draw(form, SMALL, &bytes, vec![7; 3]).unwrap();
        assert_eq!((picture.width, picture.height, picture.pixels.len()), (16, 8, 128));
        for (at, &pixel) in picture.pixels.iter().enumerate() {
            assert!(is_near(pixel, BARS[at % across / 2].1, 3), "{form:?}: {pixel:#010x} at {at}");
        }
        // Neither more nor less than a picture.
        for length in [0, bytes.len() - 1, bytes.len() + 1] {
            let other: Vec<u8> = bytes.iter().copied().chain([0]).take(length).collect();
            assert_eq!(draw(form, SMALL, &other, Vec::new()), Err(PictureError::Unknown));
        }
    }
}

/// Every brightness with every colour: nothing leaves the range of a byte.
#[test]
fn every_colour() {
    let mut pixels = Vec::new();
    for blue in 0..=255u8 {
        let bytes: Vec<u8> = (0..=255u8).flat_map(|red| [0, 100, 128, 235, 255, 16].into_iter().flat_map(move |bright| [bright, blue, bright, red])).collect();
        let size = (bytes.len() as u32 / 2, 1);
        let picture = draw(Form::Yuy2, size, &bytes, pixels).unwrap();
        for (pixel, yuv) in picture.pixels.iter().zip(bytes.chunks(4).flat_map(|two| [two; 2])) {
            let [y, u, v] = [yuv[0], yuv[1], yuv[3]].map(f64::from);
            let grey = 1.164_383 * (y - 16.0);
            let rgb = [grey + 1.596_027 * (v - 128.0), grey - 0.391_762 * (u - 128.0) - 0.812_968 * (v - 128.0), grey + 2.017_232 * (u - 128.0)];
            for (exact, byte) in rgb.into_iter().zip(&pixel.to_be_bytes()[1..]) {
                assert!((exact.clamp(0.0, 255.0) - f64::from(*byte)).abs() < 1.6, "{yuv:?} is {pixel:#010x}");
            }
        }
        pixels = picture.pixels;
    }
}

#[test]
fn photographs() {
    let size = (61, 45);
    let agreed = agreed(Form::Mjpeg, size);
    let mut assembler = Assembler::new(&agreed);
    let sent = vec![PHOTOGRAPH.to_vec(), [PHOTOGRAPH, &[0; 100]].concat(), PHOTOGRAPH.to_vec()];
    let came = received(&mut assembler, &stream(&sent));
    assert_eq!(came, sent);
    let expected = duffos_picture::decode(PHOTOGRAPH, duffos_picture::Size { width: 100, height: 100 }).unwrap();
    for photograph in &came {
        assert_eq!(draw(Form::Mjpeg, size, photograph, Vec::new()).as_ref(), Ok(&expected));
    }
    // One that leaves out the mark at the end does so always, and all the rest is there.
    let open = vec![PHOTOGRAPH[..PHOTOGRAPH.len() - 2].to_vec(); 3];
    let came = received(&mut Assembler::new(&agreed), &stream(&open));
    assert_eq!(came, open);
    assert_eq!(draw(Form::Mjpeg, size, &came[0], Vec::new()).as_ref(), Ok(&expected));
    // If it is missing in one of many, nobody has noticed that its last packets were lost.
    let (mut assembler, mut packets) = (Assembler::new(&agreed), stream(&vec![PHOTOGRAPH.to_vec(); 3]));
    let in_each = packets.len() / 3;
    packets.remove(2 * in_each - 1);
    assert_eq!((received(&mut assembler, &packets).len(), assembler.counts()), (2, (2, 1)));
    // Without its beginning it is none, and one that is larger than was agreed on is not drawn.
    let (mut assembler, packets) = (Assembler::new(&agreed), stream(&sent));
    assert_eq!(received(&mut assembler, &packets[1..]).len(), 2);
    assert!(matches!(draw(Form::Mjpeg, (32, 32), PHOTOGRAPH, Vec::new()), Err(PictureError::TooLarge(_))));
    assert!(draw(Form::Mjpeg, size, &PHOTOGRAPH[2..], Vec::new()).is_err());
}

#[test]
fn every_length_and_every_bit_of_a_photograph() {
    for length in 0..PHOTOGRAPH.len() {
        if let Ok(picture) = draw(Form::Mjpeg, (61, 45), &PHOTOGRAPH[..length], Vec::new()) {
            assert_eq!(picture.pixels.len(), 61 * 45);
        }
    }
    for bit in 0..PHOTOGRAPH.len() * 8 {
        let mut damaged = PHOTOGRAPH.to_vec();
        damaged[bit / 8] ^= 1 << (bit % 8);
        if let Ok(picture) = draw(Form::Mjpeg, (61, 45), &damaged, Vec::new()) {
            assert!(picture.width <= 64 && picture.height <= 48);
            assert_eq!(picture.pixels.len() as u32, picture.width * picture.height);
        }
    }
}
