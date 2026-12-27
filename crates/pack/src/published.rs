//! What was published, and under which number.
//!
//! A version is a promise about contents: whoever has 2.0.0 of a program has the same
//! program as everybody else who has it. A computer holds to it as well. It takes a
//! package of the number that it has already for the same one and offers nothing newer, and
//! nobody who reads "2.0.0" in a report knows what was run if there are two of them. So a
//! number that was published once never comes again with something else in it.
//!
//! The folder of the programs has the list of what was published ([`FILE`]), with a line
//! for each package:
//!
//! ```text
//! clock 2.2.0 8d3c...
//! clock 2.0.0 -
//! ```
//!
//! The sum is that of the head of the package, which holds the sums of all its files, as it is
//! when nobody has signed it: a package has the same one before and after. It says whether the
//! same thing was built because the same sources make the same program in whatever folder they lie
//! (`host::build_alike`), with the same version of the compiler. A dash stands for a
//! package whose sum nobody has written down: its number is used up, whatever is in it.

use std::path::Path;
use std::{fmt, fs};

use crate::sign::{BLOCK_HEAD_BYTES, ENTRY_BYTES};
use crate::{
    Description, FORMAT, SIGNATURE, SUM_BYTES, Sha256, Sum, compare_versions, from_memory, is_id, is_version, read_head,
};

/// The list, in the folder of the programs.
pub const FILE: &str = "published.txt";
/// What stands for a sum that is not known.
const NOT_KNOWN: &str = "-";

/// One package that was published.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Published {
    pub id: String,
    pub version: String,
    /// The sum of its head, if it is known.
    pub sum: Option<Sum>,
}

/// A line of the list.
impl fmt::Display for Published {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {} ", self.id, self.version)?;
        match &self.sum {
            Some(sum) => sum.iter().try_for_each(|byte| write!(f, "{byte:02x}")),
            None => f.write_str(NOT_KNOWN),
        }
    }
}

/// Everything that was published.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct List(Vec<Published>);

/// Reads the digits of a sum: two for each byte of it.
fn read_sum(text: &str) -> Option<Sum> {
    let (pairs, rest) = text.as_bytes().as_chunks::<2>();
    let mut sum = [0; SUM_BYTES];
    if pairs.len() != sum.len() || !rest.is_empty() {
        return None;
    }
    for (byte, pair) in sum.iter_mut().zip(pairs) {
        let [high, low] = pair.map(|digit| char::from(digit).to_digit(16));
        *byte = (high? << 4 | low?) as u8;
    }
    Some(sum)
}

impl List {
    /// Reads the list. Lines that are empty or begin with `#` say nothing.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut list = Self::default();
        for (index, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let wrong = |what: &str| Err(format!("{FILE}, line {}: {what}", index + 1));
            let words: Vec<&str> = line.split_whitespace().collect();
            let [id, version, sum] = words.as_slice() else {
                return wrong("a line has the id of a program, a version and a sum, or \"-\" for one that is not known");
            };
            if !is_id(id) {
                return wrong("the first word is not the id of a program");
            }
            if !is_version(version) {
                return wrong("the second word is not a version");
            }
            let sum = match *sum {
                NOT_KNOWN => None,
                text => match read_sum(text) {
                    None => return wrong("the third word is neither the 64 digits of a sum nor \"-\""),
                    sum => sum,
                },
            };
            if list.of(id, version).is_some() {
                return wrong("this version was published before");
            }
            list.0.push(Published { id: (*id).into(), version: (*version).into(), sum });
        }
        Ok(list)
    }

    /// Reads the list in the folder of the programs.
    pub fn read(programs: &Path) -> Result<Self, String> {
        let file = programs.join(FILE);
        let text = fs::read_to_string(&file).map_err(|error| format!("cannot read {}: {error}", file.display()))?;
        Self::parse(&text)
    }

    /// Whether anything of this program was ever published.
    pub fn names(&self, id: &str) -> bool {
        self.0.iter().any(|published| published.id == id)
    }

    /// What was published under this number. `1.2` and `1.2.0` are the same one, as they are
    /// for a computer.
    pub fn of(&self, id: &str, version: &str) -> Option<&Published> {
        self.0.iter().find(|published| published.id == id && compare_versions(&published.version, version).is_eq())
    }

    /// Whether a package can go out as what it says it is. The error says in one sentence
    /// what is wrong with it, and in another what is to be done.
    pub fn check(&self, package: &[u8]) -> Result<(), String> {
        let (description, sum) = read(package)?;
        let (id, version) = (&description.id, &description.version);
        let raise = "A version that was published never comes again with other contents: this one needs a higher number";
        match self.of(id, version) {
            None => Ok(()),
            Some(Published { sum: Some(known), .. }) if *known == sum => Ok(()),
            Some(Published { sum: Some(_), .. }) => {
                Err(format!("{id} {version} was published with something else in it ({FILE}). {raise}."))
            }
            Some(Published { sum: None, .. }) => Err(format!(
                "{id} {version} was published, and nobody has written down with what in it ({FILE}). {raise}, unless it \
                 is the package of then; that one's line would be\n{}",
                line(id, version, sum)
            )),
        }
    }
}

/// The line that the list gets when this package is published.
pub fn line_of(package: &[u8]) -> Result<String, String> {
    let (description, sum) = read(package)?;
    Ok(line(&description.id, &description.version, sum))
}

/// What a package says it is, and its sum for the list.
fn read(package: &[u8]) -> Result<(Description, Sum), String> {
    let head = read_head(package.len() as u64, from_memory(package)).map_err(|error| error.to_string())?;
    // The head begins with whether it is signed, and ends with its own sum and the signatures.
    // The files are behind it.
    let signatures = match head.signatures.len() {
        0 => 0,
        count => BLOCK_HEAD_BYTES + count * ENTRY_BYTES,
    };
    let end = package.len() - head.bytes as usize - signatures - SUM_BYTES;
    let mut unsigned = package[..end].to_vec();
    unsigned[SIGNATURE.len()..][..4].copy_from_slice(&FORMAT.to_le_bytes());
    Ok((head.description, Sha256::of(&unsigned)))
}

fn line(id: &str, version: &str, sum: Sum) -> String {
    Published { id: id.into(), version: version.into(), sum: Some(sum) }.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sign::sign_package;
    use crate::{Description, build};

    fn package(version: &str, readme: &str) -> Vec<u8> {
        let description = Description {
            id: "clock".into(),
            name: "Clock".into(),
            version: version.into(),
            program: "clock.app".into(),
            about: String::new(),
            needs: Vec::new(),
        };
        build(&description, &[("clock.app", b"the program"), ("readme.txt", readme.as_bytes())]).unwrap()
    }

    #[test]
    fn a_number_that_was_published_comes_again_with_the_same_contents_only() {
        let published = package("2.2.0", "About the clock.");
        let list = List::parse(&format!("# What was.\n\n{}\nclock 2.0.0 -\n", line_of(&published).unwrap())).unwrap();
        assert_eq!(list.check(&published), Ok(()));
        // The same one with a signature is still the same.
        assert_eq!(list.check(&sign_package(&published, &[7; 32]).unwrap()), Ok(()));
        // A number that nobody has seen can hold anything.
        assert_eq!(list.check(&package("2.3.0", "Another text.")), Ok(()));

        let error = list.check(&package("2.2.0", "Another text.")).unwrap_err();
        assert!(error.starts_with("clock 2.2.0 was published with something else in it (published.txt). "), "{error}");
        assert!(error.ends_with("this one needs a higher number."), "{error}");
        // Of this one nobody knows what was in it. The line it would have is said.
        let old = package("2.0.0", "");
        let error = list.check(&old).unwrap_err();
        assert!(error.starts_with("clock 2.0.0 was published, and nobody has written down "), "{error}");
        assert!(error.ends_with(&line_of(&old).unwrap()), "{error}");
        // What is no package is refused as such.
        assert!(list.check(b"some words").is_err());
    }

    #[test]
    fn a_line_is_read_as_it_is_written() {
        let line = line_of(&package("2.2.0", "")).unwrap();
        let list = List::parse(&line).unwrap();
        assert_eq!(list.0.len(), 1);
        assert_eq!(list.of("clock", "2.2.0").unwrap().to_string(), line);
        assert_eq!(List::parse("peek 0.6.0 -").unwrap().of("peek", "0.6.0").unwrap().to_string(), "peek 0.6.0 -");
        assert_eq!(list.of("clock", "2.2"), list.of("clock", "2.2.0"));
        assert_eq!((list.of("clock", "2.2.1"), list.of("peek", "2.2.0")), (None, None));
        assert!(list.names("clock") && !list.names("peek"));
    }

    #[test]
    fn a_list_that_makes_no_sense_is_refused_with_its_line() {
        let sum = "0123456789abcdef".repeat(4);
        for (text, line) in [
            (String::from("clock 2.0.0"), 1),
            (String::from("clock 2.0.0 - more"), 1),
            (String::from("Clock 2.0.0 -"), 1),
            (String::from("clock ../2 -"), 1),
            (format!("# fine\nclock 2.0.0 {}", &sum[1..]), 2),
            (format!("clock 2.0.0 {}g", &sum[1..]), 1),
            (format!("clock 2.0.0 {sum}\n\nclock 2.0 -"), 3),
        ] {
            let error = List::parse(&text).unwrap_err();
            assert!(error.starts_with(&format!("published.txt, line {line}: ")), "{text:?}: {error}");
        }
    }
}
