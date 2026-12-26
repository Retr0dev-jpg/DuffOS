//! Disks: what a block device has to do besides reading and writing to be
//! one, what is known about it, and which of its sectors belong to somebody.

use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use crate::block::{BlockDevice, BlockError, Whole};

/// A disk as the kernel uses it: a block device that says what it is, and
/// that can be switched off and put to sleep.
///
/// Whoever writes a driver has to answer for the first two operations. The
/// others have a body that is right for a disk whose driver does nothing about
/// them: it says so, or does what is safe for every disk.
pub trait Disk: BlockDevice + Send {
    /// What the disk says about itself. It is asked once, when the driver
    /// hands the disk over, so that nobody who wants to know has to wait for a
    /// disk that is busy.
    fn about(&self) -> About;

    /// Whether nothing can be written to the medium, because its switch says so. This is asked
    /// once as well. A disk that finds out later answers a write with
    /// [`BlockError::WriteProtected`].
    fn is_write_protected(&self) -> bool {
        false
    }

    /// Makes the disk safe to reset or to switch off: its write cache is
    /// committed and, with `power_off`, it is told that the power is about
    /// to go away. The disk is not used again afterwards.
    ///
    /// Returns what was done, in a few words, for the shutdown log.
    fn stop(&mut self, power_off: bool) -> Result<&'static str, BlockError>;

    /// Gets the disk ready for the computer to sleep. Nothing is under way
    /// afterwards and the write cache is on the medium, so that nothing is
    /// lost if the computer does not wake up again. The next call is
    /// [`Self::resume`].
    fn suspend(&mut self) -> Result<(), BlockError> {
        self.flush()
    }

    /// Puts the disk to use again after a sleep. If the sleep was `deep`, the
    /// controller was without power and has forgotten everything the driver
    /// ever told it; the driver then also makes sure that it is still the same
    /// disk, which somebody may have exchanged in the meantime.
    ///
    /// After an error the disk must not be used any more. A driver that does
    /// not know how to start its controller again answers
    /// [`BlockError::Unsupported`] to a deep sleep. The other kind has taken
    /// nothing away, so there is nothing to do.
    fn resume(&mut self, deep: bool) -> Result<(), BlockError> {
        if deep { Err(BlockError::Unsupported) } else { Ok(()) }
    }

    /// Called when the kernel has stopped with an error and wants to save the
    /// report of it: brings the disk into a state in which reading and writing
    /// work without interrupts, without a lock that somebody else could hold and
    /// without memory from the heap, whatever the disk was doing. Nobody else uses
    /// it from then on. A request that fails is not logged and not tried again.
    ///
    /// `false` if the driver cannot do that. The report is lost then, which is
    /// better than writing it to a place nobody is sure of.
    fn emergency(&mut self) -> bool {
        false
    }
}

/// A disk that only takes whole sectors of its own goes on being a disk when it is
/// used in units of 512 bytes. None of these operations moves data for somebody,
/// so they all go straight to it.
impl<D: Disk> Disk for Whole<D> {
    fn about(&self) -> About {
        self.inner().about()
    }

    fn is_write_protected(&self) -> bool {
        self.inner().is_write_protected()
    }

    fn stop(&mut self, power_off: bool) -> Result<&'static str, BlockError> {
        self.inner_mut().stop(power_off)
    }

    fn suspend(&mut self) -> Result<(), BlockError> {
        self.inner_mut().suspend()
    }

    fn resume(&mut self, deep: bool) -> Result<(), BlockError> {
        self.inner_mut().resume(deep)
    }

    fn emergency(&mut self) -> bool {
        self.inner_mut().emergency()
    }
}

/// What a disk says about itself, for those who show the disks or let
/// somebody choose one.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct About {
    /// The maker's name for it.
    pub model: String,
    /// Tells it from others of the same model. Empty if the driver does not
    /// know one.
    pub serial: String,
    /// Whether it is meant to be taken out, as a stick is.
    pub removable: bool,
}

/// Where a disk is connected. It stays the same from one start to the next, as
/// long as nobody moves the disk; its number does not.
///
/// The firmware says in the same way what it has started the system from. That
/// can be something DuffOS does not use as a disk, which is why there are the
/// last two.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// It is in memory: the image a live medium brings along.
    Memory,
    /// On a port of a SATA controller. The first one is number zero.
    Sata { pci: PciPath, port: u16 },
    /// It is a part of an NVMe controller.
    Nvme { pci: PciPath, namespace: u32 },
    /// Behind a USB controller. The ports begin with that of the controller;
    /// each hub on the way adds one of its own. All of them are counted from
    /// one, as USB does; the firmware counts them from zero.
    Usb { pci: PciPath, ports: Vec<u8> },
    /// In an optical drive, for which DuffOS has no driver.
    Cd,
    /// Somewhere that cannot be said.
    Unknown,
}

/// The way to a device on the PCI bus: the numbers of device and function of
/// each bridge it is behind, from the processor on, and then its own.
///
/// The number of the bus is not in it. The firmware gives those out anew at
/// each start, and a card more or less changes them for all others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PciPath(Vec<(u8, u8)>);

/// A bridge on the PCI bus: where it is, and the bus behind it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PciBridge {
    pub bus: u8,
    pub device: u8,
    pub function: u8,
    pub secondary: u8,
}

impl PciPath {
    /// A path of these steps, each a device and a function.
    pub fn new(steps: Vec<(u8, u8)>) -> Self {
        Self(steps)
    }

    /// Finds the way to a device from where it is now and from the bridges of
    /// the computer.
    pub fn find(bus: u8, device: u8, function: u8, bridges: &[PciBridge]) -> Self {
        let mut steps = Vec::from([(device, function)]);
        let mut bus = bus;
        // The bus behind a bridge has a higher number than the one it is on. A
        // bridge the firmware did not set up says otherwise and leads
        // nowhere; asking for it also makes sure that the search ends.
        while let Some(bridge) = bridges.iter().find(|bridge| bridge.secondary == bus && bridge.bus < bus) {
            steps.push((bridge.device, bridge.function));
            bus = bridge.bus;
        }
        steps.reverse();
        Self(steps)
    }
}

/// Which sectors of a disk belong to somebody: to a volume that is in use, or
/// to a program that was allowed to write to them. No sector ever belongs to
/// two of them, so nobody writes over what another one relies on.
#[derive(Debug)]
pub struct SectorsInUse {
    /// Sectors of the whole disk.
    sectors: u64,
    /// No two of these overlap, and none is empty.
    ranges: Vec<Range<u64>>,
}

impl SectorsInUse {
    /// For a disk of `sectors` sectors that nobody uses yet.
    pub const fn new(sectors: u64) -> Self {
        Self {
            sectors,
            ranges: Vec::new(),
        }
    }

    /// Gives somebody `count` sectors from `first` on. `false`, and nothing
    /// changes, if one of them is in use already or not on the disk, or if
    /// there are none.
    pub fn add(&mut self, first: u64, count: u64) -> bool {
        let Some(end) = first.checked_add(count).filter(|&end| end <= self.sectors) else {
            return false;
        };
        if count == 0 || self.ranges.iter().any(|range| range.start < end && first < range.end) {
            return false;
        }
        self.ranges.push(first..end);
        true
    }

    /// Takes back what [`Self::add`] gave with the same `first`.
    pub fn remove(&mut self, first: u64) {
        self.ranges.retain(|range| range.start != first);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::MemoryDisk;

    /// A driver that knows only what every driver has to.
    struct Plain(MemoryDisk, u32);

    impl BlockDevice for Plain {
        fn sector_count(&self) -> u64 {
            self.0.sector_count()
        }

        fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
            self.0.read(lba, buffer)
        }

        fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
            self.0.write(lba, data)
        }

        fn flush(&mut self) -> Result<(), BlockError> {
            self.1 += 1;
            self.0.flush()
        }
    }

    impl Disk for Plain {
        fn about(&self) -> About {
            About::default()
        }

        fn stop(&mut self, _power_off: bool) -> Result<&'static str, BlockError> {
            self.flush().map(|()| "write cache flushed")
        }
    }

    #[test]
    fn a_driver_that_does_nothing_about_sleep_and_panics_promises_nothing() {
        let mut disk = Plain(MemoryDisk::new(8), 0);
        // What was written is safe before the computer sleeps.
        assert_eq!(disk.suspend(), Ok(()));
        assert_eq!(disk.1, 1);
        assert_eq!(disk.resume(false), Ok(()));
        assert_eq!(disk.resume(true), Err(BlockError::Unsupported));
        assert!(!disk.emergency() && !disk.is_write_protected());
        // Nobody may believe that it is safe if it is not.
        disk.0.fail_with = Some(BlockError::Timeout);
        assert_eq!(disk.suspend(), Err(BlockError::Timeout));
    }

    /// A disk with sectors of 4096 bytes whose driver can do everything, and
    /// remembers what it was told.
    struct Able(MemoryDisk, Vec<&'static str>);

    impl BlockDevice for Able {
        fn sector_count(&self) -> u64 {
            self.0.sector_count()
        }

        fn native_sector_bytes(&self) -> u32 {
            self.0.native_sector_bytes()
        }

        fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
            self.0.read(lba, buffer)
        }

        fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
            self.0.write(lba, data)
        }

        fn flush(&mut self) -> Result<(), BlockError> {
            self.1.push("flush");
            self.0.flush()
        }
    }

    impl Disk for Able {
        fn about(&self) -> About {
            About { model: "Able".into(), ..About::default() }
        }

        fn is_write_protected(&self) -> bool {
            true
        }

        fn stop(&mut self, power_off: bool) -> Result<&'static str, BlockError> {
            self.1.push(if power_off { "stop, power off" } else { "stop" });
            Ok("stopped in its own way")
        }

        fn suspend(&mut self) -> Result<(), BlockError> {
            self.1.push("suspend");
            Ok(())
        }

        fn resume(&mut self, deep: bool) -> Result<(), BlockError> {
            self.1.push(if deep { "resume, deep" } else { "resume" });
            Ok(())
        }

        fn emergency(&mut self) -> bool {
            self.1.push("emergency");
            true
        }
    }

    #[test]
    fn a_disk_with_large_sectors_is_asked_for_everything_a_disk_can_do() {
        let able = Able(MemoryDisk::new(64).with_sectors_of(4096), Vec::new());
        let mut disk: Box<dyn Disk> = Box::new(Whole::new(able).unwrap());
        assert_eq!(disk.about().model, "Able");
        assert!(disk.is_write_protected());
        assert_eq!((disk.sector_count(), disk.native_sector_bytes()), (64, 4096));
        assert!(disk.emergency());
        assert_eq!(disk.suspend(), Ok(()));
        assert_eq!(disk.resume(true), Ok(()));
        assert_eq!(disk.resume(false), Ok(()));
        // And it is one that can be used in units of 512 bytes, also after that.
        disk.write(9, &[5; 512]).unwrap();
        let mut back = [0; 1024];
        disk.read(8, &mut back).unwrap();
        assert!(back[..512].iter().all(|&byte| byte == 0) && back[512..].iter().all(|&byte| byte == 5));
        assert_eq!(disk.stop(false), Ok("stopped in its own way"));

        let mut whole = Whole::new(Able(MemoryDisk::new(8).with_sectors_of(4096), Vec::new())).unwrap();
        assert!(whole.emergency());
        let _ = (whole.suspend(), whole.resume(true), whole.stop(true));
        // Each once, and in particular no flush that nobody has asked for.
        assert_eq!(whole.into_inner().1, ["emergency", "suspend", "resume, deep", "stop, power off"]);
    }

    const fn bridge(bus: u8, device: u8, function: u8, secondary: u8) -> PciBridge {
        PciBridge {
            bus,
            device,
            function,
            secondary,
        }
    }

    #[test]
    fn the_way_to_a_device_leads_through_the_bridges_before_it() {
        // On the first bus, as the SATA controller of QEMU's q35.
        assert_eq!(PciPath::find(0, 0x1F, 2, &[]).0, [(0x1F, 2)]);

        // A laptop: two disks behind a port each, and a dock with bridges
        // behind bridges.
        let bridges = [
            bridge(0, 0x1C, 0, 1),
            bridge(0, 0x1D, 4, 2),
            bridge(0, 0x07, 0, 3),
            bridge(3, 0, 0, 4),
            bridge(4, 2, 0, 0x2B),
        ];
        assert_eq!(PciPath::find(1, 0, 0, &bridges).0, [(0x1C, 0), (0, 0)]);
        assert_eq!(PciPath::find(2, 0, 0, &bridges).0, [(0x1D, 4), (0, 0)]);
        assert_eq!(PciPath::find(0x2B, 0, 1, &bridges).0, [(7, 0), (0, 0), (2, 0), (0, 1)]);
        assert_eq!(PciPath::find(0, 0x1F, 2, &bridges).0, [(0x1F, 2)]);

        // A card more, and the firmware counts the buses differently: the way
        // is the same.
        let renumbered = [bridge(0, 0x01, 0, 1), bridge(0, 0x1C, 0, 2), bridge(0, 0x1D, 4, 5)];
        assert_eq!(PciPath::find(5, 0, 0, &renumbered), PciPath::find(2, 0, 0, &bridges));
        assert_ne!(PciPath::find(2, 0, 0, &renumbered), PciPath::find(2, 0, 0, &bridges));
        assert_eq!(PciPath::find(5, 0, 0, &renumbered), PciPath::new(vec![(0x1D, 4), (0, 0)]));
    }

    #[test]
    fn bridges_that_say_nonsense_lead_nowhere() {
        // Never set up: the bus behind them is zero, where everything begins.
        assert_eq!(PciPath::find(0, 3, 0, &[bridge(0, 1, 0, 0)]).0, [(3, 0)]);
        // Behind itself, and behind each other.
        assert_eq!(PciPath::find(4, 3, 0, &[bridge(4, 1, 0, 4)]).0, [(3, 0)]);
        let circle = [bridge(4, 1, 0, 5), bridge(5, 2, 0, 4)];
        assert_eq!(PciPath::find(5, 3, 0, &circle).0, [(1, 0), (3, 0)]);
        // A second bus that is behind no bridge the computer has.
        assert_eq!(PciPath::find(0x80, 3, 0, &[bridge(0, 1, 0, 1)]).0, [(3, 0)]);
        // The longest way there can be.
        let all: Vec<PciBridge> = (0..255).map(|bus| bridge(bus, 1, 0, bus + 1)).collect();
        assert_eq!(PciPath::find(255, 0, 0, &all).0.len(), 256);
    }

    #[test]
    fn no_sector_belongs_to_two() {
        let mut in_use = SectorsInUse::new(1000);
        assert!(in_use.add(100, 200));
        // Whatever touches it, from any side.
        for (first, count) in [(100, 200), (100, 1), (299, 1), (0, 101), (299, 701), (150, 10), (0, 1000)] {
            assert!(!in_use.add(first, count), "{count} from {first}");
        }
        // Right before it and right behind it there is room.
        assert!(in_use.add(0, 100));
        assert!(in_use.add(300, 700));
        assert!(!in_use.add(999, 1));

        in_use.remove(100);
        assert!(!in_use.add(99, 2));
        assert!(!in_use.add(299, 2));
        assert!(in_use.add(100, 200));
        // Something nobody has cannot be taken back.
        in_use.remove(101);
        assert!(!in_use.add(150, 1));
    }

    #[test]
    fn what_is_not_on_the_disk_cannot_be_used() {
        let mut in_use = SectorsInUse::new(1000);
        for (first, count) in [(0, 0), (500, 0), (0, 1001), (1000, 1), (999, 2), (u64::MAX, 1), (1, u64::MAX)] {
            assert!(!in_use.add(first, count), "{count} from {first}");
        }
        assert!(in_use.add(0, 1000));
        assert!(!SectorsInUse::new(0).add(0, 1));
    }

    #[test]
    fn against_a_disk_that_keeps_book_of_each_sector() {
        const SECTORS: usize = 64;
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = |below: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as usize % below
        };
        let mut in_use = SectorsInUse::new(SECTORS as u64);
        let mut owner = [0u32; SECTORS];
        let mut given: Vec<Range<usize>> = Vec::new();
        for turn in 1..20_000 {
            if next(3) == 0 && !given.is_empty() {
                let range = given.swap_remove(next(given.len()));
                in_use.remove(range.start as u64);
                owner[range].fill(0);
            } else {
                let first = next(SECTORS);
                let end = first + next(12);
                let free = end > first && end <= SECTORS && owner[first..end].iter().all(|&owner| owner == 0);
                assert_eq!(in_use.add(first as u64, (end - first) as u64), free, "{first}..{end}");
                if free {
                    owner[first..end].fill(turn);
                    given.push(first..end);
                }
            }
        }
        assert!(!given.is_empty());
    }
}
