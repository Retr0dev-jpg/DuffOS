//! Asks Cargo which crates are in what it builds, and where they lie.
//!
//! `cargo tree` answers the first question for exactly the packages, the target and the features of a build;
//! `cargo metadata` the second one. Both read the lock file and change nothing in it.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::json::Json;
use crate::text;

/// How the crates of DuffOS itself say in `Cargo.toml` where they are from. A crate in the repositories that says
/// something else was taken over from somebody.
const OWN_REPOSITORIES: [&str; 2] = ["https://github.com/Retr0dev-jpg/DuffOS", "https://github.com/Retr0dev-jpg/DuffOS-Apps"];

/// The licences of those (`LICENSING.md`): of the system, and of what goes into the programs of others.
const SYSTEM_LICENCE: &str = "GPL-3.0-only";
const SDK_LICENCE: &str = "MIT";
const SDK_TEXT: &str = include_str!("../../../LICENSE-MIT");

/// The font: it has a licence of its own, and the crate that brings it does not have the text.
const FONT: (&str, &str) = ("noto-sans-mono-bitmap", include_str!("../../../rootfs/System/Fonts/OFL.txt"));

/// The library of Rust, which no lock file names: `core`, `alloc` and `compiler_builtins`. The compiler comes
/// with a file that says who has written it (`share/doc/rust/COPYRIGHT-library.html` in its folder), and with the
/// texts. A test holds these against that file.
const RUST_LICENCE: &str = "(MIT OR Apache-2.0) AND Unicode-3.0";
const RUST_TEXTS: [&str; 2] = [include_str!("../texts/rust-mit.txt"), include_str!("../texts/rust-unicode.txt")];

/// A crate of somebody else that is in what is built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub name: String,
    pub version: String,
    /// What its `Cargo.toml` says about its licence.
    pub licence: String,
    pub texts: Vec<text::Text>,
}

/// A crate of somebody else that only works where DuffOS is built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Helper {
    pub name: String,
    pub version: String,
    pub licence: String,
}

/// Crates are in the order of their names, whether they are written small or large.
type Key = (String, String);

fn key(name: &str, version: &str) -> Key {
    (name.to_lowercase(), version.into())
}

/// The crates of others in one or several builds.
#[derive(Debug, Default)]
pub struct Parts {
    parts: BTreeMap<Key, Part>,
    helpers: BTreeMap<Key, Helper>,
    /// What the lock files name, whether anything here uses it or not.
    locked: BTreeSet<Key>,
    /// What is wrong, a line each.
    faults: Vec<String>,
    /// The version of the parts of DuffOS itself that go into the programs of others, if any of them is here.
    sdk: Option<String>,
}

impl Parts {
    /// The parts in the order of their names. If one cannot go along the error says which and why, for all of them at once.
    pub fn all(&self) -> Result<Vec<&Part>, String> {
        if self.faults.is_empty() {
            Ok(self.parts.values().collect())
        } else {
            Err(format!("what is in the programs cannot be given to others:\n{}", self.faults.join("\n")))
        }
    }

    /// What takes part in the builds and is in nothing that is given to others, in the order of the names.
    pub fn helpers(&self) -> impl Iterator<Item = &Helper> {
        self.helpers.iter().filter(|(key, _)| !self.parts.contains_key(key)).map(|(_, helper)| helper)
    }

    /// The names and versions of what a lock file names and neither the builds nor the build tools need: Cargo keeps it
    /// there for tests, and for computers of other kinds.
    pub fn unused(&self) -> impl Iterator<Item = &(String, String)> {
        self.locked.iter().filter(|key| !self.parts.contains_key(*key) && !self.helpers.contains_key(*key))
    }

    /// Adds what this build tool in a folder with a lock file needs, which stays on the computer that builds, and the
    /// names of everything that the lock file has.
    pub fn add_tool(&mut self, folder: &Path, package: &str) -> Result<(), String> {
        self.add_helpers(&list(folder, &[package], None, "normal,build")?);
        let file = folder.join("Cargo.lock");
        let lock = std::fs::read_to_string(&file).map_err(|error| format!("{} cannot be read: {error}", file.display()))?;
        self.locked.extend(fetched_in(&lock));
        Ok(())
    }

    /// Adds the SDK of DuffOS, if anything of it is here: whoever makes a program has it from somebody else, too. In
    /// the system itself it is no part of others.
    pub(crate) fn add_the_sdk(&mut self) {
        let Some(version) = self.sdk.clone() else { return };
        let known = crate::known::in_text(&crate::known::words(SDK_TEXT)).expect("the text of the MIT licence is known");
        let texts = vec![text::Text::new(known, SDK_TEXT)];
        let part = Part { name: "duffos-sdk".into(), version, licence: SDK_LICENCE.into(), texts };
        self.parts.insert(key(&part.name, &part.version), part);
    }

    /// Takes note of a crate of DuffOS itself. Each has to say which of the two licences it has.
    fn add_own(&mut self, part: &Listed<'_>) {
        match part.licence {
            SYSTEM_LICENCE => {}
            // The programs that have this licence have versions of their own.
            SDK_LICENCE if part.name.starts_with("duffos-") => self.sdk = Some(part.version.into()),
            SDK_LICENCE => {}
            other => self.faults.push(format!("    {} {}: it is of DuffOS and says \"{other}\" about its licence", part.name, part.version)),
        }
    }

    /// Adds what lines of `cargo tree` name to the helpers.
    fn add_helpers(&mut self, lines: &str) {
        for listed in lines.lines().filter_map(Listed::parse).filter(|listed| !listed.is_own()) {
            let Listed { name, version, licence, .. } = listed;
            self.helpers.insert(key(name, version), Helper { name: name.into(), version: version.into(), licence: licence.into() });
        }
    }

    /// Adds a crate that lies in this folder. `is_published`: whether it is on crates.io as it is used.
    fn add(&mut self, part: Listed<'_>, folder: &Path, is_published: bool) {
        let key = key(part.name, part.version);
        if self.parts.contains_key(&key) {
            return;
        }
        let beside: Vec<&str> = (part.name == FONT.0).then_some(FONT.1).into_iter().collect();
        let texts = text::texts_of(folder, part.licence, &beside).and_then(|texts| {
            let is_to_be_had = is_published || !texts.iter().any(|text| text.known.wants_source);
            is_to_be_had.then_some(texts).ok_or("its licence wants people to be told where its source is, and it is not on crates.io".into())
        });
        match texts {
            Ok(texts) => {
                let Listed { name, version, licence, .. } = part;
                self.parts.insert(key, Part { name: name.into(), version: version.into(), licence: licence.into(), texts });
            }
            Err(why) => {
                let line = format!("    {} {}: {why}", part.name, part.version);
                if !self.faults.contains(&line) {
                    self.faults.push(line);
                }
            }
        }
    }
}

/// A line of `cargo tree`: `name v1.2.3 (proc-macro) (/its/folder)|licence|where its source is kept`.
#[derive(Debug, PartialEq)]
struct Listed<'a> {
    name: &'a str,
    version: &'a str,
    licence: &'a str,
    repository: &'a str,
    /// Where it lies, if it was not fetched from anywhere.
    folder: Option<&'a Path>,
}

impl<'a> Listed<'a> {
    fn parse(line: &'a str) -> Option<Self> {
        // Behind a crate that was listed before stands a star.
        let (line, repository) = line.trim_end().trim_end_matches(" (*)").rsplit_once('|')?;
        let (package, licence) = line.rsplit_once('|')?;
        let (name, rest) = package.split_once(" v")?;
        let (version, rest) = rest.split_once(' ').unwrap_or((rest, ""));
        let rest = rest.trim_start_matches("(proc-macro)").trim_start();
        let folder = rest.strip_prefix('(').and_then(|rest| rest.strip_suffix(')')).map(Path::new).filter(|path| path.is_absolute());
        Some(Self { name, version, licence: licence.trim(), repository: repository.trim(), folder })
    }

    /// Whether it is of the repositories themselves.
    fn is_own(&self) -> bool {
        self.folder.is_some_and(|folder| OWN_REPOSITORIES.contains(&self.repository) && !text::has_a_licence(folder))
    }
}

/// A folder with a `Cargo.lock`, and where the crates in that lie.
pub struct Workspace {
    folder: PathBuf,
    /// Of those that were fetched, by name and version, and whether they are from crates.io.
    fetched: HashMap<(String, String), (PathBuf, bool)>,
}

impl Workspace {
    /// Reads where the crates lie that are wanted for these targets.
    pub fn read(folder: &Path, targets: &[&str]) -> Result<Self, String> {
        let mut args = vec!["metadata", "--locked", "--format-version", "1"];
        for target in targets {
            args.extend(["--filter-platform", target]);
        }
        let said = ask_cargo(folder, &args)?;
        let json = Json::parse(&said).ok_or("what cargo metadata says cannot be read")?;
        let packages = json.get("packages").ok_or("cargo metadata names no packages")?;
        let fetched = packages.list().iter().filter_map(|package| {
            let text = |name| package.get(name).and_then(Json::text);
            let is_published = text("source")?.contains("crates.io");
            let folder = Path::new(text("manifest_path")?).parent()?.into();
            Some(((text("name")?.into(), text("version")?.into()), (folder, is_published)))
        });
        Ok(Self { folder: folder.into(), fetched: fetched.collect() })
    }

    /// Adds the crates of others that are in these packages if Cargo builds them together for this target, and
    /// those that take part in that. The library of Rust is in each of them.
    pub fn add(&self, parts: &mut Parts, packages: &[&str], target: &str) -> Result<(), String> {
        for line in list(&self.folder, packages, Some(target), "normal,no-proc-macro")?.lines().filter(|line| !line.is_empty()) {
            let listed = Listed::parse(line).ok_or_else(|| format!("cargo tree says {line:?}, which cannot be read"))?;
            if listed.is_own() {
                parts.add_own(&listed);
                continue;
            }
            let taken_over = listed.folder.map(|folder| (folder, false));
            let fetched = || self.fetched.get(&(listed.name.into(), listed.version.into())).map(|(folder, is_published)| (folder.as_path(), *is_published));
            let (folder, is_published) = taken_over
                .or_else(fetched)
                .ok_or_else(|| format!("cargo metadata does not say where {} {} is", listed.name, listed.version))?;
            parts.add(listed, folder, is_published);
        }
        parts.add_helpers(&list(&self.folder, packages, Some(target), "normal,build")?);
        let rust = rust(&self.folder)?;
        parts.parts.insert(key(&rust.name, &rust.version), rust);
        Ok(())
    }

}

/// The crates that these packages of a folder need for a target, or for this computer, as [`Listed`] reads them.
fn list(folder: &Path, packages: &[&str], target: Option<&str>, edges: &str) -> Result<String, String> {
    let mut args = vec!["tree", "--locked", "--edges", edges, "--prefix", "none", "--format", "{p}|{l}|{r}"];
    args.extend(target.iter().flat_map(|target| ["--target", target]));
    args.extend(packages.iter().flat_map(|package| ["--package", package]));
    ask_cargo(folder, &args)
}

/// The crates in a lock file that come from somewhere else.
fn fetched_in(lock: &str) -> impl Iterator<Item = Key> {
    lock.split("[[package]]").filter_map(|package| {
        let field = |name: &str| package.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix(" = \"")?.strip_suffix('"'));
        field("source")?;
        Some(key(field("name")?, field("version")?))
    })
}

/// The library of the compiler that is used in this folder.
fn rust(folder: &Path) -> Result<Part, String> {
    let said = answer(Command::new("rustc").arg("--version").current_dir(folder))?;
    let version = said.split(' ').nth(1).ok_or("rustc does not say its version")?;
    let texts = RUST_TEXTS.iter().filter_map(|text| Some(text::Text::new(crate::known::in_text(&crate::known::words(text))?, text)));
    Ok(Part {
        name: "rust".into(),
        version: version.into(),
        licence: RUST_LICENCE.into(),
        texts: texts.collect(),
    })
}

fn ask_cargo(folder: &Path, args: &[&str]) -> Result<String, String> {
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    // Whoever has asked for colours (the CI does) would get them in the middle of what is read here.
    answer(Command::new(cargo).args(args).env("CARGO_TERM_COLOR", "never").current_dir(folder))
}

/// What a program writes to its output.
fn answer(command: &mut Command) -> Result<String, String> {
    let output = command.output().map_err(|error| format!("{command:?} cannot be started: {error}"))?;
    if !output.status.success() {
        return Err(format!("{command:?} failed:\n{}", String::from_utf8_lossy(&output.stderr)));
    }
    String::from_utf8(output.stdout).map_err(|_| format!("{command:?} does not write text"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lines_of_cargo_are_read() {
        let folder = if cfg!(windows) { r"C:\apps\pdf (new)" } else { "/apps/pdf (new)" };
        assert_eq!(
            Listed::parse("adler2 v2.0.1|0BSD OR MIT OR Apache-2.0|https://example.org/adler2"),
            Some(Listed {
                name: "adler2",
                version: "2.0.1",
                licence: "0BSD OR MIT OR Apache-2.0",
                repository: "https://example.org/adler2",
                folder: None
            })
        );
        let unnamed = format!("hayro-font v0.6.0 ({folder})|| (*)");
        assert_eq!(
            Listed::parse(&unnamed),
            Some(Listed { name: "hayro-font", version: "0.6.0", licence: "", repository: "", folder: Some(Path::new(folder)) })
        );
        let writes_code = format!("own v1.0.0-beta.1 (proc-macro) ({folder})|MIT|");
        assert_eq!(
            Listed::parse(&writes_code),
            Some(Listed { name: "own", version: "1.0.0-beta.1", licence: "MIT", repository: "", folder: Some(Path::new(folder)) })
        );
        // Where it was fetched from is no folder.
        let git = Listed::parse("far v1.0.0 (https://example.org/far#0123)|MIT|https://example.org/far").unwrap();
        assert_eq!((git.version, git.folder), ("1.0.0", None));
        assert_eq!(Listed::parse("nothing"), None);
    }

    #[test]
    fn a_crate_of_duffos_says_which_of_the_two_licences_it_has() {
        let own = |name, version, licence| Listed { name, version, licence, repository: OWN_REPOSITORIES[0], folder: Some(Path::new("/none")) };
        let foreign = Listed { repository: "https://example.org/pdf", ..own("pdf", "1.0.0", "MIT") };
        assert!(own("duffos-net", "0.7.0", "MIT").is_own() && !foreign.is_own());
        let mut parts = Parts::default();
        parts.add_own(&own("duffos-kernel", "0.7.0", "GPL-3.0-only"));
        parts.add_the_sdk();
        assert!(parts.all().unwrap().is_empty());
        // A program has its own version, and what it is built with is named once.
        for (name, version) in [("duffos-net", "0.7.0"), ("duffos-abi", "0.7.0"), ("clock", "2.2.0")] {
            parts.add_own(&own(name, version, "MIT"));
        }
        parts.add_the_sdk();
        let page = parts.page("Clock").unwrap();
        assert!(page.contains("\nduffos-sdk 0.7.0 ") && page.contains("Copyright (c) 2026 Retr0dev-jpg"), "{page}");
        assert_eq!(parts.all().unwrap().len(), 1);
        parts.add_own(&own("duffos-new", "0.7.0", ""));
        assert!(parts.all().unwrap_err().contains("duffos-new 0.7.0: it is of DuffOS"));
    }

    #[test]
    fn a_lock_file_names_what_is_from_elsewhere() {
        let lock = "version = 4\n\n[[package]]\nname = \"Far\"\nversion = \"1.2.0\"\nsource = \"registry+https://example.org\"\n\
                    checksum = \"00\"\ndependencies = [\n \"near\",\n]\n\n[[package]]\nname = \"near\"\nversion = \"0.6.0\"\n";
        assert_eq!(fetched_in(lock).collect::<Vec<_>>(), [("far".to_string(), "1.2.0".to_string())]);
    }

    #[test]
    fn there_is_no_file_if_one_of_the_parts_cannot_go_along() {
        let folder = env::temp_dir().join(format!("duffos-licences-{}-parts", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("LICENSE"), "Mozilla Public License Version 2.0\n").unwrap();
        let listed = |name, licence| Listed { name, version: "1.0.0", licence, repository: "", folder: None };
        let mut parts = Parts::default();
        parts.add(listed("good", "MPL-2.0"), &folder, true);
        let page = parts.page("Clock").unwrap();
        assert!(page.contains("https://crates.io/crates/good/1.0.0"), "{page}");
        // All that is wrong is said at once.
        parts.add(listed("wrong", "MIT"), &folder, true);
        parts.add(listed("unnamed", ""), &folder, true);
        parts.add(listed("changed", "MPL-2.0"), &folder, false);
        std::fs::remove_dir_all(&folder).unwrap();
        let why = parts.page("Clock").unwrap_err();
        let lines: Vec<&str> = why.lines().collect();
        assert_eq!(lines.len(), 4, "{why}");
        assert!(lines[1].starts_with("    wrong 1.0.0: its licence is MIT, and no text of that lies in "), "{why}");
        assert_eq!(lines[2], "    unnamed 1.0.0: its Cargo.toml names no licence");
        assert!(lines[3].starts_with("    changed 1.0.0: its licence wants people to be told where its source is"), "{why}");
    }

    /// What the compiler says about its library, and what is written here of it.
    #[test]
    fn the_library_of_rust_is_of_those_who_are_named_here() {
        let sysroot = answer(Command::new("rustc").args(["--print", "sysroot"])).unwrap();
        let folder = Path::new(sysroot.trim()).join("share/doc/rust");
        // A compiler that somebody has packed anew may leave these files out.
        let Ok(page) = std::fs::read_to_string(folder.join("COPYRIGHT-library.html")) else { return };
        // The files of the library itself: those of the crates behind them are in `std` alone.
        let (_, own) = page.split_once("<h2 id=\"in-tree-files\">").expect("the page says what is in the library");
        let (own, _) = own.split_once("<h2 id=\"out-of-tree-dependencies\">").expect("and what comes from elsewhere");
        let text: String = own.split('<').filter_map(|part| part.split_once('>')).map(|(_, text)| text).collect();
        let said = |name: &str| -> Vec<String> {
            let lines = text.lines().filter_map(|line| line.trim().strip_prefix(name)).map(|line| line.trim().to_string());
            lines.collect()
        };
        let places = said("File/Directory:");
        // All of it, the tables of Unicode in `core` with the file that is not one of them, and three places in `std`,
        // which is in nothing that is built here.
        assert_eq!(
            places,
            [
                ".",
                "library/core/src/unicode",
                "mod.rs",
                "library/backtrace",
                "library/std/src/sync/mpmc",
                "library/std/src/sys/sync/mutex/fuchsia.rs"
            ]
        );
        let holders = said("Copyright:");
        assert!(RUST_TEXTS[0].starts_with(&format!("Copyright: {}\n", holders[0])), "{}", holders[0]);
        assert_eq!(holders[1], "1991-2024 Unicode, Inc");
        assert!(RUST_TEXTS[1].contains("Copyright © 1991-2024 Unicode, Inc."));
        assert_eq!(said("License:")[..2], ["Apache-2.0 OR MIT", "Unicode-3.0"]);
        let unicode = std::fs::read_to_string(folder.join("licenses/Unicode-3.0.txt")).unwrap();
        assert_eq!(unicode.trim(), RUST_TEXTS[1].trim());
    }
}
