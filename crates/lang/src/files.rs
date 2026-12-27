//! Where the files of a language are on the volume.
//!
//! ```text
//! /System/Languages/it/language.txt    what the language is called, and how it
//!                                      writes dates and numbers
//! /System/Languages/it/common.txt      texts that more than one program shows
//! /System/Languages/it/system.txt      the texts of the desktop
//! /System/Languages/it/explorer.txt    the texts of the program with this id
//! ```
//!
//! The common texts are for everybody: the kernel has them and those of the
//! desktop, a program has them and its own. Two programs that are made of the same
//! parts share the file of the one of them ([`shared`]). `language.txt` is described at
//! [`Locale::parse`](crate::Locale::parse), the others at
//! [`parse`](crate::parse).
//!
//! In the repositories a language is the folder `languages/<tag>`, and a
//! text is translated in the repository whose sources it is in; the programs
//! have what the system has as well. Where both have a file of the same name,
//! the one on the volume is both, that of the programs last.
//!
//! A program that is installed from a package brings its texts itself: the tool
//! that makes the package puts the file of the program into it, and the program
//! finds it in its own folder ([`own`]). So they are there wherever the package
//! is installed, and are the texts of that very version.

use alloc::format;
use alloc::string::String;

/// The folder on the volume with a folder for each language.
pub const FOLDER: &str = "/System/Languages";
/// The ending of the files.
pub const ENDING: &str = ".txt";
/// The file that describes the language, without its ending.
pub const LANGUAGE: &str = "language";
/// The file with the texts everybody reads.
pub const COMMON: &str = "common";
/// The file with the texts of the desktop, which the kernel reads.
pub const SYSTEM: &str = "system";

/// The file with the texts that are shown before the desktop. It is built into who
/// shows them (`crates/bootui`), because nothing can read the volume then.
#[cfg(any(test, feature = "std"))]
pub const BOOT: &str = "boot";

/// Programs that have texts of another one to show, because both are made of the same
/// parts, each with the id of the other. What only two of them say need not be read by
/// everybody.
const SHARED: [(&str, &str); 3] = [("recovery", "setup"), ("disks", "setup"), ("backup", "archive")];

/// The program whose texts the one with this id reads as well, before its own.
pub fn shared(id: &str) -> Option<&'static str> {
    SHARED.iter().find(|(program, _)| *program == id).map(|(_, other)| *other)
}

/// The path of a file of the language with this tag: `name` is one of the
/// names above or the id of a program.
pub fn path(tag: &str, name: &str) -> String {
    format!("{FOLDER}/{tag}/{name}{ENDING}")
}

/// Where a program that came as a package has its texts in the language with
/// this tag: from its folder on, as in the package.
pub fn own(tag: &str) -> String {
    format!("languages/{tag}{ENDING}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_named_by_its_language_and_its_program() {
        assert_eq!(path("it", LANGUAGE), "/System/Languages/it/language.txt");
        assert_eq!(path("pt-br", "explorer"), "/System/Languages/pt-br/explorer.txt");
        assert_eq!(own("it"), "languages/it.txt");
    }
}
