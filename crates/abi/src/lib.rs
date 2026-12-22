//! The contract between the DuffOS kernel and the programs.
//!
//! Both sides are built from this one source: the kernel, which answers the
//! system calls, and the SDK, which makes them. It holds nothing but
//! numbers and plain structures.
//!
//! # How a program calls the kernel
//!
//! A system call is the software interrupt [`SYSCALL_VECTOR`]. The number of
//! the call ([`call`]) is in `rax`, up to six arguments are in `rdi`, `rsi`,
//! `rdx`, `r10`, `r8` and `r9`. The answer comes back in `rax`; every other
//! register is as it was. An answer that is not negative is the result; a
//! negative one is an [`Error`] with its sign turned ([`decode`]).
//!
//! Text is a pointer and a length, in UTF-8, never ended by a zero. The
//! kernel checks every pointer and every length against the memory of the
//! program that passed it before it reads or writes there.
//!
//! # Where a program lives
//!
//! Every program has an address space of its own. Its part of it is
//! [`layout::USER_BASE`] to [`layout::USER_END`]; everything else belongs to
//! the kernel and cannot be reached from a program. An executable is linked
//! to run at [`layout::IMAGE_BASE`].
//!
//! # The promise
//!
//! *A program that ran on DuffOS 0.7 runs on every later one*, as the file it
//! is, without being built again. What that asks of whoever changes this
//! crate:
//!
//! * A number is never given a second meaning: not that of a call, of an
//!   error, of a flag or of anything else that is named here. What an
//!   argument means, and how a structure is laid out, never changes.
//!   Something that has to be different is a new call, with a new number,
//!   and the old one stays beside it.
//! * The structures that are here are frozen. One that may have to grow says
//!   how: the program names how much room it has, the kernel fills no more
//!   than that and answers how long the whole is.
//! * What a call does not look at has to be zero, so that it can be given a
//!   meaning later. The SDK passes zeros; a new call answers
//!   [`Error::BadArgument`] to anything else. (The calls of version 1 look
//!   the other way, and stay so.)
//! * A limit may be raised and is never lowered.
//! * What is added is added with the version it came with: a line in the
//!   tables of [`contract`], which say what the contract holds and since
//!   when. A test holds them against a text file for each version, and those
//!   files are never edited.
//!
//! The note of an executable names the version the program was built against,
//! and the kernel starts the programs of [`ABI_OLDEST`] to [`ABI_VERSION`].
//! Programs as they were released with earlier versions of the system lie in
//! `tests/frozen`, and a scenario starts them on every new one.
//!
//! The promise is about what this crate says, and about the events, menus
//! and icons that cross the border as the `duffos-gfx` crate writes them. How
//! things look, the words of the log and what the registry holds are not
//! part of it.

#![no_std]

pub mod contract;

/// The version of this contract. It goes up by one with every release of the
/// system that adds something to it; an executable names the version it was
/// built against. Between two releases, what is added waits in the tables of
/// [`contract`] under the number of the next version, and this number is
/// raised once, when the release is made.
pub const ABI_VERSION: u32 = 1;

/// The oldest version of this contract that the kernel still keeps: it starts
/// programs that were built against this one and every later one, up to its
/// own ([`ABI_VERSION`]).
pub const ABI_OLDEST: u32 = 1;

/// The interrupt a program raises to call the kernel.
pub const SYSCALL_VECTOR: u8 = 0x80;

/// The address space of a program.
pub mod layout {
    /// Size of a page.
    pub const PAGE_SIZE: u64 = 4096;
    /// First address that belongs to a program.
    pub const USER_BASE: u64 = 0x0000_4000_0000_0000;
    /// First address above the part of a program.
    pub const USER_END: u64 = 0x0000_8000_0000_0000;
    /// Where the first segment of an executable is linked to.
    pub const IMAGE_BASE: u64 = USER_BASE + 0x40_0000;
    /// Where the memory starts that a program asks for while it runs
    /// ([`super::call::MEMORY_MAP`]). The kernel chooses the addresses.
    pub const HEAP_BASE: u64 = 0x0000_5000_0000_0000;
    /// First address above the stack. The stack grows down from here; below
    /// its last page lies a page that is never mapped.
    pub const STACK_TOP: u64 = 0x0000_7000_0000_0000;
    /// Size of the stack of a program.
    pub const STACK_BYTES: u64 = 256 * 1024;
}

/// The note inside an executable that says that it is a DuffOS program.
/// Its contents are text, `key = value` on each line; the key `abi` names
/// the [`ABI_VERSION`] the program was built against.
pub mod note {
    /// The name of the note, with the zero byte that ends it.
    pub const NAME: &[u8] = b"DuffOS\0";
    /// The type of the note.
    pub const TYPE: u32 = 1;
}

/// The numbers of the system calls. Arguments are listed in the order of
/// the registers; "text" and "bytes" stand for a pointer and a length.
pub mod call {
    /// `(code)`: ends the program. Does not return.
    pub const EXIT: u64 = 0;
    /// `(bytes)`: writes to the output of the program. Answers the number of
    /// bytes taken, which is all of them unless the program is being ended.
    pub const WRITE: u64 = 1;
    /// `()`: milliseconds since the system started.
    pub const UPTIME: u64 = 2;
    /// `(*mut DateTime)`: the date and the time of the clock of the computer.
    pub const CLOCK: u64 = 3;
    /// `(milliseconds)`: gives the processor up for at least this long.
    pub const SLEEP: u64 = 4;
    /// `()`: lets the other tasks run that are ready.
    pub const YIELD: u64 = 5;
    /// `(bytes)`: asks for memory, filled with zeros. Answers its address;
    /// the size is rounded up to whole pages.
    pub const MEMORY_MAP: u64 = 6;
    /// `(address, bytes)`: gives memory back that [`MEMORY_MAP`] handed out.
    pub const MEMORY_UNMAP: u64 = 7;
    /// `(*mut MemoryInfo)`: how much memory the program has and may have.
    pub const MEMORY_INFO: u64 = 8;

    /// `(text path, bytes buffer)`: lists a folder as a row of
    /// [`super::DirEntry`] records. Answers the number of bytes the whole
    /// listing takes; if that is more than the buffer holds, nothing useful
    /// was written and the call is to be made again with a larger one.
    pub const FS_LIST: u64 = 16;
    /// `(text path, bytes buffer)`: describes one file or folder as a single
    /// [`super::DirEntry`] record, with the name as it is stored.
    pub const FS_METADATA: u64 = 17;
    /// `(*mut VolumeInfo)`: the size of the volume and what is free on it.
    pub const FS_INFO: u64 = 18;
    /// `(text path, offset, bytes buffer)`: reads from a file. Answers the
    /// number of bytes read, less than asked for only at the end of the file.
    pub const FS_READ: u64 = 19;
    /// `(text path, bytes data, mode)`: writes a file; the mode is
    /// [`super::WRITE_REPLACE`] or [`super::WRITE_APPEND`].
    pub const FS_WRITE: u64 = 20;
    /// `(text path)`: makes an empty folder.
    pub const FS_CREATE_DIR: u64 = 21;
    /// `(text path)`: removes a file or an empty folder.
    pub const FS_REMOVE: u64 = 22;
    /// `(text from, text to)`: gives a file or folder another name or place.
    pub const FS_RENAME: u64 = 23;
    /// `(bytes buffer)`: the words that go with the last error of this
    /// program, where an error has some: a damaged volume says what is
    /// damaged, and [`SPAWN`] says in a sentence why the program was not
    /// started. Answers their length.
    pub const ERROR_DETAIL: u64 = 24;
    /// `(bytes buffer)`: the folder of the program, from which paths are
    /// read that do not begin at the root. Answers the length of its path;
    /// if that is more than the buffer holds, nothing useful was written.
    pub const FOLDER: u64 = 25;
    /// `(text path)`: makes another folder the folder of the program. A
    /// program starts in the folder of the one that started it.
    pub const SET_FOLDER: u64 = 26;
    /// `()`: a number that changes whenever what is on the volume may have
    /// changed: a program that shows a folder reads it again when the
    /// number is another one than the last time.
    pub const FS_GENERATION: u64 = 27;

    /// `(text path, bytes arguments, flags)`: starts a program. Answers its
    /// number. The arguments are texts, each ended by a zero byte. The flags
    /// are [`super::SPAWN_CAPTURE`] and [`super::SPAWN_DETACHED`].
    pub const SPAWN: u64 = 32;
    /// `(program, milliseconds, *mut ExitInfo)`: waits until a program that
    /// this one started has ended, at most this long ([`super::FOREVER`]:
    /// without a limit).
    pub const WAIT: u64 = 33;
    /// `(program, bytes buffer, milliseconds)`: reads what a program that
    /// this one started with [`super::SPAWN_CAPTURE`] has written. Answers
    /// the number of bytes, zero if nothing came in time, and
    /// [`super::Error::Ended`] once the program is over and all was read.
    pub const OUTPUT_READ: u64 = 34;
    /// `(program)`: ends a program.
    pub const KILL: u64 = 35;

    /// `(text key, bytes buffer)`: reads a value of the registry, written
    /// the way the registry writes it in its files: `yes`, `42`, `Mist`,
    /// `"two words"`, `[first, second]`. Answers the length of that text; if
    /// that is more than the buffer holds, nothing useful was written.
    /// [`super::Error::NotFound`] if nothing is stored at the key.
    pub const REGISTRY_READ: u64 = 48;
    /// `(text key, text value)`: stores a value, written the same way.
    /// Answers 1 if that changed something and 0 if the key held this value
    /// already. A program may change what lies under `apps/<its id>/`, a
    /// program of the system every key. An error of the file system says
    /// that the value is in use and could not be written to the disk.
    pub const REGISTRY_WRITE: u64 = 49;
    /// `(text key)`: takes a value away. Answers 1 if there was one, 0 if
    /// not.
    pub const REGISTRY_REMOVE: u64 = 50;
    /// `(text key, bytes buffer)`: lists what is stored at or below a key
    /// (everything, for an empty text), one line `key = value` for each
    /// value, in the order of the keys. Answers the length of the listing;
    /// if that is more than the buffer holds, nothing useful was written.
    pub const REGISTRY_LIST: u64 = 51;
    /// `(text key, count, milliseconds)`: waits until something at or below
    /// a key has changed after the change with this count, at most this
    /// long ([`super::FOREVER`]: without a limit). Answers the count of the
    /// last change to the registry, to wait from the next time;
    /// [`super::Error::TimedOut`] if nothing changed in time. A count of
    /// zero stands for the start of the system.
    pub const REGISTRY_WATCH: u64 = 52;

    // Windows. A program whose note has a line `window = <width>x<height>`
    // is given a window of that size when it starts, and loses it when it
    // ends. The calls below fail with [`super::Error::NoWindow`] for a
    // program that has none. (`window = desktop` asks for the background
    // of the screen in place of a window; the system gives it to one
    // program of its own.)

    /// `(*mut WindowInfo)`: the window of the program as it is now.
    pub const WINDOW_INFO: u64 = 64;
    /// `(text title)`: changes what the title bar says.
    pub const WINDOW_SET_TITLE: u64 = 65;
    /// `(what, value)`: tells the system something about the window; `what`
    /// is one of [`super::window`].
    pub const WINDOW_SET: u64 = 66;
    /// `(*mut [u8; 24], milliseconds)`: takes the next thing that happened
    /// to the window, waiting at most this long for it
    /// ([`super::FOREVER`]: without a limit). It is written as six numbers
    /// of 32 bits; what they stand for is in the `duffos-gfx` crate.
    /// [`super::Error::TimedOut`] if nothing happened in time.
    pub const WINDOW_EVENT: u64 = 67;
    /// `(*const u32 pixels, stride, x, y, width, height)`: shows a part of
    /// what the program has drawn. `pixels` is the top-left corner of a
    /// picture of the whole client area, `stride` pixels in each row; the
    /// rectangle named is copied into the window. Pixels are laid out as
    /// [`super::WindowInfo::layout`] says. What lies outside the client
    /// area as it is at this moment is left out.
    pub const WINDOW_DRAW: u64 = 68;
    /// `(x, y, bytes items)`: asks the desktop to show a menu at this point
    /// of the client area. The items are written as the `duffos-gfx` crate
    /// writes them. What the user chose arrives as an event.
    pub const WINDOW_MENU: u64 = 69;
    /// `()`: whether the user asked the program to stop what it is doing:
    /// 1 if Ctrl+C waits among the events (it is taken out, with everything
    /// typed before it) or the window is to be closed, 0 if not.
    pub const WINDOW_INTERRUPT: u64 = 70;
    /// `(*const u32 pixels, x, y, width, height)`: shows a part of what
    /// the program has drawn, like [`WINDOW_DRAW`], from a picture that is
    /// only as large as that part: `pixels` is the top-left corner of the
    /// rectangle itself, `width` pixels in each row. For a program that
    /// keeps no picture of its whole client area.
    pub const WINDOW_DRAW_PART: u64 = 71;

    /// `()`: what the clipboard holds, one of [`super::clipboard`].
    pub const CLIPBOARD_KIND: u64 = 72;
    /// `(bytes buffer)`: reads the clipboard: its text, or the paths of its
    /// files and folders, each ended by a zero byte. Answers the length; if
    /// that is more than the buffer holds, nothing useful was written.
    pub const CLIPBOARD_READ: u64 = 73;
    /// `(kind, bytes)`: puts text, or the paths of files and folders (each
    /// ended by a zero byte), on the clipboard; with
    /// [`super::clipboard::EMPTY`], empties it. Text of more than
    /// [`super::clipboard::MAX_BYTES`] bytes is refused with
    /// [`super::Error::BadArgument`], and the clipboard stays as it is.
    pub const CLIPBOARD_WRITE: u64 = 74;

    /// `(kind, bytes, icon, text label)`: begins to carry something from
    /// the window of the program to wherever the user lets go of it: text
    /// ([`super::drag::TEXT`]), or the paths of files and folders, each
    /// ended by a zero byte ([`super::drag::FILES`]). `icon` is the number
    /// of the picture the system shows beside the pointer, `label` the one
    /// line it shows with it. The system takes the call only while the
    /// user holds the left button of the mouse down in the window of the
    /// program: a drag is begun by the user's hand. From then on the
    /// window hears no more of the mouse for this hold; the event that
    /// says how the drag ended stands for the release. More than
    /// [`super::drag::MAX_BYTES`] bytes are refused with
    /// [`super::Error::BadArgument`], a call while the button is not held
    /// there with [`super::Error::NotAllowed`].
    pub const DRAG_BEGIN: u64 = 75;
    /// `()`: what is carried over the window of the program, or was let go
    /// on it: one of [`super::drag::NONE`], [`super::drag::TEXT`],
    /// [`super::drag::FILES`]. A program over whose window nothing is
    /// carried is told [`super::drag::NONE`]: it cannot watch what is
    /// dragged elsewhere.
    pub const DRAG_KIND: u64 = 76;
    /// `(bytes buffer)`: reads what is carried over the window of the
    /// program, or was let go on it, as [`CLIPBOARD_READ`] reads the
    /// clipboard. Answers the length; if that is more than the buffer
    /// holds, nothing useful was written.
    pub const DRAG_READ: u64 = 77;

    /// `(*mut SystemInfo)`: what the system is and how much memory it has.
    pub const SYSTEM_INFO: u64 = 80;
    /// `(bytes buffer)`: programs of the system only: reads the log of the
    /// kernel, one message on each line. Answers the length; if that is
    /// more than the buffer holds, nothing useful was written.
    pub const LOG_READ: u64 = 81;
    /// `(action)`: programs of the system only: asks for the system to be
    /// restarted or turned off; the action is one of [`super::power`]. The
    /// programs are told to end, as with the buttons of the Menu.
    pub const POWER_REQUEST: u64 = 82;
    /// `()`: whether the system is being restarted or turned off: 1 or 0.
    /// The user can call that off when a program holds unsaved work.
    pub const POWER_STATE: u64 = 83;
    /// `(*mut [u32; 2] sizes, entries)`: the sizes the screen can be given
    /// at the next start, width and height of each in pixels, the smallest
    /// first. Answers how many there are; if that is more than `entries`,
    /// only the first `entries` were written.
    pub const SCREEN_SIZES: u64 = 84;
    /// `(width, height)`: the size the screen would have after the next
    /// start if this size were set; 0 and 0 stand for leaving the choice
    /// to the system. Answers the width in the upper and the height in the
    /// lower 32 bits, or 0 if there is no screen. The answer is the rule
    /// the boot follows, so a size that the firmware does not offer is
    /// answered with the one that would be used in its place.
    pub const SCREEN_CHOICE: u64 = 85;
    /// `(bytes buffer)`: programs of the system only: what runs. Writes a
    /// [`super::TaskList`] and behind it one [`super::TaskRecord`] for each
    /// program and each task of the kernel: the programs with a window in
    /// the order they were started in, then those without one, then the
    /// tasks of the kernel. Answers how many bytes that takes; if it is
    /// more than the buffer holds, nothing useful was written.
    pub const TASK_LIST: u64 = 86;
    /// `(program)`: programs of the system only: ends the program with
    /// this number because the user wants it ended. A program with a
    /// window that still takes what happens to that window is told to end,
    /// and ended if it has not a few seconds later; every other program is
    /// ended at once. Nobody is asked about work that is not saved: that
    /// is for the caller to do first.
    pub const PROGRAM_END: u64 = 87;
    /// `(window)`: brings the window with this number to the front. A
    /// program of the system may name any window, every other program only
    /// its own.
    pub const WINDOW_RAISE: u64 = 88;
    /// `(program, bytes buffer)`: programs of the system only: the picture
    /// that stands for the program with this number, as the note of its
    /// file names or describes it. Answers how many bytes that text takes;
    /// if it is more than the buffer holds, nothing useful was written.
    /// [`super::Error::NotFound`] for a program without a window.
    pub const PROGRAM_ICON: u64 = 89;
    /// `(level, text line)`: programs of the system only: adds a line to
    /// the log of the kernel; the level is one of [`super::log`]. That is
    /// how the Installer leaves a line for everything it installs.
    pub const LOG_WRITE: u64 = 90;
    /// `(bytes buffer)`: what the program was to open when it was started
    /// again while its one window was there (the event `Again` of its
    /// window says that this happened). Answers how many bytes the text
    /// takes, 0 if there is none; if it is more than the buffer holds,
    /// nothing was written and the text stays to be asked for again.
    pub const WINDOW_ASKED: u64 = 91;

    /// `(text line)`: test builds of the system only: writes a line to the
    /// serial port, where the automated tests read what a program shows.
    /// Every other build answers [`super::Error::BadCall`];
    /// [`super::START_TEST`] says which kind of build it is.
    pub const TEST_LINE: u64 = 96;
    /// `(what, ...)`: test builds of the system only, and there programs of
    /// the system only: brings the kernel down in a chosen way, or prepares
    /// it for a test; `what` is one of [`super::test`]. Every other build
    /// answers [`super::Error::BadCall`]; [`super::START_CRASH_TEST`] says
    /// which kind of build it is.
    pub const TEST_KERNEL: u64 = 97;

    // The calls for the network. One that waits (for a name, an answer, a
    // connection, bytes) takes the longest it may wait, in milliseconds,
    // and answers [`super::Error::TimedOut`] after that. It ends early,
    // with [`super::Error::Interrupted`], when its program is being ended,
    // and for a program with a window also when Ctrl+C or a request to
    // close the window waits among its events (which stay there).

    /// `(buffer for a NetInfo)`: the state of the network: the adapter,
    /// the cable, the address and who gave it, what went over the cable.
    pub const NET_INFO: u64 = 104;
    /// `(what)`: programs of the system only: asks the DHCP server for the
    /// address anew, or gives the address back; `what` is one of
    /// [`super::net`]. [`super::Error::NotAllowed`] where the address is
    /// set by hand.
    pub const NET_CONTROL: u64 = 105;
    /// `(text name, buffer, addresses it holds, milliseconds)`: asks the
    /// name servers for the addresses of a name, four bytes each. A name
    /// that is an address already is answered without asking. Answers how
    /// many addresses were written.
    pub const NET_RESOLVE: u64 = 106;
    /// `(address, number, milliseconds, buffer for a PingReply)`: sends one
    /// echo request to an address, given as its four bytes in a number
    /// with the first one highest, and waits for the answer. `number`
    /// tells the requests of one series apart.
    pub const NET_PING: u64 = 107;
    /// `(bytes buffer)`: the machines on the cable the system has heard
    /// from, as [`super::NeighbourRecord`]s. Answers how many bytes they
    /// take; if that is more than the buffer holds, nothing was written.
    pub const NET_NEIGHBOURS: u64 = 108;
    /// `(bytes buffer)`: programs of the system only: every socket and
    /// whose it is, as [`super::SocketRecord`]s. Answers like
    /// [`NET_NEIGHBOURS`].
    pub const NET_SOCKETS: u64 = 109;

    /// `(kind)`: opens a socket; the kind is [`super::net::TCP`] or
    /// [`super::net::UDP`]. Answers its number, which the other calls take.
    /// A program can have [`super::net::MAX_SOCKETS`] of them; all are
    /// closed when it ends.
    pub const SOCKET_OPEN: u64 = 112;
    /// `(socket, port)`: UDP: takes a port to receive on; zero for any
    /// free one. Answers the port.
    pub const SOCKET_BIND: u64 = 113;
    /// `(socket, address, port, milliseconds)`: TCP: connects to a port of
    /// a machine and waits until the connection stands.
    pub const SOCKET_CONNECT: u64 = 114;
    /// `(socket, port)`: TCP: waits on a port for one machine to connect.
    /// The socket then is that connection; after it has ended, the socket
    /// can listen again.
    pub const SOCKET_LISTEN: u64 = 115;
    /// `(socket, milliseconds, buffer for an Endpoint)`: TCP: waits until a
    /// machine has connected to a listening socket, and says which.
    pub const SOCKET_ACCEPT: u64 = 116;
    /// `(socket, bytes, milliseconds, address, port)`: sends. TCP: answers
    /// how many of the bytes were taken, at least one; address and port
    /// are not looked at. UDP: sends the bytes as one datagram to the
    /// address and port, [`super::net::MAX_DATAGRAM`] at most.
    pub const SOCKET_SEND: u64 = 117;
    /// `(socket, bytes buffer, milliseconds, buffer for an Endpoint or
    /// zero)`: receives, and answers how many bytes were written. TCP:
    /// zero says the other side has ended the connection and everything
    /// was read. UDP: one datagram, cut if the buffer is too small, and
    /// where it came from.
    pub const SOCKET_RECEIVE: u64 = 118;
    /// `(socket)`: closes a socket. A TCP connection is ended in good
    /// order; what was sent before still goes out.
    pub const SOCKET_CLOSE: u64 = 119;
}

/// Numbers of the calls of the network.
pub mod net {
    /// For [`super::call::NET_CONTROL`]: ask the DHCP server anew.
    pub const RENEW: u64 = 1;
    /// For [`super::call::NET_CONTROL`]: give the address back.
    pub const RELEASE: u64 = 2;

    /// A socket for a connection (TCP).
    pub const TCP: u64 = 1;
    /// A socket for datagrams (UDP).
    pub const UDP: u64 = 2;
    /// Not a socket of a program: an echo request that waits for its
    /// answer. Only in a [`super::SocketRecord`].
    pub const PING: u64 = 3;

    /// How many sockets a program can have.
    pub const MAX_SOCKETS: usize = 8;
    /// The most bytes one datagram carries.
    pub const MAX_DATAGRAM: usize = 1472;
    /// The most addresses [`super::call::NET_RESOLVE`] gives for a name.
    pub const MAX_ADDRESSES: usize = 4;
    /// The bytes an echo request carries.
    pub const PING_BYTES: usize = 32;

    /// What a [`super::SocketRecord`] says its socket is doing.
    pub mod state {
        /// Open, and nothing more.
        pub const IDLE: u8 = 0;
        /// Waiting for a machine to connect.
        pub const LISTENING: u8 = 1;
        /// Connecting.
        pub const CONNECTING: u8 = 2;
        /// Connected.
        pub const CONNECTED: u8 = 3;
        /// Ending the connection.
        pub const CLOSING: u8 = 4;
        /// UDP: has a port to receive on.
        pub const BOUND: u8 = 5;
    }

    /// Flags of a [`super::NetInfo`].
    pub const LINK_UP: u8 = 1 << 0;
    pub const FULL_DUPLEX: u8 = 1 << 1;
    pub const HAS_ADDRESS: u8 = 1 << 2;
    pub const HAS_GATEWAY: u8 = 1 << 3;
    pub const HAS_DHCP_SERVER: u8 = 1 << 4;
    /// The address is asked for from a DHCP server, not set by hand.
    pub const AUTOMATIC: u8 = 1 << 5;
    /// The address was given back; none is asked for until it is renewed.
    pub const RELEASED: u8 = 1 << 6;

    /// The clock of a [`super::NetInfo`]: the time from the network is
    /// switched off, no server has answered yet, or it is set.
    pub const CLOCK_OFF: u32 = 0;
    pub const CLOCK_WAITING: u32 = 1;
    pub const CLOCK_SET: u32 = 2;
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
}

/// What a line of [`call::LOG_WRITE`] is.
pub mod log {
    /// Something worth knowing.
    pub const INFO: u64 = 0;
    /// Something was done.
    pub const OK: u64 = 1;
    /// Something needs attention.
    pub const WARN: u64 = 2;
}

/// What [`call::POWER_REQUEST`] can ask for.
pub mod power {
    pub const RESTART: u64 = 1;
    pub const POWER_OFF: u64 = 2;
}

/// What [`call::TEST_KERNEL`] can do.
pub mod test {
    /// `()`: a panic in the kernel's own code.
    pub const PANIC: u64 = 1;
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
}

/// What [`call::WINDOW_SET`] can tell the system.
pub mod window {
    /// Whether the program holds work that would be lost if it ended:
    /// value 1 or 0. The system asks the user before it ends such a program.
    pub const UNSAVED: u64 = 1;
    /// The shape of the pointer over the client area: 0 the arrow, 1 the
    /// bar that marks a place in text.
    pub const CURSOR: u64 = 2;
    /// What the program does about closing its window; the value is one of
    /// the three below.
    pub const CLOSE: u64 = 3;
    /// Another size for the client area of the window: the width in the
    /// upper half of the value, the height in the lower. The system gives
    /// what fits on the screen and is no smaller than the window may be,
    /// and tells the program with the event that says its window has
    /// another size. A window that fills the screen keeps doing so, and
    /// has the size when it stops.
    pub const SIZE: u64 = 4;
    /// What letting go would do with what is carried over the window, at
    /// the place the pointer was last reported at: one of
    /// [`super::drag::NOTHING`], [`super::drag::MOVE`],
    /// [`super::drag::COPY`], [`super::drag::USE`]. The answer of a window
    /// is [`super::drag::NOTHING`] from the moment the pointer comes over
    /// it until the program says otherwise.
    pub const DROP: u64 = 5;

    /// The program wants to be asked to close, the way the close button of
    /// the window asks it.
    pub const CLOSE_REQUEST: u64 = 1;
    /// The program is asking the user what to do with unsaved work.
    pub const CLOSE_PROMPTING: u64 = 2;
    /// The user decided to keep the window open.
    pub const CLOSE_DECLINED: u64 = 3;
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

/// [`call::FS_WRITE`]: make the file, or replace all it holds.
pub const WRITE_REPLACE: u64 = 0;
/// [`call::FS_WRITE`]: make the file, or add to its end.
pub const WRITE_APPEND: u64 = 1;

/// [`call::SPAWN`]: keep what the new program writes for the one that
/// started it, to be read with [`call::OUTPUT_READ`].
pub const SPAWN_CAPTURE: u64 = 1 << 0;
/// [`call::SPAWN`]: start the program and let go of it at once. It cannot
/// be waited for, and it does not end with the program that started it.
pub const SPAWN_DETACHED: u64 = 1 << 1;

/// A time limit that never runs out.
pub const FOREVER: u64 = u64::MAX;

/// Why a system call did not do what it was asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Error {
    /// There is no call with this number.
    BadCall = 1,
    /// A pointer or a length does not lie in memory the program may use
    /// that way.
    BadAddress = 2,
    /// A text is not valid UTF-8.
    BadText = 3,
    /// An argument has a value the call cannot work with.
    BadArgument = 4,
    /// There is no memory left, or the program has all it may have.
    NoMemory = 5,
    /// The program may not do this.
    NotAllowed = 6,
    /// The program is being ended; the call was cut short.
    Interrupted = 7,
    /// The time limit ran out.
    TimedOut = 8,
    /// It is over: the program that was asked about has ended and there is
    /// nothing more to read.
    Ended = 9,
    /// There is no such program, or it is not one this program started.
    NoSuchProgram = 10,
    /// The file is not a program the system can start.
    NotAProgram = 11,
    /// No more programs can be started right now.
    TooManyPrograms = 12,
    /// The program has no window.
    NoWindow = 13,
    /// No more windows can be opened right now.
    TooManyWindows = 14,

    // Files. The first fifteen mirror the errors of the file system.
    NotFound = 32,
    NotAFolder = 33,
    IsAFolder = 34,
    AlreadyExists = 35,
    FolderNotEmpty = 36,
    InvalidName = 37,
    NameTooLong = 38,
    RootFolder = 39,
    IntoItself = 40,
    NoSpace = 41,
    FileTooLarge = 42,
    /// The volume is damaged; [`call::ERROR_DETAIL`] says how.
    Corrupt = 43,
    /// The volume is of a kind the system cannot use; [`call::ERROR_DETAIL`]
    /// says why.
    Unsupported = 44,
    NotMounted = 45,
    DiskOutOfRange = 46,
    DiskDeviceError = 47,
    DiskTimeout = 48,
    DiskRemoved = 49,

    // The registry.
    /// The text is not a key of the registry.
    BadKey = 64,
    /// The text is not a value the registry can hold.
    BadValue = 65,
    /// The branch of the registry holds as many values as a branch can.
    BranchFull = 66,

    // The network.
    /// There is no adapter, no cable, or no address yet.
    NoNetwork = 80,
    /// The name servers know no machine of that name.
    NameNotKnown = 81,
    /// No name server is known to ask.
    NoNameServer = 82,
    /// The other machine does not take connections on that port.
    Refused = 83,
    /// The connection is over: the other side has ended it, or it broke.
    ConnectionClosed = 84,
    /// Another socket has the port.
    PortInUse = 85,
    /// The program has as many sockets as a program can have, or the
    /// system as many as it can.
    TooManySockets = 86,
    /// The program has no socket of that number.
    NoSuchSocket = 87,
    /// The socket is not connected, or not in the state the call needs.
    NotConnected = 88,

    /// A code this version of the contract does not know.
    Unknown = 0xFFFF,
}

impl Error {
    /// The error with the given code.
    pub const fn from_code(code: u32) -> Self {
        match code {
            1 => Error::BadCall,
            2 => Error::BadAddress,
            3 => Error::BadText,
            4 => Error::BadArgument,
            5 => Error::NoMemory,
            6 => Error::NotAllowed,
            7 => Error::Interrupted,
            8 => Error::TimedOut,
            9 => Error::Ended,
            10 => Error::NoSuchProgram,
            11 => Error::NotAProgram,
            12 => Error::TooManyPrograms,
            13 => Error::NoWindow,
            14 => Error::TooManyWindows,
            32 => Error::NotFound,
            33 => Error::NotAFolder,
            34 => Error::IsAFolder,
            35 => Error::AlreadyExists,
            36 => Error::FolderNotEmpty,
            37 => Error::InvalidName,
            38 => Error::NameTooLong,
            39 => Error::RootFolder,
            40 => Error::IntoItself,
            41 => Error::NoSpace,
            42 => Error::FileTooLarge,
            43 => Error::Corrupt,
            44 => Error::Unsupported,
            45 => Error::NotMounted,
            46 => Error::DiskOutOfRange,
            47 => Error::DiskDeviceError,
            48 => Error::DiskTimeout,
            49 => Error::DiskRemoved,
            64 => Error::BadKey,
            65 => Error::BadValue,
            66 => Error::BranchFull,
            80 => Error::NoNetwork,
            81 => Error::NameNotKnown,
            82 => Error::NoNameServer,
            83 => Error::Refused,
            84 => Error::ConnectionClosed,
            85 => Error::PortInUse,
            86 => Error::TooManySockets,
            87 => Error::NoSuchSocket,
            88 => Error::NotConnected,
            _ => Error::Unknown,
        }
    }

    /// What the register holds that answers a failed call.
    pub const fn to_answer(self) -> u64 {
        (-(self as u32 as i64)) as u64
    }

    /// The error in a few words, for a message to the user.
    pub const fn message(self) -> &'static str {
        match self {
            Error::BadCall => "the system has no such call",
            Error::BadAddress => "the memory named is not the program's to use",
            Error::BadText => "the text is not valid UTF-8",
            Error::BadArgument => "a value makes no sense here",
            Error::NoMemory => "not enough memory",
            Error::NotAllowed => "not allowed",
            Error::Interrupted => "the program is being ended",
            Error::TimedOut => "it took too long",
            Error::Ended => "it has ended",
            Error::NoSuchProgram => "no such program",
            Error::NotAProgram => "not a program the system can start",
            Error::TooManyPrograms => "too many programs are running",
            Error::NoWindow => "the program has no window",
            Error::TooManyWindows => "too many windows are open",
            Error::NotFound => "no such file or folder",
            Error::NotAFolder => "not a folder",
            Error::IsAFolder => "is a folder",
            Error::AlreadyExists => "already exists",
            Error::FolderNotEmpty => "folder is not empty",
            Error::InvalidName => "invalid name",
            Error::NameTooLong => "name is too long",
            Error::RootFolder => "not possible for the root folder",
            Error::IntoItself => "a folder cannot be moved into itself",
            Error::NoSpace => "no space left",
            Error::FileTooLarge => "file would be larger than 4 GiB",
            Error::Corrupt => "file system is damaged",
            Error::Unsupported => "unsupported volume",
            Error::NotMounted => "no file system is mounted",
            Error::DiskOutOfRange => "disk error (access outside of the device)",
            Error::DiskDeviceError => "disk error (device reported an error)",
            Error::DiskTimeout => "disk error (device did not respond)",
            Error::DiskRemoved => "disk error (device is no longer connected)",
            Error::BadKey => "not a key of the registry",
            Error::BadValue => "not a value the registry can hold",
            Error::BranchFull => "the branch of the registry is full",
            Error::NoNetwork => "the network is not connected",
            Error::NameNotKnown => "no computer of that name is known",
            Error::NoNameServer => "no name server is known to ask",
            Error::Refused => "the other computer refused the connection",
            Error::ConnectionClosed => "the connection is closed",
            Error::PortInUse => "the port is in use",
            Error::TooManySockets => "too many connections are open",
            Error::NoSuchSocket => "no such connection",
            Error::NotConnected => "not connected",
            Error::Unknown => "an error this program does not know",
        }
    }
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.message())
    }
}

/// Reads the answer of a system call: the result, or the error.
pub const fn decode(answer: u64) -> Result<u64, Error> {
    let signed = answer as i64;
    if signed >= 0 {
        Ok(answer)
    } else if signed >= -0xFFFF {
        Err(Error::from_code((-signed) as u32))
    } else {
        Err(Error::Unknown)
    }
}

/// What the kernel hands a program when it starts: `rdi` points at this.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct StartInfo {
    /// [`ABI_VERSION`] of the kernel.
    pub abi: u32,
    /// The number of the program, which no other program had since boot.
    pub program: u32,
    /// [`START_SYSTEM`] and others.
    pub flags: u64,
    /// The arguments: texts in UTF-8, each ended by a zero byte.
    pub arguments: u64,
    /// Length of all arguments together, zero bytes included.
    pub arguments_len: u64,
    /// The path the program was started from.
    pub path: u64,
    pub path_len: u64,
}

/// [`StartInfo::flags`]: the program was started from the folder of the
/// system's own programs and may do what only those may.
pub const START_SYSTEM: u64 = 1 << 0;
/// [`StartInfo::flags`]: the system is a test build, in which
/// [`call::TEST_LINE`] works.
pub const START_TEST: u64 = 1 << 1;
/// [`StartInfo::flags`]: the system is a test build, in which
/// [`call::TEST_KERNEL`] works.
pub const START_CRASH_TEST: u64 = 1 << 2;

/// A date and a time of day.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct DateTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    /// Not zero if the clock could be read.
    pub valid: u8,
}

/// How much memory a program has.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct MemoryInfo {
    /// Bytes mapped for the program right now: its image, its stack and what
    /// it asked for.
    pub used: u64,
    /// The most it may have.
    pub limit: u64,
}

/// One entry of a folder, as [`call::FS_LIST`] and [`call::FS_METADATA`]
/// write it: this header, then the name in UTF-8, then zero bytes up to the
/// next multiple of eight.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct DirEntry {
    /// Size in bytes; zero for a folder.
    pub size: u64,
    /// When it was last changed; `valid` is zero if nothing is recorded.
    pub modified: DateTime,
    /// [`ENTRY_FOLDER`].
    pub flags: u32,
    /// Length of the name that follows, in bytes.
    pub name_len: u32,
}

/// [`DirEntry::flags`]: the entry is a folder.
pub const ENTRY_FOLDER: u32 = 1 << 0;

impl DirEntry {
    /// Bytes of the header.
    pub const HEADER: usize = core::mem::size_of::<DirEntry>();

    /// Bytes one record takes for a name of this length.
    pub const fn record_len(name_len: usize) -> usize {
        Self::HEADER + name_len.div_ceil(8) * 8
    }
}

/// The volume, as [`call::FS_INFO`] writes it.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct VolumeInfo {
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub cluster_bytes: u32,
    /// Length of the label, in bytes.
    pub label_len: u32,
    pub label: [u8; 32],
}

/// The window of a program, as [`call::WINDOW_INFO`] writes it.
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

/// What the system is, as [`call::SYSTEM_INFO`] writes it.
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

/// How a program came to its end; see [`ExitInfo::kind`].
pub mod ended {
    /// It ended by itself; `code` is what it passed to [`super::call::EXIT`].
    pub const EXITED: u32 = 0;
    /// The system ended it because it did something it may not do; `reason`
    /// says what.
    pub const FAULTED: u32 = 1;
    /// It was ended from outside.
    pub const KILLED: u32 = 2;
}

/// The end of a program, as [`call::WAIT`] writes it.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct ExitInfo {
    /// One of [`ended`].
    pub kind: u32,
    pub code: i32,
    /// Length of the reason, in bytes.
    pub reason_len: u32,
    pub reserved: u32,
    /// What the program did, in words, if the system ended it.
    pub reason: [u8; 160],
}

impl ExitInfo {
    /// The reason as text.
    pub fn reason(&self) -> &str {
        let len = (self.reason_len as usize).min(self.reason.len());
        core::str::from_utf8(&self.reason[..len]).unwrap_or("")
    }
}

/// The exit code of a program that ended because its own code panicked.
pub const EXIT_PANIC: i32 = 101;

/// What stands at the beginning of what [`call::TASK_LIST`] writes.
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

/// A program or a task of the kernel, as [`call::TASK_LIST`] tells of it.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct TaskRecord {
    /// How long it has had the processor since it began, on the clock of
    /// [`TaskList::now`].
    pub cpu_time: u64,
    /// The memory of a program, in bytes: what it was loaded into and what
    /// it has asked for since. Zero for a task of the kernel.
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
    /// of the program's own, which [`call::PROGRAM_ICON`] describes.
    pub icon: u32,
    /// Length of the name that follows, in bytes.
    pub name_len: u32,
    /// What the user sees it called: the title of its window, the name of
    /// the program, or the name of the task.
    pub name: [u8; TaskRecord::NAME_BYTES],
}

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

/// The state of the network, as [`call::NET_INFO`] writes it.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct NetInfo {
    /// What went over the cable since the system started.
    pub sent_frames: u64,
    pub sent_bytes: u64,
    pub received_frames: u64,
    pub received_bytes: u64,
    /// Frames that could not be taken or sent.
    pub dropped: u64,
    /// How far the network has come: 0 no adapter, 1 no cable, 2 no
    /// address, 3 connected.
    pub state: u32,
    /// Who gave the address: 0 nobody, 1 a DHCP server, 2 the user.
    pub source: u32,
    /// Megabits a second.
    pub speed: u32,
    /// How long the address was given for, and how much of that is left,
    /// in seconds; zero where that does not apply.
    pub lease: u32,
    pub lease_left: u32,
    /// One of [`net::CLOCK_OFF`], [`net::CLOCK_WAITING`], [`net::CLOCK_SET`].
    pub clock: u32,
    /// How long ago the clock was set, in seconds.
    pub clock_seconds_ago: u32,
    /// What the clock shows ahead of UTC, in minutes.
    pub clock_zone_minutes: i32,
    /// Lengths of the three texts at the end, in bytes.
    pub adapter_len: u32,
    pub place_len: u32,
    pub name_len: u32,
    /// How many of `dns` are name servers.
    pub dns_count: u32,
    pub address: [u8; 4],
    pub gateway: [u8; 4],
    pub dhcp_server: [u8; 4],
    /// The server the clock was set from.
    pub clock_server: [u8; 4],
    pub dns: [[u8; 4]; 3],
    /// The address of the adapter.
    pub mac: [u8; 6],
    /// The mask, as the number of bits it leaves standing.
    pub prefix: u8,
    /// Flags of [`net`]: [`net::LINK_UP`] and the ones after it.
    pub flags: u8,
    /// What the adapter is.
    pub adapter: [u8; 48],
    /// Where the adapter is on the PCI bus.
    pub place: [u8; 12],
    /// The name of the computer.
    pub name: [u8; 64],
}

impl NetInfo {
    /// A record with nothing in it: no adapter.
    pub const fn empty() -> Self {
        Self {
            sent_frames: 0,
            sent_bytes: 0,
            received_frames: 0,
            received_bytes: 0,
            dropped: 0,
            state: 0,
            source: 0,
            speed: 0,
            lease: 0,
            lease_left: 0,
            clock: 0,
            clock_seconds_ago: 0,
            clock_zone_minutes: 0,
            adapter_len: 0,
            place_len: 0,
            name_len: 0,
            dns_count: 0,
            address: [0; 4],
            gateway: [0; 4],
            dhcp_server: [0; 4],
            clock_server: [0; 4],
            dns: [[0; 4]; 3],
            mac: [0; 6],
            prefix: 0,
            flags: 0,
            adapter: [0; 48],
            place: [0; 12],
            name: [0; 64],
        }
    }

    fn text(field: &[u8], len: u32) -> &str {
        let len = (len as usize).min(field.len());
        core::str::from_utf8(&field[..len]).unwrap_or("")
    }

    /// What the adapter is, as text.
    pub fn adapter(&self) -> &str {
        Self::text(&self.adapter, self.adapter_len)
    }

    /// Where the adapter is, as text.
    pub fn place(&self) -> &str {
        Self::text(&self.place, self.place_len)
    }

    /// The name of the computer.
    pub fn name(&self) -> &str {
        Self::text(&self.name, self.name_len)
    }

    /// Puts the three texts into the record, each cut where its field ends.
    pub fn set_texts(&mut self, adapter: &str, place: &str, name: &str) {
        self.adapter_len = SystemInfo::put_text(&mut self.adapter, adapter);
        self.place_len = SystemInfo::put_text(&mut self.place, place);
        self.name_len = SystemInfo::put_text(&mut self.name, name);
    }
}

/// A machine and a port of it, as the calls for sockets write it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Endpoint {
    pub address: [u8; 4],
    pub port: u16,
    pub reserved: u16,
}

/// The answer to an echo request, as [`call::NET_PING`] writes it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct PingReply {
    /// How long the answer took, in millionths of a second.
    pub micros: u32,
    /// How many more routers the answer could have passed.
    pub ttl: u32,
    /// How many bytes came back.
    pub bytes: u32,
    /// Who answered.
    pub from: [u8; 4],
}

/// A machine on the cable, as [`call::NET_NEIGHBOURS`] tells of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct NeighbourRecord {
    pub address: [u8; 4],
    /// The address of its adapter.
    pub mac: [u8; 6],
    pub reserved: [u8; 2],
    /// How long ago the system last heard from it, in seconds.
    pub age_seconds: u32,
}

/// A socket, as [`call::NET_SOCKETS`] tells of it.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct SocketRecord {
    /// The number of the program it belongs to; zero for the system.
    pub program: u32,
    pub local_port: u16,
    /// Zero where there is no other end.
    pub remote_port: u16,
    pub local: [u8; 4],
    pub remote: [u8; 4],
    /// [`net::TCP`], [`net::UDP`] or [`net::PING`].
    pub kind: u8,
    /// One of [`net::state`].
    pub state: u8,
    /// Length of the name that follows, in bytes.
    pub name_len: u8,
    pub reserved: u8,
    /// What the program is called.
    pub name: [u8; SocketRecord::NAME_BYTES],
}

impl SocketRecord {
    /// The longest name a record holds, in bytes; a longer one is cut.
    pub const NAME_BYTES: usize = 28;

    /// A record with nothing in it, for the kernel to fill.
    pub const fn empty() -> Self {
        Self {
            program: 0,
            local_port: 0,
            remote_port: 0,
            local: [0; 4],
            remote: [0; 4],
            kind: 0,
            state: 0,
            name_len: 0,
            reserved: 0,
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
        self.name_len = SystemInfo::put_text(&mut self.name, name) as u8;
    }
}

/// Marks the structures of this contract that are nothing but their bytes:
/// laid out as declared, without gaps between the fields, and sound whatever
/// the bytes are. They cross the border between kernel and program as such.
///
/// # Safety
///
/// The type is `repr(C)`, holds only integers and arrays of integers, and
/// its size is the sum of the sizes of its fields.
pub unsafe trait Plain: Copy + Sized {}

// SAFETY: see the declarations above; the test `plain_structures_have_no_gaps`
// adds the fields up.
unsafe impl Plain for StartInfo {}
// SAFETY: as above.
unsafe impl Plain for DateTime {}
// SAFETY: as above.
unsafe impl Plain for MemoryInfo {}
// SAFETY: as above.
unsafe impl Plain for DirEntry {}
// SAFETY: as above.
unsafe impl Plain for VolumeInfo {}
// SAFETY: as above.
unsafe impl Plain for ExitInfo {}
// SAFETY: as above.
unsafe impl Plain for WindowInfo {}
// SAFETY: as above.
unsafe impl Plain for SystemInfo {}
// SAFETY: as above.
unsafe impl Plain for TaskList {}
// SAFETY: as above.
unsafe impl Plain for TaskRecord {}
// SAFETY: as above.
unsafe impl Plain for NetInfo {}
// SAFETY: as above.
unsafe impl Plain for Endpoint {}
// SAFETY: as above.
unsafe impl Plain for PingReply {}
// SAFETY: as above.
unsafe impl Plain for NeighbourRecord {}
// SAFETY: as above.
unsafe impl Plain for SocketRecord {}

/// The bytes of a structure of the contract, as they cross the border.
pub fn bytes_of<T: Plain>(value: &T) -> &[u8] {
    // SAFETY: a `Plain` type has no gaps, so every one of its bytes is
    // initialized, and the slice covers exactly the value it borrows.
    unsafe { core::slice::from_raw_parts((value as *const T).cast::<u8>(), core::mem::size_of::<T>()) }
}

/// Reads a structure of the contract from the bytes that crossed the
/// border. `None` if there are too few of them.
pub fn from_bytes<T: Plain>(bytes: &[u8]) -> Option<T> {
    if bytes.len() < core::mem::size_of::<T>() {
        return None;
    }
    // SAFETY: there are enough bytes, a `Plain` type is sound for any of
    // them, and the read does not rely on how they are aligned.
    Some(unsafe { bytes.as_ptr().cast::<T>().read_unaligned() })
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;

    #[test]
    fn answers_carry_results_and_errors() {
        assert_eq!(decode(0), Ok(0));
        assert_eq!(decode(4096), Ok(4096));
        assert_eq!(decode(Error::BadAddress.to_answer()), Err(Error::BadAddress));
        assert_eq!(decode(Error::DiskRemoved.to_answer()), Err(Error::DiskRemoved));
        // The highest address a program can be handed is far from negative.
        assert_eq!(decode(layout::USER_END - 1), Ok(layout::USER_END - 1));
        assert_eq!(decode(u64::MAX - 0x1_0000), Err(Error::Unknown));
    }

    #[test]
    fn every_error_has_its_own_code_and_words() {
        for code in 0..256u32 {
            let error = Error::from_code(code);
            if error != Error::Unknown {
                assert_eq!(error as u32, code);
                assert!(!error.message().is_empty());
            }
        }
        assert_eq!(Error::from_code(0), Error::Unknown);
    }

    #[test]
    fn the_layout_is_in_order() {
        use layout::*;
        const { assert!(USER_BASE < IMAGE_BASE && IMAGE_BASE < HEAP_BASE) };
        const { assert!(HEAP_BASE < STACK_TOP - STACK_BYTES && STACK_TOP < USER_END) };
        // The part of a program is whole entries of the table that maps
        // 512 GiB each, in both paging modes.
        assert_eq!(USER_BASE % (1 << 39), 0);
        assert_eq!(USER_END % (1 << 39), 0);
        assert_eq!(IMAGE_BASE % PAGE_SIZE, 0);
    }

    #[test]
    fn records_are_laid_out_as_documented() {
        assert_eq!(core::mem::size_of::<DateTime>(), 8);
        assert_eq!(DirEntry::HEADER, 24);
        assert_eq!(DirEntry::record_len(0), 24);
        assert_eq!(DirEntry::record_len(1), 32);
        assert_eq!(DirEntry::record_len(8), 32);
        assert_eq!(core::mem::size_of::<ExitInfo>(), 176);
        assert_eq!(core::mem::size_of::<StartInfo>(), 48);
    }

    #[test]
    fn plain_structures_have_no_gaps() {
        use core::mem::size_of;
        assert_eq!(size_of::<StartInfo>(), 2 * 4 + 5 * 8);
        assert_eq!(size_of::<DateTime>(), 2 + 6);
        assert_eq!(size_of::<MemoryInfo>(), 2 * 8);
        assert_eq!(size_of::<DirEntry>(), 8 + size_of::<DateTime>() + 2 * 4);
        assert_eq!(size_of::<VolumeInfo>(), 2 * 8 + 2 * 4 + 32);
        assert_eq!(size_of::<ExitInfo>(), 4 * 4 + 160);
        assert_eq!(size_of::<WindowInfo>(), 4 * 4 + 8);
        assert_eq!(size_of::<SystemInfo>(), 2 * 8 + 6 * 4 + 32 + 64);
        assert_eq!(size_of::<TaskList>(), 8 + 2 * 4);
        assert_eq!(size_of::<TaskRecord>(), 2 * 8 + 7 * 4 + TaskRecord::NAME_BYTES);
        assert_eq!(size_of::<NetInfo>(), 5 * 8 + 12 * 4 + 4 * 4 + 3 * 4 + 6 + 2 + 48 + 12 + 64);
        assert_eq!(size_of::<Endpoint>(), 4 + 2 * 2);
        assert_eq!(size_of::<PingReply>(), 3 * 4 + 4);
        assert_eq!(size_of::<NeighbourRecord>(), 4 + 6 + 2 + 4);
        assert_eq!(size_of::<SocketRecord>(), 4 + 2 * 2 + 2 * 4 + 4 + SocketRecord::NAME_BYTES);
    }

    #[test]
    fn structures_cross_the_border_as_bytes() {
        let entry = DirEntry {
            size: 0x0102_0304_0506_0708,
            modified: DateTime { year: 2026, month: 12, day: 7, hour: 9, minute: 30, second: 15, valid: 1 },
            flags: ENTRY_FOLDER,
            name_len: 5,
        };
        let bytes = bytes_of(&entry);
        assert_eq!(bytes.len(), DirEntry::HEADER);
        assert_eq!(bytes[0], 0x08);
        // Read back from a place that is not aligned for the structure.
        let mut shifted = [0u8; DirEntry::HEADER + 1];
        shifted[1..].copy_from_slice(bytes);
        let back: DirEntry = from_bytes(&shifted[1..]).unwrap();
        assert_eq!(back.size, entry.size);
        assert_eq!(back.modified, entry.modified);
        assert_eq!(back.name_len, 5);
        assert!(from_bytes::<DirEntry>(&bytes[1..]).is_none());
    }
}
