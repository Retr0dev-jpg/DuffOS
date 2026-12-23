//! Fixed-size ring buffer of text lines, used as the kernel log buffer.
//!
//! Lines are stored back to back, each terminated by `\n`. When the buffer is
//! full the oldest whole lines are evicted, so the buffer always holds a
//! sequence of complete lines.
//!
//! Every line has a number, counted from the first one there ever was. Whoever
//! reads the lines one after the other keeps the [`Place`] it has come to, and
//! need not hold on to the buffer in between: what is evicted in the meantime
//! is noticed, and passed over.

/// A place between two lines of a [`LogRing`]: before the line that has the
/// number, whether that one is there already or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// The number of the line.
    line: u64,
    /// The number of its first byte, counted from the first one there ever
    /// was, like the lines.
    byte: u64,
}

impl Place {
    /// Before the first line there ever is.
    pub const START: Self = Self { line: 0, byte: 0 };

    /// The number of the line that comes next here.
    pub fn line(self) -> u64 {
        self.line
    }
}

/// A line that [`LogRing::read`] has found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    /// Bytes of the line that were copied.
    pub length: usize,
    /// Lines between the place that was asked about and this one, which are
    /// gone because newer ones needed the room.
    pub missed: u64,
    /// The place after the line.
    pub next: Place,
}

/// A ring buffer holding the most recent log lines in `N` bytes.
pub struct LogRing<const N: usize> {
    buf: [u8; N],
    /// Index of the oldest stored byte.
    head: usize,
    /// Number of stored bytes.
    len: usize,
    /// Number of complete lines currently stored.
    lines: usize,
    /// Number of lines evicted since creation.
    dropped: u64,
    /// Number of bytes evicted since creation. The index of the oldest stored
    /// byte is what is left over when it is divided by `N`.
    dropped_bytes: u64,
}

impl<const N: usize> Default for LogRing<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> LogRing<N> {
    /// Longest line that is stored without truncation.
    pub const MAX_LINE: usize = (N / 4).saturating_sub(1);

    /// Creates an empty ring.
    pub const fn new() -> Self {
        Self {
            buf: [0; N],
            head: 0,
            len: 0,
            lines: 0,
            dropped: 0,
            dropped_bytes: 0,
        }
    }

    /// Number of complete lines currently stored.
    pub fn line_count(&self) -> usize {
        self.lines
    }

    /// Number of lines that were evicted to make room for newer ones.
    pub fn dropped_lines(&self) -> u64 {
        self.dropped
    }

    /// Number of bytes currently stored (including line terminators).
    pub fn len_bytes(&self) -> usize {
        self.len
    }

    fn byte_at(&self, offset: usize) -> u8 {
        self.buf[(self.head + offset) % N]
    }

    /// Removes the oldest line. Returns `false` if the ring is empty.
    fn evict_line(&mut self) -> bool {
        if self.len == 0 {
            return false;
        }
        let mut consumed = 0;
        while consumed < self.len {
            let byte = self.byte_at(consumed);
            consumed += 1;
            if byte == b'\n' {
                break;
            }
        }
        self.head = (self.head + consumed) % N;
        self.len -= consumed;
        self.lines = self.lines.saturating_sub(1);
        self.dropped += 1;
        self.dropped_bytes += consumed as u64;
        true
    }

    /// Appends one line. The line must not include the terminator; embedded
    /// newlines are stored as spaces and over-long lines are truncated to
    /// [`Self::MAX_LINE`] bytes.
    pub fn push_line(&mut self, line: &[u8]) {
        if N < 8 {
            return;
        }
        let line = &line[..line.len().min(Self::MAX_LINE)];
        let needed = line.len() + 1;
        while N - self.len < needed {
            if !self.evict_line() {
                break;
            }
        }
        let mut tail = (self.head + self.len) % N;
        for &byte in line {
            self.buf[tail] = if byte == b'\n' { b' ' } else { byte };
            tail = (tail + 1) % N;
        }
        self.buf[tail] = b'\n';
        self.len += needed;
        self.lines += 1;
    }

    /// The place before the oldest line that is stored.
    pub fn start(&self) -> Place {
        Place {
            line: self.dropped,
            byte: self.dropped_bytes,
        }
    }

    /// The place after the newest line.
    pub fn end(&self) -> Place {
        Place {
            line: self.dropped + self.lines as u64,
            byte: self.dropped_bytes + self.len as u64,
        }
    }

    /// Copies the first line after `at` that is still stored into `scratch`,
    /// without the terminator, and as much of it as fits. `None` if there is no
    /// line after `at` yet.
    pub fn read(&self, at: Place, scratch: &mut [u8]) -> Option<Line> {
        // Evicted lines are the only ones that can be missing here.
        let from = if at.byte < self.dropped_bytes { self.start() } else { at };
        let start = usize::try_from(from.byte - self.dropped_bytes).ok()?;
        if start >= self.len {
            return None;
        }
        let mut length = 0;
        let mut offset = start;
        while offset < self.len {
            let byte = self.byte_at(offset);
            offset += 1;
            if byte == b'\n' {
                break;
            }
            if length < scratch.len() {
                scratch[length] = byte;
                length += 1;
            }
        }
        Some(Line {
            length,
            missed: from.line - at.line,
            next: Place {
                line: from.line + 1,
                byte: from.byte + (offset - start) as u64,
            },
        })
    }

    /// The place `lines` lines before `from`, or that before the oldest line if
    /// there are not so many.
    pub fn back(&self, from: Place, lines: usize) -> Place {
        if from.byte <= self.dropped_bytes {
            return self.start();
        }
        let mut offset = usize::try_from(from.byte - self.dropped_bytes).unwrap_or(usize::MAX).min(self.len);
        let mut passed = 0;
        // A line begins after the terminator of the one before it, and the
        // byte before a place is such a terminator.
        while offset > 0 && passed < lines {
            offset -= 1;
            while offset > 0 && self.byte_at(offset - 1) != b'\n' {
                offset -= 1;
            }
            passed += 1;
        }
        Place {
            line: from.line - passed as u64,
            byte: self.dropped_bytes + offset as u64,
        }
    }

    /// The place of the first line from which on all lines together have no more
    /// than `bytes` bytes, each with its terminator.
    pub fn last_bytes(&self, bytes: usize) -> Place {
        let mut at = self.start();
        while self.end().byte - at.byte > bytes as u64 {
            let Some(line) = self.read(at, &mut []) else {
                break;
            };
            at = line.next;
        }
        at
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lines from `at` on.
    fn from<const N: usize>(ring: &LogRing<N>, mut at: Place) -> Vec<String> {
        let mut out = Vec::new();
        let mut scratch = [0u8; 256];
        while let Some(line) = ring.read(at, &mut scratch) {
            out.push(String::from_utf8(scratch[..line.length].to_vec()).unwrap());
            at = line.next;
        }
        assert_eq!(at, ring.end());
        out
    }

    /// All lines but the first `skip`.
    fn collect<const N: usize>(ring: &LogRing<N>, skip: usize) -> Vec<String> {
        from(ring, ring.start()).split_off(skip.min(ring.line_count()))
    }

    #[test]
    fn stores_lines_in_order() {
        let mut ring = LogRing::<256>::new();
        ring.push_line(b"first");
        ring.push_line(b"second");
        ring.push_line(b"");
        ring.push_line(b"fourth");
        assert_eq!(ring.line_count(), 4);
        assert_eq!(collect(&ring, 0), ["first", "second", "", "fourth"]);
        assert_eq!(collect(&ring, 2), ["", "fourth"]);
        assert_eq!(collect(&ring, 9), Vec::<String>::new());
        assert_eq!(ring.dropped_lines(), 0);
    }

    #[test]
    fn evicts_oldest_whole_lines_when_full() {
        let mut ring = LogRing::<64>::new();
        for i in 0..100 {
            ring.push_line(format!("line number {i}").as_bytes());
        }
        let lines = collect(&ring, 0);
        assert!(!lines.is_empty());
        assert_eq!(lines.len(), ring.line_count());
        // The stored lines are the most recent ones, complete and in order.
        let first: usize = lines[0].rsplit(' ').next().unwrap().parse().unwrap();
        for (offset, line) in lines.iter().enumerate() {
            assert_eq!(line, &format!("line number {}", first + offset));
        }
        assert_eq!(first + lines.len(), 100);
        assert_eq!(ring.dropped_lines(), first as u64);
        assert!(ring.len_bytes() <= 64);
    }

    #[test]
    fn truncates_long_lines_and_replaces_newlines() {
        let mut ring = LogRing::<64>::new();
        ring.push_line(&[b'x'; 500]);
        let lines = collect(&ring, 0);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].len(), LogRing::<64>::MAX_LINE);

        ring.push_line(b"a\nb");
        assert_eq!(collect(&ring, 1), ["a b"]);
    }

    #[test]
    fn wraps_around_many_times() {
        let mut ring = LogRing::<128>::new();
        let mut expected = std::collections::VecDeque::new();
        for i in 0..5000u32 {
            let text = "y".repeat((i % 23) as usize) + &i.to_string();
            ring.push_line(text.as_bytes());
            expected.push_back(text);
            while expected.len() > ring.line_count() {
                expected.pop_front();
            }
            assert_eq!(collect(&ring, 0), Vec::from(expected.clone()));
        }
    }

    #[test]
    fn scratch_smaller_than_line_truncates_only_the_copy() {
        let mut ring = LogRing::<256>::new();
        ring.push_line(b"0123456789");
        ring.push_line(b"abc");
        let mut scratch = [0u8; 4];
        let first = ring.read(Place::START, &mut scratch).unwrap();
        assert_eq!(&scratch[..first.length], b"0123");
        let second = ring.read(first.next, &mut scratch).unwrap();
        assert_eq!(&scratch[..second.length], b"abc");
        assert_eq!(ring.read(second.next, &mut scratch), None);
    }

    #[test]
    fn lines_are_numbered_from_the_first_one_there_ever_was() {
        let mut ring = LogRing::<64>::new();
        assert_eq!((ring.start(), ring.end()), (Place::START, Place::START));
        for number in 0..1000u64 {
            assert_eq!(ring.end().line(), number);
            ring.push_line(number.to_string().as_bytes());
        }
        let mut scratch = [0u8; 16];
        let mut at = ring.start();
        assert_eq!(at.line(), ring.dropped_lines());
        while let Some(line) = ring.read(at, &mut scratch) {
            assert_eq!(&scratch[..line.length], at.line().to_string().as_bytes());
            assert_eq!((line.missed, line.next.line()), (0, at.line() + 1));
            at = line.next;
        }
        assert_eq!(at.line(), 1000);
    }

    #[test]
    fn a_reader_goes_on_where_it_was_when_more_lines_have_come() {
        let mut ring = LogRing::<64>::new();
        let mut scratch = [0u8; 16];
        let mut at = Place::START;
        for number in 0..500u32 {
            assert_eq!(ring.read(at, &mut scratch), None);
            // Lines of every length, so that they lie across the end of the
            // buffer in every way.
            let text = format!("{}{number}", "z".repeat(number as usize % 11));
            ring.push_line(text.as_bytes());
            let line = ring.read(at, &mut scratch).unwrap();
            assert_eq!(&scratch[..line.length], text.as_bytes());
            assert_eq!(line.missed, 0);
            at = line.next;
        }
    }

    #[test]
    fn a_reader_that_was_overtaken_is_told_how_much_it_has_missed() {
        let mut ring = LogRing::<64>::new();
        ring.push_line(b"line 0");
        let mut scratch = [0u8; 16];
        let at = ring.read(Place::START, &mut scratch).unwrap().next;
        for number in 1..100 {
            ring.push_line(format!("line {number}").as_bytes());
        }
        let line = ring.read(at, &mut scratch).unwrap();
        // It had read line 0, and the ones up to the oldest are gone.
        let oldest = ring.dropped_lines();
        assert!(oldest > 1);
        assert_eq!(&scratch[..line.length], format!("line {oldest}").as_bytes());
        assert_eq!((line.missed, line.next.line()), (oldest - 1, oldest + 1));
        // Nothing is missing if all that is gone had been read.
        let line = ring.read(ring.start(), &mut scratch).unwrap();
        assert_eq!(line.missed, 0);
    }

    #[test]
    fn the_last_lines_are_found_from_the_end() {
        let mut ring = LogRing::<64>::new();
        assert_eq!(ring.back(ring.end(), 3), Place::START);
        for number in 0..100 {
            // Every fourth one is empty.
            ring.push_line(if number % 4 == 0 { String::new() } else { number.to_string() }.as_bytes());
            let all = collect(&ring, 0);
            for lines in 0..=all.len() + 1 {
                let at = ring.back(ring.end(), lines);
                let expected = &all[all.len().saturating_sub(lines)..];
                assert_eq!(from(&ring, at), expected, "the last {lines} of {number}");
                assert_eq!(at.line(), ring.end().line() - expected.len() as u64);
            }
        }
        // From a place in the middle, and from one whose line is gone.
        let middle = ring.back(ring.end(), 2);
        assert_eq!(ring.back(middle, 1), ring.back(ring.end(), 3));
        assert_eq!(ring.back(Place::START, 5), ring.start());
    }

    #[test]
    fn as_many_of_the_last_lines_are_found_as_there_is_room_for() {
        let mut ring = LogRing::<64>::new();
        assert_eq!(ring.last_bytes(0), Place::START);
        for number in 0..100u32 {
            ring.push_line("z".repeat(number as usize % 9).as_bytes());
            let all = collect(&ring, 0);
            for bytes in 0..=ring.len_bytes() + 1 {
                let found = from(&ring, ring.last_bytes(bytes));
                assert!(all.ends_with(&found));
                let size = |lines: &[String]| lines.iter().map(|line| line.len() + 1).sum::<usize>();
                assert!(size(&found) <= bytes, "{bytes} bytes");
                // One more would be too many.
                assert!(found == all || size(&all[all.len() - found.len() - 1..]) > bytes, "{bytes} bytes");
            }
        }
    }
}
