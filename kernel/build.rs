//! Puts two things into the kernel that only the build of the programs knows, each where
//! the kernel includes it from:
//!
//! * the copy of the Command Prompt that the kernel carries (see `src/user/rescue.rs`);
//! * the SHA-256 sums of the programs that come with the system and lie outside of its
//!   folder, 32 bytes each (see `src/rights/standing.rs`).
//!
//! `cargo xtask` builds the programs first and names a file with each of them in the
//! variables `DUFFOS_RESCUE_PROMPT` and `DUFFOS_VOUCHED`. Without a variable the
//! kernel is built with an empty file in the place of that one: it carries no copy, and the user is asked
//! about every program. That is what a plain `cargo clippy` or `cargo check` of the
//! kernel does.

use std::env;
use std::fs;
use std::path::PathBuf;

/// The variables, and what the kernel includes for each.
const FILES: [(&str, &str); 2] =
    [("DUFFOS_RESCUE_PROMPT", "rescue-prompt.app"), ("DUFFOS_VOUCHED", "vouched-programs")];

fn main() {
    let folder = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR for a build script"));
    for (variable, name) in FILES {
        println!("cargo:rerun-if-env-changed={variable}");
        let content = match env::var_os(variable) {
            Some(file) if !file.is_empty() => {
                let file = PathBuf::from(file);
                println!("cargo:rerun-if-changed={}", file.display());
                fs::read(&file)
                    .unwrap_or_else(|error| panic!("{variable} names {}, which cannot be read: {error}", file.display()))
            }
            _ => Vec::new(),
        };
        let out = folder.join(name);
        fs::write(&out, content).unwrap_or_else(|error| panic!("cannot write {}: {error}", out.display()));
    }
}
