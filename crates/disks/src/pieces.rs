//! What a window shows of a disk: its pieces, one after the other, with what there is to
//! know about each.
//!
//! There are two who know something. Whoever may read the disk has looked at it
//! ([`duffos_setup::look`]) and knows the table and whose each partition is. And the system
//! knows the volumes, what they are called and how full they are, and tells everybody. So
//! somebody who is no administrator sees the same pieces, but for what only the table says.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_fs::probe::Content;
use duffos_lang::{Plain, Said, Say, Speaker, said, say};
use duffos_setup::{ContentName, DiskView, Division, Kind, Owner, Part, Run, Stripe, with_gaps};

/// A volume, or a partition that could be one, as the system tells everybody of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    /// The partition; 0 if the disk has no table and is one volume.
    pub partition: u32,
    pub run: Run,
    pub content: Content,
    /// What it is called where people see its files.
    pub name: String,
    /// It is for the start of the computer, or another system has it for itself.
    pub is_system: bool,
    /// How much of it is free, if it is open.
    pub free_bytes: Option<u64>,
    /// How it is doing, if there is something to say.
    pub state: Option<Said>,
}

/// What a piece is called.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Name {
    /// Somebody has given it this name.
    Own(String),
    /// It has none that says anything, and this is what it is.
    Words(Said),
}

impl Say for Name {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Name::Own(name) => Plain(name).say(to),
            Name::Words(words) => words.say(to),
        }
    }
}

/// A piece of a disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    /// The number of the partition; 0 for a disk that is one volume, `None` for free room.
    pub number: Option<u32>,
    pub run: Run,
    pub owner: Owner,
    pub name: Name,
    /// `None` for free room.
    pub format: Option<Said>,
    pub free_bytes: Option<u64>,
    pub state: Option<Said>,
}

/// The pieces of a disk of `sectors` sectors in the order they lie there: as `view` has
/// them, or without one as far as they are known to everybody.
pub fn pieces(sectors: u64, view: Option<&DiskView>, known: &[Known]) -> Vec<Piece> {
    let stripes = match view {
        Some(view) => view.stripes(),
        // A disk without a table and without anything on it is all free room.
        None => {
            let nothing = |known: &&Known| known.partition != 0 || known.content != Content::Empty;
            with_gaps(known.iter().filter(nothing).map(stripe_of).collect(), sectors)
        }
    };
    stripes.into_iter().map(|stripe| piece(stripe, view, known)).collect()
}

/// What a picture has of a partition of which only that is known.
fn stripe_of(known: &Known) -> Stripe {
    let owner = match known.content {
        Content::Fat32 | Content::Fat16 if known.is_system => Owner::Efi,
        Content::Ntfs | Content::BitLocker => Owner::Windows,
        Content::Ext | Content::Luks | Content::Swap => Owner::Linux,
        _ => Owner::Other,
    };
    let name = match owner {
        Owner::Efi => said!("EFI partition"),
        Owner::Windows => said!("volume of Windows"),
        Owner::Linux => said!("volume of Linux"),
        _ if known.content == Content::Empty => said!("empty partition"),
        _ => Said::of(&ContentName(known.content)),
    };
    Stripe { number: Some(known.partition), run: known.run, name, owner, is_new: false }
}

fn piece(stripe: Stripe, view: Option<&DiskView>, known: &[Known]) -> Piece {
    let Stripe { number, run, name, owner, .. } = stripe;
    let part = number.and_then(|number| view?.part(number));
    let known = number.and_then(|number| known.iter().find(|known| known.partition == number));
    let content = match (part, view.map(|view| view.division)) {
        (Some(part), _) => part.content,
        (None, Some(Division::Undivided(content))) => content,
        _ => known.map_or(Content::Unknown, |known| known.content),
    };
    // That one has a password is said by its state.
    let format = if content == Content::Encrypted { Content::Duff } else { content };
    Piece {
        number,
        run,
        owner,
        name: name_of(part, known).map_or(Name::Words(name), Name::Own),
        format: number.map(|_| format.format_in_words()),
        free_bytes: known.and_then(|known| known.free_bytes),
        state: known.and_then(|known| known.state.clone()),
    }
}

/// The name somebody has given to a partition or to the volume on it.
fn name_of(part: Option<&Part>, known: Option<&Known>) -> Option<String> {
    // What people have files on is called as it is where they see them.
    let volume = known.filter(|known| {
        !known.is_system && matches!(known.content, Content::Fat32 | Content::Duff | Content::Encrypted)
    });
    if let Some(volume) = volume.filter(|volume| !volume.name.is_empty()) {
        return Some(volume.name.clone());
    }
    // What the table calls the partitions of a system says more than whose they are, but for
    // those that DuffOS has words for.
    let part = part.filter(|part| !matches!(part.kind, Kind::Efi(_) | Kind::DuffOs(_) | Kind::DuffOsSwap))?;
    part.own_name().map(String::from)
}

/// What is said of a piece in a question, behind its number: `"STICK" (14.9 GB)`, and of one
/// without a name of its own `(EFI partition, 200 MB)`.
pub(crate) struct Described<'a>(pub &'a Piece);

impl Say for Described<'_> {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        let size = duffos_setup::Size::of(self.0.run);
        match &self.0.name {
            Name::Own(name) => say!(to, "\"{name}\" ({size})", name = Plain(name), size = size),
            Name::Words(words) => say!(to, "({what}, {size})", what = words, size = size),
        }
    }
}
