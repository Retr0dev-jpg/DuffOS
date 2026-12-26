//! What lies in the memory of the machine, looked at from the host.
//!
//! ```text
//! expect-memory "<text>"        fail unless <text> lies somewhere in the memory
//! reject-memory "<text>"        fail if it does: for a password, which nobody is to find
//!                               once it was looked at
//! reject-disk-key               fail if the key of an encrypted volume, or half of it, lies
//!                               there as it is: of any volume that was made here with a
//!                               password or opened with `host-unlock`. The cipher needs
//!                               it for as long as the volume is open, and has it in
//!                               another form
//! ```
//!
//! All of the memory is looked through, whatever it is used for and whether it is
//! used at all, for the bytes of the text and for its characters one by one: in a list,
//! or in one key after the other, as a queue has them that nobody has wiped. {n} is no
//! number here; `{n:<name>}` and `{key:<name>}` are what a text had there that was waited for.

use std::fs;
use std::path::Path;

use crate::Result;
use crate::disks::encrypted;

use super::expect::with_numbers;
use super::{Area, Runner, Words};

pub(super) const AREA: Area = Area {
    options: &[],
    steps: &[("expect-memory", expect_memory), ("reject-memory", reject_memory), ("reject-disk-key", reject_disk_key)],
    check_options: |_| Ok(()),
    check_step: |_, words| if words.name == "reject-disk-key" { Ok(()) } else { wanted(words.text(0)?).map(drop) },
};

/// So much of what lies around a text is shown with it.
const AROUND: usize = 32;
/// The shortest text to look for: a shorter one is somewhere by chance.
const SHORTEST: usize = 8;

/// Where a character in four bytes is, the next one is at the most so many bytes behind it.
/// A key with everything that is known about it takes 16, and between two that are typed
/// others go up and down.
const NEAR: usize = 64;

/// A text that is looked for.
fn wanted(text: &str) -> Result<&str> {
    if text.len() < SHORTEST {
        return Err(format!("{text:?} is too short: it could be there by chance").into());
    }
    Ok(text)
}

/// Where in `memory` the text lies as the bytes it is written with.
fn as_bytes(memory: &[u8], text: &[u8]) -> Vec<usize> {
    let mut places = Vec::new();
    let mut from = 0;
    while let Some(at) = memory[from..].iter().position(|byte| *byte == text[0]) {
        let at = from + at;
        if memory[at..].starts_with(text) {
            places.push(at);
        }
        from = at + 1;
    }
    places
}

/// Where in `memory` the characters of the text lie as numbers of four bytes, in their order
/// and none far from the one before ([`NEAR`]). Such a number begins at a multiple of four.
fn one_by_one(memory: &[u8], text: &str) -> Vec<usize> {
    let numbers: Vec<[u8; 4]> = text.chars().map(|ch| u32::from(ch).to_le_bytes()).collect();
    let is = |at: usize, number: [u8; 4]| memory.get(at..at + 4) == Some(&number[..]);
    let (words, _) = memory.as_chunks::<4>();
    let begins = words.iter().enumerate().filter(|(_, word)| **word == numbers[0]).map(|(index, _)| 4 * index);
    let goes_on = |begin: &usize| {
        // Every place at which the text can have come so far.
        let mut ends = vec![*begin];
        for &number in &numbers[1..] {
            ends = ends.iter().flat_map(|end| (end + 4..=end + NEAR).step_by(4)).filter(|&at| is(at, number)).collect();
            ends.sort_unstable();
            ends.dedup();
        }
        !ends.is_empty()
    };
    begins.filter(goes_on).collect()
}

/// Where in `memory` the text lies, however it does.
fn places(memory: &[u8], text: &str) -> Vec<usize> {
    [as_bytes(memory, text.as_bytes()), one_by_one(memory, text)].concat()
}

/// What lies around a place, with a dot for whatever is no character.
fn around(memory: &[u8], at: usize) -> String {
    let part = &memory[at.saturating_sub(AROUND)..(at + 2 * AROUND).min(memory.len())];
    part.iter().map(|byte| if byte.is_ascii_graphic() || *byte == b' ' { char::from(*byte) } else { '.' }).collect()
}

/// The places of the text that the step names, each with what lies around it.
fn look(runner: &mut Runner, words: &Words) -> Result<Vec<String>> {
    let text = with_numbers(words.text(0)?, &runner.numbers)?;
    wanted(&text)?;
    let memory = all_of_it(runner)?;
    Ok(places(&memory, &text).into_iter().map(|at| format!("at {at:#x}: {}", around(&memory, at))).collect())
}

/// The whole memory as it is now.
fn all_of_it(runner: &mut Runner) -> Result<Vec<u8>> {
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
    memory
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

/// No word of the message says what is in a key: it is in the output of a run.
fn reject_disk_key(runner: &mut Runner, _: &Words) -> Result<()> {
    let keys = encrypted::known_keys();
    if keys.is_empty() {
        return Err("nobody knows the key of an encrypted volume here".into());
    }
    let memory = all_of_it(runner)?;
    // One half is for the data, the other one for where they are.
    let halves = keys.iter().flat_map(|key| key.chunks(key.len() / 2));
    let found: Vec<String> = halves.flat_map(|half| as_bytes(&memory, half)).map(|at| format!("{at:#x}")).collect();
    if found.is_empty() {
        return Ok(());
    }
    Err(format!("the key of an encrypted volume, or half of it, lies in the memory, at {}", found.join(", ")).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_found_as_bytes_and_as_characters() {
        let mut memory = b"....PPassword\0Pa".to_vec();
        memory.extend("Password".chars().flat_map(|ch| u32::from(ch).to_le_bytes()));
        assert_eq!(places(&memory, "Password"), [5, 16]);
        assert!(around(&memory, 5).starts_with("....PPassword.PaP...a..."), "{}", around(&memory, 5));
        assert!(places(b"Passwor", "Password").is_empty());
    }

    /// The keys of a queue, 16 bytes each: the letter that was typed, or 0 for another key.
    fn keys(letters: &str) -> Vec<u8> {
        let key = |ch: char| {
            let mut key = [0; 16];
            key[8..12].copy_from_slice(&u32::from(if ch == ' ' { '\0' } else { ch }).to_le_bytes());
            key
        };
        letters.chars().flat_map(key).collect()
    }

    #[test]
    fn a_text_is_found_in_the_keys_that_typed_it() {
        // Each key goes up again, and Shift goes down and up.
        assert_eq!(places(&keys("x  P  a s s w o r d x"), "Password"), [3 * 16 + 8]);
        // One that was typed twice does not lead astray.
        assert_eq!(places(&keys("P  a a s s w o r d"), "Password").len(), 1);
        // Something of it is gone, or the order is another one, or it lies too far apart.
        assert!(places(&keys("P  a s s w   r d"), "Password").is_empty());
        assert!(places(&keys("P  a s s o w r d"), "Password").is_empty());
        assert!(places(&keys("P  a s s     w o r d"), "Password").is_empty());
    }

    #[test]
    fn a_text_that_is_there_by_chance_is_not_looked_for() {
        assert!(wanted("secret").is_err());
    }
}
