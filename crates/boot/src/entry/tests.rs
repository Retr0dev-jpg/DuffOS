use std::collections::BTreeMap;

use super::*;
use crate::path::tests::hex;

// Entries as different systems write them. Those of Windows and Ubuntu are from
// a listing of `efibootmgr -v` that somebody has published, both from one
// computer; those of OVMF are what it had in its variables after a start.

/// An entry as such a listing has it, in parts.
fn written(attributes: u32, description: &str, paths: &str, data: &str) -> Vec<u8> {
    let (paths, data) = (hex(paths), hex(data));
    let mut bytes = attributes.to_le_bytes().to_vec();
    bytes.extend((paths.len() as u16).to_le_bytes());
    bytes.extend(path::text_bytes(description));
    bytes.extend(paths);
    bytes.extend(data);
    bytes
}

/// The EFI partition of that computer.
const PARTITION: &str = "04 01 2a 00 01 00 00 00 00 08 00 00 00 00 00 00 00 20 03 00 00 00 00 00 d2 27 f2 64 31 92 19 41 b6 85 2f 4d bf ac 4f 14 02 02";

fn drive() -> HardDrive {
    HardDrive {
        number: 1,
        first: 0x800,
        sectors: 0x32000,
        guid: Some("64F227D2-9231-4119-B685-2F4DBFAC4F14".parse().unwrap()),
    }
}

fn windows() -> Vec<u8> {
    let file = "04 04 46 00 5c 00 45 00 46 00 49 00 5c 00 4d 00 69 00 63 00 72 00 6f 00 73 00 6f 00 66 00 74 00 5c 00 42 00 6f 00 6f 00 74 00 5c 00 62 00 6f 00 6f 00 74 00 6d 00 67 00 66 00 77 00 2e 00 65 00 66 00 69 00 00 00";
    let data = "57 49 4e 44 4f 57 53 00 01 00 00 00 88 00 00 00 78 00 00 00 42 00 43 00 44 00 4f 00 42 00 4a 00 45 00 43 00 54 00 3d 00 7b 00 39 00 64 00 65 00 61 00 38 00 36 00 32 00 63 00 2d 00 35 00 63 00 64 00 64 00 2d 00 34 00 65 00 37 00 30 00 2d 00 61 00 63 00 63 00 31 00 2d 00 66 00 33 00 32 00 62 00 33 00 34 00 34 00 64 00 34 00 37 00 39 00 35 00 7d 00 00 00 00 00 01 00 00 00 10 00 00 00 04 00 00 00 7f ff 04 00";
    written(1, "Windows Boot Manager", &format!("{PARTITION} {file} 7f ff 04 00"), data)
}

fn ubuntu() -> Vec<u8> {
    let file = "04 04 34 00 5c 00 45 00 46 00 49 00 5c 00 75 00 62 00 75 00 6e 00 74 00 75 00 5c 00 73 00 68 00 69 00 6d 00 78 00 36 00 34 00 2e 00 65 00 66 00 69 00 00 00";
    written(1, "ubuntu", &format!("{PARTITION} {file} 7f ff 04 00"), "")
}

/// The setup of OVMF, a program inside the firmware: active, hidden, and of the
/// category of such programs.
const OVMF_SETUP: &str = "090100002c0055006900410070007000000004071400c9bdb87cebf8344faaea3ee4af6516a10406140021aa2c4614760345836e8ab6f46623317fff0400";
/// What OVMF makes up for a SATA disk, with a mark of its own at the end.
const OVMF_DISK: &str = "01000000200055004500460049002000510045004d005500200048004100520044004400490053004b00200051004d00300030003000300035002000000002010c00d041030a0000000001010600021f03120a000200ffff00007fff04004eac0881119f594d850ee21a522c59b2";
const OVMF_SHELL: &str = "010000002c00450046004900200049006e007400650072006e0061006c0020005300680065006c006c00000004071400c9bdb87cebf8344faaea3ee4af6516a10406140083a5047c3e9e1c4fad65e05268d0b4d17fff0400";
/// What a board has from the network: PCI, the address of the adapter, IPv4.
const NETWORK: &str = "02010c00d041030a00000000 01010600001b 010106000000 030b25006c2408e385630000000000000000000000000000000000000000000000000000 00 030c1b0000000000000000000000000000000000000000000000 7fff0400";

fn ours() -> LoadOption {
    LoadOption::file(&drive(), volume::BOOT_MANAGER, "DuffOS")
}

// --- One entry -------------------------------------------------------------

#[test]
fn entries_of_others_are_read_back_byte_for_byte() {
    let network = written(1, "EFI PXE 0 for IPv4", NETWORK, "52 43");
    for (bytes, description, file, is_system) in [
        (windows(), "Windows Boot Manager", Some("\\EFI\\Microsoft\\Boot\\bootmgfw.efi"), true),
        (ubuntu(), "ubuntu", Some("\\EFI\\ubuntu\\shimx64.efi"), true),
        (hex(OVMF_SETUP), "UiApp", None, false),
        (hex(OVMF_DISK), "UEFI QEMU HARDDISK QM00005 ", None, true),
        (hex(OVMF_SHELL), "EFI Internal Shell", None, true),
        (network, "EFI PXE 0 for IPv4", None, true),
    ] {
        let option = LoadOption::parse(&bytes).unwrap();
        assert_eq!(option.bytes(), bytes, "{description}");
        assert_eq!(option.description, description);
        let target = option.target();
        assert_eq!(target.as_ref().map(|(_, file)| file.as_str()), file);
        assert!(target.is_none_or(|(found, _)| found == drive()));
        assert_eq!(option.is_system(), is_system, "{description}");
    }
    assert!(LoadOption::parse(&windows()).unwrap().data.starts_with(b"WINDOWS\0"));
}

#[test]
fn our_entry_is_like_that_of_ubuntu() {
    let theirs = LoadOption::file(&drive(), "/EFI/ubuntu/shimx64.efi", "ubuntu");
    assert_eq!(theirs.bytes(), ubuntu());
    let ours = ours();
    assert_eq!(LoadOption::parse(&ours.bytes()), Some(ours.clone()));
    assert_eq!(ours.target(), Some((drive(), "\\EFI\\DUFFOS\\bootmgr.efi".into())));
}

#[test]
fn a_file_can_be_cut_into_pieces() {
    for (pieces, whole) in [
        (&["\\EFI", "\\boot\\x.efi"][..], "\\EFI\\boot\\x.efi"),
        (&["\\EFI\\", "boot\\x.efi"], "\\EFI\\boot\\x.efi"),
        (&["\\EFI\\", "\\boot", "x.efi"], "\\EFI\\boot\\x.efi"),
        (&["\\EFI", "boot\\x.efi"], "\\EFI\\boot\\x.efi"),
    ] {
        let mut option = ours();
        option.paths.clear();
        path::push(&mut option.paths, kind::HARD_DRIVE, &drive().node());
        for piece in pieces {
            path::push(&mut option.paths, kind::FILE, &path::text_bytes(piece));
        }
        path::push(&mut option.paths, kind::END, &[]);
        assert_eq!(option.target().unwrap().1, whole);
    }
}

#[test]
fn half_an_entry_is_none() {
    let whole = windows();
    let data = LoadOption::parse(&whole).unwrap().data.len();
    for length in 0..whole.len() {
        // Without a part of what the program is told, it is an entry that
        // tells it less.
        assert_eq!(LoadOption::parse(&whole[..length]).is_some(), length >= whole.len() - data, "{length} bytes");
    }
    // The path is cut short inside: it starts nothing.
    let short = written(1, "x", "04 01 2a 00 01", "");
    assert_eq!(LoadOption::parse(&short).unwrap().target(), None);
    let empty = written(1, "", "", "");
    assert_eq!(LoadOption::parse(&empty).unwrap().target(), None);
}

#[test]
fn any_bytes_are_read_without_a_panic() {
    let mut state = 0x1357_9BDF_0246_8ACEu64;
    let whole = [windows(), ubuntu(), hex(OVMF_DISK)];
    for turn in 0..30_000 {
        let mut bytes = whole[turn % whole.len()].clone();
        for _ in 0..3 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let at = state as usize % bytes.len();
            bytes[at] = (state >> 40) as u8;
        }
        if let Some(option) = LoadOption::parse(&bytes) {
            option.target();
        }
    }
}

// --- The list --------------------------------------------------------------

/// The variables of a firmware, and what it does wrong.
#[derive(Default)]
struct Firmware {
    variables: BTreeMap<String, Vec<u8>>,
    reads: usize,
    writes: Vec<String>,
    /// Refuses to write this variable.
    refuses: Option<String>,
    /// Refuses to give out this one.
    hides: Option<String>,
    /// Says that it has written something and has not.
    forgets: bool,
    /// Puts this entry first whenever the order is written.
    prefers: Option<u16>,
}

impl Variables for Firmware {
    fn read(&mut self, name: &str) -> Result<Option<Vec<u8>>, String> {
        self.reads += 1;
        if self.hides.as_deref() == Some(name) {
            return Err("DEVICE_ERROR".into());
        }
        Ok(self.variables.get(name).cloned())
    }

    fn write(&mut self, name: &str, data: &[u8]) -> Result<(), String> {
        self.writes.push(name.into());
        if self.refuses.as_deref() == Some(name) {
            return Err("OUT_OF_RESOURCES".into());
        }
        let mut data = data.to_vec();
        if let Some(first) = self.prefers.filter(|_| name == ORDER) {
            data = [&first.to_le_bytes(), &data[..]].concat();
        }
        match () {
            () if self.forgets => {}
            () if data.is_empty() => drop(self.variables.remove(name)),
            () => drop(self.variables.insert(name.into(), data)),
        }
        Ok(())
    }
}

impl Firmware {
    fn with(entries: &[(u16, Vec<u8>)], order: &[u16]) -> Self {
        let mut firmware = Self::default();
        for (number, bytes) in entries {
            firmware.variables.insert(name_of(*number), bytes.clone());
        }
        write_order(&mut firmware, order).unwrap();
        firmware.writes.clear();
        firmware
    }

    fn order(&self) -> Vec<u16> {
        self.variables.get(ORDER).map_or(Vec::new(), |bytes| {
            bytes.chunks(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect()
        })
    }
}

/// A computer with Windows and Ubuntu.
fn with_others() -> Firmware {
    let entries = [(0, hex(OVMF_SETUP)), (1, windows()), (2, ubuntu()), (4, hex(OVMF_DISK))];
    Firmware::with(&entries, &[2, 1, 0, 4])
}

#[test]
fn the_entry_takes_the_first_number_that_is_free_and_the_first_place() {
    let mut firmware = with_others();
    let before = firmware.variables.clone();
    assert_eq!(install_entry(&mut firmware, &ours()), Ok(3));
    assert_eq!(firmware.order(), [3, 2, 1, 0, 4]);
    assert_eq!(firmware.variables["Boot0003"], ours().bytes());
    // The entry first, then the order; and nothing else is touched.
    assert_eq!(firmware.writes, ["Boot0003", "BootOrder"]);
    for (name, bytes) in &before {
        assert!(name == ORDER || firmware.variables[name] == *bytes, "{name}");
    }

    // Once more changes nothing and writes nothing.
    firmware.writes.clear();
    assert_eq!(install_entry(&mut firmware, &ours()), Ok(3));
    assert_eq!(firmware.writes, [""; 0]);
}

#[test]
fn a_computer_that_has_no_order_yet() {
    let mut firmware = Firmware::default();
    assert_eq!(install_entry(&mut firmware, &ours()), Ok(0));
    assert_eq!(firmware.order(), [0]);
    // One that has lost it: the entries are still there and stay.
    let mut firmware = with_others();
    firmware.variables.remove(ORDER);
    assert_eq!(install_entry(&mut firmware, &ours()), Ok(3));
    assert_eq!(firmware.order(), [3]);
    // One in which it is not a whole number of entries.
    firmware.variables.insert(ORDER.into(), vec![2, 0, 1]);
    assert_eq!(install_entry(&mut firmware, &ours()), Ok(3));
    assert_eq!(firmware.order(), [3, 2]);
}

#[test]
fn an_entry_that_is_there_is_used_again() {
    // The partition has moved on the disk since: the same entry says where it
    // is now. Somebody has put it last, and written the file in capitals.
    let old = HardDrive { number: 3, first: 0x100000, ..drive() };
    let old = LoadOption::file(&old, "/EFI/DUFFOS/BOOTMGR.EFI", "DuffOS").bytes();
    let mut firmware = Firmware::with(&[(1, windows()), (0x1F, old.clone())], &[1, 0x1F]);
    assert_eq!(install_entry(&mut firmware, &ours()), Ok(0x1F));
    assert_eq!(firmware.order(), [0x1F, 1]);
    assert_eq!(firmware.variables["Boot001F"], ours().bytes());
    assert!(!firmware.variables.contains_key("Boot0000"));

    // The power went before it was in the order.
    let mut firmware = Firmware::with(&[(0, windows()), (1, old)], &[0]);
    assert_eq!(install_entry(&mut firmware, &ours()), Ok(1));
    assert_eq!(firmware.order(), [1, 0]);
    assert_eq!(firmware.variables.len(), 3);

    // DuffOS on another partition is another system.
    let other = LoadOption::file(&HardDrive { guid: Some(Guid([9; 16])), ..drive() }, volume::BOOT_MANAGER, "DuffOS");
    let mut firmware = Firmware::with(&[(0, other.bytes())], &[0]);
    assert_eq!(install_entry(&mut firmware, &ours()), Ok(1));
    assert_eq!(firmware.variables["Boot0000"], other.bytes());
}

#[test]
fn an_order_with_numbers_nobody_has_and_some_twice() {
    let mut firmware = Firmware::with(&[(1, windows())], &[0, 7, 1, 7, 1]);
    // Number 0 is free although the order has it.
    assert_eq!(install_entry(&mut firmware, &ours()), Ok(0));
    assert_eq!(firmware.order(), [0, 7, 1, 7, 1]);
    assert_eq!(firmware.writes, ["Boot0000"]);
}

#[test]
fn every_number_is_taken() {
    let mut firmware = Firmware::default();
    for number in 0..=u16::MAX {
        firmware.variables.insert(name_of(number), windows());
    }
    assert_eq!(install_entry(&mut firmware, &ours()), Err(EntryError::Full));
    assert_eq!(firmware.writes, [""; 0]);
    firmware.variables.remove("BootFFFF");
    assert_eq!(install_entry(&mut firmware, &ours()), Ok(0xFFFF));
}

#[test]
fn a_firmware_that_does_not_do_as_it_is_told() {
    let why = String::from("OUT_OF_RESOURCES");
    // It does not take the entry: everything is as before.
    let mut firmware = with_others();
    let before = firmware.variables.clone();
    firmware.refuses = Some("Boot0003".into());
    assert_eq!(install_entry(&mut firmware, &ours()), Err(EntryError::Write("Boot0003".into(), why.clone())));
    assert_eq!(firmware.variables, before);
    // It takes the entry and not the order: the entry goes again.
    firmware.refuses = Some(ORDER.into());
    assert_eq!(install_entry(&mut firmware, &ours()), Err(EntryError::Write(ORDER.into(), why)));
    assert_eq!(firmware.variables, before);

    // It says yes and does nothing.
    let mut firmware = Firmware { forgets: true, ..with_others() };
    assert_eq!(install_entry(&mut firmware, &ours()), Err(EntryError::NotKept("Boot0003".into())));
    // It has its own idea of who is first.
    let mut firmware = Firmware { prefers: Some(1), ..with_others() };
    assert_eq!(install_entry(&mut firmware, &ours()), Err(EntryError::NotKept(ORDER.into())));

    // It does not say what it has. Nothing is written blindly.
    for hidden in [ORDER, "Boot0001"] {
        let mut firmware = with_others();
        firmware.hides = Some(hidden.into());
        let error = EntryError::Read(hidden.into(), "DEVICE_ERROR".into());
        assert_eq!(install_entry(&mut firmware, &ours()), Err(error.clone()));
        assert_eq!(remove_entry(&mut firmware, drive().guid.unwrap()), Err(error));
        assert_eq!(firmware.writes, [""; 0]);
    }
}

#[test]
fn an_entry_is_for_a_file_on_a_partition() {
    let mut firmware = with_others();
    let old = LoadOption::file(&HardDrive { guid: None, ..drive() }, volume::BOOT_MANAGER, "DuffOS");
    for option in [old, LoadOption::parse(&hex(OVMF_DISK)).unwrap()] {
        assert_eq!(install_entry(&mut firmware, &option), Err(EntryError::NoPartition));
    }
    assert_eq!(firmware.writes, [""; 0]);
}

#[test]
fn few_questions_are_asked() {
    // Each is a call of the firmware, during which some computers stand still.
    let mut firmware = with_others();
    install_entry(&mut firmware, &ours()).unwrap();
    assert!(firmware.reads <= 12, "{}", firmware.reads);
}

#[test]
fn only_our_entries_go() {
    let mut firmware = with_others();
    let before = firmware.variables.clone();
    install_entry(&mut firmware, &ours()).unwrap();
    // One that somebody has made by hand, for the same file.
    firmware.variables.insert("Boot0009".into(), LoadOption::file(&drive(), volume::BOOT_MANAGER, "mine").bytes());
    write_order(&mut firmware, &[3, 9, 2, 1, 0, 4, 9]).unwrap();
    // Windows and Ubuntu start from the same partition.
    assert_eq!(remove_entry(&mut firmware, drive().guid.unwrap()), Ok(2));
    assert_eq!(firmware.variables, before);
    firmware.writes.clear();
    assert_eq!(remove_entry(&mut firmware, drive().guid.unwrap()), Ok(0));
    assert_eq!(remove_entry(&mut firmware, Guid([9; 16])), Ok(0));
    assert_eq!(firmware.writes, [""; 0]);

    // It was the only one.
    let mut firmware = Firmware::default();
    install_entry(&mut firmware, &ours()).unwrap();
    assert_eq!(remove_entry(&mut firmware, drive().guid.unwrap()), Ok(1));
    assert!(firmware.variables.is_empty());
}

#[test]
fn the_other_systems_one_can_choose() {
    let other_disk = HardDrive { guid: Some(Guid([9; 16])), ..drive() };
    let mut firmware = with_others();
    install_entry(&mut firmware, &ours()).unwrap();
    for (number, option) in [
        (5, written(1, "EFI PXE 0 for IPv4", NETWORK, "")),
        (6, LoadOption::file(&other_disk, volume::BOOT_MANAGER, "DuffOS on the stick").bytes()),
        // Switched off, hidden, a tool, and damaged.
        (7, LoadOption { attributes: 0, ..LoadOption::parse(&windows()).unwrap() }.bytes()),
        (8, LoadOption { attributes: 9, ..LoadOption::parse(&windows()).unwrap() }.bytes()),
        (9, LoadOption { attributes: 0x101, ..LoadOption::parse(&windows()).unwrap() }.bytes()),
        (10, vec![1, 0, 0]),
    ] {
        firmware.variables.insert(name_of(number), option);
    }
    write_order(&mut firmware, &[3, 5, 2, 0, 1, 4, 6, 7, 8, 9, 10, 11, 2]).unwrap();
    let mut own = drive().guid;
    let systems = |firmware: &mut Firmware, own| -> Vec<String> {
        other_systems(firmware, own, true).unwrap().into_iter().map(|(number, name)| format!("{number} {name}")).collect()
    };
    assert_eq!(systems(&mut firmware, own), ["2 ubuntu", "1 Windows Boot Manager", "6 DuffOS on the stick"]);
    // One that the firmware does not give out does not hide the others.
    firmware.hides = Some("Boot0002".into());
    assert_eq!(systems(&mut firmware, own), ["1 Windows Boot Manager", "6 DuffOS on the stick"]);
    // Nobody knows which one is ours: then it is in the list.
    own = None;
    assert_eq!(systems(&mut firmware, own), ["3 DuffOS", "1 Windows Boot Manager", "6 DuffOS on the stick"]);
    firmware.hides = Some(ORDER.into());
    assert!(other_systems(&mut firmware, own, true).is_err());
    assert_eq!(other_systems(&mut Firmware::default(), own, true), Ok(Vec::new()));
}

#[test]
fn an_entry_of_the_board_for_our_own_disk_is_not_another_system() {
    let without_entry = |guid, name| LoadOption::file(&HardDrive { guid: Some(guid), ..drive() }, volume::WITHOUT_ENTRY, name).bytes();
    let mut firmware = Firmware::with(
        &[(0, without_entry(drive().guid.unwrap(), "UEFI OS")), (1, without_entry(Guid([9; 16]), "UEFI OS on the stick"))],
        &[0, 1],
    );
    let own = drive().guid;
    assert_eq!(other_systems(&mut firmware, own, true), Ok(vec![(1, "UEFI OS on the stick".into())]));
    // The file there is somebody else's.
    assert_eq!(other_systems(&mut firmware, own, false).unwrap().len(), 2);
}

#[test]
fn the_firmware_is_asked_for_something_at_its_next_start() {
    let mut firmware = with_others();
    firmware.writes.clear();
    start_next(&mut firmware, 0x102).unwrap();
    assert_eq!(firmware.variables["BootNext"], [2, 1]);

    // Only where the firmware says that it can. It may have been asked for
    // something else already.
    assert!(!has_settings(&mut firmware));
    for (offered, can) in [(&[0x41, 0, 0, 0, 0, 0, 0, 0][..], true), (&[0x40, 0, 0, 0, 0, 0, 0, 0], false), (&[1, 0, 0, 0], false)] {
        firmware.variables.insert("OsIndicationsSupported".into(), offered.into());
        assert_eq!(has_settings(&mut firmware), can);
    }
    firmware.variables.insert("OsIndications".into(), vec![4, 0, 0, 0, 0, 0, 0, 0]);
    show_settings(&mut firmware).unwrap();
    assert_eq!(firmware.variables["OsIndications"], [5, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(firmware.writes, ["BootNext", "OsIndications"]);
    firmware.refuses = Some("OsIndications".into());
    assert_eq!(show_settings(&mut firmware), Err(EntryError::Write("OsIndications".into(), "OUT_OF_RESOURCES".into())));
}

#[test]
fn what_is_said_when_it_does_not_work() {
    for (error, text) in [
        (EntryError::Read("BootOrder".into(), "DEVICE_ERROR".into()), "the firmware did not give out BootOrder (DEVICE_ERROR)"),
        (EntryError::Write("Boot0003".into(), "WRITE_PROTECTED".into()), "the firmware did not take Boot0003 (WRITE_PROTECTED)"),
        (EntryError::NotKept("Boot0003".into()), "the firmware did not keep Boot0003"),
        (EntryError::Full, "the firmware has no room for another entry"),
        (EntryError::NoPartition, "the entry is not for a file on a partition with a GUID"),
    ] {
        assert_eq!(error.to_string(), text);
    }
}
