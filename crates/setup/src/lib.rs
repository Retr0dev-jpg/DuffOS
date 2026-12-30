//! Installing DuffOS onto a disk.
//!
//! * [`look`](look()): what is on a disk, whose it is, and what is free. Nothing is
//!   written.
//! * [`survey`]: how much there is to copy.
//! * [`plan`](plan()): what would be done, in words, and why something cannot be.
//!   Nothing is written.
//! * [`install`](install()): does exactly that, if the disk is still as it was.
//! * [`mend_start`]: puts the files in order that start the system that runs.
//!
//! There is no window here and no system call. A disk is a
//! [`BlockDevice`](duffos_fs::block::BlockDevice), the firmware a
//! [`Variables`](duffos_boot::entry::Variables), the files come from a
//! [`Source`], and the file systems from [`Volumes`]. So all of it runs on the
//! build machine, on disks that fail and on disks that lose their power.
//!
//! # What holds on the disk of somebody who has another system on it
//!
//! * A partition is never moved, made smaller or taken away, except when the
//!   whole disk is erased, which is a choice of its own.
//! * Everything DuffOS gets is written and compared while it still lies in room
//!   that belongs to nobody, the boot files too. Then the partition table
//!   changes, one copy after the other, so that at every moment one of them is
//!   in order. The entry in the firmware comes last. Whenever the power goes, the
//!   other systems start as before, and DuffOS is there as a whole or not at
//!   all.
//! * The EFI partition of another system is used only if a check finds nothing
//!   wrong with it. Writes to it keep their order down to the medium.
//! * A write outside of what the plan names does not reach the disk, whatever
//!   mistake is behind it.
//! * Where something cannot be told for certain, DuffOS stays away: from a
//!   partition table with something odd about it, from an EFI partition that
//!   another system may still be using while it sleeps.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod device;
mod efi;
mod ids;
mod install;
mod lock;
mod look;
mod mend;
mod people;
mod picture;
mod plan;
mod refused;
mod repaired;
mod source;
mod swap;
mod volumes;
mod ways;
mod words;

pub use device::{Guarded, MIB, Run, clear_ends, zero};
pub use efi::{BootError, BootFiles, EfiView, NoBootFiles, OwnFiles, Unusable, WithoutEntry, write_boot_files};
pub use ids::new_guid;
pub use install::{Done, Entry, Failed, Left, Step, Tools, Why, install};
pub use lock::Lock;
pub use look::{Closed, DiskView, Division, Kind, Part, ROOT_NAME, RootView, System, look};
pub use mend::{Mended, NotMended, Running, mend_start};
pub use people::{AllUsers, OneUser, People};
pub use picture::{Owner, Room, Stripe, widths, with_gaps};
pub use plan::{Obstacle, Plan, Way, Wish, is_only_for_this_duffos, least_beside, plan};
pub use refused::Refused;
pub use repaired::{Places, Repaired};
pub use source::{CERTIFICATE_FILE, KERNEL_FILE, LIVE_ICON, Load, MANAGER_FILE, NoLoad, NoSource, Source, survey, version_file};
pub use volumes::{NewVolume, SystemVolumes, Volumes};
pub use ways::{Choice, Reason, Ways, What, planned, version_on};
pub use words::{ContentName, Size, UNNAMED};
