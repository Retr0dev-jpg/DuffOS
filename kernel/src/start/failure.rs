//! Test builds only: a new version that does not get to the desktop, in one of the ways
//! there are, or that gets there and cannot say so. Which one it is the file with the
//! options says (`boot-options` in a scenario): `fails=die`, `fails=stall`, `fails=early`,
//! `fails=hang-early`, `fails=panic`, `fails=hang`, `fails=hang-late`, `fails=hang-system` or
//! `fails=note`.
//!
//! The version before is not such a build, and passes over the word.

use duffos_bootui::files;
use duffos_fs::block::BlockError;
use uefi::boot;

use crate::arch::{cpu, percpu};
use crate::boot::origin::OPTIONS_PATH;
use crate::gui::desktop;
use crate::klog::log_warn;
use crate::sync::InitCell;
use crate::task;

/// What a start does instead of going on.
#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    /// The processor gives up before there is a line in the log, as with a kernel that
    /// was damaged or was made for another computer.
    Die,
    /// Nothing happens any more before there is a line in the log, but the firmware
    /// still looks after the computer.
    Stall,
    /// A panic when the kernel has only just taken over the computer: it has no memory of
    /// its own yet, no clock and no disk.
    Early,
    /// The start does not go on from the moment before the disks are looked at.
    HangEarly,
    /// A panic, once the volume of the system is there.
    Panic,
    /// The start does not go on from there.
    Hang,
    /// The desktop shows itself, and stands still from then on.
    HangLate,
    /// The desktop comes and goes on, but the task that looks after the system stands still.
    HangSystem,
    /// The desktop comes, but the disk refuses to write that into the boot record.
    Note,
}

const WAYS: [(&str, How); 9] = [
    ("fails=die", How::Die),
    ("fails=stall", How::Stall),
    ("fails=early", How::Early),
    ("fails=hang-early", How::HangEarly),
    ("fails=panic", How::Panic),
    ("fails=hang", How::Hang),
    ("fails=hang-late", How::HangLate),
    ("fails=hang-system", How::HangSystem),
    ("fails=note", How::Note),
];

static HOW: InitCell<How> = InitCell::new();

/// Finds out how this start is to fail, and does it if that is to be at once.
pub fn fail_before_the_first_line() {
    /// The file is a line that a scenario has written.
    const MOST_BYTES: usize = 256;
    let mut text = [0; MOST_BYTES];
    let mut length = 0;
    let mut take = |piece: &[u8]| {
        for (into, byte) in text[length..].iter_mut().zip(piece) {
            *into = *byte;
            length += 1;
        }
    };
    let read = files::own_volume().map(|volume| files::read_pieces(volume, OPTIONS_PATH, MOST_BYTES, &mut take));
    let text = str::from_utf8(&text[..length]).unwrap_or_default();
    let how = WAYS.into_iter().find(|(word, _)| text.split_whitespace().any(|found| found == *word));
    let (Some(Ok(true)), Some((_, how))) = (read, how) else {
        return;
    };
    let _ = HOW.set(how);
    match how {
        How::Die => cpu::triple_fault(),
        How::Stall => loop {
            boot::stall(core::time::Duration::from_secs(1));
        },
        How::Early | How::HangEarly | How::Panic | How::Hang | How::HangLate | How::HangSystem | How::Note => {}
    }
}

/// Fails right after the firmware was left.
pub fn fail_early() {
    if HOW.get() == Some(&How::Early) {
        panic!("this start was told to fail with an early panic");
    }
}

/// Fails before any disk was looked at, so there is no volume yet and no place for a report.
pub fn fail_before_the_volume() {
    if HOW.get() == Some(&How::HangEarly) {
        stand_still();
    }
}

/// Fails between the volume of the system and the desktop.
pub fn fail_before_the_desktop() {
    match HOW.get() {
        Some(How::Panic) => panic!("this start was told to fail with a panic"),
        Some(How::Hang) => stand_still(),
        _ => {}
    }
}

/// Fails in the task of the desktop, which has just shown itself.
pub fn fail_after_the_desktop() {
    // A processor that takes no interrupt any more would not do: the next program that ends stops the
    // kernel then.
    if HOW.get() == Some(&How::HangLate) {
        wait_for_ever();
    }
}

/// Fails in the task that looks after the system, once the desktop is there.
pub fn fail_behind_the_desktop() {
    if HOW.get() == Some(&How::HangSystem) && desktop::is_showing() {
        wait_for_ever();
    }
}

/// Waits for something that never comes, and everybody else goes on.
fn wait_for_ever() -> ! {
    log_warn!("This start was told to go no further");
    loop {
        task::wait();
    }
}

/// Nothing goes on from here.
fn stand_still() -> ! {
    log_warn!("This start was told to go no further");
    if percpu::running_count() > 1 {
        // The harder case: this processor takes no interrupt any more either, and
        // another one has to notice.
        cpu::disable_interrupts();
    }
    loop {
        cpu::pause();
    }
}

/// What the disk says when a good start is to be written into the boot record.
pub fn answer_to_the_note() -> Result<(), BlockError> {
    if HOW.get() == Some(&How::Note) { Err(BlockError::DeviceError) } else { Ok(()) }
}
