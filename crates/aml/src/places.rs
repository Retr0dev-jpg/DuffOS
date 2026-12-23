//! Places values are in: read, followed and written.
//!
//! What an operation is given is mostly not a value but the place of one. That
//! saves copying a buffer to look at one byte of it, and it is what a table
//! counts on: a change to what an argument leads to is a change for whoever
//! called.

use alloc::vec::Vec;
use core::mem;

use crate::error::Why;
use crate::namespace::{Kind, Namespace, NodeId, Object};
use crate::run::{FIRST_ARGUMENT, Operand, Run, Slot};
use crate::value::{NESTING, Place, Root, Style, Value, copy_of, little_endian, read_bits, write_bits};

/// How many references may lead to one another before there is a value. A table
/// can make one that leads to itself.
const FOLLOWED: usize = 16;

/// What is in a place.
pub(crate) enum Seen<'a> {
    Data(&'a Value),
    /// One byte of a buffer or a text.
    Byte(u8),
    /// An object whose value is not simply there, or that has none.
    Object(NodeId),
    /// A local or an argument that was never set.
    Empty,
}

/// How a value gets into a named object.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Way {
    /// It becomes what the object is: `Store`.
    Converted,
    /// The object becomes what it is: `CopyObject`.
    AsItIs,
    /// The same, but only a package takes the place of a package, and only
    /// something else that of something else: `Store` into an argument that is
    /// a reference to the object.
    Behind,
    /// The first if both are of the same kind, else the second: `ToBuffer` and
    /// the others that say what is to come out.
    OfItsKind,
}

impl Run<'_> {
    fn slot(&self, run: u64, slot: u8) -> Result<&Slot, Why> {
        let frame = self.frames.iter().rev().find(|frame| frame.run == run).ok_or(Why::Gone)?;
        frame.slots.get(usize::from(slot)).ok_or(Why::Gone)
    }

    /// The same place, but if it is in an argument that stands for a value of
    /// the caller, the place of that value.
    pub fn canonical(&self, place: Place) -> Place {
        let Root::Slot { run, slot } = place.root else { return place };
        match self.slot(run, slot) {
            Ok(Slot::Shared(shared)) => {
                let mut path = shared.path.clone();
                path.extend_from_slice(&place.path);
                Place { root: shared.root.clone(), path }
            }
            _ => place,
        }
    }

    pub fn look<'b>(&'b self, place: &'b Place) -> Result<Seen<'b>, Why> {
        let value = match &place.root {
            Root::Own(value) => value,
            Root::Debug => return Err(Why::WrongKind { wanted: "a value", found: "the log" }),
            &Root::Node(id) => match self.machine.tree.object(id).ok_or(Why::Gone)? {
                Object::Data(value) => value,
                _ if place.path.is_empty() => return Ok(Seen::Object(id)),
                _ => return Err(Why::Gone),
            },
            &Root::Slot { run, slot } => match self.slot(run, slot)? {
                Slot::Holds(value) => value,
                // Leads to no other such slot, so this happens once.
                Slot::Shared(shared) => match self.look(shared)? {
                    Seen::Data(value) => value,
                    seen if place.path.is_empty() => return Ok(seen),
                    _ => return Err(Why::Gone),
                },
                Slot::Empty if place.path.is_empty() => return Ok(Seen::Empty),
                Slot::Empty => return Err(Why::Gone),
            },
        };
        let mut value = value;
        for (at, &index) in place.path.iter().enumerate() {
            let index = index as usize;
            match value {
                Value::Package(elements) => value = elements.get(index).ok_or(Why::BeyondEnd { index: index as u64, length: elements.len() })?,
                Value::Buffer(bytes) | Value::Text(bytes) if at + 1 == place.path.len() => {
                    let byte = bytes.get(index).ok_or(Why::BeyondEnd { index: index as u64, length: bytes.len() })?;
                    return Ok(Seen::Byte(*byte));
                }
                _ => return Err(Why::Gone),
            }
        }
        Ok(Seen::Data(value))
    }

    /// The value in a place, to change it. The place is one [`Self::canonical`]
    /// has been asked about.
    fn reach(&mut self, root: &Root, path: &[u32]) -> Result<&mut Value, Why> {
        let mut value = match *root {
            Root::Node(id) => match self.machine.tree.object_mut(id) {
                Some(Object::Data(value)) => value,
                _ => return Err(Why::Gone),
            },
            Root::Slot { run, slot } => {
                let frame = self.frames.iter_mut().rev().find(|frame| frame.run == run).ok_or(Why::Gone)?;
                match frame.slots.get_mut(usize::from(slot)) {
                    Some(Slot::Holds(value)) => value,
                    _ => return Err(Why::Gone),
                }
            }
            Root::Own(_) | Root::Debug => return Err(Why::Gone),
        };
        for &index in path {
            value = match value {
                Value::Package(elements) => elements.get_mut(index as usize).ok_or(Why::Gone)?,
                _ => return Err(Why::Gone),
            };
        }
        Ok(value)
    }

    // Reading.

    /// Works out what has to be worked out: a field is read, a name in a
    /// package looked for. What comes back is a value or the place of one; a
    /// thing without a value comes back as its name.
    pub fn settle(&mut self, mut operand: Operand) -> Result<Operand, Why> {
        for _ in 0..FOLLOWED {
            let place = match operand {
                Operand::At(place) => self.canonical(place),
                Operand::Here(Value::Uninit) => return Err(Why::NoValue),
                Operand::Here(Value::Name(id)) => Place::node(id),
                Operand::Here(Value::Unresolved(name)) => {
                    let found = self.machine.tree.find(name.scope, &name.path);
                    Place::node(found.ok_or(Why::NotFound(name.path))?)
                }
                simple => return Ok(simple),
            };
            operand = match self.look(&place)? {
                Seen::Byte(byte) => Operand::Here(Value::Integer(u64::from(byte))),
                Seen::Object(id) => match self.machine.tree.kind(id) {
                    Some(Kind::BufferField | Kind::Field) => Operand::Here(self.read_field(id)?),
                    _ => return Ok(Operand::Here(Value::Name(id))),
                },
                Seen::Data(Value::Uninit) if !place.path.is_empty() => return Err(Why::NoValue),
                Seen::Empty | Seen::Data(Value::Uninit) => {
                    self.remark(format_args!("a value is used before it was set, and counts as 0"));
                    Operand::Here(Value::Integer(0))
                }
                Seen::Data(name @ (Value::Name(_) | Value::Unresolved(_))) => Operand::Here(name.clone()),
                Seen::Data(_) => return Ok(Operand::At(place)),
            };
        }
        Err(Why::TooDeep)
    }

    /// The same, and follows references to where there is something else.
    pub fn data(&mut self, mut operand: Operand) -> Result<Operand, Why> {
        for _ in 0..FOLLOWED {
            operand = self.settle(operand)?;
            let next = match &operand {
                Operand::Here(Value::Reference(place)) => place.copy()?,
                Operand::At(place) => match self.look(place)? {
                    Seen::Data(Value::Reference(place)) => place.copy()?,
                    _ => return Ok(operand),
                },
                _ => return Ok(operand),
            };
            self.weigh(next.bytes())?;
            operand = lead_to(next);
        }
        Err(Why::TooDeep)
    }

    /// The value of something that [`Self::settle`] or [`Self::data`] gave.
    pub fn see<'b>(&'b self, operand: &'b Operand) -> Result<&'b Value, Why> {
        match operand {
            Operand::Here(value) => Ok(value),
            Operand::At(place) => match self.look(place)? {
                Seen::Data(value) => Ok(value),
                _ => Err(Why::NoValue),
            },
            _ => Err(Why::NoValue),
        }
    }

    pub fn copy(&mut self, value: &Value) -> Result<Value, Why> {
        let bytes = value.bytes();
        self.machine.rules().fits(bytes)?;
        self.has_room(bytes)?;
        self.weigh(bytes)?;
        value.copy()
    }

    /// What it is worth, as a value that belongs to nobody else. References
    /// stay references.
    pub fn value(&mut self, operand: Operand) -> Result<Value, Why> {
        match self.settle(operand)? {
            Operand::Here(value) => Ok(value),
            Operand::At(place) => {
                let bytes = match self.look(&place)? {
                    Seen::Data(value) => value.bytes(),
                    _ => return Err(Why::NoValue),
                };
                self.machine.rules().fits(bytes)?;
                self.has_room(bytes)?;
                self.weigh(bytes)?;
                match self.look(&place)? {
                    Seen::Data(value) => value.copy(),
                    _ => Err(Why::NoValue),
                }
            }
            _ => Err(Why::NoValue),
        }
    }

    /// What a method answers with, and what is copied into a named object. A
    /// reference to an element of a package is followed, others are not: that
    /// is what tables count on.
    pub fn answer_of(&mut self, operand: Operand) -> Result<Value, Why> {
        let value = match self.value(operand)? {
            Value::Reference(place) if !place.path.is_empty() => match self.look(&place) {
                Ok(Seen::Data(element)) if *element != Value::Uninit => self.value(Operand::At(*place))?,
                _ => Value::Reference(place),
            },
            other => other,
        };
        self.with_names(value, NESTING, 0)
    }

    /// Reads a number or a field here and now: what stands first in the table
    /// is read first, and is not changed by what comes after it. Everything
    /// else stays where it is until it is used.
    pub fn number_now(&mut self, operand: Operand) -> Result<Operand, Why> {
        let Operand::At(place) = &operand else { return Ok(operand) };
        let is_number = match self.look(place)? {
            Seen::Byte(_) | Seen::Data(Value::Integer(_)) => true,
            Seen::Object(id) | Seen::Data(&Value::Name(id)) => {
                matches!(self.machine.tree.object(id), Some(Object::BufferField { .. } | Object::Field | Object::Data(Value::Integer(_))))
            }
            Seen::Data(_) | Seen::Empty => false,
        };
        if is_number { self.value(operand).map(Operand::Here) } else { Ok(operand) }
    }

    pub fn integer(&mut self, operand: Operand) -> Result<u64, Why> {
        if let Operand::Here(Value::Integer(number)) = operand {
            return Ok(number);
        }
        let operand = self.data(operand)?;
        self.machine.rules().integer(self.see(&operand)?, false)
    }

    /// The object something is the name of.
    pub fn object(&mut self, operand: Operand) -> Result<NodeId, Why> {
        let operand = self.data(operand)?;
        match self.see(&operand)? {
            &Value::Name(id) => Ok(id),
            other => Err(Why::WrongKind { wanted: "the name of a thing", found: other.words() }),
        }
    }

    /// What a method gets for one of its arguments.
    pub fn argument(&mut self, operand: Operand) -> Result<Slot, Why> {
        let operand = self.settle(operand)?;
        if let Operand::At(place) = &operand
            && let Seen::Data(Value::Text(_) | Value::Buffer(_) | Value::Package(_)) = self.look(place)?
        {
            let Operand::At(place) = operand else { return Err(Why::Gone) };
            return Ok(Slot::Shared(place));
        }
        self.value(operand).map(Slot::Holds)
    }

    /// Makes a value fit to outlive the method that is running: what refers to
    /// one of its locals, or to an object it has made, gets the value from
    /// there instead. `left` is how deep it may still go, `around` the bytes
    /// that whatever it is in has got so far.
    pub fn outlive(&mut self, value: Value, left: usize, around: usize) -> Result<Value, Why> {
        let left = left.checked_sub(1).ok_or(Why::TooDeep)?;
        Ok(match value {
            Value::Package(mut elements) => {
                let mut grown = 0;
                for element in &mut elements {
                    if let Value::Package(_) | Value::Reference(_) = element {
                        *element = self.outlive(mem::take(element), left, around + grown)?;
                        grown = self.grown(around, grown + element.bytes())?;
                    }
                }
                Value::Package(elements)
            }
            Value::Reference(mut place) => {
                place.root = match place.root {
                    Root::Own(value) => Root::Own(self.outlive(value, left, around)?),
                    root if self.goes_with_the_method(&root)? => {
                        let value = self.value(Operand::At(Place { root, path: mem::take(&mut place.path) }))?;
                        // What its names lead to may go with the method too.
                        let value = self.with_names(value, left, around)?;
                        Root::Own(self.outlive(value, left, around)?)
                    }
                    other => other,
                };
                Value::Reference(place)
            }
            other => other,
        })
    }

    /// Says whether the elements of a package may have grown to so many bytes,
    /// with others `around` it that are being gone through. Each element may
    /// be as large as an object can be, and there may be thousands: the end
    /// has to come here and not when all of them are there.
    fn grown(&self, around: usize, bytes: usize) -> Result<usize, Why> {
        self.has_room(around + bytes)?;
        self.machine.rules().fits(bytes)
    }

    fn goes_with_the_method(&mut self, root: &Root) -> Result<bool, Why> {
        let (run, made) = self.frames.last().map(|frame| (frame.run, frame.made.len())).ok_or(Why::Gone)?;
        match root {
            Root::Slot { run: of, .. } => Ok(*of == run),
            Root::Node(id) => {
                self.weigh(made * size_of::<NodeId>())?;
                Ok(self.frames.last().is_some_and(|frame| frame.made.contains(id)))
            }
            Root::Own(_) | Root::Debug => Ok(false),
        }
    }

    // Names in packages.
    //
    // A name in a package is no copy of what it leads to: a table counts on
    // seeing there what has become of it since, and other systems keep the
    // object itself in the package. So it stays a name for as long as the
    // package is where it was made, and has its value in every copy.

    /// What a name in a package becomes that a method makes. A field is read
    /// at once, everything else stays a name.
    pub fn element_named(&mut self, id: NodeId) -> Result<Value, Why> {
        match self.machine.tree.kind(id) {
            Some(Kind::BufferField | Kind::Field) => self.read_field(id),
            _ => Ok(Value::Name(id)),
        }
    }

    /// What a name in a package leads to: its value, if it has one, else the
    /// name. One that leads nowhere stays too.
    fn value_named(&mut self, name: Value) -> Result<Value, Why> {
        let id = match name {
            Value::Name(id) => id,
            Value::Unresolved(name) => {
                self.step(1)?;
                match self.machine.tree.find(name.scope, &name.path) {
                    Some(id) => id,
                    None => return Ok(Value::Unresolved(name)),
                }
            }
            other => return Ok(other),
        };
        match self.machine.tree.object(id) {
            Some(Object::Data(Value::Uninit)) => Ok(Value::Name(id)),
            Some(Object::Data(_)) => self.value(Operand::At(Place::node(id))),
            _ => self.element_named(id),
        }
    }

    /// Puts the values of names into a package, and into those within. `left`
    /// and `around` are those of [`Self::outlive`].
    pub fn with_names(&mut self, value: Value, left: usize, around: usize) -> Result<Value, Why> {
        let left = left.checked_sub(1).ok_or(Why::TooDeep)?;
        match self.value_named(value)? {
            Value::Package(mut elements) => {
                self.weigh(size_of_val(elements.as_slice()))?;
                let mut grown = 0;
                for element in &mut elements {
                    if let Value::Package(_) | Value::Name(_) | Value::Unresolved(_) | Value::Reference(_) = element {
                        *element = self.with_names(mem::take(element), left, around + grown)?;
                        grown = self.grown(around, grown + element.bytes())?;
                    }
                }
                let package = Value::Package(elements);
                self.machine.rules().fits(package.bytes())?;
                Ok(package)
            }
            // A value that only the reference has can be a part of a package.
            Value::Reference(mut place) => {
                if let Root::Own(value) = place.root {
                    place.root = Root::Own(self.with_names(value, left, around)?);
                }
                Ok(Value::Reference(place))
            }
            other => Ok(other),
        }
    }

    /// Looks for the names in a package that a table has made. One that leads
    /// nowhere yet is looked for again whenever it is used.
    pub fn settle_package(&mut self, id: NodeId) {
        fn names(value: &Value) -> usize {
            match value {
                Value::Package(elements) => elements.iter().map(names).sum(),
                Value::Unresolved(_) => 1,
                _ => 0,
            }
        }
        fn look_for(tree: &Namespace, value: &mut Value) {
            match value {
                Value::Package(elements) => elements.iter_mut().for_each(|element| look_for(tree, element)),
                Value::Unresolved(name) => {
                    if let Some(id) = tree.find(name.scope, &name.path) {
                        *value = Value::Name(id);
                    }
                }
                _ => {}
            }
        }
        let Some(Object::Data(value)) = self.machine.tree.object_mut(id) else { return };
        let count = names(value);
        if count == 0 {
            return;
        }
        let mut package = mem::take(value);
        let before = package.bytes();
        // Without a step left they stay as they are, which does no harm.
        if self.step(count).is_ok() {
            look_for(&self.machine.tree, &mut package);
        }
        let after = package.bytes();
        if let Some(Object::Data(value)) = self.machine.tree.object_mut(id) {
            *value = package;
        }
        self.machine.tree.value_changed(before, after);
    }

    // Writing.

    /// Puts a value where a result goes.
    pub fn store(&mut self, value: Value, target: Operand, way: Way) -> Result<(), Why> {
        let place = match target {
            Operand::Nowhere => return Ok(()),
            Operand::At(place) => place,
            Operand::Here(Value::Reference(place)) => *place,
            Operand::Here(Value::Name(id)) => Place::node(id),
            // Old tables write a constant where they want no result.
            Operand::Here(Value::Integer(_)) => return Ok(()),
            Operand::Here(other) => return Err(Why::WrongKind { wanted: "a place for a result", found: other.words() }),
            Operand::Name(path) => return Err(Why::NotFound(path)),
            Operand::Missing => return Err(Why::Gone),
        };
        self.put(place, value, way)
    }

    fn put(&mut self, mut place: Place, value: Value, mut way: Way) -> Result<(), Why> {
        for _ in 0..FOLLOWED {
            match place.root {
                Root::Debug => {
                    self.say(&value);
                    return Ok(());
                }
                Root::Own(_) => {
                    self.remark(format_args!("a result goes into a value that nobody has"));
                    return Ok(());
                }
                _ if !place.path.is_empty() => return self.put_inside(place, value),
                Root::Node(id) => return self.put_into_object(id, value, way),
                Root::Slot { run, slot } => {
                    // An argument that is a reference to a whole object stands
                    // for that object. A local does not, nor does an argument
                    // with a reference to a part of something.
                    if usize::from(slot) >= FIRST_ARGUMENT
                        && let Slot::Holds(Value::Reference(to)) = self.slot(run, slot)?
                        && to.path.is_empty()
                        && matches!(to.root, Root::Node(_) | Root::Slot { .. })
                    {
                        place = (**to).clone();
                        if way != Way::AsItIs {
                            way = Way::Behind;
                        }
                        continue;
                    }
                    return self.set_slot(run, slot, Slot::Holds(value));
                }
            }
        }
        Err(Why::TooDeep)
    }

    /// Changes an element of a package, or a byte of a buffer or a text.
    fn put_inside(&mut self, place: Place, value: Value) -> Result<(), Why> {
        let Place { root, mut path } = self.canonical(place);
        let Some(last) = path.pop() else { return Err(Why::Gone) };
        let around = Place { root, path };
        let is_package = match self.look(&around)? {
            Seen::Data(Value::Package(_)) => true,
            Seen::Data(Value::Buffer(_) | Value::Text(_)) => false,
            _ => return Err(Why::Gone),
        };
        let Place { root, mut path } = around;
        if !is_package {
            let operand = self.data(Operand::Here(value))?;
            let byte = match self.see(&operand)? {
                Value::Integer(number) => *number as u8,
                // Of more than a number the first byte goes in.
                Value::Buffer(bytes) | Value::Text(bytes) => bytes.first().copied().unwrap_or(0),
                other => return Err(Why::WrongKind { wanted: "a number", found: other.words() }),
            };
            if let Value::Buffer(bytes) | Value::Text(bytes) = self.reach(&root, &path)? {
                let length = bytes.len();
                *bytes.get_mut(last as usize).ok_or(Why::BeyondEnd { index: u64::from(last), length })? = byte;
            }
            return Ok(());
        }
        path.push(last);
        if path.len() + value.nesting() > NESTING {
            return Err(Why::TooDeep);
        }
        let (before, after) = (self.reach(&root, &path)?.bytes(), value.bytes());
        if after > before {
            self.has_room(after - before)?;
            let whole = self.reach(&root, &[])?.bytes();
            self.weigh(whole)?;
            self.machine.rules().fits(whole - before + after)?;
        }
        *self.reach(&root, &path)? = value;
        match root {
            Root::Node(_) => self.machine.tree.value_changed(before, after),
            _ => self.value_changed(before, after),
        }
        Ok(())
    }

    /// Changes the value of a named object.
    fn put_into_object(&mut self, id: NodeId, value: Value, way: Way) -> Result<(), Why> {
        enum Becomes {
            Same,
            Integer,
            Text,
            Buffer(usize),
            Package,
        }
        let becomes = match self.machine.tree.object(id).ok_or(Why::Gone)? {
            Object::Data(old @ (Value::Integer(_) | Value::Text(_) | Value::Buffer(_) | Value::Package(_)))
                if way == Way::Behind && matches!(old, Value::Package(_)) != matches!(value, Value::Package(_)) =>
            {
                let wanted = if let Value::Package(_) = old { "a package" } else { "a number, a text or a buffer" };
                return Err(Why::WrongKind { wanted, found: value.words() });
            }
            Object::Data(old) if way == Way::Converted || way == Way::OfItsKind && mem::discriminant(old) == mem::discriminant(&value) => match old {
                Value::Integer(_) => Becomes::Integer,
                Value::Text(_) => Becomes::Text,
                Value::Buffer(old) => Becomes::Buffer(old.len()),
                Value::Package(_) => Becomes::Package,
                Value::Uninit | Value::Name(_) | Value::Unresolved(_) | Value::Reference(_) => Becomes::Same,
            },
            Object::Data(_) => Becomes::Same,
            Object::BufferField { .. } | Object::Field => return self.write_field(id, value),
            _ => {
                let found = self.machine.tree.kind(id).map_or("nothing", Kind::words);
                return Err(Why::WrongKind { wanted: "a place for a value", found });
            }
        };
        if let Becomes::Same = becomes {
            let value = self.answer_of(Operand::Here(value))?;
            return self.set_node(id, value);
        }
        let operand = self.data(Operand::Here(value))?;
        self.weigh(operand_weight(self.see(&operand)?))?;
        let rules = self.machine.rules();
        let value = self.see(&operand)?;
        let value = match becomes {
            Becomes::Integer => Value::Integer(rules.integer(value, false)?),
            Becomes::Text => Value::Text(rules.text(value, Style::Plain)?),
            Becomes::Buffer(length) => {
                // A buffer keeps its length: what is missing becomes 0, what
                // is too much is left out. Only an empty one takes any.
                let mut bytes = rules.buffer(value)?;
                if length > 0 {
                    bytes.truncate(length);
                    bytes.try_reserve_exact(length - bytes.len()).map_err(|_| Why::OutOfMemory)?;
                    bytes.resize(length, 0);
                }
                Value::Buffer(bytes)
            }
            Becomes::Package | Becomes::Same => match value {
                Value::Package(_) => value.copy()?,
                other => return Err(Why::WrongKind { wanted: "a package", found: other.words() }),
            },
        };
        self.set_node(id, value)
    }

    fn set_node(&mut self, id: NodeId, value: Value) -> Result<(), Why> {
        self.machine.rules().fits(value.bytes())?;
        self.has_room(value.bytes())?;
        self.machine.tree.replace(id, Object::Data(value));
        Ok(())
    }

    // Fields.

    /// The value of a field: a number if it fits into one and is meant as one,
    /// else a buffer.
    fn read_field(&mut self, id: NodeId) -> Result<Value, Why> {
        let (bytes, is_buffer) = match self.machine.tree.object(id) {
            Some(Object::BufferField { place, bit, bits, is_buffer }) => match self.look(place)? {
                Seen::Data(Value::Buffer(bytes)) => {
                    let beyond = Why::BeyondEnd { index: u64::from(bit.saturating_add(*bits).div_ceil(8)), length: bytes.len() };
                    (read_bits(bytes, *bit, *bits).ok_or(beyond)?, *is_buffer)
                }
                _ => return Err(Why::Gone),
            },
            Some(Object::Field) => return Err(Why::Unsupported("a field of a region")),
            _ => return Err(Why::Gone),
        };
        self.weigh(bytes.len())?;
        if !is_buffer && bytes.len() <= self.machine.rules().width() {
            return Ok(Value::Integer(little_endian(&bytes)));
        }
        Ok(Value::Buffer(bytes))
    }

    fn write_field(&mut self, id: NodeId, value: Value) -> Result<(), Why> {
        let operand = self.data(Operand::Here(value))?;
        let source = self.machine.rules().buffer(self.see(&operand)?)?;
        self.weigh(source.len())?;
        let (place, bit, bits) = match self.machine.tree.object_mut(id) {
            Some(Object::BufferField { place, bit, bits, .. }) => {
                if let Root::Own(Value::Buffer(bytes)) = &mut place.root {
                    return write_bits(bytes, *bit, *bits, &source).ok_or(Why::Gone);
                }
                (place.clone(), *bit, *bits)
            }
            Some(Object::Field) => return Err(Why::Unsupported("a field of a region")),
            _ => return Err(Why::Gone),
        };
        let place = self.canonical(place);
        let Value::Buffer(bytes) = self.reach(&place.root, &place.path)? else { return Err(Why::Gone) };
        let beyond = Why::BeyondEnd { index: u64::from(bit.saturating_add(bits).div_ceil(8)), length: bytes.len() };
        write_bits(bytes, bit, bits, &source).ok_or(beyond)
    }

    /// A field of the buffer that is given, over `bits` bits from `bit` on.
    pub fn buffer_field(&mut self, source: Operand, bit: u64, bits: u64, is_buffer: bool) -> Result<Object, Why> {
        let mut source = self.data(source)?;
        if !matches!(self.see(&source)?, Value::Buffer(_)) {
            // A number or a text has one made of it, and the field is in that.
            self.weigh(operand_weight(self.see(&source)?))?;
            source = Operand::Here(Value::Buffer(self.machine.rules().buffer(self.see(&source)?)?));
        }
        let length = operand_weight(self.see(&source)?);
        if bits == 0 {
            return Err(Why::BadValue("a field without any bits"));
        }
        let end = bit.checked_add(bits).filter(|&end| end <= length as u64 * 8);
        let end = end.ok_or(Why::BeyondEnd { index: bit.saturating_add(bits).div_ceil(8), length })?;
        let (Ok(bit), Ok(_)) = (u32::try_from(bit), u32::try_from(end)) else { return Err(Why::TooLarge) };
        let place = match source {
            Operand::At(place) => place,
            Operand::Here(value) => Place { root: Root::Own(value), path: Vec::new() },
            _ => return Err(Why::NoValue),
        };
        Ok(Object::BufferField { place, bit, bits: bits as u32, is_buffer })
    }

    /// The place of one element of a package, or of one byte of a buffer or a
    /// text.
    pub fn part_of(&mut self, whole: Operand, index: u64) -> Result<Place, Why> {
        let whole = self.data(whole)?;
        let length = match self.see(&whole)? {
            Value::Package(elements) => elements.len(),
            Value::Buffer(bytes) | Value::Text(bytes) => bytes.len(),
            other => return Err(Why::WrongKind { wanted: "a buffer, a text or a package", found: other.words() }),
        };
        let at = usize::try_from(index).ok().filter(|&at| at < length).ok_or(Why::BeyondEnd { index, length })?;
        let place = match whole {
            Operand::At(mut place) => {
                place.path.push(u32::try_from(at).map_err(|_| Why::TooLarge)?);
                return Ok(place);
            }
            Operand::Here(Value::Package(mut elements)) => elements.swap_remove(at),
            Operand::Here(Value::Buffer(bytes) | Value::Text(bytes)) => Value::Integer(u64::from(bytes[at])),
            _ => return Err(Why::NoValue),
        };
        Ok(Place { root: Root::Own(place), path: Vec::new() })
    }

    /// What a reference leads to, or the object a text names.
    pub fn follow(&mut self, operand: Operand) -> Result<Operand, Why> {
        let operand = self.settle(operand)?;
        let next = match self.see(&operand)? {
            Value::Reference(place) => lead_to(place.copy()?),
            Value::Text(text) => {
                let path = core::str::from_utf8(text).ok().and_then(crate::name::Path::parse).ok_or(Why::BadName)?;
                match self.find(&path) {
                    Some(id) => Operand::At(Place::node(id)),
                    None => return Err(Why::NotFound(path)),
                }
            }
            other => return Err(Why::WrongKind { wanted: "a reference", found: other.words() }),
        };
        if let Operand::At(place) = &next {
            // Nothing is gained by finding out later that it is gone.
            self.look(place)?;
        }
        self.weigh(match &next {
            Operand::Here(value) => value.bytes(),
            _ => 0,
        })?;
        Ok(next)
    }
}

/// What is where a reference leads to.
fn lead_to(place: Place) -> Operand {
    match place.root {
        // Its way is always empty: the part was taken out when it was made.
        Root::Own(value) => Operand::Here(value),
        root => Operand::At(Place { root, path: place.path }),
    }
}

/// What it costs to go through a value from one end to the other.
pub(crate) fn operand_weight(value: &Value) -> usize {
    match value {
        Value::Text(bytes) | Value::Buffer(bytes) => bytes.len(),
        Value::Package(elements) => size_of_val(elements.as_slice()),
        _ => 0,
    }
}

/// The bytes of a buffer as a table describes it: so many, the first of them
/// given.
pub(crate) fn filled(length: usize, given: &[u8]) -> Result<Value, Why> {
    let mut bytes = copy_of(given)?;
    bytes.try_reserve_exact(length.saturating_sub(given.len())).map_err(|_| Why::OutOfMemory)?;
    bytes.resize(length.max(given.len()), 0);
    Ok(Value::Buffer(bytes))
}
