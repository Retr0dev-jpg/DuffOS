//! What DuffOS shows before there is a desktop: the choices of a start, in the text
//! console of the firmware.
//!
//! The kernel shows them when somebody asks for them, and so does the boot manager,
//! which has more of them. Both do it while the firmware still runs the computer. Its
//! console is a poor one, but every computer has it, it needs no driver, and where the
//! firmware has a serial port it is there as well.
//!
//! * [`choices`]: what there is to choose, in words,
//! * [`notices`]: what is said about it,
//! * [`menu`]: the list, how it is drawn and what the keys do, over any [`menu::Console`],
//! * [`console`]: the one of the firmware,
//! * [`words`]: the same in the language of the user,
//! * [`files`]: how the firmware reads the files that say which one that is.
//!
//! Nothing here needs a heap: the kernel has none that early.

#![cfg_attr(not(test), no_std)]

pub mod choices;
pub mod console;
pub mod files;
pub mod menu;
pub mod notices;
pub mod words;
