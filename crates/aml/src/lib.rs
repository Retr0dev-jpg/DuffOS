//! Runs the programs that the firmware of a computer brings with it.
//!
//! The ACPI tables DSDT and SSDT describe the devices that are soldered onto
//! the board: which there are, how they are switched on and off, how full the
//! battery is, what happened when a button is pressed. They do not say it in
//! numbers but with small programs, written by the maker of the computer in a
//! language of bytes, AML (chapter 20 of the ACPI specification, 6.5). This
//! crate reads them and runs them.
//!
//! * [`Machine`] holds what the tables describe: a tree of names
//!   (`\_SB.PCI0.LPCB`), each a device, a value or a method. Whoever wants to
//!   know something evaluates a name of it.
//! * [`Value`] is what comes out: a number, a text, a buffer, a package.
//! * [`Host`] is the computer as the tables see it. The kernel has one with
//!   real ports and real memory, the tests have `testing::FakeHost`.
//!
//! # Nothing here trusts a table
//!
//! A table may be damaged, wrong or made to do harm, and it runs in the
//! kernel. So whatever it says, this crate gives an answer or an error, and
//! gives it soon:
//!
//! * nothing is read without a look whether it is there;
//! * there are [`Limits`] for steps, for depth, for the size of each object,
//!   for memory and for time;
//! * no function calls itself for as deep as a table likes: what the
//!   interpreter has begun and not finished stands in a list on the heap
//!   (`run.rs`), so a table can make that list long and not the stack.
//!
//! What a table does to the computer goes through the host, access by access,
//! and the host can refuse each of them.
//!
//! # From the tables to devices that work
//!
//! [`Machine::load`] for the DSDT and then for each SSDT; `\_PIC` with 1, for
//! an I/O APIC; [`Machine::connect_region`] for each space that has a driver;
//! [`Machine::start`], which gets the devices ready. From then on
//! [`Machine::evaluate_at`] answers questions about them. An event of the
//! firmware is a method in `\_GPE`, and what it has to say about a device is
//! in [`Machine::take_notifications`] afterwards.
//!
//! # What is forgiven
//!
//! Many tables that are in use are wrong by the specification and work, since
//! the systems they were tried with overlook it. What Linux overlooks is
//! overlooked here as well, and [`Machine::take_remarks`] has a line for the
//! log about most of it, once for each place:
//!
//! * a local or an argument that is used before it was set counts as 0;
//! * a method that ends without `Return` answers with the value of its last
//!   statement, and with 0 if somebody needs a value and there is none;
//! * a statement outside of any method that fails is passed over, as is a name
//!   that is given a second time, and the rest of the table counts;
//! * a method can describe the same object again in each round of a loop;
//! * a byte that begins nothing known is passed over;
//! * a part that is longer than what it lies in ends with it;
//! * a package with more elements than it says keeps as many as it says, a
//!   buffer with more bytes than it says keeps them all;
//! * letters in a name that cannot be there are replaced by `*`;
//! * `Scope` may name a plain value, and an `Alias` of nothing is left out;
//! * a result may go into a constant or a value nobody has, and is lost;
//! * a reference is followed where the value behind it is needed;
//! * numbers above 32 bits are cut where numbers have 32;
//! * the last access of a region may be wider than what is left of it;
//! * the address of a region may name something that comes later;
//! * a mutex may be given back that nobody has, and mutexes may be taken in
//!   any order: only one method runs at a time, so nobody waits for anybody;
//! * a table that is loaded a second time by another is left out, and one with
//!   a wrong checksum is taken;
//! * a `Sleep` takes two seconds at most, a `Stall` a millisecond.
//!
//! What values become of each other is what Linux makes of them, too, also
//! where the specification says less or something else.
//!
//! # What the answers mean
//!
//! Most answers have a form that the specification lays down, a buffer or a
//! package with everything at its place, and there are functions of
//! [`Machine`] that ask and read it:
//!
//! * what a device takes up: [`Machine::resources`];
//! * the PCI bus and its interrupts: [`Machine::pci_roots`],
//!   [`Machine::pci_node`], [`Machine::pci_line`];
//! * who looks after what, and what a maker has added:
//!   [`Machine::negotiate`], [`Machine::tell_processor`], [`Machine::dsm`];
//! * batteries: [`Machine::battery`], [`together`], [`BatteryWatch`];
//! * temperatures: [`Machine::temperature`], [`Zone`];
//! * the brightness of the screen, rest and sleep: [`Machine::brightness`],
//!   [`Machine::idle_states`], [`Machine::sleep_type`], [`Machine::wake`];
//! * what the firmware means by a notification: [`Machine::role`],
//!   [`meaning`].
//!
//! Firmware gets these forms wrong in many ways: packages that are too short,
//! texts where a number belongs, numbers that stand for "I do not know". All
//! of that ends as `None` for the one thing it is about. An [`Error`] is only
//! for a method that failed, or an answer of an entirely different kind.
//!
//! # What is not here
//!
//! Regions on a serial bus, of single lines, on the SMBus and in the other
//! spaces that [`Space`] does not have, and `Unload`: whoever uses one gets an
//! [`Error`] that says so.

#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

extern crate alloc;

mod ask;
mod battery;
mod code;
mod define;
mod error;
mod field;
mod heat;
mod host;
mod machine;
mod name;
mod namespace;
mod operators;
mod pci;
mod places;
mod power;
mod regions;
mod resource;
mod run;
mod start;
mod tables;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
#[cfg(test)]
mod tests;
mod value;

pub use ask::PCI_ROOT;
pub use battery::{Battery, BatteryWatch, Charge, LowBattery, Total, together};
pub use error::{Error, Spot, Why};
pub use heat::{Cooling, Zone, ZoneLimits, celsius};
pub use host::{Fault, Host, Space};
pub use machine::{Ids, Limits, Loaded, Machine, Trigger};
pub use name::{Path, Seg, Start, Uuid, eisa_id, eisa_text};
pub use namespace::{Kind, NodeId, ROOT};
pub use pci::{Line, PciRoot};
pub use power::{Brightness, Enter, Happened, IdleState, Role, SleepType, Wake, meaning};
pub use resource::{Active, PinInterrupt, Pull, Resource, WindowKind, resources};
pub use start::Started;
pub use value::{Place, Unresolved, Value};
