//! Everything that has a value: arithmetic, comparisons, conversions,
//! references, buffers.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::cmp::Ordering;

use crate::code::{Op, op};
use crate::error::Why;
use crate::namespace::{Kind, NodeId, Object};
use crate::places::{Seen, Way, filled, operand_weight};
use crate::run::{Operand, Part, Run};
use crate::value::{NESTING, Place, Root, Style, Value, copy_of};

/// What `ObjectType` answers, by the numbers of the specification, and the
/// words for it where a thing without a value is joined to a text.
const TYPES: [&str; 17] = [
    "Untyped",
    "Integer",
    "String",
    "Buffer",
    "Package",
    "FieldUnit",
    "Device",
    "Event",
    "Method",
    "Mutex",
    "Region",
    "Power",
    "Processor",
    "Thermal",
    "BufferField",
    "DdbHandle",
    "DebugObject",
];

fn type_of_value(value: &Value) -> usize {
    match value {
        Value::Integer(_) => 1,
        Value::Text(_) => 2,
        Value::Buffer(_) => 3,
        Value::Package(_) => 4,
        Value::Uninit | Value::Name(_) | Value::Unresolved(_) | Value::Reference(_) => 0,
    }
}

fn type_of_object(kind: Option<Kind>) -> usize {
    match kind {
        None | Some(Kind::Data) => 0,
        Some(Kind::Field) => 5,
        // `\_SB` counts as a device for everybody.
        Some(Kind::Device | Kind::Scope) => 6,
        Some(Kind::Event) => 7,
        Some(Kind::Method { .. }) => 8,
        Some(Kind::Mutex) => 9,
        Some(Kind::Region) => 10,
        Some(Kind::PowerResource { .. }) => 11,
        Some(Kind::Processor { .. }) => 12,
        Some(Kind::ThermalZone) => 13,
        Some(Kind::BufferField) => 14,
    }
}

impl Run<'_> {
    /// Carries out an operation that has all it takes.
    pub fn operate(&mut self, op: &Op, part: Part) -> Result<Operand, Why> {
        let rules = self.machine.rules();
        let value = match op.code {
            op::BUFFER => {
                let length = usize::try_from(self.pop_integer()?).map_err(|_| Why::TooLarge)?;
                let given = (part.end - part.body.min(part.end)) as usize;
                self.has_room(rules.fits(length.max(given))?)?;
                self.weigh(length.max(given))?;
                let frame = self.frames.last().ok_or(Why::Gone)?;
                let table = self.machine.tables.get(usize::from(frame.table)).ok_or(Why::Gone)?;
                // With fewer bytes than it says, the rest is 0. With more, it
                // is as long as those: so do others.
                filled(length, table.code.get(part.body as usize..part.end as usize).ok_or(Why::CutOff)?)?
            }
            op::STORE | op::COPY_OBJECT => {
                let target = self.pop();
                let value = self.pop_value()?;
                let value = self.with_names(value, NESTING, 0)?;
                let copy = self.copy(&value)?;
                let way = if op.code == op::STORE { Way::Converted } else { Way::AsItIs };
                self.store(value, target, way)?;
                copy
            }

            op::REF_OF => {
                let thing = self.pop();
                Value::Reference(Box::new(self.place_of(thing)?))
            }
            op::COND_REF_OF => {
                let target = self.pop();
                let thing = self.pop();
                if matches!(thing, Operand::Missing) {
                    return Ok(Operand::Here(rules.truth(false)));
                }
                let place = self.place_of(thing)?;
                self.store(Value::Reference(Box::new(place)), target, Way::Converted)?;
                rules.truth(true)
            }
            op::DEREF_OF => {
                let reference = self.pop();
                let found = self.follow(reference)?;
                // Where a result goes the place counts and not what is in it.
                return if self.wants_a_place() { Ok(found) } else { self.number_now(found) };
            }
            op::INDEX => {
                let target = self.pop();
                let index = self.pop_integer()?;
                let whole = self.pop();
                let reference = Value::Reference(Box::new(self.part_of(whole, index)?));
                if !matches!(target, Operand::Nowhere) {
                    let copy = self.copy(&reference)?;
                    self.store(copy, target, Way::Converted)?;
                }
                reference
            }
            op::OBJECT_TYPE => {
                let thing = self.pop();
                Value::Integer(self.object_type(thing)? as u64)
            }
            op::SIZE_OF => {
                let thing = self.pop();
                let thing = self.data(thing)?;
                Value::Integer(match self.see(&thing)? {
                    Value::Integer(_) => rules.width() as u64,
                    Value::Text(bytes) | Value::Buffer(bytes) => bytes.len() as u64,
                    Value::Package(elements) => elements.len() as u64,
                    other => return Err(Why::WrongKind { wanted: "something with a size", found: other.words() }),
                })
            }

            op::INCREMENT | op::DECREMENT => {
                let thing = self.pop();
                let place = self.place_of(thing)?;
                // There can be a whole value in it that nobody else has.
                self.weigh(place.bytes())?;
                let number = self.integer(Operand::At(place.copy()?))?;
                let number = if op.code == op::INCREMENT { number.wrapping_add(1) } else { number.wrapping_sub(1) };
                let number = rules.cut(number);
                self.store(Value::Integer(number), Operand::At(place), Way::Converted)?;
                Value::Integer(number)
            }
            op::ADD
            | op::SUBTRACT
            | op::MULTIPLY
            | op::MOD
            | op::SHIFT_LEFT
            | op::SHIFT_RIGHT
            | op::AND
            | op::NAND
            | op::OR
            | op::NOR
            | op::XOR => {
                let target = self.pop();
                let b = self.pop_integer()?;
                let a = self.pop_integer()?;
                let number = arithmetic(op.code, a, b)?;
                return self.result(Value::Integer(rules.cut(number)), target);
            }
            op::DIVIDE => {
                let quotient = self.pop();
                let remainder = self.pop();
                let b = self.pop_integer()?;
                let a = self.pop_integer()?;
                self.store(Value::Integer(arithmetic(op::MOD, a, b)?), remainder, Way::Converted)?;
                return self.result(Value::Integer(a / b), quotient);
            }
            op::NOT | op::FIND_SET_LEFT_BIT | op::FIND_SET_RIGHT_BIT | op::FROM_BCD | op::TO_BCD => {
                let target = self.pop();
                let number = self.pop_integer()?;
                let digits = 2 * rules.width() as u32;
                let number = match op.code {
                    op::NOT => rules.cut(!number),
                    // Counted from 1; 0 if none is set.
                    op::FIND_SET_LEFT_BIT => u64::from(u64::BITS - number.leading_zeros()),
                    op::FIND_SET_RIGHT_BIT => u64::from(if number == 0 { 0 } else { number.trailing_zeros() + 1 }),
                    op::FROM_BCD => from_bcd(number)?,
                    _ => to_bcd(number, digits)?,
                };
                if let op::FROM_BCD | op::TO_BCD = op.code {
                    return self.converted(Value::Integer(number), target);
                }
                return self.result(Value::Integer(number), target);
            }

            op::LNOT => rules.truth(self.pop_integer()? == 0),
            op::LAND | op::LOR => {
                let b = self.pop_integer()? != 0;
                let a = self.pop_integer()? != 0;
                rules.truth(if op.code == op::LAND { a && b } else { a || b })
            }
            op::LEQUAL | op::LGREATER | op::LLESS => {
                let (a, b) = self.pop_two()?;
                let order = rules.compare(self.see(&a)?, self.see(&b)?)?;
                rules.truth(match op.code {
                    op::LEQUAL => order == Ordering::Equal,
                    op::LGREATER => order == Ordering::Greater,
                    _ => order == Ordering::Less,
                })
            }
            op::MATCH => self.find_match()?,

            op::CONCATENATE | op::CONCATENATE_RESOURCES => {
                let target = self.pop();
                let (a, b) = self.pop_two()?;
                let joined = if op.code == op::CONCATENATE {
                    let (a, b) = (self.words_for_things(a)?, self.words_for_things(b)?);
                    rules.concatenate(self.see(&a)?, self.see(&b)?)?
                } else {
                    rules.concatenate_resources(self.see(&a)?, self.see(&b)?)?
                };
                return self.result(joined, target);
            }
            op::TO_BUFFER | op::TO_INTEGER | op::TO_DECIMAL_STRING | op::TO_HEX_STRING => {
                let target = self.pop();
                let source = self.pop_data()?;
                let source = self.see(&source)?;
                let value = match op.code {
                    op::TO_BUFFER => Value::Buffer(rules.buffer(source)?),
                    op::TO_INTEGER => Value::Integer(rules.integer(source, true)?),
                    op::TO_DECIMAL_STRING => Value::Text(rules.text(source, Style::Decimal)?),
                    _ => Value::Text(rules.text(source, Style::Hex)?),
                };
                return self.converted(value, target);
            }
            op::TO_STRING => {
                let target = self.pop();
                let most = usize::try_from(self.pop_integer()?).unwrap_or(usize::MAX);
                let source = self.pop_data()?;
                let mut bytes = rules.buffer(self.see(&source)?)?;
                let length = bytes.iter().take(most).position(|&byte| byte == 0).unwrap_or(most);
                bytes.truncate(length);
                return self.converted(Value::Text(bytes), target);
            }
            op::MID => {
                let target = self.pop();
                let length = self.pop_integer()?;
                let from = self.pop_integer()?;
                let source = self.pop_data()?;
                let part = |bytes: &[u8]| {
                    let whole = bytes.len() as u64;
                    let from = from.min(whole);
                    let end = from.saturating_add(length).min(whole);
                    copy_of(&bytes[from as usize..end as usize])
                };
                let value = match self.see(&source)? {
                    Value::Text(text) => Value::Text(part(text)?),
                    Value::Buffer(bytes) => Value::Buffer(part(bytes)?),
                    other => Value::Buffer(part(&rules.buffer(other)?)?),
                };
                return self.result(value, target);
            }

            // Counts on from any moment, in steps of 100 ns.
            op::TIMER => Value::Integer(rules.cut(self.host.now_100ns())),
            // Of the interpreter; nobody asks but its own tests.
            op::REVISION => Value::Integer(2),
            op::WAIT => {
                let ms = self.pop_integer()?;
                let event = self.pop();
                rules.truth(!self.wait(event, ms)?)
            }
            op::ACQUIRE => {
                // How long to wait for it: either it is free, or nobody who
                // could give it back has a turn.
                self.pop_integer()?;
                let mutex = self.pop();
                let mutex = self.mutex(mutex)?;
                rules.truth(!self.take_mutex(mutex)?)
            }
            // Everything else has no value, and is not asked for one.
            _ => return Err(Why::Unsupported(op.name)),
        };
        Ok(Operand::Here(value))
    }

    /// The answer of an operation, which goes to a target as well.
    fn result(&mut self, value: Value, target: Operand) -> Result<Operand, Why> {
        self.answer_and_store(value, target, Way::Converted)
    }

    /// The answer of a conversion. A target with a name becomes what came out,
    /// instead of making it what the target was.
    fn converted(&mut self, value: Value, target: Operand) -> Result<Operand, Why> {
        self.answer_and_store(value, target, Way::OfItsKind)
    }

    fn answer_and_store(&mut self, value: Value, target: Operand, way: Way) -> Result<Operand, Why> {
        if !matches!(target, Operand::Nowhere) {
            let copy = self.copy(&value)?;
            self.store(copy, target, way)?;
        }
        Ok(Operand::Here(value))
    }

    /// The last thing given, with everything worked out. Whoever takes it goes
    /// through all of it.
    fn pop_data(&mut self) -> Result<Operand, Why> {
        let operand = self.pop();
        let operand = self.data(operand)?;
        self.weigh(operand_weight(self.see(&operand)?))?;
        Ok(operand)
    }

    fn pop_two(&mut self) -> Result<(Operand, Operand), Why> {
        let b = self.pop_data()?;
        let a = self.pop_data()?;
        Ok((a, b))
    }

    /// The place itself that an operation was given.
    fn place_of(&mut self, thing: Operand) -> Result<Place, Why> {
        match thing {
            Operand::At(place) => Ok(place),
            Operand::Here(Value::Reference(place)) => Ok(*place),
            Operand::Here(Value::Name(id)) => Ok(Place::node(id)),
            Operand::Here(other) => Err(Why::WrongKind { wanted: "the name of a thing", found: other.words() }),
            Operand::Name(path) => Err(Why::NotFound(path)),
            Operand::Nowhere | Operand::Missing => Err(Why::NoValue),
        }
    }

    fn object_type(&mut self, mut thing: Operand) -> Result<usize, Why> {
        // As long a way as references are followed anywhere.
        for _ in 0..16 {
            let place = match thing {
                Operand::Here(value @ (Value::Unresolved(_) | Value::Name(_))) => match self.settle(Operand::Here(value))? {
                    Operand::Here(Value::Name(id)) => return Ok(type_of_object(self.machine.tree.kind(id))),
                    Operand::Here(value) => return Ok(type_of_value(&value)),
                    Operand::At(place) => place,
                    _ => return Ok(0),
                },
                Operand::Here(Value::Reference(place)) => *place,
                Operand::Here(value) => return Ok(type_of_value(&value)),
                Operand::At(place) => place,
                Operand::Name(_) | Operand::Nowhere | Operand::Missing => return Ok(0),
            };
            if place.root == Root::Debug {
                return Ok(16);
            }
            thing = match self.look(&place)? {
                Seen::Empty => return Ok(0),
                Seen::Byte(_) => return Ok(14),
                Seen::Object(id) => return Ok(type_of_object(self.machine.tree.kind(id))),
                Seen::Data(value @ (Value::Reference(_) | Value::Name(_) | Value::Unresolved(_))) => Operand::Here(value.copy()?),
                Seen::Data(value) => return Ok(type_of_value(value)),
            };
        }
        Err(Why::TooDeep)
    }

    /// Something that cannot be joined to a text stands there as what it is.
    fn words_for_things(&mut self, operand: Operand) -> Result<Operand, Why> {
        let number = match self.see(&operand)? {
            Value::Integer(_) | Value::Text(_) | Value::Buffer(_) => return Ok(operand),
            &Value::Name(id) => type_of_object(self.machine.tree.kind(id)),
            other => type_of_value(other),
        };
        let words = alloc::format!("[{} Object]", TYPES.get(number).copied().unwrap_or(TYPES[0]));
        Ok(Operand::Here(Value::Text(words.into_bytes())))
    }

    /// `Match`: the first element of a package that two comparisons are true
    /// for.
    fn find_match(&mut self) -> Result<Value, Why> {
        let rules = self.machine.rules();
        let from = self.pop_integer()?;
        let mut tests = Vec::new();
        for _ in 0..2 {
            let object = self.pop_data()?;
            let kind = self.pop_integer()?;
            if kind > 5 {
                return Err(Why::BadValue("Match has six comparisons, and this is none of them"));
            }
            tests.push((kind, object));
        }
        let package = self.pop();
        let package = self.data(package)?;
        let count = match self.see(&package)? {
            Value::Package(elements) => elements.len(),
            other => return Err(Why::WrongKind { wanted: "a package", found: other.words() }),
        };
        let start = usize::try_from(from).ok().filter(|&start| start < count).ok_or(Why::BeyondEnd { index: from, length: count })?;
        for at in start..count {
            self.step(1)?;
            let element = match &package {
                Operand::At(place) => {
                    let mut place = place.clone();
                    place.path.push(at as u32);
                    Operand::At(place)
                }
                Operand::Here(Value::Package(elements)) => Operand::Here(elements.get(at).ok_or(Why::Gone)?.copy()?),
                _ => return Err(Why::Gone),
            };
            // An element that cannot be compared is not the one.
            let element = match self.data(element) {
                Ok(element) => element,
                Err(why) if why.ends_everything() => return Err(why),
                Err(_) => continue,
            };
            self.weigh(2 * operand_weight(self.see(&element)?))?;
            let fits = |&(kind, ref object): &(u64, Operand)| {
                let Ok(order) = self.see(object).and_then(|object| rules.compare(object, self.see(&element)?)) else { return kind == 0 };
                // `order` is that of the object against the element.
                match kind {
                    0 => true,
                    1 => order == Ordering::Equal,
                    2 => order != Ordering::Less,
                    3 => order == Ordering::Greater,
                    4 => order != Ordering::Greater,
                    _ => order == Ordering::Less,
                }
            };
            if tests.iter().all(fits) {
                return Ok(Value::Integer(at as u64));
            }
        }
        Ok(rules.truth(true))
    }

    // Mutexes and events.

    fn mutex(&mut self, thing: Operand) -> Result<NodeId, Why> {
        let id = self.object(thing)?;
        match self.machine.tree.kind(id) {
            Some(Kind::Mutex) => Ok(id),
            kind => Err(Why::WrongKind { wanted: "a mutex", found: kind.map_or("nothing", Kind::words) }),
        }
    }

    pub fn release(&mut self, thing: Operand) -> Result<(), Why> {
        let mutex = self.mutex(thing)?;
        if !self.release_mutex(mutex) {
            self.remark(format_args!("a mutex is given back that nobody has"));
        }
        Ok(())
    }

    fn event(&mut self, thing: Operand) -> Result<(NodeId, &mut u32), Why> {
        let id = self.object(thing)?;
        match self.machine.tree.object_mut(id) {
            Some(Object::Event(count)) => Ok((id, count)),
            _ => Err(Why::WrongKind { wanted: "an event", found: "something else" }),
        }
    }

    pub fn signal(&mut self, thing: Operand) -> Result<(), Why> {
        let (_, count) = self.event(thing)?;
        *count = count.saturating_add(1);
        Ok(())
    }

    pub fn reset(&mut self, thing: Operand) -> Result<(), Why> {
        *self.event(thing)?.1 = 0;
        Ok(())
    }

    /// Waits for an event and says whether it came. Nothing else runs in the
    /// meantime that could signal it, so either it has been signalled already
    /// or the time goes by.
    fn wait(&mut self, thing: Operand, ms: u64) -> Result<bool, Why> {
        let (_, count) = self.event(thing)?;
        if *count > 0 {
            *count -= 1;
            return Ok(true);
        }
        // From here on it means "for ever".
        self.pause(if ms >= 0xffff { u64::MAX } else { ms })?;
        Ok(false)
    }
}

fn arithmetic(code: u16, a: u64, b: u64) -> Result<u64, Why> {
    let shift = u32::try_from(b).unwrap_or(u32::MAX);
    Ok(match code {
        op::ADD => a.wrapping_add(b),
        op::SUBTRACT => a.wrapping_sub(b),
        op::MULTIPLY => a.wrapping_mul(b),
        op::MOD => a.checked_rem(b).ok_or(Why::BadValue("a division by 0"))?,
        op::SHIFT_LEFT => a.checked_shl(shift).unwrap_or(0),
        op::SHIFT_RIGHT => a.checked_shr(shift).unwrap_or(0),
        op::AND => a & b,
        op::NAND => !(a & b),
        op::OR => a | b,
        op::NOR => !(a | b),
        _ => a ^ b,
    })
}

/// The number that is written in the hexadecimal digits as if they were
/// decimal ones.
fn from_bcd(number: u64) -> Result<u64, Why> {
    (0..16).rev().try_fold(0u64, |sum, place| {
        let digit = number >> (4 * place) & 0xf;
        if digit > 9 { Err(Why::BadValue("a decimal digit above 9")) } else { Ok(sum * 10 + digit) }
    })
}

/// The other way round.
fn to_bcd(mut number: u64, digits: u32) -> Result<u64, Why> {
    let mut packed = 0;
    for place in 0..digits {
        packed |= (number % 10) << (4 * place);
        number /= 10;
    }
    if number > 0 { Err(Why::BadValue("a number with too many decimal digits")) } else { Ok(packed) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimal_digits_are_packed_and_unpacked() {
        assert_eq!(to_bcd(12_345_678, 8), Ok(0x1234_5678));
        assert_eq!(from_bcd(0x1234_5678), Ok(12_345_678));
        assert_eq!(to_bcd(100_000_000, 8), Err(Why::BadValue("a number with too many decimal digits")));
        assert_eq!(from_bcd(0x1a), Err(Why::BadValue("a decimal digit above 9")));
        assert_eq!(from_bcd(0x9999_9999_9999_9999), Ok(9_999_999_999_999_999));
        assert_eq!(to_bcd(9_999_999_999_999_999, 16), Ok(0x9999_9999_9999_9999));
    }

    #[test]
    fn arithmetic_goes_round_instead_of_ending_the_kernel() {
        assert_eq!(arithmetic(op::ADD, u64::MAX, 2), Ok(1));
        assert_eq!(arithmetic(op::SUBTRACT, 1, 2), Ok(u64::MAX));
        assert_eq!(arithmetic(op::MULTIPLY, u64::MAX, u64::MAX), Ok(1));
        assert_eq!(arithmetic(op::SHIFT_LEFT, 1, 64), Ok(0));
        assert_eq!(arithmetic(op::SHIFT_RIGHT, u64::MAX, 1 << 32), Ok(0));
        assert_eq!(arithmetic(op::MOD, 7, 0), Err(Why::BadValue("a division by 0")));
    }
}
