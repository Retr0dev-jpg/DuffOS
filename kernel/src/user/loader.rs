//! The program loader: from an executable file to an address space that is
//! ready to run.
//!
//! The file is read whole and handed to `duffos-exe`, which checks all of
//! it before anything is mapped (see that crate for what a DuffOS program
//! must look like). What it lets through is laid out as the file says:
//!
//! * every part to load gets its pages, with its own rights: code can be
//!   run and not written, constants neither, data can be written and not
//!   run. The pages are filled through the kernel's map of physical memory,
//!   so they never have to be writable for the program first. Code and constants
//!   are not loaded once more if the program runs already ([`super::shared`]);
//! * the stack is [`STACK_BYTES`] large, and the page below it stays empty, so
//!   that a stack that overflows faults;
//! * at the top of the stack lie the path the program was started from, its
//!   arguments, and the [`StartInfo`] that points at both. The program
//!   starts with its first argument register pointing at that structure.
//!
//! Where the image, the stack and the memory go that the program asks for later is
//! another choice at each start ([`Places`]), so that nobody knows beforehand where
//! something is in it. The addresses that stand in the data of the program are put
//! right in the file that was read, before anything is mapped. A program that is
//! linked to its address, as all of them were up to DuffOS 0.6, goes there, and
//! has its stack and its memory where they were then.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ops::Range;

use duffos_abi::layout::STACK_BYTES;
use duffos_abi::{ABI_VERSION, START_CRASH_TEST, START_SYSTEM, START_TEST, StartInfo};
use duffos_exe::{NoteError, Places, Program};
use duffos_fs::FsError;
use duffos_fs::path;

use super::{StartError, current_thread, shared};
use crate::mm::memmap::PAGE_SIZE;
use crate::mm::user::{Access, AddressSpace, UserMapError, set_aside_anyhow};
use crate::rights::standing::{Standing, Starting};
use crate::room::{self, NoMemory};
use crate::task::UserEntry;
use crate::{fs, random, users};

/// The largest file that is read as an executable.
pub const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
/// The most that can be passed to a program as arguments, in bytes.
pub const MAX_ARGUMENT_BYTES: usize = 8 * 1024;
/// The longest path a program can be started from, in bytes.
const MAX_PATH_BYTES: usize = 4 * 1024;
/// The ending of the name of an executable.
pub const PROGRAM_ENDING: &str = ".app";

/// The largest side of a window a program can ask for, in pixels.
const MAX_WINDOW_SIDE: usize = 4096;
/// The smallest client area a window has if its program names none.
pub(super) const SMALLEST_WINDOW: (usize, usize) = (160, 80);

/// What a note says in place of a size when its program asks for the
/// background of the screen, to draw the icons of the desktop on.
const DESKTOP_WINDOW: &str = "desktop";

/// The window a program asks for in its note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowSpec {
    /// Size of the client area.
    pub size: (usize, usize),
    /// The smallest client area the program can work with.
    pub min_size: (usize, usize),
    /// The program asks for the background of the screen in place of a
    /// window: it has the size of the desktop, whatever that is.
    pub desktop: bool,
    /// The program has no use for the window when somebody reads what it
    /// writes: it does its work and says there what came of it.
    pub only_unread: bool,
    /// The same if somebody gives it something to read or reads what it
    /// writes. This time only: it goes by how the program is started.
    pub only_alone: bool,
}

/// Reads a size as a note writes it: `<width>x<height>`, in pixels.
fn size_in(text: &str) -> Option<(usize, usize)> {
    let (width, height) = text.split_once('x')?;
    let side = |text: &str| text.trim().parse().ok().filter(|side| (1..=MAX_WINDOW_SIDE).contains(side));
    Some((side(width)?, side(height)?))
}

/// What the note of an executable says about a window: the line `window`
/// asks for one and gives its size, the line `window_min` the smallest
/// size the program can work with. `window = desktop` asks for the
/// background of the screen. With `window_when_read = no` the program gets
/// none when it is started by one that reads its output, as the prompt does.
/// `window_unless = -c` names a first argument with which that is so, and also
/// when it is started by one that gives it something to read.
fn window_in(manifest: &duffos_exe::Manifest<'_>, arguments: &[u8]) -> Result<Option<WindowSpec>, StartError> {
    let Some(size) = manifest.get("window") else {
        return Ok(None);
    };
    if size.trim().eq_ignore_ascii_case(DESKTOP_WINDOW) {
        return Ok(Some(WindowSpec {
            size: (0, 0),
            min_size: (0, 0),
            desktop: true,
            only_unread: false,
            only_alone: false,
        }));
    }
    let size = size_in(size).ok_or(StartError::BadWindow)?;
    let min_size = match manifest.get("window_min") {
        Some(min_size) => size_in(min_size).ok_or(StartError::BadWindow)?,
        None => SMALLEST_WINDOW,
    };
    Ok(Some(WindowSpec {
        size,
        min_size: (min_size.0.min(size.0), min_size.1.min(size.1)),
        desktop: false,
        only_unread: manifest.get("window_when_read").is_some_and(|with| with.eq_ignore_ascii_case("no")),
        only_alone: first_argument(arguments).is_some_and(|first| manifest.get("window_unless") == Some(first)),
    }))
}

/// The first of the arguments a program is started with, if it has any.
pub fn first_argument(arguments: &[u8]) -> Option<&str> {
    let first = arguments.split(|&byte| byte == 0).next()?;
    core::str::from_utf8(first).ok().filter(|first| !first.is_empty())
}

/// What the note of an executable says about its program.
pub struct About {
    /// What the program is called.
    pub name: String,
    /// The id the program gives itself; empty if it gives none.
    pub id: String,
    /// The picture the program asks for, as its note names or describes
    /// it; empty if it asks for none.
    pub icon: String,
    /// The program has one window at most.
    pub single: bool,
    /// The program belongs into a Command Prompt.
    pub is_for_the_prompt: bool,
}

/// A program that is ready to run.
pub struct Loaded {
    pub space: AddressSpace,
    pub entry: UserEntry,
    /// Where its parts are.
    pub places: Places,
    /// From where to where its image reaches, if it was free to be anywhere. The addresses in
    /// its file count from the beginning of that.
    pub moved_to: Option<Range<u64>>,
    /// What the program says about itself.
    pub about: About,
    /// What holds it, or nothing.
    pub standing: Arc<Standing>,
    /// Whether it is a program of the system that nothing holds.
    pub system: bool,
    /// How many parts of the file were loaded.
    pub parts: usize,
    /// How many pages of them were there already, because the program runs.
    pub known_pages: usize,
    /// It is to share nothing with others, and neither are the libraries that it opens.
    pub is_alone: bool,
    /// The window the program asks for, if it asks for one.
    pub window: Option<WindowSpec>,
}

fn no_memory(_: NoMemory) -> StartError {
    StartError::Memory(UserMapError::OutOfMemory)
}

/// A file that lies in memory where nobody may write, as one that [`load`] can work on.
pub fn copy(file: &[u8]) -> Result<Vec<u8>, StartError> {
    room::copy(file).map_err(no_memory)
}

/// Reads the file whole that is shown at `path`.
pub fn read(path: &str) -> Result<Vec<u8>, StartError> {
    let found = users::on_disk(path, fs::metadata).map_err(StartError::File)?;
    if found.is_dir {
        return Err(StartError::Folder);
    }
    if found.size == 0 {
        return Err(StartError::Empty);
    }
    if found.size > MAX_FILE_BYTES {
        return Err(StartError::TooLarge);
    }
    // To read a file the file system has to know where it lies, and keeps that in mind. For a long one on a stick
    // that takes a good deal of memory as well, and this is the time for it: not when the
    // memory for the file is taken, and all that may be was given away for that.
    users::on_disk(path, |path| fs::read_at(path, 0, &mut [0; 1])).map_err(StartError::File)?;
    // The whole file has to be in memory for a moment, beside the parts of the program that are made of
    // it. Where swap can make room for that, this waits until it has. If it cannot, the request below
    // may still be granted.
    let mut file = {
        let _room = set_aside_anyhow(found.size.div_ceil(PAGE_SIZE) as usize);
        room::zeros(found.size as usize).map_err(no_memory)?
    };
    let mut done = 0;
    while done < file.len() {
        let piece = users::on_disk(path, |path| fs::read_at(path, done as u64, &mut file[done..]));
        match piece.map_err(StartError::File)? {
            // The file became shorter while it was read.
            0 => return Err(StartError::File(FsError::Corrupt("a file ends before its length"))),
            count => done += count,
        }
    }
    Ok(file)
}

/// The name of a program whose executable does not give one: the name of
/// its file without the ending.
fn name_from_path(path: &str) -> &str {
    let name = path::file_name(path).unwrap_or("program");
    let cut = name.len().saturating_sub(PROGRAM_ENDING.len());
    match name.get(cut..) {
        Some(ending) if cut > 0 && ending.eq_ignore_ascii_case(PROGRAM_ENDING) => &name[..cut],
        _ => name,
    }
}

/// What the note of the executable at `path` says about its program.
fn about(manifest: &duffos_exe::Manifest<'_>, path: &str) -> About {
    let name = manifest
        .name()
        .filter(|name| !name.chars().any(char::is_control))
        .unwrap_or_else(|| name_from_path(path));
    About {
        name: String::from(name),
        id: String::from(manifest.get("id").unwrap_or("")),
        icon: String::from(manifest.get("icon").unwrap_or("")),
        single: manifest.is_yes("single"),
        is_for_the_prompt: manifest.is_for_the_prompt(),
    }
}

/// Reads what the file that is shown at `path` says about its program, without loading
/// the program: its header, the table of its parts and its note.
pub fn about_file(path: &str) -> Result<About, StartError> {
    let found = users::on_disk(path, fs::metadata).map_err(StartError::File)?;
    if found.is_dir {
        return Err(StartError::Folder);
    }
    let mut room = room::zeros(duffos_exe::MAX_NOTE_BYTES).map_err(no_memory)?;
    let mut failed = None;
    let read = |offset: u64, into: &mut [u8]| {
        let mut done = 0;
        while done < into.len() {
            match users::on_disk(path, |path| fs::read_at(path, offset + done as u64, &mut into[done..])) {
                // The file became shorter while it was read.
                Ok(0) => return false,
                Ok(count) => done += count,
                Err(error) => {
                    failed = Some(error);
                    return false;
                }
            }
        }
        true
    };
    match duffos_exe::read_note(found.size, read, &mut room) {
        Ok(manifest) => Ok(about(&manifest, path)),
        Err(NoteError::NotAProgram(error)) => Err(StartError::NotAProgram(error)),
        Err(NoteError::Unreadable) => Err(StartError::File(failed.unwrap_or(FsError::Corrupt("a file ends before its length")))),
    }
}

/// Chooses where the parts of a program go.
fn places_for(program: &Program) -> Places {
    if program.is_movable() && !cfg!(feature = "fixed-places") {
        Places::random(program.end(), random::below)
    } else {
        Places::FIXED
    }
}

/// Puts the parts of an executable into the memory of a program. `file` has the addresses in it
/// that are right there, and `common` is what others have as well. On failure some of it stays.
pub(super) fn map_parts(
    space: &mut AddressSpace,
    file: &[u8],
    parts: &Program,
    common: Option<&shared::Parts>,
) -> Result<(), UserMapError> {
    if let Some(common) = common {
        space.share(&common.pages)?;
    }
    // How many of the shared pages have their places.
    let mut shared_pages = 0;
    for segment in parts.segments() {
        let pages = segment.pages() as usize;
        if let Some(common) = common.filter(|_| segment.is_constant()) {
            space.map_shared(segment.first_page(), &common.pages, shared_pages, pages, segment.executable)?;
            shared_pages += pages;
            continue;
        }
        let access = match (segment.writable, segment.executable) {
            (true, _) => Access::DATA,
            (false, true) => Access::CODE,
            (false, false) => Access::READ_ONLY,
        };
        space.map_range(segment.first_page(), pages, access)?;
        // `duffos-exe` has made sure that these bytes are inside the file. What
        // the file does not fill stays zero, as the pages came.
        if !space.fill(segment.address, &file[segment.file_range()]) {
            return Err(not_filled(space));
        }
    }
    Ok(())
}

/// Why something could not be put into pages that have just been mapped: some of them may be on the disk by
/// now, and do not come back.
fn not_filled(space: &mut AddressSpace) -> UserMapError {
    if space.take_lost().is_some() { UserMapError::OutOfMemory } else { UserMapError::BadAddress }
}

/// Builds the address space of the program whose executable is in `file`, for whoever calls:
/// if that is a program, what holds it holds the new one as well. `is_of_the_system` says
/// whether `path` is in the folder of the system's own programs.
/// `program` is the number it will have, `limit_pages` the most pages it
/// may ever have. What is in `file` afterwards is the program as it lies in
/// memory, with the addresses of this one run in it: it is not to be used again.
pub fn load(
    file: &mut [u8],
    path: &str,
    arguments: &[u8],
    program: u32,
    is_of_the_system: bool,
    limit_pages: usize,
) -> Result<Loaded, StartError> {
    if arguments.len() > MAX_ARGUMENT_BYTES || path.len() > MAX_PATH_BYTES {
        return Err(StartError::ArgumentsTooLong);
    }
    let image = duffos_exe::parse(file).map_err(StartError::NotAProgram)?;
    let window = window_in(&image.manifest, arguments)?;
    let about = about(&image.manifest, path);
    // While the file is still the one that was read: it is known by what is in it.
    let starting = Starting {
        name: &about.name,
        path,
        file,
        is_of_the_system,
        id: &about.id,
        asks: image.manifest.get("asks"),
        reaches: image.manifest.get("reaches"),
        icon: &about.icon,
    };
    let starter = current_thread();
    let standing = Standing::of(&starting, starter.as_ref().map(|thread| thread.process.standing()))?;
    let system = is_of_the_system && standing.is_free();
    let mut parts = image.program;
    let is_alone = shared::is_alone(&image.manifest);
    let common = if is_alone { None } else { shared::of(file, &parts).map_err(StartError::Memory)? };
    let places = places_for(&parts);
    let moved_to = parts.is_movable().then(|| places.image..places.image + parts.end());
    duffos_exe::relocate(file, &mut parts, places.image).map_err(StartError::NotAProgram)?;
    let mut space = AddressSpace::new(limit_pages).map_err(StartError::Memory)?;
    // If that fails, the address space goes away with what is in it.
    map_parts(&mut space, file, &parts, common.as_ref()).map_err(StartError::Memory)?;

    let stack_pages = (STACK_BYTES / PAGE_SIZE) as usize;
    space
        .map_range(places.stack_top - STACK_BYTES, stack_pages, Access::DATA)
        .map_err(StartError::Memory)?;

    // From the top of the stack down: the path, the arguments, and the
    // structure that points at both, at an address the calling convention
    // can use as a stack pointer.
    let path_at = places.stack_top - path.len() as u64;
    let arguments_at = path_at - arguments.len() as u64;
    let info_at = (arguments_at - core::mem::size_of::<StartInfo>() as u64) & !15;
    let info = StartInfo {
        abi: ABI_VERSION,
        program,
        flags: (if system { START_SYSTEM } else { 0 })
            | (if cfg!(feature = "test-mirror") { START_TEST } else { 0 })
            | (if cfg!(feature = "crash-test") { START_CRASH_TEST } else { 0 }),
        arguments: arguments_at,
        arguments_len: arguments.len() as u64,
        path: path_at,
        path_len: path.len() as u64,
    };
    let written = space.fill(path_at, path.as_bytes())
        && space.fill(arguments_at, arguments)
        && space.fill(info_at, duffos_abi::bytes_of(&info));
    if !written {
        return Err(StartError::Memory(not_filled(&mut space)));
    }

    Ok(Loaded {
        entry: UserEntry {
            rip: parts.entry,
            rsp: info_at,
            argument: info_at,
            second: 0,
        },
        places,
        moved_to,
        about,
        standing,
        system,
        parts: parts.segments().len(),
        known_pages: common.map_or(0, |common| common.known_pages()),
        is_alone,
        window,
        space,
    })
}
