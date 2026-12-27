//! The licences that somebody has looked at, and what each of them wants from whoever hands on a program
//! with something in it that stands under it.
//!
//! A part of DuffOS under any other licence stops the build. Before a line is added here, its
//! text has to be read, and what it wants has to be done: that is what the line stands for.

/// A licence that was looked at.
#[derive(Debug, PartialEq, Eq)]
pub struct Known {
    /// What it is called in a `Cargo.toml` (<https://spdx.org/licenses>).
    pub id: &'static str,
    /// Words that are in no other text, in the form that [`words`] gives them.
    tells: &'static str,
    /// Words of a longer licence that begins in the same way. A text with them is that one.
    unless: &'static str,
    /// How the first line begins that is the same for everybody. What stands above it says who
    /// has written the part. Without one the text is the same for everybody from its first line on.
    pub begins: &'static str,
    /// Whether it wants people to be told where they get the source.
    pub wants_source: bool,
    /// What it wants from whoever hands on a program.
    pub wants: &'static str,
}

impl Known {
    const fn new(id: &'static str, tells: &'static str, begins: &'static str, wants: &'static str) -> Self {
        Self { id, tells, unless: "", begins, wants_source: false, wants }
    }

    /// Whether this text, in the form that [`words`] gives it, has the licence in it.
    pub fn is_in(&self, words: &str) -> bool {
        words.contains(self.tells) && (self.unless.is_empty() || !words.contains(self.unless))
    }
}

/// The one that wants a file NOTICE of the part to go along, if there is one.
pub const APACHE: &str = "Apache-2.0";

/// All of them, in the order in which one is taken where the user of a crate may choose: those that
/// are short, and that everybody else chose already, first.
pub const KNOWN: [Known; 15] = [
    Known::new(
        "MIT",
        "to any person obtaining a copy of this software and associated documentation files",
        "Permission is hereby",
        "its text and the lines about copyright go along",
    ),
    Known::new(
        "ISC",
        "with or without fee is hereby granted provided that the above copyright notice",
        "Permission to use",
        "its text and the lines about copyright go along",
    ),
    Known {
        unless: "provided that the above copyright notice",
        ..Known::new("0BSD", "with or without fee is hereby granted", "Permission to use", "nothing")
    },
    Known::new(
        "Zlib",
        "this software is provided as is without any express or implied warranty",
        "This software is provided",
        "nobody says that he has written it himself, and what was changed is marked",
    ),
    Known {
        unless: "endorse or promote products",
        ..Known::new(
            "BSD-2-Clause",
            "redistribution and use in source and binary forms",
            "Redistribution and use",
            "its text and the lines about copyright go along",
        )
    },
    Known::new(
        "BSD-3-Clause",
        "endorse or promote products derived from this software without specific prior written permission",
        "Redistribution and use",
        "its text and the lines about copyright go along, and nobody advertises with the names in them",
    ),
    Known::new(
        "SunPro",
        "permission to use copy modify and distribute this software is freely granted provided that this notice is preserved",
        "Permission to use",
        "the notice stays as it is",
    ),
    Known::new(
        "libpng-2.0",
        "png reference library license version 2",
        "",
        "nobody says that he has written it himself, and what was changed is marked",
    ),
    Known::new("Unlicense", "this is free and unencumbered software released into the public domain", "", "nothing"),
    Known::new("CC0-1.0", "cc0 1 0 universal", "", "nothing"),
    Known::new(
        "Unicode-3.0",
        "unicode license v3",
        "",
        "its text goes along, and nobody advertises with the name of a holder",
    ),
    Known::new(
        "CDLA-Permissive-2.0",
        "community data license agreement permissive version 2 0",
        "",
        "its text goes along with the data",
    ),
    Known::new(
        "OFL-1.1",
        "sil open font license version 1 1",
        "",
        "its text and the lines about copyright go along with the font, which is not sold by itself; a changed \
         font does not have a name that was kept for the first one, and stays under this licence",
    ),
    Known::new(
        APACHE,
        "apache license version 2 0 january 2004",
        "",
        "its text goes along, and what the part has in a file NOTICE; what was changed is marked",
    ),
    Known {
        wants_source: true,
        ..Known::new(
            "MPL-2.0",
            "mozilla public license version 2 0",
            "",
            "whoever gets the program is told where the source of this part is to be had; it stays under this \
             licence, also where it was changed",
        )
    },
];

/// The licence that a text, in the form that [`words`] gives it, is.
pub fn in_text(words: &str) -> Option<&'static Known> {
    KNOWN.iter().find(|known| known.is_in(words))
}

/// The words of a text in small letters with one blank between them. Two texts that differ in
/// how their lines are broken, or in the form of their quotation marks, are the same like this.
pub fn words(text: &str) -> String {
    let mut words = String::with_capacity(text.len());
    for word in text.split(|sign: char| !sign.is_alphanumeric()).filter(|word| !word.is_empty()) {
        if !words.is_empty() {
            words.push(' ');
        }
        words.extend(word.chars().flat_map(char::to_lowercase));
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_licence_is_known_by_words_that_stand_in_no_other() {
        for known in &KNOWN {
            assert_eq!(words(known.tells), known.tells, "{}", known.id);
            assert_eq!(words(known.unless), known.unless, "{}", known.id);
            assert_eq!(in_text(known.tells), Some(known), "{}", known.id);
        }
        // Two pairs begin in the same way, and more words make the longer one of it.
        let id = |text: &str| in_text(&words(text)).map(|known| known.id);
        let grant = "Permission to use, copy, modify, and/or distribute this software for any purpose with or without fee is hereby granted";
        assert_eq!(id(grant), Some("0BSD"));
        assert_eq!(id(&format!("{grant}, provided that the above\ncopyright notice appears")), Some("ISC"));
        let sources = "Redistribution and use in source and binary forms are permitted.";
        assert_eq!(id(sources), Some("BSD-2-Clause"));
        let names = "No name may be used to endorse or promote products derived from this software without specific prior written permission.";
        assert_eq!(id(&format!("{sources} {names}")), Some("BSD-3-Clause"));
        assert_eq!(id("Everything is forbidden."), None);
    }
}
