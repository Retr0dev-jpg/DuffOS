//! What a program was given when it was started: its arguments, its environment, the path
//! of its file, its number, and what it may do.

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicPtr, Ordering};

use duffos_abi::{Error, START_CRASH_TEST, START_SYSTEM, START_TEST, StartInfo, call};

use crate::sys;

/// What the kernel handed over at the start. It lies at the top of the
/// stack of the program and stays there for as long as the program runs.
static INFO: AtomicPtr<StartInfo> = AtomicPtr::new(core::ptr::null_mut());

/// Keeps what the kernel handed over. Called once, before the program's
/// own code runs.
///
/// # Safety
///
/// `info` is what the kernel left in `rdi` when it started the program.
#[cfg(any(target_os = "none", all(feature = "float", target_env = "musl")))]
pub(crate) unsafe fn set(info: *const StartInfo) {
    INFO.store(info.cast_mut(), Ordering::Release);
}

fn info() -> Option<&'static StartInfo> {
    // SAFETY: the pointer is null or what the kernel handed over: a
    // structure in the memory of this program that nothing changes.
    unsafe { INFO.load(Ordering::Acquire).as_ref() }
}

/// The bytes at an address the kernel named in the start information.
fn bytes_at(address: u64, length: u64) -> &'static [u8] {
    if address == 0 || length == 0 {
        return &[];
    }
    // SAFETY: the kernel wrote these bytes above the stack of the program
    // before it started it, and nothing changes them.
    unsafe { core::slice::from_raw_parts(address as *const u8, length as usize) }
}

/// The number of this program. No other program had it since the system
/// started.
pub fn program() -> u32 {
    info().map_or(0, |info| info.program)
}

/// Whether this is a program of the system: one that was started from the
/// folder of the system's own programs and may do what only those may.
pub fn is_system() -> bool {
    info().is_some_and(|info| info.flags & START_SYSTEM != 0)
}

/// Whether the system is a test build, which takes the lines of
/// [`crate::test_line!`].
pub fn is_test() -> bool {
    info().is_some_and(|info| info.flags & START_TEST != 0)
}

/// Whether the system is a test build in which a program of the system can
/// bring the kernel down on purpose ([`crate::system::test`]).
pub fn is_crash_test() -> bool {
    info().is_some_and(|info| info.flags & START_CRASH_TEST != 0)
}

/// The path of the file this program was started from.
pub fn path() -> &'static str {
    info().map_or("", |info| core::str::from_utf8(bytes_at(info.path, info.path_len)).unwrap_or(""))
}

/// The current folder of the program: where paths are read from that do
/// not begin at the root. A program starts in the folder of the one that
/// started it; at the command prompt that is the folder the prompt shows.
pub fn folder() -> String {
    let mut buffer = alloc::vec![0u8; 256];
    loop {
        let (buffer_at, buffer_len) = sys::span_mut(&mut buffer);
        // SAFETY: the kernel writes at most `buffer_len` bytes to the
        // buffer, which is this function's.
        let Ok(length) = (unsafe { sys::ask(call::FOLDER, [buffer_at, buffer_len, 0, 0, 0, 0]) }) else {
            return String::from("/");
        };
        let length = length as usize;
        if length <= buffer.len() {
            buffer.truncate(length);
            return String::from_utf8(buffer).unwrap_or_else(|_| String::from("/"));
        }
        buffer.resize(length, 0);
    }
}

/// Makes another folder the current one. It has to be there.
pub fn set_folder(path: &str) -> Result<(), Error> {
    let (path_at, path_len) = sys::span(path.as_bytes());
    // SAFETY: the kernel only reads the path.
    unsafe { sys::ask(call::SET_FOLDER, [path_at, path_len, 0, 0, 0, 0]) }.map(|_| ())
}

/// The arguments the program was started with, in their order. The path of
/// the program is not among them.
pub fn arguments() -> Arguments<'static> {
    Arguments::new(info().map_or(&[], |info| bytes_at(info.arguments, info.arguments_len)))
}

/// The environment the program was started with: texts of the form `NAME=value`, each ended by a zero
/// byte. [`duffos_abi::variables`] goes through them. A program that is started with nothing else
/// said about it gets that of the one that starts it; the first one has none.
pub fn environment() -> Vec<u8> {
    let mut buffer = Vec::new();
    loop {
        let (buffer_at, buffer_len) = sys::span_mut(&mut buffer);
        // SAFETY: the kernel writes at most `buffer_len` bytes to the buffer, which is this
        // function's.
        let answer = unsafe { sys::ask(call::PROGRAM_ENVIRONMENT, [buffer_at, buffer_len, 0, 0, 0, 0]) };
        let length = answer.unwrap_or(0) as usize;
        if length <= buffer.len() {
            buffer.truncate(length);
            return buffer;
        }
        buffer.resize(length, 0);
    }
}

/// What the variable `name` of the environment is. If it is there more than once, the first counts.
pub fn variable(name: &str) -> Option<String> {
    let environment = environment();
    let mut found = duffos_abi::variables(&environment).filter(|(other, _)| *other == name);
    found.next().map(|(_, value)| String::from(value))
}

/// The environment `environment` with another value for the variable `name`, which may be new in it.
pub(crate) fn with_variable(environment: &[u8], name: &str, value: &str) -> Vec<u8> {
    let mut new = Vec::with_capacity(environment.len() + name.len() + value.len() + 2);
    let others = duffos_abi::variables(environment).filter(|(other, _)| *other != name);
    for (name, value) in others.chain([(name, value)]) {
        for part in [name.as_bytes(), b"=", value.as_bytes(), &[0]] {
            new.extend_from_slice(part);
        }
    }
    new
}

/// Walks over arguments as the kernel passes them: texts, each ended by a
/// zero byte.
#[derive(Clone, Debug)]
pub struct Arguments<'a> {
    rest: &'a [u8],
}

impl<'a> Arguments<'a> {
    /// Takes a block of arguments as it is.
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { rest: bytes }
    }
}

impl<'a> Iterator for Arguments<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        if self.rest.is_empty() {
            return None;
        }
        let end = self.rest.iter().position(|&byte| byte == 0).unwrap_or(self.rest.len());
        let text = &self.rest[..end];
        self.rest = self.rest.get(end + 1..).unwrap_or(&[]);
        // The kernel passes on what the one who started the program gave
        // it, and that need not be text.
        Some(core::str::from_utf8(text).unwrap_or(""))
    }
}

/// Puts arguments together the way the kernel wants them for a program
/// that is to be started: each text followed by a zero byte.
pub fn join_arguments(arguments: &[&str]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(arguments.iter().map(|argument| argument.len() + 1).sum());
    for argument in arguments {
        bytes.extend_from_slice(argument.as_bytes());
        bytes.push(0);
    }
    bytes
}
