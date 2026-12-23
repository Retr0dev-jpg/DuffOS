//! The crates with cryptography from outside as the kernel and the programs
//! have them.
//!
//! Both do without the vector registers. Some of the outside crates have forms
//! for these registers, and those stop the compiler on such a target unless
//! `.cargo/config.toml` leaves them out. And the tests of the build machine use
//! exactly these forms, because it has such registers: they say nothing about
//! the ones that run in DuffOS.

use std::path::Path;
use std::process::Command;

const CRATES: [&str; 2] = ["duffos-secrets", "duffos-crypt"];
/// The target of the kernel, and that of the programs.
const TARGETS: [&str; 2] = ["x86_64-unknown-uefi", "x86_64-unknown-none"];
/// What `.cargo/config.toml` says for them.
const FLAGS: &str =
    "--cfg chacha20_backend=\"soft\" --cfg poly1305_backend=\"soft\" --cfg aes_backend=\"soft\"";

/// Runs cargo in the folder of the repository, for these crates.
fn cargo(arguments: &[&str], flags: Option<&str>) -> bool {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut cargo = Command::new(env!("CARGO"));
    cargo.args(arguments).args(CRATES.map(|name| ["--package", name]).as_flattened()).current_dir(root);
    // These would take the place of what `.cargo/config.toml` says.
    cargo.env_remove("RUSTFLAGS").env_remove("CARGO_ENCODED_RUSTFLAGS");
    if let Some(flags) = flags {
        cargo.env("RUSTFLAGS", flags);
    }
    cargo.status().unwrap().success()
}

#[test]
fn they_are_compiled_for_the_kernel_and_for_programs() {
    for target in TARGETS {
        assert!(cargo(&["build", "--quiet", "--lib", "--target", target], None), "not for {target}");
    }
}

#[test]
fn the_forms_that_run_there_pass_the_same_tests() {
    // In a folder of its own: with other flags everything is compiled anew.
    assert!(cargo(&["test", "--quiet", "--lib", "--target-dir", "target/soft"], Some(FLAGS)));
}
