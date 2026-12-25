//! `cargo xtask keygen` and `cargo xtask sign`: keys, and what is signed with
//! them.
//!
//! The secret half of a key of DuffOS never comes near this repository, nor near a
//! computer that builds for everybody. `keygen` is for the owner of the project, and
//! for whoever makes packages: it writes the secret half to a file that a passphrase
//! opens, refuses to put that file into a folder that is kept by Git, and says what
//! the public half is and where that of a key of DuffOS belongs. How such a file is
//! made is in `duffos_secrets::signing`, what is signed in `duffos_pack::sign`.
//!
//! `sign` does the rest: a package and an update of the system get the signature inside,
//! a catalogue as a file beside it.
//!
//! The passphrase is asked for on the terminal and does not show there. If the
//! input is no terminal, its first line is the passphrase.

use std::env;
use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use duffos_catalogue::{Catalogue, Keys, Refused, Signed};
use duffos_pack::keys::Keyring;
use duffos_pack::sign::{self, Key, block, fingerprint, key_text, public_key, read_block, verify};
use duffos_pack::{ENDING, Kind, Maker, Sha256, Sum, has_signature, system};
use duffos_secrets::password::Block;
use duffos_secrets::signing::{self, RANDOM_BYTES, STRENGTH, SecretKey, SigningFile};

use crate::Result;

/// The variable that names the file of the key where `--key` does not.
pub const KEY_VARIABLE: &str = "DUFFOS_SIGNING_KEY";
/// The fewest characters of a passphrase. The file is as safe as the passphrase is
/// long, once somebody has a copy of it.
const SHORTEST: usize = 12;
/// What a catalogue begins with, whatever the version of its format,
const CATALOGUE: &[u8] = b"DuffOS catalogue ";
/// and the ending of the file with its signatures.
const SIGNATURES: &str = "sig";

/// Random bytes from the operating system.
fn random(bytes: &mut [u8]) -> Result<()> {
    let filled = rustls_rustcrypto::provider().secure_random.fill(bytes);
    filled.map_err(|_| "this computer gives no random numbers".into())
}

/// The memory a passphrase is worked through, of so many bytes.
fn memory(bytes: usize) -> Vec<Block> {
    vec![Block::new(); bytes.div_ceil(size_of::<Block>())]
}

// --- The passphrase ----------------------------------------------------------------

/// Reads a line from the terminal without showing it, with what the operating
/// system has for that.
fn read_hidden() -> Result<String> {
    if cfg!(windows) {
        // PowerShell gives back what was typed as a text only when it is asked twice.
        // On its output is nothing but this text, for the stars go to the console.
        const ASK: &str = "[Console]::OutputEncoding = [Text.Encoding]::UTF8; \
            $typed = [Runtime.InteropServices.Marshal]::SecureStringToBSTR((Read-Host -AsSecureString)); \
            [Console]::Out.Write([Runtime.InteropServices.Marshal]::PtrToStringBSTR($typed)); \
            [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($typed)";
        let mut ask = Command::new("powershell");
        ask.args(["-NoProfile", "-Command", ASK]).stdin(Stdio::inherit()).stderr(Stdio::inherit());
        let answer = ask.output().map_err(|error| format!("cannot start powershell to ask for the passphrase: {error}"))?;
        if !answer.status.success() {
            return Err("the passphrase could not be read".into());
        }
        return Ok(String::from_utf8(answer.stdout)?.trim_start_matches('\u{feff}').to_string());
    }
    let stty = |echo: &str| Command::new("stty").arg(echo).stdin(Stdio::inherit()).status().is_ok_and(|status| status.success());
    if !stty("-echo") {
        return Err("the terminal cannot be told not to show the passphrase (stty -echo)".into());
    }
    let mut line = String::new();
    let read = io::stdin().read_line(&mut line);
    stty("echo");
    println!();
    read?;
    Ok(without_line_end(line))
}

fn without_line_end(mut line: String) -> String {
    line.truncate(line.trim_end_matches(['\r', '\n']).len());
    line
}

/// Asks for a passphrase. `again` asks a second time, for a new one: nobody sees
/// what they type, and a file that was closed with a slip stays closed.
fn ask_passphrase(question: &str, again: bool) -> Result<String> {
    if !io::stdin().is_terminal() {
        let mut line = String::new();
        if io::stdin().read_line(&mut line)? == 0 {
            return Err("the first line of the input is the passphrase, and there is none".into());
        }
        return Ok(without_line_end(line));
    }
    let ask = |question: &str| {
        print!("{question}: ");
        io::stdout().flush()?;
        read_hidden()
    };
    let passphrase = ask(question)?;
    if again && ask("The same once more")? != passphrase {
        return Err("the two are not the same; nothing was made".into());
    }
    Ok(passphrase)
}

// --- Making a key -------------------------------------------------------------------

/// The folder that is kept by Git which a file in `folder` would be part of.
fn repository_around(folder: &Path) -> Option<&Path> {
    folder.ancestors().find(|folder| folder.join(".git").exists())
}

/// Writes a file that only its owner may read, and that must not be there yet.
fn write_secret(file: &Path, text: &str) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut written = options.open(file)?;
    written.write_all(text.as_bytes())?;
    written.sync_all()
}

/// Makes a key: the file with its secret half, which `passphrase` opens. Returns the
/// public half.
fn make_key(file: &Path, passphrase: &str) -> Result<Key> {
    let length = passphrase.chars().count();
    if length < SHORTEST {
        return Err(format!("a passphrase has {SHORTEST} characters at least, and this one has {length}").into());
    }
    let mut secret = SecretKey::empty();
    random(&mut secret[..])?;
    let mut salt_and_nonce = [0; RANDOM_BYTES];
    random(&mut salt_and_nonce)?;
    let public = public_key(&secret);
    let memory = &mut memory(STRENGTH.memory_bytes());
    let text = signing::make(&secret, &public, passphrase.as_bytes(), &salt_and_nonce, STRENGTH, memory)?;
    write_secret(file, &text).map_err(|error| format!("cannot write {}: {error}", file.display()))?;
    // What was written is read once more: the key is nowhere else.
    let kept = SigningFile::read(&fs::read_to_string(file)?)?.open(passphrase.as_bytes(), memory)?;
    if *kept != *secret {
        return Err(format!("{} does not hold the key that was made; delete it", file.display()).into());
    }
    Ok(public)
}

/// `cargo xtask keygen <file>`.
pub fn keygen(root: &Path, file: &Path) -> Result<()> {
    check_place(root, file)?;
    let passphrase = ask_passphrase(&format!("A passphrase for {}, {SHORTEST} characters or more", file.display()), true)?;
    println!("Making the key...");
    let public = make_key(file, &passphrase)?;
    let digits = key_text(&public);
    let digits = digits.rsplit(' ').next().unwrap_or_default();
    println!(
        "{}: the secret half of a new key. Whoever has this file and its passphrase can sign in your name; without \
         them nobody can, not even you. Keep a copy of it on another medium, and never put it into a repository.\n\n\
         The public half is ed25519 {digits}, in short {}. If the key is to be one of DuffOS itself, this goes into \
         OF_DUFFOS in crates/pack/src/keys.rs. There are to be two of them with the same name, the main one and a \
         spare that is kept elsewhere.\n\n\
         \x20   Trusted {{\n\
         \x20       name: \"DuffOS\",\n\
         \x20       key: hex(\"{digits}\"),\n\
         \x20       kinds: &[Kind::Package, Kind::System, Kind::Catalogue],\n\
         \x20   }},",
        file.display(),
        fingerprint(&public)
    );
    Ok(())
}

/// Refuses a place where the file of a secret must not be.
fn check_place(root: &Path, file: &Path) -> Result<()> {
    if file.symlink_metadata().is_ok() {
        return Err(format!("{} is there already, and a key is never written over", file.display()).into());
    }
    let folder = match file.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    };
    let folder = folder.canonicalize().map_err(|error| format!("the folder {} is not there: {error}", folder.display()))?;
    // The folder with the programs lies beside this one and is a repository too.
    let inside = [Some(root), root.parent().map(|beside| beside.join("DuffOS Apps")).as_deref()]
        .into_iter()
        .flatten()
        .filter_map(|own| own.canonicalize().ok())
        .find(|own| folder.starts_with(own));
    if let Some(inside) = inside.as_deref().or(repository_around(&folder)) {
        return Err(format!(
            "{} would be in the repository {}, and what is there gets published one day. Choose another folder",
            file.display(),
            inside.display()
        )
        .into());
    }
    Ok(())
}

// --- Signing --------------------------------------------------------------------------

/// The secret half that the file of a key holds, and whether everybody may have it.
/// Only for one that is not for everybody a passphrase is asked for.
pub fn open_key(file: &Path) -> Result<(SecretKey, bool)> {
    let text = fs::read_to_string(file).map_err(|error| format!("cannot read {}: {error}", file.display()))?;
    let wrong = |error: signing::SigningError| format!("{}: {error}", file.display());
    let kept = SigningFile::read(&text).map_err(wrong)?;
    let secret = match kept.memory_needed() {
        Some(bytes) => {
            let passphrase = ask_passphrase(&format!("The passphrase of {}", file.display()), false)?;
            kept.open(passphrase.as_bytes(), &mut memory(bytes)).map_err(wrong)?
        }
        None => kept.open(b"", &mut []).map_err(wrong)?,
    };
    if public_key(&secret) != *kept.public() {
        return Err(format!("{}: its two halves are not of the same key", file.display()).into());
    }
    Ok((secret, kept.memory_needed().is_none()))
}

/// Writes a file in one go: whoever is cut off has the old one.
fn replace(file: &Path, bytes: &[u8]) -> Result<()> {
    let mut beside = file.as_os_str().to_owned();
    beside.push(".new");
    let beside = PathBuf::from(beside);
    let written = fs::write(&beside, bytes).and_then(|()| fs::rename(&beside, file));
    written.map_err(|error| format!("cannot write {}: {error}", file.display()).into())
}

/// The one who signs a catalogue, for reading it as a computer that trusts them
/// does.
struct Signer(Key);

impl Keys for Signer {
    fn vouch(&self, sum: &Sum, block: &[u8]) -> bool {
        read_block(block).is_ok_and(|signatures| {
            signatures.iter().any(|signature| signature.key == self.0)
                && signatures.iter().all(|signature| verify(Kind::Catalogue, sum, signature))
        })
    }
}

/// A maker who vouches for everything: for reading a catalogue that nobody has signed yet.
struct Everybody;

impl Keys for Everybody {
    fn vouch(&self, _: &Sum, _: &[u8]) -> bool {
        true
    }
}

/// Reads a catalogue before it is signed, to find what is wrong with it.
pub fn read_unsigned(text: &str) -> std::result::Result<Catalogue, Refused> {
    Catalogue::read(&Signed::check(text.as_bytes(), &[], &Everybody)?, None)
}

/// Signs a catalogue. Returns the bytes of the file beside it, of which `before` are
/// those that are there now: the signatures of others stay, as long as they are for
/// this text and not for the one from before.
pub fn sign_catalogue(text: &[u8], before: &[u8], secret: &[u8; 32]) -> std::result::Result<Vec<u8>, Refused> {
    let sum = Sha256::of(text);
    let own = sign::sign(secret, Kind::Catalogue, &sum);
    let mut signatures = read_block(before).unwrap_or_default();
    signatures.retain(|signature| signature.key != own.key && verify(Kind::Catalogue, &sum, signature));
    signatures.push(own);
    let block = block(&signatures);
    // One that has a mistake in it would be refused by every computer.
    Catalogue::read(&Signed::check(text, &block, &Signer(own.key))?, None)?;
    Ok(block)
}

/// Signs one file. Returns the file that has the signature.
fn sign_file(file: &Path, secret: &[u8; 32]) -> Result<PathBuf> {
    let bytes = fs::read(file).map_err(|error| format!("cannot read {}: {error}", file.display()))?;
    let wrong = |error: String| format!("{} was not signed: {error}", file.display());
    let ends_with = |ending: &str| file.extension().is_some_and(|found| found.eq_ignore_ascii_case(ending));
    let signed = if ends_with(ENDING) || has_signature(&bytes) {
        Some(sign::sign_package(&bytes, secret).map_err(|error| wrong(error.to_string()))?)
    } else if ends_with(system::ENDING) || system::has_signature(&bytes) {
        Some(sign::sign_update(&bytes, secret).map_err(|error| wrong(error.to_string()))?)
    } else {
        None
    };
    if let Some(signed) = signed {
        replace(file, &signed)?;
        return Ok(file.to_path_buf());
    }
    if bytes.starts_with(CATALOGUE) {
        let beside = file.with_extension(SIGNATURES);
        let before = fs::read(&beside).unwrap_or_default();
        let block = sign_catalogue(&bytes, &before, secret).map_err(|error| wrong(error.to_string()))?;
        replace(&beside, &block)?;
        return Ok(beside);
    }
    Err(wrong("it is neither a package, nor an update, nor a catalogue".into()).into())
}

/// `cargo xtask sign <file>... [--key <file>]`.
pub fn sign(files: &[PathBuf], key: Option<PathBuf>) -> Result<()> {
    let key = key.or_else(|| env::var_os(KEY_VARIABLE).filter(|key| !key.is_empty()).map(PathBuf::from));
    let key = key.ok_or_else(|| format!("with which key? --key <file>, or the variable {KEY_VARIABLE}, names its file"))?;
    if files.is_empty() {
        return Err("sign needs the files that are to be signed".into());
    }
    let (secret, is_for_everybody) = open_key(&key)?;
    let public = public_key(&secret);
    let as_whom = match Keyring::of_the_system(true).holder(Kind::Package, &public) {
        Maker::Known { name, .. } => format!("as {name}, with the key {}", fingerprint(&public)),
        _ => format!("with the key {}, which is none of those in crates/pack/src/keys.rs", fingerprint(&public)),
    };
    for file in files {
        let signed = sign_file(file, &secret)?;
        println!("{}: signed {as_whom}", signed.display());
    }
    if is_for_everybody {
        println!("Note: everybody has this key. Only a test build of DuffOS believes it.");
    }
    Ok(())
}

#[cfg(test)]
mod tests;
