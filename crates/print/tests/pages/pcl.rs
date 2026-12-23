//! A printer that reads PCL, as far as pictures go. Written from Hewlett-Packard's "PCL 5
//! Printer Language Technical Reference Manual", and stricter than a printer: a
//! command it does not know ends the test.

/// A sheet that came out.
#[derive(Debug, PartialEq, Eq)]
pub struct Sheet {
    /// The number of the paper.
    pub paper: i32,
    pub dpi: usize,
    pub both_sides: bool,
    /// The dots of the whole sheet from its upper left corner, 1 for black.
    pub width: usize,
    pub height: usize,
    pub dots: Vec<u8>,
}

/// The size of a sheet in dots of 300 to the inch, and how far from its left edge the
/// logical page begins: table 2-2 of the manual, and for A5 its rule for metric paper.
fn paper(number: i32) -> (usize, usize, usize) {
    match number {
        2 => (2550, 3300, 75),
        3 => (2550, 4200, 75),
        25 => (1748, 2480, 71),
        26 => (2480, 3508, 71),
        other => panic!("paper {other}"),
    }
}

#[derive(Clone)]
struct State {
    paper: i32,
    dpi: usize,
    both_sides: bool,
    /// The white at the top that is added when nobody says otherwise, half an inch.
    margin: bool,
    x: i32,
    y: i32,
    width: Option<usize>,
    height: Option<usize>,
    mode: i32,
    /// Bits of the last line, for the mode that only says what is different.
    last: Vec<u8>,
    /// Inside of a picture: the line that comes next.
    line: Option<usize>,
}

impl State {
    fn new() -> Self {
        // The printer is set to Letter, so a document that does not name its paper is
        // found out.
        Self {
            paper: 2,
            dpi: 75,
            both_sides: false,
            margin: true,
            x: 0,
            y: 0,
            width: None,
            height: None,
            mode: 0,
            last: Vec::new(),
            line: None,
        }
    }
}

/// Prints a document. `default` is the paper the printer is set to.
pub fn print(document: &[u8], default: i32) -> Vec<Sheet> {
    let (mut state, mut sheets) = (State { paper: default, ..State::new() }, Vec::new());
    let mut open: Option<Sheet> = None;
    let mut rest = document;
    while let Some((&byte, behind)) = rest.split_first() {
        rest = behind;
        match byte {
            0x0C => {
                assert!(state.line.is_none(), "a page ends in the middle of a picture");
                sheets.push(open.take().unwrap_or_else(|| blank(&state)));
            }
            0x1B if rest[0] == b'E' => {
                rest = &rest[1..];
                sheets.extend(open.take());
                state = State { paper: default, ..State::new() };
            }
            0x1B => {
                let [kind, group, ..] = *rest else { panic!("half a command") };
                assert!((0x21..=0x2F).contains(&kind) && (0x60..=0x7E).contains(&group), "{kind:#x} {group:#x}");
                rest = &rest[2..];
                loop {
                    let length = rest.iter().take_while(|byte| matches!(byte, b'0'..=b'9' | b'-' | b'+' | b'.')).count();
                    let (number, behind) = rest.split_at(length);
                    let number = std::str::from_utf8(number).unwrap().parse::<i32>().unwrap_or(0);
                    let end = behind[0];
                    rest = &behind[1..];
                    let name = [kind, group, end.to_ascii_uppercase()];
                    if name.ends_with(b"W") {
                        let (data, behind) = rest.split_at(number as usize);
                        rest = behind;
                        assert_eq!(&name, b"*bW", "data for another command");
                        let sheet = open.get_or_insert_with(|| blank(&state));
                        line(&mut state, sheet, data);
                    } else {
                        command(&mut state, &name, number, open.is_some());
                    }
                    if end.is_ascii_uppercase() {
                        break;
                    }
                }
            }
            other => panic!("the printer would print {other:#x} as a letter"),
        }
    }
    sheets.extend(open);
    sheets
}

fn blank(state: &State) -> Sheet {
    let (width, height, _) = paper(state.paper);
    let (width, height) = (width * state.dpi / 300, height * state.dpi / 300);
    Sheet { paper: state.paper, dpi: state.dpi, both_sides: state.both_sides, width, height, dots: vec![0; width * height] }
}

fn command(state: &mut State, name: &[u8; 3], number: i32, begun: bool) {
    match name {
        b"&lS" => {
            assert!(!begun && (0..=1).contains(&number));
            state.both_sides = number == 1;
        }
        b"&lA" => {
            assert!(!begun, "another paper in the middle of a page");
            paper(number);
            // It also takes back what was said about margins.
            (state.paper, state.margin) = (number, true);
        }
        b"&lO" => {
            assert_eq!(number, 0, "not upright");
            state.margin = true;
        }
        b"&lE" => {
            assert_eq!(number, 0);
            state.margin = false;
        }
        // Where a page is full has to do with where one begins, so this takes the margins
        // back as well.
        b"&lL" => {
            assert_eq!(number, 0);
            state.margin = true;
        }
        b"*tR" => {
            assert!([75, 100, 150, 200, 300, 600].contains(&number) && state.line.is_none(), "{number} dots to the inch");
            state.dpi = number as usize;
        }
        b"*pX" => state.x = number,
        b"*pY" => state.y = number,
        // Upright paper is the same in both ways there are.
        b"*rF" => assert!(number == 0 || number == 3),
        b"*rS" => state.width = Some(number as usize),
        b"*rT" => state.height = Some(number as usize),
        b"*rA" => {
            assert_eq!(number, 1, "a picture that does not begin at the cursor");
            (state.line, state.last) = (Some(0), Vec::new());
        }
        b"*rB" => state.line = None,
        b"*bM" => state.mode = number,
        b"*bY" => {
            *state.line.as_mut().expect("lines are skipped outside of a picture") += number as usize;
            state.last = Vec::new();
        }
        other => panic!("{}", String::from_utf8_lossy(other)),
    }
}

fn line(state: &mut State, sheet: &mut Sheet, data: &[u8]) {
    let number = state.line.expect("a line outside of a picture");
    state.line = Some(number + 1);
    let width = state.width.expect("a picture without a width");
    let mut bits = match state.mode {
        0 => data.to_vec(),
        2 => packbits(data),
        3 => different(&state.last, data),
        other => panic!("mode {other}"),
    };
    assert!(bits.len() <= width.div_ceil(8), "a line has {} bytes for {width} dots", bits.len());
    bits.resize(width.div_ceil(8), 0);
    if state.height.is_some_and(|height| number >= height) {
        return;
    }
    let (across, _, left) = paper(state.paper);
    // The width of the logical page ends as far from the edge as it begins.
    let (left, right) = (left * state.dpi / 300, (across - left) * state.dpi / 300);
    let down = state.y as usize + if state.margin { state.dpi / 2 } else { 0 } + number;
    for dot in 0..width {
        let at = left + state.x as usize + dot;
        if at < right && down < sheet.height && bits[dot / 8] & (0x80 >> (dot % 8)) != 0 {
            sheet.dots[down * sheet.width + at] = 1;
        }
    }
    state.last = bits;
}

/// Mode 2: TIFF PackBits. The number 128 means nothing at all.
fn packbits(mut data: &[u8]) -> Vec<u8> {
    let mut bits = Vec::new();
    while let Some((&count, rest)) = data.split_first() {
        data = match count as i8 {
            -128 => rest,
            plain @ 0.. => {
                bits.extend(&rest[..plain as usize + 1]);
                &rest[plain as usize + 1..]
            }
            run => {
                bits.extend(vec![rest[0]; 1 + run.unsigned_abs() as usize]);
                &rest[1..]
            }
        };
    }
    bits
}

/// Mode 3: only what is different from the line before.
fn different(last: &[u8], mut data: &[u8]) -> Vec<u8> {
    let (mut bits, mut at) = (last.to_vec(), 0);
    while let Some((&command, mut rest)) = data.split_first() {
        let count = usize::from(command >> 5) + 1;
        at += usize::from(command & 31);
        if command & 31 == 31 {
            while let Some((&more, behind)) = rest.split_first() {
                (at, rest) = (at + usize::from(more), behind);
                if more < 255 {
                    break;
                }
            }
        }
        bits.resize(bits.len().max(at + count), 0);
        bits[at..at + count].copy_from_slice(&rest[..count]);
        at += count;
        data = &rest[count..];
    }
    bits
}

#[test]
fn it_reads_the_examples_of_the_manual() {
    // The examples of the manual for the modes 2 and 3.
    assert_eq!(packbits(&[0xFE, 0x55, 0x05, b'A', b'B', b'B', b'B', b'C', b'D']), b"UUUABBBCD");
    let first = different(&[0; 5], &[0x01, 0xFF]);
    assert_eq!(first, [0, 0xFF, 0, 0, 0]);
    let second = different(&first, &[0x02, 0xF0]);
    assert_eq!(second, [0, 0xFF, 0xF0, 0, 0]);
    assert_eq!(different(&second, &[0x00, 0x0C, 0x22, 0xAA, 0xAA]), [0x0C, 0xFF, 0xF0, 0xAA, 0xAA]);
}
