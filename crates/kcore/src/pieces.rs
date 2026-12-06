//! Something that is stored in pieces of equal size: which pieces a range of
//! its bytes lies in.
//!
//! The RAM disk of a live medium is kept this way, because the firmware may
//! have no single block of free memory that is large enough for all of it.

/// A part of a range of bytes that lies within one piece.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    /// Number of the piece, counted from zero.
    pub piece: usize,
    /// Where the part starts within the piece.
    pub offset: usize,
    /// Length of the part in bytes; never zero.
    pub len: usize,
}

/// The parts of a range of bytes, in the order of the bytes.
#[derive(Clone, Debug)]
pub struct Parts {
    position: u64,
    left: usize,
    piece_bytes: usize,
}

/// Splits the `len` bytes that start at byte `position` into the parts that
/// lie within one piece each, where every piece is `piece_bytes` long.
///
/// `piece_bytes` must not be zero.
pub fn parts(position: u64, len: usize, piece_bytes: usize) -> Parts {
    assert!(piece_bytes != 0, "pieces of no size");
    Parts {
        position,
        left: len,
        piece_bytes,
    }
}

impl Iterator for Parts {
    type Item = Part;

    fn next(&mut self) -> Option<Part> {
        if self.left == 0 {
            return None;
        }
        let piece_bytes = self.piece_bytes as u64;
        let offset = (self.position % piece_bytes) as usize;
        let part = Part {
            piece: usize::try_from(self.position / piece_bytes).ok()?,
            offset,
            len: self.left.min(self.piece_bytes - offset),
        };
        self.position += part.len as u64;
        self.left -= part.len;
        Some(part)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(position: u64, len: usize, piece_bytes: usize) -> Vec<(usize, usize, usize)> {
        parts(position, len, piece_bytes).map(|part| (part.piece, part.offset, part.len)).collect()
    }

    #[test]
    fn a_range_inside_one_piece_is_one_part() {
        assert_eq!(all(0, 512, 4096), [(0, 0, 512)]);
        assert_eq!(all(4096 + 512, 1024, 4096), [(1, 512, 1024)]);
        assert_eq!(all(3 * 4096, 4096, 4096), [(3, 0, 4096)]);
    }

    #[test]
    fn a_range_that_ends_at_a_border_stays_in_its_piece() {
        assert_eq!(all(4096 - 512, 512, 4096), [(0, 4096 - 512, 512)]);
    }

    #[test]
    fn a_range_across_borders_is_split_at_each_of_them() {
        assert_eq!(all(4096 - 512, 1024, 4096), [(0, 4096 - 512, 512), (1, 0, 512)]);
        assert_eq!(
            all(4096 + 100, 3 * 4096, 4096),
            [(1, 100, 4096 - 100), (2, 0, 4096), (3, 0, 4096), (4, 0, 100)]
        );
    }

    #[test]
    fn an_empty_range_has_no_parts() {
        assert_eq!(all(0, 0, 4096), []);
        assert_eq!(all(4096, 0, 4096), []);
    }

    #[test]
    fn the_parts_cover_the_range_exactly_and_in_order() {
        for piece_bytes in [1, 2, 3, 512, 1000] {
            for position in 0..40u64 {
                for len in 0..40usize {
                    let position = position * 97;
                    let len = len * 61;
                    let mut next = position;
                    for part in parts(position, len, piece_bytes) {
                        assert!(part.len > 0);
                        assert!(part.offset + part.len <= piece_bytes);
                        assert_eq!(part.piece as u64 * piece_bytes as u64 + part.offset as u64, next);
                        next += part.len as u64;
                    }
                    assert_eq!(next, position + len as u64);
                }
            }
        }
    }

    #[test]
    fn positions_beyond_four_gibibytes_work() {
        let position = 5 * 1024 * 1024 * 1024 + 7;
        assert_eq!(all(position, 10, 1024 * 1024), [(5 * 1024, 7, 10)]);
    }
}
