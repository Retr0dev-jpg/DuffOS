//! The copy of the Command Prompt that the kernel carries.
//!
//! The programs of DuffOS are files on its volume. A system whose volume
//! cannot be mounted, or whose disk has stopped answering, would have none
//! of them: nothing to read the log with, nothing to look around with. So
//! the kernel carries one program inside its own file, the Command Prompt,
//! and starts that copy when the file on the volume cannot be had. The copy
//! runs like the file would: in ring 3, in an address space of its own.
//!
//! The copy is put in when the kernel is built (`build.rs`): `cargo xtask`
//! builds the programs first and names the file. A kernel that was built
//! without it carries nothing and starts nothing in that case.

/// The path of the program the kernel carries a copy of.
const PATH: &str = "/System/Apps/prompt.app";

/// The executable file, or nothing.
static COPY: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/rescue-prompt.app"));

/// The copy the kernel carries of the program at `path`, a normalized
/// absolute path, if it carries one.
pub fn copy_of(path: &str) -> Option<&'static [u8]> {
    (!COPY.is_empty() && path.eq_ignore_ascii_case(PATH)).then_some(COPY)
}

/// The size of the copy in bytes; zero if the kernel carries none.
pub fn size() -> usize {
    COPY.len()
}
