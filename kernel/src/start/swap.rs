//! The start of swap: which partition is used for it, if one is.
//!
//! Only one that belongs to this computer, and only if the system does as well. A disk that somebody
//! can take out takes the memory of the programs along. And a system that runs from a stick, or from
//! memory, is a guest: it writes nothing to the disks it finds.

use duffos_fs::block::Partition;
use duffos_fs::disk::Place;
use duffos_fs::gpt::{self, GptPartition};
use duffos_fs::swap::{PARTITION_TYPE, look};
use duffos_registry::system::SWAP;

use crate::boot::{self, origin};
use crate::drivers::disk::{self, DiskRef};
use crate::klog::{log_info, log_ok, log_warn};
use crate::mm::memmap::PAGE_SIZE;
use crate::mm::swap;
use crate::util::Mib;
use crate::{settings, user};

/// Starts swap, if there is a partition for it. That is after the registry, which may say no, and
/// before the first program of the user, who may have more memory with it.
pub fn start_swap() {
    if boot::safe_mode() {
        log_info!("Swap: not started (safe mode)");
        return;
    }
    if !settings::get().swap {
        swap::leave_off();
        log_info!("No swap: the registry says so ({SWAP} = no)");
        return;
    }
    let Some(root) = origin::root().and_then(|root| disk::open(root.disk)).filter(is_of_this_computer) else {
        log_info!("No swap: the system does not run from a disk of this computer");
        return;
    };
    // The disk that the system is on first. If there are two systems, each has its own that way.
    let own = root.number();
    let others = (0..disk::count()).filter(|&number| number != own).filter_map(disk::open).filter(is_of_this_computer);
    let mut is_any_there = false;
    for disk in [root].into_iter().chain(others) {
        for partition in partitions(&disk) {
            is_any_there = true;
            if start_on(&disk, &partition) {
                return;
            }
        }
    }
    // Why one that is there is not used is in the log already.
    if !is_any_there {
        log_info!("No swap: no disk has a partition for it");
    }
}

fn is_of_this_computer(disk: &DiskRef) -> bool {
    matches!(disk.place(), Place::Sata { .. } | Place::Nvme { .. }) && !disk.can_be_taken_out()
}

/// The partitions of a disk that say they are for swap. What is wrong with its table is in the log already.
fn partitions(disk: &DiskRef) -> impl Iterator<Item = GptPartition> + use<> {
    let mut device = disk.clone();
    // Where another system has divided the disk anew, somebody else has that room by now.
    let table = gpt::read(&mut device).ok().filter(|table| !table.is_left_over(&mut device).unwrap_or(true));
    let partitions = table.map(|table| table.partitions).unwrap_or_default();
    partitions.into_iter().filter(|partition| partition.type_guid == PARTITION_TYPE)
}

/// Uses a partition, if it is what it says. Returns whether it does.
fn start_on(disk: &DiskRef, partition: &GptPartition) -> bool {
    let (first, sectors) = (partition.first_lba, partition.sectors());
    let place = (partition.number, disk.number());
    let not_used = |why: &dyn core::fmt::Display| {
        log_warn!("Swap — partition {} of disk {} is not used: {why}", place.0, place.1);
        false
    };
    let Some(in_use) = disk.set_in_use(first, sectors) else {
        return not_used(&"somebody else uses it");
    };
    let mut device = match Partition::new(disk.clone(), first, sectors) {
        Ok(device) => device,
        Err(error) => return not_used(&error),
    };
    let pages = match look(&mut device) {
        Ok(pages) => pages,
        Err(error) => return not_used(&error),
    };
    if let Err(error) = swap::start(device, pages, in_use) {
        return not_used(&error);
    }
    let limit = user::allow_more(pages);
    log_ok!(
        "Started swap ({}, partition {} of disk {}; a program may have up to {} from here on)",
        Mib((pages + 1) * PAGE_SIZE),
        place.0,
        place.1,
        Mib(limit)
    );
    true
}
