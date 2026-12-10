//! The system calls: what a program can ask the kernel for.
//!
//! A program raises interrupt 0x80 with the number of the call in `rax` and
//! its arguments in `rdi`, `rsi`, `rdx`, `r10`, `r8` and `r9`; the answer
//! comes back in `rax`. The numbers, the structures and the error codes are
//! in the `duffos-abi` crate, which the programs are built from as well.
//!
//! A call runs on the kernel stack of the program's task, with interrupts
//! on, like any other code of the kernel: it can wait, and the timer can
//! give the CPU to another task in the middle of it.
//!
//! Nothing a program passes is trusted. A number that names no call is an
//! error. A pointer is never used as one: the bytes behind it are copied
//! out of or into the program's memory by way of its page tables
//! ([`crate::mm::user::AddressSpace::read`]), which fails, without a fault,
//! where the program itself could not read or write. Text is checked to be
//! UTF-8 after it was copied, so the program cannot change it in between.

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use duffos_abi::{
    DateTime, DirEntry, ENTRY_FOLDER, Error, ExitInfo, FOREVER, MemoryInfo, SystemInfo, VolumeInfo, WindowInfo, call, ended,
};
use duffos_fs::block::BlockError;
use duffos_fs::{FsError, Metadata, WriteMode, path};
use duffos_gfx::menu;
use duffos_gfx::window::{Cursor, RECORD_BYTES};
use duffos_kcore::display::{self as sizes, Size};
use duffos_kcore::drag::Effect;
use duffos_registry::{Change, Value, Who};

use super::{Child, Ended, OUTPUT_BYTES, Pipe, Process, WAIT_STEP_MS, loader};
use crate::apps::WindowError;
use crate::arch::interrupts::InterruptFrame;
use crate::arch::{cpu, cpuinfo};
use crate::clipboard::{self, Content};
use crate::drivers::framebuffer;
use crate::gui::canvas::Rect;
use crate::gui::carry::{self, Load};
use crate::gui::icons::Icon;
use crate::gui::window::{Waited, Window};
use crate::mm::memmap::PAGE_SIZE;
use crate::mm::phys;
use crate::power::{self, Action};
use crate::registry::{self, NoChange};
use crate::{display, fs, klog, task, time};

/// The longest text a call takes: a path, mostly.
const MAX_TEXT_BYTES: usize = 4096;
/// The most a single call writes to a file. Larger files are written in
/// pieces, the later ones added to the end.
const MAX_WRITE_BYTES: usize = 16 * 1024 * 1024;
/// Files are read through a buffer of this size.
const READ_BUFFER_BYTES: usize = 64 * 1024;
/// The longest text of a value of the registry a call takes: a list of as
/// many items as a list can have, each as long as an item can be and
/// written with every character escaped.
const MAX_VALUE_TEXT_BYTES: usize = 64 * 1024;
/// Programs a program can have started and not let go of.
const MAX_CHILDREN: usize = 8;
/// The longest title a window can be given, in characters.
const MAX_TITLE_CHARS: usize = 200;
/// The longest side a program can ask for its window, in pixels.
const MAX_ASKED_SIDE: u64 = 1 << 14;
/// How long a program that waits for another one to end then waits for the
/// memory of that one to be given back, in milliseconds.
const FREED_WAIT_MS: u64 = 5000;
/// The folders at the top of the volume that only programs of the system
/// may change anything in.
const PROTECTED_FOLDERS: [&str; 2] = ["System", "Apps"];

/// What a call comes to.
enum Outcome {
    /// The value for `rax`.
    Answer(u64),
    /// The program has asked to be ended, with this code.
    Exit(i32),
}

/// Called for interrupt 0x80 from ring 3, with interrupts masked.
pub fn handle(frame: &mut InterruptFrame) {
    let Some(process) = super::current() else {
        frame.rax = Error::BadCall.to_answer();
        return;
    };
    // SAFETY: the interrupt came from ring 3, so no lock of the kernel is
    // held, and the CPU has put this code on the kernel stack of the task.
    // An interrupt that arrives now returns to this place.
    unsafe { cpu::enable_interrupts() };
    let outcome = dispatch(&process, frame);
    // The way back to ring 3 is not to be interrupted half way.
    cpu::disable_interrupts();
    match outcome {
        Outcome::Answer(value) => frame.rax = value,
        Outcome::Exit(code) => super::finish(process, Ended::Exited(code)),
    }
    // The border: this is where a program is ended that somebody wants
    // ended. It was woken for it if it waited inside the call.
    if process.is_killed() {
        super::finish(process, Ended::Killed);
    }
}

fn dispatch(process: &Arc<Process>, frame: &InterruptFrame) -> Outcome {
    let a = [frame.rdi, frame.rsi, frame.rdx, frame.r10, frame.r8, frame.r9];
    let result = match frame.rax {
        // The code is the low half of the register, as a signed number.
        call::EXIT => return Outcome::Exit(a[0] as i32),
        call::WRITE => write(process, a[0], a[1]),
        call::UPTIME => Ok(time::uptime_ms()),
        call::CLOCK => clock(process, a[0]),
        call::SLEEP => sleep(process, a[0]),
        call::YIELD => {
            task::yield_now();
            Ok(0)
        }
        call::MEMORY_MAP => process.with_memory(|memory| memory.map(a[0])),
        call::MEMORY_UNMAP => process.with_memory(|memory| memory.unmap(a[0], a[1])).map(|()| 0),
        call::MEMORY_INFO => memory_info(process, a[0]),
        call::FS_LIST => fs_list(process, a[0], a[1], a[2], a[3]),
        call::FS_METADATA => fs_metadata(process, a[0], a[1], a[2], a[3]),
        call::FS_INFO => fs_info(process, a[0]),
        call::FS_READ => fs_read(process, a[0], a[1], a[2], a[3], a[4]),
        call::FS_WRITE => fs_write(process, a[0], a[1], a[2], a[3], a[4]),
        call::FS_CREATE_DIR => fs_change(process, a[0], a[1], fs::create_dir),
        call::FS_REMOVE => fs_change(process, a[0], a[1], fs::remove),
        call::FS_RENAME => fs_rename(process, a[0], a[1], a[2], a[3]),
        call::ERROR_DETAIL => error_detail(process, a[0], a[1]),
        call::FOLDER => folder(process, a[0], a[1]),
        call::WINDOW_ASKED => window_asked(process, a[0], a[1]),
        call::SET_FOLDER => set_folder(process, a[0], a[1]),
        call::FS_GENERATION => Ok(fs::generation()),
        call::SPAWN => spawn(process, a[0], a[1], a[2], a[3], a[4]),
        call::WAIT => wait(process, a[0], a[1], a[2]),
        call::OUTPUT_READ => output_read(process, a[0], a[1], a[2], a[3]),
        call::KILL => kill(process, a[0]),
        call::REGISTRY_READ => registry_read(process, a[0], a[1], a[2], a[3]),
        call::REGISTRY_WRITE => registry_write(process, a[0], a[1], a[2], a[3]),
        call::REGISTRY_REMOVE => registry_remove(process, a[0], a[1]),
        call::REGISTRY_LIST => registry_list(process, a[0], a[1], a[2], a[3]),
        call::REGISTRY_WATCH => registry_watch(process, a[0], a[1], a[2], a[3]),
        call::WINDOW_INFO => window_info(process, a[0]),
        call::WINDOW_SET_TITLE => window_set_title(process, a[0], a[1]),
        call::WINDOW_SET => window_set(process, a[0], a[1]),
        call::WINDOW_EVENT => window_event(process, a[0], a[1]),
        call::WINDOW_DRAW => window_draw(process, a[0], [a[1], a[2], a[3], a[4], a[5]]),
        // A picture of the rectangle alone: its rows are as long as it is
        // wide, and its first pixel is the corner of the rectangle.
        call::WINDOW_DRAW_PART => window_draw_part(process, a[0], [a[1], a[2], a[3], a[4]]),
        call::WINDOW_MENU => window_menu(process, a[0], a[1], a[2], a[3]),
        call::WINDOW_INTERRUPT => window(process).map(|window| window.take_interrupt() as u64),
        call::CLIPBOARD_KIND => Ok(clipboard_kind()),
        call::CLIPBOARD_READ => clipboard_read(process, a[0], a[1]),
        call::CLIPBOARD_WRITE => clipboard_write(process, a[0], a[1], a[2]),
        call::DRAG_BEGIN => drag_begin(process, a),
        call::DRAG_KIND => Ok(drag_kind(process)),
        call::DRAG_READ => drag_read(process, a[0], a[1]),
        call::SYSTEM_INFO => system_info(process, a[0]),
        call::LOG_READ => log_read(process, a[0], a[1]),
        call::POWER_REQUEST => power_request(process, a[0]),
        call::POWER_STATE => Ok(power::is_requested() as u64),
        call::SCREEN_SIZES => screen_sizes(process, a[0], a[1]),
        call::SCREEN_CHOICE => Ok(screen_choice(a[0], a[1])),
        call::TASK_LIST => super::tasks::list(process, a[0], a[1]),
        call::PROGRAM_END => super::tasks::end(process, a[0]),
        call::WINDOW_RAISE => super::tasks::raise(process, a[0]),
        call::PROGRAM_ICON => super::tasks::icon(process, a[0], a[1], a[2]),
        call::LOG_WRITE => log_write(process, a[0], a[1], a[2]),
        call::NET_INFO => super::net::info(process, a[0]),
        call::NET_CONTROL => super::net::control(process, a[0]),
        call::NET_RESOLVE => super::net::resolve(process, a[0], a[1], a[2], a[3], a[4]),
        call::NET_PING => super::net::ping(process, a[0], a[1], a[2], a[3]),
        call::NET_NEIGHBOURS => super::net::neighbours(process, a[0], a[1]),
        call::NET_SOCKETS => super::net::all_sockets(process, a[0], a[1]),
        call::SOCKET_OPEN => super::net::open(process, a[0]),
        call::SOCKET_BIND => super::net::bind(process, a[0], a[1]),
        call::SOCKET_CONNECT => super::net::connect(process, a[0], a[1], a[2], a[3]),
        call::SOCKET_LISTEN => super::net::listen(process, a[0], a[1]),
        call::SOCKET_ACCEPT => super::net::accept(process, a[0], a[1], a[2]),
        call::SOCKET_SEND => super::net::send(process, a[0], a[1], a[2], a[3], a[4], a[5]),
        call::SOCKET_RECEIVE => super::net::receive(process, a[0], a[1], a[2], a[3], a[4]),
        call::SOCKET_CLOSE => super::net::close(process, a[0]),
        #[cfg(feature = "test-mirror")]
        call::TEST_LINE => test_line(process, a[0], a[1]),
        #[cfg(feature = "crash-test")]
        call::TEST_KERNEL => super::crash_test::call(process, a[0], a[1], a[2]),
        _ => Err(Error::BadCall),
    };
    Outcome::Answer(match result {
        Ok(value) => value,
        Err(error) => error.to_answer(),
    })
}

/// A length that a program passed, as the kernel counts.
fn length(value: u64) -> Result<usize, Error> {
    usize::try_from(value).map_err(|_| Error::BadAddress)
}

/// Fails unless the program may read (or, with `write`, read and write)
/// all of the memory it named.
pub(super) fn check(process: &Process, address: u64, length: usize, write: bool) -> Result<(), Error> {
    process.with_memory(|memory| {
        if memory.space.is_accessible(address, length, write) { Ok(()) } else { Err(Error::BadAddress) }
    })
}

/// Copies memory of the program into `buffer`.
fn copy_in(process: &Process, address: u64, buffer: &mut [u8]) -> Result<(), Error> {
    process.with_memory(|memory| if memory.space.read(address, buffer) { Ok(()) } else { Err(Error::BadAddress) })
}

/// Copies `data` into memory of the program.
pub(super) fn copy_out(process: &Process, address: u64, data: &[u8]) -> Result<(), Error> {
    process.with_memory(|memory| if memory.space.write(address, data) { Ok(()) } else { Err(Error::BadAddress) })
}

/// Copies `length` bytes of the program's memory, `max` at most.
fn bytes_in(process: &Process, address: u64, length: u64, max: usize) -> Result<Vec<u8>, Error> {
    let length = self::length(length)?;
    if length > max {
        return Err(Error::BadArgument);
    }
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(length).map_err(|_| Error::NoMemory)?;
    bytes.resize(length, 0);
    copy_in(process, address, &mut bytes)?;
    Ok(bytes)
}

/// Copies a text out of the program's memory.
pub(super) fn text_in(process: &Process, address: u64, length: u64) -> Result<String, Error> {
    String::from_utf8(bytes_in(process, address, length, MAX_TEXT_BYTES)?).map_err(|_| Error::BadText)
}

/// Copies a path out of the program's memory and brings it into the form
/// the file system works with. A path that does not begin at the root is
/// read from the current folder of the program.
pub(super) fn path_in(process: &Process, address: u64, length: u64) -> Result<String, Error> {
    let text = text_in(process, address, length)?;
    if text.is_empty() {
        return Err(Error::InvalidName);
    }
    if text.starts_with(path::SEPARATOR) {
        Ok(path::normalize(path::ROOT, &text))
    } else {
        Ok(path::normalize(&process.folder(), &text))
    }
}

/// The error of the file system as a program sees it, and the words that
/// go with it where it has some.
pub fn file_error(error: FsError) -> (Error, &'static str) {
    match error {
        FsError::NotFound => (Error::NotFound, ""),
        FsError::NotAFolder => (Error::NotAFolder, ""),
        FsError::IsAFolder => (Error::IsAFolder, ""),
        FsError::AlreadyExists => (Error::AlreadyExists, ""),
        FsError::FolderNotEmpty => (Error::FolderNotEmpty, ""),
        FsError::InvalidName => (Error::InvalidName, ""),
        FsError::NameTooLong => (Error::NameTooLong, ""),
        FsError::RootFolder => (Error::RootFolder, ""),
        FsError::IntoItself => (Error::IntoItself, ""),
        FsError::NoSpace => (Error::NoSpace, ""),
        FsError::FileTooLarge => (Error::FileTooLarge, ""),
        FsError::Corrupt(what) => (Error::Corrupt, what),
        FsError::Unsupported(what) => (Error::Unsupported, what),
        FsError::Disk(BlockError::OutOfRange) => (Error::DiskOutOfRange, ""),
        FsError::Disk(BlockError::DeviceError) => (Error::DiskDeviceError, ""),
        FsError::Disk(BlockError::Timeout) => (Error::DiskTimeout, ""),
        FsError::Disk(BlockError::Removed) => (Error::DiskRemoved, ""),
        FsError::NotMounted => (Error::NotMounted, ""),
    }
}

/// Turns the error of a call on files into the code for the program and
/// keeps its words for [`call::ERROR_DETAIL`].
pub(super) fn failed(process: &Process, error: FsError) -> Error {
    let (code, detail) = file_error(error);
    process.set_detail(format_args!("{detail}"));
    code
}

/// Fails unless the program may change the file or folder at `path`.
fn may_change(process: &Process, path: &str) -> Result<(), Error> {
    let top = path::components(path).next();
    let protected = top.is_some_and(|top| PROTECTED_FOLDERS.iter().any(|folder| top.eq_ignore_ascii_case(folder)));
    if protected && !process.is_system() { Err(Error::NotAllowed) } else { Ok(()) }
}

/// Puts as much of `bytes` into the pipe as there is room for, and waits
/// for room for the rest. Returns `false` if the program is being ended
/// before all of it was taken.
fn pipe_write(process: &Process, pipe: &Pipe, mut bytes: &[u8]) -> bool {
    loop {
        if pipe.abandoned.load(core::sync::atomic::Ordering::Acquire) {
            // Nobody reads any more.
            return true;
        }
        let taken = {
            let mut data = pipe.data.lock();
            let taken = OUTPUT_BYTES.saturating_sub(data.len()).min(bytes.len());
            // Room for this much was set aside when the pipe was made.
            data.extend(&bytes[..taken]);
            taken
        };
        bytes = &bytes[taken..];
        if taken > 0 {
            process.wake_watcher();
        }
        if bytes.is_empty() {
            return true;
        }
        if process.is_killed() {
            return false;
        }
        task::wait_timeout(WAIT_STEP_MS);
    }
}

fn write(process: &Process, address: u64, length: u64) -> Result<u64, Error> {
    let length = self::length(length)?;
    check(process, address, length, false)?;
    let mut buffer = [0u8; 512];
    let mut done = 0;
    while done < length {
        let piece = (length - done).min(buffer.len());
        copy_in(process, address + done as u64, &mut buffer[..piece])?;
        // Without a reader the bytes go nowhere.
        if let Some(pipe) = &process.output
            && !pipe_write(process, pipe, &buffer[..piece])
        {
            break;
        }
        done += piece;
    }
    Ok(done as u64)
}

fn clock(process: &Process, address: u64) -> Result<u64, Error> {
    let now = match crate::net::clock::now() {
        Ok(now) => DateTime {
            year: now.year,
            month: now.month,
            day: now.day,
            hour: now.hour,
            minute: now.minute,
            second: now.second,
            valid: 1,
        },
        Err(_) => DateTime::default(),
    };
    copy_out(process, address, duffos_abi::bytes_of(&now))?;
    Ok(0)
}

fn sleep(process: &Process, milliseconds: u64) -> Result<u64, Error> {
    // One more tick, because the current one has already begun.
    let end = time::ticks().saturating_add((milliseconds / time::MS_PER_TICK).saturating_add(2));
    loop {
        if process.is_killed() {
            return Err(Error::Interrupted);
        }
        let now = time::ticks();
        if now >= end {
            return Ok(0);
        }
        task::wait_timeout(((end - now).saturating_mul(time::MS_PER_TICK)).min(1000));
    }
}

fn memory_info(process: &Process, address: u64) -> Result<u64, Error> {
    let info = process.with_memory(|memory| {
        Ok(MemoryInfo {
            used: memory.space.pages() as u64 * PAGE_SIZE,
            limit: memory.space.limit_pages() as u64 * PAGE_SIZE,
        })
    })?;
    copy_out(process, address, duffos_abi::bytes_of(&info))?;
    Ok(0)
}

/// Adds the record of one file or folder to `bytes`.
fn push_record(bytes: &mut Vec<u8>, entry: &Metadata) {
    let modified = entry.modified.map_or(DateTime::default(), |time| DateTime {
        year: time.year,
        month: time.month,
        day: time.day,
        hour: time.hour,
        minute: time.minute,
        second: time.second,
        valid: 1,
    });
    let header = DirEntry {
        size: entry.size,
        modified,
        flags: if entry.is_dir { ENTRY_FOLDER } else { 0 },
        name_len: entry.name.len() as u32,
    };
    let end = bytes.len() + DirEntry::record_len(entry.name.len());
    bytes.extend_from_slice(duffos_abi::bytes_of(&header));
    bytes.extend_from_slice(entry.name.as_bytes());
    bytes.resize(end, 0);
}

/// Hands a row of records to the program, if its buffer holds them all.
/// Answers the number of bytes they take either way.
fn records_out(process: &Process, entries: &[Metadata], buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let total: usize = entries.iter().map(|entry| DirEntry::record_len(entry.name.len())).sum();
    if total as u64 <= buffer_len {
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(total).map_err(|_| Error::NoMemory)?;
        for entry in entries {
            push_record(&mut bytes, entry);
        }
        copy_out(process, buffer, &bytes)?;
    }
    Ok(total as u64)
}

fn fs_list(process: &Process, path: u64, path_len: u64, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let path = path_in(process, path, path_len)?;
    let entries = fs::list(&path).map_err(|error| failed(process, error))?;
    records_out(process, &entries, buffer, buffer_len)
}

fn fs_metadata(process: &Process, path: u64, path_len: u64, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let path = path_in(process, path, path_len)?;
    let entry = fs::metadata(&path).map_err(|error| failed(process, error))?;
    records_out(process, core::slice::from_ref(&entry), buffer, buffer_len)
}

fn fs_info(process: &Process, address: u64) -> Result<u64, Error> {
    let found = fs::info().map_err(|error| failed(process, error))?;
    let mut info = VolumeInfo {
        total_bytes: found.total_bytes,
        free_bytes: found.free_bytes,
        cluster_bytes: found.cluster_bytes,
        label_len: 0,
        label: [0; 32],
    };
    // As much of the label as fits, never half a character.
    let mut fits = found.label.len().min(info.label.len());
    while !found.label.is_char_boundary(fits) {
        fits -= 1;
    }
    info.label[..fits].copy_from_slice(&found.label.as_bytes()[..fits]);
    info.label_len = fits as u32;
    copy_out(process, address, duffos_abi::bytes_of(&info))?;
    Ok(0)
}

fn fs_read(process: &Process, path: u64, path_len: u64, offset: u64, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let path = path_in(process, path, path_len)?;
    let wanted = length(buffer_len)?;
    check(process, buffer, wanted, true)?;
    let mut piece = Vec::new();
    piece
        .try_reserve_exact(wanted.min(READ_BUFFER_BYTES))
        .map_err(|_| Error::NoMemory)?;
    piece.resize(wanted.min(READ_BUFFER_BYTES), 0);
    let mut done = 0;
    while done < wanted {
        let ask = (wanted - done).min(piece.len());
        let position = offset.checked_add(done as u64).ok_or(Error::BadArgument)?;
        let count = fs::read_at(&path, position, &mut piece[..ask]).map_err(|error| failed(process, error))?;
        copy_out(process, buffer + done as u64, &piece[..count])?;
        done += count;
        if count < ask {
            // The end of the file.
            break;
        }
    }
    Ok(done as u64)
}

fn fs_write(process: &Process, path: u64, path_len: u64, data: u64, data_len: u64, mode: u64) -> Result<u64, Error> {
    let path = path_in(process, path, path_len)?;
    let mode = match mode {
        duffos_abi::WRITE_REPLACE => WriteMode::Replace,
        duffos_abi::WRITE_APPEND => WriteMode::Append,
        _ => return Err(Error::BadArgument),
    };
    may_change(process, &path)?;
    let data = bytes_in(process, data, data_len, MAX_WRITE_BYTES)?;
    fs::write(&path, &data, mode).map_err(|error| failed(process, error))?;
    Ok(0)
}

/// A call that changes one file or folder and has nothing to answer.
fn fs_change(process: &Process, path: u64, path_len: u64, change: fn(&str) -> Result<(), FsError>) -> Result<u64, Error> {
    let path = path_in(process, path, path_len)?;
    may_change(process, &path)?;
    change(&path).map_err(|error| failed(process, error))?;
    Ok(0)
}

fn fs_rename(process: &Process, from: u64, from_len: u64, to: u64, to_len: u64) -> Result<u64, Error> {
    let from = path_in(process, from, from_len)?;
    let to = path_in(process, to, to_len)?;
    may_change(process, &from)?;
    may_change(process, &to)?;
    fs::rename(&from, &to).map_err(|error| failed(process, error))?;
    Ok(0)
}

fn error_detail(process: &Process, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let detail = process.detail();
    let detail = detail.as_str();
    let fits = detail.len().min(length(buffer_len)?);
    copy_out(process, buffer, &detail.as_bytes()[..fits])?;
    Ok(detail.len() as u64)
}

fn folder(process: &Process, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let folder = process.folder();
    if folder.len() as u64 <= buffer_len {
        copy_out(process, buffer, folder.as_bytes())?;
    }
    Ok(folder.len() as u64)
}

fn window_asked(process: &Process, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let window = process.window().ok_or(Error::NoWindow)?;
    let Some(asked) = window.asked() else {
        return Ok(0);
    };
    if asked.len() as u64 <= buffer_len {
        copy_out(process, buffer, asked.as_bytes())?;
        window.asked_taken();
    }
    Ok(asked.len() as u64)
}

fn set_folder(process: &Process, path: u64, path_len: u64) -> Result<u64, Error> {
    let path = path_in(process, path, path_len)?;
    let found = fs::metadata(&path).map_err(|error| failed(process, error))?;
    if !found.is_dir {
        return Err(Error::NotAFolder);
    }
    process.set_folder(path);
    Ok(0)
}

fn spawn(process: &Process, path: u64, path_len: u64, arguments: u64, arguments_len: u64, flags: u64) -> Result<u64, Error> {
    use duffos_abi::{SPAWN_CAPTURE, SPAWN_DETACHED};
    // A program that is let go of has nobody to read what it writes.
    if flags & !(SPAWN_CAPTURE | SPAWN_DETACHED) != 0 || flags == SPAWN_CAPTURE | SPAWN_DETACHED {
        return Err(Error::BadArgument);
    }
    let path = path_in(process, path, path_len)?;
    let arguments = bytes_in(process, arguments, arguments_len, loader::MAX_ARGUMENT_BYTES)?;
    // Why a program does not start is more than a code can say: the whole
    // sentence is kept for the program to ask for.
    let refused = |error: super::StartError| {
        process.set_detail(format_args!("{error}"));
        error.to_abi()
    };
    if flags & SPAWN_DETACHED != 0 {
        return match super::start(&path, &arguments, false, &process.folder()) {
            // Letting go of the hold on it is all it takes.
            Ok(child) => Ok(child.id() as u64),
            // A program with one window at most, which is open: it was
            // brought to the front, and that is what was wanted.
            Err(super::StartError::Window(WindowError::AlreadyOpen(_))) => Ok(0),
            Err(error) => Err(refused(error)),
        };
    }
    {
        let mut children = process.children.lock();
        if children.len() >= MAX_CHILDREN {
            return Err(Error::TooManyPrograms);
        }
        children.try_reserve(1).map_err(|_| Error::NoMemory)?;
    }
    // The new program starts in the folder this one is in.
    let child = super::start(&path, &arguments, flags & duffos_abi::SPAWN_CAPTURE != 0, &process.folder()).map_err(refused)?;
    let id = child.id();
    process.children.lock().push(child);
    Ok(id as u64)
}

/// The program with the number `id`, if this program started it and has
/// not let go of it.
fn child_of(process: &Process, id: u64) -> Result<Arc<Process>, Error> {
    process
        .children
        .lock()
        .iter()
        .find(|child| child.id() as u64 == id)
        .map(Child::process)
        .ok_or(Error::NoSuchProgram)
}

fn wait(process: &Process, id: u64, milliseconds: u64, info: u64) -> Result<u64, Error> {
    let child = child_of(process, id)?;
    if info != 0 {
        check(process, info, core::mem::size_of::<ExitInfo>(), true)?;
    }
    let how = child.wait_ended(milliseconds, &|| process.is_killed())?;
    // The answer comes when the memory of the program is back, which the
    // kernel's own task sees to at once: whoever looks next finds the
    // system as it was before the program ran.
    let _ = child.wait_gone(FREED_WAIT_MS, &|| process.is_killed());
    if info != 0 {
        let mut record = ExitInfo {
            kind: ended::EXITED,
            code: 0,
            reason_len: 0,
            reserved: 0,
            reason: [0; 160],
        };
        match how {
            Ended::Exited(code) => record.code = code,
            Ended::Killed => record.kind = ended::KILLED,
            Ended::Faulted(reason) => {
                record.kind = ended::FAULTED;
                let text = reason.as_str().as_bytes();
                record.reason[..text.len()].copy_from_slice(text);
                record.reason_len = text.len() as u32;
            }
        }
        copy_out(process, info, duffos_abi::bytes_of(&record))?;
    }
    // With the answer given, the program lets go of the one it waited for.
    let released: Vec<Child> = {
        let mut children = process.children.lock();
        let (gone, kept) = core::mem::take(&mut *children).into_iter().partition(|other| other.id() as u64 == id);
        *children = kept;
        gone
    };
    drop(released);
    Ok(0)
}

fn output_read(process: &Process, id: u64, buffer: u64, buffer_len: u64, milliseconds: u64) -> Result<u64, Error> {
    let child = child_of(process, id)?;
    let mut piece = [0u8; 1024];
    let wanted = length(buffer_len)?.min(piece.len());
    check(process, buffer, wanted, true)?;
    let count = child.read_output(&mut piece[..wanted], milliseconds, &|| process.is_killed())?;
    copy_out(process, buffer, &piece[..count])?;
    Ok(count as u64)
}

fn kill(process: &Process, id: u64) -> Result<u64, Error> {
    if let Ok(child) = child_of(process, id) {
        child.kill();
        return Ok(0);
    }
    // Programs of the system may end any program.
    let id = u32::try_from(id).map_err(|_| Error::NoSuchProgram)?;
    if process.is_system() && super::end_program(id) { Ok(0) } else { Err(Error::NoSuchProgram) }
}

/// Hands a text to the program, if its buffer holds all of it. Answers the
/// length of the text either way.
fn text_out(process: &Process, text: &str, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    if text.len() as u64 <= buffer_len {
        copy_out(process, buffer, text.as_bytes())?;
    }
    Ok(text.len() as u64)
}

/// Who the program is to the registry: a program of the system may change
/// every key, any other one the keys of its own branch.
fn registry_who(process: &Process) -> Who<'_> {
    if process.is_system() { Who::System } else { Who::Program(process.registry_id()) }
}

/// The error of the registry as a program sees it.
fn registry_error(error: duffos_registry::Error) -> Error {
    match error {
        duffos_registry::Error::Key(_) => Error::BadKey,
        duffos_registry::Error::Value(_) => Error::BadValue,
        duffos_registry::Error::BranchFull => Error::BranchFull,
        duffos_registry::Error::NotAllowed => Error::NotAllowed,
    }
}

fn registry_read(process: &Process, key: u64, key_len: u64, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let key = text_in(process, key, key_len)?;
    let value = registry::read(&key).map_err(|_| Error::BadKey)?.ok_or(Error::NotFound)?;
    text_out(process, &format!("{value}"), buffer, buffer_len)
}

fn registry_write(process: &Process, key: u64, key_len: u64, value: u64, value_len: u64) -> Result<u64, Error> {
    let key = text_in(process, key, key_len)?;
    let value = String::from_utf8(bytes_in(process, value, value_len, MAX_VALUE_TEXT_BYTES)?).map_err(|_| Error::BadText)?;
    let value = Value::parse(&value).map_err(|_| Error::BadValue)?;
    let written = registry::write(&key, value, registry_who(process)).map_err(registry_error)?;
    // The value is in use; what failed is the way to the disk.
    written.stored.map_err(|error| failed(process, error))?;
    Ok(u64::from(written.change != Change::Unchanged))
}

fn registry_remove(process: &Process, key: u64, key_len: u64) -> Result<u64, Error> {
    let key = text_in(process, key, key_len)?;
    match registry::remove(&key, registry_who(process)).map_err(registry_error)? {
        None => Ok(0),
        Some(stored) => {
            stored.map_err(|error| failed(process, error))?;
            Ok(1)
        }
    }
}

fn registry_list(process: &Process, key: u64, key_len: u64, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let key = text_in(process, key, key_len)?;
    let entries = registry::list(&key).map_err(|_| Error::BadKey)?;
    let mut text = String::new();
    for entry in entries {
        text.push_str(&format!("{} = {}\n", entry.key, entry.value));
    }
    text_out(process, &text, buffer, buffer_len)
}

fn registry_watch(process: &Process, key: u64, key_len: u64, since: u64, milliseconds: u64) -> Result<u64, Error> {
    let key = text_in(process, key, key_len)?;
    match registry::wait_for_change(&key, since, milliseconds, &|| process.is_killed()).map_err(|_| Error::BadKey)? {
        Ok(count) => Ok(count),
        Err(NoChange::TimedOut) => Err(Error::TimedOut),
        Err(NoChange::Stopped) => Err(Error::Interrupted),
    }
}

/// The window of the program, if it has one.
fn window(process: &Process) -> Result<&Arc<Window>, Error> {
    process.window().ok_or(Error::NoWindow)
}

fn window_info(process: &Process, address: u64) -> Result<u64, Error> {
    let window = window(process)?;
    let (width, height) = window.size();
    let info = WindowInfo {
        id: window.id(),
        width: width as u32,
        height: height as u32,
        background: window.background(),
        layout: framebuffer::info().map_or(framebuffer::PixelLayout::BGR, |info| info.layout).pack(),
    };
    copy_out(process, address, duffos_abi::bytes_of(&info))?;
    Ok(0)
}

fn window_set_title(process: &Process, title: u64, title_len: u64) -> Result<u64, Error> {
    let window = window(process)?;
    let title = text_in(process, title, title_len)?;
    // One line, and no longer than a title bar could ever show.
    let title: String = title.chars().filter(|character| !character.is_control()).take(MAX_TITLE_CHARS).collect();
    window.set_title(&title);
    Ok(0)
}

fn window_set(process: &Process, what: u64, value: u64) -> Result<u64, Error> {
    use duffos_abi::drag::{COPY, MOVE, NOTHING, USE};
    use duffos_abi::window::{CLOSE, CLOSE_DECLINED, CLOSE_PROMPTING, CLOSE_REQUEST, CURSOR, DROP, SIZE, UNSAVED};
    let window = window(process)?;
    match (what, value) {
        (UNSAVED, 0 | 1) => window.set_unsaved(value == 1),
        (DROP, NOTHING) => window.set_drop_answer(Effect::Nothing),
        (DROP, MOVE) => window.set_drop_answer(Effect::Move),
        (DROP, COPY) => window.set_drop_answer(Effect::Copy),
        (DROP, USE) => window.set_drop_answer(Effect::Use),
        (CURSOR, 0..=255) => window.set_cursor(Cursor::from_number(value as u8)),
        (CLOSE, CLOSE_REQUEST) => window.request_close(),
        (CLOSE, CLOSE_PROMPTING) => window.close_prompting(),
        (CLOSE, CLOSE_DECLINED) => window.close_declined(),
        (SIZE, _) => {
            // No screen is as large as that; what the screen has room for
            // is the desktop's to say.
            let (width, height) = (value >> 32, value & 0xffff_ffff);
            if width == 0 || height == 0 || width > MAX_ASKED_SIDE || height > MAX_ASKED_SIDE {
                return Err(Error::BadArgument);
            }
            window.ask_size(width as usize, height as usize);
        }
        _ => return Err(Error::BadArgument),
    }
    Ok(0)
}

fn window_event(process: &Process, record: u64, milliseconds: u64) -> Result<u64, Error> {
    let window = window(process)?;
    // Asked before an event is taken: one that cannot be handed over would
    // be lost.
    check(process, record, RECORD_BYTES, true)?;
    let timeout = (milliseconds != FOREVER).then_some(milliseconds);
    match window.next_event_unless(timeout, &|| process.is_killed()) {
        Waited::Event(event) => {
            copy_out(process, record, &event.to_bytes())?;
            Ok(1)
        }
        Waited::TimedOut => Err(Error::TimedOut),
        Waited::Stopped => Err(Error::Interrupted),
    }
}

fn window_draw(process: &Process, pixels: u64, [stride, x, y, width, height]: [u64; 5]) -> Result<u64, Error> {
    /// No picture of a client area is wider or higher than this.
    const MAX_SIDE: u64 = 1 << 14;
    let window = window(process)?;
    if [stride, x, y, width, height].iter().any(|&number| number > MAX_SIDE) || x + width > stride {
        return Err(Error::BadArgument);
    }
    let rect = Rect::new(x as i32, y as i32, width as i32, height as i32);
    // The pixels are read by way of the program's page tables, row by row,
    // straight into the window: where the program may not read, the call
    // ends, and nothing but the picture in its own window has suffered.
    let taken = process.with_memory(|memory| {
        Ok(window.take_over(rect, |row, column, bytes| {
            memory.space.read(pixels + (row as u64 * stride + column as u64) * 4, bytes)
        }))
    })?;
    if taken { Ok(0) } else { Err(Error::BadAddress) }
}

fn window_draw_part(process: &Process, pixels: u64, [x, y, width, height]: [u64; 4]) -> Result<u64, Error> {
    /// No picture of a client area is wider or higher than this.
    const MAX_SIDE: u64 = 1 << 14;
    let window = window(process)?;
    if [x, y, width, height].iter().any(|&number| number > MAX_SIDE) {
        return Err(Error::BadArgument);
    }
    let rect = Rect::new(x as i32, y as i32, width as i32, height as i32);
    // Read like the picture of a whole client area, but the place of a
    // pixel in the program's picture is counted from the corner of the
    // rectangle. What of the rectangle lies outside the window is left
    // out, so `row` and `column` are never before `y` and `x`.
    let taken = process.with_memory(|memory| {
        Ok(window.take_over(rect, |row, column, bytes| {
            let place = (row as u64 - y) * width + (column as u64 - x);
            memory.space.read(pixels + place * 4, bytes)
        }))
    })?;
    if taken { Ok(0) } else { Err(Error::BadAddress) }
}

fn window_menu(process: &Process, x: u64, y: u64, items: u64, items_len: u64) -> Result<u64, Error> {
    let window = window(process)?;
    let bytes = bytes_in(process, items, items_len, menu::MAX_ENCODED_BYTES)?;
    let items = menu::decode(&bytes).ok_or(Error::BadArgument)?;
    // The point is a signed number of 32 bits in the low half of each
    // register.
    window.popup_menu(x as i32, y as i32, items);
    Ok(0)
}

fn clipboard_kind() -> u64 {
    use duffos_abi::clipboard::{EMPTY, FILES_COPIED, FILES_CUT, TEXT};
    match clipboard::content() {
        Content::Empty => EMPTY,
        Content::Text(_) => TEXT,
        Content::Files { cut: false, .. } => FILES_COPIED,
        Content::Files { cut: true, .. } => FILES_CUT,
    }
}

fn clipboard_read(process: &Process, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let bytes = match clipboard::content() {
        Content::Empty => Vec::new(),
        Content::Text(text) => text.into_bytes(),
        Content::Files { paths, .. } => {
            let mut bytes = Vec::new();
            for path in &paths {
                bytes.extend_from_slice(path.as_bytes());
                bytes.push(0);
            }
            bytes
        }
    };
    if bytes.len() as u64 <= buffer_len {
        copy_out(process, buffer, &bytes)?;
    }
    Ok(bytes.len() as u64)
}

fn clipboard_write(process: &Process, kind: u64, data: u64, data_len: u64) -> Result<u64, Error> {
    use duffos_abi::clipboard::{EMPTY, FILES_COPIED, FILES_CUT, MAX_BYTES, TEXT};
    match kind {
        EMPTY => {
            clipboard::take();
        }
        TEXT => {
            let text = String::from_utf8(bytes_in(process, data, data_len, MAX_BYTES)?).map_err(|_| Error::BadText)?;
            if !clipboard::set_text(&text) {
                return Err(Error::BadArgument);
            }
        }
        FILES_COPIED | FILES_CUT => {
            let bytes = bytes_in(process, data, data_len, MAX_BYTES)?;
            let text = core::str::from_utf8(&bytes).map_err(|_| Error::BadText)?;
            let paths: Vec<String> = text.split('\0').filter(|path| !path.is_empty()).map(String::from).collect();
            clipboard::set_files(paths, kind == FILES_CUT);
        }
        _ => return Err(Error::BadArgument),
    }
    Ok(0)
}

/// A program hands over what the user has taken hold of in its window, to
/// be carried to wherever the button is let go.
fn drag_begin(process: &Process, arguments: [u64; 6]) -> Result<u64, Error> {
    use duffos_abi::drag::{FILES, MAX_BYTES, MAX_LABEL, TEXT};
    let [kind, data, data_len, icon, label, label_len] = arguments;
    let window = window(process)?;
    if !matches!(kind, TEXT | FILES) {
        return Err(Error::BadArgument);
    }
    // Text and paths are both text, and nothing at all is not carried.
    let bytes = bytes_in(process, data, data_len, MAX_BYTES)?;
    if bytes.is_empty() {
        return Err(Error::BadArgument);
    }
    if core::str::from_utf8(&bytes).is_err() {
        return Err(Error::BadText);
    }
    // One line, as the desktop shows it beside the pointer.
    let label = String::from_utf8(bytes_in(process, label, label_len, MAX_LABEL)?).map_err(|_| Error::BadText)?;
    let label: String = label.chars().filter(|character| !character.is_control()).collect();
    // A picture of the program's own has no number here: the plain file
    // stands for it.
    let icon = u8::try_from(icon).ok().and_then(Icon::from_number).unwrap_or(Icon::File);
    let load = Load {
        kind,
        bytes,
        icon,
        label,
    };
    if carry::offer(window.id(), load) { Ok(0) } else { Err(Error::NotAllowed) }
}

/// What is carried over the window of the program, or was let go on it.
fn drag_kind(process: &Process) -> u64 {
    process
        .window()
        .and_then(|window| carry::read(window.id(), |kind, _| kind))
        .unwrap_or(duffos_abi::drag::NONE)
}

fn drag_read(process: &Process, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let window = window(process)?;
    let bytes = carry::read(window.id(), |_, bytes| bytes.to_vec()).unwrap_or_default();
    if bytes.len() as u64 <= buffer_len {
        copy_out(process, buffer, &bytes)?;
    }
    Ok(bytes.len() as u64)
}

fn system_info(process: &Process, address: u64) -> Result<u64, Error> {
    let mut info = SystemInfo::empty();
    let (free, tracked) = phys::frame_counts();
    info.memory_bytes = tracked as u64 * PAGE_SIZE;
    info.memory_free_bytes = free as u64 * PAGE_SIZE;
    if let Some(screen) = framebuffer::info() {
        info.screen_width = screen.width as u32;
        info.screen_height = screen.height as u32;
    }
    if let Some(native) = display::get().and_then(|display| display.native) {
        info.native_width = native.width;
        info.native_height = native.height;
    }
    info.version_len = SystemInfo::put_text(&mut info.version, crate::VERSION);
    info.processor_len = SystemInfo::put_text(&mut info.processor, cpuinfo::detect().brand.as_str());
    copy_out(process, address, duffos_abi::bytes_of(&info))?;
    Ok(0)
}

/// The sizes the screen can be given at the next start.
fn screen_sizes(process: &Process, buffer: u64, entries: u64) -> Result<u64, Error> {
    let offered = display::get().map_or(&[][..], |display| display.sizes.as_slice());
    let fit = offered.len().min(usize::try_from(entries).unwrap_or(usize::MAX));
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(fit * 8).map_err(|_| Error::NoMemory)?;
    for size in &offered[..fit] {
        bytes.extend_from_slice(&size.width.to_le_bytes());
        bytes.extend_from_slice(&size.height.to_le_bytes());
    }
    if !bytes.is_empty() {
        copy_out(process, buffer, &bytes)?;
    }
    Ok(offered.len() as u64)
}

/// The size the screen would have after the next start if `width` by
/// `height` were set, by the rule the boot follows.
fn screen_choice(width: u64, height: u64) -> u64 {
    let Some(found) = display::get() else {
        return 0;
    };
    let packed = |size: Size| (size.width as u64) << 32 | size.height as u64;
    // A test build for the smallest screen takes that one, whatever is set.
    if cfg!(feature = "small-screen") {
        return packed(found.current);
    }
    let chosen = match (u32::try_from(width), u32::try_from(height)) {
        (Ok(width), Ok(height)) if width != 0 && height != 0 => Some(Size::new(width, height)),
        _ => None,
    };
    sizes::choose(found.sizes.as_slice(), chosen, found.native, sizes::DEFAULT_LIMIT).map_or(0, |choice| packed(choice.size))
}

/// The log of the kernel as one text, a message on each line.
fn log_read(process: &Process, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    if !process.is_system() {
        return Err(Error::NotAllowed);
    }
    // Room for the whole log is reserved first: while the log is being
    // read it is locked, and that is no time to ask for memory.
    let mut text = String::new();
    text.try_reserve_exact(klog::RING_BYTES + klog::line_count() + 96)
        .map_err(|_| Error::NoMemory)?;
    let dropped = klog::dropped_lines();
    if dropped > 0 {
        text.push_str(&format!("[ INFO ] The log is full: its {dropped} oldest lines are gone\n"));
    }
    let room = text.capacity();
    klog::for_each_line(0, |line| {
        // Lines that were written since the room was measured are left
        // for the next time.
        if text.len() + line.len() < room {
            text.push_str(line);
            text.push('\n');
        }
    });
    text_out(process, &text, buffer, buffer_len)
}

/// A line for the log of the kernel, from a program of the system.
fn log_write(process: &Process, level: u64, text: u64, text_len: u64) -> Result<u64, Error> {
    if !process.is_system() {
        return Err(Error::NotAllowed);
    }
    let level = match level {
        duffos_abi::log::INFO => klog::Level::Info,
        duffos_abi::log::OK => klog::Level::Ok,
        duffos_abi::log::WARN => klog::Level::Warn,
        _ => return Err(Error::BadArgument),
    };
    let text = text_in(process, text, text_len)?;
    klog::log(level, format_args!("{text}"));
    Ok(0)
}

fn power_request(process: &Process, action: u64) -> Result<u64, Error> {
    if !process.is_system() {
        return Err(Error::NotAllowed);
    }
    let action = match action {
        duffos_abi::power::RESTART => Action::Reboot,
        duffos_abi::power::POWER_OFF => Action::PowerOff,
        _ => return Err(Error::BadArgument),
    };
    power::request(action);
    Ok(0)
}

/// Test builds only: a line for the serial port, where the automated tests
/// read what a program shows.
#[cfg(feature = "test-mirror")]
fn test_line(process: &Process, line: u64, line_len: u64) -> Result<u64, Error> {
    let line = text_in(process, line, line_len)?;
    let line: String = line.chars().filter(|character| !character.is_control()).collect();
    crate::drivers::serial::write_line(&line);
    Ok(0)
}
