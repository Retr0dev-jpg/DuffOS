//! A program for the firmware that does nothing: `make.sh` signs it for the tests of
//! the signatures.

#![no_std]
#![no_main]

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    loop {}
}

#[unsafe(no_mangle)]
extern "efiapi" fn efi_main(_image: usize, _system_table: usize) -> usize {
    0
}
