//! The window of a program, how things are to look, the clipboard, what is
//! carried from one window to another, and telling the user something.

use crate::Plain;

/// The window of a program, as [`crate::call::WINDOW_INFO`] writes it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct WindowInfo {
    /// The number of the window, as the log names it.
    pub id: u32,
    /// Width and height of the client area, in pixels.
    pub width: u32,
    pub height: u32,
    /// The pixel the client area is filled with where the program has not
    /// drawn yet.
    pub background: u32,
    /// How a pixel is laid out: from the lowest byte up, where red begins
    /// and how many bits it has, then the same for green and for blue.
    pub layout: u64,
}

// SAFETY: integers and arrays of them, one behind the other; the test
// `plain_structures_have_no_gaps` adds them up.
unsafe impl Plain for WindowInfo {}

/// What a window is to be like that a program opens while it runs, for
/// [`crate::call::WINDOW_OPEN`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct WindowSpec {
    /// The address of what the title bar is to say. An empty text stands for the
    /// name of the program.
    pub title: u64,
    /// The length of that text.
    pub title_len: u32,
    /// [`window::OPEN_TOOL`] or nothing.
    pub flags: u32,
    /// Width and height of the client area, in pixels. A window is no larger than
    /// the screen has room for.
    pub width: u32,
    pub height: u32,
    /// The smallest client area the program can work with; zeros leave that to the
    /// system.
    pub min_width: u32,
    pub min_height: u32,
}

// SAFETY: as above.
unsafe impl Plain for WindowSpec {}

/// What the user is to choose for a program, for [`crate::call::PICK_FILE`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct PickRequest {
    /// The address of a path: the folder that is shown first. An empty text stands
    /// for the home folder.
    pub folder: u64,
    /// The address of the name that is offered for a file: a name alone. Of a path only
    /// what is behind the last `/` is offered.
    pub name: u64,
    /// The lengths of the two.
    pub folder_len: u32,
    pub name_len: u32,
    /// The window of the program that the panel is to be in front of; zero is its
    /// main window.
    pub window: u32,
    /// [`pick::SAVE`], [`pick::FOLDER`], or neither: a file that is there.
    pub flags: u32,
}

// SAFETY: as above.
unsafe impl Plain for PickRequest {}

/// What the user is to choose, among the flags of a [`PickRequest`].
pub mod pick {
    /// The name for a file that the program is going to write. There may be one of
    /// that name already.
    pub const SAVE: u32 = 1;
    /// A folder.
    pub const FOLDER: u32 = 2;
}

/// How the user wants things to look, as [`crate::call::APPEARANCE`] writes
/// it. More may follow behind these fields one day: a program is given as much
/// of it as it has room for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Appearance {
    /// Another number after every change of anything below.
    pub changes: u32,
    /// How large everything is to be drawn, in quarters: 4 is a pixel of the
    /// screen for one of the program, 5, 6 and 8 are more.
    pub scale: u32,
    /// 1 for light text on dark surfaces, 0 for dark text on light ones.
    pub dark: u32,
    /// The colour that stands out: 0 blue, 1 teal, 2 green, 3 violet, 4 rose,
    /// 5 amber, 6 graphite.
    pub accent: u32,
    /// The tag of the language, such as `en`, in small letters, and zeros
    /// behind it: one at least.
    pub language: [u8; 16],
}

// SAFETY: as above.
unsafe impl Plain for Appearance {}

/// What [`crate::call::WINDOW_SET`] can tell the system.
pub mod window {
    /// Whether the program holds work that would be lost if it ended:
    /// value 1 or 0. The system asks the user before it ends such a program.
    pub const UNSAVED: u64 = 1;
    /// The shape of the pointer over the client area: 0 the arrow, 1 the
    /// bar that marks a place in text, 2 none at all.
    pub const CURSOR: u64 = 2;
    /// What the program does about closing its window; the value is one of
    /// the three below.
    pub const CLOSE: u64 = 3;
    /// Another size for the client area of the window: the width in the
    /// upper half of the value, the height in the lower. The system gives
    /// what fits on the screen and is no smaller than the window may be,
    /// and tells the program with the event that says its window has
    /// another size. A window that fills the screen or a part of it keeps
    /// doing so, and has the size when it stops.
    pub const SIZE: u64 = 4;
    /// What letting go would do with what is carried over the window, at
    /// the place the pointer was last reported at: one of
    /// [`super::drag::NOTHING`], [`super::drag::MOVE`],
    /// [`super::drag::COPY`], [`super::drag::USE`]. The answer of a window
    /// is [`super::drag::NOTHING`] from the moment the pointer comes over
    /// it until the program says otherwise.
    pub const DROP: u64 = 5;
    /// How many pixels of the screen the program draws for one of its own, in
    /// quarters: 4 (as many), 5, 6 or 8 (twice as many each way). From then on
    /// the pictures it hands over are in pixels of the screen; the size of the
    /// window and the places in its events stay in its own.
    pub const SCALE: u64 = 6;
    /// Whether the computer is to stay awake for the program, which plays or
    /// copies something: value 1 or 0. It ends with the window.
    pub const AWAKE: u64 = 7;
    /// Whether the window takes the whole screen: value 1 or 0. It has no title and no
    /// line around it then, and as long as it is in front there is no taskbar. The system tells
    /// the program with the event that says its window has another size, and with 0 the window
    /// goes back to where it stood. Programs of the system only: whoever has the whole
    /// screen could make the user believe that it is the system that asks for his password.
    pub const FULL_SCREEN: u64 = 8;

    /// The program wants to be asked to close, the way the close button of
    /// the window asks it.
    pub const CLOSE_REQUEST: u64 = 1;
    /// The program is asking the user what to do with unsaved work.
    pub const CLOSE_PROMPTING: u64 = 2;
    /// The user decided to keep the window open.
    pub const CLOSE_DECLINED: u64 = 3;

    /// Among the flags of a [`super::WindowSpec`]: the window is a tool of the one
    /// that the program has from its start. It has no button on the taskbar, stays
    /// in front of that window, and leaves the screen with it.
    pub const OPEN_TOOL: u32 = 1;

    /// Windows a program can have open at the same time, the one from its start
    /// among them.
    pub const MAX_WINDOWS: usize = 8;
    /// Values that can wait in a window at the same time after
    /// [`crate::call::WINDOW_POST`].
    pub const MAX_POSTED: usize = 32;
}

/// What has happened to a window: the first of the numbers
/// [`crate::call::WINDOW_EVENT`] writes. Those from 1 to 16 are in the
/// `duffos-gfx` crate (`window.rs`), which says what the others stand for.
/// Later ones are given out here, so that no two are the same. A program
/// passes over an event with a number it does not know.
pub mod event {
    /// The user has changed how things are to look, which
    /// [`crate::call::APPEARANCE`] tells: the program draws everything again.
    pub const APPEARANCE: u32 = 17;
    /// A thread of the program has something to say to the one that looks
    /// after the window: the value it passed to
    /// [`crate::call::WINDOW_POST`], its lower half in the second of the six
    /// numbers and its upper half in the last.
    pub const POSTED: u32 = 18;
    /// The user pressed a key for the program that plays something. The second
    /// number says which: 1 for play and pause, 2 for the next one, 3 for the one
    /// before, 4 for stop.
    pub const MEDIA: u32 = 19;
}

/// What the clipboard can hold.
pub mod clipboard {
    pub const EMPTY: u64 = 0;
    pub const TEXT: u64 = 1;
    /// Files and folders that were copied: pasting copies them.
    pub const FILES_COPIED: u64 = 2;
    /// Files and folders that were cut: pasting moves them.
    pub const FILES_CUT: u64 = 3;

    /// The most the clipboard takes, in bytes.
    pub const MAX_BYTES: usize = 1 << 20;
}

/// What is carried from one window to another with the mouse, and what a
/// window says letting go over it would do.
pub mod drag {
    /// Nothing is carried, as far as the program that asks may know.
    pub const NONE: u64 = 0;
    /// Text is carried.
    pub const TEXT: u64 = 1;
    /// Files and folders are carried: their paths, each ended by a zero
    /// byte.
    pub const FILES: u64 = 2;

    /// The window takes nothing at this place.
    pub const NOTHING: u64 = 0;
    /// Letting go moves the things here.
    pub const MOVE: u64 = 1;
    /// Letting go copies them here.
    pub const COPY: u64 = 2;
    /// Letting go has the window do something with them that leaves them
    /// where they are: open them, write down their names.
    pub const USE: u64 = 3;

    /// The most that is carried, in bytes.
    pub const MAX_BYTES: usize = 64 * 1024;
    /// The longest label the system shows beside the pointer, in bytes.
    pub const MAX_LABEL: usize = 96;
}

/// Telling the user something in a corner of the screen: how much it matters,
/// which is what [`crate::call::NOTIFY`] is told beside the words.
pub mod notify {
    /// Good to know. It leaves the screen by itself after a while, and stays
    /// in the list of what happened.
    pub const INFO: u64 = 0;
    /// Something needs attention. It leaves the screen like the one above.
    pub const WARNING: u64 = 1;
    /// Something is wrong: it stays on the screen until the user answers it.
    pub const PROBLEM: u64 = 2;

    /// The longest text, title and line break included, and the longest
    /// argument, in bytes.
    pub const MAX_BYTES: usize = 600;
}

/// A screen, as [`crate::call::SCREENS`] writes it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct ScreenRecord {
    /// What [`crate::call::SCREEN_SET`] knows it by.
    pub number: u32,
    /// [`screen::LIVE`] or nothing.
    pub flags: u32,
    /// Where its upper left corner is beside the others, in pixels.
    pub x: i32,
    pub y: i32,
    /// Its size now, in pixels.
    pub width: u32,
    pub height: u32,
}

// SAFETY: as above.
unsafe impl Plain for ScreenRecord {}

/// What a [`ScreenRecord`] says in its flags.
pub mod screen {
    /// The size can be changed at once.
    pub const LIVE: u32 = 1 << 0;
}
