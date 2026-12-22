//! The numbers of the system calls. Arguments are listed in the order of
//! the registers; "text" and "bytes" stand for a pointer and a length.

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
