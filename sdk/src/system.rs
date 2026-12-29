//! The system as a whole: what it is, the log of its kernel, restarting it
//! and turning it off.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_abi::{Error, ScreenRecord, SystemInfo, SystemState, TaskList, TaskRecord, call, log as level, power, screen, task};
pub use duffos_kcore::display::Size;
use duffos_kcore::sched::Level;

use crate::sys;

/// What the system is and how much memory it has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    /// The version of the system, such as `0.4.0`.
    pub version: String,
    /// What the processor calls itself.
    pub processor: String,
    /// The memory the system keeps track of, and what of it is free, in
    /// bytes.
    pub memory_bytes: u64,
    pub memory_free_bytes: u64,
    /// The size of the screen as it is now, in pixels, if there is one.
    pub screen: Option<Size>,
    /// The size the display says is its own, if it says one.
    pub native_screen: Option<Size>,
}

/// Asks the system about itself.
pub fn info() -> Info {
    let mut record = SystemInfo::empty();
    // SAFETY: the kernel writes one `SystemInfo` to the address, which is
    // that of a `SystemInfo` of this function.
    let _ = unsafe { sys::ask(call::SYSTEM_INFO, [(&raw mut record) as u64, 0, 0, 0, 0, 0]) };
    Info {
        version: String::from(record.version()),
        processor: String::from(record.processor()),
        memory_bytes: record.memory_bytes,
        memory_free_bytes: record.memory_free_bytes,
        screen: pixels(record.screen_width, record.screen_height),
        native_screen: pixels(record.native_width, record.native_height),
    }
}

/// A size, where 0 by 0 stands for none.
fn pixels(width: u32, height: u32) -> Option<Size> {
    (width != 0 && height != 0).then_some(Size::new(width, height))
}

/// The sizes the screen can be given, the smallest first. If [`screen_is_live`] says so, that is
/// done at once with [`set_screen_size`]. Otherwise only the firmware can change the
/// size, so one is chosen by storing it in the registry
/// (`duffos_registry::system::SCREEN_SIZE`) and restarting.
pub fn screen_sizes() -> Vec<Size> {
    let mut sizes = alloc::vec![[0u32; 2]; 48];
    loop {
        // SAFETY: the kernel writes at most as many pairs of numbers as it
        // is told there is room for, to the list of this function.
        let offered = unsafe { sys::ask(call::SCREEN_SIZES, [sizes.as_mut_ptr() as u64, sizes.len() as u64, 0, 0, 0, 0]) };
        let offered = offered.unwrap_or(0) as usize;
        if offered <= sizes.len() {
            sizes.truncate(offered);
            return sizes.into_iter().map(|[width, height]| Size::new(width, height)).collect();
        }
        sizes.resize(offered, [0; 2]);
    }
}

/// The size the screen would have after the next start if `chosen` were
/// the size that is set; `None` stands for leaving the choice to the
/// system. This is the rule the boot follows: a size that the firmware
/// does not offer is answered with the one that would be used instead.
/// `None` if there is no screen.
pub fn screen_after_restart(chosen: Option<Size>) -> Option<Size> {
    let (width, height) = chosen.map_or((0, 0), |size| (size.width as u64, size.height as u64));
    let packed = sys::ask_plain(call::SCREEN_CHOICE, [width, height, 0, 0, 0, 0]).unwrap_or(0);
    pixels((packed >> 32) as u32, packed as u32)
}

/// Whether the size of the screen can be changed while the system runs. It can if the system has a
/// driver for the display adapter.
pub fn screen_is_live() -> bool {
    let mut record = ScreenRecord::default();
    // SAFETY: the kernel writes at most as many bytes as it is told there is
    // room for, to a record of this function.
    let written =
        unsafe { sys::ask(call::SCREENS, [(&raw mut record) as u64, size_of::<ScreenRecord>() as u64, 0, 0, 0, 0]) };
    written.is_ok() && record.flags & screen::LIVE != 0
}

/// Gives the screen another size at once; `None` for the one that the system chooses. The user
/// is asked whether it stays, and until he has answered or the time for that is over the calling
/// thread waits. If the size stays, the answer is `true`, and it is in the registry for the next start as
/// well. Otherwise the screen has the size it had before.
pub fn set_screen_size(size: Option<Size>) -> Result<bool, Error> {
    let (width, height) = size.map_or((0, 0), |size| (size.width as u64, size.height as u64));
    sys::ask_plain(call::SCREEN_SET, [0, width, height, 0, 0, 0]).map(|stays| stays != 0)
}

/// What the system does its work with. What it does not know how to say, because it is older than
/// this program, is zero.
fn state() -> Result<SystemState, Error> {
    let mut state = SystemState::default();
    // SAFETY: the kernel writes at most as many bytes as it is told there is
    // room for, to a record of this function.
    unsafe { sys::ask(call::SYSTEM_STATE, [(&raw mut state) as u64, size_of::<SystemState>() as u64, 0, 0, 0, 0]) }?;
    Ok(state)
}

/// How many processors the computer has, and how many of them the system uses.
/// How many it may use is stored in the registry
/// (`duffos_registry::system::PROCESSORS`) and counts from the next start on.
pub fn processors() -> (usize, usize) {
    match state() {
        Ok(state) => (state.processors as usize, state.processors_in_use as usize),
        // The call is new: a system without it runs on the one there is.
        Err(_) => (1, 1),
    }
}

/// How many touchpads the computer has that DuffOS knows what to do with. Zero on a system that is
/// too old to know any.
pub fn touchpads() -> usize {
    state().map_or(0, |state| state.touchpads as usize)
}

/// How many threads all programs have together, and how many they can have. Beyond that no
/// program gets another one, nor is another program started. Both are zero on a system that is too
/// old to say it.
pub fn threads() -> (u32, u32) {
    let state = state().unwrap_or_default();
    (state.threads, state.most_threads)
}

/// How the memory of the computer is used, in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoryUse {
    /// What the system manages.
    pub total: u64,
    /// What nobody uses.
    pub free: u64,
    /// What is kept back for the system. Programs leave it free, and if less than half of it is
    /// left, the system ends one of them.
    pub kept_back: u64,
    /// What the system has taken for its own data, windows and files for instance.
    pub system: u64,
    /// How many programs were ended since the start because memory ran out.
    pub programs_ended: u32,
    /// How much memory of programs there is room for on the disk; zero if it is not moved there.
    pub swap: u64,
    /// How much of that is not in use.
    pub swap_free: u64,
    /// Whether it is not moved there because the registry said so at the start.
    pub is_swap_off: bool,
}

/// How the memory of the computer is used. Everything is zero on a system that is too old to say it.
pub fn memory() -> MemoryUse {
    let state = state().unwrap_or_default();
    MemoryUse {
        total: state.memory_bytes,
        free: state.memory_free,
        kept_back: state.kept_back,
        system: state.kernel_heap,
        programs_ended: state.programs_ended_for_memory,
        swap: state.swap_bytes,
        swap_free: state.swap_free,
        is_swap_off: state.swap_off != 0,
    }
}

/// The version of the system.
pub fn version() -> String {
    info().version
}

/// The log of the kernel, one message on each line. For programs of the
/// system; any other is answered [`Error::NotAllowed`].
pub fn log() -> Result<String, Error> {
    let mut buffer = alloc::vec![0u8; 64 * 1024];
    loop {
        let (buffer_at, buffer_len) = sys::span_mut(&mut buffer);
        // SAFETY: the kernel writes at most `buffer_len` bytes to the
        // buffer, which is this function's.
        let needed = unsafe { sys::ask(call::LOG_READ, [buffer_at, buffer_len, 0, 0, 0, 0]) }? as usize;
        if needed <= buffer.len() {
            buffer.truncate(needed);
            return String::from_utf8(buffer).map_err(|_| Error::BadText);
        }
        // The log grows while it is read: room for what it has now, and
        // for a little more.
        buffer.resize(needed + 4096, 0);
    }
}

/// What a line that a program adds to the log of the kernel is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    /// Something worth knowing.
    Info,
    /// Something was done.
    Ok,
    /// Something needs attention.
    Warn,
}

/// Adds a line to the log of the kernel. For programs of the system; any
/// other is answered [`Error::NotAllowed`].
pub fn write_log(what: LogLevel, text: &str) -> Result<(), Error> {
    let what = match what {
        LogLevel::Info => level::INFO,
        LogLevel::Ok => level::OK,
        LogLevel::Warn => level::WARN,
    };
    let (address, length) = sys::span(text.as_bytes());
    // SAFETY: the kernel only reads the text.
    unsafe { sys::ask(call::LOG_WRITE, [what, address, length, 0, 0, 0]) }.map(|_| ())
}

/// Asks for the system to be restarted. The programs are told to end, and
/// those that hold unsaved work ask the user first, who can call it all
/// off. For programs of the system.
pub fn restart() -> Result<(), Error> {
    sys::ask_plain(call::POWER_REQUEST, [power::RESTART, 0, 0, 0, 0, 0]).map(|_| ())
}

/// Asks for the system to be turned off, like [`restart`].
pub fn power_off() -> Result<(), Error> {
    sys::ask_plain(call::POWER_REQUEST, [power::POWER_OFF, 0, 0, 0, 0, 0]).map(|_| ())
}

/// Whether the system is being restarted or turned off. That stops being
/// so if the user calls it off.
pub fn is_shutting_down() -> bool {
    sys::ask_plain(call::POWER_STATE, [0; 6]).is_ok_and(|state| state != 0)
}

/// What a task is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    /// On the processor, or waiting for its turn on it.
    Running,
    /// Waiting for something to happen.
    Waiting,
    /// Over, and not cleaned up after yet.
    Ended,
}

/// A program or a task of the kernel, as [`tasks`] tells of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    /// Its place in the scheduler's list. Another task can have the place
    /// once this one is over.
    pub slot: u32,
    /// The number of a program; a task of the kernel has none.
    pub program: Option<u32>,
    /// The number of the program's window, if it has one.
    pub window: Option<u32>,
    /// What the user sees it called: the title of its window, the name of
    /// the program, or the name of the task.
    pub name: String,
    /// The number of the picture that stands for it; [`OWN_PICTURE`] for a
    /// program that has drawn its own, which [`program_icon`] describes.
    pub icon: u8,
    pub activity: Activity,
    /// The task that runs when no other can.
    pub idle: bool,
    /// A program that was told to end and has not ended yet.
    pub ending: bool,
    /// A program that holds work that is not saved.
    pub unsaved: bool,
    /// A program that has only what the others leave ([`Level::Background`]).
    pub low_priority: bool,
    /// It has said so of itself. Then [`set_program_level`] does not give it another one.
    pub lowered_itself: bool,
    /// How long the program has left what happened to its window waiting,
    /// in milliseconds.
    pub unanswered_ms: u32,
    /// How long it has had the processor since it began, on the clock of
    /// [`Tasks::now`].
    pub cpu_time: u64,
    /// The memory of a program, in bytes.
    pub memory_bytes: u64,
}

/// Everything that runs, at one moment.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tasks {
    /// The moment of the look, on the clock that the processor time of the
    /// tasks is counted with. Two looks some time apart tell how the
    /// processor was shared out in between.
    pub now: u64,
    /// How many tasks the system can have at the same time.
    pub max_tasks: u32,
    /// The programs with a window in the order they were started in, then
    /// those without one, then the tasks of the kernel.
    pub tasks: Vec<Task>,
}

/// What runs: every program and every task of the kernel. For programs of
/// the system; any other is answered [`Error::NotAllowed`].
pub fn tasks() -> Result<Tasks, Error> {
    let mut buffer = alloc::vec![0u8; size_of::<TaskList>() + 32 * size_of::<TaskRecord>()];
    loop {
        let (buffer_at, buffer_len) = sys::span_mut(&mut buffer);
        // SAFETY: the kernel writes at most `buffer_len` bytes to the
        // buffer, which is this function's.
        let needed = unsafe { sys::ask(call::TASK_LIST, [buffer_at, buffer_len, 0, 0, 0, 0]) }? as usize;
        if needed <= buffer.len() {
            buffer.truncate(needed);
            break;
        }
        // Programs come and go between two calls: room for what there is
        // now, and for a few more.
        buffer.resize(needed + 4 * size_of::<TaskRecord>(), 0);
    }
    let header: TaskList = duffos_abi::from_bytes(&buffer).ok_or(Error::BadValue)?;
    let mut tasks = Vec::with_capacity(header.count as usize);
    let mut rest = &buffer[size_of::<TaskList>()..];
    while let Some(record) = duffos_abi::from_bytes::<TaskRecord>(rest) {
        let has = |flag: u32| record.flags & flag != 0;
        tasks.push(Task {
            slot: record.slot,
            program: (record.program != 0).then_some(record.program),
            window: (record.window != 0).then_some(record.window),
            name: String::from(record.name()),
            icon: record.icon as u8,
            activity: if has(task::ENDED) {
                Activity::Ended
            } else if has(task::RUNNING) {
                Activity::Running
            } else {
                Activity::Waiting
            },
            idle: has(task::IDLE),
            ending: has(task::ENDING),
            unsaved: has(task::UNSAVED),
            low_priority: has(task::LOW_PRIORITY),
            lowered_itself: has(task::LOWERED_ITSELF),
            unanswered_ms: record.unanswered_ms,
            cpu_time: record.cpu_time,
            memory_bytes: record.memory_bytes,
        });
        rest = &rest[size_of::<TaskRecord>()..];
    }
    Ok(Tasks {
        now: header.now,
        max_tasks: header.max_tasks,
        tasks,
    })
}

/// The number that stands for the picture of a program that has drawn its
/// own, in [`Task::icon`].
pub const OWN_PICTURE: u8 = 255;

/// The picture that stands for the program with this number, as the note
/// of its file names or describes it; `Icon::from_description` of the
/// `gui` reads either. [`Error::NotFound`] for a program without a window.
/// For programs of the system.
pub fn program_icon(program: u32) -> Result<String, Error> {
    let mut buffer = alloc::vec![0u8; 256];
    loop {
        let (buffer_at, buffer_len) = sys::span_mut(&mut buffer);
        // SAFETY: the kernel writes at most `buffer_len` bytes to the
        // buffer, which is this function's.
        let needed = unsafe { sys::ask(call::PROGRAM_ICON, [program as u64, buffer_at, buffer_len, 0, 0, 0]) }? as usize;
        if needed <= buffer.len() {
            buffer.truncate(needed);
            return String::from_utf8(buffer).map_err(|_| Error::BadValue);
        }
        buffer.resize(needed, 0);
    }
}

/// Ends the program with this number because the user wants it ended. A
/// program with a window that still takes what happens to that window is
/// told to end, and ended if it has not a few seconds later; every other
/// program is ended at once. Nobody is asked about work that is not saved.
/// For programs of the system.
pub fn end_program(program: u32) -> Result<(), Error> {
    sys::ask_plain(call::PROGRAM_END, [program as u64, 0, 0, 0, 0, 0]).map(|_| ())
}

/// Says how urgent the program with this number is, beside the others. Returns what
/// it was. For programs of the system; a program can say it of itself
/// ([`crate::process::set_level`]).
pub fn set_program_level(program: u32, level: Level) -> Result<Level, Error> {
    let before = sys::ask_plain(call::PROGRAM_LEVEL, [program as u64, level as u64, 0, 0, 0, 0])?;
    Level::from_number(before).ok_or(Error::BadValue)
}

/// Brings the window with this number to the front. For programs of the
/// system; every program may bring its own ([`crate::gui::window::Window::raise`]).
pub fn raise_window(window: u32) -> Result<(), Error> {
    sys::ask_plain(call::WINDOW_RAISE, [window as u64, 0, 0, 0, 0, 0]).map(|_| ())
}

/// Test builds of the system only: ways for a program of the system to
/// bring the kernel down on purpose, or to prepare it for a test. They are
/// what the command `crash` of the Command Prompt is made of. On every
/// other build each of them answers [`Error::BadCall`];
/// [`crate::env::is_crash_test`] says which kind of build this is.
pub mod test {
    use duffos_abi::{Error, call, test};

    use crate::sys;

    fn ask(what: u64, a: u64, b: u64) -> Result<u64, Error> {
        // SAFETY: the calls that take an address say so below.
        unsafe { sys::ask(call::TEST_KERNEL, [what, a, b, 0, 0, 0]) }
    }

    /// A panic in the kernel's own code. Does not come back where it works.
    pub fn panic() -> Result<(), Error> {
        ask(test::PANIC, test::PANIC_PLAIN, 0).map(|_| ())
    }

    /// The kernel takes a spin lock while it holds that very lock, and would
    /// wait for itself. Does not come back where the kernel notices.
    pub fn take_spin_lock_twice() -> Result<(), Error> {
        ask(test::PANIC, test::PANIC_SPIN_LOCK_TWICE, 0).map(|_| ())
    }

    /// The same with a mutex, which a task holds and not a processor.
    pub fn take_mutex_twice() -> Result<(), Error> {
        ask(test::PANIC, test::PANIC_MUTEX_TWICE, 0).map(|_| ())
    }

    /// The kernel takes two locks in one order, and then in the other. Nobody
    /// waits for anybody, so only a kernel that watches the order in which
    /// locks are taken stops; any other comes back.
    pub fn take_locks_in_both_orders() -> Result<(), Error> {
        ask(test::PANIC, test::PANIC_LOCK_ORDER, 0).map(|_| ())
    }

    /// A panic at a moment when a line of the kernel's log is half on the serial
    /// port and another one waits behind it. Does not come back where it works.
    pub fn panic_in_a_line() -> Result<(), Error> {
        ask(test::PANIC, test::PANIC_IN_A_LINE, 0).map(|_| ())
    }

    /// A panic in the middle of a request to the disk of the system, which nobody
    /// else can use at that moment. Does not come back where it works.
    pub fn panic_in_a_request() -> Result<(), Error> {
        ask(test::PANIC, test::PANIC_IN_A_REQUEST, 0).map(|_| ())
    }

    /// A panic while another task is in the middle of writing a file. Does not come
    /// back where it works.
    pub fn panic_while_writing() -> Result<(), Error> {
        ask(test::PANIC, test::PANIC_WHILE_WRITING, 0).map(|_| ())
    }

    /// A panic while a processor has the scheduler of the kernel to itself: another one
    /// than the one that panics, if there are several. Does not come back where it works.
    pub fn panic_in_the_scheduler() -> Result<(), Error> {
        ask(test::PANIC, test::PANIC_IN_THE_SCHEDULER, 0).map(|_| ())
    }

    /// Changes one bit of what the kernel has noted about the place on the disk
    /// where the report of a panic goes. It has to notice that when it panics.
    pub fn damage_the_report_place() -> Result<(), Error> {
        ask(test::REPORT_PLACE, test::REPORT_PLACE_DAMAGED, 0).map(|_| ())
    }

    /// Has that note name the beginning of the disk, with everything else in order.
    /// The kernel must not write there when it panics.
    pub fn misplace_the_report() -> Result<(), Error> {
        ask(test::REPORT_PLACE, test::REPORT_PLACE_WRONG, 0).map(|_| ())
    }

    /// The next variable of the firmware that is written makes it crash, or stand
    /// still for ever.
    pub fn crash_the_firmware(hangs: bool) -> Result<(), Error> {
        ask(test::FIRMWARE, if hangs { test::FIRMWARE_HANGS } else { test::FIRMWARE_CRASHES }, 0).map(|_| ())
    }

    /// Something writes to the code of the firmware while one of its services runs.
    /// Does not come back where the firmware has said what its code is.
    pub fn write_to_the_firmware() -> Result<(), Error> {
        ask(test::FIRMWARE, test::FIRMWARE_WRITTEN_TO, 0).map(|_| ())
    }

    /// The kernel runs code of the firmware as if it was its own. Does not come back
    /// where that code can only run in its own address space.
    pub fn run_the_firmware() -> Result<(), Error> {
        ask(test::FIRMWARE, test::FIRMWARE_OUTSIDE, 0).map(|_| ())
    }

    /// The kernel uses the vector registers itself, the way firmware does that
    /// it calls, and leaves other numbers in them. The caller is not to notice.
    pub fn lend_registers() -> Result<(), Error> {
        ask(test::LEND_REGISTERS, 0, 0).map(|_| ())
    }

    /// Has the desktop tell the tests how long it took, since the last time, from what the
    /// user did until the screen showed what came of it.
    pub fn tell_ways_to_the_screen() -> Result<(), Error> {
        ask(test::WAYS_TO_THE_SCREEN, 0, 0).map(|_| ())
    }

    /// Has the system ask the user the question with the number `which`, in the panel in
    /// which it asks for passwords and permissions. Returns whether the answer was yes, or the
    /// right password. The caller waits for it, but not for that of a lock: the computer is
    /// locked when this returns.
    pub fn ask_the_user(which: u64) -> Result<bool, Error> {
        ask(test::GUARD_QUESTIONS, which, 0).map(|answer| answer != 0)
    }

    /// From now on it is as if the processors could be told what matters more to them.
    pub fn pretend_speed() -> Result<(), Error> {
        ask(test::PROCESSORS, test::PROCESSORS_PRETEND, 0).map(|_| ())
    }

    /// How often the timers of all processors have interrupted since the start.
    pub fn timer_interrupts() -> Result<u64, Error> {
        ask(test::PROCESSORS, test::PROCESSORS_TIMERS, 0)
    }

    /// What the time-stamp counter says, in milliseconds: they go on as fast as those of the
    /// clock, whatever that does. [`Error::Busy`] while the speed of the counter is measured.
    pub fn counter_ms() -> Result<u64, Error> {
        ask(test::PROCESSORS, test::PROCESSORS_COUNTER, 0)
    }

    /// The computer restarts without a shutdown when so many changes have been made to the disk
    /// by whoever makes, changes or removes a user.
    pub fn cut_the_power(changes: u64) -> Result<(), Error> {
        ask(test::POWER_CUT, changes, 0).map(|_| ())
    }

    /// Whoever makes, changes or removes a user stands still for so long after so many changes to
    /// the disk: for what others do meanwhile.
    pub fn hold_users(changes: u64, milliseconds: u64) -> Result<(), Error> {
        ask(test::POWER_CUT, changes, milliseconds).map(|_| ())
    }

    /// The kernel writes to memory that is not there.
    pub fn fault() -> Result<(), Error> {
        ask(test::FAULT, 0, 0).map(|_| ())
    }

    /// The kernel uses up its stack.
    pub fn use_up_the_stack() -> Result<(), Error> {
        ask(test::STACK, 0, 0).map(|_| ())
    }

    /// The kernel takes this many megabytes of its own memory and never
    /// gives them back. Returns how many megabytes it has taken that way.
    /// If it is asked for more than there is, the kernel stops with a
    /// panic, which is what this is for.
    pub fn take_memory(megabytes: u64) -> Result<u64, Error> {
        ask(test::TAKE_MEMORY, megabytes, 0)
    }

    /// From the request for memory after the next `first` on, so many of a thousand that the kernel
    /// makes find none, although there is some. With zero, all are met again. Returns how many
    /// that were since the last time: small ones, and larger ones.
    pub fn refuse_memory(per_mille: u32, first: u64) -> Result<(u32, u32), Error> {
        let refused = ask(test::REFUSE_MEMORY, u64::from(per_mille), first)?;
        Ok((refused as u32, (refused >> 32) as u32))
    }

    /// The kernel takes the largest piece of memory that anybody could have of it at this moment, and gives it
    /// back after so long. Returns how many pages that were.
    pub fn take_the_most(milliseconds: u64) -> Result<u64, Error> {
        ask(test::TAKE_THE_MOST, milliseconds, 0)
    }

    /// The kernel takes so much of its memory at once that `pages` pages are missing before no program has to
    /// go, and gives it back after so long. Returns how many pages it has taken.
    pub fn take_too_much(pages: u64, milliseconds: u64) -> Result<u64, Error> {
        ask(test::TAKE_TOO_MUCH, pages, milliseconds)
    }

    /// The next shutdown passes over the first `count` ways of turning the
    /// machine off or restarting it.
    pub fn skip_power_methods(count: u8) -> Result<(), Error> {
        ask(test::SKIP_POWER_METHODS, count as u64, 0).map(|_| ())
    }

    /// Takes power management away from the kernel again. Returns whether
    /// that could be done.
    pub fn leave_acpi() -> Result<bool, Error> {
        ask(test::LEAVE_ACPI, 0, 0).map(|done| done != 0)
    }

    /// Writes the program the kernel tests user space with to the file at
    /// `path`. Returns the length of the file.
    pub fn write_test_program(path: &str) -> Result<u64, Error> {
        let (path_at, path_len) = sys::span(path.as_bytes());
        // The kernel only reads the path.
        ask(test::WRITE_TEST_PROGRAM, path_at, path_len)
    }

    /// Writes to the log what the devices with the name `name` in the tables of
    /// the firmware use. Returns how many there are. The words `on` and `off`
    /// before the name switch them on and off instead, and a name like `00:1f.2`
    /// is a PCI device.
    pub fn acpi_resources(name: &str) -> Result<u64, Error> {
        let (name_at, name_len) = sys::span(name.as_bytes());
        // The kernel only reads the name.
        ask(test::ACPI_RESOURCES, name_at, name_len)
    }

    /// The firmware reports the event with this number, so many times, each after the
    /// one before has been dealt with.
    pub fn acpi_event(number: u8, times: u32) -> Result<(), Error> {
        ask(test::ACPI_EVENT, number.into(), times.into()).map(|_| ())
    }

    /// Addresses of parts of the kernel, in the order that [`test::GATE_PLACES`] says.
    pub fn places() -> Result<[u64; test::GATE_PLACE_COUNT], Error> {
        let mut places = [0u64; test::GATE_PLACE_COUNT];
        // The kernel fills in all of it.
        ask(test::GATE, test::GATE_PLACES, places.as_mut_ptr() as u64).map(|_| places)
    }

    /// The error code of the page fault that has ended the program with the number `program`.
    pub fn error_code_of(program: u64) -> Result<u64, Error> {
        ask(test::GATE, test::GATE_FAULT, program)
    }

    /// Sends the other processors interrupts that cannot be masked, for so many milliseconds. They
    /// come back. The log says where they came, and the answer is how many there were.
    pub fn send_nmis(milliseconds: u16) -> Result<u64, Error> {
        ask(test::GATE, test::GATE_NMI, milliseconds as u64)
    }

    /// The kernel has the processor go on where it refuses to. Does not come back where it works.
    pub fn leave_for_nowhere() -> Result<(), Error> {
        ask(test::GATE, test::GATE_REFUSED, 0).map(|_| ())
    }

    /// Keeps every processor busy for `seconds` with tasks that start and end,
    /// memory and locks, and halts all but the first one `restarts` times in
    /// between and starts them again. Returns how often it was all done. A
    /// mistake that shows ends in a panic of the kernel.
    pub fn stress(seconds: u16, restarts: u16) -> Result<u64, Error> {
        ask(test::STRESS, seconds as u64, restarts as u64)
    }

    /// How many page frames are free, and how many bytes the kernel's own
    /// heap has.
    pub fn memory() -> Result<(u64, u64), Error> {
        let mut record = [0u64; 2];
        // The kernel writes two numbers of 64 bits to the address, which
        // is that of two such numbers of this function.
        ask(test::MEMORY, (&raw mut record) as u64, 0)?;
        Ok((record[0], record[1]))
    }
}
