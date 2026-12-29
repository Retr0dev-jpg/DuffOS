//! What the program Disks does to a disk: partitions that come, go and get another
//! volume, new partition tables, and images that go to a disk and come from one.
//!
//! * [`pieces`](pieces()): what a window shows of a disk.
//! * [`Plan`]: a change that somebody wants, why it cannot be, and what is lost by it, in
//!   words. Nothing is written.
//! * [`carry_out`]: does exactly that, if the disk is still as it was.
//! * [`Writing`] and [`write_image`]: an image goes to a disk, and is compared.
//! * [`make_image`]: a disk goes to a file.
//!
//! There is no window here and no system call. What is on a disk and what nothing is
//! written to is for [`duffos_setup`] to say, which installs DuffOS beside others: a disk
//! that is refused there is refused here, for the same reason and in the same words.
//!
//! # What holds when the power goes, or the disk fails
//!
//! * A partition that a change is not about keeps every byte, and a write that would go to
//!   it does not reach the disk, whatever mistake is behind it.
//! * The partition table comes last, one copy after the other. A partition that is in it
//!   and is new has a volume that is whole, with nothing in it. If the first copy is the one
//!   that was cut short, it is made again from the second ([`Change::Mend`]): nobody has to
//!   erase the disk for that.
//! * A disk that gets a new table or an image has no table at all until everything else is
//!   on it and was read back. Nobody takes half of an image for a disk that can be used.
//! * Whoever hears that something went wrong hears as well what the disk is like now
//!   ([`Left`]).

#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod change;
mod failed;
mod image;
mod pieces;
mod rescue;
mod work;

pub use change::{Change, NewVolume, Obstacle, Plan, Wish, can, is_not_ours, is_the_word, least_sectors, word};
pub use failed::{Failed, Left, Why};
pub use image::{Contents, Image, NoImage, Writing, write_image};
pub use pieces::{Known, Name, Piece, pieces};
pub use rescue::{Made, Missing, Target, make_image};
pub use work::{Step, Tools, carry_out};
