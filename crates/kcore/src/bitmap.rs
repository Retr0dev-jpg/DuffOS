//! Bitmap bookkeeping for the physical frame allocator.
//!
//! One bit per frame; a set bit means the frame is free. The bitmap does not
//! know anything about addresses: callers convert between frame numbers and
//! physical addresses.

/// Error returned when freeing frames that are not currently allocated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FreeError {
    /// The frame number lies outside the bitmap.
    OutOfRange,
    /// The frame was already free.
    DoubleFree,
}

/// What becomes of ranges of memory, each its start and its end, if only the first `most` bytes of them
/// count: the ranges in the order they come in, up to the one in which that many are reached. One with
/// nothing in it is left out.
pub fn first_of(ranges: impl Iterator<Item = (u64, u64)>, most: u64) -> impl Iterator<Item = (u64, u64)> {
    let mut left = most;
    ranges.filter_map(move |(start, end)| {
        let taken = left.min(end.saturating_sub(start));
        left -= taken;
        (taken > 0).then_some((start, start + taken))
    })
}

/// Frame bitmap over caller-provided storage.
pub struct FrameBitmap<'a> {
    words: &'a mut [u64],
    frames: usize,
    free: usize,
    /// Word index where the next single-frame search starts.
    hint: usize,
}

impl<'a> FrameBitmap<'a> {
    /// Number of `u64` words needed to track `frames` frames.
    pub const fn words_for(frames: usize) -> usize {
        frames.div_ceil(64)
    }

    /// Creates a bitmap in which every frame is marked as used.
    ///
    /// `frames` is clamped to the capacity of `words`.
    pub fn new(words: &'a mut [u64], frames: usize) -> Self {
        let frames = frames.min(words.len().saturating_mul(64));
        words.fill(0);
        Self {
            words,
            frames,
            free: 0,
            hint: 0,
        }
    }

    /// Total number of frames tracked.
    pub fn frame_count(&self) -> usize {
        self.frames
    }

    /// Number of frames currently free.
    pub fn free_count(&self) -> usize {
        self.free
    }

    /// Returns whether `frame` is free. Out-of-range frames are never free.
    pub fn is_free(&self, frame: usize) -> bool {
        frame < self.frames && self.words[frame / 64] & (1 << (frame % 64)) != 0
    }

    fn set_free(&mut self, frame: usize) {
        self.words[frame / 64] |= 1 << (frame % 64);
    }

    fn set_used(&mut self, frame: usize) {
        self.words[frame / 64] &= !(1 << (frame % 64));
    }

    /// Marks `count` frames starting at `start` as free. Frames outside the
    /// bitmap are ignored; frames that are already free stay free.
    pub fn mark_free(&mut self, start: usize, count: usize) {
        let end = start.saturating_add(count).min(self.frames);
        for frame in start..end {
            if !self.is_free(frame) {
                self.set_free(frame);
                self.free += 1;
            }
        }
    }

    /// Marks `count` frames starting at `start` as used. Frames outside the
    /// bitmap are ignored; frames that are already used stay used.
    pub fn mark_used(&mut self, start: usize, count: usize) {
        let end = start.saturating_add(count).min(self.frames);
        for frame in start..end {
            if self.is_free(frame) {
                self.set_used(frame);
                self.free -= 1;
            }
        }
    }

    /// Allocates one frame and returns its number.
    pub fn alloc(&mut self) -> Option<usize> {
        let word_count = self.words.len();
        for step in 0..word_count {
            let index = (self.hint + step) % word_count;
            let word = self.words[index];
            if word != 0 {
                let frame = index * 64 + word.trailing_zeros() as usize;
                if frame >= self.frames {
                    continue;
                }
                self.set_used(frame);
                self.free -= 1;
                self.hint = index;
                return Some(frame);
            }
        }
        None
    }

    /// Allocates a frame with an even number and, if `pair` is set, the one after it
    /// too. Returns the number of the first.
    pub fn alloc_even(&mut self, pair: bool) -> Option<usize> {
        /// The bits of the frames with even numbers.
        const EVEN: u64 = 0x5555_5555_5555_5555;
        let word_count = self.words.len();
        for step in 0..word_count {
            let index = (self.hint + step) % word_count;
            let word = self.words[index];
            // No frame beyond the last one is ever free, so none is found here.
            let first = if pair { word & word >> 1 & EVEN } else { word & EVEN };
            if first != 0 {
                let frame = index * 64 + first.trailing_zeros() as usize;
                self.set_used(frame);
                self.free -= 1;
                if pair {
                    self.set_used(frame + 1);
                    self.free -= 1;
                }
                return Some(frame);
            }
        }
        None
    }

    /// Allocates `count` contiguous frames whose numbers are all below
    /// `limit`, with the first frame a multiple of `align` (in frames).
    /// The lowest suitable run is chosen.
    pub fn alloc_run(&mut self, count: usize, align: usize, limit: usize) -> Option<usize> {
        if count == 0 || count > self.free {
            return None;
        }
        let align = align.max(1);
        let limit = limit.min(self.frames);
        let mut start = 0usize;
        while start.checked_add(count)? <= limit {
            // Find the first used frame inside the candidate run, scanning
            // backwards so the next candidate can skip past it.
            match (start..start + count).rev().find(|&f| !self.is_free(f)) {
                None => {
                    for frame in start..start + count {
                        self.set_used(frame);
                    }
                    self.free -= count;
                    return Some(start);
                }
                Some(used) => {
                    start = (used + 1).checked_next_multiple_of(align)?;
                }
            }
        }
        None
    }

    /// Frees `count` frames starting at `start`.
    ///
    /// Nothing is changed if any frame of the range is out of range or already
    /// free.
    pub fn free(&mut self, start: usize, count: usize) -> Result<(), FreeError> {
        let end = start.checked_add(count).ok_or(FreeError::OutOfRange)?;
        if end > self.frames {
            return Err(FreeError::OutOfRange);
        }
        if (start..end).any(|frame| self.is_free(frame)) {
            return Err(FreeError::DoubleFree);
        }
        for frame in start..end {
            self.set_free(frame);
        }
        self.free += count;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn of_several_ranges_the_first_bytes_are_taken() {
        let ranges = [(100, 107), (200, 203), (250, 290)];
        let first = |most| first_of(ranges.into_iter(), most).collect::<Vec<_>>();
        assert_eq!(first(0), []);
        assert_eq!(first(4), [(100, 104)]);
        assert_eq!(first(7), [(100, 107)]);
        assert_eq!(first(8), [(100, 107), (200, 201)]);
        assert_eq!(first(49), [(100, 107), (200, 203), (250, 289)]);
        // All there is, if that is less.
        assert_eq!(first(51), ranges);
        assert_eq!(first(u64::MAX), ranges);
        // One that is empty does not hide those behind it.
        assert!(first_of([(5, 5), (7, 9)].into_iter(), 2).eq([(7, 9)]));
    }

    #[test]
    fn starts_fully_used() {
        let mut words = [u64::MAX; 4];
        let mut bitmap = FrameBitmap::new(&mut words, 200);
        assert_eq!(bitmap.frame_count(), 200);
        assert_eq!(bitmap.free_count(), 0);
        assert_eq!(bitmap.alloc(), None);
        assert_eq!(bitmap.alloc_run(1, 1, usize::MAX), None);
    }

    #[test]
    fn frame_count_is_clamped_to_storage() {
        let mut words = [0u64; 2];
        let bitmap = FrameBitmap::new(&mut words, 1000);
        assert_eq!(bitmap.frame_count(), 128);
    }

    #[test]
    fn even_frames_come_alone_or_with_their_neighbour() {
        let mut words = [0u64; 4];
        let mut bitmap = FrameBitmap::new(&mut words, 201);
        // 5 to 8, 63 to 65, 127, and the last one there is, whose neighbour is none.
        bitmap.mark_free(5, 4);
        bitmap.mark_free(63, 3);
        bitmap.mark_free(127, 1);
        bitmap.mark_free(200, 5);
        assert_eq!(bitmap.free_count(), 9);

        // 5 and 6 are neighbours, and so are 63 and 64, but the first is odd.
        assert_eq!(bitmap.alloc_even(true), Some(6));
        assert_eq!(bitmap.alloc_even(true), Some(64));
        assert_eq!(bitmap.alloc_even(true), None);
        assert_eq!(bitmap.free_count(), 5);
        assert_eq!([bitmap.is_free(6), bitmap.is_free(7), bitmap.is_free(64), bitmap.is_free(65)], [false; 4]);

        assert_eq!(bitmap.alloc_even(false), Some(8));
        assert_eq!(bitmap.alloc_even(false), Some(200));
        assert_eq!(bitmap.alloc_even(false), None);
        assert_eq!(bitmap.free_count(), 3);

        // What is left are the odd ones, and a pair that came back is found again.
        bitmap.free(6, 2).unwrap();
        assert_eq!(bitmap.alloc_even(true), Some(6));
        assert_eq!((0..3).map(|_| bitmap.alloc().unwrap() % 2).sum::<usize>(), 3);
        assert_eq!(bitmap.free_count(), 0);
    }

    #[test]
    fn single_frame_allocation_and_free() {
        let mut words = [0u64; 4];
        let mut bitmap = FrameBitmap::new(&mut words, 256);
        bitmap.mark_free(10, 5);
        bitmap.mark_free(100, 3);
        assert_eq!(bitmap.free_count(), 8);

        let mut got = Vec::new();
        while let Some(frame) = bitmap.alloc() {
            got.push(frame);
        }
        got.sort_unstable();
        assert_eq!(got, [10, 11, 12, 13, 14, 100, 101, 102]);
        assert_eq!(bitmap.free_count(), 0);

        assert_eq!(bitmap.free(12, 1), Ok(()));
        assert_eq!(bitmap.free(12, 1), Err(FreeError::DoubleFree));
        assert_eq!(bitmap.free(255, 2), Err(FreeError::OutOfRange));
        assert_eq!(bitmap.free(usize::MAX, 2), Err(FreeError::OutOfRange));
        assert_eq!(bitmap.alloc(), Some(12));
    }

    #[test]
    fn frames_beyond_the_count_are_never_handed_out() {
        let mut words = [0u64; 1];
        let mut bitmap = FrameBitmap::new(&mut words, 10);
        bitmap.mark_free(0, 64);
        assert_eq!(bitmap.free_count(), 10);
        let mut seen = 0;
        while let Some(frame) = bitmap.alloc() {
            assert!(frame < 10);
            seen += 1;
        }
        assert_eq!(seen, 10);
    }

    #[test]
    fn contiguous_runs_respect_alignment_and_limit() {
        let mut words = [0u64; 8];
        let mut bitmap = FrameBitmap::new(&mut words, 512);
        bitmap.mark_free(3, 4); // too short for a run of 8
        bitmap.mark_free(20, 40); // 20..60
        bitmap.mark_free(300, 100); // 300..400

        assert_eq!(bitmap.alloc_run(8, 16, usize::MAX), Some(32));
        assert_eq!(bitmap.alloc_run(8, 1, usize::MAX), Some(20));
        // 28..32 and 40..60 remain in the low region.
        assert_eq!(bitmap.alloc_run(30, 1, 100), None);
        assert_eq!(bitmap.alloc_run(30, 1, usize::MAX), Some(300));
        assert_eq!(bitmap.alloc_run(0, 1, usize::MAX), None);
        assert_eq!(bitmap.alloc_run(10_000, 1, usize::MAX), None);

        assert_eq!(bitmap.free(32, 8), Ok(()));
        assert_eq!(bitmap.alloc_run(8, 16, usize::MAX), Some(32));
    }

    #[test]
    fn free_count_matches_a_model() {
        let mut words = [0u64; 16];
        let mut bitmap = FrameBitmap::new(&mut words, 1000);
        let mut model = vec![false; 1000];
        let mut seed = 0x1234_5678_9abc_def0u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        bitmap.mark_free(0, 1000);
        model.fill(true);
        for _ in 0..20_000 {
            match next() % 4 {
                0 => {
                    if let Some(frame) = bitmap.alloc() {
                        assert!(model[frame]);
                        model[frame] = false;
                    }
                }
                1 => {
                    let count = (next() % 9 + 1) as usize;
                    if let Some(start) = bitmap.alloc_run(count, 1, usize::MAX) {
                        for free in &mut model[start..start + count] {
                            assert!(*free);
                            *free = false;
                        }
                    }
                }
                _ => {
                    let frame = (next() % 1000) as usize;
                    let result = bitmap.free(frame, 1);
                    if model[frame] {
                        assert_eq!(result, Err(FreeError::DoubleFree));
                    } else {
                        assert_eq!(result, Ok(()));
                        model[frame] = true;
                    }
                }
            }
            assert_eq!(bitmap.free_count(), model.iter().filter(|&&f| f).count());
        }
    }
}
