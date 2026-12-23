//! The pages of a PDF file, if each of them is one picture, as here.
//!
//! This is for the tests of the system, which look at what a program has printed. It
//! is not a reader for files of others: what those have beside pictures, or in which
//! other ways a picture can be packed, is an error. But it goes the way through the
//! file that the standard has (ISO 32000, 7.5), from the end to the table of the parts
//! and from there to the pages, and knows nothing of how [`super::Pdf`] arranges them.

use alloc::vec::Vec;

use duffos_lang::t;

use crate::PrintError;
use crate::page::Colours;

/// A page of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// Width and height of the page in hundredths of a point.
    pub page: (i64, i64),
    pub width: usize,
    pub height: usize,
    pub colours: Colours,
    /// The dots, line by line from the top.
    pub dots: Vec<u8>,
}

/// So deep may lists and dictionaries lie in each other.
const DEEPEST: usize = 8;

const OTHER: PrintError = PrintError::NotSupported(t!("something else than a picture for each page"));

/// Something in a file.
#[derive(Clone, Debug, PartialEq)]
enum Object<'a> {
    /// In hundredths.
    Number(i64),
    Name(&'a [u8]),
    /// A part with that number, which is elsewhere.
    Part(usize),
    List(Vec<Object<'a>>),
    Dictionary(Vec<(&'a [u8], Object<'a>)>),
    /// A text, a word, whatever nobody asks for here.
    Other,
}

impl<'a> Object<'a> {
    fn get(&self, name: &str) -> Result<&Object<'a>, PrintError> {
        let Object::Dictionary(entries) = self else { return Err(PrintError::CONTRADICTS) };
        let found = entries.iter().find(|(known, _)| *known == name.as_bytes());
        found.map(|(_, object)| object).ok_or(PrintError::CONTRADICTS)
    }

    fn list(&self) -> Result<&[Object<'a>], PrintError> {
        if let Object::List(objects) = self { Ok(objects) } else { Err(PrintError::CONTRADICTS) }
    }

    fn hundredths(&self) -> Result<i64, PrintError> {
        if let Object::Number(number) = self { Ok(*number) } else { Err(PrintError::CONTRADICTS) }
    }

    fn count(&self) -> Result<usize, PrintError> {
        usize::try_from(self.hundredths()? / 100).map_err(|_| PrintError::CONTRADICTS)
    }

    fn is_name(&self, name: &str) -> bool {
        *self == Object::Name(name.as_bytes())
    }
}

/// Reads what is at one place after the other.
#[derive(Clone)]
struct Words<'a> {
    file: &'a [u8],
    at: usize,
}

const BLANKS: &[u8] = b" \t\r\n\x0C\0";
const BRACKETS: &[u8] = b"()<>[]{}/%";

impl<'a> Words<'a> {
    fn rest(&self) -> &'a [u8] {
        self.file.get(self.at..).unwrap_or_default()
    }

    fn skip_blanks(&mut self) {
        while let Some(&byte) = self.rest().first() {
            if byte == b'%' {
                self.at += self.rest().iter().take_while(|&&byte| byte != b'\n' && byte != b'\r').count();
            } else if BLANKS.contains(&byte) {
                self.at += 1;
            } else {
                break;
            }
        }
    }

    /// The next word: a bracket, or what stands between blanks and brackets.
    fn word(&mut self) -> Result<&'a [u8], PrintError> {
        self.skip_blanks();
        let rest = self.rest();
        let length = match rest {
            [] => return Err(PrintError::ENDS),
            [b'<', b'<', ..] | [b'>', b'>', ..] => 2,
            [b'/', name @ ..] => 1 + word_length(name),
            [first, ..] if BRACKETS.contains(first) => 1,
            _ => word_length(rest),
        };
        self.at += length;
        Ok(&rest[..length])
    }

    fn expect(&mut self, wanted: &str) -> Result<(), PrintError> {
        if self.word()? == wanted.as_bytes() { Ok(()) } else { Err(PrintError::CONTRADICTS) }
    }

    fn count(&mut self) -> Result<usize, PrintError> {
        number(self.word()?).ok_or(PrintError::CONTRADICTS).and_then(|number| Object::Number(number).count())
    }

    fn object(&mut self, depth: usize) -> Result<Object<'a>, PrintError> {
        if depth > DEEPEST {
            return Err(PrintError::CONTRADICTS);
        }
        match self.word()? {
            b"<<" => {
                let mut entries = Vec::new();
                loop {
                    match self.word()? {
                        b">>" => return Ok(Object::Dictionary(entries)),
                        [b'/', name @ ..] => entries.push((name, self.object(depth + 1)?)),
                        _ => return Err(PrintError::CONTRADICTS),
                    }
                }
            }
            b"[" => {
                let mut objects = Vec::new();
                loop {
                    let before = self.at;
                    if self.word()? == b"]" {
                        return Ok(Object::List(objects));
                    }
                    self.at = before;
                    objects.push(self.object(depth + 1)?);
                }
            }
            b"(" => self.text(b')'),
            b"<" => self.text(b'>'),
            [b'/', name @ ..] => Ok(Object::Name(name)),
            word => {
                let Some(first) = number(word) else { return Ok(Object::Other) };
                // `12 0 R` is no number but part 12.
                let mut ahead = self.clone();
                if let (Ok(b"0"), Ok(b"R")) = (ahead.word(), ahead.word()) {
                    self.at = ahead.at;
                    return Object::Number(first).count().map(Object::Part);
                }
                Ok(Object::Number(first))
            }
        }
    }

    /// Skips a text without brackets in it.
    fn text(&mut self, end: u8) -> Result<Object<'a>, PrintError> {
        let length = self.rest().iter().position(|&byte| byte == end).ok_or(PrintError::ENDS)?;
        self.at += length + 1;
        Ok(Object::Other)
    }
}

fn word_length(text: &[u8]) -> usize {
    text.iter().take_while(|byte| !BLANKS.contains(byte) && !BRACKETS.contains(byte)).count()
}

/// A number in hundredths, with two places behind the point at the most.
fn number(word: &[u8]) -> Option<i64> {
    let word = core::str::from_utf8(word).ok()?;
    let (whole, part) = word.split_once('.').unwrap_or((word, ""));
    if whole.len() > 12 || part.len() > 2 || !part.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let part = part.parse::<i64>().unwrap_or(0) * if part.len() == 1 { 10 } else { 1 };
    let whole: i64 = whole.parse().ok()?;
    (whole >= 0).then_some(whole * 100 + part)
}

/// A file, and where its parts are.
struct File<'a> {
    bytes: &'a [u8],
    places: Vec<usize>,
}

impl<'a> File<'a> {
    fn words(&self, at: usize) -> Words<'a> {
        Words { file: self.bytes, at }
    }

    /// The object, or the part it stands for.
    fn follow(&self, object: &Object<'a>) -> Result<Object<'a>, PrintError> {
        if let Object::Part(number) = object { Ok(self.part(*number)?.0) } else { Ok(object.clone()) }
    }

    /// A part, and where the reader is behind it.
    fn part(&self, number: usize) -> Result<(Object<'a>, Words<'a>), PrintError> {
        let mut words = self.words(*self.places.get(number).ok_or(PrintError::CONTRADICTS)?);
        if words.count()? != number {
            return Err(PrintError::CONTRADICTS);
        }
        words.expect("0")?;
        words.expect("obj")?;
        Ok((words.object(0)?, words))
    }

    /// What is said about a stream, and the bytes of it.
    fn stream(&self, object: &Object<'a>) -> Result<(Object<'a>, &'a [u8]), PrintError> {
        let Object::Part(number) = object else { return Err(PrintError::CONTRADICTS) };
        let (about, mut words) = self.part(*number)?;
        words.expect("stream")?;
        // One end of a line, and no more: the bytes begin right behind it.
        words.at += match words.rest() {
            [b'\n', ..] => 1,
            [b'\r', b'\n', ..] => 2,
            _ => return Err(PrintError::CONTRADICTS),
        };
        let length = self.follow(about.get("Length")?)?.count()?;
        let bytes = words.rest().get(..length).ok_or(PrintError::ENDS)?;
        words.at += length;
        words.expect("endstream")?;
        words.expect("endobj")?;
        Ok((about, bytes))
    }

    fn page(&self, page: &Object<'a>) -> Result<Picture, PrintError> {
        let page = self.follow(page)?;
        let sheet = page.get("MediaBox")?.list()?.iter().map(Object::hundredths).collect::<Result<Vec<_>, _>>()?;
        let &[0, 0, width, height] = &sheet[..] else { return Err(PrintError::CONTRADICTS) };

        // What is done on the page is this and nothing more: the picture, from edge to
        // edge.
        let (_, work) = self.stream(page.get("Contents")?)?;
        let mut words = Words { file: work, at: 0 };
        words.expect("q")?;
        for wanted in [width, 0, 0, height, 0, 0] {
            if words.object(0)? != Object::Number(wanted) {
                return Err(OTHER);
            }
        }
        words.expect("cm")?;
        let Object::Name(name) = words.object(0)? else { return Err(OTHER) };
        words.expect("Do")?;
        words.expect("Q")?;
        if words.word() != Err(PrintError::ENDS) {
            return Err(OTHER);
        }

        let name = core::str::from_utf8(name).map_err(|_| PrintError::CONTRADICTS)?;
        let (about, packed) = self.stream(page.get("Resources")?.get("XObject")?.get(name)?)?;
        if !about.get("Subtype")?.is_name("Image") || !about.get("Filter")?.is_name("RunLengthDecode") {
            return Err(OTHER);
        }
        let space = about.get("ColorSpace")?;
        let colours = [("DeviceGray", Colours::Grey), ("DeviceRGB", Colours::Rgb)].into_iter().find(|(name, _)| space.is_name(name));
        let (_, colours) = colours.filter(|_| about.get("BitsPerComponent") == Ok(&Object::Number(800))).ok_or(OTHER)?;
        let picture = (about.get("Width")?.count()?, about.get("Height")?.count()?);
        let dots = picture.0.checked_mul(picture.1).and_then(|dots| dots.checked_mul(colours.bytes()));
        let dots = unpack(packed, dots.ok_or(PrintError::CONTRADICTS)?)?;
        Ok(Picture { page: (width, height), width: picture.0, height: picture.1, colours, dots })
    }
}

/// Undoes `RunLengthDecode`. The end has to be there, and `length` bytes before it.
fn unpack(packed: &[u8], length: usize) -> Result<Vec<u8>, PrintError> {
    let mut bytes = Vec::new();
    let mut rest = packed;
    loop {
        let (&kind, behind) = rest.split_first().ok_or(PrintError::ENDS)?;
        let count = usize::from(kind);
        rest = match kind {
            0..=127 => {
                let (plain, behind) = behind.split_at_checked(count + 1).ok_or(PrintError::ENDS)?;
                bytes.extend(plain);
                behind
            }
            128 => return if bytes.len() == length { Ok(bytes) } else { Err(PrintError::CONTRADICTS) },
            _ => {
                let (&byte, behind) = behind.split_first().ok_or(PrintError::ENDS)?;
                bytes.resize(bytes.len() + 257 - count, byte);
                behind
            }
        };
        if bytes.len() > length {
            return Err(PrintError::CONTRADICTS);
        }
    }
}

/// Reads all pages of a file.
pub fn pages(file: &[u8]) -> Result<Vec<Picture>, PrintError> {
    if !file.starts_with(b"%PDF-1.") {
        return Err(PrintError::Damaged(t!("it does not begin as such a document does")));
    }
    // The last lines say where the table is.
    let mark = b"startxref";
    let end = file.windows(mark.len()).rposition(|words| words == mark).ok_or(PrintError::ENDS)?;
    let table = Words { file, at: end + mark.len() }.count()?;

    let mut words = Words { file, at: table };
    words.expect("xref")?;
    words.expect("0")?;
    let count = words.count()?;
    words.skip_blanks();
    // The lines of the table have 20 bytes each.
    let lines = words.rest().get(..count.checked_mul(20).ok_or(PrintError::CONTRADICTS)?).ok_or(PrintError::ENDS)?;
    words.at += lines.len();
    // The place of a part that is not there is no place at all.
    let place = |line: &[u8; 20]| if line[17] == b'n' { number(&line[..10]).map(|at| (at / 100) as usize) } else { None };
    let places = lines.as_chunks::<20>().0.iter().map(|line| place(line).unwrap_or(file.len())).collect();
    words.expect("trailer")?;
    let about = words.object(0)?;

    let file = File { bytes: file, places };
    let catalogue = file.follow(about.get("Root")?)?;
    let all = file.follow(catalogue.get("Pages")?)?;
    let kids = all.get("Kids")?.list()?;
    if all.get("Count")?.count()? != kids.len() {
        return Err(PrintError::CONTRADICTS);
    }
    kids.iter().map(|page| file.page(page)).collect()
}
