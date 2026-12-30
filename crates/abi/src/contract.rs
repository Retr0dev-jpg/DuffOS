//! What the contract holds, and since which of its versions.
//!
//! The other modules of this crate say what a call does and what a number
//! means. Here the same things stand in tables: every call, every error,
//! every number, every limit and every structure, each with the version of
//! the contract ([`crate::ABI_VERSION`]) it came with. The values are taken
//! from where they are defined, so a table cannot say anything else than the
//! kernel and the SDK are built from.
//!
//! The tables are there for the test `tests/frozen.rs`, which keeps the
//! promise that is made at the top of this crate. For each version there is a
//! text file beside that test, `tests/contract-<version>.txt`: everything a
//! program that was built against this version may count on. The test holds
//! the tables against every one of those files. A file is written once, when
//! its version is released, and never edited afterwards: where the test says
//! that a file and a table differ, it is the table that is wrong.
//!
//! # Adding something
//!
//! A new call, number, limit or structure gets its place in the table here in
//! the same change that adds it, under the number of the next version,
//! [`crate::ABI_VERSION`] + 1 (`2 => [THREAD_START],` in a row of its own);
//! the test names what was forgotten.
//!
//! What stands under the next version is *planned*. Its number is given out
//! and nobody else takes it, but it is no part of the promise, may still
//! change, and need not be built yet: the numbers of the calls and errors of
//! this version were given out together, before the first of them was built.
//! When the version is released, [`crate::ABI_VERSION`] is raised, and the
//! test writes the file of the new version, to be looked through and put
//! beside the older ones. Whatever has not been built by then moves on to the
//! version after it first: a promise about something that is not there would
//! be kept for good as well.

use core::mem::{offset_of, size_of};

use crate::{
    Address6, Appearance, BatteryInfo, BluetoothInfo, BluetoothRecord, BootInfo, ConnectionRecord, DateTime, DirEntry, DiskLockInfo,
    DiskRecord, Endpoint, Endpoint6, Error, ExitInfo, HandleState, KeptOutRecord, LibraryHead, MemoryInfo, NeighbourRecord, NetInfo, NetInfo6,
    NetworkRecord, NewDiskLock, PeerRecord, PickRequest, PingReply, PollRecord, PowerInfo, ScreenRecord, SocketRecord, SoundRecord, StartInfo,
    StartRecord, StreamState, SystemInfo, SystemState, TaskList, TaskRecord, Text, ThreadSpec, TlsTable, TlsTrouble,
    TrafficRecord, UsbRecord, UserInfo, VolumeInfo, VolumeRecord, WindowInfo, WindowSpec, access, bluetooth, boot, call,
    clipboard, disk, disk_lock, drag, ended, energy, event, firewall, handle, layout, level, library, log, net, note, notify, pick, poll, power, power_control, random,
    screen, session, sound, start, task, test, thread, usb, user, volume, window,
};

/// A system call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Call {
    /// What a program puts into `rax`.
    pub number: u64,
    /// Its name in [`crate::call`], where its arguments are described.
    pub name: &'static str,
    /// The first version of the contract that has it.
    pub since: u32,
}

/// Why a call can fail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failure {
    /// The number the kernel answers with its sign turned.
    pub code: u32,
    /// Its name in [`crate::Error`].
    pub name: &'static str,
    /// The first version of the contract that has it.
    pub since: u32,
}

/// Any other number with a meaning: a flag, a kind, an address; or, in
/// [`LIMITS`], how much of something there is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Number {
    pub value: u64,
    /// Its name in this crate, with the modules it is in.
    pub name: &'static str,
    /// The first version of the contract that has it.
    pub since: u32,
}

/// A structure that crosses the border between a program and the kernel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record {
    pub name: &'static str,
    /// How long it is.
    pub bytes: usize,
    /// Its fields, in the order they lie in.
    pub fields: &'static [Field],
    /// The first version of the contract that has it.
    pub since: u32,
}

/// A field of a [`Record`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Field {
    pub name: &'static str,
    /// The type it has in Rust.
    pub kind: &'static str,
    /// Where it begins in the structure.
    pub offset: usize,
    /// How long it is.
    pub bytes: usize,
}

/// Makes the table of the calls from their names, by versions.
macro_rules! calls {
    ($($since:literal => [$($name:ident),* $(,)?]),* $(,)?) => {
        &[$($(Call { number: call::$name, name: stringify!($name), since: $since }),*),*]
    };
}

/// Makes the table of the errors from their names, by versions.
macro_rules! failures {
    ($($since:literal => [$($name:ident),* $(,)?]),* $(,)?) => {
        &[$($(Failure { code: Error::$name as u32, name: stringify!($name), since: $since }),*),*]
    };
}

/// Makes a table of numbers from their names, by versions.
macro_rules! numbers {
    ($($since:literal => [$($name:path),* $(,)?]),* $(,)?) => {
        &[$($(Number { value: $name as u64, name: stringify!($name), since: $since }),*),*]
    };
}

/// Makes the table of the structures. Every field is named with its type,
/// and what is named has to be what is there: a field that is missing, or
/// that has another type, does not compile.
macro_rules! records {
    ($($since:literal => $record:ident { $($field:ident: $kind:ty),* $(,)? }),* $(,)?) => {
        &[$({
            const _: fn(&$record) = |record| {
                let $record { $($field),* } = record;
                $(let _: &$kind = $field;)*
            };
            Record {
                name: stringify!($record),
                bytes: size_of::<$record>(),
                fields: &[$(Field {
                    name: stringify!($field),
                    kind: stringify!($kind),
                    offset: offset_of!($record, $field),
                    bytes: size_of::<$kind>(),
                }),*],
                since: $since,
            }
        }),*]
    };
}

/// Every system call, in the order of the numbers within each version, and
/// what is planned by the areas of the system that need it.
pub const CALLS: &[Call] = calls! {
    1 => [
        EXIT, WRITE, UPTIME, CLOCK, SLEEP, YIELD, MEMORY_MAP, MEMORY_UNMAP, MEMORY_INFO,
        FS_LIST, FS_METADATA, FS_INFO, FS_READ, FS_WRITE, FS_CREATE_DIR, FS_REMOVE, FS_RENAME, ERROR_DETAIL, FOLDER,
        SET_FOLDER, FS_GENERATION,
        SPAWN, WAIT, OUTPUT_READ, KILL,
        REGISTRY_READ, REGISTRY_WRITE, REGISTRY_REMOVE, REGISTRY_LIST, REGISTRY_WATCH,
        WINDOW_INFO, WINDOW_SET_TITLE, WINDOW_SET, WINDOW_EVENT, WINDOW_DRAW, WINDOW_MENU, WINDOW_INTERRUPT,
        WINDOW_DRAW_PART,
        CLIPBOARD_KIND, CLIPBOARD_READ, CLIPBOARD_WRITE,
        DRAG_BEGIN, DRAG_KIND, DRAG_READ,
        SYSTEM_INFO, LOG_READ, POWER_REQUEST, POWER_STATE, SCREEN_SIZES, SCREEN_CHOICE, TASK_LIST, PROGRAM_END,
        WINDOW_RAISE, PROGRAM_ICON, LOG_WRITE, WINDOW_ASKED,
        TEST_LINE, TEST_KERNEL,
        NET_INFO, NET_CONTROL, NET_RESOLVE, NET_PING, NET_NEIGHBOURS, NET_SOCKETS,
        SOCKET_OPEN, SOCKET_BIND, SOCKET_CONNECT, SOCKET_LISTEN, SOCKET_ACCEPT, SOCKET_SEND, SOCKET_RECEIVE,
        SOCKET_CLOSE,
    ],

    // Installing and starting the system: disks as such, the variables of the
    // firmware.
    2 => [
        DISK_LIST, DISK_READ, DISK_CLAIM, DISK_RELEASE, DISK_WRITE, DISK_FLUSH,
        BOOT_INFO, BOOT_NEXT, FIRMWARE_READ, FIRMWARE_WRITE, FIRMWARE_AGAIN,
    ],
    2 => [REGISTRY_RESET],
    // Disks and file systems.
    2 => [
        FS_SYNC, FS_REPLACE, FS_VOLUME, FS_ACCESS, FS_LIST_READABLE, FS_CHANGES, VOLUME_LIST, VOLUME_CONTROL, VOLUME_REPORT,
    ],
    // Buses and devices.
    2 => [
        USB_LIST, USB_OPEN, USB_CLOSE, USB_DESCRIPTORS, USB_SETTING, USB_CONTROL, USB_TRANSFER, USB_STREAM,
        BLUETOOTH_INFO, BLUETOOTH_LIST, BLUETOOTH_CONTROL,
    ],
    // The core of the kernel: threads, several windows, libraries, memory.
    2 => [
        SYSTEM_STATE, LIBRARY_OPEN, PROGRAM_LEVEL,
        THREAD_START, THREAD_EXIT, THREAD_JOIN, THREAD_DETACH, THREAD_BASE, THREAD_LEVEL, FUTEX_WAIT, FUTEX_WAKE,
        WINDOW_OPEN, WINDOW_CLOSE, WINDOW_EVENT_ANY, WINDOW_POST,
    ],
    // Security and users.
    2 => [
        USERS_LIST, USER_CREATE, USER_CHANGE, USER_PASSWORD, USER_REMOVE, SESSION, ELEVATE, PICK_FILE, PICK_DONE,
        DISK_LOCK_CREATE, DISK_LOCK_CHANGE, DISK_LOCK_INFO,
    ],
    // Power.
    2 => [POWER_INFO, BATTERY_INFO, POWER_CONTROL],
    // The network, random numbers and the time.
    2 => [
        RANDOM, CLOCK_UTC, CLOCK_SET,
        SOCKET_FLUSH, NET_INFO6, NET_RESOLVE_ALL, NET_PING_TO, NET_PEERS, FIREWALL_LIST, FIREWALL_CONTROL,
        SOCKET_CONNECT_TO, SOCKET_ACCEPT_FROM, SOCKET_SEND_TO, SOCKET_RECEIVE_FROM,
    ],
    // The desktop.
    2 => [APPEARANCE, NOTIFY, NOTIFY_WITHDRAW, SCREENS, SCREEN_SET],
    // Sound, and what programs need that were written for other systems.
    2 => [
        PROGRAM_START, PROGRAM_ENVIRONMENT, FS_SET_TIME,
        FILE_OPEN, HANDLE_READ, HANDLE_WRITE, HANDLE_SEEK, HANDLE_STATE, HANDLE_SIZE, HANDLE_SYNC, HANDLE_LOCK,
        HANDLE_COPY, HANDLE_CLOSE, PIPE, POLL,
        SOUND_OPEN, SOUND_WRITE, SOUND_READ, SOUND_CONTROL, SOUND_STATE, SOUND_LIST, SOUND_SIGNAL, SOUND_CLOSE,
    ],
};

/// The highest number that has been given out for a system call, planned ones
/// among them. The kernel need not look at a higher one.
pub const LAST_CALL: u64 = {
    let mut last = 0;
    let mut index = 0;
    while index < CALLS.len() {
        if CALLS[index].number > last {
            last = CALLS[index].number;
        }
        index += 1;
    }
    last
};

/// Numbers that are no call and never become one. The `faults.app` of 0.6.0
/// (`tests/frozen`) asks for them and expects [`Error::BadCall`]; every other
/// number that is free can be given to a new call.
pub const NO_CALLS: &[u64] = &[9, 15, 47, 4096, u64::MAX];

/// Every error a call can answer.
pub const FAILURES: &[Failure] = failures! {
    1 => [
        BadCall, BadAddress, BadText, BadArgument, NoMemory, NotAllowed, Interrupted, TimedOut, Ended, NoSuchProgram,
        NotAProgram, TooManyPrograms, NoWindow, TooManyWindows,
        NotFound, NotAFolder, IsAFolder, AlreadyExists, FolderNotEmpty, InvalidName, NameTooLong, RootFolder, IntoItself,
        NoSpace, FileTooLarge, Corrupt, Unsupported, NotMounted, DiskOutOfRange, DiskDeviceError, DiskTimeout,
        DiskRemoved,
        BadKey, BadValue, BranchFull,
        NoNetwork, NameNotKnown, NoNameServer, Refused, ConnectionClosed, PortInUse, TooManySockets, NoSuchSocket,
        NotConnected,
        Unknown,
    ],

    // Installing and starting the system. The first of them also stands for a
    // file that is open and an interface that is taken.
    2 => [InUse, NotOffered, FirmwareError],
    // Disks and file systems.
    2 => [OtherVolume, ReadOnlyVolume, VolumeLocked, TooManyFiles],
    // The core of the kernel.
    2 => [TooManyThreads, WrongVersion],
    // Security and users.
    2 => [Cancelled],
    // The network.
    2 => [Blocked],
    // The desktop.
    2 => [Busy],
    // Programs that were written for other systems.
    2 => [BadHandle, TooManyOpen, BrokenPipe],
    // Buses and devices, and sound.
    2 => [NoSuchDevice, DeviceGone, DeviceRefused, NoBandwidth],
};

/// Every number that keeps its value for good. Where the stack of a program
/// ends and where the memory lies that it asks for are not among them: the
/// kernel chooses those places, and may choose others.
pub const NUMBERS: &[Number] = numbers! {
    1 => [
        crate::SYSCALL_VECTOR,
        layout::PAGE_SIZE, layout::USER_BASE, layout::USER_END, layout::IMAGE_BASE,
        note::TYPE,
        crate::START_SYSTEM, crate::START_TEST, crate::START_CRASH_TEST,
        crate::WRITE_REPLACE, crate::WRITE_APPEND, crate::ENTRY_FOLDER,
        crate::SPAWN_CAPTURE, crate::SPAWN_DETACHED, crate::FOREVER,
        ended::EXITED, ended::FAULTED, ended::KILLED, crate::EXIT_PANIC,
        window::UNSAVED, window::CURSOR, window::CLOSE, window::SIZE, window::DROP,
        window::CLOSE_REQUEST, window::CLOSE_PROMPTING, window::CLOSE_DECLINED,
        clipboard::EMPTY, clipboard::TEXT, clipboard::FILES_COPIED, clipboard::FILES_CUT,
        drag::NONE, drag::TEXT, drag::FILES, drag::NOTHING, drag::MOVE, drag::COPY, drag::USE,
        task::RUNNING, task::ENDED, task::IDLE, task::ENDING, task::UNSAVED,
        log::INFO, log::OK, log::WARN,
        power::RESTART, power::POWER_OFF,
        net::RENEW, net::RELEASE, net::TCP, net::UDP, net::PING, net::PING_BYTES,
        net::state::IDLE, net::state::LISTENING, net::state::CONNECTING, net::state::CONNECTED, net::state::CLOSING,
        net::state::BOUND,
        net::LINK_UP, net::FULL_DUPLEX, net::HAS_ADDRESS, net::HAS_GATEWAY, net::HAS_DHCP_SERVER, net::AUTOMATIC,
        net::RELEASED,
        net::CLOCK_OFF, net::CLOCK_WAITING, net::CLOCK_SET,
        test::PANIC, test::FAULT, test::STACK, test::TAKE_MEMORY, test::SKIP_POWER_METHODS, test::LEAVE_ACPI,
        test::WRITE_TEST_PROGRAM, test::MEMORY,
    ],

    // Installing and starting the system.
    2 => [
        boot::FIRMWARE_LEFT_ALONE, boot::LIVE, boot::MANAGER, boot::NEXT_CHECK, boot::NEXT_CHOICES, boot::NEXT_FIRMWARE, boot::NEXT_NOTHING,
        boot::NEXT_PREVIOUS, boot::NEXT_RECOVERY, boot::NEXT_SAFE, boot::RECOVERY, boot::SAFE,
        boot::SECURE_BOOT_NOT_OFFERED, boot::SECURE_BOOT_OFF,
        boot::SECURE_BOOT_ON, boot::SECURE_BOOT_SETUP, boot::TRIAL, boot::ON_TRIAL, boot::WENT_BACK,
        disk::BUS_MEMORY, disk::BUS_NVME,
        disk::BUS_SATA, disk::BUS_USB, disk::HOLDS_ROOT, disk::NONE, disk::REMOVABLE, disk::STARTED_FROM, disk::WRITE_PROTECTED,
        test::PANIC_IN_A_REQUEST, test::PANIC_IN_THE_SCHEDULER, test::PANIC_WHILE_WRITING,
        test::REPORT_PLACE, test::REPORT_PLACE_DAMAGED, test::REPORT_PLACE_WRONG,
        test::FIRMWARE, test::FIRMWARE_CRASHES, test::FIRMWARE_HANGS, test::FIRMWARE_WRITTEN_TO, test::FIRMWARE_OUTSIDE,
    ],
    // Disks and file systems.
    2 => [
        volume::ROOT, volume::OPEN, volume::REMOVABLE, volume::READ_ONLY, volume::DAMAGED, volume::LOCKED, volume::BUSY,
        volume::SYSTEM, volume::ENCRYPTED, volume::WRITE_PROTECTED, volume::UNKNOWN, volume::EMPTY, volume::FAT32, volume::DUFF,
        volume::ENCRYPTED_DUFF, volume::FAT16, volume::EXFAT, volume::NTFS, volume::BITLOCKER, volume::EXT, volume::LUKS,
        volume::SWAP, volume::CONTROL_OPEN, volume::CONTROL_EJECT, volume::CONTROL_CHECK, volume::CONTROL_REPAIR,
        access::KEEP, access::OTHERS_READ, access::OTHERS_WRITE, access::OWNER_READS, access::OWNER_WRITES,
        access::SYSTEM, volume::CONTROL_CLOSE, volume::CONTROL_LOOK_AGAIN,
    ],
    // The core of the kernel.
    2 => [
        event::POSTED,
        test::STRESS, test::PANIC_PLAIN, test::PANIC_SPIN_LOCK_TWICE, test::PANIC_MUTEX_TWICE, test::PANIC_LOCK_ORDER,
        test::PANIC_IN_A_LINE, test::LEND_REGISTERS, test::REFUSE_MEMORY,
        test::TAKE_THE_MOST, test::TAKE_TOO_MUCH,
        test::WAYS_TO_THE_SCREEN, task::LOW_PRIORITY, level::BACKGROUND, level::NORMAL, level::FRONT, level::SYSTEM, level::URGENT,
        task::LOWERED_ITSELF,
        thread::WITH_LEVEL, thread::LEAST_STACK_BYTES, window::OPEN_TOOL,
    ],
    // Libraries, and what is said about an encrypted connection.
    2 => [
        library::MAGIC, library::tls::TRUST_NOBODY, library::tls::TRUST_EVERYBODYS, library::tls::AGREEING,
        library::tls::OPEN, library::tls::ENDED, library::tls::FAILED, library::tls::TROUBLE_NOT_TRUSTED,
        library::tls::TROUBLE_WRONG_NAME, library::tls::TROUBLE_EXPIRED, library::tls::TROUBLE_NOT_YET,
        library::tls::TROUBLE_SHORT_KEY, library::tls::TROUBLE_WRONG_ORDER, library::tls::TROUBLE_WRONG_PURPOSE,
        library::tls::TROUBLE_FOR_SIGNING, library::tls::TROUBLE_WRONG_SIGNATURE, library::tls::TROUBLE_UNREADABLE,
        library::tls::TROUBLE_UNFIT, library::tls::TROUBLE_CLOCK, library::tls::TROUBLE_NO_RANDOM,
        library::tls::TROUBLE_NO_COMMON_GROUND, library::tls::TROUBLE_NOT_TLS, library::tls::TROUBLE_REFUSED,
        library::tls::TROUBLE_CUT_OFF, library::tls::TROUBLE_BROKEN, library::tls::TROUBLE_SIGNER_EXPIRED,
        library::tls::TROUBLE_SIGNER_NOT_YET,
    ],
    // Security and users.
    2 => [
        disk_lock::AREA_BYTES, disk_lock::ENCRYPTED, disk_lock::HAS_RECOVERY_KEY, disk_lock::KEY_BYTES,
        disk_lock::PASSWORD, disk_lock::RECOVERY_KEY, disk_lock::RECOVERY_TEXT_BYTES, pick::FOLDER, pick::SAVE,
        session::LOCK, session::SIGN_OUT, test::GATE, test::GATE_FAULT, test::GATE_NMI, test::GATE_PLACES,
        test::GATE_REFUSED, test::GUARD_QUESTIONS, test::POWER_CUT, user::ADMINISTRATOR, user::DELETE_FILES,
        user::HAS_PASSWORD, user::KEEP_FILES, user::KIND, user::NAME, user::PICTURE, user::SIGNED_IN, user::STANDARD,
    ],
    // The network.
    2 => [
        net::WIFI_UNUSED, net::STATE_SAFE_MODE, net::STATE_ADAPTER_UNUSED, net::STATE_BLOCKED, net::SIX_ON, net::SIX_ROUTER,
        net::SIX_WANTS_DHCP, net::SIX_CHECKED, net::SIX_USED, net::SIX_TAKEN, net::SIX_OLD, net::BOTH, net::NEIGHBOURS,
        net::SOCKETS, net::GOES_ON,
    ],
    // The firewall.
    2 => [
        firewall::PROGRAMS, firewall::CONNECTIONS, firewall::KEPT_OUT, firewall::NETWORKS, firewall::END, firewall::FORGET,
        firewall::RUNS, firewall::OF_THE_SYSTEM, firewall::FOR_NOW, firewall::CAME_IN, firewall::LOCAL, firewall::HOME,
        firewall::SAID, firewall::IS_KNOWN, firewall::WAITS, firewall::OPEN_TO_LOCAL, firewall::OPEN_TO_INTERNET,
    ],
    // Power.
    2 => [
        window::AWAKE, power::SLEEP, test::ACPI_EVENT, test::ACPI_RESOURCES, test::WAKE_VECTOR,
        test::PROCESSORS, test::PROCESSORS_COUNTER, test::PROCESSORS_PRETEND, test::PROCESSORS_TIMERS,
        energy::HAS_BATTERY, energy::PLUGGED_IN, energy::HAS_LID, energy::LID_CLOSED, energy::HAS_BRIGHTNESS,
        energy::CAN_SLEEP, energy::CAN_SLEEP_DEEP, energy::HAS_SPEED, energy::HAS_BUTTON,
        energy::BATTERY_PRESENT, energy::BATTERY_CRITICAL,
        energy::CHARGE_UNKNOWN, energy::CHARGE_DISCHARGING, energy::CHARGE_CHARGING, energy::CHARGE_FULL,
        energy::CHARGE_HOLDING, energy::NOT_KNOWN, energy::NO_TEMPERATURE,
        energy::SPEED_SAVING, energy::SPEED_BALANCED, energy::SPEED_FAST,
        power_control::BRIGHTNESS, power_control::BRIGHTER, power_control::DARKER, power_control::READ_NOW,
    ],
    // The desktop.
    2 => [window::SCALE, window::FULL_SCREEN, event::APPEARANCE, notify::INFO, notify::WARNING, notify::PROBLEM, screen::LIVE],
    // Sound.
    2 => [event::MEDIA],
    // Files that stay open.
    2 => [
        handle::INPUT, handle::OUTPUT, handle::ERRORS, handle::READ, handle::WRITE, handle::CREATE, handle::NEW,
        handle::EMPTY, handle::APPEND, handle::REMOVE_WHEN_CLOSED, handle::CURRENT, handle::ANY, handle::FROM_START,
        handle::FROM_HERE, handle::FROM_END, handle::FREE, handle::SHARED, handle::ALONE, handle::NOTHING, handle::FILE,
        handle::WRITTEN,
    ],
    // Pipes, waiting for several things, and what a program is started with.
    2 => [
        handle::PIPE, handle::TERMINAL, handle::LIKE_A_TERMINAL,
        poll::HANDLE, poll::SOCKET, poll::PROGRAM, poll::WINDOW, poll::SOUND, poll::ANY_WINDOW, poll::READ, poll::WRITE,
        poll::ENDED, poll::FAILED, poll::ASKED,
        start::CAPTURE, start::DETACHED, start::OWN_ENVIRONMENT, start::NOTHING,
    ],
    2 => [
        sound::RATE, sound::FRAME_BYTES, sound::PLAY, sound::RECORD, sound::PAUSE, sound::GO_ON, sound::THROW_AWAY,
        sound::LEVEL, sound::FINISH, sound::PAUSED, sound::NOT_HEARD, sound::IN_USE, sound::HEADPHONES, sound::EMPTY,
        sound::SILENT, sound::OUTPUT, sound::INPUT, sound::STREAM,
    ],
    // Buses and devices.
    2 => [
        usb::FREE, usb::SYSTEM, usb::PROGRAM, usb::SPEED_LOW, usb::SPEED_FULL, usb::SPEED_HIGH, usb::SPEED_SUPER,
        usb::PACKET_HEAD, usb::PACKET_WHOLE, usb::PACKET_LOST,
    ],
    2 => [
        bluetooth::ADAPTER_NONE, bluetooth::ADAPTER_OFF, bluetooth::ADAPTER_STARTING, bluetooth::ADAPTER_ON,
        bluetooth::ADAPTER_NEEDS_FILE, bluetooth::ADAPTER_LOW_ENERGY, bluetooth::ADAPTER_FAILED, bluetooth::ADAPTER_SAFE_MODE,
        bluetooth::PAIRING_NONE, bluetooth::PAIRING_BEGUN, bluetooth::PAIRING_COMPARE, bluetooth::PAIRING_TYPE,
        bluetooth::PAIRING_UNPROVEN, bluetooth::PAIRING_DONE, bluetooth::PAIRING_FAILED,
        bluetooth::KIND_OTHER, bluetooth::KIND_KEYBOARD, bluetooth::KIND_MOUSE, bluetooth::KIND_BOTH, bluetooth::KIND_INPUT,
        bluetooth::DEVICE_NEARBY, bluetooth::DEVICE_LOW_ENERGY, bluetooth::DEVICE_AWAY, bluetooth::DEVICE_CONNECTING,
        bluetooth::DEVICE_CONNECTED,
        bluetooth::WHY_NOTHING, bluetooth::WHY_NO_ANSWER, bluetooth::WHY_LOST, bluetooth::WHY_ENDED, bluetooth::WHY_DECLINED,
        bluetooth::WHY_WRONG_CODE, bluetooth::WHY_FORGOT_US, bluetooth::WHY_IMPOSTOR, bluetooth::WHY_NOT_ENCRYPTED,
        bluetooth::WHY_NO_INPUT_DEVICE, bluetooth::WHY_NOT_USABLE, bluetooth::WHY_BY_USER, bluetooth::WHY_ADAPTER_OFF,
        bluetooth::WHY_BUSY, bluetooth::WHY_PAIRED_ALREADY, bluetooth::WHY_TOO_MANY, bluetooth::WHY_LOW_ENERGY,
        bluetooth::WHY_OTHER,
        bluetooth::SCAN, bluetooth::STOP_SCAN, bluetooth::PAIR, bluetooth::CONFIRM, bluetooth::REFUSE, bluetooth::CONNECT,
        bluetooth::DISCONNECT, bluetooth::FORGET,
    ],
};

/// Every limit: how much of something a program can count on. One may be
/// raised, and is never lowered.
pub const LIMITS: &[Number] = numbers! {
    1 => [
        layout::STACK_BYTES,
        clipboard::MAX_BYTES, drag::MAX_BYTES, drag::MAX_LABEL,
        net::MAX_SOCKETS, net::MAX_DATAGRAM, net::MAX_ADDRESSES,
    ],

    // The core of the kernel.
    2 => [
        thread::MAX_THREADS, thread::MAX_STACK_BYTES, thread::USUAL_STACK_BYTES,
        window::MAX_WINDOWS, window::MAX_POSTED, library::MAX_NAME_BYTES,
    ],
    // What keeps programs apart, in builds for tests.
    2 => [test::GATE_PLACE_COUNT, test::GATE_HIDDEN],
    // Installing and starting the system.
    2 => [disk::MAX_BYTES, disk::MAX_CLAIMS, disk::CLOSE_VOLUMES],
    // Disks and file systems.
    2 => [volume::MAX_REPORT_BYTES],
    // Random numbers.
    2 => [random::MAX_BYTES],
    // The network.
    2 => [net::MAX_ADDRESSES_OF_BOTH, net::MAX_DATAGRAM_SIX],
    // Security and users.
    2 => [user::MOST, user::MAX_NAME_BYTES],
    // The desktop.
    2 => [notify::MAX_BYTES],
    // Sound.
    2 => [sound::MAX_STREAMS, sound::QUEUE_FRAMES],
    // Files that stay open.
    2 => [handle::MAX_HANDLES, handle::MAX_PARTS],
    // Pipes, waiting for several things, and what a program is started with.
    2 => [handle::PIPE_BYTES, handle::PIPE_TOGETHER, poll::MOST, start::MAX_ENVIRONMENT_BYTES],
    // Buses and devices.
    2 => [usb::MAX_BYTES, usb::MAX_OPEN, bluetooth::SCAN_MS],
};

/// Every structure that crosses the border between a program and the kernel ([`crate::Plain`]), or between a
/// program and a library.
pub const RECORDS: &[Record] = records! {
    1 => StartInfo {
        abi: u32, program: u32, flags: u64, arguments: u64, arguments_len: u64, path: u64, path_len: u64,
    },
    1 => DateTime { year: u16, month: u8, day: u8, hour: u8, minute: u8, second: u8, valid: u8 },
    1 => MemoryInfo { used: u64, limit: u64 },
    1 => DirEntry { size: u64, modified: DateTime, flags: u32, name_len: u32 },
    1 => VolumeInfo { total_bytes: u64, free_bytes: u64, cluster_bytes: u32, label_len: u32, label: [u8; 32] },
    1 => ExitInfo { kind: u32, code: i32, reason_len: u32, reserved: u32, reason: [u8; 160] },
    1 => WindowInfo { id: u32, width: u32, height: u32, background: u32, layout: u64 },
    1 => SystemInfo {
        memory_bytes: u64, memory_free_bytes: u64, screen_width: u32, screen_height: u32, native_width: u32,
        native_height: u32, version_len: u32, processor_len: u32, version: [u8; 32], processor: [u8; 64],
    },
    1 => TaskList { now: u64, max_tasks: u32, count: u32 },
    1 => TaskRecord {
        cpu_time: u64, memory_bytes: u64, slot: u32, program: u32, window: u32, unanswered_ms: u32, flags: u32,
        icon: u32, name_len: u32, name: [u8; 92],
    },
    1 => NetInfo {
        sent_frames: u64, sent_bytes: u64, received_frames: u64, received_bytes: u64, dropped: u64, state: u32,
        source: u32, speed: u32, lease: u32, lease_left: u32, clock: u32, clock_seconds_ago: u32,
        clock_zone_minutes: i32, adapter_len: u32, place_len: u32, name_len: u32, dns_count: u32, address: [u8; 4],
        gateway: [u8; 4], dhcp_server: [u8; 4], clock_server: [u8; 4], dns: [[u8; 4]; 3], mac: [u8; 6], prefix: u8,
        flags: u8, adapter: [u8; 48], place: [u8; 12], name: [u8; 64],
    },
    1 => Endpoint { address: [u8; 4], port: u16, reserved: u16 },
    1 => PingReply { micros: u32, ttl: u32, bytes: u32, from: [u8; 4] },
    1 => NeighbourRecord { address: [u8; 4], mac: [u8; 6], reserved: [u8; 2], age_seconds: u32 },
    1 => SocketRecord {
        program: u32, local_port: u16, remote_port: u16, local: [u8; 4], remote: [u8; 4], kind: u8, state: u8,
        name_len: u8, reserved: u8, name: [u8; 28],
    },
    // The core of the kernel.
    2 => SystemState {
        processors: u32, processors_in_use: u32, memory_bytes: u64, memory_free: u64, kept_back: u64, kernel_heap: u64,
        programs_ended_for_memory: u32, swap_off: u32, swap_bytes: u64, swap_free: u64, swapped_out: u64, swapped_in: u64,
        touchpads: u32, threads: u32, most_threads: u32, reserved_behind: u32,
    },
    2 => ThreadSpec {
        entry: u64, argument: u64, stack_bytes: u64, base: u64, name: u64, name_len: u32, level: u32, flags: u32,
        reserved: u32,
    },
    2 => LibraryHead { magic: u64, interface: u32, bytes: u32 },
    2 => TlsTrouble { code: u32, texts: u32, numbers: [u64; 2] },
    2 => TlsTable {
        head: LibraryHead,
        trust_new: extern "sysv64" fn(u64) -> u64,
        trust_add: unsafe extern "sysv64" fn(u64, *const u8, u64, *mut TlsTrouble) -> u64,
        trust_drop: unsafe extern "sysv64" fn(u64),
        open: unsafe extern "sysv64" fn(u64, *const u8, u64, u64) -> u64,
        state: unsafe extern "sysv64" fn(u64) -> u64,
        give: unsafe extern "sysv64" fn(u64, *const u8, u64) -> u64,
        take: unsafe extern "sysv64" fn(u64, *mut u8, u64) -> u64,
        write: unsafe extern "sysv64" fn(u64, *const u8, u64) -> u64,
        read: unsafe extern "sysv64" fn(u64, *mut u8, u64) -> u64,
        end: unsafe extern "sysv64" fn(u64) -> u64,
        trouble: unsafe extern "sysv64" fn(u64, *mut TlsTrouble),
        text: unsafe extern "sysv64" fn(u64, u64, *mut u8, u64) -> u64,
        close: unsafe extern "sysv64" fn(u64),
    },
    2 => WindowSpec {
        title: u64, title_len: u32, flags: u32, width: u32, height: u32, min_width: u32, min_height: u32,
    },
    // Installing and starting the system.
    2 => DiskRecord {
        sectors: u64, number: u32, flags: u32, bus: u32, sector_bytes: u32, name_len: u32, serial_len: u32, name: [u8; 64],
        serial: [u8; 32],
    },
    2 => BootInfo {
        flags: u32, secure_boot: u32, boot_disk: u32, boot_partition: u32, boot_first: u64, boot_sectors: u64,
        boot_guid: [u8; 16], root_disk: u32, root_partition: u32, root_guid: [u8; 16], refused: [u8; 24],
        before: [u8; 24], failed: [u8; 24], offers: u32, next: u32,
    },
    // Security and users.
    2 => UserInfo { number: u32, kind: u32, picture: u32, flags: u32, name: [u8; 64], folder: [u8; 8] },
    2 => PickRequest { folder: u64, name: u64, folder_len: u32, name_len: u32, window: u32, flags: u32 },
    2 => NewDiskLock { bytes: u64, recovery: [u8; 48], key: [u8; 64], area: [u8; 4096] },
    2 => DiskLockInfo { flags: u32, passwords: u32 },
    // Disks and file systems.
    2 => VolumeRecord {
        id: u32, disk: u32, partition: u32, content: u32, flags: u32, progress: u32, total_bytes: u64, free_bytes: u64,
        first_sector: u64, sectors: u64, files: u32, most_files: u32, cluster_bytes: u32, name_len: u16, path_len: u16,
    },
    // The network.
    2 => Address6 { address: [u8; 16], valid_left: u32, prefix: u8, state: u8, reserved: [u8; 2] },
    2 => NetInfo6 {
        flags: u32, address_count: u32, dns_count: u32, reserved: u32, router: [u8; 16], dns: [[u8; 16]; 2],
        addresses: [Address6; 6],
    },
    2 => Endpoint6 { address: [u8; 16], port: u16, reserved: [u8; 6] },
    2 => PeerRecord {
        local: [u8; 16], remote: [u8; 16], local_port: u16, remote_port: u16, program: u32, kind: u8, state: u8, name_len: u8,
        mac: [u8; 6], reserved: [u8; 3], age_seconds: u32, name: [u8; 28],
    },
    // The firewall.
    2 => TrafficRecord {
        sent: u64, received: u64, flags: u32, connections: u32, name_len: u16, place_len: u16, reserved: u32,
    },
    2 => ConnectionRecord {
        number: u64, sent: u64, received: u64, program: u32, seconds: u32, address: [u8; 16], port: u16, local_port: u16,
        kind: u8, state: u8, flags: u8, reserved: u8, name_len: u16, host_len: u16, place_len: u16, reserved2: u16,
    },
    2 => KeptOutRecord {
        last: DateTime, address: [u8; 16], times: u32, port: u16, kind: u8, flags: u8, name_len: u16, host_len: u16,
        place_len: u16, reserved: u16,
    },
    2 => NetworkRecord { address: [u8; 16], prefix: u8, flags: u8, router: [u8; 6] },
    // Files that stay open.
    2 => HandleState {
        kind: u32, flags: u32, size: u64, position: u64, changed: DateTime, volume: u32, reserved: u32, file: u64,
    },
    // Pipes, waiting for several things, and what a program is started with.
    2 => PollRecord { kind: u32, number: u32, wanted: u32, happened: u32 },
    2 => Text { address: u64, length: u64 },
    2 => StartRecord {
        path: Text, arguments: Text, folder: Text, environment: Text, handles: [u32; 3], flags: u32,
    },
    // The desktop.
    2 => Appearance { changes: u32, scale: u32, dark: u32, accent: u32, language: [u8; 16] },
    // Sound.
    2 => StreamState { played: u64, missed: u64, queued: u32, ahead: u32, level: u32, flags: u32 },
    2 => SoundRecord {
        kind: u32, flags: u32, program: u32, level: u32, name_len: u32, reserved: u32, name: [u8; 104],
    },
    // Power.
    2 => PowerInfo {
        flags: u32, batteries: u32, percent: u32, charge: u32, minutes: u32, rate_mw: u32, brightness: u32,
        temperature: i32, critical: i32, speed: u32, sleeps: u32, slept_seconds: u32,
    },
    2 => BatteryInfo {
        flags: u32, charge: u32, percent: u32, rate_mw: u32, remaining_mwh: u32, full_mwh: u32, design_mwh: u32,
        voltage_mv: u32, cycles: u32, name_len: u32, model_len: u32, maker_len: u32, name: [u8; 8], model: [u8; 32],
        maker: [u8; 32],
    },
    // The desktop.
    2 => ScreenRecord { number: u32, flags: u32, x: i32, y: i32, width: u32, height: u32 },
    // Buses and devices.
    2 => UsbRecord {
        device: u32, vendor: u16, product: u16, interface: u8, class: u8, subclass: u8, protocol: u8, speed: u8,
        state: u8, reserved: [u8; 2], place: [u8; 24], name: [u8; 56], driver: [u8; 16],
    },
    2 => BluetoothInfo {
        adapter: u64, pairing: u64, number: u32, state: u8, is_scanning: u8, step: u8, why: u8, place: [u8; 24],
        name: [u8; 64],
    },
    2 => BluetoothRecord {
        address: u64, kind: u8, state: u8, why: u8, strength: u8, reserved: [u8; 4], name: [u8; 112],
    },
};
