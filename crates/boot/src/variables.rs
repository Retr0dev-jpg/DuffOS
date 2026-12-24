//! Which variables of the firmware a program of the system may use, and what it may
//! write to them.
//!
//! The firmware keeps much more in its variables than what is started: its own
//! settings, keys, what it knows about the memory. There are computers that never
//! start again when the wrong one is written or taken away. So these are the only
//! ones there are for programs, all of them with the GUID of the UEFI specification,
//! and what is written has to look like what belongs there.

use crate::entry::LoadOption;

/// Bytes a value can have at most. The entry of a system takes a few hundred.
pub const MAX_BYTES: usize = 4096;

/// What the next start of the firmware is asked for, a bit for each wish.
pub const OS_INDICATIONS: &str = "OsIndications";
/// Ask the firmware to show its settings at the next start: the only wish that a
/// system has here, of all that there are.
pub const OS_INDICATION_SETTINGS: u64 = 1;

/// The number of the entry that a variable `Boot####` is. The four digits are
/// hexadecimal, with capital letters.
pub fn entry_number(name: &str) -> Option<u16> {
    let digits = name.strip_prefix("Boot")?;
    let is_digit = |byte: u8| matches!(byte, b'0'..=b'9' | b'A'..=b'F');
    (digits.len() == 4 && digits.bytes().all(is_digit)).then(|| u16::from_str_radix(digits, 16).ok()).flatten()
}

/// Whether a program of the system may read the variable with this name.
pub fn may_read(name: &str) -> bool {
    matches!(
        name,
        "BootOrder" | "BootCurrent" | "BootNext" | "SecureBoot" | "SetupMode" | "OsIndicationsSupported"
    ) || entry_number(name).is_some()
}

/// Whether a program of the system may write the variable with this name.
pub fn may_write(name: &str) -> bool {
    matches!(name, "BootOrder" | "BootNext" | OS_INDICATIONS) || entry_number(name).is_some()
}

/// Whether `data` is something that belongs into the variable with this name, which
/// a program may write. No data at all takes any of them away.
pub fn fits(name: &str, data: &[u8]) -> bool {
    if data.is_empty() {
        return true;
    }
    if data.len() > MAX_BYTES {
        return false;
    }
    match name {
        "BootOrder" => data.len().is_multiple_of(2),
        "BootNext" => data.len() == 2,
        OS_INDICATIONS => data.try_into().is_ok_and(|bytes| u64::from_le_bytes(bytes) & !OS_INDICATION_SETTINGS == 0),
        _ => LoadOption::parse(data).is_some(),
    }
}

#[cfg(test)]
mod tests {
    use duffos_fs::gpt::Guid;

    use super::*;
    use crate::origin::HardDrive;

    #[test]
    fn an_entry_has_four_digits() {
        assert_eq!(entry_number("Boot0000"), Some(0));
        assert_eq!(entry_number("Boot00AF"), Some(0xAF));
        assert_eq!(entry_number("BootFFFF"), Some(0xFFFF));
        for name in ["Boot", "Boot000", "Boot00000", "Boot00af", "Boot+001", "Boot 001", "boot0001", "BootOrder", "Boot000G"] {
            assert_eq!(entry_number(name), None, "{name}");
        }
    }

    #[test]
    fn a_program_gets_to_what_is_about_starting_and_to_nothing_else() {
        for name in ["BootOrder", "BootNext", "Boot0001"] {
            assert!(may_read(name) && may_write(name), "{name}");
        }
        for name in ["BootCurrent", "SecureBoot", "SetupMode", "OsIndicationsSupported"] {
            assert!(may_read(name) && !may_write(name), "{name}");
        }
        assert!(may_write("OsIndications"));
        for name in ["", "PK", "KEK", "db", "dbx", "Lang", "ConOut", "Setup", "MemoryTypeInformation", "Boot", "bootorder", "BootOrder "] {
            assert!(!may_read(name) && !may_write(name), "{name}");
        }
    }

    #[test]
    fn what_is_written_looks_like_what_belongs_there() {
        let drive = HardDrive {
            number: 1,
            first: 2048,
            sectors: 4096,
            guid: Some(Guid([7; 16])),
        };
        let entry = LoadOption::file(&drive, "/EFI/DuffOS/start.efi", "DuffOS").bytes();
        for (name, right, wrong) in [
            ("BootOrder", &[1, 0, 2, 0][..], &[1, 0, 2][..]),
            ("BootNext", &[1, 0], &[1, 0, 2, 0]),
            ("OsIndications", &[1, 0, 0, 0, 0, 0, 0, 0], &[4, 0, 0, 0, 0, 0, 0, 0]),
            ("OsIndications", &[0; 8], &[1, 0, 0, 0]),
            ("Boot0001", &entry, &entry[..entry.len() - 1]),
            ("Boot0001", &entry, &[0; 5]),
        ] {
            assert!(fits(name, right) && fits(name, &[]), "{name}");
            assert!(!fits(name, wrong), "{name}: {wrong:?}");
        }
        assert!(!fits("BootOrder", &[0; MAX_BYTES + 2]));
    }
}
