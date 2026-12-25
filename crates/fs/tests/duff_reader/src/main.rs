//! Reads a DuffFS volume on a computer whose own system knows nothing of the kind, and
//! puts what is on it into a folder, for `diff` and every other program there:
//!
//! ```text
//! duff-read <file> <first sector> <sectors> [<folder>]
//! ```
//!
//! The sectors have 512 bytes and say where in the file the volume is, as `sfdisk -d` has
//! them of a partition. The folder is made; without one the volume is only checked, and
//! what is on it is listed. A volume with anything wrong is not unpacked, and neither is
//! one that was not closed: what the last change was to be is in its journal then.
//!
//! `scripts/check-images.sh` looks at the images with it.

use std::fs::{self, File};
use std::path::Path;
use std::process::ExitCode;

use duffos_duff_reader::{Kind, Part, read};

const SECTOR: u64 = 512;

fn main() -> ExitCode {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let done = match words[..] {
        [file, first, sectors] => look(file, first, sectors, None),
        [file, first, sectors, folder] => look(file, first, sectors, Some(Path::new(folder))),
        _ => Err("usage: duff-read <file> <first sector> <sectors> [<folder>]".into()),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("duff-read: {why}");
            ExitCode::FAILURE
        }
    }
}

fn look(file: &str, first: &str, sectors: &str, folder: Option<&Path>) -> Result<(), String> {
    let bytes = |sectors: &str| {
        let sectors: u64 = sectors.parse().map_err(|_| format!("{sectors:?} is no number of sectors"))?;
        sectors.checked_mul(SECTOR).ok_or_else(|| format!("{sectors} sectors are more than there can be"))
    };
    let opened = File::open(file).map_err(|error| format!("{file}: {error}"))?;
    let mut part = Part::new(opened, bytes(first)?, bytes(sectors)?);
    let volume = read(&mut part)?;
    print!("{}{}", volume.faults, volume.remarks);
    if !volume.faults.is_empty() {
        return Err("the volume is not as it should be".into());
    }
    if !volume.journal.records.is_empty() {
        return Err("the volume was not closed: there is something in its journal".into());
    }
    let tree = volume.tree();
    let Some(folder) = folder else {
        tree.iter().for_each(|item| println!("{item}"));
        return Ok(());
    };
    fs::create_dir(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    // Each folder comes before what is in it.
    for item in tree {
        let to = folder.join(item.path.trim_start_matches('/'));
        let failed = |error: std::io::Error| format!("{}: {error}", to.display());
        match item.node.kind {
            Kind::Folder => fs::create_dir(&to).map_err(failed)?,
            _ => volume.copy(&mut part, item.node, &mut File::create_new(&to).map_err(failed)?)?,
        }
    }
    Ok(())
}
