//! The crates with cryptography from outside have to be compiled for the kernel
//! and for the programs as well. Both do without the vector registers, and some
//! of the outside crates have forms for these registers that stop the compiler
//! on such a target unless `.cargo/config.toml` leaves them out. A test on the
//! build machine alone would never show that.

use std::path::Path;
use std::process::Command;

const CRATES: [&str; 1] = ["duffos-secrets"];
/// The target of the kernel, and that of the programs.
const TARGETS: [&str; 2] = ["x86_64-unknown-uefi", "x86_64-unknown-none"];

#[test]
fn they_are_compiled_for_the_kernel_and_for_programs() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for target in TARGETS {
        let mut cargo = Command::new(env!("CARGO"));
        cargo.args(["build", "--quiet", "--lib", "--target", target]).current_dir(&root);
        // They would take the place of what `.cargo/config.toml` says.
        cargo.env_remove("RUSTFLAGS").env_remove("CARGO_ENCODED_RUSTFLAGS");
        for name in CRATES {
            cargo.args(["--package", name]);
        }
        assert!(cargo.status().unwrap().success(), "not for {target}");
    }
}
