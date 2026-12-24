use duffos_fs::block::MemoryDisk;
use duffos_fs::gpt::{self, Table};

use super::*;
use crate::path::tests::hex;

/// The node of every partition below, up to its GUID: the first of its disk,
/// from sector 2048 on, 97953 sectors.
const PARTITION: &str = "04012a00 01000000 0008000000000000 a17e010000000000";

/// What OVMF says about the volumes of one machine, each a different way to
/// a partition with a file system (QEMU's q35, printed by a program of the
/// firmware's kind). Without the partition and the end.
const SATA: &str = "02010c00d041030a00000000 01010600021f 03120a000200ffff0000";
const USB: &str = "02010c00d041030a00000000 010106000002 030506000000";
/// In the fourth socket of a hub in the second socket of a hub.
const USB_BEHIND_HUBS: &str = "02010c00d041030a00000000 010106000002 030506000600 030506000100 030506000300";
const NVME_BEHIND_BRIDGE: &str = "02010c00d041030a00000000 010106000006 010106000000 03171000010000000000000000000000";
const NVME_THIRD_NAMESPACE: &str = "02010c00d041030a00000000 010106000007 03171000030000000000000000000000";
const VIRTIO: &str = "02010c00d041030a00000000 010106000003";
const SCSI: &str = "02010c00d041030a00000000 010106000004 0302080000000000";
const CD: &str = "02010c00d041030a00000000 01010600021f 03120a000100ffff0000 04021800000000002200000000000000965e000000000000";
/// The image of a CD, written to a stick as it is.
const CD_ON_A_STICK: &str = "02010c00d041030a00000000 010106000002 030506000000 04021800000000002200000000000000965e000000000000";

const GUID: &str = "C86486F3-0B2D-4A23-8A22-A5FDFD46BF21";

fn on_partition(way: &str) -> Vec<u8> {
    hex(&format!("{way} {PARTITION} f38664c82d0b234a8a22a5fdfd46bf21 0202 7fff0400"))
}

/// In a drive nobody knows where.
fn a_cd() -> Origin {
    Origin { place: Place::Cd, partition: None, from_cd_image: true }
}

fn pci(steps: &[(u8, u8)]) -> PciPath {
    PciPath::new(steps.to_vec())
}

fn partition() -> HardDrive {
    HardDrive {
        number: 1,
        first: 2048,
        sectors: 97_953,
        guid: Some(GUID.parse().unwrap()),
    }
}

#[test]
fn an_origin_in_words() {
    for (way, words) in [
        (SATA, "partition 1 of a SATA disk on AHCI port 2"),
        (USB, "partition 1 of a USB disk on port 1"),
        (USB_BEHIND_HUBS, "partition 1 of a USB disk on port 7-2-4"),
        (NVME_THIRD_NAMESPACE, "partition 1 of an NVMe disk, namespace 3"),
        (VIRTIO, "partition 1 of a disk of a kind DuffOS does not know"),
    ] {
        assert_eq!(Origin::parse(&on_partition(way)).to_string(), words);
    }
    assert_eq!(Origin::parse(&hex(&format!("{USB} 7fff0400"))).to_string(), "a USB disk on port 1");
    assert_eq!(Origin::parse(&hex(&format!("{CD} 7fff0400"))).to_string(), "a CD or the image of one, on AHCI port 1");
    assert_eq!(Origin::parse(&hex(&format!("{CD_ON_A_STICK} 7fff0400"))).to_string(), "a CD or the image of one, on USB port 1");
    assert_eq!(a_cd().to_string(), "a CD");
    // A kernel that QEMU hands to the firmware itself, for one.
    assert_eq!(Origin::UNKNOWN.to_string(), "a place DuffOS does not know");
}

#[test]
fn what_ovmf_says() {
    for (way, place) in [
        (SATA, Place::Sata { pci: pci(&[(0x1F, 2)]), port: 2 }),
        (USB, Place::Usb { pci: pci(&[(2, 0)]), ports: vec![1] }),
        (USB_BEHIND_HUBS, Place::Usb { pci: pci(&[(2, 0)]), ports: vec![7, 2, 4] }),
        (NVME_BEHIND_BRIDGE, Place::Nvme { pci: pci(&[(6, 0), (0, 0)]), namespace: 1 }),
        (NVME_THIRD_NAMESPACE, Place::Nvme { pci: pci(&[(7, 0)]), namespace: 3 }),
        // Disks DuffOS has no driver for. The partition can be found again if
        // the same disk is also somewhere else.
        (VIRTIO, Place::Unknown),
        (SCSI, Place::Unknown),
    ] {
        let origin = Origin::parse(&on_partition(way));
        assert_eq!(origin, Origin { place, ..from(Place::Unknown) }, "{way}");
    }
    let cd = Origin::parse(&hex(&format!("{CD} 7fff0400")));
    assert_eq!(cd, Origin { place: Place::Sata { pci: pci(&[(0x1F, 2)]), port: 1 }, ..a_cd() });
    // From a stick with the image of a CD the firmware starts as from a CD, but it is a
    // disk like any other to the kernel.
    let stick = Origin::parse(&hex(&format!("{CD_ON_A_STICK} 7fff0400")));
    assert_eq!(stick, Origin { place: Place::Usb { pci: pci(&[(2, 0)]), ports: vec![1] }, ..a_cd() });
    // In a drive of a kind that DuffOS does not know.
    let drive = Origin::parse(&hex(&format!("{SCSI} 04021800000000002200000000000000965e000000000000 7fff0400")));
    assert_eq!(drive, a_cd());
    // A whole disk with a file system and no table.
    let stick = Origin::parse(&hex(&format!("{USB} 7fff0400")));
    assert_eq!(stick.partition, None);
    assert_eq!(stick.place, Place::Usb { pci: pci(&[(2, 0)]), ports: vec![1] });
}

#[test]
fn a_partition_of_the_old_kind_has_no_guid() {
    // Its four-byte signature is no GUID, whatever is behind it.
    let node = format!("{PARTITION} 78563412000000000000000000000000 0101");
    let origin = Origin::parse(&hex(&format!("{SATA} {node} 7fff0400")));
    assert_eq!(origin.partition, Some(HardDrive { guid: None, ..partition() }));
    // One that says it has a GUID, and it is full of zeros.
    let node = format!("{PARTITION} 00000000000000000000000000000000 0202");
    let origin = Origin::parse(&hex(&format!("{SATA} {node} 7fff0400")));
    assert_eq!(origin.partition.unwrap().guid, None);
}

#[test]
fn half_a_path_says_nothing() {
    for way in [SATA, USB_BEHIND_HUBS, NVME_BEHIND_BRIDGE, CD] {
        let whole = on_partition(way);
        // The four bytes of the end belong to it.
        for length in 0..whole.len() {
            assert_eq!(Origin::parse(&whole[..length]), Origin::UNKNOWN, "{length} bytes of {way}");
        }
        let mut longer = whole.clone();
        longer.extend_from_slice(&[0xFF; 9]);
        assert_eq!(Origin::parse(&longer), Origin::parse(&whole));
    }
    // Nodes that are too short for what they are: PCI, SATA, USB, NVMe and a
    // partition. And a port that would be number 256.
    for node in ["0101 0500 02", "0312 0500 00", "0305 0400", "0317 0600 0100", "0401 2900 01000000 0008000000000000 a17e010000000000 f38664c82d0b234a8a22a5fdfd46bf21 02", "0305 0600 ff00"] {
        let path = hex(&format!("{SATA} {node} 7fff0400"));
        assert_eq!(Origin::parse(&path), Origin::UNKNOWN, "{node}");
    }
}

#[test]
fn any_bytes_are_read_without_a_panic() {
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let whole = [SATA, USB_BEHIND_HUBS, NVME_BEHIND_BRIDGE, CD].map(on_partition);
    let mut known = 0;
    for turn in 0..40_000 {
        let mut path = whole[turn % whole.len()].clone();
        for _ in 0..1 + next() % 4 {
            let at = next() as usize % path.len();
            path[at] = next() as u8;
        }
        known += usize::from(Origin::parse(&path) != Origin::UNKNOWN);
    }
    // Most of them hit something that does not matter.
    assert!(known > 20_000, "{known}");
}

#[test]
fn a_partition_is_found_again_in_the_table() {
    for sector_bytes in [512, 4096] {
        let mut disk = MemoryDisk::new(200_000).with_sectors_of(sector_bytes);
        let mut table = Table::new(&disk, Guid([7; 16])).unwrap();
        for (number, first) in [(1, 2048), (2, 100_352)] {
            table.add(&GptPartition {
                number,
                type_guid: Guid::BASIC_DATA,
                unique_guid: Guid([number as u8; 16]),
                first_lba: first,
                last_lba: first + 8191,
                name: "DuffOS".into(),
            }).unwrap();
        }
        table.write(&mut disk).unwrap();
        let read = gpt::read(&mut disk).unwrap();
        assert_eq!(read.sector_bytes, sector_bytes);

        // The firmware counts in the sectors of the disk.
        let second = HardDrive::of(&read.partitions[1], read.sector_bytes);
        let units = u64::from(sector_bytes) / 512;
        assert_eq!((second.number, second.first, second.sectors), (2, 100_352 / units, 8192 / units));
        assert!(second.is(&read.partitions[1], read.sector_bytes));
        assert!(!second.is(&read.partitions[0], read.sector_bytes));
        // The same GUID somewhere else is another partition.
        let moved = GptPartition { first_lba: 2048, ..read.partitions[1].clone() };
        assert!(!second.is(&moved, read.sector_bytes));
        assert!(!HardDrive { guid: None, ..second }.is(&read.partitions[1], read.sector_bytes));

        // What is written is what the firmware would say.
        let mut path = Vec::new();
        path::push(&mut path, kind::HARD_DRIVE, &second.node());
        path::push(&mut path, kind::END, &[]);
        assert_eq!(Origin::parse(&path).partition, Some(second));
    }
    // The bytes themselves, against those of OVMF.
    assert_eq!(partition().node()[..], on_partition("")[4..42]);
}

// --- Which volume is the root --------------------------------------------------

const ROOT: Guid = Guid([1; 16]);
const OTHER_ROOT: Guid = Guid([2; 16]);

fn sata(port: u16) -> Place {
    Place::Sata { pci: pci(&[(0x1F, 2)]), port }
}

fn usb(port: u8) -> Place {
    Place::Usb { pci: pci(&[(0x14, 0)]), ports: vec![port] }
}

fn volume(disk: usize, place: Place, guid: Guid, holds_origin: bool) -> Candidate {
    Candidate { disk, place, guid, holds_origin }
}

fn from(place: Place) -> Origin {
    Origin { place, partition: Some(partition()), from_cd_image: false }
}

fn chosen(origin: &Origin, asked: Option<Guid>, found: &[Candidate]) -> (usize, Why, Option<Doubt>) {
    let root = choose_root(origin, asked, found).unwrap();
    (root.index, root.why, root.doubt)
}

#[test]
fn no_volume_is_no_root() {
    assert_eq!(choose_root(&Origin::UNKNOWN, None, &[]), None);
    assert_eq!(choose_root(&from(usb(1)), Some(ROOT), &[]), None);
}

#[test]
fn a_live_image_comes_first() {
    let found = [volume(0, sata(0), ROOT, true), volume(1, Place::Memory, OTHER_ROOT, false)];
    for origin in [a_cd(), Origin { place: sata(0), ..a_cd() }, from(sata(0)), Origin::UNKNOWN] {
        assert_eq!(chosen(&origin, Some(ROOT), &found), (1, Why::LiveImage, None));
    }
}

#[test]
fn the_volume_the_boot_manager_names() {
    // On its own disk, and on another one.
    let found = [volume(0, sata(0), OTHER_ROOT, true), volume(1, sata(1), ROOT, false)];
    assert_eq!(chosen(&from(sata(0)), Some(OTHER_ROOT), &found), (0, Why::Asked, None));
    assert_eq!(chosen(&from(sata(0)), Some(ROOT), &found), (1, Why::Asked, None));
    // Two systems on one disk: only the name tells them apart.
    let found = [volume(0, sata(0), OTHER_ROOT, true), volume(0, sata(0), ROOT, true)];
    assert_eq!(chosen(&from(sata(0)), Some(ROOT), &found), (1, Why::Asked, None));
    assert_eq!(chosen(&from(sata(0)), None, &found), (0, Why::SameDisk, None));
}

#[test]
fn a_named_volume_that_is_not_there_is_a_doubt() {
    let found = [volume(0, sata(0), OTHER_ROOT, false), volume(1, sata(1), OTHER_ROOT, true)];
    let doubt = Some(Doubt::NotTheOneAskedFor);
    assert_eq!(chosen(&from(sata(1)), Some(ROOT), &found), (1, Why::SameDisk, doubt));
    assert_eq!(chosen(&from(sata(5)), Some(ROOT), &found[..1]), (0, Why::First, doubt));
}

#[test]
fn a_disk_and_its_copy() {
    // The boot manager names the volume, but both have it; and without a boot
    // manager both have the partition the kernel is from.
    let found = [volume(0, sata(0), ROOT, true), volume(1, sata(1), ROOT, true), volume(2, usb(3), ROOT, true)];
    for asked in [None, Some(ROOT)] {
        assert_eq!(chosen(&from(sata(0)), asked, &found), (0, Why::SamePlace, None));
        assert_eq!(chosen(&from(sata(1)), asked, &found), (1, Why::SamePlace, None));
        assert_eq!(chosen(&from(usb(3)), asked, &found), (2, Why::SamePlace, None));
    }
    // The place is not one of theirs: nobody can tell which it is.
    assert_eq!(chosen(&from(usb(4)), None, &found), (0, Why::SameDisk, Some(Doubt::Several)));
    assert_eq!(chosen(&from(usb(4)), Some(ROOT), &found), (0, Why::Asked, Some(Doubt::Several)));
    assert_eq!(chosen(&from(Place::Unknown), None, &found), (0, Why::SameDisk, Some(Doubt::Several)));
    // Only one of the two has the boot manager on it.
    let found = [volume(0, sata(0), ROOT, false), volume(1, sata(1), ROOT, true)];
    assert_eq!(chosen(&from(sata(1)), Some(ROOT), &found), (1, Why::SameDisk, None));
}

#[test]
fn two_sticks_at_the_same_place_on_two_roots() {
    let found = [volume(0, usb(1), ROOT, true), volume(1, usb(1), ROOT, true)];
    assert_eq!(chosen(&from(usb(1)), None, &found), (0, Why::SameDisk, Some(Doubt::Several)));
}

#[test]
fn a_stick_beside_an_installed_disk() {
    let found = [volume(0, sata(0), ROOT, false), volume(1, usb(2), OTHER_ROOT, true)];
    assert_eq!(chosen(&from(usb(2)), None, &found), (1, Why::SameDisk, None));
    // The firmware had it on another port than the kernel, as happens with a
    // stick that can do two speeds: the partition says enough.
    assert_eq!(chosen(&from(usb(9)), None, &found), (1, Why::SameDisk, None));
}

#[test]
fn started_from_a_disk_nobody_found() {
    let nvme = Place::Nvme { pci: pci(&[(1, 0), (0, 0)]), namespace: 1 };
    let found = [volume(0, sata(0), ROOT, false), volume(1, usb(2), OTHER_ROOT, false)];
    assert_eq!(chosen(&from(nvme), None, &found), (0, Why::First, Some(Doubt::NotWhereStarted)));
    // A disk at the place that does not have the partition is another disk,
    // put in while the system started.
    assert_eq!(chosen(&from(usb(2)), None, &found), (0, Why::First, Some(Doubt::NotWhereStarted)));
}

#[test]
fn where_nothing_is_known_it_is_the_first_as_ever() {
    let found = [volume(0, sata(0), ROOT, false), volume(1, usb(2), OTHER_ROOT, false)];
    for origin in [Origin::UNKNOWN, a_cd(), Origin { place: usb(3), ..a_cd() }] {
        assert_eq!(chosen(&origin, None, &found), (0, Why::First, None));
    }
    // A stick without a table has a place, if nothing else.
    let stick = Origin { place: usb(2), ..Origin::UNKNOWN };
    assert_eq!(chosen(&stick, None, &found), (1, Why::SamePlace, None));
    let stick = Origin { place: usb(3), ..Origin::UNKNOWN };
    assert_eq!(chosen(&stick, None, &found), (0, Why::First, None));
}

#[test]
fn whatever_there_is_the_choice_makes_sense() {
    let places = [sata(0), sata(1), usb(1), Place::Unknown];
    let mut tried = 0;
    // Three volumes on two or three disks, each with any place, name and mark.
    for case in 0..(16u32 * 16 * 16 * 2) {
        let found: Vec<Candidate> = (0..3)
            .map(|index| {
                let bits = case >> (index * 4);
                let disk = if index == 2 && case >> 12 & 1 == 1 { 1 } else { index };
                let guid = if bits & 4 == 0 { ROOT } else { OTHER_ROOT };
                volume(disk, places[(bits & 3) as usize].clone(), guid, bits & 8 != 0)
            })
            .collect();
        for origin_place in &places {
            for (asked, partition) in [(None, None), (None, Some(partition())), (Some(ROOT), Some(partition()))] {
                let origin = Origin { place: origin_place.clone(), partition, from_cd_image: false };
                let root = choose_root(&origin, asked, &found).unwrap();
                let it = &found[root.index];
                match root.why {
                    Why::LiveImage => unreachable!(),
                    Why::Asked => assert_eq!(asked, Some(it.guid)),
                    Why::SameDisk => assert!(it.holds_origin),
                    Why::SamePlace => assert!(it.place == origin.place && it.place != Place::Unknown),
                    Why::First => assert_eq!(root.index, 0),
                }
                // What was asked for is taken wherever it is there.
                if let Some(asked) = asked
                    && found.iter().any(|candidate| candidate.guid == asked)
                {
                    assert_eq!(it.guid, asked);
                    assert_ne!(root.doubt, Some(Doubt::NotTheOneAskedFor));
                }
                tried += 1;
            }
        }
    }
    assert_eq!(tried, 8192 * 12);
}

#[test]
fn the_disk_of_the_start_is_found_by_its_partition_and_then_by_its_place() {
    let disk = |place: Place, holds_origin: Option<bool>| SeenDisk { place, holds_origin };
    let start = |place: Place, partition: Option<HardDrive>| Origin { place, partition, from_cd_image: false };
    let with = |place: Place| start(place, Some(partition()));

    // The partition says it, whatever the firmware calls the place.
    let two = [disk(sata(0), Some(false)), disk(sata(2), Some(true))];
    assert_eq!(with(sata(2)).find_disk(&two), Some(1));
    assert_eq!(with(Place::Unknown).find_disk(&two), Some(1));
    assert_eq!(with(sata(0)).find_disk(&two), Some(1));
    // A disk and its copies: the place, and the first where that says nothing.
    let copies = [disk(sata(0), Some(true)), disk(usb(1), Some(true)), disk(usb(2), Some(true))];
    assert_eq!(with(usb(2)).find_disk(&copies), Some(2));
    assert_eq!(with(usb(3)).find_disk(&copies), Some(0));
    // A stick with a table of the older kind, or none: only its place is known. A disk
    // whose table was read and does not have the partition is another one, even there.
    let sticks = [disk(sata(0), Some(false)), disk(usb(1), None), disk(usb(2), Some(false))];
    assert_eq!(with(usb(1)).find_disk(&sticks), Some(1));
    assert_eq!(with(usb(2)).find_disk(&sticks), None);
    assert_eq!(start(usb(2), None).find_disk(&sticks), Some(2));
    // One with the image of a CD, and a drive for CDs, which is no disk here.
    assert_eq!(Origin { place: usb(1), ..a_cd() }.find_disk(&sticks), Some(1));
    assert_eq!(Origin { place: sata(1), ..a_cd() }.find_disk(&sticks), None);
    // A CD, a disk without a driver, and nothing at all.
    for place in [Place::Cd, Place::Unknown, usb(7)] {
        assert_eq!(start(place.clone(), None).find_disk(&sticks), None);
        assert_eq!(with(place).find_disk(&sticks), None);
    }
    let odd = [disk(Place::Unknown, None)];
    assert_eq!(Origin::UNKNOWN.find_disk(&odd), None);
    assert_eq!(with(sata(0)).find_disk(&[]), None);
}

#[test]
fn a_partition_in_units_of_512_bytes() {
    let drive = HardDrive { first: 256, sectors: 25600, ..partition() };
    assert_eq!(drive.in_units(512), (256, 25600));
    assert_eq!(drive.in_units(4096), (2048, 204800));
    assert_eq!(HardDrive { first: u64::MAX, ..drive }.in_units(4096), (u64::MAX, 204800));
}
