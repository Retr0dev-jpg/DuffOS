//! The stand-in for another operating system, above all for Windows: a UEFI
//! application that says it was started and turns the computer off.
//!
//! The test tool puts it on a disk in the places where Windows has its own
//! (`option target-disk <MiB> windows`), so that a scenario can show that a
//! system beside DuffOS still starts, without a system that cannot be given
//! away with this repository. What it says goes to the console of the
//! firmware, which that of the scenarios sends to the serial port as well.
//!
//! It also says what only a program that runs before the system can see of the
//! firmware: how often it was started with the variables that the firmware has
//! now, for which it keeps a count in one of them, and whether the firmware
//! asks for signatures.

#![cfg_attr(target_os = "uefi", no_main, no_std)]

/// Everywhere but on the firmware of a computer there is nothing for it to do.
/// This is here so that the package can be built like the others.
#[cfg(not(target_os = "uefi"))]
fn main() {
    eprintln!("The stand-in for another system runs on the firmware of a computer: `cargo xtask test` puts it there.");
}

#[cfg(target_os = "uefi")]
mod on_the_firmware {
    use core::panic::PanicInfo;

    use uefi::runtime::{self, ResetType, VariableAttributes, VariableVendor};
    use uefi::{CStr16, Status, cstr16, guid, println};

    /// Whose variable the count is in: nobody else's.
    const OWN: VariableVendor = VariableVendor(guid!("d0ff05c7-5c40-4d1f-8001-445546464f53"));
    const STARTS: &CStr16 = cstr16!("StandInStarts");

    #[uefi::entry]
    fn start() -> Status {
        println!("Stand-in system started");
        let starts = byte(STARTS, &OWN).unwrap_or(0).saturating_add(1);
        let kept = VariableAttributes::NON_VOLATILE | VariableAttributes::BOOTSERVICE_ACCESS;
        match runtime::set_variable(STARTS, &OWN, kept, &[starts]) {
            Ok(()) => println!("This was start {starts} with these variables of the firmware"),
            Err(error) => println!("The firmware keeps no variable ({:?})", error.status()),
        }
        let global = VariableVendor::GLOBAL_VARIABLE;
        let secure_boot = byte(cstr16!("SecureBoot"), &global);
        println!("Secure Boot: {}", match (secure_boot, byte(cstr16!("SetupMode"), &global)) {
            (None, _) => "not offered",
            (Some(0), Some(1)) => "off, in setup mode",
            (Some(0), _) => "off",
            (Some(_), _) => "on",
        });
        turn_off()
    }

    /// A variable that is one byte long.
    fn byte(name: &CStr16, vendor: &VariableVendor) -> Option<u8> {
        let mut byte = [0];
        let (read, _) = runtime::get_variable(name, vendor, &mut byte).ok()?;
        read.first().copied()
    }

    fn turn_off() -> ! {
        runtime::reset(ResetType::SHUTDOWN, Status::SUCCESS, None)
    }

    /// Without this the computer would stand still, and the scenario would
    /// wait for its end.
    #[panic_handler]
    fn panic(info: &PanicInfo) -> ! {
        println!("Stand-in system failed: {info}");
        turn_off()
    }
}
