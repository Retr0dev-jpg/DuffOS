//! How DuffOS starts, as far as it can be decided without hardware.
//!
//! The firmware starts a program from the EFI partition of a disk: the kernel
//! itself on a stick or a CD, and on a computer DuffOS was installed on the
//! *boot manager*, a small program that starts the kernel. What the two of
//! them, the installer and the updates have to agree on is here, once:
//!
//! * [`origin`]: which disk a start came from, and which volume is the root,
//! * [`options`]: what the kernel is told when it is started,
//! * [`secure`]: whether the firmware asks for signatures,
//! * [`signature`]: who has signed a program for the firmware,
//! * [`record`]: the *boot record*, a small file that says which version of
//!   DuffOS is started and how the last starts went, and every decision that
//!   is made from it,
//! * [`manager`]: what the boot manager does with it, step by step,
//! * [`next`]: what the running system can ask of the next start, and where that is
//!   written down if there is no boot manager,
//! * [`settings`]: a copy of the few settings that a start has to know before it
//!   can read the volume of the system,
//! * [`proof`]: when a start counts as good, and when a new version has had
//!   its chance,
//! * [`doubt`]: whether the computer will start a new kernel, with Secure Boot,
//! * [`entry`]: the list of systems the firmware can start,
//! * [`variables`]: which variables of the firmware a program may use for that,
//! * [`ended`]: what a start has ended with while the firmware was asked for one,
//! * [`runtime`]: what the memory of the firmware is used for when it is asked
//!   while the system runs,
//! * [`update`]: having the next start try a new version, and what a good start
//!   puts in order after it,
//! * [`volume`]: where all that is on the EFI partition, and how it is written
//!   so that a power cut leaves the old or the new.
//!
//! The record is read before anything else works, in a program that cannot ask
//! anybody for help. So nothing in here fails because of what it reads:
//! whatever is on the disk or comes from the firmware, there is an answer, and
//! where it is a guess it says so.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod doubt;
pub mod ended;
pub mod entry;
pub mod manager;
pub mod next;
pub mod options;
pub mod origin;
mod path;
pub mod proof;
pub mod record;
pub mod runtime;
pub mod sector;
pub mod secure;
pub mod settings;
pub mod signature;
pub mod update;
pub mod variables;
pub mod volume;
