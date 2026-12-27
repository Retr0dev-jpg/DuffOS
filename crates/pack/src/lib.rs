//! The package of a DuffOS program: one file, ending `.duff`, that holds
//! the files of a program and says what the program is.
//!
//! ```text
//! bytes  what
//! 8      the signature: "DUFFPKG" and a line feed
//! 4      the version of this format: 1, or 2 if the package is signed
//! 4      the length of the description in bytes
//! 4      the number of files
//! ...    the description: text, a line `key = value` for each of
//!        id, name, version, program, and about if there is something to say,
//!        and needs if other programs have to be there (see [`needs`])
//! ...    for each file: the length of its name (2 bytes), its name, its
//!        length (8 bytes), the SHA-256 sum of its bytes (32 bytes)
//! 32     the SHA-256 sum of everything in front of it: the head
//! ...    in version 2 only: who has signed that sum, see [`sign`]
//! ...    the bytes of the files, one after the other, in the same order
//! ```
//!
//! Numbers have their lowest byte first. Nothing is compressed: a package
//! is as long as its head and its files together, and one that is longer
//! or shorter is not used.
//!
//! [`read_head`] reads the head through a function that fetches bytes of
//! the file, so that a package is never in memory as a whole. It trusts
//! nothing: every length is held against the length of the file, every
//! name against what a name on the volume may be (no `..`, no path out of
//! the folder of the program), the head against its sum. What it returns
//! says where each file's bytes are; [`check_sum`] holds them against the
//! sum the head names. After both, a package is what its maker packed.
//!
//! Who that was, only a signature can say. A package that is not signed is
//! written in version 1, as it always was, and a DuffOS from before the
//! signatures refuses one that is by its version. [`read_head`] hands out the
//! signatures as they are written; whether they are right, and whose keys this
//! computer knows, is the business of `keys`.
//!
//! [`build`] makes a package in memory, for the tools on the build machine
//! and for tests; [`head`] writes just a head, with whatever it is given,
//! which is how the tests of the system make packages that are wrong.
//!
//! The file that a new version of the system comes in is made the same way, begins
//! with another word and has other lines in its description: see `system`.

#![cfg_attr(not(any(test, feature = "std")), no_std)]

extern crate alloc;

#[cfg(any(test, feature = "std"))]
pub mod host;
pub mod install;
pub mod keys;
pub mod needs;
#[cfg(any(test, feature = "std"))]
pub mod published;
mod sha256;
pub mod sign;
mod sums;
#[cfg(any(test, feature = "signatures"))]
pub mod system;
#[cfg(test)]
mod tests;
pub mod versions;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;

use duffos_lang::{Plain, Say, Speaker, Word, files, say, t};
use needs::{Need, SYSTEM};
pub use sha256::{SUM_BYTES, Sha256, Sum};
pub use sign::{Kind, Maker, Signature};
pub use sums::{SUMS_FILE, Sums};

/// What a package starts with.
pub const SIGNATURE: &[u8; 8] = b"DUFFPKG\n";
/// The version of the format of a package that is not signed.
pub const FORMAT: u32 = 1;
/// The version of the format of one that is.
pub const SIGNED_FORMAT: u32 = 2;
/// The ending of the name of a package, without the dot.
pub const ENDING: &str = "duff";
/// The ending the name of a program's file has, with the dot.
pub const PROGRAM_ENDING: &str = ".app";

/// Bytes in front of the description.
const FIXED_BYTES: usize = SIGNATURE.len() + 12;
/// The longest description, in bytes.
pub const MAX_DESCRIPTION_BYTES: usize = 4096;
/// The most files of a package.
pub const MAX_FILES: usize = 256;
/// The longest name of a file in a package, folders included, in bytes.
pub const MAX_NAME_BYTES: usize = 200;
/// The longest name of one file or folder, in bytes.
pub const MAX_PART_BYTES: usize = 100;
/// The most folders a file lies in, inside the folder of its program.
pub const MAX_FOLDERS: usize = 3;
/// The longest id of a program.
pub const MAX_ID_BYTES: usize = 32;
/// The longest name of a program, which is also the name of its folder.
pub const MAX_PROGRAM_NAME_BYTES: usize = 40;
/// The longest version.
pub const MAX_VERSION_BYTES: usize = 24;
/// The longest line about a program.
pub const MAX_ABOUT_BYTES: usize = 200;

/// What a package says about the program in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Description {
    /// The name the system knows the program by: small letters, digits and
    /// `-`, beginning with a letter.
    pub id: String,
    /// What the program is called. Its folder has the same name.
    pub name: String,
    /// The version of the program: numbers with dots between them, and
    /// what else its maker adds.
    pub version: String,
    /// The file of the package that is the program.
    pub program: String,
    /// A line about the program; may be empty.
    pub about: String,
    /// What has to be installed before the program is of any use.
    pub needs: Vec<Need>,
}

/// A file of a package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    /// Its name, with `/` after each folder it lies in.
    pub name: String,
    /// Its length in bytes.
    pub size: u64,
    /// The sum its bytes have to have.
    pub sum: Sum,
    /// Where its bytes begin in the package.
    pub offset: u64,
}

/// The head of a package: what it says about itself, checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    pub description: Description,
    pub files: Vec<File>,
    /// The bytes of all the files together.
    pub bytes: u64,
    /// The sum behind the head: what a signature is about.
    pub sum: Sum,
    /// The signatures as they are written, none of them checked. None at all
    /// for a package that is not signed.
    pub signatures: Vec<Signature>,
}

impl Head {
    /// The file that is the program.
    pub fn program(&self) -> &File {
        // `read_head` returns no head without it.
        self.files
            .iter()
            .find(|file| file.name.eq_ignore_ascii_case(&self.description.program))
            .unwrap_or(&self.files[0])
    }

    /// The file with the texts of the program in the language with this tag,
    /// if the package has one.
    pub fn texts(&self, tag: &str) -> Option<&File> {
        let wanted = files::own(tag);
        self.files.iter().find(|file| file.name.eq_ignore_ascii_case(&wanted))
    }
}

/// Why a file is not a package that can be used. The text reads on after
/// "the package cannot be installed: ".
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackError {
    /// The file could not be read.
    Unreadable,
    /// The file does not begin like a package.
    NotAPackage(&'static str),
    /// It is a package in a version of the format that is not read here.
    Format(u32),
    /// The file ends before what its head says it holds, or goes on
    /// behind it.
    Length { said: u64, is: u64 },
    /// The head is not what was written: its sum is another one.
    HeadSum,
    /// The description cannot be used; the words say why.
    Description(&'static str),
    /// A file has a name that cannot be used on the volume, or that would
    /// lead out of the folder of the program.
    Name { name: String, why: &'static str },
    /// There are more files than [`MAX_FILES`], or none.
    Files(u32),
    /// The bytes of a file are not the ones that were packed.
    FileSum { name: String },
    /// Its signatures cannot be used; the words say why.
    Signatures(&'static str),
}

impl Say for PackError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            PackError::Unreadable => say!(to, "the file cannot be read"),
            PackError::NotAPackage(why) => say!(to, "it is not a DuffOS package: {why}", why = Word(why)),
            PackError::Format(found) => say!(
                to,
                "it is a package in version {found} of the format, and this system reads version {reads}",
                found = Plain(found),
                reads = Plain(SIGNED_FORMAT)
            ),
            PackError::Length { said, is } => say!(
                to,
                "it is damaged: by what it says of itself it is {said} bytes long, and the file is {is} bytes long",
                said = Plain(said),
                is = Plain(is)
            ),
            PackError::HeadSum => say!(to, "it is damaged: its list of files does not have the sum that is written behind it"),
            PackError::Description(why) => say!(to, "what it says about its program cannot be used: {why}", why = Word(why)),
            PackError::Name { name, why } => say!(
                to,
                "it holds a file whose name cannot be used (\"{name}\": {why})",
                name = Plain(printable(name)),
                why = Word(why)
            ),
            PackError::Files(0) => say!(to, "it holds no files"),
            PackError::Files(count) => say!(
                to,
                "it holds {count} files, and a package holds {most} at most",
                count = Plain(count),
                most = Plain(MAX_FILES)
            ),
            PackError::FileSum { name } => say!(
                to,
                "it is damaged: the file {name} in it does not have the sum that the package names for it",
                name = Plain(printable(name))
            ),
            PackError::Signatures(why) => say!(to, "its signatures cannot be read: {why}", why = Word(why)),
        }
    }
}

impl fmt::Display for PackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// A name from a package as it can be shown: without what is no character
/// to print, and not longer than a line has room for.
fn printable(name: &str) -> String {
    let mut printable: String = name.chars().take(60).map(|ch| if ch.is_control() { '?' } else { ch }).collect();
    if name.chars().count() > 60 {
        printable.push_str("...");
    }
    printable
}

/// Whether a file that starts with these bytes claims to be a package.
pub fn has_signature(start: &[u8]) -> bool {
    start.starts_with(SIGNATURE)
}

// --- What may be in a package ---------------------------------------------------

/// Whether a text can be the id of a program: small letters, digits and
/// `-`, beginning with a letter, [`MAX_ID_BYTES`] bytes at most. The same
/// rule as for the id in a program's note.
pub fn is_id(id: &str) -> bool {
    id.len() <= MAX_ID_BYTES
        && id.starts_with(|first: char| first.is_ascii_lowercase())
        && id.chars().all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
}

/// What is wrong with the name of one file or folder, if something is.
/// The rules are those of the volume, a little narrower: what passes here
/// can be written there.
fn check_part(part: &str) -> Result<(), &'static str> {
    if part.is_empty() {
        return Err(t!("a name is empty"));
    }
    if part == "." || part == ".." {
        return Err(t!("it leads out of the folder of the program"));
    }
    if part.len() > MAX_PART_BYTES {
        return Err(t!("a name is too long"));
    }
    if part.chars().any(|ch| ch.is_control() || matches!(ch, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')) {
        return Err(t!("it has a character that a name cannot have"));
    }
    if part.starts_with(' ') || part.ends_with(' ') || part.ends_with('.') {
        return Err(t!("a name begins or ends with a blank, or ends with a dot"));
    }
    Ok(())
}

/// What is wrong with the name of a file of a package, if something is.
pub fn check_name(name: &str) -> Result<(), &'static str> {
    if name.is_empty() {
        return Err(t!("it is empty"));
    }
    if name.len() > MAX_NAME_BYTES {
        return Err(t!("it is too long"));
    }
    if name.starts_with('/') {
        return Err(t!("it begins at the top of the volume"));
    }
    if name.split('/').count() > MAX_FOLDERS + 1 {
        return Err(t!("it lies in too many folders"));
    }
    name.split('/').try_for_each(check_part)
}

/// What is wrong with the name of a program, which is the name of its
/// folder too, if something is.
pub fn check_program_name(name: &str) -> Result<(), &'static str> {
    if name.len() > MAX_PROGRAM_NAME_BYTES {
        return Err(t!("the name of the program is too long"));
    }
    check_part(name).map_err(|_| t!("the name of the program cannot be the name of a folder"))
}

/// Reads a description: the lines `key = value` of a package's head.
fn read_description(text: &str) -> Result<Description, PackError> {
    let wrong = PackError::Description;
    let mut description = Description::default();
    let mut needs = None;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(wrong(t!("a line of it is not \"key = value\"")));
        };
        let value = value.trim();
        let field = match key.trim() {
            "id" => &mut description.id,
            "name" => &mut description.name,
            "version" => &mut description.version,
            "program" => &mut description.program,
            "about" => &mut description.about,
            "needs" => match needs.replace(Need::list(value).map_err(wrong)?) {
                None => continue,
                Some(_) => return Err(wrong(t!("a key is there twice"))),
            },
            // What a later version of the tools adds says nothing here.
            _ => continue,
        };
        if !field.is_empty() {
            return Err(wrong(t!("a key is there twice")));
        }
        *field = String::from(value);
    }
    description.needs = needs.unwrap_or_default();
    check_description(&description)?;
    Ok(description)
}

/// Holds a description against what each of its parts may be.
pub fn check_description(description: &Description) -> Result<(), PackError> {
    let wrong = |why| Err(PackError::Description(why));
    if description.id.is_empty() || description.name.is_empty() || description.version.is_empty() || description.program.is_empty() {
        return wrong(t!("it does not name the id, the name, the version and the file of the program"));
    }
    if !is_id(&description.id) {
        return wrong(t!("the id of the program is not made of small letters, digits and \"-\", beginning with a letter"));
    }
    if description.id == SYSTEM {
        return wrong(t!("this cannot be the id of a program"));
    }
    if let Err(why) = check_program_name(&description.name) {
        return wrong(why);
    }
    if !is_version(&description.version) {
        return wrong(t!("the version is not made of letters, digits, \".\", \"-\" and \"+\""));
    }
    if description.about.len() > MAX_ABOUT_BYTES || description.about.chars().any(char::is_control) {
        return wrong(t!("the line about the program is too long, or not text"));
    }
    if description.needs.iter().any(|need| need.id == description.id) {
        return wrong(t!("it needs itself"));
    }
    // What the tools are given has to come out of the package as it went in.
    match Need::list(&Need::text(&description.needs)) {
        Ok(needs) if needs == description.needs => {}
        Ok(_) => return wrong(needs::NO_LIST),
        Err(why) => return wrong(why),
    }
    let program = &description.program;
    let ends_like_one = program.len() > PROGRAM_ENDING.len()
        && program.is_char_boundary(program.len() - PROGRAM_ENDING.len())
        && program[program.len() - PROGRAM_ENDING.len()..].eq_ignore_ascii_case(PROGRAM_ENDING);
    if program.contains('/') || !ends_like_one {
        return wrong(t!("the file of the program is not a file \"....app\" in the folder of the program"));
    }
    Ok(())
}

/// The description as the text a head holds.
pub fn description_text(description: &Description) -> String {
    let mut text = format!(
        "id = {}\nname = {}\nversion = {}\nprogram = {}\n",
        description.id, description.name, description.version, description.program
    );
    if !description.about.is_empty() {
        text.push_str(&format!("about = {}\n", description.about));
    }
    if !description.needs.is_empty() {
        text.push_str(&format!("needs = {}\n", Need::text(&description.needs)));
    }
    text
}

/// Whether something can be a version: letters, digits, `.`, `-` and `+`, and
/// not too many of them. It can then be the name of a folder, which `..`
/// cannot, a part of the name of a file, and a word among others.
pub fn is_version(text: &str) -> bool {
    text.len() <= MAX_VERSION_BYTES
        && text.bytes().any(|byte| byte.is_ascii_alphanumeric())
        && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'+'))
}

/// Which of two versions is the later one. Their parts between dots are
/// compared one after the other: by the number a part begins with, and where
/// that is the same by the text behind it. With a `-` it is something from
/// before that version, so `1.2.0-beta` is older than `1.2.0`; anything else is
/// later than nothing. A part without a number comes after all that have one. A
/// part that is missing counts as 0, so that `1.2` and `1.2.0` are the same
/// version.
///
/// Whatever is compared, the answers go together: versions can be sorted.
pub fn compare_versions(first: &str, second: &str) -> Ordering {
    let mut first = first.split('.');
    let mut second = second.split('.');
    loop {
        let (a, b) = match (first.next(), second.next()) {
            (None, None) => return Ordering::Equal,
            (a, b) => (a.unwrap_or("0"), b.unwrap_or("0")),
        };
        let order = compare_parts(a, b);
        if order != Ordering::Equal {
            return order;
        }
    }
}

fn compare_parts(first: &str, second: &str) -> Ordering {
    // The number is compared as it is written, however long it is.
    fn taken_apart(part: &str) -> (bool, usize, &str, bool, &str) {
        let end = part.bytes().position(|byte| !byte.is_ascii_digit()).unwrap_or(part.len());
        let (number, text) = (part[..end].trim_start_matches('0'), &part[end..]);
        (end == 0, number.len(), number, !text.starts_with('-'), text)
    }
    taken_apart(first).cmp(&taken_apart(second))
}

// --- Reading -------------------------------------------------------------------

/// The head of a file of this format, whatever that is: a package, or an update of
/// the system. What its description says is not looked at.
struct Container {
    description: Vec<u8>,
    files: Vec<File>,
    bytes: u64,
    sum: Sum,
    signatures: Vec<Signature>,
}

/// Reads the head of a package of which only the parts that are asked for
/// are read. `len` is the length of the file. `read` fills the slice it is
/// given with the bytes of the file from an offset on; it returns `false`
/// if it could not, or if the file ends before the slice is full.
///
/// The head that is returned has been held against everything that can be
/// said without the bytes of the files; for those, see [`check_sum`].
pub fn read_head(len: u64, read: impl FnMut(u64, &mut [u8]) -> bool) -> Result<Head, PackError> {
    let Container { description, files, bytes, sum, signatures } = read_container(SIGNATURE, len, read)?;
    let Ok(text) = core::str::from_utf8(&description) else {
        return Err(PackError::Description(t!("it is not text")));
    };
    let description = read_description(text)?;
    if !files.iter().any(|file| file.name.eq_ignore_ascii_case(&description.program)) {
        return Err(PackError::Description(t!("the file it names as the program is not in the package")));
    }
    Ok(Head { description, files, bytes, sum, signatures })
}

/// Reads the head of a file that begins with `signature`, and holds everything against
/// everything but the description.
fn read_container(
    signature: &[u8; 8],
    len: u64,
    mut read: impl FnMut(u64, &mut [u8]) -> bool,
) -> Result<Container, PackError> {
    if len == 0 {
        return Err(PackError::NotAPackage(t!("the file is empty")));
    }
    let mut fixed = [0u8; FIXED_BYTES];
    let wanted = fixed.len().min(usize::try_from(len).unwrap_or(usize::MAX));
    if !read(0, &mut fixed[..wanted]) {
        return Err(PackError::Unreadable);
    }
    if !fixed[..wanted].starts_with(signature) {
        return Err(PackError::NotAPackage(t!("the file does not start with the signature of a package")));
    }
    if wanted < fixed.len() {
        return Err(PackError::NotAPackage(t!("the file ends inside the first lines of a package")));
    }
    let number = |at: usize| u32::from_le_bytes([fixed[at], fixed[at + 1], fixed[at + 2], fixed[at + 3]]);
    let (format, description_bytes, count) = (number(8), number(12) as usize, number(16));
    if format != FORMAT && format != SIGNED_FORMAT {
        return Err(PackError::Format(format));
    }
    if description_bytes > MAX_DESCRIPTION_BYTES {
        return Err(PackError::Description(t!("it is longer than a description may be")));
    }
    if count == 0 || count as usize > MAX_FILES {
        return Err(PackError::Files(count));
    }

    // The head is read piece by piece, each piece only after the file has
    // been found long enough for it, and summed up on the way.
    let mut sum = Sha256::new();
    sum.update(&fixed);
    let mut at = fixed.len() as u64;
    let mut fetch = |sum: &mut Sha256, at: &mut u64, into: &mut [u8]| -> Result<(), PackError> {
        let end = *at + into.len() as u64;
        if end > len {
            return Err(PackError::Length { said: end, is: len });
        }
        if !read(*at, into) {
            return Err(PackError::Unreadable);
        }
        sum.update(into);
        *at = end;
        Ok(())
    };
    let mut description = alloc::vec![0u8; description_bytes];
    fetch(&mut sum, &mut at, &mut description)?;
    let mut files: Vec<File> = Vec::with_capacity(count as usize);
    let mut bytes = 0u64;
    for _ in 0..count {
        let mut name_bytes = [0u8; 2];
        fetch(&mut sum, &mut at, &mut name_bytes)?;
        let name_bytes = u16::from_le_bytes(name_bytes) as usize;
        if name_bytes > MAX_NAME_BYTES {
            return Err(PackError::Name {
                name: String::new(),
                why: t!("it is too long"),
            });
        }
        let mut name = alloc::vec![0u8; name_bytes];
        fetch(&mut sum, &mut at, &mut name)?;
        let mut rest = [0u8; 8 + SUM_BYTES];
        fetch(&mut sum, &mut at, &mut rest)?;
        let Ok(name) = String::from_utf8(name) else {
            return Err(PackError::Name {
                name: String::new(),
                why: t!("it is not text"),
            });
        };
        let mut size = [0u8; 8];
        size.copy_from_slice(&rest[..8]);
        let size = u64::from_le_bytes(size);
        let mut file_sum = [0u8; SUM_BYTES];
        file_sum.copy_from_slice(&rest[8..]);
        // The sum of the lengths must not wrap around.
        bytes = bytes.checked_add(size).ok_or(PackError::Length { said: u64::MAX, is: len })?;
        files.push(File {
            name,
            size,
            sum: file_sum,
            offset: 0,
        });
    }
    let summed = sum.finish();
    let mut written = [0u8; SUM_BYTES];
    let mut unused = Sha256::new();
    fetch(&mut unused, &mut at, &mut written)?;
    if written != summed {
        return Err(PackError::HeadSum);
    }
    let mut signatures = Vec::new();
    if format == SIGNED_FORMAT {
        let mut start = [0u8; sign::BLOCK_HEAD_BYTES];
        fetch(&mut unused, &mut at, &mut start)?;
        let count = sign::count_in(&start).map_err(PackError::Signatures)?;
        let mut entries = alloc::vec![0u8; count * sign::ENTRY_BYTES];
        fetch(&mut unused, &mut at, &mut entries)?;
        signatures = sign::entries(&entries).map_err(PackError::Signatures)?;
    }
    // From here on the head is what its maker wrote; whether that is
    // something to install is the next question.
    let said = at.checked_add(bytes).ok_or(PackError::Length { said: u64::MAX, is: len })?;
    if said != len {
        return Err(PackError::Length { said, is: len });
    }
    let mut offset = at;
    for index in 0..files.len() {
        let name = files[index].name.clone();
        if let Err(why) = check_name(&name) {
            return Err(PackError::Name { name, why });
        }
        // Two names that are one on the volume, or a file where the
        // folder of another one would be.
        let lower = name.to_ascii_lowercase();
        let clash = files[..index].iter().any(|other| {
            let other = other.name.to_ascii_lowercase();
            other == lower || other.starts_with(&format!("{lower}/")) || lower.starts_with(&format!("{other}/"))
        });
        if clash {
            return Err(PackError::Name {
                name,
                why: t!("the package holds that name twice, or as a file and as a folder"),
            });
        }
        files[index].offset = offset;
        offset += files[index].size;
    }
    Ok(Container {
        description,
        files,
        bytes,
        sum: summed,
        signatures,
    })
}

/// Holds the bytes of a file of a package against the sum its head names.
/// `read` is as for [`read_head`]; `room` is memory to read into, piece by
/// piece (any length above zero).
pub fn check_sum(file: &File, mut read: impl FnMut(u64, &mut [u8]) -> bool, room: &mut [u8]) -> Result<(), PackError> {
    let mut sum = Sha256::new();
    let mut done = 0u64;
    while done < file.size {
        let piece = usize::try_from(file.size - done).unwrap_or(usize::MAX).min(room.len());
        if piece == 0 || !read(file.offset + done, &mut room[..piece]) {
            return Err(PackError::Unreadable);
        }
        sum.update(&room[..piece]);
        done += piece as u64;
    }
    if sum.finish() == file.sum {
        Ok(())
    } else {
        Err(PackError::FileSum { name: file.name.clone() })
    }
}

// --- Writing -------------------------------------------------------------------

/// Writes the head of a package: everything in front of the bytes of the
/// files. It writes what it is given and checks nothing, so that a head
/// that is wrong can be made on purpose; [`build`] makes one that is right.
pub fn head(description: &str, files: &[(&str, u64, Sum)]) -> Vec<u8> {
    head_of(SIGNATURE, description, files)
}

/// The same for a file that begins with `signature`.
fn head_of(signature: &[u8; 8], description: &str, files: &[(&str, u64, Sum)]) -> Vec<u8> {
    let mut head = Vec::new();
    head.extend_from_slice(signature);
    head.extend_from_slice(&FORMAT.to_le_bytes());
    head.extend_from_slice(&(description.len() as u32).to_le_bytes());
    head.extend_from_slice(&(files.len() as u32).to_le_bytes());
    head.extend_from_slice(description.as_bytes());
    for (name, size, sum) in files {
        head.extend_from_slice(&(name.len() as u16).to_le_bytes());
        head.extend_from_slice(name.as_bytes());
        head.extend_from_slice(&size.to_le_bytes());
        head.extend_from_slice(sum);
    }
    let sum = Sha256::of(&head);
    head.extend_from_slice(&sum);
    head
}

/// Makes a package of a description and files, each with its name and its
/// bytes. What comes back has been read again the way the system will read
/// it: a package that this returns is one the system installs.
pub fn build(description: &Description, files: &[(&str, &[u8])]) -> Result<Vec<u8>, PackError> {
    check_description(description)?;
    let listed: Vec<(&str, u64, Sum)> = files
        .iter()
        .map(|(name, bytes)| (*name, bytes.len() as u64, Sha256::of(bytes)))
        .collect();
    let mut package = head(&description_text(description), &listed);
    for (_, bytes) in files {
        package.extend_from_slice(bytes);
    }
    read_head(package.len() as u64, from_memory(&package))?;
    Ok(package)
}

/// Reads a package that is in memory, as [`read_head`] and [`check_sum`] want to
/// have it read.
pub fn from_memory(package: &[u8]) -> impl FnMut(u64, &mut [u8]) -> bool + '_ {
    |offset, into| {
        let start = usize::try_from(offset).unwrap_or(usize::MAX);
        match start.checked_add(into.len()).and_then(|end| package.get(start..end)) {
            Some(bytes) => {
                into.copy_from_slice(bytes);
                true
            }
            None => false,
        }
    }
}
