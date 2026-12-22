//! How the structures of the contract cross the border between kernel and
//! program: as their bytes.

/// Marks the structures of this contract that are nothing but their bytes:
/// laid out as declared, without gaps between the fields, and sound whatever
/// the bytes are. They cross the border between kernel and program as such.
///
/// # Safety
///
/// The type is `repr(C)`, holds only integers and arrays of integers, and
/// its size is the sum of the sizes of its fields.
pub unsafe trait Plain: Copy + Sized {}

/// The bytes of a structure of the contract, as they cross the border.
pub fn bytes_of<T: Plain>(value: &T) -> &[u8] {
    // SAFETY: a `Plain` type has no gaps, so every one of its bytes is
    // initialized, and the slice covers exactly the value it borrows.
    unsafe { core::slice::from_raw_parts((value as *const T).cast::<u8>(), core::mem::size_of::<T>()) }
}

/// Reads a structure of the contract from the bytes that crossed the
/// border. `None` if there are too few of them.
pub fn from_bytes<T: Plain>(bytes: &[u8]) -> Option<T> {
    if bytes.len() < core::mem::size_of::<T>() {
        return None;
    }
    // SAFETY: there are enough bytes, a `Plain` type is sound for any of
    // them, and the read does not rely on how they are aligned.
    Some(unsafe { bytes.as_ptr().cast::<T>().read_unaligned() })
}
