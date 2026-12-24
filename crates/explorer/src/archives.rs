//! The kinds of archives there are, told apart by the names of their files.
//! What is in one is for the crate `duffos-archive`.

use crate::names::split;

/// A kind of archive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Zip,
    Tar,
    /// A tar that is packed with gzip.
    TarGz,
    /// One file that is packed with gzip.
    Gz,
}

impl Kind {
    /// The endings, the longer ones before those they end with.
    const ENDINGS: [(&'static str, Kind); 5] =
        [(".tar.gz", Kind::TarGz), (".tgz", Kind::TarGz), (".zip", Kind::Zip), (".tar", Kind::Tar), (".gz", Kind::Gz)];

    /// The kind an archive with this name is, and the name without what says so:
    /// "photos.tar.gz" is a [`Kind::TarGz`] of "photos".
    fn split(name: &str) -> Option<(&str, Kind)> {
        Self::ENDINGS.into_iter().find_map(|(ending, kind)| {
            let (stem, end) = name.split_at_checked(name.len().checked_sub(ending.len())?)?;
            (!stem.is_empty() && end.eq_ignore_ascii_case(ending)).then_some((stem, kind))
        })
    }

    /// The kind an archive with this name is.
    pub fn of(name: &str) -> Option<Kind> {
        Self::split(name).map(|(_, kind)| kind)
    }

    /// What the thing is called that is in the archive: its name without the
    /// ending. This is the name of the folder it is unpacked into, so it is
    /// one that a folder can have.
    pub fn stem(name: &str) -> &str {
        let stem = Self::split(name).map_or(split(name).0, |(stem, _)| stem);
        let stem = stem.trim_end_matches(['.', ' ']);
        if stem.is_empty() { name } else { stem }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ending_says_the_kind() {
        for (name, kind, stem) in [
            ("photos.zip", Some(Kind::Zip), "photos"),
            ("Photos.ZIP", Some(Kind::Zip), "Photos"),
            ("a.b.tar", Some(Kind::Tar), "a.b"),
            ("linux-6.1.tar.gz", Some(Kind::TarGz), "linux-6.1"),
            ("linux.TGZ", Some(Kind::TarGz), "linux"),
            ("notes.txt.gz", Some(Kind::Gz), "notes.txt"),
            ("end. .zip", Some(Kind::Zip), "end"),
            ("...zip", Some(Kind::Zip), "...zip"),
            (".zip", None, ".zip"),
            ("zip", None, "zip"),
            ("notes.txt", None, "notes"),
            ("\u{e8}\u{e8}.\u{e8}ip", None, "\u{e8}\u{e8}"),
        ] {
            assert_eq!(Kind::of(name), kind, "{name}");
            assert_eq!(Kind::stem(name), stem, "{name}");
        }
    }
}
