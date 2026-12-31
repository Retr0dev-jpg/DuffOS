//! What others have written in the system, and their licences (`duffos_licences`): the file `licences.txt` on
//! its volume, and `cargo xtask licences`.
//!
//! The file is made with every image and every update. If a crate cannot go along, because it names no licence, one that
//! nobody has looked at, or has no text of it, none of them is made.

use std::fs;

use duffos_licences::Parts;
use duffos_licences::known::KNOWN;

use crate::{KERNEL_TARGET, Paths, Result, programs};

/// What the licences are of.
const WHOLE: &str = "DuffOS";

/// What is started before there are any programs: the kernel and the boot manager.
fn add_the_system(paths: &Paths, parts: &mut Parts) -> Result<()> {
    let workspace = duffos_licences::Workspace::read(&paths.root, &[KERNEL_TARGET])?;
    Ok(workspace.add(parts, &["duffos-kernel", "duffos-bootmgr"], KERNEL_TARGET)?)
}

/// Everything others have written in the system and its programs.
fn of_all(paths: &Paths) -> Result<Parts> {
    let mut parts = Parts::default();
    add_the_system(paths, &mut parts)?;
    programs::add_licences(paths, &mut parts)?;
    Ok(parts)
}

/// The file for the volume.
pub fn page(paths: &Paths) -> Result<String> {
    Ok(duffos_licences::of_the_system(&of_all(paths)?)?)
}

/// `cargo xtask licences`: writes the file into the folder of what is built, and says which licences there are, what
/// each of them wants, and which crates nobody is given.
pub fn run(paths: &Paths) -> Result<()> {
    let mut parts = of_all(paths)?;
    let page = duffos_licences::of_the_system(&parts)?;
    for folder in [&paths.root, &programs::folder(paths)?] {
        parts.add_tool(folder, "xtask")?;
    }

    let all = parts.all()?;
    println!("{} parts of {WHOLE} are of others:", all.len());
    for part in &all {
        println!("    {} {} ({})", part.name, part.version, part.licence);
    }
    println!("\nThey are used under these licences:");
    for known in &KNOWN {
        let under = all.iter().filter(|part| part.texts.iter().any(|text| text.known == known)).count();
        if under > 0 {
            println!("    {} ({under}): {}", known.id, known.wants);
        }
    }
    println!("\n{} more are only needed where it is built, and nobody is given anything of them:", parts.helpers().count());
    for helper in parts.helpers() {
        println!("    {} {} ({})", helper.name, helper.version, helper.licence);
    }
    let unused: Vec<String> = parts.unused().map(|(name, version)| format!("{name} {version}")).collect();
    println!("\n{} are only named in the lock files, for tests and for other computers:\n    {}", unused.len(), unused.join(", "));

    fs::create_dir_all(&paths.build)?;
    let file = paths.build.join("licences.txt");
    fs::write(&file, &page).map_err(|error| format!("cannot write {}: {error}", file.display()))?;
    println!("\n{}: {} KiB, as it goes on the volume", file.display(), page.len().div_ceil(1024));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The programs have the same test in their own repository.
    #[test]
    fn everything_in_the_kernel_and_the_boot_manager_can_be_given_to_others() {
        let mut parts = Parts::default();
        add_the_system(&crate::paths(), &mut parts).unwrap();
        let page = parts.page(WHOLE).unwrap();
        for part in ["noto-sans-mono-bitmap", "rust", "smoltcp", "uefi"] {
            assert!(page.contains(&format!("\n{part} ")), "{part}");
        }
        // What writes code while the others are compiled stays where it is.
        assert!(parts.helpers().any(|helper| helper.name == "uefi-macros"));
        assert!(!page.contains("\nuefi-macros "));
        // The font has a licence of its own.
        assert!(page.contains("The Noto Project Authors"));
    }
}
