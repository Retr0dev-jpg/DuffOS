//! What is written is read again, and is the same.

use duffos_picture::{Format, Picture, PictureError, Size, decode, probe, to_png};

fn picture(width: u32, height: u32, pixel: impl Fn(u32, u32) -> u32) -> Picture {
    let pixels = (0..height).flat_map(|y| (0..width).map(move |x| (x, y))).map(|(x, y)| pixel(x, y)).collect();
    Picture { width, height, pixels }
}

fn noise(x: u32, y: u32) -> u32 {
    let mut number = (x << 16 | y).wrapping_mul(0x9E37_79B1);
    number ^= number >> 15;
    number.wrapping_mul(0x85EB_CA77)
}

fn check(picture: &Picture) -> usize {
    let file = to_png(picture, &mut || true).unwrap();
    assert_eq!(probe(&file), Some((Format::Png, picture.size())));
    let read = decode(&file, picture.size()).unwrap();
    assert!(read == *picture, "{} x {} is another one", picture.width, picture.height);
    file.len()
}

#[test]
fn every_small_size() {
    for width in 1..20 {
        for height in 1..20 {
            check(&picture(width, height, |x, y| 0xFF00_0000 | noise(x, y)));
            check(&picture(width, height, noise));
        }
    }
}

#[test]
fn a_photograph_is_packed() {
    // Soft from one side to the other, as walls are, with a little of what every camera adds.
    let wall = picture(640, 480, |x, y| {
        let grain = noise(x, y) & 0x0001_0101;
        0xFF00_0000 | (((x / 4) << 16 | (y / 4) << 8 | ((x + y) / 8)) + grain)
    });
    let packed = check(&wall);
    assert!(packed < 640 * 480 * 3 / 4, "{packed} bytes");
    // Nothing can be done about noise, and it does no harm.
    let packed = check(&picture(640, 480, |x, y| 0xFF00_0000 | noise(x, y)));
    assert!(packed < 640 * 480 * 3 * 102 / 100, "{packed} bytes");
    assert!(check(&picture(3000, 2000, |_, _| 0xFF20_4060)) < 40_000);
}

#[test]
fn what_is_no_picture() {
    let empty = Picture { width: 0, height: 3, pixels: Vec::new() };
    assert!(matches!(to_png(&empty, &mut || true), Err(PictureError::Damaged(_))));
    let short = Picture { width: 3, height: 3, pixels: vec![0; 8] };
    assert!(matches!(to_png(&short, &mut || true), Err(PictureError::Damaged(_))));
}

#[test]
fn nobody_waits_for_it_any_more() {
    let picture = picture(1000, 1000, noise);
    let mut asked = 0;
    assert_eq!(to_png(&picture, &mut || { asked += 1; asked < 3 }), Err(PictureError::Stopped));
    assert_eq!(asked, 3);
    let mut asked = 0;
    assert!(to_png(&picture, &mut || { asked += 1; true }).is_ok());
    assert!((10..20).contains(&asked), "{asked} times");
    assert_eq!(picture.size(), Size { width: 1000, height: 1000 });
}
