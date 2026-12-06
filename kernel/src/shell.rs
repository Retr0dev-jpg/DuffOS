//! The command prompt: the program behind the "Command Prompt" window.
//!
//! What the commands do is decided in the `duffos-shell` crate, which knows
//! nothing about the kernel and is tested on the host. This module connects
//! it to the real system: the terminal in the window, the key presses that
//! arrive at the window, the file system service and the power control.

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use duffos_fs::{FsError, Metadata, WriteMode};
use duffos_kcore::keyboard::Key;
use duffos_shell::editor::{Edit, LineEditor};
use duffos_shell::{Env, Outcome, Shell};

use crate::gui::terminal::Terminal;
use crate::gui::window::{Window, WindowEvent};
use crate::power::{self, Action};
use crate::{fs, klog};

/// Title of the window.
pub const TITLE: &str = "Command Prompt";
/// What the log calls the program.
pub const NAME: &str = "command prompt";

/// Rows that one notch of the mouse wheel scrolls.
const WHEEL_ROWS: isize = 3;

/// Test builds only: copies what happens in the terminal to the serial port,
/// so that the automated tests can follow it without reading the screen.
/// Every line starts with a marker:
///
/// * `shell| ` — a line of output,
/// * `shell? ` — the prompt is shown and the program waits for a command,
/// * `shell! ` — the command line that was entered.
#[cfg(feature = "test-mirror")]
mod mirror {
    use alloc::format;
    use alloc::string::String;

    use crate::drivers::serial;

    pub struct Mirror {
        /// Output that has not been ended by a line break yet.
        line: String,
    }

    impl Mirror {
        pub fn new() -> Self {
            Self { line: String::new() }
        }

        pub fn output(&mut self, text: &str) {
            for ch in text.chars() {
                if ch == '\n' {
                    serial::write_line(&format!("shell| {}", self.line));
                    self.line.clear();
                } else if !ch.is_control() {
                    self.line.push(ch);
                }
            }
        }

        pub fn prompt(&mut self, prompt: &str) {
            serial::write_line(&format!("shell? {prompt}"));
        }

        pub fn entered(&mut self, line: &str) {
            serial::write_line(&format!("shell! {line}"));
        }
    }
}

/// The mirror of a normal build: nothing.
#[cfg(not(feature = "test-mirror"))]
mod mirror {
    pub struct Mirror;

    impl Mirror {
        pub fn new() -> Self {
            Self
        }

        pub fn output(&mut self, _text: &str) {}
        pub fn prompt(&mut self, _prompt: &str) {}
        pub fn entered(&mut self, _line: &str) {}
    }
}

/// One running command prompt: what the shell sees of the system.
struct Session {
    terminal: Terminal,
    mirror: mirror::Mirror,
}

impl Env for Session {
    fn print(&mut self, text: &str) {
        self.terminal.write(text);
        self.terminal.render_if_due();
        self.mirror.output(text);
    }

    fn clear_screen(&mut self) {
        self.terminal.clear();
    }

    fn interrupted(&mut self) -> bool {
        // Commands ask this regularly while they work, which makes it the
        // place to keep the window up to date.
        self.terminal.render_if_due();
        self.terminal.window().take_interrupt()
    }

    fn kernel_log(&mut self) -> String {
        // Room for the whole log is reserved first: while the log is being
        // read it is locked, and that is no time to ask for memory.
        let mut text = String::with_capacity(klog::RING_BYTES + klog::line_count() + 96);
        let dropped = klog::dropped_lines();
        if dropped > 0 {
            text.push_str(&format!("[ INFO ] The log is full: its {dropped} oldest lines are gone\n"));
        }
        klog::for_each_line(0, |line| {
            text.push_str(line);
            text.push('\n');
        });
        text
    }

    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
        fs::list(path)
    }

    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError> {
        fs::metadata(path)
    }

    fn read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
        fs::read_at(path, offset, buffer)
    }

    fn write(&mut self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError> {
        fs::write(path, data, mode)
    }

    fn create_dir(&mut self, path: &str) -> Result<(), FsError> {
        fs::create_dir(path)
    }

    fn remove(&mut self, path: &str) -> Result<(), FsError> {
        fs::remove(path)
    }
}

impl Session {
    /// Shows the prompt and lets the user type a command line. Returns
    /// `None` if the program was told to end instead.
    fn read_line(&mut self, editor: &mut LineEditor, prompt: &str) -> Option<String> {
        self.terminal.write(prompt);
        self.terminal.set_input(&editor.text(), editor.cursor());
        self.mirror.prompt(prompt);
        loop {
            self.terminal.render();
            let key = match self.terminal.window().next_event() {
                WindowEvent::Close => {
                    self.terminal.end_input();
                    return None;
                }
                WindowEvent::Wheel(notches) => {
                    // The wheel counts towards the end of the text, the
                    // terminal counts back from it.
                    self.terminal.scroll_by((notches as isize).saturating_mul(-WHEEL_ROWS));
                    continue;
                }
                WindowEvent::MouseDown { .. } => continue,
                WindowEvent::Key(key) => key,
            };
            match key.key {
                Key::PageUp => {
                    self.terminal.scroll_pages(1);
                    continue;
                }
                Key::PageDown => {
                    self.terminal.scroll_pages(-1);
                    continue;
                }
                _ => {}
            }
            match editor.handle(&key) {
                Edit::Nothing => {}
                Edit::Changed => self.terminal.set_input(&editor.text(), editor.cursor()),
                Edit::Submitted(line) => {
                    self.terminal.end_input();
                    self.mirror.entered(&line);
                    return Some(line);
                }
                Edit::Cancelled(text) => {
                    let shown = format!("{text}^C");
                    self.terminal.set_input(&shown, shown.chars().count());
                    self.terminal.end_input();
                    self.mirror.entered("^C");
                    return Some(String::new());
                }
            }
        }
    }

    /// Waits until the program is told to end.
    fn wait_for_close(&mut self) {
        self.terminal.render();
        while self.terminal.window().next_event() != WindowEvent::Close {}
    }
}

/// Runs a command prompt in `window` until the system shuts down.
pub fn run(window: Arc<Window>) {
    let mut session = Session {
        terminal: Terminal::new(window),
        mirror: mirror::Mirror::new(),
    };
    let mut shell = Shell::new();
    let mut editor = LineEditor::new();
    session.print(&format!(
        "DuffOS {}\nType \"help\" for the list of commands.\n\n",
        crate::VERSION
    ));

    while let Some(line) = session.read_line(&mut editor, &shell.prompt()) {
        #[cfg(feature = "crash-test")]
        if crash_test(&line, &mut session) {
            continue;
        }
        let action = match shell.execute(&line, &mut session) {
            Outcome::Continue => continue,
            Outcome::Reboot => Action::Reboot,
            Outcome::Shutdown => Action::PowerOff,
        };
        // The rest is up to the shutdown sequence, which ends this program
        // like every other one.
        power::request(action);
        session.wait_for_close();
        break;
    }
}

/// Test builds only: lets the command line bring the kernel down, make this
/// program hang, or prepare the next shutdown for a test, to show what
/// happens then. Returns whether the line was such a command.
///
/// * `crash`: a Rust panic,
/// * `crash fault`: a page fault,
/// * `crash stack`: a stack overflow,
/// * `crash memory`: takes memory until there is none left,
/// * `crash hang`: asks for a shutdown and never reacts again,
/// * `crash skip <n>`: the next shutdown passes over the first `n` ways of
///   powering off or restarting,
/// * `crash acpi-off`: takes power management away from the kernel again.
#[cfg(feature = "crash-test")]
fn crash_test(line: &str, session: &mut Session) -> bool {
    let line = line.trim();
    if let Some(count) = line.strip_prefix("crash skip ") {
        match count.trim().parse() {
            Ok(count) => {
                power::test_hooks::skip_methods(count);
                session.print(&format!("The next shutdown passes over {count} method(s).\n"));
            }
            Err(_) => session.print("crash skip: a number is needed\n"),
        }
        return true;
    }
    match line {
        "crash acpi-off" => {
            session.print(if power::test_hooks::leave_acpi_mode() {
                "ACPI mode is off.\n"
            } else {
                "ACPI mode cannot be turned off on this machine.\n"
            });
            true
        }
        "crash" => panic!("crash requested at the command prompt"),
        "crash fault" => {
            // SAFETY: not safe at all, on purpose: the address is not
            // mapped, so the write raises a page fault inside the kernel.
            unsafe { core::ptr::write_volatile(0x0000_7FFF_DEAD_B000 as *mut u8, 0) };
            true
        }
        "crash stack" => use_up_the_stack(0) != 0,
        "crash memory" => {
            // A megabyte at a time, and none of it is given back.
            let mut hoard = alloc::vec::Vec::new();
            loop {
                hoard.push(alloc::vec![0u8; 1 << 20]);
                session.print(&format!("{} MiB taken\n", hoard.len()));
            }
        }
        "crash hang" => {
            // A program that does not react any more, not even to being
            // told to end: the shutdown sequence has to get on without it.
            power::request(Action::PowerOff);
            loop {
                core::hint::spin_loop();
            }
        }
        _ => false,
    }
}

/// Test builds only: calls itself until the stack of the task is used up.
#[cfg(feature = "crash-test")]
#[allow(unconditional_recursion)]
#[inline(never)]
fn use_up_the_stack(depth: u64) -> u64 {
    // Something on the stack that the compiler cannot optimize away.
    let mut ballast = [depth; 32];
    core::hint::black_box(&mut ballast);
    use_up_the_stack(depth + 1) + ballast[0]
}
