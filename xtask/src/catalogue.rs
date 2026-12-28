//! `cargo xtask catalogue <folder>`: the catalogue of what is in a folder, which a
//! DuffOS asks for programs and for a newer system.
//!
//! The folder is what is put on a web server as it is. In it and in the folders in it
//! are packages (`.duff`) and updates (`.dsu`), under any names; of each program, and of
//! the system, the newest version gets into the catalogue. `catalogue.txt` is written
//! beside them, dated now, and its signature into `catalogue.sig` if there is a key. What
//! such a text has to look like is in `duffos_catalogue`, how it is signed in
//! [`crate::signing`].
//!
//! Every computer refuses a catalogue with one mistake in it, whoever has signed it. So
//! everything is looked at here that is looked at there, and besides whether every
//! program can be installed on a computer with the newest system and nothing else. And
//! none of the packages may have the number of one that was published with something else
//! in it: a computer that has that one would never be told of a newer version
//! (`duffos_pack::published`).
//!
//! The web server of the lab has a catalogue of the same make: `lab catalogue` in a
//! scenario.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{env, fs};

use duffos_catalogue::{Catalogue, MAX_BYTES, Program, date_text, read_date, resolve};
use duffos_guard::reach;
use duffos_net::time::Date;
use duffos_pack::needs::Need;
use duffos_pack::{ENDING, File, Sha256, check_sum, compare_versions, from_memory, published, read_head, system};
use duffos_registry::programs;
use duffos_registry::updates::{CATALOGUE, SIGNATURES};

use crate::{Paths, Result, dist, programs as built, signing, volume};

/// A file of the folder: where it is, seen from there, and what is in it.
pub type Offered = (String, Vec<u8>);

/// The newest version of something, as it is found while the files are gone through.
struct Newest<'a> {
    version: String,
    file: &'a Offered,
    /// What the catalogue says of it beside the version and the file.
    lines: String,
}

impl<'a> Newest<'a> {
    /// Takes the place of an earlier version. Two files of one version are one too many.
    fn or_later(self, before: Option<Self>, of: &str) -> Result<Self> {
        let Some(before) = before else { return Ok(self) };
        match compare_versions(&self.version, &before.version) {
            Ordering::Greater => Ok(self),
            Ordering::Less => Ok(before),
            Ordering::Equal => {
                Err(format!("{} and {} are both {of} {}", before.file.0, self.file.0, self.version).into())
            }
        }
    }

    /// Where it is, how long, and its sum.
    fn place(&self) -> String {
        let (path, bytes) = self.file;
        let sum: String = Sha256::of(bytes).iter().map(|byte| format!("{byte:02x}")).collect();
        format!("{path}, {}, {sum}", bytes.len())
    }
}

/// Holds the files in a package or an update against their sums.
fn check_sums(files: &[File], bytes: &[u8]) -> Result<()> {
    let mut room = vec![0; 64 * 1024];
    files.iter().try_for_each(|file| check_sum(file, from_memory(bytes), &mut room)).map_err(|why| why.to_string().into())
}

/// Reads a package to its end. Returns the id of its program, and the version.
fn program<'a>(file: &'a Offered) -> Result<(String, Newest<'a>)> {
    let bytes = &file.1;
    let head = read_head(bytes.len() as u64, from_memory(bytes)).map_err(|why| why.to_string())?;
    check_sums(&head.files, bytes)?;
    let (from, size) = (head.program().offset as usize, head.program().size as usize);
    let code = bytes.get(from..).and_then(|rest| rest.get(..size)).ok_or("its program is not all there")?;
    let description = head.description;
    if let Some(own) = programs::of_the_system(&description.id) {
        return Err(format!("it has the id \"{}\", which is that of {} of DuffOS itself", own.id, own.name).into());
    }
    let mut lines = format!("name = {}\n", description.name);
    if !description.about.is_empty() {
        lines += &format!("about = {}\n", description.about);
    }
    if !description.needs.is_empty() {
        lines += &format!("needs = {}\n", Need::text(&description.needs));
    }
    // What the program asks for its user is shown before he fetches it. Of a package with data for others there is no note.
    if let Ok(image) = duffos_exe::parse(code) {
        let [asks, reaches] = ["asks", "reaches"].map(|key| image.manifest.get(key));
        reach::check_note(asks, reaches)?;
        for (key, value) in [("asks", asks), ("reaches", reaches)] {
            lines += &value.map(|value| format!("{key} = {value}\n")).unwrap_or_default();
        }
    }
    Ok((description.id, Newest { version: description.version, file, lines }))
}

/// Reads an update to its end.
fn update<'a>(file: &'a Offered) -> Result<Newest<'a>> {
    let bytes = &file.1;
    let head = system::read_head(bytes.len() as u64, from_memory(bytes)).map_err(|why| why.to_string())?;
    check_sums(&head.files, bytes)?;
    Ok(Newest { version: head.description.version, file, lines: String::new() })
}

/// The text of the catalogue of these files, made on this date.
pub fn text_of(files: &[Offered], date: &Date) -> Result<String> {
    let mut newest: Option<Newest<'_>> = None;
    let mut found: BTreeMap<String, Newest<'_>> = BTreeMap::new();
    for file in files {
        let wrong = |why: Box<dyn std::error::Error>| format!("{}: {why}", file.0);
        if ends_with(&file.0, system::ENDING) {
            newest = Some(update(file).map_err(wrong)?.or_later(newest.take(), "DuffOS")?);
        } else if ends_with(&file.0, ENDING) {
            let (id, version) = program(file).map_err(wrong)?;
            let version = version.or_later(found.remove(&id), &id)?;
            found.insert(id, version);
        }
    }
    let mut text = format!("DuffOS catalogue {}\ndate = {}\n", duffos_catalogue::FORMAT, date_text(date));
    if let Some(newest) = &newest {
        text += &format!("system = {}, {}\n", newest.version, newest.place());
    }
    for (id, newest) in &found {
        text += &format!("\n[{id}]\n{}version = {}\nfile = {}\n", newest.lines, newest.version, newest.place());
    }
    if text.len() > MAX_BYTES {
        return Err(format!("the catalogue would have {} bytes, and no computer reads more than {MAX_BYTES}", text.len()).into());
    }
    Ok(text)
}

/// Whether the name of a file has this ending.
fn ends_with(name: &str, ending: &str) -> bool {
    Path::new(name).extension().is_some_and(|found| found.eq_ignore_ascii_case(ending))
}

/// Looks whether each program can be installed on a computer that has the newest DuffOS
/// and none of the others.
fn check(catalogue: &Catalogue) -> Result<()> {
    let runs = catalogue.system.as_ref().map_or(dist::VERSION, |system| &system.version);
    let installed: Vec<(String, String)> = programs::SYSTEM.iter().map(|own| (own.id.into(), runs.into())).collect();
    for Program { id, .. } in catalogue.programs() {
        resolve(catalogue, &installed, runs, id).map_err(|why| format!("nobody could install \"{id}\": {why}"))?;
    }
    Ok(())
}

/// Every package and every update below a folder, in the order of their paths, each with
/// its path from there as it is in an address.
fn offered(folder: &Path) -> Result<Vec<Offered>> {
    let mut found = Vec::new();
    let mut folders: Vec<(PathBuf, String)> = vec![(folder.into(), String::new())];
    while let Some((folder, before)) = folders.pop() {
        let entries = fs::read_dir(&folder).map_err(|why| format!("the folder {} cannot be read: {why}", folder.display()))?;
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_str().ok_or_else(|| format!("{}: its name is no text", entry.path().display()))?;
            let path = format!("{before}{name}");
            if entry.file_type()?.is_dir() {
                folders.push((entry.path(), format!("{path}/")));
            } else if ends_with(name, ENDING) || ends_with(name, system::ENDING) {
                let bytes = fs::read(entry.path()).map_err(|why| format!("cannot read {}: {why}", entry.path().display()))?;
                found.push((path, bytes));
            }
        }
    }
    found.sort_by(|one, other| one.0.cmp(&other.0));
    Ok(found)
}

/// Writes the catalogue of a folder into it, dated `now`, and signs it with the key in the file
/// `key`, if there is one. Returns the catalogue as computers will read it. `numbers` is what was
/// published before.
fn write(folder: &Path, now: &Date, key: Option<PathBuf>, numbers: &published::List) -> Result<Catalogue> {
    let files = offered(folder)?;
    for (path, package) in files.iter().filter(|(path, _)| ends_with(path, ENDING)) {
        numbers.check(package).map_err(|error| format!("{path}: {error}"))?;
    }
    let text = text_of(&files, now)?;
    let catalogue = signing::read_unsigned(&text).map_err(|why| format!("no catalogue can be made of these files: {why}"))?;
    check(&catalogue)?;
    let place = folder.join(CATALOGUE);
    let before = fs::read_to_string(&place).unwrap_or_default();
    let date_before = before.lines().find_map(|line| line.trim().strip_prefix("date")?.trim_start().strip_prefix('='));
    // Whoever has seen that one would refuse this one for ever.
    if let Some(date) = date_before.and_then(|date| read_date(date.trim())).filter(|date| *date > catalogue.date) {
        return Err(format!(
            "the catalogue that is there is of {}, and one of {} would be refused as an older one. Is the clock right?",
            date_text(&date),
            date_text(&catalogue.date)
        )
        .into());
    }
    // The signature is that of the text from before.
    let signatures = folder.join(SIGNATURES);
    if before != text && signatures.exists() {
        fs::remove_file(&signatures).map_err(|why| format!("cannot remove {}: {why}", signatures.display()))?;
    }
    fs::write(&place, &text).map_err(|why| format!("cannot write {}: {why}", place.display()))?;
    match key {
        Some(key) => signing::sign(&[place], Some(key))?,
        None => println!(
            "{}: not signed (no key given, see DUFFOS_SIGNING_KEY). No DuffOS believes it before `cargo xtask sign` has signed it.",
            place.display()
        ),
    }
    Ok(catalogue)
}

/// `cargo xtask catalogue <folder> [--key <file>]`.
pub fn run(paths: &Paths, folder: &Path, key: Option<PathBuf>) -> Result<()> {
    let key = key.or_else(|| env::var_os(signing::KEY_VARIABLE).filter(|key| !key.is_empty()).map(PathBuf::from));
    let now = volume::today().ok_or("the clock of this computer says nothing that is a date")?;
    let catalogue = write(folder, &now, key, &published::List::read(&built::folder(paths)?)?)?;
    match &catalogue.system {
        Some(system) => println!("DuffOS {}: {}", system.version, system.file.path),
        None => println!("DuffOS: no update"),
    }
    for program in catalogue.programs() {
        println!("{} {}: {}", program.name, program.version, program.file.path);
    }
    println!("What goes on the web server is the folder {}, as it is.", folder.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use duffos_pack::versions::{FOLDERS, KERNEL_FILE, MANAGER_FILE, VERSION_FILE, version_text};
    use duffos_pack::{Description, build};

    use super::*;

    fn package(id: &str, version: &str, needs: &str) -> Vec<u8> {
        let description = Description {
            id: id.into(),
            name: id.to_uppercase(),
            version: version.into(),
            program: "a.app".into(),
            about: if id == "words" { "Writes letters.".into() } else { String::new() },
            needs: Need::list(needs).unwrap(),
        };
        build(&description, &[("a.app", version.as_bytes())]).unwrap()
    }

    /// One whose program has a note with these lines.
    fn package_with(lines: &str) -> Vec<u8> {
        let mut program = vec![0; duffos_exe::BUILT_HEADER_BYTES + 512];
        let note = format!("abi = 1\nid = words\nname = WORDS\nversion = 1.2.0\nprompt = yes\n{lines}");
        let length = duffos_exe::build(&[0xc3], &note, &mut program).unwrap();
        let description = Description {
            id: "words".into(),
            name: "WORDS".into(),
            version: "1.2.0".into(),
            program: "a.app".into(),
            about: String::new(),
            needs: Vec::new(),
        };
        build(&description, &[("a.app", &program[..length])]).unwrap()
    }

    fn update_to(version: &str) -> Vec<u8> {
        let description = system::Description {
            version: version.into(),
            from: "0.6.0".into(),
            date: "2027-01-15".into(),
            about: String::new(),
        };
        let own = version_text(version);
        let notes = FOLDERS.map(|folder| format!("{folder}/{VERSION_FILE}"));
        let mut files: Vec<(&str, &[u8])> = vec![(KERNEL_FILE, b"MZ plays the kernel"), (MANAGER_FILE, b"MZ")];
        files.extend(notes.iter().map(|name| (name.as_str(), own.as_bytes())));
        system::build(&description, &files).unwrap_or_else(|why| panic!("{why}"))
    }

    fn day(text: &str) -> Date {
        read_date(text).unwrap()
    }

    fn text(files: &[(&str, Vec<u8>)]) -> Result<String> {
        let files: Vec<Offered> = files.iter().map(|(path, bytes)| ((*path).into(), bytes.clone())).collect();
        text_of(&files, &day("2027-01-15 14:30"))
    }

    #[test]
    fn the_newest_of_each_is_in_it() {
        let files = [
            ("words-1.2.0/words-1.2.0.duff", package("words", "1.2.0", "dictionary >= 1.0")),
            ("words-1.10.0/words-1.10.0.duff", package("words", "1.10.0", "dictionary >= 1.0")),
            ("dictionary.duff", package("dictionary", "1.4", "")),
            ("DuffOS-0.8.0.dsu", update_to("0.8.0")),
            ("DuffOS-0.7.0.dsu", update_to("0.7.0")),
            ("readme.txt", b"nothing to install".to_vec()),
        ];
        let catalogue = signing::read_unsigned(&text(&files).unwrap()).unwrap();
        assert_eq!(date_text(&catalogue.date), "2027-01-15 14:30");
        let system = catalogue.system.as_ref().unwrap();
        assert_eq!((system.version.as_str(), system.file.path.as_str()), ("0.8.0", "DuffOS-0.8.0.dsu"));
        assert_eq!((system.file.bytes, system.file.sum), (files[3].1.len() as u64, Sha256::of(&files[3].1)));
        assert_eq!(catalogue.programs().len(), 2);
        let words = catalogue.get("words").unwrap();
        assert_eq!((words.version.as_str(), words.name.as_str(), words.about.as_str()), ("1.10.0", "WORDS", "Writes letters."));
        assert_eq!(words.file.path, "words-1.10.0/words-1.10.0.duff");
        assert_eq!((words.file.bytes, words.file.sum), (files[1].1.len() as u64, Sha256::of(&files[1].1)));
        assert_eq!(Need::text(&words.needs), "dictionary >= 1.0");
        check(&catalogue).unwrap();
        // One of nothing is a catalogue too: there is nothing newer.
        assert_eq!(signing::read_unsigned(&text(&[]).unwrap()).unwrap().programs().len(), 0);
    }

    #[test]
    fn what_no_computer_could_use_is_refused() {
        let why = |files: &[(&str, Vec<u8>)]| text(files).unwrap_err().to_string();
        let words = package("words", "1.2.0", "");
        assert!(why(&[("a.duff", words.clone()), ("b.duff", words.clone())]).contains("a.duff and b.duff are both words 1.2.0"));
        assert!(why(&[("notepad.duff", package("notepad", "9.0", ""))]).contains("\"notepad\""));
        let mut damaged = words.clone();
        *damaged.last_mut().unwrap() ^= 1;
        assert!(why(&[("words.duff", damaged)]).starts_with("words.duff: "));
        assert!(why(&[("DuffOS.dsu", words.clone())]).starts_with("DuffOS.dsu: "));
        // A path that cannot be in an address is found when it is read again.
        assert!(signing::read_unsigned(&text(&[("my words.duff", words)]).unwrap()).is_err());
        // A program that needs what is nowhere.
        for (needs, is_there) in [("dictionary", false), ("notepad >= 0.1", true), ("system >= 0.1", true), ("system >= 99", false)] {
            let catalogue = signing::read_unsigned(&text(&[("words.duff", package("words", "1.2.0", needs))]).unwrap()).unwrap();
            assert_eq!(check(&catalogue).is_ok(), is_there, "{needs}");
        }
    }

    #[test]
    fn it_says_what_a_program_asks_for_and_where_it_goes() {
        let text = |lines: &str| text(&[("words.duff", package_with(lines))]);
        let said = |lines: &str| {
            let catalogue = signing::read_unsigned(&text(lines).unwrap()).unwrap();
            let words = catalogue.get("words").unwrap();
            (words.asks.clone(), words.reaches.clone())
        };
        let some = |text: &str| Some(String::from(text));
        let servers = "api.words.example, *.words.example:443";
        assert_eq!(said(&format!("asks = network\nreaches = {servers}\n")), (some("network"), some(servers)));
        // One that asks for nothing is another one than one from before there were permissions.
        assert_eq!((said("asks = \n"), said("")), ((some(""), None), (None, None)));
        for (lines, why) in [("asks = netwrok\n", "netwrok"), ("reaches = api.words.example\n", "network"), ("asks = network\nreaches = *\n", "*")] {
            let error = text(lines).unwrap_err().to_string();
            assert!(error.starts_with("words.duff: ") && error.contains(why), "{error}");
        }
    }

    #[test]
    fn a_folder_gets_its_catalogue_and_the_signature() {
        let folder = env::temp_dir().join(format!("duffos-catalogue-{}", std::process::id()));
        fs::create_dir_all(folder.join("words-1.2.0")).unwrap();
        fs::write(folder.join("words-1.2.0/words-1.2.0.duff"), package("words", "1.2.0", "")).unwrap();
        let key = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/keys/test-maker.key");
        let is_signed = || folder.join(SIGNATURES).exists();

        let none = published::List::default();
        write(&folder, &day("2027-01-15 14:30"), Some(key.clone()), &none).unwrap();
        assert!(is_signed());
        // The same again, and one that is later. Without a key the signature of the one before goes.
        write(&folder, &day("2027-01-15 14:30"), None, &none).unwrap();
        assert!(is_signed());
        let catalogue = write(&folder, &day("2027-01-16"), None, &none).unwrap();
        assert!(!is_signed());
        assert_eq!(catalogue.get("words").unwrap().file.path, "words-1.2.0/words-1.2.0.duff");
        // One of the numbers was published with something else under it.
        let numbers = published::List::parse(&format!("words 1.2.0 {}", "0".repeat(64))).unwrap();
        let why = write(&folder, &day("2027-01-16"), None, &numbers).unwrap_err().to_string();
        assert!(why.starts_with("words-1.2.0/words-1.2.0.duff: words 1.2.0 was published with something else in it"), "{why}");
        // An older one would be refused by whoever has seen this one.
        let why = write(&folder, &day("2027-01-15"), Some(key), &none).unwrap_err().to_string();
        assert!(why.contains("2027-01-16"), "{why}");
        fs::remove_dir_all(&folder).unwrap();
    }
}
