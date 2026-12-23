//! The start of the disks: their drivers, the search for the volume of the
//! system, mounting it as `/`, and the folders that have to be on it.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

use duffos_boot::origin::{Candidate, Doubt, Origin, Root, SeenDisk, Why, choose_root};
use duffos_desk::notices::Kind;
use duffos_fs::block::{BlockDevice, Partition, SECTOR_SIZE};
use duffos_fs::disk::Place;
use duffos_fs::fat32::{Fat32, Rescue};
use duffos_fs::gpt::{self, GptError, GptPartition, Guid};
use duffos_fs::{FileSystem, FsError, upkeep};
use duffos_kcore::nvme::MOST_NAMESPACES;
use duffos_lang::tr;

use crate::boot::{LiveImage, origin};
use crate::drivers::ahci::{self, PortOutcome};
use crate::drivers::ramdisk::RamDisk;
use crate::drivers::{disk, nvme, pci, usb};
use crate::gui::desktop::{self, Notification};
use crate::klog::{log_fail, log_info, log_ok, log_warn};
use crate::logfile::LogFile;
use crate::util::Mib;
use crate::{crash, fs};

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
            if partition.type_guid != Guid::BASIC_DATA || partition.name != ROOT_PARTITION_NAME {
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

/// Whether the root volume, or the partition table in front of it, was damaged
/// and is in order again.
static REPAIRED: AtomicBool = AtomicBool::new(false);

/// Tells the user that the disk was repaired, if it was. The language they have
/// chosen stands on that very disk: so this is said once it is known, and not
/// where the repair is made.
pub fn tell_of_the_repair() {
    if REPAIRED.swap(false, Ordering::Relaxed) {
        desktop::notify_as(Kind::Warning, Notification {
            title: tr("The disk was damaged and has been repaired"),
            text: tr("Your files are still there. If this happens again, copy them to another disk."),
        });
    }
}

/// Says in the log what was damaged on the root file system and taken from its
/// second copy. The result is whether everything is in order again.
fn report_rescue(rescue: &Rescue) -> bool {
    let done = match rescue.not_put_back {
        None => String::from("was used and put in its place"),
        Some(error) if rescue.boot_sector && rescue.fat => {
            // The boot sector may be in its place already.
            format!("is used, but not all is in its place: {error}")
        }
        Some(error) => format!("is used, but could not be put in its place: {error}"),
    };
    if rescue.boot_sector {
        log_warn!("Root file system — its boot sector is damaged; the copy of it {done}");
    }
    if rescue.fat {
        log_warn!("Root file system — its file allocation table is damaged; the second copy {done}");
    }
    rescue.not_put_back.is_none()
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

/// Mounts the root file system, starts the file system service and with it the
/// log on the disk, which is the result if it can be kept.
pub fn mount_root_file_system() -> Option<LogFile> {
    let Some(RootPartition { disk: number, partition, from_backup }) = find_root_partition() else {
        log_fail!("Root file system — no basic data partition named \"{ROOT_PARTITION_NAME}\" found");
        return None;
    };
    // The sectors belong to the volume for as long as it is mounted.
    let (first, sectors) = (partition.first_lba, partition.sectors());
    let device = disk::open(number).and_then(|disk| {
        let in_use = disk.set_in_use(first, sectors)?;
        Some((Partition::new(disk, first, sectors).ok()?, in_use))
    });
    let Some((device, in_use)) = device else {
        log_fail!("Root file system — partition {} of disk {number} cannot be opened", partition.number);
        return None;
    };
    let (mut volume, rescue) = match Fat32::open(device, fs::clock) {
        Ok(opened) => opened,
        Err(error) => {
            log_fail!("Root file system (disk {number}, partition {}) — {error}", partition.number);
            return None;
        }
    };

    let mut repaired = rescue.is_some();
    // Whether the disk has done what it was told, and whether nothing is damaged
    // any more.
    let mut disk_works = rescue.as_ref().is_none_or(report_rescue);
    let mut sound = true;
    if volume.was_dirty() {
        if rescue.is_none() {
            log_warn!("Root file system — it was not unmounted cleanly; checking it");
        }
        match volume.check() {
            Ok(report) => {
                if let Some(rescue) = &report.rescue {
                    repaired = true;
                    disk_works &= report_rescue(rescue);
                }
                sound = report.damage.is_none();
                match report.damage {
                    None => log_ok!(
                        "Checked root file system ({} files, {} folders; freed {} lost clusters, cleared {} stray name entries, removed {} names left by renaming, repaired {} FAT sectors)",
                        report.files,
                        report.folders,
                        report.reclaimed_clusters,
                        report.orphaned_slots,
                        report.second_names,
                        report.mirrored_sectors
                    ),
                    Some(damage) => log_warn!(
                        "Root file system check — {damage}; nothing was repaired and the volume stays marked for checking"
                    ),
                }
            }
            Err(error) => {
                disk_works = false;
                log_fail!("Root file system check — {error}");
            }
        }
    }
    // The table has led to a volume, so it is right. A disk that fails is not
    // written to more than it has to be.
    if from_backup && disk_works {
        repaired = true;
        sound &= restore_partition_table(number);
    }
    REPAIRED.store(repaired && sound && disk_works, Ordering::Relaxed);
    match volume.info() {
        Ok(info) => log_ok!(
            "Mounted FAT32 volume \"{}\" as / (disk {number}, partition {}; {} total, {} free, {}-byte clusters)",
            info.label,
            partition.number,
            Mib(info.total_bytes),
            Mib(info.free_bytes),
            info.cluster_bytes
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
    });
    match fs::list("/") {
        Ok(entries) => {
            log_ok!("Started file system service (/ has {} entries)", entries.len());
            log_ok!(
                "Started background sync of / ({} s after a change; marked clean after {} s without one)",
                upkeep::SYNC_AFTER_MS / 1000,
                upkeep::SETTLE_AFTER_MS / 1000
            );
            prepare_home_folders();
            prepare_desktop_folders();
        }
        Err(error) => {
            log_fail!("File system service — cannot list /: {error}");
            return None;
        }
    }
    let log = LogFile::start(disk::open(number)?);
    crash::start(disk::open(number)?, first);
    log
}

/// The folders that the File Explorer has places for and that Notepad
/// saves to first.
const HOME_FOLDERS: [&str; 3] = ["/Home", "/Home/Documents", "/Home/Pictures"];

/// Makes sure the folders are there that the file explorer has places for
/// and that Notepad saves to first.
fn prepare_home_folders() {
    let folders = HOME_FOLDERS;
    let mut made = 0;
    for folder in folders {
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
fn prepare_desktop_folders() {
    use duffos_desk::standard;
    use duffos_fs::WriteMode;

    match fs::metadata(standard::BIN) {
        Ok(found) if found.is_dir => {}
        Ok(_) => log_warn!("Recycle Bin — {} is a file and not a folder", standard::BIN),
        Err(FsError::NotFound) => match fs::create_dir(standard::BIN) {
            Ok(()) => log_ok!("Made the folder of the Recycle Bin ({})", standard::BIN),
            Err(error) => log_warn!("Recycle Bin — {}: {error}", standard::BIN),
        },
        Err(error) => log_warn!("Recycle Bin — {}: {error}", standard::BIN),
    }
    match fs::metadata(standard::FOLDER) {
        Ok(found) if found.is_dir => return,
        Ok(_) => {
            log_warn!("Desktop — {} is a file and not a folder; the desktop has no icons", standard::FOLDER);
            return;
        }
        Err(FsError::NotFound) => {}
        Err(error) => {
            log_warn!("Desktop — {}: {error}", standard::FOLDER);
            return;
        }
    }
    if let Err(error) = fs::create_dir(standard::FOLDER) {
        log_warn!("Desktop — {}: {error}", standard::FOLDER);
        return;
    }
    let mut made = Vec::new();
    for icon in standard::SEVEN {
        let path = format!("{}/{}", standard::FOLDER, icon.file_name());
        match fs::write(&path, icon.shortcut().text().as_bytes(), WriteMode::Replace) {
            Ok(()) => made.push(icon.label),
            Err(error) => log_warn!("Desktop — {path}: {error}"),
        }
    }
    log_ok!(
        "Made the folder of the desktop ({}, with the {} icons of a new desktop: {})",
        standard::FOLDER,
        made.len(),
        made.join(", ")
    );
}
