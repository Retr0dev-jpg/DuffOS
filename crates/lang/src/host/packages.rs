//! Which texts the kernel and each program can show: those in its own source
//! and in the source of every crate it is made of.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use super::rust::{self, Said, Source};
use crate::files;

/// The file that lists the programs, in their folder.
const LIST_FILE: &str = "programs.txt";
/// How the paths of those end that are libraries.
const LIBRARY_ENDING: &str = ".dlib";
/// The crate whose texts are shown before the desktop. They have a file of their own,
/// which is built into it, whoever is made of that crate.
const BOOT_CRATE: &str = "crates/bootui";

/// The repository of the system or the one of the programs.
pub struct Repository {
    root: PathBuf,
    /// The crates its workspace names with their folder.
    workspace: BTreeMap<String, PathBuf>,
}

impl Repository {
    pub fn open(root: &Path) -> Result<Self, String> {
        let root = real(root)?;
        let manifest = read(&root.join("Cargo.toml"))?;
        let workspace = section(&manifest, "workspace.dependencies")
            .filter_map(|(name, value)| Some((name.to_string(), root.join(quoted_after(value, "path")?))))
            .collect();
        Ok(Self { root, workspace })
    }

    /// The path of a file from beside the repository on: with the name of its
    /// folder, which says which of the two it is.
    pub fn name(&self, file: &Path) -> String {
        file.strip_prefix(self.root.parent().unwrap_or(&self.root)).unwrap_or(file).display().to_string()
    }

    pub fn languages(&self) -> PathBuf {
        self.root.join("languages")
    }

    /// The folders of the packages of the list of programs. A library is none of them: it shows nothing, and
    /// what it has to say it tells a program with numbers.
    fn programs(&self) -> Result<Vec<PathBuf>, String> {
        let list = read(&self.root.join(LIST_FILE))?;
        let lines = list.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#'));
        let lines = lines.filter(|line| !line.ends_with(LIBRARY_ENDING));
        Ok(lines.filter_map(|line| line.split_whitespace().next()).map(|package| self.root.join(package)).collect())
    }
}

/// The path of a folder as the system has it, so that two ways to the same one
/// are the same.
fn real(folder: &Path) -> Result<PathBuf, String> {
    fs::canonicalize(folder).map_err(|error| format!("cannot find {}: {error}", folder.display()))
}

fn read(file: &Path) -> Result<String, String> {
    fs::read_to_string(file).map_err(|error| format!("cannot read {}: {error}", file.display()))
}

/// The lines `name = value` and `name.workspace = true` in a section of a
/// `Cargo.toml`. This reads the way the manifests of the two repositories are
/// written, which is a part of what TOML allows.
fn section<'a>(manifest: &'a str, name: &str) -> impl Iterator<Item = (&'a str, &'a str)> {
    let heading = format!("[{name}]");
    let lines = manifest.lines().map(str::trim).skip_while(move |line| *line != heading).skip(1);
    lines.take_while(|line| !line.starts_with('[')).filter(|line| !line.starts_with('#')).filter_map(|line| {
        let end = line.find(|ch: char| !(ch.is_alphanumeric() || ch == '-' || ch == '_'))?;
        let (name, value) = line.split_at(end);
        (!name.is_empty() && value.contains('=')).then_some((name, value))
    })
}

/// What stands in quotes behind `key =`.
fn quoted_after<'a>(value: &'a str, key: &str) -> Option<&'a str> {
    let (_, rest) = value.split_once(&format!("{key} = \""))?;
    rest.split_once('"').map(|(quoted, _)| quoted)
}

/// A crate: what is marked in its sources, and the crates it is made of.
struct Package {
    /// Whether it is in the repository of the programs.
    of_programs: bool,
    /// Each source, with its file.
    sources: Vec<(PathBuf, Source)>,
    needs: Vec<PathBuf>,
}

/// Reads every source in `folder` and in the folders inside it, except those
/// of modules that are only there for tests.
fn sources(folder: &Path, found: &mut Vec<(PathBuf, Source)>) -> Result<(), String> {
    let entries = fs::read_dir(folder).map_err(|error| format!("cannot read {}: {error}", folder.display()))?;
    let mut paths: Vec<PathBuf> = entries.filter_map(|entry| Some(entry.ok()?.path())).collect();
    paths.sort();
    let first = found.len();
    for path in paths.iter().filter(|path| path.extension().is_some_and(|ending| ending == "rs")) {
        found.push((path.clone(), rust::read(&read(path)?)));
    }
    // A module `tests` of `lib.rs`, `main.rs` or `mod.rs` is beside that file,
    // one of any other file in the folder of that name.
    let mut tests: BTreeSet<PathBuf> = BTreeSet::new();
    for (path, source) in &found[first..] {
        let root = path.file_stem().is_some_and(|name| name == "lib" || name == "main" || name == "mod");
        let beside = if root { folder.to_path_buf() } else { path.with_extension("") };
        tests.extend(source.tests.iter().map(|name| beside.join(name)));
    }
    found.retain(|(path, _)| !tests.contains(&path.with_extension("")));
    for inside in paths.iter().filter(|path| path.is_dir() && !tests.contains(*path)) {
        let first = found.len();
        sources(inside, found)?;
        let kept = found.split_off(first);
        found.extend(kept.into_iter().filter(|(path, _)| !tests.contains(&path.with_extension(""))));
    }
    Ok(())
}

impl Package {
    fn read(folder: &Path, repository: &Repository, of_programs: bool) -> Result<Self, String> {
        let manifest = read(&folder.join("Cargo.toml"))?;
        let mut needs = Vec::new();
        for (name, value) in section(&manifest, "dependencies") {
            let named = quoted_after(value, "path").map(|path| folder.join(path));
            // A crate from elsewhere has no folder here, and no texts of ours.
            if let Some(needed) = named.or_else(|| repository.workspace.get(name).cloned()) {
                needs.push(real(&needed)?);
            }
        }
        // Where its source is, if that is not where Cargo looks for it.
        let place = manifest.lines().find_map(|line| line.strip_prefix("path = \"")?.strip_suffix('"'));
        let main = folder.join(place.unwrap_or("src/lib.rs"));
        let mut found = Vec::new();
        sources(&real(main.parent().unwrap_or(folder))?, &mut found)?;
        Ok(Self { of_programs, sources: found, needs })
    }
}

/// A marked text: where it stands, and who shows it.
#[derive(Debug, Default)]
pub struct Shown {
    /// The files and lines it is marked in. Two programs may be built from
    /// one source, which is still one place.
    pub places: BTreeSet<(String, usize)>,
    /// The names of the files that those who show it have for their texts:
    /// `system` for the kernel, the id of a program.
    pub by: BTreeSet<String>,
}

/// All that is marked in the two repositories.
#[derive(Debug, Default)]
pub struct Marked {
    /// The texts in the sources of the system, and in those of the programs.
    pub texts: [BTreeMap<String, Shown>; 2],
    /// Where a text is handed to `tr` that nobody can find.
    pub hidden: BTreeSet<String>,
    /// The names of the programs. They may be translated, and need not be.
    pub names: BTreeSet<String>,
    /// Everybody who has texts to show, by the name of the file for them.
    pub speakers: BTreeSet<String>,
}

/// The crates that were read, by their folder.
type Packages = BTreeMap<PathBuf, Package>;

/// Reads the package in `folder` and all it is made of. Returns their folders.
fn gather(folder: PathBuf, repositories: &[Repository; 2], packages: &mut Packages) -> Result<BTreeSet<PathBuf>, String> {
    let (mut all, mut open) = (BTreeSet::new(), vec![folder]);
    while let Some(folder) = open.pop() {
        if !all.insert(folder.clone()) {
            continue;
        }
        if !packages.contains_key(&folder) {
            let of_programs = folder.starts_with(&repositories[1].root);
            let package = Package::read(&folder, &repositories[usize::from(of_programs)], of_programs)?;
            packages.insert(folder.clone(), package);
        }
        open.extend(packages[&folder].needs.iter().cloned());
    }
    Ok(all)
}

/// Reads the sources of the kernel, of what is shown before the desktop, and of every
/// program.
pub fn marked(repositories: &[Repository; 2]) -> Result<Marked, String> {
    let mut packages = Packages::new();
    let mut marked = Marked::default();
    let [system, programs] = repositories;
    let boot = system.root.join(BOOT_CRATE);
    let mut speakers = vec![(system.root.join("kernel"), Some(files::SYSTEM)), (boot.clone(), Some(files::BOOT))];
    speakers.extend(programs.programs()?.into_iter().map(|folder| (folder, None)));
    for (folder, speaker) in speakers {
        let mut all = gather(real(&folder)?, repositories, &mut packages)?;
        if speaker != Some(files::BOOT) {
            all.remove(&boot);
        }
        let sources = || all.iter().flat_map(|folder| &packages[folder].sources).map(|(_, source)| source);
        let resolve = |said: &Said| match said {
            Said::Text(text) => Some(text.clone()),
            Said::Constant(name) => sources().find_map(|source| source.constants.get(name).cloned()),
        };
        let speaker = if let Some(speaker) = speaker {
            speaker.to_string()
        } else {
            let (id, name) = sources()
                .find_map(|source| source.program.as_ref())
                .ok_or_else(|| format!("no source of {} says the id and the name of a program", folder.display()))?;
            marked.names.extend(resolve(name));
            resolve(id).ok_or_else(|| format!("the id of the program in {} is not a text", folder.display()))?
        };
        for package in all.iter().map(|folder| &packages[folder]) {
            let texts = package.sources.iter().flat_map(|(_, source)| &source.texts);
            for (_, text) in texts {
                let shown = marked.texts[usize::from(package.of_programs)].entry(text.clone()).or_default();
                shown.by.insert(speaker.clone());
            }
        }
        marked.speakers.insert(speaker);
    }
    for package in packages.values() {
        let of = usize::from(package.of_programs);
        for (file, source) in &package.sources {
            let file = repositories[of].name(file);
            for (line, text) in &source.texts {
                if let Some(shown) = marked.texts[of].get_mut(text) {
                    shown.places.insert((file.clone(), *line));
                }
            }
            marked.hidden.extend(source.hidden.iter().map(|line| format!("{file}:{line}")));
        }
    }
    Ok(marked)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_manifest_names_the_crates_it_needs() {
        let manifest = "[package]\nname = \"a\"\n\n[dependencies]\n# One of ours.\n\
                        duffos-abi = { path = \"../abi\", optional = true }\n\
                        duffos-sdk = { workspace = true, features = [\"gui\"] }\nfiles.workspace = true\n\
                        smoltcp = { version = \"=0.14.0\", features = [\n    \"alloc\",\n    # Why.\n] }\n\n\
                        [dev-dependencies]\nfatfs = \"0.3\"\n";
        let names: Vec<&str> = section(manifest, "dependencies").map(|(name, _)| name).collect();
        assert_eq!(names, ["duffos-abi", "duffos-sdk", "files", "smoltcp"]);
        let paths: Vec<_> = section(manifest, "dependencies").map(|(_, value)| quoted_after(value, "path")).collect();
        assert_eq!(paths, [Some("../abi"), None, None, None]);
        assert_eq!(section(manifest, "workspace.dependencies").count(), 0);
    }
}
