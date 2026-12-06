//! Firmware handoff: everything DuffOS asks of UEFI before it takes over.
//!
//! The kernel is itself the UEFI application (`\EFI\BOOT\BOOTX64.EFI`). While
//! boot services are still running it collects the few things it cannot get
//! any other way:
//!
//! * a linear framebuffer from the Graphics Output Protocol,
//! * the address of the ACPI root pointer from the configuration table,
//! * where its own image was loaded,
//! * the live image, if the volume it was started from carries one,
//! * the final memory map.
//!
//! It then calls `ExitBootServices`. From that point on the firmware is only
//! used for the runtime `ResetSystem` call as a fallback power-off path.

use core::fmt;
use core::ptr::NonNull;

use uefi::boot::{self, AllocateType, OpenProtocolAttributes, OpenProtocolParams, SearchType};
use uefi::runtime::ResetType;
use uefi::{CStr16, Identify, Status, cstr16};
use uefi::mem::memory_map::{MemoryMap, MemoryMapOwned, MemoryType};
use uefi::proto::console::gop::{GraphicsOutput, Mode, PixelFormat};
use uefi::proto::loaded_image::LoadedImage;
use uefi::proto::media::file::{File, FileAttribute, FileMode, RegularFile};
use uefi::proto::media::fs::SimpleFileSystem;
use uefi::table::cfg::ConfigTableEntry;

use crate::arch::cpu;
use crate::drivers::framebuffer::{FramebufferInfo, PixelLayout};
use crate::mm::memmap::PAGE_SIZE;
use crate::util::{FixedString, Mib};

/// Largest resolution the kernel selects on its own. Larger modes make the
/// 8x16 font hard to read and software rendering needlessly slow.
#[cfg(not(feature = "small-screen"))]
const MAX_WIDTH: usize = 1280;
#[cfg(not(feature = "small-screen"))]
const MAX_HEIGHT: usize = 800;
/// Test builds only: the smallest screen the desktop is meant for.
#[cfg(feature = "small-screen")]
const MAX_WIDTH: usize = 640;
#[cfg(feature = "small-screen")]
const MAX_HEIGHT: usize = 480;
/// Smallest resolution the desktop can work with.
const MIN_WIDTH: usize = 640;
const MIN_HEIGHT: usize = 480;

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
}

fn has_linear_framebuffer(format: PixelFormat) -> bool {
    !matches!(format, PixelFormat::BltOnly)
}

/// Picks the best mode: the largest one that fits [`MAX_WIDTH`] x
/// [`MAX_HEIGHT`], or failing that the smallest usable one.
fn choose_mode(gop: &GraphicsOutput) -> (Option<Mode>, usize) {
    let mut count = 0;
    let mut best_fitting: Option<(usize, Mode)> = None;
    let mut smallest: Option<(usize, Mode)> = None;
    for mode in gop.modes() {
        count += 1;
        let info = mode.info();
        let (width, height) = info.resolution();
        if !has_linear_framebuffer(info.pixel_format()) || width < MIN_WIDTH || height < MIN_HEIGHT
        {
            continue;
        }
        let area = width.saturating_mul(height);
        if width <= MAX_WIDTH && height <= MAX_HEIGHT {
            if best_fitting.as_ref().is_none_or(|(best, _)| area > *best) {
                best_fitting = Some((area, mode));
            }
        } else if smallest.as_ref().is_none_or(|(least, _)| area < *least) {
            smallest = Some((area, mode));
        }
    }
    (best_fitting.or(smallest).map(|(_, mode)| mode), count)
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
pub fn init_graphics() -> Result<GraphicsReport, GraphicsError> {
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
        let (wanted, mode_count) = choose_mode(gop);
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
            });
        }
    }
    Err(GraphicsError::NoLinearFramebuffer)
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
    let agent = boot::image_handle();
    let params = OpenProtocolParams {
        handle: agent,
        agent,
        controller: None,
    };
    // SAFETY: GetProtocol on our own image handle; the protocol is only used
    // within this function, while boot services run.
    let image = unsafe { boot::open_protocol::<LoadedImage>(params, OpenProtocolAttributes::GetProtocol) }
        .map_err(|_| LiveImageError::NoBootVolume)?;
    let device = image.get().and_then(LoadedImage::device).ok_or(LiveImageError::NoBootVolume)?;
    let params = OpenProtocolParams {
        handle: device,
        agent,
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
    // without additional data.
    unsafe { reset_system(kind, Status::SUCCESS, 0, core::ptr::null()) };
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
