//! Puts the copy of the Command Prompt that the kernel carries where the
//! kernel includes it from (see `src/user/rescue.rs`).
//!
//! `cargo xtask` builds the programs first and names the file in the
//! variable `DUFFOS_RESCUE_PROMPT`. Without the variable the kernel is built
//! with an empty file in its place, and carries no copy: that is what a
//! plain `cargo clippy` or `cargo check` of the kernel does.

use std::env;
use std::fs;
use std::path::PathBuf;

const VARIABLE: &str = "DUFFOS_RESCUE_PROMPT";

fn main() {
    println!("cargo:rerun-if-env-changed={VARIABLE}");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR for a build script")).join("rescue-prompt.app");
    let copy = match env::var_os(VARIABLE) {
        Some(file) if !file.is_empty() => {
            let file = PathBuf::from(file);
            println!("cargo:rerun-if-changed={}", file.display());
            fs::read(&file).unwrap_or_else(|error| panic!("{VARIABLE} names {}, which cannot be read: {error}", file.display()))
        }
        _ => Vec::new(),
    };
    fs::write(&out, copy).unwrap_or_else(|error| panic!("cannot write {}: {error}", out.display()));
}
