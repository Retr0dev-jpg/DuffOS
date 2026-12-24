//! Programs that run more than once have their code and their constants in memory once.
//!
//! Whoever starts a program looks here whether it runs already, and maps the pages that are
//! there. That it is the same program is not taken from its path or from the date of its file:
//! the file has been read, and every byte of it is looked at. So a program that was changed on the
//! disk while it runs is another one from the next start on, and the one that runs keeps what it has.
//!
//! The places of the two are chosen apart from each other as always: only those parts are shared in
//! which no address stands ([`duffos_exe::Program::constants`]). What a program that runs twice can
//! learn of itself is which of these pages the other one has just used, if it measures how long it takes to
//! read there. Whoever could make use of that has one of the two in his power already, but
//! not the other one. So a program that is told secrets, such as a password, is not shared
//! at all: the line `share = no` in its note says that it is one.
//!
//! This holds nothing in memory. The pages are there as long as a program has them
//! ([`crate::mm::shared`]), and this only knows where they are.

use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicUsize, Ordering};

use duffos_exe::{Manifest, Program, Segment};
use duffos_pack::Sha256;

use crate::mm::memmap::PAGE_SIZE;
use crate::mm::shared::Shared;
use crate::mm::user::UserMapError;
use crate::sync::Mutex;

/// A program some of whose pages are in memory, for whoever starts it again.
struct Known {
    file_bytes: usize,
    /// The sum over everything in its file that is in none of the shared pages.
    rest: [u8; 32],
    pages: Weak<Shared>,
}

/// Held while the pages of a program are looked for and, if there are none, filled: of two that
/// start at the same moment the second one is to find what the first has made.
static KNOWN: Mutex<Vec<Known>> = Mutex::new("shared-parts", Vec::new());

/// How many programs were started with pages that were there already.
static STARTS: AtomicUsize = AtomicUsize::new(0);
/// How many pages that were.
static PAGES: AtomicUsize = AtomicUsize::new(0);

/// The pages that a program has together with others.
pub(super) struct Parts {
    pub(super) pages: Arc<Shared>,
    /// Whether they were there already.
    pub(super) are_known: bool,
}

impl Parts {
    /// How many pages did not have to be loaded.
    pub(super) fn known_pages(&self) -> usize {
        if self.are_known { self.pages.pages() } else { 0 }
    }
}

/// Where a part begins in the pages of all of them, if `before` pages come before it.
fn offset(part: &Segment, before: usize) -> usize {
    before * PAGE_SIZE as usize + (part.address - part.first_page()) as usize
}

/// The parts of a program with their places in its shared pages, in bytes from their beginning.
fn places(program: &Program) -> impl Iterator<Item = (&Segment, usize)> {
    program.constants().scan(0, |before, part| {
        let place = offset(part, *before);
        *before += part.pages() as usize;
        Some((part, place))
    })
}

/// Whether a program says in its note that it is to have everything for itself.
pub(super) fn is_alone(manifest: &Manifest<'_>) -> bool {
    manifest.get("share").is_some_and(|share| share.eq_ignore_ascii_case("no"))
}

/// The pages of what never changes in the program or the library that was read from `file`, which
/// has no place yet. `None` if there is nothing of that kind in it.
pub(super) fn of(file: &[u8], program: &Program) -> Result<Option<Parts>, UserMapError> {
    let count: u64 = program.constants().map(Segment::pages).sum();
    if count == 0 {
        return Ok(None);
    }
    let mut rest = Sha256::new();
    program.visit_rest(file, |bytes| rest.update(bytes));
    let rest = rest.finish();

    let mut known = KNOWN.lock();
    known.retain(|known| known.pages.strong_count() != 0);
    let same = known.iter().filter(|known| known.file_bytes == file.len() && known.rest == rest);
    let found = same
        .filter_map(|known| known.pages.upgrade())
        .find(|pages| places(program).all(|(part, place)| pages.holds(place, &file[part.file_range()])));
    if let Some(pages) = found {
        return Ok(Some(Parts { pages, are_known: true }));
    }
    known.try_reserve(1).map_err(|_| UserMapError::OutOfMemory)?;
    let mut pages = Shared::new(count as usize)?;
    for (part, place) in places(program) {
        pages.fill(place, &file[part.file_range()]);
    }
    let pages = Arc::new(pages);
    known.push(Known { file_bytes: file.len(), rest, pages: Arc::downgrade(&pages) });
    Ok(Some(Parts { pages, are_known: false }))
}

/// A program was started, and `pages` of what it has were there already.
pub(super) fn count(pages: usize) {
    STARTS.fetch_add(1, Ordering::Relaxed);
    PAGES.fetch_add(pages, Ordering::Relaxed);
}

/// What came of it since the start: how many programs found their pages, and how many
/// kilobytes that were.
pub fn saved() -> (usize, u64) {
    (STARTS.load(Ordering::Relaxed), PAGES.load(Ordering::Relaxed) as u64 * PAGE_SIZE / 1024)
}

/// How many programs there are of which pages are still in memory. None once all have ended.
pub fn left() -> usize {
    KNOWN.lock().iter().filter(|known| known.pages.strong_count() != 0).count()
}
