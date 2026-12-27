use alloc::vec;
use alloc::vec::Vec;

use super::*;

/// Numbers by chance, the same in every run.
struct Chance(u64);

impl Chance {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, limit: i32) -> i32 {
        (self.next() % limit as u64) as i32
    }

    fn rect(&mut self, (width, height): (i32, i32), largest: i32) -> Rect {
        let (x, y) = (self.below(width), self.below(height));
        let (w, h) = (1 + self.below(largest), 1 + self.below(largest));
        Rect::new(x, y, w, h).intersect(&Rect::new(0, 0, width, height))
    }
}

fn fill(map: &mut [bool], width: i32, rect: &Rect) {
    for y in rect.y..rect.bottom() {
        map[(y * width + rect.x) as usize..(y * width + rect.right()) as usize].fill(true);
    }
}

fn check<const PARTS: usize>(damage: &Damage<PARTS>, size: (i32, i32), seen: &[bool]) {
    let screen = Rect::new(0, 0, size.0, size.1);
    let parts = damage.parts();
    assert!(parts.len() <= PARTS);
    for (index, part) in parts.iter().enumerate() {
        assert!(!part.is_empty());
        assert_eq!(part.intersect(&screen), *part);
        assert!(parts[..index].iter().all(|other| other.intersect(part).is_empty()), "{parts:?}");
    }
    let mut found = vec![false; seen.len()];
    for part in parts {
        fill(&mut found, size.0, part);
    }
    assert!(seen.iter().zip(&found).all(|(seen, found)| found >= seen), "something is in none of {parts:?}");
}

fn by_chance<const PARTS: usize>(chance: &mut Chance, largest: i32) {
    let size = (200, 120);
    let mut damage = Damage::<PARTS>::new();
    let mut seen = vec![false; (size.0 * size.1) as usize];
    for _ in 0..40 {
        let rect = chance.rect(size, largest);
        damage.add(rect);
        fill(&mut seen, size.0, &rect);
        check(&damage, size, &seen);
    }
}

#[test]
fn nothing_is_lost_and_nothing_is_there_twice() {
    let mut chance = Chance(0x8_20);
    for round in 0..100 {
        let largest = [3, 20, 60, 200][round % 4];
        by_chance::<1>(&mut chance, largest);
        by_chance::<8>(&mut chance, largest);
        by_chance::<32>(&mut chance, largest);
    }
}

#[test]
fn what_lies_apart_stays_apart() {
    let mut damage = Damage::<32>::new();
    assert!(damage.is_empty());
    let (letter, line) = (Rect::new(100, 100, 8, 16), Rect::new(10, 500, 600, 26));
    for rect in [letter, line, Rect::default(), letter, Rect::new(300, 505, 8, 16)] {
        damage.add(rect);
    }
    assert_eq!(damage.parts(), [letter, line]);
    assert_eq!(damage.pixels(), 8 * 16 + 600 * 26);
    assert!(damage.meets(&Rect::new(107, 115, 5, 5)) && !damage.meets(&Rect::new(108, 116, 5, 5)));
}

#[test]
fn a_window_that_has_moved_a_little_is_one_rectangle() {
    let window = Rect::new(100, 100, 600, 400);
    let mut damage = Damage::<32>::new();
    for step in 0..5 {
        damage.add(window.translate(12 * step, 7 * step));
    }
    assert_eq!(damage.parts(), [Rect::new(100, 100, 648, 428)]);
    // One that has gone far has left a place that is not all between the two.
    let far = window.translate(400, 300);
    let mut damage = Damage::<32>::new();
    damage.add(window);
    damage.add(far);
    assert_eq!(damage.pixels(), 2 * 600 * 400 - 200 * 100);
}

#[test]
fn neighbours_that_cost_nothing_become_one() {
    let mut damage = Damage::<32>::new();
    for column in 0..80 {
        damage.add(Rect::new(8 * column, 32, 8, 16));
    }
    assert_eq!(damage.parts(), [Rect::new(0, 32, 640, 16)]);
}

#[test]
fn only_what_is_new_in_a_picture_is_found() {
    let mut chance = Chance(0x2026);
    let (width, height) = (90, 70);
    for round in 0..300 {
        let old: Vec<u32> = (0..width * height).map(|_| chance.below(3) as u32).collect();
        let mut new = old.clone();
        for _ in 0..round % 5 {
            let part = chance.rect((width, height), 12);
            for y in part.y..part.bottom() {
                for x in part.x..part.right() {
                    new[(y * width + x) as usize] = chance.below(3) as u32;
                }
            }
        }
        let different: Vec<bool> = old.iter().zip(&new).map(|(old, new)| old != new).collect();
        let (mut damage, mut shown) = (Damage::<8>::new(), old);
        let mut changes = Changes::new(&mut damage);
        let piece = 1 + chance.below(100) as usize;
        for (y, (old, new)) in shown.chunks_mut(width as usize).zip(new.chunks(width as usize)).enumerate() {
            for (number, (old, new)) in old.chunks_mut(piece).zip(new.chunks(piece)).enumerate() {
                changes.put((number * piece) as i32, y as i32, old, new);
            }
        }
        drop(changes);
        assert_eq!(shown, new);
        assert_eq!(damage.is_empty(), !different.contains(&true));
        check(&damage, (width, height), &different);
    }
}

#[test]
fn a_letter_and_the_line_at_the_bottom_are_two_changes() {
    let (width, height) = (640, 480);
    let mut damage = Damage::<8>::new();
    let mut old = vec![0u32; width * height];
    let mut new = old.clone();
    for (rows, columns) in [(100..116, 40..48), (460..476, 300..380)] {
        for y in rows {
            new[y * width + columns.start..y * width + columns.end].fill(7);
        }
    }
    let mut changes = Changes::new(&mut damage);
    for (y, (old, new)) in old.chunks_mut(width).zip(new.chunks(width)).enumerate() {
        changes.put(0, y as i32, old, new);
    }
    drop(changes);
    assert_eq!(damage.parts(), [Rect::new(40, 100, 8, 16), Rect::new(300, 460, 80, 16)]);
}

#[test]
fn of_what_changes_that_is_seen_which_nothing_lies_on() {
    let mut chance = Chance(0x5EE);
    let size = (90, 70);
    for round in 0..400 {
        let part = chance.rect(size, 60);
        let covers: Vec<Rect> = (0..round % 6).map(|_| chance.rect(size, 40)).collect();
        let mut parts: Vec<Rect> = Vec::new();
        seen(part, covers.iter().copied(), &mut |rect| parts.push(rect));
        assert!(parts.iter().all(|part| !part.is_empty()));
        for (x, y) in (0..size.1).flat_map(|y| (0..size.0).map(move |x| (x, y))) {
            let is_seen = part.contains(x, y) && !covers.iter().any(|cover| cover.contains(x, y));
            let times = parts.iter().filter(|part| part.contains(x, y)).count();
            assert_eq!(times, usize::from(is_seen), "{x} {y} of {part:?} below {covers:?}");
        }
    }
}
