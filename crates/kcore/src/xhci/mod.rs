//! xHCI: the structures a USB host controller shares with its driver.
//!
//! The controller and the driver talk through memory: rings of transfer
//! request blocks (TRBs) that one side fills and the other one reads, and
//! contexts that describe a device and its endpoints. This module builds
//! and reads those structures and the registers that are not plain numbers.
//! It follows the xHCI specification, revision 1.2; the section numbers in
//! the comments refer to it.
//!
//! * `trb`: the blocks and the events,
//! * `chain`: transfers that take more than one block,
//! * `packets`: many transfers under way at a time, for sound and video,
//! * `ring`: who writes and who reads where in a ring,
//! * `context`: devices and endpoints,
//! * `registers`: the registers of the controller and its ports.

mod chain;
mod context;
mod packets;
mod registers;
mod ring;
mod trb;

pub use chain::*;
pub use context::*;
pub use packets::*;
pub use registers::*;
pub use ring::*;
pub use trb::*;
