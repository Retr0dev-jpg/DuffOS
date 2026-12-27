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
/// Why nothing can be made, renamed or removed right in the folder of the other volumes.
pub const FOLDER_OF_VOLUMES: &str = t!("this folder is for the other volumes");
/// Why a volume that the computer starts from, or that another system has made for itself,
/// is not opened.
pub const NOT_FOR_FILES: &str = t!("this part of the disk is not for files");
/// Why a volume is not opened that is none, or one of another system.
pub const FORMAT_NOT_READ: &str = t!("DuffOS cannot read its format");
/// Why nothing is opened on a disk that another system has divided anew: its newer table is in
/// order and still says what was there before.
pub const TWO_TABLES: &str = t!("it has two partition tables that do not say the same");
/// Why nothing can be changed on a volume that is in order.
pub const WRITE_PROTECTED: &str = t!("its disk is write-protected");
/// Why the volume of the system is not closed or checked while it runs.
pub const RUNS_FROM_IT: &str = t!("the system runs from it");
/// Why a program that was not brought along with the system may not repair a volume.
pub const ONLY_BY_THE_SYSTEM: &str = t!("only programs of the system may do this");
/// A disk that lacks something the system asks of it.
pub const NOT_BY_ITS_DISK: &str = t!("its disk does not do this");
/// Why somebody is not let at something of his own: he has closed it himself.
pub const PROTECTED: &str = t!("it is protected, or its folder is: the rights can be changed in Properties");
/// Why the call for the rights of a file has no answer on FAT32.
pub const NO_PLACE_FOR_RIGHTS: &str = t!("FAT32 has no place for the rights of a file");
/// Why it has none on a stick or a second disk.
pub const RIGHTS_OF_ANOTHER_SYSTEM: &str = t!("the rights of files count only on the disk DuffOS runs from");
/// Why the rights of the system's own files stay as they are.
pub const RIGHTS_OF_THE_SYSTEM: &str = t!("the system looks after the rights of its own files");
/// Why an encrypted volume cannot be opened: what holds its key is gone,
pub const KEY_AREA_DAMAGED: &str = t!("both copies of the key area of the disk");
/// or a later version has made it.
pub const KEY_AREA_UNKNOWN: &str = t!("encrypted by a newer version of DuffOS");

/// Those that have a name here.
#[cfg(test)]
const NAMED: [&str; 17] = [
    ONLY_THE_SYSTEM,
    NO_PROGRAM,
    HOLDS_SUCH_A_FILE,
    FOLDER_OF_VOLUMES,
    NOT_FOR_FILES,
    FORMAT_NOT_READ,
    TWO_TABLES,
    WRITE_PROTECTED,
    RUNS_FROM_IT,
    ONLY_BY_THE_SYSTEM,
    NOT_BY_ITS_DISK,
    PROTECTED,
    NO_PLACE_FOR_RIGHTS,
    RIGHTS_OF_ANOTHER_SYSTEM,
    RIGHTS_OF_THE_SYSTEM,
    KEY_AREA_DAMAGED,
    KEY_AREA_UNKNOWN,
];

/// All the reasons.
pub const REASONS: &[&str] = &[
    ONLY_THE_SYSTEM,
    NO_PROGRAM,
    HOLDS_SUCH_A_FILE,
    FOLDER_OF_VOLUMES,
    NOT_FOR_FILES,
    FORMAT_NOT_READ,
    TWO_TABLES,
    WRITE_PROTECTED,
    RUNS_FROM_IT,
    ONLY_BY_THE_SYSTEM,
    NOT_BY_ITS_DISK,
    PROTECTED,
    NO_PLACE_FOR_RIGHTS,
    RIGHTS_OF_ANOTHER_SYSTEM,
    RIGHTS_OF_THE_SYSTEM,
    KEY_AREA_DAMAGED,
    KEY_AREA_UNKNOWN,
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
    t!("a folder is inside itself"),
    t!("a file has more clusters than its size needs"),
    t!("a folder does not end where its chain does"),
    t!("a folder does not say where it is"),
    t!("a name that cannot be one"),
    t!("a part of a folder is gone"),
    t!("a repair of it was not finished"),
    t!("an entry does not say what it leads to"),
    t!("an entry that cannot be one"),
    t!("too much of it is damaged"),
    // A DuffFS volume that cannot be used, or only be read.
    t!("no DuffFS volume"),
    t!("too small for a DuffFS volume"),
    t!("the volume is larger than its partition"),
    t!("the parts of the volume are not where they should be"),
    t!("made by a newer version of DuffOS"),
    t!("made by a newer version of DuffOS, it can only be read"),
    t!("the volume needs a check"),
    t!("a part of the volume cannot be read"),
    t!("a part of the journal cannot be read"),
    // What is damaged on it.
    t!("superblock"),
    t!("journal header"),
    t!("block map"),
    t!("a block that is in use is marked as free"),
    t!("a block that is not on the volume"),
    t!("node map"),
    t!("a node that is in use is marked as free"),
    t!("a node that is not on the volume"),
    t!("node"),
    t!("node of an unknown kind"),
    t!("name of a file"),
    t!("list of extents"),
    t!("number of extents"),
    t!("a file does not have as many blocks as its size says"),
    t!("folder"),
    t!("size of a folder"),
    t!("a folder leads to what is not in it"),
    t!("a folder leads to nothing"),
    t!("a folder leads to something twice"),
    t!("a folder has a block twice"),
    // What only a check of all of it finds.
    t!("a block that belongs to two files"),
    t!("a folder that is gone"),
    t!("a name that is there twice"),
    t!("something is in no folder"),
    t!("something is not in its folder"),
];

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::*;

    /// What stands in front of a reason in the sources: an error, or what the check of
    /// a DuffFS volume finds. The volume gives that as the reason for refusing changes.
    const IN_FRONT: [&str; 5] =
        ["FsError::Corrupt(", "FsError::Unsupported(", "FsError::NotAllowed(", "survey.note(", "damage.get_or_insert("];

    /// Adds the reasons that the sources in `folder` write into an error, and to
    /// `sources` all they say.
    fn collect(folder: &Path, reasons: &mut Vec<String>, sources: &mut String) {
        for entry in fs::read_dir(folder).expect("the folder of the sources") {
            let path = entry.expect("an entry of it").path();
            if path.is_dir() {
                collect(&path, reasons, sources);
            } else if path.extension().is_some_and(|ending| ending == "rs")
                && !path.ends_with("tests.rs")
                && !path.ends_with("words.rs")
            {
                let source = fs::read_to_string(&path).expect("a source");
                for in_front in IN_FRONT {
                    for after in source.split(in_front).skip(1) {
                        let reason = after.trim_start().strip_prefix('"').and_then(|text| text.split_once('"'));
                        // Whoever refuses something and gives no reason has nothing to translate.
                        if let Some((reason, _)) = reason.filter(|(reason, _)| !reason.is_empty()) {
                            reasons.push(reason.to_string());
                        }
                    }
                }
                sources.push_str(&source);
            }
        }
    }

    #[test]
    fn every_reason_is_marked() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let (mut written, mut sources) = (Vec::new(), String::new());
        for folder in ["crates/fs/src", "kernel/src", "sdk/src"] {
            collect(&root.join(folder), &mut written, &mut sources);
        }
        assert!(written.len() > 20, "{written:?}");
        let missing: Vec<_> = written.iter().filter(|reason| !REASONS.contains(&reason.as_str())).collect();
        assert!(missing.is_empty(), "to be marked in words.rs, and translated in common.txt: {missing:?}");
        for reason in REASONS {
            // Some are chosen from several before they are put into an error.
            let is_used = sources.contains(&format!("{reason:?}"))
                || NAMED.contains(reason);
            assert!(is_used, "nothing says {reason:?} any more");
        }
    }
}
