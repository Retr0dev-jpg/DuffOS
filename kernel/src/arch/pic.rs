//! Legacy 8259 interrupt controllers.
//!
//! DuffOS routes device interrupts through the I/O APIC. The two 8259 PICs
//! are only put into a known, silent state: their vectors are moved away from
//! the CPU exception range (where the BIOS-era default would put them) and
//! every line is masked.

use super::port::{inb, io_wait, outb};

const MASTER_COMMAND: u16 = 0x20;
const MASTER_DATA: u16 = 0x21;
const SLAVE_COMMAND: u16 = 0xA0;
const SLAVE_DATA: u16 = 0xA1;

/// ICW1: start initialization, ICW4 follows.
const ICW1_INIT: u8 = 0x11;
/// ICW3 for the master: a slave is attached to line 2.
const ICW3_MASTER: u8 = 0x04;
/// ICW3 for the slave: its cascade identity is 2.
const ICW3_SLAVE: u8 = 0x02;
/// ICW4: 8086 mode.
const ICW4_8086: u8 = 0x01;

/// Remaps the PICs to vectors `offset..offset + 16` and masks all 16 lines.
/// Returns whether both mask registers read back as fully masked.
pub fn remap_and_mask(offset: u8) -> bool {
    // SAFETY: these are the standard 8259 ports; the sequence is the
    // documented initialization and leaves both controllers masked.
    unsafe {
        outb(MASTER_COMMAND, ICW1_INIT);
        io_wait();
        outb(SLAVE_COMMAND, ICW1_INIT);
        io_wait();
        outb(MASTER_DATA, offset);
        io_wait();
        outb(SLAVE_DATA, offset + 8);
        io_wait();
        outb(MASTER_DATA, ICW3_MASTER);
        io_wait();
        outb(SLAVE_DATA, ICW3_SLAVE);
        io_wait();
        outb(MASTER_DATA, ICW4_8086);
        io_wait();
        outb(SLAVE_DATA, ICW4_8086);
        io_wait();
        outb(MASTER_DATA, 0xFF);
        outb(SLAVE_DATA, 0xFF);
        io_wait();
        inb(MASTER_DATA) == 0xFF && inb(SLAVE_DATA) == 0xFF
    }
}
