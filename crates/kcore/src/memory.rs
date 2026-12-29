//! What becomes of the programs when the kernel itself runs out of memory.
//!
//! Programs cannot take the last part of the memory: that is kept back for the kernel,
//! which needs a little all the time and cannot be refused it. If the kernel has eaten half
//! of that part all the same, somebody has to go, before it has eaten the other half.
//! [`choose`] says who.

/// Whether so little is left of what is kept back for the kernel that a program has to
/// give its memory. Both are counted alike.
pub fn is_short(free: u64, kept_back: u64) -> bool {
    free < least(kept_back)
}

/// How much has to be left so that no program has to go.
pub fn least(kept_back: u64) -> u64 {
    kept_back / 2
}

/// How much has to be left after somebody was given a large piece of what is kept back for the kernel. That is
/// more than [`least`], because the kernel goes on while he has it. It wants the tables that lead to the
/// piece, a page for each 512, and small things all the time. If it had given away all but the last page
/// that it can do without, a program would have to go for those, and he who has asked could have been refused.
///
/// What is kept back is a sixteenth of the memory at the least, so this is two pages for each 512 that a piece can
/// have at all.
pub fn least_beside_a_large_piece(kept_back: u64) -> u64 {
    least(kept_back) + kept_back / 16
}

/// Whether the kernel, which has not enough left, can go on for a while until memory of programs is on the disk.
/// With less than half of what it has to have a program goes at once: the rest may be gone as fast.
pub fn can_wait(free: u64, kept_back: u64) -> bool {
    free >= least(kept_back) / 2
}

/// A program that has memory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Candidate {
    /// The number of the program.
    pub number: u32,
    /// How many pages would come back.
    pub pages: u64,
    /// How many it has on the disk. They are lost with it, and nobody has more memory for that.
    pub away: u64,
    /// It is one of the system.
    pub system: bool,
    /// The user works in one of its windows.
    pub front: bool,
    /// It holds work that is not saved.
    pub unsaved: bool,
    /// It has been told to end.
    pub ending: bool,
    /// It draws the background of the screen.
    pub backdrop: bool,
}

/// So many pages that are lost on the disk weigh as much as one that comes back.
const LOST_FOR_ONE: i128 = 16;

/// The place on the disk for the memory of programs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Swap {
    /// There is room.
    Goes,
    Full,
    /// It could not be written, and nothing more goes there. Or there never was such a place.
    GivenUp,
}

impl Candidate {
    /// The same program, which has `pages` in memory and `away` on the disk.
    ///
    /// Of a full disk both count alike: where pages of this one were, those of others can go. And if nothing more can be
    /// written, what is there can only come back. Whoever has much of it will want the memory for that, and if somebody
    /// else went instead, he would have to go as well a moment later. Then only somebody goes who has something in memory.
    pub fn with_memory(self, pages: u64, away: u64, swap: Swap) -> Candidate {
        match swap {
            Swap::Full => Candidate { pages: pages + away, away: 0, ..self },
            Swap::GivenUp if pages != 0 => Candidate { pages: pages + away, away: 0, ..self },
            Swap::Goes | Swap::GivenUp => Candidate { pages, away, ..self },
        }
    }
}

/// The program to end, or none.
///
/// Never the one that draws the background: the system would start it again. One that is
/// ending already comes before all others, because nobody else has to go then. The rest goes by
/// what the user loses: a program that does not belong to the system before one that does,
/// one without unsaved work before one that has some, one that is behind before the one the
/// user works in, and among those that are alike the one whose end gives the most for what it costs.
///
/// What it gives are the pages that come back. Without swap that is all it has, so the one that has the most
/// memory goes. With swap a program can have hundreds of megabytes on the disk and a few pages in
/// memory. All of it is lost with the program, and the kernel gets the few pages. So what is on the
/// disk counts against it ([`LOST_FOR_ONE`]).
pub fn choose(candidates: &[Candidate]) -> Option<u32> {
    candidates
        .iter()
        .filter(|candidate| !candidate.backdrop && candidate.pages != 0)
        .min_by_key(|candidate| {
            let cost = i128::from(candidate.away) - LOST_FOR_ONE * i128::from(candidate.pages);
            (!candidate.ending, candidate.system, candidate.unsaved, candidate.front, cost)
        })
        .map(|candidate| candidate.number)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: Candidate =
        Candidate { number: 0, pages: 100, away: 0, system: false, front: false, unsaved: false, ending: false, backdrop: false };

    /// That `first` has to go before `second`, wherever the two stand.
    fn goes_before(first: Candidate, second: Candidate) {
        let (first, second) = (Candidate { number: 1, ..first }, Candidate { number: 2, ..second });
        assert_eq!(choose(&[first, second]), Some(1), "{first:?} and {second:?}");
        assert_eq!(choose(&[second, first]), Some(1), "{second:?} and {first:?}");
    }

    #[test]
    fn half_of_what_is_kept_back_is_the_mark() {
        assert!(!is_short(512, 1024));
        assert!(is_short(511, 1024));
        // Before it is known how much that is, nothing is short.
        assert!(!is_short(0, 0));
    }

    #[test]
    fn a_large_piece_leaves_enough_for_its_tables_and_for_the_small_things() {
        // From 64 MiB on, of which 4 MiB are kept back, to a terabyte.
        for memory in (14..=28).map(|bits| 1u64 << bits) {
            let kept_back = (memory / 16).max(1024);
            let beside = least_beside_a_large_piece(kept_back) - least(kept_back);
            // As many pages in a row as there are, wherever they begin, and one table of each level above.
            let tables = memory.div_ceil(512) + 1 + 3;
            assert!(beside >= tables + 28, "{beside} for {tables} tables of {memory} pages");
        }
    }

    #[test]
    fn whoever_has_half_of_what_he_needs_can_wait() {
        assert!(can_wait(256, 1024));
        assert!(!can_wait(255, 1024));
        assert!(can_wait(0, 0));
    }

    #[test]
    fn whoever_has_most_on_a_disk_that_was_given_up_goes_first() {
        // A small one with all it has in memory, and one that has nine times as much, most of it away.
        let [small, large] = [(1, 2070, 0), (2, 2200, 15_600)].map(|(number, pages, away)| {
            move |swap| Candidate { number, ..PLAIN }.with_memory(pages, away, swap)
        });
        assert_eq!(choose(&[small(Swap::GivenUp), large(Swap::GivenUp)]), Some(2));
        assert_eq!(choose(&[small(Swap::Full), large(Swap::Full)]), Some(2));
        // While the disk is good the large one would lose much, and give no more.
        assert_eq!(choose(&[small(Swap::Goes), large(Swap::Goes)]), Some(1));
        // One that is away as a whole gives nothing back, unless others wait for its places on the disk.
        let gone = |swap| PLAIN.with_memory(0, 500, swap);
        assert_eq!([Swap::Goes, Swap::GivenUp, Swap::Full].map(|swap| choose(&[gone(swap)]).is_some()), [false, false, true]);
    }

    #[test]
    fn each_rule_goes_before_all_that_come_after_it() {
        // Everything that speaks against a program but for the rule at hand is there each time.
        let large = Candidate { pages: 9999, ..PLAIN };
        goes_before(large, PLAIN);
        goes_before(PLAIN, Candidate { front: true, ..large });
        goes_before(Candidate { front: true, ..PLAIN }, Candidate { unsaved: true, ..large });
        goes_before(Candidate { front: true, unsaved: true, ..PLAIN }, Candidate { system: true, ..large });
        goes_before(Candidate { front: true, unsaved: true, system: true, ending: true, ..PLAIN }, large);
    }

    #[test]
    fn what_is_lost_on_the_disk_counts_against_what_comes_back() {
        // Two that have nearly all of their memory on the disk, with one page table more for the larger one: it is not
        // worth a megabyte of what somebody has made.
        let [large, small] = [(105, 16_800), (104, 16_550)].map(|(pages, away)| Candidate { pages, away, ..PLAIN });
        goes_before(small, large);
        // A program that gives more goes before both, and so does one that gives a little and loses nothing.
        goes_before(Candidate { pages: 300, ..PLAIN }, small);
        goes_before(Candidate { pages: 20, ..PLAIN }, small);
        // Whoever has much in memory gives much, whatever else he has.
        goes_before(Candidate { pages: 5_000, away: 20_000, ..PLAIN }, Candidate { pages: 300, ..PLAIN });
        // What the user loses otherwise still goes before that.
        goes_before(large, Candidate { front: true, ..PLAIN });
        goes_before(large, Candidate { system: true, ..PLAIN });
    }

    #[test]
    fn the_background_stays() {
        let backdrop = Candidate { number: 1, backdrop: true, pages: 9999, ..PLAIN };
        assert_eq!(choose(&[backdrop]), None);
        assert_eq!(choose(&[Candidate { ending: true, ..backdrop }]), None);
        assert_eq!(choose(&[backdrop, Candidate { number: 2, front: true, unsaved: true, system: true, ..PLAIN }]), Some(2));
    }

    #[test]
    fn a_program_without_memory_does_not_help() {
        assert_eq!(choose(&[]), None);
        assert_eq!(choose(&[Candidate { pages: 0, ending: true, ..PLAIN }]), None);
        assert_eq!(choose(&[Candidate { pages: 0, ending: true, ..PLAIN }, Candidate { number: 7, ..PLAIN }]), Some(7));
    }
}
