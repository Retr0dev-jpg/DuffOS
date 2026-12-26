//! Writing at any place of a file, and giving it any length: what every file system that
//! does it has to do in the same way.

use duffos_fs::{FileSystem, FsError, WriteMode};

use super::cut::Rng;
use super::cut::place::put_at;

/// Writes at every place of a file that is a special one, and gives it every such length:
/// `edges` are the sizes that the file system counts in. The caller looks what is left on
/// the disk.
pub fn places_and_lengths(volume: &mut impl FileSystem, edges: &[usize]) {
    let mut rng = Rng::new(9);
    let mut points = vec![0];
    points.extend(edges.iter().flat_map(|edge| [edge - 1, *edge, edge + 1, 3 * edge - 5, 3 * edge]));
    volume.write("/file", b"", WriteMode::Replace).unwrap();
    let free = volume.info().unwrap().free_bytes;
    let read = |volume: &mut dyn FileSystem| {
        let size = volume.metadata("/file").unwrap().size as usize;
        // More than there is, so that it is seen where the file ends.
        let mut contents = vec![0xAA; size + 100];
        assert_eq!(volume.read_at("/file", 0, &mut contents), Ok(size));
        contents.truncate(size);
        contents
    };
    for &length in &points {
        for &at in &points {
            let mut contents = rng.bytes(length);
            for size in [0, 1, 700, edges[edges.len() - 1] * 2 + 1] {
                volume.write("/file", &contents, WriteMode::Replace).unwrap();
                let data = rng.bytes(size);
                volume.write_at("/file", at as u64, &data).unwrap();
                put_at(&mut contents, at, &data);
                assert!(read(volume) == contents, "{size} bytes at {at} of {length}");
            }
            volume.set_len("/file", at as u64).unwrap();
            contents.resize(at, 0);
            assert!(read(volume) == contents, "to {at} bytes");
            // What was cut off is not there any more when the file gets longer again.
            volume.set_len("/file", at as u64 + 9000).unwrap();
            contents.resize(at + 9000, 0);
            assert!(read(volume) == contents, "to {at} bytes and to 9000 more");
        }
    }
    volume.set_len("/file", 0).unwrap();
    volume.sync().unwrap();
    assert_eq!(volume.info().unwrap().free_bytes, free);
    volume.remove("/file").unwrap();
}

/// What does not fit changes nothing, and neither does nothing. The volume has `/file.txt`.
pub fn what_does_not_fit(volume: &mut impl FileSystem) {
    let before = volume.metadata("/file.txt").unwrap();
    let mut contents = vec![0; before.size as usize];
    volume.read_at("/file.txt", 0, &mut contents).unwrap();
    let free = volume.info().unwrap().free_bytes;
    let too_much = vec![1; free as usize + 100_000];
    let too_large = [Err(FsError::NoSpace), Err(FsError::FileTooLarge)];
    let results = [
        volume.write_at("/file.txt", 1, &too_much),
        volume.write_at("/file.txt", free + 100_000, b"x"),
        volume.set_len("/file.txt", free + 100_000),
        volume.write_at("/file.txt", u64::MAX, b"x"),
        volume.write_at("/file.txt", u64::MAX - 1, b"x"),
        volume.write_at("/file.txt", 1 << 45, b"x"),
        volume.set_len("/file.txt", u64::MAX),
        volume.set_len("/file.txt", 1 << 45),
    ];
    for (index, result) in results.into_iter().enumerate() {
        assert!(too_large.contains(&result), "{index}: {result:?}");
    }
    assert_eq!(volume.write_at("/file.txt", 1 << 40, b""), Ok(()));
    assert_eq!(volume.set_len("/file.txt", before.size), Ok(()));
    assert_eq!(volume.info().unwrap().free_bytes, free);
    assert_eq!(volume.metadata("/file.txt"), Ok(before));
    let mut now = vec![0; contents.len()];
    volume.read_at("/file.txt", 0, &mut now).unwrap();
    assert!(now == contents);
}
