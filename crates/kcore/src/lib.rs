//! Hardware-independent kernel data structures for DuffOS.
//!
//! Everything in this crate is plain logic over memory that the caller
//! provides. It has no dependency on the machine it runs on, so it is built
//! both into the kernel (`no_std`) and for the host, where `cargo test`
//! exercises it.

#![cfg_attr(not(test), no_std)]

#[cfg(any(test, feature = "played"))]
extern crate alloc;

pub mod acpi;
pub mod acpi_events;
pub mod acpi_reach;
pub mod adapter;
pub mod aside;
pub mod ata;
pub mod bitmap;
pub mod cards;
pub mod counters;
pub mod deadline;
pub mod designware;
pub mod dispi;
pub mod display;
pub mod drag;
pub mod e1000;
pub mod ec;
pub mod fpu;
pub mod futex;
pub mod heap;
pub mod hid;
pub mod holder;
pub mod i2c_hid;
#[cfg(any(test, feature = "played"))]
pub mod i2c_played;
pub mod idle;
pub mod igb;
pub mod keyboard;
pub mod label;
pub mod lockorder;
pub mod logfile;
pub mod logring;
pub mod medium;
pub mod memory;
pub mod mouse;
pub mod network;
pub mod nvme;
pub mod pci;
#[cfg(any(test, feature = "played"))]
pub mod pci_played;
pub mod pci_rooms;
pub mod pieces;
pub mod pipe;
pub mod places;
pub mod ranges;
pub mod realtek;
pub mod rect;
pub mod rtc;
pub mod sched;
pub mod scsi;
pub mod settings;
pub mod speculation;
pub mod speed;
pub mod stackplaces;
pub mod svga;
pub mod swap;
pub mod tally;
pub mod tasks;
pub mod threads;
pub mod ticks;
pub mod turns;
pub mod unheard;
pub mod usb;
pub mod vectors;
pub mod xhci;
