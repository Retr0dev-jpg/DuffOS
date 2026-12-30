//! Pictures that other programs have made (samples/make.py), read here: what is to
//! be seen in them, and that a damaged one is an error or a picture, and nothing
//! else.

use std::fs;
use std::path::PathBuf;

use duffos_fs::crc::Crc32;
use duffos_picture::{Animation, Format, Picture, PictureError, Size, decode, decode_to_fit, decode_while, probe};

/// Larger than every sample.
const LIMIT: Size = Size { width: 1000, height: 1000 };

const WIDTH: u32 = 37;
const HEIGHT: u32 = 29;
const SIZE: Size = Size { width: WIDTH, height: HEIGHT };

fn sample(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/samples").join(name);
    fs::read(path).unwrap_or_else(|error| panic!("{name}: {error}"))
}

/// The names of all samples but those that show what is in another one, and the
/// large ones.
fn names() -> Vec<String> {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/samples");
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| [".png", ".jpg", ".gif", ".bmp"].iter().any(|end| name.ends_with(end)))
        .filter(|name| !name.ends_with(".seen.png") && !name.starts_with("plain"))
        .collect();
    names.sort();
    assert!(names.len() > 70, "{}", names.len());
    names
}

// The formulas of samples/make.py.

fn level(x: u32, y: u32) -> u32 {
    x * 7 + y * 3
}

fn pixel(x: u32, y: u32) -> [u8; 4] {
    [level(x, y) as u8, (x * y) as u8, ((x ^ y) * 4) as u8, (x * 9 + y * 5) as u8]
}

fn color(index: u32) -> [u8; 4] {
    [(index * 37) as u8, (index * 91) as u8, (index * 151) as u8, 255]
}

fn grey(value: u32) -> [u8; 4] {
    [value as u8, value as u8, value as u8, 255]
}

fn opaque([red, green, blue, _]: [u8; 4]) -> [u8; 4] {
    [red, green, blue, 255]
}

/// The colour of a pixel nothing is seen of has no meaning.
fn seen(pixel: u32) -> u32 {
    if pixel >> 24 == 0 { 0 } else { pixel }
}

/// Reads a sample and looks at every pixel of it.
fn check(name: &str, size: Size, expected: impl Fn(u32, u32) -> [u8; 4]) {
    let picture = decode(&sample(name), LIMIT).unwrap_or_else(|error| panic!("{name}: {error}"));
    compare(name, &picture, size, expected);
}

fn compare(name: &str, picture: &Picture, size: Size, expected: impl Fn(u32, u32) -> [u8; 4]) {
    assert_eq!(picture.size(), size, "{name}");
    assert_eq!(picture.pixels.len() as u64, size.pixels(), "{name}");
    for (index, &pixel) in picture.pixels.iter().enumerate() {
        let (x, y) = (index as u32 % size.width, index as u32 / size.width);
        let [red, green, blue, cover] = expected(x, y);
        let expected = u32::from_be_bytes([cover, red, green, blue]);
        assert_eq!(seen(pixel), seen(expected), "{name}, {x} from the left and {y} from the top: {pixel:08X}, not {expected:08X}");
    }
}

#[test]
fn a_png_of_every_kind_shows_what_was_written() {
    for end in ["", "-interlaced"] {
        for bits in [1, 2, 4, 8] {
            let most = (1 << bits) - 1;
            check(&format!("gray{bits}{end}.png"), SIZE, |x, y| grey((level(x, y) & most) * 255 / most));
        }
        let covered = |x, y| {
            let [value, _, _, cover] = pixel(x, y);
            [value, value, value, cover]
        };
        for bits in [8, 16] {
            check(&format!("graya{bits}{end}.png"), SIZE, covered);
            check(&format!("rgb{bits}{end}.png"), SIZE, |x, y| opaque(pixel(x, y)));
            check(&format!("rgba{bits}{end}.png"), SIZE, pixel);
        }
        check(&format!("gray16{end}.png"), SIZE, |x, y| grey(level(x, y)));
    }
    for bits in [1, 2, 4, 8] {
        let count = (1 << bits).min(100);
        check(&format!("palette{bits}.png"), SIZE, |x, y| color(level(x, y) % count));
        check(&format!("palette{bits}-cover.png"), SIZE, |x, y| {
            let index = level(x, y) % count;
            let [red, green, blue, _] = color(index);
            [red, green, blue, if index < 5 { 255 - 40 * index as u8 } else { 255 }]
        });
    }
}

#[test]
fn a_png_with_a_colour_that_is_none_has_holes() {
    check("gray8-hole.png", SIZE, |x, y| if level(x, y) & 255 == 21 { [0; 4] } else { grey(level(x, y)) });
    let hole = opaque(pixel(5, 4));
    check("rgb8-hole.png", SIZE, |x, y| if opaque(pixel(x, y)) == hole { [0; 4] } else { opaque(pixel(x, y)) });
}

#[test]
fn what_else_is_in_a_png_changes_nothing() {
    // Texts, a profile, and the pictures that come behind the first one.
    check("rgb8-more.png", SIZE, |x, y| opaque(pixel(x, y)));
    check("moving.png", SIZE, |x, y| opaque(pixel(x, y)));
}

#[test]
fn a_bmp_of_every_version_shows_what_was_written() {
    check("v2-1.bmp", SIZE, |x, y| grey((level(x, y) & 1) * 255));
    check("v3-4.bmp", SIZE, |x, y| grey((level(x, y) & 15) * 17));
    check("v3-8.bmp", SIZE, |x, y| grey(level(x, y)));
    check("v3-8-runs.bmp", SIZE, |x, y| grey((level(x / 5, y) & 15) * 17));
    check("v3-24.bmp", SIZE, |x, y| opaque(pixel(x, y)));
    check("v5-24.bmp", SIZE, |x, y| opaque(pixel(x, y)));
    check("v5-32.bmp", SIZE, pixel);
    check("os2-4.bmp", SIZE, |x, y| color(level(x, y) & 15));
    check("ce-2.bmp", SIZE, |x, y| color(level(x, y) & 3));
    check("downwards-8.bmp", SIZE, |x, y| color(level(x, y) % 100));
    check("wrong-place.bmp", SIZE, |x, y| color(level(x, y) & 255));

    // Five bits, or six, stretched to the 255 of eight.
    let part = |value: u8, bits: u32| {
        let most = (1 << bits) - 1;
        ((2 * 255 * (u32::from(value) >> (8 - bits)) + most) / (2 * most)) as u8
    };
    for (name, green_bits) in [("ffmpeg-555.bmp", 5), ("ffmpeg-565.bmp", 6)] {
        check(name, SIZE, |x, y| {
            let [red, green, blue, _] = pixel(x, y);
            [part(red, 5), part(green, green_bits), part(blue, 5), 255]
        });
    }
}

#[test]
fn a_bmp_in_runs_can_have_gaps() {
    check("runs-4.bmp", SIZE, |x, y| {
        color(match x {
            _ if !(HEIGHT - 1 - y).is_multiple_of(4) => 0,
            0..=6 => 1 + x % 2,
            12..=20 => 3 + x - 12,
            _ => 0,
        })
    });
}

#[test]
fn a_gif_shows_what_was_written() {
    check("still.gif", SIZE, |x, y| color(level(x, y) % 100));
    check("interlaced.gif", SIZE, |x, y| match level(x, y) % 100 {
        21 => [0; 4],
        index => color(index),
    });
    // The sheet is as large as its picture needs it.
    check("small-sheet.gif", Size { width: 42, height: 31 }, |x, y| if x < 2 || y < 1 { [0; 4] } else { [255, 0, 0, 255] });
}

/// All pictures of a GIF with their times, up to a number.
fn all(bytes: &[u8], most: usize) -> Result<Vec<(Picture, u32)>, PictureError> {
    let mut animation = Animation::open(bytes, LIMIT)?;
    let mut pictures = Vec::new();
    while pictures.len() < most
        && let Some((picture, ms)) = animation.next_picture()
    {
        pictures.push((picture.clone(), ms));
    }
    Ok(pictures)
}

#[test]
fn a_gif_moves() {
    const SHEET: Size = Size { width: 40, height: 30 };
    const COLORS: [[u8; 4]; 4] = [[0; 4], [255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]];
    // What make.py has written: left, top, width, height, colour, whether there is
    // a hole in it; and the time that is expected.
    let frames = [
        ([0, 0, 40, 30], 1, false, 100),
        ([5, 5, 20, 12], 2, true, 50),
        ([10, 10, 28, 18], 3, true, 100),
        ([0, 0, 9, 9], 2, false, 70),
        ([20, 3, 40, 40], 1, true, 100),
        ([2, 20, 6, 6], 3, false, 3000),
    ];
    // Whether the picture with this number is at a place; one with a hole is not
    // in the hole.
    let lies = |number: usize, x: u32, y: u32| {
        let ([left, top, width, height], _, hole, _) = frames[number];
        let within = |from: u32, to: u32, x: u32, y: u32, bottom: u32, top: u32| (from..to).contains(&x) && (top..bottom).contains(&y);
        let whole = within(left, left + width, x, y, top + height, top);
        let empty = within(left + width / 4, left + width / 2 + 1, x, y, top + height / 2 + 1, top + height / 4);
        (whole, whole && !(hole && empty))
    };
    // The third one is undone. The fourth and the fifth leave nothing where they
    // were, the hole of the fifth included.
    let expected = |number: usize, x: u32, y: u32| {
        let mut shown = 0;
        for before in 0..=number {
            if lies(before, x, y).1 {
                shown = frames[before].1;
            }
            if before < number && before == 2 && lies(before, x, y).1 {
                shown = if lies(1, x, y).1 { frames[1].1 } else { frames[0].1 };
            }
            if before < number && matches!(before, 3 | 4) && lies(before, x, y).0 {
                shown = 0;
            }
        }
        COLORS[shown]
    };

    let pictures = all(&sample("moving.gif"), 100).unwrap();
    // Once, and two times more.
    assert_eq!(pictures.len(), 3 * frames.len());
    for (index, (picture, ms)) in pictures.iter().enumerate() {
        let number = index % frames.len();
        compare(&format!("moving.gif, {index}"), picture, SHEET, |x, y| expected(number, x, y));
        assert_eq!(*ms, frames[number].3, "{index}");
    }
    assert_eq!(decode(&sample("moving.gif"), LIMIT).unwrap(), pictures[0].0);
}

#[test]
fn a_gif_moves_as_often_as_it_says() {
    let count = |name: &str, most: usize| all(&sample(name), most).unwrap().len();
    assert_eq!(count("once.gif", 1000), 2);
    assert_eq!(count("endless.gif", 1000), 1000);
    // A single picture does not move.
    assert_eq!(count("still.gif", 1000), 1);

    // The last one stays, however often it is asked.
    let mut animation = Animation::open(sample("once.gif"), LIMIT).unwrap();
    assert!(animation.next_picture().is_some() && animation.next_picture().is_some());
    assert!(animation.next_picture().is_none() && animation.next_picture().is_none());
    // They can be seen once more, from whichever of them on.
    animation.rewind();
    let mut again = Vec::new();
    while let Some((picture, ms)) = animation.next_picture() {
        again.push((picture.clone(), ms));
    }
    assert_eq!(again, all(&sample("once.gif"), 10).unwrap());
    let mut animation = Animation::open(sample("moving.gif"), LIMIT).unwrap();
    let first = animation.next_picture().map(|(picture, ms)| (picture.clone(), ms));
    assert!(animation.next_picture().is_some());
    animation.rewind();
    assert_eq!(animation.next_picture().map(|(picture, ms)| (picture.clone(), ms)), first);

    // One that ends in its second picture shows the first one.
    let mut cut = sample("endless.gif");
    cut.truncate(cut.len() - 5);
    assert_eq!(all(&cut, 1000).unwrap().len(), 1);
}

#[test]
fn a_gif_says_whether_it_moves() {
    for name in names().iter().filter(|name| name.ends_with(".gif")) {
        let bytes = sample(name);
        let animation = Animation::open(&bytes, LIMIT).unwrap();
        assert_eq!(animation.moves(), all(&bytes, 2).unwrap().len() > 1, "{name}");
        assert!(animation.into_picture() == decode(&bytes, LIMIT).unwrap(), "{name}");
    }
}

#[test]
fn a_jpeg_shows_what_other_programs_show() {
    let mut count = 0;
    for name in names().iter().filter(|name| name.ends_with(".jpg") && *name != "lossless.jpg") {
        let ours = decode(&sample(name), LIMIT).unwrap_or_else(|error| panic!("{name}: {error}"));
        // The standard leaves room for rounding, and two programs may differ by a
        // little. This one and libjpeg-turbo do not.
        let theirs = decode(&sample(&name.replace(".jpg", ".seen.png")), LIMIT).unwrap();
        assert!(ours == theirs, "{name}");
        count += 1;
    }
    assert!(count > 20, "{count}");
    // One that lies on its side is as high as it was wide.
    assert_eq!(probe(&sample("turned-3.jpg")).unwrap().1, Size { width: 24, height: 16 });
    assert_eq!(probe(&sample("turned-6.jpg")).unwrap().1, Size { width: 16, height: 24 });
}

/// Reads as much of a picture as this limit has room for.
fn to_fit(bytes: &[u8], limit: Size) -> Result<(Picture, u32), PictureError> {
    decode_to_fit(bytes, limit, &mut || true)
}

/// The picture with its sides divided: each pixel is the mean of a square.
fn divided(whole: &Picture, by: u32) -> Picture {
    let size = whole.size().divided(by);
    let mut pixels = Vec::new();
    for (top, left) in (0..size.height).flat_map(|y| (0..size.width).map(move |x| (y * by, x * by))) {
        let rows = top..whole.height.min(top + by);
        let square: Vec<[u8; 4]> = rows
            .flat_map(|y| (left..whole.width.min(left + by)).map(move |x| whole.pixels[(y * whole.width + x) as usize].to_be_bytes()))
            .collect();
        let count = square.len() as u32;
        pixels.push(u32::from_be_bytes([0, 1, 2, 3].map(|part| ((square.iter().map(|pixel| u32::from(pixel[part])).sum::<u32>() + count / 2) / count) as u8)));
    }
    Picture { width: size.width, height: size.height, pixels }
}

/// How far two pictures of one size are apart, in light: the mean of all pixels, of 255.
fn apart(one: &Picture, other: &Picture) -> u32 {
    let light = |pixel: &u32| {
        let [_, red, green, blue] = pixel.to_be_bytes().map(u32::from);
        (77 * red + 150 * green + 29 * blue) / 256
    };
    one.pixels.iter().zip(&other.pixels).map(|(one, other)| light(one).abs_diff(light(other))).sum::<u32>() / one.pixels.len() as u32
}

#[test]
fn a_photograph_is_read_in_the_largest_size_there_is_room_for() {
    for name in names().iter().filter(|name| *name != "lossless.jpg") {
        let bytes = sample(name);
        let whole = decode(&bytes, LIMIT).unwrap();
        let size = whole.size();
        assert!(to_fit(&bytes, size) == Ok((whole.clone(), 1)), "{name}");
        let less = Size { width: size.width - 1, ..size };
        if !name.ends_with(".jpg") {
            assert_eq!(to_fit(&bytes, less), Err(PictureError::TooLarge(size)), "{name}");
            continue;
        }
        // What lies on its side has whole squares only, so it makes no difference from which
        // side they are counted.
        assert!(!name.starts_with("turned") || size.width.is_multiple_of(8) && size.height.is_multiple_of(8));
        for by in [2, 4, 8] {
            let expected = divided(&whole, by);
            let limits = [size.divided(by), size.divided(by / 2)].map(|limit| Size { width: limit.width, height: size.divided(by).height });
            for limit in limits {
                let (picture, divided) = to_fit(&bytes, limit).unwrap();
                assert_eq!((picture.size(), divided), (expected.size(), by), "{name}");
                // It is made smaller before its colours are put together, so there is a little
                // between it and the mean of the pixels. The colours may be less fine.
                // In one of these the light is less fine as well.
                let most = if name == "odd-grid.jpg" { 6 } else { 3 };
                assert!(apart(&picture, &expected) <= most, "{name}, 1/{by}: {}", apart(&picture, &expected));
            }
        }
        let least = size.divided(8);
        assert_eq!(to_fit(&bytes, Size { width: least.width - 1, ..least }), Err(PictureError::TooLarge(size)), "{name}");
    }
}

#[test]
fn whoever_waits_for_a_smaller_picture_is_asked_as_well() {
    for name in ["plain.jpg", "plain-steps.jpg", "plain-turned.jpg"] {
        let bytes = sample(name);
        let limit = probe(&bytes).unwrap().1.divided(2);
        let mut asked = 0;
        assert!(decode_to_fit(&bytes, limit, &mut || {
            asked += 1;
            true
        })
        .is_ok());
        assert!(asked >= 5, "{name}: {asked}");
        for most in 0..asked {
            let mut count = 0;
            let result = decode_to_fit(&bytes, limit, &mut || {
                count += 1;
                count <= most
            });
            assert_eq!((result, count), (Err(PictureError::Stopped), most + 1), "{name}");
        }
    }
}

#[test]
fn the_head_of_a_file_says_what_it_is() {
    for name in names() {
        let bytes = sample(&name);
        let expected = match &name[name.len() - 4..] {
            ".png" => Format::Png,
            ".jpg" => Format::Jpeg,
            ".gif" => Format::Gif,
            _ => Format::Bmp,
        };
        if name == "lossless.jpg" {
            assert_eq!(probe(&bytes), None);
            assert_eq!(decode(&bytes, LIMIT), Err(PictureError::NotSupported("a JPEG without loss")));
            continue;
        }
        let picture = decode(&bytes, LIMIT).unwrap();
        assert_eq!(probe(&bytes), Some((expected, picture.size())), "{name}");
        // It is all in the front.
        let front = if name == "444-steps.jpg" { 10_000 } else { 1300 };
        assert_eq!(probe(&bytes[..bytes.len().min(front)]), Some((expected, picture.size())), "{name}");

        // One pixel more than allowed is too much, on either side.
        let Size { width, height } = picture.size();
        for limit in [Size { width: width - 1, height }, Size { width, height: height - 1 }] {
            assert_eq!(decode(&bytes, limit), Err(PictureError::TooLarge(picture.size())), "{name}");
        }
        assert_eq!(decode(&bytes, picture.size()), Ok(picture), "{name}");
    }
}

/// What came of a file that is not what was written: an error, or a picture that is
/// one.
fn sane(name: &str, bytes: &[u8]) -> Option<Picture> {
    let picture = decode(bytes, LIMIT);
    if bytes.starts_with(b"GIF") {
        let pictures = all(bytes, 50);
        assert_eq!(pictures.is_ok(), picture.is_ok(), "{name}");
        if let (Ok(pictures), Ok(picture)) = (pictures, &picture) {
            assert!(pictures[0].0 == *picture, "{name}");
        }
    }
    // The same file read smaller is an error or the same picture as well.
    if bytes.starts_with(b"\xFF\xD8") {
        let limit = picture.as_ref().map_or(LIMIT, Picture::size).divided(2);
        match (to_fit(bytes, limit), &picture) {
            (Ok((small, 2)), Ok(picture)) => assert_eq!(small.size(), picture.size().divided(2), "{name}"),
            (Ok(_), Err(PictureError::TooLarge(_))) | (Err(_), Err(_)) => {}
            (small, whole) => panic!("{name}: {:?}, and whole {:?}", small.map(|(small, by)| (small.size(), by)), whole.as_ref().map(Picture::size)),
        }
    }
    let picture = picture.ok()?;
    assert_eq!(picture.pixels.len() as u64, picture.size().pixels(), "{name}");
    assert!(picture.width <= LIMIT.width && picture.height <= LIMIT.height, "{name}");
    assert_eq!(probe(bytes).map(|(_, size)| size), Some(picture.size()), "{name}");
    Some(picture)
}

#[test]
fn a_picture_that_is_cut_off_is_an_error() {
    for name in names() {
        let bytes = sample(&name);
        let whole = decode(&bytes, LIMIT);
        let step = bytes.len().div_ceil(2000);
        let mut spared = 0;
        for end in (0..bytes.len()).rev().step_by(step) {
            // What is left may be all there is of the picture: some bytes behind it
            // only say that it is over.
            if let Some(picture) = sane(&name, &bytes[..end]) {
                assert!(Ok(&picture) == whole.as_ref(), "{name}, {end} of {} bytes", bytes.len());
                spared += 1;
            } else {
                assert!(
                    matches!(decode(&bytes[..end], LIMIT), Err(PictureError::Damaged(_) | PictureError::Unknown | PictureError::NotSupported(_))),
                    "{name}, {end} of {} bytes",
                    bytes.len()
                );
            }
        }
        let much = matches!(name.as_str(), "moving.png" | "moving.gif" | "endless.gif" | "once.gif");
        assert!(spared * step <= 20 || much, "{name} is whole without its last {spared} * {step} bytes");
    }
}

struct Numbers(u64);

impl Numbers {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) % limit as u64) as usize
    }
}

fn flip_bits(numbers: &mut Numbers, rounds: usize) {
    let (mut errors, mut pictures) = (0, 0);
    for name in names() {
        let bytes = sample(&name);
        let whole = decode(&bytes, LIMIT);
        for round in 0..rounds {
            let mut damaged = bytes.clone();
            let bit = numbers.below(8 * bytes.len());
            damaged[bit / 8] ^= 1 << (bit % 8);
            // In every second round the damage goes on, and half of that is in
            // front, where the sizes are.
            for _ in 0..if round % 2 == 0 { 0 } else { numbers.below(8) } {
                let most = if numbers.below(2) == 0 { bytes.len() } else { bytes.len().min(700) };
                damaged[numbers.below(most)] = [0, 1, 0x7F, 0x80, 0xFF, numbers.below(256) as u8][numbers.below(6)];
            }
            match sane(&name, &damaged) {
                Some(picture) => {
                    pictures += 1;
                    // A PNG has checksums. Only the name of the chunk with the holes
                    // is one that may be left out.
                    let holes = name.contains("hole") || name.contains("cover");
                    assert!(round % 2 == 1 || !name.ends_with(".png") || holes || Ok(picture) == whole, "{name}, bit {bit}");
                }
                None => errors += 1,
            }
        }
    }
    println!("{errors} errors and {pictures} pictures");
    assert!(errors > 0 && pictures > 0);
}

#[test]
fn a_picture_with_wrong_bits_is_an_error_or_a_picture() {
    flip_bits(&mut Numbers(911), 2000);
}

/// The same for as long as one likes to wait: about ten minutes.
#[test]
#[ignore = "takes about ten minutes"]
fn a_picture_with_wrong_bits_is_an_error_or_a_picture_for_a_long_time() {
    flip_bits(&mut Numbers(9_112_026), 100_000);
}

/// A PNG that says what the arguments say, with checksums that are right.
fn png(size: (u32, u32), rest: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
    let mut file = b"\x89PNG\r\n\x1A\n".to_vec();
    let head = [&size.0.to_be_bytes()[..], &size.1.to_be_bytes(), &[8, 0, 0, 0, 0]].concat();
    for (name, data) in [(b"IHDR", head.as_slice())].iter().chain(rest) {
        let mut crc = Crc32::new();
        crc.add(name.as_slice());
        crc.add(data);
        file.extend((data.len() as u32).to_be_bytes());
        file.extend(name.as_slice());
        file.extend(*data);
        file.extend(crc.value().to_be_bytes());
    }
    file
}

/// A BMP of 24 bits with a size and no pixels.
fn bmp(width: i32, height: i32) -> Vec<u8> {
    let numbers = [54, 40, width, height, 1 | 24 << 16, 0, 0, 0, 0, 0, 0];
    [b"BM\0\0\0\0\0\0\0\0".to_vec(), numbers.into_iter().flat_map(i32::to_le_bytes).collect()].concat()
}

#[test]
fn a_size_is_not_believed() {
    const EVERYTHING: Size = Size { width: u32::MAX, height: u32::MAX };
    // One row of one pixel, and no compression.
    let data = [0x78, 1, 1, 2, 0, 0xFD, 0xFF, 0, 0x55, 0, 0, 0, 0];
    let rest: [(&[u8; 4], &[u8]); 2] = [(b"IDAT", &data), (b"IEND", b"")];
    assert_eq!(decode(&png((1, 1), &rest), LIMIT).unwrap().pixels, [0xFF55_5555]);
    assert_eq!(decode(&png((0, 1), &rest), LIMIT), Err(PictureError::Damaged("it has no size")));
    let huge = decode(&png((1_000_000, 1_000_000), &rest), LIMIT);
    assert_eq!(huge, Err(PictureError::TooLarge(Size { width: 1_000_000, height: 1_000_000 })));
    // There is no limit and no computer for it.
    assert_eq!(decode(&png((u32::MAX, u32::MAX), &rest), EVERYTHING), Err(PictureError::NoMemory));
    // One that would fit, whose rows are not there. Whether they are missing or
    // black is not told apart by the crate that unpacks them, but here.
    assert_eq!(decode(&png((1, 2), &rest), LIMIT), Err(PictureError::Damaged("the data ends too early")));

    let ends = Err(PictureError::Damaged("the data ends too early"));
    assert_eq!(decode(&bmp(3, 1_000_000), EVERYTHING), ends);
    assert_eq!(decode(&bmp(i32::MAX, i32::MIN), EVERYTHING), ends);
    assert_eq!(decode(&bmp(-1, 1), EVERYTHING), Err(PictureError::Damaged("the data contradicts itself")));
    assert_eq!(decode(&bmp(1, 0), EVERYTHING), Err(PictureError::Damaged("it has no size")));
    // In runs nothing says how long the data has to be, so the memory decides.
    let mut runs = bmp(i32::MAX, i32::MAX);
    runs[28] = 8;
    runs[30] = 1;
    assert_eq!(decode(&runs, EVERYTHING), Err(PictureError::NoMemory));
}

#[test]
fn a_png_is_read_by_the_rules_of_png() {
    let data = [0x78, 1, 1, 2, 0, 0xFD, 0xFF, 0, 0x55, 0, 0, 0, 0];
    let read = |rest: &[(&[u8; 4], &[u8])]| decode(&png((1, 1), rest), LIMIT);
    let whole = Ok(vec![0xFF55_5555]);
    let pixels = |picture: Result<Picture, PictureError>| picture.map(|picture| picture.pixels);
    // In pieces of any length, and without an end.
    assert_eq!(pixels(read(&[(b"IDAT", &data[..3]), (b"IDAT", b""), (b"IDAT", &data[3..])])), whole);
    // What need not be known is passed over, what has to be known is not.
    assert_eq!(pixels(read(&[(b"teXt", b"?"), (b"IDAT", &data)])), whole);
    assert_eq!(read(&[(b"PICT", b"?"), (b"IDAT", &data)]), Err(PictureError::NotSupported("a PNG of a later kind")));
    // The pixels are together, or it is something else.
    let contradicts = Err(PictureError::Damaged("the data contradicts itself"));
    assert_eq!(read(&[(b"IDAT", &data[..3]), (b"tIME", b""), (b"IDAT", &data[3..])]), contradicts);
    assert_eq!(read(&[(b"IDAT", &data[2..]), (b"IEND", b"")]), contradicts);
    let ends = Err(PictureError::Damaged("the data ends too early"));
    assert_eq!(read(&[(b"IDAT", &data[..7])]), ends);
    assert_eq!(read(&[(b"IEND", b"")]), ends);
    assert_eq!(read(&[]), ends);

    let mut wrong = png((1, 1), &[(b"IDAT", &data)]);
    *wrong.last_mut().unwrap() ^= 1;
    assert_eq!(decode(&wrong, LIMIT), Err(PictureError::Damaged("a checksum is wrong")));
    // The mark for the last pixel is a colour like all others.
    for value in [0x5A, 0xA5] {
        let mut data = data;
        data[8] = value;
        assert_eq!(pixels(read(&[(b"IDAT", &data)])), Ok(vec![u32::from_be_bytes([255, value, value, value])]));
    }
}

#[test]
fn a_gif_is_read_by_the_rules_of_gif() {
    // A sheet of two pixels, black and white, on which a single one is laid. The
    // codes are: begin anew, 1, end.
    let head = b"GIF89a\x02\0\x01\0\x80\0\0\0\0\0\xFF\xFF\xFF";
    let picture = |left: u8, codes: &[u8]| [b"\x2C", &[left, 0, 0, 0, 1, 0, 1, 0, 0][..], codes].concat();
    let one = [2, 2, 0x4C, 0x01, 0];
    let read = |rest: &[&[u8]]| decode(&[&head[..], &rest.concat()].concat(), LIMIT);
    assert_eq!(read(&[&picture(1, &one), b";"]).unwrap().pixels, [0, 0xFFFF_FFFF]);
    // In pieces of one byte, and without an end.
    assert_eq!(read(&[&picture(0, &[2, 1, 0x4C, 1, 0x01, 0])]).unwrap().pixels, [0xFFFF_FFFF, 0]);
    // Beyond the first picture the sheet does not grow for another one.
    let far = [&picture(0, &one)[..], &picture(9, &one)].concat();
    let shown = all(&[&head[..], &far, b";"].concat(), 9).unwrap();
    assert_eq!(shown.len(), 2);
    assert_eq!(shown[1].0.pixels, [0xFFFF_FFFF, 0]);
    // Nor does anybody wait for what of that one lies below the sheet.
    let high = [&b"\x2C\0\0\0\0\x01\0\xFF\xFF\0"[..], &one].concat();
    let shown = all(&[&head[..], &picture(1, &one), &high, b";"].concat(), 9).unwrap();
    assert_eq!(shown.len(), 2);
    assert_eq!(shown[1].0.pixels, [0xFFFF_FFFF; 2]);
    // Something is said about nothing, by a program with a name of any length.
    assert_eq!(read(&[b"\x21\xFE\x03abc\x01d\0", b"\x21\xFF\0", &picture(1, &one)]).unwrap().pixels, [0, 0xFFFF_FFFF]);

    let ends = Err(PictureError::Damaged("the data ends too early"));
    let contradicts = Err(PictureError::Damaged("the data contradicts itself"));
    assert_eq!(read(&[b";"]), ends);
    assert_eq!(read(&[&picture(0, &[2, 2, 0x4C])]), ends);
    // An end in front of the pixel, and a run of nothing.
    assert_eq!(read(&[&picture(0, &[2, 1, 0x2C, 0])]), ends);
    assert_eq!(read(&[&picture(0, &[2, 1, 0x3C, 0])]), contradicts);
    assert_eq!(read(&[&picture(0, &[0, 1, 0x4C, 0])]), contradicts);
    assert_eq!(read(&[&picture(0, &[12, 1, 0x4C, 0])]), contradicts);
    assert_eq!(read(&[b"?"]), contradicts);
    let mut without = [&head[..], &picture(0, &one)].concat();
    without[10] = 0;
    without.drain(13..19);
    assert_eq!(decode(&without, LIMIT), Err(PictureError::Damaged("its palette is missing")));
}

/// A JPEG that is all head: the frame with this marker, bits, height, width and
/// colours.
fn jpeg(marker: u8, bits: u8, height: u16, width: u16, colors: &[u8]) -> Vec<u8> {
    let mut file = vec![0xFF, 0xD8, 0xFF, marker];
    file.extend((8 + colors.len() as u16).to_be_bytes());
    file.push(bits);
    file.extend(height.to_be_bytes());
    file.extend(width.to_be_bytes());
    file.push((colors.len() / 3) as u8);
    file.extend(colors);
    file
}

#[test]
fn a_jpeg_that_cannot_be_read_says_why() {
    let grey = [1, 0x11, 0];
    let not_supported = |why| Err(PictureError::NotSupported(why));
    for (file, expected) in [
        (jpeg(0xC3, 8, 1, 1, &grey), not_supported("a JPEG without loss")),
        (jpeg(0xC5, 8, 1, 1, &grey), not_supported("a JPEG with several sizes in one")),
        (jpeg(0xC9, 8, 1, 1, &grey), not_supported("a JPEG with arithmetic coding")),
        (jpeg(0xC1, 12, 1, 1, &grey), not_supported("a JPEG with more than 8 bits for a colour")),
        (jpeg(0xC0, 8, 0, 1, &grey), not_supported("a JPEG that says its height at the end")),
        (jpeg(0xC0, 8, 1, 1, &[1, 0x11, 0, 2, 0x11, 0]), not_supported("a JPEG with two colours")),
        (jpeg(0xC0, 8, 1, 1, &[1, 0x31, 0, 2, 0x11, 0, 3, 0x11, 0]), not_supported("a JPEG with three samples side by side")),
        (jpeg(0xC0, 8, 1, 1, &[1, 0x51, 0]), Err(PictureError::Damaged("the data contradicts itself"))),
        (jpeg(0xC0, 8, 1, 1, &[]), Err(PictureError::Damaged("the data contradicts itself"))),
        (jpeg(0xC0, 8, 1, 0, &grey), Err(PictureError::Damaged("it has no size"))),
        (jpeg(0xC2, 8, 65535, 65535, &grey), Err(PictureError::TooLarge(Size { width: 65535, height: 65535 }))),
        (jpeg(0xC0, 8, 1, 1, &grey), Err(PictureError::Damaged("the data ends too early"))),
    ] {
        assert_eq!(decode(&file, LIMIT), expected, "{file:X?}");
    }
}

#[test]
fn a_jpeg_with_an_unusual_grid_is_not_called_damaged() {
    let bytes = sample("420.jpg");
    let frame = bytes.windows(2).position(|two| two == [0xFF, 0xC0]).unwrap();
    let with = |changes: &[(usize, u8)]| {
        let mut bytes = bytes.clone();
        changes.iter().for_each(|&(at, value)| bytes[at] = value);
        decode(&bytes, LIMIT)
    };
    // One colour is finer across and another one is finer down.
    let (first, second) = (frame + 11, frame + 14);
    assert_eq!((bytes[first], bytes[second]), (0x22, 0x11));
    assert_eq!(with(&[(first, 0x41), (second, 0x14)]), Err(PictureError::NotSupported("a JPEG with an unusual grid")));
    // Divisors without a number there is.
    let divisors = bytes.windows(2).position(|two| two == [0xFF, 0xDB]).unwrap() + 4;
    assert_eq!(with(&[(divisors, 9)]), Err(PictureError::Damaged("the data contradicts itself")));
}

#[test]
fn a_jpeg_may_leave_out_the_tables_everybody_knows() {
    // The pictures of a camera come one after the other, and their codes are always
    // the same ones, so most cameras do not send them along.
    let bytes = sample("420.jpg");
    let (mut without, mut at) = (bytes[..2].to_vec(), 2);
    while bytes[at + 1] != 0xDA {
        let end = at + 2 + usize::from(u16::from_be_bytes([bytes[at + 2], bytes[at + 3]]));
        if bytes[at + 1] != 0xC4 {
            without.extend(&bytes[at..end]);
        }
        at = end;
    }
    without.extend(&bytes[at..]);
    assert!(without.len() + 400 < bytes.len());
    assert!(decode(&without, LIMIT) == decode(&bytes, LIMIT));
}

#[test]
fn a_jpeg_ends_where_it_says() {
    for name in ["420.jpg", "444-steps.jpg", "restart.jpg", "apart.jpg", "ycck-steps.jpg", "rgb.jpg"] {
        let bytes = sample(name);
        // Cameras write a second picture behind it.
        assert!(decode(&[&bytes[..], b"\xFF\xD8more\0\0"].concat(), LIMIT) == decode(&bytes, LIMIT), "{name}");
        assert_eq!(decode(&bytes[..bytes.len() - 1], LIMIT), Err(PictureError::Damaged("the data ends too early")), "{name}");
    }
}

#[test]
fn a_jpeg_may_have_descriptions_anywhere() {
    let description = b"\xFF\xFE\0\x06\xFF\xD9\xFF\xDA";
    for name in ["420.jpg", "420-steps.jpg", "444-steps.jpg", "restart.jpg", "apart.jpg", "ycck-steps.jpg"] {
        let bytes = sample(name);
        let whole = decode(&bytes, LIMIT);
        // In front of every segment and of the end, in one or in several.
        let mut at = 2;
        while at < bytes.len() {
            if bytes[at] != 0xFF || matches!(bytes[at + 1], 0 | 0xD0..=0xD7 | 0xFF) {
                at += 1;
                continue;
            }
            for count in [1, 3] {
                let described = [&bytes[..at], &description.repeat(count), &bytes[at..]].concat();
                assert!(decode(&described, LIMIT) == whole, "{name}, {count} at {at}");
            }
            if bytes[at + 1] == 0xD9 {
                break;
            }
            at += 2 + usize::from(u16::from_be_bytes([bytes[at + 2], bytes[at + 3]]));
        }
        assert_eq!(at, bytes.len() - 2, "{name}");
    }

    // But not without an end: nobody writes a thousand of them between as many tables.
    let bytes = sample("420.jpg");
    let table = &bytes[bytes.windows(2).position(|two| two == [0xFF, 0xDB]).unwrap()..][..69];
    let apart = [&bytes[..2], &[table, description].concat().repeat(1500), &bytes[2..]].concat();
    assert_eq!(decode(&apart, LIMIT), Err(PictureError::Damaged("the data contradicts itself")));
}

#[test]
fn other_kinds_are_called_by_their_names() {
    let kinds: [(&[u8], &str); 8] = [
        (b"II*\0\x08\0\0\0", "TIFF"),
        (b"MM\0*\0\0\0\x08", "TIFF"),
        (b"\0\0\0\x18ftypheic\0\0\0\0mif1heic", "HEIC"),
        (b"\0\0\0\x20ftypavif\0\0\0\0", "AVIF"),
        (b"RIFF\x24\0\0\0WEBPVP8 ", "WebP"),
        (b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>", "SVG"),
        (b"\xEF\xBB\xBF<?xml version=\"1.0\"?>\n<!-- A circle -->\n<svg\nwidth=\"3\">", "SVG"),
        (b"  <svg width=\"3\">", "SVG"),
    ];
    for (bytes, kind) in kinds {
        assert_eq!(probe(bytes), None);
        assert_eq!(decode(bytes, LIMIT), Err(PictureError::NotSupported(kind)));
        for end in 0..bytes.len() {
            assert!(decode(&bytes[..end], LIMIT).is_err());
        }
    }
    for bytes in [&b""[..], b"B", b"BMW is a car, and this is a text about it, longer than a head.", b"GIF90b which is none", b"RIFF\x24\0\0\0WAVEfmt ", b"<html><b>svg</b>"] {
        assert_eq!(probe(bytes), None);
        assert_eq!(decode(bytes, LIMIT), Err(PictureError::Unknown), "{bytes:?}");
    }
}

#[test]
fn an_error_has_words() {
    for (error, words) in [
        (PictureError::Unknown, "it is not a picture"),
        (PictureError::TooLarge(Size { width: 70_000, height: 3 }), "it is too large (70000 x 3 pixels)"),
        (PictureError::Damaged("the data ends too early"), "it is damaged (the data ends too early)"),
        (PictureError::NotSupported("HEIC"), "this kind of file is not read here (HEIC)"),
        (PictureError::NoMemory, "there is not enough memory for it"),
    ] {
        assert_eq!(error.to_string(), words);
    }
}

/// A PNG of three bytes for a pixel that is not packed at all, so that its file is
/// long: the simplest way there is to write one.
fn long_png(size: Size, color: impl Fn(u32, u32) -> [u8; 3]) -> Vec<u8> {
    let mut rows = Vec::new();
    for y in 0..size.height {
        rows.push(0);
        rows.extend((0..size.width).flat_map(|x| color(x, y)));
    }
    let mut data = vec![0x78, 0x01];
    let count = rows.len().div_ceil(0xFFFF);
    for (index, stored) in rows.chunks(0xFFFF).enumerate() {
        let length = stored.len() as u16;
        data.push(u8::from(index + 1 == count));
        data.extend(length.to_le_bytes());
        data.extend((!length).to_le_bytes());
        data.extend(stored);
    }
    let (low, high) = rows.iter().fold((1, 0), |(low, high), &byte| ((low + u32::from(byte)) % 65521, (high + low + u32::from(byte)) % 65521));
    data.extend((high << 16 | low).to_be_bytes());

    let mut head = Vec::new();
    head.extend(size.width.to_be_bytes());
    head.extend(size.height.to_be_bytes());
    head.extend([8, 2, 0, 0, 0]);
    let mut file = b"\x89PNG\r\n\x1A\n".to_vec();
    for (name, content) in [(b"IHDR", head), (b"IDAT", data), (b"IEND", Vec::new())] {
        file.extend((content.len() as u32).to_be_bytes());
        let mut crc = Crc32::new();
        crc.add(name);
        crc.add(&content);
        file.extend(name);
        file.extend(content);
        file.extend(crc.value().to_be_bytes());
    }
    file
}

/// A BMP of three bytes for a pixel, all of them zero.
fn long_bmp(size: Size) -> Vec<u8> {
    let row_bytes = (3 * size.width).next_multiple_of(4);
    let mut file = b"BM\0\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0".to_vec();
    file.extend(size.width.to_le_bytes());
    file.extend(size.height.to_le_bytes());
    file.extend([1, 0, 24, 0]);
    file.resize(54 + (row_bytes * size.height) as usize, 0);
    file
}

/// Reads a file and says how often it was asked whether to go on.
fn questions(file: &[u8]) -> (Result<Picture, PictureError>, usize) {
    let mut asked = 0;
    let result = decode_while(file, LIMIT, &mut || {
        asked += 1;
        true
    });
    (result, asked)
}

#[test]
fn whoever_waits_for_a_picture_is_asked_and_can_say_no() {
    let size = Size { width: 700, height: 500 };
    let png = long_png(size, |x, y| [(x * y) as u8, (x + y) as u8, x as u8]);
    let (picture, asked) = questions(&png);
    compare("a long PNG", &picture.unwrap(), size, |x, y| [(x * y) as u8, (x + y) as u8, x as u8, 255]);
    assert!(asked > png.len() / 4096, "{asked}");

    // 800 x 600 pixels: 7,500 squares, or 480,000 pixels.
    let samples = ["plain.jpg", "plain-steps.jpg", "plain.gif"].map(|name| (name, sample(name)));
    let made = [("a long PNG", png), ("a long BMP", long_bmp(Size { width: 800, height: 600 }))];
    for (name, file) in samples.into_iter().chain(made) {
        let (picture, asked) = questions(&file);
        assert_eq!(picture, decode(&file, LIMIT), "{name}");
        assert!(asked >= 5, "{name}: {asked}");
        for most in (0..asked).step_by(asked.div_ceil(20)) {
            let mut count = 0;
            let result = decode_while(&file, LIMIT, &mut || {
                count += 1;
                count <= most
            });
            assert_eq!(result, Err(PictureError::Stopped), "{name}, after {most}");
            // Who has said no is not asked again.
            assert_eq!(count, most + 1, "{name}");
        }
    }
}

#[test]
fn a_gif_that_moves_can_be_stopped() {
    let file = sample("plain.gif");
    assert!(matches!(Animation::open_while(&file[..], LIMIT, &mut || false), Err(PictureError::Stopped)));

    // The same picture twice, one behind the other.
    let pictures = 13 + 3 * (2 << (file[10] & 7));
    let end = file.len() - 1;
    let twice = [&file[..end], &file[pictures..]].concat();
    let mut animation = Animation::open(&twice[..], LIMIT).unwrap();
    assert!(animation.next_picture_while(&mut || false).is_some(), "the first one is there already");
    assert!(animation.next_picture_while(&mut || false).is_none());
    assert!(animation.next_picture().is_none());
    let mut animation = Animation::open(&twice[..], LIMIT).unwrap();
    assert!(animation.next_picture().is_some() && animation.next_picture().is_some());
}

#[test]
fn the_picture_of_an_animation_stays_to_be_seen() {
    let mut animation = Animation::open(sample("moving.gif"), LIMIT).unwrap();
    let first = animation.picture().clone();
    assert_eq!(animation.next_picture().map(|(picture, _)| picture.clone()), Some(first.clone()));
    let second = animation.next_picture().map(|(picture, _)| picture.clone());
    assert_eq!(Some(animation.picture()), second.as_ref());
    assert_ne!(*animation.picture(), first);
}
