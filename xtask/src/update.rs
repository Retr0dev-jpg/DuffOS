//! `cargo xtask update-file`: the file that a new version of DuffOS comes in,
//! `DuffOS-<version>.dsu`, made of what the disk image is made of.
//!
//! In it is what a version has in its folder in `/System/Versions`
//! ([`Contents::of_the_version`]), but for the list of the sums, which the head of the
//! file has anyway. What such a file is says `duffos_pack::system`.
//!
//! An update that nobody has signed is taken by no DuffOS. Whoever has the key signs it
//! at home with `cargo xtask sign`; it is signed at once if DUFFOS_SIGNING_KEY names the
//! file of a key.

use std::path::{Path, PathBuf};
use std::{env, fs};

use duffos_pack::system::{self, Description, ENDING};
use duffos_pack::{SUMS_FILE, versions};

use crate::image::Contents;
use crate::{Result, signing, volume};

/// The oldest version that can take an update to this one. It goes up when an older one
/// could not bring everything to its place that a version consists of, or when this one
/// cannot read any more what an older one has left.
const TAKEN_FROM: &str = "0.6.0";

/// What an update says about itself, beside its version.
pub struct About {
    pub from: String,
    pub date: String,
    pub about: String,
}

impl Default for About {
    /// Made today, for every version that can take it, and nothing to say about it.
    fn default() -> Self {
        let date = volume::today().map_or("1970-01-01".into(), |date| format!("{:04}-{:02}-{:02}", date.year, date.month, date.day));
        Self { from: TAKEN_FROM.into(), date, about: String::new() }
    }
}

/// The update to the version that `contents` are of, signed by nobody.
pub fn build(contents: &Contents<'_>, about: About) -> Result<Vec<u8>> {
    let version = &contents.boot_files.ok_or("without boot files there is no version")?.version;
    let folder = versions::kept(version, "");
    let files = contents.of_the_version()?;
    let files: Vec<(&str, &[u8])> = files
        .iter()
        .filter_map(|(path, bytes)| Some((path.strip_prefix(&folder)?, bytes.as_slice())))
        .filter(|(name, _)| *name != SUMS_FILE)
        .collect();
    let About { from, date, about } = about;
    let description = Description { version: version.clone(), from, date, about };
    system::build(&description, &files).map_err(|why| format!("no update can be made of DuffOS {version}: {why}").into())
}

/// Writes the update into `folder`, and signs it if there is a key for that. Returns
/// the file.
pub fn write(contents: &Contents<'_>, about: About, folder: &Path) -> Result<PathBuf> {
    let version = contents.boot_files.map_or("", |files| &files.version);
    let file = folder.join(format!("DuffOS-{version}.{ENDING}"));
    let update = build(contents, about)?;
    fs::write(&file, &update).map_err(|error| format!("cannot write {}: {error}", file.display()))?;
    if env::var_os(signing::KEY_VARIABLE).is_some_and(|key| !key.is_empty()) {
        signing::sign(std::slice::from_ref(&file), None)?;
    } else {
        println!(
            "{}: not signed (no key given, see DUFFOS_SIGNING_KEY). No DuffOS takes it before `cargo xtask sign` has signed it.",
            file.display()
        );
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use duffos_pack::from_memory;

    use super::*;
    use crate::image::{Added, BootFiles};

    #[test]
    fn an_update_has_what_the_folder_of_the_version_has() {
        let folder = env::temp_dir().join(format!("duffos-update-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let program = folder.join("program");
        fs::write(&program, "MZ plays the kernel and the\nDuffOS boot manager 0.0.1\n").unwrap();
        let rootfs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rootfs");
        let certificate = Some(b"for Secure Boot".to_vec());
        let boot_files = BootFiles { version: "0.0.1".into(), kernel: program.clone(), manager: program.clone(), certificate };
        let languages = [("/System/Languages/it/common.txt".into(), "Italian".into())];
        let contents =
            Contents { rootfs: &rootfs, programs: &[], languages: &languages, licences: "MIT\n", boot_files: Some(&boot_files), added: &Added::default() };
        let update = build(&contents, About { about: "A test.".into(), ..About::default() }).unwrap();
        let head = system::read_head(update.len() as u64, from_memory(&update)).unwrap();
        assert_eq!((head.description.version.as_str(), head.description.about.as_str()), ("0.0.1", "A test."));
        assert!(duffos_catalogue::read_date(&head.description.date).is_some(), "{}", head.description.date);
        let names: Vec<&str> = head.files.iter().map(|file| file.name.as_str()).collect();
        for name in [
            "kernel.efi",
            "bootmgr.efi",
            "duffos.cer",
            "Apps/version.txt",
            "Apps/licences.txt",
            "Libraries/version.txt",
            "Languages/it/common.txt",
            "Fonts/OFL.txt",
            "Fonts/version.txt",
        ] {
            assert!(names.contains(&name), "{name} is missing: {names:?}");
        }
        assert_eq!(head.files.len() + 1, contents.of_the_version().unwrap().len());
        // With a word that does not fit on a line nothing is made.
        assert!(build(&contents, About { about: "a\nb".into(), ..About::default() }).is_err());
        fs::remove_dir_all(&folder).unwrap();
    }
}
