//! Tests of new FAT32 volumes: whatever is made has to be a volume to the
//! driver and to the independent `fatfs` crate, for every size a volume can
//! have, and a formatting that is cut off must not leave half a volume.

use std::cell::Cell;
use std::collections::HashMap;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::rc::Rc;

use duffos_fs::block::{BlockDevice, BlockError, MemoryDisk, SECTOR_SIZE, Whole, check_range};
use duffos_fs::fat32::{Fat32, Format, FormatError, efi_partition_bytes, format};
use duffos_fs::probe::{self, Content};
use duffos_fs::{FileSystem, FsError, Timestamp, WriteMode};

const MIB: u64 = 1024 * 1024;
const GIB: u64 = 1024 * MIB;

const MADE: Timestamp = Timestamp { year: 2026, month: 12, day: 22, hour: 17, minute: 30, second: 0 };

fn clock() -> Timestamp {
    MADE
}

const FORMAT: Format<'static> = Format {
    label: "New Volume",
    serial: 0x1234_ABCD,
    hidden_sectors: 2048,
    cluster_bytes: None,
    made: MADE,
};

fn quiet(_: u64, _: u64) {}

/// A disk of any size that takes memory only for what is not zero. It
/// refuses, as a real one does, what is not whole sectors of its own.
#[derive(Clone)]
struct SparseDisk {
    pages: HashMap<u64, Box<[u8; 4096]>>,
    bytes: u64,
    native: u32,
}

impl SparseDisk {
    fn new(bytes: u64, native: u32) -> Self {
        Self { pages: HashMap::new(), bytes, native }
    }

    fn get(&self, at: u64, buffer: &mut [u8]) {
        let mut done = 0;
        while done < buffer.len() {
            let place = at + done as u64;
            let within = (place % 4096) as usize;
            let length = (buffer.len() - done).min(4096 - within);
            let part = &mut buffer[done..done + length];
            match self.pages.get(&(place / 4096)) {
                Some(page) => part.copy_from_slice(&page[within..within + length]),
                None => part.fill(0),
            }
            done += length;
        }
    }

    fn put(&mut self, at: u64, data: &[u8]) {
        let mut done = 0;
        while done < data.len() {
            let place = at + done as u64;
            let within = (place % 4096) as usize;
            let part = &data[done..data.len().min(done + 4096 - within)];
            if part.iter().any(|&byte| byte != 0) || self.pages.contains_key(&(place / 4096)) {
                let page = self.pages.entry(place / 4096).or_insert_with(|| Box::new([0; 4096]));
                page[within..within + part.len()].copy_from_slice(part);
            }
            done += part.len();
        }
    }

    fn check(&self, lba: u64, bytes: usize) -> Result<(), BlockError> {
        check_range(self.sector_count(), lba, bytes)?;
        let native = self.native as u64;
        let whole = (lba * SECTOR_SIZE as u64).is_multiple_of(native) && (bytes as u64).is_multiple_of(native);
        if whole { Ok(()) } else { Err(BlockError::OutOfRange) }
    }
}

impl BlockDevice for SparseDisk {
    fn sector_count(&self) -> u64 {
        self.bytes / SECTOR_SIZE as u64
    }

    fn native_sector_bytes(&self) -> u32 {
        self.native
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        self.check(lba, buffer.len())?;
        self.get(lba * SECTOR_SIZE as u64, buffer);
        Ok(())
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        self.check(lba, data.len())?;
        self.put(lba * SECTOR_SIZE as u64, data);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        Ok(())
    }
}

/// The same disk as `fatfs` wants to see it.
struct Stream<'a> {
    disk: &'a mut SparseDisk,
    place: u64,
}

impl Read for Stream<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let length = (buffer.len() as u64).min(self.disk.bytes - self.place) as usize;
        self.disk.get(self.place, &mut buffer[..length]);
        self.place += length as u64;
        Ok(length)
    }
}

impl Write for Stream<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.disk.put(self.place, data);
        self.place += data.len() as u64;
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Seek for Stream<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.place = match to {
            SeekFrom::Start(place) => place,
            SeekFrom::Current(distance) => self.place.checked_add_signed(distance).unwrap(),
            SeekFrom::End(distance) => self.disk.bytes.checked_add_signed(distance).unwrap(),
        };
        Ok(self.place)
    }
}

fn read_all(volume: &mut impl FileSystem, path: &str) -> Vec<u8> {
    let mut data = vec![0; volume.metadata(path).unwrap().size as usize];
    assert_eq!(volume.read_at(path, 0, &mut data), Ok(data.len()));
    data
}

#[test]
fn a_new_volume_of_any_size_is_used_by_both_implementations() {
    let contents: Vec<u8> = (0..300_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 20) as u8).collect();
    let cases = [
        (34 * MIB, 512, 512),
        (200 * MIB, 512, 1024),
        (256 * MIB + 512 * 1025, 512, 2048),
        (300 * MIB, 512, 4096),
        (9 * GIB, 512, 8192),
        (20 * GIB, 512, 16384),
        (40 * GIB + 512, 512, 32768),
        (600 * GIB, 512, 65536),
        (2048 * GIB - 512, 512, 65536),
        (264 * MIB, 4096, 4096),
        (9 * GIB, 4096, 8192),
        (3000 * GIB, 4096, 65536),
    ];
    for (bytes, native, cluster_bytes) in cases {
        let case = format!("{bytes} bytes, sectors of {native}");
        let mut disk = SparseDisk::new(bytes, native);
        let mut last = (0, 0);
        format(&mut disk, &FORMAT, &mut |done, all| {
            assert!(done > last.0 && done <= all && (last.1 == all || last.1 == 0), "{case}");
            last = (done, all);
        })
        .unwrap();
        assert_eq!(last.0, last.1, "{case}");
        assert_eq!(probe::look(&mut disk), Ok(Content::Fat32), "{case}");

        let mut volume = Fat32::mount(Whole::new(disk).unwrap(), clock).unwrap();
        assert!(!volume.was_dirty(), "{case}");
        let info = volume.info().unwrap();
        assert_eq!((info.label.as_str(), info.cluster_bytes), ("NEW VOLUME", cluster_bytes), "{case}");
        // Everything is free but the root folder, and hardly anything of the
        // volume is not there for files.
        assert_eq!(info.total_bytes - info.free_bytes, cluster_bytes as u64, "{case}");
        assert!(info.total_bytes > bytes - bytes / 50, "{case}: only {}", info.total_bytes);
        assert_eq!(volume.list("/"), Ok(Vec::new()), "{case}");
        volume.create_dir("/A folder").unwrap();
        volume.write("/A folder/some contents.bin", &contents, WriteMode::Replace).unwrap();
        volume.write("/a.txt", b"written by the driver", WriteMode::Replace).unwrap();
        volume.unmount().unwrap();
        let free = volume.info().unwrap().free_bytes / cluster_bytes as u64;
        let mut disk = volume.into_device().into_inner();

        let fs = fatfs::FileSystem::new(Stream { disk: &mut disk, place: 0 }, fatfs::FsOptions::new()).unwrap();
        assert_eq!(fs.fat_type(), fatfs::FatType::Fat32, "{case}");
        assert_eq!((fs.volume_label().as_str(), fs.volume_id()), ("NEW VOLUME", 0x1234_ABCD), "{case}");
        assert_eq!(fs.read_volume_label_from_root_dir().unwrap().as_deref(), Some("NEW VOLUME"), "{case}");
        assert_eq!(fs.cluster_size(), cluster_bytes, "{case}");
        assert_eq!(fs.stats().unwrap().free_clusters() as u64, free, "{case}");
        let mut seen = Vec::new();
        fs.root_dir().open_file("A folder/some contents.bin").unwrap().read_to_end(&mut seen).unwrap();
        assert!(seen == contents, "{case}");
        fs.root_dir().create_file("b.txt").unwrap().write_all(b"written by fatfs").unwrap();
        fs.unmount().unwrap();

        let mut volume = Fat32::mount(Whole::new(disk).unwrap(), clock).unwrap();
        assert_eq!(read_all(&mut volume, "/a.txt"), b"written by the driver", "{case}");
        assert_eq!(read_all(&mut volume, "/b.txt"), b"written by fatfs", "{case}");
        assert!(read_all(&mut volume, "/A folder/some contents.bin") == contents, "{case}");
        let report = volume.check().unwrap();
        assert_eq!((report.files, report.folders, report.damage), (3, 1, None), "{case}");
        assert_eq!((report.reclaimed_clusters, report.mirrored_sectors), (0, 0), "{case}");
    }
}

#[test]
fn what_was_asked_for_is_what_is_made() {
    let mut disk = SparseDisk::new(GIB, 512);
    format(&mut disk, &Format { label: "", cluster_bytes: Some(512), ..FORMAT }, &mut quiet).unwrap();
    let mut sector = [0; 512];
    disk.read(0, &mut sector).unwrap();
    assert_eq!(sector[28..32], 2048u32.to_le_bytes(), "where the volume begins on the disk");
    assert_eq!(sector[71..82], *b"NO NAME    ");
    let mut copy = [0; 512];
    disk.read(6, &mut copy).unwrap();
    assert_eq!(copy, sector);
    let mut volume = Fat32::mount(disk, clock).unwrap();
    assert_eq!(volume.info().unwrap().cluster_bytes, 512);
    assert_eq!(volume.list("/"), Ok(Vec::new()));

    let refused = |bytes, change: Format<'_>| format(&mut SparseDisk::new(bytes, 512), &change, &mut quiet);
    assert_eq!(refused(GIB, Format { label: "a name too long", ..FORMAT }), Err(FormatError::BadLabel));
    assert_eq!(refused(GIB, Format { label: "a/b", ..FORMAT }), Err(FormatError::BadLabel));
    assert_eq!(refused(GIB, Format { cluster_bytes: Some(100), ..FORMAT }), Err(FormatError::BadClusterSize));
    assert_eq!(refused(GIB, Format { cluster_bytes: Some(32768), ..FORMAT }), Err(FormatError::TooSmall));
    assert_eq!(refused(20 * MIB, FORMAT), Err(FormatError::TooSmall));
    assert_eq!(refused(3000 * GIB, FORMAT), Err(FormatError::TooLarge));
    // What is refused is refused before anything is written.
    let mut disk = SparseDisk::new(20 * MIB, 512);
    disk.put(0, &[7; 512]);
    assert!(format(&mut disk, &FORMAT, &mut quiet).is_err());
    disk.read(0, &mut sector).unwrap();
    assert_eq!(sector, [7; 512]);
}

#[test]
fn the_partition_for_the_firmware_can_be_made_on_every_disk() {
    for (native, mib) in [(512, 200), (1024, 200), (2048, 200), (4096, 264)] {
        assert_eq!(efi_partition_bytes(native), mib * MIB);
        let mut disk = SparseDisk::new(efi_partition_bytes(native), native);
        format(&mut disk, &Format { label: "DUFFOS-EFI", ..FORMAT }, &mut quiet).unwrap();
        let volume = Fat32::mount(Whole::new(disk).unwrap(), clock);
        assert!(volume.is_ok());
    }
}

/// A disk that carries out a number of writes and none after that.
struct CutDisk {
    inner: MemoryDisk,
    writes_left: Rc<Cell<u64>>,
}

impl BlockDevice for CutDisk {
    fn sector_count(&self) -> u64 {
        self.inner.sector_count()
    }

    fn native_sector_bytes(&self) -> u32 {
        self.inner.native_sector_bytes()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        self.inner.read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        self.writes_left.set(self.writes_left.get().checked_sub(1).ok_or(BlockError::Timeout)?);
        self.inner.write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.inner.flush()
    }
}

#[test]
fn a_formatting_that_is_cut_off_leaves_no_volume() {
    // A volume that is in use, and is made anew with clusters of another
    // size, so that nothing of the old one means the same afterwards.
    let mut old = MemoryDisk::new(80 * 2048);
    format(&mut old, &Format { label: "OLD", cluster_bytes: Some(1024), ..FORMAT }, &mut quiet).unwrap();
    let mut volume = Fat32::mount(old, clock).unwrap();
    volume.write("/old.txt", b"from before", WriteMode::Replace).unwrap();
    volume.unmount().unwrap();
    let old = volume.into_device();

    let new = Format { label: "NEW", cluster_bytes: Some(512), ..FORMAT };
    let mut whole = old.clone();
    let before = whole.writes;
    format(&mut whole, &new, &mut quiet).unwrap();
    let writes = whole.writes - before;
    assert!(writes > 10);
    for cut in 0..=writes {
        let mut disk = CutDisk { inner: old.clone(), writes_left: Rc::new(Cell::new(cut)) };
        let result = format(&mut disk, &new, &mut quiet);
        assert_eq!(result, if cut == writes { Ok(()) } else { Err(FormatError::Disk(BlockError::Timeout)) });
        match Fat32::mount(disk.inner, clock) {
            Ok(mut volume) if cut == 0 => assert_eq!(read_all(&mut volume, "/old.txt"), b"from before"),
            Ok(mut volume) => {
                assert_eq!(cut, writes, "a volume after {cut} of {writes} writes");
                assert_eq!(volume.info().unwrap().label, "NEW");
                assert_eq!(volume.list("/"), Ok(Vec::new()));
            }
            Err(error) => assert!(matches!(error, FsError::Unsupported(_)) && cut > 0, "{cut}: {error}"),
        }
    }
}

/// A disk that notes what is asked of it: writes, and flushes.
struct Recorded {
    inner: SparseDisk,
    /// The writes up to each flush.
    groups: Vec<Vec<(u64, Vec<u8>)>>,
}

impl BlockDevice for Recorded {
    fn sector_count(&self) -> u64 {
        self.inner.sector_count()
    }

    fn native_sector_bytes(&self) -> u32 {
        self.inner.native_sector_bytes()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        self.inner.read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        self.groups.last_mut().unwrap().push((lba, data.to_vec()));
        self.inner.write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.groups.push(Vec::new());
        Ok(())
    }
}

#[test]
fn a_disk_that_carries_writes_out_in_any_order_never_has_half_a_volume() {
    // A disk with a write cache may have done any part of what it was asked
    // since it was last told to empty it, sector by sector.
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut random = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for (native, mib) in [(512u32, 80), (4096, 300)] {
        let mut old = SparseDisk::new(mib * MIB, native);
        format(&mut old, &Format { label: "OLD", ..FORMAT }, &mut quiet).unwrap();
        let mut volume = Fat32::mount(Whole::new(old).unwrap(), clock).unwrap();
        let contents: Vec<u8> = (0..700_000u32).map(|i| (i >> 9) as u8 | 1).collect();
        volume.write("/old.txt", &contents, WriteMode::Replace).unwrap();
        volume.unmount().unwrap();
        let old = volume.into_device().into_inner();

        let mut recorded = Recorded { inner: old.clone(), groups: vec![Vec::new()] };
        format(&mut recorded, &Format { label: "NEW", ..FORMAT }, &mut quiet).unwrap();
        assert_eq!(recorded.groups.pop(), Some(Vec::new()), "the last write is followed by a flush");

        let mut seen = [0; 3];
        let mut before = old;
        for group in &recorded.groups {
            let sectors: Vec<(u64, &[u8])> = group
                .iter()
                .flat_map(|(lba, data)| {
                    let units = native as u64 / SECTOR_SIZE as u64;
                    data.chunks(native as usize).zip(0..).map(move |(piece, index)| (lba + index * units, piece))
                })
                .collect();
            for round in 0..80 {
                // Hardly anything arrived, about half, or nearly everything;
                // and each of the first sectors is also the only one that
                // did, and the only one that did not.
                let chosen = |index: usize, random: u64| match round {
                    0..20 => index == round,
                    20..40 => index != round - 20,
                    40..53 => random.is_multiple_of(100),
                    53..66 => random.is_multiple_of(2),
                    _ => !random.is_multiple_of(100),
                };
                let mut state = before.clone();
                for (index, (lba, piece)) in sectors.iter().enumerate() {
                    if chosen(index, random() >> 20) {
                        state.write(*lba, piece).unwrap();
                    }
                }
                let Ok(mut volume) = Fat32::mount(Whole::new(state).unwrap(), clock) else {
                    seen[0] += 1;
                    continue;
                };
                let label = volume.info().unwrap().label;
                let report = volume.check().unwrap();
                assert_eq!((report.damage, report.reclaimed_clusters, report.mirrored_sectors), (None, 0, 0), "{label}");
                if label == "OLD" {
                    assert!(read_all(&mut volume, "/old.txt") == contents);
                    seen[1] += 1;
                } else {
                    assert_eq!((label.as_str(), volume.list("/")), ("NEW", Ok(Vec::new())));
                    seen[2] += 1;
                }
            }
            for (lba, data) in group {
                before.write(*lba, data).unwrap();
            }
        }
        assert!(seen.iter().all(|&count| count > 0), "none, old, new: {seen:?}");
    }
}
