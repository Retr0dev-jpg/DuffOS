//! `cargo xtask docs`: the table in `docs/README.md` that leads from the code to its pages, and whether what the
//! documents and the comments name is there.
//!
//! A page says in a line that begins with `**Code:**` which code it is about. From these lines the table is made.
//! It is a test here as well, so that `cargo test` fails when a path, a link or a folder without a page is found.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::{Paths, Result};

/// What a page says its code with.
const CODE: &str = "**Code:**";
/// Behind this line of the index the table stands, up to the end of the file.
const MARK: &str = "<!-- Written by `cargo xtask docs`. -->\n";
const INDEX: &str = "docs/README.md";
/// What begins like this is in the repository of the programs, which need not be there.
const PROGRAMS: &str = "DuffOS-Apps/";
/// A path in the text of a document or of a comment is one that begins with one of these.
const ROOTS: [&str; 10] =
    ["crates/", "docs/", "kernel/", "languages/", "packaging/", "rootfs/", "scripts/", "sdk/", "tests/", "xtask/"];
/// What is made, and what belongs to others.
const LEFT_OUT: [&str; 4] = ["target", "build", ".git", "frozen"];
/// The files whose comments are read.
const WITH_COMMENTS: [&str; 7] = ["rs", "toml", "sh", "ps1", "yml", "h", "c"];

/// What looks like a path of this repository where it is named, and is one of another place.
const NAMED_ELSEWHERE: [(&str, &str); 1] = [
    // In the folder of a program on the volume.
    ("sdk/src/lang.rs", "languages/it.txt"),
];

/// A document: where it is, from the root of the repository, and what it says.
struct Page {
    path: String,
    text: String,
}

impl Page {
    /// The lines that are not in a block of code, with their numbers.
    fn lines(&self) -> impl Iterator<Item = (usize, &str)> {
        let mut in_code = false;
        self.text.lines().enumerate().filter_map(move |(at, line)| {
            if line.trim_start().starts_with("```") {
                in_code = !in_code;
                return None;
            }
            (!in_code).then_some((at + 1, line))
        })
    }

    fn title(&self) -> &str {
        self.lines().find_map(|(_, line)| line.strip_prefix("# ")).unwrap_or(&self.path)
    }

    /// The paths of its code, or `None` if it has no such line.
    fn code(&self) -> Option<Vec<&str>> {
        let (_, line) = self.lines().find(|(_, line)| line.starts_with(CODE))?;
        Some(in_backquotes(line))
    }

    /// The names by which a link reaches its headings, as GitHub makes them.
    fn anchors(&self) -> BTreeSet<String> {
        let mut seen: BTreeMap<String, usize> = BTreeMap::new();
        let mut names = BTreeSet::new();
        for (_, line) in self.lines() {
            let heading = line.trim_start_matches('#');
            if heading.len() == line.len() || !heading.starts_with(' ') {
                continue;
            }
            let name = anchor(heading);
            let times = seen.entry(name.clone()).or_default();
            names.insert(if *times == 0 { name } else { format!("{name}-{times}") });
            *times += 1;
        }
        names
    }
}

fn in_backquotes(line: &str) -> Vec<&str> {
    line.split('`').skip(1).step_by(2).collect()
}

fn anchor(heading: &str) -> String {
    let mut shown = String::new();
    let mut rest = heading.trim();
    // Of a link only its words count.
    while let Some((before, link)) = rest.split_once("](") {
        shown.push_str(before);
        rest = link.split_once(')').map_or("", |(_, after)| after);
    }
    shown.push_str(rest);
    let kept = shown.to_lowercase().chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')).collect::<String>();
    kept.replace(' ', "-")
}

/// The targets of the links in a line, without what stands in backquotes.
fn links(line: &str) -> Vec<&str> {
    let mut found = Vec::new();
    for piece in line.split('`').step_by(2) {
        for after in piece.split("](").skip(1) {
            found.extend(after.split([')', ' ']).next());
        }
    }
    found
}

/// The path without `.` and `..`, or `None` if it leads out of the repository.
fn plain(path: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// The words of a text that look like a path of this repository, as far as they name one place.
fn paths_in(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    for word in text.split(|c: char| c.is_whitespace() || "`'\"()[]{},;|=".contains(c)) {
        let word = word.trim_end_matches(['.', ':', '!', '?']);
        let is_one = word.chars().all(|c| c.is_ascii_alphanumeric() || "/._-".contains(c));
        // "crates/fs" is one, and "tests/scenarios/<name>.txt" says how a name looks.
        if is_one && ROOTS.iter().any(|root| word.starts_with(root) && word.len() > root.len()) {
            found.push(word);
        }
    }
    found
}

/// The comment of a line, if it has one that begins it. What stands behind code is left alone: a `#` or `//` there can be
/// part of a text.
fn comment(line: &str) -> Option<&str> {
    let line = line.trim_start();
    ["//", "#", "*", "/*"].iter().find_map(|sign| line.strip_prefix(sign))
}

/// Whether a path is there: from the root, or from a folder above the file that names it. The ending of a source or of a
/// script may be left out.
fn is_there(root: &Path, from: &str, path: &str) -> bool {
    if NAMED_ELSEWHERE.contains(&(from, path)) {
        return true;
    }
    let mut folder = Path::new(from).parent();
    while let Some(above) = folder {
        let place = root.join(above);
        if ["", ".rs", ".sh"].iter().any(|ending| place.join(format!("{path}{ending}")).exists()) {
            return true;
        }
        folder = above.parent();
    }
    false
}

fn files(root: &Path, folder: &str, found: &mut Vec<String>) -> Result<()> {
    let mut entries = fs::read_dir(root.join(folder))?.collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        if LEFT_OUT.contains(&name.as_str()) {
            continue;
        }
        let path = if folder.is_empty() { name } else { format!("{folder}/{name}") };
        if entry.file_type()?.is_dir() {
            files(root, &path, found)?;
        } else {
            found.push(path);
        }
    }
    Ok(())
}

/// The parts of the code that want a page: each crate, each part of the kernel, and the folders beside them.
fn parts(root: &Path) -> Result<BTreeSet<String>> {
    let mut parts: BTreeSet<String> =
        ["languages/", "packaging/", "rootfs/", "scripts/", "sdk/", "tests/", "xtask/"].map(String::from).into();
    for folder in ["crates", "kernel/src"] {
        for entry in fs::read_dir(root.join(folder))? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            // `swap.rs` and `swap/` are one part.
            let name = name.strip_suffix(".rs").unwrap_or(&name);
            if name != "main" {
                parts.insert(format!("{folder}/{name}"));
            }
        }
    }
    Ok(parts)
}

/// Whether a path of a page is this part of the code or lies in it.
fn is_of(path: &str, part: &str) -> bool {
    match path.strip_prefix(part.trim_end_matches('/')) {
        Some(rest) => rest.is_empty() || rest.starts_with('/') || rest == ".rs",
        None => false,
    }
}

struct Documents {
    root: PathBuf,
    pages: Vec<Page>,
    /// All files, documents or not.
    files: Vec<String>,
}

impl Documents {
    fn read(root: &Path) -> Result<Self> {
        let mut all = Vec::new();
        files(root, "", &mut all)?;
        let mut pages = Vec::new();
        for path in all.iter().filter(|path| path.ends_with(".md")) {
            pages.push(Page { path: path.clone(), text: fs::read_to_string(root.join(path))?.replace("\r\n", "\n") });
        }
        Ok(Self { root: root.to_path_buf(), pages, files: all })
    }

    /// The pages about code: those in a folder of `docs`, but for the lists of others, and the two documents beside the index.
    fn about_code(&self) -> impl Iterator<Item = &Page> {
        self.pages.iter().filter(|page| {
            page.path.starts_with("docs/") && page.path != INDEX && page.path != "docs/roadmap.md"
                && !page.path.starts_with("docs/decisions/")
        })
    }

    /// The table that leads from the code to its pages.
    fn table(&self) -> Result<String> {
        let mut table = String::from("\n| Code | Pages |\n|---|---|\n");
        for part in parts(&self.root)? {
            let pages: Vec<String> = self
                .about_code()
                .filter(|page| page.code().unwrap_or_default().iter().any(|path| is_of(path, &part)))
                .map(|page| format!("[{}]({})", page.title(), page.path.trim_start_matches("docs/")))
                .collect();
            if !pages.is_empty() {
                table.push_str(&format!("| `{part}` | {} |\n", pages.join(", ")));
            }
        }
        Ok(table)
    }

    fn index_as_it_should_be(&self) -> Result<String> {
        let index = self.pages.iter().find(|page| page.path == INDEX).ok_or("there is no docs/README.md")?;
        let (before, _) = index.text.split_once(MARK).ok_or("docs/README.md has no line in front of the table")?;
        Ok(format!("{before}{MARK}{}", self.table()?))
    }

    /// What is wrong, one line for each.
    fn faults(&self) -> Result<Vec<String>> {
        let mut faults = Vec::new();
        let anchors: BTreeMap<&str, BTreeSet<String>> =
            self.pages.iter().map(|page| (page.path.as_str(), page.anchors())).collect();
        for page in &self.pages {
            let folder = page.path.rsplit_once('/').map_or("", |(folder, _)| folder);
            for (at, line) in page.lines() {
                for link in links(line).into_iter().filter(|link| !link.contains(':')) {
                    let (path, heading) = link.split_once('#').unwrap_or((link, ""));
                    let target = if path.is_empty() { Some(page.path.clone()) } else { plain(&format!("{folder}/{path}")) };
                    let Some(target) = target.filter(|target| self.root.join(target).exists()) else {
                        faults.push(format!("{}:{at}: the link leads nowhere: {link}", page.path));
                        continue;
                    };
                    if !heading.is_empty() && anchors.get(target.as_str()).is_some_and(|there| !there.contains(heading)) {
                        faults.push(format!("{}:{at}: {target} has no such heading: {link}", page.path));
                    }
                }
                for path in paths_in(line).into_iter().filter(|path| !is_there(&self.root, &page.path, path)) {
                    faults.push(format!("{}:{at}: there is no {path}", page.path));
                }
            }
        }
        for page in self.about_code() {
            match page.code() {
                None => faults.push(format!("{}: no line says with {CODE} which code it is about", page.path)),
                Some(code) => {
                    for path in code.iter().filter(|path| !path.starts_with(PROGRAMS) && !self.root.join(path).exists()) {
                        faults.push(format!("{}: {CODE} names {path}, which is not there", page.path));
                    }
                }
            }
        }
        for part in parts(&self.root)? {
            let has_one = self.about_code().any(|page| page.code().unwrap_or_default().iter().any(|path| is_of(path, &part)));
            if !has_one {
                faults.push(format!("{part}: no page names it behind {CODE}"));
            }
        }
        for file in &self.files {
            if !file.rsplit_once('.').is_some_and(|(_, kind)| WITH_COMMENTS.contains(&kind)) {
                continue;
            }
            let Ok(text) = fs::read_to_string(self.root.join(file)) else {
                continue;
            };
            for (at, line) in text.lines().enumerate() {
                for path in comment(line).map(paths_in).unwrap_or_default() {
                    if !is_there(&self.root, file, path) {
                        faults.push(format!("{file}:{}: a comment names {path}, which is not there", at + 1));
                    }
                }
            }
        }
        if self.index_as_it_should_be()? != self.pages.iter().find(|page| page.path == INDEX).map_or("", |page| &page.text) {
            faults.push(format!("{INDEX}: the table at its end is old: `cargo xtask docs` writes it anew"));
        }
        Ok(faults)
    }
}

/// Writes the table anew, and says what is wrong. It is an error if anything is.
pub fn run(paths: &Paths) -> Result<()> {
    let documents = Documents::read(&paths.root)?;
    fs::write(paths.root.join(INDEX), documents.index_as_it_should_be()?)?;
    let faults = Documents::read(&paths.root)?.faults()?;
    for fault in &faults {
        println!("{fault}");
    }
    match faults.len() {
        0 => {
            println!("{} documents: every link, every path and every part of the code has its place", documents.pages.len());
            Ok(())
        }
        count => Err(format!("{count} things in the documents are wrong").into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(text: &str) -> Page {
        Page { path: "docs/a/b.md".into(), text: text.into() }
    }

    #[test]
    fn the_documents_name_only_what_is_there() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let faults = Documents::read(root).unwrap().faults().unwrap();
        assert!(faults.is_empty(), "{} things are wrong (`cargo xtask docs`):\n{}", faults.len(), faults.join("\n"));
    }

    #[test]
    fn what_is_wrong_is_found() {
        let root = std::env::temp_dir().join(format!("duffos-docs-{}", std::process::id()));
        let write = |path: &str, text: &str| {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        write("crates/one/src/lib.rs", "// The format is in `docs/gone.md`, and src/lib.rs is here.\n");
        write("kernel/src/two.rs", "let text = \"// docs/also-gone.md\";\n");
        for folder in ["languages", "packaging", "rootfs", "scripts", "sdk", "tests", "xtask"] {
            write(&format!("{folder}/x"), "");
        }
        write("docs/guide/one.md", "# One\n\n**Code:** `crates/one/`, `crates/three/`\n\n[a](../two.md) [b](#nowhere) [c](#one)\n");
        write(INDEX, &format!("# Index\n\n{MARK}"));
        let faults = Documents::read(&root).unwrap().faults().unwrap();
        fs::remove_dir_all(&root).unwrap();
        let has = |words: &str| faults.iter().any(|fault| fault.contains(words));
        assert!(has("crates/one/src/lib.rs:1: a comment names docs/gone.md"), "{faults:?}");
        assert!(has("docs/guide/one.md:5: the link leads nowhere: ../two.md"), "{faults:?}");
        assert!(has("no such heading: #nowhere"), "{faults:?}");
        assert!(has("names crates/three/, which is not there"), "{faults:?}");
        assert!(has("kernel/src/two: no page names it"), "{faults:?}");
        assert!(has("the table at its end is old"), "{faults:?}");
        assert!(!has("also-gone") && !has("#one") && !has("crates/one: no page"), "{faults:?}");
    }

    #[test]
    fn a_heading_is_reached_by_the_name_that_github_gives_it() {
        let page = page("# The `reg` command\n## What's new?\n## What's new?\n```\n# no heading\n```\n## [Swap](x.md), and more\n");
        let names: Vec<String> = page.anchors().into_iter().collect();
        assert_eq!(names, ["swap-and-more", "the-reg-command", "whats-new", "whats-new-1"]);
    }

    #[test]
    fn links_and_paths_are_told_from_examples() {
        assert_eq!(links("a [b](c.md#d) and ![e](f.png), not `[g](h)`, and [`i`](j.md)"), ["c.md#d", "f.png", "j.md"]);
        assert_eq!(
            paths_in("See `crates/fs/src/lib.rs`, docs/DUFFFS.md. Not tests/scenarios/<name>.txt, crates/ or x/docs/y."),
            ["crates/fs/src/lib.rs", "docs/DUFFFS.md"]
        );
        assert_eq!(plain("docs/a/../b.md").as_deref(), Some("docs/b.md"));
        assert_eq!(plain("../b.md"), None);
    }

    #[test]
    fn a_part_of_the_code_is_named_by_itself_or_by_what_is_in_it() {
        assert!(is_of("kernel/src/swap.rs", "kernel/src/swap") && is_of("kernel/src/fs/open.rs", "kernel/src/fs"));
        assert!(is_of("sdk/src/net.rs", "sdk/") && is_of("sdk/", "sdk/"));
        assert!(!is_of("kernel/src/fsx.rs", "kernel/src/fs") && !is_of("kernel/", "kernel/src/fs"));
    }
}
