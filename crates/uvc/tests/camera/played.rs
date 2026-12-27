//! Descriptors as a camera sends them, and a camera that answers requests.

use duffos_kcore::usb::Setup;
use duffos_uvc::Wire;

/// The interface that the pictures come over, and its endpoint.
pub const PICTURES: u8 = 1;
pub const ENDPOINT: u8 = 0x81;

fn with_length(mut bytes: Vec<u8>) -> Vec<u8> {
    bytes.insert(0, bytes.len() as u8 + 1);
    bytes
}

pub fn interface(number: u8, setting: u8, endpoints: u8, subclass: u8) -> Vec<u8> {
    vec![9, 4, number, setting, endpoints, 0x0E, subclass, 0, 0]
}

/// What stands behind the interface that controls the camera.
pub fn control_header(version: u16) -> Vec<u8> {
    let version = version.to_le_bytes();
    with_length(vec![0x24, 1, version[0], version[1], 13, 0, 0x80, 0x8D, 0x5B, 0, 1, PICTURES])
}

pub fn input_header(formats: u8, endpoint: u8) -> Vec<u8> {
    with_length(vec![0x24, 1, formats, 0, 0, endpoint, 0, 2, 0, 0, 0, 1, 0])
}

pub fn uncompressed(index: u8, name: &[u8; 4]) -> Vec<u8> {
    let mut bytes = vec![0x24, 4, index, 1];
    bytes.extend(name);
    bytes.extend([0, 0, 0x10, 0, 0x80, 0, 0, 0xAA, 0, 0x38, 0x9B, 0x71, 16, 1, 0, 0, 0, 0]);
    with_length(bytes)
}

pub fn mjpeg(index: u8) -> Vec<u8> {
    with_length(vec![0x24, 6, index, 1, 1, 1, 0, 0, 0, 0])
}

/// A size of a form: `kind` is 5 behind an uncompressed one and 7 behind photographs.
pub fn frame(kind: u8, index: u8, (width, height): (u16, u16), count: u8, intervals: &[u32]) -> Vec<u8> {
    let mut bytes = vec![0x24, kind, index, 0];
    bytes.extend(width.to_le_bytes());
    bytes.extend(height.to_le_bytes());
    let most = (u32::from(width) * u32::from(height)).saturating_mul(2);
    for number in [1, 1, most, 333_333] {
        bytes.extend(u32::to_le_bytes(number));
    }
    bytes.push(count);
    bytes.extend(intervals.iter().flat_map(|interval| interval.to_le_bytes()));
    with_length(bytes)
}

pub fn endpoint(address: u8, attributes: u8, bytes: u16, interval: u8) -> Vec<u8> {
    let bytes = bytes.to_le_bytes();
    vec![7, 5, address, attributes, bytes[0], bytes[1], interval]
}

/// The whole: the header of the configuration, and these behind it.
pub fn configuration(parts: &[Vec<u8>]) -> Vec<u8> {
    let parts = parts.concat();
    let total = (parts.len() as u16 + 9).to_le_bytes();
    [&[9, 2, total[0], total[1], 2, 1, 0, 0x80, 250][..], &parts].concat()
}

/// A camera as many are: version 1.0, photographs and YUY2, and three settings.
pub fn usual_camera() -> Vec<u8> {
    let thirty_and_less = [333_333, 666_666, 2_000_000];
    configuration(&[
        vec![8, 11, 0, 2, 0x0E, 3, 0, 0],
        interface(0, 0, 0, 1),
        control_header(0x0100),
        interface(PICTURES, 0, 0, 2),
        input_header(2, ENDPOINT),
        uncompressed(1, b"YUY2"),
        frame(5, 1, (640, 480), 3, &thirty_and_less),
        frame(5, 2, (320, 240), 3, &thirty_and_less),
        frame(5, 3, (1280, 720), 1, &[1_000_000]),
        mjpeg(2),
        frame(7, 1, (1280, 720), 1, &[333_333]),
        frame(7, 2, (640, 480), 0, &[166_666, 2_000_000, 166_667]),
        vec![6, 0x24, 0x0D, 1, 1, 4],
        interface(PICTURES, 1, 1, 2),
        endpoint(ENDPOINT, 5, 128, 1),
        interface(PICTURES, 2, 1, 2),
        endpoint(ENDPOINT, 5, 1024, 1),
        interface(PICTURES, 3, 1, 2),
        endpoint(ENDPOINT, 5, 1024 | 2 << 11, 1),
    ])
}

/// A camera that answers what it is told to.
#[derive(Default)]
pub struct Played {
    /// The block that it has been told last.
    pub block: Vec<u8>,
    /// What it answers instead, from its beginning on.
    pub says: Vec<(usize, Vec<u8>)>,
    /// The lengths of a block that it takes. All if there are none.
    pub takes: Vec<u16>,
    /// The bytes of a picture, and those of a packet, that it speaks of.
    pub bytes: (u32, u32),
    /// Every request: its number, its value and its length.
    pub asked: Vec<(u8, u16, u16)>,
}

impl Wire for Played {
    fn ask(&mut self, setup: Setup, answer: &mut [u8]) -> Option<usize> {
        assert_eq!((setup.request_type, setup.index, usize::from(setup.length)), (0xA1, PICTURES.into(), answer.len()));
        self.asked.push((setup.request, setup.value, setup.length));
        let mut block = self.block.clone();
        block[18..22].copy_from_slice(&self.bytes.0.to_le_bytes());
        block[22..26].copy_from_slice(&self.bytes.1.to_le_bytes());
        for (at, says) in &self.says {
            block[*at..at + says.len()].copy_from_slice(says);
        }
        answer.copy_from_slice(&block);
        Some(block.len())
    }

    fn tell(&mut self, setup: Setup, data: &[u8]) -> bool {
        assert_eq!((setup.request_type, setup.index, usize::from(setup.length)), (0x21, PICTURES.into(), data.len()));
        self.asked.push((setup.request, setup.value, setup.length));
        self.block = data.to_vec();
        self.takes.is_empty() || self.takes.contains(&setup.length)
    }
}
