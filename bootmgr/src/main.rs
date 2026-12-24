//! The boot manager: what the firmware starts on a computer DuffOS is installed on.
//!
//! It is a small UEFI application beside the kernels, `\EFI\DUFFOS\bootmgr.efi`. It reads
//! the boot record, starts the version that says, and goes back to the one before if a new
//! one did not get to the desktop. Somebody who presses F8 or the space bar can choose
//! something else.
//!
//! What it does, and in which order, is in [`duffos_boot::manager`], where it is tested
//! without a computer. Here is how the firmware does each of these things. A stick and a CD
//! have no boot manager: the firmware starts the kernel itself.

#![cfg_attr(target_os = "uefi", no_main, no_std)]

#[cfg(target_os = "uefi")]
extern crate alloc;

/// The version of the boot manager, as a literal.
#[cfg(all(target_os = "uefi", not(feature = "next-version")))]
macro_rules! version {
    () => {
        env!("CARGO_PKG_VERSION")
    };
}
/// Test builds only: a version that comes after it, for an update.
#[cfg(all(target_os = "uefi", feature = "next-version"))]
macro_rules! version {
    () => {
        concat!(env!("CARGO_PKG_VERSION"), ".1")
    };
}
#[cfg(target_os = "uefi")]
use version;

#[cfg(target_os = "uefi")]
mod computer;
#[cfg(target_os = "uefi")]
mod list;

/// Everywhere but on the firmware of a computer there is nothing for it to do.
/// This is here so that the package can be built like the others.
#[cfg(not(target_os = "uefi"))]
fn main() {
    eprintln!("The boot manager runs on the firmware of a computer: `cargo xtask build` builds it for that.");
}

#[cfg(target_os = "uefi")]
mod on_the_firmware {
    use core::panic::PanicInfo;

    use duffos_boot::manager::{End, Manager};
    use duffos_bootui::console;
    use uefi::runtime::{self, ResetType};
    use uefi::{Status, boot};

    use crate::computer::Firmware;

    /// What it says first. Whoever has its file before them finds its version by this
    /// line (`duffos_boot::volume::manager_version`), so it is in there as it stands.
    #[used]
    static FIRST_LINE: &str = concat!("DuffOS boot manager ", crate::version!(), "\n");

    #[uefi::entry]
    fn start() -> Status {
        console::say(format_args!("{}", FIRST_LINE.trim_end()));
        // The firmware starts the computer again if nothing has started within five
        // minutes. Somebody may stand in front of the list for longer than that.
        let _ = boot::set_watchdog_timer(0, 0, None);
        let Some(mut computer) = Firmware::new() else {
            console::say(format_args!("The firmware does not say what the boot manager was started from"));
            return Status::NOT_FOUND;
        };
        let mut manager = Manager::new(&mut computer);
        loop {
            match manager.run(&mut computer) {
                End::Start { version, kernel } => {
                    let why = kernel.start();
                    manager.came_back(&mut computer, &version, &why);
                }
                End::Restart => runtime::reset(ResetType::COLD, Status::SUCCESS, None),
                End::TurnOff => runtime::reset(ResetType::SHUTDOWN, Status::SUCCESS, None),
                End::Nothing => {
                    console::say(format_args!("There is no DuffOS here that can be started"));
                    return Status::NOT_FOUND;
                }
            }
        }
    }

    /// Nothing else would tell anybody. What is on the screen stays there until somebody
    /// has read it.
    #[panic_handler]
    fn panic(info: &PanicInfo) -> ! {
        console::say(format_args!("The boot manager of DuffOS has failed: {info}"));
        console::say(format_args!("Press a key to start the computer again."));
        console::wait_for_key();
        runtime::reset(ResetType::COLD, Status::ABORTED, None)
    }
}
