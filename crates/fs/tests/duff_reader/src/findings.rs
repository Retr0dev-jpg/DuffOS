//! What is said about a volume that is not as the document has it.

use std::fmt;

/// Where on a volume something is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Place {
    /// The journal as a whole.
    Journal,
    Block(u32),
    /// The first and the last of several blocks.
    Blocks(u32, u32),
    Node(u32),
}

impl Place {
    /// `count` blocks from the block `first` on.
    pub fn blocks(first: u32, count: u32) -> Self {
        if count == 1 { Self::Block(first) } else { Self::Blocks(first, first + (count - 1)) }
    }
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Journal => write!(f, "journal"),
            Self::Block(block) => write!(f, "block {block}"),
            Self::Blocks(first, last) => write!(f, "blocks {first} to {last}"),
            Self::Node(node) => write!(f, "node {node}"),
        }
    }
}

/// One thing that is wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub place: Place,
    pub what: String,
    /// Where the document says how it should be. `8, 4` is the fourth point of
    /// section 8, which has everything that a check looks at.
    pub section: &'static str,
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {} [{}]", self.place, self.what, self.section)
    }
}

/// How many findings are kept word for word. A volume whose folders are gone
/// has something wrong with each of its files, and nobody reads that far.
const KEPT: usize = 1000;

/// A list of what is wrong.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Findings {
    pub list: Vec<Finding>,
    /// How many more there were than the list has.
    pub more: u64,
}

impl Findings {
    fn add(&mut self, section: &'static str, place: Place, what: impl Into<String>) {
        if self.list.len() < KEPT {
            self.list.push(Finding { place, what: what.into(), section });
        } else {
            self.more += 1;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
}

/// The two lists a volume gets.
#[derive(Default)]
pub struct Notes {
    pub faults: Findings,
    pub remarks: Findings,
}

impl Notes {
    /// Something that is never so, whatever happened to the computer.
    pub fn fault(&mut self, section: &'static str, place: Place, what: impl Into<String>) {
        self.faults.add(section, place, what);
    }

    /// Something a writer should have written in another way, but that no
    /// reader looks at.
    pub fn remark(&mut self, section: &'static str, place: Place, what: impl Into<String>) {
        self.remarks.add(section, place, what);
    }

    /// Remarks on bytes that are not zero, but mean nothing and should be.
    pub fn zeros(&mut self, place: Place, what: &str, bytes: &[u8]) {
        if bytes.iter().any(|byte| *byte != 0) {
            self.remark("2", place, format!("{what}, is not zero"));
        }
    }
}

impl fmt::Display for Findings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for finding in &self.list {
            writeln!(f, "{finding}")?;
        }
        if self.more > 0 {
            writeln!(f, "and {} more", self.more)?;
        }
        Ok(())
    }
}
