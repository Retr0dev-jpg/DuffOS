//! Packages that somebody has signed, packages that need others, and updates of the
//! system, made of what is on the volume anyway:
//!
//! ```text
//! option signed-package <sample> <makers> <guest> [<damage>]  put a package on the volume of
//!                               the system before the machine starts, as <guest>: the one
//!                               that is there as <sample>, signed by these makers. One is
//!                               test-maker, whose key is the one of the tests, which a
//!                               test build knows; anna and eve are known to nobody. With
//!                               test-maker+eve both of them have signed, in this order.
//!                               <damage> is what is wrong with it: wrong-signature (a bit
//!                               of the last signature is another one), for-an-update (the
//!                               last one was made for an update of the system, and not for
//!                               a package) or longer (there is something behind its end)
//! option signed-package <program>.app <makers> <guest> [build-<n>]  the same with a program that is on
//!                               the volume: a package is made of it first. With build-<n> its file has
//!                               that many bytes more behind its end, which nobody reads: another build of
//!                               the program, which does the same
//! option signed-package <program>.app <makers> <guest> [asks-<permissions>]  the program asks for these permissions
//!                               only, with a + between them ("asks-files-read+network", "asks-nothing"). With
//!                               asks-permissions its file does not say what it asks for, like those that were
//!                               made before there were permissions. Behind a @ stand the servers that it
//!                               names: asks-network@chat.example:443+*.chat.example. Such a program belongs into
//!                               the Command Prompt if it has no window, so that it can be installed
//! option signed-package <program>.app <makers> <guest> [before-<permissions>]  the same, and its version is 0.0.0:
//!                               the one before the program that is on the volume
//! option signed-package <program>.app <makers> <guest> [called-<name>]  the program has this name, with a + for each
//!                               blank ("called-Peek+Two"), and so its folder has it: the same program in another place
//! option package-that-needs <program> <guest> <needs>  the package of the program that is
//!                               there as <program>, with this line `needs` in it, as in
//!                               clock >= 2.1.0, system >= 0.6.0
//! option packages-of <program> <folder> <count> <needs>  so many packages of that program in a
//!                               folder, 1.duff, 2.duff and so on, each with a number behind
//!                               its id and its name (peek-1, Peek 1): for a catalogue with
//!                               many programs. None of them can be installed, for the
//!                               program itself says what it is called
//! option update-file <makers> <guest> [<features> [<what>]]  an update of the system
//!                               to a later version (<version>.1), as `cargo xtask
//!                               update-file` makes it, signed by these makers, or by
//!                               nobody. Its kernel is built with the feature next-version
//!                               and those named here. With wrong-signature a bit of the
//!                               last signature is another one. With kernel-<whose> its
//!                               kernel and its boot manager are signed for Secure Boot by
//!                               somebody else than what the machine starts with, by a word
//!                               of `option signature`: kernel-none, kernel-another
//! ```
//!
//! What is made goes to the web server of the lab if <guest> is `lab:/duffos/clock.duff`: it
//! is there as `/duffos/clock.duff` then, for a `lab catalogue` (`script/network.rs`) or to be
//! fetched as it is. A package that is signed by `nobody` is the sample as it is.

use std::fs;
use std::path::Path;

use duffos_exe::{MAX_NOTE_BYTES, read_note};
use duffos_guard::reach::Reaches;
use duffos_pack::needs::Need;
use duffos_pack::sign::{block, sign, sign_package, sign_update};
use duffos_pack::{Description, Kind, PackError, build, from_memory, host, read_head, system};

use crate::image::AddedFile;
use crate::programs::names_in;
use crate::scenarios::{Built, Wanted};
use crate::secure_boot::Signature;
use crate::{NEXT_VERSION, Paths, Result, signing};

use super::{Area, ScriptOptions, Words};

pub(super) const AREA: Area = Area {
    options: &[
        ("signed-package", signed_package),
        ("package-that-needs", package_that_needs),
        ("packages-of", packages_of),
        ("update-file", update_file),
    ],
    steps: &[],
    check_options: |options| {
        let is_any = |on_the_lab: bool| options.packages.iter().any(|package| matches!(package.place, Place::Lab(_)) == on_the_lab);
        if is_any(false) && options.disk.keep_image {
            return Err("a package is put on a new disk image, not on the one option keep-image keeps".into());
        }
        if is_any(true) && !options.network.is_lab() {
            return Err("a package on the web server of the lab needs option network lab".into());
        }
        Ok(())
    },
    check_step: |_, _| Ok(()),
};

/// The file of the key of the tests, from the folder of the repository.
const TEST_MAKER: &str = "tests/keys/test-maker.key";

/// Who signs, by the words for them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Signer {
    TestMaker,
    /// Somebody whose secret key is this byte, 32 times. Nobody is to trust them.
    Unknown(u8),
}

const SIGNERS: [(&str, Signer); 3] =
    [("test-maker", Signer::TestMaker), ("anna", Signer::Unknown(7)), ("eve", Signer::Unknown(9))];

/// What is done to a package.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Change {
    Damage(Damage),
    /// The program in it has so many bytes more.
    Build(usize),
    /// The program in it asks for this. Without a text its file does not say what.
    Asks(Option<String>),
    /// The same, and it names these servers, or is the version before.
    Reaches { asks: String, servers: String, is_before: bool },
    /// It is the version before.
    Before(Option<String>),
    /// The program in it has this name.
    Called(String),
}

/// What stands for a version whose file does not say what it asks for.
const NOT_SAID: &str = "permissions";
/// What stands in the place of who has signed it if nobody has.
const NOBODY: &str = "nobody";

/// What is wrong with a package.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Damage {
    WrongSignature,
    ForAnUpdate,
    Longer,
}

const DAMAGES: [(&str, Damage); 3] = [
    ("wrong-signature", Damage::WrongSignature),
    ("for-an-update", Damage::ForAnUpdate),
    ("longer", Damage::Longer),
];

/// A package, or an update, that is made before the machine starts.
#[derive(Debug)]
pub struct PackageToMake {
    place: Place,
    how: How,
}

/// Where it goes.
#[derive(Debug)]
enum Place {
    /// On the volume of the system.
    Volume(Vec<String>),
    /// To the web server of the lab, under this path.
    Lab(String),
}

impl Place {
    fn parse(word: &str) -> Result<Self> {
        match word.strip_prefix("lab:") {
            None => Ok(Place::Volume(names_in(word)?)),
            Some(path) if path.starts_with('/') => Ok(Place::Lab(path.into())),
            Some(path) => Err(format!("the path {path:?} on the lab does not begin with /").into()),
        }
    }
}

impl PackageToMake {
    /// The features of the kernel that an update brings.
    pub fn update(&self) -> Option<&str> {
        match &self.how {
            How::Update { features, .. } => Some(features),
            _ => None,
        }
    }

    /// Who has signed that kernel, if it is not whoever has signed the one that the machine
    /// starts with.
    pub fn kernel_signature(&self) -> Option<Signature> {
        match self.how {
            How::Update { signature, .. } => signature,
            _ => None,
        }
    }
}

/// What it is made of, and how. A sample is the place on the volume of what is there.
#[derive(Debug)]
enum How {
    /// The package that is there, signed, or one that is made of the program that is there.
    Signed { sample: Vec<String>, signers: Vec<Signer>, change: Option<Change> },
    /// The program that is there, packed as one that needs this, and with this number behind
    /// its id and its name.
    Needs { sample: Vec<String>, needs: Vec<Need>, number: Option<u32> },
    /// The system with a kernel of these features, which somebody else has signed for Secure
    /// Boot if a signature is there.
    Update { features: String, signers: Vec<Signer>, is_wrong: bool, signature: Option<Signature> },
}

/// What a word of this list stands for.
fn named<T: Copy>(list: &[(&str, T)], word: &str) -> Result<T> {
    let found = list.iter().find(|(name, _)| *name == word).map(|(_, found)| *found);
    found.ok_or_else(|| {
        let names: Vec<&str> = list.iter().map(|(name, _)| *name).collect();
        format!("{word:?} is none of {}", names.join(", ")).into()
    })
}

fn signed_package(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    let list = |words: &str| words.replace('+', ", ");
    let permissions = |asks: &str| (asks != NOT_SAID).then(|| list(asks));
    let change = |word: &String| {
        let wants = word.strip_prefix("asks-").map(|wants| (wants, false)).or(word.strip_prefix("before-").map(|wants| (wants, true)));
        if let Some((wants, is_before)) = wants
            && let Some((asks, servers)) = wants.split_once('@')
        {
            Reaches::parse(&list(servers)).map_err(|why| format!("{servers}: {why}"))?;
            return Ok(Change::Reaches { asks: list(asks), servers: list(servers), is_before });
        }
        if let Some(bytes) = word.strip_prefix("build-") {
            Result::Ok(Change::Build(bytes.parse()?))
        } else if let Some(asks) = word.strip_prefix("asks-") {
            Ok(Change::Asks(permissions(asks)))
        } else if let Some(asks) = word.strip_prefix("before-") {
            Ok(Change::Before(permissions(asks)))
        } else if let Some(name) = word.strip_prefix("called-") {
            Ok(Change::Called(name.replace('+', " ")))
        } else {
            Ok(Change::Damage(named(&DAMAGES, word)?))
        }
    };
    let sample = names_in(words.text(0)?)?;
    let change = words.words.get(3).map(change).transpose()?;
    if !matches!(change, Some(Change::Damage(_)) | None) && !is_a_program(&sample) {
        return Err("build-<n>, asks-<permissions>, before-<permissions> and called-<name> are for a program (.app) that a package is made of".into());
    }
    options.packages.push(PackageToMake {
        place: Place::parse(words.text(2)?)?,
        how: How::Signed { sample, signers: signers(words.text(1)?)?, change },
    });
    Ok(())
}

/// Whether what is there is a program that is in no package yet.
fn is_a_program(sample: &[String]) -> bool {
    sample.last().is_some_and(|name| name.ends_with(".app"))
}

fn package_that_needs(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    words.text(2)?;
    options.packages.push(PackageToMake {
        place: Place::parse(words.text(1)?)?,
        how: How::Needs {
            sample: names_in(words.text(0)?)?,
            needs: Need::list(&words.words[2..].join(" "))?,
            number: None,
        },
    });
    Ok(())
}

fn packages_of(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    words.text(3)?;
    let (sample, folder) = (names_in(words.text(0)?)?, words.text(1)?);
    let needs = Need::list(&words.words[3..].join(" "))?;
    for number in 1..=words.text(2)?.parse()? {
        options.packages.push(PackageToMake {
            place: Place::parse(&format!("{folder}/{number}.duff"))?,
            how: How::Needs { sample: sample.clone(), needs: needs.clone(), number: Some(number) },
        });
    }
    Ok(())
}

fn update_file(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    let more = words.words.get(2).map(|features| format!(",{features}"));
    let what = words.words.get(3).map(String::as_str);
    let signature = what.and_then(|what| what.strip_prefix("kernel-")).and_then(Signature::parse);
    options.packages.push(PackageToMake {
        place: Place::parse(words.text(1)?)?,
        how: How::Update {
            features: format!("{NEXT_VERSION}{}", more.unwrap_or_default()),
            signers: signers(words.text(0)?)?,
            is_wrong: match what {
                None => false,
                Some("wrong-signature") => true,
                Some(_) if signature.is_some() => false,
                Some(other) => return Err(format!("an update cannot have {other:?}, only wrong-signature or kernel-<whose>").into()),
            },
            signature,
        },
    });
    Ok(())
}

/// The makers that a word names.
fn signers(word: &str) -> Result<Vec<Signer>> {
    if word == NOBODY {
        return Ok(Vec::new());
    }
    word.split('+').map(|signer| named(&SIGNERS, signer)).collect()
}

/// The secret keys of the makers that a word names.
pub(super) fn secrets_of(word: &str) -> Result<Vec<[u8; 32]>> {
    secrets(&signers(word)?, &crate::paths())
}

/// Their secret keys.
fn secrets(signers: &[Signer], paths: &Paths) -> Result<Vec<[u8; 32]>> {
    let secret = |signer: &Signer| match signer {
        Signer::TestMaker => Ok(*signing::open_key(&paths.root.join(TEST_MAKER))?.0),
        Signer::Unknown(byte) => Ok([*byte; 32]),
    };
    signers.iter().map(secret).collect()
}

/// A package with nothing in it but this program, which says itself what it is, and needs this.
/// A number comes behind its id and its name.
fn packed(program: &[u8], needs: &[Need], number: Option<u32>) -> Result<Vec<u8>> {
    let mut description = Description { needs: needs.to_vec(), ..host::describe(program)? };
    if let Some(number) = number {
        description.id += &format!("-{number}");
        description.name += &format!(" {number}");
    }
    Ok(build(&description, &[(&description.program, program)]).map_err(|error| error.to_string())?)
}

/// Has the file of a program say that it asks for something else, is an earlier version or has another name. The
/// note stays as long as it was: what is left of its room are blanks, which nobody reads, and a text that needs more
/// takes that of the icon.
fn change_note(program: &mut Vec<u8>, change: &Change) -> Result<()> {
    let mut room = vec![0; MAX_NOTE_BYTES];
    let read = |offset: u64, into: &mut [u8]| {
        let bytes = program.get(offset as usize..).and_then(|rest| rest.get(..into.len()));
        bytes.map(|bytes| into.copy_from_slice(bytes)).is_some()
    };
    let note = read_note(program.len() as u64, read, &mut room).map_err(|error| format!("{error:?}"))?.text().to_owned();
    let at = program.windows(note.len()).position(|bytes| bytes == note.as_bytes()).ok_or("the note is not in the file")?;
    let mut lines: Vec<(&str, String)> = Vec::new();
    for line in note.lines() {
        let (key, value) = line.split_once(" = ").ok_or_else(|| format!("a line of the note is {line:?}"))?;
        lines.push(match (key, change) {
            ("version", Change::Before(_) | Change::Reaches { is_before: true, .. }) => (key, "0.0.0".into()),
            ("asks", Change::Reaches { asks, .. }) => (key, asks.clone()),
            ("asks", Change::Asks(Some(asks)) | Change::Before(Some(asks))) => (key, asks.clone()),
            // Under this name nobody looks for it.
            ("asks", Change::Asks(None) | Change::Before(None)) => ("asked", String::new()),
            ("name", Change::Called(name)) => (key, name.clone()),
            _ => (key, value.into()),
        });
    }
    let text = |lines: &[(&str, String)]| lines.iter().map(|(key, value)| format!("{key} = {value}\n")).collect::<String>();
    if let Change::Reaches { servers, .. } = change {
        lines.push(("reaches", servers.clone()));
        // One that neither has a window nor belongs into the Command Prompt cannot be installed.
        if !lines.iter().any(|(key, _)| ["window", "prompt"].contains(key)) {
            lines.push(("prompt", "yes".into()));
        }
        return replace_note(program, at, &text(&lines));
    }
    let length = |lines: &[(&str, String)]| lines.iter().map(|(key, value)| key.len() + " = \n".len() + value.len()).sum::<usize>();
    if length(&lines) > note.len() {
        lines.retain(|(key, _)| *key != "icon");
    }
    let left = note.len().checked_sub(length(&lines)).ok_or("there is no room in the note for that")?;
    let (_, asked) = lines.iter_mut().find(|(key, _)| key.starts_with("ask")).ok_or("the note does not say what it asks for")?;
    asked.push_str(&" ".repeat(left));
    program[at..at + note.len()].copy_from_slice(text(&lines).as_bytes());
    Ok(())
}

/// Puts another note behind the end of the file and has the table of its parts lead there: for a text that is longer than the one
/// that is there, which begins at `text`.
fn replace_note(program: &mut Vec<u8>, text: usize, changed: &str) -> Result<()> {
    /// The kind of the part that the notes are in, and where such a line of the table says where it is and how long.
    const NOTES: usize = 4;
    const OFFSET: usize = 8;
    const LENGTH: usize = 32;
    /// Where the length of the text stands in a note.
    const TEXT_LENGTH: usize = 4;
    let number = |at: usize, bytes: usize| -> usize { program[at..at + bytes].iter().rev().fold(0, |sum, byte| sum << 8 | usize::from(*byte)) };
    let (table, line, count) = (number(32, 8), number(54, 2), number(56, 2));
    let lines = (0..count).map(|index| table + index * line);
    let is_ours = |at: &usize| number(*at, 4) == NOTES && (number(at + OFFSET, 8)..text).len() < number(at + LENGTH, 8);
    let at = lines.into_iter().find(is_ours).ok_or("no part of the file has the note")?;
    // What stands before the text: the lengths, the kind and the name.
    let mut note = program[number(at + OFFSET, 8)..text].to_vec();
    note[TEXT_LENGTH..TEXT_LENGTH + 4].copy_from_slice(&(changed.len() as u32).to_le_bytes());
    note.extend_from_slice(changed.as_bytes());
    note.resize(note.len().next_multiple_of(4), 0);
    program.resize(program.len().next_multiple_of(8), 0);
    let place = program.len() as u64;
    program[at + OFFSET..at + OFFSET + 8].copy_from_slice(&place.to_le_bytes());
    for length in [at + LENGTH, at + LENGTH + 8] {
        program[length..length + 8].copy_from_slice(&(note.len() as u64).to_le_bytes());
    }
    program.append(&mut note);
    Ok(())
}

/// Makes the packages for the volume in the folder of the machine. What an update starts with
/// is signed as what the machine starts with, which is `wanted`.
pub(super) fn make(
    packages: &[PackageToMake],
    paths: &Paths,
    folder: &Path,
    built: &Built,
    wanted: Wanted<'_>,
) -> Result<Vec<AddedFile>> {
    let mut made = Vec::new();
    for (number, package) in packages.iter().enumerate() {
        let Place::Volume(volume_path) = &package.place else { continue };
        let bytes = bytes_of(&package.how, paths, built, wanted)
            .map_err(|error| format!("/{} cannot be made: {error}", volume_path.join("/")))?;
        let file = folder.join(format!("made-{number}"));
        fs::write(&file, bytes)?;
        made.push(AddedFile { file, volume_path: volume_path.clone() });
    }
    Ok(made)
}

/// Makes the packages for the web server of the lab: the path of each, and what is there.
pub(super) fn make_for_the_lab(
    packages: &[PackageToMake],
    paths: &Paths,
    built: &Built,
    wanted: Wanted<'_>,
) -> Result<Vec<(String, Vec<u8>)>> {
    let mut made = Vec::new();
    for package in packages {
        let Place::Lab(path) = &package.place else { continue };
        let bytes = bytes_of(&package.how, paths, built, wanted)
            .map_err(|error| format!("{path} of the lab cannot be made: {error}"))?;
        made.push((path.clone(), bytes));
    }
    Ok(made)
}

/// Makes one of them.
fn bytes_of(how: &How, paths: &Paths, built: &Built, wanted: Wanted<'_>) -> Result<Vec<u8>> {
    let sample = |place: &[String]| -> Result<Vec<u8>> {
        let found = built.program_at(place).ok_or_else(|| format!("no program is on the volume as /{}", place.join("/")))?;
        Ok(fs::read(found)?)
    };
    match how {
        How::Signed { sample: place, signers, change } => {
            let mut bytes = sample(place)?;
            match change {
                Some(Change::Build(more)) => bytes.resize(bytes.len() + more, 0),
                Some(change @ (Change::Asks(_) | Change::Reaches { .. } | Change::Before(_) | Change::Called(_))) => change_note(&mut bytes, change)?,
                Some(Change::Damage(_)) | None => {}
            }
            if is_a_program(place) {
                bytes = packed(&bytes, &[], None)?;
            }
            let damage = if let Some(Change::Damage(damage)) = *change { Some(damage) } else { None };
            Ok(signed(&bytes, &secrets(signers, paths)?, damage).map_err(|error| error.to_string())?)
        }
        How::Needs { sample: place, needs, number } => packed(&sample(place)?, needs, *number),
        How::Update { features, signers, is_wrong, signature } => {
            let signature = signature.unwrap_or(wanted.signature);
            let update = built.update_file(Wanted { features: Some(features), signature })?;
            Ok(signed_update(update, &secrets(signers, paths)?, *is_wrong).map_err(|why| why.to_string())?)
        }
    }
}

/// The update signed with these keys, and with a wrong signature if that is wanted.
fn signed_update(mut update: Vec<u8>, secrets: &[[u8; 32]], is_wrong: bool) -> std::result::Result<Vec<u8>, system::Refusal> {
    for secret in secrets {
        update = sign_update(&update, secret)?;
    }
    if is_wrong {
        let head = system::read_head(update.len() as u64, from_memory(&update))?;
        // The last signature ends where the files begin.
        let files = update.len() - head.bytes as usize;
        update[files - 1] ^= 1;
    }
    Ok(update)
}

/// The package signed with these keys, and what is wrong done to it.
fn signed(sample: &[u8], secrets: &[[u8; 32]], damage: Option<Damage>) -> std::result::Result<Vec<u8>, PackError> {
    let mut package = sample.to_vec();
    for secret in secrets {
        package = sign_package(&package, secret)?;
    }
    let head = read_head(package.len() as u64, from_memory(&package))?;
    let mut signatures = head.signatures.clone();
    match (damage, signatures.last_mut(), secrets.last()) {
        (Some(Damage::WrongSignature), Some(last), _) => last.bytes[0] ^= 1,
        (Some(Damage::ForAnUpdate), Some(last), Some(secret)) => *last = sign(secret, Kind::System, &head.sum),
        (Some(Damage::Longer), ..) => {
            package.extend_from_slice(b"and more");
            return Ok(package);
        }
        _ => return Ok(package),
    }
    // The block lies between the head and the files.
    let files = package.len() - head.bytes as usize;
    let block = block(&signatures);
    package.splice(files - block.len()..files, block);
    Ok(package)
}

#[cfg(test)]
mod tests {
    use duffos_pack::Description;
    use duffos_pack::keys::{Keyring, WrongSignature};
    use duffos_pack::sign::{Maker, fingerprint, public_key};

    use super::*;
    use crate::script::options_of;

    #[test]
    fn a_script_says_who_has_signed_a_package() {
        let options = options_of(
            "option signed-package /samples/a.duff test-maker /Home/a.duff\n\
             option signed-package /samples/a.duff eve+test-maker /Home/b.duff for-an-update\n",
        )
        .unwrap();
        let how: Vec<String> = options.packages.iter().map(|package| format!("{:?}", package.how)).collect();
        assert_eq!(
            how,
            [
                "Signed { sample: [\"samples\", \"a.duff\"], signers: [TestMaker], change: None }",
                "Signed { sample: [\"samples\", \"a.duff\"], signers: [Unknown(9), TestMaker], change: Some(Damage(ForAnUpdate)) }"
            ]
        );
        let Place::Volume(path) = &options.packages[1].place else { panic!("{:?}", options.packages) };
        assert_eq!(path.join("/"), "Home/b.duff");
        let options = options_of("option signed-package /samples/a.app eve /Home/a.duff build-2\n").unwrap();
        assert!(matches!(options.packages[0].how, How::Signed { change: Some(Change::Build(2)), .. }));
        assert!(options_of("option signed-package /samples/a.duff eve /Home/a.duff build-2\n").is_err());
        let options = options_of(
            "option signed-package /samples/a.app nobody /Home/a.duff before-files-read+network\n\
             option signed-package /samples/a.app eve /Home/b.duff asks-permissions\n\
             option signed-package /samples/a.app nobody /Home/c.duff called-A+Two\n\
             option signed-package /samples/a.app nobody /Home/d.duff before-network@a.example:7+*.b.example\n",
        );
        let how: Vec<String> = options.unwrap().packages.iter().map(|package| format!("{:?}", package.how)).collect();
        assert_eq!(
            how,
            [
                "Signed { sample: [\"samples\", \"a.app\"], signers: [], change: Some(Before(Some(\"files-read, network\"))) }",
                "Signed { sample: [\"samples\", \"a.app\"], signers: [Unknown(9)], change: Some(Asks(None)) }",
                "Signed { sample: [\"samples\", \"a.app\"], signers: [], change: Some(Called(\"A Two\")) }",
                "Signed { sample: [\"samples\", \"a.app\"], signers: [], change: Some(Reaches { asks: \"network\", servers: \"a.example:7, *.b.example\", is_before: true }) }"
            ]
        );
        assert!(options_of("option signed-package /samples/a.duff eve /Home/a.duff before-nothing\n").is_err());
        assert!(options_of("option signed-package /samples/a.duff eve /Home/a.duff called-B\n").is_err());
        for wrong in ["", "/a.duff", "/a.duff eve", "/a.duff bruno /b.duff", "/a.duff eve+ /b.duff", "/a.duff eve /b.duff old", "/a.app eve /b.duff build-x", "/a.app eve /b.duff asks-network@*"] {
            assert!(options_of(&format!("option signed-package {wrong}")).is_err(), "{wrong}");
        }
        assert!(options_of("option keep-image\noption signed-package /a.duff eve /b.duff").is_err());
    }

    #[test]
    fn a_script_puts_a_package_on_the_web_server_of_the_lab() {
        let line = "option network lab\noption keep-image\noption signed-package /samples/a.duff nobody lab:/duffos/a.duff\n";
        let options = options_of(line).unwrap();
        let [PackageToMake { place: Place::Lab(path), how: How::Signed { signers, .. } }] = options.packages.as_slice() else {
            panic!("{:?}", options.packages)
        };
        assert_eq!((path.as_str(), signers.len()), ("/duffos/a.duff", 0));
        // Without a lab there is no web server.
        assert!(options_of(&line.replace("option network lab\n", "")).is_err());
        assert!(options_of(&line.replace("lab:/", "lab:")).is_err());
    }

    #[test]
    fn a_script_says_what_a_package_needs() {
        let line = "option package-that-needs /samples/a.app /Home/a.duff clock >= 2.1.0, system >= 0.6.0\n";
        let options = options_of(line).unwrap();
        let How::Needs { needs, .. } = &options.packages[0].how else { panic!("{:?}", options.packages) };
        assert_eq!(Need::text(needs), "clock >= 2.1.0, system >= 0.6.0");
        for wrong in ["/a.app /b.duff", "/a.app /b.duff clock > 2"] {
            assert!(options_of(&format!("option package-that-needs {wrong}")).is_err(), "{wrong}");
        }
        let line = "option network lab\noption packages-of /samples/a.app lab:/many 3 system >= 0.6.0\n";
        let options = options_of(line).unwrap();
        let made: Vec<(&str, Option<u32>)> = options
            .packages
            .iter()
            .map(|package| match package {
                PackageToMake { place: Place::Lab(path), how: How::Needs { number, .. } } => (path.as_str(), *number),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(made, [("/many/1.duff", Some(1)), ("/many/2.duff", Some(2)), ("/many/3.duff", Some(3))]);
        assert!(options_of(&line.replace(" system >= 0.6.0", "")).is_err());
        assert!(options_of(&line.replace(" 3 ", " three ")).is_err());
    }

    #[test]
    fn a_script_says_who_has_signed_an_update() {
        let options = options_of(
            "option update-file test-maker /Home/a.dsu\n\
             option update-file nobody /Home/b.dsu test-mirror,start-windows\n\
             option update-file eve+test-maker /Home/c.dsu test-mirror wrong-signature\n\
             option update-file test-maker /Home/d.dsu test-mirror kernel-another\n",
        )
        .unwrap();
        let made: Vec<String> = options.packages.iter().map(|package| format!("{:?}", package.how)).collect();
        assert_eq!(
            made,
            [
                "Update { features: \"next-version\", signers: [TestMaker], is_wrong: false, signature: None }",
                "Update { features: \"next-version,test-mirror,start-windows\", signers: [], is_wrong: false, signature: None }",
                "Update { features: \"next-version,test-mirror\", signers: [Unknown(9), TestMaker], is_wrong: true, signature: None }",
                "Update { features: \"next-version,test-mirror\", signers: [TestMaker], is_wrong: false, signature: Some(Another) }"
            ]
        );
        assert_eq!(options.packages[1].update(), Some("next-version,test-mirror,start-windows"));
        assert_eq!(options.packages[3].kernel_signature(), Some(Signature::Another));
        for wrong in ["", "test-maker", "bruno /a.dsu", "eve /a.dsu test-mirror longer", "eve /a.dsu test-mirror kernel-eve"] {
            assert!(options_of(&format!("option update-file {wrong}")).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_program_asks_for_what_the_script_says() {
        const NOTE: &str = "abi = 1\nid = clock\nname = Clock\nversion = 1.2.0\nasks = files-read\nicon = #FFFFFF disc 32 32 6\nopens = *\n";
        let mut program = vec![0; 0x4000];
        let length = duffos_exe::build(&[0xC3], NOTE, &mut program).unwrap();
        program.truncate(length);
        let said = |program: &[u8]| {
            let mut room = vec![0; MAX_NOTE_BYTES];
            let read = |offset: u64, into: &mut [u8]| {
                into.copy_from_slice(&program[offset as usize..][..into.len()]);
                true
            };
            let note = read_note(program.len() as u64, read, &mut room).unwrap();
            ["version", "asks", "icon", "opens"].map(|key| note.get(key).map(|value| value.trim().to_owned()))
        };
        let some = |text: &str| Some(text.to_owned());
        let icon = some("#FFFFFF disc 32 32 6");
        for (change, now) in [
            (Change::Before(some("network")), [some("0.0.0"), some("network"), icon.clone(), some("*")]),
            (Change::Asks(some("nothing")), [some("1.2.0"), some("nothing"), icon.clone(), some("*")]),
            (Change::Before(None), [some("0.0.0"), None, icon, some("*")]),
            (Change::Asks(some("files-read, network, camera")), [some("1.2.0"), some("files-read, network, camera"), None, some("*")]),
        ] {
            let mut program = program.clone();
            change_note(&mut program, &change).unwrap();
            assert_eq!(said(&program), now);
        }
        let too_many = Change::Asks(some("files, network, camera, microphone, usb, printer, programs"));
        assert!(change_note(&mut program.clone(), &too_many).is_err());
        // The servers do not fit into the room of the note, so it goes to the end of the file.
        let servers: Vec<String> = (1..=16).map(|number| format!("server-{number}.chat.example:443")).collect();
        let mut with_servers = program.clone();
        change_note(&mut with_servers, &Change::Reaches { asks: "network".into(), servers: servers.join(", "), is_before: true }).unwrap();
        assert_eq!(host::describe(&with_servers).unwrap().version, "0.0.0");
        assert_eq!(said(&with_servers), [some("0.0.0"), some("network"), some("#FFFFFF disc 32 32 6"), some("*")]);
        let line = format!("reaches = {}\n", servers.join(", "));
        assert!(with_servers.windows(line.len()).any(|bytes| bytes == line.as_bytes()));
        // Another name, and nothing else.
        change_note(&mut program, &Change::Called("Two Clocks".into())).unwrap();
        assert_eq!(said(&program), [some("1.2.0"), some("files-read"), None, some("*")]);
        assert!(program.windows(18).any(|bytes| bytes == b"name = Two Clocks\n"));
    }

    #[test]
    fn a_package_is_signed_or_wrong_as_the_script_wants_it() {
        let description = Description {
            id: "clock".into(),
            name: "Clock".into(),
            version: "1.0.0".into(),
            program: "clock.app".into(),
            about: String::new(),
            needs: Vec::new(),
        };
        let sample = build(&description, &[("clock.app", b"the program")]).unwrap();
        let maker = |secrets: &[[u8; 32]], damage| {
            let package = signed(&sample, secrets, damage).unwrap();
            let head = read_head(package.len() as u64, from_memory(&package))?;
            Ok::<_, PackError>(Keyring::default().maker(Kind::Package, &head.sum, &head.signatures))
        };
        let (anna, eve) = ([7; 32], [9; 32]);
        assert_eq!(maker(&[anna], None), Ok(Ok(Maker::Unknown { key: public_key(&anna) })));
        assert_eq!(maker(&[eve, anna], None), Ok(Ok(Maker::Unknown { key: public_key(&eve) })));
        for damage in [Damage::WrongSignature, Damage::ForAnUpdate] {
            assert_eq!(maker(&[anna, eve], Some(damage)), Ok(Err(WrongSignature)));
        }
        assert!(matches!(maker(&[anna], Some(Damage::Longer)), Err(PackError::Length { .. })));
        // What the scenarios say of the two.
        assert_eq!(fingerprint(&public_key(&anna)), "fe81 2c12 f3ab 4ce6");
        assert_eq!(fingerprint(&public_key(&eve)), "dbc2 9825 1c51 321b");
    }
}
