//! How the drivers of disks wait for their controllers.
//!
//! A controller needs some microseconds for a request, or some seconds. If it
//! interrupts when it is done, the task that waits for it sleeps, and the other
//! tasks run meanwhile. If it does not, the task asks the controller again and
//! again, which works everywhere and keeps a processor busy.
//!
//! An interrupt can get lost, so a task that sleeps looks at the controller
//! itself every now and then. A lost one costs some time and never the request.

use crate::arch::cpu;
use crate::drivers::pci;
use crate::irq::{self, Irq, IrqHandler, Kinds, Mode};
use crate::klog::{log_info, log_warn};
use crate::sync::Signal;

/// How long a task sleeps before it looks at the controller itself.
const LOOK_AGAIN_MS: u64 = 10;
/// How long the first interrupt may take, which the controller is asked for.
const FIRST_INTERRUPT_MS: u64 = 100;

/// Passes the time until it is worth looking again at a controller whose
/// interrupt raises `signal`, if there is one.
pub fn rest(signal: &Signal, interrupts: bool) {
    if interrupts {
        signal.wait(LOOK_AGAIN_MS);
    } else {
        cpu::pause();
    }
}

/// Has a controller interrupt, with `handler` called each time. `None` if it
/// cannot; the log says so. Whether the interrupts arrive is not known before
/// [`has_arrived`] has seen the first.
pub fn attach(
    what: &'static str,
    device: &pci::Device,
    kinds: Kinds,
    handler: IrqHandler,
    context: usize,
) -> Option<Irq> {
    let irq = irq::try_attach(what, device, kinds, handler, context);
    if irq.is_none() {
        log_info!(
            "The {what} at {} has no interrupt the system can route; whoever waits for it asks it again and again",
            device.location
        );
    }
    irq
}

/// Whether the interrupt that a controller has just been made to send has
/// arrived, upon which its handler raises `arrived`. If not, `irq` is given back,
/// and whoever waits for the controller has to ask it instead. The controller must
/// not interrupt any more then.
///
/// That it can send messages does not mean that they get anywhere. That is up to
/// the chipset and to what the firmware has made of it. And of its line only the
/// firmware says where it ends.
pub fn has_arrived(what: &'static str, device: &pci::Device, irq: Irq, arrived: &Signal) -> Option<Irq> {
    if arrived.wait(FIRST_INTERRUPT_MS) {
        return Some(irq);
    }
    let mode = irq.mode();
    irq::detach(irq);
    // If it was on a line that had to be given up meanwhile, the log says so already.
    if mode != Mode::Polled {
        log_warn!(
            "{what} at {} — an interrupt by {mode} that it was asked for did not arrive; whoever waits for it asks it again and again instead",
            device.location
        );
    }
    None
}
