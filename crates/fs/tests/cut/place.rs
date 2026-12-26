//! Bytes at a place of a file.

/// What writing at a place of a file makes of its contents.
pub fn put_at(contents: &mut Vec<u8>, at: usize, data: &[u8]) {
    if !data.is_empty() {
        contents.resize(contents.len().max(at + data.len()), 0);
        contents[at..at + data.len()].copy_from_slice(data);
    }
}
