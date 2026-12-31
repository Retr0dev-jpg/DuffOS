//! Tests of updates: made, read, and taken on a volume in memory, where the power goes at
//! every step and every change fails once.

use duffos_lang::ENGLISH;

use super::*;
use crate::install::tests::{Fake, State};
use crate::keys::OF_TESTS;
use crate::sign::{Signature, block, fingerprint, public_key, sign, sign_package, sign_update};
use crate::versions;

const RUNS: &str = "0.7.0";
const NEW: &str = "/System/Versions/0.8.0";
/// The secret half of the key of the tests, as it stands in `tests/keys/test-maker.key`.
const TESTS: [u8; 32] = [
    0x1e, 0x68, 0xf4, 0xdb, 0x72, 0xc3, 0x98, 0x34, 0x0b, 0xfd, 0xa8, 0xb0, 0xc1, 0x1b, 0x0e, 0xc2, 0xc2, 0x47, 0x2d, 0xea, 0xb2,
    0x3c, 0xad, 0x59, 0x10, 0xd9, 0x02, 0xb6, 0x07, 0x36, 0x03, 0x44,
];
const EVE: [u8; 32] = [9; 32];

fn description() -> Description {
    Description { version: "0.8.0".into(), from: "0.7.0".into(), date: "2027-01-15".into(), about: "Two monitors.".into() }
}

/// Bytes that fill more than one piece of copying.
fn kernel() -> Vec<u8> {
    (0..crate::install::PIECE_BYTES + 5000).map(|index| (index % 251) as u8).collect()
}

/// The files of a version, by their names in its folder.
fn files(version: &str) -> Vec<(String, Vec<u8>)> {
    let mut files = vec![
        (KERNEL_FILE.into(), kernel()),
        (MANAGER_FILE.into(), b"the boot manager".to_vec()),
        ("Apps/desktop.app".into(), b"a desktop".to_vec()),
        ("Languages/it/common.txt".into(), b"".to_vec()),
    ];
    files.extend(FOLDERS.map(|folder| (format!("{folder}/{VERSION_FILE}"), version_text(version).into_bytes())));
    files
}

fn made(description: &Description, files: &[(String, Vec<u8>)]) -> Result<Vec<u8>, Refusal> {
    let files: Vec<(&str, &[u8])> = files.iter().map(|(name, bytes)| (name.as_str(), bytes.as_slice())).collect();
    build(description, &files)
}

/// An update that is as it has to be, signed by the maker of the tests.
fn update() -> Vec<u8> {
    sign_update(&made(&description(), &files("0.8.0")).unwrap(), &TESTS).unwrap()
}

/// An update whose description is this text, whatever that says.
fn saying(description: &str) -> Vec<u8> {
    let files = files("0.8.0");
    let listed: Vec<_> = files.iter().map(|(name, bytes)| (name.as_str(), bytes.len() as u64, Sha256::of(bytes))).collect();
    let mut update = head(description, &listed);
    update.extend(files.into_iter().flat_map(|(_, bytes)| bytes));
    update
}

/// A volume with a file of the user, and with the folders of the version that runs.
fn volume() -> Fake {
    let mut fake = Fake::new();
    fake.create_dir("/System/Apps").unwrap();
    fake.write("/System/Apps/version.txt", b"0.7.0\n", false).unwrap();
    fake.write("/Home/letter.txt", b"Dear Bruno", false).unwrap();
    fake
}

fn checked_with(fake: &mut Fake, keys: &Keyring, update: &[u8]) -> Result<Update, Refusal> {
    let known = known(keys, RUNS, update.len() as u64, from_memory(update))?;
    let refused = |halt| match halt {
        Halt::Failed(refusal) => refusal,
        Halt::Stopped => panic!("nobody has stopped it"),
    };
    let checked = Updater::new(fake).check(known, |_, _| true).map_err(refused)?;
    check_files(&checked.head, from_memory(update), |_, _| true).map_err(refused)?;
    Ok(checked)
}

/// What a test build says.
fn checked(fake: &mut Fake, update: &[u8]) -> Result<Update, Refusal> {
    checked_with(fake, &Keyring::of_the_system(true), update)
}

fn refused(update: &[u8]) -> String {
    let mut fake = volume();
    let before = fake.state();
    let refusal = checked(&mut fake, update).unwrap_err().to_string();
    assert_eq!(fake.state(), before, "{refusal}");
    refusal
}

/// Why an update was not written, by nobody's will.
fn why(halt: Halt<Failure>) -> String {
    match halt {
        Halt::Failed(failure) => failure.to_string(),
        Halt::Stopped => panic!("nobody has stopped it"),
    }
}

fn take(fake: &mut Fake, update: &[u8]) -> Result<(), String> {
    let checked = checked(fake, update).map_err(|refusal| refusal.to_string())?;
    Updater::new(fake).write(&checked, from_memory(update), |_, _, _| true).map_err(why)
}

/// Whether the version is in its place, whole. If the folder is there, it has to be.
fn is_whole(fake: &Fake, when: &str) -> bool {
    let files = files("0.8.0");
    let found = files.iter().filter(|(name, bytes)| fake.file(&format!("{NEW}/{name}")) == Some(bytes)).count();
    let list = fake.file(&format!("{NEW}/{SUMS_FILE}")).and_then(Sums::parse);
    let is_whole = found == files.len() && list.is_some_and(|sums| sums.of(KERNEL_FILE) == Some(&Sha256::of(&kernel())));
    let has_folder = versions::list(&mut fake.clone()).unwrap().contains(&String::from("0.8.0"));
    assert_eq!(is_whole, has_folder, "{when}: {found} of {} files", files.len());
    is_whole
}

#[test]
fn an_update_comes_out_as_it_went_in() {
    let update = update();
    let head = read_head(update.len() as u64, from_memory(&update)).unwrap();
    assert_eq!(head.description, description());
    assert_eq!(head.files.iter().map(|file| file.name.clone()).collect::<Vec<_>>(), files("0.8.0").into_iter().map(|(name, _)| name).collect::<Vec<_>>());
    assert_eq!(head.bytes, files("0.8.0").iter().map(|(_, bytes)| bytes.len() as u64).sum::<u64>());
    assert_eq!(head.signatures.len(), 1);
    let mut told = Vec::new();
    check_files(&head, from_memory(&update), |name, bytes| {
        told.push((name.to_string(), bytes));
        true
    })
    .unwrap();
    // The kernel is read in two pieces, and nothing of the file that is empty.
    assert_eq!((told.len(), &told[2]), (head.files.len(), &(MANAGER_FILE.to_string(), head.files[0].size)));
    // Without a word about it there is no such line.
    let silent = Description { about: String::new(), ..description() };
    assert_eq!(silent.text(), "version = 0.8.0\nfrom = 0.7.0\ndate = 2027-01-15\n");
    let silent_update = made(&silent, &files("0.8.0")).unwrap();
    assert_eq!(read_head(silent_update.len() as u64, from_memory(&silent_update)).unwrap().description, silent);
}

#[test]
fn an_update_is_no_package_and_a_package_no_update() {
    let update = update();
    assert!(has_signature(&update) && !crate::has_signature(&update));
    assert!(matches!(crate::read_head(update.len() as u64, from_memory(&update)), Err(PackError::NotAPackage(_))));
    assert!(sign_package(&update, &TESTS).is_err());
    let mut package = made(&description(), &files("0.8.0")).unwrap();
    package[..8].copy_from_slice(crate::SIGNATURE);
    assert_eq!(refused(&package), "it is no update of DuffOS");
    assert_eq!(refused(b"DUFFSYS"), "it is no update of DuffOS");
    assert_eq!(refused(b""), "it is no update of DuffOS");
    assert!(sign_update(&package, &TESTS).is_err());
}

#[test]
fn what_an_update_says_about_itself_is_held_against_rules() {
    let day = "date = 2027-01-15\n";
    for (text, why) in [
        ("version = 0.8.0\nfrom = 0.7.0\n".into(), "it does not name the version, the oldest one that can take it, and the day"),
        (format!("version = 0.8.0\n{day}"), "it does not name the version, the oldest one that can take it, and the day"),
        (format!("version = ../../Home\nfrom = 0.7.0\n{day}"), "the name of the version cannot be used"),
        (format!("version = ..\nfrom = 0.7.0\n{day}"), "the name of the version cannot be used"),
        (format!("version = 0.8.0.new\nfrom = 0.7.0\n{day}"), "the name of the version cannot be used"),
        (format!("version = 0.8.0.NEW\nfrom = 0.7.0\n{day}"), "the name of the version cannot be used"),
        (format!("version = 0.8.0\nfrom = a b\n{day}"), "the name of the version cannot be used"),
        (format!("version = 0.8.0\nversion = 0.9.0\nfrom = 0.7.0\n{day}"), "a key is there twice"),
        (format!("version = 0.8.0\nfrom = 0.7.0\n{day}why\n"), "a line of it is not \"key = value\""),
        (format!("version = 0.8.0\nfrom = 0.7.0\n{day}about = {}\n", "a".repeat(201)), "the line about it is too long, or not text"),
        (format!("version = 0.8.0\nfrom = 0.7.0\n{day}about = a\tb\n"), "the line about it is too long, or not text"),
    ] {
        assert_eq!(refused(&saying(&text)), format!("what it says about itself cannot be used: {why}"), "{text:?}");
    }
    for day in ["2027-1-15", "2027-13-01", "2027-00-01", "2027-01-32", "27-01-15", "2027-01-15 12:00", "2027/01/15", "+027-01-15", "2027-01"] {
        let text = format!("version = 0.8.0\nfrom = 0.7.0\ndate = {day}\n");
        assert!(refused(&saying(&text)).ends_with(": the day is not written like 2027-01-15"), "{day}");
    }
    // What a later version adds is passed over.
    let more = format!("version = 0.8.0\nfrom = 0.7.0\n{day}channel = test\n# a note\n");
    assert!(read_head(saying(&more).len() as u64, from_memory(&saying(&more))).is_ok());
}

#[test]
fn only_the_files_of_a_version_are_taken() {
    for name in [
        "../../Home/planted.txt",
        "Apps/../../../Home/planted.txt",
        "/Home/planted.txt",
        "Home/planted.txt",
        "contents.txt",
        "Apps",
        // On the volume this is the folder of the programs.
        "apps/planted.app",
        "KERNEL.EFI",
        "Certificates/planted.pem",
        "Apps/a/b/c/d.app",
        "Apps/a:b",
    ] {
        let mut files = files("0.8.0");
        files.push((name.into(), b"planted".to_vec()));
        assert_eq!(made(&description(), &files), Err(Refusal::Foreign(name.into())), "{name}");
        // The tools do not make such a file. Somebody else can.
        let listed: Vec<_> = files.iter().map(|(name, bytes)| (name.as_str(), bytes.len() as u64, Sha256::of(bytes))).collect();
        let mut update = head(&description().text(), &listed);
        update.extend(files.iter().flat_map(|(_, bytes)| bytes.clone()));
        assert_eq!(refused(&update), format!("it holds a file that belongs to no version of the system (\"{name}\")"));
    }
    // The same name twice.
    let mut twice = files("0.8.0");
    twice.push(("Apps/DESKTOP.app".into(), b"another".to_vec()));
    assert_eq!(made(&description(), &twice), Err(Refusal::Foreign("Apps/DESKTOP.app".into())));
}

/// A version that is signed for the firmware brings the certificate along, and the list
/// of its sums knows it.
#[test]
fn a_certificate_goes_along() {
    let mut files = files("0.8.0");
    files.push((versions::CERTIFICATE_FILE.into(), b"a certificate".to_vec()));
    let update = sign_update(&made(&description(), &files).unwrap(), &TESTS).unwrap();
    let mut fake = volume();
    take(&mut fake, &update).unwrap();
    assert!(is_whole(&fake, "with a certificate"));
    assert_eq!(fake.file(&format!("{NEW}/duffos.cer")), Some(&b"a certificate"[..]));
    let sums = Sums::parse(fake.file(&format!("{NEW}/{SUMS_FILE}")).unwrap()).unwrap();
    assert_eq!(sums.of("duffos.cer"), Some(&Sha256::of(b"a certificate")));
}

#[test]
fn a_version_without_one_of_its_parts_is_not_taken() {
    for (name, _) in files("0.8.0") {
        let mut files = files("0.8.0");
        files.retain(|(other, _)| *other != name);
        let missing = made(&description(), &files);
        match name.as_str() {
            "Apps/desktop.app" | "Languages/it/common.txt" => assert!(missing.is_ok()),
            _ => assert_eq!(missing, Err(Refusal::Missing(name))),
        }
    }
    // The programs of another version.
    let mut mixed = files("0.8.0");
    for (name, bytes) in &mut mixed {
        if name == "Apps/version.txt" {
            *bytes = b"0.7.0\n".to_vec();
        }
    }
    let refusal = made(&description(), &mixed).unwrap_err();
    assert_eq!(refusal.to_string(), "it does not hold the file Apps/version.txt, or that of another version");
}

#[test]
fn only_the_makers_of_the_system_may_update_it() {
    let unsigned = made(&description(), &files("0.8.0")).unwrap();
    assert_eq!(refused(&unsigned), "it is not signed, and an update is only taken from the makers of DuffOS");
    let by_eve = sign_update(&unsigned, &EVE).unwrap();
    assert_eq!(
        refused(&by_eve),
        "it was signed by somebody unknown (dbc2 9825 1c51 321b), and an update is only taken from the makers of DuffOS"
    );
    // Two signatures, one of which counts.
    assert!(checked(&mut volume(), &sign_update(&by_eve, &TESTS).unwrap()).is_ok());

    // Whom the user trusts makes programs.
    let mut keys = Keyring::of_the_system(true);
    let eve = public_key(&EVE);
    keys.add(&crate::keys::file_name(&eve), &crate::keys::file_text("Eve's programs", &eve)).unwrap();
    assert!(matches!(checked_with(&mut volume(), &keys, &by_eve), Err(Refusal::Stranger(Maker::Unknown { .. }))));

    // A signature for a package with the same sum is none for an update.
    let head = read_head(unsigned.len() as u64, from_memory(&unsigned)).unwrap();
    let for_a_package = sign(&TESTS, Kind::Package, &head.sum);
    assert_eq!(refused(&with_signatures(&unsigned, &[for_a_package])), "its signature is wrong: it was changed after it was signed, or it is damaged");
}

/// An unsigned update with these signatures, right or wrong.
fn with_signatures(unsigned: &[u8], signatures: &[Signature]) -> Vec<u8> {
    let signed = sign_update(unsigned, &TESTS).unwrap();
    let start = signed.len() - read_head(signed.len() as u64, from_memory(&signed)).unwrap().bytes as usize;
    let one = block(&[sign(&TESTS, Kind::System, &[0; 32])]).len();
    let mut update = signed[..start - one].to_vec();
    update.extend_from_slice(&block(signatures));
    update.extend_from_slice(&signed[start..]);
    update
}

/// An ordinary build takes no update but one of whoever makes DuffOS: not one that nobody has
/// signed, and not one with the key of the tests, which everybody has.
#[test]
fn an_ordinary_build_takes_no_update_of_anybody_else() {
    let keys = Keyring::of_the_system(false);
    let unsigned = made(&description(), &files("0.8.0")).unwrap();
    let refused = |update: &[u8]| checked_with(&mut volume(), &keys, update).unwrap_err().to_string();
    assert_eq!(refused(&unsigned), "it is not signed, and an update is only taken from the makers of DuffOS");
    for (update, key) in [(sign_update(&unsigned, &EVE).unwrap(), public_key(&EVE)), (update(), public_key(&TESTS))] {
        let who = format!("it was signed by somebody unknown ({})", fingerprint(&key));
        assert_eq!(refused(&update), format!("{who}, and an update is only taken from the makers of DuffOS"));
    }
    assert_eq!(OF_TESTS[0].key, public_key(&TESTS));
}

/// Whoever builds a DuffOS without a key in it has one that takes no update from anybody.
#[test]
fn a_build_without_a_key_takes_no_update() {
    let unsigned = made(&description(), &files("0.8.0")).unwrap();
    for update in [&unsigned, &sign_update(&unsigned, &EVE).unwrap(), &update()] {
        let refusal = checked_with(&mut volume(), &Keyring::default(), update).unwrap_err();
        assert_eq!(refusal.to_string(), "this DuffOS knows no maker of updates yet");
    }
}

#[test]
fn only_a_later_version_is_taken_and_only_by_one_that_can() {
    let with = |version: &str, from: &str| {
        let description = Description { version: version.into(), from: from.into(), ..description() };
        sign_update(&made(&description, &files(version)).unwrap(), &TESTS).unwrap()
    };
    assert_eq!(refused(&with("0.7.0", "0.6.0")), "it is DuffOS 0.7.0, which runs already");
    assert_eq!(refused(&with("0.7", "0.6.0")), "it is DuffOS 0.7, which runs already");
    assert_eq!(refused(&with("0.6.9", "0.6.0")), "it is DuffOS 0.6.9, which is older than the one that runs (0.7.0)");
    assert_eq!(refused(&with("0.7.0-beta", "0.6.0")), "it is DuffOS 0.7.0-beta, which is older than the one that runs (0.7.0)");
    assert_eq!(
        refused(&with("0.9.0", "0.7.1")),
        "only DuffOS 0.7.1 or later can take it, and this is 0.7.0; take one of the updates between them first"
    );
    for (version, from) in [("0.7.0.1", "0.7.0"), ("0.10.0", "0.6.0"), ("1.0.0-rc1", "0.7")] {
        assert!(checked(&mut volume(), &with(version, from)).is_ok(), "{version} from {from}");
    }
    // Two names that are one on the volume are one version, whichever would be the later.
    for (version, runs) in [("0.8.0-rc1", "0.8.0-RC1"), ("0.8.0-RC1", "0.8.0-rc1")] {
        let update = with(version, "0.7.0");
        let keys = Keyring::of_the_system(true);
        let refusal = known(&keys, runs, update.len() as u64, from_memory(&update)).unwrap_err();
        assert_eq!(refusal, Refusal::Same(version.into()));
    }
}

#[test]
fn a_changed_byte_anywhere_is_noticed() {
    let update = update();
    let whole = update.len();
    // Every byte of the head and of the signature, and some of the files.
    let head = whole - read_head(whole as u64, from_memory(&update)).unwrap().bytes as usize;
    for at in (0..head).chain((head..whole).step_by(997)).chain([whole - 1]) {
        let mut changed = update.clone();
        changed[at] ^= 0x04;
        assert!(checked(&mut volume(), &changed).is_err(), "byte {at}");
    }
    for len in (0..head).step_by(7).chain([head, whole - 1]) {
        assert!(checked(&mut volume(), &update[..len]).is_err(), "cut after {len}");
    }
    let longer = [&update[..], b"!"].concat();
    assert!(refused(&longer).starts_with("it is damaged: by what it says of itself it is "));
    let mut changed = update.clone();
    changed[head + 7] ^= 1;
    assert_eq!(refused(&changed), "it is damaged: the file kernel.efi in it does not have the sum that is written for it");
    changed = update.clone();
    changed[8] = 9;
    assert_eq!(refused(&changed), "it is an update in version 9 of the format, and this system reads version 2");
}

#[test]
fn an_update_is_taken_whole() {
    let (mut fake, update) = (volume(), update());
    let before = fake.state();
    let checked = checked(&mut fake, &update).unwrap();
    assert_eq!((fake.state(), checked.is_there), (before.clone(), false));
    let mut told = Vec::new();
    Updater::new(&mut fake).write(&checked, from_memory(&update), |stage, name, bytes| {
        told.push((stage, name.to_string(), bytes));
        true
    }).unwrap();
    assert!(is_whole(&fake, "taken"));
    assert_eq!(told[0], (Stage::Writing, KERNEL_FILE.into(), 0));
    let first_checked = told.iter().position(|(stage, ..)| *stage == Stage::Checking).unwrap();
    assert_eq!(told[first_checked - 1].2, checked.head.bytes);
    assert_eq!(told[first_checked], (Stage::Checking, KERNEL_FILE.into(), 0));
    assert!(told[first_checked..].iter().all(|(stage, ..)| *stage == Stage::Checking));
    // Nothing else was touched.
    let (nodes, registry) = fake.state();
    let others: Vec<_> = nodes.into_iter().filter(|(path, _)| !path.starts_with("/system/versions")).collect();
    assert_eq!((others, registry), before);

    // A second time there is nothing to be written.
    let again = super::tests::checked(&mut fake, &update).unwrap();
    assert_eq!((again.is_there, again.needs_bytes), (true, 0));
    let changes = fake.changes;
    Updater::new(&mut fake).write(&again, from_memory(&update), |_, _, _| true).unwrap();
    assert_eq!(fake.changes, changes);
}

/// What is on the volume already is read when the update is checked, piece by piece, and whoever is
/// told of it can stop that each time.
#[test]
fn a_look_at_a_version_that_is_there_can_be_stopped() {
    let update = update();
    let known = || known(&Keyring::of_the_system(true), RUNS, update.len() as u64, from_memory(&update)).unwrap();
    // Without such a version there is nothing to be told.
    let mut empty = volume();
    assert!(!Updater::new(&mut empty).check(known(), |_, _| false).unwrap().is_there);

    let mut fake = volume();
    take(&mut fake, &update).unwrap();
    let before = fake.state();
    let mut told = Vec::new();
    for until in 0.. {
        told.clear();
        let checked = Updater::new(&mut fake).check(known(), |name, done| {
            told.push((name.to_string(), done));
            told.len() <= until
        });
        assert_eq!(fake.state(), before);
        match checked {
            Err(halt) => assert_eq!(halt, Halt::Stopped),
            Ok(checked) => {
                assert!(checked.is_there);
                break;
            }
        }
    }
    let kernel_piece = (String::from(KERNEL_FILE), crate::install::PIECE_BYTES as u64);
    assert_eq!(told[..2], [(KERNEL_FILE.into(), 0), kernel_piece]);
    let bytes = known().head.bytes;
    assert_eq!(told.last(), Some(&(SUMS_FILE.into(), bytes)));
    assert!(told.is_sorted_by_key(|(_, done)| *done));

    // A file that goes on behind its end is another one, and so is one that ends too early.
    let path = format!("{NEW}/{KERNEL_FILE}");
    for change in [kernel()[1..].to_vec(), [kernel(), vec![0]].concat()] {
        let mut other = fake.clone();
        other.write(&path, &change, false).unwrap();
        assert!(!Updater::new(&mut other).check(known(), |_, _| true).unwrap().is_there);
    }
}

/// The version lay there when the update was checked, and the system has removed it since,
/// or a part of it: it had failed at its first start, and the one after that was good.
#[test]
fn a_version_that_goes_after_the_check_is_written_all_the_same() {
    let update = update();
    let mut before = volume();
    take(&mut before, &update).unwrap();
    let checked = checked(&mut before, &update).unwrap();
    assert!(checked.is_there);
    let gone = |fake: &mut Fake| versions::remove(fake, "0.8.0").unwrap();
    let begun = |fake: &mut Fake| fake.remove(&format!("{NEW}/Apps/version.txt")).unwrap();
    for (name, removed) in [("gone", &gone as &dyn Fn(&mut Fake)), ("begun", &begun)] {
        let mut fake = before.clone();
        removed(&mut fake);
        Updater::new(&mut fake).write(&checked, from_memory(&update), |_, _, _| true).unwrap();
        assert!(is_whole(&fake, name), "{name}");
    }
}

/// Volumes on which an update is taken: a new one, one with rubbish of an update that was
/// cut off, and one on which the version lies already and is damaged.
fn volumes() -> Vec<(&'static str, Fake)> {
    let mut rubbish = volume();
    for folder in [VERSIONS, "/System/Versions/0.8.0.new", "/System/Versions/0.8.0.new/Apps"] {
        rubbish.create_dir(folder).unwrap();
    }
    rubbish.write("/System/Versions/0.8.0.new/Apps/desktop.app", b"half", false).unwrap();
    let mut damaged = volume();
    take(&mut damaged, &update()).unwrap();
    damaged.write(&format!("{NEW}/Apps/desktop.app"), b"another", false).unwrap();
    vec![("new", volume()), ("rubbish", rubbish), ("damaged", damaged)]
}

/// Everything but the folder of versions.
fn elsewhere(fake: &Fake) -> State {
    let (mut nodes, registry) = fake.state();
    nodes.retain(|(path, _)| !path.starts_with("/system/versions"));
    (nodes, registry)
}

#[test]
fn the_power_goes_at_every_step() {
    let update = update();
    for (name, before) in volumes() {
        let mut after = before.clone();
        take(&mut after, &update).unwrap();
        let steps = after.steps - before.steps;
        let (mut nothing, mut whole) = (0, 0);
        for cut in 0..=steps {
            let when = format!("{name}, cut after {cut} of {steps} steps");
            let mut fake = before.clone();
            fake.cut = Some(before.steps + cut);
            let taken = take(&mut fake, &update);
            fake.cut = None;
            // The next start.
            versions::remove_unfinished(&mut fake).unwrap();
            assert_eq!(elsewhere(&fake), elsewhere(&before), "{when}");
            let is_old = name == "damaged" && fake.file(&format!("{NEW}/Apps/desktop.app")) == Some(b"another");
            if is_old {
                nothing += 1;
            } else if is_whole(&fake, &when) {
                whole += 1;
            } else {
                nothing += 1;
            }
            assert!(taken.is_err() || (!is_old && is_whole(&fake, &when)), "{when}");
            // Taken again it works.
            take(&mut fake, &update).unwrap_or_else(|why| panic!("{when}: {why}"));
            assert!(is_whole(&fake, &when), "{when}");
        }
        assert!(nothing > 30 && whole >= 2, "{name}: {nothing} times nothing, {whole} times whole");
    }
}

/// A disk may bring to the medium in another order what it was told. So it is waited for
/// before anything gets a name, and before a name goes to something else.
#[test]
fn nothing_gets_its_name_before_the_disk_has_what_lies_in_it() {
    for (name, mut fake) in volumes() {
        let before = fake.changes;
        take(&mut fake, &update()).unwrap();
        let made = &fake.made[before..];
        let written = made.iter().rposition(|change| change.starts_with("write ")).unwrap();
        let named = made.iter().position(|change| *change == format!("rename {NEW}{UNFINISHED}")).unwrap();
        assert_eq!(made[written + 1], "sync", "{name}");
        assert_eq!((made[named - 1].as_str(), made[named + 1].as_str()), ("sync", "sync"), "{name}");
        let aside = made.iter().position(|change| *change == format!("rename {NEW}"));
        assert_eq!(aside, (name == "damaged").then(|| named - 2), "{name}");
        assert!(aside.is_none_or(|aside| aside > written + 1), "{name}");
    }
}

#[test]
fn a_volume_that_is_full_at_any_moment_stays_as_it_was() {
    let update = update();
    for (name, before) in volumes() {
        let mut after = before.clone();
        take(&mut after, &update).unwrap();
        let mut refused = 0;
        for index in before.changes..after.changes {
            let when = format!("{name}, change {}", after.made[index]);
            let mut fake = before.clone();
            fake.fail_change = Some(index);
            let taken = take(&mut fake, &update);
            fake.fail_change = None;
            assert_eq!(elsewhere(&fake), elsewhere(&before), "{when}");
            let is_old = name == "damaged" && fake.file(&format!("{NEW}/Apps/desktop.app")) == Some(b"another");
            let is_whole = !is_old && is_whole(&fake, &when);
            match taken {
                // Only rubbish could not be removed.
                Ok(()) => assert!(is_whole, "{when}"),
                Err(why) => {
                    assert_eq!(why, "the volume is full", "{when}");
                    refused += 1;
                    // What lay in the place lies there still.
                    assert!(is_whole || is_old == (name == "damaged"), "{when}");
                    let is_there = fake.find("/System/Versions/0.8.0.new").unwrap().is_some();
                    assert!(!is_there || name == "rubbish", "{when}: something was left");
                }
            }
            take(&mut fake, &update).unwrap_or_else(|why| panic!("{when}: {why}"));
            assert!(super::tests::is_whole(&fake, &when));
        }
        assert!(refused > 10, "{name}: {refused}");
    }
}

#[test]
fn too_little_room_is_known_before_anything_is_written() {
    let update = update();
    let needs = checked(&mut volume(), &update).unwrap().needs_bytes;
    let mut fake = volume();
    fake.free = needs;
    take(&mut fake, &update).unwrap();
    let mut fake = volume();
    let before = fake.state();
    fake.free = needs - 1;
    let why = take(&mut fake, &update).unwrap_err();
    let (needed, free) = (ENGLISH.size_needed(needs), ENGLISH.size_free(needs - 1));
    assert_eq!(why, format!("it needs {needed} on the volume, and {free} are free"));
    assert_eq!(fake.state(), before);
}

#[test]
fn a_disk_that_gives_back_something_else_is_noticed() {
    let update = update();
    for (name, _) in files("0.8.0").into_iter().filter(|(_, bytes)| !bytes.is_empty()).chain([(SUMS_FILE.into(), Vec::new())]) {
        let mut fake = volume();
        let path = format!("{NEW}{UNFINISHED}/{name}");
        fake.spoiled = Some(path.clone());
        let why = take(&mut fake, &update).unwrap_err();
        assert_eq!(why, format!("The disk gives back something else than was written ({path})"));
        assert_eq!(versions::list(&mut fake).unwrap(), [""; 0]);
        assert_eq!(fake.find(&format!("{NEW}{UNFINISHED}")), Ok(None));
    }
}

#[test]
fn a_file_that_changes_while_it_is_read_is_noticed() {
    let update = update();
    let mut fake = volume();
    let checked = checked(&mut fake, &update).unwrap();
    let mut other = update.clone();
    let last = other.len() - 1;
    other[last] ^= 1;
    let changed = Updater::new(&mut fake).write(&checked, from_memory(&other), |_, _, _| true).unwrap_err();
    assert_eq!(why(changed), "The update changed while it was read (Fonts/version.txt)");
    let shorter = Updater::new(&mut fake).write(&checked, from_memory(&update[..last]), |_, _, _| true).unwrap_err();
    assert_eq!(why(shorter), "The update could not be read to its end");
    assert_eq!(versions::list(&mut fake).unwrap(), [""; 0]);
}

/// Whoever is told how far it is can stop it each time, and then it is as if nobody had
/// begun.
#[test]
fn it_can_be_stopped_until_the_version_gets_its_name() {
    let update = update();
    for (name, before) in volumes() {
        let mut fake = before.clone();
        let checked = checked(&mut fake, &update).unwrap();
        let mut times = 0;
        let mut whole = fake.clone();
        let mut write = |fake: &mut Fake, until: usize| {
            times = 0;
            Updater::new(fake).write(&checked, from_memory(&update), |_, _, _| {
                times += 1;
                times <= until
            })
        };
        write(&mut whole, usize::MAX).unwrap();
        assert!(is_whole(&whole, name));
        for until in 0.. {
            let mut fake = fake.clone();
            match write(&mut fake, until) {
                Ok(()) => {
                    assert!(until > 14, "{name}: it was asked {until} times only");
                    break;
                }
                Err(halt) => assert_eq!(halt, Halt::Stopped, "{name}, after {until}"),
            }
            assert_eq!(fake.find("/System/Versions/0.8.0.new"), Ok(None), "{name}, after {until}");
            assert_eq!(fake.find(NEW).unwrap().is_some(), name == "damaged", "{name}, after {until}");
            assert_eq!(elsewhere(&fake), elsewhere(&before), "{name}, after {until}");
            take(&mut fake, &update).unwrap_or_else(|why| panic!("{name}, after {until}: {why}"));
        }
        // It lay there, whole, and stays.
        let there = super::tests::checked(&mut whole, &update).unwrap();
        let halt = Updater::new(&mut whole).write(&there, from_memory(&update), |_, _, _| false).unwrap_err();
        assert!(there.is_there && halt == Halt::Stopped && is_whole(&whole, name));
    }

    let head = read_head(update.len() as u64, from_memory(&update)).unwrap();
    let mut told = Vec::new();
    // The kernel has two pieces, one file has none, and each of the others one.
    let pieces = 4 + FOLDERS.len();
    for until in 0..pieces + 2 {
        told.clear();
        let checked = check_files(&head, from_memory(&update), |name, done| {
            told.push((name.to_string(), done));
            told.len() <= until
        });
        assert_eq!(checked, if until < pieces { Err(Halt::Stopped) } else { Ok(()) }, "after {until}");
    }
    assert_eq!(told[..2], [(KERNEL_FILE.into(), 0), (KERNEL_FILE.into(), crate::install::PIECE_BYTES as u64)]);
    let last = told.last().unwrap().1;
    assert!(told.is_sorted_by_key(|(_, done)| *done) && last < head.bytes && last > head.bytes - 10, "{told:?}");
}

/// The version has its name, and whoever wanted it does not want it any more.
#[test]
fn what_was_brought_can_be_taken_back() {
    let update = update();
    let mut fake = volume();
    let checked = checked(&mut fake, &update).unwrap();
    Updater::new(&mut fake).write(&checked, from_memory(&update), |_, _, _| true).unwrap();
    let steps = fake.steps;
    let mut after = fake.clone();
    Updater::new(&mut after).take_back(&checked).unwrap();
    assert_eq!(versions::list(&mut after).unwrap(), [""; 0]);
    assert_eq!(after.find(&format!("{NEW}{UNFINISHED}")), Ok(None));
    // If the power goes meanwhile it is there, whole, or goes at the next start.
    for cut in steps..=after.steps {
        let mut fake = fake.clone();
        fake.cut = Some(cut);
        let _ = Updater::new(&mut fake).take_back(&checked);
        fake.cut = None;
        versions::remove_unfinished(&mut fake).unwrap();
        let is_there = is_whole(&fake, "taken back");
        assert!(is_there || fake.find(NEW) == Ok(None), "cut after {cut}");
    }
}
