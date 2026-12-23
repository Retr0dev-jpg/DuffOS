//! Makes the sounds of the system out of notes.
//!
//! A sound that says "done" or "that went wrong" is two or three tones one
//! after the other. Written down as notes it is a line in the source and needs
//! no file, no decoder and no memory until it is heard.

use alloc::vec::Vec;

use crate::mix::Gain;
use crate::{Frame, RATE, SILENCE, saturated};

/// One tone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Note {
    /// How many hundredths of a time it swings in a second: 44,000 is the
    /// middle A of a piano. With zero it is a pause.
    pub pitch: u32,
    /// How long it is, in thousandths of a second.
    pub ms: u16,
    pub loudness: Gain,
    pub shape: Shape,
    pub side: Side,
}

/// How a tone comes and goes. It takes 5 ms to come, and 5 ms to go if there is
/// something left at its end: a tone that begins or ends at once clicks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// Struck like a bell: from the beginning it becomes quieter, first fast
    /// and then slowly, and is gone at the end.
    Struck,
    /// As loud all the time.
    Held,
}

/// Where a tone is heard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Both,
    Left,
    Right,
}

/// How many frames a tone takes to come, and to go when it was held.
const EDGE: usize = RATE as usize / 200;

/// A whole swing, in 256 steps, in 32767ths. The tests make the table again.
const SINE: [i16; 256] = [
    0, 804, 1608, 2410, 3212, 4011, 4808, 5602, 6393, 7179, 7962, 8739, 9512, 10278, 11039, 11793,
    12539, 13279, 14010, 14732, 15446, 16151, 16846, 17530, 18204, 18868, 19519, 20159, 20787,
    21403, 22005, 22594, 23170, 23731, 24279, 24811, 25329, 25832, 26319, 26790, 27245, 27683,
    28105, 28510, 28898, 29268, 29621, 29956, 30273, 30571, 30852, 31113, 31356, 31580, 31785,
    31971, 32137, 32285, 32412, 32521, 32609, 32678, 32728, 32757, 32767, 32757, 32728, 32678,
    32609, 32521, 32412, 32285, 32137, 31971, 31785, 31580, 31356, 31113, 30852, 30571, 30273,
    29956, 29621, 29268, 28898, 28510, 28105, 27683, 27245, 26790, 26319, 25832, 25329, 24811,
    24279, 23731, 23170, 22594, 22005, 21403, 20787, 20159, 19519, 18868, 18204, 17530, 16846,
    16151, 15446, 14732, 14010, 13279, 12539, 11793, 11039, 10278, 9512, 8739, 7962, 7179, 6393,
    5602, 4808, 4011, 3212, 2410, 1608, 804, 0, -804, -1608, -2410, -3212, -4011, -4808, -5602,
    -6393, -7179, -7962, -8739, -9512, -10278, -11039, -11793, -12539, -13279, -14010, -14732,
    -15446, -16151, -16846, -17530, -18204, -18868, -19519, -20159, -20787, -21403, -22005, -22594,
    -23170, -23731, -24279, -24811, -25329, -25832, -26319, -26790, -27245, -27683, -28105, -28510,
    -28898, -29268, -29621, -29956, -30273, -30571, -30852, -31113, -31356, -31580, -31785, -31971,
    -32137, -32285, -32412, -32521, -32609, -32678, -32728, -32757, -32767, -32757, -32728, -32678,
    -32609, -32521, -32412, -32285, -32137, -31971, -31785, -31580, -31356, -31113, -30852, -30571,
    -30273, -29956, -29621, -29268, -28898, -28510, -28105, -27683, -27245, -26790, -26319, -25832,
    -25329, -24811, -24279, -23731, -23170, -22594, -22005, -21403, -20787, -20159, -19519, -18868,
    -18204, -17530, -16846, -16151, -15446, -14732, -14010, -13279, -12539, -11793, -11039, -10278,
    -9512, -8739, -7962, -7179, -6393, -5602, -4808, -4011, -3212, -2410, -1608, -804,
];

/// Adds the notes to `out`, one after the other.
pub fn play(notes: &[Note], out: &mut Vec<Frame>) {
    for note in notes {
        let frames = usize::from(note.ms) * (RATE / 1000) as usize;
        // A tone above half of the rate would be heard as another one.
        if note.pitch == 0 || note.pitch > RATE / 2 * 100 {
            out.resize(out.len() + frames, SILENCE);
            continue;
        }
        // Where in the swing the tone is; one swing is all 32 bits.
        let step = ((u64::from(note.pitch) << 32) / u64::from(RATE * 100)) as u32;
        let mut at = 0u32;
        out.extend((0..frames).map(|number| {
            let sample = (swing(at) * loudness(note, number, frames) + (1 << 29)) >> 30;
            at = at.wrapping_add(step);
            let sample = saturated(sample);
            match note.side {
                Side::Both => [sample, sample],
                Side::Left => [sample, 0],
                Side::Right => [0, sample],
            }
        }));
    }
}

/// A place in the swing, in 32767ths. What is between two steps of the table is
/// on the straight line between them.
fn swing(at: u32) -> i64 {
    let step = (at >> 24) as usize;
    let part = i64::from(at & 0xFF_FFFF);
    let (here, next) = (i64::from(SINE[step]), i64::from(SINE[(step + 1) % SINE.len()]));
    here + (((next - here) * part) >> 24)
}

/// How loud a note is at one of its frames, with 30 bits behind the point.
fn loudness(note: &Note, number: usize, frames: usize) -> i64 {
    let left = frames - number;
    let edges = share(number, EDGE).min(share(left, EDGE));
    let loudness = i64::from(note.loudness.parts()) * edges;
    match note.shape {
        Shape::Held => loudness,
        Shape::Struck => {
            let left = share(left, frames);
            (loudness * ((left * left) >> 15)) >> 15
        }
    }
}

/// A part of a whole, in 32768ths, and never more than the whole.
fn share(part: usize, whole: usize) -> i64 {
    ((part.min(whole) << 15) / whole) as i64
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use super::*;

    const A: Note = Note { pitch: 44_000, ms: 100, loudness: Gain::FULL, shape: Shape::Held, side: Side::Both };

    fn played(notes: &[Note]) -> Vec<Frame> {
        let mut out = Vec::new();
        play(notes, &mut out);
        out
    }

    #[test]
    fn the_table_is_a_sine() {
        for (step, &sine) in SINE.iter().enumerate() {
            assert_eq!(f64::from(sine), (32767.0 * (step as f64 * PI / 128.0).sin()).round(), "{step}");
        }
    }

    /// The part in the middle of a note, against the sine itself.
    #[test]
    fn a_note_has_its_pitch_and_its_level() {
        for (pitch, parts) in [(44_000, 32768), (44_000, 1000), (52_325, 16384), (2_750, 32768), (1_200_000, 32768)] {
            let note = Note { pitch, ms: 1000, loudness: Gain::new(parts), ..A };
            let out = played(&[note]);
            assert_eq!(out.len(), 48_000);
            for (at, frame) in out.iter().enumerate().skip(EDGE).take(48_000 - 2 * EDGE) {
                let swing = f64::from(pitch) / 100.0 * at as f64 / 48_000.0;
                let exact = 32767.0 * f64::from(parts) / 32768.0 * (swing * 2.0 * PI).sin();
                let off = (f64::from(frame[0]) - exact).abs();
                // The straight line between two steps of the table, and the
                // hundredths of a pitch that do not fit into a step.
                assert!(off <= 1.5 + 5.0 * f64::from(parts) / 32768.0, "{pitch} at {at}: {exact} was {}", frame[0]);
                assert_eq!(frame[0], frame[1]);
            }
        }
    }

    /// The loudest sample of every 5 ms.
    fn outline(frames: &[Frame]) -> Vec<i32> {
        frames.chunks(EDGE).map(|part| part.iter().map(|frame| i32::from(frame[0]).abs()).max().unwrap()).collect()
    }

    #[test]
    fn notes_come_and_go_without_a_click() {
        for shape in [Shape::Held, Shape::Struck] {
            let out = played(&[Note { shape, ..A }; 3]);
            assert_eq!(out.len(), 3 * 4800);
            assert_eq!(out[0], SILENCE);
            // Never further from one frame to the next than the sine goes at
            // its steepest, also from one note to the next.
            let steepest = (32767.0 * 2.0 * PI * 440.0 / 48_000.0) as i32 + 200;
            let step = |pair: &[Frame]| (i32::from(pair[0][0]) - i32::from(pair[1][0])).abs();
            assert!(out.windows(2).map(step).max().unwrap() <= steepest);
            assert!(out[4799][0].abs() < 50 && out[14399][0].abs() < 50);
        }
        let held = outline(&played(&[A]));
        assert!(held[1..19].iter().all(|&loud| loud > 32700), "{held:?}");
        let struck = outline(&played(&[Note { shape: Shape::Struck, ..A }]));
        // Loudest at once, a quarter after half of the time, then nothing.
        assert!(struck[1] > 28000 && (8000..10_000).contains(&struck[9]) && struck[19] < 100, "{struck:?}");
        assert!(struck[1..].is_sorted_by(|a, b| a >= b), "{struck:?}");
    }

    #[test]
    fn sides_pauses_and_notes_that_are_none() {
        let left = played(&[Note { side: Side::Left, ..A }]);
        let right = played(&[Note { side: Side::Right, ..A }]);
        assert!(left.iter().zip(&right).all(|(left, right)| left[1] == 0 && right[0] == 0 && left[0] == right[1]));
        assert!(left.iter().any(|frame| frame[0] > 30000));
        // A pause, a note above what 48,000 frames can hold, one without length.
        for pitch in [0, 2_400_001, u32::MAX] {
            assert_eq!(played(&[Note { pitch, ..A }]), vec![SILENCE; 4800]);
        }
        assert!(played(&[Note { ms: 0, ..A }]).is_empty());
        assert!(played(&[]).is_empty());
        assert_eq!(played(&[Note { ms: 1, ..A }, Note { ms: 3, shape: Shape::Struck, ..A }]).len(), 48 + 144);
        assert_eq!(played(&[Note { ms: u16::MAX, ..A }]).len(), 65_535 * 48);
    }
}
