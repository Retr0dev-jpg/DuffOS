//! Libraries: code that programs share, in files of its own.
//!
//! A program asks for one by its name, and gets the address of a table of functions in its own
//! memory. What the file of a library has to be like is in `duffos-exe`, and what its table says
//! in `duffos-abi`. The kernel does with it what it does with a program: it reads the file whole, puts the
//! addresses in its data right for a place that is another one in each program, and maps the
//! parts. The code and the constants are in memory once for all who have the library open ([`super::shared`]);
//! what a library writes to is each program's own, and so is what it has asked the system for.
//!
//! Only files in the folder [`LIBRARY_FOLDER`] are taken, where none but the system can
//! put one: the code of a library does with the rights of the program what that could do. A library stays
//! until the program ends. If its file becomes another one meanwhile, whoever has it open goes on with
//! what he has.

use alloc::string::String;
use core::fmt;
use core::ops::Range;

use duffos_abi::{Error, library as abi};
use duffos_exe::{ExeError, LIBRARY_ENDING, LIBRARY_FOLDER};
use duffos_lang::{Say, Speaker, say, shown};

use super::loader::{map_parts, read};
use super::telling::About;
use super::{Process, StartError, shared};
use crate::klog::log_info;
use crate::mm::memmap::PAGE_SIZE;
use crate::mm::user::UserMapError;
use crate::random;

/// The most libraries that a program can have open.
pub(super) const MOST: usize = 8;

/// The name of a library, which goes along when somebody says where a program has failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LibraryName {
    bytes: [u8; abi::MAX_NAME_BYTES],
    length: u8,
}

impl LibraryName {
    /// `None` if a library cannot be called that. So a name leads to no other folder.
    fn new(name: &str) -> Option<Self> {
        let is_good = |byte: &u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-';
        let mut bytes = [0; abi::MAX_NAME_BYTES];
        bytes.get_mut(..name.len())?.copy_from_slice(name.as_bytes());
        (!name.is_empty() && name.as_bytes().iter().all(is_good)).then_some(Self { bytes, length: name.len() as u8 })
    }

    pub(super) fn as_str(&self) -> &str {
        str::from_utf8(&self.bytes[..usize::from(self.length)]).unwrap_or_default()
    }
}

impl fmt::Display for LibraryName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A library that a program has opened.
pub(super) struct Library {
    name: LibraryName,
    /// Which version its table has.
    interface: u32,
    /// From where to where it reaches.
    image: Range<u64>,
    /// Where the table of its functions is.
    table: u64,
}

impl Library {
    pub(super) fn name(&self) -> LibraryName {
        self.name
    }

    pub(super) fn image(&self) -> &Range<u64> {
        &self.image
    }

    /// The address of the table, for whoever needs this version of it at least.
    fn table(&self, interface: u32) -> Result<u64, Error> {
        if self.interface >= interface { Ok(self.table) } else { Err(Error::WrongVersion) }
    }
}

/// What is in the file of a library is none.
struct NoLibrary(ExeError);

impl Say for NoLibrary {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        say!(to, "it is no library of DuffOS: {error}", error = self.0)
    }
}

/// Chooses where a library of `bytes` goes.
pub(super) fn place(bytes: u64, is_free: impl Fn(&Range<u64>) -> bool) -> Range<u64> {
    let below = |limit| if cfg!(feature = "fixed-places") { 0 } else { random::below(limit) };
    duffos_exe::library_place(bytes, is_free, below)
}

/// Puts the library of this name into the memory of the program, if it is not there yet. Answers the address of
/// the table of its functions, which has at least the version `interface`.
pub(super) fn open(process: &Process, name: &str, interface: u32) -> Result<u64, Error> {
    let name = LibraryName::new(name).ok_or(Error::BadArgument)?;
    let refused = |error: StartError| {
        process.set_detail(format_args!("{}", shown(&error)));
        error.to_abi()
    };
    // Its file is something long, and of two threads that open the same one the second one finds it there.
    let _turn = process.turn_at_long_data()?;
    if let Some(table) = process.with_memory(|memory| Ok(memory.library(name).map(|library| library.table(interface))))? {
        return table;
    }

    let path = [LIBRARY_FOLDER, "/", name.as_str(), LIBRARY_ENDING].concat();
    let mut file = read(&path).map_err(refused)?;
    let (image, head) = duffos_exe::parse_library(&file).map_err(|error| {
        process.set_detail(format_args!("{}", shown(&NoLibrary(error))));
        Error::NotAProgram
    })?;
    let version = head.interface;
    // A file that has another name now is not the library that was asked for.
    if image.manifest.get("id") != Some(name.as_str()) {
        return Err(Error::NotFound);
    }
    if version < interface {
        return Err(Error::WrongVersion);
    }
    let mut parts = image.program;
    let no_memory = |error: UserMapError| refused(StartError::Memory(error));
    let common = if process.is_alone { None } else { shared::of(&file, &parts).map_err(no_memory)? };
    // Why it does not work is said when the lock of the memory is free again.
    let mut why = None;
    let opened = process.with_memory(|memory| {
        let library = memory.add_library(parts.end(), |space, image| {
            let mut refused = |error: StartError| {
                why = Some(error);
                error.to_abi()
            };
            duffos_exe::relocate(&mut file, &mut parts, image.start).map_err(|error| refused(StartError::NotAProgram(error)))?;
            if let Err(error) = map_parts(space, &file, &parts, common.as_ref()) {
                for part in parts.segments() {
                    space.unmap_range(part.first_page(), part.pages() as usize);
                }
                if let Some(common) = &common {
                    space.stop_sharing(&common.pages);
                }
                return Err(refused(StartError::Memory(error)));
            }
            Ok(Library { name, interface: version, image, table: parts.entry })
        })?;
        library.table(interface)
    });
    let table = opened.map_err(|error| why.map_or(error, refused))?;
    let known_pages = common.map_or(0, |common| common.known_pages());
    let known = match known_pages {
        0 => String::new(),
        pages => {
            shared::count(pages);
            alloc::format!("; {} KiB of it were there already", pages as u64 * PAGE_SIZE / 1024)
        }
    };
    if !process.quiet {
        process.tells(About::Programs, || {
            log_info!(
                "{} (program {}) has opened the library {name} (version {version} of its table, {} KiB in {} parts{known})",
                process.name,
                process.id,
                parts.pages() * PAGE_SIZE / 1024,
                parts.segments().len()
            );
        });
    }
    Ok(table)
}
