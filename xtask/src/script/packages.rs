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
//! option package-that-needs <program> <guest> <needs>  the package of the program that is
//!                               there as <program>, with this line `needs` in it, as in
//!                               clock >= 2.1.0, system >= 0.6.0
//! option packages-of <program> <folder> <count> <needs>  so many packages of that program in a
//!                               folder, 1.duff, 2.duff and so on, each with a number behind
//!                               its id and its name (peek-1, Peek 1): for a catalogue with
//!                               many programs. None of them can be installed, for the
//!                               program itself says what it is called
//! option update-file <makers> <guest> [<features> [wrong-signature]]  an update of the system
//!                               to a later version (<version>.1), as `cargo xtask
//!                               update-file` makes it, signed by these makers, or by
//!                               nobody. Its kernel is built with the feature next-version
//!                               and those named here. With wrong-signature a bit of the
//!                               last signature is another one
//! ```
//!
//! What is made goes to the web server of the lab if <guest> is `lab:/duffos/clock.duff`: it
//! is there as `/duffos/clock.duff` then, for a `lab catalogue` (`script/network.rs`) or to be
//! fetched as it is. A package that is signed by `nobody` is the sample as it is.

use std::fs;
use std::path::Path;

use duffos_pack::needs::Need;
use duffos_pack::sign::{block, sign, sign_package, sign_update};
use duffos_pack::{Description, Kind, PackError, build, from_memory, host, read_head, system};

use crate::image::AddedFile;
use crate::programs::names_in;
use crate::scenarios::{Built, Wanted};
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    Damage(Damage),
    /// The program in it has so many bytes more.
    Build(usize),
}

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
}

/// What it is made of, and how. A sample is the place on the volume of what is there.
#[derive(Debug)]
enum How {
    /// The package that is there, signed, or one that is made of the program that is there.
    Signed { sample: Vec<String>, signers: Vec<Signer>, change: Option<Change> },
    /// The program that is there, packed as one that needs this, and with this number behind
    /// its id and its name.
    Needs { sample: Vec<String>, needs: Vec<Need>, number: Option<u32> },
    /// The system with a kernel of these features.
    Update { features: String, signers: Vec<Signer>, is_wrong: bool },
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
    let change = |word: &String| match word.strip_prefix("build-") {
        Some(bytes) => Result::Ok(Change::Build(bytes.parse()?)),
        None => Ok(Change::Damage(named(&DAMAGES, word)?)),
    };
    let sample = names_in(words.text(0)?)?;
    let change = words.words.get(3).map(change).transpose()?;
    if matches!(change, Some(Change::Build(_))) && !is_a_program(&sample) {
        return Err("build-<n> is for a program (.app) that a package is made of".into());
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
    options.packages.push(PackageToMake {
        place: Place::parse(words.text(1)?)?,
        how: How::Update {
            features: format!("{NEXT_VERSION}{}", more.unwrap_or_default()),
            signers: signers(words.text(0)?)?,
            is_wrong: match words.words.get(3).map(String::as_str) {
                None => false,
                Some("wrong-signature") => true,
                Some(other) => return Err(format!("an update cannot have {other:?}, only wrong-signature").into()),
            },
        },
    });
    Ok(())
}

/// The makers that a word names.
fn signers(word: &str) -> Result<Vec<Signer>> {
    if word == "nobody" {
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
            if let Some(Change::Build(more)) = *change {
                bytes.resize(bytes.len() + more, 0);
            }
            if is_a_program(place) {
                bytes = packed(&bytes, &[], None)?;
            }
            let damage = if let Some(Change::Damage(damage)) = *change { Some(damage) } else { None };
            Ok(signed(&bytes, &secrets(signers, paths)?, damage).map_err(|error| error.to_string())?)
        }
        How::Needs { sample: place, needs, number } => packed(&sample(place)?, needs, *number),
        How::Update { features, signers, is_wrong } => {
            let update = built.update_file(Wanted { features: Some(features), ..wanted })?;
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
        for wrong in ["", "/a.duff", "/a.duff eve", "/a.duff bruno /b.duff", "/a.duff eve+ /b.duff", "/a.duff eve /b.duff old", "/a.app eve /b.duff build-x"] {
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
             option update-file eve+test-maker /Home/c.dsu test-mirror wrong-signature\n",
        )
        .unwrap();
        let made: Vec<String> = options.packages.iter().map(|package| format!("{:?}", package.how)).collect();
        assert_eq!(
            made,
            [
                "Update { features: \"next-version\", signers: [TestMaker], is_wrong: false }",
                "Update { features: \"next-version,test-mirror,start-windows\", signers: [], is_wrong: false }",
                "Update { features: \"next-version,test-mirror\", signers: [Unknown(9), TestMaker], is_wrong: true }"
            ]
        );
        assert_eq!(options.packages[1].update(), Some("next-version,test-mirror,start-windows"));
        for wrong in ["", "test-maker", "bruno /a.dsu", "eve /a.dsu test-mirror longer"] {
            assert!(options_of(&format!("option update-file {wrong}")).is_err(), "{wrong}");
        }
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
