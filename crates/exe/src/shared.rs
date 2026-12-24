//! What several runs of one program can have together.
//!
//! The code and the constants of a program are the same in memory in every run of it, and
//! wherever that has its place: code finds everything from where it runs, and what stands
//! in memory as an address is in parts of its own, which [`crate::relocate`] puts right
//! ([`Segment::relocated`]). So one copy of them is enough, and each run still has a
//! place of its own that says nothing about that of another one.
//!
//! That is for runs of the same file, to the last byte ([`Program::visit_rest`]). A file could
//! have been made that has the code of another program, and something of its own beside it.
//! If it were given that program's pages it could watch it: whoever has a page can find out,
//! by how long it takes to read there, whether somebody else has just used it, and from the
//! code and the letters that a program uses one can learn what is typed.

use core::ops::Range;

use crate::{Program, Segment};

impl Segment {
    /// Whether this part is the same in every run of the program.
    pub fn is_constant(&self) -> bool {
        !self.writable && !self.relocated
    }

    /// Where its bytes are in the file.
    pub fn file_range(&self) -> Range<usize> {
        self.file_offset..self.file_offset + self.file_size
    }
}

impl Program {
    /// The parts that are the same in every run of the program.
    pub fn constants(&self) -> impl Iterator<Item = &Segment> {
        self.segments().iter().filter(|part| part.is_constant())
    }

    /// Hands `visit` all that two files differ in if they do, but for what is in their
    /// [`Self::constants`]: where their parts are, and then every byte of `file` that is in none of
    /// those, in the order of the file. Two files as long as each other for which this is the same,
    /// and whose constants are, are the same file.
    ///
    /// It has to be asked before the program gets its place.
    pub fn visit_rest(&self, file: &[u8], mut visit: impl FnMut(&[u8])) {
        for part in self.segments() {
            let flags = u64::from(part.writable) | u64::from(part.relocated) << 1 | u64::from(part.executable) << 2;
            let numbers = [part.address, part.memory_size, part.file_offset as u64, part.file_size as u64, flags];
            numbers.iter().for_each(|number| visit(&number.to_le_bytes()));
        }
        let mut at = 0;
        while at < file.len() {
            // The next of them that is not over yet. They may lie across each other in the file.
            let next = self.constants().map(Segment::file_range).filter(|part| part.end > at).min_by_key(|part| part.start);
            let part = next.unwrap_or(file.len()..file.len());
            if part.start > at {
                visit(&file[at..part.start]);
            }
            at = part.end;
        }
    }
}
