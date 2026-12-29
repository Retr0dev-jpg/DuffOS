//! Tests of the DuffFS driver:
//!
//! * random operations are held against a model, on volumes of 8 MiB to
//!   5 TiB and on disks with sectors of every size;
//! * a checker written from `docs/DUFFFS.md` ([`duff_check`]) looks at the raw
//!   volume afterwards;
//! * every request to the disk fails once, and the disk fails for good at
//!   every moment;
//! * damaged volumes must produce errors, never panics or endless loops;
//! * what the operations cost is counted, beside FAT32.
//!
//! What a power cut leaves is tested in the crate itself
//! (`src/duff/tests.rs`), where the rules of the journal can be switched off.

#[path = "common/anywhere.rs"]
mod anywhere;
mod common;
/// Only these of what the tests with power cuts have.
mod cut {
    pub mod model;
    pub mod place;
    mod rng;
    pub use rng::Rng;
}
#[path = "common/duff_check.rs"]
mod duff_check;
#[path = "common/sparse.rs"]
mod sparse;

use std::cell::Cell;
use std::rc::Rc;

use duffos_fs::access::{Want, Who, ask, ask_to_take};
use duffos_fs::block::{BlockDevice, BlockError, MemoryDisk, SECTOR_SIZE, Whole};
use duffos_fs::duff::{BLOCKS_ASIDE, Duff, Format, FormatError, format, sectors_for};
use duffos_fs::fat32::{self, Fat32};
use duffos_fs::probe::{self, Content};
use duffos_fs::{Access, FileCount, FileSystem, FsError, Health, Rights, Timestamp, VolumeKind, WriteMode, words};

use anywhere::{a_gap_that_is_too_large, places_and_lengths, what_does_not_fit};
use common::{GlitchDisk, bytes_at, driver_operation, refused_operations};
use cut::Rng;
use cut::model::{Node, Tree, difference, driver_tree, read_all};
use cut::place::put_at;
use duff_check::{Checked, check, check_image};
use sparse::SparseDisk;

const MIB: u64 = 1024 * 1024;
const TIB: u64 = 1024 * 1024 * MIB;
const BLOCK: usize = 4096;

const CLOCK: Timestamp = Timestamp { year: 2026, month: 12, day: 23, hour: 13, minute: 5, second: 7 };

fn clock() -> Timestamp {
    CLOCK
}

const FORMAT: Format<'static> = Format {
    label: "Test volume",
    id: *b"a volume id, 16!",
    made: CLOCK,
    owner: 1,
};

/// The volume that is there for comparison.
const FAT32: fat32::Format<'static> = fat32::Format {
    label: "",
    serial: 1,
    hidden_sectors: 0,
    cluster_bytes: None,
    made: CLOCK,
};

fn new_image(bytes: u64) -> Vec<u8> {
    let mut disk = MemoryDisk::new(bytes / SECTOR_SIZE as u64);
    format(&mut disk, &FORMAT, &mut |_, _| {}).unwrap();
    disk.into_vec()
}

fn mount(image: Vec<u8>) -> Duff<MemoryDisk> {
    Duff::mount(MemoryDisk::from_vec(image), clock).unwrap()
}

/// Unmounts a volume and looks whether it is in order.
fn unmount(mut volume: Duff<MemoryDisk>) -> (Vec<u8>, Checked) {
    let free = volume.info().unwrap().free_bytes;
    volume.unmount().unwrap();
    let image = volume.into_device().into_vec();
    let checked = check_image(&image).unwrap();
    assert_eq!((checked.free_blocks - BLOCKS_ASIDE) as u64 * BLOCK as u64, free);
    (image, checked)
}

// --- New volumes ------------------------------------------------------------

#[test]
fn a_new_volume_is_empty_and_in_order() {
    for bytes in [8 * MIB, 8 * MIB + 5 * 512, 86 * MIB, 130 * MIB, 700 * MIB] {
        // Whatever was there before.
        let mut disk = MemoryDisk::from_vec(vec![0xA5; bytes as usize]);
        let mut said = Vec::new();
        format(&mut disk, &FORMAT, &mut |done, total| said.push((done, total))).unwrap();
        assert!(said.windows(2).all(|pair| pair[0].0 < pair[1].0 && pair[0].1 == pair[1].1), "{said:?}");
        assert_eq!(said.last().unwrap().0, said.last().unwrap().1);
        assert_eq!(probe::look(&mut disk), Ok(Content::Duff));
        let mut volume = Duff::mount(disk, clock).unwrap();
        assert_eq!((volume.replayed(), volume.needs_check(), volume.kind()), (0, false, VolumeKind::Duff));
        assert_eq!(volume.list("/"), Ok(Vec::new()));
        let info = volume.info().unwrap();
        assert_eq!((info.label.as_str(), info.cluster_bytes), ("Test volume", 4096));
        // The attic has a block.
        assert_eq!(info.total_bytes - info.free_bytes, (1 + u64::from(BLOCKS_ASIDE)) * 4096);
        assert_eq!(volume.health(), Health { read_only: None, marked: false, unsynced: false });
        assert_eq!(volume.access("/"), Ok(Access { owner: 1, mode: 15 }));
        volume.write("/first", b"file", WriteMode::Replace).unwrap();
        assert_eq!(unmount(volume).1.files, 1);
    }
}

#[test]
fn a_volume_that_cannot_be_made() {
    let make = |bytes: u64, label: &str| {
        let mut disk = SparseDisk::new(bytes, 512);
        format(&mut disk, &Format { label, ..FORMAT }, &mut |_, _| {})
    };
    assert_eq!(make(8 * MIB - 512, ""), Err(FormatError::TooSmall));
    assert_eq!(make(0, ""), Err(FormatError::TooSmall));
    assert_eq!(make(16 * TIB, ""), Err(FormatError::TooLarge));
    assert_eq!(make(8 * MIB, ""), Ok(()));
    let long = "x".repeat(64);
    for good in ["DuffOS", "Müllers Platte", &long] {
        assert_eq!(make(8 * MIB, good), Ok(()), "{good}");
    }
    let long = "x".repeat(65);
    for bad in ["a/b", "..", " x", &long, &"é".repeat(33)] {
        assert_eq!(make(8 * MIB, bad), Err(FormatError::BadLabel), "{bad}");
    }
    let mut broken = MemoryDisk::new(20_000);
    broken.fail_with = Some(BlockError::Timeout);
    assert_eq!(format(&mut broken, &FORMAT, &mut |_, _| {}), Err(FormatError::Disk(BlockError::Timeout)));
}

#[test]
fn nothing_of_an_older_volume_shows_in_a_new_one() {
    let mut rng = Rng::new(101);
    let mut model = Tree::new();
    let mut volume = mount(new_image(8 * MIB));
    for _ in 0..200 {
        driver_operation(&mut volume, &mut model, &mut rng);
    }
    // Not unmounted: the log is full of records that would fit.
    volume.sync().unwrap();
    let mut disk = volume.into_device();
    format(&mut disk, &Format { id: [7; 16], ..FORMAT }, &mut |_, _| {}).unwrap();
    let mut volume = Duff::mount(disk, clock).unwrap();
    assert_eq!((volume.replayed(), driver_tree(&mut volume).len()), (0, 0));
    let mut model = Tree::new();
    for _ in 0..200 {
        driver_operation(&mut volume, &mut model, &mut rng);
    }
    assert_eq!(driver_tree(&mut volume), model);
    unmount(volume);
}

// --- Random operations --------------------------------------------------------

/// Random operations with a remount at every hundredth. Sometimes the volume
/// is not unmounted before, so that the journal has something to do.
fn random_session<D: BlockDevice>(
    mut volume: Duff<D>,
    rng: &mut Rng,
    operations: usize,
    check: &dyn Fn(&D, u64),
) -> (Tree, u32) {
    let mut model = Tree::new();
    let mut replayed = 0;
    for number in 1..=operations {
        driver_operation(&mut volume, &mut model, rng);
        if number % 100 == 0 {
            let clean = rng.chance(50);
            if clean {
                volume.unmount().unwrap();
            }
            let free = volume.info().unwrap().free_bytes;
            volume = Duff::mount(volume.into_device(), clock).unwrap();
            assert!(!clean || volume.replayed() == 0);
            replayed += volume.replayed();
            assert_eq!(volume.info().unwrap().free_bytes, free);
            let found = driver_tree(&mut volume);
            assert!(found == model, "after {number} operations: {}", difference(&model, &found));
            let disk = volume.into_device();
            check(&disk, free);
            volume = Duff::mount(disk, clock).unwrap();
        }
    }
    (model, replayed)
}

fn check_memory(disk: &MemoryDisk, free: u64) {
    assert_eq!((check_image(disk.as_slice()).unwrap().free_blocks - BLOCKS_ASIDE) as u64 * BLOCK as u64, free);
}

#[test]
fn random_operations_agree_with_a_model() {
    let mut rng = Rng::new(102);
    let (model, replayed) = random_session(mount(new_image(8 * MIB)), &mut rng, 7000, &check_memory);
    assert!(model.len() > 30 && replayed > 200, "{} things, {replayed} changes", model.len());
    let (model, _) = random_session(mount(new_image(86 * MIB)), &mut rng, 3000, &check_memory);
    assert!(model.len() > 30);
}

#[test]
fn a_volume_can_be_larger_than_this_computer_has_memory() {
    let mut rng = Rng::new(103);
    let mut disk = SparseDisk::new(5 * TIB, 512);
    format(&mut disk, &FORMAT, &mut |_, _| {}).unwrap();
    let volume = Duff::mount(disk, clock).unwrap();
    let (model, _) = random_session(volume, &mut rng, 200, &|_, _| {});
    assert!(model.len() > 10);
}

#[test]
fn a_volume_works_on_disks_with_larger_sectors() {
    let mut rng = Rng::new(104);
    for native in [1024, 4096] {
        let mut model = Tree::new();
        let mut image = new_image(8 * MIB);
        for _ in 0..3 {
            let disk = MemoryDisk::from_vec(image).with_sectors_of(native);
            let mut volume = Duff::mount(Whole::new(disk).unwrap(), clock).unwrap();
            assert_eq!(driver_tree(&mut volume), model);
            for _ in 0..300 {
                driver_operation(&mut volume, &mut model, &mut rng);
            }
            assert_eq!(driver_tree(&mut volume), model);
            volume.unmount().unwrap();
            image = volume.into_device().into_inner().into_vec();
            check_image(&image).unwrap();
        }
    }
}

// --- What an operation does and does not do -----------------------------------

#[test]
fn refused_operations_change_nothing() {
    let mut volume = mount(new_image(8 * MIB));
    volume.create_dir("/docs").unwrap();
    volume.write("/docs/note.txt", b"note", WriteMode::Replace).unwrap();
    volume.write("/file.txt", b"data", WriteMode::Replace).unwrap();
    let (image, _) = unmount(volume);
    let mut volume = mount(image.clone());

    refused_operations(&mut volume);
    // A name can have 255 characters and still be too long in bytes.
    let too_long = "\u{e9}".repeat(128);
    assert_eq!(volume.write(&format!("/{too_long}"), b"x", WriteMode::Replace), Err(FsError::NameTooLong));
    assert_eq!(volume.rename("/file.txt", &format!("/{too_long}")), Err(FsError::NameTooLong));
    assert_eq!(volume.rename("/file.txt", "/docs/note.txt"), Err(FsError::AlreadyExists));
    assert_eq!(volume.rename("/docs", "/docs/note.txt"), Err(FsError::AlreadyExists));
    assert_eq!(volume.rename("/docs", "/Docs/deeper"), Err(FsError::IntoItself));
    assert_eq!(volume.rename("/docs", "/docs"), Ok(()));
    assert_eq!(volume.create_contiguous("/", 1), Err(FsError::AlreadyExists));
    assert_eq!(volume.create_contiguous("/file.txt", 1), Err(FsError::AlreadyExists));
    assert_eq!(volume.create_contiguous("/file.txt/new", 1), Err(FsError::NotAFolder));
    assert_eq!(volume.runs("/docs"), Err(FsError::IsAFolder));
    assert_eq!(volume.real_name("/file.txt/x"), Err(FsError::NotAFolder));
    assert_eq!(volume.access("/nothing"), Err(FsError::NotFound));
    assert_eq!(volume.set_access("/nothing", Access { owner: 1, mode: 1 }), Err(FsError::NotFound));
    assert_eq!(volume.rights("/nothing/at all", &Who::SYSTEM), Err(FsError::NotFound));
    let mut other = [0u8; 4];
    assert_eq!(volume.read_at("/docs/note.txt", 2, &mut other), Ok(2));

    volume.unmount().unwrap();
    let disk = volume.into_device();
    assert_eq!(disk.writes, 0, "a refused operation wrote to the disk");
    assert!(disk.as_slice() == &image[..]);
}

#[test]
fn names_are_the_same_in_any_case() {
    let mut volume = mount(new_image(8 * MIB));
    let replace = WriteMode::Replace;
    for (first, second) in [
        ("Readme.TXT", "README.txt"),
        ("Gr\u{fc}\u{df}e", "GR\u{dc}\u{df}E"),
        ("300 K", "300 \u{212a}"),
        ("\u{130}stanbul", "i\u{307}stanbul"),
        ("\u{3a3}\u{3b1}", "\u{3c3}\u{391}"),
    ] {
        volume.write(&format!("/{first}"), b"first", replace).unwrap();
        volume.write(&format!("/{second}"), b" and second", WriteMode::Append).unwrap();
        assert_eq!(read_all(&mut volume, &format!("/{first}")), b"first and second");
        assert_eq!(volume.create_dir(&format!("/{second}")), Err(FsError::AlreadyExists));
        // The spelling of the first creation stays.
        assert_eq!(volume.metadata(&format!("/{second}")).unwrap().name, first);
        assert_eq!(volume.real_name(&format!("/{second}")).unwrap(), format!("/{first}"));
        // Until somebody asks for another one.
        volume.rename(&format!("/{first}"), &format!("/{second}")).unwrap();
        assert_eq!(volume.metadata(&format!("/{first}")).unwrap().name, second);
    }
    // These have the same hash and are not the same.
    for (index, name) in ["\u{e9}", "\u{e8}", "\u{e9}\u{e8}", "\u{416}", "\u{df}", "\u{1e9e}\u{e9}"].into_iter().enumerate() {
        volume.write(&format!("/{name}"), &[index as u8], replace).unwrap();
    }
    for (index, name) in ["\u{c9}", "\u{c8}", "\u{c9}\u{c8}", "\u{436}", "\u{df}", "\u{df}\u{c9}"].into_iter().enumerate() {
        assert_eq!(read_all(&mut volume, &format!("/{name}")), [index as u8], "{name}");
    }
    volume.create_dir("/Folder").unwrap();
    volume.create_dir("/folder/Inside").unwrap();
    volume.write("/FOLDER/INSIDE/deep", b"x", replace).unwrap();
    assert_eq!(volume.real_name("/folder/inside/DEEP").unwrap(), "/Folder/Inside/deep");
    assert_eq!(volume.real_name("/").unwrap(), "/");
    volume.remove("/\u{c9}").unwrap();
    assert!(volume.metadata("/\u{e8}").is_ok() && volume.metadata("/\u{e9}").is_err());
    let count = volume.list("/").unwrap().len();
    assert_eq!(count, 5 + 5 + 1);
    unmount(volume);
}

#[test]
fn things_are_renamed_moved_and_replaced() {
    let mut volume = mount(new_image(8 * MIB));
    let replace = WriteMode::Replace;
    volume.create_dir("/a").unwrap();
    volume.create_dir("/a/b").unwrap();
    volume.create_dir("/other").unwrap();
    volume.write("/a/b/file", b"contents", replace).unwrap();
    let mine = Access { owner: 7, mode: Access::OWNER_READS | Access::OWNER_WRITES };
    volume.set_access("/a/b/file", mine).unwrap();

    volume.rename("/a/b", "/other/B2").unwrap();
    assert_eq!(volume.metadata("/a/b"), Err(FsError::NotFound));
    assert_eq!(read_all(&mut volume, "/other/b2/file"), b"contents");
    assert_eq!(volume.access("/other/b2/file"), Ok(mine));
    assert_eq!(volume.rename("/other", "/other/b2/deeper"), Err(FsError::IntoItself));
    volume.remove("/a").unwrap();

    // What is replaced keeps its spelling, its owner and its rights. The new
    // contents bring their time along.
    let theirs = Access { owner: 3, mode: 15 };
    volume.write("/Settings.Json", b"old", replace).unwrap();
    volume.set_access("/Settings.Json", theirs).unwrap();
    volume.replace("/other/b2/file", "/settings.json").unwrap();
    let after = volume.metadata("/settings.json").unwrap();
    assert_eq!((after.name.as_str(), after.size, after.modified), ("Settings.Json", 8, Some(CLOCK)));
    assert_eq!(volume.access("/settings.json"), Ok(theirs));
    assert_eq!(volume.metadata("/other/b2/file"), Err(FsError::NotFound));
    // Without a file there it is a renaming.
    volume.replace("/settings.json", "/other/new name").unwrap();
    assert_eq!(volume.metadata("/other/NEW NAME").unwrap().name, "new name");
    assert_eq!(volume.list("/").unwrap().len(), 1);
    let (_, checked) = unmount(volume);
    assert_eq!((checked.files, checked.folders), (1, 2));
}

/// A user without a home folder.
fn user(number: u32) -> Who<'static> {
    Who { user: number, refusal: "it is not his", ..Who::SYSTEM }
}

#[test]
fn rights_go_by_the_owner_and_by_the_way() {
    let mut volume = mount(new_image(8 * MIB));
    let (reads, writes) = (Access::OWNER_READS, Access::OWNER_WRITES);
    let both = |read, write, is_his| Ok(Some(Rights { read, write, is_his }));
    let thing = |volume: &mut Duff<MemoryDisk>, path: &str, who: &Who<'_>| volume.rights(path, who).map(|reach| reach.thing);
    volume.create_dir("/home").unwrap();
    volume.set_access("/home", Access { owner: 5, mode: reads | writes }).unwrap();
    // What is new gets the rights of its folder.
    volume.write("/home/mine", b"x", WriteMode::Replace).unwrap();
    assert_eq!(volume.access("/home/mine"), Ok(Access { owner: 5, mode: reads | writes }));
    volume.set_access("/home/mine", Access { owner: 5, mode: reads | Access::OTHERS_READ | Access::OTHERS_WRITE }).unwrap();
    assert_eq!(thing(&mut volume, "/home/mine", &Who::SYSTEM), both(true, true, false));
    assert_eq!(thing(&mut volume, "/home/mine", &user(5)), both(true, false, true));
    // Everybody could, but not everybody gets there, or hears what is there.
    assert_eq!(thing(&mut volume, "/home/mine", &user(6)), both(false, false, false));
    assert_eq!(thing(&mut volume, "/home/nothing", &user(6)), both(false, false, false));
    assert_eq!(thing(&mut volume, "/home/nothing", &user(5)), Ok(None));
    assert_eq!(thing(&mut volume, "/home/nothing/at all", &user(5)), Err(FsError::NotFound));
    assert_eq!(thing(&mut volume, "/home", &user(6)), both(false, false, false));
    volume.set_access("/home", Access { owner: 5, mode: 0xFFF7 & !writes }).unwrap();
    assert_eq!(volume.access("/home"), Ok(Access { owner: 5, mode: reads | Access::OTHERS_READ }));
    assert_eq!(thing(&mut volume, "/home/mine", &user(6)), both(true, true, false));
    assert_eq!(thing(&mut volume, "/", &user(6)), both(true, true, false));
    volume.set_access("/", Access { owner: 0, mode: reads | writes }).unwrap();
    assert_eq!(thing(&mut volume, "/home/mine", &user(6)), both(false, false, false));
    let at_home = Who { home: Some("/Home"), ..user(6) };
    assert_eq!(thing(&mut volume, "/home/mine", &at_home), both(true, false, true));
    // He sees that he has a home, too, though nobody else sees what is beside it.
    assert_eq!(ask(&mut volume, &at_home, "/home", Want::See), Ok(()));
    assert_eq!(ask(&mut volume, &at_home, "/home", Want::Change), Err(FsError::NotAllowed("it is not his")));
    assert_eq!(ask(&mut volume, &at_home, "/other", Want::See), Err(FsError::NotAllowed("it is not his")));
    let (image, _) = unmount(volume);
    assert_eq!(mount(image).access("/"), Ok(Access { owner: 0, mode: reads | writes }));
}

/// What each call of a program asks for before it does anything.
#[test]
fn nobody_does_what_the_rights_do_not_allow() {
    let mut volume = mount(new_image(8 * MIB));
    let set = |volume: &mut Duff<MemoryDisk>, path: &str, owner, mode| volume.set_access(path, Access { owner, mode }).unwrap();
    for folder in ["/open", "/open/closed", "/open/to read"] {
        volume.create_dir(folder).unwrap();
    }
    for file in ["/open/of anna", "/open/protected", "/open/closed/in it", "/open/to read/in it"] {
        volume.write(file, b"x", WriteMode::Replace).unwrap();
        set(&mut volume, file, 1, 15);
    }
    set(&mut volume, "/open/of anna", 1, 7);
    set(&mut volume, "/open/protected", 1, 5);
    set(&mut volume, "/open/closed", 1, 3);
    set(&mut volume, "/open/to read", 1, 7);
    let (anna, bruno) = (user(1), user(2));
    let elevated = Who { is_administrator: true, ..bruno };
    let not_his = Err(FsError::NotAllowed("it is not his"));
    let protected = Err(FsError::NotAllowed(words::PROTECTED));
    use Want::{Change, Read, See, Write};
    let expected = [
        ("/", [See, Read, Change], [Ok(()), Ok(()), Ok(())], [Ok(()), Ok(()), Ok(())]),
        ("/open/of anna", [Read, Write, Change], [Ok(()), Ok(()), Ok(())], [Ok(()), not_his, Ok(())]),
        ("/open/protected", [Read, Write, Change], [Ok(()), protected, Ok(())], [Ok(()), not_his, Ok(())]),
        ("/open/new", [Write, Change, Change], [Ok(()), Ok(()), Ok(())], [Ok(()), Ok(()), Ok(())]),
        ("/open/closed", [See, Read, Write], [Ok(()), Ok(()), Ok(())], [Ok(()), not_his, not_his]),
        ("/open/closed/in it", [See, Read, Write], [Ok(()), Ok(()), Ok(())], [not_his, not_his, not_his]),
        ("/open/closed/new", [Read, Write, Change], [Err(FsError::NotFound), Ok(()), Ok(())], [not_his, not_his, not_his]),
        ("/open/to read/in it", [Read, Write, Change], [Ok(()), Ok(()), Ok(())], [Ok(()), Ok(()), not_his]),
        ("/open/nowhere/new", [See, Write, Change], [Err(FsError::NotFound); 3], [Err(FsError::NotFound); 3]),
    ];
    for (path, wants, for_anna, for_bruno) in expected {
        for (index, want) in wants.into_iter().enumerate() {
            assert_eq!(ask(&mut volume, &anna, path, want), for_anna[index], "Anna, {want:?} {path}");
            assert_eq!(ask(&mut volume, &bruno, path, want), for_bruno[index], "Bruno, {want:?} {path}");
            assert_eq!(ask(&mut volume, &Who::SYSTEM, path, want), Ok(()), "the system, {want:?} {path}");
            let said = ask(&mut volume, &elevated, path, want);
            assert!(matches!(said, Ok(()) | Err(FsError::NotFound)), "an administrator, {want:?} {path}: {said:?}");
        }
    }
    // He is not held back by the others, but by himself: that is what he has protected it for.
    let elevated = Who { is_administrator: true, ..anna };
    assert_eq!(ask(&mut volume, &elevated, "/open/protected", Write), protected);
}

/// In a folder that is open to everybody, as /tmp is: whoever may take a file from there does
/// not get to see by that what is in it.
#[test]
fn a_closed_file_is_not_read_by_taking_it_elsewhere() {
    let mut volume = mount(new_image(8 * MIB));
    for folder in ["/tmp", "/tmp/bag", "/tmp/bag/deeper", "/tmp/of bruno", "/Users", "/Users/bruno", "/bin", "/tmp/shut"] {
        volume.create_dir(folder).unwrap();
        volume.set_access(folder, Access { owner: 1, mode: 15 }).unwrap();
    }
    for (file, owner, mode) in [
        ("/tmp/closed", 1, 3),
        ("/tmp/open", 1, 7),
        ("/tmp/bag/open", 1, 15),
        ("/tmp/bag/deeper/closed", 1, 3),
        ("/tmp/mine", 2, 15),
        ("/tmp/shut/closed", 1, 3),
        ("/tmp/to write", 1, 9),
        ("/Users/bruno/mine", 2, 15),
        ("/Users/bruno/of anna", 1, 3),
    ] {
        volume.write(file, b"x", WriteMode::Replace).unwrap();
        volume.set_access(file, Access { owner, mode }).unwrap();
    }
    volume.set_access("/tmp/shut", Access { owner: 2, mode: 2 }).unwrap();
    let bruno = Who { home: Some("/Users/bruno"), bin: Some("/bin"), ..user(2) };
    let elevated = Who { is_administrator: true, ..bruno };
    let not_his = Err(FsError::NotAllowed("it is not his"));
    let cases = [
        // To another place where it has its own rights it can go, as from any folder.
        ("/tmp/closed", "/tmp/of bruno/x", false, Ok(())),
        ("/tmp/bag", "/tmp/of bruno/x", false, Ok(())),
        // What is there is his, so it cannot come there; nor by way of a folder.
        ("/tmp/closed", "/users/BRUNO/x", false, not_his),
        ("/tmp/closed", "/bin/x", false, not_his),
        ("/tmp/bag", "/Users/bruno/x", false, not_his),
        ("/tmp/bag/open", "/Users/bruno/x", false, Ok(())),
        ("/tmp/open", "/Users/bruno/x", false, Ok(())),
        ("/tmp/open", "/bin/x", false, Ok(())),
        // He has closed it to himself. Before he takes it home he has to look what is in it.
        ("/tmp/shut", "/Users/bruno/x", false, Err(FsError::NotAllowed(words::PROTECTED))),
        // The rights of the other file would be those of this one.
        ("/tmp/closed", "/tmp/mine", true, not_his),
        ("/tmp/to write", "/tmp/mine", true, not_his),
        ("/tmp/open", "/tmp/mine", true, Ok(())),
        ("/tmp/mine", "/tmp/open", true, not_his),
        ("/tmp/mine", "/tmp/to write", true, Ok(())),
        ("/tmp/closed", "/tmp/nothing", true, Ok(())),
        // Between his own places, and out of them, it is his already.
        ("/Users/bruno/of anna", "/bin/x", false, Ok(())),
        ("/Users/bruno/of anna", "/tmp/x", false, Ok(())),
        ("/Users/bruno/of anna", "/Users/bruno/mine", true, Ok(())),
        ("/tmp/nothing", "/Users/bruno/x", false, Err(FsError::NotFound)),
        ("/tmp/open", "/nowhere/x", false, Err(FsError::NotFound)),
        ("/", "/Users/bruno/x", false, Err(FsError::RootFolder)),
    ];
    for (from, to, replacing, expected) in cases {
        assert_eq!(ask_to_take(&mut volume, &bruno, from, to, replacing), expected, "{from} to {to}");
        let said = ask_to_take(&mut volume, &elevated, from, to, replacing);
        assert!(matches!(said, Ok(()) | Err(FsError::NotFound | FsError::RootFolder)), "an administrator, {from} to {to}: {said:?}");
        assert_eq!(ask_to_take(&mut volume, &Who::SYSTEM, from, to, replacing), Ok(()));
    }
}

#[test]
fn a_new_thing_is_of_whoever_makes_it() {
    let mut volume = mount(new_image(8 * MIB));
    volume.create_dir("/shared").unwrap();
    let theirs = Access { owner: 1, mode: 7 };
    volume.set_access("/shared", theirs).unwrap();
    volume.set_maker(Some(2));
    volume.write("/shared/of bruno", b"one", WriteMode::Replace).unwrap();
    volume.create_dir("/shared/folder").unwrap();
    volume.write("/shared/of bruno", b"two", WriteMode::Append).unwrap();
    volume.set_maker(None);
    volume.write("/shared/for anna", b"x", WriteMode::Replace).unwrap();
    for (path, owner) in [("of bruno", 2), ("folder", 2), ("for anna", 1)] {
        assert_eq!(volume.access(&format!("/shared/{path}")), Ok(Access { owner, mode: 7 }), "{path}");
    }
    // Writing it anew and taking it elsewhere change nothing about it, and what comes in the
    // place of another file is that one from then on.
    volume.set_maker(Some(3));
    volume.write("/shared/of bruno", &[7; 100_000], WriteMode::Replace).unwrap();
    volume.write("/shared/of bruno", b"short", WriteMode::Replace).unwrap();
    volume.rename("/shared/of bruno", "/elsewhere").unwrap();
    assert_eq!(volume.access("/elsewhere"), Ok(Access { owner: 2, mode: 7 }));
    volume.replace("/elsewhere", "/shared/for anna").unwrap();
    assert_eq!(volume.access("/shared/for anna"), Ok(theirs));
    unmount(volume);
}

// --- Bytes anywhere, and other lengths ------------------------------------------

#[test]
fn bytes_can_be_written_anywhere_and_files_get_any_length() {
    let mut volume = mount(new_image(8 * MIB));
    places_and_lengths(&mut volume, &[SECTOR_SIZE, BLOCK]);
    // More than goes to the disk with one request.
    places_and_lengths(&mut volume, &[70_000]);
    volume.write("/file.txt", &[7; 1000], WriteMode::Replace).unwrap();
    what_does_not_fit(&mut volume);
    a_gap_that_is_too_large(&mut volume);
    let (_, checked) = unmount(volume);
    assert_eq!(checked.files, 1);
}

#[test]
fn a_file_that_is_changed_in_the_middle_is_as_large_as_before() {
    let mut rng = Rng::new(77);
    let mut volume = mount(new_image(16 * MIB));
    let mut contents = rng.bytes(3_000_000);
    volume.write("/file", &contents, WriteMode::Replace).unwrap();
    volume.write("/other", &contents, WriteMode::Replace).unwrap();
    volume.sync().unwrap();
    let free = volume.info().unwrap().free_bytes;
    // From here to there in steps of a block: that stays in one piece, or nearly.
    for at in (0..3_000_000).step_by(BLOCK) {
        let data = rng.bytes(BLOCK.min(contents.len() - at));
        volume.write_at("/file", at as u64, &data).unwrap();
        put_at(&mut contents, at, &data);
    }
    let runs = volume.runs("/file").unwrap().len();
    assert!(runs < 10, "{runs} pieces");
    // At random places it falls into very many, and extent blocks come and go.
    let mut pieces = 0;
    for round in 0..3000 {
        let at = rng.below(contents.len());
        let most = if round % 100 == 0 { 30_000 } else { 3000 };
        let length = 1 + rng.below(most.min(contents.len() - at));
        let data = rng.bytes(length);
        volume.write_at("/file", at as u64, &data).unwrap();
        put_at(&mut contents, at, &data);
        pieces = pieces.max(volume.runs("/file").unwrap().len());
    }
    assert!(pieces > 14 + 509, "only {pieces} pieces");
    assert!(read_all(&mut volume, "/file") == contents);
    volume.set_len("/file", 2_000_000).unwrap();
    volume.set_len("/file", 3_000_000).unwrap();
    contents[2_000_000..].fill(0);
    assert!(read_all(&mut volume, "/file") == contents);
    // The extent blocks are what it has more than before.
    let now = volume.info().unwrap().free_bytes;
    assert!(free - now <= 2 * BLOCK as u64 && now <= free, "{} bytes more", free - now);
    volume.remove("/other").unwrap();
    unmount(volume);
}

#[test]
fn to_change_a_file_in_the_middle_takes_room_for_the_old_and_the_new() {
    let mut volume = mount(new_image(8 * MIB));
    volume.write("/file", &[1; 5 * BLOCK], WriteMode::Replace).unwrap();
    let free = volume.info().unwrap().free_bytes;
    volume.set_len("/filler", 0).unwrap_err();
    volume.write("/filler", b"", WriteMode::Replace).unwrap();
    volume.set_len("/filler", free - 2 * BLOCK as u64).unwrap();
    volume.write_at("/file", 100, &[2; 2 * BLOCK - 100]).unwrap();
    assert_eq!(volume.write_at("/file", 100, &[3; 2 * BLOCK]), Err(FsError::NoSpace));
    // Less of a file takes no room, however full the volume is.
    volume.write_at("/filler", free - 2 * BLOCK as u64, &[4; 2 * BLOCK]).unwrap();
    assert_eq!(volume.info().unwrap().free_bytes, 0);
    assert_eq!(volume.write_at("/file", 0, b"x"), Err(FsError::NoSpace));
    volume.set_len("/file", 5000).unwrap();
    let mut contents = [2; 5000];
    contents[..100].fill(1);
    assert!(read_all(&mut volume, "/file") == contents);
    unmount(volume);
}

#[test]
fn the_time_of_a_change_can_be_said() {
    let mut volume = mount(new_image(8 * MIB));
    volume.create_dir("/folder").unwrap();
    volume.write("/folder/file", b"x", WriteMode::Replace).unwrap();
    for (year, second) in [(1601, 1), (1969, 59), (2026, 30), (9999, 59)] {
        let time = Timestamp { year, month: 2, day: 28, hour: 23, minute: 59, second };
        for path in ["/folder", "/folder/file"] {
            volume.set_modified(path, time).unwrap();
            assert_eq!(volume.metadata(path).unwrap().modified, Some(time));
        }
        let (image, _) = unmount(volume);
        volume = mount(image);
        assert_eq!(volume.metadata("/folder").unwrap().modified, Some(time));
    }
    // Whoever changes the file afterwards says so with it.
    volume.write_at("/folder/file", 0, b"y").unwrap();
    assert_eq!(volume.metadata("/folder/file").unwrap().modified, Some(CLOCK));
    unmount(volume);
}

// --- Bytes in place -------------------------------------------------------------

#[test]
fn bytes_are_found_and_changed_where_they_are() {
    let mut rng = Rng::new(105);
    let mut volume = mount(new_image(8 * MIB));
    let mut contents = rng.bytes(60_000);
    // Two files that grow in turns lie in many pieces.
    for piece in contents.chunks(5000) {
        volume.write("/file.bin", piece, WriteMode::Append).unwrap();
        volume.write("/other.bin", piece, WriteMode::Append).unwrap();
    }
    let other = contents.clone();
    let runs = volume.runs("/FILE.bin").unwrap();
    assert!(runs.len() > 10, "{runs:?}");
    let (mut image, _) = unmount(volume);
    for round in 0..200 {
        assert!(bytes_at(&runs, &image, contents.len()) == contents, "round {round}");
        let offset = rng.below(contents.len());
        let length = rng.below((contents.len() - offset).min(9000)) + 1;
        let data = rng.bytes(length);
        let mut volume = mount(image.clone());
        volume.overwrite("/file.bin", offset as u64, &data).unwrap();
        contents[offset..offset + length].copy_from_slice(&data);
        assert!(read_all(&mut volume, "/file.bin") == contents, "round {round}");
        assert_eq!(volume.health(), Health { read_only: None, marked: false, unsynced: true });
        let disk = {
            volume.sync().unwrap();
            volume.into_device()
        };
        // Nothing but the sectors with those bytes is different.
        let before = image;
        image = disk.into_vec();
        let touched: Vec<u64> = runs
            .iter()
            .flat_map(|&(first, count)| first..first + count as u64)
            .enumerate()
            .filter(|(index, _)| (index + 1) * SECTOR_SIZE > offset && index * SECTOR_SIZE < offset + length)
            .map(|(_, sector)| sector)
            .collect();
        for (sector, (old, new)) in before.chunks(SECTOR_SIZE).zip(image.chunks(SECTOR_SIZE)).enumerate() {
            assert!(old == new || touched.contains(&(sector as u64)), "sector {sector} changed");
        }
    }

    let mut volume = mount(image);
    for (path, offset, length, error) in [
        ("/file.bin", 59_999, 2, FsError::BeyondEnd),
        ("/file.bin", 60_001, 0, FsError::BeyondEnd),
        ("/file.bin", u64::MAX, 1, FsError::BeyondEnd),
        ("/nothing", 0, 1, FsError::NotFound),
        ("/", 0, 1, FsError::IsAFolder),
    ] {
        assert_eq!(volume.overwrite(path, offset, &vec![1; length]), Err(error), "{path} at {offset}");
    }
    assert_eq!(volume.overwrite("/file.bin", 60_000, b""), Ok(()));
    assert!(!volume.health().unsynced, "nothing was written");
    assert!(read_all(&mut volume, "/file.bin") == contents);
    assert!(read_all(&mut volume, "/other.bin") == other);

    // More than goes into one request, from any place to any other.
    let mut large = rng.bytes(500_000);
    volume.write("/large.bin", &large, WriteMode::Replace).unwrap();
    for _ in 0..60 {
        let offset = rng.below(large.len());
        let length = rng.below(large.len() - offset) + 1;
        let (offset, length) = if rng.chance(30) { (offset / 512 * 512, length) } else { (offset, length) };
        let data = rng.bytes(length);
        volume.overwrite("/large.bin", offset as u64, &data).unwrap();
        large[offset..offset + length].copy_from_slice(&data);
        assert!(read_all(&mut volume, "/large.bin") == large, "{length} bytes at {offset}");
    }
    unmount(volume);
}

#[test]
fn somebody_who_knows_where_a_file_is_can_write_to_it() {
    // As the log of the system does, and the report of a panic.
    let mut volume = mount(new_image(8 * MIB));
    volume.write("/before", b"something", WriteMode::Replace).unwrap();
    volume.create_contiguous("/log.bin", 100_001).unwrap();
    assert_eq!(read_all(&mut volume, "/log.bin"), vec![0; 100_001]);
    let runs = volume.runs("/log.bin").unwrap();
    assert_eq!((runs.len(), runs[0].1), (1, 196));
    // Nothing was synced. The bytes on the disk change without the driver, and
    // the power goes.
    let mut disk = volume.into_device();
    disk.write(runs[0].0 + 5, &[0xAA; 1024]).unwrap();
    let mut volume = Duff::mount(disk, clock).unwrap();
    let mut expected = vec![0; 100_001];
    expected[5 * 512..7 * 512].fill(0xAA);
    assert!(read_all(&mut volume, "/log.bin") == expected);
    assert_eq!(volume.replayed(), 0);

    // A file that is changed while the journal knows its old contents.
    volume.write("/log.bin", &[0x55; 5000], WriteMode::Append).unwrap();
    volume.sync().unwrap();
    volume.overwrite("/log.bin", 100_500, &[0x66; 100]).unwrap();
    let mut volume = Duff::mount(volume.into_device(), clock).unwrap();
    expected.extend([0x55; 5000]);
    expected[100_500..100_600].fill(0x66);
    assert!(read_all(&mut volume, "/log.bin") == expected);
    unmount(volume);
}

#[test]
fn a_file_can_be_made_in_one_piece() {
    let mut volume = mount(new_image(8 * MIB));
    // Every second one of the free blocks is taken but for 48 at the end, and nobody gets eight
    // of these.
    let free = |volume: &mut Duff<MemoryDisk>| volume.info().unwrap().free_bytes as usize / BLOCK;
    while free(&mut volume) > 41 {
        volume.write("/a", &[1; BLOCK], WriteMode::Append).unwrap();
        volume.write("/b", &[2; BLOCK], WriteMode::Append).unwrap();
    }
    volume.remove("/a").unwrap();
    assert!(free(&mut volume) > 700);
    assert_eq!(volume.create_contiguous("/new", 50 * BLOCK as u32), Err(FsError::NoSpace));
    volume.create_contiguous("/new", 30 * BLOCK as u32 - 5).unwrap();
    assert_eq!(volume.runs("/new").unwrap().len(), 1);
    // The place of what was just removed is found, though it had to wait.
    volume.remove("/new").unwrap();
    volume.create_contiguous("/again", 35 * BLOCK as u32).unwrap();
    assert_eq!(read_all(&mut volume, "/again"), vec![0; 35 * BLOCK]);
    volume.create_contiguous("/nothing", 0).unwrap();
    assert_eq!(volume.runs("/nothing"), Ok(Vec::new()));
    unmount(volume);
}

// --- Much of everything ------------------------------------------------------------

#[test]
fn a_full_volume_says_so_and_goes_on() {
    let mut rng = Rng::new(106);
    let mut volume = mount(new_image(8 * MIB));
    let mut model = Tree::new();
    volume.create_dir("/folder").unwrap();
    model.insert("/folder".into(), ("folder".into(), Node::Folder));
    let (mut full, mut filled) = (0, 0);
    for round in 0..3000 {
        let name = format!("{}", rng.below(60));
        let (path, key) = (format!("/folder/{name}"), format!("/folder/{name}"));
        let length = rng.below(400_000);
        let data = rng.bytes(length);
        let mode = if rng.chance(70) { WriteMode::Replace } else { WriteMode::Append };
        match volume.write(&path, &data, mode) {
            Ok(()) => {
                let (_, node) = model.entry(key).or_insert((name, Node::File(Vec::new())));
                let Node::File(contents) = node else { unreachable!() };
                if mode == WriteMode::Replace {
                    contents.clear();
                }
                contents.extend(data);
            }
            Err(FsError::NoSpace) => {
                full += 1;
                if full % 20 == 0 {
                    // The very last blocks can be used, one by one.
                    let mut contents = Vec::new();
                    while volume.write("/last", &[round as u8; BLOCK], WriteMode::Append).is_ok() {
                        contents.extend([round as u8; BLOCK]);
                    }
                    // One is left if the next piece takes a block of extents.
                    assert!(volume.info().unwrap().free_bytes <= BLOCK as u64);
                    // In a full volume something can be made that takes none.
                    volume.write("/empty", b"", WriteMode::Replace).unwrap();
                    volume.rename("/empty", "/folder/empty").unwrap();
                    volume.remove("/folder/empty").unwrap();
                    // There may have been no block left at all.
                    if !contents.is_empty() {
                        filled += 1;
                        assert!(read_all(&mut volume, "/last") == contents);
                        volume.remove("/last").unwrap();
                    }
                    assert!(driver_tree(&mut volume) == model, "round {round}");
                }
                // Room for more.
                for _ in 0..5 {
                    let key = format!("/folder/{}", rng.below(60));
                    assert_eq!(volume.remove(&key).is_ok(), model.remove(&key).is_some());
                }
            }
            Err(error) => panic!("round {round}: {error}"),
        }
    }
    assert!(full > 300 && filled > 12, "only {full} times full, {filled} to the last block");
    assert!(driver_tree(&mut volume) == model);
    unmount(volume);
}

#[test]
fn every_node_can_be_used() {
    let files = |volume: &mut Duff<MemoryDisk>| volume.info().unwrap().files;
    let mut volume = mount(new_image(8 * MIB));
    assert_eq!(files(&mut volume), Some(FileCount { there: 0, most: 508 }));
    assert_eq!(sectors_for(508) * SECTOR_SIZE as u64, 8 * MIB);
    assert_eq!(sectors_for(509) * SECTOR_SIZE as u64, 8 * MIB + 4 * BLOCK as u64);
    for index in 0..508 {
        volume.write(&format!("/{index}"), b"", WriteMode::Replace).unwrap();
    }
    assert_eq!(volume.write("/one more", b"x", WriteMode::Replace), Err(FsError::TooManyFiles));
    assert_eq!(volume.create_dir("/one more"), Err(FsError::TooManyFiles));
    assert_eq!(files(&mut volume), Some(FileCount { there: 508, most: 508 }));
    // There is much room left, which is why it has an error of its own.
    assert!(volume.info().unwrap().free_bytes > 6 * MIB);
    volume.write("/17", b"longer", WriteMode::Append).unwrap();
    volume.remove("/400").unwrap();
    assert_eq!(files(&mut volume), Some(FileCount { there: 507, most: 508 }));
    volume.create_dir("/one more").unwrap();
    assert_eq!(volume.create_dir("/and another"), Err(FsError::TooManyFiles));
    let (image, checked) = unmount(volume);
    assert_eq!((checked.files, checked.folders), (507, 1));
    assert_eq!(mount(image).list("/").unwrap().len(), 508);
}

#[test]
fn a_file_can_be_in_very_many_pieces() {
    let mut volume = mount(new_image(86 * MIB));
    let mut rng = Rng::new(107);
    // More pieces than a record has room for, and enough for several blocks of
    // extents.
    const PIECES: usize = 3000;
    let filler = volume.info().unwrap().free_bytes - (2 * PIECES as u64 + 40) * BLOCK as u64;
    volume.create_contiguous("/filler", filler as u32).unwrap();
    let grown = rng.bytes(PIECES * BLOCK);
    for piece in grown.chunks(BLOCK) {
        volume.write("/grown", piece, WriteMode::Append).unwrap();
        volume.write("/gaps", &[7; BLOCK], WriteMode::Append).unwrap();
    }
    assert!(volume.runs("/grown").unwrap().len() > PIECES - 50);
    assert!(read_all(&mut volume, "/grown") == grown);
    volume.remove("/gaps").unwrap();

    // One write that goes into all the gaps.
    let scattered = rng.bytes(PIECES * BLOCK - 100);
    volume.write("/scattered", &scattered, WriteMode::Replace).unwrap();
    assert!(volume.runs("/scattered").unwrap().len() > PIECES - 50);
    volume.sync().unwrap();
    let (image, checked) = {
        let mut volume = Duff::mount(volume.into_device(), clock).unwrap();
        assert!(read_all(&mut volume, "/scattered") == scattered);
        unmount(volume)
    };
    assert!(checked.most_extents > PIECES - 50 && checked.extent_blocks >= 12, "{}", checked.most_extents);

    let mut volume = mount(image);
    // In the middle, and across many of the pieces.
    let mut buffer = vec![0; 100_000];
    assert_eq!(volume.read_at("/scattered", 7_000_001, &mut buffer), Ok(100_000));
    assert!(buffer == scattered[7_000_001..7_100_001]);
    volume.write("/scattered", &scattered[..5000], WriteMode::Replace).unwrap();
    volume.remove("/grown").unwrap();
    assert!(read_all(&mut volume, "/scattered") == scattered[..5000]);
    let (_, checked) = unmount(volume);
    assert_eq!((checked.files, checked.extent_blocks), (2, 0));
}

#[test]
fn very_many_files_in_one_folder() {
    const FILES: usize = 12_000;
    let mut disk = SparseDisk::new(1024 * MIB, 512);
    format(&mut disk, &FORMAT, &mut |_, _| {}).unwrap();
    let mut volume = Duff::mount(disk, clock).unwrap();
    volume.create_dir("/many").unwrap();
    for index in 0..FILES {
        volume.write(&format!("/many/File {index}.txt"), index.to_string().as_bytes(), WriteMode::Replace).unwrap();
    }
    let mut names: Vec<String> = volume.list("/many").unwrap().into_iter().map(|entry| entry.name).collect();
    names.sort();
    let mut expected: Vec<String> = (0..FILES).map(|index| format!("File {index}.txt")).collect();
    expected.sort();
    assert!(names == expected);
    for index in (0..FILES).step_by(7) {
        let path = format!("/many/FILE {index}.TXT");
        assert_eq!(read_all(&mut volume, &path), index.to_string().as_bytes());
        volume.remove(&path).unwrap();
    }
    // Their places are taken again before the folder grows.
    let blocks = volume.info().unwrap().free_bytes;
    for index in (0..FILES).step_by(7) {
        volume.write(&format!("/many/again {index}"), b"", WriteMode::Replace).unwrap();
    }
    assert_eq!(volume.info().unwrap().free_bytes, blocks);

    // One folder in the other.
    let mut path = String::new();
    for depth in 0..200 {
        path.push_str(&format!("/{depth}"));
        volume.create_dir(&path).unwrap();
    }
    volume.write(&format!("{path}/file"), b"deep", WriteMode::Replace).unwrap();
    assert_eq!(volume.rename("/0", &format!("{path}/0")), Err(FsError::IntoItself));
    volume.rename("/0/1", "/one").unwrap();
    assert_eq!(read_all(&mut volume, &format!("{}/file", path.replacen("/0/1", "/one", 1))), b"deep");
    let free = volume.info().unwrap().free_bytes / BLOCK as u64;
    volume.unmount().unwrap();
    let disk = volume.into_device();
    let checked = check(&|number| {
        let mut block = [0; BLOCK];
        disk.get(number as u64 * BLOCK as u64, &mut block);
        block
    })
    .unwrap();
    assert_eq!((checked.files, checked.folders), (FILES + 1, 201));
    assert_eq!((checked.free_blocks - BLOCKS_ASIDE) as u64, free);
}

// --- Disks that fail ----------------------------------------------------------------

/// A few things to do with a volume, and what a tree holds afterwards. Each
/// of them changes something.
type Step = (&'static str, fn(&mut dyn FileSystem) -> Result<(), FsError>, fn(&mut Tree));

fn put(tree: &mut Tree, path: &str, contents: &[u8]) {
    let name = path.rsplit('/').next().unwrap().to_string();
    tree.insert(path.to_lowercase(), (name, Node::File(contents.to_vec())));
}

const STEPS: [Step; 12] = [
    ("make a folder", |volume| volume.create_dir("/New"), |tree| {
        tree.insert("/new".into(), ("New".into(), Node::Folder));
    }),
    ("write", |volume| volume.write("/New/a", &[1; 9000], WriteMode::Replace), |tree| put(tree, "/New/a", &[1; 9000])),
    ("sync", |volume| volume.sync(), |_| {}),
    ("append", |volume| volume.write("/New/a", &[2; 9000], WriteMode::Append), |tree| {
        put(tree, "/New/a", &[[1; 9000], [2; 9000]].concat());
    }),
    ("write anew", |volume| volume.write("/old", &[3; 100], WriteMode::Replace), |tree| put(tree, "/old", &[3; 100])),
    ("overwrite", |volume| volume.overwrite("/New/a", 8000, &[4; 2000]), |tree| {
        put(tree, "/New/a", &[&[1; 8000][..], &[4; 2000], &[2; 8000]].concat());
    }),
    ("rename", |volume| volume.rename("/New/a", "/b"), |tree| {
        let (_, node) = tree.remove("/new/a").unwrap();
        tree.insert("/b".into(), ("b".into(), node));
    }),
    ("settle", |volume| volume.settle(), |_| {}),
    ("replace", |volume| volume.replace("/old", "/b"), |tree| {
        let (_, node) = tree.remove("/old").unwrap();
        tree.insert("/b".into(), ("b".into(), node));
    }),
    ("make in one piece", |volume| volume.create_contiguous("/log", 70_000), |tree| put(tree, "/log", &[0; 70_000])),
    ("remove", |volume| volume.remove("/New"), |tree| drop(tree.remove("/new"))),
    ("settle again", |volume| volume.settle(), |_| {}),
];

#[test]
fn a_request_that_fails_harms_nothing() {
    // The volume was not unmounted, so that the first requests complete what
    // the journal has.
    let mut volume = mount(new_image(8 * MIB));
    volume.write("/old", b"old contents", WriteMode::Replace).unwrap();
    volume.write("/before", &[9; 30_000], WriteMode::Replace).unwrap();
    volume.sync().unwrap();
    let before = driver_tree(&mut volume);
    let base = volume.into_device().into_vec();
    let expected = STEPS.iter().fold(before, |mut tree, (_, _, imagine)| {
        imagine(&mut tree);
        tree
    });

    // Every request there is, and the ways in which it can fail.
    let mut failed = 0;
    for position in 0.. {
        let mut reached = false;
        for (carried_out, error) in [(false, BlockError::DeviceError), (true, BlockError::Timeout)] {
            let countdown = Rc::new(Cell::new(Some(position)));
            let disk = || GlitchDisk {
                inner: MemoryDisk::from_vec(base.clone()),
                countdown: countdown.clone(),
                error,
                carried_out,
                flushes_too: true,
            };
            let case = format!("request {position}, {error}, carried out: {carried_out}");
            // Where the mount fails, or could not read everything, there is
            // another one.
            let mut volume = match Duff::mount(disk(), clock) {
                Ok(volume) if volume.health().read_only != Some("a part of the journal cannot be read")
                    && volume.health().read_only != Some("a part of the volume cannot be read") => volume,
                Ok(volume) => {
                    let disk = volume.into_device();
                    assert_eq!((disk.inner.writes, disk.countdown.get()), (0, None), "{case}");
                    Duff::mount(disk, clock).unwrap()
                }
                Err(found) => {
                    assert_eq!(found, FsError::Disk(error), "{case}");
                    Duff::mount(disk(), clock).unwrap()
                }
            };
            for (name, step, _) in &STEPS {
                let earlier = countdown.replace(None);
                let held = driver_tree(&mut volume);
                countdown.set(earlier);
                if let Err(found) = step(&mut volume) {
                    failed += 1;
                    assert_eq!((found, countdown.get()), (FsError::Disk(error), None), "{name}, {case}");
                    // Only what is changed in place may be half done.
                    assert!(driver_tree(&mut volume) == held || *name == "overwrite", "{name}, {case}");
                    // The second attempt is a new one.
                    step(&mut volume).unwrap_or_else(|error| panic!("{name}, {case}: {error}"));
                }
            }
            reached |= countdown.replace(None).is_none();
            assert_eq!(volume.health(), Health { read_only: None, marked: false, unsynced: false }, "{case}");
            assert!(driver_tree(&mut volume) == expected, "{case}");
            let image = volume.into_device().inner.into_vec();
            check_image(&image).unwrap_or_else(|error| panic!("{case}: {error}"));
            assert!(driver_tree(&mut mount(image)) == expected, "{case}");
        }
        if !reached {
            assert!(position > 50, "only {position} requests");
            break;
        }
    }
    assert!(failed > 50, "only {failed} operations have failed");
}

#[test]
fn a_disk_that_cannot_be_written_to_can_be_read() {
    let mut volume = mount(new_image(8 * MIB));
    volume.write("/file", b"contents", WriteMode::Replace).unwrap();
    volume.sync().unwrap();
    let mut disk = volume.into_device();
    disk.fail_with = Some(BlockError::DeviceError);
    assert_eq!(Duff::mount(disk, clock).err(), Some(FsError::Disk(BlockError::DeviceError)));

    /// A disk that has a switch for write protection, and that knows no flush
    /// while it is on.
    struct Protected(MemoryDisk, Rc<Cell<bool>>);
    impl BlockDevice for Protected {
        fn sector_count(&self) -> u64 {
            self.0.sector_count()
        }
        fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
            self.0.read(lba, buffer)
        }
        fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
            if self.1.get() { Err(BlockError::DeviceError) } else { self.0.write(lba, data) }
        }
        fn flush(&mut self) -> Result<(), BlockError> {
            if self.1.get() { Err(BlockError::DeviceError) } else { self.0.flush() }
        }
    }
    let mut volume = mount(new_image(8 * MIB));
    volume.write("/file", b"contents", WriteMode::Replace).unwrap();
    let protected = Rc::new(Cell::new(true));
    let mut volume = Duff::mount(Protected(volume.into_device(), protected.clone()), clock).unwrap();
    // What the journal has is there all the same.
    assert_eq!(read_all(&mut volume, "/file"), b"contents");
    let health = Health { read_only: Some("its disk cannot be written to"), marked: false, unsynced: true };
    assert_eq!(volume.health(), health);
    assert_eq!(volume.remove("/file"), Err(FsError::Disk(BlockError::DeviceError)));
    assert_eq!(volume.sync(), Err(FsError::Disk(BlockError::DeviceError)));
    assert_eq!(read_all(&mut volume, "/file"), b"contents");
    // The switch is moved while the volume is in use, and the next sync that
    // comes by itself completes what was left.
    protected.set(false);
    volume.sync().unwrap();
    assert_eq!(volume.health(), Health { read_only: None, marked: false, unsynced: false });
    volume.remove("/file").unwrap();
    assert_eq!(volume.health(), Health { read_only: None, marked: false, unsynced: true });
    volume.unmount().unwrap();
    assert_eq!(check_image(volume.into_device().0.as_slice()).unwrap().files, 0);
}

// --- Damage ---------------------------------------------------------------------------

/// A volume on which there is something of every kind.
fn volume_with_everything() -> Vec<u8> {
    let mut volume = mount(new_image(8 * MIB));
    let mut rng = Rng::new(108);
    let mut model = Tree::new();
    for _ in 0..150 {
        driver_operation(&mut volume, &mut model, &mut rng);
    }
    for _ in 0..20 {
        volume.write("/in pieces", &[1; BLOCK], WriteMode::Append).unwrap();
        volume.write("/gaps", &[2; BLOCK], WriteMode::Append).unwrap();
    }
    unmount(volume).0
}

fn put_sum(image: &mut [u8], number: u32, place: usize, length: usize) {
    let id: [u8; 16] = image[64..80].try_into().unwrap();
    let sum = duff_check::sum(&id, number, &image[place..place + length]);
    image[place..place + 4].copy_from_slice(&sum.to_le_bytes());
}

#[test]
fn damage_is_noticed_and_nothing_is_changed_any_more() {
    let base = volume_with_everything();
    let checked = check_image(&base).unwrap();
    let whole = driver_tree(&mut mount(base.clone()));
    assert!(checked.an_extent_block.is_some() && checked.folder_blocks.len() > 2);
    // The block map, the node map, the attic, a node, a folder, a list of
    // extents.
    let (&node, &(node_block, node_at)) = checked.nodes.last_key_value().unwrap();
    assert!(node > 2);
    let places = [259, 260, 325, node_block, checked.folder_blocks[2], checked.an_extent_block.unwrap()];
    for (index, block) in places.into_iter().enumerate() {
        let mut image = base.clone();
        image[block as usize * BLOCK + if block == node_block { node_at } else { 0 } + 100] ^= 0x10;
        let mut volume = mount(image);
        // The first three are looked at when the volume is mounted, all else
        // when somebody wants it.
        assert_eq!(volume.needs_check(), index < 3, "block {block}");
        let found = cut::model::try_driver_tree(&mut volume);
        assert_eq!(found.is_err(), index >= 3, "block {block}");
        assert!(found.is_err() || found == Ok(whole.clone()));
        let health = volume.health();
        assert!(health.marked && health.read_only.is_some(), "block {block}: {health:?}");
        // What is right can still be read, and nothing can be changed.
        let mut left = 0;
        for (path, (name, node)) in &whole {
            let Ok(about) = volume.metadata(path) else { continue };
            assert_eq!(about.name, *name);
            let mut data = vec![0; about.size as usize];
            let Node::File(contents) = node else { continue };
            if volume.read_at(path, 0, &mut data).is_ok() {
                assert!(data == *contents, "{path}");
                left += 1;
            }
        }
        let files = whole.values().filter(|(_, node)| *node != Node::Folder).count();
        assert!(if index < 3 { left == files } else { left > 0 && left < files }, "block {block}: {left} of {files}");
        // Everything that is entered somewhere is listed, but for what is
        // damaged itself.
        assert!(!volume.list_readable("/").unwrap().entries.is_empty(), "block {block}");
        for _ in 0..2 {
            let refusal = volume.write("/new", b"x", WriteMode::Replace);
            assert!(matches!(refusal, Err(FsError::Corrupt(_))), "{refusal:?}");
            let refusal = volume.overwrite("/in pieces", 0, b"x");
            assert!(matches!(refusal, Err(FsError::Corrupt(_))), "{refusal:?}");
            assert!(matches!(volume.create_dir("/folder"), Err(FsError::Corrupt(_))));
            assert_eq!(volume.sync(), Ok(()));
            assert_eq!(volume.settle(), Ok(()));
            // It is known after the next start as well.
            volume = Duff::mount(volume.into_device(), clock).unwrap();
            assert!(volume.needs_check());
        }
        let image = volume.into_device().into_vec();
        for (number, (old, new)) in base.chunks(BLOCK).zip(image.chunks(BLOCK)).enumerate() {
            assert!(old == new || matches!(number, 1 | 2) || number == block as usize, "block {number} was changed");
        }
    }
}

#[test]
fn a_folder_that_is_longer_than_any_can_be_is_damaged() {
    // A disk that says it has a TiB, and a root folder that takes all of it:
    // nobody may go through that block by block, nor keep a list of it.
    let mut disk = SparseDisk::new(TIB, 512);
    format(&mut disk, &FORMAT, &mut |_, _| {}).unwrap();
    let mut superblock = [0; BLOCK];
    disk.get(0, &mut superblock);
    let field = |at: usize| u32::from_le_bytes(superblock[at..at + 4].try_into().unwrap());
    let (blocks, table, nodes, data) = (field(24), field(52), field(56), field(60));
    let place = table as u64 * BLOCK as u64 + 512;
    let mut with_blocks = |count: u32| {
        let mut node = [0; 512];
        disk.get(place, &mut node);
        node[24..32].copy_from_slice(&(count as u64 * BLOCK as u64).to_le_bytes());
        for (at, value) in [(52, 1), (56, 1), (64, data + 1), (68, count)] {
            node[at..at + 4].copy_from_slice(&u32::to_le_bytes(value));
        }
        let sum = duff_check::sum(&FORMAT.id, 1, &node);
        node[..4].copy_from_slice(&sum.to_le_bytes());
        disk.put(place, &node);
        let mut volume = Duff::mount(disk.clone(), clock).unwrap();
        let first = volume.list("/").err();
        // It is known to be damaged now, and nothing in it is right.
        (first, volume.list_readable("/").map(|listing| listing.entries.len()))
    };
    let most = nodes / 510 + 1;
    let (longer, folder) = (FsError::Corrupt("size of a folder"), FsError::Corrupt("folder"));
    assert_eq!(with_blocks(blocks - data - 2), (Some(longer), Err(longer)));
    assert_eq!(with_blocks(most + 1), (Some(longer), Err(longer)));
    assert_eq!(with_blocks(most), (Some(folder), Err(folder)));
}

/// A disk with a sector that it cannot read until it is written again.
struct Worn {
    disk: MemoryDisk,
    unreadable: Option<u64>,
}

impl Worn {
    fn is_unreadable(&self, lba: u64, bytes: usize) -> bool {
        self.unreadable.is_some_and(|sector| (lba..lba + (bytes / 512) as u64).contains(&sector))
    }
}

impl BlockDevice for Worn {
    fn sector_count(&self) -> u64 {
        self.disk.sector_count()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        if self.is_unreadable(lba, buffer.len()) { Err(BlockError::DeviceError) } else { self.disk.read(lba, buffer) }
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        if self.is_unreadable(lba, data.len()) {
            self.unreadable = None;
        }
        self.disk.write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.disk.flush()
    }
}

#[test]
fn the_copy_of_the_superblock_is_used() {
    let base = volume_with_everything();
    let tree = driver_tree(&mut mount(base.clone()));
    for damage in [vec![0; BLOCK], vec![0xFF; 512]] {
        let mut image = base.clone();
        image[..damage.len()].copy_from_slice(&damage);
        let mut volume = mount(image);
        assert!(volume.superblock_restored());
        assert!(driver_tree(&mut volume) == tree);
        let (image, _) = unmount(volume);
        assert!(image[..BLOCK] == base[..BLOCK]);
        assert!(!mount(image).superblock_restored());
    }
    // The disk cannot read the first one. It is written again.
    let mut disk = Worn { disk: MemoryDisk::from_vec(base.clone()), unreadable: Some(3) };
    let mut volume = Duff::mount(&mut disk, clock).unwrap();
    assert!(volume.superblock_restored() && driver_tree(&mut volume) == tree);
    volume.unmount().unwrap();
    assert!(disk.unreadable.is_none() && disk.disk.as_slice()[..BLOCK] == base[..BLOCK]);
    // The second one is damaged.
    let mut image = base.clone();
    let last = image.len() - BLOCK;
    image[last + 300] = 1;
    let mut volume = mount(image);
    assert!(volume.superblock_restored() && !volume.needs_check());
    assert!(driver_tree(&mut volume) == tree);
    assert!(unmount(volume).0[last..] == base[last..]);
    // The partition is a little longer than the volume.
    let mut image = base.clone();
    image.extend([0; 3 * 512]);
    image[5] ^= 1;
    assert!(mount(image).superblock_restored());
    // None of the two is right.
    let mut image = base.clone();
    image[5] ^= 1;
    let last = image.len() - BLOCK;
    image[last + 5] ^= 1;
    assert!(Duff::mount(MemoryDisk::from_vec(image), clock).is_err());
    // Something else is on the disk that begins with its own mark.
    for bytes in [0, 100, 4096, 1 << 20, 8 << 20] {
        let found = Duff::mount(MemoryDisk::from_vec(vec![0; bytes / 512 * 512]), clock);
        assert!(matches!(found.err(), Some(FsError::Unsupported(_))), "{bytes}");
    }
    let mut disk = MemoryDisk::from_vec(new_image(86 * MIB));
    fat32::format(&mut disk, &FAT32, &mut |_, _| {}).unwrap();
    assert!(matches!(Duff::mount(disk, clock).err(), Some(FsError::Unsupported(_))));
}

#[test]
fn one_of_the_two_journal_headers_is_enough() {
    // The block of the header that counts, which has the higher epoch.
    let newest = |image: &[u8]| {
        let epoch = |block: usize| u64::from_le_bytes(image[block * BLOCK + 8..][..8].try_into().unwrap());
        if epoch(1) > epoch(2) { 1 } else { 2 }
    };
    let damaged = |mut image: Vec<u8>, blocks: &[usize]| {
        blocks.iter().for_each(|block| image[block * BLOCK + 9] ^= 0x20);
        Duff::mount(MemoryDisk::from_vec(image), clock)
    };
    let replace = WriteMode::Replace;
    let mut volume = mount(volume_with_everything());
    volume.write("/settled", b"before the epoch", replace).unwrap();
    volume.settle().unwrap();
    volume.write("/synced", &[1; 10_000], replace).unwrap();
    volume.write("/synced too", &[2; 10_000], replace).unwrap();
    volume.sync().unwrap();
    let tree = driver_tree(&mut volume);
    let image = volume.into_device().into_vec();
    let counts = newest(&image);
    // Whichever of them is lost, everything is there.
    for lost in [counts, 3 - counts] {
        let mut volume = damaged(image.clone(), &[lost]).unwrap();
        assert_eq!((volume.replayed(), volume.needs_check()), (2, false), "header {lost}");
        assert!(driver_tree(&mut volume) == tree, "header {lost}");
        volume.write("/later", b"x", replace).unwrap();
        unmount(volume);
    }
    // Without any header the records say which epoch it is, but not whether the
    // volume needed a check.
    let mut volume = damaged(image.clone(), &[1, 2]).unwrap();
    assert_eq!((volume.replayed(), volume.needs_check()), (2, true));
    assert!(driver_tree(&mut volume) == tree && volume.write("/later", b"x", replace).is_err());
    assert_eq!(volume.check(true, &mut |_| {}).unwrap().damage, None);
    volume.write("/later", b"x", replace).unwrap();
    unmount(volume);

    // A record that is not all there was being written when the power went. That
    // is no other with one header than with two.
    let mut volume = mount(image.clone());
    let place = volume.runs("/synced too").unwrap()[0].0 as usize * SECTOR_SIZE;
    let mut other = image.clone();
    other[place] ^= 1;
    for lost in [&[][..], &[counts], &[3 - counts]] {
        let mut volume = damaged(other.clone(), lost).unwrap();
        assert_eq!((volume.replayed(), volume.needs_check()), (1, false), "{lost:?}");
        assert_eq!(read_all(&mut volume, "/synced"), [1; 10_000]);
        assert_eq!(volume.metadata("/synced too").err(), Some(FsError::NotFound));
        volume.write("/later", b"x", replace).unwrap();
        unmount(volume);
    }

    // Everything is at its place, and contents that a record had the sum of were
    // changed there since. The old records do not count again when the header is
    // lost that said so.
    let mut volume = mount(image.clone());
    volume.write("/before", b"the file", replace).unwrap();
    volume.create_contiguous("/report", 10_000).unwrap();
    volume.write("/before", b"another", replace).unwrap();
    volume.overwrite("/report", 0, b"written in place").unwrap();
    volume.settle().unwrap();
    let tree_then = driver_tree(&mut volume);
    let right = volume.into_device().into_vec();
    for lost in [&[1][..], &[2], &[1, 2]] {
        let mut volume = damaged(right.clone(), lost).unwrap();
        assert_eq!((volume.replayed(), volume.needs_check()), (0, lost.len() == 2), "{lost:?}");
        assert!(driver_tree(&mut volume) == tree_then, "{lost:?}");
        volume.check(true, &mut |_| {}).unwrap();
        // Both are there again.
        let (repaired, _) = unmount(volume);
        for lost in [1, 2] {
            assert!(driver_tree(&mut damaged(repaired.clone(), &[lost]).unwrap()) == tree_then);
        }
    }

    // Without a record behind the header that is lost, the one before it
    // leads to the same volume.
    let mut volume = mount(image);
    volume.settle().unwrap();
    let image = volume.into_device().into_vec();
    let mut volume = damaged(image.clone(), &[newest(&image)]).unwrap();
    assert!(!volume.needs_check() && driver_tree(&mut volume) == tree);
    unmount(volume);
}

#[test]
fn a_volume_of_a_newer_version_is_not_changed() {
    let mut volume = mount(volume_with_everything());
    volume.write("/in the log", b"only there", WriteMode::Replace).unwrap();
    volume.sync().unwrap();
    let base = volume.into_device().into_vec();
    let with_features = |offset: usize| {
        let mut image = base.clone();
        for number in [0, image.len() / BLOCK - 1] {
            image[number * BLOCK + offset] = 0x80;
            put_sum(&mut image, number as u32, number * BLOCK, BLOCK);
        }
        MemoryDisk::from_vec(image)
    };
    // What has to be known to read it, and what has to be known to write.
    assert!(matches!(Duff::mount(with_features(13), clock).err(), Some(FsError::Unsupported(_))));
    let mut volume = Duff::mount(with_features(17), clock).unwrap();
    assert_eq!(read_all(&mut volume, "/in the log"), b"only there");
    assert!(volume.health().read_only.is_some() && !volume.health().marked);
    assert_eq!((volume.is_newer(), volume.wants_repair()), (true, None));
    assert!(matches!(volume.write("/new", b"x", WriteMode::Replace), Err(FsError::Unsupported(_))));
    assert!(matches!(volume.overwrite("/in the log", 0, b"x"), Err(FsError::Unsupported(_))));
    assert_eq!((volume.sync(), volume.settle(), volume.unmount()), (Ok(()), Ok(()), Ok(())));
    assert_eq!(volume.into_device().writes, 0);
}

/// Does everything there is to do with a volume that may be damaged. It has to
/// end, and nothing may go on that would make it worse. Says whether damage
/// was noticed.
fn exercise(volume: &mut Duff<SparseDisk>, rng: &mut Rng) -> bool {
    let mut paths = vec![String::from("/")];
    let mut next = 0;
    while next < paths.len().min(300) {
        let path = paths[next].clone();
        next += 1;
        let mut buffer = vec![0; 20_000];
        let offset = rng.below(30_000) as u64;
        let _ = volume.read_at(&path, offset, &mut buffer);
        let _ = volume.rights(&path, &user(1));
        if let Ok(entries) = volume.list(&path) {
            paths.extend(entries.iter().take(600).map(|entry| duffos_fs::path::join(&path, &entry.name)));
        }
    }
    for number in 0..12 {
        let (path, other) = (rng.pick(&paths).clone(), rng.pick(&paths).clone());
        let refused = volume.health().read_only.is_some();
        let result = match rng.below(9) {
            0 => volume.write(&path, &[1; 5000], WriteMode::Replace),
            1 => volume.write(&path, &[2; 5000], WriteMode::Append),
            2 => volume.remove(&path),
            3 => volume.write(&duffos_fs::path::join(&path, &format!("new {number}")), &[3; 9000], WriteMode::Replace),
            4 => volume.rename(&path, &duffos_fs::path::join(&other, "moved")),
            5 => volume.replace(&path, &other),
            6 => volume.create_contiguous(&format!("/one piece {number}"), 9000),
            7 => volume.runs(&path).map(drop),
            _ => volume.sync(),
        };
        assert!(!refused || result.is_err() || matches!(volume.sync(), Ok(())));
    }
    let _ = volume.settle();
    volume.needs_check()
}

#[test]
fn damaged_volumes_produce_errors_not_panics() {
    damaged_volumes(4000, 109);
}

#[test]
#[ignore = "takes minutes"]
fn many_more_damaged_volumes() {
    damaged_volumes(200_000, 110);
}

fn damaged_volumes(count: usize, seed: u64) {
    // One that was unmounted, and one with a journal full of changes.
    let settled = volume_with_everything();
    let checked = check_image(&settled).unwrap();
    let mut volume = mount(settled.clone());
    for round in 0..12 {
        volume.write("/in pieces", &[round; 3000], WriteMode::Append).unwrap();
        volume.create_dir(&format!("/folder {round}")).unwrap();
    }
    volume.sync().unwrap();
    let disk_of = |image: &[u8]| {
        let mut disk = SparseDisk::new(image.len() as u64, 512);
        disk.put(0, image);
        disk
    };
    let bases = [disk_of(&settled), disk_of(volume.into_device().as_slice())];
    let id: [u8; 16] = settled[64..80].try_into().unwrap();

    let mut rng = Rng::new(seed);
    let (mut refused, mut noticed, mut unseen, mut repaired) = (0, 0, 0, 0);
    let nodes: Vec<u32> = checked.nodes.keys().copied().collect();
    for _ in 0..count {
        let mut disk = rng.pick(&bases).clone();
        // The structure that is damaged: its number, its place and its length.
        for _ in 0..1 + rng.below(3) {
            let block = |number: u32| (number, number as u64 * BLOCK as u64, BLOCK);
            let (number, place, length) = match rng.below(12) {
                0 => block([0, 2047][rng.below(2)]),
                1 => block([1, 2][rng.below(2)]),
                2..5 => block(3 + rng.below(60) as u32),
                5 => block(259 + rng.below(2) as u32),
                6..9 => {
                    let node = *rng.pick(&nodes);
                    let (block, at) = checked.nodes[&node];
                    (node, block as u64 * BLOCK as u64 + at as u64, 512)
                }
                9 | 10 => block(*rng.pick(&checked.folder_blocks)),
                _ => block(checked.an_extent_block.unwrap()),
            };
            let mut bytes = vec![0; length];
            disk.get(place, &mut bytes);
            for _ in 0..1 + rng.below(3) {
                // Most of them where the fields are.
                let end = if rng.chance(70) { 96 } else { length - 4 };
                let at = 4 + rng.below(end - 4) / 4 * 4;
                let value = match rng.below(6) {
                    0 => 0,
                    1 => u32::MAX,
                    2 => 1 + rng.below(2047) as u32,
                    3 => rng.next() as u32,
                    4 => 325 + rng.below(1700) as u32,
                    _ => u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) ^ 1 << rng.below(32),
                };
                bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
            }
            // Damage like that has a wrong sum. What a faulty driver writes,
            // or somebody who means harm, has a right one.
            if rng.chance(85) {
                let sum = duff_check::sum(&id, number, &bytes);
                bytes[..4].copy_from_slice(&sum.to_le_bytes());
            }
            disk.put(place, &bytes);
        }
        // A volume that says that it has come to its last epoch is never changed: nothing is
        // written down there, and nothing repaired (section 7.1 of docs/DUFFFS.md).
        let is_at_its_end = [1, 2].iter().any(|header| {
            let mut epoch = [0; 8];
            disk.get(header * BLOCK as u64 + 8, &mut epoch);
            epoch == [0xFF; 8]
        });
        match Duff::mount(disk, clock) {
            Err(FsError::Corrupt(_) | FsError::Unsupported(_)) => refused += 1,
            Err(error) => panic!("{error}"),
            Ok(mut volume) => {
                let is_noticed = exercise(&mut volume, &mut rng);
                if is_at_its_end {
                    continue;
                }
                let mut volume = Duff::mount(volume.into_device(), clock).unwrap();
                assert!(!is_noticed || volume.needs_check(), "it is forgotten that the volume is damaged");
                noticed += usize::from(is_noticed);
                unseen += usize::from(!is_noticed);
                // Whatever is wrong with it, seen or not, a repair puts it right.
                match volume.check(true, &mut |_| {}) {
                    Err(FsError::Unsupported(_)) => {}
                    Err(error) => panic!("{error}"),
                    Ok(_) => {
                        volume.unmount().unwrap();
                        let disk = volume.into_device();
                        let read = |number: u32| {
                            let mut block = [0; BLOCK];
                            disk.get(number as u64 * BLOCK as u64, &mut block);
                            block
                        };
                        duff_check::check(&read).unwrap();
                        repaired += 1;
                    }
                }
            }
        }
    }
    println!("{refused} not mounted, {noticed} with damage that was noticed, {unseen} without; {repaired} repaired");
    assert!(refused > count / 50 && noticed > count / 4 && repaired > count / 2, "{refused}, {noticed}, {repaired}");
}

// --- What it costs ----------------------------------------------------------------------

/// How often a disk was asked for something, and how many bytes went over.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Asked {
    reads: u64,
    read: u64,
    writes: u64,
    written: u64,
    flushes: u64,
}

struct Counting {
    inner: MemoryDisk,
    asked: Rc<Cell<Asked>>,
}

impl BlockDevice for Counting {
    fn sector_count(&self) -> u64 {
        self.inner.sector_count()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        let asked = self.asked.get();
        self.asked.set(Asked { reads: asked.reads + 1, read: asked.read + buffer.len() as u64, ..asked });
        self.inner.read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        let asked = self.asked.get();
        self.asked.set(Asked { writes: asked.writes + 1, written: asked.written + data.len() as u64, ..asked });
        self.inner.write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        let asked = self.asked.get();
        self.asked.set(Asked { flushes: asked.flushes + 1, ..asked });
        self.inner.flush()
    }
}

/// Before a folder goes to the home folder of somebody it is looked through, and nobody else
/// gets at the volume meanwhile. A program can make one that is deeper than any path is long, by
/// putting one into the other. So what this takes goes by how many things there are, and not by
/// how many are above each of them.
#[test]
fn a_deep_folder_is_looked_through_in_one_go() {
    const AT_ONCE: usize = 150;
    const TIMES: usize = 20;
    let asked = Rc::new(Cell::new(Asked::default()));
    let disk = Counting { inner: MemoryDisk::from_vec(new_image(64 * MIB)), asked: asked.clone() };
    let mut volume = Duff::mount(disk, clock).unwrap();
    for folder in ["/home", "/tmp", "/tmp/deep"] {
        volume.create_dir(folder).unwrap();
    }
    volume.write("/tmp/deep/letter", b"a secret", WriteMode::Replace).unwrap();
    for _ in 0..TIMES {
        let mut path = String::from("/tmp/above");
        volume.create_dir(&path).unwrap();
        for _ in 1..AT_ONCE {
            path += "/a";
            volume.create_dir(&path).unwrap();
        }
        volume.rename("/tmp/deep", &(path + "/a")).unwrap();
        volume.rename("/tmp/above", "/tmp/deep").unwrap();
    }
    let bruno = Who { home: Some("/home"), ..user(2) };
    asked.set(Asked::default());
    assert_eq!(ask_to_take(&mut volume, &bruno, "/tmp/deep", "/home/deep", false), Ok(()));
    let reads = asked.get().reads;
    let things = (AT_ONCE * TIMES) as u64;
    assert!(reads < 3 * things, "{reads} requests to the disk for {things} folders, one in the other");
    // It gets as far as the last one.
    let letter = format!("/tmp/deep{}/letter", "/a".repeat(AT_ONCE * TIMES));
    volume.set_access(&letter, Access { owner: 1, mode: 3 }).unwrap();
    let not_his = Err(FsError::NotAllowed("it is not his"));
    assert_eq!(ask_to_take(&mut volume, &bruno, "/tmp/deep", "/home/deep", false), not_his);
}

/// The names of what is measured, and what the disk was asked for each.
type Costs = Vec<(&'static str, Asked)>;

fn costs<V: FileSystem>(image: Vec<u8>, mount: impl Fn(Counting) -> V, into_disk: impl Fn(V) -> MemoryDisk) -> Costs {
    let asked = Rc::new(Cell::new(Asked::default()));
    let disk = |inner| Counting { inner, asked: asked.clone() };
    let mut volume = mount(disk(MemoryDisk::from_vec(image)));
    let replace = WriteMode::Replace;
    volume.create_dir("/many").unwrap();
    for index in 0..500 {
        volume.write(&format!("/many/a file with number {index}"), &[1; 900], replace).unwrap();
    }
    volume.write("/large", &[1; 4 << 20], replace).unwrap();
    volume.write("/settings.json", &[1; 1000], replace).unwrap();
    volume.write("/settings.new", &[1; 1000], replace).unwrap();
    volume.unmount().unwrap();

    let mut costs = Costs::new();
    asked.set(Asked::default());
    let mut volume = mount(disk(into_disk(volume)));
    costs.push(("mount", asked.get()));
    let mut buffer = vec![0; 4 << 20];
    let mut measure = |name, action: &mut dyn FnMut(&mut V)| {
        asked.set(Asked::default());
        action(&mut volume);
        costs.push((name, asked.get()));
    };
    measure("list 500 files", &mut |volume| assert_eq!(volume.list("/many").unwrap().len(), 500));
    measure("read 4 MiB", &mut |volume| assert_eq!(volume.read_at("/large", 0, &mut buffer), Ok(4 << 20)));
    measure("read 4 MiB, 4 KiB at a time", &mut |volume| {
        for index in 0..1024 {
            assert_eq!(volume.read_at("/large", index << 12, &mut buffer[..4096]), Ok(4096));
        }
    });
    measure("write a new file, 1 KB", &mut |volume| volume.write("/new", &[1; 1000], replace).unwrap());
    measure("the same once more", &mut |volume| volume.write("/new 2", &[1; 1000], replace).unwrap());
    measure("sync", &mut |volume| volume.sync().unwrap());
    measure("write 1 KB anew", &mut |volume| volume.write("/new", &[2; 1000], replace).unwrap());
    measure("append 100 bytes", &mut |volume| volume.write("/new", &[3; 100], WriteMode::Append).unwrap());
    measure("write 4 MiB", &mut |volume| volume.write("/large 2", &[1; 4 << 20], replace).unwrap());
    measure("rename", &mut |volume| volume.rename("/new", "/many/new").unwrap());
    measure("replace a file by another", &mut |volume| volume.replace("/settings.new", "/settings.json").unwrap());
    measure("make a folder", &mut |volume| volume.create_dir("/folder").unwrap());
    measure("remove", &mut |volume| volume.remove("/new 2").unwrap());
    measure("overwrite 1 KB", &mut |volume| volume.overwrite("/large", 5000, &[4; 1000]).unwrap());
    measure("settle", &mut |volume| volume.settle().unwrap());
    measure("write 1,000 files of 1 KB, settle", &mut |volume| {
        for index in 0..1000 {
            volume.write(&format!("/many/more {index}"), &[1; 1000], replace).unwrap();
        }
        volume.settle().unwrap();
    });
    measure("remove them, settle", &mut |volume| {
        for index in 0..1000 {
            volume.remove(&format!("/many/more {index}")).unwrap();
        }
        volume.settle().unwrap();
    });
    costs
}

/// Prints what each operation asks of the disk, beside FAT32 on a volume of
/// the same size: `cargo test -p duffos-fs --test duff asks -- --nocapture`.
#[test]
fn what_an_operation_asks_of_the_disk() {
    let duff = costs(
        new_image(86 * MIB),
        |disk| Duff::mount(disk, clock).unwrap(),
        |volume| volume.into_device().inner,
    );
    let mut disk = MemoryDisk::new(86 * MIB / SECTOR_SIZE as u64);
    fat32::format(&mut disk, &FAT32, &mut |_, _| {}).unwrap();
    let other = costs(disk.into_vec(), |disk| Fat32::mount(disk, clock).unwrap(), |volume| volume.into_device().inner);

    let words = |asked: &Asked| {
        let Asked { reads, read, writes, written, flushes } = *asked;
        let kib = |bytes: u64| bytes.div_ceil(1024);
        format!("{reads} / {} | {writes} / {} | {flushes}", kib(read), kib(written))
    };
    println!("| | DuffFS: reads / KiB | writes / KiB | flushes | FAT32: reads / KiB | writes / KiB | flushes |");
    for ((name, duff), (_, other)) in duff.iter().zip(&other) {
        println!("| {name} | {} | {} |", words(duff), words(other));
    }

    let asked = |name| duff.iter().find(|(other, _)| *other == name).unwrap().1;
    // A change is written with two requests, contents and record, and the
    // maps, nodes and folders of a small volume are in memory.
    for (name, writes) in [
        ("the same once more", 2),
        ("write 1 KB anew", 2),
        ("append 100 bytes", 2),
        ("rename", 1),
        ("replace a file by another", 1),
        ("make a folder", 1),
        ("remove", 1),
    ] {
        let Asked { writes: found, written, flushes, .. } = asked(name);
        assert!(found <= writes && flushes == 0 && written <= 40 * 1024, "{name}: {:?}", asked(name));
    }
    assert_eq!((asked("sync").writes, asked("sync").flushes), (0, 1));
    assert!(asked("write 4 MiB").writes <= 3 && asked("read 4 MiB").reads <= 3);
    assert_eq!((asked("settle").flushes, asked("list 500 files").reads.min(20)), (3, asked("list 500 files").reads));
}
