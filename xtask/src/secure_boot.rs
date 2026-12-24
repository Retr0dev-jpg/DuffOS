//! Signing what a computer starts DuffOS with, for Secure Boot.
//!
//! A firmware with Secure Boot starts a program only if it is signed with a key that
//! belongs to a certificate it has in its list. The keys in the list of nearly every
//! computer are those of Microsoft, and DuffOS has no signature of theirs. But the
//! owner of a computer can put a certificate of their own into that list
//! (`docs/SECURE-BOOT.md`), and what `cargo xtask` builds is signed with the key to it
//! if it is told to: `--sign-key` and `--sign-cert`. The kernel and the boot manager are
//! signed, wherever they go: the volume that the firmware starts from, and
//! `/System/Versions`, from where an installation and an update take them. The
//! certificate goes along, so that a firmware can read it from the same disk.
//!
//! The secret half of the key is read and used, and that is all: it is written nowhere,
//! no line says anything about it, and a file with it that lies in a folder kept by Git
//! is refused.
//!
//! How a program is signed ("Authenticode"): the sum of the file, without the three
//! places that signing changes, is put into a structure of PKCS #7, which lies behind
//! the file (see [`duffos_boot::signature`]). There is exactly one shape of it here, so
//! it is written element by element. The tests hold it against what `sbsign` makes of
//! the same program with the same key, byte for byte.

use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use duffos_boot::signature::{About, HEAD_BYTES, Parts};
use rsa::pkcs1::DecodeRsaPrivateKey;
use rsa::pkcs1v15::SigningKey;
use rsa::pkcs8::der::pem;
use rsa::pkcs8::{DecodePrivateKey, DecodePublicKey};
use rsa::sha2::{Digest, Sha256};
use rsa::signature::{SignatureEncoding, Signer as _};
use rsa::traits::PublicKeyParts;
use rsa::{PrivateKey, PublicKey};

use crate::{Paths, Result, image};

mod test_keys;

pub use test_keys::{Signature, TEST_CERTIFICATE};

/// The variables that name the files where the options do not.
const KEY_VARIABLE: &str = "DUFFOS_SECURE_BOOT_KEY";
const CERTIFICATE_VARIABLE: &str = "DUFFOS_SECURE_BOOT_CERT";
/// The length of the key. Every firmware with Secure Boot takes RSA with 2048 bits;
/// longer ones only some do.
const KEY_BITS: u32 = 2048;

type Sum = [u8; 32];

/// A key with its certificate.
pub struct Signer {
    key: SigningKey<Sha256>,
    certificate: Vec<u8>,
    name: String,
}

impl Signer {
    /// The one that the command line or the environment names, if one of them does.
    pub fn wanted(key: Option<PathBuf>, certificate: Option<PathBuf>) -> Result<Option<Self>> {
        let key = key.or_else(|| env::var_os(KEY_VARIABLE).map(PathBuf::from));
        let certificate = certificate.or_else(|| env::var_os(CERTIFICATE_VARIABLE).map(PathBuf::from));
        match (key, certificate) {
            (None, None) => Ok(None),
            (Some(key), Some(certificate)) => Self::open(&key, &certificate).map(Some),
            (Some(_), None) => Err(format!("a key needs its certificate: --sign-cert or {CERTIFICATE_VARIABLE}").into()),
            (None, Some(_)) => Err(format!("a certificate needs its key: --sign-key or {KEY_VARIABLE}").into()),
        }
    }

    /// Reads both files. The one with the key can be `-`, the standard input: then it is
    /// on no disk of this computer for longer than whoever gives it out wants.
    fn open(key: &Path, certificate: &Path) -> Result<Self> {
        let mut secret = Vec::new();
        if key == Path::new("-") {
            std::io::stdin().read_to_end(&mut secret)?;
        } else {
            keep_out_of_git(key)?;
            secret = fs::read(key).map_err(|e| format!("cannot read the key {}: {e}", key.display()))?;
        }
        let public = fs::read(certificate).map_err(|e| format!("cannot read the certificate {}: {e}", certificate.display()))?;
        let signer = Self::new(&secret, &public)?;
        if test_keys::is_public(&signer.certificate) {
            return Err("this is a key of the tests. Everybody has it, so it protects nothing: make one of your own".into());
        }
        Ok(signer)
    }

    /// Takes a key and its certificate as they are in their files: PEM, or DER.
    fn new(key: &[u8], certificate: &[u8]) -> Result<Self> {
        let key = private_key(key)?;
        let bits = key.n().bit_width_vartime();
        if bits != KEY_BITS {
            return Err(format!("the key is one of {bits} bits; not every firmware takes that: it has to be RSA with {KEY_BITS}").into());
        }
        let certificate = match in_pem(certificate, "a certificate")? {
            None => certificate.to_vec(),
            Some((label, contents)) if label == "CERTIFICATE" => contents,
            Some((label, _)) => return Err(format!("the file with the certificate has something else in it: {label}").into()),
        };
        let about = About::read(&certificate).ok_or("the certificate cannot be read")?;
        let public = PublicKey::from_public_key_der(about.key).map_err(|_| "the certificate is not one for an RSA key")?;
        if public != key.to_public_key() {
            return Err("the certificate belongs to another key".into());
        }
        let name = about.name().ok_or("the certificate has no name (CN) that could be shown")?;
        Ok(Self { key: SigningKey::new(key), certificate, name })
    }

    /// The name in the certificate.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The certificate in the form DER, which is the one that a firmware reads.
    pub fn certificate(&self) -> &[u8] {
        &self.certificate
    }

    /// The sum of the certificate, by which one can be told from another that has the same
    /// name.
    pub fn fingerprint(&self) -> String {
        Sha256::digest(&self.certificate).iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// Signs a program for the firmware.
    pub fn sign(&self, program: &[u8]) -> Result<Vec<u8>> {
        self.sign_with(program, &[])
    }

    /// The same, with further attributes that are signed as well: another tool says more
    /// than it has to.
    fn sign_with(&self, program: &[u8], further: &[&[u8]]) -> Result<Vec<u8>> {
        let parts = Parts::of(&program[..program.len().min(HEAD_BYTES)]).ok_or("it is not a program for the firmware")?;
        if !parts.signatures.is_empty() {
            return Err("it is signed already".into());
        }
        // A firmware puts the sum together from the parts, and this one takes the file as it
        // is. The two are the same only if nothing lies between the parts.
        let mut end = parts.headers;
        for section in &parts.sections {
            if section.start != end {
                return Err("there is something in it that belongs to none of its parts".into());
            }
            end = section.end;
        }
        if end > program.len() || parts.entry + 8 > parts.headers {
            return Err("its end is missing".into());
        }

        let mut file = program.to_vec();
        file.resize(file.len().next_multiple_of(8), 0);
        let signature = self.signature(&sum_of(&file, &parts), further);
        // The table with the one signature in it, whose length is given without the zeros
        // behind it.
        let place = file.len();
        file.extend(u32::try_from(8 + signature.len())?.to_le_bytes());
        file.extend([0x00, 0x02, 0x02, 0x00]);
        file.extend(signature);
        file.resize(file.len().next_multiple_of(8), 0);
        let length = file.len() - place;
        file[parts.entry..parts.entry + 4].copy_from_slice(&u32::try_from(place)?.to_le_bytes());
        file[parts.entry + 4..parts.entry + 8].copy_from_slice(&u32::try_from(length)?.to_le_bytes());
        let checksum = checksum(&file, parts.checksum);
        file[parts.checksum..parts.checksum + 4].copy_from_slice(&checksum.to_le_bytes());
        Ok(file)
    }

    /// The structure that says that this key has signed a program with this sum:
    /// `ContentInfo` with `SignedData`.
    fn signature(&self, sum: &Sum, further: &[&[u8]]) -> Vec<u8> {
        let sha256 = sequence(&[&object(&SHA256), &NOTHING]);
        // What is signed: "the sum of a program, and it is this one". The words about the
        // program are the same in every signature there is.
        let program = sequence(&[&element(BITS, &[&[0]]), &element(0xA0, &[&element(0xA2, &[&element(0x80, &[&obsolete()])])])]);
        let subject = sequence(&[&object(&PROGRAM), &program]);
        let content = [subject, sequence(&[&sha256, &element(OCTETS, &[sum])])].concat();
        // The signature is over this list, which has the sum of what is signed.
        let mut attributes = vec![
            attribute(&CONTENT_TYPE, &object(&SUM_OF_A_PROGRAM)),
            attribute(&MESSAGE_DIGEST, &element(OCTETS, &[&Sha256::digest(&content)])),
        ];
        attributes.extend(further.iter().map(|attribute| attribute.to_vec()));
        // A set is written in the order of its elements' bytes.
        attributes.sort();
        let attributes = attributes.concat();
        let signature = self.key.sign(&element(SET, &[&attributes])).to_vec();
        // The certificate is known by whoever has made it and the number they gave it.
        let about = About::read(&self.certificate).expect("the certificate was read before");
        let by = sequence(&[&sequence(&[about.issuer]), &element(INTEGER, &[about.number])]);
        let one = element(INTEGER, &[&[1]]);
        let signer = sequence(&[
            &one,
            &by,
            &sha256,
            &element(0xA0, &[&attributes]),
            &sequence(&[&object(&RSA), &NOTHING]),
            &element(OCTETS, &[&signature]),
        ]);
        let signed = sequence(&[
            &one,
            &element(SET, &[&sha256]),
            &sequence(&[&object(&SUM_OF_A_PROGRAM), &element(0xA0, &[&sequence(&[&content])])]),
            &element(0xA0, &[&self.certificate]),
            &element(SET, &[&signer]),
        ]);
        sequence(&[&object(&SIGNED_DATA), &element(0xA0, &[&signed])])
    }

    /// Signs the files of a version, into a folder of their own: those that were built stay
    /// as they are.
    pub fn sign_boot_files(&self, paths: &Paths, files: image::BootFiles) -> Result<image::BootFiles> {
        let folder = paths.build.join("signed");
        fs::create_dir_all(&folder)?;
        let sign = |program: &Path| -> Result<PathBuf> {
            let to = folder.join(program.file_name().ok_or("the program has no name")?);
            let signed = self.sign(&fs::read(program)?).map_err(|e| format!("{} cannot be signed: {e}", program.display()))?;
            fs::write(&to, signed)?;
            Ok(to)
        };
        let (kernel, manager) = (sign(&files.kernel)?, sign(&files.manager)?);
        println!("Signed the kernel and the boot manager with the key of \"{}\"", self.name);
        println!("SHA-256 of its certificate: {}", self.fingerprint());
        Ok(image::BootFiles { kernel, manager, certificate: Some(self.certificate.clone()), ..files })
    }
}

/// Refuses a key in a folder that is kept by Git: it would be a slip of the hand away from
/// being given to everybody.
fn keep_out_of_git(key: &Path) -> Result<()> {
    let place = key.canonicalize().map_err(|e| format!("cannot read the key {}: {e}", key.display()))?;
    match place.ancestors().skip(1).find(|folder| folder.join(".git").exists()) {
        None => Ok(()),
        Some(folder) => Err(format!(
            "the key is in {}, which is kept by Git; the secret half of a key does not belong there",
            folder.display()
        )
        .into()),
    }
}

/// What is in a file in the form PEM, and what it says it is. `None` if the file is of
/// another form.
fn in_pem(file: &[u8], what: &str) -> Result<Option<(String, Vec<u8>)>> {
    if !file.windows(11).any(|text| text == b"-----BEGIN ") {
        return Ok(None);
    }
    let (label, contents) = pem::decode_vec(file).map_err(|_| format!("the file with {what} is damaged"))?;
    Ok(Some((label.into(), contents)))
}

fn private_key(file: &[u8]) -> Result<PrivateKey> {
    let key = match in_pem(file, "the key")? {
        None => PrivateKey::from_pkcs8_der(file).ok().or_else(|| PrivateKey::from_pkcs1_der(file).ok()),
        Some((label, contents)) => match label.as_str() {
            "PRIVATE KEY" => PrivateKey::from_pkcs8_der(&contents).ok(),
            "RSA PRIVATE KEY" => PrivateKey::from_pkcs1_der(&contents).ok(),
            "ENCRYPTED PRIVATE KEY" => {
                return Err("the key is behind a passphrase. Have OpenSSL ask for it, and take the key from there: \
                            openssl pkey -in <key> | cargo xtask ... --sign-key - --sign-cert <certificate>"
                    .into());
            }
            other => return Err(format!("the file with the key has something else in it: {other}").into()),
        },
    };
    key.ok_or_else(|| "the key cannot be read; it has to be one for RSA".into())
}

/// The sum of a program as a signature has it: all of the file but for the checksum and the
/// place that says where the signatures are, which signing changes.
fn sum_of(file: &[u8], parts: &Parts) -> Sum {
    let mut sum = Sha256::new();
    sum.update(&file[..parts.checksum]);
    sum.update(&file[parts.checksum + 4..parts.entry]);
    sum.update(&file[parts.entry + 8..]);
    sum.finalize().into()
}

/// The checksum in the headers of a program: its words of 16 bits added up, and its
/// length. No firmware looks at it, but some tools do. The length of `file` is even.
fn checksum(file: &[u8], place: usize) -> u32 {
    let words = file.as_chunks::<2>().0.iter().enumerate().filter(|(at, _)| !(place..place + 4).contains(&(2 * at)));
    let sum = words.fold(0u32, |sum, (_, &word)| {
        let sum = sum + u32::from(u16::from_le_bytes(word));
        (sum & 0xFFFF) + (sum >> 16)
    });
    sum + file.len() as u32
}

/// The marks of the elements.
const INTEGER: u8 = 0x02;
const BITS: u8 = 0x03;
const OCTETS: u8 = 0x04;
const OBJECT: u8 = 0x06;
const SEQUENCE: u8 = 0x30;
const SET: u8 = 0x31;
/// The element that says nothing, which stands where an algorithm has no parameters.
const NOTHING: [u8; 2] = [0x05, 0x00];

/// `signedData`, 1.2.840.113549.1.7.2
const SIGNED_DATA: [u8; 9] = [0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x07, 0x02];
/// `SPC_INDIRECT_DATA_OBJID`, 1.3.6.1.4.1.311.2.1.4
const SUM_OF_A_PROGRAM: [u8; 10] = [0x2B, 0x06, 0x01, 0x04, 0x01, 0x82, 0x37, 0x02, 0x01, 0x04];
/// `SPC_PE_IMAGE_DATAOBJ`, 1.3.6.1.4.1.311.2.1.15
const PROGRAM: [u8; 10] = [0x2B, 0x06, 0x01, 0x04, 0x01, 0x82, 0x37, 0x02, 0x01, 0x0F];
/// `id-sha256`, 2.16.840.1.101.3.4.2.1
const SHA256: [u8; 9] = [0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01];
/// `rsaEncryption`, 1.2.840.113549.1.1.1
const RSA: [u8; 9] = [0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x01];
/// `contentType` and `messageDigest`, 1.2.840.113549.1.9.3 and .4
const CONTENT_TYPE: [u8; 9] = [0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x09, 0x03];
const MESSAGE_DIGEST: [u8; 9] = [0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x09, 0x04];

/// The name of the file that is signed, for which this has stood in its place since such
/// signatures exist: letters of 16 bits, the high half first.
fn obsolete() -> Vec<u8> {
    "<<<Obsolete>>>".encode_utf16().flat_map(u16::to_be_bytes).collect()
}

/// An element in the form DER.
fn element(mark: u8, parts: &[&[u8]]) -> Vec<u8> {
    let length: usize = parts.iter().map(|part| part.len()).sum();
    let mut element = vec![mark];
    if length < 0x80 {
        element.push(length as u8);
    } else {
        let bytes = length.to_be_bytes();
        let bytes = &bytes[length.leading_zeros() as usize / 8..];
        element.push(0x80 | bytes.len() as u8);
        element.extend(bytes);
    }
    parts.iter().for_each(|part| element.extend(*part));
    element
}

fn sequence(parts: &[&[u8]]) -> Vec<u8> {
    element(SEQUENCE, parts)
}

fn object(name: &[u8]) -> Vec<u8> {
    element(OBJECT, &[name])
}

/// Something that is said with a signature, and signed with it.
fn attribute(name: &[u8], value: &[u8]) -> Vec<u8> {
    sequence(&[&object(name), &element(SET, &[value])])
}

#[cfg(test)]
mod tests;
