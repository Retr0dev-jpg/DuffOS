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
    filled(0, bytes)
}

/// A list that has the same `count` times.
pub(crate) fn filled<T: Clone>(value: T, count: usize) -> Result<Vec<T>, FsError> {
    let mut list = Vec::new();
    list.try_reserve_exact(count)?;
    list.resize(count, value);
    Ok(list)
}

/// The same in a place of its own.
pub(crate) fn copy<T: Clone>(from: &[T]) -> Result<Vec<T>, FsError> {
    let mut room = Vec::new();
    room.try_reserve_exact(from.len())?;
    room.extend_from_slice(from);
    Ok(room)
}

/// Puts something at the end of a list that may become long.
pub(crate) fn push<T>(list: &mut Vec<T>, new: T) -> Result<(), FsError> {
    list.try_reserve(1)?;
    list.push(new);
    Ok(())
}

/// Puts all of these at the end of such a list.
pub(crate) fn add<T>(list: &mut Vec<T>, new: impl IntoIterator<Item = T>) -> Result<(), FsError> {
    let new = new.into_iter();
    list.try_reserve(new.size_hint().0)?;
    for new in new {
        push(list, new)?;
    }
    Ok(())
}

/// A list of all of these.
pub(crate) fn list<T>(all: impl IntoIterator<Item = T>) -> Result<Vec<T>, FsError> {
    let mut list = Vec::new();
    add(&mut list, all)?;
    Ok(list)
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
        assert_eq!(copy(&[5, 6]), Ok(alloc::vec![5, 6]));
        let mut list = Vec::new();
        assert_eq!((push(&mut list, 1), push(&mut list, 2)), (Ok(()), Ok(())));
        assert_eq!(list, [1, 2]);
        assert_eq!(add(&mut list, 3..6), Ok(()));
        assert_eq!(list, [1, 2, 3, 4, 5]);
        assert_eq!(super::list(list.iter().filter(|number| **number > 3)), Ok(alloc::vec![&4, &5]));
        // What says that there will be more of it than there is room for.
        assert_eq!(add(&mut list, core::iter::repeat_n(0, usize::MAX)), Err(FsError::NoMemory));
        assert_eq!(filled(true, 2), Ok(alloc::vec![true; 2]));
        assert_eq!(filled(0u64, usize::MAX), Err(FsError::NoMemory));
    }
}
