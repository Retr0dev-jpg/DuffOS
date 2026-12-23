//! The bytes a table consists of: names, constants, lengths, and the list of
//! everything that can be done, with what each takes.
//!
//! Nothing here runs anything. What is read is checked: past the end of the
//! table, or of the part that is being read, there is only an error.

use alloc::vec::Vec;

use crate::error::Why;
use crate::name::{Path, Seg, Start};
use crate::value::little_endian;

/// Every table begins with a header of this length, which whoever loads one
/// takes off. Places in a table are shown with it, as in a dump.
pub(crate) const HEADER: u32 = 36;

/// Reads a table from one place on.
pub(crate) struct Reader<'a> {
    bytes: &'a [u8],
    pub at: u32,
}

impl<'a> Reader<'a> {
    /// Reads what lies between two places. What is not there of it counts as
    /// the end.
    pub fn new(table: &'a [u8], at: u32, end: u32) -> Reader<'a> {
        Reader { bytes: table.get(..end as usize).unwrap_or(table), at }
    }

    pub fn end(&self) -> u32 {
        self.bytes.len() as u32
    }

    /// The next byte, which stays where it is.
    pub fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at as usize).copied()
    }

    pub fn take(&mut self, count: u32) -> Result<&'a [u8], Why> {
        let end = self.at.checked_add(count).ok_or(Why::CutOff)?;
        let bytes = self.bytes.get(self.at as usize..end as usize).ok_or(Why::CutOff)?;
        self.at = end;
        Ok(bytes)
    }

    pub fn byte(&mut self) -> Result<u8, Why> {
        Ok(self.take(1)?[0])
    }

    /// A number of so many bytes, eight at most.
    pub fn number(&mut self, bytes: u32) -> Result<u64, Why> {
        Ok(little_endian(self.take(bytes)?))
    }

    /// The characters of a text, up to the 0 at its end.
    pub fn text(&mut self) -> Result<&'a [u8], Why> {
        let rest = self.bytes.get(self.at as usize..).ok_or(Why::CutOff)?;
        let length = rest.iter().position(|&byte| byte == 0).ok_or(Why::CutOff)?;
        let text = self.take(length as u32)?;
        self.at += 1;
        Ok(text)
    }

    /// The code of what comes next; the longer ones begin with 0x5b.
    pub fn opcode(&mut self) -> Result<u16, Why> {
        match self.byte()? {
            0x5b => Ok(0x5b00 | u16::from(self.byte()?)),
            code => Ok(u16::from(code)),
        }
    }

    /// A length of one to four bytes; the first says how many follow.
    pub fn length(&mut self) -> Result<u32, Why> {
        let first = u32::from(self.byte()?);
        let more = first >> 6;
        let mut length = first & if more == 0 { 0x3f } else { 0xf };
        for place in 0..more {
            length |= u32::from(self.byte()?) << (4 + 8 * place);
        }
        Ok(length)
    }

    /// Reads how long a part is, and gives the place where it ends. The length
    /// counts from its own first byte. The end can lie behind the end of what
    /// is being read; what to do about that is for the caller to say.
    pub fn part(&mut self) -> Result<u32, Why> {
        let from = self.at;
        let length = self.length()?;
        let end = from.checked_add(length).ok_or(Why::BadLength)?;
        if end < self.at { Err(Why::BadLength) } else { Ok(end) }
    }

    /// Reads a name. The second value says whether something in it was no
    /// letter and had to be replaced.
    pub fn name(&mut self) -> Result<(Path, bool), Why> {
        let start = match self.peek() {
            Some(b'\\') => {
                self.at += 1;
                Start::Root
            }
            Some(b'^') => {
                let from = self.at;
                while self.peek() == Some(b'^') {
                    self.at += 1;
                }
                Start::Up(self.at - from)
            }
            _ => Start::Here,
        };
        let count = match self.peek().ok_or(Why::CutOff)? {
            0 => {
                self.at += 1;
                0
            }
            0x2e => {
                self.at += 1;
                2
            }
            0x2f => {
                self.at += 1;
                u32::from(self.byte()?)
            }
            _ => 1,
        };
        let letters = self.take(4 * count)?;
        let mut repaired = false;
        let segs: Vec<Seg> = letters
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&four| {
                let (seg, bad) = Seg::from_table(four);
                repaired |= bad;
                seg
            })
            .collect();
        Ok((Path { start, segs }, repaired))
    }
}

/// Whether a name begins with this byte.
pub(crate) fn begins_name(byte: u8) -> bool {
    matches!(byte, b'A'..=b'Z' | b'_' | b'\\' | b'^' | 0x2e | 0x2f)
}

/// What an operation takes, one after the other, as it stands in the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Take {
    /// Anything that has a value.
    Term,
    /// A thing itself and not its value: a name, a local, a reference.
    Thing,
    /// The same, or a 0 for "nowhere": where a result goes.
    Target,
    /// A name, which need not be there yet.
    Name,
    Byte,
    Word,
    DWord,
    /// How long the whole part is.
    Part,
    /// A value that is worked out later: it is only passed over.
    Later,
}

/// Something that can be done.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Op {
    pub code: u16,
    /// As the specification calls it.
    pub name: &'static str,
    pub takes: &'static [Take],
    /// Whether it has a value itself. If not, it stands alone.
    pub has_value: bool,
}

macro_rules! operations {
    ($($constant:ident $code:literal $name:literal [$($take:ident)*] $value:ident;)*) => {
        /// The codes by name.
        pub(crate) mod op {
            $(pub const $constant: u16 = $code;)*
        }
        /// Everything that can be done, in the order of the codes.
        static OPS: &[Op] = &[
            $(Op { code: $code, name: $name, takes: &[$(Take::$take),*], has_value: operations!($value) },)*
        ];
    };
    (value) => { true };
    (alone) => { false };
}

operations! {
    ALIAS 0x06 "Alias" [Name Name] alone;
    NAME 0x08 "Name" [Name Term] alone;
    SCOPE 0x10 "Scope" [Part Name] alone;
    BUFFER 0x11 "Buffer" [Part Term] value;
    PACKAGE 0x12 "Package" [Part Byte] value;
    VAR_PACKAGE 0x13 "Package" [Part Term] value;
    METHOD 0x14 "Method" [Part Name Byte] alone;
    EXTERNAL 0x15 "External" [Name Byte Byte] alone;
    STORE 0x70 "Store" [Term Thing] value;
    REF_OF 0x71 "RefOf" [Thing] value;
    ADD 0x72 "Add" [Term Term Target] value;
    CONCATENATE 0x73 "Concatenate" [Term Term Target] value;
    SUBTRACT 0x74 "Subtract" [Term Term Target] value;
    INCREMENT 0x75 "Increment" [Thing] value;
    DECREMENT 0x76 "Decrement" [Thing] value;
    MULTIPLY 0x77 "Multiply" [Term Term Target] value;
    DIVIDE 0x78 "Divide" [Term Term Target Target] value;
    SHIFT_LEFT 0x79 "ShiftLeft" [Term Term Target] value;
    SHIFT_RIGHT 0x7a "ShiftRight" [Term Term Target] value;
    AND 0x7b "And" [Term Term Target] value;
    NAND 0x7c "NAnd" [Term Term Target] value;
    OR 0x7d "Or" [Term Term Target] value;
    NOR 0x7e "NOr" [Term Term Target] value;
    XOR 0x7f "XOr" [Term Term Target] value;
    NOT 0x80 "Not" [Term Target] value;
    FIND_SET_LEFT_BIT 0x81 "FindSetLeftBit" [Term Target] value;
    FIND_SET_RIGHT_BIT 0x82 "FindSetRightBit" [Term Target] value;
    DEREF_OF 0x83 "DerefOf" [Term] value;
    CONCATENATE_RESOURCES 0x84 "ConcatenateResTemplate" [Term Term Target] value;
    MOD 0x85 "Mod" [Term Term Target] value;
    NOTIFY 0x86 "Notify" [Thing Term] alone;
    SIZE_OF 0x87 "SizeOf" [Thing] value;
    INDEX 0x88 "Index" [Term Term Target] value;
    MATCH 0x89 "Match" [Term Byte Term Byte Term Term] value;
    CREATE_DWORD_FIELD 0x8a "CreateDWordField" [Term Term Name] alone;
    CREATE_WORD_FIELD 0x8b "CreateWordField" [Term Term Name] alone;
    CREATE_BYTE_FIELD 0x8c "CreateByteField" [Term Term Name] alone;
    CREATE_BIT_FIELD 0x8d "CreateBitField" [Term Term Name] alone;
    OBJECT_TYPE 0x8e "ObjectType" [Thing] value;
    CREATE_QWORD_FIELD 0x8f "CreateQWordField" [Term Term Name] alone;
    LAND 0x90 "LAnd" [Term Term] value;
    LOR 0x91 "LOr" [Term Term] value;
    LNOT 0x92 "LNot" [Term] value;
    LEQUAL 0x93 "LEqual" [Term Term] value;
    LGREATER 0x94 "LGreater" [Term Term] value;
    LLESS 0x95 "LLess" [Term Term] value;
    TO_BUFFER 0x96 "ToBuffer" [Term Target] value;
    TO_DECIMAL_STRING 0x97 "ToDecimalString" [Term Target] value;
    TO_HEX_STRING 0x98 "ToHexString" [Term Target] value;
    TO_INTEGER 0x99 "ToInteger" [Term Target] value;
    TO_STRING 0x9c "ToString" [Term Term Target] value;
    COPY_OBJECT 0x9d "CopyObject" [Term Thing] value;
    MID 0x9e "Mid" [Term Term Term Target] value;
    CONTINUE 0x9f "Continue" [] alone;
    IF 0xa0 "If" [Part Term] alone;
    ELSE 0xa1 "Else" [Part] alone;
    WHILE 0xa2 "While" [Part Term] alone;
    NOOP 0xa3 "Noop" [] alone;
    RETURN 0xa4 "Return" [Term] alone;
    BREAK 0xa5 "Break" [] alone;
    BREAK_POINT 0xcc "BreakPoint" [] alone;
    MUTEX 0x5b01 "Mutex" [Name Byte] alone;
    EVENT 0x5b02 "Event" [Name] alone;
    COND_REF_OF 0x5b12 "CondRefOf" [Thing Target] value;
    CREATE_FIELD 0x5b13 "CreateField" [Term Term Term Name] alone;
    LOAD_TABLE 0x5b1f "LoadTable" [Term Term Term Term Term Term] value;
    LOAD 0x5b20 "Load" [Thing Target] value;
    STALL 0x5b21 "Stall" [Term] alone;
    SLEEP 0x5b22 "Sleep" [Term] alone;
    ACQUIRE 0x5b23 "Acquire" [Thing Word] value;
    SIGNAL 0x5b24 "Signal" [Thing] alone;
    WAIT 0x5b25 "Wait" [Thing Term] value;
    RESET 0x5b26 "Reset" [Thing] alone;
    RELEASE 0x5b27 "Release" [Thing] alone;
    FROM_BCD 0x5b28 "FromBCD" [Term Target] value;
    TO_BCD 0x5b29 "ToBCD" [Term Target] value;
    UNLOAD 0x5b2a "Unload" [Thing] alone;
    REVISION 0x5b30 "Revision" [] value;
    FATAL 0x5b32 "Fatal" [Byte DWord Term] alone;
    TIMER 0x5b33 "Timer" [] value;
    REGION 0x5b80 "OperationRegion" [Name Byte Later Later] alone;
    FIELD 0x5b81 "Field" [Part Name Byte] alone;
    DEVICE 0x5b82 "Device" [Part Name] alone;
    PROCESSOR 0x5b83 "Processor" [Part Name Byte DWord Byte] alone;
    POWER_RESOURCE 0x5b84 "PowerResource" [Part Name Byte Word] alone;
    THERMAL_ZONE 0x5b85 "ThermalZone" [Part Name] alone;
    INDEX_FIELD 0x5b86 "IndexField" [Part Name Name Byte] alone;
    BANK_FIELD 0x5b87 "BankField" [Part Name Name Term Byte] alone;
    DATA_REGION 0x5b88 "DataTableRegion" [Name Later Later Later] alone;
}

/// The log as a place results go to. It is the only operation of two bytes
/// that stands for a thing.
pub(crate) const DEBUG: u16 = 0x5b31;

/// What a code stands for.
pub(crate) fn operation(code: u16) -> Option<&'static Op> {
    OPS.binary_search_by_key(&code, |op| op.code).ok().map(|at| &OPS[at])
}

/// A constant, a local or an argument: what has no parts of its own.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Simple<'a> {
    Integer(u64),
    /// All bits set, however many a number has.
    Ones,
    Text(&'a [u8]),
    /// 0-7 for a local, 8-14 for an argument.
    Slot(u8),
}

/// Reads something simple, if it is that. The reader does not move if not.
pub(crate) fn simple<'a>(reader: &mut Reader<'a>) -> Result<Option<Simple<'a>>, Why> {
    let first = reader.peek().ok_or(Why::CutOff)?;
    let number = match first {
        0x00 | 0x01 => 0,
        0x0a => 1,
        0x0b => 2,
        0x0c => 4,
        0x0e => 8,
        0x0d | 0x60..=0x6e | 0xff => 0,
        _ => return Ok(None),
    };
    reader.at += 1;
    Ok(Some(match first {
        0x00 | 0x01 => Simple::Integer(u64::from(first)),
        0xff => Simple::Ones,
        0x0d => Simple::Text(reader.text()?),
        0x60..=0x6e => Simple::Slot(first - 0x60),
        _ => Simple::Integer(reader.number(number)?),
    }))
}

/// Finds the end of something without running it. `arguments` says how many a
/// method of this name takes, 0 for everything that is no method. Nothing if
/// there is no end, or if there is more than `depth` inside of each other.
pub(crate) fn skip(table: &[u8], from: u32, end: u32, depth: usize, arguments: impl Fn(&Path) -> u8) -> Option<u32> {
    let mut reader = Reader::new(table, from, end);
    // What is still to be passed over, the next at the end.
    let mut left: Vec<&'static [Take]> = Vec::new();
    left.push(&[Take::Term]);
    while let Some(takes) = left.pop() {
        let Some((take, rest)) = takes.split_first() else { continue };
        if !rest.is_empty() {
            left.push(rest);
        }
        if left.len() > depth {
            return None;
        }
        match take {
            Take::Byte => drop(reader.take(1).ok()?),
            Take::Word => drop(reader.take(2).ok()?),
            Take::DWord => drop(reader.take(4).ok()?),
            Take::Name => drop(reader.name().ok()?),
            // The rest of the operation lies in the part.
            Take::Part => {
                reader.at = reader.part().ok()?.min(reader.end());
                if !rest.is_empty() {
                    left.pop();
                }
            }
            Take::Thing | Take::Target if reader.peek()? == 0 => reader.at += 1,
            Take::Thing | Take::Target if begins_name(reader.peek()?) => drop(reader.name().ok()?),
            Take::Term | Take::Later | Take::Thing | Take::Target => {
                if begins_name(reader.peek()?) {
                    let (path, _) = reader.name().ok()?;
                    const TERMS: &[Take] = &[Take::Term; 7];
                    left.push(&TERMS[..usize::from(arguments(&path)).min(7)]);
                } else if simple(&mut reader).ok()?.is_none() {
                    match reader.opcode().ok()? {
                        DEBUG => {}
                        // What nobody knows is passed over here too, and what
                        // stands behind it is taken instead.
                        code => left.push(operation(code).map_or(&[Take::Term], |op| op.takes)),
                    }
                }
            }
        }
    }
    Some(reader.at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;
    use alloc::vec;

    fn whole(bytes: &[u8]) -> Reader<'_> {
        Reader::new(bytes, 0, bytes.len() as u32)
    }

    #[test]
    fn the_list_is_in_order_so_that_it_can_be_searched() {
        assert!(OPS.windows(2).all(|two| two[0].code < two[1].code));
        assert_eq!(operation(op::ADD).unwrap().name, "Add");
        assert_eq!(operation(0x02), None);
        assert_eq!(operation(DEBUG), None);
        // What takes a part takes it first: whoever passes over one relies on it.
        for op in OPS {
            assert!(op.takes.iter().skip(1).all(|&take| take != Take::Part), "{}", op.name);
        }
    }

    #[test]
    fn the_length_of_a_part_has_up_to_four_bytes() {
        for (bytes, end) in [(vec![0x05], 5), (vec![0x3f], 63), (vec![0x40, 0x10], 0x100), (vec![0x4f, 0xff], 0xfff), (vec![0x81, 0x34, 0x12], 0x1_2341), (vec![0xcf, 0xff, 0xff, 0xff], 0xfff_ffff)] {
            assert_eq!(whole(&bytes).part(), Ok(end));
        }
        assert_eq!(whole(&[0x00]).part(), Err(Why::BadLength));
        assert_eq!(whole(&[0x41, 0x00]).part(), Err(Why::BadLength));
        assert_eq!(whole(&[0xc1, 0x00]).part(), Err(Why::CutOff));
    }

    #[test]
    fn names_have_a_beginning_and_a_number_of_parts() {
        let cases: [(&[u8], &str); 7] = [
            (b"_STA", "_STA"),
            (b"\\\0", "\\"),
            (b"^^FOO_", "^^FOO"),
            (b"\\\x2e_SB_PCI0", "\\_SB.PCI0"),
            (b"\x2f\x03AAAABBBBCCCC", "AAAA.BBBB.CCCC"),
            (b"^\0", "^"),
            (b"\0", ""),
        ];
        for (bytes, text) in cases {
            let mut reader = whole(bytes);
            assert_eq!(reader.name().unwrap().0.to_string(), text);
            assert_eq!(reader.peek(), None);
        }
        assert_eq!(whole(b"_ST").name(), Err(Why::CutOff));
        assert_eq!(whole(b"\\").name(), Err(Why::CutOff));
        assert_eq!(whole(b"\x2f\x02AAAA").name(), Err(Why::CutOff));
        assert!(whole(b"\x2eAAAAbbbb").name().unwrap().1);
    }

    #[test]
    fn simple_things_are_read_whole_or_not_at_all() {
        let cases: [(&[u8], Simple<'_>); 9] = [
            (&[0x00], Simple::Integer(0)),
            (&[0x01], Simple::Integer(1)),
            (&[0xff], Simple::Ones),
            (&[0x0a, 0x12], Simple::Integer(0x12)),
            (&[0x0b, 0x12, 0x34], Simple::Integer(0x3412)),
            (&[0x0c, 1, 2, 3, 4], Simple::Integer(0x0403_0201)),
            (&[0x0e, 1, 2, 3, 4, 5, 6, 7, 8], Simple::Integer(0x0807_0605_0403_0201)),
            (b"\x0dabc\0", Simple::Text(b"abc")),
            (&[0x6e], Simple::Slot(14)),
        ];
        for (bytes, expected) in cases {
            let mut reader = whole(bytes);
            assert_eq!(simple(&mut reader), Ok(Some(expected)));
            assert_eq!(reader.peek(), None);
        }
        assert_eq!(simple(&mut whole(b"\x0dabc")), Err(Why::CutOff));
        assert_eq!(simple(&mut whole(&[0x0c, 1, 2])), Err(Why::CutOff));
        assert_eq!(simple(&mut whole(&[0x70])), Ok(None));
    }

    #[test]
    fn something_can_be_passed_over_without_running_it() {
        let arguments = |path: &Path| if path.to_string() == "FOO" { 2 } else { 0 };
        let end = |bytes: &[u8]| skip(bytes, 0, bytes.len() as u32, 20, arguments);
        // Store (FOO (Add (1, 2), BAR), Local0), and a byte behind it.
        assert_eq!(end(b"\x70FOO_\x72\x01\x0a\x02\x00BAR_\x60\xa3"), Some(15));
        // If (One) { something }
        assert_eq!(end(&[0xa0, 0x04, 0x01, 0xfd, 0xfd, 0xa3]), Some(5));
        // Match has bytes between its terms, and Index can be a target.
        assert_eq!(end(b"\x89BAR_\x01\x0a\x05\x00\x00\x00\xa3"), Some(11));
        assert_eq!(end(b"\x70\x01\x88BAR_\x01\x00\xa3"), Some(9));
        assert_eq!(end(b"\x70\x01\x5b\x31"), Some(4));
        assert_eq!(end(&[0x70, 0x01]), None);
        // A byte that nobody knows is no value: the next thing is.
        assert_eq!(end(&[0x70, 0x02, 0x01, 0x60, 0xa3]), Some(4));
        assert_eq!(end(&[0x03]), None);
        assert_eq!(end(&[0x92; 21]), None);
    }
}
