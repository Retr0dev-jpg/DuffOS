//! What a window shows of a disk: its pieces one after the other, how wide each
//! is in a bar, and the piece of free room that a person gives to DuffOS.

use alloc::vec::Vec;

use duffos_fs::probe::Content;
use duffos_lang::{Said, said};

use crate::device::{MIB, Run};
use crate::look::{DiskView, Division, Kind, Part, System};
use crate::plan::{Plan, Way};
use crate::words::ContentName;

/// Whose a piece of a disk is, as far as a picture shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// It belongs to no partition.
    Nobody,
    Efi,
    DuffOs,
    Windows,
    Linux,
    Other,
}

/// A piece of a disk in a picture of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stripe {
    /// The number of the partition; 0 for a disk that is one volume. `None` for free
    /// room, and for what is not there yet.
    pub number: Option<u32>,
    pub run: Run,
    pub name: Said,
    pub owner: Owner,
    /// It is not there yet.
    pub is_new: bool,
}

impl Stripe {
    fn of(part: &Part) -> Self {
        let owner = match part.kind {
            Kind::Efi(_) => Owner::Efi,
            Kind::DuffOs(_) | Kind::DuffOsSwap => Owner::DuffOs,
            Kind::Windows | Kind::WindowsReserved | Kind::Spread => Owner::Windows,
            Kind::Linux | Kind::LinuxPool => Owner::Linux,
            Kind::Other if part.content == Content::Ntfs => Owner::Windows,
            Kind::Other => Owner::Other,
        };
        Self { number: Some(part.number), run: part.run, name: part.name_in_words(), owner, is_new: false }
    }
}

/// Puts the pieces in the order they lie on the disk, with the room between them.
/// Gaps of less than a mebibyte are what every tool leaves, and nothing for a
/// picture.
pub fn with_gaps(mut parts: Vec<Stripe>, sectors: u64) -> Vec<Stripe> {
    parts.sort_by_key(|stripe| stripe.run);
    let mut all = Vec::new();
    let mut end = 0;
    let gap = |from: u64, to: u64, all: &mut Vec<Stripe>| {
        if to.saturating_sub(from) > MIB {
            let run = Run::between(from, to);
            all.push(Stripe { number: None, run, name: said!("free"), owner: Owner::Nobody, is_new: false });
        }
    };
    for part in parts {
        gap(end, part.run.first, &mut all);
        end = end.max(part.run.end());
        all.push(part);
    }
    gap(end, sectors, &mut all);
    all
}

impl DiskView {
    /// The pieces of the disk in the order they lie there.
    pub fn stripes(&self) -> Vec<Stripe> {
        let whole = Run { first: 0, sectors: self.sectors };
        match self.division {
            Division::Undivided(content) if content != Content::Empty => {
                let name = Said::of(&ContentName(content));
                Vec::from([Stripe { number: Some(0), run: whole, name, owner: Owner::Other, is_new: false }])
            }
            Division::Damaged if self.parts.is_empty() => {
                let name = said!("a damaged partition table");
                Vec::from([Stripe { number: Some(0), run: whole, name, owner: Owner::Other, is_new: false }])
            }
            _ => with_gaps(self.parts.iter().map(Stripe::of).collect(), self.sectors),
        }
    }
}

impl Plan {
    /// The pieces of the disk as they will be.
    pub fn after(&self) -> Vec<Stripe> {
        let mut parts: Vec<Stripe> = match self.way {
            Way::Erase => Vec::new(),
            _ => self.view.parts.iter().map(Stripe::of).collect(),
        };
        let mut new = |run: Option<Run>, name: Said, owner| {
            parts.extend(run.map(|run| Stripe { number: None, run, name, owner, is_new: true }));
        };
        new(self.efi.new_run(), said!("EFI partition"), Owner::Efi);
        new(self.root.new_run(), Said::of(&System::DuffOs(Some(self.version.clone()))), Owner::DuffOs);
        new(self.swap, said!("room for memory"), Owner::DuffOs);
        with_gaps(parts, self.view.sectors)
    }
}

/// How wide each of these pieces is in a bar of `width` pixels: in proportion, but
/// none less than `least`, so that a person sees every one of them. Together they
/// have the width of the bar, if that has room for so many.
pub fn widths(sizes: &[u64], width: u32, least: u32) -> Vec<u32> {
    let mut widths = alloc::vec![least; sizes.len()];
    // Those that get their share, and those that get the least because their share
    // would be less. What the latter take is missing for the others, so that more
    // of them can fall below it.
    let mut shared: Vec<usize> = (0..sizes.len()).collect();
    loop {
        let taken = (sizes.len() - shared.len()) as u32 * least;
        let (room, all) = (width.saturating_sub(taken), shared.iter().map(|&at| sizes[at] as u128).sum::<u128>().max(1));
        for &at in &shared {
            widths[at] = (sizes[at] as u128 * room as u128 / all) as u32;
        }
        let before = shared.len();
        shared.retain(|&at| {
            let is_enough = widths[at] >= least;
            if !is_enough {
                widths[at] = least;
            }
            is_enough
        });
        if shared.len() == before {
            break;
        }
    }
    // What was lost by rounding goes to the widest, where nobody sees it.
    let sum: u32 = widths.iter().sum();
    if let Some(widest) = widths.iter_mut().max() {
        *widest += width.saturating_sub(sum);
    }
    widths
}

/// A piece of free room, and how much of it DuffOS is to get. It begins where the
/// piece begins, so what is left over stays in one piece.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Room {
    piece: Run,
    least: u64,
    sectors: u64,
}

impl Room {
    /// All of a free piece, at first. `least` is what DuffOS needs
    /// ([`least_beside`](crate::least_beside)); `None` if the piece has less.
    pub fn new(piece: Run, least: u64) -> Option<Self> {
        (piece.sectors >= least).then_some(Self { piece, least, sectors: piece.sectors })
    }

    pub fn piece(&self) -> Run {
        self.piece
    }

    /// What DuffOS gets, for [`Way::Beside`].
    pub fn run(&self) -> Run {
        Run { first: self.piece.first, sectors: self.sectors }
    }

    /// Whether there is anything to choose.
    pub fn is_fixed(&self) -> bool {
        self.piece.sectors == self.least
    }

    fn choose(&mut self, sectors: u64) {
        self.sectors = (sectors / MIB * MIB).clamp(self.least, self.piece.sectors);
    }

    /// Where the chosen size is on a scale from 0, the least there can be, to
    /// `length`, all of the piece.
    pub fn place(&self, length: u32) -> u32 {
        let span = (self.piece.sectors - self.least).max(1) as u128;
        ((self.sectors - self.least) as u128 * length as u128 / span) as u32
    }

    /// Chooses the size at a place of that scale.
    pub fn go_to(&mut self, place: u32, length: u32) {
        let span = (self.piece.sectors - self.least) as u128;
        let place = place.min(length) as u128;
        self.choose(self.least + (span * place / length.max(1) as u128) as u64);
        if place < length as u128 {
            // The unit is what one step of the keyboard is as well: nobody needs a
            // partition of 23,517 MB.
            let unit = self.unit();
            self.choose(self.sectors.next_multiple_of(unit));
        }
    }

    /// Makes it larger by so many steps, or smaller.
    pub fn step(&mut self, steps: i32) {
        let unit = self.unit();
        // From an odd size the first step goes to the next round one.
        let from = if steps < 0 { self.sectors.next_multiple_of(unit) } else { self.sectors / unit * unit };
        self.choose(from.saturating_add_signed(steps as i64 * unit as i64));
    }

    /// A gibibyte, or less where that is too much of what there is.
    fn unit(&self) -> u64 {
        const STEPS: u64 = 16;
        const UNITS: [u64; 4] = [1024 * MIB, 128 * MIB, 16 * MIB, MIB];
        let span = self.piece.sectors - self.least;
        UNITS.into_iter().find(|unit| span / unit >= STEPS).unwrap_or(MIB)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1024 * MIB;

    #[test]
    fn pieces_have_their_share_and_none_is_too_small_to_be_seen() {
        assert_eq!(widths(&[1, 1, 2], 400, 4), [100, 100, 200]);
        // Windows as it comes: 100 MB, 16 MB, 40 GB, 23 GB, 512 MB.
        let sizes = [100, 16, 40 * 1024, 23 * 1024, 512];
        let found = widths(&sizes, 600, 12);
        assert_eq!(found, [12, 12, 359, 205, 12], "{found:?}");
        // One that is just enough until the small ones have taken theirs.
        let found = widths(&[1, 1, 1, 1000, 25], 200, 5);
        assert_eq!((found.iter().sum::<u32>(), found.iter().min()), (200, Some(&5)), "{found:?}");
        assert_eq!(widths(&[], 100, 4), []);
        assert_eq!(widths(&[0, 0], 100, 4).iter().sum::<u32>(), 100);
        assert_eq!(widths(&[u64::MAX, u64::MAX], 100, 4), [50, 50]);
        // More of them than there is room for.
        assert_eq!(widths(&[1; 50], 100, 4), [4; 50]);
    }

    #[test]
    fn the_size_is_chosen_between_what_is_needed_and_what_there_is() {
        let piece = Run { first: 7 * MIB, sectors: 23 * GIB + 5 * MIB };
        assert_eq!(Room::new(piece, 24 * GIB), None);
        let mut room = Room::new(piece, 512 * MIB).unwrap();
        assert_eq!((room.run(), room.place(100), room.is_fixed()), (piece, 100, false));
        // One step back from all of it is the last whole gibibyte.
        room.step(-1);
        assert_eq!(room.run(), Run { first: 7 * MIB, sectors: 23 * GIB });
        room.step(-1);
        assert_eq!(room.run().sectors, 22 * GIB);
        room.step(1);
        room.step(1);
        assert_eq!(room.run(), piece);
        room.step(-100);
        assert_eq!((room.run().sectors, room.place(100)), (512 * MIB, 0));
        room.step(-1);
        assert_eq!(room.run().sectors, 512 * MIB);
        room.step(1);
        assert_eq!(room.run().sectors, GIB);
        // With the mouse: the ends are the ends, and between them it is round.
        room.go_to(1000, 1000);
        assert_eq!(room.run(), piece);
        room.go_to(0, 1000);
        assert_eq!(room.run().sectors, GIB);
        room.go_to(5000, 1000);
        assert_eq!(room.run(), piece);
        room.go_to(500, 1000);
        assert_eq!(room.run().sectors, 12 * GIB);
        assert!((490..=530).contains(&room.place(1000)), "{}", room.place(1000));
        room.go_to(1, 0);
        assert!(room.run().sectors >= 512 * MIB);
    }

    #[test]
    fn a_small_piece_has_small_steps() {
        let mut room = Room::new(Run { first: MIB, sectors: 600 * MIB }, 512 * MIB).unwrap();
        room.step(-1);
        assert_eq!(room.run().sectors, 599 * MIB);
        let fixed = Room::new(Run { first: MIB, sectors: 512 * MIB }, 512 * MIB).unwrap();
        assert!(fixed.is_fixed());
        for place in [0, 5, 10] {
            let mut same = fixed;
            same.go_to(place, 10);
            same.step(1);
            assert_eq!(same, fixed);
        }
        assert_eq!(fixed.place(10), 0);
    }
}
