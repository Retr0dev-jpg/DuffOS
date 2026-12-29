//! Display adapters whose size the system changes itself.
//!
//! The picture is set up by the firmware, and on most computers it stays as it is until
//! the next start. The adapters of virtual machines are simple enough to be given another
//! size while the system runs, by a few registers:
//!
//! * [`bochs`]: those of QEMU, Bochs and Xen, and the older one of VirtualBox,
//! * [`vmware`]: that of VMware, which VirtualBox and QEMU have as well.
//!
//! There is one screen, and at most one driver for it: that for the adapter whose memory
//! the firmware has put the picture in. The registers and everything that is made of what they
//! say is in `duffos_kcore::{dispi, svga}`, with tests against small models of the adapters.
//!
//! [`attach`] looks for the adapter and changes nothing. All the memory that a picture can
//! take is mapped there, before the first pixel is written to it. [`set`] gives the screen
//! another size: what the adapter says about it is read back and has to fit, and if anything is
//! wrong the size it had is set again. Who draws on the screen says so ([`present`]), for
//! an adapter that wants to be told.

mod bochs;
mod vmware;

use duffos_kcore::display::{Mode, SMALLEST, Size, Trouble};
use duffos_kcore::pci::Bar;
use duffos_kcore::rect::Rect;

use crate::boot;
use crate::display::{self, SizeList};
use crate::drivers::framebuffer::{self, FramebufferInfo, PixelLayout};
use crate::drivers::pci::{self, Device};
use crate::klog::{log_info, log_ok, log_warn};
use crate::mm::memmap::PAGE_SIZE;
use crate::mm::paging::{self, Protection};
use crate::sync::InitCell;
use crate::util::Mib;

/// The most memory of an adapter that is used: a picture of 5120 by 2880 pixels takes less.
const MOST_MEMORY: u64 = 64 << 20;
/// How many pages are mapped at a time: all processors have to wait for it.
const PAGES_AT_ONCE: u64 = 512;

/// Sizes that people have screens or windows of, for an adapter whose firmware offers few. The
/// firmware's own come first in the list.
const USUAL: [(u32, u32); 23] = [
    (640, 480), (800, 600), (1024, 768), (1152, 864), (1280, 720), (1280, 768), (1280, 800), (1280, 960), (1280, 1024),
    (1360, 768), (1366, 768), (1400, 1050), (1440, 900), (1600, 900), (1600, 1200), (1680, 1050), (1920, 1080),
    (1920, 1200), (2048, 1152), (2560, 1440), (2560, 1600), (3440, 1440), (3840, 2160),
];

enum Adapter {
    Bochs(bochs::Adapter),
    Vmware(vmware::Adapter),
}

impl Adapter {
    fn name(&self) -> &'static str {
        match self {
            Adapter::Bochs(_) => "Bochs display",
            Adapter::Vmware(_) => "VMware SVGA II",
        }
    }

    fn takes(&self, size: Size) -> bool {
        match self {
            Adapter::Bochs(adapter) => adapter.takes(size),
            Adapter::Vmware(adapter) => adapter.takes(size),
        }
    }

    fn set(&self, size: Size) -> Result<Mode, Trouble> {
        match self {
            Adapter::Bochs(adapter) => adapter.set(size),
            Adapter::Vmware(adapter) => adapter.set(size),
        }
    }
}

struct Screen {
    device: &'static Device,
    adapter: Adapter,
    /// Where its memory for pictures begins, and how much of that is mapped.
    memory: u64,
    bytes: u64,
}

impl Screen {
    /// Makes the place for a picture of this size black, before the adapter is told of the size. What
    /// is left there of pictures from before would be seen for a moment otherwise, also in front of a screen
    /// that was locked meanwhile. The adapters of the Bochs kind do it themselves.
    fn blacken(&self, size: Size) {
        if let Adapter::Vmware(_) = self.adapter {
            let pixels = (size.area() as usize).min(self.bytes as usize / 4);
            // SAFETY: the memory of the adapter is mapped from here on for so many bytes, and only
            // pictures are in it. Nobody else draws there: this is the start or the desktop's
            // own task, and a panic does not as long as the size changes.
            unsafe { core::ptr::write_bytes(self.memory as *mut u32, 0, pixels) };
        }
    }
}

static SCREEN: InitCell<Screen> = InitCell::new();

/// The memory region of a device: where it begins and how many bytes it has.
#[derive(Clone, Copy)]
struct Region {
    address: u64,
    bytes: u64,
}

impl Region {
    fn of(device: &Device, index: u8) -> Option<Self> {
        match device.bar(index)? {
            Bar::Memory { address, size, .. } => Some(Self { address, bytes: size }),
            Bar::Io { .. } => None,
        }
    }

    /// The region with the picture, if the framebuffer of the firmware is in it.
    fn with_picture(device: &Device, index: u8, picture: &FramebufferInfo) -> Option<Self> {
        let bytes = (picture.stride * picture.height * 4) as u64;
        Self::of(device, index).filter(|region| {
            picture.base >= region.address && picture.base + bytes <= region.address + region.bytes
        })
    }
}

/// Looks for the adapter that has the picture, and says in the log what it can do. Nothing on
/// the screen changes with that.
pub fn attach() {
    let Some(picture) = framebuffer::info() else {
        return;
    };
    let is_known = |device: &&'static Device| {
        bochs::IDS.contains(&(device.vendor_id, device.device_id)) || vmware::ID == (device.vendor_id, device.device_id)
    };
    // There can be several, and the picture is on one of them.
    let known = || pci::devices().iter().filter(is_known);
    if known().next().is_none() {
        return;
    }
    // A build for the smallest screen has that and no other.
    if cfg!(feature = "small-screen") {
        return;
    }
    if boot::safe_mode() {
        log_info!("Display driver — the size of the screen stays as it is (safe mode)");
        return;
    }
    if picture.layout != PixelLayout::BGR {
        log_info!("Display driver — not started: the firmware has laid the pixels out as {}", picture.layout.name());
        return;
    }
    let find = |device: &'static Device| {
        let (adapter, region) = if vmware::ID == (device.vendor_id, device.device_id) {
            vmware::find(device, &picture).map(|(adapter, region)| (Adapter::Vmware(adapter), region))
        } else {
            bochs::find(device, &picture).map(|(adapter, region)| (Adapter::Bochs(adapter), region))
        }?;
        Some((device, adapter, region))
    };
    let Some((device, adapter, region)) = known().find_map(find) else {
        log_info!("Display driver — not started: the picture is on another adapter, or this one is not what it is taken for");
        return;
    };
    let all = region.bytes.div_ceil(PAGE_SIZE);
    for first in (0..all).step_by(PAGES_AT_ONCE as usize) {
        let pages = (all - first).min(PAGES_AT_ONCE);
        if let Err(error) = paging::protect(region.address + first * PAGE_SIZE, pages as usize, Protection::FRAMEBUFFER) {
            log_warn!("Display driver — not started: the memory of PCI {} cannot be mapped ({error})", device.location);
            return;
        }
    }
    let mut sizes = SizeList::new();
    let usual = USUAL.map(|(width, height)| Size::new(width, height));
    for size in display::firmware_sizes().iter().chain(&usual) {
        if adapter.takes(*size) {
            sizes.insert(*size);
        }
    }
    let largest = sizes.as_slice().last().copied().unwrap_or(SMALLEST);
    log_ok!(
        "Started display driver ({}, PCI {}, {}, up to {largest})",
        adapter.name(),
        device.location,
        Mib(region.bytes)
    );
    display::set_live_sizes(sizes);
    let _ = SCREEN.set(Screen { device, adapter, memory: region.address, bytes: region.bytes });
}

/// The adapter with a driver. What is in its memory regions is the driver's.
pub fn device() -> Option<&'static Device> {
    SCREEN.get().map(|screen| screen.device)
}

/// Gives the screen another size. Afterwards the framebuffer is another one, with nothing in it
/// that anybody has painted. An error says what the adapter did not do; it has the size again
/// that it had, and has to be painted anew as well.
///
/// One at a time: the start, and then the desktop.
pub fn set(size: Size) -> Result<FramebufferInfo, Trouble> {
    let (Some(screen), Some(before)) = (SCREEN.get(), framebuffer::info()) else {
        return Err(Trouble::NotOffered);
    };
    if !screen.adapter.takes(size) {
        return Err(Trouble::NotOffered);
    }
    let as_framebuffer = |mode: Mode| FramebufferInfo {
        base: screen.memory + mode.offset,
        size: (screen.bytes - mode.offset) as usize,
        width: mode.size.width as usize,
        height: mode.size.height as usize,
        stride: mode.line_pixels as usize,
        layout: before.layout,
    };
    framebuffer::begin_change();
    screen.blacken(size);
    let done = screen.adapter.set(size).map(as_framebuffer);
    let now = done.unwrap_or_else(|_| {
        let old = Size::new(before.width as u32, before.height as u32);
        match (&screen.adapter, screen.adapter.set(old)) {
            (_, Ok(mode)) => as_framebuffer(mode),
            (Adapter::Vmware(adapter), Err(_)) => {
                adapter.undo();
                before
            }
            (Adapter::Bochs(_), Err(_)) => before,
        }
    });
    framebuffer::end_change(now);
    match done {
        Ok(now) => log_info!("Display — the screen has {size} pixels now, {} on a scan line in memory", now.stride),
        Err(trouble) => log_warn!("Display — {size} was not set: {trouble}. The screen has {}x{} pixels as before", now.width, now.height),
    }
    done
}

/// Tells the adapter that something new was painted in these parts of the screen, if it wants to
/// know. It never waits for the adapter: what that had no room for is told the next time, also
/// if nothing is new then.
pub fn present(parts: &[Rect]) {
    if let Some(Screen { adapter: Adapter::Vmware(adapter), .. }) = SCREEN.get() {
        adapter.present(parts);
    }
}

/// The same for all of the screen, on the way of a panic.
pub fn present_after_panic() {
    if let (Some(Screen { adapter: Adapter::Vmware(adapter), .. }), Some(picture)) = (SCREEN.get(), framebuffer::after_panic()) {
        adapter.present_after_panic(Rect::new(0, 0, picture.width as i32, picture.height as i32));
    }
}

/// The last line of the driver in the log, when the desktop has given the screen back. The
/// adapter goes on showing what is in its memory.
pub fn stop() {
    if let Some(screen) = SCREEN.get() {
        log_ok!("Stopped display driver ({}, PCI {})", screen.adapter.name(), screen.device.location);
    }
}
