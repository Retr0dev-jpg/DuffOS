//! What a program plays, between the program and the mixer.
//!
//! A program writes when it has something, the mixer takes a block every 10 ms,
//! and neither waits for the other. In between lies a queue with room for a
//! third of a second. What happens when the two do not go together is decided
//! here:
//!
//! * **The queue runs dry** although nobody has said that this is the end. The
//!   program is late. What there is becomes quieter, so that nothing clicks, and
//!   then there is silence. The program is not heard again with each few
//!   frames that it brings, which would be a buzz without end if it is always a
//!   little too slow, but when it has gathered [`GATHERED`], or has had as long
//!   for it.
//! * **Nothing comes for [`REST`]**: the program had nothing more to play. What
//!   comes then is a new sound and is heard at once.
//! * **It is stopped for a while, or what waits is thrown away**: the next few
//!   frames become quieter, and what comes behind them begins from nothing.

use alloc::vec::Vec;

use crate::mix::Gain;
use crate::{Frame, RATE, SILENCE};

/// How many frames the queue holds: 341 ms, 64 KiB.
pub const QUEUE: usize = 16 * 1024;
/// How many frames a program has to have ready before it is heard again after it
/// was late: 100 ms.
pub const GATHERED: usize = RATE as usize / 10;
/// After so many frames of silence, half a second, a sound is over.
pub const REST: usize = RATE as usize / 2;

/// The sound of a program on its way to the mixer.
pub struct Stream {
    /// The queue, a ring, always [`QUEUE`] long.
    ring: Vec<Frame>,
    /// Where the oldest frame is, and how many there are.
    first: usize,
    count: usize,
    /// How many of the oldest were thrown away and are still to be faded out.
    thrown_away: usize,
    /// How loud it is to be.
    level: Gain,
    /// The factor the last block ended with, and its last frame.
    now: Gain,
    last: Frame,
    paused: bool,
    /// Nothing more comes, so that the queue may run dry.
    ends: bool,
    condition: Condition,
    /// How many frames were taken to be heard, and how many were not there in the
    /// middle of a sound.
    played: u64,
    missed: u64,
    /// Up to where in the time of the mixer something of it is heard.
    heard_until: u64,
}

/// How it goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Condition {
    /// The next frames are the beginning of a sound.
    New,
    Playing,
    /// It is late: so many frames are missing by now, and since so many there is
    /// something in the queue again.
    Late { missing: usize, gathering: usize },
}

/// A block that was taken out of the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block {
    /// How many frames there are.
    pub frames: usize,
    /// How loud they are at the beginning and at the end, for [`mix::add`](crate::mix::add).
    pub from: Gain,
    pub to: Gain,
}

impl Block {
    const EMPTY: Block = Block { frames: 0, from: Gain::SILENT, to: Gain::SILENT };
}

impl Stream {
    /// One with an empty queue, as loud as the program makes it. `None` if there is
    /// no memory for it.
    pub fn new() -> Option<Self> {
        let mut ring = Vec::new();
        ring.try_reserve_exact(QUEUE).ok()?;
        ring.resize(QUEUE, SILENCE);
        Some(Self {
            ring,
            first: 0,
            count: 0,
            thrown_away: 0,
            level: Gain::FULL,
            now: Gain::FULL,
            last: SILENCE,
            paused: false,
            ends: false,
            condition: Condition::New,
            played: 0,
            missed: 0,
            heard_until: 0,
        })
    }

    /// How many frames there is room for.
    pub fn room(&self) -> usize {
        QUEUE - self.count
    }

    /// How many frames wait to be heard.
    pub fn queued(&self) -> usize {
        self.count - self.thrown_away
    }

    pub fn played(&self) -> u64 {
        self.played
    }

    pub fn missed(&self) -> u64 {
        self.missed
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// Puts as many of the frames into the queue as there is room for, and says how
    /// many that is.
    pub fn write(&mut self, frames: &[Frame]) -> usize {
        let frames = &frames[..frames.len().min(self.room())];
        if frames.is_empty() {
            return 0;
        }
        self.ends = false;
        let at = (self.first + self.count) % QUEUE;
        let (here, rest) = frames.split_at(frames.len().min(QUEUE - at));
        self.ring[at..at + here.len()].copy_from_slice(here);
        self.ring[..rest.len()].copy_from_slice(rest);
        self.count += frames.len();
        frames.len()
    }

    /// Nothing more comes for now: what waits is played to its last frame, however
    /// little it is.
    pub fn end(&mut self) {
        self.ends = true;
    }

    pub fn pause(&mut self) {
        self.paused = true;
    }

    pub fn go_on(&mut self) {
        if self.paused {
            self.paused = false;
            if self.count > 0 {
                // That it was silent was wanted: nothing is missing.
                self.condition = Condition::Playing;
                self.now = Gain::SILENT;
            } else {
                self.begin_anew();
            }
        }
    }

    /// Throws away what waits to be played.
    pub fn throw_away(&mut self) {
        self.thrown_away = self.count;
        if self.count == 0 || matches!(self.condition, Condition::Late { .. }) {
            self.begin_anew();
        }
    }

    pub fn set_level(&mut self, level: Gain) {
        self.level = level;
        if self.condition == Condition::New {
            self.now = level;
        }
    }

    /// Whether the mixer has to come again for it: something waits and is not
    /// stopped, or is to become silent first, or is late.
    pub fn is_active(&self) -> bool {
        match self.paused {
            true => self.is_audible() || self.thrown_away > 0,
            false => self.count > 0 || self.condition != Condition::New,
        }
    }

    /// How many of the frames that were taken are still to be heard, when the mixer's time
    /// is heard up to `heard`.
    pub fn ahead(&self, heard: u64) -> u64 {
        self.heard_until.saturating_sub(heard)
    }

    /// Whether all of it has been taken, and has been heard once the mixer's time is at
    /// `heard`.
    pub fn is_over(&self, heard: u64) -> bool {
        self.count == 0 && heard >= self.heard_until
    }

    /// Whether the last block did not end in silence and more was to follow.
    fn is_audible(&self) -> bool {
        self.count > 0 && self.condition == Condition::Playing && self.now != Gain::SILENT
    }

    /// Takes the next block for the mixer, whose time is at `time`: the frames go to
    /// `out`, as many as there are. The mixer has to ask for a block of every stream
    /// at every step, also of one that has nothing: that is how it is known how long
    /// it was silent.
    pub fn take(&mut self, out: &mut [Frame], time: u64) -> Block {
        if self.thrown_away > 0 {
            return self.fade_out(self.thrown_away, out, time);
        }
        if self.paused {
            // What fades out now belongs to the sound and is not taken twice.
            return if self.is_audible() { self.fade_out(0, out, time) } else { Block::EMPTY };
        }
        if self.condition == Condition::Playing && self.count == 0 {
            return self.run_dry_at_the_end(out);
        }
        if self.is_waited_for(out.len()) {
            return Block::EMPTY;
        }
        let from = self.now;
        let frames = self.take_out(out);
        self.heard_until = time + frames as u64;
        (self.condition, self.now) = if frames == out.len() {
            (Condition::Playing, self.level)
        } else if self.ends {
            (Condition::New, self.level)
        } else {
            (Condition::Late { missing: out.len() - frames, gathering: 0 }, Gain::SILENT)
        };
        Block { frames, from, to: self.now }
    }

    /// The queue ran dry together with the last block, which could not know. Its last
    /// frame is held and becomes silent.
    fn run_dry_at_the_end(&mut self, out: &mut [Frame]) -> Block {
        if self.ends {
            self.begin_anew();
            return Block::EMPTY;
        }
        out.fill(self.last);
        let from = self.now;
        self.now = Gain::SILENT;
        self.condition = Condition::Late { missing: out.len(), gathering: 0 };
        Block { frames: out.len(), from, to: Gain::SILENT }
    }

    /// Whether there is nothing to be heard for another `step` frames, because nothing
    /// is there, or not enough of it after the program was late.
    fn is_waited_for(&mut self, step: usize) -> bool {
        let Condition::Late { missing, gathering } = self.condition else {
            return self.count == 0;
        };
        let is_enough = self.ends || self.count >= GATHERED || gathering >= GATHERED;
        if self.count > 0 && is_enough {
            self.missed += missing as u64;
            self.condition = Condition::Playing;
            return false;
        }
        if self.count == 0 && (self.ends || missing >= REST) {
            self.begin_anew();
            return true;
        }
        let gathering = if self.count > 0 { gathering + step } else { 0 };
        self.condition = Condition::Late { missing: missing + step, gathering };
        true
    }

    /// The sound that was is over. The next one is not faded in.
    fn begin_anew(&mut self) {
        self.condition = Condition::New;
        self.now = self.level;
    }

    /// Takes a block that becomes silent. Of the frames in the queue the first `gone` are
    /// not wanted any more: what the block does not have of them is left out.
    fn fade_out(&mut self, gone: usize, out: &mut [Frame], time: u64) -> Block {
        let from = self.now;
        let was_heard = self.condition == Condition::Playing && from != Gain::SILENT;
        let len = if gone > 0 { gone.min(out.len()) } else { out.len() };
        let frames = if was_heard { self.take_out(&mut out[..len]) } else { 0 };
        let left_out = gone.saturating_sub(frames);
        self.first = (self.first + left_out) % QUEUE;
        self.count -= left_out;
        self.thrown_away = 0;
        self.now = Gain::SILENT;
        if self.count == 0 {
            self.begin_anew();
        }
        if frames == 0 {
            return Block::EMPTY;
        }
        self.heard_until = time + frames as u64;
        Block { frames, from, to: Gain::SILENT }
    }

    /// Copies the oldest frames out, as many as there are and `out` takes.
    fn take_out(&mut self, out: &mut [Frame]) -> usize {
        let frames = self.count.min(out.len());
        let (to_the_end, rest) = out[..frames].split_at_mut(frames.min(QUEUE - self.first));
        to_the_end.copy_from_slice(&self.ring[self.first..self.first + to_the_end.len()]);
        rest.copy_from_slice(&self.ring[..rest.len()]);
        self.first = (self.first + frames) % QUEUE;
        self.count -= frames;
        self.played += frames as u64;
        self.last = out[..frames].last().copied().unwrap_or(self.last);
        frames
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the mixer takes at once.
    const STEP: usize = 480;

    /// A frame that says which one it is.
    fn frame(number: usize) -> Frame {
        [number as i16, !(number as i16)]
    }

    /// A stream and the time of its mixer, and what came out of it so far.
    struct Try {
        stream: Stream,
        time: u64,
        out: Vec<Frame>,
    }

    impl Try {
        fn new() -> Self {
            Self { stream: Stream::new().unwrap(), time: 0, out: Vec::new() }
        }

        /// Writes frames that say which they are, from `first` on.
        fn write(&mut self, first: usize, frames: usize) -> usize {
            let sound: Vec<Frame> = (first..first + frames).map(frame).collect();
            self.stream.write(&sound)
        }

        fn take(&mut self) -> Block {
            let mut out = [SILENCE; STEP];
            let block = self.stream.take(&mut out, self.time);
            self.time += STEP as u64;
            self.out.extend_from_slice(&out[..block.frames]);
            block
        }

        /// How many blocks it takes until there is something to be heard again.
        fn silent_blocks(&mut self) -> usize {
            (0..1000).position(|_| self.take().frames > 0).expect("it stays silent")
        }
    }

    fn block(frames: usize, from: Gain, to: Gain) -> Block {
        Block { frames, from, to }
    }

    const WHOLE: Block = Block { frames: STEP, from: Gain::FULL, to: Gain::FULL };

    /// Written in pieces of one length, taken in pieces of another, around the
    /// queue several times: nothing is lost or changes its place.
    #[test]
    fn what_is_written_comes_out() {
        let mut run = Try::new();
        let mut written = 0;
        while run.out.len() < 5 * QUEUE {
            while run.stream.room() >= 1111 {
                assert_eq!(run.write(written, 1111), 1111);
                written += 1111;
            }
            assert_eq!(run.take(), WHOLE);
        }
        for (number, out) in run.out.iter().enumerate() {
            assert_eq!(*out, frame(number));
        }
        assert_eq!((run.stream.played(), run.stream.missed()), (run.out.len() as u64, 0));
        assert_eq!(run.stream.queued(), written - run.out.len());
    }

    #[test]
    fn a_full_queue_takes_no_more() {
        let mut run = Try::new();
        assert_eq!(run.write(0, QUEUE + 5), QUEUE);
        assert_eq!((run.stream.room(), run.stream.queued(), run.write(0, 1)), (0, QUEUE, 0));
        run.take();
        assert_eq!((run.stream.room(), run.write(0, 1000)), (STEP, STEP));
    }

    /// A short sound that ends is heard to its last frame, as loud as it began, and is
    /// over when the mixer's time has gone past it.
    #[test]
    fn a_sound_that_ends() {
        let mut run = Try::new();
        run.write(0, STEP + 100);
        run.stream.end();
        assert_eq!(run.take(), WHOLE);
        assert!(run.stream.is_active() && !run.stream.is_over(run.time));
        assert_eq!(run.take(), block(100, Gain::FULL, Gain::FULL));
        assert!(!run.stream.is_active());
        assert!(!run.stream.is_over(STEP as u64 + 99) && run.stream.is_over(STEP as u64 + 100));
        assert_eq!((run.stream.ahead(STEP as u64), run.stream.ahead(run.time)), (100, 0));
        assert_eq!((run.take(), run.stream.missed()), (Block::EMPTY, 0));
        // The next one begins at once. This one ends together with a block.
        run.write(0, STEP);
        run.stream.end();
        assert_eq!((run.take(), run.take(), run.take()), (WHOLE, Block::EMPTY, Block::EMPTY));
        assert_eq!((run.stream.missed(), run.stream.is_active()), (0, false));
    }

    /// The program is late, and brings little then: it has to gather some first.
    #[test]
    fn a_queue_that_runs_dry() {
        let mut run = Try::new();
        run.write(0, STEP + 100);
        assert_eq!(run.take(), WHOLE);
        assert_eq!(run.take(), block(100, Gain::FULL, Gain::SILENT));
        assert!(run.stream.is_active());
        assert_eq!((run.take(), run.take()), (Block::EMPTY, Block::EMPTY));
        run.write(0, 1000);
        assert_eq!((run.take(), run.take()), (Block::EMPTY, Block::EMPTY));
        run.write(0, GATHERED - 1000);
        assert_eq!(run.take(), block(STEP, Gain::SILENT, Gain::FULL));
        assert_eq!(run.take(), WHOLE);
        // The rest of the block in which it ran dry, and four whole ones.
        assert_eq!(run.stream.missed(), (STEP - 100 + 4 * STEP) as u64);
    }

    /// It ran dry just between two blocks: the last frame is held and fades.
    #[test]
    fn a_queue_that_runs_dry_between_two_blocks() {
        let mut run = Try::new();
        run.write(0, STEP);
        assert_eq!(run.take(), WHOLE);
        assert!(run.stream.is_active() && run.stream.is_over(run.time));
        assert_eq!(run.take(), block(STEP, Gain::FULL, Gain::SILENT));
        assert!(run.out[STEP..].iter().all(|&out| out == frame(479)));
        assert_eq!((run.take(), run.stream.played()), (Block::EMPTY, STEP as u64));
    }

    /// A program that is always too slow is heard once in a while for a while, and not
    /// with every few frames it has.
    #[test]
    fn a_program_that_is_always_too_slow() {
        let mut run = Try::new();
        run.write(0, 100);
        assert_eq!(run.take(), block(100, Gain::FULL, Gain::SILENT));
        let mut begins = 0;
        for _ in 0..1000 {
            run.write(0, STEP / 2);
            let block = run.take();
            begins += usize::from(block.frames > 0 && block.from == Gain::SILENT);
        }
        // It has half of what is needed. So it gathers for 100 ms and is heard for 100 ms,
        // about fifty times in these ten seconds.
        assert!((40..60).contains(&begins), "{begins}");
        assert!((200_000..280_000).contains(&run.stream.missed()), "{}", run.stream.missed());
    }

    /// The few frames of a program that never says that this is the end are heard all
    /// the same, a little later; and what comes after a long silence is a new sound.
    #[test]
    fn little_is_heard_later_and_something_new_at_once() {
        let mut run = Try::new();
        run.write(0, 100);
        run.take();
        run.write(0, 100);
        assert_eq!(run.silent_blocks(), GATHERED / STEP);
        assert!(run.stream.missed() > 0);
        let missed = run.stream.missed();
        for _ in 0..REST / STEP + 1 {
            assert_eq!(run.take(), Block::EMPTY);
        }
        assert!(!run.stream.is_active());
        run.write(0, 1000);
        assert_eq!((run.take(), run.stream.missed()), (WHOLE, missed));
    }

    #[test]
    fn stopped_and_gone_on() {
        let mut run = Try::new();
        run.write(0, 4 * STEP);
        run.take();
        run.stream.pause();
        assert!(run.stream.is_paused() && run.stream.is_active());
        assert_eq!(run.take(), block(STEP, Gain::FULL, Gain::SILENT));
        assert!(!run.stream.is_active());
        for _ in 0..1000 {
            assert_eq!(run.take(), Block::EMPTY);
        }
        run.stream.go_on();
        assert_eq!((run.take(), run.take()), (block(STEP, Gain::SILENT, Gain::FULL), WHOLE));
        assert_eq!((run.stream.missed(), run.stream.played()), (0, 4 * STEP as u64));
        assert_eq!(run.out[2 * STEP], frame(2 * STEP));
        // Stopped before anything was written, and with nothing in the queue.
        let mut run = Try::new();
        run.stream.pause();
        assert_eq!((run.write(0, 1000), run.take(), run.stream.is_active()), (1000, Block::EMPTY, false));
        run.stream.throw_away();
        assert!(run.stream.is_active());
        assert_eq!((run.take(), run.stream.room()), (Block::EMPTY, QUEUE));
        run.stream.go_on();
        assert!(!run.stream.is_active());
        run.write(0, 1000);
        assert_eq!((run.take(), run.stream.missed()), (WHOLE, 0));
    }

    #[test]
    fn thrown_away() {
        let mut run = Try::new();
        run.write(0, 5000);
        run.take();
        run.stream.throw_away();
        assert_eq!(run.stream.queued(), 0);
        // What is written now comes after the few frames that fade out.
        run.write(7000, 5000);
        assert_eq!(run.stream.queued(), 5000);
        assert_eq!(run.take(), block(STEP, Gain::FULL, Gain::SILENT));
        assert_eq!(run.take(), block(STEP, Gain::SILENT, Gain::FULL));
        assert_eq!((run.out[2 * STEP - 1][0], run.out[2 * STEP][0]), (2 * STEP as i16 - 1, 7000));
        assert_eq!((run.stream.queued(), run.stream.missed()), (5000 - STEP, 0));
        // Fewer than a block, and nothing behind.
        run.stream.throw_away();
        run.take();
        run.write(0, 50);
        run.stream.throw_away();
        assert_eq!((run.take(), run.stream.is_active(), run.stream.room()), (Block::EMPTY, false, QUEUE));
        run.write(0, 1000);
        assert_eq!(run.take(), WHOLE);
    }

    /// A program changes how loud it is while it plays: over a block, never at once.
    #[test]
    fn its_own_level() {
        let half = Gain::new(1 << 14);
        let mut run = Try::new();
        run.stream.set_level(half);
        run.write(0, 5 * STEP);
        assert_eq!(run.take(), block(STEP, half, half));
        run.stream.set_level(Gain::SILENT);
        assert_eq!(run.take(), block(STEP, half, Gain::SILENT));
        assert_eq!(run.take(), block(STEP, Gain::SILENT, Gain::SILENT));
        run.stream.set_level(Gain::FULL);
        assert_eq!(run.take(), block(STEP, Gain::SILENT, Gain::FULL));
    }

    /// Everything at random, for a long time: the numbers stay together, and nothing
    /// that was written comes out in another order.
    #[test]
    fn whatever_a_program_does() {
        let mut state = 0x2545_F491_4F6C_DD1D_u64;
        let mut random = move |below: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 33) as usize % below
        };
        let mut run = Try::new();
        let mut written = 0;
        for _ in 0..200_000 {
            match random(16) {
                0 => run.stream.pause(),
                1..=3 => run.stream.go_on(),
                4 => run.stream.throw_away(),
                5 => run.stream.end(),
                6 => run.stream.set_level(Gain::new(random(1 << 16) as u16)),
                7..=10 => {
                    let frames = random(3000);
                    // Kept below the range of a sample, so that the order can be seen.
                    written = if written + frames > 30_000 { 0 } else { written };
                    written += run.write(written, frames);
                }
                _ => {
                    let (from, before) = (run.stream.now, run.out.len());
                    let queued = run.stream.queued();
                    let block = run.take();
                    assert!(block.frames <= STEP && run.stream.queued() <= queued);
                    if block.frames > 0 {
                        assert!(block.from == from || block.from == Gain::SILENT, "it does not jump");
                    }
                    let taken = &run.out[before..];
                    assert!(taken.is_sorted_by_key(|frame| frame[0]) || taken.iter().any(|frame| frame[0] == 0));
                    run.out.clear();
                }
            }
            assert!(run.stream.queued() <= run.stream.count && run.stream.count <= QUEUE);
            assert_eq!(run.stream.room(), QUEUE - run.stream.count);
        }
    }
}
