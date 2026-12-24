//! Memory of a size that the volume has a say in, or whoever asks something of it.
//!
//! A volume can come from anywhere, and whoever has made it decides how much there is on
//! it: a folder has as many entries as it has, and a damaged volume says whatever it says.
//! That there is no memory for it is an error like any other, and nobody's end. So what
//! becomes large is asked for here. Where a driver keeps much in many small pieces, it looks
//! first whether there is room for them ([`check_room`]): what the drivers keep of a volume
//! is never more than a few times of what has to be read from the disk for it, but a disk is
//! larger than the memory.

use alloc::vec::Vec;
use core::hint::black_box;

use crate::FsError;

/// Memory for `bytes` bytes, filled with zeros.
pub(crate) fn zeros(bytes: usize) -> Result<Vec<u8>, FsError> {
    let mut room = Vec::new();
    room.try_reserve_exact(bytes)?;
    room.resize(bytes, 0);
    Ok(room)
}

/// Puts something at the end of a list that may become long.
pub(crate) fn push<T>(list: &mut Vec<T>, new: T) -> Result<(), FsError> {
    list.try_reserve(1)?;
    list.push(new);
    Ok(())
}

/// Fails with [`FsError::NoMemory`] unless there are `bytes` bytes of memory in one
/// piece at this moment. They are free again afterwards: this is asked before each of
/// the parts of something large, and others need memory as well.
pub(crate) fn check_room(bytes: usize) -> Result<(), FsError> {
    let mut room: Vec<u8> = Vec::new();
    room.try_reserve_exact(bytes).map_err(|_| FsError::NoMemory)?;
    // Or the compiler leaves out what nobody uses, and takes it for granted.
    black_box(room.as_ptr());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_there_is_no_memory_for_is_an_error() {
        assert_eq!(zeros(3), Ok(alloc::vec![0; 3]));
        assert_eq!(zeros(isize::MAX as usize), Err(FsError::NoMemory));
        let mut list = Vec::new();
        assert_eq!((push(&mut list, 1), push(&mut list, 2)), (Ok(()), Ok(())));
        assert_eq!(list, [1, 2]);
    }
}
