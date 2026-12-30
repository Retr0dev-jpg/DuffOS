//! The numbers of the system calls. Arguments are listed in the order of
//! the registers; "text" and "bytes" stand for a pointer and a length.
//!
//! A call that stands under the next version of the contract in the tables of
//! [`crate::contract`] is planned. Its number is given out, so that nobody
//! else takes it. A system in which it is not built yet answers
//! [`crate::Error::BadCall`], and until that version is released, what it
//! takes and answers may still change.
//!
//! The numbers come in groups of sixteen, and the kernel has a file for each
//! group (`kernel/src/user/syscall`). What a group has left over is for what
//! its area needs later.

/// `(code)`: ends the program. Does not return.
pub const EXIT: u64 = 0;
/// `(bytes)`: writes to the output of the program, which is what its handle 1
/// stands for. Answers the number of bytes taken, which is all of them unless the
/// program is being ended. If that handle is a file or a pipe, it is as with
/// [`HANDLE_WRITE`].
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
/// started. Answers their length. What goes with an error of a file is
/// English, and the program finds its translation; the sentence of [`SPAWN`]
/// and what goes with an error of the firmware are in the language of the user
/// already.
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
/// [`super::Error::Ended`] once the program is over and all was read. What others that
/// were given its output ([`PROGRAM_START`]) write there after its end is lost.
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
/// `(bytes buffer)`: puts the settings back to what a new system has, those of the
/// computer and those of whoever uses it, but for the programs that are installed, the
/// language, the keyboard and the time zone. Nothing is deleted: writes the folders to the
/// buffer that have the files as they were, one on each line, and answers the length of
/// that. The buffer has room for 1024 bytes at least. Needs an administrator, like
/// everything that is not the user's alone ([`ELEVATE`]).
pub const REGISTRY_RESET: u64 = 53;

// Windows. A program whose note has a line `window = <width>x<height>`
// is given a window of that size when it starts, and loses it when it
// ends. The calls below fail with [`super::Error::NoWindow`] for a
// program that has none. (`window = desktop` asks for the background
// of the screen in place of a window; the system gives it to one
// program of its own.)
//
// A program can open more windows ([`WINDOW_OPEN`]). The calls whose names begin
// with `WINDOW_` and `DRAG_` are about one window, and since version 2 of the
// contract the upper half of `rax` says about which: its number, or zero for the
// one the program has from its start, its main window. A number that is not that
// of a window of the program is [`super::Error::NoWindow`]. In every other call,
// and in those that name a window among their arguments or none at all
// ([`WINDOW_RAISE`], [`WINDOW_ASKED`], [`WINDOW_OPEN`], [`WINDOW_EVENT_ANY`]),
// something in the upper half is [`super::Error::BadCall`].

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
/// at the next start, or at once ([`SCREENS`] says whether), width and height of each in
/// pixels, the smallest first. Answers how many there are; if that is more than `entries`,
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
/// nothing was written and the text stays to be asked for again. Each
/// event has a text of its own, and the calls answer them in the same order.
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
// close the window waits among the events of its main window (which stay
// there).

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
/// [`super::net::UDP`], with [`super::net::BOTH`] for a program that knows
/// addresses of sixteen bytes. Answers its number, which the other calls take.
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
/// `(socket, milliseconds)`: TCP: waits until the other side has everything
/// that was sent. [`SOCKET_SEND`] answers as soon as there is room for the
/// bytes on this computer, and a connection that was closed gives the other side
/// five seconds to take what is left. [`super::Error::TimedOut`] if it does not
/// have all of it within that time, [`super::Error::ConnectionClosed`] if the
/// connection ended before.
pub const SOCKET_FLUSH: u64 = 120;

// Random numbers, universal time, the state of the system, libraries,
// and more about programs.

/// `(bytes buffer)`: fills the buffer with random numbers that nobody can
/// guess, [`crate::random::MAX_BYTES`] at most; more is answered with
/// [`crate::Error::BadArgument`]. Soon after the start of the system it can
/// wait until there is enough to make them from, for three seconds at most.
/// If there still is not, it answers [`crate::Error::TimedOut`] and writes
/// nothing: what could be guessed is not handed out as if it could not.
pub const RANDOM: u64 = 128;
/// `()`: the seconds since the beginning of 1970 in universal time, whatever
/// zone the clock of the computer is set to. That is what a time server has
/// said, if one has; otherwise the clock of the computer without the zone that
/// is set, and where none is set, what this clock shows is taken for universal
/// time. Answers [`crate::Error::NotOffered`] if the clock cannot be read.
pub const CLOCK_UTC: u64 = 129;
/// `(bytes buffer)`: how much the system has to do: a
/// [`crate::SystemState`]. Writes as much of the record as the buffer holds
/// and answers how long the whole is.
pub const SYSTEM_STATE: u64 = 130;
/// `(text name, version)`: puts a library that programs share into the
/// memory of this one, whose table is of the version named or a later one.
/// Answers the address of that table ([`crate::LibraryHead`]), and the same address when
/// it is asked for again. The library stays until the program ends.
/// [`crate::Error::NotFound`] if there is no such library, and
/// [`crate::Error::WrongVersion`] if it is older.
pub const LIBRARY_OPEN: u64 = 131;
/// `(program, level)`: programs of the system only: how urgent the program
/// with this number is, beside the others.
pub const PROGRAM_LEVEL: u64 = 132;
/// `(address of a record, its length)`: starts a program like [`SPAWN`], and
/// says more about it: its folder, its environment, and which handles of this
/// program it gets as its input, its output and the place for its errors. The record is a
/// [`super::StartRecord`]. Answers its number, or zero for a program with one window at most
/// that was to be let go of and runs already: its window was brought to the front.
pub const PROGRAM_START: u64 = 133;
/// `(bytes buffer)`: the environment the program was started with, texts of
/// the form `NAME=value`, each ended by a zero byte. Whoever starts a program with [`SPAWN`]
/// hands his own on. Answers their length; if that is more than the buffer holds, nothing
/// useful was written.
pub const PROGRAM_ENVIRONMENT: u64 = 134;
/// `(address of a DateTime)`: programs of the system only: sets the clock of
/// the computer to this date and time of day, which are those of the place it
/// stands in. The field `valid` says nothing here. Answers
/// [`crate::Error::NotAllowed`] while the clock goes by the time from the
/// network, [`crate::Error::BadArgument`] for a date there is not or a year
/// outside of 2000 to 2099, and [`crate::Error::NotOffered`] if the computer has
/// no clock that keeps what it is told.
pub const CLOCK_SET: u64 = 135;

// Threads: several tasks in the memory of one program. The one a program
// starts with has the number 1.

/// `(address of a [super::ThreadSpec], its length)`: starts a thread. The record
/// says where it begins, what it is given, and how large its stack is. Answers its
/// number. [`super::Error::TooManyThreads`] if the program has
/// [`super::thread::MAX_THREADS`] already, or the system has no room for another task.
pub const THREAD_START: u64 = 144;
/// `(value)`: ends the thread that makes the call. Does not return. With the
/// last thread the program ends, with code 0.
pub const THREAD_EXIT: u64 = 145;
/// `(thread, milliseconds)`: waits until a thread has ended and answers the
/// value it passed to [`THREAD_EXIT`]. [`super::Error::NotFound`] if there is
/// no such thread, if somebody has asked for its value already, or if nobody is
/// going to ([`THREAD_DETACH`]). A thread cannot wait for itself.
pub const THREAD_JOIN: u64 = 146;
/// `(thread)`: lets go of a thread: nobody is going to ask for its value. That can
/// be said once for each.
pub const THREAD_DETACH: u64 = 147;
/// `(address)`: where the segment register `fs` points for the thread that
/// makes the call: the place for what it has for itself. An address in the part of
/// the program, or 0, which is what the first thread begins with.
pub const THREAD_BASE: u64 = 148;
/// `(thread, level)`: how urgent a thread is; zero stands for the one that
/// makes the call. Answers the level it had. Any program may choose between
/// ordinary and less than that, a program of the system also more.
pub const THREAD_LEVEL: u64 = 149;
/// `(address, expected, milliseconds)`: waits until [`FUTEX_WAKE`] is called
/// for this address, unless the number of 32 bits there is another one than
/// expected. The address is a multiple of 4. Answers 0 if it was woken, 1 if the
/// number was another one. Whoever is woken looks at the number again: there may
/// have been another reason.
pub const FUTEX_WAIT: u64 = 150;
/// `(address, count)`: wakes threads of the program that wait at this
/// address, so many at most. Answers how many.
pub const FUTEX_WAKE: u64 = 151;

// Volumes, and more about files.

/// `(text path)`: comes back when every change that was made so far on the
/// volume with this path is on the medium itself.
pub const FS_SYNC: u64 = 160;
/// `(text from, text to)`: like [`FS_RENAME`], but a file that has the name
/// already is replaced: there is no moment at which neither of the two is
/// there. Its owner and its rights stay, so the program must be allowed to read
/// what it puts there.
pub const FS_REPLACE: u64 = 161;
/// `(text path, bytes buffer)`: the volume with this path, as the record that
/// [`VOLUME_LIST`] writes of it.
pub const FS_VOLUME: u64 = 162;
/// `(text path, owner, mode)`: whose a file or folder is, and who may read
/// and change it. For each of the two [`super::access::KEEP`] leaves it as it
/// is; the mode is made of the bits there. Answers what was there before: the
/// owner in the upper, the mode in the lower 32 bits. The mode is for the owner
/// to change, or for an administrator, the owner for an administrator. It is
/// [`super::Error::Unsupported`] where a volume has no place for it, as FAT32,
/// and where it does not count, as on a stick.
pub const FS_ACCESS: u64 = 163;
/// `(text path, *const DateTime)`: changes when a file or folder is said to have
/// been changed last. A volume may know fewer times than there are: FAT32 has
/// the years from 1980 on, and every second one of the seconds.
/// [`super::Error::BadArgument`] if there is no such time.
pub const FS_SET_TIME: u64 = 164;
/// `(text path, bytes buffer, *mut u64 why)`: like [`FS_LIST`], but where a part of the
/// folder is damaged, or the disk cannot read a part of it, the rest is listed. `why` is
/// zero if that is everything, or else the number of the error that says why there may be
/// more ([`ERROR_DETAIL`] has its words). [`FS_LIST`] answers that error and nothing else.
pub const FS_LIST_READABLE: u64 = 165;
/// `(text path)`: a number that changes whenever what is at this path may
/// have changed: the contents of a file, what is right in a folder, or that
/// something is there at all. What happens further down in a folder does not
/// count. Whoever may read what is there may ask. A program that shows a
/// folder asks before it reads it, and again when [`FS_GENERATION`] says that
/// something has changed somewhere.
pub const FS_CHANGES: u64 = 167;
/// `(bytes buffer)`: the volumes the system knows, a record for each, its own
/// one first. Answers how many bytes they take; if that is more than the
/// buffer holds, nothing useful was written.
pub const VOLUME_LIST: u64 = 168;
/// `(what, volume)`: 1 opens a volume, 2 gets it ready to be taken out, 3
/// looks for damage on it, 4 repairs it, 5 has the system ask the user for
/// its password, 6 looks at the disks again, 7 closes one and leaves its disk
/// where it is. Looking and repairing go on after the call; the record of the
/// volume says how far they are.
pub const VOLUME_CONTROL: u64 = 169;
/// `(volume, bytes buffer)`: what was found when the volume was last looked
/// at for damage, a line for each thing. Answers the length of the text.
pub const VOLUME_REPORT: u64 = 170;

// Handles: numbers for what a program has open, which remember how far it has
// read ([`super::handle`]). 0, 1 and 2 are its input, its output and the place for
// its errors. All are closed when the program ends. A number that stands for
// nothing is [`super::Error::BadHandle`], and so is a handle that was not opened for
// what it is to do. What is no file has no place and no length:
// whoever wants one of it gets [`super::Error::BadArgument`].
//
// Whether the program may read or write a file is decided when it is opened, and
// holds for as long as it is open. In that time nobody removes the file, gives it or a
// folder above it another name, or puts another one in its place: that is
// [`super::Error::InUse`], and so is closing its volume. If the disk is pulled out,
// everything about the file answers [`super::Error::DiskRemoved`].

/// `(text path, flags)`: opens a file; the flags of [`super::handle`] say whether
/// it is read or written, and whether it is made, emptied or added to. Answers the
/// lowest handle that is free, or [`super::Error::TooManyOpen`] if there is none.
pub const FILE_OPEN: u64 = 176;
/// `(handle, bytes buffer, offset, milliseconds)`: reads from this place in
/// the file, or, with [`super::handle::CURRENT`], from where the handle is. Answers
/// the number of bytes, zero at the end. Nobody waits for a file; the time is for
/// what comes from others: whoever reads from a pipe gets what is there, not always all of
/// it at once, and waits only if that is nothing. [`super::Error::TimedOut`] if nothing came
/// in time.
pub const HANDLE_READ: u64 = 177;
/// `(handle, bytes data, offset, milliseconds)`: writes, with the place given
/// as in [`HANDLE_READ`]. What lies between the end of the file and that place is
/// filled with zeros. Answers how many bytes were taken: fewer than there are if
/// something went wrong on the way, or the time was over. A pipe that nobody can read from
/// any more is [`super::Error::BrokenPipe`].
pub const HANDLE_WRITE: u64 = 178;
/// `(handle, distance, from)`: moves the place the handle is at, by a number with a
/// sign, counted from the start (0), from where it is (1) or from the end (2).
/// Answers the new place. It can lie behind the end of the file.
pub const HANDLE_SEEK: u64 = 179;
/// `(handle, bytes buffer)`: what the handle stands for, a
/// [`super::HandleState`]: its kind, its size and where it is. Writes as much
/// of the record as the buffer holds and answers how long the whole is.
pub const HANDLE_STATE: u64 = 180;
/// `(handle, size)`: cuts a file to this size, or makes it as long as that
/// with zeros.
pub const HANDLE_SIZE: u64 = 181;
/// `(handle)`: comes back when what was written to the file is on the medium
/// itself.
pub const HANDLE_SYNC: u64 = 182;
/// `(handle, start, length, kind)`: keeps other programs from a part of the
/// file: 1 lets them read there, 2 does not, 0 gives the part free. Without a length
/// it goes on to the end, however long the file gets. Never waits:
/// [`super::Error::InUse`] if somebody else has some of it, and that is also what
/// they get who read or write there all the same. What a program keeps is free when
/// it has closed the file as often as it has opened it, or ends.
pub const HANDLE_LOCK: u64 = 183;
/// `(handle, to)`: a second handle for the same thing, with this number or,
/// with [`super::handle::ANY`], the lowest one that is free. What the number stood for
/// before is closed. The two handles are always at the same place. Answers the number.
pub const HANDLE_COPY: u64 = 184;
/// `(handle)`: lets go of what the handle stands for.
pub const HANDLE_CLOSE: u64 = 185;
/// `(*mut [u32; 2], flags)`: makes a pipe and writes its two handles: the end
/// that is read from and the end that is written to. It holds
/// [`super::handle::PIPE_BYTES`], and with [`super::handle::LIKE_A_TERMINAL`] it hands them out
/// line by line. An end is closed when no program has a handle for it any more; whoever reads
/// then finds what is still there, and after that the end. The pipe counts as memory of the
/// program that has made it.
pub const PIPE: u64 = 186;
/// `(address of records, count, milliseconds)`: waits until one of several
/// things happens: something can be read or written, a program has ended, the
/// window has an event. Each is a [`super::PollRecord`]. Answers how many of them
/// happened, zero if none did in time, and marks those. What is so already does not
/// have to happen again. [`super::Error::Interrupted`] if the user wants the program to
/// stop what it is doing, and its main window, where it is told so, is not among the things. The
/// same goes for whoever waits in [`HANDLE_READ`] or [`HANDLE_WRITE`].
pub const POLL: u64 = 187;

// More windows, notifications, the look of the system and its screens. The
// calls for windows name the one they mean in the upper half of `rax`; zero
// stands for the window a program has from its start.

/// `(address of a [`super::WindowSpec`], its length)`: opens another window for
/// the program, in front of the others. Answers its number. For a program whose
/// note asks for no window, the first one that it opens becomes its main window,
/// as if the note had asked for it. [`super::Error::TooManyWindows`] if the
/// program has [`super::window::MAX_WINDOWS`], or if all programs together have as
/// many as the screen takes.
pub const WINDOW_OPEN: u64 = 192;
/// `()`: closes the window named. The main window cannot be closed
/// ([`super::Error::BadArgument`]): it goes with the program, and the others go
/// with it.
pub const WINDOW_CLOSE: u64 = 193;
/// `(*mut [u8; 24], milliseconds)`: like [`WINDOW_EVENT`], for all windows of
/// the program: what has happened first comes first, whichever it has happened to.
/// Answers the number of the window the event is about.
pub const WINDOW_EVENT_ANY: u64 = 194;
/// `(value)`: puts [`super::event::POSTED`] with this value among the events
/// of the window named: that is how a thread tells the one that looks after
/// the window that it is done. No value gets lost:
/// [`super::Error::Busy`] if [`super::window::MAX_POSTED`] wait there already.
pub const WINDOW_POST: u64 = 195;
/// `(*mut Appearance, its length)`: how the user wants things to look: how
/// large, light or dark, with which colour, in which language. Writes as much
/// of the record as there is room for and answers how long the whole is. A
/// program with a window asks this before [`WINDOW_INFO`]: to one that does
/// not, the system gives a light window in every theme, because it was built
/// when there was no other.
pub const APPEARANCE: u64 = 196;
/// `(text, kind, text argument)`: tells the user something in a corner of the
/// screen: a line that is its title, and below it more, no more than
/// [`super::notify::MAX_BYTES`] together. `kind` is one of the numbers of
/// [`super::notify`]. When the user clicks there, the window of the program
/// comes to the front and is told the argument, unless that is empty; a
/// program with a window that has ended meanwhile is started with it. Answers
/// the number of the notification; [`super::Error::Busy`] if there were too
/// many at once.
pub const NOTIFY: u64 = 197;
/// `(number)`: takes back a notification of this program, wherever it is by
/// then. [`super::Error::NotFound`] if there is none with this number (any
/// more), or if another program has made it.
pub const NOTIFY_WITHDRAW: u64 = 198;
/// `(bytes buffer)`: the screens, a [`super::ScreenRecord`] for each: where it is, its size,
/// and whether that can be changed at once. Answers how many bytes they take; if that is more
/// than the buffer holds, nothing was written.
pub const SCREENS: u64 = 199;
/// `(screen, width, height)`: programs of the system only: gives a screen
/// another size at once, 0 and 0 for the one that the system chooses. Whoever may change the setting may do
/// it. The user is asked whether the size stays, and has
/// a few seconds to say so. Answers 1 if it does: it is the one for the next start as well then. Answers 0
/// if the size from before is back. [`super::Error::NotOffered`] if the system has no
/// driver for it, [`super::Error::BadArgument`] for a size it does not have,
/// [`super::Error::Busy`] if another size is being tried or the screen is locked, and
/// [`super::Error::DeviceRefused`] if the display adapter did not do it; the size is the one from before then.
pub const SCREEN_SET: u64 = 200;

// Disks as such, how the system is started, and the variables of the
// firmware: what it takes to install the system. Programs of the system only.

/// `(bytes buffer)`: the disks that are there, a [`super::DiskRecord`] for each. Answers
/// how many bytes they take; if that is more than the buffer holds, nothing was
/// written. A disk that is plugged in later can get the number of one that is gone. The
/// program can use it by that number once it has asked for this list again, or for that of
/// the volumes ([`VOLUME_LIST`]).
pub const DISK_LIST: u64 = 208;
/// `(disk, first sector, bytes buffer)`: reads whole sectors of a disk,
/// [`super::disk::MAX_BYTES`] at most. [`super::Error::NoSuchDevice`] if there never was
/// a disk with this number, [`super::Error::DiskRemoved`] if the one that the program has
/// seen in the list is not there any more.
/// What a file system has not written yet is not on the disk, so what is read of a
/// volume that is mounted need not fit together.
pub const DISK_READ: u64 = 209;
/// `(disk, first sector, sectors, flags)`: takes a part of a disk to write to. It begins and
/// ends with a sector of the disk's own ([`super::DiskRecord::sector_bytes`]). Answers
/// the number of the claim, which ends with the program.
/// [`super::Error::InUse`] if a volume that is mounted lies there, or if
/// somebody else has some of it: [`ERROR_DETAIL`] has the name of the program then, and
/// nothing if it is a volume. [`super::Error::TooManyOpen`] if the program has
/// [`super::disk::MAX_CLAIMS`] already.
///
/// With the flag [`super::disk::CLOSE_VOLUMES`] the volumes that are in the way are closed
/// first, but for the one that the system runs from. If that fails with one of them, so does this,
/// and all are as they were; if a program has a file on it open, [`ERROR_DETAIL`] has its name. The
/// system opens them again when nobody has claimed their places any more, however the program has
/// ended, unless something was written to them. What was written beside them does not matter if they
/// are still there.
pub const DISK_CLAIM: u64 = 210;
/// `(claim)`: gives a part of a disk back. What was written there is on the medium
/// only if [`DISK_FLUSH`] has said so.
pub const DISK_RELEASE: u64 = 211;
/// `(claim, first sector, bytes data)`: writes whole sectors,
/// [`super::disk::MAX_BYTES`] at most. The sector is counted from the start of the disk.
/// Outside of the claim nothing is written ([`super::Error::NotAllowed`]). If it fails in
/// the middle, any part of the sectors may be written.
pub const DISK_WRITE: u64 = 212;
/// `(claim)`: comes back when what was written is on the medium itself.
pub const DISK_FLUSH: u64 = 213;
/// `(address of a BootInfo, its length)`: how this system was started: from which
/// disk, by whom, and whether the firmware looked at signatures. Writes as much of the
/// record as there is room for and answers how long the whole is.
pub const BOOT_INFO: u64 = 216;
/// `(what)`: what the next start does, and only that one: [`super::boot::NEXT_SAFE`] or
/// one of those after it, or [`super::boot::NEXT_NOTHING`] to take back what was asked
/// for. It has one wish at a time, and the last one counts. [`super::BootInfo`] says
/// which ones this computer can do, and which one it has.
///
/// Whoever turns the computer off or restarts it does that beside. The wish is gone once
/// the start has begun: it does not come again if that start fails.
/// [`super::Error::NotOffered`] if the way this system was started leaves nobody who
/// would do it, or if the boot record cannot be used, [`super::Error::InUse`] if a
/// program uses the partition where it is written down; [`ERROR_DETAIL`] has the reason,
/// in the language of the user.
pub const BOOT_NEXT: u64 = 217;
/// `(text name, bytes buffer)`: reads a variable of the firmware, one of
/// those about starting. Answers how long its value is; if that is more than the
/// buffer holds, nothing useful was written. [`super::Error::NotFound`] if there is
/// no such variable now, [`super::Error::NotAllowed`] if it is none of those,
/// [`super::Error::NotOffered`] if the firmware does not let anybody at them while
/// the system runs.
pub const FIRMWARE_READ: u64 = 218;
/// `(text name, bytes data)`: writes a variable of the firmware, one of those
/// that say what is started; without any bytes, takes it away. What does not look
/// like what belongs there is [`super::Error::BadArgument`].
/// [`super::Error::FirmwareError`] if the firmware does not take it;
/// [`ERROR_DETAIL`] has the reason then, in the language of the user.
pub const FIRMWARE_WRITE: u64 = 219;
/// `()`: has the system ask the firmware for its variables again, after it has left them
/// alone because two starts ended with that ([`super::boot::FIRMWARE_LEFT_ALONE`]). If that
/// was not so nothing happens. For an administrator.
pub const FIRMWARE_AGAIN: u64 = 220;

// Users, their rights, and the lock of the disk. Programs of the system only,
// except for choosing a file. A password is typed into a panel of the system:
// no call takes one, and no program ever sees one.

/// `(address of records, how many it holds)`: the users of this computer, as
/// [`super::UserInfo`]. Answers how many there are; zero says that it is used without
/// accounts.
pub const USERS_LIST: u64 = 224;
/// `(text name, kind, picture)`: makes a user, for whom the system asks for a
/// password. Answers the number of the user. The first one is an administrator, is
/// signed in from then on, and has the files that were there.
///
/// This call and the next three need an administrator, except for what concerns the
/// user who is signed in: the system asks for him. If it is an administrator who is
/// signed in, his yes holds until the program ends ([`ELEVATE`]); for anybody else one
/// is asked at each call, whatever he has allowed before, and his yes is for that call.
/// [`super::Error::Cancelled`] if the user leaves a question. Why something cannot be done
/// has [`ERROR_DETAIL`].
pub const USER_CREATE: u64 = 225;
/// `(user, what, value or text)`: changes the name, the kind or the picture
/// of a user ([`super::user::NAME`] and those after it). Whoever is signed in changes
/// the own name and picture without being asked.
pub const USER_CHANGE: u64 = 226;
/// `(user)`: has the system ask for another password for a user, and for the present
/// one before it if the user is the one who is signed in.
pub const USER_PASSWORD: u64 = 227;
/// `(user, what)`: removes a user, and says whether the files stay
/// ([`super::user::KEEP_FILES`]). Not the one who is signed in, unless there is no
/// other: then the computer is used without accounts again.
pub const USER_REMOVE: u64 = 228;
/// `(what)`: locks the screen, or signs the user out ([`super::session`]). Comes back at
/// once.
pub const SESSION: u64 = 229;
/// `(text reason, the same in English)`: programs of the system only: has the system
/// ask an administrator whether the program may change what is not the user's alone.
/// `reason` is what it wants to do, in the language in use, for the one who is asked:
/// "Change the size of the screen"; the English one is for the log, and is one line. A yes
/// holds until the program ends, and nobody is asked again but for a change to the users
/// ([`USER_CREATE`]); on a computer without accounts nobody is asked at all. With two empty
/// texts the program gives back what it was allowed: whoever wants something else then is
/// asked anew.
/// [`super::Error::Cancelled`] if it is no. What was refused for want of it, and only that,
/// has [`super::user::NEEDS_ADMINISTRATOR`] behind [`ERROR_DETAIL`].
pub const ELEVATE: u64 = 230;
/// `(address of a [`super::PickRequest`], its length)`: any program: has the
/// system show the panel for choosing a file or a folder. The program may then use what was chosen,
/// until it ends, even if it may use no other file. Answers the number of the program that shows
/// the panel, to be waited for ([`WAIT`]) or called off ([`KILL`]) like one that [`SPAWN`] started. What
/// it has written then ([`OUTPUT_READ`]) is the path; nothing, if the user has chosen
/// nothing. There is one panel for a program at a time ([`super::Error::Busy`]).
pub const PICK_FILE: u64 = 231;
/// `(text path)`: only for the program that shows that panel: what the user
/// has chosen. Fails if the other program cannot have it, and can be called again then.
pub const PICK_DONE: u64 = 232;
/// `(address of a record, its length)`: programs of the system only, and an administrator: makes the
/// lock of a volume that is to be encrypted ([`super::NewDiskLock`]). The system asks for the
/// password, and the program gets the key that it encrypts with what it writes, and the
/// bytes that go in front of that. Nothing is written by the system.
pub const DISK_LOCK_CREATE: u64 = 233;
/// `(what, value)`: programs of the system only, and an administrator: changes what opens the
/// disk of this system ([`super::disk_lock`]): another password, another key for
/// emergencies. [`super::Error::NotOffered`] if it is not encrypted.
pub const DISK_LOCK_CHANGE: u64 = 234;
/// `(address of a record, its length)`: programs of the system only: whether the disk of this
/// system is encrypted, and what opens it ([`super::DiskLockInfo`]).
pub const DISK_LOCK_INFO: u64 = 235;

// Power.

/// `(*mut PowerInfo, its length)`: what the computer runs on, how full its
/// batteries are, how warm it is, and what it can do: sleep, change the
/// brightness of the screen. Writes as much of the record as there is room for
/// and answers how long the whole is. Never waits: it is what was read last.
pub const POWER_INFO: u64 = 240;
/// `(battery, *mut BatteryInfo, its length)`: one battery, counted from zero:
/// as [`POWER_INFO`] does. [`super::Error::NotFound`] behind the last one.
pub const BATTERY_INFO: u64 = 241;
/// `(what, value)`: programs of the system only: changes the brightness of
/// the screen, or has the batteries looked at now ([`super::power_control`]).
/// It is done when the call is over. [`super::Error::NotOffered`] on a computer
/// that has nothing of the kind.
pub const POWER_CONTROL: u64 = 242;

// The network with addresses of both kinds, of four bytes and of sixteen. The
// calls above keep to those of four. Here a place is a record with sixteen
// bytes for the address, in which one of four has its usual form
// (`::ffff:a.b.c.d`), and a port.

/// `(bytes buffer)`: the state of the network where addresses have sixteen
/// bytes: those of this computer, the router and the name servers, as a [`super::NetInfo6`].
/// Of a buffer that is shorter only so much is written. Answers how many bytes the record has.
pub const NET_INFO6: u64 = 256;
/// `(text name, buffer, addresses it holds, milliseconds, port)`: like
/// [`NET_RESOLVE`], sixteen bytes for each address, in the order in which
/// they are to be tried, and [`super::net::MAX_ADDRESSES_OF_BOTH`] at most. If there is room for
/// fewer than there are, some of both kinds are among them. The port is the one that the program wants to connect
/// to there, or zero: the firewall asks the user about the name before anybody else is asked for
/// it, and shows him the port. It allows nothing by itself.
///
/// With [`super::net::GOES_ON`] added to the port, no addresses at all (zero) say that the time is over and
/// nobody has answered yet. The same thread goes on with the same call. If it does not within two seconds, or
/// asks for another name, nobody looks for this one any more; and so it is at once with the same call without
/// `GOES_ON` and without any time, which asks nobody.
pub const NET_RESOLVE_ALL: u64 = 257;
/// `(address of a place, number, milliseconds, buffer for a PingReply)`: like
/// [`NET_PING`], for an address of either kind. The port of the place is zero.
pub const NET_PING_TO: u64 = 258;
/// `(what, bytes buffer)`: with [`super::net::NEIGHBOURS`] the machines on the
/// cable, as [`NET_NEIGHBOURS`] tells of them, with [`super::net::SOCKETS`] the
/// sockets, as [`NET_SOCKETS`] does, with addresses of both kinds: a
/// [`super::PeerRecord`] for each.
pub const NET_PEERS: u64 = 259;
/// `(which list, bytes buffer)`: programs of the system only: what the firewall knows, one of the lists
/// from [`super::firewall::PROGRAMS`] on, as far as it is about the programs of whoever is signed in and those of
/// the system. Writes as many records as the buffer holds and answers how many bytes all of them take.
pub const FIREWALL_LIST: u64 = 260;
/// `(what, value)`: programs of the system only: [`super::firewall::END`] or [`super::firewall::FORGET`].
/// [`super::Error::NotFound`] for a connection that has ended.
pub const FIREWALL_CONTROL: u64 = 261;
/// `(socket, address of a place, milliseconds, flags)`: like [`SOCKET_CONNECT`], for
/// an address of either kind. A place is a [`super::Endpoint6`].
///
/// With [`super::net::GOES_ON`] as the flags it answers 1 if the time is over and nobody has answered yet, and the
/// same call goes on waiting for the same connection. Whoever does not want it any more closes the socket.
pub const SOCKET_CONNECT_TO: u64 = 264;
/// `(socket, address of a place, milliseconds)`: like [`SOCKET_ACCEPT`]: the
/// place says who has connected. A socket that was opened with
/// [`super::net::BOTH`] is asked with this call only.
pub const SOCKET_ACCEPT_FROM: u64 = 265;
/// `(socket, bytes, address of a place, milliseconds)`: sends the bytes as
/// one datagram, like [`SOCKET_SEND`], to an address of either kind. One of
/// sixteen bytes gets [`super::net::MAX_DATAGRAM_SIX`] at most, and only from a
/// socket that was opened with [`super::net::BOTH`].
pub const SOCKET_SEND_TO: u64 = 266;
/// `(socket, bytes buffer, address of a place, milliseconds)`: receives, like
/// [`SOCKET_RECEIVE`]: the place says from whom. Whoever wants to know that
/// of a socket that was opened with [`super::net::BOTH`] asks with this call.
pub const SOCKET_RECEIVE_FROM: u64 = 267;

// Sound: 48,000 times a second one number of 16 bits for the left and one for
// the right side.

/// `(kind, 0)`: opens a stream: 1 to play, 2 to record. Answers its number.
/// Whatever is open is closed when the program ends.
pub const SOUND_OPEN: u64 = 272;
/// `(stream, bytes data, milliseconds)`: plays frames ([`crate::sound`]). Waits
/// until there is room for some of them and answers how many bytes were taken.
/// They are heard once 40 ms of them are there, or when the program says that
/// nothing more comes: [`crate::sound::FINISH`] or [`SOUND_CLOSE`].
pub const SOUND_WRITE: u64 = 273;
/// `(stream, bytes buffer, milliseconds)`: reads what was recorded. Waits
/// until there is something and answers how many bytes it was.
pub const SOUND_READ: u64 = 274;
/// `(stream, what, value)`: 1 stops for a while, 2 goes on, 3 throws away what
/// waits to be played, 4 says how loud it is (0 to 100), 5 waits until all of
/// it was heard, for so many milliseconds at most. What is one of
/// [`crate::sound::PAUSE`] and its neighbours.
pub const SOUND_CONTROL: u64 = 275;
/// `(stream, bytes buffer)`: how much waits, was played and was missed, a
/// [`crate::StreamState`].
/// Writes as much of the record as the buffer holds and answers how long the
/// whole is.
pub const SOUND_STATE: u64 = 276;
/// `(bytes buffer)`: the devices that play and record, and which programs use
/// them, a [`crate::SoundRecord`] for each. Writes as many as the buffer holds
/// and answers how many bytes all of them take.
pub const SOUND_LIST: u64 = 277;
/// `(which)`: plays a sound of the system: 1 for something worth knowing, 2 a
/// warning, 3 something went wrong, 4 something is done, 5 an alarm. It is
/// played to its end, also if the program ends before that.
pub const SOUND_SIGNAL: u64 = 278;
/// `(stream)`: plays what still waits and closes the stream.
pub const SOUND_CLOSE: u64 = 279;

// Devices on the USB, such as printers and cameras, and Bluetooth. The two
// lists and what Bluetooth is doing are for everyone. Taking an interface needs a
// permission: `printer`, `camera` or `usb`, by what the device is. If the user takes it
// back, the calls about it answer [`super::Error::NotAllowed`], and a camera is told to
// stop. What is about Bluetooth is for programs
// of the system only. What a program has open is closed when it ends. If the
// device is unplugged, every call about it answers [`super::Error::DeviceGone`],
// those that wait as well; only giving it back goes on to work.

/// `(bytes buffer)`: the interfaces of the devices on the USB, a
/// [`super::UsbRecord`] for each. Answers how many bytes they take; if that is more
/// than the buffer holds, nothing was written.
pub const USB_LIST: u64 = 288;
/// `(device, interface)`: takes an interface for this program, in its first setting.
/// Answers its handle; [`super::Error::InUse`] if the system or another program has it,
/// [`super::Error::NoSuchDevice`] if there never was such a device or it has no such
/// interface, [`super::Error::TooManyOpen`] if the program has
/// [`super::usb::MAX_OPEN`] already.
pub const USB_OPEN: u64 = 289;
/// `(handle)`: gives an interface back, in its first setting. Calls about it that other
/// threads of the program are in the middle of end before that.
pub const USB_CLOSE: u64 = 290;
/// `(handle, bytes buffer)`: how the device describes itself, as it sends it: its
/// configuration. Answers how many bytes that is; if that is more than the buffer
/// holds, nothing was written.
pub const USB_DESCRIPTORS: u64 = 291;
/// `(handle, setting)`: chooses one of the settings the interface has. Also for the
/// one it is in already: all its endpoints begin anew.
pub const USB_SETTING: u64 = 292;
/// `(handle, setup, bytes buffer, milliseconds)`: a request to the interface or
/// one of its endpoints, or for a descriptor of the device; the eight bytes it begins
/// with are in the register itself, the first in the lowest. The buffer has room for as
/// many bytes as they say. Answers how many were moved. No device gets more than the
/// five seconds that USB allows it. [`super::Error::DeviceRefused`] if the device does
/// not do it, [`super::Error::NotAllowed`] if the request is about something else.
pub const USB_CONTROL: u64 = 293;
/// `(handle, endpoint, bytes buffer, milliseconds)`: moves bytes to or from
/// the device, over a bulk or interrupt endpoint, [`super::usb::MAX_BYTES`] at most.
/// Bit 7 of the address of the endpoint says which way. What is read is asked for in
/// whole packets, and ends with the first that is not full.
///
/// Answers how many bytes were moved. That can be fewer than were to be sent, if the
/// time was over: then the rest was not, and the program goes on from there.
/// [`super::Error::TimedOut`] if none were. After [`super::Error::DeviceRefused`] the
/// endpoint can be used again at once.
pub const USB_TRANSFER: u64 = 294;
/// `(handle, endpoint, bytes buffer, milliseconds)`: takes what a device sends
/// at a steady pace, such as the picture of a camera; the first call has it
/// begin. Answers how many bytes were written, always whole packets, each with
/// [`super::usb::PACKET_HEAD`] in front. It waits until there is one, and leaves out those
/// with nothing in them. The buffer has room for the largest packet of the endpoint
/// at least.
///
/// The device goes on between the calls, until [`USB_SETTING`] or [`USB_CLOSE`]. The system
/// keeps what comes for a fifth of a second or less, and what comes after that is lost.
pub const USB_STREAM: u64 = 295;
/// `(address of a [`super::BluetoothInfo`])`: whether there is Bluetooth, and what it is
/// doing.
///
/// This call and the two behind it are for the programs of the system: which devices are
/// near says something about who is there, and a number that is to be compared is nobody
/// else's business. Whether Bluetooth is on is a value of the registry, `system/bluetooth/on`.
pub const BLUETOOTH_INFO: u64 = 296;
/// `(bytes buffer)`: the paired devices and those that were found nearby, a
/// [`super::BluetoothRecord`] for each. Answers how many bytes they take; if that is more than the
/// buffer has, nothing is written.
pub const BLUETOOTH_LIST: u64 = 297;
/// `(what, address)`: looks for devices, pairs one, answers what the user was asked about it,
/// connects a paired one or not any more, or forgets it: [`super::bluetooth::SCAN`] and those behind it.
/// The answer comes at once, and [`BLUETOOTH_INFO`] and [`BLUETOOTH_LIST`] say what comes of it.
///
/// A pairing holds for the whole computer, before anybody has signed in as well. So where
/// there are users, pairing a device and forgetting it need an administrator
/// ([`super::user::NEEDS_ADMINISTRATOR`]).
pub const BLUETOOTH_CONTROL: u64 = 298;
