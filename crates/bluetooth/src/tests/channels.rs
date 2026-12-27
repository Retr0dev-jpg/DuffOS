//! Frames, and what is said about channels.

use crate::acl::{self, Frames, MAX_FRAME_BYTES};
use crate::l2cap::{Channels, Happened, Service};
use crate::played::Dice;

fn cut(content: &[u8], size: usize) -> Vec<Vec<u8>> {
    acl::packets(0x47, 0x40, content, size).collect()
}

fn put_together(packets: &[Vec<u8>]) -> Vec<(u16, Vec<u8>)> {
    let mut frames = Frames::default();
    packets.iter().filter_map(|packet| frames.add(&acl::read(packet).unwrap())).collect()
}

#[test]
fn a_frame_is_cut_and_put_together() {
    assert_eq!(cut(&[1, 2, 3], 310), [[0x47, 0x20, 7, 0, 3, 0, 0x40, 0, 1, 2, 3]]);
    let pieces = cut(&[1, 2, 3], 4);
    assert_eq!(pieces, [vec![0x47, 0x20, 4, 0, 3, 0, 0x40, 0], vec![0x47, 0x10, 3, 0, 1, 2, 3]]);
    let content: Vec<u8> = (0..MAX_FRAME_BYTES).map(|index| index as u8).collect();
    for length in [0, 1, 27, 306, 307, MAX_FRAME_BYTES] {
        // Down to a single byte, which is less than its length needs.
        for size in [1, 3, 27, 310, 1021] {
            let packets = cut(&content[..length], size);
            assert_eq!(put_together(&packets), [(0x40, content[..length].to_vec())], "{length} in {size}");
        }
    }
}

#[test]
fn packets_that_are_none() {
    assert!(acl::read(&[0x47, 0x20, 1, 0, 9]).is_some());
    assert!(acl::read(&[0x47, 0x20, 2, 0, 9]).is_none(), "shorter than it says");
    assert!(acl::read(&[0x47, 0x60, 1, 0, 9]).is_none(), "for several devices");
    assert!(acl::read(&[0x47, 0x20, 1]).is_none());
    assert_eq!(acl::read(&[0x47, 0x2E, 0, 0]).unwrap().handle, 0xE47);
}

#[test]
fn frames_that_are_not_what_they_say() {
    let whole = || cut(&[7; 20], 8);
    let good = (0x40, vec![7; 20]);
    // One that goes on with nothing, one that breaks off, one that goes on for
    // too long, and one that is longer than anybody was told it may be.
    let mut packets = whole().split_off(1);
    packets.push(vec![0x47, 0x10, 5, 0, 1, 0, 0x40, 0, 9]);
    packets.extend(whole());
    packets.extend(whole().into_iter().take(2));
    packets.extend(whole());
    packets.extend(whole());
    let last = packets.len() - 1;
    packets[last] = vec![0x47, 0x10, 20, 0].into_iter().chain([7; 20]).collect();
    packets.extend(whole());
    packets.extend(cut(&[7; MAX_FRAME_BYTES + 1], 100));
    packets.extend(whole());
    assert_eq!(put_together(&packets), vec![good; 4]);
}

/// Channels to a device whose words are written out here.
struct Talk(Channels);

impl Talk {
    /// Says something to the computer and returns what it says to that, without
    /// the number of the channel for signals.
    fn say(&mut self, signal: &[u8]) -> (Vec<Vec<u8>>, Vec<Happened>) {
        let happened = self.0.frame(1, signal.to_vec());
        (self.heard(), happened)
    }

    fn heard(&mut self) -> Vec<Vec<u8>> {
        self.0
            .take_out()
            .into_iter()
            .map(|(channel, signal)| {
                assert_eq!(channel, 1);
                signal
            })
            .collect()
    }

    /// A channel that this end has asked for and that is open: 0x40 here, 0x71
    /// there.
    fn open() -> Self {
        let mut talk = Self(Channels::new());
        talk.0.open(Service::Control);
        assert_eq!(talk.heard(), [[0x02, 1, 4, 0, 0x11, 0, 0x40, 0]]);
        let (heard, _) = talk.say(&[0x03, 1, 8, 0, 0x71, 0, 0x40, 0, 0, 0, 0, 0]);
        assert_eq!(heard, [[0x04, 2, 4, 0, 0x71, 0, 0, 0]]);
        let (heard, happened) = talk.say(&[0x05, 2, 6, 0, 0x40, 0, 0, 0, 0, 0]);
        assert!(heard.is_empty() && happened.is_empty() && !talk.0.is_open(Service::Control));
        let (heard, happened) = talk.say(&[0x04, 9, 4, 0, 0x40, 0, 0, 0]);
        assert_eq!(heard, [[0x05, 9, 6, 0, 0x71, 0, 0, 0, 0, 0]]);
        assert_eq!(happened, [Happened::Opened(Service::Control)]);
        assert!(talk.0.is_open(Service::Control));
        talk
    }
}

#[test]
fn a_channel_from_here() {
    let mut talk = Talk::open();
    assert_eq!(talk.0.frame(0x40, vec![1, 2]), [Happened::Data(Service::Control, vec![1, 2])]);
    assert_eq!(talk.0.frame(0x41, vec![1, 2]), []);
    assert!(talk.0.send(Service::Control, vec![3]));
    assert_eq!(talk.0.take_out(), [(0x71, vec![3])]);
    assert!(!talk.0.send(Service::Interrupt, vec![3]));
    // A no to a question from before, which it has answered well.
    assert_eq!(talk.say(&[0x01, 2, 2, 0, 0, 0]), (vec![], vec![]));
    assert!(talk.0.is_open(Service::Control));
    // It is asked for once.
    talk.0.open(Service::Control);
    assert_eq!(talk.heard(), Vec::<Vec<u8>>::new());
    talk.0.close(Service::Control);
    assert_eq!(talk.heard(), [[0x06, 3, 4, 0, 0x71, 0, 0x40, 0]]);
    assert!(!talk.0.send(Service::Control, vec![3]));
    // An answer to something else.
    assert_eq!(talk.say(&[0x07, 2, 4, 0, 0x71, 0, 0x40, 0]).1, []);
    assert_eq!(talk.say(&[0x07, 3, 4, 0, 0x71, 0, 0x40, 0]).1, [Happened::Closed(Service::Control)]);
    // The next one has another number.
    talk.0.open(Service::Control);
    assert_eq!(talk.heard(), [[0x02, 4, 4, 0, 0x11, 0, 0x41, 0]]);
}

/// The numbers begin again at some time, and then the first ones can still be in
/// use.
#[test]
fn numbers_that_are_taken() {
    let mut talk = Talk::open();
    let mut last = 0x40;
    for _ in 0x41..=0x1_0000 {
        talk.0.open(Service::Interrupt);
        let heard = talk.heard().remove(0);
        let ours = u16::from_le_bytes([heard[6], heard[7]]);
        assert_eq!(ours, if last == u16::MAX { 0x41 } else { last + 1 });
        last = ours;
        let (_, happened) = talk.say(&[0x01, heard[1], 2, 0, 0, 0]);
        assert_eq!(happened, [Happened::Closed(Service::Interrupt)]);
    }
    assert_eq!(last, 0x41);
}

#[test]
fn a_channel_from_the_device_waits_for_proof() {
    let mut talk = Talk(Channels::new());
    let (heard, happened) = talk.say(&[0x02, 5, 4, 0, 0x11, 0, 0x71, 0]);
    assert_eq!((heard, happened), (vec![vec![0x03, 5, 8, 0, 0x40, 0, 0x71, 0, 1, 0, 1, 0]], vec![]));
    // It cannot do anything with it yet.
    assert_eq!(talk.say(&[0x04, 6, 4, 0, 0x40, 0, 0, 0]).0, [[0x01, 6, 6, 0, 2, 0, 0x40, 0, 0, 0]]);
    assert_eq!(talk.0.frame(0x40, vec![1]), []);
    talk.0.trust();
    assert_eq!(talk.heard(), [vec![0x03, 5, 8, 0, 0x40, 0, 0x71, 0, 0, 0, 0, 0], vec![0x04, 1, 4, 0, 0x71, 0, 0, 0]]);
    // From now on there is no waiting.
    let (heard, _) = talk.say(&[0x02, 7, 4, 0, 0x13, 0, 0x72, 0]);
    assert_eq!(heard[0], [0x03, 7, 8, 0, 0x41, 0, 0x72, 0, 0, 0, 0, 0]);
    // The same again, a number that is taken, one that cannot be, and a service
    // that is not here: the last is what asks this computer what it can do.
    for (service, number, result) in [(0x13, 0x73, 4), (0x13, 0x72, 7), (0x13, 0x01, 6), (0x01, 0x74, 2), (0x1001, 0x74, 2)] {
        let [service, number] = [service as u16, number].map(u16::to_le_bytes);
        let (heard, _) = talk.say(&[&[0x02, 8, 4, 0], &service[..], &number].concat());
        assert_eq!(heard, [[&[0x03, 8, 8, 0, 0, 0], &number[..], &[result, 0, 0, 0]].concat()]);
    }
    // The device ends it, and has to say which one it means.
    assert_eq!(talk.say(&[0x06, 9, 4, 0, 0x40, 0, 0x72, 0]), (vec![], vec![]));
    let (heard, happened) = talk.say(&[0x06, 9, 4, 0, 0x40, 0, 0x71, 0]);
    assert_eq!((heard, happened), (vec![vec![0x07, 9, 4, 0, 0x40, 0, 0x71, 0]], vec![Happened::Closed(Service::Control)]));
    assert_eq!(talk.say(&[0x06, 9, 4, 0, 0x40, 0, 0x71, 0]).0, [[0x01, 9, 6, 0, 2, 0, 0x40, 0, 0x71, 0]]);
}

#[test]
fn a_device_that_does_not_give_a_channel() {
    // It has no such service, refuses for its safety, gives a number that cannot
    // be, does not understand.
    for answer in [
        &[0x03, 1, 8, 0, 0, 0, 0x40, 0, 2, 0, 0, 0][..],
        &[0x03, 1, 8, 0, 0, 0, 0x40, 0, 3, 0, 0, 0],
        &[0x03, 1, 8, 0, 1, 0, 0x40, 0, 0, 0, 0, 0],
        &[0x01, 1, 2, 0, 0, 0],
    ] {
        let mut talk = Talk(Channels::new());
        talk.0.open(Service::Control);
        talk.heard();
        // It has to think first.
        assert_eq!(talk.say(&[0x03, 1, 8, 0, 0, 0, 0x40, 0, 1, 0, 2, 0]), (vec![], vec![]));
        // Answers to other questions, to none, and too short ones.
        for nothing in [
            &[0x03, 2, 8, 0, 0x71, 0, 0x40, 0, 0, 0, 0, 0][..],
            &[0x03, 1, 8, 0, 0x71, 0, 0x41, 0, 0, 0, 0, 0],
            &[0x03, 1, 2, 0, 0x71, 0],
        ] {
            assert_eq!(talk.say(nothing), (vec![], vec![]));
        }
        assert_eq!(talk.say(answer), (vec![], vec![Happened::Closed(Service::Control)]));
    }
    // It gives a number that it has given to another channel.
    let mut talk = Talk::open();
    talk.0.open(Service::Interrupt);
    talk.heard();
    let answer = [0x03, 3, 8, 0, 0x71, 0, 0x41, 0, 0, 0, 0, 0];
    assert_eq!(talk.say(&answer), (vec![], vec![Happened::Closed(Service::Interrupt)]));
}

#[test]
fn how_a_device_wants_to_use_a_channel() {
    let mut talk = Talk::open();
    let mut ask = |options: &[u8]| {
        let content = [&[0x40, 0, 0, 0], options].concat();
        let (heard, _) = talk.say(&[&[0x04, 9, content.len() as u8, 0], &content[..]].concat());
        assert_eq!(heard.len(), 1);
        assert_eq!(heard[0][..2], [0x05, 9]);
        assert_eq!(heard[0][4..8], [0x71, 0, 0, 0]);
        heard[0][8..].to_vec()
    };
    // Its frames, how long it keeps what it cannot send, how evenly it sends, and
    // something that may be passed over.
    let evenly = [&[0x03, 22][..], &[0; 22]].concat();
    assert_eq!(ask(&[&[0x01, 2, 0x30, 0x00, 0x02, 2, 0xFF, 0xFF][..], &evenly, &[0x99, 1, 7]].concat()), [0, 0]);
    // Too short a frame, a mode with numbered frames, both.
    assert_eq!(ask(&[0x01, 2, 0x2F, 0x00]), [1, 0, 0x01, 2, 0x30, 0x00]);
    let modes = [0x04, 9, 3, 63, 3, 0xD0, 0x07, 0xE0, 0x2E, 0xF2, 0x03];
    assert_eq!(ask(&modes), [1, 0, 0x04, 9, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(ask(&[0x04, 9, 0, 0, 0, 0, 0, 0, 0, 0, 0]), [0, 0]);
    // What nobody knows: all of it is named, as far as the shortest frame has room for it.
    assert_eq!(ask(&[0x19, 1, 7, 0x1A, 0, 0x01, 2, 0x30, 0x00, 0x1B, 1, 8]), [3, 0, 0x19, 1, 7, 0x1A, 0, 0x1B, 1, 8]);
    let longest = [&[0x19, 36][..], &[7; 36]].concat();
    assert_eq!(ask(&longest), [&[3, 0], &longest[..]].concat());
    assert_eq!(ask(&[&longest[..], &[0x1A, 0]].concat()), [&[3, 0], &longest[..]].concat());
    assert_eq!(ask(&[&[0x19, 37][..], &[7; 37], &[0x1A, 0]].concat()), [2, 0]);
    // What ends too soon.
    assert_eq!(ask(&[0x01, 2, 0x30]), [2, 0]);
    assert_eq!(ask(&[0x01, 1, 0x30]), [2, 0]);
    assert_eq!(ask(&[0x01]), [2, 0]);
    assert_eq!(ask(&[0x04, 0]), [2, 0]);
    // The shortest frame that was agreed on counts for what is sent.
    assert!(talk.0.send(Service::Control, vec![0; 48]));
    assert!(!talk.0.send(Service::Control, vec![0; 49]));
}

#[test]
fn what_a_device_wants_comes_in_parts() {
    let mut talk = Talk(Channels::new());
    talk.0.open(Service::Control);
    talk.heard();
    talk.say(&[0x03, 1, 8, 0, 0x71, 0, 0x40, 0, 0, 0, 0, 0]);
    // More follows, says the first part, and gets an answer that says the same.
    let (heard, _) = talk.say(&[0x04, 7, 8, 0, 0x40, 0, 1, 0, 0x01, 2, 0x64, 0x00]);
    assert_eq!(heard, [[0x05, 7, 6, 0, 0x71, 0, 1, 0, 0, 0]]);
    let (_, happened) = talk.say(&[0x05, 2, 6, 0, 0x40, 0, 0, 0, 0, 0]);
    assert_eq!(happened, [], "the last part is missing");
    // Something that gets a no does not count.
    let (heard, happened) = talk.say(&[0x04, 8, 8, 0, 0x40, 0, 0, 0, 0x01, 2, 0x01, 0x00]);
    assert_eq!((heard[0][8], happened), (1, vec![]));
    let (_, happened) = talk.say(&[0x04, 8, 4, 0, 0x40, 0, 0, 0]);
    assert_eq!(happened, [Happened::Opened(Service::Control)]);
    assert!(!talk.0.send(Service::Control, vec![0; 101]));
}

#[test]
fn a_device_that_does_not_like_what_is_wanted() {
    let mut talk = Talk(Channels::new());
    talk.0.open(Service::Control);
    talk.heard();
    talk.say(&[0x03, 1, 8, 0, 0x71, 0, 0x40, 0, 0, 0, 0, 0]);
    assert_eq!(talk.say(&[0x05, 2, 6, 0, 0x41, 0, 0, 0, 1, 0]), (vec![], vec![]), "about another channel");
    // It is still thinking, and then it has more to say than fits into one answer:
    // it is asked for the rest.
    assert_eq!(talk.say(&[0x05, 2, 6, 0, 0x40, 0, 0, 0, 4, 0]), (vec![], vec![]));
    assert_eq!(talk.say(&[0x05, 2, 6, 0, 0x40, 0, 1, 0, 0, 0]), (vec![vec![0x04, 3, 4, 0, 0x71, 0, 0, 0]], vec![]));
    assert_eq!(talk.say(&[0x05, 3, 6, 0, 0x40, 0, 0, 0, 1, 0]), (vec![vec![0x04, 4, 4, 0, 0x71, 0, 0, 0]], vec![]));
    assert_eq!(talk.say(&[0x05, 4, 6, 0, 0x40, 0, 0, 0, 1, 0]), (vec![], vec![Happened::Closed(Service::Control)]));
}

#[test]
fn questions_about_this_computer() {
    let mut talk = Talk(Channels::new());
    let (heard, _) = talk.say(&[0x0A, 1, 2, 0, 2, 0, 0x08, 2, 3, 0, 7, 8, 9, 0x0A, 3, 2, 0, 3, 0]);
    assert_eq!(heard, [
        vec![0x0B, 1, 8, 0, 2, 0, 0, 0, 0, 0, 0, 0],
        vec![0x09, 2, 3, 0, 7, 8, 9],
        vec![0x0B, 3, 4, 0, 3, 0, 1, 0],
    ]);
    // Unknown, or without what belongs to it.
    for (code, length) in [(0x55, 0), (0x02, 0), (0x04, 0), (0x0A, 0)] {
        assert_eq!(talk.say(&[code, 4, length, 0]).0, [[0x01, 4, 2, 0, 0, 0]]);
    }
    // Answers to nothing get none, or two such ends would never stop.
    for code in [0x01, 0x03, 0x05, 0x07, 0x09, 0x0B] {
        assert_eq!(talk.say(&[code, 4, 0, 0]), (vec![], vec![]));
    }
    // One that is cut off.
    assert_eq!(talk.say(&[0x08, 4, 3, 0, 1]), (vec![], vec![]));
}

/// Signals about channels there are and about others, some of them answers to what
/// was asked, in any order. No channel is open twice, or closed that was not there.
#[test]
fn signals_without_sense() {
    let mut dice = Dice(31);
    let mut opened = 0;
    for _ in 0..2000 {
        let mut channels = Channels::new();
        let mut open: Vec<Service> = Vec::new();
        // What this end has said last, and the number of its newest channel.
        let (mut last, mut newest) = (vec![0u8; 12], [0x40, 0]);
        for _ in 0..200 {
            let service = [Service::Discovery, Service::Control, Service::Interrupt][dice.below(3)];
            match dice.below(30) {
                0..=3 => channels.open(service),
                4 => channels.close(service),
                5 => assert!(!channels.send(service, vec![1; dice.below(700)]) || channels.is_open(service)),
                6 => channels.trust(),
                _ => {}
            }
            let is_newest = dice.below(3) != 0;
            let mut word = || [1, 0x11, 0x13, 0x40, 0x41, 0x42, 0x43, 0x44, 0x71, 0x72, 0x73][dice.below(11)] as u16;
            let (a, b) = (word().to_le_bytes(), word().to_le_bytes());
            let a = if is_newest { newest } else { a };
            // The number of the last question, or of one near it.
            let question = last[1].wrapping_add([0, 0, 0, 0, 1, 255][dice.below(6)]);
            // Zero is yes.
            let fine = u8::from(dice.below(15) == 0);
            let mut signal = match dice.below(9) {
                0 => vec![0x02, question, 4, 0, [0x11, 0x13, 0x01][dice.below(3)], 0, a[0], a[1]],
                1..=3 => vec![0x03, question, 8, 0, b[0], b[1], a[0], a[1], fine, 0, 0, 0],
                4 | 5 => vec![0x04, question, 4, 0, a[0], a[1], fine & dice.below(2) as u8, 0],
                6 | 7 => vec![0x05, question, 6, 0, a[0], a[1], 0, 0, fine, 0],
                _ => vec![[0x01, 0x06, 0x07, 0x0A, 0x33][dice.below(5)], question, 4, 0, a[0], a[1], b[0], b[1]],
            };
            if dice.below(30) == 0 {
                let at = dice.below(signal.len());
                signal[at] = dice.roll() as u8;
            }
            for what in channels.frame(1, signal) {
                match what {
                    Happened::Opened(service) => {
                        opened += 1;
                        assert!(!open.contains(&service) && channels.is_open(service));
                        open.push(service);
                    }
                    Happened::Closed(service) => {
                        open.retain(|&there| there != service);
                        assert!(!channels.is_there(service));
                    }
                    Happened::Data(..) => panic!("that was a signal"),
                }
            }
            for (channel, content) in channels.take_out() {
                assert!(content.len() <= MAX_FRAME_BYTES);
                if channel == 1 {
                    last = content;
                    last.resize(12, 0);
                    match last[0] {
                        0x02 => newest = [last[6], last[7]],
                        0x03 if last[4] != 0 => newest = [last[4], last[5]],
                        _ => {}
                    }
                }
            }
        }
    }
    assert!(opened > 1000, "{opened}");
}
