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
use duffos_kcore::keyboard::{Key, KeyEvent};
use duffos_shell::editor::{Edit, LineEditor};
use duffos_shell::{Env, Outcome, Shell};

use crate::apps::{self, Kind};
use crate::gui::menu::MenuItem;
use crate::gui::terminal::Terminal;
use crate::gui::window::{MouseButton, Window, WindowEvent};
use crate::power::{self, Action};
use crate::{clipboard, fs, klog};

/// Title of the window.
pub const TITLE: &str = "Command Prompt";
/// What the log calls the program.
pub const NAME: &str = "command prompt";

/// Rows that one notch of the mouse wheel scrolls.
const WHEEL_ROWS: isize = 3;

// The items of the menu that a right click shows.
const MENU_COPY: u16 = 1;
const MENU_PASTE: u16 = 2;
const MENU_SELECT_ALL: u16 = 3;

/// Test builds only: copies what happens in the terminal to the serial port,
/// so that the automated tests can follow it without reading the screen.
/// Every line starts with a marker:
///
/// * `shell| ` — a line of output,
/// * `shell? ` — the prompt is shown and the program waits for a command,
/// * `shell! ` — the command line that was entered,
/// * `shell# ` — something else that happened, such as text being copied.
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

        pub fn copied(&mut self, text: &str) {
            let shown: String = text.chars().map(|ch| if ch == '\n' { '|' } else { ch }).collect();
            serial::write_line(&format!("shell# copied: {shown}"));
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
        pub fn copied(&mut self, _text: &str) {}
    }
}

/// One running command prompt: what the shell sees of the system.
struct Session {
    terminal: Terminal,
    mirror: mirror::Mirror,
    /// The left mouse button is held and draws a selection.
    selecting: bool,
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

    fn open_notepad(&mut self, path: Option<&str>) -> Result<(), String> {
        apps::launch(Kind::Notepad, path.map(String::from))
            .map(|_| ())
            .map_err(|error| format!("{error}"))
    }
}

/// What the user did at the prompt, as far as the line editor is not the
/// one to deal with it.
enum Typed {
    /// A key for the line editor.
    Key(KeyEvent),
    /// Text from the clipboard for the line.
    Paste(String),
    /// Nothing for the line.
    Nothing,
    /// The program has to end.
    End,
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
            let event = self.terminal.window().next_event();
            let edit = match self.at_the_prompt(event) {
                Typed::End => {
                    self.terminal.end_input();
                    return None;
                }
                Typed::Nothing => continue,
                Typed::Paste(text) => editor.insert(&text),
                Typed::Key(key) => editor.handle(&key),
            };
            match edit {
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

    /// Deals with something that happened to the window while the prompt
    /// is shown: scrolling, selecting text with the mouse, the menu of the
    /// right mouse button, copying and pasting.
    fn at_the_prompt(&mut self, event: WindowEvent) -> Typed {
        match event {
            WindowEvent::Close | WindowEvent::CloseRequest => return Typed::End,
            WindowEvent::Wheel { delta, .. } => {
                // The wheel counts towards the end of the text, the
                // terminal counts back from it.
                self.terminal.scroll_by((delta as isize).saturating_mul(-WHEEL_ROWS));
            }
            WindowEvent::MouseDown {
                x,
                y,
                button: MouseButton::Left,
                clicks,
                modifiers,
            } => {
                self.selecting = true;
                self.terminal.press(x, y, clicks, modifiers.shift);
            }
            WindowEvent::MouseMove { x, y } if self.selecting => self.terminal.drag(x, y),
            WindowEvent::MouseUp {
                button: MouseButton::Left,
                ..
            } => self.selecting = false,
            WindowEvent::MouseDown {
                x,
                y,
                button: MouseButton::Right,
                ..
            } => {
                let items = alloc::vec![
                    MenuItem::new(MENU_COPY, "Copy")
                        .shortcut("Ctrl+C")
                        .enabled(self.terminal.has_selection()),
                    MenuItem::new(MENU_PASTE, "Paste")
                        .shortcut("Ctrl+V")
                        .enabled(clipboard::has_text()),
                    MenuItem::separator(),
                    MenuItem::new(MENU_SELECT_ALL, "Select all"),
                ];
                self.terminal.window().popup_menu(x, y, items);
            }
            WindowEvent::Menu(Some(MENU_COPY)) => self.copy_selection(),
            WindowEvent::Menu(Some(MENU_PASTE)) => return self.paste(),
            WindowEvent::Menu(Some(MENU_SELECT_ALL)) => self.terminal.select_all(),
            WindowEvent::Key(key) if key.pressed => {
                let letter = |letter: char| key.modifiers.ctrl && !key.modifiers.alt && key.key == Key::Character(letter);
                match key.key {
                    Key::PageUp => self.terminal.scroll_pages(1),
                    Key::PageDown => self.terminal.scroll_pages(-1),
                    // With text selected, Ctrl+C copies it; without, it
                    // throws the typed line away, as it always did.
                    _ if letter('c') && (self.terminal.has_selection() || key.modifiers.shift) => {
                        self.copy_selection();
                    }
                    _ if letter('v') => return self.paste(),
                    _ => {
                        // Typing takes the selection away.
                        if key.character.is_some() || key.key == Key::Enter {
                            self.terminal.clear_selection();
                        }
                        return Typed::Key(key);
                    }
                }
            }
            _ => {}
        }
        Typed::Nothing
    }

    /// Puts the selected text on the clipboard.
    fn copy_selection(&mut self) {
        if let Some(text) = self.terminal.selected_text()
            && clipboard::set_text(&text)
        {
            self.mirror.copied(&text);
        }
        self.terminal.clear_selection();
    }

    /// The text of the clipboard, for the line being typed.
    fn paste(&mut self) -> Typed {
        self.terminal.clear_selection();
        match clipboard::text() {
            Some(text) => Typed::Paste(text),
            None => Typed::Nothing,
        }
    }

    /// After a shutdown was asked for: waits until the program is told to
    /// end. Returns `false` if the shutdown was called off instead.
    fn wait_for_close(&mut self) -> bool {
        self.terminal.render();
        loop {
            match self.terminal.window().next_event_timeout(100) {
                Some(WindowEvent::Close | WindowEvent::CloseRequest) => return true,
                _ if !power::is_requested() => return false,
                _ => self.terminal.render(),
            }
        }
    }
}

/// Runs a command prompt in `window` until the system shuts down.
pub fn run(window: Arc<Window>) {
    let mut session = Session {
        terminal: Terminal::new(window),
        mirror: mirror::Mirror::new(),
        selecting: false,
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
        // like every other one, unless the user calls it off because of
        // work that is not saved.
        power::request(action);
        if session.wait_for_close() {
            break;
        }
        session.print("The shutdown was called off.\n");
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
/// * `crash stall`: never reacts again, and that is all,
/// * `crash stall locked`: the same while holding a lock, which is what
///   keeps a program from being ended by force,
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
        "crash stall" => loop {
            core::hint::spin_loop();
        },
        "crash stall locked" => {
            static HELD: crate::sync::Mutex<()> = crate::sync::Mutex::new("crash-test", ());
            let _held = HELD.lock();
            loop {
                core::hint::spin_loop();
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
