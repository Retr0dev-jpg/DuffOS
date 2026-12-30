//! What the machine starts from, its disks, what is done to them before it
//! starts, and what they hold after it has ended:
//!
//! ```text
//! option media <what>           what the machine starts from: disk (default, the disk
//!                               image), iso (the ISO image in a CD drive, no disk),
//!                               iso+disk (the ISO in a CD drive, started first, and
//!                               the disk image), iso-as-disk (the ISO image as the
//!                               contents of a disk, as on a USB stick) or target (the
//!                               first disk of `option target-disk`, without the disk
//!                               image)
//! option disk-bus <bus>         attach the disk by sata (default), by usb (a USB disk
//!                               that works at the speed of USB 3), by usb2 (a USB
//!                               disk on a controller without USB 3 ports), by
//!                               usb@<port> (a USB disk on that port, with
//!                               usb@1.3 on the third one of the hub@1 of `option
//!                               usb`), by nvme (a controller of its own) or by virtio
//!                               (DuffOS has no driver for that). `cargo xtask test
//!                               --disk-bus <bus>` says it for every scenario that does
//!                               not say it itself
//! option sector-size <bytes>    give the disk image, and the disk it is on, sectors of
//!                               512 bytes (default) or of 4096. The image is larger
//!                               then: 530 MiB, with 264 MiB for each of its two
//!                               partitions, because FAT32 needs that. QEMU has no
//!                               such disks on SATA. `cargo xtask test --sector-size
//!                               <bytes>` says it for every scenario that does not say
//!                               itself how its disk is attached
//! option file-system <name>     what the volume of the system is, on the disk image and
//!                               on the further disks that hold the system: duff,
//!                               DuffFS (default), or fat32. The volume of the ISO image
//!                               is always FAT32. Where the program of the system has
//!                               installed it, this says what was chosen there. `cargo
//!                               xtask test --file-system <name>` says it for every
//!                               scenario that does not say it itself; one that is about
//!                               one of the two says it
//! option encrypt <password> [<key> [<MiB>]]  have the volume of the system encrypted, on the disk
//!                               image and on the further disks that hold the system (one with
//!                               setup is installed as an encrypted one): this password opens it,
//!                               and if it is said this recovery key. With `option users` it is the
//!                               password of the first of them. To try the password takes as many
//!                               MiB of memory as are said, or the least there is; the key always
//!                               takes the least. The volume is a MiB and 4096 bytes smaller then.
//!                               The runner knows its key, so every step below reads it as if it
//!                               were not encrypted
//! option newer-volume <what>    make the volume of the system on the disk image one that
//!                               a version of DuffOS to come has made: only-to-read, or
//!                               unreadable for the version of today. Needs `option
//!                               file-system duff`
//! option swap <MiB>             give the disk image a third partition, behind the two others,
//!                               for memory of programs that is moved to the disk
//! option repair-cut-off         have the volume of the system on the disk image say that
//!                               a repair of it was begun and not finished. Needs `option
//!                               file-system duff`, or fat32 and `option damage`: then it
//!                               is as if the power had gone when half of the repair of
//!                               that was written
//! option damage <what> [<paths>] [<disk>]  damage the volume of the system on the disk
//!                               image, or on a further disk that is named in front of
//!                               this, where there is no second copy. On FAT32 (`option
//!                               file-system fat32`) it also says that it was in use:
//!                               circle has the end of a file lead back to its start,
//!                               size has a file say that it is much larger than it is
//!                               (on DuffFS as well),
//!                               folder has the entry of a folder lead to nothing,
//!                               crossed has the first file go on in the middle of the
//!                               second one, and mark does nothing else. The names are
//!                               the short ones of FAT, of eight letters and three. On
//!                               DuffFS lost takes away what the volume knows of a file
//!                               or folder, for whoever opens it to find. And on both
//!                               names puts zeros in the middle of the names in a folder,
//!                               which has to have several hundred. crowded is for DuffFS:
//!                               a folder is lost as with lost, a file has all blocks
//!                               that are free, and that file has lost its end
//! option formatted-over         have the partition of the system on the disk image begin and
//!                               end as a volume of Windows does (NTFS), as if somebody had
//!                               formatted it there. Needs `option encrypt`
//! option disk-fault <kind> <n> [<disk>]  make every read (kind "read") or write ("write")
//!                               that touches sector <n> fail: of the disk image, of
//!                               the first further disk with `option media target`, or
//!                               else of the ISO image; sectors are counted in units of
//!                               512 bytes, from the start of the disk, or with
//!                               free+<n> from where the free room of the system's
//!                               volume begins: what the script writes goes there, one
//!                               file after the other. With swap+<n> they are counted
//!                               from the first page on that is moved to the disk (`option
//!                               swap`, or a further disk with swap). With record it is
//!                               the sector of the boot record, on a disk with the boot
//!                               manager, with kernel one in the middle of the kernel of
//!                               the version that is used there, and with start-settings
//!                               or next-start that of the file that the option with this
//!                               name puts there. A kind with a number, as "write:3", is
//!                               for a disk that is all right again after so many requests
//!                               have failed; the firmware and DuffOS ask several times
//!                               before they give up.
//!                               <disk> is a further disk that an `option target-disk`
//!                               in front of this has given the machine: then it is
//!                               about that one, and about the room of its first volume
//! option record-writes [<disk>] have QEMU write down everything that the disk with the
//!                               system is told to write, or that further one, and when
//!                               it is told to empty its cache, for `host-cuts`. Not
//!                               with `disk-fault`, and not with the ISO image
//! option disk-locked [silently] the switch of the disk with the system is on, as a stick
//!                               can have one: nothing can be written to it. Only on USB.
//!                               With silently the disk says so to the first write, and not
//!                               when it is asked
//! option disk-size <MiB>        make the disk larger than the disk image, which then
//!                               fills only its start: what a disk or a stick is
//!                               like after the image has been written to it
//! option zero-sector <n> [<disk>]  fill sector <n> of the disk image, or of a further
//!                               disk that is named in front of this, with zeros before
//!                               the machine starts, to damage what is stored there
//! option add-file <host> <guest>  put a file of this computer on the volume of the
//!                               system before the machine starts, as <guest>: a path
//!                               from the root, whose folders are made and where a file
//!                               that is there is replaced. <host> is a path from the
//!                               folder of the repository. The file is on the disk
//!                               image, in the ISO image and on the further disks that
//!                               hold the system, whichever the machine has
//! option add-files <host> <folder> <n>  put one file so many times into a folder of the
//!                               volume of the system: 001.txt, 002.txt and so on
//! option port <folder> <guest>  make the program of a port, one in C, and put it on
//!                               the volume of the system as `add-file` does. <folder> is
//!                               that with its `port.txt`, from the folder of the programs.
//!                               If <guest> ends in .duff it is the package.
//!                               This needs clang, and the sources: nothing is fetched for
//!                               a test, so without one of them the scenario is skipped
//! option port-tests <folder> <guest>  put the tests that the authors of a port have made
//!                               for it into the folder <guest>, if they were fetched
//! option users <name>[:<password>][:standard] ...  let the system have these users, as
//!                               Anna:secret Bruno::standard. The first one is an
//!                               administrator and has the files that are in /Home
//!                               otherwise; the homes of the others are empty. Who has
//!                               no password says nothing behind the name, or nothing
//!                               between the colons
//! option target-disk <MiB> [<contents>] [<bus>] [<sectors>] [later]  give the machine a
//!                               further disk of that size, beside the one it starts from. It is empty
//!                               (every sector full of zeros, the default), has the
//!                               partition table of an older computer (mbr), or holds
//!                               the system, as if the disk image had been written to it
//!                               (system). A disk DuffOS was installed on (installed)
//!                               has identifiers of its own: where those of the disk
//!                               image have 80 at the start of the fourth group it has
//!                               81, target2 has 82 and so on, so the volume of the
//!                               first is D0FF05DA-5C02-4D1F-8103-445546464F53. A disk
//!                               with another system (windows) is divided the way
//!                               Windows does it, takes 150 MiB and leaves the rest
//!                               free: "EFI system partition" (100 MiB, with a program
//!                               that plays Windows, see tests/stand-in), "Microsoft
//!                               reserved partition" (16 MiB) and "Basic data
//!                               partition" (32 MiB, known bytes in place of NTFS).
//!                               The same is bitlocker with that volume encrypted,
//!                               dynamic as a dynamic disk, and damaged with both
//!                               copies of its partition table damaged. With linux
//!                               (138 MiB) it is divided as Linux does it: "EFI System
//!                               Partition" (64 MiB), "root" (48 MiB) and "home" (24
//!                               MiB, known bytes in place of ext4), and free room
//!                               before and behind "home", three parts to two.
//!                               With setup the system is on it as its own installation
//!                               puts it there: it starts with the boot manager, and the
//!                               volume is as large as the disk allows (512 MiB at
//!                               least). The first start makes the entry in the firmware.
//!                               With windows+setup it was installed beside the other
//!                               system (700 MiB at least), which the firmware starts as
//!                               long as it has no entry.
//!                               A disk with files, as somebody brings it along, is
//!                               fat32:STICK, duff:STICK or fat32:STICK+duff:DATA: each
//!                               volume with its name, in equal parts of the disk, with
//!                               Hello from STICK. in hello.txt and a letter to Anna in
//!                               /Letters. On DuffFS hello.txt and /Letters belong to user
//!                               7 of another computer, who has closed them. With a third
//!                               word, as duff:SAFE:Password, the volume is encrypted, and
//!                               that opens it; it takes a MiB more. A fourth one is its
//!                               recovery key. mbr/ in front
//!                               of the names gives the disk the partition table of older
//!                               computers, whole/ none: there one volume begins with the
//!                               first sector. redivided/ has the older one in front of a
//!                               newer one that is still in order. FAT32 needs 36 MiB for
//!                               each, or 264 with sectors of 4096 bytes. locked is a disk
//!                               that begins like a volume with a password, and cannot be
//!                               opened. One that nobody should trust (strange, 80 MiB at
//!                               least) has a volume that leads in circles and one that is
//!                               larger than any disk; strange-table is the same with
//!                               partitions that do not fit the disk. One with swap has
//!                               nothing but a partition for memory of programs, as large
//!                               as it can be
//!                               <bus> is one of `option disk-bus`. <sectors> is 512
//!                               (default) or 4096, as for `option sector-size`, or
//!                               says two: 512-on-4096 is a disk with sectors of 4096
//!                               bytes that was made as if they had 512, on another
//!                               connector, and 4096-on-512 the other way round. (The
//!                               one with windows is made for 512.) With later the disk,
//!                               which is on USB then, is not there when the machine
//!                               starts: `usb-plug target` plugs it in. A card (card, in
//!                               the place of a bus) is only for the reader of `option
//!                               usb-lab card-reader`, which has to be there. The first
//!                               is called target, the others target2, target3 ..., and
//!                               the firmware tries them in this order after the disk
//!                               and the CD drive, unless it has an order of its own
//!                               (`option keep-firmware`). The SATA ports from the third
//!                               on are theirs
//! option boot-files <change>    do something to the boot files of every disk that starts
//!                               with the boot manager, before the machine starts: update
//!                               [<features>] leaves a later version there (<version>.1)
//!                               as an update does, with its programs on the volume and its
//!                               kernel on the EFI partition, to be tried at the next
//!                               start; the kernel is built with the feature next-version
//!                               and those named here; update-without-programs [<features>]
//!                               does the same and leaves the programs out; version
//!                               [<features>] only puts the version on the volume, for a
//!                               program that takes it from there; damaged-record changes
//!                               a byte of the boot record; no-record removes it; no-kernel
//!                               removes the kernel of the version that is used; before
//!                               has a version 0.5.0 there that was used before, whose
//!                               kernel is the same one under another name, to be given
//!                               up and not to be started; damaged-before does the same,
//!                               and the table of that partition says that nothing is where
//!                               this kernel begins, so it is damaged and does not say so;
//!                               older-before leaves the kernel
//!                               of a version from before DuffFS there (0.5.0), as the one
//!                               the version that is used has taken the place of;
//!                               little-room <KB> fills the EFI partition with a file of
//!                               somebody else until only that much is free, and
//!                               nearly-full <KB> the volume of the system with
//!                               /Home/full.bin
//! option keep-image             start from the disk image, and with the further disks,
//!                               that the scenario before this one left, instead of new
//!                               ones; `cargo xtask test` runs the two one after the
//!                               other on one machine
//!
//! After every scenario the runner itself looks at the volume that the system was on, if
//! that is DuffFS or on the disk image: it has to be in order, also when the machine did
//! not end by itself. (Not after `option zero-sector`, `disk-fault` and `newer-volume`.)
//!
//! host-on <disk> [<partition>]  which disk and which of its partitions the steps below
//!                               look at from here on: image (the disk image) or the
//!                               name of a further disk, and the name in the partition
//!                               table, or of the volume where the table has no names.
//!                               If none is said, that is "DuffOS", or the first volume
//!                               on a disk with files. At the start
//!                               it is the volume of the disk image, or of the first
//!                               further disk where there is no disk image
//! host-ls "<dir>"               list a folder of the partition (after exit)
//! host-file "<path>" "<text>"   fail unless the guest file contains <text>
//! host-missing "<path>"         fail if the guest path exists
//! host-rights "<path>" "<rights>"  fail unless a DuffFS volume says this of a file or a
//!                               folder: what its owner can do, what all others can, and
//!                               the number of the owner, as "rw r- 2"
//! host-pages "<path>" ["<text>" ...]  read a PDF that DuffOS has printed, and fail unless
//!                               each <text> is in what is said about it, as "3 pages".
//!                               All of it is printed: a line for each page with its
//!                               paper, its colours and how much of it is not white
//! host-unlock "<password>"      fail unless this opens the encrypted volume that is looked at,
//!                               as its password or as its recovery key. From here on the
//!                               steps read what is in it. Needed only for a volume that
//!                               DuffOS has encrypted itself
//! host-locked "<password>"      fail if it does
//! host-absent "<text>"          fail if the text is anywhere on the disk that is looked at, in
//!                               any of its sectors
//! host-same ["<partition>"]     fail unless the disk that is looked at, or that
//!                               partition of it, is byte for byte what it was when it
//!                               was made. Of several scenarios that go on with one
//!                               disk the first has made it; what the options of the
//!                               others do to it (zero-sector, disk-size,
//!                               boot-options) does not count
//! host-synced <path> <text>     fail unless the file with this path has <text> in it if
//!                               the power goes right now and nothing has reached the
//!                               medium of what was written since the last flush. The
//!                               machine goes on. For a disk that is recorded
//! host-cuts [<n>]               let the power go at <n> moments of the session that was
//!                               recorded (`option record-writes`), or after every
//!                               single write, and look at the DuffFS volume that is left
//!                               each time: with all that was written since the last
//!                               flush, with nothing of it, without one write, and with
//!                               some of its sectors. Fail unless the volume is in order
//!                               without a repair, and as it was after one of the changes
//!                               since the last flush
//! host-same-outside "<partition>" ...  fail unless everything on the disk that is
//!                               looked at but these partitions is what it was when it
//!                               was made: the partitions that were there, by their
//!                               entries in the table and byte for byte, and what
//!                               belongs to nobody. Only the table itself can have
//!                               more entries now
//! host-same-files "<partition>"  fail unless every file that was on that partition,
//!                               a FAT volume, when the disk was made is still there
//!                               and holds the same; there can be more
//! host-image <disk> "<path>" <n> [part]  fail unless the file is an image of that disk, but
//!                               for n sectors (of 512 bytes) that are zeros in it and
//!                               not on the disk. With `part` it is shorter than the disk
//! host-table <disk> ["<text>" ...]  check the partition table of a disk, both copies
//!                               of it and where its partitions lie, and fail unless
//!                               each <text> is in what it says, as "3 partitions". All
//!                               of it is printed: a line for each partition with its
//!                               number, name, kind, size and first sector, and how
//!                               large the largest free piece is
//! host-swap <disk> <pages>      fail unless at least so many pages of programs were moved to
//!                               the partition of a disk for that, and all are encrypted
//! ```

use std::fs::{self, File};
use std::ops::Range;
use std::path::{Path, PathBuf};

use duffos_boot::volume;
use duffos_fs::VolumeKind;
use duffos_fs::block::SECTOR_SIZE;

use crate::disks::recording::{self, Recording};
use crate::disks::{self, BootChange, Contents, Damage, Newer, Original, Secrets, Sources, cuts, files};
use crate::image::{Added, AddedFile, MadeFor, USUAL_SECTOR_BYTES};
use crate::programs::names_in;
use crate::disks::SYSTEM_PARTITION;
use crate::qemu::disk::{Bus, DiskFault, FaultPlace, Lock, Media, Special, Target};
use crate::scenarios::{Built, Wanted};
use crate::usblab::Card;
use crate::{Output, Paths, Result, accounts, lab_printer};

use super::expect::{Expected, with_numbers};
use super::{Area, Runner, ScriptOptions, Words, packages};

pub(super) const AREA: Area = Area {
    options: &[
        ("media", media),
        ("disk-bus", disk_bus),
        ("sector-size", sector_size),
        ("file-system", file_system),
        ("swap", swap),
        ("encrypt", encrypt),
        ("newer-volume", newer_volume),
        ("repair-cut-off", repair_cut_off),
        ("damage", damage),
        ("formatted-over", formatted_over),
        ("disk-fault", disk_fault),
        ("record-writes", record_writes),
        ("disk-locked", disk_locked),
        ("disk-size", disk_size),
        ("zero-sector", zero_sector),
        ("add-file", add_file),
        ("add-files", add_files),
        ("port", port),
        ("port-tests", port_tests),
        ("users", users),
        ("target-disk", target_disk),
        ("boot-files", boot_files),
        ("keep-image", keep_image),
    ],
    steps: &[
        ("host-on", host_on),
        ("host-ls", host_ls),
        ("host-file", host_file),
        ("host-missing", host_missing),
        ("host-rights", host_rights),
        ("host-pages", host_pages),
        ("host-unlock", host_unlock),
        ("host-locked", host_locked),
        ("host-absent", host_absent),
        ("host-same", host_same),
        ("host-synced", host_synced),
        ("host-cuts", host_cuts),
        ("host-same-outside", host_same_outside),
        ("host-same-files", host_same_files),
        ("host-image", host_image),
        ("host-table", host_table),
        ("host-swap", host_swap),
    ],
    check_options,
    check_step,
};

/// What `host-on` calls the disk image.
const IMAGE: &str = "image";

/// What of a port is made for the volume.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartOfPort {
    Program,
    Package,
    /// The tests of its authors, a folder.
    Tests,
}

/// A program in C that is made for the volume, or what belongs to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortToMake {
    /// The folder of the port, from that of the programs.
    pub folder: String,
    pub part: PartOfPort,
    pub volume_path: Vec<String>,
}

/// What is done to the disks of a machine before it starts.
#[derive(Debug, Default)]
pub struct DiskOptions {
    pub keep_image: bool,
    /// The script says how the disk is attached that the machine starts from.
    pub names_its_bus: bool,
    /// The file system of the volumes of the system, if anybody says it.
    pub file_system: Option<VolumeKind>,
    /// What opens the volumes of the system, if they are encrypted.
    secrets: Option<Secrets>,
    /// The size the disk image file is grown to, in MiB.
    grown_to_mib: Option<u64>,
    /// The size of its partition for swap, in MiB; 0 for none.
    swap_mib: u32,
    /// The volume on it says that a newer version has made it.
    newer: Option<Newer>,
    /// It says that a repair of it was begun and not finished.
    is_repair_cut_off: bool,
    /// What is damaged on it where there is no second copy, or on the further disk with
    /// this index.
    damages: Vec<(Option<usize>, Damage)>,
    /// Its partition begins and ends as a volume of Windows.
    is_formatted_over: bool,
    /// Sectors of the disk image to fill with zeros.
    zero_sectors: Vec<u64>,
    /// What is put on the volume. The files are said by their paths from the
    /// root of the repository.
    added: Added,
    /// Programs in C that are made for the volume.
    pub ports: Vec<PortToMake>,
    /// The files for the kernel beside it (`option boot-options`, `start-settings` and
    /// `next-start`).
    pub for_the_kernel: Vec<disks::ForTheKernel>,
    /// How each further disk is made, in the order of `Disks::targets`.
    pub targets: Vec<Further>,
    /// What is done to the boot files of those with the boot manager.
    boot_changes: Vec<BootChange>,
}

/// How a further disk is made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Further {
    mib: u32,
    contents: Contents,
    /// Bytes in the sectors that everything on it counts in.
    sector_bytes: u32,
    /// Sectors to fill with zeros.
    zero_sectors: Vec<u64>,
}

impl DiskOptions {
    /// The file system of the volumes of the system, on the disk image and on the
    /// further disks.
    pub fn system_is_on(&self) -> VolumeKind {
        self.file_system.unwrap_or(MadeFor::USUAL.file_system)
    }

    /// Whether one of the further disks holds the system.
    pub fn has_further_system(&self) -> bool {
        self.targets.iter().any(|further| further.contents.is_duffos())
    }

    /// Whether the first of them holds the system from the start, and was not only
    /// installed on by the program that the system has for that.
    pub fn is_first_one_made_with_it(&self) -> bool {
        self.targets.first().is_some_and(|further| further.contents.is_duffos())
    }

    /// Whether one of them needs the program that plays another system.
    pub fn needs_stand_in(&self) -> bool {
        self.targets.iter().any(|further| further.contents.has_other_system())
    }

    /// The features of the kernel of a later version that is put on a disk.
    pub fn update(&self) -> Option<&str> {
        self.boot_changes.iter().find_map(BootChange::features)
    }
}

fn media(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    let name = words.text(0)?;
    options.config.disks.media = Media::parse(name).ok_or_else(|| format!("unknown media {name:?}"))?;
    Ok(())
}

fn disk_bus(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    let name = words.text(0)?;
    options.config.disks.bus = Bus::parse(name).ok_or_else(|| format!("unknown disk bus {name:?}"))?;
    options.disk.names_its_bus = true;
    Ok(())
}

/// Reads how many bytes the sectors of a disk have.
pub fn sector_bytes_of(text: &str) -> Result<u32> {
    match text {
        "512" => Ok(USUAL_SECTOR_BYTES),
        "4096" => Ok(4096),
        _ => Err(format!("a disk has sectors of 512 or 4096 bytes, not of {text:?}").into()),
    }
}

/// Reads what a further disk is made for and what sectors it has: both are the
/// same, as `4096`, or not, as `512-on-4096`.
fn sectors_of(word: &str) -> Option<(u32, u32)> {
    let (made_for, disk) = word.split_once("-on-").unwrap_or((word, word));
    Some((sector_bytes_of(made_for).ok()?, sector_bytes_of(disk).ok()?))
}

fn sector_size(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    options.config.disks.sector_bytes = sector_bytes_of(words.text(0)?)?;
    Ok(())
}

fn file_system(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    options.disk.file_system = Some(files::kind_of(words.text(0)?)?);
    Ok(())
}

fn swap(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    options.disk.swap_mib = words.number(0)?;
    Ok(())
}

fn encrypt(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    let password_mib = match words.words.get(2) {
        Some(_) => Some(words.number(2)?),
        None => None,
    };
    let recovery_key = words.words.get(1).cloned();
    options.disk.secrets = Some(Secrets { password: words.text(0)?.into(), recovery_key, password_mib });
    Ok(())
}

fn newer_volume(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    let name = words.text(0)?;
    options.disk.newer = Some(Newer::parse(name).ok_or_else(|| format!("a newer volume is not {name:?}"))?);
    Ok(())
}

fn repair_cut_off(options: &mut ScriptOptions, _: &Words) -> Result<()> {
    options.disk.is_repair_cut_off = true;
    Ok(())
}

fn damage(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    let said: Vec<&str> = words.words.iter().map(String::as_str).collect();
    let on_a_further_one = || said.split_last().and_then(|(_, what)| Damage::parse(what));
    let (disk, damage) = match Damage::parse(&said) {
        Some(damage) => (None, damage),
        None => match on_a_further_one() {
            Some(damage) => (further_disk(options, words, said.len() - 1)?, damage),
            None => return Err(format!("a damage is not {said:?}").into()),
        },
    };
    options.disk.damages.push((disk, damage));
    Ok(())
}

fn formatted_over(options: &mut ScriptOptions, _: &Words) -> Result<()> {
    options.disk.is_formatted_over = true;
    Ok(())
}

fn disk_fault(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    let (kind, times) = match words.text(0)?.split_once(':') {
        None => (words.text(0)?, None),
        Some((kind, times)) => match times.parse() {
            Ok(times @ 1..) => (kind, Some(times)),
            _ => return Err(format!("{times:?} is not a number of requests").into()),
        },
    };
    let write = match kind {
        "read" => false,
        "write" => true,
        other => return Err(format!("unknown kind of disk fault {other:?}").into()),
    };
    let place = match words.text(1)? {
        "record" => FaultPlace::BootFile(volume::RECORD),
        "start-settings" => FaultPlace::BootFile(volume::SETTINGS),
        "next-start" => FaultPlace::BootFile(volume::NEXT),
        "kernel" => FaultPlace::UsedKernel,
        text => {
            let after = |begin: &str| text.strip_prefix(begin).map(str::parse).transpose();
            let not_a_number = |_| format!("{text:?} does not end with a number of sectors");
            if let Some(sectors) = after("free+").map_err(not_a_number)? {
                FaultPlace::Free(sectors)
            } else if let Some(sectors) = after("swap+").map_err(not_a_number)? {
                FaultPlace::Swap(sectors)
            } else {
                FaultPlace::Sector(words.number(1)?)
            }
        }
    };
    options.config.disks.fault = Some(DiskFault { write, times, place });
    name_special(options, words, 2)
}

fn record_writes(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    options.config.disks.is_recorded = true;
    name_special(options, words, 0)
}

fn disk_locked(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    options.config.disks.lock = match words.words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => Lock::On,
        ["silently"] => Lock::Silent,
        _ => return Err("a disk is locked, or locked silently".into()),
    };
    Ok(())
}

/// Reads the further disk that an option is about, if it names one.
fn further_disk(options: &ScriptOptions, words: &Words, at: usize) -> Result<Option<usize>> {
    let Some(name) = words.words.get(at) else { return Ok(None) };
    let index = options.config.disks.targets.iter().position(|target| target.name == *name);
    index.map(Some).ok_or_else(|| format!("no option target-disk in front of this makes a disk {name:?}").into())
}

fn name_special(options: &mut ScriptOptions, words: &Words, at: usize) -> Result<()> {
    if let Some(index) = further_disk(options, words, at)? {
        let partition = options.disk.targets[index].contents.main_partition().into();
        options.config.disks.special = Some(Special { index, partition });
    }
    Ok(())
}

fn disk_size(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    options.disk.grown_to_mib = Some(words.number(0)?);
    Ok(())
}

fn zero_sector(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    let sector = words.number(0)?;
    match further_disk(options, words, 1)? {
        Some(index) => options.disk.targets[index].zero_sectors.push(sector),
        None => options.disk.zero_sectors.push(sector),
    }
    Ok(())
}

fn add_file(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    let file = PathBuf::from(words.text(0)?);
    let volume_path = names_in(words.text(1)?)?;
    options.disk.added.files.push(AddedFile { file, volume_path });
    Ok(())
}

/// One file many times in a folder, with a number in each name: a folder with so many names
/// takes more than one block of the volume.
fn add_files(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    let file = PathBuf::from(words.text(0)?);
    let folder = names_in(words.text(1)?)?;
    let count: u32 = words.number(2)?;
    let ending = file.extension().map(|ending| format!(".{}", ending.display())).unwrap_or_default();
    options.disk.added.files.extend((1..=count).map(|number| {
        let mut volume_path = folder.clone();
        volume_path.push(format!("{number:03}{ending}"));
        AddedFile { file: file.clone(), volume_path }
    }));
    Ok(())
}

fn port(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    let is_package = Path::new(words.text(1)?).extension().is_some_and(|ending| ending == duffos_pack::ENDING);
    add_port(options, words, if is_package { PartOfPort::Package } else { PartOfPort::Program })
}

fn port_tests(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    add_port(options, words, PartOfPort::Tests)
}

fn add_port(options: &mut ScriptOptions, words: &Words, part: PartOfPort) -> Result<()> {
    options.disk.ports.push(PortToMake { folder: words.text(0)?.into(), part, volume_path: names_in(words.text(1)?)? });
    Ok(())
}

fn users(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    words.text(0)?;
    words.words.iter().try_for_each(|user| accounts::add(&mut options.disk.added.users, user))
}

fn target_disk(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    let mib = words.number(0)?;
    if mib == 0 {
        return Err("a disk of 0 MiB is none".into());
    }
    let mut further = Further { mib, contents: Contents::Empty, sector_bytes: USUAL_SECTOR_BYTES, zero_sectors: Vec::new() };
    let (mut bus, mut sector_bytes, mut comes_late) = (Bus::Sata, USUAL_SECTOR_BYTES, false);
    for word in &words.words[1..] {
        if let Some(named) = Contents::parse(word) {
            further.contents = named;
        } else if let Some(named) = Bus::parse(word) {
            bus = named;
        } else if let Some((made_for, disk)) = sectors_of(word) {
            (further.sector_bytes, sector_bytes) = (made_for, disk);
        } else if word == "later" {
            comes_late = true;
        } else if word == "card" {
            bus = Bus::Card;
        } else {
            return Err(format!("{word:?} is neither what a disk holds nor how it is attached nor its sectors").into());
        }
    }
    let targets = &mut options.config.disks.targets;
    let target = Target { name: Target::name_of(targets.len()), bus, sector_bytes, comes_late };
    if bus == Bus::Card && sector_bytes != USUAL_SECTOR_BYTES {
        return Err("a card has sectors of 512 bytes".into());
    }
    if comes_late {
        if !target.is_on_usb() {
            return Err("only a disk on USB can be plugged in later".into());
        }
        // The controller has to be there before the disk is.
        options.config.usb.devices.get_or_insert_with(Vec::new);
    }
    targets.push(target);
    options.disk.targets.push(further);
    Ok(())
}

fn boot_files(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    // The feature that makes it a later version goes with every update.
    let more = words.words.get(1).map(|more| format!(",{more}")).unwrap_or_default();
    let features = format!("{}{more}", crate::NEXT_VERSION);
    let change = match words.text(0)? {
        "update" => BootChange::Update(features),
        "update-without-programs" => BootChange::UpdateWithoutPrograms(features),
        "version" => BootChange::Version(features),
        "damaged-record" => BootChange::DamagedRecord,
        "no-record" => BootChange::NoRecord,
        "no-kernel" => BootChange::NoKernel,
        "before" => BootChange::Before,
        "damaged-before" => BootChange::DamagedBefore,
        "older-before" => BootChange::OlderBefore,
        "little-room" => BootChange::LittleRoom(u64::from(words.number::<u32>(1)?) * 1024),
        "nearly-full" => BootChange::NearlyFull(u64::from(words.number::<u32>(1)?) * 1024),
        other => return Err(format!("unknown change of the boot files {other:?}").into()),
    };
    options.disk.boot_changes.push(change);
    Ok(())
}

fn keep_image(options: &mut ScriptOptions, _: &Words) -> Result<()> {
    options.disk.keep_image = true;
    Ok(())
}

fn check_options(options: &ScriptOptions) -> Result<()> {
    let ScriptOptions { disk, config, .. } = options;
    let media = config.disks.media;
    if disk.keep_image && (disk.added != Added::default() || !disk.ports.is_empty()) {
        return Err("option add-file, option port and option users need a new disk image, not the one option keep-image keeps".into());
    }
    if !media.has_disk_image() && (disk.grown_to_mib.is_some() || !disk.zero_sectors.is_empty()) {
        return Err("disk-size and zero-sector need the disk image (media disk or iso+disk)".into());
    }
    if disk.keep_image && !media.has_disk_image() && disk.targets.is_empty() {
        return Err("keep-image needs a disk: the disk image (media disk or iso+disk) or option target-disk".into());
    }
    if !media.has_disk_image() && disk.swap_mib != 0 {
        return Err("swap is about the disk image (media disk or iso+disk); a further disk with it is `target-disk <MiB> swap`".into());
    }
    if !media.has_disk_image() && config.disks.sector_bytes != USUAL_SECTOR_BYTES {
        return Err("sector-size is about the disk image (media disk or iso+disk)".into());
    }
    let is_a_disk = config.disks.special.is_some() || media.has_disk_image() || media == Media::Target;
    if config.disks.lock != Lock::Off {
        if !config.disks.bus.is_usb() {
            return Err("only a disk on USB can be locked".into());
        }
        if config.disks.is_recorded || config.disks.fault.is_some() {
            return Err("disk-locked does not go together with record-writes and disk-fault".into());
        }
    }
    if config.disks.is_recorded && (config.disks.fault.is_some() || !is_a_disk) {
        return Err("record-writes is about a disk with a volume, and one without a disk-fault".into());
    }
    let is_on_duff = media.has_disk_image() && disk.file_system == Some(VolumeKind::Duff);
    if disk.newer.is_some() && !is_on_duff {
        return Err("newer-volume is about a disk image with option file-system duff".into());
    }
    if disk.is_repair_cut_off && !is_on_duff && disk.damages.is_empty() {
        return Err("repair-cut-off is about a disk image with option file-system duff or option damage".into());
    }
    for (further, damage) in &disk.damages {
        let has_the_system = further.map_or(media.has_disk_image(), |index| disk.targets[index].contents.is_duffos());
        if !has_the_system || !damage.is_one_of(disk.system_is_on()) {
            return Err("damage is about a disk with the system: lost and crowded on DuffFS, names on both, and the others with option file-system fat32".into());
        }
    }
    if disk.file_system.is_some() && media.has_iso() && !media.has_disk_image() && !disk.has_further_system() {
        return Err("file-system is about the disk image or a further disk with the system, not about a live medium".into());
    }
    if disk.is_formatted_over && !(media.has_disk_image() && disk.secrets.is_some()) {
        return Err("formatted-over is about a disk image with option encrypt: of another volume nothing is left then".into());
    }
    if disk.secrets.is_some() {
        if !media.has_disk_image() && !disk.has_further_system() {
            return Err("encrypt is about the disk image or a further disk that holds the system".into());
        }
        if disk.newer.is_some() || disk.is_repair_cut_off || !disk.damages.is_empty() {
            return Err("newer-volume, repair-cut-off and damage are about a volume that is not encrypted".into());
        }
    }
    let is_large = |further: &Further| further.sector_bytes != USUAL_SECTOR_BYTES;
    if disk.targets.iter().any(|further| further.contents.has_other_system() && is_large(further)) {
        return Err("a disk with another system (windows, linux) is made for sectors of 512 bytes".into());
    }
    let is_about_boot_files =
        !disk.boot_changes.is_empty()
            || config.disks.fault.is_some_and(|fault| matches!(fault.place, FaultPlace::BootFile(volume::RECORD) | FaultPlace::UsedKernel));
    if is_about_boot_files && !disk.targets.iter().any(|further| further.contents.has_boot_manager()) {
        return Err("boot-files and disk-fault with record or kernel need a disk with the boot manager (setup)".into());
    }
    for (path, option) in [(volume::SETTINGS, "start-settings"), (volume::NEXT, "next-start")] {
        let is_there = disk.for_the_kernel.iter().any(|(there, _)| *there == path);
        if config.disks.fault.is_some_and(|fault| fault.place == FaultPlace::BootFile(path)) && !is_there {
            return Err(format!("disk-fault with {option} needs option {option}").into());
        }
    }
    let special = config.disks.special.as_ref().and_then(|special| config.disks.targets.get(special.index));
    if special.is_some_and(|target| target.bus == Bus::Card) && (config.disks.fault.is_some() || config.disks.is_recorded) {
        return Err("disk-fault and record-writes are about a disk that QEMU has, not about a card".into());
    }
    if media == Media::Target && config.disks.targets.first().is_none_or(|target| target.comes_late) {
        return Err("option media target needs option target-disk, with a disk that is there at the start".into());
    }
    Ok(())
}

fn check_step(options: &ScriptOptions, words: &Words) -> Result<()> {
    let disks = disks_of(options);
    if disks.is_empty() {
        return Err(format!("{} looks at a disk, which this machine does not have", words.name).into());
    }
    if matches!(words.name.as_str(), "host-synced" | "host-cuts") && !options.config.disks.is_recorded {
        return Err(format!("{} needs option record-writes", words.name).into());
    }
    if matches!(words.name.as_str(), "host-on" | "host-image" | "host-table" | "host-swap") {
        return knows(options, words.text(0)?);
    }
    Ok(())
}

/// Fails if the machine has no disk of this name.
pub(super) fn knows(options: &ScriptOptions, name: &str) -> Result<()> {
    let disks = disks_of(options);
    if disks.iter().any(|disk| disk == name) {
        return Ok(());
    }
    Err(format!("the machine has no disk {name:?}, only: {}", disks.join(", ")).into())
}

/// The disks of a machine by the names `host-on` takes: the disk image if
/// it has one, and the further ones.
fn disks_of(options: &ScriptOptions) -> Vec<String> {
    let image = options.config.disks.media.has_disk_image().then(|| IMAGE.to_string());
    image.into_iter().chain(options.config.disks.targets.iter().map(|target| target.name.clone())).collect()
}

/// The partition that is meant on each of them if nobody says which one.
fn main_partitions(options: &ScriptOptions) -> Vec<String> {
    let image = options.config.disks.media.has_disk_image().then_some(SYSTEM_PARTITION);
    let further = options.disk.targets.iter().map(|further| further.contents.main_partition());
    image.into_iter().chain(further).map(String::from).collect()
}

/// The cards among the further disks, with their files in the folder of the machine.
pub(super) fn cards(options: &ScriptOptions, folder: &Path) -> Vec<Card> {
    let cards = options.config.disks.targets.iter().filter(|target| target.bus == Bus::Card);
    cards.map(|target| Card { name: target.name.clone(), file: folder.join(target.file()) }).collect()
}

/// Makes the disks and the ISO image of a machine in its folder, or keeps
/// what the one before it left there.
pub(super) fn prepare(
    options: &ScriptOptions,
    paths: &Paths,
    folder: &Path,
    built: &Built,
    output: &Output,
) -> Result<FromTheHost> {
    let DiskOptions { keep_image, grown_to_mib, newer, is_repair_cut_off, is_formatted_over, zero_sectors, .. } = &options.disk;
    let DiskOptions { added, damages, for_the_kernel, targets, boot_changes, secrets, .. } = &options.disk;
    let is_encrypted = secrets.is_some();
    let owner = added.users.iter().next().map(|user| (user.number as u8, user.name.clone()));
    let encryption = secrets.as_ref().map(|secrets| (secrets, owner.as_ref().map(|(number, name)| (*number, name.as_str()))));
    // Once: a disk that is kept is encrypted already.
    let encrypt = |file: &Path| match encryption {
        Some((secrets, whose)) => disks::encrypt(file, SYSTEM_PARTITION, secrets, whose).map(drop),
        None => Ok(()),
    };
    let wanted = options.wanted();
    // From here on by their whole paths.
    let in_repository = |added: &AddedFile| AddedFile { file: paths.root.join(&added.file), ..added.clone() };
    let mut added = Added { files: added.files.iter().map(in_repository).collect(), users: added.users.clone() };
    added.files.extend(packages::make(&options.packages, paths, folder, built, wanted)?);
    added.files.extend(built.ports(&options.disk.ports)?);
    let file_system = options.disk.system_is_on();
    let media = options.config.disks.media;
    let mut files = Vec::new();
    if media.has_disk_image() {
        let image = folder.join("duffos.img");
        let make = || {
            let sector_bytes = options.config.disks.sector_bytes;
            let made_for = MadeFor { sector_bytes, file_system, swap_mib: options.disk.swap_mib, is_encrypted };
            built.disk_image(wanted, &added, made_for, &image)?;
            encrypt(&image)
        };
        let change = || {
            let mut changed = disks::write_for_the_kernel(&image, for_the_kernel)?;
            if let Some(newer) = *newer {
                changed.extend(disks::make_newer(&image, newer)?);
            }
            for (_, damage) in damages.iter().filter(|(further, _)| further.is_none()) {
                changed.extend(damage.apply(&image)?);
            }
            if *is_repair_cut_off {
                changed.extend(match file_system {
                    VolumeKind::Duff => disks::cut_repair_off(&image)?,
                    VolumeKind::Fat32 => disks::cut_fat32_repair_off(&image)?,
                });
            }
            if *is_formatted_over {
                changed.extend(disks::format_over(&image)?);
            }
            for &sector in zero_sectors {
                changed.push(disks::zero_sector(&image, sector)?);
            }
            if let Some(mib) = *grown_to_mib {
                changed.push(disks::grow(&image, mib)?);
            }
            Ok(changed)
        };
        if make_ready(&image, *keep_image, make, change)? {
            output.line(&format!("Disk image: {}", image.display()));
        }
        files.push(image);
    }
    let sources = FromTheBuild { built, wanted, added: &added };
    for (index, (target, further)) in options.config.disks.targets.iter().zip(targets).enumerate() {
        let &Further { mib, ref contents, sector_bytes, ref zero_sectors } = further;
        let file = folder.join(target.file());
        let made_for = MadeFor { sector_bytes, file_system, swap_mib: 0, is_encrypted };
        let make = || {
            disks::make(&file, index, mib, contents, made_for, encryption, &sources)?;
            if contents.is_a_copy() { encrypt(&file) } else { Ok(()) }
        };
        let told = if contents.is_duffos() { for_the_kernel.as_slice() } else { &[] };
        let change = || {
            let mut changed = disks::write_for_the_kernel(&file, told)?;
            for change in boot_changes.iter().filter(|_| contents.has_boot_manager()) {
                changed.extend(change.apply(&file, |features| built.update(Wanted { features: Some(features), ..wanted }))?);
            }
            for (_, damage) in damages.iter().filter(|(further, _)| *further == Some(index)) {
                changed.extend(damage.apply(&file)?);
            }
            for &sector in zero_sectors {
                changed.push(disks::zero_sector(&file, sector)?);
            }
            Ok(changed)
        };
        if make_ready(&file, *keep_image, make, change)? {
            output.line(&format!("Further disk: {}", file.display()));
        }
        files.push(file);
    }
    if media.has_iso() {
        let iso = folder.join("duffos.iso");
        built.iso_image(wanted, &added, for_the_kernel, &iso)?;
        output.line(&format!("ISO image: {}", iso.display()));
    }
    let recorded = match options.config.disks.special_medium().filter(|_| options.config.disks.is_recorded) {
        Some(name) => {
            let file = folder.join(name);
            // The driver of QEMU wants to find its file, and nothing in it.
            File::create(recording::file_of(&file))?;
            Original::at_the_start(&file).take(&file)?;
            Some(file)
        }
        None => None,
    };
    Ok(FromTheHost {
        recorded,
        recorded_partition: options.config.disks.special_partition().into(),
        sector_bytes: options.config.disks.special_sector_bytes(),
        disks: disks_of(options).into_iter().zip(files).collect(),
        main_partitions: main_partitions(options),
        at: 0,
        partition: None,
    })
}

/// Makes the file of a disk, unless there is one that is kept, and does to it
/// what the options ask for: `change` says which bytes of the disk it has
/// changed. The copy that shows how the disk was made is made with it, and
/// follows what is done here to a disk that is kept. Returns whether the disk
/// is a new one.
fn make_ready(
    file: &Path,
    keep: bool,
    make: impl FnOnce() -> Result<()>,
    change: impl FnOnce() -> Result<Vec<Range<u64>>>,
) -> Result<bool> {
    let is_new = !(keep && file.is_file());
    if is_new {
        make()?;
    }
    let changed = change()?;
    let original = Original::of(file);
    if is_new {
        original.take(file)?;
    } else {
        for bytes in changed {
            original.follow(file, bytes)?;
        }
    }
    Ok(is_new)
}

/// What was built for the machines, for one with the kernel that is wanted and
/// what its script adds.
struct FromTheBuild<'a> {
    built: &'a Built,
    wanted: Wanted<'a>,
    added: &'a Added,
}

impl Sources for FromTheBuild<'_> {
    fn system(&self, file: &Path, made_for: MadeFor) -> Result<()> {
        self.built.disk_image(self.wanted, self.added, made_for, file)
    }

    fn stand_in(&self) -> Result<Vec<u8>> {
        self.built.stand_in()
    }
}

/// The disks of the machine as this computer sees them, and which partition
/// of which one the steps look at.
pub(super) struct FromTheHost {
    /// The disks by their names, and their files.
    disks: Vec<(String, PathBuf)>,
    /// The partition that is meant on each of them if nobody says which one.
    main_partitions: Vec<String>,
    /// The file of the one that is recorded, its partition, and bytes in its sectors.
    recorded: Option<PathBuf>,
    recorded_partition: String,
    sector_bytes: u32,
    /// The index of the one that is looked at, and the partition if one was named.
    at: usize,
    partition: Option<String>,
}

/// The file and the partition that a step looks at. The machine must have
/// ended: until then its volume is not on the disk as a whole.
pub(super) fn looked_at(runner: &mut Runner) -> Result<(&Path, &str)> {
    let FromTheHost { disks, main_partitions, at, partition, .. } = &runner.disks;
    let (Some((_, file)), Some(main)) = (disks.get(*at), main_partitions.get(*at)) else {
        return Err("host-* commands look at a disk, which this machine does not have".into());
    };
    if !runner.vm.has_exited() {
        return Err("host-* commands need QEMU to have exited (use wait-exit or quit first)".into());
    }
    Ok((file, partition.as_ref().unwrap_or(main)))
}

fn host_on(runner: &mut Runner, words: &Words) -> Result<()> {
    let name = words.text(0)?;
    let at = runner.disks.disks.iter().position(|(disk, _)| disk == name);
    runner.disks.at = at.ok_or_else(|| format!("the machine has no disk {name:?}"))?;
    runner.disks.partition = words.words.get(1).cloned();
    Ok(())
}

fn host_ls(runner: &mut Runner, words: &Words) -> Result<()> {
    let path = with_numbers(words.text(0)?, &runner.numbers)?;
    let (disk, partition) = looked_at(runner)?;
    for (name, is_dir, size) in disks::list_guest_dir(disk, partition, &path)? {
        let kind = if is_dir { "<DIR>".to_string() } else { size.to_string() };
        runner.say(&format!("  {kind:>10}  {name}"));
    }
    Ok(())
}

fn host_file(runner: &mut Runner, words: &Words) -> Result<()> {
    let (path, text) = (with_numbers(words.text(0)?, &runner.numbers)?, words.text(1)?);
    let (disk, partition) = looked_at(runner)?;
    let contents = disks::read_guest_file(disk, partition, &path)?;
    let found = Expected::new(text).find(&String::from_utf8_lossy(&contents), &runner.numbers);
    runner.numbers.extend(found.ok_or_else(|| format!("guest file {path} does not contain {text:?}"))?.numbers);
    Ok(())
}

fn host_missing(runner: &mut Runner, words: &Words) -> Result<()> {
    let path = with_numbers(words.text(0)?, &runner.numbers)?;
    let (disk, partition) = looked_at(runner)?;
    if disks::has_guest_path(disk, partition, &path)? {
        return Err(format!("guest path {path} still exists").into());
    }
    Ok(())
}

fn host_rights(runner: &mut Runner, words: &Words) -> Result<()> {
    let (path, wanted) = (with_numbers(words.text(0)?, &runner.numbers)?, words.text(1)?);
    let (disk, partition) = looked_at(runner)?;
    match disks::guest_rights(disk, partition, &path)? {
        rights if rights == wanted => Ok(()),
        rights => Err(format!("the rights of {path} are {rights:?}, not {wanted:?}").into()),
    }
}

fn host_pages(runner: &mut Runner, words: &Words) -> Result<()> {
    let path = words.text(0)?;
    let (disk, partition) = looked_at(runner)?;
    let said = lab_printer::read(&disks::read_guest_file(disk, partition, path)?).map_err(|error| format!("guest file {path}: {error}"))?;
    says_all(runner, "the printed file", &said, &words.words[1..])
}

/// Prints what was found out, and fails unless each of the texts is in it.
pub(super) fn says_all(runner: &mut Runner, what: &str, said: &str, texts: &[String]) -> Result<()> {
    for line in said.lines() {
        runner.say(&format!("  {line}"));
    }
    for text in texts {
        let found = Expected::new(text).find(said, &runner.numbers);
        runner.numbers.extend(found.ok_or_else(|| format!("{what} does not say {text:?}"))?.numbers);
    }
    Ok(())
}

fn host_unlock(runner: &mut Runner, words: &Words) -> Result<()> {
    let password = with_numbers(words.text(0)?, &runner.numbers)?;
    let (disk, partition) = looked_at(runner)?;
    if disks::unlock(disk, partition, &password)? { Ok(()) } else { Err(format!("{password:?} does not open the volume").into()) }
}

fn host_locked(runner: &mut Runner, words: &Words) -> Result<()> {
    let password = with_numbers(words.text(0)?, &runner.numbers)?;
    let (disk, partition) = looked_at(runner)?;
    if disks::unlock(disk, partition, &password)? { Err(format!("{password:?} opens the volume").into()) } else { Ok(()) }
}

fn host_absent(runner: &mut Runner, words: &Words) -> Result<()> {
    let text = with_numbers(words.text(0)?, &runner.numbers)?;
    let (disk, _) = looked_at(runner)?;
    match disks::find_on_disk(disk, &text)? {
        Some(at) => Err(format!("{text:?} is on the disk, {at} bytes from its start").into()),
        None => Ok(()),
    }
}

fn host_same(runner: &mut Runner, words: &Words) -> Result<()> {
    let (disk, _) = looked_at(runner)?;
    Original::of(disk).compare(disk, words.words.first().map(String::as_str))
}

fn host_synced(runner: &mut Runner, words: &Words) -> Result<()> {
    let (path, text) = (words.text(0)?, words.text(1)?);
    let (before, recording) = recorded(runner)?;
    if cuts::is_safe(before.file(), &runner.disks.recorded_partition, &recording, path, text)? {
        Ok(())
    } else {
        Err(format!("{path}: {text:?} would be lost if the power went now").into())
    }
}

/// The disk that is recorded as it was at the start of the machine, and what it was
/// told so far.
fn recorded(runner: &Runner) -> Result<(Original, Recording)> {
    let disk = runner.disks.recorded.as_ref().ok_or("nothing is recorded")?;
    Ok((Original::at_the_start(disk), Recording::read(disk)?))
}

fn host_cuts(runner: &mut Runner, words: &Words) -> Result<()> {
    let cuts = words.words.first().map(|_| words.number(0)).transpose()?;
    // The machine has ended then.
    looked_at(runner)?;
    let (before, recording) = recorded(runner)?;
    let sector_bytes = runner.disks.sector_bytes;
    let outcome = cuts::look(before.file(), &runner.disks.recorded_partition, &recording, sector_bytes, cuts)?;
    runner.say(&format!("  {outcome}"));
    Ok(())
}

/// Whether what a machine leaves is in order, however it ended: the volume of the system
/// on the disk it has started from, after a repair as well, and those with DuffFS on the
/// further disks. A scenario that damages a disk so that it can start from the second
/// copy of something, or whose disk does, says itself what is left; so does one with a
/// volume that this version does not write to, or with a folder that somebody only reads
/// what is left of. A disk that takes nothing is as it was.
pub(super) fn look_at_what_is_left(runner: &Runner, options: &ScriptOptions) -> Result<()> {
    if options.config.disks.fault.is_some() || options.config.disks.lock != Lock::Off {
        return Ok(());
    }
    let look = |name: &str, file: &Path, partition: &str, kind| {
        cuts::is_in_order(file, partition, kind)
            .map_err(|error| format!("what the machine left on the disk {name:?} is not in order: {error}"))
    };
    let DiskOptions { newer, zero_sectors, damages, .. } = &options.disk;
    let media = options.config.disks.media;
    let first = options.disk.targets.first().filter(|_| media == Media::Target);
    let is_damaged = !zero_sectors.is_empty()
        || newer.is_some()
        || damages.iter().any(|(_, damage)| matches!(damage, Damage::Names(_)))
        || first.is_some_and(|disk| !disk.zero_sectors.is_empty());
    let kind = options.root_is_on();
    // With FAT32 there is a system on other disks that is not the one that has run, or
    // that is not complete: one on a live medium, one that is just being installed.
    let is_that_of_the_machine = kind == VolumeKind::Duff || media == Media::Disk;
    // Another system may be all that there is on the disk the machine started from.
    let is_of_another = |disk: &Further| disk.contents.has_other_system() && !disk.contents.is_duffos();
    let may_have_none = first.is_some_and(is_of_another);
    if is_that_of_the_machine
        && !is_damaged
        && let Some((name, file)) = runner.disks.disks.first()
        && (!may_have_none || disks::has_partition(file, SYSTEM_PARTITION)?)
    {
        look(name, file, SYSTEM_PARTITION, kind)?;
    }
    for (target, further) in options.config.disks.targets.iter().zip(&options.disk.targets) {
        let file = runner.disks.disks.iter().find(|(name, _)| *name == target.name);
        let Some((name, file)) = file.filter(|_| further.zero_sectors.is_empty()) else {
            continue;
        };
        // On a disk that was divided meanwhile, those that somebody has made are to be in
        // order as well, and one that was there can be gone.
        if let Some(new) = Original::of(file).new_duff(file)? {
            new.iter().try_for_each(|partition| look(name, file, partition, VolumeKind::Duff))?;
        } else if let Contents::Volumes(volumes) = &further.contents {
            volumes.with_duff().try_for_each(|partition| look(name, file, partition, VolumeKind::Duff))?;
        }
    }
    Ok(())
}

fn host_same_outside(runner: &mut Runner, words: &Words) -> Result<()> {
    words.text(0)?;
    let (disk, _) = looked_at(runner)?;
    Original::of(disk).compare_outside(disk, &words.words)
}

fn host_same_files(runner: &mut Runner, words: &Words) -> Result<()> {
    let partition = words.text(0)?;
    let (disk, _) = looked_at(runner)?;
    let files = Original::of(disk).compare_files(disk, partition)?;
    runner.say(&format!("  files that are as they were: {files}"));
    Ok(())
}

fn host_image(runner: &mut Runner, words: &Words) -> Result<()> {
    let (path, wanted, is_part) = (words.text(1)?, words.number::<usize>(2)?, words.words.get(3).is_some_and(|word| word == "part"));
    let disk = fs::read(file_of(runner, words.text(0)?)?)?;
    let (own, partition) = looked_at(runner)?;
    let image = disks::read_guest_file(own, partition, path)?;
    if is_part != (image.len() < disk.len()) || image.len() > disk.len() {
        return Err(format!("{path} has {} bytes, the disk {}", image.len(), disk.len()).into());
    }
    let missing = missing_sectors(&image, &disk)?;
    runner.say(&format!("  sectors of the disk that are missing in {path}: {missing:?} (it has {} bytes)", image.len()));
    if missing.len() == wanted { Ok(()) } else { Err(format!("{wanted} sectors were to be missing").into()) }
}

/// The sectors that are zeros in the image and not on the disk. Whatever else is not the same
/// is an error: a wrong image is worse than one with a hole.
fn missing_sectors(image: &[u8], disk: &[u8]) -> Result<Vec<usize>> {
    let mut missing = Vec::new();
    for (sector, (there, wanted)) in image.chunks(SECTOR_SIZE).zip(disk.chunks(SECTOR_SIZE)).enumerate() {
        if there == wanted {
            continue;
        }
        if there.iter().any(|byte| *byte != 0) {
            return Err(format!("sector {sector} of the image is not that of the disk").into());
        }
        missing.push(sector);
    }
    Ok(missing)
}

fn host_table(runner: &mut Runner, words: &Words) -> Result<()> {
    let table = disks::describe(file_of(runner, words.text(0)?)?)?;
    says_all(runner, "the partition table", &table, &words.words[1..])
}

fn host_swap(runner: &mut Runner, words: &Words) -> Result<()> {
    let least: usize = words.number(1)?;
    let pages = disks::encrypted_pages(file_of(runner, words.text(0)?)?)?;
    runner.say(&format!("  encrypted pages: {pages}"));
    if pages < least { Err(format!("only {pages} pages were moved to the disk").into()) } else { Ok(()) }
}

/// The file with the disk of this name, once the machine has ended.
pub(super) fn file_of<'a>(runner: &'a mut Runner, name: &str) -> Result<&'a Path> {
    if !runner.vm.has_exited() {
        return Err("host-* commands need QEMU to have exited (use wait-exit or quit first)".into());
    }
    let disk = runner.disks.disks.iter().find(|(disk, _)| disk == name);
    Ok(disk.map(|(_, file)| file).ok_or_else(|| format!("the machine has no disk {name:?}"))?)
}

#[cfg(test)]
mod tests {
    use super::super::parse;
    use super::*;
    use crate::disks::Volumes;

    fn options(script: &str) -> ScriptOptions {
        parse(script).unwrap_or_else(|error| panic!("{script:?}: {error}")).0
    }

    #[test]
    fn an_image_can_have_holes_but_nothing_wrong() {
        let disk = [[1; SECTOR_SIZE], [0; SECTOR_SIZE], [2; SECTOR_SIZE], [3; SECTOR_SIZE]].concat();
        assert_eq!(missing_sectors(&disk[..1024], &disk).unwrap(), []);
        let mut image = disk.clone();
        image[1024..1536].fill(0);
        assert_eq!(missing_sectors(&image, &disk).unwrap(), [2]);
        image[512] = 1;
        assert!(missing_sectors(&image, &disk).is_err());
        assert!(parse("option target-disk 40\nhost-image target /a.img 0\n").is_ok());
        assert!(parse("host-image target /a.img 0\n").is_err());
    }

    #[test]
    fn volumes_are_encrypted() {
        let secrets = |script: &str| options(script).disk.secrets.map(|secrets| (secrets.password, secrets.recovery_key));
        assert_eq!(secrets("option encrypt \"seven crows\"\n"), Some(("seven crows".into(), None)));
        assert_eq!(secrets("option encrypt raven 01234-56789\n"), Some(("raven".into(), Some("01234-56789".into()))));
        let mib = |script: &str| options(script).disk.secrets.and_then(|secrets| secrets.password_mib);
        assert_eq!(mib("option encrypt raven 01234-56789\n"), None);
        assert_eq!(mib("option encrypt raven 01234-56789 256\n"), Some(256));
        let further = "option media target\noption target-disk 200 installed\noption encrypt \"seven crows\"\n";
        assert!(options(further).disk.secrets.is_some());
        assert!(options("option formatted-over\noption encrypt raven\n").disk.is_formatted_over);
        for wrong in [
            "option encrypt\n",
            "option encrypt raven 01234-56789 much\n",
            "option media iso\noption encrypt \"seven crows\"\n",
            "option file-system duff\noption repair-cut-off\noption encrypt \"seven crows\"\n",
            "option formatted-over\n",
            "option media iso\noption target-disk 200 installed\noption encrypt raven\noption formatted-over\n",
        ] {
            assert!(parse(wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn what_is_done_to_the_disk_image() {
        assert_eq!(options("option zero-sector 83968\noption zero-sector 83976\n").disk.zero_sectors, [83968, 83976]);
        assert_eq!(options("option disk-size 1024\n").disk.grown_to_mib, Some(1024));
        let fault = options("option disk-fault write 100000\n").config.disks.fault;
        assert_eq!(fault, Some(DiskFault { write: true, times: None, place: FaultPlace::Sector(100_000) }));
        let fault = options("option disk-fault read free+4000\n").config.disks.fault;
        assert_eq!(fault, Some(DiskFault { write: false, times: None, place: FaultPlace::Free(4000) }));
        let fault = options("option disk-fault write:3 100000\n").config.disks.fault;
        assert_eq!(fault, Some(DiskFault { write: true, times: Some(3), place: FaultPlace::Sector(100_000) }));
        for refused in ["write:0", "write:", "write:x", "erase:1"] {
            assert!(parse(&format!("option disk-fault {refused} 100000\n")).is_err(), "{refused}");
        }
        let swaps = options("option swap 32\noption disk-fault read swap+8\n");
        assert_eq!(swaps.disk.swap_mib, 32);
        assert_eq!(swaps.config.disks.fault, Some(DiskFault { write: false, times: None, place: FaultPlace::Swap(8) }));
        let disks = options("option target-disk 40\noption target-disk 40 duff:DATA\noption disk-fault write free+1 target2\n").config.disks;
        assert_eq!(disks.special, Some(Special { index: 1, partition: "DATA".into() }));
        let settings = "option start-settings \"language = it\"\n";
        let fault = options(&format!("{settings}option disk-fault write start-settings\n")).config.disks.fault;
        assert_eq!(fault, Some(DiskFault { write: true, times: None, place: FaultPlace::BootFile("/DUFFOS/SETTINGS.TXT") }));
        assert!(parse("option disk-fault write start-settings\n").is_err());
        let fault = options("option next-start safe\noption disk-fault write next-start\n").config.disks.fault;
        assert_eq!(fault, Some(DiskFault { write: true, times: None, place: FaultPlace::BootFile("/DUFFOS/NEXT.TXT") }));
        assert!(parse("option disk-fault write next-start\n").is_err());

        let added = options("option add-file tests/old.app /Old/old.app\noption add-file \"a b.txt\" \"/Home/a b.txt\"\n");
        let file = |file: &str, names: [&str; 2]| AddedFile { file: file.into(), volume_path: names.map(String::from).into() };
        assert_eq!(
            added.disk.added.files,
            [file("tests/old.app", ["Old", "old.app"]), file("a b.txt", ["Home", "a b.txt"])]
        );
        assert_eq!(options("option users Anna:secret Bruno::standard\n").disk.added.users.len(), 2);
        for wrong in [
            "option zero-sector first\n",
            "option disk-size large\n",
            "option disk-fault spin 5\n",
            "option disk-fault read\n",
            "option disk-fault read free+\n",
            "option disk-fault read free+x\n",
            "option disk-fault read swap+\n",
            "option swap\n",
            "option swap 32\noption media iso\n",
            // The disk comes first, and then what is wrong with it.
            "option disk-fault read 5 target\noption target-disk 40\n",
            "option zero-sector 5 target\n",
            "option add-file\n",
            "option add-file tests/old.app\n",
            "option add-file tests/old.app Old/old.app\n",
            "option add-file tests/old.app /Old/\n",
            "option add-file tests/old.app /Old/../old.app\n",
            // The image that is kept is the one the scenario before left.
            "option keep-image\noption add-file tests/old.app /Old/old.app\n",
            "option keep-image\noption users Anna\n",
            "option keep-image\noption port libc/tests/every /every.app\n",
            "option port libc/tests/every\n",
            "option port-tests ports/lua\n",
            "option users\n",
            "option users Anna Bruno:secret:guest\n",
        ] {
            assert!(parse(wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn what_a_machine_starts_from() {
        let disks = |script: &str| options(script).config.disks;
        assert_eq!(disks("sleep 5\n"), Default::default());
        assert_eq!(disks("option media iso+disk\n").media, Media::IsoAndDisk);
        assert_eq!(disks("option disk-bus virtio\n").bus, Bus::Virtio);
        for (name, disk_image, iso) in [
            ("disk", true, false),
            ("iso", false, true),
            ("iso+disk", true, true),
            ("iso-as-disk", false, true),
            ("target", false, false),
        ] {
            let media = disks(&format!("option target-disk 64\noption media {name}\n")).media;
            assert_eq!((media.has_disk_image(), media.has_iso()), (disk_image, iso), "{name}");
        }
        for wrong in [
            "option media floppy\n",
            "option media\n",
            "option disk-bus ide\n",
            // There is no disk image to do this to.
            "option media iso\noption keep-image\n",
            "option media iso\noption disk-size 1024\n",
            "option media iso-as-disk\noption zero-sector 5\n",
            "option media target\n",
        ] {
            assert!(parse(wrong).is_err(), "{wrong:?}");
        }
        // A disk that the scenario before left need not be the image.
        assert!(options("option media target\noption target-disk 64\noption keep-image\n").disk.keep_image);
    }

    #[test]
    fn further_disks_have_a_size_contents_and_a_bus() {
        let script = "option target-disk 160 system\noption target-disk 48 usb mbr\noption target-disk 64\n";
        let options = options(script);
        let target = |name: &str, bus: Bus| Target { name: name.into(), bus, sector_bytes: 512, comes_late: false };
        assert_eq!(
            options.config.disks.targets,
            [target("target", Bus::Sata), target("target2", Bus::Usb), target("target3", Bus::Sata)]
        );
        let further = |mib: u32, contents: Contents| Further { mib, contents, sector_bytes: 512, zero_sectors: vec![] };
        assert_eq!(
            options.disk.targets,
            [further(160, Contents::System), further(48, Contents::Mbr), further(64, Contents::Empty)]
        );
        // The machine has a controller for one that comes later.
        let later = self::options("option target-disk 64 usb later\n").config;
        assert!(later.disks.targets[0].comes_late && later.usb.devices == Some(Vec::new()));
        let with_manager = self::options("option target-disk 600 setup\noption target-disk 700 windows+setup nvme\n").disk;
        assert_eq!(with_manager.targets, [further(600, Contents::Setup), further(700, Contents::WindowsAndSetup)]);
        assert!(with_manager.has_further_system() && with_manager.needs_stand_in());
        let files = self::options("option target-disk 80 mbr/fat32:STICK+duff:Data usb\noption zero-sector 99 target\n");
        assert_eq!(files.disk.targets[0].contents, Contents::Volumes(Volumes::parse("mbr/fat32:STICK+duff:Data").unwrap()));
        assert_eq!((&files.disk.targets[0].zero_sectors[..], main_partitions(&files)), (&[99][..], vec!["DuffOS".into(), "STICK".into()]));
        for wrong in [
            "option target-disk\n",
            "option target-disk system\n",
            "option target-disk 0\n",
            "option target-disk 64 full\n",
            "option target-disk 64 later\n",
            "option target-disk 64 nvme later\n",
            "option media target\noption target-disk 64 usb later\n",
        ] {
            assert!(parse(wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn something_is_done_to_the_boot_files() {
        let with = |lines: &str| parse(&format!("option target-disk 600 setup\n{lines}")).map(|(options, _)| options);
        let options = with("option boot-files damaged-record\noption boot-files update\n").unwrap().disk;
        assert_eq!(options.boot_changes, [BootChange::DamagedRecord, BootChange::Update("next-version".into())]);
        assert_eq!(options.update(), Some("next-version"));
        let update = with("option boot-files update fails-at-start,crash-test\n").unwrap().disk;
        assert_eq!(update.update(), Some("next-version,fails-at-start,crash-test"));
        for (word, change) in [
            ("version", BootChange::Version("next-version".into())),
            ("update-without-programs", BootChange::UpdateWithoutPrograms("next-version".into())),
        ] {
            let options = with(&format!("option boot-files {word}\n")).unwrap().disk;
            assert_eq!((options.update(), &options.boot_changes), (Some("next-version"), &vec![change]));
        }
        assert_eq!(with("option disk-fault write record\n").unwrap().disk.update(), None);
        let options = with("option boot-files before\noption boot-files little-room 2000\n").unwrap().disk;
        assert_eq!(options.boot_changes, [BootChange::Before, BootChange::LittleRoom(2_048_000)]);
        let options = with("option boot-files nearly-full 100\n").unwrap().disk;
        assert_eq!(options.boot_changes, [BootChange::NearlyFull(102_400)]);
        assert_eq!(with("option boot-files damaged-before\n").unwrap().disk.boot_changes, [BootChange::DamagedBefore]);
        assert!(with("option boot-files little-room\n").is_err());
        assert!(with("option boot-files\n").is_err());
        assert!(with("option boot-files other\n").is_err());
        let kernel = with("option disk-fault read kernel\n").unwrap().config.disks.fault;
        assert_eq!(kernel, Some(DiskFault { write: false, times: None, place: FaultPlace::UsedKernel }));
        for wrong in ["option boot-files no-record\n", "option disk-fault write record\n", "option disk-fault read kernel\n"] {
            assert!(parse(wrong).is_err(), "{wrong:?}");
            assert!(parse(&format!("option target-disk 160 installed\n{wrong}")).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn a_disk_can_have_sectors_of_4096_bytes() {
        let disks = |script: &str| options(script).config.disks;
        assert_eq!(disks("sleep 5\n").sector_bytes, 512);
        assert_eq!(disks("option disk-bus nvme\noption sector-size 4096\n").sector_bytes, 4096);
        // Each further disk says it for itself, and can be made for others than it has.
        let further = options(
            "option target-disk 600 installed usb 4096\noption target-disk 64\n\
             option target-disk 160 installed usb 512-on-4096\noption target-disk 600 installed 4096-on-512\n",
        );
        let made_for: Vec<u32> = further.disk.targets.iter().map(|target| target.sector_bytes).collect();
        let has: Vec<u32> = further.config.disks.targets.iter().map(|target| target.sector_bytes).collect();
        assert_eq!((further.config.disks.sector_bytes, made_for, has), (
            512,
            vec![4096, 512, 512, 4096],
            vec![4096, 512, 4096, 512]
        ));
        for wrong in [
            "option sector-size\n",
            "option disk-bus nvme\noption sector-size 2048\n",
            // On SATA, which is what a disk is on if nobody says something else.
            "option sector-size 4096\n",
            "option target-disk 600 installed 4096\n",
            "option target-disk 600 windows nvme 4096\n",
            "option target-disk 600 linux 4096\n",
            "option target-disk 900 windows+setup nvme 4096\n",
            "option target-disk 600 usb 4096-on-\n",
            "option target-disk 600 usb 4096-on-1024\n",
            "option media iso-as-disk\noption disk-bus usb\noption sector-size 4096\n",
        ] {
            assert!(parse(wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn a_script_says_which_file_system_the_system_is_on() {
        assert_eq!(options("sleep 5\n").disk.file_system, None);
        assert_eq!(options("option file-system duff\n").disk.file_system, Some(VolumeKind::Duff));
        // What is damaged goes by that: something is lost on DuffFS only.
        let lost = Damage::Lost("/Home/a.txt".into());
        assert_eq!(options("option damage lost /Home/a.txt\n").disk.damages, [(None, lost.clone())]);
        let damaged = options("option media iso\noption target-disk 700 setup\noption damage lost /Home/a.txt target\n").disk;
        assert_eq!(damaged.damages, [(Some(0), lost)]);
        let further = "option media target\noption target-disk 160 installed\noption file-system fat32\n";
        assert_eq!(options(further).disk.file_system, Some(VolumeKind::Fat32));
        for wrong in [
            "option file-system\n",
            "option file-system ext4\n",
            "option media iso\noption file-system duff\n",
            "option file-system duff\noption newer-volume broken\n",
            "host-cuts\n",
            "host-synced /tmp/a.txt a\n",
            "option record-writes\noption disk-fault read 5\n",
            "option media iso\noption record-writes\n",
            "option disk-locked\n",
            "option disk-bus usb\noption disk-locked loudly\n",
            "option disk-bus usb\noption disk-locked silently\noption disk-fault read 5\n",
            "option newer-volume unreadable\n",
            "option file-system fat32\noption newer-volume unreadable\n",
            "option repair-cut-off\n",
            "option damage circle /Home/a.txt\n",
            "option file-system duff\noption damage circle /Home/a.txt\n",
            "option file-system fat32\noption damage flood /Home/a.txt\n",
            "option file-system fat32\noption damage crossed /Home/a.txt\n",
            "option file-system fat32\noption damage lost /Home/a.txt\n",
            "option media iso\noption damage lost /Home/a.txt\n",
            "option damage lost /Home/a.txt target\n",
            "option target-disk 700 windows\noption damage lost /Home/a.txt target\n",
            "option target-disk 700 setup\noption damage circle /Home/a.txt target\n",
            "option media iso\noption target-disk 64\noption file-system duff\n",
        ] {
            assert!(parse(wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn what_a_further_disk_holds_says_what_has_to_be_built() {
        let holds = |script: &str| {
            let disk = options(script).disk;
            (disk.has_further_system(), disk.needs_stand_in())
        };
        assert_eq!(holds("option target-disk 64\n"), (false, false));
        assert_eq!(holds("option target-disk 64\noption target-disk 160 installed\n"), (true, false));
        assert_eq!(holds("option target-disk 256 usb windows\n"), (false, true));
    }

    #[test]
    fn the_host_looks_at_a_disk_the_machine_has() {
        assert_eq!(disks_of(&options("sleep 5\n")), ["image"]);
        assert_eq!(disks_of(&options("option target-disk 64\noption target-disk 64\n")), ["image", "target", "target2"]);
        assert_eq!(disks_of(&options("option media iso\noption target-disk 64\n")), ["target"]);
        assert!(disks_of(&options("option media iso\n")).is_empty());
        assert!(parse("option target-disk 64\nhost-on target \"EFI System\"\nhost-on image\nhost-same\n").is_ok());
        assert!(parse("option target-disk 64\nhost-table target \"1 partition\"\nhost-table image\n").is_ok());
        for wrong in [
            "host-on\n",
            "host-on target\n",
            "option target-disk 64\nhost-on target2\n",
            "option media iso\nhost-on image\n",
            "option media iso\nhost-same\n",
            "host-table\n",
            "host-table target\n",
        ] {
            assert!(parse(wrong).is_err(), "{wrong:?}");
        }
    }
}
