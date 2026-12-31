//! The file with the licences: first the parts in the order of their names, then the texts, each of them once
//! with the parts it is for. The same parts make the same file, to the last byte.

use crate::cargo::{Part, Parts};
use crate::known::{Known, words};
use crate::text::Text;

/// The longest line of what is written here. So many are to be seen in the window that Notepad opens.
const COLUMNS: usize = 72;
/// The longest line of a licence: most of them were written for screens of this width.
const TEXT_COLUMNS: usize = 80;

/// What stands over the list of the parts.
pub(crate) const PARTS: &str = "The parts\n";

/// Room for the numbers of the texts of a part.
const TEXTS: usize = 6;

/// A text and the parts that want it.
struct Section<'a> {
    known: &'static Known,
    /// As the first of the parts has it.
    body: &'a str,
    /// The words of it, by which the others are known to have the same.
    words: String,
    users: Vec<(&'a Part, &'a [String])>,
}

/// The texts of these parts, in the order of the licences and in that of the parts.
fn sections<'a>(parts: &[&'a Part]) -> Vec<Section<'a>> {
    let mut sections: Vec<Section<'a>> = Vec::new();
    for part in parts {
        for Text { known, notices, body } in &part.texts {
            let words = words(body);
            let user = (*part, notices.as_slice());
            match sections.iter_mut().find(|section| section.known == *known && section.words == words) {
                Some(section) => section.users.push(user),
                None => sections.push(Section { known, body, words, users: vec![user] }),
            }
        }
    }
    sections.sort_by_key(|section| section.known.id.to_lowercase());
    sections
}

fn label(part: &Part) -> String {
    format!("{} {}", part.name, part.version)
}

/// Writes a text with lines of so many signs at most. A line that is broken goes on `indent` blanks further in than it
/// began.
fn write(page: &mut String, text: &str, columns: usize, indent: usize) {
    for line in text.lines() {
        let start = line.len() - line.trim_start().len();
        let further = start + indent;
        let mut rest = line.to_string();
        while rest.chars().count() > columns {
            // A blank may be the first sign that has no room any more.
            let limit = rest.char_indices().nth(columns + 1).map_or(rest.len(), |(at, _)| at);
            let begins = rest.len() - rest.trim_start().len();
            // A word that is longer than a line stays whole.
            let at = rest[..limit].rfind(' ').filter(|at| *at > begins);
            let Some(at) = at.or_else(|| rest[begins..].find(' ').map(|at| begins + at)) else { break };
            page.push_str(rest[..at].trim_end());
            page.push('\n');
            rest = format!("{}{}", " ".repeat(further), rest[at..].trim_start());
        }
        page.push_str(&rest);
        page.push('\n');
    }
}

fn heading(page: &mut String, text: &str, line: &str) {
    page.push_str(&format!("{text}\n{}\n\n", line.repeat(text.chars().count())));
}

/// The file for something that is called `whole` and has these parts in it.
fn page(whole: &str, parts: &[&Part]) -> String {
    let sections = sections(parts);
    let mut page = String::new();
    heading(&mut page, &format!("{whole}: what others have written in it"), "=");
    let introduction = format!(
        "{whole} has {} parts that others have written and let everybody use. What most of them ask for is that their \
         name and the words of their licence go wherever the part goes. Here they are: first the parts, then the \
         texts that lie with them, each of them once.",
        parts.len()
    );
    write(&mut page, &introduction, COLUMNS, 0);
    page.push('\n');
    let library = "The part \"rust\" is the library that comes with the compiler (core, alloc and compiler_builtins). Where a part \
         may be used under this licence OR that one, the number is that of the one it is used under here.";
    write(&mut page, library, COLUMNS, 0);
    page.push('\n');

    heading(&mut page, PARTS.trim_end(), "-");
    let width = parts.iter().map(|part| label(part).chars().count()).max().unwrap_or(0);
    page.push_str(&format!("{:width$}  {:TEXTS$}  Licence\n", "Part", "Text"));
    for part in parts {
        let numbers = sections.iter().zip(1..).filter(|(section, _)| section.users.iter().any(|(user, _)| user == part));
        let numbers: Vec<String> = numbers.map(|(_, number)| number.to_string()).collect();
        page.push_str(&format!("{:width$}  {:TEXTS$}  {}\n", label(part), numbers.join(", "), part.licence));
    }

    for (section, number) in sections.iter().zip(1..) {
        page.push('\n');
        heading(&mut page, &format!("Text {number}: {}", section.known.id), "-");
        // Many are of the same people. Those are named once.
        let mut groups: Vec<(Vec<String>, &[String])> = Vec::new();
        for (part, notices) in &section.users {
            match groups.iter_mut().find(|(_, others)| others == notices) {
                Some((labels, _)) => labels.push(label(part)),
                None => groups.push((vec![label(part)], notices)),
            }
        }
        for (labels, notices) in groups {
            write(&mut page, &format!("For {}{}", labels.join(", "), if notices.is_empty() { "." } else { ":" }), COLUMNS, 4);
            for notice in notices {
                write(&mut page, &format!("    {notice}"), COLUMNS, 4);
            }
        }
        for (part, _) in section.users.iter().filter(|_| section.known.wants_source) {
            let source = format!("https://crates.io/crates/{}/{}", part.name, part.version);
            write(&mut page, &format!("The source of {}, as it was used here: {source}", label(part)), COLUMNS, 4);
        }
        page.push('\n');
        write(&mut page, section.body, TEXT_COLUMNS, 0);
    }
    page
}

impl Parts {
    /// The file for something that is called `whole` and has these parts in it. If one of them cannot go along there
    /// is none, and the error says why.
    pub fn page(&self, whole: &str) -> Result<String, String> {
        Ok(page(whole, &self.all()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::known::KNOWN;

    #[test]
    fn a_long_line_is_broken_at_a_blank_and_no_word_is_lost() {
        let mut page = String::new();
        let long = format!("  {} end", "word ".repeat(40));
        write(&mut page, &long, COLUMNS, 2);
        assert!(page.lines().all(|line| line.chars().count() <= COLUMNS), "{page}");
        assert!(page.lines().count() > 2 && page.starts_with("  word word"), "{page}");
        assert!(page.lines().skip(1).all(|line| line.starts_with("    word") || line.trim() == "end"), "{page}");
        assert_eq!(words(&page), words(&long));
        // One word that is too long stands by itself, and one that ends right at the edge stays.
        let address = "x".repeat(COLUMNS + 5);
        let mut page = String::new();
        write(&mut page, &format!("see {address} there\n{}", "y".repeat(COLUMNS)), COLUMNS, 0);
        assert_eq!(page, format!("see\n{address}\nthere\n{}\n", "y".repeat(COLUMNS)));
    }

    #[test]
    fn a_sign_that_is_no_ascii_at_the_edge_of_a_line_is_whole() {
        for sign in ["é", "\u{201c}", "\u{1f600}"] {
            for before in COLUMNS - 3..COLUMNS + 2 {
                let line = format!("a {}{sign} end of it", "x".repeat(before - 2));
                let mut page = String::new();
                write(&mut page, &line, COLUMNS, 0);
                assert_eq!(words(&page), words(&line));
                assert!(page.lines().all(|line| line.chars().count() <= COLUMNS), "{page}");
            }
        }
    }

    fn part(name: &str, licence: &str, texts: &[(&str, &[&str], &str)]) -> Part {
        let texts = texts.iter().map(|(id, notices, body)| Text {
            known: KNOWN.iter().find(|known| known.id == *id).unwrap(),
            notices: notices.iter().map(|notice| notice.to_string()).collect(),
            body: body.to_string(),
        });
        Part { name: name.into(), version: "1.0.0".into(), licence: licence.into(), texts: texts.collect() }
    }

    #[test]
    fn every_text_is_there_once_with_the_parts_it_is_for() {
        let anna: &[&str] = &["Copyright 2020 Anna"];
        let parts = [
            part("a", "MIT", &[("MIT", anna, "Do as\nyou like.")]),
            part("b", "ISC", &[("ISC", &[], "Take it."), ("MIT", &["Copyright 2021 Bruno"], "do as you like")]),
            part("c", "MPL-2.0", &[("MPL-2.0", &[], "Say where it is.")]),
            part("d", "MIT", &[("MIT", anna, "Do as you like.")]),
        ];
        let page = page("Clock", &parts.each_ref());
        let (parts_of_it, texts) = page.split_once("\nText 1: ISC\n").unwrap();
        assert!(parts_of_it.starts_with("Clock: what others have written in it\n=====================================\n\n"), "{page}");
        assert!(parts_of_it.contains("Clock has 4 parts that others"), "{page}");
        let list = "\nPart     Text    Licence\na 1.0.0  2       MIT\nb 1.0.0  1, 2    ISC\nc 1.0.0  3       MPL-2.0\nd 1.0.0  2       MIT\n";
        assert!(parts_of_it.ends_with(list), "{page}");
        let expected = "-----------\n\nFor b 1.0.0.\n\nTake it.\n\n\
                        Text 2: MIT\n-----------\n\nFor a 1.0.0, d 1.0.0:\n    Copyright 2020 Anna\nFor b 1.0.0:\n    Copyright 2021 Bruno\n\n\
                        Do as\nyou like.\n\n\
                        Text 3: MPL-2.0\n---------------\n\nFor c 1.0.0.\n\
                        The source of c 1.0.0, as it was used here:\n    https://crates.io/crates/c/1.0.0\n\nSay where it is.\n";
        assert_eq!(texts, expected);
    }
}
