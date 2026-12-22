//! The font files of the volume, for what the kernel draws.
//!
//! The kernel has the letters of Western Europe built in. Others need the
//! font file ([`font`]), and what the kernel draws can have them: the title
//! of a window with the name of a file, the text of a menu, a line of the
//! log on the screen. It must not read a file while it draws, though: it
//! draws with locks held and on the panic screen, and a disk that takes its
//! time would hold up the mouse pointer. So the drawing only notes that a
//! file is needed; the task that looks after the system reads it, and then
//! the desktop is painted again. Until then the letters are `?`.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicUsize, Ordering};

use super::{desktop, font};
use crate::fs;
use crate::klog::{log_ok, log_warn};

/// The heights whose files are needed, with one bit for each of
/// [`font::HEIGHTS`].
static WANTED: AtomicUsize = AtomicUsize::new(0);

/// Has the drawing say here which files it needs.
pub fn set_up() {
    font::on_missing(|height| {
        if let Some(index) = font::HEIGHTS.iter().position(|&known| known == height) {
            WANTED.fetch_or(1 << index, Ordering::AcqRel);
        }
    });
}

/// Whether something was drawn that needs a file which was not read yet.
pub fn are_wanted() -> bool {
    WANTED.load(Ordering::Acquire) != 0
}

/// Reads the files that are needed and has the desktop painted again. Each
/// is read once, also if that goes wrong: the letters stay `?` then.
pub fn read_wanted() {
    let wanted = WANTED.swap(0, Ordering::AcqRel);
    for (index, &height) in font::HEIGHTS.iter().enumerate() {
        if wanted & (1 << index) == 0 || font::is_settled(height) {
            continue;
        }
        let path = font::file_of(height);
        let (file, trouble) = match read(&path) {
            Ok(file) => (Some(file), String::from("it is not a font file, or not whole")),
            Err(trouble) => (None, trouble),
        };
        match font::give(height, file) {
            Some(face) => {
                log_ok!("Read font file {path} ({} characters, {} KiB)", face.characters(), face.bytes().div_ceil(1024));
                desktop::paint_again();
            }
            None => log_warn!("Font file {path} — {trouble}; characters that are not built in are shown as \"?\""),
        }
    }
}

fn read(path: &str) -> Result<Vec<u8>, String> {
    let found = fs::metadata(path).map_err(|error| error.to_string())?;
    if found.size > font::MAX_FILE_BYTES as u64 {
        return Err(format!(
            "it has {} KiB, and a font file has {} KiB at most",
            found.size.div_ceil(1024),
            font::MAX_FILE_BYTES / 1024
        ));
    }
    let mut file = Vec::new();
    // Without the letters the system goes on; without memory for something
    // else it might not.
    file.try_reserve_exact(found.size as usize)
        .map_err(|_| String::from("there is no memory for it"))?;
    file.resize(found.size as usize, 0);
    let mut length = 0;
    while length < file.len() {
        match fs::read_at(path, length as u64, &mut file[length..]).map_err(|error| error.to_string())? {
            0 => break,
            count => length += count,
        }
    }
    file.truncate(length);
    Ok(file)
}
