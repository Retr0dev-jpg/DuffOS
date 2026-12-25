//! What this computer's own programs say about an archive that DuffOS has made:
//!
//! ```text
//! host-archive "<path>" "<text>" ["<name>"]   have unzip, tar or gzip of this computer
//!                               look at the guest file (after exit): fail unless it
//!                               calls the whole archive good, and unless <text> is in
//!                               the file <name> that it unpacks out of it; a .gz has
//!                               one file, whose name need not be said. A program that
//!                               this computer does not have is passed over, with a line
//!                               that says so
//! ```

use std::ffi::OsStr;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::process::Command;

use crate::Result;
use crate::disks;

use super::expect::Expected;
use super::{Area, Runner, Words, disk};

pub(super) const AREA: Area = Area {
    options: &[],
    steps: &[("host-archive", host_archive)],
    check_options: |_| Ok(()),
    check_step: |_, words| {
        let archive = words.text(0)?;
        if programs_for(archive).is_none() {
            return Err(format!("no program is known that reads {archive:?}").into());
        }
        if !archive.ends_with(".gz") || archive.ends_with(".tar.gz") {
            words.text(2)?;
        }
        Ok(())
    },
};

/// The program that reads an archive with this name, what it is told to look
/// at all of it, and what to write out one file of it.
fn programs_for(archive: &str) -> Option<(&'static str, &'static [&'static str], &'static [&'static str])> {
    [
        (".zip", "unzip", &["-tqq"] as &[_], &["-p"] as &[_]),
        (".tar.gz", "tar", &["-tzf"], &["-xzOf"]),
        (".tgz", "tar", &["-tzf"], &["-xzOf"]),
        (".tar", "tar", &["-tf"], &["-xOf"]),
        (".gz", "gzip", &["-t"], &["-dc"]),
    ]
    .into_iter()
    .find_map(|(ending, program, test, write)| archive.ends_with(ending).then_some((program, test, write)))
}

/// Runs such a program. Returns what it has written, or nothing if this computer
/// does not have it.
pub(super) fn run(program: &str, told: &[&str], archive: &Path, name: Option<&str>) -> Result<Option<Vec<u8>>> {
    let words = told.iter().map(OsStr::new).chain([archive.as_os_str()]).chain(name.map(OsStr::new));
    // Names are in UTF-8, whatever language this computer speaks.
    let output = match Command::new(program).args(words).env("LC_ALL", "C.UTF-8").output() {
        Ok(output) => output,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if !output.status.success() {
        let said = [output.stdout, output.stderr].concat();
        return Err(format!("{program} does not read it:\n{}", String::from_utf8_lossy(&said)).into());
    }
    Ok(Some(output.stdout))
}

fn host_archive(runner: &mut Runner, words: &Words) -> Result<()> {
    let (path, text, name) = (words.text(0)?, words.text(1)?, words.words.get(2).map(String::as_str));
    let (image, partition) = disk::looked_at(runner)?;
    let contents = disks::read_guest_file(image, partition, path)?;
    let (program, test, write) = programs_for(path).ok_or("no program is known that reads it")?;
    // Beside the disk, which only this machine has.
    let file = image.with_file_name(path.rsplit('/').next().unwrap_or(path));
    fs::write(&file, contents)?;
    let written = run(program, test, &file, None).and_then(|_| run(program, write, &file, name));
    fs::remove_file(&file)?;
    let Some(written) = written? else {
        runner.say(&format!("  this computer has no {program}: {path} was not looked at"));
        return Ok(());
    };
    let found = Expected::new(text).find(&String::from_utf8_lossy(&written), &runner.numbers);
    let missing = || format!("{program} does not find {text:?} in {} of {path}", name.unwrap_or("the file"));
    runner.numbers.extend(found.ok_or_else(missing)?.numbers);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::parse;
    use super::*;

    #[test]
    fn an_archive_is_looked_at_with_the_program_for_it() {
        for (archive, program) in [("/a.zip", "unzip"), ("/a.tar.gz", "tar"), ("/a.tgz", "tar"), ("/a.txt.gz", "gzip")] {
            assert_eq!(programs_for(archive).map(|(program, ..)| program), Some(program), "{archive}");
        }
        for script in [r#"host-archive "/a.zip" "text" "b.txt""#, r#"host-archive "/a.txt.gz" "text""#] {
            assert!(parse(script).is_ok(), "{script}");
        }
        for script in [r#"host-archive "/a.zip" "text""#, r#"host-archive "/a.txt" "text" "b.txt""#, r#"host-archive "/a.tar.gz" "text""#] {
            assert!(parse(script).is_err(), "{script}");
        }
    }

    #[test]
    fn a_program_that_is_not_there_is_no_error() {
        let written = run("a-program-that-nobody-has", &[], Path::new("a.zip"), None);
        assert!(written.is_ok_and(|written| written.is_none()));
    }
}
