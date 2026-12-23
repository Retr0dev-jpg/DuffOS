//! Firmware handoff: everything DuffOS asks of UEFI before it takes over.
//!
//! The kernel is itself the UEFI application (`\EFI\BOOT\BOOTX64.EFI`). While
//! boot services are still running it collects the few things it cannot get
//! any other way:
//!
//! * a linear framebuffer from the Graphics Output Protocol,
//! * the address of the ACPI root pointer from the configuration table,
//! * where its own image was loaded,
//! * what it was started from and what it was told to do ([`origin`]),
//! * the live image, if the volume it was started from carries one,
//! * random numbers, if the firmware has a generator,
//! * the final memory map.
//!
//! It then calls `ExitBootServices`. From that point on the firmware is only
//! used for the runtime `ResetSystem` call as a fallback power-off path.

use core::fmt;
use core::ptr::NonNull;

use duffos_kcore::display::{self, Choice, EdidError, Size};
use duffos_registry::system::{PROCESSORS_IN_FILE, parse_processors};
use duffos_registry::{TextSearch, old_settings};
use uefi::boot::{self, AllocateType, OpenProtocolAttributes, OpenProtocolParams, SearchType};
use uefi::runtime::ResetType;
use uefi::{CStr16, Handle, Identify, Status, cstr16};
use uefi::mem::memory_map::{MemoryMap, MemoryMapOwned, MemoryType};
use uefi::proto::console::gop::{EdidDiscovered, GraphicsOutput, Mode, PixelFormat};
use uefi::proto::device_path::DevicePath;
use uefi::proto::loaded_image::LoadedImage;
use uefi::proto::media::file::{File, FileAttribute, FileMode, RegularFile};
use uefi::proto::media::fs::SimpleFileSystem;
use uefi::proto::rng::Rng;
use uefi::proto::unsafe_protocol;
use uefi::table::cfg::ConfigTableEntry;

use crate::arch::{cpu, fpu};
use crate::display::SizeList;
use crate::drivers::framebuffer::{FramebufferInfo, PixelLayout};
use crate::mm::memmap::PAGE_SIZE;
use crate::util::{FixedString, Mib};
use crate::{registry, settings};

pub mod origin;

/// The largest size the kernel takes when neither the user nor the screen
/// says which one to use.
#[cfg(not(feature = "small-screen"))]
const DEFAULT_LIMIT: Size = display::DEFAULT_LIMIT;
/// Test builds only: the smallest screen the desktop is meant for, whatever
/// the user chose and whatever the screen is.
#[cfg(feature = "small-screen")]
const DEFAULT_LIMIT: Size = display::SMALLEST;

/// Identification of the firmware that started the kernel.
pub struct FirmwareInfo {
    pub vendor: FixedString<64>,
    pub firmware_revision: u32,
    pub uefi_major: u16,
    pub uefi_minor: u16,
}

/// Reads vendor and revision from the UEFI system table.
pub fn firmware_info() -> FirmwareInfo {
    let mut vendor = FixedString::new();
    for unit in uefi::system::firmware_vendor().iter() {
        let ch = char::from(*unit);
        vendor.push(if ch.is_ascii_graphic() || ch == ' ' { ch } else { '?' });
    }
    let revision = uefi::system::uefi_revision();
    FirmwareInfo {
        vendor,
        firmware_revision: uefi::system::firmware_revision(),
        uefi_major: revision.major(),
        uefi_minor: revision.minor(),
    }
}

/// Where the firmware loaded the kernel image.
#[derive(Clone, Copy, Debug)]
pub struct ImageInfo {
    pub base: u64,
    pub size: u64,
}

/// Queries the Loaded Image Protocol for the kernel's own image.
pub fn loaded_image() -> Option<ImageInfo> {
    let handle = boot::image_handle();
    let params = OpenProtocolParams {
        handle,
        agent: handle,
        controller: None,
    };
    // SAFETY: GetProtocol on our own image handle; the protocol stays valid
    // for as long as the image is loaded, which is forever.
    let image = unsafe {
        boot::open_protocol::<LoadedImage>(params, OpenProtocolAttributes::GetProtocol).ok()?
    };
    let (base, size) = image.get()?.info();
    Some(ImageInfo {
        base: base as u64,
        size,
    })
}

/// Why no framebuffer could be set up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphicsError {
    /// No handle supports the Graphics Output Protocol.
    NoGraphicsOutput,
    /// GOP exists but offers no mode with a linear framebuffer.
    NoLinearFramebuffer,
}

impl fmt::Display for GraphicsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GraphicsError::NoGraphicsOutput => {
                f.write_str("firmware provides no Graphics Output Protocol")
            }
            GraphicsError::NoLinearFramebuffer => {
                f.write_str("no graphics mode with a linear framebuffer")
            }
        }
    }
}

/// What the firmware says about the screen behind the graphics device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenInfo {
    /// The size the screen names as its own.
    Native(Size),
    /// The firmware has the screen's EDID, but it is of no use.
    Unusable(EdidError),
    /// The firmware passes on no EDID.
    Unknown,
}

impl ScreenInfo {
    pub fn native(self) -> Option<Size> {
        match self {
            ScreenInfo::Native(size) => Some(size),
            _ => None,
        }
    }
}

/// Result of [`init_graphics`].
pub struct GraphicsReport {
    pub framebuffer: FramebufferInfo,
    /// Number of modes the firmware offered.
    pub mode_count: usize,
    /// Whether the kernel switched to a different mode than the firmware's.
    pub mode_changed: bool,
    /// Set if switching to the preferred mode failed and the firmware's mode
    /// was kept.
    pub set_mode_failed: bool,
    /// The sizes the desktop can have, of those the firmware offers.
    pub sizes: SizeList,
    pub screen: ScreenInfo,
    /// The size the kernel asked for and why; `None` if nothing the
    /// firmware offers can be used and its own mode was kept.
    pub choice: Option<Choice>,
}

fn has_linear_framebuffer(format: PixelFormat) -> bool {
    !matches!(format, PixelFormat::BltOnly)
}

/// The size of a mode, if the desktop can use the mode.
fn usable_size(mode: &Mode) -> Option<Size> {
    let info = mode.info();
    let (width, height) = info.resolution();
    let size = Size::new(u32::try_from(width).ok()?, u32::try_from(height).ok()?);
    (has_linear_framebuffer(info.pixel_format()) && display::SMALLEST.fits_in(size)).then_some(size)
}

/// The sizes of the usable modes, and the number of all modes.
fn offered_sizes(gop: &GraphicsOutput) -> (SizeList, usize) {
    let mut sizes = SizeList::new();
    let mut count = 0;
    for mode in gop.modes() {
        count += 1;
        if let Some(size) = usable_size(&mode) {
            sizes.insert(size);
        }
    }
    (sizes, count)
}

/// The EDID Active protocol: the description of the screen the firmware is
/// using, which is the discovered one unless something overrides it. The
/// `uefi` crate only knows the protocol for the discovered description; the
/// two have the same layout.
#[repr(C)]
#[unsafe_protocol("bd8c1056-9f36-44ec-92a8-a6337f817986")]
struct EdidActive {
    size_of_edid: u32,
    edid: *const u8,
}

/// Asks the firmware what the screen behind a graphics device says about
/// itself.
fn screen_info(handle: Handle) -> ScreenInfo {
    let params = || OpenProtocolParams {
        handle,
        agent: boot::image_handle(),
        controller: None,
    };
    let mut info = ScreenInfo::Unknown;
    let mut read = |edid: &[u8]| match display::preferred_size(edid) {
        Ok(size) => {
            info = ScreenInfo::Native(size);
            true
        }
        Err(error) => {
            info = ScreenInfo::Unusable(error);
            false
        }
    };
    // SAFETY: GetProtocol leaves the device with its driver; the protocol
    // is only read, and only within this function.
    if let Ok(active) = unsafe { boot::open_protocol::<EdidActive>(params(), OpenProtocolAttributes::GetProtocol) }
        && let Some(active) = active.get()
        && !active.edid.is_null()
        && active.size_of_edid > 0
    {
        // SAFETY: the firmware keeps `size_of_edid` bytes at `edid` for as
        // long as the protocol is installed.
        let edid = unsafe { core::slice::from_raw_parts(active.edid, active.size_of_edid as usize) };
        if read(edid) {
            return info;
        }
    }
    // SAFETY: as above.
    if let Ok(discovered) =
        unsafe { boot::open_protocol::<EdidDiscovered>(params(), OpenProtocolAttributes::GetProtocol) }
        && let Some(edid) = discovered.get().and_then(EdidDiscovered::edid)
        && !edid.is_empty()
    {
        read(edid);
    }
    info
}

fn describe(gop: &mut GraphicsOutput) -> Option<FramebufferInfo> {
    let info = gop.current_mode_info();
    let (width, height) = info.resolution();
    let layout = match info.pixel_format() {
        PixelFormat::Rgb => PixelLayout::RGB,
        PixelFormat::Bgr => PixelLayout::BGR,
        PixelFormat::Bitmask => {
            let mask = info.pixel_bitmask()?;
            PixelLayout::from_masks(mask.red, mask.green, mask.blue)?
        }
        PixelFormat::BltOnly => return None,
    };
    let stride = info.stride();
    let mut framebuffer = gop.frame_buffer();
    let base = framebuffer.as_mut_ptr() as u64;
    let size = framebuffer.size();
    // Reject descriptions that would let drawing run past the buffer.
    let needed = stride.checked_mul(height)?.checked_mul(4)?;
    if base == 0 || width == 0 || height == 0 || width > stride || needed > size {
        return None;
    }
    Some(FramebufferInfo {
        base,
        size,
        width,
        height,
        stride,
        layout,
    })
}

/// Finds a graphics device, selects a video mode and returns its framebuffer.
/// `chosen` is the size the user chose in Settings, if any.
pub fn init_graphics(chosen: Option<Size>) -> Result<GraphicsReport, GraphicsError> {
    let handles = boot::locate_handle_buffer(SearchType::ByProtocol(&GraphicsOutput::GUID))
        .map_err(|_| GraphicsError::NoGraphicsOutput)?;
    let agent = boot::image_handle();

    for &handle in handles.iter() {
        let params = OpenProtocolParams {
            handle,
            agent,
            controller: None,
        };
        // SAFETY: GetProtocol does not take ownership of the device, and the
        // protocol is only used before boot services are exited.
        let Ok(mut gop) = (unsafe {
            boot::open_protocol::<GraphicsOutput>(params, OpenProtocolAttributes::GetProtocol)
        }) else {
            continue;
        };
        let Some(gop) = gop.get_mut() else {
            continue;
        };

        let before = gop.current_mode_info().resolution();
        let (sizes, mode_count) = offered_sizes(gop);
        let screen = screen_info(handle);
        // A test build for the smallest screen takes that one, whatever
        // the user chose and whatever the screen is.
        let (chosen, native) = if cfg!(feature = "small-screen") { (None, None) } else { (chosen, screen.native()) };
        let choice = display::choose(sizes.as_slice(), chosen, native, DEFAULT_LIMIT);
        let wanted = choice.and_then(|choice| gop.modes().find(|mode| usable_size(mode) == Some(choice.size)));
        let mut set_mode_failed = false;
        if let Some(mode) = wanted
            && (mode.info().resolution() != before
                || !has_linear_framebuffer(gop.current_mode_info().pixel_format()))
            {
                set_mode_failed = gop.set_mode(&mode).is_err();
            }
        if !has_linear_framebuffer(gop.current_mode_info().pixel_format()) {
            continue;
        }
        if let Some(framebuffer) = describe(gop) {
            return Ok(GraphicsReport {
                framebuffer,
                mode_count,
                mode_changed: (framebuffer.width, framebuffer.height) != before,
                set_mode_failed,
                sizes,
                screen,
                choice,
            });
        }
    }
    Err(GraphicsError::NoLinearFramebuffer)
}

/// The files on the DuffOS volume that can say which size of the screen the
/// user chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoredIn {
    /// The file of the registry that holds the system's own settings.
    Registry,
    /// The settings file of DuffOS 0.3, on a volume that no system with a
    /// registry has started from yet.
    OldSettings,
}

impl StoredIn {
    /// The files in the order they are looked into. The old file only
    /// counts where the registry has no file, which is also when the
    /// registry takes it over later in the boot.
    const ALL: [StoredIn; 2] = [StoredIn::Registry, StoredIn::OldSettings];

    /// The file as the kernel names it, for the log.
    pub fn path(self) -> &'static str {
        match self {
            StoredIn::Registry => registry::SYSTEM_FILE,
            StoredIn::OldSettings => registry::OLD_SETTINGS_FILE,
        }
    }

    /// The file as the firmware names it.
    fn firmware_path(self) -> &'static CStr16 {
        match self {
            StoredIn::Registry => cstr16!("\\System\\Registry\\system.txt"),
            StoredIn::OldSettings => cstr16!("\\System\\settings.txt"),
        }
    }

    /// What the size of the screen is called in the file.
    fn key(self) -> &'static str {
        match self {
            StoredIn::Registry => settings::SCREEN_SIZE_IN_FILE,
            StoredIn::OldSettings => old_settings::SCREEN_SIZE,
        }
    }
}

/// What became of the look for the screen size the user chose in Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoredScreen {
    /// This size is stored, in this file.
    Size(Size, StoredIn),
    /// What is stored leaves the choice to the system.
    Automatic,
    /// There is a DuffOS volume, but nothing was ever set on it.
    NoSettings,
    /// The firmware shows no other volume on the disk the kernel was started
    /// from: a live medium, or a disk laid out by something else.
    NoVolume,
    /// The file is there and cannot be read.
    Unreadable(StoredIn, Status),
}

/// The firmware hands a file over in pieces of this size.
const PIECE_BYTES: usize = 512;

/// The bytes of a device path up to its last node, which is the one that
/// tells the partitions of a disk apart.
fn path_of_disk(path: &DevicePath) -> &[u8] {
    let mut total = 0;
    let mut last = 0;
    for node in path.node_iter() {
        last = usize::from(node.length());
        total += last;
    }
    path.as_bytes().get(..total - last).unwrap_or(&[])
}

/// Asks the firmware for the volume the kernel was started from.
fn boot_volume() -> Option<Handle> {
    let agent = boot::image_handle();
    let params = OpenProtocolParams {
        handle: agent,
        agent,
        controller: None,
    };
    // SAFETY: GetProtocol on our own image handle; the protocol is only read,
    // and only within this function.
    let image = unsafe { boot::open_protocol::<LoadedImage>(params, OpenProtocolAttributes::GetProtocol) }.ok()?;
    image.get()?.device()
}

/// Shows `take` a file on a volume, up to `limit` bytes of it, which the
/// firmware reads piece by piece. `Ok(false)` if the volume has no such file.
fn read_pieces(volume: Handle, path: &CStr16, limit: usize, take: &mut dyn FnMut(&[u8])) -> Result<bool, Status> {
    let params = OpenProtocolParams {
        handle: volume,
        agent: boot::image_handle(),
        controller: None,
    };
    // SAFETY: GetProtocol leaves the volume with the firmware's own drivers,
    // and the protocol is only used within this function.
    let mut file_system =
        unsafe { boot::open_protocol::<SimpleFileSystem>(params, OpenProtocolAttributes::GetProtocol) }
            .map_err(|error| error.status())?;
    let file_system = file_system.get_mut().ok_or(Status::UNSUPPORTED)?;
    let mut root = file_system.open_volume().map_err(|error| error.status())?;
    let handle = match root.open(path, FileMode::Read, FileAttribute::empty()) {
        Ok(handle) => handle,
        Err(error) if error.status() == Status::NOT_FOUND => return Ok(false),
        Err(error) => return Err(error.status()),
    };
    let mut file = handle.into_regular_file().ok_or(Status::UNSUPPORTED)?;
    let mut piece = [0u8; PIECE_BYTES];
    let mut left = limit;
    while left > 0 {
        match file.read(&mut piece[..left.min(PIECE_BYTES)]) {
            Ok(0) => break,
            Ok(read) => {
                take(&piece[..read]);
                left -= read;
            }
            Err(error) => return Err(error.status()),
        }
    }
    Ok(true)
}

/// Looks up the screen size the user chose in Settings.
///
/// The size of the screen has to be asked for while boot services run, long
/// before the kernel has a disk driver, a file system and memory of its own
/// to give out. So the firmware reads the file of the registry that holds
/// the setting, and the one line that matters is picked out of it as it
/// comes: the firmware shows every FAT volume it finds, and the DuffOS
/// volume is the one that shares its disk with the volume the kernel was
/// started from.
///
/// A change to the registry that was cut short between its last two steps
/// leaves the new text beside the place of the file for one start. That
/// start does not find the size here and leaves it to the system; the
/// registry service puts the text in its place a moment later.
///
/// How many processors are to be used stands in the same file and is wanted
/// before there is a disk as well: that goes into `processors`, which stays what
/// it is if nothing is set.
pub fn stored_screen_size(processors: &mut u32) -> StoredScreen {
    let agent = boot::image_handle();
    let get = |handle| OpenProtocolParams {
        handle,
        agent,
        controller: None,
    };
    let Some(boot_volume) = boot_volume() else {
        return StoredScreen::NoVolume;
    };
    // SAFETY: GetProtocol on the handles of volumes; the protocols are only
    // read, and only within this function.
    let Ok(boot_path) = (unsafe { boot::open_protocol::<DevicePath>(get(boot_volume), OpenProtocolAttributes::GetProtocol) })
    else {
        return StoredScreen::NoVolume;
    };
    let Some(boot_disk) = boot_path.get().map(path_of_disk).filter(|disk| !disk.is_empty()) else {
        return StoredScreen::NoVolume;
    };
    let Ok(volumes) = boot::locate_handle_buffer(SearchType::ByProtocol(&SimpleFileSystem::GUID)) else {
        return StoredScreen::NoVolume;
    };

    let mut outcome = StoredScreen::NoVolume;
    for &volume in volumes.iter().filter(|&&volume| volume != boot_volume) {
        // SAFETY: as above.
        let Ok(path) = (unsafe { boot::open_protocol::<DevicePath>(get(volume), OpenProtocolAttributes::GetProtocol) })
        else {
            continue;
        };
        if path.get().map(path_of_disk) != Some(boot_disk) {
            continue;
        }
        for stored_in in StoredIn::ALL {
            let mut searches = [TextSearch::new(stored_in.key()), TextSearch::new(PROCESSORS_IN_FILE)];
            // The registry reads no file that is larger than this; what
            // follows in one that is says nothing here either.
            let limit = duffos_registry::MAX_FILE_BYTES;
            let mut take = |piece: &[u8]| searches.iter_mut().for_each(|search| search.push(piece));
            match read_pieces(volume, stored_in.firmware_path(), limit, &mut take) {
                // A value that is no size leaves the choice to the system,
                // like no value at all; the settings say later in the boot
                // what is wrong with it.
                Ok(true) => {
                    let [search, for_processors] = &mut searches;
                    if let Some(count) = for_processors.finish().and_then(parse_processors) {
                        *processors = count;
                    }
                    return match search.finish().and_then(Size::parse) {
                        Some(size) => StoredScreen::Size(size, stored_in),
                        None => StoredScreen::Automatic,
                    };
                }
                Ok(false) => outcome = StoredScreen::NoSettings,
                Err(status) => {
                    outcome = StoredScreen::Unreadable(stored_in, status);
                    break;
                }
            }
        }
    }
    outcome
}

/// Where a live medium keeps its disk image, on the volume the firmware
/// started the kernel from. The image builder (`xtask`) puts it there.
const LIVE_IMAGE_PATH: &CStr16 = cstr16!("\\DUFFOS\\LIVE.IMG");
/// The same path, for the log.
pub const LIVE_IMAGE_NAME: &str = "\\DUFFOS\\LIVE.IMG";
/// Memory that must stay free for the kernel itself once the live image is
/// loaded. At 1280x800 the desktop needs about 12 MiB.
const LIVE_IMAGE_HEADROOM: u64 = 16 * 1024 * 1024;
/// Bytes per sector of the disk image.
const LIVE_IMAGE_SECTOR: u64 = 512;
/// The image is kept in pieces of this size. Memory the firmware has left
/// over is rarely in one piece as large as the whole image.
const LIVE_IMAGE_CHUNK: u64 = 1024 * 1024;
const LIVE_IMAGE_CHUNK_PAGES: usize = (LIVE_IMAGE_CHUNK / PAGE_SIZE) as usize;
/// Larger than any image the builder makes; a size beyond it is nonsense.
const LIVE_IMAGE_MAX_BYTES: u64 = 1024 * 1024 * 1024;

/// A disk image the firmware read into memory for the kernel. All of the
/// memory is of the UEFI type "loader data" and belongs to the kernel alone.
#[derive(Clone, Copy, Debug)]
pub struct LiveImage {
    /// Physical address of a table with the physical address of each piece
    /// of the image, as 64-bit numbers.
    chunk_table: u64,
    /// Number of pieces.
    pub chunks: usize,
    /// Size of each piece in bytes. The last one is this large as well; what
    /// follows the end of the image in it is zero.
    pub chunk_bytes: u64,
    /// Size of the image.
    pub bytes: u64,
}

impl LiveImage {
    /// The addresses of the pieces of the image, in their order.
    pub fn chunk_addresses(&self) -> &'static [u64] {
        // SAFETY: `load_live_image` filled a table of `chunks` entries at
        // this page-aligned address, in memory that is never given back to
        // the firmware or handed out by the kernel's allocators, and nothing
        // writes to it afterwards.
        unsafe { core::slice::from_raw_parts(self.chunk_table as *const u64, self.chunks) }
    }
}

/// Why the live image could not be looked for or loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveImageError {
    /// The firmware does not say which volume the kernel came from, or
    /// offers no file system on it.
    NoBootVolume,
    /// The file system of the boot volume could not be opened or searched.
    Volume(Status),
    /// The path names something other than a file.
    NotAFile,
    /// The file is empty, too large or not a whole number of sectors.
    BadSize(u64),
    /// Loading the image would leave the kernel too little memory.
    NotEnoughMemory { needed: u64, free: u64 },
    /// The firmware did not hand out the memory it reports as free.
    Allocate(Status),
    /// Reading the file failed.
    Read(Status),
    /// The firmware delivered less than the size of the file.
    Truncated { read: u64, bytes: u64 },
}

impl fmt::Display for LiveImageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            LiveImageError::NoBootVolume => {
                f.write_str("the firmware gives no access to the volume the kernel was started from")
            }
            LiveImageError::Volume(status) => write!(f, "the boot volume cannot be read ({status:?})"),
            LiveImageError::NotAFile => write!(f, "{LIVE_IMAGE_NAME} is not a file"),
            LiveImageError::BadSize(bytes) => {
                write!(f, "{LIVE_IMAGE_NAME} is {bytes} bytes long, which is not the size of a disk image")
            }
            LiveImageError::NotEnoughMemory { needed, free } => write!(
                f,
                "not enough memory: the image takes {} and the system needs {} more, but {} are free",
                Mib(needed),
                Mib(LIVE_IMAGE_HEADROOM),
                Mib(free)
            ),
            LiveImageError::Allocate(status) => {
                write!(f, "the firmware did not provide the memory for the image ({status:?})")
            }
            LiveImageError::Read(status) => write!(f, "reading {LIVE_IMAGE_NAME} failed ({status:?})"),
            LiveImageError::Truncated { read, bytes } => {
                write!(f, "the firmware delivered {read} of the {bytes} bytes of {LIVE_IMAGE_NAME}")
            }
        }
    }
}

/// Free memory as the firmware counts it, in bytes.
fn free_memory() -> u64 {
    match boot::memory_map(MemoryType::LOADER_DATA) {
        Ok(map) => map
            .entries()
            .filter(|descriptor| descriptor.ty == MemoryType::CONVENTIONAL)
            .map(|descriptor| descriptor.page_count.saturating_mul(PAGE_SIZE))
            .sum(),
        Err(_) => 0,
    }
}

/// Looks for a live image on the volume the kernel was started from and, if
/// there is one, has the firmware read it into memory.
///
/// A medium that DuffOS has no driver for (a CD, a USB stick) can still be
/// read by the firmware that started the kernel from it, as long as boot
/// services run. The kernel uses that to take a copy of a small disk with the
/// root file system along; `Ok(None)` means that the boot volume carries no
/// such image, which is the case on an ordinary disk.
pub fn load_live_image() -> Result<Option<LiveImage>, LiveImageError> {
    let device = boot_volume().ok_or(LiveImageError::NoBootVolume)?;
    let params = OpenProtocolParams {
        handle: device,
        agent: boot::image_handle(),
        controller: None,
    };
    // SAFETY: GetProtocol leaves the volume with the firmware's own drivers,
    // and the protocol is only used within this function.
    let mut file_system =
        unsafe { boot::open_protocol::<SimpleFileSystem>(params, OpenProtocolAttributes::GetProtocol) }
            .map_err(|_| LiveImageError::NoBootVolume)?;
    let file_system = file_system.get_mut().ok_or(LiveImageError::NoBootVolume)?;
    let mut root = file_system.open_volume().map_err(|error| LiveImageError::Volume(error.status()))?;
    let handle = match root.open(LIVE_IMAGE_PATH, FileMode::Read, FileAttribute::empty()) {
        Ok(handle) => handle,
        Err(error) if error.status() == Status::NOT_FOUND => return Ok(None),
        Err(error) => return Err(LiveImageError::Volume(error.status())),
    };
    let mut file = handle.into_regular_file().ok_or(LiveImageError::NotAFile)?;

    // The size of a file is where its end is.
    let read_error = |error: uefi::Error| LiveImageError::Read(error.status());
    file.set_position(RegularFile::END_OF_FILE).map_err(read_error)?;
    let bytes = file.get_position().map_err(read_error)?;
    file.set_position(0).map_err(read_error)?;
    if bytes == 0 || !bytes.is_multiple_of(LIVE_IMAGE_SECTOR) || bytes > LIVE_IMAGE_MAX_BYTES {
        return Err(LiveImageError::BadSize(bytes));
    }
    let free = free_memory();
    if free < bytes + LIVE_IMAGE_HEADROOM {
        return Err(LiveImageError::NotEnoughMemory { needed: bytes, free });
    }

    let chunks = bytes.div_ceil(LIVE_IMAGE_CHUNK) as usize;
    let table_pages = (chunks * size_of::<u64>()).div_ceil(PAGE_SIZE as usize);
    let table_memory = allocate_zeroed(table_pages)?;
    // SAFETY: `allocate_zeroed` returned `table_pages` pages of initialized
    // memory that belong to this program alone. A page is aligned for a
    // 64-bit number, and the pages hold `chunks` of them.
    let table = unsafe { core::slice::from_raw_parts_mut(table_memory.as_ptr().cast::<u64>(), chunks) };

    let mut loaded = 0;
    let mut outcome = Ok(());
    for slot in table.iter_mut() {
        match load_chunk(&mut file, loaded, bytes) {
            Ok((address, read)) => {
                *slot = address;
                loaded += read;
            }
            Err(error) => {
                outcome = Err(error);
                break;
            }
        }
    }
    if let Err(error) = outcome {
        // Everything goes back to the firmware; a zero in the table is a
        // piece that was never loaded.
        for &address in table.iter() {
            if let Some(memory) = NonNull::new(address as *mut u8) {
                // SAFETY: the address is that of a piece `load_chunk`
                // allocated, which nothing refers to any more.
                let _ = unsafe { boot::free_pages(memory, LIVE_IMAGE_CHUNK_PAGES) };
            }
        }
        // SAFETY: the pages come from `allocate_zeroed` above, and `table`,
        // the only reference into them, is not used again.
        let _ = unsafe { boot::free_pages(table_memory, table_pages) };
        return Err(error);
    }
    Ok(Some(LiveImage {
        chunk_table: table_memory.as_ptr() as u64,
        chunks,
        chunk_bytes: LIVE_IMAGE_CHUNK,
        bytes,
    }))
}

/// Asks the firmware for `pages` pages of memory for the kernel to keep, and
/// fills them with zeros.
fn allocate_zeroed(pages: usize) -> Result<NonNull<u8>, LiveImageError> {
    let memory = boot::allocate_pages(AllocateType::AnyPages, MemoryType::LOADER_DATA, pages)
        .map_err(|error| LiveImageError::Allocate(error.status()))?;
    // SAFETY: the firmware has just handed out these pages to this program
    // alone, and it maps all memory it hands out writable.
    unsafe { core::ptr::write_bytes(memory.as_ptr(), 0, pages * PAGE_SIZE as usize) };
    Ok(memory)
}

/// Reads the next piece of the live image, of which `loaded` of `bytes`
/// bytes have been read so far, into memory of its own. Returns the address
/// of the piece and the number of bytes read into it.
fn load_chunk(file: &mut RegularFile, loaded: u64, bytes: u64) -> Result<(u64, u64), LiveImageError> {
    let wanted = (bytes - loaded).min(LIVE_IMAGE_CHUNK) as usize;
    let memory = allocate_zeroed(LIVE_IMAGE_CHUNK_PAGES)?;
    // SAFETY: `allocate_zeroed` returned one piece of initialized memory
    // that belongs to this program alone, and `wanted` does not exceed it.
    let buffer = unsafe { core::slice::from_raw_parts_mut(memory.as_ptr(), wanted) };
    let outcome = match file.read(buffer) {
        Ok(read) if read == wanted => Ok((memory.as_ptr() as u64, wanted as u64)),
        Ok(read) => Err(LiveImageError::Truncated {
            read: loaded + read as u64,
            bytes,
        }),
        Err(error) => Err(LiveImageError::Read(error.status())),
    };
    if outcome.is_err() {
        // SAFETY: the pages come from `allocate_zeroed` above, and `buffer`,
        // the only reference into them, is not used again.
        let _ = unsafe { boot::free_pages(memory, LIVE_IMAGE_CHUNK_PAGES) };
    }
    outcome
}

/// Location of the ACPI Root System Description Pointer.
#[derive(Clone, Copy, Debug)]
pub struct RsdpLocation {
    pub address: u64,
    /// `true` if found under the ACPI 2.0+ GUID (the structure has an XSDT).
    pub acpi2: bool,
}

/// Looks up the ACPI RSDP in the UEFI configuration table, preferring the
/// ACPI 2.0 entry.
pub fn find_rsdp() -> Option<RsdpLocation> {
    uefi::system::with_config_table(|entries| {
        let find = |guid| {
            entries
                .iter()
                .find(|entry| entry.guid == guid)
                .map(|entry| entry.address as u64)
                .filter(|&address| address != 0)
        };
        find(ConfigTableEntry::ACPI2_GUID)
            .map(|address| RsdpLocation {
                address,
                acpi2: true,
            })
            .or_else(|| {
                find(ConfigTableEntry::ACPI_GUID).map(|address| RsdpLocation {
                    address,
                    acpi2: false,
                })
            })
    })
}

/// Asks the firmware for random numbers. `None` if it has no generator, or
/// none that answers.
pub fn random_numbers() -> Option<[u8; 64]> {
    let agent = boot::image_handle();
    let generators = boot::locate_handle_buffer(SearchType::ByProtocol(&Rng::GUID)).ok()?;
    generators.iter().find_map(|&handle| {
        let params = OpenProtocolParams {
            handle,
            agent,
            controller: None,
        };
        // SAFETY: GetProtocol leaves the generator with the firmware's own
        // drivers, and the protocol is only used within this function.
        let mut generator =
            unsafe { boot::open_protocol::<Rng>(params, OpenProtocolAttributes::GetProtocol) }.ok()?;
        let mut numbers = [0; 64];
        generator.get_mut()?.get_rng(None, &mut numbers).ok()?;
        Some(numbers)
    })
}

/// What the firmware can be asked to do with the machine after boot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirmwareReset {
    PowerOff,
    Restart,
}

/// Asks the firmware to turn the machine off or to restart it, with the
/// UEFI runtime service `ResetSystem`.
///
/// Returns `false` if the firmware offers no runtime services. Returns
/// `true` if the service was called and came back without having done
/// anything, which the specification rules out but firmware does anyway.
///
/// Interrupts must be masked: the firmware knows nothing about the kernel's
/// interrupt handlers and tasks.
pub fn firmware_reset(kind: FirmwareReset) -> bool {
    /// `ResetSystem` as the specification declares it, except that this
    /// type admits that the call can return.
    type ResetSystem = unsafe extern "efiapi" fn(ResetType, Status, usize, *const u8);

    let Some(system_table) = uefi::table::system_table_raw() else {
        return false;
    };
    // SAFETY: the firmware keeps the system table in memory of the type
    // "runtime services data", which stays valid after `ExitBootServices`
    // and which the kernel's page tables map at its physical address.
    let runtime_services = unsafe { system_table.as_ref().runtime_services };
    if runtime_services.is_null() {
        return false;
    }
    // SAFETY: as above, for the table of runtime services.
    let reset_system = unsafe { (*runtime_services).reset_system };
    // SAFETY: both types describe the same function; they differ only in
    // whether the compiler assumes that it returns.
    let reset_system: ResetSystem = unsafe { core::mem::transmute(reset_system) };
    let kind = match kind {
        FirmwareReset::PowerOff => ResetType::SHUTDOWN,
        FirmwareReset::Restart => ResetType::COLD,
    };
    // SAFETY: the kernel never called `SetVirtualAddressMap`, so the runtime
    // services run at their physical addresses, which are mapped (code
    // executable, data writable). The arguments ask for a plain reset
    // without additional data. Firmware code may use the vector registers,
    // so they are lent to it.
    fpu::lend(|| unsafe { reset_system(kind, Status::SUCCESS, 0, core::ptr::null()) });
    true
}

/// Leaves UEFI boot services and returns the final memory map.
///
/// Interrupts are masked on return: the firmware's interrupt handlers are gone
/// and the kernel has not installed its own yet.
///
/// # Safety
///
/// No UEFI boot-services object (protocols, pool allocations) may be used
/// after this call.
pub unsafe fn exit_boot_services() -> MemoryMapOwned {
    // SAFETY: guaranteed by the caller.
    let memory_map = unsafe { boot::exit_boot_services(None) };
    cpu::disable_interrupts();
    memory_map
}
