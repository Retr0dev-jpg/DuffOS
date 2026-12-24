//! The translations of a language.

use alloc::string::String;
use alloc::vec::Vec;

use crate::lines::{BadLine, Problem, quoted, said};

/// Texts and their translations, in the order of the texts, so that one is
/// found quickly.
#[derive(Clone, Debug, Default)]
pub struct Catalogue {
    texts: Vec<(String, String)>,
}

impl Catalogue {
    /// The catalogue of these texts and their translations. Of a text that is
    /// there twice the last one counts: a program puts its own words behind
    /// those all programs have in common, and has its own where they differ.
    pub fn new(mut texts: Vec<(String, String)>) -> Self {
        // Each is put behind those that are not greater, so equal texts keep the
        // order they are in, and of those that are equal the first one stays. The
        // library has a faster way for thousands of texts, which takes memory
        // that may not be there.
        texts.reverse();
        for index in 1..texts.len() {
            let (sorted, rest) = texts.split_at(index);
            let place = sorted.partition_point(|(text, _)| *text <= rest[0].0);
            texts[place..=index].rotate_right(1);
        }
        texts.dedup_by(|(one, _), (other, _)| one == other);
        texts.shrink_to_fit();
        Self { texts }
    }

    /// The translation of a text as it stands in the source, with what tells
    /// it apart.
    pub fn get(&self, text: &str) -> Option<&str> {
        let place = self.texts.binary_search_by(|(english, _)| english.as_str().cmp(text)).ok()?;
        Some(&self.texts[place].1)
    }

    /// How many texts are translated.
    pub fn len(&self) -> usize {
        self.texts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.texts.is_empty()
    }
}

/// Reads one line, `"English" = "Italiano"`.
pub(crate) fn line(line: &str) -> Result<(String, String), Problem> {
    let (english, rest) = quoted(line)?;
    let rest = rest.trim_start().strip_prefix('=').ok_or(Problem::NoEqualsSign)?;
    let (translated, rest) = quoted(rest.trim_start())?;
    if !rest.trim_start().is_empty() {
        return Err(Problem::Trailing);
    }
    if english.is_empty() || translated.is_empty() {
        return Err(Problem::Empty);
    }
    Ok((english, translated))
}

/// Reads a file of translations: texts and what they become, in the order of
/// the file, and the lines that were passed over.
///
/// ```text
/// # The buttons of a question.
/// "Cancel" = "Annulla"
/// "Open|state" = "Aperto"
/// "{name} cannot be opened: {error}." = "{name} non si può aprire: {error}."
/// ```
///
/// In front of the `=` stands the text as it is in the source, with its
/// values in braces and with what tells it apart; behind it what is shown,
/// with the same values. The files a program reads are handed to
/// [`Catalogue::new`] together, its own last.
pub fn parse(text: &str) -> (Vec<(String, String)>, Vec<BadLine>) {
    let (mut texts, mut bad) = (Vec::new(), Vec::new());
    read(text, &mut texts, &mut |line| bad.push(line));
    (texts, bad)
}

/// What a text becomes, straight from the lines of a file: for whoever has a few texts,
/// the file built in, and no heap yet. A line with a `\\` in it is passed over.
pub fn find<'a>(file: &'a str, text: &str) -> Option<&'a str> {
    said(file).find_map(|(_, line)| {
        let rest = line.strip_prefix('"')?.strip_prefix(text)?.strip_prefix('"')?;
        let translated = rest.trim_start().strip_prefix('=')?.trim_start();
        translated.strip_prefix('"')?.strip_suffix('"').filter(|translated| !translated.contains(['"', '\\']))
    })
}

/// The same, with the texts put behind those that are in `texts`, and `bad`
/// told of each line that is passed over.
pub(crate) fn read(text: &str, texts: &mut Vec<(String, String)>, bad: &mut dyn FnMut(BadLine)) {
    for (number, said) in said(text) {
        match line(said) {
            Ok(pair) if texts.try_reserve(1).is_ok() => texts.push(pair),
            Ok(_) => bad(BadLine { line: number, problem: Problem::NoMemory }),
            Err(problem) => bad(BadLine { line: number, problem }),
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::*;

    #[test]
    fn a_file_is_read_line_by_line() {
        let (texts, bad) = parse(
            "# Widgets\n\
             \"Cancel\"=\"Annulla\"\n\
             \n\
             \x20 \"Say \\\"yes\\\"\" = \"Di' \\\"sì\\\"\"\n\
             \"Two\\nlines\"   =   \"Due\\nrighe\"\n",
        );
        assert_eq!(bad, []);
        let wanted = [("Cancel", "Annulla"), ("Say \"yes\"", "Di' \"sì\""), ("Two\nlines", "Due\nrighe")];
        assert_eq!(texts, wanted.map(|(english, italian)| (english.to_string(), italian.to_string())));
    }

    #[test]
    fn a_wrong_line_costs_only_itself() {
        let (texts, bad) = parse(
            "\"One\" = \"Uno\"\n\
             Two = \"Due\"\n\
             \"Three\" \"Tre\"\n\
             \"Four\" = Quattro\n\
             \"Five = \"Cinque\"\n\
             \"Six\" = \"Sei\n\
             \"Seven\" = \"Sette\" # 7\n\
             \"Eight\" = \"\"\n\
             \"\" = \"Nove\"\n\
             \"\\Ten\" = \"Dieci\"\n\
             \"Eleven\" = \"Undici\"\n",
        );
        assert_eq!(texts.len(), 2);
        assert_eq!((texts[0].1.as_str(), texts[1].1.as_str()), ("Uno", "Undici"));
        let found: Vec<(usize, Problem)> = bad.iter().map(|bad| (bad.line, bad.problem)).collect();
        assert_eq!(
            found,
            [
                (2, Problem::NoQuote),
                (3, Problem::NoEqualsSign),
                (4, Problem::NoQuote),
                // The quote that closes the first text is the one that opens
                // the second.
                (5, Problem::NoEqualsSign),
                (6, Problem::Unfinished),
                (7, Problem::Trailing),
                (8, Problem::Empty),
                (9, Problem::Empty),
                (10, Problem::BadEscape),
            ]
        );
        assert_eq!(bad[0].to_string(), "line 2: a text has to stand in quotes");
    }

    #[test]
    fn a_text_is_found_without_a_heap() {
        let file = "# Words\n\"Turn off\" = \"Spegni\"\r\n  \"Turn\"=\"Gira\"\n\"A \\\"b\\\"\" = \"c\"\n\"d\" = \"\\n\"\n\"e\" = \"f\" # g\n\"h\" i\n";
        for (text, translated) in [("Turn off", Some("Spegni")), ("Turn", Some("Gira")), ("turn", None), ("", None), ("d", None), ("e", None), ("h", None)] {
            assert_eq!(find(file, text), translated, "{text:?}");
        }
        assert_eq!(find("", "Turn"), None);
    }

    #[test]
    fn a_text_is_found_among_many_and_the_last_translation_counts() {
        let pair = |english: &str, translated: &str| (english.to_string(), translated.to_string());
        let mut texts: Vec<(String, String)> = (0..100).map(|number| pair(&number.to_string(), "common")).collect();
        texts.extend([pair("7", "own"), pair("own", "own"), pair("7", "last")]);
        let catalogue = Catalogue::new(texts);
        assert_eq!(catalogue.len(), 101);
        assert!((0..100).filter(|&number| number != 7).all(|number| catalogue.get(&number.to_string()) == Some("common")));
        assert_eq!((catalogue.get("7"), catalogue.get("own")), (Some("last"), Some("own")));
        assert_eq!((catalogue.get(""), catalogue.get("100"), catalogue.get("Own")), (None, None, None));
        assert!(Catalogue::default().is_empty() && Catalogue::new(Vec::new()).get("7").is_none());
    }
}
