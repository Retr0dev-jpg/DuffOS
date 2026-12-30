//! Fatal errors: the kernel panic screen.
//!
//! Two things end up here: Rust panics (failed assertions, explicit
//! `panic!`) and CPU exceptions the kernel cannot recover from. In both cases
//! the machine is stopped and a full-screen report is shown with the reason,
//! the location, the register state and the return addresses found on the
//! stack. The same text is sent to the serial port.
//!
//! The panic path waits for no lock and allocates nothing: the code that
//! panicked may be holding any lock, and the heap may be the thing that is
//! broken. It writes to the UART and to the framebuffer directly. The other
//! processors are stopped before that, wherever they are ([`enter`]).
//!
//! When everything is on the screen, the same is written to the disk, for the next
//! start ([`crate::crash`]). That takes a driver, and with it much more of the
//! kernel than the screen does. If it fails, by a second panic too, the report is on
//! the screen all the same, and says so.
//!
//! That is the end, but for the first start of a new version: then the computer
//! restarts after a moment, with the version before ([`crate::proof`]).

use core::arch::asm;
use core::fmt::{self, Write};
use core::panic::PanicInfo;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use duffos_gfx::screen;

use crate::arch::interrupts::{self, InterruptFrame, vector};
use crate::arch::percpu::{self, PerCpu, State};
use crate::arch::{apic, cpu, gate, gdt};
use crate::drivers::framebuffer::{self, Color, FramebufferInfo};
use crate::drivers::{hda, serial};
use crate::gui::canvas::Rect;
use crate::gui::font::{CELL_H, CELL_W, TextStyle, signs};
use crate::mm::{image, paging, stacks};
use crate::sync::{self, HardwareCell};
use crate::task;
use crate::time::{self, Deadline};
use crate::util::FixedString;
use crate::{VERSION, crash, drivers, firmware, klog, power, proof};

/// The number of the processor that is handling a panic, plus one; zero while
/// none is. There is one panic screen: a second panic, on whichever processor,
/// shows nothing.
static PANICKING: AtomicU32 = AtomicU32::new(0);

/// The report of that panic. It is not on the stack: the next one may be the
/// beginning of the stack of whoever panics once more.
static REPORT: HardwareCell<Report> = HardwareCell::new(Report {
    line: FixedString::new(),
    shown: FixedString::new(),
    screen: None,
});
/// It is complete but for its last lines, and is being saved.
static SAVING: AtomicBool = AtomicBool::new(false);
/// The computer is about to restart by itself.
static LEAVING: AtomicBool = AtomicBool::new(false);

/// How long the other processors are waited for to stop. They stop within
/// microseconds, unless one is broken.
const STOP_TIMEOUT_MS: u64 = 100;
/// How long they are waited for once more before the report is saved, which cannot be
/// done as long as one runs. One may have been away for longer than that: code of the
/// firmware that the interrupt cannot get at holds it, or the computer is a virtual one
/// and its processors do not all have their turn at the same time.
const LATE_TIMEOUT_MS: u64 = 2_000;

/// How long the report is shown before the computer goes back to the version before.
const GOING_BACK_SECONDS: u64 = 10;

const BACKGROUND: Color = Color::hex(0x101018);
const TEXT: Color = Color::hex(0xE0E0E0);
const TITLE_BACKGROUND: Color = Color::hex(0xB02020);
const TITLE_TEXT: Color = Color::hex(0xFFFFFF);
const MARGIN: usize = 16;
/// Maximum number of return addresses printed in the call trace.
const MAX_TRACE_DEPTH: usize = 16;
/// Number of stack slots examined when looking for return addresses.
const STACK_SCAN_WORDS: usize = 2048;
/// Rows that are kept free for what comes after the report: a blank one, what has
/// become of it on the disk, and what to do now.
const LAST_ROWS: usize = 5;

/// Register values shown on the panic screen.
#[derive(Clone, Copy, Default)]
#[repr(C)]
struct CpuState {
    rax: u64,
    rbx: u64,
    rcx: u64,
    rdx: u64,
    rsi: u64,
    rdi: u64,
    rbp: u64,
    rsp: u64,
    r8: u64,
    r9: u64,
    r10: u64,
    r11: u64,
    r12: u64,
    r13: u64,
    r14: u64,
    r15: u64,
    rip: u64,
    rflags: u64,
    cs: u64,
    ss: u64,
}

impl CpuState {
    fn from_frame(frame: &InterruptFrame) -> Self {
        Self {
            rax: frame.rax,
            rbx: frame.rbx,
            rcx: frame.rcx,
            rdx: frame.rdx,
            rsi: frame.rsi,
            rdi: frame.rdi,
            rbp: frame.rbp,
            rsp: frame.rsp,
            r8: frame.r8,
            r9: frame.r9,
            r10: frame.r10,
            r11: frame.r11,
            r12: frame.r12,
            r13: frame.r13,
            r14: frame.r14,
            r15: frame.r15,
            rip: frame.rip,
            rflags: frame.rflags,
            cs: frame.cs,
            ss: frame.ss,
        }
    }

    /// Captures the registers as they are inside the panic handler. One
    /// register (reported as such on screen) is used as scratch.
    #[inline(always)]
    fn capture() -> Self {
        let mut state = Self::default();
        let slots = (&raw mut state).cast::<u64>();
        // SAFETY: `slots` points to 20 writable u64 values; the code only
        // stores registers into them and balances its one push with a pop.
        unsafe {
            asm!(
                "mov [{s}], rax",
                "mov [{s} + 8], rbx",
                "mov [{s} + 16], rcx",
                "mov [{s} + 24], rdx",
                "mov [{s} + 32], rsi",
                "mov [{s} + 40], rdi",
                "mov [{s} + 48], rbp",
                "mov [{s} + 56], rsp",
                "mov [{s} + 64], r8",
                "mov [{s} + 72], r9",
                "mov [{s} + 80], r10",
                "mov [{s} + 88], r11",
                "mov [{s} + 96], r12",
                "mov [{s} + 104], r13",
                "mov [{s} + 112], r14",
                "mov [{s} + 120], r15",
                "lea {t}, [rip]",
                "mov [{s} + 128], {t}",
                "pushfq",
                "pop {t}",
                "mov [{s} + 136], {t}",
                "mov {t}, cs",
                "mov [{s} + 144], {t}",
                "mov {t}, ss",
                "mov [{s} + 152], {t}",
                s = in(reg) slots,
                t = out(reg) _,
            );
        }
        state
    }
}

/// Where panic text goes: the serial port and, if there is a framebuffer, the
/// screen. Text is buffered per line.
struct Report {
    line: FixedString<240>,
    /// All of it once more, for the disk.
    shown: FixedString<4096>,
    screen: Option<Screen>,
}

struct Screen {
    fb: FramebufferInfo,
    columns: usize,
    /// How many rows may be used, from the top.
    rows: usize,
    row: usize,
    style: TextStyle,
}

impl Screen {
    fn pixels(fb: &FramebufferInfo) -> screen::Screen<'_> {
        // SAFETY: the framebuffer description was validated at boot. The
        // panic handler runs with interrupts masked and never returns, so
        // nothing else draws any more.
        unsafe { screen::Screen::from_raw(fb.base as *mut u32, fb.width, fb.height, fb.stride) }
    }

    fn put_line(&mut self, text: &str) {
        let mut column = 0;
        for ch in signs(text) {
            if column == self.columns {
                column = 0;
                self.row += 1;
            }
            if self.row >= self.rows {
                return;
            }
            let x = MARGIN + column * CELL_W;
            let y = MARGIN + self.row * CELL_H;
            Self::pixels(&self.fb).draw_char(x as i32, y as i32, ch, &self.style);
            column += 1;
        }
        self.row += 1;
    }
}

impl Report {
    /// Clears the screen and prints the title. What the log has not shown yet
    /// comes before it on the serial port: it may say how it came to this.
    ///
    /// For the one that [`enter`] lets through, once.
    fn begin() -> &'static mut Self {
        klog::show_rest_in_emergency();
        serial::emergency_write("\n");
        let screen = framebuffer::after_panic().map(|fb| {
            let mut pixels = Screen::pixels(&fb);
            pixels.clear(BACKGROUND.to_native());
            let title = TextStyle::new(TITLE_TEXT, TITLE_BACKGROUND);
            let bar = Rect::new(0, 0, fb.width as i32, (CELL_H + 12) as i32);
            pixels.fill_rect(bar, TITLE_BACKGROUND.to_native());
            pixels.draw_text(MARGIN as i32, 6, "DuffOS kernel panic", &title);
            Screen {
                fb,
                columns: (fb.width.saturating_sub(2 * MARGIN) / CELL_W).max(1),
                rows: (fb.height.saturating_sub(2 * MARGIN) / CELL_H).saturating_sub(LAST_ROWS).max(1),
                // Leave the title bar and one blank line above the text.
                row: 2,
                style: TextStyle::new(TEXT, BACKGROUND),
            }
        });
        // The serial log has no title bar, so give it a marker line.
        serial::emergency_write("*** DuffOS kernel panic ***\n");
        // SAFETY: there is one panic, and it begins its report once.
        let report = unsafe { &mut *REPORT.get() };
        report.screen = screen;
        report
    }

    /// The rest goes to the rows that were kept free.
    fn use_last_rows(&mut self) {
        if let Some(screen) = self.screen.as_mut() {
            screen.row = screen.row.min(screen.rows);
            screen.rows += LAST_ROWS;
        }
    }

    /// The last lines there are.
    fn say_that_it_is_over(&mut self) {
        let _ = match proof::goes_back_to() {
            Some(before) => writeln!(
                self,
                "This was the first start of version {VERSION}. The computer restarts in {GOING_BACK_SECONDS} seconds and goes back to {before}."
            ),
            None => writeln!(self, "The system is halted. Power the machine off or reset it."),
        };
    }

    fn flush_line(&mut self) {
        serial::emergency_write(self.line.as_str());
        serial::emergency_write("\n");
        if let Some(screen) = self.screen.as_mut() {
            screen.put_line(self.line.as_str());
            drivers::screen::present_after_panic();
        }
        self.shown.push_str(self.line.as_str());
        self.shown.push('\n');
        self.line = FixedString::new();
    }
}

impl Write for Report {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        for ch in text.chars() {
            if ch == '\n' {
                self.flush_line();
            } else {
                self.line.push(ch);
            }
        }
        Ok(())
    }
}

/// Formats an address, adding its offset inside the kernel image if it lies
/// there (that offset can be looked up in the linker map).
struct CodeAddress(u64);

impl fmt::Display for CodeAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:#018x}", self.0)?;
        if let Some(offset) = image::get().and_then(|image| image.offset_of(self.0)) {
            write!(f, " (kernel image + {offset:#x})")?;
        }
        Ok(())
    }
}

/// Formats the path of a source file the same way whatever system the
/// kernel was built on: with forward slashes.
struct SourcePath<'a>(&'a str);

impl fmt::Display for SourcePath<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.chars().try_for_each(|ch| f.write_char(if ch == '\\' { '/' } else { ch }))
    }
}

fn print_registers(report: &mut Report, state: &CpuState, heading: &str) {
    let _ = writeln!(report, "{heading}");
    let _ = writeln!(report, "  RAX={:016x}  RBX={:016x}  RCX={:016x}", state.rax, state.rbx, state.rcx);
    let _ = writeln!(report, "  RDX={:016x}  RSI={:016x}  RDI={:016x}", state.rdx, state.rsi, state.rdi);
    let _ = writeln!(report, "  RBP={:016x}  RSP={:016x}  R8 ={:016x}", state.rbp, state.rsp, state.r8);
    let _ = writeln!(report, "  R9 ={:016x}  R10={:016x}  R11={:016x}", state.r9, state.r10, state.r11);
    let _ = writeln!(report, "  R12={:016x}  R13={:016x}  R14={:016x}", state.r12, state.r13, state.r14);
    let _ = writeln!(report, "  R15={:016x}  RIP={:016x}  RFL={:016x}", state.r15, state.rip, state.rflags);
    let _ = writeln!(
        report,
        "  CR0={:016x}  CR2={:016x}  CR3={:016x}",
        cpu::read_cr0(),
        cpu::read_cr2(),
        cpu::read_cr3()
    );
    let _ = writeln!(
        report,
        "  CR4={:016x}  CS={:04x}  SS={:04x}",
        cpu::read_cr4(),
        state.cs,
        state.ss
    );
}

/// Reads a `u64` from kernel memory if the address is mapped.
fn read_checked(address: u64) -> Option<u64> {
    if !address.is_multiple_of(8) || address.checked_add(8).is_none() {
        return None;
    }
    // The memory of a program is not the kernel's to read: where the CPU
    // can enforce that, trying would be one more fault.
    if (paging::USER_BASE..paging::USER_END).contains(&address) {
        return None;
    }
    paging::translate(address)?;
    paging::translate(address + 7)?;
    // SAFETY: both ends of the 8-byte range are mapped, and the read is of a
    // plain integer.
    Some(unsafe { (address as *const u64).read_volatile() })
}

/// Returns whether `address` could be a return address: it points into
/// kernel code and the instruction right before it is a `call`.
fn looks_like_return_address(address: u64) -> bool {
    /// Longest `call` encoding that is recognized.
    const LONGEST_CALL: u64 = 7;
    let Some(image) = image::get() else {
        return false;
    };
    let in_code = image.sections().iter().any(|section| {
        section.executable && address >= section.start + LONGEST_CALL && address <= section.start + section.size
    });
    if !in_code {
        return false;
    }
    // SAFETY: the bytes read lie inside an executable section of the kernel
    // image (checked above), which is always mapped and readable.
    let byte_before = |distance: u64| unsafe { ((address - distance) as *const u8).read() };
    // Direct call: E8 followed by a 32-bit displacement.
    if byte_before(5) == 0xE8 {
        return true;
    }
    // Indirect call: FF with /2 in the ModRM byte; the instruction is 2 to 7
    // bytes long depending on the addressing mode.
    [2, 3, 4, 6, 7]
        .into_iter()
        .any(|length| byte_before(length) == 0xFF && (byte_before(length - 1) >> 3) & 0b111 == 2)
}

/// Prints the values on the stack that look like return addresses.
///
/// This is a scan, not an unwinder: the UEFI target uses the Windows calling
/// convention, which has no frame pointer chain to follow. The list can
/// therefore contain stale entries from earlier calls, but the real callers
/// are always in it, innermost first.
fn print_call_trace(report: &mut Report, stack_pointer: u64) {
    let _ = writeln!(report, "Possible call trace (return addresses found on the stack):");
    let mut address = stack_pointer & !7;
    if read_checked(address).is_none() {
        // A stack pointer inside a guard page: continue with the page above.
        address = (address & !0xFFF).wrapping_add(0x1000);
    }
    let mut printed = 0;
    for _ in 0..STACK_SCAN_WORDS {
        let Some(value) = read_checked(address) else {
            break;
        };
        if looks_like_return_address(value) {
            let _ = writeln!(report, "  #{printed:<2} {}", CodeAddress(value));
            printed += 1;
            if printed == MAX_TRACE_DEPTH {
                break;
            }
        }
        address = address.wrapping_add(8);
    }
    if printed == 0 {
        let _ = writeln!(report, "  (none found)");
    }
}

/// Names the processor and the task that was running on it, and what the firmware was
/// asked for if it was.
fn print_task(report: &mut Report) {
    let count = percpu::running_count();
    if count > 1 {
        let _ = writeln!(report, "Processor: {} of {count} (numbered from 0)", percpu::index());
    }
    let name = task::current_name();
    let name = name
        .as_ref()
        .map_or("unknown (the scheduler was in the middle of its work)", |name| name.as_str());
    let _ = writeln!(report, "Task:     {name}");
    if let Some(service) = firmware::inside() {
        let _ = writeln!(report, "Firmware: a processor is inside its service {service}");
    }
}

/// Saves the report, says what has become of it, and halts.
fn finish(report: &'static mut Report) -> ! {
    report.use_last_rows();
    // What comes from here on is about the report, and not in it.
    let length = report.shown.as_str().trim_end().len();
    let _ = writeln!(report);
    if crash::has_room() {
        // A disk that does not answer is given its time.
        let _ = writeln!(report, "The report is being saved on the disk ...");
        wait_until_alone(LATE_TIMEOUT_MS);
    }
    SAVING.store(true, Ordering::SeqCst);
    let saved = crash::save(&report.shown.as_str()[..length]);
    SAVING.store(false, Ordering::SeqCst);
    let _ = match saved {
        Ok(()) => writeln!(report, "The report was saved; the next start puts it into /System/Logs/failure.txt."),
        Err(reason) => writeln!(report, "The report could not be saved: {reason}."),
    };
    report.say_that_it_is_over();
    halt_or_go_back()
}

/// What a panic ends with, after everything has been said. The first start of a new
/// version is over then, and the computer restarts, for which the boot manager has the
/// version before. Otherwise it stands still: the same would only happen again, and
/// nobody would ever read what it was.
fn halt_or_go_back() -> ! {
    if proof::goes_back_to().is_none() {
        cpu::halt_forever();
    }
    if LEAVING.swap(true, Ordering::SeqCst) {
        // Something on the way out has failed as well.
        cpu::triple_fault();
    }
    time::delay_us_after_panic(GOING_BACK_SECONDS * 1_000_000);
    power::restart_after_panic()
}

/// Marks the start of panic handling and stops the other processors: what the
/// report is about must not change under it, and neither the screen nor the serial
/// port is for two. Whoever is stopped may hold a lock, so from here on nobody waits
/// for one. That is what [`klog::show_rest_in_emergency`] and
/// [`task::current_name`] go by.
///
/// `what` this is; if this processor is in the middle of a panic already it only
/// says so, and halts. That may be because saving the report went wrong, which the
/// one who looks at the screen is told.
fn enter(what: &str) {
    cpu::disable_interrupts();
    let own = percpu::index() as u32 + 1;
    match PANICKING.compare_exchange(0, own, Ordering::SeqCst, Ordering::SeqCst) {
        Ok(_) => {}
        Err(first) if first == own => {
            if SAVING.swap(false, Ordering::SeqCst) {
                // SAFETY: whoever was saving the report was interrupted by this, and
                // never goes on.
                let report = unsafe { &mut *REPORT.get() };
                let _ = writeln!(report, "The report could not be saved: the system failed once more while it did that.");
                report.say_that_it_is_over();
            }
            serial::emergency_write("\n*** ");
            serial::emergency_write(what);
            serial::emergency_write(" while handling a panic; halting ***\n");
            halt_or_go_back();
        }
        // Somebody else was first. That one waits for this one to stop.
        Err(_) => stop(),
    }
    // Whoever is inside the firmware has page tables that are only good for that.
    firmware::leave_its_tables();
    // It would only say what is wrong with the locks from here on.
    sync::stop_watch();
    for cpu in others_than(own) {
        apic::send_nmi(cpu.apic_id.load(Ordering::Relaxed));
    }
    wait_until_alone(STOP_TIMEOUT_MS);
    hda::hush();
}

/// Waits until all others have stopped, but not for longer than `timeout_ms`
/// milliseconds.
fn wait_until_alone(timeout_ms: u64) {
    let deadline = Deadline::after_ms(timeout_ms);
    while !is_alone() && !deadline.expired() {
        cpu::pause();
    }
}

/// The processors that run but for the one that is handling a panic, which `own` is
/// the mark of in [`PANICKING`].
fn others_than(own: u32) -> impl Iterator<Item = &'static PerCpu> {
    percpu::running().filter(move |(number, _)| *number as u32 + 1 != own).map(|(_, cpu)| cpu)
}

/// Whether this processor is handling a panic and all others have stopped for that.
/// Then nobody else ever runs again, and what it has interrupted does not either.
pub fn is_alone() -> bool {
    let first = PANICKING.load(Ordering::SeqCst);
    first != 0
        && !cpu::interrupts_enabled()
        && first == percpu::index() as u32 + 1
        && others_than(first).all(|cpu| cpu.state() == State::Parked)
}

/// Stops this processor for good if another one is handling a panic. Called when an
/// interrupt arrives that cannot be masked, and by a processor that has just
/// started. Interrupts must be masked.
pub fn stop_for_another() {
    let first = PANICKING.load(Ordering::SeqCst);
    if first != 0 && first != percpu::index() as u32 + 1 {
        stop();
    }
}

/// Stops this processor where it is, for the one that is handling a panic.
fn stop() -> ! {
    percpu::this().set_state(State::Parked);
    cpu::halt_forever()
}

#[panic_handler]
fn panic(info: &PanicInfo<'_>) -> ! {
    let state = CpuState::capture();
    enter("panic");
    let report = Report::begin();
    let _ = writeln!(report, "Reason:   {}", info.message());
    match info.location() {
        Some(location) => {
            let _ = writeln!(
                report,
                "Location: {}:{}:{}",
                SourcePath(location.file()),
                location.line(),
                location.column()
            );
        }
        None => {
            let _ = writeln!(report, "Location: unknown");
        }
    }
    print_task(report);
    let _ = writeln!(report);
    print_registers(report, &state, "Registers (as captured inside the panic handler):");
    let _ = writeln!(report);
    print_call_trace(report, state.rsp);
    finish(report);
}

/// Describes the access that caused a page fault.
fn describe_page_fault(report: &mut Report, error_code: u64) {
    let address = cpu::read_cr2();
    let action = if error_code & (1 << 4) != 0 {
        "execute code at"
    } else if error_code & (1 << 1) != 0 {
        "write to"
    } else {
        "read from"
    };
    let cause = if error_code & (1 << 3) != 0 {
        "page tables are corrupt (reserved bit set)"
    } else if error_code & 1 != 0 {
        "the page is protected"
    } else {
        "the page is not mapped"
    };
    let _ = writeln!(report, "          Tried to {action} address {address:#x}: {cause}");
    if address < 0x1000 {
        let _ = writeln!(report, "          This is a null pointer dereference.");
    }
    if stacks::is_guard_address(address) {
        let _ = writeln!(report, "          The address is a stack guard page: kernel stack overflow.");
    }
}

/// Shows the panic screen for an unrecoverable CPU exception.
pub fn fatal_exception(frame: &InterruptFrame) -> ! {
    enter("exception");
    let report = Report::begin();
    let _ = writeln!(
        report,
        "Reason:   {} - CPU exception {}, error code {:#x}",
        interrupts::exception_name(frame.vector),
        frame.vector,
        frame.error_code
    );
    match frame.vector {
        vector::PAGE_FAULT => describe_page_fault(report, frame.error_code),
        vector::DOUBLE_FAULT => {
            let _ = writeln!(report, "          The CPU could not deliver an earlier exception.");
            if stacks::is_guard_address(cpu::read_cr2()) || stacks::is_guard_address(frame.rsp) {
                let _ = writeln!(report, "          The stack pointer ran into a guard page: kernel stack overflow.");
            }
        }
        _ => {}
    }
    let _ = writeln!(report, "Location: RIP {}", CodeAddress(frame.rip));
    if gdt::is_emergency_stack(frame.rsp) {
        let _ = writeln!(report, "          (the fault happened on an emergency stack)");
    }
    if gate::is_on_the_way(frame.rip) {
        let _ = writeln!(report, "          (this is on the way into the kernel or out of it)");
    }
    print_task(report);
    let _ = writeln!(report);
    let state = CpuState::from_frame(frame);
    print_registers(report, &state, "Registers at the time of the exception:");
    let _ = writeln!(report);
    print_call_trace(report, frame.rsp);
    finish(report);
}
