//! What cameras say about themselves, whole and damaged, and agreeing with them.

use duffos_kcore::usb::Speed;
use duffos_uvc::{Agreed, Bulk, Camera, Form, Intervals, MOST_PIXELS, MOST_SIDE, Pieces, Refusal, Way, agree, per_second, read};

use super::played::*;

fn usual() -> Camera {
    read(&usual_camera(), PICTURES, Speed::High).expect("it is a camera")
}

#[test]
fn a_usual_camera() {
    let camera = usual();
    assert_eq!((camera.interface, camera.version, camera.bulk), (PICTURES, 0x0100, None));
    let modes: Vec<_> = camera.modes.iter().map(|mode| (mode.format, mode.frame, mode.form, mode.size, mode.per_second())).collect();
    assert_eq!(modes, [
        (1, 1, Form::Yuy2, (640, 480), 30),
        (1, 2, Form::Yuy2, (320, 240), 30),
        (1, 3, Form::Yuy2, (1280, 720), 10),
        (2, 1, Form::Mjpeg, (1280, 720), 30),
        (2, 2, Form::Mjpeg, (640, 480), 30),
    ]);
    let settings: Vec<_> = camera.settings.iter().map(|setting| (setting.number, setting.packet_bytes, setting.packets_per_second)).collect();
    assert_eq!(settings, [(1, 128, 8000), (2, 1024, 8000), (3, 3072, 8000)]);
    assert!(camera.others.is_empty());
    assert_eq!(camera.sizes(), [(1280, 720), (640, 480), (320, 240)]);
    assert_eq!(camera.usual_size(), Some((640, 480)));
    // The one that moves more, and of two that do the same the one that is drawn quickly.
    assert_eq!(camera.best((1280, 720)).map(|mode| mode.form), Some(Form::Mjpeg));
    assert_eq!(camera.best((640, 480)).map(|mode| mode.form), Some(Form::Yuy2));
    assert_eq!(camera.best((800, 600)), None);
    let order: Vec<_> = camera.to_try((1280, 720)).iter().map(|mode| (mode.size.0, mode.form)).collect();
    assert_eq!(order, [(1280, Form::Mjpeg), (1280, Form::Yuy2), (640, Form::Yuy2), (640, Form::Mjpeg), (320, Form::Yuy2)]);
    let order: Vec<_> = camera.to_try((320, 240)).iter().map(|mode| mode.size.0).collect();
    assert_eq!(order, [320]);
}

#[test]
fn what_is_no_camera() {
    let bytes = usual_camera();
    assert_eq!(read(&bytes, 0, Speed::High), None, "that one controls it");
    assert_eq!(read(&bytes, 7, Speed::High), None);
    assert_eq!(read(&[], PICTURES, Speed::High), None);
    // A screen: the pictures go to it.
    let screen = configuration(&[interface(PICTURES, 0, 1, 2), vec![9, 0x24, 2, 0, 0, 0, 1, 1, 0], endpoint(1, 2, 512, 0)]);
    assert_eq!(read(&screen, PICTURES, Speed::High), None);
    let backwards = configuration(&[interface(PICTURES, 0, 1, 2), input_header(1, 0x01), endpoint(1, 2, 512, 0)]);
    assert_eq!(read(&backwards, PICTURES, Speed::High), None);
}

#[test]
fn forms_that_nobody_reads_have_a_name() {
    let mut h264_by_number = uncompressed(1, b"H264");
    h264_by_number[2] = 0x10;
    let mut odd = uncompressed(3, b"YUY2");
    // The letters are right, and what they end with is not.
    odd[20] ^= 1;
    let bytes = configuration(&[
        interface(PICTURES, 0, 0, 2),
        input_header(4, ENDPOINT),
        h264_by_number,
        frame(0x11, 1, (640, 480), 1, &[333_333]),
        vec![5, 0x24, 0x13, 2, 1],
        odd,
        frame(5, 1, (640, 480), 1, &[333_333]),
        uncompressed(4, b"\x01\x02\x03\x04"),
        vec![5, 0x24, 0x0A, 5, 0],
        interface(PICTURES, 1, 1, 2),
        endpoint(ENDPOINT, 1, 1023, 1),
    ]);
    let camera = read(&bytes, PICTURES, Speed::Full).expect("it is a camera");
    assert!(camera.modes.is_empty(), "{:?}", camera.modes);
    assert_eq!(camera.others, ["H264", "YUY2", "?", "MPEG-2"]);
    assert_eq!((camera.usual_size(), camera.sizes().len(), camera.to_try((640, 480)).len()), (None, 0, 0));
    // One packet a millisecond at this speed.
    assert_eq!((camera.settings[0].packet_bytes, camera.settings[0].packets_per_second), (1023, 1000));
}

#[test]
fn sizes_that_cannot_be_are_left_out() {
    let sizes = [(0, 480), (640, 0), (641, 480), (8193, 16), (8192, 4096), (65535, 65535), (640, 481), (4096, 3072)];
    let mut parts = vec![interface(PICTURES, 0, 1, 2), input_header(2, ENDPOINT), uncompressed(1, b"NV12")];
    parts.extend(sizes.iter().zip(1..).map(|(&size, index)| frame(5, index, size, 1, &[333_333])));
    // A photograph can have an odd side. The second with the same number is one too many.
    parts.extend([mjpeg(2), frame(7, 1, (641, 481), 1, &[333_333]), frame(7, 1, (320, 240), 1, &[333_333])]);
    // One of the other kind, and one that ends too early.
    parts.extend([frame(5, 2, (320, 240), 1, &[333_333]), vec![5, 0x24, 7, 3, 0]]);
    parts.push(endpoint(ENDPOINT, 2, 512, 0));
    let camera = read(&configuration(&parts), PICTURES, Speed::High).expect("it is a camera");
    let sizes: Vec<_> = camera.modes.iter().map(|mode| mode.size).collect();
    assert_eq!(sizes, [(4096, 3072), (641, 481)]);
    assert_eq!((camera.bulk, camera.settings.len()), (Some(Bulk { endpoint: ENDPOINT, packet_bytes: 512 }), 0));
    // Nothing is small, so the smallest it is.
    assert_eq!(camera.usual_size(), Some((641, 481)));
}

#[test]
fn intervals() {
    let read = |count, intervals: &[u32]| {
        let parts = [interface(PICTURES, 0, 1, 2), input_header(1, ENDPOINT), mjpeg(1), frame(7, 1, (64, 64), count, intervals), endpoint(ENDPOINT, 2, 512, 0)];
        let camera = read(&configuration(&parts), PICTURES, Speed::High).expect("it is a camera");
        camera.modes[0].clone()
    };
    // Sixty are not asked for if there are thirty, however exactly those are written.
    for thirty in [333_333, 333_334, 333_330] {
        assert_eq!(read(3, &[166_666, thirty, 666_666]).interval(), thirty);
    }
    assert_eq!(read(2, &[2_000_000, 1_000_000]).interval(), 1_000_000);
    assert_eq!(read(1, &[166_666]).interval(), 166_666);
    // Zeros are none, and fewer than it says do no harm.
    assert_eq!(read(3, &[0, 500_000]).intervals, Intervals::Each(vec![500_000]));
    // None at all: the one it likes best.
    assert_eq!(read(1, &[0]).intervals, Intervals::Each(vec![333_333]));
    assert_eq!(read(0, &[0, 0, 0]).intervals, Intervals::Each(vec![333_333]));
    // In steps, up to the last that there is.
    let between = |least, most, step| Intervals::Between { least, most, step };
    assert_eq!(read(0, &[100_000, 1_000_000, 0]).intervals, between(100_000, 1_000_000, 0));
    assert_eq!(between(100_000, 1_000_000, 0).at_least(333_333), 333_333);
    assert_eq!(between(100_000, 1_000_000, 100_000).at_least(333_333), 400_000);
    assert_eq!(between(100_000, 1_000_000, 100_000).at_least(5_000_000), 1_000_000);
    assert_eq!(between(100_000, 350_000, 100_000).at_least(340_000), 300_000);
    assert_eq!(between(500_000, 1_000_000, 100_000).at_least(333_333), 500_000);
    assert_eq!(between(1, u32::MAX, u32::MAX).at_least(2), 1);
    // The other way round.
    assert_eq!(read(0, &[500_000, 100_000, 1]).intervals, between(500_000, 500_000, 1));
    assert_eq!([333_333, 333_334, 2_000_000, 10_000_000, u32::MAX, 0].map(per_second), [30, 30, 5, 1, 1, 10_000_000]);
}

fn way(agreed: &Agreed) -> (u8, u16) {
    match agreed.way {
        Way::Packets(setting) => (setting.number, setting.packet_bytes),
        Way::Bulk { .. } => panic!("it has no bulk endpoint"),
    }
}

#[test]
fn agreeing() {
    let camera = usual();
    let mode = camera.best((640, 480)).expect("it has that");
    let mut played = Played { bytes: (614_400, 512), ..Played::default() };
    let agreed = agree(&camera, mode, &mut played).expect("it says yes to everything");
    assert_eq!((&agreed.mode, agreed.interval, agreed.picture_bytes), (mode, 333_333, 640 * 480 * 2));
    // The smallest packets that hold what it wants to send, and no more of the bus.
    assert_eq!(way(&agreed), (2, 1024));
    assert_eq!(played.asked, [(1, 0x0100, 26), (0x81, 0x0100, 26), (1, 0x0200, 26)]);
    assert_eq!(played.block[..8], [1, 0, 1, 1, 0x15, 0x16, 5, 0]);
    for (packet, setting) in [(0, 1), (128, 1), (129, 2), (1024, 2), (1025, 3), (3072, 3), (5000, 3), (u32::MAX, 3)] {
        played.bytes.1 = packet;
        assert_eq!(way(&agree(&camera, mode, &mut played).unwrap()).0, setting, "for packets of {packet} bytes");
    }
}

#[test]
fn a_camera_settles_for_something_else() {
    let camera = usual();
    let mode = camera.best((640, 480)).expect("it has that");
    let agreed = |says| agree(&camera, mode, &mut Played { says, bytes: (1, 1), ..Played::default() }).unwrap();
    let smaller = agreed(vec![(2, vec![1, 2]), (4, vec![0x40, 0x42, 0x0F, 0])]);
    assert_eq!((smaller.mode.size, smaller.interval, smaller.picture_bytes), ((320, 240), 1_000_000, 320 * 240 * 2));
    // Something that it does not have, and no interval: it was not listening.
    let nothing = agreed(vec![(2, vec![9, 9, 0, 0, 0, 0])]);
    assert_eq!((nothing.mode.size, nothing.interval), ((640, 480), 333_333));
    // How long a photograph can get, it may say; but not that it is longer than any, or that it is
    // next to nothing.
    for (says, bytes) in [(0, 640 * 480 * 2), (2_000_000, 2_000_000), (u32::MAX, MOST_PIXELS as usize * 2)] {
        assert_eq!(agreed(vec![(2, vec![2, 2]), (18, u32::to_le_bytes(says).to_vec())]).picture_bytes, bytes);
    }
}

#[test]
fn the_length_of_the_block() {
    let mut camera = usual();
    let mode = camera.modes[0].clone();
    for (version, lengths) in [(0x0100, [26, 48, 34]), (0x010A, [26, 48, 34]), (0x0110, [34, 26, 48]), (0x0150, [48, 34, 26]), (0xFFFF, [48, 34, 26])] {
        camera.version = version;
        for length in lengths {
            let mut played = Played { takes: vec![length], bytes: (1, 1), ..Played::default() };
            assert!(agree(&camera, &mode, &mut played).is_ok());
            let tried: Vec<u16> = played.asked.iter().filter(|asked| (asked.0, asked.1) == (1, 0x0100)).map(|asked| asked.2).collect();
            let expected: Vec<u16> = lengths.into_iter().take_while(|&other| other != length).chain([length]).collect();
            assert_eq!(tried, expected, "version {version:#06x}");
        }
    }
    let mut played = Played { takes: vec![1], ..Played::default() };
    assert_eq!(agree(&camera, &mode, &mut played), Err(Refusal::NoAnswer));
    camera.settings.clear();
    assert_eq!(agree(&camera, &mode, &mut Played::default()), Err(Refusal::NoWay));
}

#[test]
fn over_a_bulk_endpoint() {
    let parts = [interface(PICTURES, 0, 1, 2), input_header(1, ENDPOINT), mjpeg(1), frame(7, 1, (640, 480), 1, &[333_333]), endpoint(ENDPOINT, 2, 512, 0)];
    let camera = read(&configuration(&parts), PICTURES, Speed::High).expect("it is a camera");
    for (says, most) in [(16384, 16384), (0, usize::MAX)] {
        let agreed = agree(&camera, &camera.modes[0], &mut Played { bytes: (0, says), ..Played::default() }).unwrap();
        assert_eq!(agreed.way, Way::Bulk(Pieces::new(Bulk { endpoint: ENDPOINT, packet_bytes: 512 }, most)));
    }
}

/// Whatever a camera says about itself: what is made of it has to be possible.
fn check(bytes: &[u8]) {
    for speed in [Speed::Full, Speed::High, Speed::Super] {
        for interface in [0, PICTURES] {
            let Some(camera) = read(bytes, interface, speed) else { continue };
            for mode in &camera.modes {
                let (width, height) = mode.size;
                assert!(width.max(height) <= MOST_SIDE && (1..=MOST_PIXELS).contains(&(width * height)));
                assert!(mode.interval() != 0 && mode.per_second() != 0);
                assert_eq!(camera.to_try(mode.size)[0].size, mode.size);
                let mut played = Played { bytes: (77, 77), ..Played::default() };
                match agree(&camera, mode, &mut played) {
                    Ok(agreed) => assert!((1..=MOST_PIXELS as usize * 2).contains(&agreed.picture_bytes)),
                    Err(refusal) => assert_eq!(refusal, Refusal::NoWay),
                }
            }
            assert!(camera.settings.iter().all(|setting| setting.packet_bytes != 0 && setting.packets_per_second != 0));
            assert_eq!(camera.usual_size().is_some(), !camera.modes.is_empty());
        }
    }
}

#[test]
fn every_length_and_every_bit() {
    let bytes = usual_camera();
    for length in 0..=bytes.len() {
        check(&bytes[..length]);
    }
    for at in 0..bytes.len() {
        for bit in 0..8 {
            let mut damaged = bytes.clone();
            damaged[at] ^= 1 << bit;
            check(&damaged);
        }
        for byte in [0, 1, 2, 0x7F, 0x80, 0xFF] {
            let mut damaged = bytes.clone();
            damaged[at] = byte;
            check(&damaged);
            // One descriptor in the place of another, too.
            damaged.remove(at);
            check(&damaged);
        }
    }
}

#[test]
fn many_wrong_things_at_once() {
    let bytes = usual_camera();
    let mut number = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = || {
        number ^= number << 13;
        number ^= number >> 7;
        number ^= number << 17;
        number as usize
    };
    for _ in 0..20_000 {
        let mut damaged = bytes.clone();
        for _ in 0..1 + next() % 8 {
            let at = next() % damaged.len();
            damaged[at] = next() as u8;
        }
        check(&damaged);
    }
}
