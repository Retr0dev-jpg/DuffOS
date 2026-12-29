//! The start of the disks: their drivers, the search for the volume of the
//! system, mounting it as `/`, and the folders that have to be on it.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_boot::origin::{Candidate, Doubt, Origin, Root, SeenDisk, Why, choose_root};
use duffos_boot::settings::StartSettings;
use duffos_fs::block::{BlockDevice, BlockError, Partition, SECTOR_SIZE};
use duffos_fs::disk::Place;
use duffos_fs::gpt::{self, GptError, GptPartition, Guid};
use duffos_fs::probe::{self, Content};
use duffos_fs::{FsError, Listing, VolumeKind, upkeep};
use duffos_guard::view::View;
use duffos_kcore::nvme::MOST_NAMESPACES;
use duffos_kcore::settings::Language;

use super::root;
use crate::boot::{LiveImage, origin};
use crate::drivers::ahci::{self, PortOutcome};
use crate::drivers::disk::InUse;
use crate::drivers::ramdisk::RamDisk;
use crate::drivers::{disk, nvme, pci, usb};
use crate::disklock::{self, Locked};
use crate::fs::open::{self, Encryption, Opened};
use crate::klog::{log_fail, log_info, log_ok, log_warn};
use crate::logfile::LogFile;
use crate::util::Mib;
use crate::{crash, fs, users};

/// Starts the storage drivers: takes over the AHCI controllers and registers
/// the disks behind them, then the NVMe disks, then the disks on the USB ports.
/// The disk image of a live medium becomes a disk of its own, ahead of all
/// others, so that its file system is the one that gets mounted.
pub fn start_storage_driver(live_image: Option<LiveImage>) {
    if let Some(image) = live_image {
        register_live_image(image);
    }
    let mut ahci_controllers = 0;
    for device in pci::devices().iter().filter(|device| device.is_ahci()) {
        ahci_controllers += 1;
        start_ahci_controller(device);
    }
    let mut nvme_controllers = 0;
    for device in pci::devices().iter().filter(|device| device.is_nvme()) {
        nvme_controllers += 1;
        start_nvme_controller(device);
    }
    // USB disks come after the others, in the order of their ports.
    usb::register_disks();
    let found = |here: fn(&Place) -> bool| {
        (0..disk::count()).filter_map(disk::open).filter(|disk| here(disk.place())).count()
    };
    let ram_disks = found(|place| matches!(place, Place::Memory));
    let sata_disks = found(|place| matches!(place, Place::Sata { .. }));
    let nvme_disks = found(|place| matches!(place, Place::Nvme { .. }));
    let usb_disks = found(|place| matches!(place, Place::Usb { .. }));
    let started: Vec<String> = [("AHCI", sata_disks), ("NVMe", nvme_disks), ("USB", usb_disks)]
        .into_iter()
        .filter(|&(_, disks)| disks > 0)
        .map(|(driver, disks)| format!("{driver}, {disks} {}", if disks == 1 { "disk" } else { "disks" }))
        .collect();
    if !started.is_empty() {
        log_ok!("Started storage driver ({})", started.join("; "));
    } else {
        // What could have held a disk decides what is said to be missing.
        let (missing, hint) = match (ahci_controllers, nvme_controllers, usb::has_controller()) {
            (0, 0, false) => ("AHCI controller", "; the disk must be attached to a SATA or an NVMe controller"),
            (0, 0, true) => (
                "AHCI controller and no USB disk",
                "; the disk must be attached to a SATA or an NVMe controller or to a USB port",
            ),
            (_, 0, false) => ("SATA disk", ""),
            (_, 0, true) => ("SATA disk and no USB disk", ""),
            (0, _, false) => ("NVMe disk", ""),
            (0, _, true) => ("NVMe disk and no USB disk", ""),
            (_, _, false) => ("SATA disk and no NVMe disk", ""),
            (_, _, true) => ("SATA disk, no NVMe disk and no USB disk", ""),
        };
        if ram_disks > 0 {
            // A system started from a live medium needs no disk of its own.
            log_info!("No {missing} found; the RAM disk is the only disk");
        } else {
            log_fail!("Storage driver — no {missing} found{hint}");
        }
    }
    if sata_disks + nvme_disks == 0
        && let Some(raid) = pci::devices().iter().find(|device| device.is_intel_raid())
    {
        log_info!(
            "The disks may be behind the RAID controller at {}; set the storage mode to AHCI or NVMe in the setup of the computer",
            raid.location
        );
    }
}

/// Makes a disk of the image that a live medium has brought into memory.
fn register_live_image(image: LiveImage) {
    // SAFETY: the firmware set the pieces of the image aside for the
    // kernel (memory of the type "loader data"), so the frame allocator
    // never hands them out and nothing else refers to them; all RAM is
    // identity mapped writable.
    let disk = unsafe { RamDisk::new(image.chunk_addresses(), image.chunk_bytes, image.bytes) };
    match disk.and_then(|disk| disk::register("RAM disk".into(), Place::Memory, disk).ok()) {
        Some(disk) => {
            let number = disk.number();
            log_ok!(
                "Registered live image as disk {number} (RAM disk, {}, {} sectors)",
                Mib(image.bytes),
                image.bytes / SECTOR_SIZE as u64
            );
            log_info!(
                "Disk {number} exists in memory only: what is written to it is lost when the computer is switched off or restarted"
            );
        }
        None => log_fail!("RAM disk — the live image in memory is not a whole number of sectors"),
    }
}

/// Takes over an AHCI controller and registers the disks on its ports.
fn start_ahci_controller(device: &pci::Device) {
    let mut host = match ahci::init(device) {
        Ok(host) => host,
        Err(error) => {
            log_fail!("AHCI controller at {} — {error}", device.location);
            return;
        }
    };
    log_ok!(
        "Initialized AHCI controller at {} (AHCI {}, {} ports, {} command slots, {}-bit addresses{})",
        device.location,
        host.version,
        host.port_count,
        host.command_slots,
        if host.wide_addresses { 64 } else { 32 },
        if host.taken_from_firmware { ", taken over from the firmware" } else { "" }
    );
    host.let_interrupt(device);
    let mut empty = 0;
    for (port, outcome) in host.ports {
        match outcome {
            PortOutcome::Empty => empty += 1,
            PortOutcome::Other(kind) => log_info!("AHCI port {port}: {kind}, not used"),
            PortOutcome::Failed(error) => log_fail!("AHCI port {port} — {error}"),
            PortOutcome::Disk(found) => {
                let identity = *found.identity();
                let name = format!("{} on AHCI port {port}", identity.model);
                let place = Place::Sata {
                    pci: disk::pci_path(device.location),
                    port: port.into(),
                };
                let disk = match disk::register(name, place, found) {
                    Ok(disk) => disk,
                    Err(error) => {
                        log_info!("AHCI port {port}: {} is not used: {error}", identity.model);
                        continue;
                    }
                };
                log_ok!("Detected SATA disk on AHCI port {port} as {}", disk.description());
                log_info!(
                    "Disk {}: serial number {}, firmware {}, write cache {}",
                    disk.number(),
                    disk.about().serial,
                    identity.firmware,
                    if identity.write_cache_enabled { "on" } else { "off" }
                );
            }
        }
    }
    if empty > 0 {
        log_info!("AHCI controller at {}: {empty} ports without a device", device.location);
    }
}

/// Takes over an NVMe controller and registers its namespaces, each of which is
/// a disk.
fn start_nvme_controller(device: &pci::Device) {
    let location = device.location;
    let host = match nvme::init(device) {
        Ok(host) => host,
        Err(error) => {
            log_fail!("NVMe controller at {location} — {error}");
            return;
        }
    };
    let several = host.namespaces.len() != 1;
    log_ok!(
        "Initialized NVMe controller at {location} (NVMe {}, {} {}, up to {} KiB in one request)",
        host.version,
        host.namespaces.len(),
        if several { "namespaces" } else { "namespace" },
        host.max_bytes() / 1024
    );
    if host.more {
        log_info!("NVMe controller at {location}: only the first {MOST_NAMESPACES} of its namespaces are looked at");
    }
    for (number, found) in &host.namespaces {
        if let Err(unused) = found {
            log_info!("NVMe controller at {location}: namespace {number} is not used: {unused}");
        }
    }
    let info = host.info;
    let disks = match host.start() {
        Ok(disks) => disks,
        Err(error) => {
            log_fail!("NVMe controller at {location} — {error}");
            return;
        }
    };
    for (namespace, found) in disks {
        // Nearly every controller has one, and then its number says nothing.
        let which = if several { format!(", namespace {namespace}") } else { String::new() };
        let name = format!("{} on controller {location}{which}", info.model);
        let place = Place::Nvme {
            pci: disk::pci_path(location),
            namespace,
        };
        let disk = match disk::register(name, place, found) {
            Ok(disk) => disk,
            Err(error) => {
                log_info!("NVMe controller at {location}: namespace {namespace} is not used: {error}");
                continue;
            }
        };
        let comma = if several { "," } else { "" };
        log_ok!("Detected NVMe disk on controller {location}{which}{comma} as {}", disk.description());
        log_info!(
            "Disk {}: serial number {}, firmware {}, {}",
            disk.number(),
            disk.about().serial,
            info.firmware,
            if info.write_cache { "write cache on" } else { "no write cache" }
        );
    }
}

/// GPT name of the partition that holds the root file system. The image
/// builder (`xtask`) gives the partition this name.
const ROOT_PARTITION_NAME: &str = "DuffOS";

/// Where the root file system is.
struct RootPartition {
    /// The number of the disk.
    disk: usize,
    partition: GptPartition,
    /// Whether the primary copy of the partition table of that disk is damaged.
    from_backup: bool,
}

/// Reads the partition table of every disk and returns where the root
/// partition is. Which disk the kernel came from is noted on the way.
///
/// There can be several: DuffOS on the disk of the computer and on a stick, or
/// two sticks with the same image. The one that is meant is on the disk the
/// kernel was started from; [`choose_root`] has the whole rule.
fn find_root_partition() -> Option<RootPartition> {
    let start = origin::start();
    let started_from = start.map_or(&Origin::UNKNOWN, |start| &start.origin);
    let asked = start.and_then(|start| start.options.root);
    let mut candidates = Vec::new();
    let mut partitions = Vec::new();
    // Every disk, in the order of the numbers.
    let mut seen = Vec::new();
    for mut device in (0..disk::count()).filter_map(disk::open) {
        let number = device.number();
        let place = device.place().clone();
        let table = match gpt::read(&mut device) {
            Ok(table) => table,
            Err(error) => {
                seen.push(SeenDisk { place, holds_origin: None });
                match error {
                    GptError::NoTable => log_info!("Disk {number} has no GUID partition table and is not used"),
                    error => log_fail!("Partition table of disk {number} — {error}"),
                }
                continue;
            }
        };
        if table.is_left_over(&mut device).unwrap_or(false) {
            seen.push(SeenDisk { place, holds_origin: None });
            log_warn!("Disk {number} is not used: its first sector is not that of its GUID partition table, so somebody has divided it anew");
            continue;
        }
        if table.from_backup {
            log_warn!("Partition table of disk {number} — the primary copy is damaged; using the backup copy");
        }
        if table.sector_bytes != device.native_sector_bytes() {
            log_info!(
                "Partition table of disk {number} — it was written for {}-byte sectors; it is read that way",
                table.sector_bytes
            );
        }
        log_ok!(
            "Read partition table of disk {number} (GPT, {} {})",
            table.partitions.len(),
            if table.partitions.len() == 1 { "partition" } else { "partitions" }
        );
        let holds_origin = started_from
            .partition
            .is_some_and(|origin| table.partitions.iter().any(|partition| origin.is(partition, table.sector_bytes)));
        seen.push(SeenDisk { place: place.clone(), holds_origin: Some(holds_origin) });
        for partition in table.partitions {
            log_info!(
                "Disk {number} partition {}: {} \"{}\", {}, first sector {}",
                partition.number,
                partition.type_name(),
                partition.name,
                Mib(partition.sectors() * SECTOR_SIZE as u64),
                partition.first_lba
            );
            // The one is the type of FAT32, the other one that of DuffFS. Which
            // of them it is then says what is on it.
            let may_be_root = [Guid::BASIC_DATA, Guid::DUFFOS_DATA].contains(&partition.type_guid);
            if !may_be_root || partition.name != ROOT_PARTITION_NAME {
                continue;
            }
            candidates.push(Candidate {
                disk: number,
                place: place.clone(),
                guid: partition.unique_guid,
                holds_origin,
            });
            partitions.push((partition, table.from_backup));
        }
    }
    let origin_disk = started_from.find_disk(&seen);
    if let Some(number) = origin_disk {
        origin::note_disk(number);
    }
    let root = choose_root(started_from, asked, &candidates)?;
    let disk = candidates[root.index].disk;
    report_root(&root, disk, started_from, origin_disk);
    for (index, (candidate, (partition, _))) in candidates.iter().zip(&partitions).enumerate() {
        if index != root.index {
            log_info!(
                "Disk {} partition {} is not used: disk {disk} already provides the root file system",
                candidate.disk,
                partition.number
            );
        }
    }
    let (partition, from_backup) = partitions.swap_remove(root.index);
    Some(RootPartition { disk, partition, from_backup })
}

/// Says in the log why the root is on `disk`, and what there is to doubt about
/// it. `origin_disk` is the disk the kernel came from, if it was found.
fn report_root(root: &Root, disk: usize, started_from: &Origin, origin_disk: Option<usize>) {
    match root.doubt {
        Some(Doubt::NotTheOneAskedFor) => {
            log_warn!(
                "Root file system — the volume this start was told to use is on none of the disks; another one named \"{ROOT_PARTITION_NAME}\" is used"
            );
        }
        Some(Doubt::NotWhereStarted) => {
            match origin_disk {
                Some(origin_disk) => log_warn!(
                    "Root file system — disk {origin_disk}, which DuffOS was started from, has no volume named \"{ROOT_PARTITION_NAME}\"; the first one on another disk is used (disk {disk})"
                ),
                None => log_warn!(
                    "Root file system — the disk DuffOS was started from is not among the disks found ({started_from}); the first volume named \"{ROOT_PARTITION_NAME}\" is used (disk {disk})"
                ),
            }
            return;
        }
        Some(Doubt::Several) => {
            log_warn!(
                "Root file system — several disks have the volume that is meant, and nothing tells them apart; the first of them is used (disk {disk})"
            );
            return;
        }
        None => {}
    }
    match root.why {
        Why::LiveImage => log_ok!("The system was started from a live medium; the volume it has brought along is used"),
        Why::Asked => log_ok!("This start was told to use the volume on disk {disk}"),
        Why::SameDisk => log_ok!("The system was started from disk {disk}; its volume is used"),
        Why::SamePlace => {
            log_info!("Several disks have the volume that is meant; the port says which of them the system was started from");
            log_ok!("The system was started from disk {disk}; its volume is used");
        }
        Why::First => log_info!("The first volume named \"{ROOT_PARTITION_NAME}\" is used (disk {disk})"),
    }
}

/// Puts the primary copy of the partition table of a disk in order again. The
/// result is whether that is done.
fn restore_partition_table(number: usize) -> bool {
    let Some(mut disk) = disk::open(number) else {
        return false;
    };
    match gpt::restore_primary(&mut disk) {
        Ok(()) => log_ok!("Repaired partition table of disk {number} (the primary copy was written again from the backup copy)"),
        Err(error) => {
            log_warn!("Partition table of disk {number} — the primary copy was not put in order: {error}");
            return false;
        }
    }
    true
}

/// The volume of the system as one that somebody has to unlock, if it is encrypted. `found` is
/// what was seen in its partition.
///
/// That something else begins there is not the last word on a partition of this type and with this
/// name. An encrypted volume has a second copy of its key area at the end, which stays there if a
/// program for disks, or another system, writes to the beginning. Whoever has started DuffOS from
/// this disk is asked for the password then. Nothing is written before he has typed it, so whoever
/// has formatted the partition on purpose has lost nothing if he does not. All others who look at a
/// partition go by its beginning.
fn lock_of(number: usize, partition: &GptPartition, found: Result<Content, BlockError>) -> Result<Option<Locked>, FsError> {
    let read = || {
        let disk = disk::open(number).ok_or(FsError::Disk(BlockError::Removed))?;
        Locked::read(disk, partition.number, partition.first_lba, partition.sectors())
    };
    match found {
        Ok(Content::Encrypted) => read().map(Some),
        Ok(content) if content != Content::Duff && partition.type_guid == Guid::DUFFOS_DATA => {
            Ok(read().ok().inspect(|_| {
                log_warn!("Root file system — its partition begins with something else ({content}); the copy of the key area at its end is used");
            }))
        }
        _ => Ok(None),
    }
}

/// Opens the volume of the system, which somebody has unlocked if it has an `encryption`. The
/// sectors belong to it for as long as it is mounted. If it cannot be opened the log says why.
fn open_root(
    number: usize,
    partition: &GptPartition,
    encryption: Option<&Encryption>,
    language: Language,
) -> Option<(Opened, InUse)> {
    let (first, sectors) = (partition.first_lba, partition.sectors());
    let place = disk::open(number).and_then(|disk| {
        let in_use = disk.set_in_use(first, sectors)?;
        Some((disk, in_use))
    });
    let Some((disk, in_use)) = place else {
        log_fail!("Root file system — partition {} of disk {number} cannot be opened", partition.number);
        return None;
    };
    if disk.is_write_protected() {
        open::log_write_protection(open::ROOT);
    }
    let device = open::device(disk, first, sectors, encryption).map_err(FsError::from);
    match device.and_then(|device| root::open(device, partition.type_guid, first, language)) {
        Ok(opened) => Some((opened, in_use)),
        Err(error) => {
            was_not_opened(number, partition, error, encryption.is_some());
            None
        }
    }
}

/// Has the log and the user hear why there is no volume of the system.
fn was_not_opened(number: usize, partition: &GptPartition, error: FsError, was_unlocked: bool) {
    log_fail!("Root file system (disk {number}, partition {}) — {error}", partition.number);
    root::was_not_opened(error, was_unlocked);
}

/// Mounts the root file system, starts the file system service and with it the
/// log on the disk, which is the result if it can be kept. `settings` are those that the start
/// knows without the volume: the question for a password is in the language of the user, and so
/// are the report that a repair leaves and the folder of a user who was being removed when the
/// power went.
pub fn mount_root_file_system(settings: &StartSettings) -> Option<LogFile> {
    let Some(RootPartition { disk: number, partition, from_backup }) = find_root_partition() else {
        log_fail!("Root file system — no basic data partition named \"{ROOT_PARTITION_NAME}\" found");
        return None;
    };
    let first = partition.first_lba;
    let place = disk::open(number).ok_or(BlockError::Removed);
    let place = place.and_then(|disk| Partition::new(disk, first, partition.sectors()));
    let encryption = match lock_of(number, &partition, place.and_then(|mut place| probe::look(&mut place))) {
        Ok(None) => None,
        Ok(Some(locked)) => match disklock::unlock_root(locked, settings) {
            Ok(encryption) => Some(encryption),
            Err(why) => {
                log_fail!("Root file system (disk {number}, partition {}) — {why}", partition.number);
                return None;
            }
        },
        Err(error) => {
            was_not_opened(number, &partition, error, false);
            return None;
        }
    };
    let is_protected = || disk::open(number).is_some_and(|disk| disk.is_write_protected());
    let was_known = is_protected();
    let mut opened = open_root(number, &partition, encryption.as_ref(), settings.language);
    if !was_known && is_protected() {
        // The disk has said that only now, when something was to be put in order on it. That is done
        // in memory then.
        drop(opened.take());
        root::hear_anew();
        opened = open_root(number, &partition, encryption.as_ref(), settings.language);
    }
    let (opened, in_use) = opened?;
    // The table has led to a volume, so it is right. A disk that fails is not
    // written to more than it has to be.
    let is_table_right = !(from_backup && opened.disk_works) || restore_partition_table(number);
    if (from_backup || opened.was_damaged) && opened.disk_works && opened.is_sound && is_table_right {
        root::was_repaired();
    }
    let mut volume = opened.volume;
    match volume.info() {
        Ok(info) => log_ok!(
            "Mounted {} volume \"{}\" as / (disk {number}, partition {}; {} total, {} free, {}-byte {})",
            opened.name,
            info.label,
            partition.number,
            Mib(info.total_bytes),
            Mib(info.free_bytes),
            info.cluster_bytes,
            opened.units
        ),
        Err(error) => log_warn!("Root file system — mounted, but its free space is unknown ({error})"),
    }

    if !fs::set_root(volume, in_use) {
        log_fail!("File system service — a root file system is already mounted");
        return None;
    }
    origin::note_root(origin::Root {
        disk: number,
        partition: partition.number,
        guid: partition.unique_guid,
        first: partition.first_lba,
        sectors: partition.sectors(),
    });
    match fs::list_readable("/") {
        Ok(Listing { entries, missing }) => {
            log_ok!("Started file system service (/ has {} entries)", entries.len());
            if let Some(why) = missing {
                log_warn!("File system service — there may be more in / ({why})");
            }
            log_ok!(
                "Started background sync of / ({} s after a change; marked clean after {} s without one)",
                upkeep::SYNC_AFTER_MS / 1000,
                upkeep::SETTLE_AFTER_MS / 1000
            );
            match fs::kind() {
                Some(VolumeKind::Duff) => log_ok!("Started rights of files on / (each has an owner, and says what the others may do)"),
                _ => log_info!("Rights of files are not kept on /: FAT32 has no place for them, so what is closed goes by the folder alone"),
            }
            // First whose they are, and where. Those of a user are made when he signs in.
            users::load(settings.language);
            if !users::has_accounts() {
                prepare_folders(&View::without_accounts());
            }
        }
        Err(error) => {
            log_fail!("File system service — cannot list /: {error}");
            // Whoever cannot see the files cannot see either that there are no users. The volume
            // is there all the same, and the next request may find what this one did not.
            users::load(settings.language);
            return None;
        }
    }
    let log = LogFile::start(disk::open(number)?);
    crash::start(disk::open(number)?, first, encryption);
    log
}

/// Makes sure the folders are there that somebody needs who uses the computer: his home, the
/// Recycle Bin and the desktop. `view` says where they are.
pub fn prepare_folders(view: &View) {
    if fs::is_mounted() {
        prepare_home_folders(view);
        prepare_desktop_folders(view);
    }
}

/// The folders that the File Explorer has places for and that Notepad
/// saves to first.
const HOME_FOLDERS: [&str; 3] = ["/Home", "/Home/Documents", "/Home/Pictures"];

/// Makes sure the folders are there that the file explorer has places for
/// and that Notepad saves to first.
fn prepare_home_folders(view: &View) {
    let folders = HOME_FOLDERS.map(|folder| view.to_disk(folder));
    let mut made = 0;
    for folder in &folders {
        let result = match fs::metadata(folder) {
            Ok(found) if found.is_dir => Ok(()),
            Ok(_) => Err(FsError::NotAFolder),
            Err(FsError::NotFound) => fs::create_dir(folder).map(|()| made += 1),
            Err(error) => Err(error),
        };
        if let Err(error) = result {
            log_warn!("Home folders — {folder}: {error}");
            return;
        }
    }
    log_ok!("Home folders are in place ({}; {made} of them new)", folders.join(", "));
}

/// Makes sure the folders are there that hold the icons of the desktop
/// and what was deleted. A volume that was made by the build tool has both.
/// One that an older DuffOS has used has neither: it gets them here, and its
/// desktop the icons of a new one, which the log says.
fn prepare_desktop_folders(view: &View) {
    use duffos_desk::standard;
    use duffos_fs::WriteMode;

    let (bin, desktop) = (view.to_disk(standard::BIN), view.to_disk(standard::FOLDER));
    match fs::metadata(&bin) {
        Ok(found) if found.is_dir => {}
        Ok(_) => log_warn!("Recycle Bin — {bin} is a file and not a folder"),
        Err(FsError::NotFound) => match fs::create_dir(&bin) {
            Ok(()) => log_ok!("Made the folder of the Recycle Bin ({bin})"),
            Err(error) => log_warn!("Recycle Bin — {bin}: {error}"),
        },
        Err(error) => log_warn!("Recycle Bin — {bin}: {error}"),
    }
    match fs::metadata(&desktop) {
        Ok(found) if found.is_dir => return,
        Ok(_) => {
            log_warn!("Desktop — {desktop} is a file and not a folder; the desktop has no icons");
            return;
        }
        Err(FsError::NotFound) => {}
        Err(error) => {
            log_warn!("Desktop — {desktop}: {error}");
            return;
        }
    }
    if let Err(error) = fs::create_dir(&desktop) {
        log_warn!("Desktop — {desktop}: {error}");
        return;
    }
    let mut made = Vec::new();
    for icon in standard::SEVEN {
        let path = format!("{desktop}/{}", icon.file_name());
        match fs::write(&path, icon.shortcut().text().as_bytes(), WriteMode::Replace) {
            Ok(()) => made.push(icon.label),
            Err(error) => log_warn!("Desktop — {path}: {error}"),
        }
    }
    log_ok!(
        "Made the folder of the desktop ({desktop}, with the {} icons of a new desktop: {})",
        made.len(),
        made.join(", ")
    );
}
