//! Device drivers.
//!
//! * [`serial`]: the COM1 serial port, which mirrors the log,
//! * [`framebuffer`]: the linear framebuffer set up by the firmware,
//! * [`screen`]: display adapters whose size the system changes itself,
//! * [`rtc`]: the CMOS real-time clock,
//! * [`pci`]: PCI configuration access and device enumeration,
//! * [`ahci`]: SATA disks behind an AHCI controller,
//! * [`nvme`]: disks that are a controller themselves,
//! * [`waiting`]: how the drivers of disks wait for their controllers,
//! * [`ramdisk`]: the disk image of a live medium, kept in memory,
//! * [`disk`]: the list of disks the storage drivers found,
//! * [`ps2`]: the PS/2 controller with keyboard and mouse,
//! * [`usb`]: USB host controllers (xHCI) with keyboards, mice and disks,
//! * [`i2c`]: the I2C controllers of laptops with the touchpad behind them,
//! * [`e1000`]: the Ethernet adapters of Intel's e1000 family,
//! * [`igb`]: those that came after it: 82576, I210, I225 and others,
//! * [`realtek`]: those of Realtek: 8139C+, 8136, 8111/8168, 8125.

pub mod ahci;
pub mod disk;
pub mod e1000;
pub mod framebuffer;
pub mod hda;
pub mod i2c;
pub mod igb;
pub mod nvme;
pub mod pci;
pub mod ps2;
pub mod ramdisk;
pub mod realtek;
pub mod rtc;
pub mod screen;
pub mod serial;
pub mod usb;
pub mod waiting;
