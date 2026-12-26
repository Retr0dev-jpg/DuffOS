//! Backups: what files were like at different times.
//!
//! * [`plan`](plan()): what is to be backed up, looked up and counted.
//! * [`Store`]: the backups of one computer, in a folder of another volume.
//!   [`Store::back_up`] makes one, [`Store::restore`] puts files back,
//!   [`Store::check`] says what of all of them is still good, [`Store::remove`]
//!   and [`Store::thin`] take old ones away.
//!
//! * [`Choice`] and [`Scope`]: what somebody has chosen about it, as the registry has it:
//!   what is backed up, where to, and how often.
//! * [`extras`]: the settings and the programs, which go into a backup as text.
//!
//! Both volumes are a [`FileSystem`](duffos_fs::FileSystem), so it does not matter
//! which file system is on them.
//!
//! # What is in the folder
//!
//! ```text
//! objects/3f/3fa9...e1        a piece of a file, as it is
//! objects/5c/5c07...9b.gz     one that is packed, because that saves 5 % or more
//! snapshots/2026-12-22 14.30.00.txt     a backup: what there was, and of which pieces
//! ```
//!
//! A file is cut into pieces of 16 MiB. A piece is called by the SHA-256 of its
//! contents, so the same contents are there once, however many files have them and
//! however often they are backed up; and whoever reads a piece knows whether it is
//! still what was written. Nothing refers from one backup to another: each is
//! complete, and any of them can be taken away.
//!
//! The list of a backup is text. After a first line with the version of the format
//! every line has a checksum (CRC-32, eight digits), its number, and what it says:
//!
//! ```text
//! DuffOS backup 1
//! 5f0c11d2 1 made 2026-12-22T14:30:00 pieces 16777216
//! 09ab4c55 2 extra 300 <sum> settings.txt
//! 77d02e10 3 folder 2026-12-20T10:00:00 1:3 /Home
//! c3e4a8f1 4 file 1234 2026-12-20T09:00:00 1:3 <sum> /Home/a b.txt
//! 10f0be9d 5 end 3 <SHA-256 of everything before this line>
//! ```
//!
//! * `made` is when the backup was begun, `pieces` how long a piece is.
//! * `folder` has the time of its last change, and owner and rights (`-` where that
//!   is not known); `file` the same with its length and the pieces in their order,
//!   with commas between them, or `-` if it is empty.
//! * A file of more than 64 pieces goes on in lines `more <how many are above>
//!   <sums>`.
//! * `torn` is a file that was being changed whenever it was read. `unread` is a
//!   file or folder that could not be read. `extra` is something that is not a file
//!   of the volume, as the settings are.
//! * In a path a `\` is written `\{5c}`, and so is every control character: a line
//!   is always one line.
//! * `end` says how many things there are.
//!
//! With `cat`, `zcat` and an editor everything can be had again without this crate.
//!
//! # What holds when the power goes, or the disk is taken out
//!
//! A piece is written as `<sum>.part` and gets its own name when it is on the
//! medium: whatever has the name of a piece was once whole there. A backup is
//! written as `<time>.txt.new` and gets its own name when all of it is on the
//! medium, and all its pieces with it. So a backup is there as a whole or not at
//! all, and the older ones are not touched by a newer one.
//!
//! What was done so far is not lost: every 256 MiB the new pieces get their names, and
//! the files that are copied are entered in the list. The next backup goes on from
//! there. Whatever nobody names in the end is thrown away. An empty file `unfinished`
//! says that there may be such things.
//!
//! # What is not promised
//!
//! A file that has the length and the time of the last backup is taken for the
//! same and not read, unless it was changed just before that backup: a volume keeps
//! the time to two seconds. A program that sets the time of a file back can hide a
//! change. A file that is written to at the very moment it is read, and keeps its
//! length and its time, may be half of this and half of that in the backup; the next
//! one reads it again.
//!
//! No backup is safer than the volume it is on. FAT32 on a disk that brings what it is
//! told to the medium in another order can lose the end of a folder in a power cut,
//! and until a repair nothing in that folder can be read. A volume with a journal does
//! not do that.
//!
//! And nothing is encrypted: whoever has the disk can read the backup.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod choice;
mod error;
pub mod extras;
mod keep;
mod lines;
mod pieces;
mod plan;
mod restore;
mod run;
mod snapshot;
mod store;
#[cfg(test)]
mod tests;

pub use choice::{Choice, Every, Identity, Scope, Today, clock, may_be_chosen};
pub use error::BackupError;
pub use keep::keep;
pub use lines::{Kind, Thing};
pub use pieces::{MAX_PIECE_BYTES, PIECE_BYTES, Trouble};
pub use plan::{Plan, What, plan};
pub use restore::{Answer, Place, Restored, Taken, Wanted};
pub use run::Done;
pub use snapshot::{Name, Snapshot};
pub use store::{Checked, CheckedSnapshot, FOLDER, Progress, Removed, Step, Store, folder_name, is_of_a_store};
