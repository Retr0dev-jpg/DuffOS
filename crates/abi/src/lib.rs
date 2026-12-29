//! The contract between the DuffOS kernel and the programs.
//!
//! Both sides are built from this one source: the kernel, which answers the
//! system calls, and the SDK, which makes them. It holds nothing but
//! numbers and plain structures.
//!
//! # How a program calls the kernel
//!
//! A system call is the software interrupt [`SYSCALL_VECTOR`]. The number of
//! the call ([`call`]) is in the lower half of `rax`, up to six arguments are in
//! `rdi`, `rsi`, `rdx`, `r10`, `r8` and `r9`. The upper half of `rax` is zero, but
//! for the calls about a window, where it can say about which. The answer comes
//! back in `rax`; every other register is as it was. An answer that is not negative is the result; a
//! negative one is an [`Error`] with its sign turned ([`decode`]).
//!
//! Text is a pointer and a length, in UTF-8, never ended by a zero. The
//! kernel checks every pointer and every length against the memory of the
//! program that passed it before it reads or writes there.
//!
//! # Where a program lives
//!
//! Every program has an address space of its own. Its part of it is
//! [`layout::USER_BASE`] to [`layout::USER_END`]; everything else belongs to
//! the kernel and cannot be reached from a program. Where in there it runs, and
//! where its stack and its memory are, the kernel chooses anew at each start; only an
//! executable that is linked to [`layout::IMAGE_BASE`] is always there.
//!
//! # The promise
//!
//! *A program that ran on DuffOS 0.7 runs on every later one*, as the file it
//! is, without being built again. What that asks of whoever changes this
//! crate:
//!
//! * A number is never given a second meaning: not that of a call, of an
//!   error, of a flag or of anything else that is named here. What an
//!   argument means, and how a structure is laid out, never changes.
//!   Something that has to be different is a new call, with a new number,
//!   and the old one stays beside it.
//! * The structures that are here are frozen. One that may have to grow says
//!   how: the program names how much room it has, the kernel fills no more
//!   than that and answers how long the whole is.
//! * What a call does not look at has to be zero, so that it can be given a
//!   meaning later. The SDK passes zeros; a new call answers
//!   [`Error::BadArgument`] to anything else. (The calls of version 1 look
//!   the other way, and stay so.)
//! * A limit may be raised and is never lowered.
//! * What is added is added with the version it came with: a line in the
//!   tables of [`contract`], which say what the contract holds and since
//!   when. A test holds them against a text file for each version, and those
//!   files are never edited.
//!
//! The note of an executable names the version the program was built against,
//! and the kernel starts the programs of [`ABI_OLDEST`] to [`ABI_VERSION`].
//! Programs as they were released with earlier versions of the system lie in
//! `tests/frozen`, and a scenario starts them on every new one.
//!
//! The promise is about what this crate says, and about the events, menus
//! and icons that cross the border as the `duffos-gfx` crate writes them. How
//! things look, the words of the log and what the registry holds are not
//! part of it.
//!
//! # Where things are
//!
//! The numbers of the calls are together in [`call`], the errors in
//! [`Error`], and what holds since which version in [`contract`]. Structures
//! and other numbers lie in a file for each area of the system. All of them
//! are named from the top of this crate, whatever file they are in: a new
//! area gets a file of its own and two lines below, `mod` and `pub use`.

#![no_std]

mod audio;
mod battery;
pub mod call;
pub mod contract;
mod desktop;
mod devices;
mod disklock;
mod disks;
mod error;
mod files;
mod libraries;
mod network;
mod plain;
mod program;
mod starting;
mod system;
mod threads;
mod time;
mod traffic;
mod users;
mod volumes;
mod waiting;

pub use audio::*;
pub use battery::*;
pub use desktop::*;
pub use devices::*;
pub use disklock::*;
pub use disks::*;
pub use error::*;
pub use files::*;
pub use libraries::*;
pub use network::*;
pub use plain::*;
pub use program::*;
pub use starting::*;
pub use system::*;
pub use threads::*;
pub use time::*;
pub use traffic::*;
pub use users::*;
pub use volumes::*;
pub use waiting::*;

/// The version of this contract. It goes up by one with every release of the
/// system that adds something to it; an executable names the version it was
/// built against. Between two releases, what is added waits in the tables of
/// [`contract`] under the number of the next version, and this number is
/// raised once, when the release is made.
pub const ABI_VERSION: u32 = 1;

/// The oldest version of this contract that the kernel still keeps: it starts
/// programs that were built against this one and every later one, up to its
/// own ([`ABI_VERSION`]).
pub const ABI_OLDEST: u32 = 1;

/// The interrupt a program raises to call the kernel.
pub const SYSCALL_VECTOR: u8 = 0x80;

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;

    #[test]
    fn records_are_laid_out_as_documented() {
        assert_eq!(core::mem::size_of::<DateTime>(), 8);
        assert_eq!(DirEntry::HEADER, 24);
        assert_eq!(DirEntry::record_len(0), 24);
        assert_eq!(DirEntry::record_len(1), 32);
        assert_eq!(DirEntry::record_len(8), 32);
        assert_eq!(VolumeRecord::HEADER, 72);
        assert_eq!(VolumeRecord::record_len(0), 72);
        assert_eq!(VolumeRecord::record_len("STICK/Volumes/STICK".len()), 96);
        assert_eq!((TrafficRecord::HEADER, ConnectionRecord::HEADER, KeptOutRecord::HEADER), (32, 64, 40));
        assert_eq!((TrafficRecord::record_len(0), ConnectionRecord::record_len(1), KeptOutRecord::record_len(9)), (32, 72, 56));
        assert_eq!(core::mem::size_of::<ExitInfo>(), 176);
        assert_eq!(core::mem::size_of::<StartInfo>(), 48);
    }

    #[test]
    fn plain_structures_have_no_gaps() {
        use core::mem::size_of;
        assert_eq!(size_of::<StartInfo>(), 2 * 4 + 5 * 8);
        assert_eq!(size_of::<DateTime>(), 2 + 6);
        assert_eq!(size_of::<MemoryInfo>(), 2 * 8);
        assert_eq!(size_of::<DirEntry>(), 8 + size_of::<DateTime>() + 2 * 4);
        assert_eq!(size_of::<VolumeInfo>(), 2 * 8 + 2 * 4 + 32);
        assert_eq!(size_of::<ExitInfo>(), 4 * 4 + 160);
        assert_eq!(size_of::<WindowInfo>(), 4 * 4 + 8);
        assert_eq!(size_of::<WindowSpec>(), 8 + 6 * 4);
        assert_eq!(size_of::<PowerInfo>(), 12 * 4);
        assert_eq!(size_of::<BatteryInfo>(), 12 * 4 + 8 + 2 * 32);
        assert_eq!(size_of::<Appearance>(), 4 * 4 + 16);
        assert_eq!(size_of::<SystemInfo>(), 2 * 8 + 6 * 4 + 32 + 64);
        assert_eq!(size_of::<SystemState>(), 2 * 4 + 4 * 8 + 2 * 4 + 4 * 8 + 2 * 4);
        assert_eq!(size_of::<TaskList>(), 8 + 2 * 4);
        assert_eq!(size_of::<TaskRecord>(), 2 * 8 + 7 * 4 + TaskRecord::NAME_BYTES);
        assert_eq!(size_of::<ThreadSpec>(), 5 * 8 + 4 * 4);
        assert_eq!(size_of::<Text>(), 2 * 8);
        assert_eq!(size_of::<StartRecord>(), 4 * size_of::<Text>() + 3 * 4 + 4);
        assert_eq!(size_of::<PollRecord>(), 4 * 4);
        assert_eq!(size_of::<NetInfo>(), 5 * 8 + 12 * 4 + 4 * 4 + 3 * 4 + 6 + 2 + 48 + 12 + 64);
        assert_eq!(size_of::<Endpoint>(), 4 + 2 * 2);
        assert_eq!(size_of::<Endpoint6>(), 16 + 2 + 6);
        assert_eq!(size_of::<PeerRecord>(), 2 * 16 + 2 * 2 + 4 + 3 + 6 + 3 + 4 + SocketRecord::NAME_BYTES);
        assert_eq!(size_of::<Address6>(), 16 + 4 + 2 + 2);
        assert_eq!(size_of::<NetInfo6>(), 4 * 4 + 3 * 16 + 6 * size_of::<Address6>());
        assert_eq!(size_of::<PingReply>(), 3 * 4 + 4);
        assert_eq!(size_of::<NeighbourRecord>(), 4 + 6 + 2 + 4);
        assert_eq!(size_of::<SocketRecord>(), 4 + 2 * 2 + 2 * 4 + 4 + SocketRecord::NAME_BYTES);
        assert_eq!(size_of::<DiskRecord>(), 8 + 6 * 4 + 64 + 32);
        assert_eq!(size_of::<StreamState>(), 2 * 8 + 4 * 4);
        assert_eq!(size_of::<SoundRecord>(), 6 * 4 + SoundRecord::NAME_BYTES);
        assert_eq!(size_of::<BootInfo>(), 4 * 4 + 2 * 8 + 16 + 2 * 4 + 16 + 3 * 24 + 2 * 4);
        assert_eq!(size_of::<ScreenRecord>(), 6 * 4);
        assert_eq!(size_of::<UsbRecord>(), 4 + 2 * 2 + 6 + 2 + 24 + 56 + 16);
        assert_eq!(size_of::<BluetoothInfo>(), 2 * 8 + 4 + 4 + 24 + 64);
        assert_eq!(size_of::<BluetoothRecord>(), 8 + 4 + 4 + 112);
        assert_eq!(size_of::<UserInfo>(), 4 * 4 + 64 + 8);
        assert_eq!(size_of::<VolumeRecord>(), 6 * 4 + 4 * 8 + 3 * 4 + 2 * 2);
        assert_eq!(size_of::<TrafficRecord>(), 2 * 8 + 2 * 4 + 2 * 2 + 4);
        assert_eq!(size_of::<ConnectionRecord>(), 3 * 8 + 2 * 4 + 16 + 2 * 2 + 4 + 4 * 2);
        assert_eq!(size_of::<KeptOutRecord>(), size_of::<DateTime>() + 16 + 4 + 2 + 2 + 4 * 2);
        assert_eq!(size_of::<NetworkRecord>(), 16 + 2 + 6);
        assert_eq!(size_of::<NewDiskLock>(), 8 + 48 + 64 + 4096);
        assert_eq!(size_of::<DiskLockInfo>(), 2 * 4);
    }

    #[test]
    fn texts_are_cut_where_their_field_ends() {
        let mut disk = DiskRecord::empty();
        assert_eq!((disk.name(), disk.serial()), ("", ""));
        disk.set_texts("QEMU HARDDISK", &"0123456789".repeat(4));
        assert_eq!((disk.name(), disk.serial()), ("QEMU HARDDISK", "01234567890123456789012345678901"));
        let mut device = UsbRecord::empty();
        assert_eq!((device.place(), device.name(), device.driver()), ("", "", ""));
        device.set_texts("5-2", "Lab Echo", "a program with a long name");
        assert_eq!((device.place(), device.name(), device.driver()), ("5-2", "Lab Echo", "a program with a"));
        let mut info = BluetoothInfo::empty();
        info.set_texts("5-2", "Lab Bluetooth");
        assert_eq!((info.place(), info.name()), ("5-2", "Lab Bluetooth"));
        let mut record = BluetoothRecord::empty();
        assert_eq!(record.name(), "");
        // Cut before the character that does not fit any more.
        record.set_name(&"\u{20AC}".repeat(60));
        assert_eq!((record.name().len(), record.name().chars().last()), (111, Some('\u{20AC}')));
        let mut info = BootInfo::empty();
        assert_eq!((info.refused(), info.before(), info.failed()), ("", "", ""));
        // As long as a version can be, and longer.
        for (version, kept) in [("0.8.0-beta", 10), ("123456789012345678901234", 24), ("1234567890123456789012345", 24)] {
            info.set_versions(version, "0.7.0", "");
            assert_eq!((info.refused(), info.before(), info.failed()), (&version[..kept], "0.7.0", ""));
        }
    }

    #[test]
    fn structures_cross_the_border_as_bytes() {
        let entry = DirEntry {
            size: 0x0102_0304_0506_0708,
            modified: DateTime { year: 2026, month: 12, day: 7, hour: 9, minute: 30, second: 15, valid: 1 },
            flags: ENTRY_FOLDER,
            name_len: 5,
        };
        let bytes = bytes_of(&entry);
        assert_eq!(bytes.len(), DirEntry::HEADER);
        assert_eq!(bytes[0], 0x08);
        // Read back from a place that is not aligned for the structure.
        let mut shifted = [0u8; DirEntry::HEADER + 1];
        shifted[1..].copy_from_slice(bytes);
        let back: DirEntry = from_bytes(&shifted[1..]).unwrap();
        assert_eq!(back.size, entry.size);
        assert_eq!(back.modified, entry.modified);
        assert_eq!(back.name_len, 5);
        assert!(from_bytes::<DirEntry>(&bytes[1..]).is_none());
    }
}
