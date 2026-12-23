//! Calls 64 to 79: the window of the program, the clipboard, and what is
//! carried from one window to another.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use duffos_abi::{Error, FOREVER, WindowInfo, call};
use duffos_gfx::menu;
use duffos_gfx::window::{Cursor, RECORD_BYTES};
use duffos_kcore::drag::Effect;

use super::Outcome;
use crate::clipboard::{self, Content};
use crate::drivers::framebuffer;
use crate::gui::canvas::Rect;
use crate::gui::carry::{self, Load};
use crate::gui::icons::Icon;
use crate::gui::window::{Waited, Window};
use crate::user::Process;
use crate::user::access::{bytes_in, check, copy_out, text_in};
use crate::user::process::Memory;

/// The longest title a window can be given, in characters.
const MAX_TITLE_CHARS: usize = 200;
/// The longest side a program can ask for its window, in pixels.
const MAX_ASKED_SIDE: u64 = 1 << 14;
/// No picture of a client area is wider or higher than this.
const MAX_SIDE: u64 = 1 << 14;

pub(super) fn call(process: &Arc<Process>, number: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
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
        _ => Err(Error::BadCall),
    };
    result.into()
}

/// The window of the program, if it has one.
fn window(process: &Process) -> Result<&Arc<Window>, Error> {
    process.window().ok_or(Error::NoWindow)
}

fn window_info(process: &Process, address: u64) -> Result<u64, Error> {
    let window = window(process)?;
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
            read_pixels(memory, pixels, row as u64 * stride + column as u64, bytes)
        }))
    })?;
    if taken { Ok(0) } else { Err(Error::BadAddress) }
}

/// Copies pixels of a picture that lies at `pixels` in the memory of the program, from the one
/// with the number `first` on.
fn read_pixels(memory: &Memory, pixels: u64, first: u64, bytes: &mut [u8]) -> bool {
    // The address can be any number, and end right behind this picture.
    pixels.checked_add(first * 4).is_some_and(|address| memory.space.read(address, bytes))
}

fn window_draw_part(process: &Process, pixels: u64, [x, y, width, height]: [u64; 4]) -> Result<u64, Error> {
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
            read_pixels(memory, pixels, (row as u64 - y) * width + (column as u64 - x), bytes)
        }))
    })?;
    if taken { Ok(0) } else { Err(Error::BadAddress) }
}

fn window_menu(process: &Process, x: u64, y: u64, items: u64, items_len: u64) -> Result<u64, Error> {
    let window = window(process)?;
    let bytes = bytes_in(process, items, items_len, menu::MAX_ENCODED_BYTES)?;
    let items = menu::decode(&bytes).ok_or(Error::BadArgument)?;
    // The point is a signed number of 32 bits in the low half of each
    // register. The desktop reckons with it, and further out than this is no
    // screen.
    let point = |value: u64| (value as i32).clamp(-(MAX_SIDE as i32), MAX_SIDE as i32);
    window.popup_menu(point(x), point(y), items);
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
    let _turn = process.turn_at_long_data()?;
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
