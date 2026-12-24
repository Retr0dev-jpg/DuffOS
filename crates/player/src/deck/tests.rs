//! What a deck lets hear, compared frame by frame.

use super::*;
use crate::testing::{BLOCK, Ear, frame, song};

/// Works until there is nothing to do or something has happened.
fn work(deck: &mut Deck<Ear>) -> Step {
    for _ in 0..10_000 {
        let Ok(step) = deck.work();
        if step != Step::On {
            return step;
        }
    }
    panic!("it does not come to an end");
}

/// Works and listens until something has happened.
fn go(deck: &mut Deck<Ear>, ear: &Ear) -> Step {
    for _ in 0..10_000 {
        match work(deck) {
            Step::Rest(Some(_)) => ear.listen(1),
            step => return step,
        }
    }
    panic!("nothing happens");
}

fn place(deck: &mut Deck<Ear>) -> Option<(u64, u64)> {
    let Ok(place) = deck.place();
    place.map(|place| (place.song, place.ms))
}

#[test]
fn one_song_from_its_beginning_to_its_end() {
    let ear = Ear::new();
    let mut deck = Deck::new(ear.clone());
    assert_eq!((work(&mut deck), place(&mut deck)), (Step::Rest(None), None));
    let len = 3 * u64::from(RATE);
    deck.play(7, Box::new(song(1, RATE, len)), 0).unwrap();
    // A second is read, and the queue is full, before anything was heard.
    assert_eq!(work(&mut deck), Step::Rest(Some(REST_MS)));
    let Ok(count) = ear.count();
    assert!(count.waiting as usize > QUEUE - LEAST && deck.ready.len() >= AHEAD);
    assert_eq!(place(&mut deck), Some((7, 0)));
    ear.listen(30);
    assert_eq!(place(&mut deck), Some((7, 300)));

    // It is read to its end long before that is heard.
    assert_eq!(go(&mut deck, &ear), Step::Read(7));
    assert!(place(&mut deck).unwrap().1 < 2_100);
    assert_eq!(go(&mut deck, &ear), Step::Over(7));
    assert_eq!(place(&mut deck), Some((7, 3_000)));
    assert_eq!(work(&mut deck), Step::Rest(None));
    let expected: Vec<Frame> = (0..len).map(|at| frame(1, at)).collect();
    assert!(ear.heard() == expected);
}

#[test]
fn the_next_song_follows_without_a_gap() {
    let ear = Ear::new();
    let mut deck = Deck::new(ear.clone());
    deck.play(1, Box::new(song(1, RATE, 60_000)), 0).unwrap();
    assert_eq!(go(&mut deck, &ear), Step::Read(1));
    let Ok(()) = deck.append(2, Box::new(song(2, RATE, 72_000)));
    // The first one is still heard, and the second one cannot be sought in yet.
    assert_eq!(place(&mut deck).unwrap().0, 1);
    assert_eq!(deck.seek(500), Ok(false));
    assert_eq!(go(&mut deck, &ear), Step::Read(2));
    let heard = ear.heard().len() as u64;
    let expected = if heard < 60_000 { (1, heard / 48) } else { (2, (heard - 60_000) / 48) };
    assert_eq!(place(&mut deck), Some(expected));
    assert_eq!(go(&mut deck, &ear), Step::Over(2));
    assert_eq!(place(&mut deck), Some((2, 1_500)));
    let first = (0..60_000).map(|at| frame(1, at));
    let expected: Vec<Frame> = first.chain((0..72_000).map(|at| frame(2, at))).collect();
    assert!(ear.heard() == expected);
}

#[test]
fn another_place_is_heard_at_once() {
    let ear = Ear::new();
    let mut deck = Deck::new(ear.clone());
    deck.play(1, Box::new(song(1, RATE, 480_000)), 0).unwrap();
    work(&mut deck);
    ear.listen(10);
    assert_eq!(deck.seek(6_000), Ok(true));
    // What is shown is the new place, not one that is counted on from the old one.
    assert_eq!(place(&mut deck), Some((1, 6_000)));
    work(&mut deck);
    ear.listen(20);
    // The first block after the jump is the old place, which becomes silent.
    let heard = ear.heard();
    let after = &heard[11 * BLOCK..];
    assert_eq!((heard[10 * BLOCK], after[0]), (frame(1, 4_800), frame(1, 288_000)));
    // The block that becomes silent counts as well.
    assert_eq!(place(&mut deck), Some((1, 6_210)));

    // Behind the end is the end, and from there one can still go back.
    assert_eq!(deck.seek(20_000), Ok(true));
    assert_eq!(place(&mut deck), Some((1, 10_000)));
    assert_eq!(go(&mut deck, &ear), Step::Read(1));
    assert_eq!(go(&mut deck, &ear), Step::Over(1));
    assert_eq!(deck.seek(9_000), Ok(true));
    assert_eq!(go(&mut deck, &ear), Step::Read(1));
    assert_eq!(go(&mut deck, &ear), Step::Over(1));
    assert_eq!(place(&mut deck), Some((1, 10_010)));
}

#[test]
fn it_stops_and_goes_on_where_it_was() {
    let ear = Ear::new();
    let mut deck = Deck::new(ear.clone());
    deck.play(1, Box::new(song(1, RATE, 192_000)), 0).unwrap();
    work(&mut deck);
    ear.listen(30);
    let Ok(()) = deck.pause();
    // There is nothing to do until the user wants something else.
    ear.listen(500);
    assert_eq!((work(&mut deck), deck.is_paused()), (Step::Rest(None), true));
    let stopped = place(&mut deck);
    assert_eq!(stopped, Some((1, 310)));
    // The place can be changed meanwhile, and stays.
    assert_eq!(deck.seek(1_000), Ok(true));
    work(&mut deck);
    ear.listen(500);
    assert_eq!(place(&mut deck), Some((1, 1_000)));
    let Ok(()) = deck.go_on();
    assert_eq!(go(&mut deck, &ear), Step::Read(1));
    assert_eq!(go(&mut deck, &ear), Step::Over(1));
    let heard = ear.heard();
    let expected: Vec<Frame> = (48_000..192_000).map(|at| frame(1, at)).collect();
    assert!(heard[31 * BLOCK..][..expected.len()] == expected);
}

#[test]
fn a_file_with_another_rate_takes_as_long() {
    let ear = Ear::new();
    let mut deck = Deck::new(ear.clone());
    deck.play(1, Box::new(song(1, 44_100, 88_200)), 0).unwrap();
    work(&mut deck);
    assert_eq!(deck.seek(500), Ok(true));
    assert_eq!(place(&mut deck), Some((1, 500)));
    assert_eq!(go(&mut deck, &ear), Step::Read(1));
    assert_eq!(go(&mut deck, &ear), Step::Over(1));
    assert_eq!(place(&mut deck), Some((1, 2_000)));
    assert_eq!(ear.heard().len(), 72_000);
}

#[test]
fn a_file_that_breaks_off_is_heard_so_far() {
    let ear = Ear::new();
    let mut deck = Deck::new(ear.clone());
    deck.play(1, Box::new(song(1, RATE, 96_000).broken(30_000)), 0).unwrap();
    assert_eq!(go(&mut deck, &ear), Step::Failed(1, MediaError::Stopped));
    // It is not tried again and again. The next one follows, as it does behind an end.
    let Ok(()) = deck.append(2, Box::new(song(2, RATE, 100)));
    assert_eq!(go(&mut deck, &ear), Step::Read(2));
    assert_eq!(go(&mut deck, &ear), Step::Over(2));
    let heard = ear.heard();
    assert_eq!((heard[29_999], heard[30_000]), (frame(1, 29_999), frame(2, 0)));
}

#[test]
fn another_song_takes_its_place_at_once() {
    let ear = Ear::new();
    let mut deck = Deck::new(ear.clone());
    deck.play(1, Box::new(song(1, RATE, 96_000)), 0).unwrap();
    work(&mut deck);
    ear.listen(5);
    deck.play(2, Box::new(song(2, RATE, 96_000)), 0).unwrap();
    work(&mut deck);
    ear.listen(10);
    let heard = ear.heard();
    assert_eq!((heard[5 * BLOCK], heard[6 * BLOCK]), (frame(1, 2_400), frame(2, 0)));
    let Ok(()) = deck.stop();
    ear.listen(10);
    assert_eq!((place(&mut deck), work(&mut deck)), (None, Step::Rest(None)));
    assert_eq!(ear.heard().len(), 17 * BLOCK);
}

/// The file says that it is a song, and nothing comes of it.
#[test]
fn a_song_without_a_frame_cannot_be_played() {
    let ear = Ear::new();
    let mut deck = Deck::new(ear.clone());
    deck.play(1, Box::new(song(1, RATE, 0)), 0).unwrap();
    assert_eq!(go(&mut deck, &ear), Step::Failed(1, MediaError::Empty));
    assert_eq!(go(&mut deck, &ear), Step::Over(1));
    assert_eq!((place(&mut deck), ear.heard().len()), (Some((1, 0)), 0));
    // Nothing is left to be heard behind its end either, and that is nobody's fault.
    deck.play(2, Box::new(song(2, RATE, 480)), 10).unwrap();
    assert_eq!(go(&mut deck, &ear), Step::Read(2));
    deck.play(3, Box::new(song(3, RATE, 480)), 0).unwrap();
    assert_eq!(deck.seek(10), Ok(true));
    assert_eq!(go(&mut deck, &ear), Step::Read(3));
}

#[test]
fn a_song_that_says_it_goes_on_for_ages() {
    // The place where an Ogg ends is a number of 63 bits, and it can be any.
    let mut deck = Deck::new(Ear::new());
    let len = i64::MAX as u64;
    deck.play(1, Box::new(song(1, 8_000, len)), 1_000).unwrap();
    assert_eq!((place(&mut deck), deck.seek(len / 8)), (Some((1, 1_000)), Ok(true)));
    assert_eq!(place(&mut deck).unwrap().0, 1);
    // As long as the system can count that far, it is the right place.
    let middle = len / 64;
    assert_eq!(deck.seek(middle), Ok(true));
    assert_eq!(place(&mut deck), Some((1, middle)));
    deck.play(1, Box::new(song(1, 8_000, len)), middle).unwrap();
    assert_eq!(place(&mut deck), Some((1, middle)));
}
