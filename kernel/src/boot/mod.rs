//! Firmware handoff: everything DuffOS asks of UEFI before it takes over.
//!
//! The kernel is itself the UEFI application (`\EFI\BOOT\BOOTX64.EFI`). While
//! boot services are still running it collects the few things it cannot get
//! any other way:
//!
//! * a linear framebuffer from the Graphics Output Protocol,
//! * the address of the ACPI root pointer from the configuration table,
//! * where its own image was loaded,
//! * the final memory map.
//!
//! It then calls `ExitBootServices`. From that point on the firmware is only
//! used for the runtime `ResetSystem` call as a fallback power-off path.

use core::fmt;

use uefi::boot::{self, OpenProtocolAttributes, OpenProtocolParams, SearchType};
use uefi::runtime::ResetType;
use uefi::{Identify, Status};
use uefi::mem::memory_map::MemoryMapOwned;
use uefi::proto::console::gop::{GraphicsOutput, Mode, PixelFormat};
use uefi::proto::loaded_image::LoadedImage;
use uefi::table::cfg::ConfigTableEntry;

use crate::arch::cpu;
use crate::drivers::framebuffer::{FramebufferInfo, PixelLayout};
use crate::util::FixedString;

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
