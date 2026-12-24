//! Installing DuffOS onto disks as people have them.
//!
//! The disks are made here: divided as Windows, Linux and earlier versions of
//! DuffOS divide them, with bytes in every partition that can be compared
//! afterwards. What an installation leaves is read by the crates of the system
//! and, for the EFI partitions, by an implementation of FAT that has nothing to
//! do with DuffOS.

mod choices;
mod cuts;
mod disk;
mod looks;
mod odd;
mod repairs;
mod signed;
mod systems;
mod versions;
mod ways;
