//! The system as a whole: what it is, what runs in it, its log, and how it is
//! restarted, turned off and tested.

use crate::Plain;

/// What the system is, as [`crate::call::SYSTEM_INFO`] writes it.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct SystemInfo {
    /// The memory the system keeps track of, and what of it is free, in
    /// bytes.
    pub memory_bytes: u64,
    pub memory_free_bytes: u64,
    /// Width and height of the screen as it is now, in pixels.
    pub screen_width: u32,
    pub screen_height: u32,
    /// The size the display says is its own; zero if it says none.
    pub native_width: u32,
    pub native_height: u32,
    /// Lengths of the two texts that follow, in bytes.
    pub version_len: u32,
    pub processor_len: u32,
    /// The version of the system, such as `0.4.0`.
    pub version: [u8; 32],
    /// What the processor calls itself.
    pub processor: [u8; 64],
}

// SAFETY: integers and arrays of them, one behind the other; the test
// `plain_structures_have_no_gaps` adds them up.
unsafe impl Plain for SystemInfo {}

impl SystemInfo {
    /// A record with nothing in it, for the kernel to fill.
    pub const fn empty() -> Self {
        Self {
            memory_bytes: 0,
            memory_free_bytes: 0,
            screen_width: 0,
            screen_height: 0,
            native_width: 0,
            native_height: 0,
            version_len: 0,
            processor_len: 0,
            version: [0; 32],
            processor: [0; 64],
        }
    }

    /// The version of the system as text.
    pub fn version(&self) -> &str {
        let len = (self.version_len as usize).min(self.version.len());
        core::str::from_utf8(&self.version[..len]).unwrap_or("")
    }

    /// The name of the processor as text.
    pub fn processor(&self) -> &str {
        let len = (self.processor_len as usize).min(self.processor.len());
        core::str::from_utf8(&self.processor[..len]).unwrap_or("")
    }

    /// Puts a text into one of the two fields for texts, cut where the
    /// field ends (between two characters), and returns its length there.
    pub fn put_text(field: &mut [u8], text: &str) -> u32 {
        let mut len = text.len().min(field.len());
        while !text.is_char_boundary(len) {
            len -= 1;
        }
        field[..len].copy_from_slice(&text.as_bytes()[..len]);
        len as u32
    }
}

/// How much the system has to do and what it does it with, as
/// [`crate::call::SYSTEM_STATE`] writes it. More follows behind these fields
/// one day: a program is given as much of it as it has room for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct SystemState {
    /// How many processors the computer has.
    pub processors: u32,
    /// How many of them the system uses: fewer if the user wants it so, or if
    /// one of them cannot be used.
    pub processors_in_use: u32,
    /// The memory the system manages, in bytes.
    pub memory_bytes: u64,
    /// How much of it nobody uses.
    pub memory_free: u64,
    /// How much programs leave free whatever they ask for: it is kept back for the
    /// kernel. If that has less than half of it left, a program is ended.
    pub kept_back: u64,
    /// How much the kernel has taken for its own data, in small pieces and in large ones.
    pub kernel_heap: u64,
    /// How many programs were ended since the start because the memory ran out.
    pub programs_ended_for_memory: u32,
    /// 1 if memory of programs is not moved to the disk because the registry said so at the start; 0
    /// otherwise.
    pub swap_off: u32,
    /// How much memory of programs there is room for on the disk; zero if it is not moved there.
    pub swap_bytes: u64,
    /// How much of that is not in use.
    pub swap_free: u64,
    /// How much was moved to the disk since the start, and how much has come back.
    pub swapped_out: u64,
    pub swapped_in: u64,
    /// How many touchpads are in use as touchpads. One that plays a mouse is none.
    pub touchpads: u32,
    /// How many threads all programs have together, and how many they can have: beyond that no
    /// program gets another one, nor is another program started.
    pub threads: u32,
    pub most_threads: u32,
    /// Zero, until it says something.
    pub reserved_behind: u32,
}

// SAFETY: as above.
unsafe impl Plain for SystemState {}

/// What stands at the beginning of what [`crate::call::TASK_LIST`] writes.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct TaskList {
    /// The moment of the look, on the clock that the processor time of the
    /// tasks is counted with. Two looks some time apart tell how the
    /// processor was shared out in between.
    pub now: u64,
    /// How many tasks the system can have at the same time.
    pub max_tasks: u32,
    /// How many records follow.
    pub count: u32,
}

// SAFETY: as above.
unsafe impl Plain for TaskList {}

/// A program or a task of the kernel, as [`crate::call::TASK_LIST`] tells of
/// it.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct TaskRecord {
    /// How long it has had the processor since it began, on the clock of
    /// [`TaskList::now`]. Several processors together count as one: a task
    /// that keeps one of four busy has it for a quarter of the time.
    pub cpu_time: u64,
    /// The memory of a program, in bytes: what it was loaded into and what
    /// it has asked for since. Several runs of one program have its code together,
    /// which is counted for one of them only. Zero for a task of the kernel.
    pub memory_bytes: u64,
    /// Its place in the scheduler's list. Another task can have the place
    /// once this one is over.
    pub slot: u32,
    /// The number of a program; zero for a task of the kernel.
    pub program: u32,
    /// The number of the program's window; zero if it has none.
    pub window: u32,
    /// How long the program has left what happened to its window waiting,
    /// in milliseconds.
    pub unanswered_ms: u32,
    /// What it is and what it is doing: the flags of [`task`].
    pub flags: u32,
    /// The picture that stands for it, by its number; 255 for a picture
    /// of the program's own, which [`crate::call::PROGRAM_ICON`] describes.
    pub icon: u32,
    /// Length of the name that follows, in bytes.
    pub name_len: u32,
    /// What the user sees it called: the title of its window, the name of
    /// the program, or the name of the task.
    pub name: [u8; TaskRecord::NAME_BYTES],
}

// SAFETY: as above.
unsafe impl Plain for TaskRecord {}

impl TaskRecord {
    /// The longest name a record holds, in bytes; a longer one is cut.
    pub const NAME_BYTES: usize = 92;

    /// A record with nothing in it, for the kernel to fill.
    pub const fn empty() -> Self {
        Self {
            cpu_time: 0,
            memory_bytes: 0,
            slot: 0,
            program: 0,
            window: 0,
            unanswered_ms: 0,
            flags: 0,
            icon: 0,
            name_len: 0,
            name: [0; Self::NAME_BYTES],
        }
    }

    /// The name as text.
    pub fn name(&self) -> &str {
        let len = (self.name_len as usize).min(self.name.len());
        core::str::from_utf8(&self.name[..len]).unwrap_or("")
    }

    /// Puts a name into the record, cut where the field ends.
    pub fn set_name(&mut self, name: &str) {
        self.name_len = SystemInfo::put_text(&mut self.name, name);
    }
}

/// What a [`TaskRecord`] says in its flags. A task that is neither
/// [`task::RUNNING`] nor [`task::ENDED`] waits for something to happen.
pub mod task {
    /// On the processor, or waiting for its turn on it.
    pub const RUNNING: u32 = 1 << 0;
    /// Over, and not cleaned up after yet.
    pub const ENDED: u32 = 1 << 1;
    /// The task that runs when no other can.
    pub const IDLE: u32 = 1 << 2;
    /// A program that was told to end and has not ended yet.
    pub const ENDING: u32 = 1 << 3;
    /// A program that holds work that is not saved.
    pub const UNSAVED: u32 = 1 << 4;
    /// A program that has only what the others leave ([`super::level::BACKGROUND`]).
    pub const LOW_PRIORITY: u32 = 1 << 5;
    /// It has said so of itself, and keeps it whatever level the user gives it.
    pub const LOWERED_ITSELF: u32 = 1 << 6;
}

/// How urgent a program or a thread is, for [`crate::call::PROGRAM_LEVEL`] and
/// [`crate::call::THREAD_LEVEL`]. Whoever is of a higher level goes first. The program
/// whose window the user works in is one above its own as long as that is so.
pub mod level {
    /// Nobody waits for it: it has what the others leave.
    pub const BACKGROUND: u64 = 0;
    /// What a program is unless somebody says otherwise.
    pub const NORMAL: u64 = 1;
    /// The program that the user works with. From here on for the programs of the
    /// system only.
    pub const FRONT: u64 = 2;
    /// The desktop and the drivers.
    pub const SYSTEM: u64 = 3;
    /// Sound.
    pub const URGENT: u64 = 4;
}

/// What a line of [`crate::call::LOG_WRITE`] is.
pub mod log {
    /// Something worth knowing.
    pub const INFO: u64 = 0;
    /// Something was done.
    pub const OK: u64 = 1;
    /// Something needs attention.
    pub const WARN: u64 = 2;
}

/// What [`crate::call::POWER_REQUEST`] can ask for.
pub mod power {
    pub const RESTART: u64 = 1;
    pub const POWER_OFF: u64 = 2;
    /// The computer sleeps until the user wakes it; the programs stay as they
    /// are.
    pub const SLEEP: u64 = 3;
}

/// Random numbers.
pub mod random {
    /// The most bytes one [`crate::call::RANDOM`] gives.
    pub const MAX_BYTES: usize = 4096;
}

/// What [`crate::call::TEST_KERNEL`] can do.
pub mod test {
    /// `(which)`: a panic in the kernel's own code: a plain one, one over a
    /// mistake with its locks, or one that finds the log, the disk or the scheduler
    /// at work.
    pub const PANIC: u64 = 1;
    /// For [`PANIC`]: for no reason but the request.
    pub const PANIC_PLAIN: u64 = 0;
    /// For [`PANIC`]: a processor takes a spin lock that it holds.
    pub const PANIC_SPIN_LOCK_TWICE: u64 = 1;
    /// For [`PANIC`]: a task takes a mutex that it holds.
    pub const PANIC_MUTEX_TWICE: u64 = 2;
    /// For [`PANIC`]: two locks are taken in one order and then in the other,
    /// which only a build notices that watches the order.
    pub const PANIC_LOCK_ORDER: u64 = 3;
    /// For [`PANIC`]: a line of the log is half on the serial port, and another
    /// one waits behind it.
    pub const PANIC_IN_A_LINE: u64 = 4;
    /// For [`PANIC`]: the task is in the middle of a request to the disk of the
    /// system, and has it to itself.
    pub const PANIC_IN_A_REQUEST: u64 = 5;
    /// For [`PANIC`]: another task is in the middle of writing a file.
    pub const PANIC_WHILE_WRITING: u64 = 6;
    /// For [`PANIC`]: a processor has the scheduler to itself, another one than the
    /// one that panics if there are several.
    pub const PANIC_IN_THE_SCHEDULER: u64 = 7;
    /// `()`: the kernel writes to memory that is not there.
    pub const FAULT: u64 = 2;
    /// `()`: the kernel uses up its stack.
    pub const STACK: u64 = 3;
    /// `(megabytes)`: the kernel takes this many megabytes of its memory
    /// and never gives them back. Answers how many megabytes it has taken
    /// that way. More than there is ends in a panic of the kernel.
    pub const TAKE_MEMORY: u64 = 4;
    /// `(count)`: the next shutdown passes over the first `count` ways of
    /// turning the machine off or restarting it.
    pub const SKIP_POWER_METHODS: u64 = 5;
    /// `()`: takes power management away from the kernel again. Answers 1
    /// if that could be done, 0 if not.
    pub const LEAVE_ACPI: u64 = 6;
    /// `(text path)`: writes the program the kernel tests user space with
    /// when it starts to a file. Answers the length of the file.
    pub const WRITE_TEST_PROGRAM: u64 = 7;
    /// `(*mut [u64; 2])`: how many page frames are free, and how many bytes
    /// of the kernel's own heap are in use.
    pub const MEMORY: u64 = 8;
    /// `(seconds, restarts)`: every processor is kept busy for so long with what
    /// they can get into each other's way with: tasks that start and end, memory,
    /// locks. So many times in between, all but the first one are halted and
    /// started again. Answers how often it was all done.
    pub const STRESS: u64 = 9;
    /// `(number, times)`: the kernel does what it does when the firmware reports the
    /// event with this number, so many times, one after the other. `NotFound` if it
    /// does not listen to that event, or not any more.
    pub const ACPI_EVENT: u64 = 10;
    /// `(text name)`: writes to the log what the device with this name in the
    /// tables of the firmware uses: its addresses and interrupts.
    pub const ACPI_RESOURCES: u64 = 11;
    /// `(which)`: which way back the next deep sleep names to the firmware:
    /// the usual one, or the one that begins with 32 bits.
    pub const WAKE_VECTOR: u64 = 12;
    /// `(which)`: asks the user one of the questions of the panel in which the system
    /// asks for passwords and rights, counted from 0. The answer is 1 for a yes and for a
    /// password that is right, and 0 for a no.
    pub const GUARD_QUESTIONS: u64 = 13;
    /// `()`: the kernel leaves other numbers in the vector registers, the way
    /// firmware does that it calls, before it comes back.
    pub const LEND_REGISTERS: u64 = 14;
    /// `()`: tells the tests how long it has taken, since the last time, from what the
    /// user did until the screen showed what came of it.
    pub const WAYS_TO_THE_SCREEN: u64 = 15;
    /// `(which)`: spoils what the kernel has noted about the place on the disk
    /// where the report of a panic goes.
    pub const REPORT_PLACE: u64 = 16;
    /// For [`REPORT_PLACE`]: something has written over the note.
    pub const REPORT_PLACE_DAMAGED: u64 = 0;
    /// For [`REPORT_PLACE`]: the note is in order, and names the beginning of the
    /// disk.
    pub const REPORT_PLACE_WRONG: u64 = 1;
    /// `(which)`: a mistake in the firmware or about it. Answers
    /// [`crate::Error::NotOffered`] if it has none of its services left.
    pub const FIRMWARE: u64 = 17;
    /// For [`FIRMWARE`]: it crashes when the next variable is written.
    pub const FIRMWARE_CRASHES: u64 = 0;
    /// For [`FIRMWARE`]: it stands still then.
    pub const FIRMWARE_HANGS: u64 = 1;
    /// For [`FIRMWARE`]: something writes to its code while one of its services runs.
    pub const FIRMWARE_WRITTEN_TO: u64 = 2;
    /// For [`FIRMWARE`]: its code runs while the kernel has its own page tables.
    pub const FIRMWARE_OUTSIDE: u64 = 3;
    /// `(which, ...)`: what there is to see of the way into the kernel and out of it.
    pub const GATE: u64 = 18;
    /// For [`GATE`], `(*mut [u64; GATE_PLACE_COUNT])`: the addresses of parts of the kernel,
    /// zero for one that there is not. First [`GATE_HIDDEN`] of them that a program never needs:
    /// something in the heap, the stack on which this call runs, code, data, the page tables,
    /// an emergency stack, and the table of interrupts that the kernel has if programs run with
    /// its page tables. Then those on the way in, which the processor has to find: the
    /// code there, the table of interrupts that goes with it, the table of the segments, the task
    /// state segments, and the entry page of the processor.
    pub const GATE_PLACES: u64 = 0;
    /// How many those are.
    pub const GATE_PLACE_COUNT: usize = 12;
    /// How many of them, from the first on, are not on the way in.
    pub const GATE_HIDDEN: usize = 7;
    /// For [`GATE`], `(program)`: the error code of the page fault that has ended the program with
    /// this number. Answers [`crate::Error::NotFound`] if none has, or if another program was
    /// ended by one since. Bit 0 says that the page was there.
    pub const GATE_FAULT: u64 = 1;
    /// For [`GATE`], `(milliseconds)`: sends the other processors NMIs that come back, for so
    /// long, and says in the log where they came. Answers how many there were.
    pub const GATE_NMI: u64 = 2;
    /// For [`GATE`]: the careful way out leads where the processor refuses to go. Answers
    /// [`crate::Error::NotOffered`] if the kernel does not take that way.
    pub const GATE_REFUSED: u64 = 3;
    /// `(per mille, first)`: from the request for memory after the next `first` on, so many of
    /// a thousand that the kernel makes find none, as if there were none; with 0 all are met again.
    /// Answers how many that were since the last time: the small ones, and in the upper half those of
    /// more than 8 KiB.
    pub const REFUSE_MEMORY: u64 = 19;
    /// `(changes, milliseconds)`: the computer restarts at once, as if the power had failed, when
    /// the list of the users and the folders on their way to a user have been changed so many
    /// times on the disk. With milliseconds it does not: the change stands still there for so
    /// long. No changes takes either back.
    pub const POWER_CUT: u64 = 20;
    /// `(which)`: something about how the processors save power.
    pub const PROCESSORS: u64 = 21;
    /// For [`PROCESSORS`]: from now on it is as if they could be told what matters more to
    /// them. Nothing is done about it: no emulator has a processor that can.
    pub const PROCESSORS_PRETEND: u64 = 0;
    /// For [`PROCESSORS`]: answers how often the timers of all of them have interrupted.
    pub const PROCESSORS_TIMERS: u64 = 1;
    /// For [`PROCESSORS`]: answers what the time-stamp counter says, in milliseconds.
    /// [`crate::Error::Busy`] while its speed is still being measured.
    pub const PROCESSORS_COUNTER: u64 = 2;
    /// `(milliseconds)`: the kernel takes the largest piece of memory that anybody could have of it at this
    /// moment, the way it takes one for the file of a program, and gives it back after so long. Answers
    /// how many pages that were.
    pub const TAKE_THE_MOST: u64 = 22;
    /// `(pages, milliseconds)`: the kernel takes so much of its memory at once that so many pages are missing
    /// from what it has to have left, or a program goes, and gives it back after so long.
    /// Answers how many pages it has taken.
    pub const TAKE_TOO_MUCH: u64 = 23;
}
