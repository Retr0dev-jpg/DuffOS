//! The display adapters of Bochs, QEMU and Xen, and the older one of VirtualBox:
//! [`duffos_kcore::dispi`] with a way to the registers.

use duffos_kcore::dispi::{self, IN_REGION, PORTS, REGION_BYTES, Registers};
use duffos_kcore::display::{Mode, Size, Trouble};

use super::{MOST_MEMORY, Region};
use crate::arch::port;
use crate::drivers::framebuffer::FramebufferInfo;
use crate::drivers::pci::Device;
use crate::mm::mmio::MmioRegion;

/// Who has them, by manufacturer and device: QEMU, Bochs and Xen, and VirtualBox.
pub const IDS: [(u16, u16); 2] = [(0x1234, 0x1111), (0x80EE, 0xBEEF)];

/// The memory regions of the adapter, by number: the picture, and the registers.
const PICTURE: u8 = 0;
const REGISTERS: u8 = 2;

/// Where the registers are: in a memory region, or behind the two ports.
enum Way {
    Region(MmioRegion),
    Ports,
}

impl Registers for Way {
    fn read(&self, register: u16) -> u16 {
        match self {
            Way::Region(region) => region.read(usize::from(register) * 2),
            Way::Ports => {
                let [index, value] = PORTS;
                // SAFETY: the ports are those of the adapter with the picture, which this
                // driver alone uses, one processor at a time. Reading changes nothing.
                unsafe {
                    port::outw(index, register);
                    port::inw(value)
                }
            }
        }
    }

    fn write(&self, register: u16, number: u16) {
        match self {
            Way::Region(region) => region.write(usize::from(register) * 2, number),
            Way::Ports => {
                let [index, value] = PORTS;
                // SAFETY: as above. The registers say how the picture is shown and
                // nothing else.
                unsafe {
                    port::outw(index, register);
                    port::outw(value, number);
                }
            }
        }
    }
}

pub struct Adapter {
    registers: Way,
    adapter: dispi::Adapter,
}

/// The adapter, if `picture` is in its memory and it says what it should, and its memory for
/// pictures.
pub fn find(device: &Device, picture: &FramebufferInfo) -> Option<(Adapter, Region)> {
    let region = Region::with_picture(device, PICTURE, picture)?;
    let registers = match Region::of(device, REGISTERS) {
        Some(Region { address, bytes }) if bytes >= (IN_REGION + REGION_BYTES) as u64 => {
            // SAFETY: the region holds the registers of the adapter, which has no other driver.
            Way::Region(unsafe { MmioRegion::map(address + IN_REGION as u64, REGION_BYTES) }.ok()?)
        }
        _ => Way::Ports,
    };
    let adapter = dispi::look(&registers, region.bytes.min(MOST_MEMORY))?;
    Some((Adapter { registers, adapter }, Region { address: region.address, bytes: adapter.memory }))
}

impl Adapter {
    pub fn takes(&self, size: Size) -> bool {
        self.adapter.takes(size)
    }

    pub fn set(&self, size: Size) -> Result<Mode, Trouble> {
        self.adapter.set(&self.registers, size)
    }
}
