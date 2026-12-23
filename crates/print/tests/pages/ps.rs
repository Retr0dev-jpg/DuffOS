//! A small PostScript, written from the "PostScript Language Reference Manual": numbers,
//! names, procedures, dictionaries, the filters a picture can be packed with, and
//! `image`. It carries out whatever a document says, with these operators; one it does
//! not know ends the test.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

/// A page that came out: how large it was asked to be, and the pictures on it.
#[derive(Debug, Default)]
pub struct Sheet {
    /// In points.
    pub size: (f64, f64),
    pub both_sides: bool,
    pub pictures: Vec<Picture>,
}

#[derive(Debug)]
pub struct Picture {
    /// Where its first dot begins and its last one ends, in points from the lower left
    /// corner of the sheet: left, top, right, bottom.
    pub place: [f64; 4],
    pub width: usize,
    pub height: usize,
    /// Three bytes for each dot, or one if it is grey.
    pub dots: Vec<u8>,
}

#[derive(Clone, Debug)]
enum Object {
    Number(f64),
    Truth(bool),
    /// A name with a `/` in front.
    Name(String),
    /// One without: it is looked up and carried out.
    Word(String),
    Procedure(Rc<Vec<Object>>),
    Array(Rc<Vec<Object>>),
    Dictionary(Rc<BTreeMap<String, Object>>),
    Text(Rc<RefCell<Vec<u8>>>),
    File(Rc<Filter>),
    Mark,
}

/// A file: the document itself, or what a filter makes of another one.
#[derive(Debug)]
enum Filter {
    Document,
    Letters { from: Rc<Filter>, ready: RefCell<Vec<u8>>, ended: Cell<bool> },
    Runs { from: Rc<Filter>, ready: RefCell<Vec<u8>>, ended: Cell<bool> },
}

type Matrix = [f64; 6];

/// `first` and then `then`.
fn times(first: Matrix, then: Matrix) -> Matrix {
    let [a, b, c, d, e, f] = first;
    let [g, h, i, j, k, l] = then;
    [a * g + b * i, a * h + b * j, c * g + d * i, c * h + d * j, e * g + f * i + k, e * h + f * j + l]
}

fn inverse([a, b, c, d, e, f]: Matrix) -> Matrix {
    let size = a * d - b * c;
    assert!(size != 0.0, "a picture without a size");
    [d / size, -b / size, -c / size, a / size, (c * f - d * e) / size, (b * e - a * f) / size]
}

fn apply([a, b, c, d, e, f]: Matrix, x: f64, y: f64) -> (f64, f64) {
    (a * x + c * y + e, b * x + d * y + f)
}

/// What `save` and `gsave` keep.
#[derive(Clone)]
struct Graphics {
    matrix: Matrix,
    space: Space,
}

#[derive(Clone)]
enum Space {
    Grey,
    Rgb,
    Table(Rc<Vec<u8>>),
}

struct Machine<'a> {
    document: &'a [u8],
    at: Cell<usize>,
    stack: Vec<Object>,
    names: BTreeMap<String, Object>,
    graphics: Graphics,
    kept: Vec<Graphics>,
    sheet: Sheet,
    sheets: Vec<Sheet>,
    reads_on: bool,
}

/// Prints a document. Printers differ in whether the end of a packed picture is gone from the
/// document together with its last dot (`reads_on`), and a document has to be right for
/// both.
pub fn print(document: &[u8], reads_on: bool) -> Vec<Sheet> {
    assert!(document.starts_with(b"%!PS"));
    let graphics = Graphics { matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], space: Space::Grey };
    let mut machine = Machine {
        document,
        at: Cell::new(0),
        stack: Vec::new(),
        names: BTreeMap::new(),
        graphics,
        kept: Vec::new(),
        // The printer is set to Letter.
        sheet: Sheet { size: (612.0, 792.0), ..Sheet::default() },
        sheets: Vec::new(),
        reads_on,
    };
    while let Some(object) = machine.scan(None) {
        machine.run(&object, false);
    }
    assert!(machine.stack.is_empty(), "{:?} is left over", machine.stack);
    assert!(machine.kept.is_empty() && machine.sheet.pictures.is_empty(), "something is not finished");
    machine.sheets
}

impl Machine<'_> {
    // --- Reading the document ---

    fn next(&self) -> Option<u8> {
        let byte = self.document.get(self.at.get()).copied()?;
        self.at.set(self.at.get() + 1);
        Some(byte)
    }

    fn back(&self) {
        self.at.set(self.at.get() - 1);
    }

    /// The next object of the document. `None` at its end, or where `closing` stands.
    fn scan(&self, closing: Option<&str>) -> Option<Object> {
        let blank = |byte: u8| matches!(byte, b' ' | b'\t' | b'\r' | b'\n' | 0x0C | 0);
        let first = loop {
            let byte = self.next()?;
            if byte == b'%' {
                while !matches!(self.next()?, b'\n' | b'\r') {}
            } else if !blank(byte) {
                break byte;
            }
        };
        let word = |first: Option<u8>| {
            let mut word: Vec<u8> = first.into_iter().collect();
            while let Some(byte) = self.next() {
                if blank(byte) {
                    // One blank belongs to the word before it. A file that is read after
                    // it begins right behind.
                    break;
                }
                if b"()<>[]{}/%".contains(&byte) {
                    self.back();
                    break;
                }
                word.push(byte);
            }
            String::from_utf8(word).unwrap()
        };
        let word = match first {
            b'/' => return Some(Object::Name(word(None))),
            b'(' => return Some(self.text()),
            b'{' => {
                let mut objects = Vec::new();
                while let Some(object) = self.scan(Some("}")) {
                    objects.push(object);
                }
                return Some(Object::Procedure(Rc::new(objects)));
            }
            b'[' | b']' | b'}' => char::from(first).to_string(),
            b'<' | b'>' => {
                assert_eq!(self.next(), Some(first), "a text in digits");
                String::from_utf8(vec![first; 2]).unwrap()
            }
            _ => word(Some(first)),
        };
        if closing == Some(&word) {
            return None;
        }
        Some(word.parse().map_or(Object::Word(word), Object::Number))
    }

    fn text(&self) -> Object {
        let (mut text, mut open) = (Vec::new(), 1);
        loop {
            let byte = self.next().expect("a text without an end");
            assert_ne!(byte, b'\\', "a sign that is written in another way");
            open += i32::from(byte == b'(') - i32::from(byte == b')');
            if open == 0 {
                return Object::Text(Rc::new(RefCell::new(text)));
            }
            text.push(byte);
        }
    }

    /// The next byte of a file.
    fn read(&self, file: &Filter) -> Option<u8> {
        match file {
            Filter::Document => self.next(),
            Filter::Letters { from, ready, ended } => {
                if ready.borrow().is_empty() && !ended.get() {
                    let (mut letters, mut count) = ([84u64; 5], 0);
                    while count < 5 {
                        match self.read(from).expect("letters without an end") {
                            b' ' | b'\n' | b'\r' | b'\t' => {}
                            b'z' if count == 0 => {
                                (letters, count) = ([0; 5], 5);
                            }
                            b'~' => {
                                assert_eq!(self.read(from), Some(b'>'));
                                ended.set(true);
                                break;
                            }
                            letter => {
                                assert!((b'!'..=b'u').contains(&letter), "the letter {letter}");
                                letters[count] = u64::from(letter - b'!');
                                count += 1;
                            }
                        }
                    }
                    assert_ne!(count, 1, "a letter alone");
                    if count > 0 {
                        // What is missing counts as the highest letter.
                        let number = u32::try_from(letters.iter().fold(0, |number, letter| number * 85 + letter)).unwrap();
                        ready.borrow_mut().extend(number.to_be_bytes()[..count - 1].iter().rev());
                    }
                }
                ready.borrow_mut().pop()
            }
            Filter::Runs { from, ready, ended } => {
                if ready.borrow().is_empty() && !ended.get() {
                    let count = usize::from(self.read(from).expect("runs without an end"));
                    let byte = || self.read(from).expect("runs without an end");
                    match count {
                        0..128 => {
                            let mut bytes: Vec<u8> = (0..=count).map(|_| byte()).collect();
                            bytes.reverse();
                            *ready.borrow_mut() = bytes;
                        }
                        128 => ended.set(true),
                        _ => *ready.borrow_mut() = vec![byte(); 257 - count],
                    }
                }
                ready.borrow_mut().pop()
            }
        }
    }

    // --- Carrying it out ---

    fn pop(&mut self) -> Object {
        self.stack.pop().expect("nothing on the stack")
    }

    fn number(&mut self) -> f64 {
        match self.pop() {
            Object::Number(number) => number,
            other => panic!("{other:?} is no number"),
        }
    }

    fn name(&mut self) -> String {
        match self.pop() {
            Object::Name(name) => name,
            other => panic!("{other:?} is no name"),
        }
    }

    fn file(&mut self) -> Rc<Filter> {
        match self.pop() {
            Object::File(file) => file,
            other => panic!("{other:?} is no file"),
        }
    }

    fn string(&mut self) -> Rc<RefCell<Vec<u8>>> {
        match self.pop() {
            Object::Text(text) => text,
            other => panic!("{other:?} is no text"),
        }
    }

    fn truth(&mut self) -> bool {
        match self.pop() {
            Object::Truth(truth) => truth,
            other => panic!("{other:?} is neither true nor false"),
        }
    }

    /// Takes everything that was put on the stack since the mark, and the mark.
    fn since_the_mark(&mut self) -> Vec<Object> {
        let mark = self.stack.iter().rposition(|object| matches!(object, Object::Mark)).expect("no mark");
        let objects = self.stack.split_off(mark + 1);
        self.stack.pop();
        objects
    }

    /// Carries out an object. A procedure is only put on the stack where it is written,
    /// and carried out where somebody asks for it by name.
    fn run(&mut self, object: &Object, by_name: bool) {
        match object {
            Object::Word(word) => match self.names.get(word).cloned() {
                Some(known) => self.run(&known, true),
                None => self.operator(word),
            },
            Object::Procedure(objects) if by_name => objects.clone().iter().for_each(|object| self.run(object, false)),
            other => self.stack.push(other.clone()),
        }
    }

    fn two(&mut self, work: impl FnOnce(f64, f64) -> f64) {
        let (second, first) = (self.number(), self.number());
        self.stack.push(Object::Number(work(first, second)));
    }

    fn operator(&mut self, word: &str) {
        match word {
            "true" | "false" => self.stack.push(Object::Truth(word == "true")),
            "mark" | "[" | "<<" => self.stack.push(Object::Mark),
            "]" => {
                let objects = self.since_the_mark();
                self.stack.push(Object::Array(Rc::new(objects)));
            }
            ">>" => {
                let objects = self.since_the_mark();
                let (pairs, rest) = objects.as_chunks::<2>();
                assert!(rest.is_empty(), "half an entry");
                let pair = |[name, value]: &[Object; 2]| match name {
                    Object::Name(name) => (name.clone(), value.clone()),
                    other => panic!("{other:?} is no name"),
                };
                self.stack.push(Object::Dictionary(Rc::new(pairs.iter().map(pair).collect())));
            }
            "cleartomark" => {
                self.since_the_mark();
            }
            "def" => {
                let value = self.pop();
                let name = self.name();
                self.names.insert(name, value);
            }
            "bind" => {}
            "pop" => {
                self.pop();
            }
            "dup" => self.stack.push(self.stack.last().expect("nothing on the stack").clone()),
            "exch" => {
                let (second, first) = (self.pop(), self.pop());
                self.stack.extend([second, first]);
            }
            "add" => self.two(|a, b| a + b),
            "sub" => self.two(|a, b| a - b),
            "mul" => self.two(|a, b| a * b),
            "div" => self.two(|a, b| a / b),
            "neg" => {
                let number = self.number();
                self.stack.push(Object::Number(-number));
            }
            "eq" | "gt" => {
                let (second, first) = (self.number(), self.number());
                self.stack.push(Object::Truth(if word == "eq" { first == second } else { first > second }));
            }
            "ifelse" => {
                let (no, yes) = (self.pop(), self.pop());
                let chosen = if self.truth() { yes } else { no };
                self.run(&chosen, true);
            }
            "stopped" => {
                let work = self.pop();
                self.run(&work, true);
                self.stack.push(Object::Truth(false));
            }
            "string" => {
                let length = self.number() as usize;
                self.stack.push(Object::Text(Rc::new(RefCell::new(vec![0; length]))));
            }
            "currentfile" => self.stack.push(Object::File(Rc::new(Filter::Document))),
            "readline" => {
                let text = self.string();
                let file = self.file();
                let line: Vec<u8> = std::iter::from_fn(|| self.read(&file)).take_while(|&byte| byte != b'\n').collect();
                assert!(line.len() <= text.borrow().len(), "a line without an end");
                self.stack.extend([Object::Text(Rc::new(RefCell::new(line))), Object::Truth(true)]);
            }
            "readhexstring" => {
                let text = self.string();
                let file = self.file();
                let mut digits = std::iter::from_fn(|| self.read(&file)).filter_map(|byte| char::from(byte).to_digit(16));
                for byte in text.borrow_mut().iter_mut() {
                    *byte = (digits.next().unwrap() * 16 + digits.next().unwrap()) as u8;
                }
                self.stack.extend([Object::Text(text), Object::Truth(true)]);
            }
            "token" => {
                let text = self.string().borrow().clone();
                let text = String::from_utf8(text).unwrap();
                let (first, rest) = text.trim_start().split_once(' ').unwrap_or((text.trim(), ""));
                let rest = Object::Text(Rc::new(RefCell::new(rest.into())));
                self.stack.extend([rest, Object::Number(first.parse().unwrap()), Object::Truth(true)]);
            }
            "filter" => {
                let name = self.name();
                let (from, ready, ended) = (self.file(), RefCell::default(), Cell::default());
                self.stack.push(Object::File(Rc::new(match &name[..] {
                    "ASCII85Decode" => Filter::Letters { from, ready, ended },
                    "RunLengthDecode" => Filter::Runs { from, ready, ended },
                    other => panic!("{other}"),
                })));
            }
            "flushfile" => {
                let file = self.file();
                while self.read(&file).is_some() {}
            }
            "setpagedevice" => {
                assert!(self.sheet.pictures.is_empty(), "the page would be lost");
                let Object::Dictionary(asked) = self.pop() else { panic!("no dictionary") };
                for (name, value) in asked.iter() {
                    match (&name[..], value) {
                        ("PageSize", Object::Array(size)) => {
                            let &[Object::Number(width), Object::Number(height)] = &size[..] else { panic!("{size:?}") };
                            self.sheet.size = (width, height);
                        }
                        ("Duplex", Object::Truth(both)) => self.sheet.both_sides = *both,
                        ("Tumble", Object::Truth(false)) => {}
                        other => panic!("{other:?}"),
                    }
                }
            }
            "save" | "gsave" => {
                self.kept.push(self.graphics.clone());
                if word == "save" {
                    self.stack.push(Object::Mark);
                }
            }
            "restore" | "grestore" => {
                self.graphics = self.kept.pop().expect("nothing was saved");
                if word == "restore" {
                    assert!(matches!(self.pop(), Object::Mark));
                }
            }
            "translate" | "scale" => {
                let (y, x) = (self.number(), self.number());
                let step = if word == "scale" { [x, 0.0, 0.0, y, 0.0, 0.0] } else { [1.0, 0.0, 0.0, 1.0, x, y] };
                self.graphics.matrix = times(step, self.graphics.matrix);
            }
            "setcolorspace" => {
                self.graphics.space = match self.pop() {
                    Object::Name(name) if name == "DeviceGray" => Space::Grey,
                    Object::Name(name) if name == "DeviceRGB" => Space::Rgb,
                    Object::Array(space) => {
                        let [Object::Name(kind), Object::Name(_), Object::Number(_), Object::Text(table)] = &space[..] else {
                            panic!("{space:?}")
                        };
                        assert_eq!(kind, "Indexed");
                        Space::Table(Rc::new(table.borrow().clone()))
                    }
                    other => panic!("{other:?}"),
                };
            }
            "image" => self.image(),
            "showpage" => {
                let next = Sheet { size: self.sheet.size, both_sides: self.sheet.both_sides, pictures: Vec::new() };
                self.sheets.push(std::mem::replace(&mut self.sheet, next));
            }
            other => panic!("the operator {other}"),
        }
    }

    fn image(&mut self) {
        let Object::Dictionary(about) = self.pop() else { panic!("no dictionary") };
        let number = |name: &str| match about[name] {
            Object::Number(number) => number,
            ref other => panic!("{other:?}"),
        };
        let numbers = |name: &str| match &about[name] {
            Object::Array(array) => array.iter().map(|object| if let Object::Number(number) = object { *number } else { panic!() }).collect(),
            other => panic!("{other:?}"),
        };
        let (width, height) = (number("Width") as usize, number("Height") as usize);
        assert_eq!((number("ImageType"), number("BitsPerComponent")), (1.0, 8.0));
        let decode: Vec<f64> = numbers("Decode");
        let matrix: Matrix = Vec::try_into(numbers("ImageMatrix")).unwrap();
        let Object::File(from) = &about["DataSource"] else { panic!("no file") };
        let bytes = |count: usize| (0..count).map(|_| self.read(from).expect("a picture ends too early")).collect::<Vec<u8>>();
        let dots = match &self.graphics.space {
            Space::Grey => {
                assert_eq!(decode, [0.0, 1.0]);
                bytes(width * height)
            }
            Space::Rgb => {
                assert_eq!(decode, [0.0, 1.0, 0.0, 1.0, 0.0, 1.0]);
                bytes(3 * width * height)
            }
            Space::Table(table) => {
                assert_eq!(decode, [0.0, 255.0]);
                bytes(width * height).iter().flat_map(|&dot| &table[3 * usize::from(dot)..][..3]).copied().collect()
            }
        };
        assert!(!self.reads_on || self.read(from).is_none(), "a picture has more dots than it says");
        // From the dots of the picture to the steps of the user, and to points.
        let whole = times(inverse(matrix), self.graphics.matrix);
        assert!(whole[1] == 0.0 && whole[2] == 0.0, "a picture that lies askew");
        let ((left, top), (right, bottom)) = (apply(whole, 0.0, 0.0), apply(whole, width as f64, height as f64));
        self.sheet.pictures.push(Picture { place: [left, top, right, bottom], width, height, dots });
    }
}
