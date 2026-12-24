//! Packages that somebody has signed, made of those that are on the volume anyway:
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
//! ```

use std::fs;
use std::path::Path;

use duffos_pack::sign::{block, sign, sign_package};
use duffos_pack::{Kind, PackError, from_memory, read_head};

use crate::image::AddedFile;
use crate::programs::names_in;
use crate::scenarios::Built;
use crate::{Paths, Result, signing};

use super::{Area, ScriptOptions, Words};

pub(super) const AREA: Area = Area {
    options: &[("signed-package", signed_package)],
    steps: &[],
    check_options: |options| match options.packages.is_empty() || !options.disk.keep_image {
        true => Ok(()),
        false => Err("option signed-package needs a new disk image, not the one option keep-image keeps".into()),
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

/// A package that is made before the machine starts.
#[derive(Debug)]
pub struct SignedPackage {
    /// Where the one that is signed is on the volume.
    sample: Vec<String>,
    signers: Vec<Signer>,
    /// Where the signed one goes.
    volume_path: Vec<String>,
    damage: Option<Damage>,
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
    options.packages.push(SignedPackage {
        sample: names_in(words.text(0)?)?,
        signers: words.text(1)?.split('+').map(|signer| named(&SIGNERS, signer)).collect::<Result<_>>()?,
        volume_path: names_in(words.text(2)?)?,
        damage: words.words.get(3).map(|damage| named(&DAMAGES, damage)).transpose()?,
    });
    Ok(())
}

/// Makes the packages in the folder of the machine, for its volume.
pub(super) fn make(packages: &[SignedPackage], paths: &Paths, folder: &Path, built: &Built) -> Result<Vec<AddedFile>> {
    let mut made = Vec::new();
    for (number, package) in packages.iter().enumerate() {
        let sample = built.program_at(&package.sample);
        let sample = sample.ok_or_else(|| format!("no program is on the volume as /{}", package.sample.join("/")))?;
        let mut secrets = Vec::new();
        for signer in &package.signers {
            secrets.push(match signer {
                Signer::TestMaker => *signing::open_key(&paths.root.join(TEST_MAKER))?.0,
                Signer::Unknown(byte) => [*byte; 32],
            });
        }
        let signed = package_of(&fs::read(sample)?, &secrets, package.damage)
            .map_err(|error| format!("/{} cannot be signed: {error}", package.sample.join("/")))?;
        let file = folder.join(format!("signed-{number}.duff"));
        fs::write(&file, signed)?;
        made.push(AddedFile { file, volume_path: package.volume_path.clone() });
    }
    Ok(made)
}

/// The package signed with these keys, and what is wrong done to it.
fn package_of(sample: &[u8], secrets: &[[u8; 32]], damage: Option<Damage>) -> std::result::Result<Vec<u8>, PackError> {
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
    use duffos_pack::keys::{Keyring, WrongSignature};
    use duffos_pack::sign::{Maker, fingerprint, public_key};
    use duffos_pack::{Description, build};

    use super::*;
    use crate::script::options_of;

    #[test]
    fn a_script_says_who_has_signed_a_package() {
        let options = options_of(
            "option signed-package /samples/a.duff test-maker /Home/a.duff\n\
             option signed-package /samples/a.duff eve+test-maker /Home/b.duff for-an-update\n",
        )
        .unwrap();
        let [first, second] = options.packages.as_slice() else { panic!("{:?}", options.packages) };
        assert_eq!((first.signers.as_slice(), first.damage), (&[Signer::TestMaker][..], None));
        assert_eq!(second.signers, [Signer::Unknown(9), Signer::TestMaker]);
        assert_eq!((second.damage, second.volume_path.join("/")), (Some(Damage::ForAnUpdate), "Home/b.duff".into()));
        for wrong in ["", "/a.duff", "/a.duff eve", "/a.duff bruno /b.duff", "/a.duff eve+ /b.duff", "/a.duff eve /b.duff old"] {
            assert!(options_of(&format!("option signed-package {wrong}")).is_err(), "{wrong}");
        }
        assert!(options_of("option keep-image\noption signed-package /a.duff eve /b.duff").is_err());
    }

    #[test]
    fn a_package_is_signed_or_wrong_as_the_script_wants_it() {
        let description = Description {
            id: "clock".into(),
            name: "Clock".into(),
            version: "1.0.0".into(),
            program: "clock.app".into(),
            about: String::new(),
        };
        let sample = build(&description, &[("clock.app", b"the program")]).unwrap();
        let maker = |secrets: &[[u8; 32]], damage| {
            let package = package_of(&sample, secrets, damage).unwrap();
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
