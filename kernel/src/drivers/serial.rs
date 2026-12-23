//! 16550 UART driver for COM1, used to mirror the kernel log to the host.
//!
//! Output is polled: the driver waits for the transmit register to empty
//! before each byte. Every wait is bounded so that a missing or stuck UART can
//! never hang the kernel.
//!
//! One at a time writes to the port: the kernel log, which has it as a [`Port`]
//! and gives everybody their turn. There is no lock here, because a line takes
//! long, and interrupts are not to be masked meanwhile.

use core::sync::atomic::{AtomicBool, Ordering};

use crate::arch::cpu::IrqGuard;
use crate::arch::port::{inb, outb};
use crate::klog;

/// I/O base address of COM1.
const COM1_BASE: u16 = 0x3F8;

// Register offsets from the base port.
const REG_DATA: u16 = 0; // Transmit/receive buffer (DLAB=0), divisor low (DLAB=1)
const REG_INT_ENABLE: u16 = 1; // Interrupt enable (DLAB=0), divisor high (DLAB=1)
const REG_FIFO_CTRL: u16 = 2;
const REG_LINE_CTRL: u16 = 3;
const REG_MODEM_CTRL: u16 = 4;
const REG_LINE_STATUS: u16 = 5;

const LINE_STATUS_THR_EMPTY: u8 = 1 << 5;
const LINE_STATUS_IDLE: u8 = 1 << 6;

/// Upper bound on status polls while waiting for the transmitter.
const TX_SPIN_LIMIT: u32 = 200_000;

/// Reasons why the serial port could not be initialized.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SerialError {
    /// The loopback self-test did not echo the test byte: no UART is present.
    NotPresent,
}

impl core::fmt::Display for SerialError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            SerialError::NotPresent => f.write_str("no UART responded to the loopback test"),
        }
    }
}

/// Set once the UART passed its self-test. Read without the lock by the panic
/// path.
static PRESENT: AtomicBool = AtomicBool::new(false);

struct Uart {
    base: u16,
}

impl Uart {
    fn read(&self, offset: u16) -> u8 {
        // SAFETY: this driver owns the eight ports of the UART at `base`.
        unsafe { inb(self.base + offset) }
    }

    fn write(&self, offset: u16, value: u8) {
        // SAFETY: this driver owns the eight ports of the UART at `base`.
        unsafe { outb(self.base + offset, value) }
    }

    /// Programs 115200 baud, 8 data bits, no parity, 1 stop bit and verifies
    /// the UART with a loopback test.
    fn init(&self) -> Result<(), SerialError> {
        self.write(REG_INT_ENABLE, 0x00); // no interrupts, output is polled
        self.write(REG_LINE_CTRL, 0x80); // DLAB on: expose the divisor latch
        self.write(REG_DATA, 0x01); // divisor 1 = 115200 baud
        self.write(REG_INT_ENABLE, 0x00);
        self.write(REG_LINE_CTRL, 0x03); // 8N1, DLAB off
        self.write(REG_FIFO_CTRL, 0xC7); // enable and clear FIFOs
        // The firmware is still at work in its timer interrupt, and looks there for
        // what somebody types at the other end of the line. It would take the byte
        // that comes back, and the port would seem not to be there.
        let _irq = IrqGuard::new();
        self.write(REG_MODEM_CTRL, 0x1E); // loopback mode
        self.write(REG_DATA, 0xAE);
        let mut echoed = false;
        for _ in 0..1000 {
            if self.read(REG_LINE_STATUS) & 0x01 != 0 {
                echoed = self.read(REG_DATA) == 0xAE;
                break;
            }
        }
        if !echoed {
            return Err(SerialError::NotPresent);
        }
        self.write(REG_MODEM_CTRL, 0x0F); // normal operation, DTR/RTS/OUT1/OUT2 set
        Ok(())
    }

    fn write_byte(&self, byte: u8) {
        for _ in 0..TX_SPIN_LIMIT {
            if self.read(REG_LINE_STATUS) & LINE_STATUS_THR_EMPTY != 0 {
                break;
            }
            core::hint::spin_loop();
        }
        self.write(REG_DATA, byte);
    }

    fn write_str(&self, text: &str) {
        for byte in text.bytes() {
            if byte == b'\n' {
                self.write_byte(b'\r');
            }
            self.write_byte(byte);
        }
    }

    fn wait_idle(&self) {
        for _ in 0..TX_SPIN_LIMIT {
            if self.read(REG_LINE_STATUS) & LINE_STATUS_IDLE != 0 {
                break;
            }
            core::hint::spin_loop();
        }
    }
}

const COM1: Uart = Uart { base: COM1_BASE };

/// Initializes COM1. Until this succeeds all output functions are no-ops. Must
/// be called once, before anything is logged.
pub fn init() -> Result<(), SerialError> {
    COM1.init()?;
    PRESENT.store(true, Ordering::Release);
    Ok(())
}

/// Returns whether a working UART was found.
pub fn is_present() -> bool {
    PRESENT.load(Ordering::Acquire)
}

/// The port in the hands of the one who writes to it.
pub struct Port(());

impl Port {
    /// There is one port, so whoever asks for this has to be the only one.
    pub const fn new() -> Self {
        Self(())
    }

    /// Writes one line followed by CR LF.
    pub fn write_line(&mut self, line: &str) {
        if is_present() {
            COM1.write_str(line);
            COM1.write_str("\n");
        }
    }
}

/// Blocks until everything that was logged has left the UART (bounded).
pub fn flush() {
    klog::finish();
    if is_present() {
        COM1.wait_idle();
    }
}

/// Writes text whoever has the port.
///
/// Only for the panic path, where that may be the code that panicked, and
/// interrupts are already masked for good.
pub fn emergency_write(text: &str) {
    if is_present() {
        COM1.write_str(text);
        COM1.wait_idle();
    }
}
