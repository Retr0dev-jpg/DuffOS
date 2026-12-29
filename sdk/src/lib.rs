//! What a DuffOS program is built against.
//!
//! A program is a Rust crate without the standard library. This crate
//! gives it what it needs to run: the place where the kernel starts it,
//! memory for `Box`, `Vec` and `String`, and the system calls as Rust
//! functions. The contract behind them is [`duffos_abi`], which the kernel
//! is built from as well.
//!
//! ```ignore
//! #![no_std]
//! #![no_main]
//!
//! use duffos_sdk::println;
//!
//! duffos_sdk::program! {
//!     main: main,
//!     id: "hello",
//!     name: "Hello",
//!     version: env!("CARGO_PKG_VERSION"),
//! }
//!
//! fn main() {
//!     println!("Hello from {}", duffos_sdk::env::path());
//! }
//! ```
//!
//! A program begins with one thread and can start more ([`thread`]); what is
//! here can be used by all of them, but for windows, which belong to the thread
//! that has opened them. It is built without floating-point and vector
//! instructions, unless it asks for them (the feature `float`, see the module
//! of that name), and so that it can run at any address: the system chooses
//! another one at each start. The file `.cargo/config.toml` of `DuffOS Apps`
//! holds the options that make the compiler and the linker do so.
//!
//! The parts that only make sense inside DuffOS (the entry point, the
//! allocator, what a panic does) are left out when the crate is built for
//! the machine it is built on, where `cargo test` runs the rest. What is built
//! for DuffOS is known by its target: the one without an operating system, or,
//! with the feature `float`, the one with the name of Linux and of its C
//! library `musl`, which such a program does not get.

#![no_std]

extern crate alloc;

pub mod appearance;
pub mod bluetooth;
#[cfg(feature = "gui")]
pub mod boot;
#[cfg(feature = "catalogue")]
pub mod catalogue;
#[cfg(feature = "gui")]
pub mod clipboard;
pub mod cpu;
#[cfg(feature = "gui")]
pub mod disk;
#[cfg(feature = "disk-lock")]
pub mod disklock;
pub mod drag;
pub mod env;
#[cfg(feature = "gui")]
pub mod files;
pub mod firewall;
#[cfg(feature = "float")]
pub mod float;
#[cfg(feature = "gui")]
pub mod follow;
pub mod fs;
#[cfg(feature = "gui")]
pub mod gui;
pub mod io;
pub mod lang;
pub mod library;
pub mod mem;
pub mod net;
pub mod note;
pub mod notify;
pub mod packages;
#[cfg(feature = "permissions")]
pub mod permissions;
pub mod pick;
pub mod poll;
pub mod power;
#[cfg(feature = "gui")]
pub mod print;
pub mod process;
pub mod programs;
pub mod random;
pub mod registry;
pub mod rights;
#[cfg(any(target_os = "none", all(feature = "float", target_env = "musl")))]
pub mod rt;
#[cfg(feature = "permissions")]
pub mod servers;
pub mod sound;
pub mod stream;
#[cfg(any(test, all(feature = "float", target_env = "musl")))]
mod support;
pub mod sync;
pub mod sys;
pub mod system;
pub mod thread;
pub mod time;
#[cfg(feature = "gui")]
pub mod update;
pub mod usb;
pub mod users;
#[cfg(feature = "gui")]
pub mod volumes;
#[cfg(feature = "web")]
pub mod web;

pub use duffos_abi as abi;
pub use duffos_abi::Error;

/// What the macros of this crate need from other crates.
#[doc(hidden)]
pub mod reexport {
    pub use alloc::format;
}

/// What the beginning of a program may return: nothing, or the code the
/// program ends with.
pub trait Termination {
    /// The code the program ends with.
    fn code(self) -> i32;
}

impl Termination for () {
    fn code(self) -> i32 {
        0
    }
}

impl Termination for i32 {
    fn code(self) -> i32 {
        self
    }
}

/// Makes a crate a DuffOS program: names the function it begins with and
/// says what the program is called. `id` is the name the system knows the
/// program by (small letters, digits and `-`), `name` the one people read.
/// More lines of `key: "value"` may follow; they go into the note of the
/// executable as they are.
///
/// A program that runs more than once has its code and its constants in memory once.
/// One that is told secrets, such as a password, says `share: "no"`: then no
/// copy of it can find out, by measuring how fast its own code is there, which part of it
/// another one has just used.
///
/// A program that writes lines and reads what is typed asks for no window and says `prompt: "yes"`: then
/// it can be packed and installed like one with a window, and opening it opens a Command Prompt in which it runs.
///
/// One of these lines is `asks`: the permissions the program needs, with commas between them, as in
/// `asks: "network, documents"`. There are
///
/// * `files`, `files-read`: to read and change, or only to read, all files of the user;
/// * `documents`, `pictures`: to read and change what is in that folder of his;
/// * `network`: to connect to others, `network-listen`: to have others connect;
/// * `programs`: to start other programs;
/// * `printer`, `camera`, `usb`: to use such a device on the USB directly, and `microphone`.
///
/// The user is asked once whether he allows it, and a call that needs one which he has not allowed answers
/// [`Error::NotAllowed`]. A program that names none needs none for its window, for playing sound, for its own
/// settings, its own folder and the one for its data (`/Home/AppData/` and its `id`), for `/tmp`, and for
/// having the system print or show something. A program of the system may do everything, unless it
/// names something here: then it may do just that.
///
/// A program that asks for `network` can name the servers it uses, 16 at the most, as in
/// `reaches: "api.example.com, *.example.com:443"`. `*.` stands for every name below the one behind it, which has
/// at least two parts; behind a server can be a port, several (`8000-8010`) or `web` (80 and 443). The user sees them
/// where he installs the program, and allows all of them with it. About any other server, and about each one of a
/// program that names none, he is asked the first time the program wants to go there: `net::resolve_for`, `connect`
/// and `send` wait for that, and answer [`Error::Blocked`] if he does not want it. Devices in his own network cannot
/// be named, for no maker knows them.
///
/// The function takes nothing and returns nothing or an `i32`, the code
/// the program ends with.
#[macro_export]
macro_rules! program {
    (
        main: $main:path,
        id: $id:expr,
        name: $name:expr,
        version: $version:expr
        $(, $key:ident: $value:expr)*
        $(,)?
    ) => {
        const _: () = {
            const ENTRIES: &[(&str, &str)] = &[
                ("id", $id),
                ("name", $name),
                ("version", $version),
                $((::core::stringify!($key), $value),)*
            ];
            const LENGTH: usize = $crate::note::padded_len(ENTRIES);

            /// What the kernel reads before it starts the file.
            #[used]
            #[unsafe(link_section = ".note.duffos")]
            static NOTE: $crate::note::Note<LENGTH> = $crate::note::Note::new(ENTRIES);

            /// Keeps the entry point of the SDK in the executable.
            #[used]
            static START: unsafe extern "C" fn() -> ! = $crate::rt::_start;

            /// Whose texts are shown.
            static ID: &str = $id;

            #[unsafe(no_mangle)]
            extern "Rust" fn duffos_main() -> i32 {
                $crate::lang::begin(&ID);
                $crate::Termination::code($main())
            }
        };
    };
}

/// Makes a crate a library that programs share: names the table of its functions, which begins with a
/// [`LibraryHead`](duffos_abi::LibraryHead), and says what the library is called. `id` is the name that
/// programs ask for, and that of its file.
///
/// The crate has a file `build.rs` that tells the linker where the executable starts: a library
/// starts nowhere, and has its table there.
///
/// ```ignore
/// println!("cargo::rustc-link-arg-bins=--entry=DUFFOS_LIBRARY");
/// ```
#[macro_export]
macro_rules! library {
    (
        table: $type:ty = $table:expr,
        id: $id:expr,
        name: $name:expr,
        version: $version:expr
        $(,)?
    ) => {
        /// The table of its functions, which the kernel looks for where a program begins.
        #[used]
        #[unsafe(no_mangle)]
        static DUFFOS_LIBRARY: $type = $table;

        const _: () = {
            const ENTRIES: &[(&str, &str)] =
                &[("id", $id), ("name", $name), ("version", $version), ("library", "yes")];
            const LENGTH: usize = $crate::note::padded_len(ENTRIES);

            /// What the kernel reads before it loads the file.
            #[used]
            #[unsafe(link_section = ".note.duffos")]
            static NOTE: $crate::note::Note<LENGTH> = $crate::note::Note::new(ENTRIES);
        };
    };
}

/// Writes formatted text to the output of the program.
#[macro_export]
macro_rules! print {
    ($($argument:tt)*) => {
        $crate::io::print_formatted(::core::format_args!($($argument)*))
    };
}

/// Writes formatted text and a line break to the output of the program.
#[macro_export]
macro_rules! println {
    () => {
        $crate::io::print("\n")
    };
    ($($argument:tt)*) => {
        $crate::io::print_formatted(::core::format_args!("{}\n", ::core::format_args!($($argument)*)))
    };
}

/// Says what the program shows, for the automated tests of the system: a
/// line `<who>| <text>` on the serial port. Only a test build of the system
/// takes such lines; on every other one the text is not even put together.
#[macro_export]
macro_rules! test_line {
    ($who:literal, $($argument:tt)*) => {
        if $crate::env::is_test() {
            $crate::io::test_line(&$crate::reexport::format!(concat!($who, "| {}"), ::core::format_args!($($argument)*)));
        }
    };
}

#[cfg(test)]
mod tests;
