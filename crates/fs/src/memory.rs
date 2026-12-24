//! Memory of a size that the volume has a say in, or whoever asks something of it.
//!
//! A folder has as many entries as it has, and a damaged volume says whatever it says.
//! That there is no memory for it is an error like any other, and nobody's end.

use alloc::vec::Vec;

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
