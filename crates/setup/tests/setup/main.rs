//! Installing DuffOS onto disks as people have them.
//!
//! The disks are made here: divided as Windows, Linux and earlier versions of
//! DuffOS divide them, with bytes in every partition that can be compared
//! afterwards. What an installation leaves is read by the crates of the system
//! and by two implementations of FAT32 and of DuffFS that have nothing to do with
//! its drivers.

mod choices;
mod cuts;
mod disk;
mod encrypted;
mod locks;
mod looks;
mod mend;
mod newer;
mod odd;
mod people;
mod repairs;
mod signed;
mod systems;
mod versions;
mod ways;
