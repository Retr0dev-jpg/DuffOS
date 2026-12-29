//! Test builds only: brings what is left of the memory to the place at which a program has to go.
//!
//! How much somebody gets of what is kept back for the kernel, and when a program goes for it, is a
//! matter of single pages. Whoever waits until the right number of them is left by itself waits for
//! long, and has seen nothing if nothing happens. So a test asks for that number here.

use duffos_kcore::memory;

use super::keeper::pages_left;
use super::memmap::PAGE_SIZE;
use super::paging::FrameList;
use super::phys;
use super::user::{kept_back, set_aside_anyhow};
use crate::{room, task};

/// Takes the largest piece that anybody could have at this moment, the way the file of a program gets
/// its memory (`loader.rs`): programs make as much room for it as they can. Gives it back after `ms`.
/// Returns how many pages it had.
pub fn take_the_most(ms: u64) -> Option<usize> {
    let (piece, pages) = {
        let _room = set_aside_anyhow(phys::frame_counts().1);
        let most = pages_left().checked_sub(memory::least(kept_back() as u64) as usize)?;
        (1..=most).rev().find_map(|pages| Some((room::zeros(pages * PAGE_SIZE as usize).ok()?, pages)))?
    };
    task::sleep_ms(ms);
    drop(piece);
    Some(pages)
}

/// Takes so much at once, without a word to anybody, that `missing` pages are missing from what has to be
/// left so that no program goes. Gives it back after `ms`. Returns how many pages it had.
pub fn take_too_much(missing: usize, ms: u64) -> Option<usize> {
    let goal = (memory::least(kept_back() as u64) as usize).saturating_sub(missing);
    let pages = pages_left().saturating_sub(goal);
    let frames = FrameList::allocate(pages)?;
    task::sleep_ms(ms);
    drop(frames);
    Some(pages)
}
