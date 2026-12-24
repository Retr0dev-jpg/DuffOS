//! What lies in the memory of the machine, looked at from the host.
//!
//! ```text
//! expect-memory "<text>"        fail unless <text> lies somewhere in the memory
//! reject-memory "<text>"        fail if it does: for a password, which nobody is to find
//!                               once it was looked at
//! ```
//!
//! All of the memory is looked through, whatever it is used for and whether it is
//! used at all, for the bytes of the text and for its characters one by one, as a
//! program has them that keeps them in a list. {n} is no number here.
//!
//! What was typed at the keyboard comes one key at a time. So a text that nobody has put
//! together is not there.

use std::fs;
use std::path::Path;

use crate::Result;

use super::{Area, Runner, Words};

pub(super) const AREA: Area = Area {
    options: &[],
    steps: &[("expect-memory", expect_memory), ("reject-memory", reject_memory)],
    check_options: |_| Ok(()),
    check_step: |_, words| forms(words.text(0)?).map(drop),
};

/// So much of what lies around a text is shown with it.
const AROUND: usize = 32;
/// The shortest text to look for: a shorter one is somewhere by chance.
const SHORTEST: usize = 8;

/// The ways in which a text can lie in the memory.
fn forms(text: &str) -> Result<[Vec<u8>; 2]> {
    if text.len() < SHORTEST {
        return Err(format!("{text:?} is too short: it could be there by chance").into());
    }
    Ok([text.as_bytes().to_vec(), text.chars().flat_map(|ch| u32::from(ch).to_le_bytes()).collect()])
}

/// Where in `memory` the text lies.
fn places(memory: &[u8], forms: &[Vec<u8>; 2]) -> Vec<usize> {
    let mut places = Vec::new();
    for form in forms {
        let mut from = 0;
        while let Some(at) = memory[from..].iter().position(|byte| *byte == form[0]) {
            let at = from + at;
            if memory[at..].starts_with(form) {
                places.push(at);
            }
            from = at + 1;
        }
    }
    places
}

/// What lies around a place, with a dot for whatever is no character.
fn around(memory: &[u8], at: usize) -> String {
    let part = &memory[at.saturating_sub(AROUND)..(at + 2 * AROUND).min(memory.len())];
    part.iter().map(|byte| if byte.is_ascii_graphic() || *byte == b' ' { char::from(*byte) } else { '.' }).collect()
}

/// The places of the text that the step names, each with what lies around it.
fn look(runner: &mut Runner, words: &Words) -> Result<Vec<String>> {
    let forms = forms(words.text(0)?)?;
    let answer = runner.qmp.hmp("info memory_size_summary")?;
    let size = answer.split("base memory: ").nth(1).map(|rest| rest.chars().take_while(char::is_ascii_digit).collect::<String>());
    let size: u64 = size.and_then(|digits| digits.parse().ok()).ok_or("QEMU does not say how much memory there is")?;
    // The memory lies in one piece up to here, and further up behind a gap.
    if size > 2 << 30 {
        return Err("this step knows its way in two gigabytes of memory at the most".into());
    }
    let file = runner.log.beside("memory.bin");
    let memory = read_memory(runner, &file, size);
    // It is as large as all of the memory, and nobody needs it any more.
    let _ = fs::remove_file(&file);
    let memory = memory?;
    Ok(places(&memory, &forms).into_iter().map(|at| format!("at {at:#x}: {}", around(&memory, at))).collect())
}

fn read_memory(runner: &mut Runner, file: &Path, size: u64) -> Result<Vec<u8>> {
    // QEMU takes a size of 31 bits at the most.
    let half = size / 2;
    let mut memory = Vec::new();
    for from in [0, half] {
        runner.monitor_quietly(&format!("pmemsave {from:#x} {half} \"{}\"", file.display()))?;
        memory.extend(fs::read(file)?);
    }
    Ok(memory)
}

fn expect_memory(runner: &mut Runner, words: &Words) -> Result<()> {
    let found = look(runner, words)?;
    runner.say(&format!("found {} times", found.len()));
    if found.is_empty() { Err(format!("the memory has no {:?} in it", words.text(0)?).into()) } else { Ok(()) }
}

fn reject_memory(runner: &mut Runner, words: &Words) -> Result<()> {
    let found = look(runner, words)?;
    if found.is_empty() {
        return Ok(());
    }
    Err(format!("the memory has {:?} in it {} times: {}", words.text(0)?, found.len(), found.join("; ")).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_found_as_bytes_and_as_characters() {
        let forms = forms("Password").unwrap();
        let mut memory = b"....PPassword\0Pass".to_vec();
        memory.extend("Password".chars().flat_map(|ch| u32::from(ch).to_le_bytes()));
        assert_eq!(places(&memory, &forms), [5, 18]);
        assert!(around(&memory, 5).starts_with("....PPassword.PassP...a..."), "{}", around(&memory, 5));
        assert!(places(b"Passwor", &forms).is_empty());
    }

    #[test]
    fn a_text_that_is_there_by_chance_is_not_looked_for() {
        assert!(forms("secret").is_err());
    }
}
