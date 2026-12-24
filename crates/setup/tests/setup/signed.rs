//! A system whose boot files are signed for Secure Boot, and what the plan says about it.

use duffos_boot::secure::SecureBoot;
use duffos_boot::{signature, volume};
use duffos_pack::{SUMS_FILE, Sums};
use duffos_setup::{CERTIFICATE_FILE, KERNEL_FILE, Load, MANAGER_FILE, Way, Wish, plan, survey, version_file};

use super::disk::{Contents, Lost, Recorder, each_cut};
use super::repairs::{change, repair};
use super::systems::*;

/// A program signed by `sbsign`, and the certificate it is signed with.
const PROGRAM: &[u8] = include_bytes!("../../../../tests/secure-boot/small-signed.efi");
const CERTIFICATE: &[u8] = include_bytes!("../../../../tests/secure-boot/test.cer");
const NAME: &str = "DuffOS TEST KEY, everybody has it";

/// A system to install from whose boot files are signed.
fn signed() -> Medium {
    let mut medium = Medium::new(VERSION);
    let programs = [(KERNEL_FILE, "the kernel"), (MANAGER_FILE, "the boot manager")];
    for (name, what) in programs {
        medium.files.insert(version_file(VERSION, name), [PROGRAM, what.as_bytes()].concat());
    }
    medium.files.insert(version_file(VERSION, CERTIFICATE_FILE), CERTIFICATE.into());
    let mut sums = Sums::default();
    for name in [KERNEL_FILE, MANAGER_FILE, CERTIFICATE_FILE] {
        sums.add(name, &medium.files[&version_file(VERSION, name)]);
    }
    medium.files.insert(version_file(VERSION, SUMS_FILE), sums.text().into_bytes());
    medium
}

/// What the plan says about Secure Boot.
fn told(disk: &Contents, way: Way, load: Option<&Load>, secure_boot: SecureBoot) -> Vec<String> {
    let plan = plan(&look_at(disk), &Wish { secure_boot, ..wish(way) }, load, &fat()).unwrap();
    plan.in_words().iter().map(|said| said.to_string()).filter(|words| words.contains("Secure Boot")).collect()
}

#[test]
fn the_plan_says_what_secure_boot_means_for_what_is_installed() {
    use SecureBoot::{NotOffered, Off, On, SetupMode};
    let disk = Contents::new(GIB, 512);
    let by_nobody = Medium::new(VERSION).load(false);
    let by_somebody = signed().load(false);
    assert_eq!((by_nobody.signer.as_deref(), by_somebody.signer.as_deref()), (None, Some(NAME)));
    let has_to_stay_off = "Secure Boot has to stay off, because nobody has signed the files that start DuffOS.";
    let off = format!("Secure Boot is off. If you turn it on, DuffOS starts only if the firmware knows the certificate \"{NAME}\".");
    let on = format!("Secure Boot is on, and the files that start DuffOS are signed with the key \"{NAME}\".");
    let refused = "Secure Boot is on, and nobody has signed the files that start DuffOS: \
                   the computer refuses to start them until you turn Secure Boot off.";
    for (load, state, words) in [
        (&by_nobody, NotOffered, None),
        (&by_somebody, NotOffered, None),
        (&by_nobody, Off, Some(has_to_stay_off)),
        (&by_nobody, SetupMode, Some(has_to_stay_off)),
        (&by_somebody, Off, Some(&*off)),
        (&by_somebody, SetupMode, Some(&*off)),
        (&by_nobody, On, Some(refused)),
        (&by_somebody, On, Some(&*on)),
    ] {
        assert_eq!(told(&disk, Way::Erase, Some(load), state), Vec::from_iter(words), "{state:?}");
    }

    // Files that come from the disk itself are looked at when they are written.
    let mut medium = signed();
    let installing = plan(&look_at(&disk), &wish(Way::Erase), Some(&by_somebody), &fat()).unwrap();
    let mut disk = installed(&disk, &installing, &mut medium, &mut Firmware::default());
    change(&mut disk, 1, |efi| efi.remove(volume::BOOT_MANAGER).unwrap());
    let alone = "Secure Boot is on: the computer starts this DuffOS only if it is signed with a key that the firmware knows.";
    assert_eq!(told(&disk, Way::Repair(2), None, On), [alone]);
    assert_eq!(told(&disk, Way::Repair(2), None, Off), [""; 0]);
    assert_eq!(told(&disk, Way::Repair(2), Some(&by_nobody), On), [refused]);
}

/// Nobody can say that a firmware starts both programs if they are signed by two.
#[test]
fn both_programs_have_to_be_signed_with_one_key() {
    let mut medium = signed();
    medium.files.remove(&version_file(VERSION, SUMS_FILE));
    let manager = version_file(VERSION, MANAGER_FILE);
    let good = medium.files[&manager].clone();
    // A letter of the name in the certificate. It stands there twice, as whoever has made the
    // certificate and as whose it is; the signature refers to the first.
    let mut by_another = good.clone();
    let name = good.windows(8).enumerate().filter(|(_, word)| *word == b"TEST KEY").nth(1).unwrap().0;
    by_another[name] ^= 0x20;
    assert_eq!(signature::signer_in(&by_another).unwrap().name.as_deref(), Some("DuffOS tEST KEY, everybody has it"));
    for (contents, signer) in [(good, Some(NAME)), (by_another, None), (super::systems::manager(VERSION), None)] {
        medium.files.insert(manager.clone(), contents);
        assert_eq!(medium.load(false).signer.as_deref(), signer);
    }
}

/// The certificate on the EFI partition of a disk.
fn certificate(disk: &Contents) -> Option<Vec<u8>> {
    files_by_fatfs(disk, 1).remove("/efi/duffos/duffos.cer")
}

/// The certificate goes where the setup of a firmware can read it, and does not stay
/// beside files that are not signed with it.
#[test]
fn the_certificate_goes_along_with_what_it_belongs_to() {
    let empty = Contents::new(GIB, 512);
    let mut medium = signed();
    let load = medium.load(false);
    let first = plan(&look_at(&empty), &wish(Way::Erase), Some(&load), &fat()).unwrap();
    let mut firmware = Firmware::default();
    let disk = installed(&empty, &first, &mut medium, &mut firmware);
    assert_eq!(certificate(&disk).as_deref(), Some(CERTIFICATE));
    assert_eq!(start(&disk, Some(&firmware)), Ok(VERSION.into()));
    assert!(signature::CERTIFICATE.eq_ignore_ascii_case("/EFI/DUFFOS/duffos.cer"));

    let mut plain = Medium::new(VERSION);
    let again = plan(&look_at(&disk), &wish(Way::Repair(2)), Some(&plain.load(false)), &fat()).unwrap();
    let disk = installed(&disk, &again, &mut plain, &mut firmware);
    assert_eq!(certificate(&disk), None);
    assert_eq!(start(&disk, Some(&firmware)), Ok(VERSION.into()));
}

/// The certificate comes before the boot manager that it belongs to, and goes before one
/// that it does not belong to: whenever the power goes, a new boot manager lies beside its
/// own certificate, or beside none if nobody has signed it.
#[test]
fn a_power_cut_while_signed_files_take_the_place_of_others() {
    const IN_PLACE: [&str; 2] = ["/efi/duffos/bootmgr.efi", "/efi/duffos/duffos.cer"];
    let mut firmware = Firmware::default();
    let (mut plain, mut signed) = (Medium::new(VERSION), signed());
    let empty = Contents::new(GIB, 512);
    let first = plan(&look_at(&empty), &wish(Way::Erase), Some(&plain.load(false)), &fat()).unwrap();
    let mut disk = installed(&empty, &first, &mut plain, &mut firmware);
    for medium in [&mut signed, &mut plain] {
        let load = medium.load(false);
        let wanted = [MANAGER_FILE, CERTIFICATE_FILE].map(|name| medium.files.get(&version_file(VERSION, name)).cloned());
        let before = files_by_fatfs(&disk, 1).remove(IN_PLACE[0]);
        assert_ne!(before, wanted[0]);
        let mut recorder = Recorder::new(disk.clone());
        install_on(&mut recorder, &repair(&disk, 2, Some(&load)).unwrap(), medium, &mut firmware).unwrap();
        let mut cuts = [0, 0];
        each_cut(&disk, &recorder.events, &[Lost::Nothing, Lost::Everything, Lost::Last], |event, lost, cut| {
            let files = files_by_fatfs(&cut, 1);
            let found = IN_PLACE.map(|path| files.get(path).cloned());
            let is_new = found[0] == wanted[0];
            assert!(is_new || found[0] == before, "{event} {lost:?}");
            assert!(!is_new || found[1] == wanted[1], "{event} {lost:?}");
            cuts[usize::from(is_new)] += 1;
            if cuts.iter().sum::<usize>() % 23 == 0 {
                let mut firmware = firmware.clone();
                let after = installed(&cut, &repair(&cut, 2, Some(&load)).unwrap(), &mut medium.clone(), &mut firmware);
                assert_eq!(start(&after, Some(&firmware)), Ok(VERSION.into()), "{event} {lost:?}");
                assert_eq!(certificate(&after), wanted[1], "{event} {lost:?}");
            }
        });
        assert!(cuts[0] > 50 && cuts[1] > 5, "{cuts:?}");
        disk = recorder.contents;
        assert_eq!(certificate(&disk), wanted[1]);
    }
}

#[test]
fn a_certificate_that_the_list_names_has_to_be_there() {
    let file = version_file(VERSION, CERTIFICATE_FILE);
    let why = |medium: &mut Medium| english(&survey(medium, VERSION, false).unwrap_err());
    let mut medium = signed();
    medium.files.get_mut(&file).unwrap()[100] ^= 1;
    assert_eq!(why(&mut medium), format!("{file} is damaged"));
    medium.files.remove(&file);
    assert!(why(&mut medium).starts_with(&format!("{file} cannot be read: ")));

    // One that it does not name is of no account: it is left from files that were signed,
    // and that others have taken the place of.
    let mut medium = signed();
    for name in [KERNEL_FILE, MANAGER_FILE] {
        medium.files.insert(version_file(VERSION, name), Medium::new(VERSION).files[&version_file(VERSION, name)].clone());
    }
    let mut sums = Sums::default();
    for name in [KERNEL_FILE, MANAGER_FILE] {
        sums.add(name, &medium.files[&version_file(VERSION, name)]);
    }
    medium.files.insert(version_file(VERSION, SUMS_FILE), sums.text().into_bytes());
    assert_eq!(medium.load(false).signer, None);
}
