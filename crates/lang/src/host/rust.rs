//! Finds the texts that a Rust source marks for the translators.
//!
//! The source is taken apart the way the compiler does it, as far as that is
//! needed to know a text from a comment and a mark from a word that looks
//! like one. What is only there for tests is left out.

use std::collections::BTreeMap;

/// A piece of a source.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Token<'a> {
    /// A name, a word of the language or a number.
    Word(&'a str),
    /// A text in quotes, as the program has it.
    Text(String),
    /// Anything else, sign by sign. A letter in quotes is a single `'`.
    Sign(char),
}

use Token::{Sign, Text, Word};

struct Reader<'a> {
    rest: &'a str,
    /// The number of the line `rest` begins in.
    line: usize,
}

impl<'a> Reader<'a> {
    fn next(&mut self) -> Option<char> {
        let mut chars = self.rest.chars();
        let ch = chars.next()?;
        self.rest = chars.as_str();
        self.line += usize::from(ch == '\n');
        Some(ch)
    }

    fn pass(&mut self, count: usize) {
        for _ in 0..count {
            self.next();
        }
    }

    /// The letters, digits and underscores that stand here.
    fn word(&mut self) -> &'a str {
        let end = self.rest.find(|ch: char| !(ch.is_alphanumeric() || ch == '_')).unwrap_or(self.rest.len());
        let (word, rest) = self.rest.split_at(end);
        self.rest = rest;
        word
    }

    /// Passes a comment between `/*` and `*/`, which may hold others.
    fn comment(&mut self) {
        let mut depth = 0;
        loop {
            if self.rest.starts_with("/*") {
                depth += 1;
                self.pass(2);
            } else if self.rest.starts_with("*/") {
                depth -= 1;
                self.pass(2);
            } else if self.next().is_none() {
                return;
            }
            if depth == 0 {
                return;
            }
        }
    }

    /// Reads a text from behind its opening quote to behind the closing one.
    fn text(&mut self) -> String {
        let mut text = String::new();
        while let Some(ch) = self.next() {
            match ch {
                '"' => break,
                '\\' => match self.next() {
                    Some('n') => text.push('\n'),
                    Some('t') => text.push('\t'),
                    Some('r') => text.push('\r'),
                    Some('0') => text.push('\0'),
                    Some('x') => {
                        let code = self.rest.get(..2).and_then(|code| u32::from_str_radix(code, 16).ok());
                        text.extend(code.and_then(char::from_u32));
                        self.pass(2);
                    }
                    Some('u') => {
                        self.next();
                        let code = self.word().replace('_', "");
                        text.extend(u32::from_str_radix(&code, 16).ok().and_then(char::from_u32));
                        self.next();
                    }
                    // The text goes on with the next line that has something
                    // on it, without the blanks it begins with.
                    Some('\n') => {
                        while self.rest.starts_with(char::is_whitespace) {
                            self.next();
                        }
                    }
                    Some(other) => text.push(other),
                    None => break,
                },
                other => text.push(other),
            }
        }
        text
    }

    /// Reads a text without escapes, from behind the opening quote on. It ends
    /// with a quote and as many `#` as it began with.
    fn raw_text(&mut self, marks: usize) -> String {
        let end = format!("\"{}", "#".repeat(marks));
        let mut text = String::new();
        while !self.rest.starts_with(&end) {
            match self.next() {
                Some(ch) => text.push(ch),
                None => return text,
            }
        }
        self.pass(end.len());
        text
    }

    fn token(&mut self) -> Option<(usize, Token<'a>)> {
        loop {
            if self.rest.starts_with("//") {
                while !self.rest.is_empty() && !self.rest.starts_with('\n') {
                    self.next();
                }
            } else if self.rest.starts_with("/*") {
                self.comment();
            } else if self.rest.starts_with(char::is_whitespace) {
                self.next();
            } else {
                break;
            }
        }
        let line = self.line;
        let first = self.rest.chars().next()?;
        if first.is_alphanumeric() || first == '_' {
            let word = self.word();
            let marks = self.rest.chars().take_while(|&ch| ch == '#').count();
            let quoted = self.rest[marks..].starts_with('"');
            match word {
                "r" | "br" | "cr" if quoted => {
                    self.pass(marks + 1);
                    return Some((line, Text(self.raw_text(marks))));
                }
                "b" | "c" if quoted && marks == 0 => {
                    self.next();
                    return Some((line, Text(self.text())));
                }
                // `r#type` is the name `type`.
                "r" if marks == 1 => {
                    self.next();
                    return Some((line, Word(self.word())));
                }
                _ => return Some((line, Word(word))),
            }
        }
        self.next();
        let token = match first {
            '"' => Text(self.text()),
            // A letter in quotes, or the name of a lifetime.
            '\'' => {
                let mut ahead = self.rest.chars();
                match (ahead.next(), ahead.next()) {
                    (Some('\\'), _) => {
                        self.pass(2);
                        while self.next().is_some_and(|ch| ch != '\'') {}
                    }
                    (Some(_), Some('\'')) => self.pass(2),
                    _ => {}
                }
                Sign('\'')
            }
            other => Sign(other),
        };
        Some((line, token))
    }
}

/// A source taken apart: every piece with the line it begins in.
type Tokens<'a> = [(usize, Token<'a>)];

/// Whether this stands at the beginning of `tokens`: names, and signs of one
/// character.
fn begins(tokens: &Tokens<'_>, wanted: &[&str]) -> bool {
    tokens.len() >= wanted.len()
        && tokens.iter().zip(wanted).all(|((_, token), wanted)| match token {
            Word(word) => word == wanted,
            Sign(sign) => wanted.chars().eq([*sign]),
            Text(_) => false,
        })
}

/// Whether what follows `before` is a text of a mark: `t!(`, `tf!(`, `said!(`,
/// `tr(`, or `say!(to,`, which has the one it speaks to in front.
fn marks(before: &Tokens<'_>) -> bool {
    matches!(
        before,
        [.., (_, Word("t" | "tf" | "said")), (_, Sign('!')), (_, Sign('(' | '[' | '{'))]
            | [.., (_, Word("say")), (_, Sign('!')), (_, Sign('(')), (_, Word(_)), (_, Sign(','))]
            | [.., (_, Word("tr")), (_, Sign('('))]
    )
}

/// The place of the bracket that closes the one at `open`.
fn close(tokens: &Tokens<'_>, open: usize) -> usize {
    let mut depth = 0;
    for (index, (_, token)) in tokens.iter().enumerate().skip(open) {
        match token {
            Sign('(' | '[' | '{') => depth += 1,
            Sign(')' | ']' | '}') => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return index;
        }
    }
    tokens.len()
}

/// The place of the first of these signs from `from` on that is not inside of
/// brackets, or where the brackets around all this end.
fn ahead(tokens: &Tokens<'_>, from: usize, wanted: &[char]) -> usize {
    let mut at = from;
    while let Some((_, token)) = tokens.get(at) {
        match token {
            Sign(sign) if wanted.contains(sign) => break,
            Sign(')' | ']' | '}') => break,
            Sign('(' | '[' | '{') => at = close(tokens, at) + 1,
            _ => at += 1,
        }
    }
    at.min(tokens.len())
}

const TEST: [&str; 7] = ["#", "[", "cfg", "(", "test", ")", "]"];

/// The source without what is only there for tests, and the names of the
/// modules that are only there for them.
fn without_tests<'a>(tokens: &Tokens<'a>) -> (Vec<(usize, Token<'a>)>, Vec<String>) {
    let (mut kept, mut modules) = (Vec::new(), Vec::new());
    let mut at = 0;
    while at < tokens.len() {
        if !begins(&tokens[at..], &TEST) {
            kept.push(tokens[at].clone());
            at += 1;
            continue;
        }
        at += TEST.len();
        // It is for the next item, which ends with a semicolon or with what is
        // in its curly brackets; or for a field or a case, which ends with a
        // comma or with the brackets around it. A comma behind a `<` may stand
        // between two types.
        let is = |at: usize, sign: char| tokens.get(at).is_some_and(|(_, token)| *token == Sign(sign));
        let types = is(ahead(tokens, at, &['{', ';', ',', '<']), '<');
        let end = ahead(tokens, at, if types { &['{', ';'] } else { &['{', ';', ','] });
        if let [.., (_, Word("mod")), (_, Word(name))] = tokens[at..end]
            && is(end, ';')
        {
            modules.push(name.to_string());
        }
        at = if is(end, '{') {
            close(tokens, end) + 1
        } else {
            end + usize::from(is(end, ';') || is(end, ','))
        };
    }
    (kept, modules)
}

/// What a program says of itself: in quotes, or by the name of a constant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    Text(String),
    Constant(String),
}

/// What was found in a source.
#[derive(Debug, Default)]
pub struct Source {
    /// The marked texts, each with its line.
    pub texts: Vec<(usize, String)>,
    /// The lines of texts that are handed to `tr` in a way nobody can find
    /// them: as a part of something else, or by the name of a constant of this
    /// source, and not marked.
    pub hidden: Vec<usize>,
    /// The modules that are only there for tests, and in files of their own.
    pub tests: Vec<String>,
    /// The constants that are a text.
    pub constants: BTreeMap<String, String>,
    /// The id and the name of the program, if this is the source that says it.
    pub program: Option<(Said, Said)>,
}

/// What stands behind `key:` in the curly brackets of `program!`.
fn said(tokens: &Tokens<'_>, key: &str) -> Option<Said> {
    let at = (0..tokens.len()).find(|&at| begins(&tokens[at..], &[key, ":"]))? + 2;
    let end = (at..tokens.len()).find(|&end| tokens[end].1 == Sign(',')).unwrap_or(tokens.len());
    match &tokens[end - 1].1 {
        Text(text) => Some(Said::Text(text.clone())),
        Word(name) => Some(Said::Constant(name.to_string())),
        Sign(_) => None,
    }
}

/// What a constant is called and what stands behind its `=`, if one begins
/// here.
fn constant<'a, 'b>(tokens: &'b Tokens<'a>) -> Option<(&'a str, &'b Tokens<'a>)> {
    let [(_, Word("const" | "static")), (_, Word(name)), (_, Sign(':')), ..] = tokens else {
        return None;
    };
    let equals = ahead(tokens, 3, &['=', ';']);
    let value = matches!(tokens.get(equals), Some((_, Sign('=')))).then_some(equals + 1)?;
    Some((name, &tokens[value..ahead(tokens, value, &[';'])]))
}

/// The constant that this is, or is one of the texts of: `NAME`, `NAME[..]`.
fn named<'a>(tokens: &Tokens<'a>) -> Option<&'a str> {
    match tokens {
        [(_, Word(name))] => Some(name),
        [(_, Word(name)), (_, Sign('[')), ..] if close(tokens, 1) + 1 == tokens.len() => Some(name),
        _ => None,
    }
}

/// The lines of the texts in `tokens` that no mark stands before.
fn unmarked(tokens: &Tokens<'_>) -> Vec<usize> {
    let texts = tokens.iter().enumerate().filter(|(_, (_, token))| matches!(token, Text(_)));
    texts.filter(|(at, _)| !marks(&tokens[..*at])).map(|(_, (line, _))| *line).collect()
}

/// Reads a source.
pub fn read(source: &str) -> Source {
    let mut reader = Reader { rest: source, line: 1 };
    let tokens: Vec<_> = std::iter::from_fn(|| reader.token()).collect();
    let (tokens, tests) = without_tests(&tokens);
    let mut found = Source { tests, ..Source::default() };
    // The constants with texts that are not marked, and those that are handed
    // to `tr`: which are the same only by mistake.
    let (mut plain, mut handed) = (BTreeMap::<&str, Vec<usize>>::new(), Vec::new());
    for at in 0..tokens.len() {
        let here = &tokens[at..];
        if let (line, Text(text)) = &tokens[at] {
            if marks(&tokens[..at]) {
                found.texts.push((*line, text.clone()));
            }
        } else if begins(here, &["tr", "("]) && !(at > 0 && begins(&tokens[at - 1..], &["fn"])) {
            let inside = &here[2..close(here, 1)];
            handed.extend(named(inside));
            // A text that is all there is, is marked by being there.
            if !matches!(inside, [(_, Text(_)), ..]) {
                found.hidden.extend(unmarked(inside));
            }
        } else if begins(here, &["program", "!", "{"]) {
            let inside = &here[3..close(here, 2)];
            found.program = said(inside, "id").zip(said(inside, "name"));
        } else if let Some((name, value)) = constant(here) {
            if let [(_, Text(text))] = value {
                found.constants.insert(name.to_string(), text.clone());
            }
            plain.entry(name).or_default().extend(unmarked(value));
        }
    }
    found.hidden.extend(handed.iter().filter_map(|name| plain.get(name)).flatten());
    found.hidden.sort();
    found.hidden.dedup();
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(source: &str) -> Vec<(usize, String)> {
        read(source).texts
    }

    #[test]
    fn marked_texts_are_found_with_their_lines() {
        let source = r##"
            const LABELS: [&str; 2] = [t!("Open"), t!("Say \"yes\"")];
            fn paint() {
                label(tr("Close|gap"));
                label(&duffos_sdk::lang::tf!(
                    "{name} is full.",
                    name = tr("Disk"),
                ));
                label(tr(LABELS[0]));
                label(tr("One \
                          line"), tr("\u{e8} \x41\n"), tr(r#"a "b" \"#));
            }
        "##;
        let found = read(source);
        let wanted = [
            (2, "Open"),
            (2, "Say \"yes\""),
            (4, "Close|gap"),
            (6, "{name} is full."),
            (7, "Disk"),
            (10, "One line"),
            (11, "è A\n"),
            (11, "a \"b\" \\"),
        ];
        assert_eq!(found.texts, wanted.map(|(line, text)| (line, text.to_string())));
        assert!(found.hidden.is_empty());
    }

    #[test]
    fn what_only_looks_like_a_mark_is_none() {
        let source = r##"
            // tr("a comment")
            /* t!("another /* tr("inside") */ one") */
            /// tf!("{an} example", an = 1)
            fn tr(text: &'static str) -> &'static str { "tr(\"no\")" }
            macro_rules! t { ($text:literal) => { $text }; }
            fn other<'t>(quote: char) { str("a"); attr("b"); at!("c"); quote == '"'; quote == '\''; tr(quote); }
            const RAW: &str = r#"t!("d")"#;
            const BYTES: &[u8] = b"tr(\"e\")";
        "##;
        assert_eq!(texts(source), []);
        // After all the quotes, a mark is found again.
        assert_eq!(texts(&format!("{source} tr(\"here\")")), [(10, "here".to_string())]);
        // A source that ends too early is read up to its end.
        for cut in [
            "tr(",
            "tr(\"open",
            "t!(r#\"open",
            "/* open",
            "'",
            "'\\",
            "\"\\",
            "\"\\u{",
            "#[cfg(test)]",
            "program! {",
            "program! { id:",
            "const A: &str = ",
        ] {
            read(cut);
        }
    }

    #[test]
    fn a_text_that_nobody_can_find_is_told() {
        let found = read(
            "tr(if one { \"1 file\" } else { t!(\"files\") });\n\
             tr(name);\n\
             tr(match kind {\n    A => \"a\",\n    B => tr(\"b\"),\n});\n",
        );
        assert_eq!(found.hidden, [1, 4]);
        assert_eq!(found.texts, [(1, "files".to_string()), (5, "b".to_string())]);
        // By the name of a constant. One that is marked is found, and one that
        // is not handed to `tr` may be anything.
        let found = read(
            "const OFF: &str = \"Off\";\n\
             static DAYS: [&str; 2] = [\n    \"Monday\",\n    t!(\"Tuesday\"),\n];\n\
             const ON: &str = t!(\"On\");\n\
             const ID: &str = \"clock\";\n\
             fn a() -> &'static str { tr(OFF); tr(DAYS[at(1)]); tr(ON); tr(ID.name); tr(DAYS[0].name); tr(OFF) }\n",
        );
        assert_eq!(found.hidden, [1, 3]);
        assert_eq!(found.texts, [(4, "Tuesday".to_string()), (6, "On".to_string())]);
    }

    #[test]
    fn what_says_itself_is_found() {
        let found = texts("say!(to, \"no {what}\", what = Word(\"room\")); say!(to,\n\"left\"); other!(to, \"d\"); said!(\"kept\")");
        assert_eq!(found, [(1, "no {what}".to_string()), (2, "left".to_string()), (2, "kept".to_string())]);
    }

    #[test]
    fn a_mark_may_have_any_brackets() {
        let found = texts("t![\"a\"]; tf! {\n\"{b}\", b = 1 } t!(\"c\"); vec![\"d\"]; tr[\"e\"];");
        assert_eq!(found, [(1, "a".to_string()), (2, "{b}".to_string()), (2, "c".to_string())]);
    }

    #[test]
    fn what_is_for_tests_is_left_out() {
        let found = read(
            "tr(\"before\");\n\
             #[cfg(test)]\nmod tests;\n\
             #[cfg(test)]\npub fn kept(at: [u8; 2]) -> &str { tr(\"of a test\") }\n\
             tr(\"between\");\n\
             #[cfg(test)]\nuse a::{b, c};\n\
             #[cfg(test)]\nmod inside { fn a() { t!(\"of another\"); } }\n\
             #[cfg(feature = \"gui\")]\nfn after() { tr(\"after\") }\n",
        );
        assert_eq!(found.texts.iter().map(|(_, text)| text.as_str()).collect::<Vec<_>>(), ["before", "between", "after"]);
        assert_eq!(found.tests, ["tests"]);

        // What is not an item ends with a comma or with the brackets around it,
        // and what follows is a part of the program again.
        let found = read(
            "struct A { a: u8, #[cfg(test)] b: [u8; 2] }\nfn one() { tr(\"1\") }\n\
             match a { #[cfg(test)] A => tr(\"of a test\"), B => tr(\"2\") }\n\
             #[cfg(test)] fn test<A, B>(a: A, b: B) { tr(\"of a test\") }\ntr(\"3\");\n\
             #[cfg(test)]\n#[allow(unused)]\npub(crate) mod probe;\ntr(\"4\");",
        );
        assert_eq!(found.texts.iter().map(|(_, text)| text.as_str()).collect::<Vec<_>>(), ["1", "2", "3", "4"]);
        assert_eq!(found.tests, ["probe"]);
    }

    #[test]
    fn a_program_says_its_id_and_its_name() {
        let text = |text: &str| Said::Text(text.to_string());
        let found = read("duffos_sdk::program! {\n main: main,\n id: \"clock\",\n version: env!(\"V\"),\n name: \"Clock\",\n}");
        assert_eq!(found.program, Some((text("clock"), text("Clock"))));
        let found = read("program! { id: programs::EDITOR, name: \"Editor\" }");
        assert_eq!(found.program, Some((Said::Constant("EDITOR".into()), text("Editor"))));
        assert_eq!(read("program! { main: main }").program, None);

        let found = read("pub const EDITOR: &str = \"regedit\"; const A: u8 = 1; const B: [&str; 1] = [\"b\"]; const fn c() {}");
        assert_eq!(found.constants, BTreeMap::from([("EDITOR".to_string(), "regedit".to_string())]));
    }
}
