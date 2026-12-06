//! Fixed-size ring buffer of text lines, used as the kernel log buffer.
//!
//! Lines are stored back to back, each terminated by `\n`. When the buffer is
//! full the oldest whole lines are evicted, so the buffer always holds a
//! sequence of complete lines.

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

    /// Calls `f` for every stored line, oldest first, skipping the first
    /// `skip` lines. Each line is copied into `scratch` (and truncated to its
    /// length if necessary) so that `f` always receives one contiguous slice
    /// without the terminator.
    pub fn for_each_line(&self, skip: usize, scratch: &mut [u8], mut f: impl FnMut(&[u8])) {
        let mut offset = 0;
        let mut index = 0;
        while offset < self.len {
            let mut used = 0;
            while offset < self.len {
                let byte = self.byte_at(offset);
                offset += 1;
                if byte == b'\n' {
                    break;
                }
                if used < scratch.len() {
                    scratch[used] = byte;
                    used += 1;
                }
            }
            if index >= skip {
                f(&scratch[..used]);
            }
            index += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect<const N: usize>(ring: &LogRing<N>, skip: usize) -> Vec<String> {
        let mut out = Vec::new();
        let mut scratch = [0u8; 256];
        ring.for_each_line(skip, &mut scratch, |line| {
            out.push(String::from_utf8(line.to_vec()).unwrap());
        });
        out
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
        let mut seen = Vec::new();
        ring.for_each_line(0, &mut scratch, |line| seen.push(line.to_vec()));
        assert_eq!(seen, [b"0123".to_vec(), b"abc".to_vec()]);
    }
}
