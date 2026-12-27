//! The words that lie with a crate: the texts of its licences, and who says in its sources
//! that he has written something of it.
//!
//! Nothing is made up here. Where a text names nobody, nobody is named.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::choice::Expression;
use crate::known::{self, APACHE, KNOWN, Known, words};

/// A text that a part wants to have beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Text {
    pub known: &'static Known,
    /// The lines that are for this part alone: who has written it.
    pub notices: Vec<String>,
    /// The rest of it, which many parts have in common.
    pub body: String,
}

impl Text {
    /// Takes a text apart: what stands above the first line of the licence itself, but for its title,
    /// is about the part.
    pub fn new(known: &'static Known, text: &str) -> Self {
        let lines = clean(text);
        let begins = known.begins.to_lowercase();
        let first = lines.iter().position(|line| line.trim_start().to_lowercase().starts_with(&begins)).unwrap_or(0);
        let (head, body) = lines.split_at(first);
        let notices = head.iter().map(|line| line.trim()).filter(|line| !is_a_title(line)).map(String::from).collect();
        Self { known, notices, body: body.join("\n") }
    }
}

/// Whether a line above a licence says nothing about the part: a title such as `The MIT License
/// (MIT)`, a line that is drawn, or an empty one.
fn is_a_title(line: &str) -> bool {
    let words = words(line);
    let is_named = ["license", "licence"].iter().any(|word| words.contains(word));
    words.is_empty() || (is_named && !words.contains("copyright") && words.split(' ').count() <= 6)
}

/// The lines of a text without what they were written down with: the marks of a comment, blanks at
/// their ends, blanks that all of them begin with, and empty lines at the beginning and at the end, or more
/// than one of them in a row.
fn clean(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = text.lines().map(|line| line.trim_end().replace('\t', "    ")).collect();
    let is_empty = |line: &String| line.trim().is_empty();
    if lines.iter().all(|line| is_empty(line) || line.trim_start().starts_with("//")) {
        for line in &mut lines {
            *line = without_marks(line).into();
        }
    }
    let begins = |line: &String| line.chars().take_while(|sign| sign.is_whitespace()).count();
    let common = lines.iter().filter(|line| !is_empty(line)).map(begins).min().unwrap_or(0);
    let mut cleaned: Vec<String> = Vec::new();
    for line in lines {
        let line = line.char_indices().nth(common).map_or("", |(at, _)| &line[at..]);
        if !line.is_empty() || cleaned.last().is_some_and(|before| !before.is_empty()) {
            cleaned.push(line.into());
        }
    }
    // A line that is drawn under everything belongs to the comment it stood in.
    while cleaned.last().is_some_and(|line| words(line).is_empty()) {
        cleaned.pop();
    }
    cleaned
}

/// A line of a comment without what makes it one.
fn without_marks(line: &str) -> &str {
    let line = line.trim().trim_end_matches("*/").trim_start_matches('/').trim_start_matches(['*', '!']).trim_end();
    line.strip_prefix(' ').unwrap_or(line)
}

/// A line that says who has written something: with the word, a year, and a name behind it. The sign alone
/// is enough if the year stands right behind it.
fn names_somebody(line: &str) -> bool {
    let line = line.to_lowercase();
    let behind = |mark: &str| line.split_once(mark).map(|(_, behind)| words(behind)).unwrap_or_default();
    let is_year = |word: &str| word.len() == 4 && word.starts_with(['1', '2']) && word.bytes().all(|byte| byte.is_ascii_digit());
    let is_name = |word: &str| word.len() > 1 && word.bytes().any(|byte| !byte.is_ascii_digit());
    let word = behind("copyright");
    let has_a_year = |behind: &str| behind.split(' ').next().is_some_and(is_year);
    (word.split(' ').any(is_year) && word.split(' ').any(is_name))
        || ["(c)", "©"].map(behind).iter().any(|sign| has_a_year(sign) && sign.split(' ').any(is_name))
}

/// Whether somebody is allowed something in these words, as [`words`] gives them.
fn is_a_grant(words: &str) -> bool {
    let says = [
        "permission is hereby granted",
        "permission to use",
        "redistribution and use",
        "terms and conditions for",
        "general public license version",
    ];
    says.iter().any(|says| words.contains(says))
}

/// The files of a folder and of those in it, in the order of their names; but for the folders with what only
/// tests and examples have, which goes nowhere.
fn files_in(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let cannot = |error: std::io::Error| format!("{} cannot be read: {error}", folder.display());
    let mut paths: Vec<PathBuf> =
        fs::read_dir(folder).map_err(cannot)?.map(|entry| Ok(entry.map_err(cannot)?.path())).collect::<Result<_, String>>()?;
    paths.sort();
    let mut files = Vec::new();
    for path in paths {
        if !path.is_dir() {
            files.push(path);
        } else if !["tests", "benches", "examples", "fuzz", "target", ".git"].iter().any(|name| path.ends_with(name)) {
            files.extend(files_in(&path)?);
        }
    }
    Ok(files)
}

/// What is in the name of a file that a licence is in, or who has written a part.
const LICENCE_FILES: [&str; 5] = ["license", "licence", "copying", "copyright", "notice"];

/// Whether a file is one of those, by its name.
fn is_a_licence(file: &Path) -> bool {
    let name = file.file_name().and_then(|name| name.to_str()).unwrap_or_default().to_lowercase();
    LICENCE_FILES.iter().any(|word| name.contains(word)) && !name.ends_with(".rs")
}

/// Whether there is a text of a licence right in this folder.
pub fn has_a_licence(folder: &Path) -> bool {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries.map(|entry| entry.path()).any(|path| path.is_file() && is_a_licence(&path))
}

/// Reads a file as text. Nothing is read of one that is none, such as a picture: a text has no zeroes.
fn read(file: &Path) -> Result<String, String> {
    let bytes = fs::read(file).map_err(|error| format!("{} cannot be read: {error}", file.display()))?;
    Ok(if bytes.contains(&0) { String::new() } else { String::from_utf8_lossy(&bytes).into_owned() })
}

/// The texts that a crate in this folder wants beside it, if its `Cargo.toml` says `licence`. `beside` are texts that
/// do not lie there and belong to it all the same.
///
/// Those of the licences are the first ones. Behind them come those of what lies in the crate and is of somebody
/// else again: tables, fonts, a function. The notices in the sources stand with the first text.
pub fn texts_of(folder: &Path, licence: &str, beside: &[&str]) -> Result<Vec<Text>, String> {
    if licence.trim().is_empty() {
        return Err("its Cargo.toml names no licence".into());
    }
    let expression = Expression::parse(licence).ok_or_else(|| format!("what its Cargo.toml says about its licence, {licence:?}, makes no sense"))?;
    let chosen = |is_there: &dyn Fn(&Known) -> bool| expression.choose(&|known| is_there(known));
    if chosen(&|_| true).is_none() {
        return Err(format!("nobody has looked at its licence, {licence}: see KNOWN in crates/licences/src/known.rs of the system"));
    }

    let files = files_in(folder)?;
    let (own, further): (Vec<&PathBuf>, Vec<&PathBuf>) =
        files.iter().filter(|file| is_a_licence(file)).partition(|file| file.parent() == Some(folder));
    let own: Vec<(&Path, String)> = own.into_iter().map(|file| Ok((file.as_path(), read(file)?))).collect::<Result<_, String>>()?;
    let own_words: Vec<String> = own.iter().map(|(_, text)| words(text)).collect();
    let place = |known: &Known| own_words.iter().position(|words| known.is_in(words));
    let chosen = chosen(&|known| place(known).is_some())
        .ok_or_else(|| format!("its licence is {licence}, and no text of that lies in {}", folder.display()))?;

    let mut texts = Vec::new();
    for known in &chosen {
        let mut text = Text::new(known, place(known).map_or("", |at| &own[at].1));
        if known.id == APACHE {
            let is_notice = |file: &Path| file.file_name().is_some_and(|name| name.to_string_lossy().to_lowercase().starts_with("notice"));
            for (_, notice) in own.iter().filter(|(file, _)| is_notice(file)) {
                text.notices.extend(clean(notice));
            }
        }
        texts.push(text);
    }
    // One that the crate does not name is of something in it.
    let names = expression.names();
    let has_unknown = names.iter().any(|name| KNOWN.iter().all(|known| known.id != *name));
    for ((_, text), words) in own.iter().zip(&own_words) {
        if let Some(known) = known::in_text(words).filter(|known| !names.contains(&known.id)) {
            add(&mut texts, Text::new(known, text));
        }
    }
    // The folders with a licence of their own, and the texts that those are.
    let mut homes = HashMap::new();
    for file in further {
        let text = read(file)?;
        let known = known::in_text(&words(&text)).ok_or_else(|| format!("nobody has looked at the licence in {}", file.display()))?;
        homes.insert(file.parent(), add(&mut texts, Text::new(known, &text)));
    }
    for text in beside {
        let known = known::in_text(&words(text)).ok_or("nobody has looked at the licence of what belongs to it")?;
        add(&mut texts, Text::new(known, text));
    }

    // A file that only says who has written it is read as a comment is. The licences that were not
    // chosen are left out.
    let is_left_out = |words: &str| known::in_text(words).is_some() || (has_unknown && is_a_grant(words));
    let mut passages: Vec<(PathBuf, String)> = own
        .into_iter()
        .zip(&own_words)
        .filter(|(_, words)| !is_left_out(words))
        .map(|((file, text), _)| (file.to_path_buf(), text))
        .collect();
    for file in &files {
        let Some(split) = how_to_split(file) else { continue };
        let says_something = |passage: &String| passage.lines().any(names_somebody) || is_a_grant(&words(passage)) || !stands_under(passage).is_empty();
        passages.extend(split(&read(file)?).into_iter().filter(says_something).map(|passage| (file.clone(), passage)));
    }
    let mut named = Vec::new();
    for (file, passage) in &passages {
        let home = homes.get(&file.parent()).copied().unwrap_or(0);
        named.extend(passage.lines().map(str::trim).filter(|line| names_somebody(line)).map(|line| (home, up_to_the_name(line))));
        let nobody_has_looked = || format!("nobody has looked at a licence in {}", file.display());
        let words = words(passage);
        if let Some(known) = known::in_text(&words) {
            let mut text = Text::new(known, passage);
            // What stands above the first name is about the source.
            let name = text.notices.iter().position(|line| line.to_lowercase().contains("copyright"));
            text.notices.drain(..name.unwrap_or(text.notices.len()));
            add(&mut texts, text);
        } else if is_a_grant(&words) {
            return Err(nobody_has_looked());
        }
        // Where a file only names a licence, there has to be a text of it, or it is one that the crate lets people choose.
        for licence in stands_under(passage) {
            let is_there = |known: &Known| names.contains(&known.id) || texts.iter().any(|text| text.known == known);
            Expression::parse(&licence).and_then(|licence| licence.choose(&is_there)).ok_or_else(nobody_has_looked)?;
        }
    }
    for (home, line) in named {
        let said = words(&line);
        let is_said = texts.iter().any(|text| text.notices.iter().chain([&text.body]).any(|there| words(there).contains(&said)));
        if !is_said {
            texts[home].notices.push(line);
        }
    }
    Ok(texts)
}

/// How to find in a file what somebody says about it, if it is one that can be in what is built: a source, a text, or a
/// table that something was made of. The files that only tell tools what to do go nowhere.
fn how_to_split(file: &Path) -> Option<fn(&str) -> Vec<String>> {
    match file.extension()?.to_str()? {
        "rs" | "c" | "h" => Some(comments),
        _ if is_a_licence(file) => None,
        "md" => Some(pieces),
        "toml" | "orig" | "lock" | "json" | "yml" | "yaml" | "sh" | "py" => None,
        _ => Some(runs),
    }
}

/// The licences that a passage says something stands under and does not bring: behind the words that were agreed on
/// for that (<https://spdx.org/licenses>), or in those that the Apache licence wants at the top of a file.
fn stands_under(passage: &str) -> Vec<String> {
    let named = passage.lines().filter_map(|line| line.split_once("SPDX-License-Identifier:"));
    let mut licences: Vec<String> = named.map(|(_, licence)| licence.trim().trim_end_matches(['*', '/', '-', '>']).trim_end().into()).collect();
    if words(passage).contains("licensed under the apache license version 2 0") {
        licences.push(APACHE.into());
    }
    licences
}

/// A line about copyright up to where it begins to speak of a file.
fn up_to_the_name(line: &str) -> String {
    let end = ["See the COPYRIGHT", "See https://", "See http://"].iter().filter_map(|words| line.find(words)).min();
    line[..end.unwrap_or(line.len())].trim_end().into()
}

/// Adds a text that is not there yet, or only its notices. Returns which one it is.
fn add(texts: &mut Vec<Text>, text: Text) -> usize {
    let is_same = |other: &Text| other.known == text.known && words(&other.body) == words(&text.body);
    if let Some(at) = texts.iter().position(is_same) {
        for notice in text.notices {
            if !texts[at].notices.contains(&notice) {
                texts[at].notices.push(notice);
            }
        }
        return at;
    }
    texts.push(text);
    texts.len() - 1
}

/// The comments of a source, each without what makes it one.
fn comments(source: &str) -> Vec<String> {
    let mut comments = vec![String::new()];
    let mut is_inside = false;
    for line in source.lines().map(str::trim) {
        if is_inside || line.starts_with("//") || line.starts_with("/*") {
            let is_block = is_inside || line.starts_with("/*");
            is_inside = is_block && !line.ends_with("*/");
            let comment = comments.last_mut().expect("there is always one");
            comment.push_str(without_marks(line));
            comment.push('\n');
            if is_block == is_inside {
                continue;
            }
        }
        // It is over with a line that is none, or with the end of its block.
        comments.push(String::new());
    }
    comments
}

/// What stands together in a text of any other kind: remarks behind one of the usual signs, or what stands between those.
/// A line that is drawn ends it as well.
fn runs(text: &str) -> Vec<String> {
    let mut runs = vec![String::new()];
    let mut were_remarks = false;
    for line in text.lines().map(str::trim) {
        let is_drawn = line.len() > 2 && words(line).is_empty();
        let mark = ["#", "//", ";", "%", "--"].into_iter().find(|mark| line.starts_with(mark));
        // An empty line belongs to what stands around it.
        if is_drawn || (!line.is_empty() && mark.is_some() != were_remarks) {
            runs.push(String::new());
        }
        if is_drawn {
            continue;
        }
        were_remarks = if line.is_empty() { were_remarks } else { mark.is_some() };
        let said = mark.map_or(line, |mark| line.trim_start_matches(mark));
        let run = runs.last_mut().expect("there is always one");
        run.push_str(said.strip_prefix(' ').unwrap_or(said));
        run.push('\n');
    }
    runs
}

/// What stands between the lines ``` of a text such as a README, and what stands around that.
fn pieces(text: &str) -> Vec<String> {
    let mut pieces = vec![String::new()];
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            pieces.push(String::new());
        } else {
            let piece = pieces.last_mut().expect("there is always one");
            piece.push_str(line);
            piece.push('\n');
        }
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIT: &str = "Permission is hereby granted, free of charge, to any person obtaining a copy\nof this software and associated \
                       documentation files (the \"Software\"), to deal\nin it.\n";
    const BSD: &str = "Redistribution and use in source and binary forms, with or without\nmodification, are permitted. Neither the name of \
                       Eve may be used to\nendorse or promote products derived from this software without specific\nprior written permission.\n";

    /// A crate that nobody has written, in a folder that is taken away behind it.
    struct Crate(PathBuf);

    impl Crate {
        fn new(name: &str, files: &[(&str, &str)]) -> Self {
            let folder = std::env::temp_dir().join(format!("duffos-licences-{}-{name}", std::process::id()));
            for (file, text) in files {
                let file = folder.join(file);
                fs::create_dir_all(file.parent().unwrap()).unwrap();
                fs::write(file, text).unwrap();
            }
            Self(folder)
        }

        fn texts(&self, licence: &str) -> Result<Vec<Text>, String> {
            texts_of(&self.0, licence, &[])
        }
    }

    impl Drop for Crate {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// The names of the licences, and what stands with each.
    fn told(texts: &[Text]) -> Vec<(&str, Vec<&str>)> {
        texts.iter().map(|text| (text.known.id, text.notices.iter().map(String::as_str).collect())).collect()
    }

    #[test]
    fn the_text_that_was_chosen_goes_along_with_those_who_have_written_it() {
        let mit = format!("MIT License\n\nCopyright (c) 2020 Anna\nCopyright (c) 2021 Bruno\n\n{MIT}");
        let made = Crate::new("chosen", &[
            ("LICENSE-APACHE", "Apache License\nVersion 2.0, January 2004\n\nCopyright 2020 Eve\n"),
            ("LICENSE-MIT", &mit),
            ("README.md", "# Made up\n"),
            ("src/lib.rs", "// Copyright 2020 Anna.\n\nfn main() {}\n"),
        ]);
        let texts = made.texts("MIT OR Apache-2.0").unwrap();
        assert_eq!(told(&texts), [("MIT", vec!["Copyright (c) 2020 Anna", "Copyright (c) 2021 Bruno", "Copyright 2020 Anna."])]);
        // The lines are as they were, and end where the text does.
        assert_eq!(texts[0].body, MIT.trim_end());
        assert_eq!(made.texts("MIT OR Apache-2.0").unwrap(), texts);
        // Where there is no choice there are both, and where the text of one is missing it is the other.
        assert_eq!(told(&made.texts("MIT AND Apache-2.0").unwrap()).len(), 2);
        assert_eq!(told(&made.texts("Zlib OR Apache-2.0").unwrap())[0].0, "Apache-2.0");
    }

    #[test]
    fn a_crate_that_cannot_go_along_is_named_with_the_reason() {
        let made = Crate::new("refused", &[("LICENSE", MIT), ("src/lib.rs", "")]);
        let why = |licence: &str| made.texts(licence).unwrap_err();
        assert_eq!(why(""), "its Cargo.toml names no licence");
        assert!(why("GPL-3.0-only").starts_with("nobody has looked at its licence, GPL-3.0-only"), "{}", why("GPL-3.0-only"));
        assert!(why("MIT AND GPL-3.0-only").starts_with("nobody has looked at its licence"));
        assert!(why("MIT OR").contains("makes no sense"));
        // It says one licence, and the text is that of another one.
        assert!(why("ISC").starts_with("its licence is ISC, and no text of that lies in "), "{}", why("ISC"));

        let made = Crate::new("without", &[("Cargo.toml", ""), ("src/lib.rs", "")]);
        assert!(made.texts("MIT").unwrap_err().starts_with("its licence is MIT, and no text of that lies in "));
        assert!(!has_a_licence(&made.0));
        // Something in it stands under a licence that nobody has looked at.
        let made = Crate::new("data", &[("LICENSE", MIT), ("data/COPYING", "Everything is forbidden.")]);
        assert!(made.texts("MIT").unwrap_err().starts_with("nobody has looked at the licence in "));
        let secret = "/*\n * Copyright 1999 Eve\n * Permission to use this is only granted on Mondays.\n */\n";
        let made = Crate::new("source", &[("LICENSE", MIT), ("src/lib.rs", secret)]);
        assert!(made.texts("MIT").unwrap_err().starts_with("nobody has looked at a licence in "));
    }

    #[test]
    fn what_others_have_written_in_a_crate_is_found_in_it() {
        let bsd = format!("Copyright 2014 Eve. All rights reserved.\n\n{BSD}");
        let commented: String = bsd.lines().map(|line| format!("// {line}\n")).collect();
        let sun = "/* from elsewhere */\n/*\n * =====\n * Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.\n *\n \
                   * Developed at SunPro, a Sun Microsystems, Inc. business.\n * Permission to use, copy, modify, and distribute this\n * software is freely granted, provided that this notice\n \
                   * is preserved.\n * =====\n */\n/* sin(x)\n * is what it is.\n */\npub fn sin() {}\n";
        let thanks = format!("# Thanks\n\nto Eve, for this:\n\n```\n{bsd}```\n\nCopyright 2015 Bruno\n");
        let made = Crate::new("inside", &[
            ("LICENSE", MIT),
            ("ACKNOWLEDGEMENTS.md", &thanks),
            ("fonts/README.md", "From elsewhere.\n\n```\nThe first of it is copyright 2013 Anna\n```\n"),
            ("fonts/FONT_LICENSE", &commented),
            ("src/sin.rs", sun),
            // What only tests have goes nowhere.
            ("tests/data/LICENSE", "Everything is forbidden."),
        ]);
        let texts = made.texts("MIT").unwrap();
        assert_eq!(told(&texts), [
            ("MIT", vec!["Copyright 2015 Bruno"]),
            ("BSD-3-Clause", vec!["Copyright 2014 Eve. All rights reserved.", "The first of it is copyright 2013 Anna"]),
            ("SunPro", vec![
                "Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.",
                "Developed at SunPro, a Sun Microsystems, Inc. business."
            ]),
        ]);
        assert_eq!(texts[1].body, BSD.trim_end());
        assert!(texts[2].body.ends_with("is preserved."), "{}", texts[2].body);
    }

    /// Tables that something was made of have remarks too, and neither the ending of a source nor of a text about it.
    #[test]
    fn what_stands_at_the_top_of_a_table_goes_along() {
        let bsd: String = BSD.lines().map(|line| format!("# {line}\n")).collect();
        let table = format!(
            "# --------\n# Copyright 2002-2019 Eve (http://example.org/).\n#\n{bsd}# --------\n# Name: letters of Eve\n#\nA;0041\nB;0042\n# END\n"
        );
        let made = Crate::new("table", &[
            ("LICENSE", MIT),
            ("data/letters.txt", &table),
            ("data/plain.txt", "Letters\n=======\nCopyright (c) 2003 Bruno\n\nA B C\n"),
            // A picture, and what only tells a tool what to do.
            ("data/picture.bin", "\0# Copyright 1999 Nobody\n"),
            ("check.sh", "# Copyright 1999 Nobody\n"),
        ]);
        let texts = made.texts("MIT").unwrap();
        assert_eq!(told(&texts), [
            ("MIT", vec!["Copyright (c) 2003 Bruno"]),
            ("BSD-3-Clause", vec!["Copyright 2002-2019 Eve (http://example.org/)."]),
        ]);
        // Neither the lines around it nor the table.
        assert_eq!(texts[1].body, BSD.trim_end());
        // One that nobody has looked at stops everything here as well.
        let made = Crate::new("closed-table", &[("LICENSE", MIT), ("data/letters.txt", "# Permission to use this is only granted on Mondays.\nA;0041\n")]);
        assert!(made.texts("MIT").unwrap_err().starts_with("nobody has looked at a licence in "));
    }

    #[test]
    fn a_text_that_names_nobody_with_a_year_goes_along_all_the_same() {
        let of = |head: &str| {
            let grant: String = MIT.lines().map(|line| format!("// {line}\n")).collect();
            let made = Crate::new("no-year", &[("LICENSE", BSD), ("src/lib.rs", &format!("// Sorts letters.\n{head}//\n{grant}\npub fn sort() {{}}\n"))]);
            made.texts("BSD-3-Clause").unwrap()
        };
        assert_eq!(told(&of("// Copyright the friends of Eve\n")), [("BSD-3-Clause", vec![]), ("MIT", vec!["Copyright the friends of Eve"])]);
        assert_eq!(told(&of("")), [("BSD-3-Clause", vec![]), ("MIT", vec![])]);
    }

    /// Right beside the text of the crate lies another one, which its `Cargo.toml` says nothing about.
    #[test]
    fn a_licence_in_the_folder_that_the_crate_does_not_name_is_not_passed_over() {
        let letters = format!("Copyright 2002 Eve\n\n{BSD}");
        let made = Crate::new("more", &[("LICENSE-MIT", MIT), ("LICENSE-APACHE", "Apache License\nVersion 2.0, January 2004\n"), ("LICENSE_LETTERS", &letters)]);
        assert_eq!(told(&made.texts("MIT OR Apache-2.0").unwrap()), [("MIT", vec![]), ("BSD-3-Clause", vec!["Copyright 2002 Eve"])]);

        let gpl = "GNU GENERAL PUBLIC LICENSE\nVersion 3, 29 June 2007\n\nTERMS AND CONDITIONS FOR COPYING\n";
        let made = Crate::new("closed", &[("LICENSE", MIT), ("COPYING", gpl)]);
        assert!(made.texts("MIT").unwrap_err().starts_with("nobody has looked at a licence in "));
        // Who may choose does not need the text of the one that was not taken.
        assert_eq!(told(&made.texts("MIT OR GPL-3.0-only").unwrap()), [("MIT", vec![])]);
    }

    #[test]
    fn a_file_that_only_names_its_licence_is_held_to_it() {
        let texts = |head: &str| {
            let made = Crate::new("named", &[("LICENSE", MIT), ("src/lib.rs", &format!("{head}\npub fn sort() {{}}\n"))]);
            made.texts("MIT")
        };
        for right in ["// SPDX-License-Identifier: MIT", "/* SPDX-License-Identifier: Apache-2.0 OR MIT */", "// what stands behind SPDX counts"] {
            assert_eq!(told(&texts(right).unwrap()), [("MIT", vec![])], "{right}");
        }
        let apache = "// Copyright 2020 Eve\n// Licensed under the Apache License, Version 2.0 (the \"License\");\n// you may not use this file otherwise.";
        for wrong in ["// SPDX-License-Identifier: GPL-2.0-only", "// SPDX-License-Identifier: ISC", "// SPDX-License-Identifier: what", apache] {
            assert!(texts(wrong).unwrap_err().starts_with("nobody has looked at a licence in "), "{wrong}");
        }
        // Where the crate lets people choose the header names one of them.
        let made = Crate::new("header", &[("LICENSE-MIT", MIT), ("LICENSE-APACHE", "Apache License\nVersion 2.0, January 2004\n"), ("src/lib.rs", apache)]);
        assert_eq!(told(&made.texts("MIT OR Apache-2.0").unwrap()), [("MIT", vec!["Copyright 2020 Eve"])]);
    }

    #[test]
    fn a_line_that_begins_with_a_wide_blank_is_not_lost() {
        assert_eq!(clean(" one\n\u{a0}two\n\u{3000} three\n"), ["one", "two", " three"]);
    }

    #[test]
    fn a_notice_goes_along_where_the_licence_wants_it() {
        let made = Crate::new("notice", &[
            ("LICENSE", "Apache License\nVersion 2.0, January 2004\n"),
            ("NOTICE", "This has something of Bruno in it.\n"),
        ]);
        assert_eq!(told(&made.texts("Apache-2.0").unwrap()), [("Apache-2.0", vec!["This has something of Bruno in it."])]);
    }

    #[test]
    fn a_line_names_somebody_with_a_year_and_a_name() {
        for line in [
            "Copyright (c) 2014 The Rust Project Developers",
            "(c) copyright 1995-2022 Anna",
            "Copyright: 2019, Bruno",
            "Originally (c) 2014 Eve",
            "© 2014 Eve",
        ] {
            assert!(names_somebody(line), "{line}");
        }
        for line in ["the above copyright notice", "Copyright (c) 2014", "written in 2014 by Eve", "(a) before, (b) or (c) after 1999 blanks", "(c) 2014"] {
            assert!(!names_somebody(line), "{line}");
        }
    }
}
