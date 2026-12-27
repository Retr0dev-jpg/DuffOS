//! The report descriptor: a small program that says which fields there are in
//! the reports of a device.
//!
//! It consists of items. A *global* item sets something that holds until it is
//! set again, such as the size of a number. A *local* one says something about
//! the next field only, such as what its controls are. A *main* item takes what
//! was said and makes a field from it, or begins or ends a group of fields, a
//! collection.

use core::fmt;

use alloc::vec;
use alloc::vec::Vec;

use crate::place::{MAX_NUMBER_BITS, Place, cut, number};
use crate::usage::{Usage, Usages};

/// The longest descriptor that is read. Those of keyboards and mice have less
/// than two hundred bytes, those of touch screens about a thousand.
pub const MAX_BYTES: usize = 8192;
/// The most fields a device can have.
pub const MAX_FIELDS: usize = 512;
/// How deep collections can be in each other, and how often the global items
/// can be put away.
pub const MAX_DEPTH: usize = 32;
/// The longest report that is read, with its number. Some devices have a longer one that
/// only their maker reads: that one is left out, and the others are read.
pub const MAX_REPORT_BYTES: usize = 1024;
const MAX_REPORT_BITS: u32 = MAX_REPORT_BYTES as u32 * 8;

/// The first byte of an item, without the length of its data in the lowest two
/// bits.
mod item {
    pub const INPUT: u8 = 0x80;
    pub const OUTPUT: u8 = 0x90;
    pub const COLLECTION: u8 = 0xA0;
    pub const FEATURE: u8 = 0xB0;
    pub const END_COLLECTION: u8 = 0xC0;

    pub const USAGE_PAGE: u8 = 0x04;
    pub const LOGICAL_MINIMUM: u8 = 0x14;
    pub const LOGICAL_MAXIMUM: u8 = 0x24;
    pub const PHYSICAL_MINIMUM: u8 = 0x34;
    pub const PHYSICAL_MAXIMUM: u8 = 0x44;
    pub const UNIT_EXPONENT: u8 = 0x54;
    pub const UNIT: u8 = 0x64;
    pub const REPORT_SIZE: u8 = 0x74;
    pub const REPORT_NUMBER: u8 = 0x84;
    pub const REPORT_COUNT: u8 = 0x94;
    pub const PUSH: u8 = 0xA4;
    pub const POP: u8 = 0xB4;

    pub const USAGE: u8 = 0x08;
    pub const USAGE_MINIMUM: u8 = 0x18;
    pub const USAGE_MAXIMUM: u8 = 0x28;
    pub const DELIMITER: u8 = 0xA8;

    /// The bits that say whether an item is a main, a global or a local one.
    pub const TYPE: u8 = 0x0C;
    pub const MAIN: u8 = 0x00;
    /// An item whose length and meaning stand in the bytes behind it. None was
    /// ever given a meaning.
    pub const LONG: u8 = 0xFE;
}

/// What is wrong with a descriptor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    TooLong,
    /// An item says that it has more bytes than there are.
    CutOff,
    /// A report was given the number zero, or one that does not fit in a byte.
    ReportNumber,
    /// The highest value of a field is below the lowest.
    Range,
    CollectionWithoutEnd,
    EndWithoutCollection,
    TooDeep,
    PushedTooOften,
    PopWithoutPush,
    TooManyFields,
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => write!(f, "longer than {MAX_BYTES} bytes"),
            Self::CutOff => write!(f, "it ends in the middle of an item"),
            Self::ReportNumber => write!(f, "a report has a number that cannot be"),
            Self::Range => write!(f, "the values of a field end before they begin"),
            Self::CollectionWithoutEnd => write!(f, "collection without an end"),
            Self::EndWithoutCollection => write!(f, "end without a collection"),
            Self::TooDeep => write!(f, "more than {MAX_DEPTH} collections in each other"),
            Self::PushedTooOften => write!(f, "settings put away more than {MAX_DEPTH} times"),
            Self::PopWithoutPush => write!(f, "settings taken back that were not put away"),
            Self::TooManyFields => write!(f, "more than {MAX_FIELDS} fields"),
        }
    }
}

/// Why a descriptor cannot be used, written as "byte 34: collection without an
/// end".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DescriptorError {
    /// Where the item begins at which it was noticed, or the collection that has
    /// no end.
    pub at: usize,
    pub fault: Fault,
}

impl fmt::Display for DescriptorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "byte {}: {}", self.at, self.fault)
    }
}

impl core::error::Error for DescriptorError {}

/// Which way a report goes, and when.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    /// From the device, whenever something has changed.
    Input,
    /// To the device, such as the lights of a keyboard.
    Output,
    /// Either way, when the system asks for it: how the device is set up.
    Feature,
}

/// What is said about a field besides its values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Flags(u32);

impl Flags {
    /// It never changes; mostly bits that fill up a byte.
    pub const fn is_constant(self) -> bool {
        self.0 & 1 << 0 != 0
    }

    /// Every control has its own number in the report. If not, the field is an
    /// array: each number says which of the controls is on, and there are only
    /// as many numbers as controls can be on at the same time.
    pub const fn is_variable(self) -> bool {
        self.0 & 1 << 1 != 0
    }

    /// The number is what was added since the last report.
    pub const fn is_relative(self) -> bool {
        self.0 & 1 << 2 != 0
    }

    /// A number outside of the range says that there is no value.
    pub const fn has_null(self) -> bool {
        self.0 & 1 << 6 != 0
    }
}

/// What the physical values of a field are measured in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Unit {
    /// Four bits for the system of units, and four for each quantity in it: to
    /// which power it is taken.
    pub code: u32,
    /// The power of ten by which the values are to be multiplied.
    pub exponent: i8,
}

impl Unit {
    /// Lengths, once in the first and once in the third system.
    const CENTIMETRE: u32 = 0x11;
    const INCH: u32 = 0x13;

    /// `extent` of this unit in hundredths of a millimetre, or `None` if the
    /// unit is no length or the result is none a device can have.
    fn hundredths(self, extent: i64) -> Option<u32> {
        let one = match self.code {
            Self::CENTIMETRE => 1000,
            Self::INCH => 2540,
            _ => return None,
        };
        let power = 10i64.checked_pow(self.exponent.unsigned_abs().into())?;
        let length = extent.checked_mul(one)?;
        let length = if self.exponent < 0 {
            length.checked_add(power / 2)? / power
        } else {
            length.checked_mul(power)?
        };
        u32::try_from(length).ok()
    }
}

/// One field: controls of the same kind, one behind the other in a report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    /// The number of the report it is in; zero if the reports have none.
    pub report: u8,
    /// Where it begins, in bits from the beginning of the report. If the report
    /// has a number, that is its first byte.
    pub bit: u32,
    /// The bits of one number, 32 at most.
    pub size: u8,
    /// How many numbers there are.
    pub count: u16,
    pub kind: FieldKind,
    pub flags: Flags,
    pub usages: Usages,
    /// The lowest and the highest number.
    pub logical: (i32, i32),
    /// What these two stand for, in [`Field::unit`]. Twice zero: the same.
    pub physical: (i32, i32),
    pub unit: Unit,
    /// The innermost collection it is in: an index into
    /// [`Descriptor::collections`].
    pub collection: u16,
}

impl Field {
    /// Where the number with this place in the field begins.
    pub(crate) fn first_bit(&self, index: u16) -> u32 {
        self.bit + u32::from(index) * u32::from(self.size)
    }

    /// Whether it tells something about what the user does.
    pub(crate) fn is_input(&self) -> bool {
        self.kind == FieldKind::Input && !self.flags.is_constant()
    }

    /// How many bytes a report must have to hold all of it.
    pub(crate) fn needs(&self) -> usize {
        self.first_bit(self.count).div_ceil(8) as usize
    }

    /// Whether its numbers can be below zero. The language says that they can if
    /// the range begins there. A movement can in any case: some makers have
    /// copied a range from zero to ten for it, and a mouse that only goes to the
    /// right and down is not what they have built. (The numbers of an array are
    /// places in a list, whatever else is said about them.)
    pub(crate) fn is_signed(&self) -> bool {
        self.logical.0 < 0 || (self.flags.is_relative() && self.flags.is_variable())
    }

    /// How long the way from the lowest to the highest value is, in hundredths
    /// of a millimetre; zero if that is not said.
    pub(crate) fn length(&self) -> u32 {
        let (first, last) = if self.physical == (0, 0) { self.logical } else { self.physical };
        self.unit.hundredths(i64::from(last) - i64::from(first)).unwrap_or(0)
    }

    /// Where the number of a control is. An array has no place for a control of
    /// its own.
    pub(crate) fn find(&self, usage: Usage) -> Option<Place> {
        if !self.flags.is_variable() {
            return None;
        }
        Place::of(self, u16::try_from(self.usages.position(usage)?).ok()?)
    }

    /// Calls `visit` for every control that is on in a report: keys that are
    /// down, for example.
    pub(crate) fn each_on(&self, report: &[u8], visit: &mut dyn FnMut(Usage)) {
        let (least, most) = (i64::from(self.logical.0), i64::from(self.logical.1));
        for index in 0..self.count {
            let usage = if self.flags.is_variable() {
                // If there are more controls than usages, the last one stands
                // for the rest.
                cut(report, self.first_bit(index), self.size)
                    .filter(|&value| value != 0)
                    .and_then(|_| self.usages.get(index.into()).or_else(|| self.usages.last()))
            } else {
                number(report, self.first_bit(index), self.size, self.is_signed())
                    .filter(|value| (least..=most).contains(value))
                    .and_then(|value| self.usages.get(u32::try_from(value - least).ok()?))
            };
            if let Some(usage) = usage {
                visit(usage);
            }
        }
    }
}

/// What a collection is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CollectionKind {
    /// What is measured at one point.
    Physical,
    /// A device as the user knows it: a mouse, a keyboard.
    Application,
    /// Numbers that belong together.
    Logical,
    Other(u8),
}

impl CollectionKind {
    const fn new(number: u8) -> Self {
        match number {
            0 => Self::Physical,
            1 => Self::Application,
            2 => Self::Logical,
            other => Self::Other(other),
        }
    }
}

/// A group of fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Collection {
    pub kind: CollectionKind,
    /// What it is; page zero if the device does not say it.
    pub usage: Usage,
    /// The collection it is in.
    pub parent: Option<u16>,
}

/// One report of a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    pub kind: FieldKind,
    /// Its number, which is also its first byte; zero if it has none.
    pub number: u8,
    /// More than [`MAX_REPORT_BITS`] while a report is read that is left out.
    bits: u32,
}

impl Report {
    /// Its length, with the number, and at most [`MAX_REPORT_BYTES`]. One that is longer has
    /// no fields.
    pub fn bytes(&self) -> usize {
        self.bits.div_ceil(8) as usize
    }
}

/// What a device says about its reports.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Descriptor {
    /// The fields of which it is said what they are, and whose numbers can be
    /// read. The bits that fill up a byte are none of them, and neither are
    /// numbers of more than 32 bits.
    pub fields: Vec<Field>,
    pub collections: Vec<Collection>,
    /// All reports, also those with none of the fields above.
    pub reports: Vec<Report>,
    /// Whether every report begins with a byte that says which one it is.
    pub numbered: bool,
}

impl Descriptor {
    /// A report, if the device has it.
    pub fn report(&self, kind: FieldKind, number: u8) -> Option<&Report> {
        self.reports.iter().find(|report| (report.kind, report.number) == (kind, number))
    }

    /// The length of the longest report of a kind in bytes.
    pub fn longest(&self, kind: FieldKind) -> usize {
        self.reports.iter().filter(|report| report.kind == kind).map(Report::bytes).max().unwrap_or(0)
    }

    /// The collection with this index and those it is in, from the inside out.
    fn around(&self, index: u16) -> impl Iterator<Item = (u16, &Collection)> {
        let at = move |index: u16| self.collections.get(usize::from(index)).map(|collection| (index, collection));
        core::iter::successors(at(index), move |(_, collection)| at(collection.parent?))
    }

    /// The innermost collection with this usage that a field is in.
    pub(crate) fn within(&self, field: &Field, usage: Usage) -> Option<u16> {
        self.around(field.collection).find(|(_, collection)| collection.usage == usage).map(|(index, _)| index)
    }

    /// The innermost application a field is in, and what it is.
    fn application(&self, field: &Field) -> Option<(u16, Usage)> {
        self.around(field.collection)
            .find(|(_, collection)| collection.kind == CollectionKind::Application)
            .map(|(index, collection)| (index, collection.usage))
    }

    /// The fields of a kind that belong to a device whose kind is known, and are
    /// not only there for its maker.
    pub(crate) fn fields_of(&self, kind: FieldKind) -> impl Iterator<Item = &Field> {
        self.fields
            .iter()
            .filter(move |field| field.kind == kind)
            .filter(|field| self.application(field).is_some_and(|(_, usage)| !usage.is_of_maker()))
    }

    /// The fields of the input reports, put together by the application they are
    /// in.
    pub(crate) fn inputs(&self) -> Vec<Inputs<'_>> {
        let mut all: Vec<Inputs> = Vec::new();
        for field in self.fields.iter().filter(|field| field.is_input()) {
            let Some((application, usage)) = self.application(field) else {
                continue;
            };
            match all.iter_mut().find(|inputs| inputs.application == application) {
                Some(inputs) => inputs.fields.push(field),
                None => all.push(Inputs {
                    application,
                    usage,
                    fields: vec![field],
                }),
            }
        }
        all
    }
}

/// What one of the devices reports that a descriptor describes.
pub(crate) struct Inputs<'a> {
    application: u16,
    /// What the device calls itself.
    pub usage: Usage,
    pub fields: Vec<&'a Field>,
}

/// The data of an item: up to four bytes. Whether they have a sign depends on
/// the item, and for the end of a range on its beginning.
#[derive(Debug, Clone, Copy, Default)]
struct Data {
    value: u32,
    bytes: u8,
}

impl Data {
    fn new(bytes: &[u8]) -> Self {
        Self {
            value: bytes.iter().rev().fold(0, |value, &byte| value << 8 | u32::from(byte)),
            bytes: bytes.len() as u8,
        }
    }

    fn signed(self) -> i32 {
        match self.bytes {
            1 => i32::from(self.value as i8),
            2 => i32::from(self.value as i16),
            _ => self.value as i32,
        }
    }
}

/// The range between two items. A highest value of 255 is often written in one
/// byte, which would be minus one with a sign: it has none if the lowest value
/// is not below zero. A highest value that needs all 32 bits becomes the largest
/// integer.
fn range(least: Data, most: Data) -> (i32, i32) {
    let least = least.signed();
    let most = if least < 0 { most.signed() } else { i32::try_from(most.value).unwrap_or(i32::MAX) };
    (least, most)
}

/// What the global items have said.
#[derive(Debug, Clone, Copy, Default)]
struct Global {
    page: u16,
    logical: (Data, Data),
    physical: (Data, Data),
    unit: Unit,
    size: u32,
    count: u32,
    report: u8,
}

/// One usage or a range of them, as it came.
#[derive(Debug, Clone, Copy)]
struct Named {
    first: Usage,
    last: u16,
    /// Whether the page came with it.
    has_page: bool,
}

impl Named {
    /// A usage of four bytes has its page in the upper two.
    fn new(data: Data, page: u16) -> Self {
        let has_page = data.bytes > 2;
        let id = data.value as u16;
        Self {
            first: Usage::new(if has_page { (data.value >> 16) as u16 } else { page }, id),
            last: id,
            has_page,
        }
    }
}

/// Several usages for one control, the best first: only that one is taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Choice {
    #[default]
    None,
    Open,
    Taken,
}

/// What the local items have said.
#[derive(Debug, Default)]
struct Local {
    usages: Vec<Named>,
    /// The beginning of a range whose end has not come yet.
    first: Option<Named>,
    choice: Choice,
}

impl Local {
    fn add(&mut self, named: Named) {
        match self.choice {
            Choice::None => {}
            Choice::Open => self.choice = Choice::Taken,
            Choice::Taken => return,
        }
        self.usages.push(named);
    }

    /// The usages for a main item, when `page` is the last page that was said.
    ///
    /// The standard says in one place that a usage belongs to the page before
    /// it, and in another that it belongs to the last one before the main item.
    /// It is the first, unless a page comes after all usages: then they are
    /// meant to be in it, back to one that is.
    fn finish(self, page: u16) -> Usages {
        let mut named = self.usages;
        for usage in named.iter_mut().rev().filter(|usage| !usage.has_page) {
            if usage.first.page == page {
                break;
            }
            usage.first.page = page;
        }
        let mut usages = Usages::default();
        for usage in &named {
            usages.push(usage.first, usage.last);
        }
        usages
    }
}

/// A collection that has not ended yet.
#[derive(Debug, Clone, Copy)]
struct Open {
    collection: u16,
    /// Where it begins in the descriptor.
    at: usize,
}

#[derive(Debug, Default)]
struct Parser {
    descriptor: Descriptor,
    global: Global,
    pushed: Vec<Global>,
    local: Local,
    open: Vec<Open>,
}

impl Parser {
    fn item(&mut self, prefix: u8, data: Data, at: usize) -> Result<(), Fault> {
        match prefix {
            item::INPUT => self.field(FieldKind::Input, data)?,
            item::OUTPUT => self.field(FieldKind::Output, data)?,
            item::FEATURE => self.field(FieldKind::Feature, data)?,
            item::COLLECTION => self.begin(data, at)?,
            item::END_COLLECTION => {
                self.open.pop().ok_or(Fault::EndWithoutCollection)?;
            }

            item::USAGE_PAGE => self.global.page = data.value as u16,
            item::LOGICAL_MINIMUM => self.global.logical.0 = data,
            item::LOGICAL_MAXIMUM => self.global.logical.1 = data,
            item::PHYSICAL_MINIMUM => self.global.physical.0 = data,
            item::PHYSICAL_MAXIMUM => self.global.physical.1 = data,
            item::UNIT => self.global.unit.code = data.value,
            item::UNIT_EXPONENT => {
                // By the standard a number of four bits with a sign, but some
                // makers write a whole byte.
                let exponent = if data.value < 16 { (data.value << 28) as i32 >> 28 } else { data.signed() };
                self.global.unit.exponent = exponent.clamp(i8::MIN.into(), i8::MAX.into()) as i8;
            }
            item::REPORT_SIZE => self.global.size = data.value,
            item::REPORT_COUNT => self.global.count = data.value,
            item::REPORT_NUMBER => {
                self.global.report = u8::try_from(data.value).ok().filter(|&number| number != 0).ok_or(Fault::ReportNumber)?;
                self.descriptor.numbered = true;
            }
            item::PUSH => {
                if self.pushed.len() == MAX_DEPTH {
                    return Err(Fault::PushedTooOften);
                }
                self.pushed.push(self.global);
            }
            item::POP => self.global = self.pushed.pop().ok_or(Fault::PopWithoutPush)?,

            item::USAGE => self.local.add(Named::new(data, self.global.page)),
            item::USAGE_MINIMUM => self.local.first = Some(Named::new(data, self.global.page)),
            item::USAGE_MAXIMUM => {
                let first = self.local.first.take().unwrap_or(Named::new(Data::default(), self.global.page));
                self.local.add(Named {
                    last: data.value as u16,
                    ..first
                });
            }
            item::DELIMITER => self.local.choice = if data.value == 0 { Choice::None } else { Choice::Open },
            // Names in text, parts of the body, and what no standard knows.
            _ => {}
        }
        if prefix & item::TYPE == item::MAIN {
            self.local = Local::default();
        }
        Ok(())
    }

    fn usages(&mut self) -> Usages {
        core::mem::take(&mut self.local).finish(self.global.page)
    }

    fn begin(&mut self, data: Data, at: usize) -> Result<(), Fault> {
        if self.open.len() == MAX_DEPTH {
            return Err(Fault::TooDeep);
        }
        let usage = self.usages().get(0).unwrap_or(Usage::new(0, 0));
        // At two bytes for each collection there are 4096 at most.
        let collection = self.descriptor.collections.len() as u16;
        self.descriptor.collections.push(Collection {
            kind: CollectionKind::new(data.value as u8),
            usage,
            parent: self.open.last().map(|open| open.collection),
        });
        self.open.push(Open { collection, at });
        Ok(())
    }

    /// The report for the next field, which begins with its number if it has
    /// one.
    fn report(&mut self, kind: FieldKind) -> &mut Report {
        let number = self.global.report;
        let reports = &mut self.descriptor.reports;
        let index = reports.iter().position(|report| (report.kind, report.number) == (kind, number)).unwrap_or_else(|| {
            let bits = if number == 0 { 0 } else { 8 };
            reports.push(Report { kind, number, bits });
            reports.len() - 1
        });
        &mut reports[index]
    }

    fn field(&mut self, kind: FieldKind, data: Data) -> Result<(), Fault> {
        let Global { size, count, .. } = self.global;
        if size == 0 || count == 0 {
            return Ok(());
        }
        let report = self.report(kind);
        let bit = report.bits;
        report.bits = bit.saturating_add(size.saturating_mul(count));
        if report.bits > MAX_REPORT_BITS {
            return Ok(());
        }

        // Its place is counted; if nothing is known about what it is, that is
        // all.
        let usages = self.usages();
        let Some(open) = self.open.last() else {
            return Ok(());
        };
        if usages.is_empty() || size > u32::from(MAX_NUMBER_BITS) {
            return Ok(());
        }
        let logical = range(self.global.logical.0, self.global.logical.1);
        if logical.1 < logical.0 {
            return Err(Fault::Range);
        }
        if self.descriptor.fields.len() == MAX_FIELDS {
            return Err(Fault::TooManyFields);
        }
        self.descriptor.fields.push(Field {
            report: self.global.report,
            bit,
            size: size as u8,
            count: count as u16,
            kind,
            flags: Flags(data.value),
            usages,
            logical,
            physical: range(self.global.physical.0, self.global.physical.1),
            unit: self.global.unit,
            collection: open.collection,
        });
        Ok(())
    }

    fn finish(mut self) -> Result<Descriptor, DescriptorError> {
        if let Some(open) = self.open.last() {
            return Err(DescriptorError {
                at: open.at,
                fault: Fault::CollectionWithoutEnd,
            });
        }
        if self.descriptor.numbered {
            // All reports have a number or none has. What came before the first
            // number could not be told from the others.
            self.descriptor.fields.retain(|field| field.report != 0);
            self.descriptor.reports.retain(|report| report.number != 0);
        }
        let Descriptor { fields, reports, .. } = &mut self.descriptor;
        for report in reports.iter_mut().filter(|report| report.bits > MAX_REPORT_BITS) {
            fields.retain(|field| (field.kind, field.report) != (report.kind, report.number));
            report.bits = MAX_REPORT_BITS;
        }
        Ok(self.descriptor)
    }
}

/// Reads a report descriptor.
pub fn parse(bytes: &[u8]) -> Result<Descriptor, DescriptorError> {
    if bytes.len() > MAX_BYTES {
        return Err(DescriptorError {
            at: MAX_BYTES,
            fault: Fault::TooLong,
        });
    }
    let mut parser = Parser::default();
    let mut rest = bytes;
    while let [prefix, behind @ ..] = rest {
        let at = bytes.len() - rest.len();
        let error = |fault| DescriptorError { at, fault };
        let (length, behind) = match (*prefix, behind) {
            // The length, a number for what it is, and the data.
            (item::LONG, [length, _, data @ ..]) => (usize::from(*length), data),
            (item::LONG, _) => return Err(error(Fault::CutOff)),
            // Three in the lowest two bits stands for four bytes.
            (prefix, _) => ([0, 1, 2, 4][usize::from(prefix & 3)], behind),
        };
        let (data, behind) = behind.split_at_checked(length).ok_or(error(Fault::CutOff))?;
        if *prefix != item::LONG {
            parser.item(prefix & !3, Data::new(data), at).map_err(error)?;
        }
        rest = behind;
    }
    parser.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage::page;

    /// The start of an application of a mouse: six bytes.
    const MOUSE: [u8; 6] = [0x05, 0x01, 0x09, 0x02, 0xA1, 0x01];

    /// The fields of a mouse with these items in it.
    fn fields(items: &[u8]) -> Vec<Field> {
        parse(&[&MOUSE, items, &[0xC0]].concat()).unwrap().fields
    }

    fn fault(bytes: &[u8]) -> (usize, Fault) {
        let error = parse(bytes).unwrap_err();
        (error.at, error.fault)
    }

    fn all_usages(field: &Field) -> Vec<(u16, u16)> {
        (0..field.usages.len()).map(|index| field.usages.get(index).unwrap()).map(|usage| (usage.page, usage.id)).collect()
    }

    #[test]
    fn fields_follow_each_other_in_their_report() {
        let descriptor = parse(crate::samples::RECEIVER_MOUSE).unwrap();
        assert!(descriptor.numbered);
        // Buttons, movement, wheel and pan of the mouse; the volume; the keys for
        // the computer; what only the maker knows. The six bits that fill up a
        // byte are not among them.
        let places: Vec<(u8, u32, u8, u16)> =
            descriptor.fields.iter().map(|field| (field.report, field.bit, field.size, field.count)).collect();
        assert_eq!(
            places,
            [(2, 8, 1, 16), (2, 24, 12, 2), (2, 48, 8, 1), (2, 56, 8, 1), (3, 8, 16, 2), (4, 8, 2, 1), (8, 8, 8, 1)]
        );
        let bytes: Vec<(u8, usize)> = descriptor.reports.iter().map(|report| (report.number, report.bytes())).collect();
        assert_eq!(bytes, [(2, 8), (3, 5), (4, 2), (8, 2)]);
        assert_eq!(descriptor.fields[1].logical, (-2047, 2047));
        assert_eq!(descriptor.fields[4].logical, (1, 0x2FF));
        assert!(descriptor.fields[1].flags.is_relative() && descriptor.fields[1].flags.is_variable());
        assert!(descriptor.fields[5].flags.has_null() && !descriptor.fields[5].flags.is_variable());

        // The three kinds are counted each for itself, and so is every number.
        let descriptor = parse(crate::samples::QEMU_KEYBOARD).unwrap();
        assert!(!descriptor.numbered);
        let places: Vec<(FieldKind, u32)> = descriptor.fields.iter().map(|field| (field.kind, field.bit)).collect();
        assert_eq!(places, [(FieldKind::Input, 0), (FieldKind::Output, 0), (FieldKind::Input, 16)]);
        let length = |kind| descriptor.report(kind, 0).map(Report::bytes);
        assert_eq!((length(FieldKind::Input), length(FieldKind::Output), length(FieldKind::Feature)), (Some(8), Some(1), None));
        assert_eq!((descriptor.longest(FieldKind::Output), descriptor.longest(FieldKind::Feature)), (1, 0));
    }

    #[test]
    fn collections_know_what_they_are_in() {
        let descriptor = parse(crate::samples::QEMU_MOUSE).unwrap();
        assert_eq!(
            descriptor.collections,
            [
                Collection {
                    kind: CollectionKind::Application,
                    usage: Usage::MOUSE,
                    parent: None
                },
                Collection {
                    kind: CollectionKind::Physical,
                    usage: Usage::POINTER,
                    parent: Some(0)
                },
            ]
        );
        assert!(descriptor.fields.iter().all(|field| field.collection == 1));
        assert_eq!(descriptor.application(&descriptor.fields[0]), Some((0, Usage::MOUSE)));
        // An application in another one counts for itself.
        let field = [0x09, 0xE9, 0x75, 0x01, 0x95, 0x01, 0x81, 0x02];
        let inner = [&MOUSE[..], &[0x05, 0x0C, 0x09, 0x01, 0xA1, 0x01], &field, &[0xC0], &field, &[0xC0]].concat();
        let descriptor = parse(&inner).unwrap();
        let applications: Vec<Usage> = descriptor.inputs().iter().map(|inputs| inputs.usage).collect();
        assert_eq!(applications, [Usage::new(page::CONSUMER, 1), Usage::MOUSE]);
        // One that does not say what it is.
        assert_eq!(parse(&[0xA1, 0x07, 0xC0]).unwrap().collections[0].usage, Usage::new(0, 0));
        assert_eq!(parse(&[0xA1, 0x07, 0xC0]).unwrap().collections[0].kind, CollectionKind::Other(7));
    }

    #[test]
    fn the_end_of_a_range_has_a_sign_if_its_beginning_has() {
        let range = |items: &[u8]| {
            let rest = [0x09, 0x30, 0x75, 0x08, 0x95, 0x01, 0x81, 0x02];
            fields(&[items, &rest].concat())[0].logical
        };
        assert_eq!(range(&[0x15, 0x00, 0x25, 0xFF]), (0, 255));
        assert_eq!(range(&[0x15, 0x81, 0x25, 0x7F]), (-127, 127));
        assert_eq!(range(&[0x15, 0x81, 0x25, 0xFF]), (-127, -1));
        // The end can come first.
        assert_eq!(range(&[0x25, 0xFF, 0x15, 0x00]), (0, 255));
        assert_eq!(range(&[0x25, 0xFF, 0x15, 0x80]), (-128, -1));
        assert_eq!(range(&[0x16, 0x00, 0x80, 0x26, 0xFF, 0x7F]), (-0x8000, 0x7FFF));
        assert_eq!(range(&[0x14, 0x27, 0xFF, 0xFF, 0x00, 0x00]), (0, 0xFFFF));
        assert_eq!(range(&[0x14, 0x27, 0xFF, 0xFF, 0xFF, 0xFF]), (0, i32::MAX));
        assert_eq!(range(&[0x17, 0x00, 0x00, 0x00, 0x80, 0x25, 0x00]), (i32::MIN, 0));
        assert_eq!(range(&[]), (0, 0));
    }

    #[test]
    fn lengths_in_hundredths_of_a_millimetre() {
        let length = |code, exponent, extent| Unit { code, exponent }.hundredths(extent);
        assert_eq!(length(0x11, 0, 10), Some(10_000));
        assert_eq!(length(0x11, -2, 1050), Some(10_500));
        assert_eq!(length(0x13, -2, 400), Some(10_160));
        assert_eq!(length(0x13, -3, 4134), Some(10_500));
        assert_eq!(length(0x13, 1, 1), Some(25_400));
        // Seconds, an angle, nothing.
        assert_eq!((length(0x1001, 0, 1), length(0x12, 0, 1), length(0, 0, 1)), (None, None, None));
        // Longer than anything there is, and shorter.
        assert_eq!(length(0x13, 7, 1 << 32), None);
        assert_eq!(length(0x13, i8::MAX, 1), None);
        assert_eq!(length(0x13, i8::MIN, 1), None);
        assert_eq!(length(0x11, -8, 1), Some(0));
        assert_eq!(length(0x11, 0, -1), None);

        // The exponent in four bits, as the standard has it, and in a whole byte.
        let field = |exponent: u8| {
            let items = [0x65, 0x13, 0x55, exponent, 0x25, 0x64, 0x46, 0x90, 0x01, 0x09, 0x30, 0x75, 0x08, 0x95, 0x01, 0x81, 0x02];
            fields(&items)[0].clone()
        };
        assert_eq!((field(0x0E).unit.exponent, field(0xFE).unit.exponent, field(0x02).unit.exponent), (-2, -2, 2));
        assert_eq!(field(0x0E).length(), 10_160);
        // Without a physical range the numbers themselves are the length.
        let items = [0x65, 0x11, 0x25, 0x64, 0x09, 0x30, 0x75, 0x08, 0x95, 0x01, 0x81, 0x02];
        assert_eq!(fields(&items)[0].length(), 100_000);
        // From one centimetre in front of the edge to nine behind it.
        let items = [0x65, 0x11, 0x25, 0x64, 0x35, 0xFF, 0x45, 0x09, 0x09, 0x30, 0x75, 0x08, 0x95, 0x01, 0x81, 0x02];
        assert_eq!(fields(&items)[0].length(), 10_000);
    }

    #[test]
    fn only_what_changes_and_comes_from_the_device_says_what_the_user_does() {
        // The same button four times: from the device, one that never changes, for
        // the device, and how it is set up.
        let button = |main: [u8; 2]| [&[0x09, 0x01][..], &main].concat();
        let start = [0x05, 0x09, 0x25, 0x01, 0x75, 0x01, 0x95, 0x01];
        let items = [&start, &button([0x81, 0x02])[..], &button([0x81, 0x03]), &button([0x91, 0x02]), &button([0xB1, 0x02])].concat();
        let descriptor = parse(&[&MOUSE, &items[..], &[0xC0]].concat()).unwrap();
        assert_eq!(descriptor.fields.len(), 4);
        assert_eq!(descriptor.fields.iter().map(Field::is_input).collect::<Vec<_>>(), [true, false, false, false]);
        assert_eq!(descriptor.inputs()[0].fields, [&descriptor.fields[0]]);
    }

    #[test]
    fn a_usage_belongs_to_the_page_before_it_or_to_one_behind_all() {
        let end = [0x75, 0x01, 0x95, 0x02, 0x81, 0x02];
        let usages = |items: &[u8]| all_usages(&fields(&[items, &end].concat())[0]);
        // Each has its page in front of it.
        assert_eq!(usages(&[0x05, 0x09, 0x09, 0x01, 0x05, 0x01, 0x09, 0x30]), [(9, 1), (1, 0x30)]);
        // The page comes last: both belong to it.
        assert_eq!(usages(&[0x05, 0x01, 0x09, 0x01, 0x09, 0x02, 0x05, 0x09]), [(9, 1), (9, 2)]);
        // Also a range, and not a usage that brings its own page.
        assert_eq!(usages(&[0x0B, 0x38, 0x02, 0x0C, 0x00, 0x19, 0x01, 0x29, 0x02, 0x05, 0x09]), [(0x0C, 0x238), (9, 1), (9, 2)]);
        // A range with its page in it.
        assert_eq!(usages(&[0x1B, 0x01, 0x00, 0x09, 0x00, 0x2B, 0x02, 0x00, 0x09, 0x00]), [(9, 1), (9, 2)]);
        // A range without a beginning begins at zero.
        assert_eq!(usages(&[0x29, 0x01]), [(1, 0), (1, 1)]);
        // What was said for one field does not hold for the next.
        assert_eq!(fields(&[&[0x09, 0x30], &end[..], &end[..]].concat()).len(), 1);
    }

    #[test]
    fn of_several_usages_for_one_control_the_first_is_taken() {
        // X, or something of the maker; then Y.
        let items = [0xA9, 0x01, 0x09, 0x30, 0x0B, 0x01, 0x00, 0x00, 0xFF, 0xA9, 0x00, 0x09, 0x31, 0x75, 0x08, 0x95, 0x02, 0x81, 0x02];
        assert_eq!(all_usages(&fields(&items)[0]), [(1, 0x30), (1, 0x31)]);
    }

    #[test]
    fn as_many_controls_as_there_are_places() {
        // X, Y and the wheel, and room for two numbers: there is no wheel.
        let field = &fields(&[0x25, 0x01, 0x09, 0x30, 0x09, 0x31, 0x09, 0x38, 0x75, 0x08, 0x95, 0x02, 0x81, 0x02])[0];
        assert_eq!([Usage::X, Usage::Y, Usage::WHEEL].map(|usage| field.find(usage).is_some()), [true, true, false]);
        // Two buttons and room for four: the last one stands for the rest.
        let field = &fields(&[0x25, 0x01, 0x05, 0x09, 0x19, 0x01, 0x29, 0x02, 0x75, 0x01, 0x95, 0x04, 0x81, 0x02])[0];
        let on = |report: u8| {
            let mut on = Vec::new();
            field.each_on(&[report], &mut |usage| on.push(usage.id));
            on
        };
        assert_eq!((on(0b0001), on(0b1010), on(0b1_0000)), (vec![1], vec![2, 2], vec![]));
    }

    #[test]
    fn settings_are_put_away_and_taken_back() {
        let items = [
            0x25, 0x01, 0x75, 0x01, 0x95, 0x01, 0xA4, 0x05, 0x09, 0x25, 0x7F, 0x75, 0x07, 0x09, 0x01, 0x81, 0x02, 0xB4, 0x09, 0x30, 0x81, 0x02,
        ];
        let fields = fields(&items);
        assert_eq!((fields[0].logical, fields[0].size, all_usages(&fields[0])), ((0, 127), 7, vec![(9, 1)]));
        assert_eq!((fields[1].logical, fields[1].size, all_usages(&fields[1])), ((0, 1), 1, vec![(1, 0x30)]));
    }

    #[test]
    fn what_cannot_be_read_keeps_its_place() {
        let count = |size: u8, count: u8| [0x75, size, 0x95, count, 0x81, 0x02];
        let items = [
            // Nothing is said about these four bits.
            &count(4, 1)[..],
            // A number of 64 bits, and one of none.
            &[0x09, 0x30],
            &count(64, 1),
            &[0x09, 0x30],
            &count(0, 1),
            &[0x09, 0x30],
            &count(8, 0),
            &[0x09, 0x31],
            &count(12, 1),
        ]
        .concat();
        let fields = fields(&items);
        assert_eq!(fields.len(), 1);
        assert_eq!((fields[0].bit, fields[0].size), (68, 12));
    }

    #[test]
    fn items_nobody_knows_are_passed_over() {
        // A long item with three bytes, a name in text, reserved items of every
        // type, and zeros behind the end.
        let items = [0xFE, 0x03, 0x10, 1, 2, 3, 0x79, 0x04, 0xF0, 0xC5, 0x01, 0xFC, 0x09, 0x30, 0x75, 0x08, 0x95, 0x01, 0x81, 0x02];
        let descriptor = parse(&[&MOUSE, &items[..9], &items[11..], &[0xC0, 0, 0, 0]].concat()).unwrap();
        assert_eq!(descriptor.fields.len(), 1);
        assert_eq!(descriptor.fields[0].bit, 0);
    }

    #[test]
    fn reports_before_the_first_number_do_not_count() {
        let field = [0x09, 0x30, 0x75, 0x08, 0x95, 0x01, 0x81, 0x02];
        let descriptor = parse(&[&MOUSE, &field[..], &[0x85, 0x03], &field, &[0xC0]].concat()).unwrap();
        assert_eq!(descriptor.fields.iter().map(|field| (field.report, field.bit)).collect::<Vec<_>>(), [(3, 8)]);
        assert_eq!(descriptor.reports.len(), 1);
    }

    #[test]
    fn an_error_says_where_it_is() {
        // Two collections begin and none ends: the inner one is named.
        let open = [&MOUSE[..], &[0x09, 0x01, 0xA1, 0x00, 0x05, 0x09]].concat();
        assert_eq!(fault(&open), (8, Fault::CollectionWithoutEnd));
        assert_eq!(parse(&open).unwrap_err().to_string(), "byte 8: collection without an end");
        assert_eq!(fault(&[&MOUSE[..], &[0xC0, 0xC0]].concat()), (7, Fault::EndWithoutCollection));
        // An item that says it has two bytes, a long one, and one without a length.
        assert_eq!(fault(&[0x05, 0x01, 0x26, 0xFF]), (2, Fault::CutOff));
        assert_eq!(fault(&[0x27, 0xFF, 0xFF, 0xFF]), (0, Fault::CutOff));
        assert_eq!(fault(&[0x05, 0x01, 0xFE, 0x04, 0x00, 1, 2, 3]), (2, Fault::CutOff));
        assert_eq!(fault(&[0xFE, 0x00]), (0, Fault::CutOff));
        assert_eq!(fault(&[0x85, 0x00]), (0, Fault::ReportNumber));
        assert_eq!(fault(&[0x86, 0x01, 0x01]), (0, Fault::ReportNumber));
        assert_eq!(fault(&[0xB4]), (0, Fault::PopWithoutPush));
        let backwards = [&MOUSE[..], &[0x15, 0x05, 0x25, 0x04, 0x09, 0x30, 0x75, 0x08, 0x95, 0x01, 0x81, 0x02, 0xC0]].concat();
        assert_eq!(fault(&backwards), (16, Fault::Range));
    }

    #[test]
    fn there_is_a_limit_in_every_direction() {
        // In bytes.
        assert!(parse(&[0; MAX_BYTES]).is_ok());
        assert_eq!(fault(&[0; MAX_BYTES + 1]), (MAX_BYTES, Fault::TooLong));
        // In depth.
        let nested = |depth: usize| [[0xA1, 0x00].repeat(depth), vec![0xC0; depth]].concat();
        assert_eq!(parse(&nested(MAX_DEPTH)).unwrap().collections.len(), MAX_DEPTH);
        assert_eq!(fault(&nested(MAX_DEPTH + 1)), (2 * MAX_DEPTH, Fault::TooDeep));
        assert!(parse(&[0xA4; MAX_DEPTH]).is_ok());
        assert_eq!(fault(&[0xA4; MAX_DEPTH + 1]), (MAX_DEPTH, Fault::PushedTooOften));
        // In fields.
        let many = |count| [&MOUSE[..], &[0x75, 0x01, 0x95, 0x01], &[0x09, 0x30, 0x81, 0x02].repeat(count), &[0xC0]].concat();
        assert_eq!(parse(&many(MAX_FIELDS)).unwrap().fields.len(), MAX_FIELDS);
        assert_eq!(fault(&many(MAX_FIELDS + 1)).1, Fault::TooManyFields);
    }

    #[test]
    fn a_report_that_is_too_long_is_left_out_alone() {
        // A button; then so many bytes that fill the report up, the same in another report, and a button in a
        // third one.
        let long = |first: &[u8], count: u16| {
            let [low, high] = count.to_le_bytes();
            let button = [0x05, 0x09, 0x09, 0x01, 0x25, 0x01, 0x75, 0x08, 0x95, 0x01, 0x81, 0x02];
            let filled = [0x75, 0x08, 0x96, low, high, 0x81, 0x01];
            parse(&[&MOUSE[..], first, &button, &filled, &[0x85, 0x02], &button, &[0xC0]].concat()).unwrap()
        };
        let numbers = |descriptor: &Descriptor| descriptor.fields.iter().map(|field| field.report).collect::<Vec<_>>();
        // The longest there can be: the number, the button, and 1022 bytes.
        let fits = long(&[0x85, 0x01], 1022);
        assert_eq!((numbers(&fits), fits.longest(FieldKind::Input)), (vec![1, 2], MAX_REPORT_BYTES));
        for count in [1023, 0xFFFF] {
            let left_out = long(&[0x85, 0x01], count);
            assert_eq!((numbers(&left_out), left_out.longest(FieldKind::Input)), (vec![2], MAX_REPORT_BYTES));
            assert_eq!(left_out.report(FieldKind::Input, 2).map(Report::bytes), Some(2));
        }
        // Numbers whose product does not fit in 32 bits, and a report that grows in small steps.
        let huge = [&[0x77, 0xFF, 0xFF, 0xFF, 0xFF, 0x97, 0xFF, 0xFF, 0xFF, 0xFF][..], &[0x09, 0x30, 0x81, 0x02].repeat(3)].concat();
        assert_eq!(fields(&huge), []);
        let steps = [&[0x75, 0x20, 0x95, 0x64][..], &[0x09, 0x30, 0x81, 0x02].repeat(5)].concat();
        assert_eq!(fields(&steps), []);
        assert_eq!(fields(&steps[..steps.len() - 8]).len(), 0);
        assert_eq!(fields(&steps[..steps.len() - 12]).len(), 2);
    }
}
