//! What a person reads about disks: what is on one, and what was on it.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_fs::probe::Content;
use duffos_lang::{Plain, Said, Say, Speaker, locale, said, say};

use crate::device::Run;
use crate::look::{DiskView, Division, Kind, Part, System};

/// A number of bytes, the way the language in use writes sizes.
pub struct Size(pub u64);

impl Say for Size {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        Plain(locale().size(self.0)).say(to)
    }
}

impl Size {
    pub fn of(run: Run) -> Self {
        Self(run.bytes())
    }
}

/// What a partition is called that nobody has given a name.
pub const UNNAMED: &str = "Basic data partition";

/// What is on a partition or a disk. The names of file systems are the same in
/// every language.
pub struct ContentName(pub Content);

impl Say for ContentName {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self.0 {
            Content::Unknown => say!(to, "something that DuffOS does not know"),
            Content::Empty => say!(to, "empty"),
            Content::Encrypted => say!(to, "encrypted by DuffOS"),
            name => Plain(name).say(to),
        }
    }
}

impl Say for System {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            System::Windows => Plain("Windows").say(to),
            System::Linux => Plain("Linux").say(to),
            System::DuffOs(None) => Plain("DuffOS").say(to),
            System::DuffOs(Some(version)) => {
                Plain("DuffOS ").say(to)?;
                Plain(version).say(to)
            }
        }
    }
}

/// One after the other, as a language does it with things of a kind. `None` if
/// there are none.
pub(crate) fn joined(items: Vec<Said>) -> Option<Said> {
    items.into_iter().reduce(|first, next| said!("{first}, {next}", first = first, next = next))
}

/// What something on a disk is, and its size.
fn with_size(what: &impl Say, run: Run) -> Said {
    said!("{what} ({size})", what = what, size = Size::of(run))
}

/// "2 more partitions", behind something else.
fn more(count: usize) -> Said {
    if count == 1 { said!("1 more partition") } else { said!("{count} more partitions", count = Plain(count)) }
}

impl DiskView {
    /// What is on the disk, for the list a person chooses from: "Windows, 2
    /// more partitions", "empty".
    pub fn in_words(&self) -> Said {
        match self.division {
            Division::Undivided(content @ (Content::Empty | Content::Unknown)) => return Said::of(&ContentName(content)),
            Division::Undivided(content) => return said!("one volume ({name})", name = ContentName(content)),
            Division::Damaged => return said!("a damaged partition table"),
            Division::Gpt | Division::Mbr => {}
        }
        let mut words: Vec<Said> = self.systems().iter().map(|system| Said::of(system)).collect();
        let rest = self.parts.len().saturating_sub(words.len());
        if words.is_empty() {
            return match rest {
                0 => said!("no partitions"),
                1 => said!("1 partition"),
                count => said!("{count} partitions", count = Plain(count)),
            };
        }
        if rest > 0 {
            words.push(more(rest));
        }
        joined(words).unwrap_or_else(|| said!("no partitions"))
    }

    /// What is gone when the disk is erased: the largest partitions, and how
    /// many more there are. `None` if there is nothing on it.
    pub fn losses(&self) -> Option<Said> {
        self.losses_by_name(&|_| None)
    }

    /// The same for somebody who knows more of the volumes than what the partition table says:
    /// `name_of` has the name of the one on the partition with this number, or with 0 of the
    /// one that the disk is as a whole.
    pub fn losses_by_name(&self, name_of: &dyn Fn(u32) -> Option<String>) -> Option<Said> {
        /// More than these say nothing to anybody.
        const NAMED: usize = 3;
        match self.division {
            Division::Undivided(Content::Empty) => return None,
            Division::Undivided(content @ Content::Unknown) => return Some(Said::of(&ContentName(content))),
            Division::Undivided(content) => {
                let whole = Run { first: 0, sectors: self.sectors };
                return Some(match name_of(0) {
                    Some(name) => with_size(&Plain(name), whole),
                    None => said!("one volume ({name})", name = ContentName(content)),
                });
            }
            // Nobody can say what they are, and all of it may still be there.
            Division::Damaged if self.parts.is_empty() => return Some(said!("partitions whose table is damaged")),
            _ => {}
        }
        let mut parts: Vec<&Part> = self.parts.iter().collect();
        parts.sort_by_key(|part| core::cmp::Reverse(part.run.sectors));
        let in_words = |part: &&Part| {
            name_of(part.number).map_or_else(|| part.in_words(), |name| with_size(&Plain(name), part.run))
        };
        let mut words: Vec<Said> = parts.iter().take(NAMED).map(in_words).collect();
        if parts.len() > NAMED {
            words.push(more(parts.len() - NAMED));
        }
        joined(words)
    }
}

impl Part {
    /// What a person knows the partition by, and its size.
    pub fn in_words(&self) -> Said {
        with_size(&self.name_in_words(), self.run)
    }

    /// The same without the size.
    pub fn name_in_words(&self) -> Said {
        match (&self.kind, self.content) {
            (Kind::Efi(_), _) => said!("EFI partition"),
            (Kind::DuffOs(view), _) => Said::of(&System::DuffOs(view.version.clone())),
            (Kind::DuffOsSwap, _) => said!("room for memory"),
            // Before what is in it: the mark of an older volume can still be there.
            (Kind::LinuxPool, _) => said!("part of a RAID or LVM of Linux"),
            (Kind::Windows | Kind::WindowsReserved | Kind::Spread, _) | (_, Content::Ntfs) => said!("volume of Windows"),
            (Kind::Linux, _) => said!("volume of Linux"),
            (Kind::Other, _) if let Some(name) = self.own_name() => Said::of(&Plain(name)),
            (Kind::Other, Content::Empty) => said!("empty partition"),
            (Kind::Other, content) => Said::of(&ContentName(content)),
        }
    }

    /// The name in the partition table, if it is one that somebody has thought of.
    pub fn own_name(&self) -> Option<&str> {
        // Every tool gives its partitions this name, whatever is in them.
        Some(self.name.trim()).filter(|name| !name.is_empty() && *name != UNNAMED)
    }
}
