//! Calls 64 to 79: the window of the program, the clipboard, and what is
//! carried from one window to another.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use duffos_abi::{Error, FOREVER, WindowInfo, call};
use duffos_gfx::menu;
use duffos_gfx::window::{Cursor, RECORD_BYTES};
use duffos_guard::rules::Need;
use duffos_kcore::drag::Effect;

use super::Outcome;
use crate::clipboard::{self, Content};
use crate::drivers::framebuffer;
use crate::gui::canvas::Rect;
use crate::gui::carry::{self, Load};
use crate::gui::icons::Icon;
use crate::gui::window::{Waited, WindowEvent};
use crate::rights::files::{self, HandedOn};
use crate::{rights, room};
use crate::user::{Process, level};
use crate::user::access::{bytes_in, check, copy_out};
use crate::user::process::Memory;
use crate::user::windows::{MAX_ASKED_SIDE, title_in};

/// No picture of a client area is wider or higher than this.
const MAX_SIDE: u64 = 1 << 14;

/// Answers a call. Where it is about a window, that is the one with the number
/// `window`.
pub(super) fn call(process: &Arc<Process>, number: u64, window: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        call::WINDOW_INFO => window_info(process, window, a[0]),
        call::WINDOW_SET_TITLE => window_set_title(process, window, a[0], a[1]),
        call::WINDOW_SET => window_set(process, window, a[0], a[1]),
        call::WINDOW_EVENT => window_event(process, window, a[0], a[1]),
        call::WINDOW_DRAW => window_draw(process, window, a[0], [a[1], a[2], a[3], a[4], a[5]]),
        // A picture of the rectangle alone: its rows are as long as it is
        // wide, and its first pixel is the corner of the rectangle.
        call::WINDOW_DRAW_PART => window_draw_part(process, window, a[0], [a[1], a[2], a[3], a[4]]),
        call::WINDOW_MENU => window_menu(process, window, a[0], a[1], a[2], a[3]),
        call::WINDOW_INTERRUPT => process.windows.named(window).map(|window| window.take_interrupt() as u64),
        call::CLIPBOARD_KIND => Ok(clipboard_kind()),
        call::CLIPBOARD_READ => clipboard_read(process, a[0], a[1]),
        call::CLIPBOARD_WRITE => clipboard_write(process, a[0], a[1], a[2]),
        call::DRAG_BEGIN => drag_begin(process, window, a),
        call::DRAG_KIND => drag_kind(process, window),
        call::DRAG_READ => drag_read(process, window, a[0], a[1]),
        _ => Err(Error::BadCall),
    };
    result.into()
}

fn window_info(process: &Process, window: u64, address: u64) -> Result<u64, Error> {
    let window = process.windows.named(window)?;
    window.draws();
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

fn window_set_title(process: &Process, window: u64, title: u64, title_len: u64) -> Result<u64, Error> {
    let window = process.windows.named(window)?;
    window.set_title(&title_in(process, title, title_len)?);
    Ok(0)
}

fn window_set(process: &Process, window: u64, what: u64, value: u64) -> Result<u64, Error> {
    use duffos_abi::drag::{COPY, MOVE, NOTHING, USE};
    use duffos_abi::window::{CLOSE, CLOSE_DECLINED, CLOSE_PROMPTING, CLOSE_REQUEST, CURSOR, DROP, FULL_SCREEN, SIZE, UNSAVED};
    let window = process.windows.named(window)?;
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
        // Nothing would be left on the screen by which the user could tell that it is a program
        // he sees, and not the lock of the system.
        (FULL_SCREEN, _) if !process.is_system() => return Err(Error::NotAllowed),
        (FULL_SCREEN, 0 | 1) => window.ask_full_screen(value == 1),
        (SIZE, _) => {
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

fn window_event(process: &Process, window: u64, record: u64, milliseconds: u64) -> Result<u64, Error> {
    let window = process.windows.named(window)?;
    let taken = take_event(process, record, milliseconds, |timeout, stop| {
        match window.next_event_unless(timeout, stop) {
            Waited::Event(event) => Waited::Event((1, event)),
            Waited::TimedOut => Waited::TimedOut,
            Waited::Stopped => Waited::Stopped,
        }
    });
    match taken {
        // Another thread has closed it meanwhile.
        Err(Error::Interrupted) if window.is_closed() => Err(Error::NoWindow),
        taken => taken.map(u64::from),
    }
}

/// Hands the program the event that `wait` finds, which is given how long it may take and what
/// calls it off. Answers the number that comes with it.
pub(super) fn take_event(
    process: &Process,
    record: u64,
    milliseconds: u64,
    wait: impl FnOnce(Option<u64>, &dyn Fn() -> bool) -> Waited<(u32, WindowEvent)>,
) -> Result<u32, Error> {
    // Asked before an event is taken: one that cannot be handed over would
    // be lost.
    check(process, record, RECORD_BYTES, true)?;
    let timeout = (milliseconds != FOREVER).then_some(milliseconds);
    match wait(timeout, &|| process.is_killed()) {
        Waited::Event((number, event)) => {
            copy_out(process, record, &event.to_bytes())?;
            Ok(number)
        }
        Waited::TimedOut => Err(Error::TimedOut),
        Waited::Stopped => Err(Error::Interrupted),
    }
}

fn window_draw(process: &Process, window: u64, pixels: u64, [stride, x, y, width, height]: [u64; 5]) -> Result<u64, Error> {
    let window = process.windows.named(window)?;
    if [stride, x, y, width, height].iter().any(|&number| number > MAX_SIDE) || x + width > stride {
        return Err(Error::BadArgument);
    }
    let rect = Rect::new(x as i32, y as i32, width as i32, height as i32);
    // The pixels are read by way of the program's page tables, row by row,
    // straight into the window: where the program may not read, the call
    // ends, and nothing but the picture in its own window has suffered.
    let taken = process.with_memory(|memory| {
        // What of them is on the disk comes back before the window is locked, for which the desktop is
        // waiting.
        memory.space.bring_all_back(pixels.saturating_add((y * stride + x) * 4), height * stride * 4);
        Ok(window.take_over(rect, |row, column, bytes| {
            read_pixels(memory, pixels, row as u64 * stride + column as u64, bytes)
        }))
    })?;
    if taken { Ok(0) } else { Err(Error::BadAddress) }
}

/// Copies pixels of a picture that lies at `pixels` in the memory of the program, from the one
/// with the number `first` on.
fn read_pixels(memory: &mut Memory, pixels: u64, first: u64, bytes: &mut [u8]) -> bool {
    // The address can be any number, and end right behind this picture.
    pixels.checked_add(first * 4).is_some_and(|address| memory.space.read(address, bytes))
}

fn window_draw_part(process: &Process, window: u64, pixels: u64, [x, y, width, height]: [u64; 4]) -> Result<u64, Error> {
    let window = process.windows.named(window)?;
    if [x, y, width, height].iter().any(|&number| number > MAX_SIDE) {
        return Err(Error::BadArgument);
    }
    let rect = Rect::new(x as i32, y as i32, width as i32, height as i32);
    // Read like the picture of a whole client area, but the place of a
    // pixel in the program's picture is counted from the corner of the
    // rectangle. What of the rectangle lies outside the window is left
    // out, so `row` and `column` are never before `y` and `x`.
    let taken = process.with_memory(|memory| {
        memory.space.bring_all_back(pixels, height * width * 4);
        Ok(window.take_over(rect, |row, column, bytes| {
            read_pixels(memory, pixels, (row as u64 - y) * width + (column as u64 - x), bytes)
        }))
    })?;
    if taken { Ok(0) } else { Err(Error::BadAddress) }
}

fn window_menu(process: &Process, window: u64, x: u64, y: u64, items: u64, items_len: u64) -> Result<u64, Error> {
    let window = process.windows.named(window)?;
    let bytes = bytes_in(process, items, items_len, menu::MAX_ENCODED_BYTES)?;
    let items = menu::decode(&bytes).ok_or(Error::BadArgument)?;
    // The point is a signed number of 32 bits in the low half of each
    // register. The desktop reckons with it, and further out than this is no
    // screen.
    let point = |value: u64| (value as i32).clamp(-(MAX_SIDE as i32), MAX_SIDE as i32);
    window.popup_menu(point(x), point(y), items);
    Ok(0)
}

/// Fails unless the program may use the clipboard now.
fn clipboard_allowed(process: &Process) -> Result<(), Error> {
    rights::clipboard(process, level::is_in_front(process))
}

/// The paths in `bytes`, which were looked at when somebody handed them on: they are text.
fn text_of(bytes: &[u8]) -> &str {
    core::str::from_utf8(bytes).unwrap_or_default()
}

/// What the clipboard holds is no secret, so that a program can show whether there is something to
/// paste. What that is it learns when the user works with it.
fn clipboard_kind() -> u64 {
    use duffos_abi::clipboard::{EMPTY, FILES_COPIED, FILES_CUT, TEXT};
    clipboard::read(|content, _| match content {
        Content::Empty => EMPTY,
        Content::Text(_) => TEXT,
        Content::Files { cut: false, .. } => FILES_COPIED,
        Content::Files { cut: true, .. } => FILES_CUT,
    })
}

fn clipboard_read(process: &Process, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    clipboard_allowed(process)?;
    // It is copied twice, because the memory of a program and the clipboard are not locked
    // together.
    let (length, fits, files) = clipboard::read(|content, change| {
        let (held, by) = match content {
            Content::Empty => ("", None),
            Content::Text(text) => (text.as_str(), None),
            Content::Files { paths, by, .. } => (paths.as_str(), Some(by)),
        };
        let length = held.len() as u64;
        let has_pasted = || process.windows.all().any(|window| window.has_pasted(change));
        let files = by.filter(|_| has_pasted()).cloned();
        (length, (length <= buffer_len).then(|| room::copy(held.as_bytes())), files)
    });
    if let Some(bytes) = fits {
        let bytes = bytes.map_err(|_| Error::NoMemory)?;
        if let Some(by) = files {
            let _turn = process.turn_at_long_data()?;
            files::hand_over(process, text_of(&bytes), &by, "it was pasted into a window of the program")?;
        }
        copy_out(process, buffer, &bytes)?;
    }
    Ok(length)
}

fn clipboard_write(process: &Process, kind: u64, data: u64, data_len: u64) -> Result<u64, Error> {
    use duffos_abi::clipboard::{EMPTY, FILES_COPIED, FILES_CUT, MAX_BYTES, TEXT};
    clipboard_allowed(process)?;
    let _turn = process.turn_at_long_data()?;
    match kind {
        EMPTY => {
            clipboard::take();
        }
        TEXT => {
            let text = String::from_utf8(bytes_in(process, data, data_len, MAX_BYTES)?).map_err(|_| Error::BadText)?;
            if !clipboard::set_text(text) {
                return Err(Error::BadArgument);
            }
        }
        FILES_COPIED | FILES_CUT => {
            let paths = String::from_utf8(bytes_in(process, data, data_len, MAX_BYTES)?).map_err(|_| Error::BadText)?;
            let by = files::may_hand_on(process, &paths, if kind == FILES_CUT { Need::Change } else { Need::Read })?;
            clipboard::set_files(paths, kind == FILES_CUT, by).map_err(|_| Error::NoMemory)?;
        }
        _ => return Err(Error::BadArgument),
    }
    Ok(0)
}

/// A program hands over what the user has taken hold of in a window of it, to
/// be carried to wherever the button is let go.
fn drag_begin(process: &Process, window: u64, arguments: [u64; 6]) -> Result<u64, Error> {
    use duffos_abi::drag::{FILES, MAX_BYTES, MAX_LABEL, TEXT};
    let [kind, data, data_len, icon, label, label_len] = arguments;
    let window = process.windows.named(window)?;
    if !matches!(kind, TEXT | FILES) {
        return Err(Error::BadArgument);
    }
    // Text and paths are both text, and nothing at all is not carried.
    let bytes = bytes_in(process, data, data_len, MAX_BYTES)?;
    if bytes.is_empty() {
        return Err(Error::BadArgument);
    }
    let text = core::str::from_utf8(&bytes).map_err(|_| Error::BadText)?;
    let by = match kind {
        // Whether they are copied or moved is decided where they are let go.
        FILES => files::may_hand_on(process, text, Need::Change)?,
        _ => HandedOn::default(),
    };
    // One line, as the desktop shows it beside the pointer.
    let label = String::from_utf8(bytes_in(process, label, label_len, MAX_LABEL)?).map_err(|_| Error::BadText)?;
    let label: String = label.chars().filter(|character| !character.is_control()).collect();
    // A picture of the program's own has no number here: the plain file
    // stands for it.
    let icon = u8::try_from(icon).ok().and_then(Icon::from_number).unwrap_or(Icon::File);
    let load = Load {
        kind,
        bytes,
        by,
        icon,
        label,
    };
    if carry::offer(window.id(), load) { Ok(0) } else { Err(Error::NotAllowed) }
}

/// What is carried over a window of the program, or was let go on it.
fn drag_kind(process: &Process, window: u64) -> Result<u64, Error> {
    let kind = match process.windows.named(window) {
        Ok(window) => carry::read(window.id(), |load, _| load.kind),
        // Nothing is carried over a program that has no window.
        Err(_) if window == 0 => None,
        Err(error) => return Err(error),
    };
    Ok(kind.unwrap_or(duffos_abi::drag::NONE))
}

fn drag_read(process: &Process, window: u64, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let window = process.windows.named(window)?;
    let read = carry::read(window.id(), |load, is_let_go| {
        let files = (is_let_go && load.kind == duffos_abi::drag::FILES).then(|| load.by.clone());
        (room::copy(&load.bytes), files)
    });
    let (bytes, files) = read.unwrap_or((Ok(Vec::new()), None));
    let bytes = bytes.map_err(|_| Error::NoMemory)?;
    if bytes.len() as u64 <= buffer_len {
        // On the way over the window nothing is given yet: the user may go on with them to another one.
        if let Some(by) = files {
            let _turn = process.turn_at_long_data()?;
            files::hand_over(process, text_of(&bytes), &by, "it was let go over a window of the program")?;
        }
        copy_out(process, buffer, &bytes)?;
    }
    Ok(bytes.len() as u64)
}
