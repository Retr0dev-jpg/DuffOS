//! Which disk a start came from, and which volume belongs to it.
//!
//! The kernel comes from the EFI partition of some disk, and its volume is
//! nearly always on the same one. A computer can have DuffOS more than once:
//! installed on a disk, and on a stick that somebody put in to repair it. The
//! firmware says what it has started ([`Origin::parse`]), the kernel says which
//! volumes there are, and [`choose_root`] says which of them is meant.

use alloc::vec::Vec;
use core::fmt;

use duffos_fs::block::SECTOR_SIZE;
use duffos_fs::disk::{PciPath, Place};
use duffos_fs::gpt::{GptPartition, Guid};

use crate::path::{self, Node, kind};

/// A partition as the firmware describes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HardDrive {
    /// Position in the partition table, counted from one.
    pub number: u32,
    /// The first sector and the number of them, in sectors of the disk:
    /// 512 bytes, or 4096. Everything else in DuffOS counts in 512 bytes.
    pub first: u64,
    pub sectors: u64,
    /// The GUID of the partition; `None` on a disk with a table of the old
    /// kind (MBR), whose partitions have none.
    pub guid: Option<Guid>,
}

/// Bytes of what a node about a partition says.
const HARD_DRIVE_BYTES: usize = 38;

impl HardDrive {
    /// A partition out of a table that counts in sectors of `sector_bytes`
    /// bytes (`Gpt::sector_bytes`).
    pub fn of(partition: &GptPartition, sector_bytes: u32) -> Self {
        let units = units_in(sector_bytes);
        Self {
            number: partition.number,
            first: partition.first_lba / units,
            sectors: partition.sectors() / units,
            guid: Some(partition.unique_guid),
        }
    }

    /// Whether it is this partition of a table that counts in sectors of
    /// `sector_bytes` bytes. A copy of the whole disk has the same one.
    pub fn is(&self, partition: &GptPartition, sector_bytes: u32) -> bool {
        self.guid == Some(partition.unique_guid) && self.first == partition.first_lba / units_in(sector_bytes)
    }

    /// Its first sector and the number of them in units of 512 bytes, on a disk
    /// with sectors of `sector_bytes` bytes.
    pub fn in_units(&self, sector_bytes: u32) -> (u64, u64) {
        let units = units_in(sector_bytes);
        (self.first.saturating_mul(units), self.sectors.saturating_mul(units))
    }

    pub(crate) fn from_node(node: &Node<'_>) -> Option<Self> {
        /// How the partition is told from others: by a GUID.
        const BY_GUID: u8 = 2;
        let guid = Guid(node.bytes(20)?);
        let [_, told_by] = node.bytes(36)?;
        Some(Self {
            number: node.u32(0)?,
            first: node.u64(4)?,
            sectors: node.u64(12)?,
            guid: (told_by == BY_GUID && guid != Guid::UNUSED).then_some(guid),
        })
    }

    /// What a node about the partition says.
    pub(crate) fn node(&self) -> [u8; HARD_DRIVE_BYTES] {
        let mut node = [0; HARD_DRIVE_BYTES];
        node[..4].copy_from_slice(&self.number.to_le_bytes());
        node[4..12].copy_from_slice(&self.first.to_le_bytes());
        node[12..20].copy_from_slice(&self.sectors.to_le_bytes());
        // The kind of the table, and by what the partition is told from
        // others: 2 and 2 with a GUID, 1 and 0 without.
        match self.guid {
            Some(guid) => {
                node[20..36].copy_from_slice(&guid.0);
                node[36..].copy_from_slice(&[2, 2]);
            }
            None => node[36..].copy_from_slice(&[1, 0]),
        }
        node
    }
}

/// How many units of 512 bytes a sector of the disk has.
fn units_in(sector_bytes: u32) -> u64 {
    (u64::from(sector_bytes) / SECTOR_SIZE as u64).max(1)
}

/// What a start came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    pub place: Place,
    /// `None` if it was not a partition of a disk.
    pub partition: Option<HardDrive>,
    /// The firmware has started it as it starts a CD. That need not be one: a stick
    /// that the image of a CD was written to as it is looks the same to it.
    pub from_cd_image: bool,
}

impl Origin {
    /// When nothing is known.
    pub const UNKNOWN: Self = Self {
        place: Place::Unknown,
        partition: None,
        from_cd_image: false,
    };

    /// Reads the device path of the volume the firmware has started the
    /// system from.
    ///
    /// There is always an answer. A path that is damaged says nothing at all,
    /// since half of the way to a disk is the way to another one; kinds of
    /// disks that DuffOS does not know are [`Place::Unknown`], and may still
    /// have a partition that can be found again.
    ///
    /// Where the way begins is not in a [`Place`]: on a computer with several
    /// PCI roots, as large ones have, two disks can be at the same place.
    pub fn parse(device_path: &[u8]) -> Self {
        path::nodes(device_path).and_then(|nodes| Self::from_nodes(&nodes)).unwrap_or(Self::UNKNOWN)
    }

    /// `None` if one of the nodes is too short for what it says it is.
    fn from_nodes(nodes: &[Node<'_>]) -> Option<Self> {
        let mut origin = Self::UNKNOWN;
        let mut steps = Vec::new();
        for node in nodes {
            match node.kind {
                kind::PCI => {
                    let [function, device] = node.bytes(0)?;
                    steps.push((device, function));
                }
                kind::SATA => {
                    origin.place = Place::Sata {
                        pci: PciPath::new(steps.clone()),
                        port: node.u16(0)?,
                    };
                }
                // One for the port of the controller, and one more for each
                // hub. The firmware counts them from zero, USB from one.
                kind::USB => {
                    let [port] = node.bytes(0)?;
                    let port = port.checked_add(1)?;
                    match &mut origin.place {
                        Place::Usb { ports, .. } => ports.push(port),
                        place => {
                            *place = Place::Usb {
                                pci: PciPath::new(steps.clone()),
                                ports: Vec::from([port]),
                            }
                        }
                    }
                }
                kind::NVME => {
                    origin.place = Place::Nvme {
                        pci: PciPath::new(steps.clone()),
                        namespace: node.u32(0)?,
                    };
                }
                kind::HARD_DRIVE => origin.partition = Some(HardDrive::from_node(node)?),
                kind::CD => origin.from_cd_image = true,
                _ => {}
            }
        }
        // Where the drive is says which of the disks it is, if it is a stick and no
        // drive for CDs.
        if origin.from_cd_image && origin.place == Place::Unknown {
            origin.place = Place::Cd;
        }
        Some(origin)
    }

    /// Which of the disks the start came from, by its place in the list. `None` if it
    /// is not among them, or if nobody can say.
    ///
    /// It is the one with the partition. If several have it, because they are copies
    /// of one another, it is the one at the place the firmware names, or else the
    /// first, just as the root is chosen ([`choose_root`]). A disk without a table that
    /// can be read is known by its place alone, and so is every disk if the firmware
    /// names no partition: it also starts from sticks that were divided in the old way,
    /// and from those with the image of a CD.
    pub fn find_disk(&self, disks: &[SeenDisk]) -> Option<usize> {
        let at_its_place = |disk: &SeenDisk| self.place != Place::Unknown && disk.place == self.place;
        let has_it = |disk: &SeenDisk| disk.holds_origin == Some(true);
        let known_by_place = |disk: &SeenDisk| at_its_place(disk) && (disk.holds_origin.is_none() || self.partition.is_none());
        disks
            .iter()
            .position(|disk| has_it(disk) && at_its_place(disk))
            .or_else(|| disks.iter().position(has_it))
            .or_else(|| disks.iter().position(known_by_place))
    }
}

/// A disk the kernel has found, for [`Origin::find_disk`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeenDisk {
    pub place: Place,
    /// Whether it has the partition the start came from, see [`HardDrive::is`].
    /// `None` if it has no table that can be read.
    pub holds_origin: Option<bool>,
}

/// For the log: "partition 1 of a USB disk on port 1", "a CD or the image of one, on USB
/// port 1".
impl fmt::Display for Origin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.from_cd_image {
            return match &self.place {
                Place::Sata { port, .. } => write!(f, "a CD or the image of one, on AHCI port {port}"),
                Place::Usb { ports, .. } => write!(f, "a CD or the image of one, on USB port {}", Ports(ports)),
                _ => f.write_str("a CD"),
            };
        }
        match &self.partition {
            Some(partition) => write!(f, "partition {} of ", partition.number)?,
            // It need not be a disk at all.
            None if self.place == Place::Unknown => return f.write_str("a place DuffOS does not know"),
            None => {}
        }
        write_place(&self.place, f)
    }
}

/// What the firmware says about where a disk is, in the words the kernel has
/// for the disks it finds.
fn write_place(place: &Place, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match place {
        Place::Memory => f.write_str("a disk in memory"),
        Place::Sata { port, .. } => write!(f, "a SATA disk on AHCI port {port}"),
        Place::Nvme { namespace, .. } => write!(f, "an NVMe disk, namespace {namespace}"),
        Place::Usb { ports, .. } => write!(f, "a USB disk on port {}", Ports(ports)),
        Place::Cd => f.write_str("a CD"),
        Place::Unknown => f.write_str("a disk of a kind DuffOS does not know"),
    }
}

/// The ports on the way to a USB device: "7-2-4" behind two hubs.
struct Ports<'a>(&'a [u8]);

impl fmt::Display for Ports<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, port) in self.0.iter().enumerate() {
            write!(f, "{}{port}", if index == 0 { "" } else { "-" })?;
        }
        Ok(())
    }
}

/// A volume that could be the root: a partition for DuffOS on one of the disks
/// that were found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// The number of the disk.
    pub disk: usize,
    /// Where the disk is connected.
    pub place: Place,
    /// The GUID of the partition with the volume.
    pub guid: Guid,
    /// Whether the disk also has the partition the start came from, see
    /// [`HardDrive::is`].
    pub holds_origin: bool,
}

/// Why a volume was chosen as the root.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// It is the image that a live medium brought along, in memory.
    LiveImage,
    /// The boot manager named it.
    Asked,
    /// It is on the disk the system was started from.
    SameDisk,
    /// It is on the disk that is connected where the system was started from.
    /// That decides between a disk and its copy, which look the same.
    SamePlace,
    /// It is the first one there is.
    First,
}

/// Why it may not be the right one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doubt {
    /// The volume the boot manager named is on none of the disks.
    NotTheOneAskedFor,
    /// None of the volumes is on the disk the system was started from: either
    /// that disk has none, or it was not found because there is no driver for
    /// it. Whoever has read the tables of all disks knows which it is.
    NotWhereStarted,
    /// Several disks are equally good, and the first of them was taken.
    Several,
}

/// What [`choose_root`] says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Root {
    /// Which of the candidates it is.
    pub index: usize,
    pub why: Why,
    /// Something the user should be told, if there is any.
    pub doubt: Option<Doubt>,
}

/// Chooses the root among the volumes that were `found`, in the order of the
/// disks. `asked` is the volume the boot manager named. `None` only if there
/// is no volume at all.
///
/// The image of a live medium comes first: whoever starts one wants to work
/// with it. Then each thing that is known makes the choice smaller, if it is
/// true of any volume that is left: the volume that was named, the disk the
/// system was started from, the place where that disk is connected.
pub fn choose_root(origin: &Origin, asked: Option<Guid>, found: &[Candidate]) -> Option<Root> {
    if let Some(index) = found.iter().position(|candidate| candidate.place == Place::Memory) {
        return Some(Root {
            index,
            why: Why::LiveImage,
            doubt: None,
        });
    }

    let mut left: Vec<usize> = (0..found.len()).collect();
    let mut why = Why::First;
    let mut doubt = None;
    // Keeps those of which it is true, unless that is none. Says whether
    // there was one.
    let mut keep = |left: &mut Vec<usize>, new: Why, is_true: &dyn Fn(&Candidate) -> bool| {
        let kept: Vec<usize> = left.iter().copied().filter(|&index| is_true(&found[index])).collect();
        if kept.is_empty() {
            return false;
        }
        // What does not decide anything is not the reason, except that any
        // reason is better than being the first one.
        if why == Why::First || kept.len() < left.len() {
            why = new;
        }
        *left = kept;
        true
    };

    if let Some(asked) = asked
        && !keep(&mut left, Why::Asked, &|candidate| candidate.guid == asked)
    {
        doubt = Some(Doubt::NotTheOneAskedFor);
    }
    // The boot manager may name a volume on another disk than its own.
    let named = asked.is_some() && doubt.is_none();
    let on_same_disk = keep(&mut left, Why::SameDisk, &|candidate| candidate.holds_origin);
    if !on_same_disk && !named && origin.partition.is_some() {
        doubt = doubt.or(Some(Doubt::NotWhereStarted));
    } else if several_disks(&left, found)
        && matches!(origin.place, Place::Sata { .. } | Place::Nvme { .. } | Place::Usb { .. })
    {
        keep(&mut left, Why::SamePlace, &|candidate| candidate.place == origin.place);
    }
    // Where nothing is known, the first one was always taken, and there is
    // nothing to say about it.
    if why != Why::First && several_disks(&left, found) {
        doubt = doubt.or(Some(Doubt::Several));
    }
    let &index = left.first()?;
    Some(Root { index, why, doubt })
}

fn several_disks(left: &[usize], found: &[Candidate]) -> bool {
    left.iter().any(|&index| found[index].disk != found[left[0]].disk)
}

#[cfg(test)]
mod tests;
