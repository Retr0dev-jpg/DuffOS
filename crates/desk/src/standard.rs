//! The icons of a new desktop.
//!
//! What is on the desktop is what is in the folder [`FOLDER`]. A new
//! volume has seven shortcuts there ([`SEVEN`]), and a volume that has no
//! such folder gets it with the same seven. They are files like any
//! others: the user may rename them, move them and delete them, and
//! Settings puts back the ones that are gone ([`put_back`]).

use alloc::string::String;
use alloc::vec::Vec;

use duffos_explorer::Files;
use duffos_fs::FsError;
use duffos_lang::t;
use duffos_registry::programs;

use crate::shortcut::{self, Shortcut};

/// The folder whose files and folders are the icons of the desktop.
pub const FOLDER: &str = "/Home/Desktop";
/// What the folder is called.
pub const FOLDER_NAME: &str = "Desktop";
/// The folder that holds what was deleted: the Recycle Bin.
pub const BIN: &str = "/System/Recycle";

/// What one of the standard icons stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
    /// A program of the system, by its id.
    Program(&'static str),
    /// A folder, by its path, with the picture that stands for it.
    Folder(&'static str, &'static str),
}

/// One of the icons of a new desktop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Standard {
    /// What the icon is called: its file has this name in every language, and
    /// [`shortcut::shown_label`] is what the user reads.
    pub label: &'static str,
    pub stands: Stands,
}

/// The icons of a new desktop, in the order in which they take their
/// cells: the six of DuffOS 0.4 and the bin.
pub const SEVEN: [Standard; 7] = [
    Standard {
        label: t!("Computer"),
        stands: Stands::Folder("/", "monitor"),
    },
    Standard {
        label: t!("Home"),
        stands: Stands::Folder("/Home", "home-folder"),
    },
    Standard {
        label: t!("Documents"),
        stands: Stands::Folder("/Home/Documents", "documents-folder"),
    },
    Standard {
        label: t!("Notepad"),
        stands: Stands::Program(programs::NOTEPAD),
    },
    Standard {
        label: t!("Command Prompt"),
        stands: Stands::Program(programs::PROMPT),
    },
    Standard {
        label: t!("Settings"),
        stands: Stands::Program(programs::SETTINGS),
    },
    Standard {
        label: t!("Recycle Bin"),
        stands: Stands::Folder(BIN, "bin"),
    },
];

/// One icon more, which only the desktop of a live medium has: the program that
/// puts the system on a disk, which is what most people started it for. An
/// installed system lists it in the Menu.
pub const INSTALL: Standard = Standard {
    label: t!("Install DuffOS"),
    stands: Stands::Program(programs::SETUP),
};

impl Standard {
    /// The name of the file of the shortcut.
    pub fn file_name(&self) -> String {
        shortcut::file_name(self.label)
    }

    /// The shortcut itself.
    pub fn shortcut(&self) -> Shortcut {
        match self.stands {
            Stands::Program(id) => Shortcut::to_program(id),
            Stands::Folder(path, icon) => Shortcut::to_target(path).with_icon(icon),
        }
    }
}

/// The place of a file among the standard icons, if it is called like one
/// of them. Capital and small letters are the same, as they are for the
/// volume.
pub fn rank(file_name: &str) -> Option<usize> {
    SEVEN.iter().position(|standard| standard.file_name().eq_ignore_ascii_case(file_name))
}

/// What the system calls the folder at `path`, if one of the standard icons
/// stands for it.
pub fn name_of_folder(path: &str) -> Option<&'static str> {
    let stands = |standard: &&Standard| matches!(standard.stands, Stands::Folder(folder, _) if folder.eq_ignore_ascii_case(path));
    SEVEN.iter().find(stands).map(|standard| standard.label)
}

/// Puts the names of the things on the desktop in the order in which
/// those without a place take their cells: the standard icons first, as
/// [`SEVEN`] has them, then everything else by name, capital and small
/// letters being the same.
pub fn put_in_order(names: &mut [String]) {
    names.sort_by(|first, second| {
        let key = |name: &String| (rank(name).unwrap_or(SEVEN.len()), name.to_lowercase());
        key(first).cmp(&key(second)).then_with(|| first.cmp(second))
    });
}

/// The standard icons the desktop lacks: those to whose program or folder
/// no shortcut in [`FOLDER`] leads, whatever that shortcut is called. A
/// desktop whose folder is gone lacks all of them.
pub fn missing(files: &mut dyn Files) -> Result<Vec<Standard>, FsError> {
    let there = match shortcut::those_in(files, FOLDER) {
        Ok(there) => there,
        Err(FsError::NotFound) => Vec::new(),
        Err(error) => return Err(error),
    };
    let lacks = |standard: &Standard| {
        let wanted = standard.shortcut().points;
        !there.iter().any(|(_, held)| shortcut::same_thing(&held.points, &wanted))
    };
    Ok(SEVEN.into_iter().filter(lacks).collect())
}

/// Puts back the standard icons that the desktop lacks, each under its own
/// name, or under the next free one where something else has that name
/// now. The folder of the desktop is made if it is gone. Returns the names
/// of the files that were written, in the order of [`SEVEN`].
pub fn put_back(files: &mut dyn Files) -> Result<Vec<String>, FsError> {
    let lacking = missing(files)?;
    if let Err(FsError::NotFound) = files.metadata(FOLDER) {
        files.create_dir(FOLDER)?;
    }
    let mut written = Vec::with_capacity(lacking.len());
    for standard in lacking {
        written.push(shortcut::place(files, FOLDER, standard.label, &standard.shortcut())?);
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use duffos_fs::FileSystem;
    use duffos_registry::types;

    use super::*;
    use crate::shortcut::Points;
    use crate::testing;

    #[test]
    fn the_standard_icons_that_are_gone_are_put_back() {
        let mut disk = testing::volume(&["/Home", "/Home/Desktop"]);
        // A desktop with nothing on it lacks all seven, and gets them.
        assert_eq!(missing(&mut disk).unwrap(), SEVEN);
        assert_eq!(
            put_back(&mut disk).unwrap(),
            [
                "Computer.link",
                "Home.link",
                "Documents.link",
                "Notepad.link",
                "Command Prompt.link",
                "Settings.link",
                "Recycle Bin.link"
            ]
        );
        assert_eq!(testing::read(&mut disk, "/Home/Desktop/Recycle Bin.link"), SEVEN[6].shortcut().text());
        assert!(missing(&mut disk).unwrap().is_empty());
        assert!(put_back(&mut disk).unwrap().is_empty());

        // Three are deleted, one is called something else, and another
        // shortcut has the name of one that is gone.
        for gone in ["Computer.link", "Notepad.link", "Recycle Bin.link"] {
            FileSystem::remove(&mut disk, &format!("/Home/Desktop/{gone}")).unwrap();
        }
        FileSystem::rename(&mut disk, "/Home/Desktop/Home.link", "/Home/Desktop/My things.link").unwrap();
        testing::write(&mut disk, "/Home/Desktop/Notepad.link", &Shortcut::to_target("/Home/notes.txt").text());
        let labels: Vec<&str> = missing(&mut disk).unwrap().iter().map(|standard| standard.label).collect();
        assert_eq!(labels, ["Computer", "Notepad", "Recycle Bin"]);
        assert_eq!(put_back(&mut disk).unwrap(), ["Computer.link", "Notepad 2.link", "Recycle Bin.link"]);
        assert_eq!(testing::read(&mut disk, "/Home/Desktop/Notepad 2.link"), "DuffOS shortcut 1\nprogram = notepad\n");
        assert_eq!(testing::read(&mut disk, "/Home/Desktop/Notepad.link"), "DuffOS shortcut 1\ntarget = /Home/notes.txt\n");
        assert!(missing(&mut disk).unwrap().is_empty());
        assert_eq!(testing::names(&mut disk, "/Home/Desktop").len(), 8);
    }

    #[test]
    fn a_desktop_whose_folder_is_gone_gets_it_again() {
        let mut disk = testing::volume(&["/Home"]);
        assert_eq!(missing(&mut disk).unwrap().len(), 7);
        assert_eq!(put_back(&mut disk).unwrap().len(), 7);
        assert_eq!(testing::names(&mut disk, "/Home/Desktop").len(), 7);
        // Without the folder it lies in, nothing can be made.
        let mut bare = testing::volume(&[]);
        assert!(put_back(&mut bare).is_err());
    }

    #[test]
    fn the_seven_are_shortcuts_that_can_be_read() {
        let labels: Vec<&str> = SEVEN.iter().map(|standard| standard.label).collect();
        assert_eq!(labels, ["Computer", "Home", "Documents", "Notepad", "Command Prompt", "Settings", "Recycle Bin"]);
        for standard in SEVEN {
            let name = standard.file_name();
            assert_eq!(types::ending(&name), shortcut::ENDING);
            assert_eq!(shortcut::label(&name), standard.label);
            let text = standard.shortcut().text();
            assert!(shortcut::has_signature(text.as_bytes()));
            assert_eq!(Shortcut::parse(text.as_bytes()), Ok(standard.shortcut()));
            match standard.shortcut().points {
                // The programs are ones the system always has.
                Points::Program(id) => {
                    assert!(programs::of_the_system(&id).is_some(), "{id}");
                    assert_eq!(standard.shortcut().icon, None);
                }
                Points::Target(path) => {
                    assert!(path.starts_with('/'));
                    assert!(standard.shortcut().icon.is_some());
                }
            }
        }
        // Which of them stands for a folder, however its path is written.
        assert_eq!(name_of_folder("/"), Some("Computer"));
        assert_eq!(name_of_folder("/system/recycle"), Some("Recycle Bin"));
        assert_eq!(name_of_folder("/Home/Desktop"), None);
        assert_eq!(SEVEN[6].shortcut().text(), "DuffOS shortcut 1\ntarget = /System/Recycle\nicon = bin\n");
        assert_eq!(SEVEN[3].shortcut().text(), "DuffOS shortcut 1\nprogram = notepad\n");
    }

    #[test]
    fn the_standard_icons_come_first_and_the_rest_by_name() {
        let mut names: Vec<String> = [
            "notes.txt",
            "Settings.link",
            "Work",
            "computer.LINK",
            "Zebra.link",
            "Recycle Bin.link",
            "apple.txt",
            "Notepad.link",
            "Home.link",
            "Documents.link",
            "Command Prompt.link",
            "Apple.txt",
        ]
        .map(String::from)
        .to_vec();
        put_in_order(&mut names);
        assert_eq!(
            names,
            [
                "computer.LINK",
                "Home.link",
                "Documents.link",
                "Notepad.link",
                "Command Prompt.link",
                "Settings.link",
                "Recycle Bin.link",
                "Apple.txt",
                "apple.txt",
                "notes.txt",
                "Work",
                "Zebra.link",
            ]
        );
        assert_eq!(rank("Home.link"), Some(1));
        assert_eq!(rank("Home"), None);
        assert_eq!(rank("Home.txt"), None);
        assert_eq!(rank("Recycle Bin.link"), Some(6));
    }
}
