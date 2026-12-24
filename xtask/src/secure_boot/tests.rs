use std::process::Command;

use duffos_boot::signature;

use super::*;

/// The small program of `tests/secure-boot`, and the same signed by `sbsign`.
const PLAIN: &[u8] = include_bytes!("../../../tests/secure-boot/small.efi");
const SIGNED: &[u8] = include_bytes!("../../../tests/secure-boot/small-signed.efi");
const KEY: &[u8] = include_bytes!("../../../tests/secure-boot/test.key.der");
const ANOTHER_CERTIFICATE: &[u8] = include_bytes!("../../../tests/secure-boot/another.cer");

fn signer() -> Signer {
    Signer::new(KEY, TEST_CERTIFICATE).unwrap()
}

/// What is wrong with a key and a certificate.
fn refused(key: &[u8], certificate: &[u8]) -> String {
    Signer::new(key, certificate).err().expect("it is taken").to_string()
}

/// A file in the form PEM.
fn in_pem_form(label: &str, contents: &[u8]) -> Vec<u8> {
    pem::encode_string(label, pem::LineEnding::LF, contents).unwrap().into_bytes()
}

/// A folder of its own, which goes away with it.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = env::temp_dir().join(format!("duffos-{}-{name}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    fn file(&self, name: &str, contents: &[u8]) -> PathBuf {
        let file = self.0.join(name);
        fs::write(&file, contents).unwrap();
        file
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        // It lies among the temporary files; nothing hangs on it.
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// `sbsign` says two things more with a signature: when it was made, and what this
/// program can read of e-mail. With them, the two files are the same.
#[test]
fn it_signs_as_another_tool_does() {
    let start = |object: &[u8]| {
        let object = super::object(object);
        let at = SIGNED.windows(object.len()).rposition(|bytes| bytes == object).unwrap() - 2;
        assert_eq!(SIGNED[at], SEQUENCE);
        &SIGNED[at..at + 2 + usize::from(SIGNED[at + 1])]
    };
    // 1.2.840.113549.1.9.5 and .15
    let time = start(&[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x09, 0x05]);
    let mail = start(&[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x09, 0x0F]);
    let signed = signer().sign_with(PLAIN, &[mail, time]).unwrap();
    let different = signed.iter().zip(SIGNED).position(|(one, other)| one != other);
    assert_eq!((different, signed.len()), (None, SIGNED.len()));
}

#[test]
fn the_same_program_is_signed_the_same_way_again() {
    let signed = signer().sign(PLAIN).unwrap();
    assert_eq!(signer().sign(PLAIN).unwrap(), signed);
    let by = signature::signer_in(&signed).unwrap();
    assert_eq!(by.name.as_deref(), Some("DuffOS TEST KEY, everybody has it"));
    assert_eq!(by.certificate, TEST_CERTIFICATE);
    assert_eq!(refusal(&signed), "it is signed already");
}

fn refusal(program: &[u8]) -> String {
    signer().sign(program).unwrap_err().to_string()
}

#[test]
fn a_program_that_could_not_be_checked_is_not_signed() {
    assert_eq!(refusal(b"MZ, and no program"), "it is not a program for the firmware");
    assert_eq!(refusal(&PLAIN[..PLAIN.len() - 1]), "its end is missing");
    // What comes behind the last part is signed with the rest, filled up to eight bytes.
    let longer = [PLAIN, b"more"].concat();
    assert_eq!(signer().sign(&longer).unwrap()[PLAIN.len()..][..8], *b"more\0\0\0\0");
    // The second section begins later than the first one ends.
    let parts = Parts::of(PLAIN).unwrap();
    let mut gap = PLAIN.to_vec();
    let second = (parts.sections[1].start as u32).to_le_bytes();
    let place = gap[..parts.headers].windows(4).rposition(|bytes| bytes == second).unwrap();
    gap[place..place + 4].copy_from_slice(&(parts.sections[1].start as u32 + 8).to_le_bytes());
    assert_eq!(refusal(&gap), "there is something in it that belongs to none of its parts");
}

#[test]
fn the_forms_that_a_key_and_a_certificate_come_in() {
    let certificate = in_pem_form("CERTIFICATE", TEST_CERTIFICATE);
    let wanted = signer().sign(PLAIN).unwrap();
    // The older form of the same key is what the newer one has in it as its last element.
    let older = &KEY[KEY.len() - older_length()..];
    for key in [KEY, older, &in_pem_form("PRIVATE KEY", KEY), &in_pem_form("RSA PRIVATE KEY", older)] {
        assert!(Signer::new(key, &certificate).unwrap().sign(PLAIN).unwrap() == wanted);
    }

    assert!(refused(&in_pem_form("ENCRYPTED PRIVATE KEY", KEY), TEST_CERTIFICATE).starts_with("the key is behind a passphrase."));
    for (key, certificate, wrong) in [
        (KEY, ANOTHER_CERTIFICATE, "the certificate belongs to another key"),
        (KEY, KEY, "the certificate cannot be read"),
        (KEY, &TEST_CERTIFICATE[..700], "the certificate cannot be read"),
        (KEY, &in_pem_form("PRIVATE KEY", KEY), "the file with the certificate has something else in it: PRIVATE KEY"),
        (KEY, b"-----BEGIN CERTIFICATE-----\n", "the file with a certificate is damaged"),
        (TEST_CERTIFICATE, TEST_CERTIFICATE, "the key cannot be read; it has to be one for RSA"),
        (&certificate, TEST_CERTIFICATE, "the file with the key has something else in it: CERTIFICATE"),
        (b"", TEST_CERTIFICATE, "the key cannot be read; it has to be one for RSA"),
    ] {
        assert_eq!(refused(key, certificate), wrong);
    }
}

/// How long the key is in its older form: from the mark of a sequence that ends with the
/// file and begins with the number of the form, 0, and a number of 256 bytes.
fn older_length() -> usize {
    KEY.len() - KEY.windows(8).position(|bytes| matches!(bytes, [SEQUENCE, 0x82, _, _, INTEGER, 1, 0, INTEGER])).unwrap()
}

/// Both files have to be named, and neither the keys that everybody has nor one that lies
/// in a repository will do.
#[test]
fn what_is_no_key_to_sign_a_system_with() {
    let folder = Folder::new("keys");
    let (key, certificate) = (folder.file("a.key", KEY), folder.file("a.crt", TEST_CERTIFICATE));
    let wanted = |key: &Path, certificate: &Path| {
        let signer = Signer::wanted(Some(key.into()), Some(certificate.into()));
        signer.err().expect("it is taken").to_string()
    };
    assert!(wanted(&key, &certificate).starts_with("this is a key of the tests."));
    let missing = wanted(&folder.0.join("b.key"), &certificate);
    assert!(missing.starts_with("cannot read the key "), "{missing}");
    // Another certificate for the same key is no better: here one with another name in it.
    let mut renamed = TEST_CERTIFICATE.to_vec();
    let name = renamed.windows(8).rposition(|word| word == b"TEST KEY").unwrap();
    renamed[name..name + 8].copy_from_slice(b"own  key");
    assert!(renamed != TEST_CERTIFICATE);
    assert!(wanted(&key, &folder.file("b.crt", &renamed)).starts_with("this is a key of the tests."));
    // A folder of Git, and one in it.
    fs::create_dir_all(folder.0.join("source/keys")).unwrap();
    fs::write(folder.0.join("source/.git"), "gitdir: elsewhere").unwrap();
    let kept = wanted(&folder.file("source/keys/a.key", KEY), &certificate);
    assert!(kept.contains("source, which is kept by Git"), "{kept}");
    // Nothing of a key is ever in what is said.
    fs::write(&key, in_pem_form("OPENSSH PRIVATE KEY", KEY)).unwrap();
    assert_eq!(wanted(&key, &certificate), "the file with the key has something else in it: OPENSSH PRIVATE KEY");
}

#[test]
fn what_the_scenarios_start() {
    for name in ["none", "test", "another", "damaged"] {
        assert_eq!(Signature::parse(name).unwrap().name(), name);
    }
    assert_eq!(Signature::parse("microsoft"), None);
    for whose in [Signature::Nobody, Signature::Test, Signature::Another, Signature::Damaged] {
        let name = whose.certificate().and_then(|certificate| About::read(certificate).unwrap().name());
        assert_eq!(whose.owner(), name.as_deref());
    }
    let signed = Signature::Test.apply(PLAIN).unwrap();
    assert!(Signature::Nobody.apply(PLAIN).unwrap() == PLAIN);
    assert!(signed == signer().sign(PLAIN).unwrap());
    // One bit of the code is another one, and nothing else.
    let damaged = Signature::Damaged.apply(PLAIN).unwrap();
    let different: Vec<usize> = (0..signed.len()).filter(|&at| signed[at] != damaged[at]).collect();
    assert_eq!(different.len(), 1);
    assert!(Parts::of(PLAIN).unwrap().sections[0].contains(&different[0]));
    let of_another = Signature::Another.apply(PLAIN).unwrap();
    assert!(of_another.windows(ANOTHER_CERTIFICATE.len()).any(|bytes| bytes == ANOTHER_CERTIFICATE));
}

/// What a tool that checks signatures says about these. Not every computer has it.
#[test]
fn another_tool_takes_the_signature() {
    let folder = Folder::new("sbverify");
    let certificate = folder.file("test.crt", &in_pem_form("CERTIFICATE", TEST_CERTIFICATE));
    for (who, is_good) in
        [(Signature::Test, true), (Signature::Another, false), (Signature::Damaged, false), (Signature::Nobody, false)]
    {
        let program = folder.file("small.efi", &who.apply(PLAIN).unwrap());
        let Ok(output) = Command::new("sbverify").arg("--cert").arg(&certificate).arg(&program).output() else {
            println!("sbverify is not on this computer; its word is missing");
            return;
        };
        assert_eq!(output.status.success(), is_good, "{who:?}: {}", String::from_utf8_lossy(&output.stderr));
    }
}
