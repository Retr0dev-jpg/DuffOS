//! The check that every text has its translation: `cargo xtask words` in both
//! repositories, and a test of both.
//!
//! It reads the sources of the kernel, of the programs and of the crates they
//! are made of, collects what is marked with `t!`, `tf!` and `tr`, and holds
//! that against the files in `languages/<tag>` of the two repositories. So it
//! knows who can show a text, and says so when it is translated only where
//! one of them does not look: a text in a crate that several programs are
//! made of belongs into `common.txt`. Where one of two programs reads the file of the
//! other as well ([`files::shared`]), it belongs there.
//!
//! A text that is handed to `tr` and is not marked itself is told, where that
//! can be seen in the source: in an `if` inside of the brackets, or as a
//! constant of the same source. One that comes there through a variable, a
//! field or a constant from elsewhere is not found, nor is an English word that
//! is a value of `tf!`: the first is to be marked with `t!` where it stands, the
//! second to be handed to `tr`.
//!
//! A text is translated in the repository whose sources it is in, so that a
//! change and its translations are one commit. What the system has translated
//! need not be translated again for the programs, and what is in `common.txt` not
//! once more in the file of a program: two translations of one text would drift
//! apart. A program that needs another word for the same English one says so with a
//! hint ([`crate::APART`]). A file that both repositories have (`common.txt`) is on
//! the volume as both, one after the other.
//!
//! Every folder in `languages` has to be complete. Whoever begins with a new
//! language makes the folder with a `language.txt`, runs the check, and gets
//! all lines there are to fill in.

mod packages;
mod rust;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use packages::{Marked, Repository};

use crate::catalogue::{self, parse};
use crate::lines::said;
use crate::{APART, Locale, files, fill, locale, parted};

/// Something a file of a language has wrong, or lacks.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Finding {
    /// The file, from beside the repositories on.
    pub file: String,
    /// The line, from 1; 0 for what is not in the file.
    pub line: usize,
    pub what: String,
}

/// How things stand with one language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Language {
    pub tag: String,
    /// What it calls itself.
    pub name: String,
    /// What there is to do, in the order of the files and their lines.
    pub findings: Vec<Finding>,
}

/// What the check found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// How many texts are marked in the sources.
    pub texts: usize,
    /// Where a text is handed to `tr` that the check cannot find.
    pub hidden: Vec<String>,
    pub languages: Vec<Language>,
}

impl Report {
    /// Whether every language has every text, and nothing else.
    pub fn is_complete(&self) -> bool {
        self.hidden.is_empty() && self.languages.iter().all(|language| language.findings.is_empty())
    }
}

/// `1 text`, `3 texts`
fn count(number: usize, one: &str) -> String {
    format!("{number} {one}{}", if number == 1 { "" } else { "s" })
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "{} marked for translation.", count(self.texts, "text"))?;
        for place in &self.hidden {
            writeln!(f, "{place}: this text is handed to tr() in a way that nobody finds it; mark it with t!()")?;
        }
        for Language { tag, name, findings } in &self.languages {
            if findings.is_empty() {
                writeln!(f, "{name} ({tag}): complete.")?;
                continue;
            }
            writeln!(f, "{name} ({tag}): {} to do.", count(findings.len(), "thing"))?;
            let mut file = "";
            for finding in findings {
                if finding.file != file {
                    file = &finding.file;
                    writeln!(f, "\n{file}")?;
                }
                if finding.line == 0 {
                    writeln!(f, "{}", finding.what)?;
                } else {
                    writeln!(f, "line {}: {}", finding.line, finding.what)?;
                }
            }
        }
        Ok(())
    }
}

/// A text as it is written in a file of translations.
struct Quoted<'a>(&'a str);

impl fmt::Display for Quoted<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let escaped = self.0.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\t', "\\t");
        write!(f, "\"{escaped}\"")
    }
}

/// The names of the values a text asks for.
fn values(text: &str) -> BTreeSet<&str> {
    fill::names(text).collect()
}

/// What is wrong with a translation, whoever shows it.
fn wrong(english: &str, translated: &str) -> Option<String> {
    if values(english) != values(translated) {
        return Some(format!("the translation of {} does not have the same names in braces", Quoted(english)));
    }
    // A brace that belongs to no name is shown as it is. If the English text
    // has none, none is meant.
    let asked: Vec<&str> = values(english).into_iter().collect();
    if fill::fits(english, &asked) && !fill::fits(translated, &asked) {
        return Some(format!("the translation of {} has a brace that belongs to no name", Quoted(english)));
    }
    let (shown, apart) = parted(english);
    let signs = |text: &str| text.matches(APART).count();
    // Whoever translated it took what follows the sign for a hint, and in
    // English it is shown.
    if apart.is_none() && signs(translated) < signs(english) {
        return Some(format!(
            "the \"{APART}\" of {} is shown as it is in English: what tells a text apart is one word",
            Quoted(english)
        ));
    }
    (apart.is_some() && signs(translated) > signs(shown)).then(|| {
        format!(
            "the translation of {} is shown as it is, and what follows the \"{APART}\" does not belong in it",
            Quoted(english)
        )
    })
}

/// The files of one language in one repository: the texts each has with their
/// lines, by the name of the file without its ending.
type Folder = BTreeMap<String, BTreeMap<String, usize>>;

/// Everything that is known while one language is looked at.
struct Check<'a> {
    marked: &'a Marked,
    repositories: &'a [Repository; 2],
    tag: &'a str,
    findings: Vec<Finding>,
}

impl Check<'_> {
    fn path(&self, of: usize, file: &str) -> PathBuf {
        self.repositories[of].languages().join(self.tag).join(format!("{file}{}", files::ENDING))
    }

    fn find(&mut self, of: usize, file: &str, line: usize, what: String) {
        let file = self.repositories[of].name(&self.path(of, file));
        self.findings.push(Finding { file, line, what });
    }

    /// Reads `language.txt` and returns what the language calls itself.
    fn language(&mut self) -> String {
        let Ok(text) = fs::read_to_string(self.path(0, files::LANGUAGE)) else {
            self.find(0, files::LANGUAGE, 0, "this file is not there, and it says what the language is called".into());
            return self.tag.into();
        };
        let (locale, bad) = Locale::parse(&text);
        for bad in bad {
            self.find(0, files::LANGUAGE, bad.line, bad.problem.to_string());
        }
        let there: BTreeSet<&str> =
            said(&text).filter_map(|(_, line)| line.split_once('=')).map(|(name, _)| name.trim()).collect();
        for name in locale::NAMES.iter().filter(|name| !there.contains(*name)) {
            self.find(0, files::LANGUAGE, 0, format!("there is no line \"{name} = ...\""));
        }
        locale.name().into()
    }

    /// Reads the files of one repository, and finds what is wrong in them and
    /// what nobody shows any more.
    fn folder(&mut self, of: usize) -> Result<Folder, String> {
        let mut folder = Folder::new();
        // One of the repositories may have no text in it.
        let Ok(entries) = fs::read_dir(self.repositories[of].languages().join(self.tag)) else {
            return Ok(folder);
        };
        let mut names: Vec<String> = entries.filter_map(|entry| entry.ok()?.file_name().into_string().ok()).collect();
        names.sort();
        for name in names {
            let Some(file) = name.strip_suffix(files::ENDING).filter(|file| of == 1 || *file != files::LANGUAGE) else {
                continue;
            };
            if file != files::COMMON && !self.marked.speakers.contains(file) {
                self.find(of, file, 0, "nobody reads this file: there is no program with this id".into());
                continue;
            }
            let path = self.path(of, file);
            let text = fs::read_to_string(&path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
            for bad in parse(&text).1 {
                self.find(of, file, bad.line, bad.problem.to_string());
            }
            let mut texts = BTreeMap::new();
            for (line, said) in said(&text) {
                let Ok((english, translated)) = catalogue::line(said) else {
                    continue;
                };
                if let Some(what) = wrong(&english, &translated) {
                    self.find(of, file, line, what);
                }
                let shown = self.marked.texts[of].get(&english);
                let reads = |by: &String| by == file || files::shared(by) == Some(file);
                let read = shown.is_some_and(|shown| file == files::COMMON || shown.by.iter().any(reads));
                if !read && !self.marked.names.contains(&english) {
                    let who = if file == files::COMMON { "nobody shows" } else { "whoever reads this file does not show" };
                    self.find(of, file, line, format!("{who} {}", Quoted(&english)));
                }
                if texts.insert(english.clone(), line).is_some() {
                    self.find(of, file, line, format!("{} is there twice", Quoted(&english)));
                }
            }
            folder.insert(file.into(), texts);
        }
        Ok(folder)
    }

    /// Finds the texts of one repository that somebody shows and does not find
    /// a translation of in `folders`.
    fn missing(&mut self, of: usize, folders: &[Folder]) {
        let marked = self.marked;
        for (text, shown) in &marked.texts[of] {
            let has = |file: &str| folders.iter().filter_map(|folder| folder.get(file)).any(|texts| texts.contains_key(text));
            // What is shown before the desktop cannot count on what all have in common.
            let boot_lacks = shown.by.contains(files::BOOT) && !has(files::BOOT);
            let finds = |speaker: &String| has(speaker) || files::shared(speaker).is_some_and(has);
            if !boot_lacks && (has(files::COMMON) || shown.by.iter().all(finds)) {
                continue;
            }
            // Where it belongs: with the only one who shows it, or with what
            // all have in common.
            let others_say = |speaker: &str| files::shared(speaker).is_some_and(|other| shown.by.contains(other));
            let mut by = shown.by.iter().filter(|speaker| if boot_lacks { *speaker == files::BOOT } else { !others_say(speaker) });
            let file = match (by.next(), by.next()) {
                (Some(only), None) => only,
                _ => files::COMMON,
            };
            let places: Vec<String> = shown.places.iter().map(|(file, line)| format!("{file}:{line}")).collect();
            self.find(of, file, 0, format!("# {}\n{} = \"\"", places.join(", "), Quoted(text)));
        }
    }

    /// Finds the texts in the files of one repository, the last of `folders`, that
    /// the `common.txt` of it or of one before it has as well, or a file that is read
    /// together with this one. Whoever changes one of the two translations does not see
    /// the other. What is shown before the desktop is left out: it has its own file alone.
    fn doubled(&mut self, of: usize, folders: &[Folder]) {
        for (file, texts) in folders[of].iter().filter(|(file, _)| *file != files::BOOT) {
            // Nothing stands before the common texts but those of the system.
            let before = if file == files::COMMON { &folders[..of] } else { folders };
            for with in [Some(files::COMMON), files::shared(file)].into_iter().flatten() {
                let read: Vec<_> = before.iter().filter_map(|folder| folder.get(with)).collect();
                for (text, line) in texts.iter().filter(|(text, _)| read.iter().any(|texts| texts.contains_key(*text))) {
                    self.find(of, file, *line, format!("{} is in {with}{} already", Quoted(text), files::ENDING));
                }
            }
        }
    }
}

/// Checks the languages of the repository of the system in the folder
/// `system` and of the one of the programs in `programs`. An error says what
/// could not be read; what the languages lack is in the report.
pub fn check(system: &Path, programs: &Path) -> Result<Report, String> {
    let repositories = [Repository::open(system)?, Repository::open(programs)?];
    let marked = packages::marked(&repositories)?;
    let mut tags = BTreeSet::new();
    for repository in &repositories {
        if let Ok(entries) = fs::read_dir(repository.languages()) {
            let folders = entries.flatten().filter(|entry| entry.path().is_dir());
            tags.extend(folders.filter_map(|entry| entry.file_name().into_string().ok()));
        }
    }
    let mut languages = Vec::new();
    for tag in tags {
        let mut check = Check { marked: &marked, repositories: &repositories, tag: &tag, findings: Vec::new() };
        let name = check.language();
        // The programs may count on what the system has translated, for they
        // are built against it; the system knows nothing of the programs.
        let mut folders = Vec::new();
        for of in 0..repositories.len() {
            folders.push(check.folder(of)?);
            check.missing(of, &folders);
            check.doubled(of, &folders);
        }
        let mut findings = check.findings;
        findings.sort();
        languages.push(Language { tag, name, findings });
    }
    let [ours, theirs] = &marked.texts;
    Ok(Report {
        texts: ours.keys().chain(theirs.keys()).collect::<BTreeSet<_>>().len(),
        hidden: marked.hidden.into_iter().collect(),
        languages,
    })
}

#[cfg(test)]
mod tests;
