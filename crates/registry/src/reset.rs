//! What stays when the settings are put back to what a new system has.
//!
//! Somebody who does that sits before a computer that does not work as it should, and does
//! not know which of the settings is to blame. So all of them go, but for what is no
//! setting at all: which programs are installed, and what somebody needs to read the
//! screen, to type, and to know what time it is. Without the first, programs that are on
//! the disk could not be started or taken off any more; without the second he could not go
//! on.

use alloc::string::String;

use crate::{Registry, clock, first_start, key, network, programs, system};

/// The keys that stay, each with everything below it.
const KEPT: [&str; 12] = [
    programs::BRANCH,
    // What `duffos_pack` knows of what it has installed.
    "system/installed",
    // Whose the files are that one has left which was taken off: without it a program that only says
    // that it has the same id would get them.
    "system/left",
    system::LANGUAGE,
    system::KEYBOARD_LAYOUT,
    system::OTHER_LAYOUTS,
    network::TIME_ZONE,
    // What time the clock of the computer has: whether another system on it looks after it, and
    // what it is ahead of universal time. Without the second it would be taken for another one.
    clock::HARDWARE,
    clock::AHEAD,
    // Whoever has not been asked anything yet is still asked.
    first_start::KEY,
    // Where the backups are, and that they are those of this computer: without it none would be
    // made any more, and nobody would hear of it.
    "system/backup",
    // It only spares somebody looking for his name.
    "system/security/last user",
];

/// Whether the value at `key`, a normalized one, stays. What a user has for himself stays
/// if it would for the whole computer.
pub fn is_kept(key: &str) -> bool {
    let common = system::common(key);
    let key = key::lower(common.as_deref().unwrap_or(key));
    KEPT.iter().any(|kept| key::is_under(&key, kept))
}

/// The text of a branch with nothing in it but what stays. `None` if nothing does, and it
/// needs no file.
pub fn kept_of(registry: &Registry, branch: &str) -> Option<String> {
    let mut kept = Registry::new();
    for entry in registry.list(branch).ok()?.filter(|entry| is_kept(&entry.key)) {
        // It has been in a registry until now.
        let _ = kept.set(&entry.key, entry.value.clone());
    }
    let mut text = String::new();
    // Writing to a `String` does not fail.
    let _ = kept.write_branch(branch, &mut text);
    (!kept.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::is_complete;

    fn registry(branches: &[(&str, &str)]) -> Registry {
        let mut registry = Registry::new();
        for (branch, text) in branches {
            assert_eq!(registry.load_branch(branch, text).ignored, 0);
        }
        registry
    }

    #[test]
    fn programs_stay_and_what_somebody_needs_to_go_on() {
        let registry = registry(&[
            (
                "system",
                "Display/screen size = 640x480\nlanguage = it\nkeyboard/layout = it\nkeyboard/other layouts = [us]\n\
                 desktop/colour = Mist\nprograms/clock = /Apps/Clock/clock.app\ninstalled/clock/name = Clock\nleft/knock = nobody\n\
                 network/address = 10.0.0.300\nnetwork/time zone = Rome\nclock/hardware = local\nclock/ahead = +01:00\n\
                 first start = everything\nprinters/default = one\nbackup/target = /Volumes/STICK\n\
                 security/last user = 2\nprogramsx = 1\n",
            ),
            ("user", "language = it\nmouse/speed = fast\nkeyboard/layout = it\nbackup/every = week\n"),
            ("apps/desktop", "icons = [a, b]\n"),
        ]);
        let values = |branch: &str| -> Vec<String> {
            let text = kept_of(&registry, branch).unwrap();
            assert!(is_complete(&text));
            text.lines().filter(|line| !line.starts_with('#')).map(String::from).collect()
        };
        assert_eq!(values("system"), [
            "backup/target = /Volumes/STICK",
            "clock/ahead = +01:00",
            "clock/hardware = local",
            "first start = everything",
            "installed/clock/name = Clock",
            "keyboard/layout = it",
            "keyboard/other layouts = [us]",
            "language = it",
            "left/knock = nobody",
            "network/time zone = Rome",
            "programs/clock = /Apps/Clock/clock.app",
            "security/last user = 2",
        ]);
        assert_eq!(values("user"), ["backup/every = week", "keyboard/layout = it", "language = it"]);
        assert_eq!(kept_of(&registry, "apps/desktop"), None);
        assert_eq!(kept_of(&registry, "types"), None);
    }

    #[test]
    fn the_names_are_those_of_keys() {
        for kept in KEPT {
            assert_eq!(key::normalize_prefix(kept).as_deref(), Ok(kept));
            assert_eq!(key::lower(kept), kept, "it is compared with keys in small letters");
        }
    }
}
