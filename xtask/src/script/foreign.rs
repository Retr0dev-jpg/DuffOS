//! What this computer's own programs say about a disk that DuffOS has divided and
//! formatted. The other steps read it with the code of the system, which could be wrong
//! about the same thing twice:
//!
//! ```text
//! host-verify <disk> ["<partition>" ...]  have sgdisk of this computer look at the
//!                               partition table of the disk (after exit), and fsck.vfat
//!                               at each of these partitions, which have FAT32: fail
//!                               unless they find nothing wrong. A program that this
//!                               computer does not have is passed over, with a line that
//!                               says so; so is a table that counts in sectors of 4096
//!                               bytes, which sgdisk does not look for in a file
//! ```

use std::fs;
use std::path::Path;

use crate::Result;
use crate::disks;

use super::{Area, Runner, Words, archives, disk};

pub(super) const AREA: Area = Area {
    options: &[],
    steps: &[("host-verify", host_verify)],
    check_options: |_| Ok(()),
    check_step: |options, words| disk::knows(options, words.text(0)?),
};

/// What sgdisk says of a table that is in order. It ends well with every other one too.
const NO_PROBLEMS: &str = "No problems found";

fn host_verify(runner: &mut Runner, words: &Words) -> Result<()> {
    let file = disk::file_of(runner, words.text(0)?)?.to_path_buf();
    if disks::table_counts_in(&file)? == 512 {
        look(runner, "sgdisk", "-v", &file, "the partition table", |said| said.contains(NO_PROBLEMS))?;
    } else {
        runner.say("  sgdisk reads files with sectors of 512 bytes only: the partition table was not looked at");
    }
    for partition in &words.words[1..] {
        // Beside the disk, which only this machine has.
        let volume = file.with_extension("volume");
        disks::copy_partition(&file, partition, &volume)?;
        let looked = look(runner, "fsck.vfat", "-n", &volume, partition, |_| true);
        fs::remove_file(&volume)?;
        looked?;
    }
    Ok(())
}

/// Has one of the programs look at a file, and fails unless it is content.
fn look(runner: &Runner, program: &str, told: &str, file: &Path, what: &str, is_content: fn(&str) -> bool) -> Result<()> {
    let Some(said) = archives::run(program, &[told], file, None)? else {
        runner.say(&format!("  this computer has no {program}: {what} was not looked at"));
        return Ok(());
    };
    let said = String::from_utf8_lossy(&said).into_owned();
    if !is_content(&said) {
        return Err(format!("{program} finds something wrong with {what}:\n{said}").into());
    }
    let line = said.lines().find(|line| line.contains(NO_PROBLEMS));
    let line = line.or_else(|| said.lines().rfind(|line| !line.trim().is_empty())).unwrap_or("nothing");
    runner.say(&format!("  {program} of {what}: {}", line.trim()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::parse;

    #[test]
    fn the_disk_that_is_looked_at_has_to_be_there() {
        assert!(parse("option target-disk 64\nhost-verify target \"STICK\"\n").is_ok());
        assert!(parse("option target-disk 64\nhost-verify target2\n").is_err());
        assert!(parse("host-verify\n").is_err());
    }
}
