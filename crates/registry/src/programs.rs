//! The programs the system knows of, as the registry holds them.
//!
//! The Menu of the desktop lists these programs, and "Open with" in the
//! File Explorer offers them. Each is a key under [`BRANCH`]: its last name
//! is the id of the program, its value the path of the program's file.
//!
//! ```text
//! system/programs/clock = /Apps/Clock/clock.app
//! ```
//!
//! The programs of the system itself ([`SYSTEM`]) are in the list without
//! a key, in the order of the Menu, and no key puts another file in the
//! place of one of them: whatever the registry holds, the system can
//! start its own programs. Some of them are not in the Menu: the
//! Installer, Archive, Pictures and the PDF Viewer, which are started by opening
//! a file; the Desktop, which the system starts itself and which draws the icons on the
//! background; Welcome, which the system starts on a computer that DuffOS has just been
//! installed on; Recovery, which has a start of its own; and Message, which other programs start when they have
//! something to ask. Every key adds a program behind them, and such a
//! program is in the Menu. What a program is called and which picture stands
//! for it is not stored here: the file of the program says so itself, in its
//! note.
//!
//! A value that names no program stays in the registry as it is and is
//! passed over; [`list`] says which values those were.

use alloc::collections::TryReserveError;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::{Value, key};

/// The file with the licences of what others have written in the system and its programs. The
/// build tool makes it, and it lies among the programs because they, with it, belong to the
/// version that runs: an update brings its own, and going back takes that of the version before.
pub const LICENCES: &str = "/System/Apps/licences.txt";

/// The keys of the programs begin with this.
pub const BRANCH: &str = "system/programs";
/// The longest id a program can have, in bytes.
pub const MAX_ID_BYTES: usize = 32;

/// The ids of the programs of the system.
pub const NOTEPAD: &str = "notepad";
pub const EXPLORER: &str = "explorer";
pub const PROMPT: &str = "prompt";
pub const CALCULATOR: &str = "calc";
pub const PLAYER: &str = "player";
pub const CAMERA: &str = "camera";
pub const SETTINGS: &str = "settings";
pub const TASK_MANAGER: &str = "taskmgr";
pub const REGISTRY_EDITOR: &str = "regedit";
pub const DISKS: &str = "disks";
pub const BACKUP: &str = "backup";
pub const SETUP: &str = "setup";
pub const UPDATE: &str = "update";
pub const INSTALLER: &str = "installer";
pub const DESKTOP: &str = "desktop";
pub const MESSAGE: &str = "message";
pub const ARCHIVE: &str = "archive";
pub const PICTURES: &str = "pictures";
pub const PDF: &str = "pdf";
pub const RECOVERY: &str = "recovery";
pub const WELCOME: &str = "welcome";

/// The picture of Programs and Updates, and that of the files it opens: something that
/// comes down onto the disk.
pub const UPDATE_ICON: &str =
    "#2E8B57 block 4 4 56 56 12; #FFFFFF line 32 14 32 38 6, line 21 28 32 39 6, line 43 28 32 39 6, line 18 50 46 50 6";

/// A program of the system itself. What its file says about it is repeated
/// here, for when the file cannot be read; the tool that builds the system
/// refuses to go on when the two differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OfTheSystem {
    /// The name the system knows the program by.
    pub id: &'static str,
    /// The file of the program.
    pub file: &'static str,
    /// What the program is called: the name that its note has.
    pub name: &'static str,
    /// The picture that stands for it: the one that its note names.
    pub icon: &'static str,
    /// It has one window at most, as its note says.
    pub single: bool,
    /// It is a tool for the system itself: the Menu lists it apart from the
    /// programs one works with.
    pub tool: bool,
    /// The Menu lists it. A program that is only there to open files of
    /// one kind is not listed.
    pub menu: bool,
}

/// The programs of the system; those the Menu lists, in its order.
pub const SYSTEM: [OfTheSystem; 21] = [
    OfTheSystem {
        id: NOTEPAD,
        file: "/System/Apps/notepad.app",
        name: "Notepad",
        icon: "notepad",
        single: false,
        tool: false,
        menu: true,
    },
    OfTheSystem {
        id: EXPLORER,
        file: "/System/Apps/explorer.app",
        name: "File Explorer",
        icon: "folder",
        single: false,
        tool: false,
        menu: true,
    },
    OfTheSystem {
        id: PROMPT,
        file: "/System/Apps/prompt.app",
        name: "Command Prompt",
        icon: "terminal",
        single: false,
        tool: false,
        menu: true,
    },
    OfTheSystem {
        id: CALCULATOR,
        file: "/System/Apps/calc.app",
        name: "Calculator",
        icon: "calculator",
        single: false,
        tool: false,
        menu: true,
    },
    OfTheSystem {
        id: PLAYER,
        file: "/System/Apps/player.app",
        name: "Player",
        icon: "#6A50B0 block 4 4 56 56 12; #FFFFFF disc 22 44 7, disc 42 39 7, line 27 44 27 19 5, line 47 39 47 14 5, line 27 19 47 14 8",
        single: true,
        tool: false,
        menu: true,
    },
    OfTheSystem {
        id: CAMERA,
        file: "/System/Apps/camera.app",
        name: "Camera",
        icon: "#C4572E block 4 4 56 56 12; #FFFFFF ring 32 27 14 5, disc 32 27 5, line 32 43 32 50 5, line 21 51 43 51 5",
        single: true,
        tool: false,
        menu: true,
    },
    OfTheSystem {
        id: SETTINGS,
        file: "/System/Apps/settings.app",
        name: "Settings",
        icon: "gear",
        single: true,
        tool: true,
        menu: true,
    },
    OfTheSystem {
        id: TASK_MANAGER,
        file: "/System/Apps/taskmgr.app",
        name: "Task Manager",
        icon: "activity",
        single: true,
        tool: true,
        menu: true,
    },
    OfTheSystem {
        id: REGISTRY_EDITOR,
        file: "/System/Apps/regedit.app",
        name: "Registry Editor",
        icon: "registry",
        single: true,
        tool: true,
        menu: true,
    },
    OfTheSystem {
        id: DISKS,
        file: "/System/Apps/disks.app",
        name: "Disks",
        icon: "#5B7083 block 4 14 56 36 6; #2E8B6A block 10 20 22 13 2; #D98B1F block 34 20 8 13 2; #FFFFFF block 44 20 10 13 2, line 13 42 31 42 4, disc 49 42 3",
        single: true,
        tool: true,
        menu: true,
    },
    OfTheSystem {
        id: BACKUP,
        file: "/System/Apps/backup.app",
        name: "Backup",
        icon: "#2E7D8C block 6 8 52 48 9; #FFFFFF disc 32 32 16; #2E7D8C disc 32 32 12; #FFFFFF line 32 24 32 33 4, line 32 33 39 37 4",
        single: true,
        tool: true,
        menu: true,
    },
    OfTheSystem {
        id: SETUP,
        file: "/System/Apps/setup.app",
        name: "Install DuffOS",
        icon: "install-disk",
        single: true,
        tool: true,
        menu: true,
    },
    OfTheSystem {
        id: UPDATE,
        file: "/System/Apps/update.app",
        name: "Programs and Updates",
        icon: UPDATE_ICON,
        single: true,
        tool: true,
        menu: true,
    },
    OfTheSystem {
        id: INSTALLER,
        file: "/System/Apps/installer.app",
        name: "Installer",
        icon: "package",
        single: true,
        tool: true,
        menu: false,
    },
    OfTheSystem {
        id: DESKTOP,
        file: "/System/Apps/desktop.app",
        name: "Desktop",
        icon: "desktop",
        single: true,
        tool: true,
        menu: false,
    },
    OfTheSystem {
        id: MESSAGE,
        file: "/System/Apps/message.app",
        name: "Message",
        icon: "info",
        single: false,
        tool: true,
        menu: false,
    },
    OfTheSystem {
        id: ARCHIVE,
        file: "/System/Apps/archive.app",
        name: "Archive",
        icon: "archive",
        single: false,
        tool: false,
        menu: false,
    },
    OfTheSystem {
        id: PICTURES,
        file: "/System/Apps/pictures.app",
        name: "Pictures",
        icon: "#2C7DA0 block 4 8 56 48 7; #F5C552 disc 44 21 6; #FFFFFF line 12 47 26 31 6, line 26 31 36 43 6, line 36 43 42 37 6, line 42 37 52 47 6",
        single: false,
        tool: false,
        menu: false,
    },
    OfTheSystem {
        id: PDF,
        file: "/System/Apps/pdf.app",
        name: "PDF Viewer",
        icon: "pdf-file",
        single: false,
        tool: false,
        menu: false,
    },
    // Not in the Menu: it is for a computer that does not start any more, and a start for
    // recovery opens it by itself.
    OfTheSystem {
        id: RECOVERY,
        file: "/System/Apps/recovery.app",
        name: "Recovery",
        icon: "#B23A34 block 21 5 22 14 6; #D9534F block 5 12 54 44 8; #FFFFFF block 27 21 10 26 2, block 19 29 26 10 2",
        single: true,
        tool: true,
        menu: false,
    },
    OfTheSystem {
        id: WELCOME,
        file: "/System/Apps/welcome.app",
        name: "Welcome",
        icon: "logo",
        single: true,
        tool: true,
        menu: false,
    },
];

/// The program of the system with this id, if it is one.
pub fn of_the_system(id: &str) -> Option<&'static OfTheSystem> {
    SYSTEM.iter().find(|program| program.id == id)
}

/// A program the system knows of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Known {
    /// The name the system knows the program by.
    pub id: String,
    /// The path of its file.
    pub file: String,
}

/// A value under [`BRANCH`] that does not name a program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unusable {
    pub key: String,
    pub value: Value,
}

impl fmt::Display for Unusable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} = {} does not name a program (the key ends with the id of the program, which is none of the system's own; the value is the path of its file)",
            self.key, self.value
        )
    }
}

/// Whether a text can be the id of a program: small letters, digits and
/// `-`, beginning with a letter, [`MAX_ID_BYTES`] bytes at most. The SDK
/// asks the same of the id in a program's note.
pub fn is_id(id: &str) -> bool {
    id.len() <= MAX_ID_BYTES
        && id.starts_with(|first: char| first.is_ascii_lowercase())
        && id
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
}

/// The key that names the file of the program with this id.
pub fn key_of(id: &str) -> String {
    let mut key = String::from(BRANCH);
    key.push(key::SEPARATOR);
    key.push_str(id);
    key
}

/// The id a key under [`BRANCH`] stands for: its one name below the branch,
/// in small letters, if that can be an id.
fn id_of(key: &str) -> Option<String> {
    let key = key::lower(key);
    let below = key.strip_prefix(BRANCH)?.strip_prefix(key::SEPARATOR)?;
    (!below.contains(key::SEPARATOR) && is_id(below)).then(|| String::from(below))
}

/// The programs the system knows of: those of the system first, in the
/// order of the Menu, then the others in the order of `stored`, which are
/// the values the registry holds under [`BRANCH`] with their whole keys.
/// Of two keys for one id the first counts. Also returns the values that
/// name no program.
pub fn list(stored: impl IntoIterator<Item = (String, Value)>) -> Result<(Vec<Known>, Vec<Unusable>), TryReserveError> {
    let mut known: Vec<Known> = SYSTEM
        .iter()
        .map(|program| Known {
            id: String::from(program.id),
            file: String::from(program.file),
        })
        .collect();
    let mut unusable = Vec::new();
    for (key, value) in stored {
        let file = value
            .as_text()
            .filter(|file| file.starts_with('/') && file.len() > 1);
        match (id_of(&key), file) {
            (Some(id), Some(file)) if !known.iter().any(|program| program.id == id) => {
                known.try_reserve(1)?;
                known.push(Known {
                    id,
                    file: String::from(file),
                })
            }
            _ => {
                unusable.try_reserve(1)?;
                unusable.push(Unusable { key, value })
            }
        }
    }
    Ok((known, unusable))
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;
    use alloc::vec;

    use super::*;

    fn ids(known: &[Known]) -> Vec<&str> {
        known.iter().map(|program| program.id.as_str()).collect()
    }

    #[test]
    fn nothing_stored_gives_the_programs_of_the_system_in_the_order_of_the_menu() {
        let (known, unusable) = list(vec![]).unwrap();
        assert_eq!(
            ids(&known),
            [
                "notepad",
                "explorer",
                "prompt",
                "calc",
                "player",
                "camera",
                "settings",
                "taskmgr",
                "regedit",
                "disks",
                "backup",
                "setup",
                "update",
                "installer",
                "desktop",
                "message",
                "archive",
                "pictures",
                "pdf",
                "recovery",
                "welcome",
            ]
        );
        assert!(
            known
                .iter()
                .all(|program| program.file.starts_with("/System/Apps/")
                    && program.file.ends_with(".app"))
        );
        assert!(unusable.is_empty());
        for program in SYSTEM {
            assert!(is_id(program.id), "{}", program.id);
            assert_eq!(of_the_system(program.id), Some(&program));
        }
        assert_eq!(of_the_system("clock"), None);
        // The Menu lists thirteen of them.
        let listed: Vec<&str> = SYSTEM
            .iter()
            .filter(|program| program.menu)
            .map(|program| program.id)
            .collect();
        assert_eq!(
            listed,
            [
                "notepad", "explorer", "prompt", "calc", "player", "camera", "settings", "taskmgr", "regedit",
                "disks", "backup", "setup", "update"
            ]
        );
    }

    #[test]
    fn a_key_adds_a_program_behind_those_of_the_system() {
        let (known, unusable) = list(vec![
            (key_of("clock"), Value::from("/Apps/Clock/clock.app")),
            (
                "system/programs/Peek".to_string(),
                Value::from("/samples/peek.app"),
            ),
        ]).unwrap();
        assert_eq!(
            ids(&known),
            [
                "notepad",
                "explorer",
                "prompt",
                "calc",
                "player",
                "camera",
                "settings",
                "taskmgr",
                "regedit",
                "disks",
                "backup",
                "setup",
                "update",
                "installer",
                "desktop",
                "message",
                "archive",
                "pictures",
                "pdf",
                "recovery",
                "welcome",
                "clock",
                "peek"
            ]
        );
        assert_eq!(known[SYSTEM.len()].file, "/Apps/Clock/clock.app");
        assert_eq!(known[SYSTEM.len() + 1].file, "/samples/peek.app");
        assert!(unusable.is_empty());
        assert_eq!(key_of("clock"), "system/programs/clock");
    }

    #[test]
    fn no_key_puts_another_file_in_the_place_of_a_program_of_the_system() {
        let (known, unusable) = list(vec![
            (key_of("notepad"), Value::from("/Home/other-notepad.app")),
            (
                "system/programs/Notepad".to_string(),
                Value::from("/Home/third.app"),
            ),
        ]).unwrap();
        assert_eq!(
            ids(&known),
            [
                "notepad",
                "explorer",
                "prompt",
                "calc",
                "player",
                "camera",
                "settings",
                "taskmgr",
                "regedit",
                "disks",
                "backup",
                "setup",
                "update",
                "installer",
                "desktop",
                "message",
                "archive",
                "pictures",
                "pdf",
                "recovery",
                "welcome",
            ]
        );
        assert_eq!(known[0].file, "/System/Apps/notepad.app");
        assert_eq!(unusable.len(), 2);
    }

    #[test]
    fn what_names_no_program_is_passed_over_and_named() {
        let (known, unusable) = list(vec![
            (key_of("clock"), Value::YesNo(true)),
            (key_of("peek"), Value::from("samples/peek.app")),
            (key_of("empty"), Value::from("/")),
            (
                "system/programs/Two Words".to_string(),
                Value::from("/a.app"),
            ),
            ("system/programs/deep/er".to_string(), Value::from("/a.app")),
            ("system/programs/9lives".to_string(), Value::from("/a.app")),
            (key_of("fine"), Value::from("/a.app")),
            ("system/programs/FINE".to_string(), Value::from("/b.app")),
        ]).unwrap();
        assert_eq!(
            ids(&known),
            [
                "notepad",
                "explorer",
                "prompt",
                "calc",
                "player",
                "camera",
                "settings",
                "taskmgr",
                "regedit",
                "disks",
                "backup",
                "setup",
                "update",
                "installer",
                "desktop",
                "message",
                "archive",
                "pictures",
                "pdf",
                "recovery",
                "welcome",
                "fine"
            ]
        );
        assert_eq!(known[SYSTEM.len()].file, "/a.app");
        let told: Vec<String> = unusable
            .iter()
            .map(|unusable| unusable.key.clone())
            .collect();
        assert_eq!(
            told,
            [
                "system/programs/clock",
                "system/programs/peek",
                "system/programs/empty",
                "system/programs/Two Words",
                "system/programs/deep/er",
                "system/programs/9lives",
                "system/programs/FINE",
            ]
        );
        assert_eq!(
            unusable[0].to_string(),
            "system/programs/clock = yes does not name a program (the key ends with the id of the program, which is none of the system's own; the value is the path of its file)"
        );
    }

    #[test]
    fn what_an_id_is() {
        for id in [
            "a",
            "notepad",
            "task-manager",
            "x2",
            "a23456789012345678901234567890bc",
        ] {
            assert!(is_id(id), "{id}");
        }
        for id in [
            "",
            "Notepad",
            "2x",
            "-x",
            "two words",
            "a.b",
            "a_b",
            "a234567890123456789012345678901bc",
        ] {
            assert!(!is_id(id), "{id}");
        }
    }
}
