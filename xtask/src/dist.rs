//! The files of a release.
//!
//! `cargo xtask dist` builds everything without test features and puts into
//! `build/dist`:
//!
//! * `DuffOS-<version>.iso`: the live medium,
//! * `DuffOS-<version>.dsu`: the file that an installed DuffOS is updated with, signed
//!   if DUFFOS_SIGNING_KEY names a key (see `update.rs`),
//! * `DuffOS-<version>-vmware/`: a virtual machine for VMware,
//! * `DuffOS-<version>-qemu/`: the disk image with scripts that start it in
//!   QEMU,
//! * `DuffOS-<version>.cer`: if the kernel and the boot manager are signed for Secure
//!   Boot, the certificate that a firmware needs to accept them.
//!
//! The two folders each get a `README.txt`; the texts and the scripts are the
//! files in `packaging/`. The folders are not packed into archives here:
//! that is left to the tools of whoever publishes them (see
//! `.github/workflows/release.yml`), so that this tool needs no code for an
//! archive format.
//!
//! The packages among the samples have versions of their own. If one of them was
//! published before with something else in it, nothing is made: it needs a higher number
//! first (`duffos_pack::published`).

use std::fs;
use std::path::{Path, PathBuf};

use duffos_pack::system;

use crate::{Paths, Result, programs, update, vmware};

/// The version of DuffOS: the one of the workspace, which this tool shares
/// with the kernel.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Fills the version into a text from `packaging/`: `@VERSION@` stands for
/// it, and a line of `=` under the first line is made as long as that line.
fn fill_in(template: &str, version: &str) -> String {
    let text = template.replace("@VERSION@", version);
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    if lines.len() >= 2 && !lines[1].is_empty() && lines[1].chars().all(|ch| ch == '=') {
        lines[1] = "=".repeat(lines[0].chars().count());
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// Copies a text from `packaging/` to `to`, with the version filled in.
fn copy_text(from: &Path, to: &Path) -> Result<()> {
    let template = fs::read_to_string(from).map_err(|e| format!("cannot read {}: {e}", from.display()))?;
    fs::write(to, fill_in(&template, VERSION))?;
    Ok(())
}

/// Copies a script from `packaging/` to `to` and marks it as a program.
fn copy_script(from: &Path, to: &Path) -> Result<()> {
    fs::copy(from, to).map_err(|e| format!("cannot copy {}: {e}", from.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(to, fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

/// Builds the release files into `build/dist`, which is emptied first, and
/// returns that directory.
pub fn write_dist(paths: &Paths) -> Result<PathBuf> {
    programs::check_numbers(paths, &programs::build(paths)?)?;
    let image = crate::make_image(paths, None, crate::image::MadeFor::USUAL)?;
    let iso = crate::make_iso(paths, None)?;
    let update = crate::make_update(paths, None, update::About::default())?;
    let packaging = paths.root.join("packaging");
    let dist = paths.build.join("dist");
    if dist.exists() {
        fs::remove_dir_all(&dist).map_err(|e| format!("cannot empty {}: {e}", dist.display()))?;
    }
    fs::create_dir_all(&dist)?;

    fs::copy(&iso, dist.join(format!("DuffOS-{VERSION}.iso")))?;
    fs::copy(&update, dist.join(format!("DuffOS-{VERSION}.{}", system::ENDING)))?;

    let vmware_dir = dist.join(format!("DuffOS-{VERSION}-vmware"));
    vmware::write_vm(&vmware_dir, &image, false)?;
    copy_text(&packaging.join("vmware").join("README.txt"), &vmware_dir.join("README.txt"))?;

    let qemu_dir = dist.join(format!("DuffOS-{VERSION}-qemu"));
    fs::create_dir_all(&qemu_dir)?;
    fs::copy(&image, qemu_dir.join("duffos.img"))?;
    copy_text(&packaging.join("qemu").join("README.txt"), &qemu_dir.join("README.txt"))?;
    for script in ["run.ps1", "run.sh"] {
        copy_script(&packaging.join("qemu").join(script), &qemu_dir.join(script))?;
    }
    if let Some(signer) = &paths.signer {
        fs::write(dist.join(format!("DuffOS-{VERSION}.cer")), signer.certificate())?;
    }
    Ok(dist)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_is_filled_in_and_the_title_stays_underlined() {
        let text = fill_in("DuffOS @VERSION@ for QEMU\n===\n\nVersion @VERSION@.\n", "12.34.56");
        assert_eq!(text, "DuffOS 12.34.56 for QEMU\n========================\n\nVersion 12.34.56.\n");
    }

    #[test]
    fn a_text_without_a_title_line_is_only_filled_in() {
        assert_eq!(fill_in("one @VERSION@\ntwo\n", "1.0.0"), "one 1.0.0\ntwo\n");
        assert_eq!(fill_in("only", "1.0.0"), "only\n");
        assert_eq!(fill_in("title\n\n===\n", "1.0.0"), "title\n\n===\n");
    }

    #[test]
    fn the_texts_of_the_packages_name_the_version() {
        let packaging = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("packaging");
        for readme in [packaging.join("qemu").join("README.txt"), packaging.join("vmware").join("README.txt")] {
            let text = fill_in(&fs::read_to_string(&readme).unwrap(), "1.2.3");
            let mut lines = text.lines();
            let title = lines.next().unwrap();
            assert!(title.starts_with("DuffOS 1.2.3 for "), "{title}");
            assert_eq!(lines.next().unwrap(), "=".repeat(title.len()));
            assert!(!text.contains('@'), "{} has a placeholder left", readme.display());
        }
    }

    #[test]
    fn the_packages_give_the_machine_a_network_adapter() {
        let packaging = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("packaging");
        let read = |folder: &str, file: &str| fs::read_to_string(packaging.join(folder).join(file)).unwrap();
        // Both scripts start the machine the text says they start.
        let options = "-netdev \"user,id=net0\" -device \"e1000e,netdev=net0,romfile=\"";
        for script in ["run.ps1", "run.sh"] {
            let text = read("qemu", script);
            assert!(text.contains(options), "{script} has no network adapter");
            assert!(!text.contains("-net none"), "{script} still takes the network away");
        }
        let text = read("qemu", "README.txt");
        assert!(text.contains("      -netdev user,id=net0 -device e1000e,netdev=net0,romfile=\n"));
        assert!(text.contains("\nThe network\n-----------\n"));
        // The machine for VMware is the one `vmware.rs` writes.
        let text = read("vmware", "README.txt");
        assert!(text.contains("a network adapter on VMware's NAT network"));
        assert!(!text.contains("no network"));
    }
}
