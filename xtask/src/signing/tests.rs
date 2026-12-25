//! Tests of the keys and of what is signed with them.

use std::process;

use duffos_pack::{Description, build, from_memory, read_head};

use super::*;

/// A folder of its own for one test, which goes with it.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = env::temp_dir().join(format!("duffos-signing-{name}-{}", process::id()));
        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn test_key() -> PathBuf {
    root().join("tests/keys/test-maker.key")
}

fn package() -> Vec<u8> {
    let description = Description {
        id: "clock".into(),
        name: "Clock".into(),
        version: "1.0.0".into(),
        program: "clock.app".into(),
        about: String::new(),
        needs: Vec::new(),
    };
    build(&description, &[("clock.app", b"the program")]).unwrap()
}

#[test]
fn an_update_is_signed_as_an_update() {
    let folder = Folder::new("update");
    let file = folder.file("DuffOS-0.8.0.dsu");
    let description =
        system::Description { version: "0.8.0".into(), from: "0.7.0".into(), date: "2027-01-15".into(), about: String::new() };
    let mut files = vec![("kernel.efi", &b"a kernel"[..]), ("bootmgr.efi", b"a boot manager")];
    let folders = ["Apps/version.txt", "Libraries/version.txt", "Languages/version.txt", "Fonts/version.txt"];
    files.extend(folders.map(|name| (name, &b"0.8.0\n"[..])));
    let update = system::build(&description, &files).unwrap();
    fs::write(&file, &update).unwrap();
    let (secret, _) = open_key(&test_key()).unwrap();
    assert_eq!(sign_file(&file, &secret).unwrap(), file);
    let signed = fs::read(&file).unwrap();
    let head = system::read_head(signed.len() as u64, from_memory(&signed)).unwrap();
    let keys = Keyring::of_the_system(true);
    assert!(matches!(keys.maker(Kind::System, &head.sum, &head.signatures), Ok(Maker::Known { name, .. }) if name == "Test maker"));
    assert!(keys.maker(Kind::Package, &head.sum, &head.signatures).is_err());
    // A damaged one is not signed, and stays as it is.
    let mut damaged = update;
    let last = damaged.len() - 1;
    damaged[last] ^= 1;
    fs::write(&file, &damaged).unwrap();
    assert!(sign_file(&file, &secret).unwrap_err().to_string().contains("was not signed: it is damaged"));
    assert_eq!(fs::read(&file).unwrap(), damaged);
}

#[test]
fn a_new_key_is_in_its_file_and_opens_with_its_passphrase() {
    let folder = Folder::new("new");
    let file = folder.file("main.key");
    let passphrase = "ten little pangolins";
    let public = make_key(&file, passphrase).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.starts_with(&format!("DuffOS signing key 1\npublic = {}\npassphrase = argon2id m=65536 t=3 ", key_text(&public))));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }
    let kept = SigningFile::read(&text).unwrap();
    let memory = &mut memory(STRENGTH.memory_bytes());
    assert_eq!(public_key(&kept.open(passphrase.as_bytes(), memory).unwrap()), public);
    assert!(kept.open(b"eleven little pangolins", memory).is_err());
    // It is there already, and another one is another one.
    assert!(make_key(&file, passphrase).unwrap_err().to_string().contains("cannot write"));
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
    assert_ne!(make_key(&folder.file("spare.key"), passphrase).unwrap(), public);
    // One that is too short makes no file.
    let error = make_key(&folder.file("short.key"), "pangolins").unwrap_err();
    assert_eq!(error.to_string(), "a passphrase has 12 characters at least, and this one has 9");
    assert!(!folder.file("short.key").exists());
}

#[test]
fn a_key_is_not_made_where_it_would_be_published() {
    let refused = |file: &Path| check_place(&root(), file).unwrap_err().to_string();
    for inside in ["main.key", "tests/keys/main.key", "tests/../main.key"] {
        assert!(refused(&root().join(inside)).contains("would be in the repository"), "{inside}");
    }
    assert!(refused(&test_key()).contains("is there already"));
    let folder = Folder::new("place");
    assert!(check_place(&root(), &folder.file("main.key")).is_ok());
    assert!(refused(&folder.file("nowhere/main.key")).contains("is not there"));
    // Any other folder that Git keeps, also where `.git` is a file.
    fs::create_dir_all(folder.file("other/inner")).unwrap();
    fs::write(folder.file("other/.git"), "gitdir: elsewhere").unwrap();
    assert!(refused(&folder.file("other/inner/main.key")).contains("would be in the repository"));
    // A way around by a link.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(folder.file("other/inner"), folder.file("link")).unwrap();
        assert!(refused(&folder.file("link/main.key")).contains("would be in the repository"));
    }
}

#[test]
fn a_package_is_signed_where_it_lies() {
    let folder = Folder::new("package");
    let file = folder.file("clock-1.0.0.duff");
    fs::write(&file, package()).unwrap();
    sign(std::slice::from_ref(&file), Some(test_key())).unwrap();
    let signed = fs::read(&file).unwrap();
    let (secret, is_for_everybody) = open_key(&test_key()).unwrap();
    assert!(is_for_everybody);
    assert_eq!(signed, sign::sign_package(&package(), &secret).unwrap());
    let head = read_head(signed.len() as u64, from_memory(&signed)).unwrap();
    let maker = Keyring::of_the_system(true).maker(Kind::Package, &head.sum, &head.signatures).unwrap();
    assert_eq!(maker.to_string(), "Test maker");
    // Once more changes nothing, and nothing is left beside it.
    sign_file(&file, &secret).unwrap();
    assert_eq!(fs::read(&file).unwrap(), signed);
    assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 1);
    // A damaged one stays as it is.
    let mut damaged = signed.clone();
    *damaged.last_mut().unwrap() ^= 1;
    fs::write(&file, &damaged).unwrap();
    assert!(sign_file(&file, &secret).unwrap_err().to_string().contains("was not signed: it is damaged"));
    assert_eq!(fs::read(&file).unwrap(), damaged);
    let other = folder.file("letter.txt");
    fs::write(&other, "Dear Anna,\n").unwrap();
    assert!(sign_file(&other, &secret).unwrap_err().to_string().contains("neither a package, nor an update, nor a catalogue"));
}

#[test]
fn a_catalogue_has_its_signatures_beside_it() {
    let folder = Folder::new("catalogue");
    let (file, beside) = (folder.file("catalogue.txt"), folder.file("catalogue.sig"));
    let (secret, _) = open_key(&test_key()).unwrap();
    let is_believed = || {
        let (text, block) = (fs::read(&file).unwrap(), fs::read(&beside).unwrap());
        let keys = Keyring::of_the_system(true);
        Signed::check(&text, &block, &keys).is_ok_and(|text| Catalogue::read(&text, None).is_ok())
    };
    fs::write(&file, "DuffOS catalogue 1\ndate = 2027-01-15\n").unwrap();
    assert_eq!(sign_file(&file, &secret).unwrap(), beside);
    assert!(is_believed());
    assert_eq!(read_block(&fs::read(&beside).unwrap()).unwrap().len(), 1);
    // Somebody else signs too, and the first one stays.
    sign_file(&file, &[8; 32]).unwrap();
    assert_eq!(read_block(&fs::read(&beside).unwrap()).unwrap().len(), 2);
    assert!(is_believed());
    // The next one is another text: what was signed before says nothing of it.
    fs::write(&file, "DuffOS catalogue 1\ndate = 2027-01-16\n").unwrap();
    assert!(!is_believed());
    sign_file(&file, &secret).unwrap();
    assert_eq!(read_block(&fs::read(&beside).unwrap()).unwrap().len(), 1);
    assert!(is_believed());
    // One that no computer would read is not signed.
    fs::write(&file, "DuffOS catalogue 1\ndate = tomorrow\n").unwrap();
    assert!(sign_file(&file, &secret).unwrap_err().to_string().contains("catalogue.txt was not signed: "));
    assert!(!is_believed());
}

#[test]
fn a_key_with_two_halves_of_different_keys_signs_nothing() {
    let folder = Folder::new("halves");
    let file = folder.file("wrong.key");
    let text = fs::read_to_string(test_key()).unwrap();
    fs::write(&file, text.replace("secret = 1e", "secret = 1f")).unwrap();
    assert!(open_key(&file).unwrap_err().to_string().contains("its two halves are not of the same key"));
}
