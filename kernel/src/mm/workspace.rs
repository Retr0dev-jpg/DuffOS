//! Memory that is wanted for a moment and in one piece: for looking at a password.
//!
//! To try out passwords is to cost memory, so to look at one takes some 20 MiB
//! (`duffos_secrets::password`). The heap would grow for it and never shrink again. So it
//! has pages of its own, at addresses that nothing else uses, and they go back to the
//! frames of the system as soon as the password was looked at.
//!
//! Such a piece is there once. Whoever wants it while somebody has it waits.

use duffos_secrets::password::Block;

use super::memmap::PAGE_SIZE;
use super::paging::{self, MapError, WORKSPACE_BASE};
use crate::sync::{Mutex, MutexGuard};

/// Who has the addresses.
static TURN: Mutex<()> = Mutex::new("workspace", ());

/// The memory. It goes back when this does.
pub struct Workspace {
    pages: usize,
    _turn: MutexGuard<'static, ()>,
}

impl Workspace {
    /// Makes room for `bytes`, filled with zeros. No spin lock may be held, here and when
    /// it goes.
    pub fn new(bytes: usize) -> Result<Self, MapError> {
        let turn = TURN.lock();
        let pages = bytes.div_ceil(PAGE_SIZE as usize);
        paging::map_kernel_pages(WORKSPACE_BASE, pages)?;
        Ok(Self { pages, _turn: turn })
    }

    /// The memory as what a password is worked through.
    pub fn blocks(&mut self) -> &mut [Block] {
        let count = self.pages * PAGE_SIZE as usize / size_of::<Block>();
        // SAFETY: the pages are mapped, writable and filled, for as long as this lives, and
        // nobody else has their addresses: there is one `Workspace` at a time, and it is
        // borrowed for as long as the blocks are. A page begins where a block may, and a
        // block is valid whatever its bytes are.
        unsafe { core::slice::from_raw_parts_mut(WORKSPACE_BASE as *mut Block, count) }
    }
}

impl AsMut<[Block]> for Workspace {
    fn as_mut(&mut self) -> &mut [Block] {
        self.blocks()
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        // What a password has left in it was wiped by whoever has worked with it, and no
        // frame gets to anybody else before it was filled with zeros.
        paging::unmap_kernel_pages(WORKSPACE_BASE, self.pages);
    }
}
