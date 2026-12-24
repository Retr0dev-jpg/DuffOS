//! The reasons that stand in an error of the file system, for the translators.
//!
//! [`FsError`](crate::FsError) carries a reason as text. The driver writes it
//! where it finds something wrong, the kernel hands it to a program with the
//! error, and the program shows it. So a reason is translated where it is
//! shown, by the text itself, and all of them are marked in one place, here.
//! A test looks for the ones that are missing.

use duffos_lang::t;

/// Why a program may not change something in a folder of the system.
pub const ONLY_THE_SYSTEM: &str = t!("only programs of the system may change this folder");
/// Why no program is given a file, not even one of the system.
pub const NO_PROGRAM: &str = t!("no program may read this file");
/// Why the folder of that file stays where it is.
pub const HOLDS_SUCH_A_FILE: &str = t!("it holds a file that no program may read");
/// A disk that lacks something the system asks of it.
pub const NOT_BY_ITS_DISK: &str = t!("its disk does not do this");

/// All the reasons.
pub const REASONS: &[&str] = &[
    ONLY_THE_SYSTEM,
    NO_PROGRAM,
    HOLDS_SUCH_A_FILE,
    NOT_BY_ITS_DISK,
    t!("the system refused the call"),
    t!("its file system does not do this"),
    // The boot sector.
    t!("no boot sector signature"),
    t!("not a FAT32 volume"),
    t!("unknown FAT32 version"),
    t!("invalid sector size"),
    t!("invalid cluster size"),
    t!("invalid cluster count"),
    t!("invalid FAT layout"),
    t!("FAT is too small for the volume"),
    t!("active FAT does not exist"),
    t!("no room for data"),
    t!("root folder is outside of the volume"),
    t!("volume is larger than its partition"),
    // The files and folders.
    t!("a failure of the disk left the file with two names"),
    t!("a file ends before its length"),
    t!("cluster chain loops"),
    t!("cluster chain runs into free space"),
    t!("cluster number out of range"),
    t!("invalid cluster chain"),
    t!("two chains share a cluster"),
    t!("file has a size but no clusters"),
    t!("file is shorter than its size"),
    t!("folder has no clusters"),
    t!("folder has no valid first cluster"),
    t!("folder is in two folders, neither its parent"),
    t!("folder is too large"),
    t!("folder without an entry for its parent"),
    // What is wrong with a DuffFS volume.
    t!("superblock"),
    t!("block map"),
    t!("node map"),
    t!("node"),
    t!("node of an unknown kind"),
    t!("a node that is not on the volume"),
    t!("a node that is in use is marked as free"),
    t!("a block that is not on the volume"),
    t!("a block that is in use is marked as free"),
    t!("a block that belongs to two files"),
    t!("number of extents"),
    t!("list of extents"),
    t!("a file does not have as many blocks as its size says"),
    t!("name of a file"),
    t!("a name that is there twice"),
    t!("folder"),
    t!("size of a folder"),
    t!("a folder that is gone"),
    t!("a folder leads to nothing"),
    t!("a folder leads to what is not in it"),
    t!("something is in no folder"),
    t!("something is not in its folder"),
    t!("journal header"),
    t!("a part of the journal cannot be read"),
    t!("a part of the volume cannot be read"),
    t!("the parts of the volume are not where they should be"),
    t!("the volume is larger than its partition"),
    t!("the volume needs a check"),
    t!("made by a newer version of DuffOS"),
    t!("made by a newer version of DuffOS, it can only be read"),
    t!("no DuffFS volume"),
    t!("too small for a DuffFS volume"),
];

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::*;

    /// Adds the reasons that the sources in `folder` write into an error.
    fn collect(folder: &Path, reasons: &mut Vec<String>) {
        for entry in fs::read_dir(folder).expect("the folder of the sources") {
            let path = entry.expect("an entry of it").path();
            if path.is_dir() {
                collect(&path, reasons);
            } else if path.extension().is_some_and(|ending| ending == "rs") && !path.ends_with("tests.rs") {
                let source = fs::read_to_string(&path).expect("a source");
                // The check of a DuffFS volume notes what it finds, without an error.
                let ways = ["FsError::Corrupt", "FsError::Unsupported", "FsError::NotAllowed", ".note", "damage.get_or_insert"];
                for way in ways {
                    for after in source.split(&format!("{way}(")).skip(1) {
                        if let Some((reason, _)) = after.trim_start().strip_prefix('"').and_then(|text| text.split_once('"')) {
                            reasons.push(reason.to_string());
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn every_reason_is_marked() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut written = Vec::new();
        for folder in ["crates/fs/src", "kernel/src", "sdk/src"] {
            collect(&root.join(folder), &mut written);
        }
        assert!(written.len() > 20, "{written:?}");
        let missing: Vec<_> = written.iter().filter(|reason| !REASONS.contains(&reason.as_str())).collect();
        assert!(missing.is_empty(), "to be marked in words.rs, and translated in common.txt: {missing:?}");
        for reason in REASONS {
            let is_used = written.iter().any(|written| written == reason)
                // The last one stands where one of several is chosen.
                || [ONLY_THE_SYSTEM, NO_PROGRAM, HOLDS_SUCH_A_FILE, NOT_BY_ITS_DISK, "block map"].contains(reason);
            assert!(is_used, "nothing says {reason:?} any more");
        }
    }
}
