//! Everything that stands alone: the descriptions of things, which make a new
//! object in the tree, and the few statements without a value.

use crate::code::{Op, op};
use crate::error::Why;
use crate::field::{self, Field, Manner, Within};
use crate::name::Path;
use crate::namespace::{Body, Kind, Namespace, NodeId, Object};
use crate::regions::{Area, MOST_BEHIND, Region};
use crate::run::{Part, Run, Then};

impl Run<'_> {
    /// Carries out an operation without a value that has all it takes.
    pub fn define(&mut self, op: &Op, part: Part) -> Result<(), Why> {
        match op.code {
            op::NAME => {
                let value = self.pop_value()?;
                let path = self.pop_name()?;
                self.create(&path, Object::Data(value))?;
            }
            op::ALIAS => {
                let path = self.pop_name()?;
                let source = self.pop_name()?;
                match self.find(&source) {
                    Some(id) => drop(self.create(&path, Object::Alias(id))?),
                    None => self.remark(format_args!("{path} was to be another name for {source}, which names nothing")),
                }
            }
            op::METHOD => {
                let flags = self.pop_integer()?;
                let path = self.pop_name()?;
                let table = self.frame()?.table;
                // The other flags say whether two may run it at once, and here
                // never do two run anything at once.
                let body = Body::Code { table, start: part.body, end: part.end };
                self.create(&path, Object::Method { arguments: (flags & 7) as u8, body })?;
            }

            op::SCOPE => {
                let path = self.pop_name()?;
                let Some(id) = self.find(&path) else { return Err(Why::NotFound(path)) };
                match self.machine.tree.kind(id) {
                    Some(Kind::Scope | Kind::Device | Kind::ThermalZone | Kind::Processor { .. } | Kind::PowerResource { .. }) => {}
                    // Older tables put things below a plain value.
                    Some(Kind::Data) => self.remark(format_args!("{path} is a value, and is used as a scope")),
                    kind => return Err(Why::WrongKind { wanted: "a scope", found: kind.map_or("nothing", Kind::words) }),
                }
                self.go_into(id, part)?;
            }
            op::DEVICE => self.create_scope(Object::Device, part)?,
            op::THERMAL_ZONE => self.create_scope(Object::ThermalZone, part)?,
            op::PROCESSOR => {
                // How many ports there are is always 6 or 0, with no port.
                self.pop_integer()?;
                let port = self.pop_integer()? as u32;
                let id = self.pop_integer()? as u8;
                self.create_scope(Object::Processor { id, port }, part)?;
            }
            op::POWER_RESOURCE => {
                let order = self.pop_integer()? as u16;
                let level = self.pop_integer()? as u8;
                self.create_scope(Object::PowerResource { level, order }, part)?;
            }

            op::MUTEX => {
                self.pop_integer()?;
                let path = self.pop_name()?;
                self.create(&path, Object::Mutex)?;
            }
            op::EVENT => {
                let path = self.pop_name()?;
                self.create(&path, Object::Event(0))?;
            }
            op::REGION | op::DATA_REGION => {
                self.create_region(op.code == op::DATA_REGION)?;
            }
            op::FIELD | op::INDEX_FIELD | op::BANK_FIELD => self.create_fields(op, part)?,
            op::CREATE_FIELD => {
                let path = self.pop_name()?;
                let bits = self.pop_integer()?;
                let bit = self.pop_integer()?;
                self.create_buffer_field(&path, bit, bits, true)?;
            }
            op::CREATE_BIT_FIELD | op::CREATE_BYTE_FIELD | op::CREATE_WORD_FIELD | op::CREATE_DWORD_FIELD | op::CREATE_QWORD_FIELD => {
                let path = self.pop_name()?;
                let index = self.pop_integer()?;
                // One of them counts bits and the others bytes.
                let (unit, bits) = match op.code {
                    op::CREATE_BIT_FIELD => (1, 1),
                    op::CREATE_BYTE_FIELD => (8, 8),
                    op::CREATE_WORD_FIELD => (8, 16),
                    op::CREATE_DWORD_FIELD => (8, 32),
                    _ => (8, 64),
                };
                self.create_buffer_field(&path, index.saturating_mul(unit), bits, false)?;
            }

            op::EXTERNAL => {
                // Says that another table has this name: for those who read
                // tables, not for those who run them.
                for _ in op.takes {
                    self.pop();
                }
            }
            op::SLEEP => {
                let ms = self.pop_integer()?;
                self.sleep(ms)?;
            }
            op::STALL => {
                let us = self.pop_integer()?;
                self.stall(us)?;
            }
            op::SIGNAL => {
                let event = self.pop();
                self.signal(event)?;
            }
            op::RESET => {
                let event = self.pop();
                self.reset(event)?;
            }
            op::FATAL => {
                let argument = self.pop_integer()?;
                let code = self.pop_integer()? as u32;
                let kind = self.pop_integer()? as u8;
                return Err(Why::Fatal { kind, code, argument });
            }
            op::NOTIFY => {
                let value = self.pop_integer()? as u32;
                let thing = self.pop();
                let id = self.object(thing)?;
                match self.machine.tree.kind(id) {
                    // `\_SB` counts as a device for everybody.
                    Some(Kind::Device | Kind::ThermalZone | Kind::Processor { .. } | Kind::Scope) => self.notify(id, value),
                    kind => return Err(Why::WrongKind { wanted: "a device", found: kind.map_or("nothing", Kind::words) }),
                }
            }
            op::RELEASE => {
                let mutex = self.pop();
                self.release(mutex)?;
            }
            // It went out of the specification, and other systems refuse it too.
            op::UNLOAD => return Err(Why::Unsupported(op.name)),
            // Everything else has a value.
            _ => return Err(Why::Unsupported(op.name)),
        }
        Ok(())
    }

    /// Adds an object to the tree. What a method makes goes when it ends.
    fn create(&mut self, path: &Path, object: Object) -> Result<NodeId, Why> {
        self.has_room(Namespace::cost(&object))?;
        self.step(path.segs.len() / 4)?;
        let frame = self.frames.last().ok_or(Why::Gone)?;
        let scope = frame.scope;
        let made_here = if frame.method.is_some() { frame.made.len() } else { 0 };
        // In a loop a method comes by the same description twice. The object
        // is its own, so it can have it anew.
        let mut again = None;
        if made_here > 0
            && let Some(old) = self.machine.tree.standing_at(scope, path)
        {
            self.weigh(made_here * size_of::<NodeId>())?;
            again = self.frame()?.made.iter().position(|&made| made == old);
            if again.is_some() {
                self.remark(format_args!("{path} is made a second time by the same method, and is made anew"));
                self.machine.tree.remove(old);
            }
        }
        let id = self.machine.tree.insert(scope, path, object)?;
        match again {
            Some(at) => self.frame()?.made[at] = id,
            None => self.has_made(id),
        }
        Ok(id)
    }

    /// Adds an object with others in it, and goes into it.
    fn create_scope(&mut self, object: Object, part: Part) -> Result<(), Why> {
        let path = self.pop_name()?;
        let id = self.create(&path, object)?;
        self.go_into(id, part)
    }

    fn go_into(&mut self, id: NodeId, part: Part) -> Result<(), Why> {
        let before = self.frame()?.scope;
        self.open(part, Then::Scope(before))?;
        self.frame()?.scope = id;
        Ok(())
    }

    fn create_buffer_field(&mut self, path: &Path, bit: u64, bits: u64, is_buffer: bool) -> Result<(), Why> {
        let source = self.pop();
        let field = self.buffer_field(source, bit, bits, is_buffer)?;
        self.create(path, field).map(|_| ())
    }

    /// Adds a region. `is_table` if it is one of the computer's tables, and
    /// not a part of a space.
    fn create_region(&mut self, is_table: bool) -> Result<(), Why> {
        let frame = self.frame()?;
        let (table, end, scope, in_method) = (frame.table, frame.at, frame.scope, frame.method.is_some());
        let area = if in_method {
            self.area_given(is_table)?
        } else {
            // Where the first of them stands.
            let mut at = 0;
            for _ in 0..if is_table { 3 } else { 2 } {
                at = self.pop_integer()? as u32;
            }
            Area::Later { table, at, end, scope }
        };
        let space = if is_table { None } else { Some(self.pop_integer()? as u8) };
        let path = self.pop_name()?;
        let id = self.create(&path, Object::Region(Region { space, area }))?;
        // It is worked out here if that is possible, with the values that
        // things have here. If not, a name in it may come further down, or in
        // another table: it is tried again when somebody needs the region.
        match self.settle_region(id) {
            Err(why) if why.ends_everything() => Err(why),
            _ => Ok(()),
        }
    }

    /// Finds what the fields of a list are to be a part of.
    fn part_named(&mut self, wanted: Kind) -> Result<NodeId, Why> {
        let path = self.pop_name()?;
        let Some(id) = self.find(&path) else { return Err(Why::NotFound(path)) };
        match self.machine.tree.kind(id) {
            Some(kind) if kind == wanted => Ok(id),
            kind => Err(Why::WrongKind { wanted: wanted.words(), found: kind.map_or("nothing", Kind::words) }),
        }
    }

    /// Adds the fields of a region. Those before a fault in the list are
    /// there.
    fn create_fields(&mut self, op: &Op, part: Part) -> Result<(), Why> {
        let manner = Manner::from_flags(self.pop_integer()? as u8)?;
        let (within, registers) = match op.code {
            op::FIELD => (Within::Region(self.part_named(Kind::Region)?), [None; 2]),
            op::INDEX_FIELD => {
                let data = self.part_named(Kind::Field)?;
                let index = self.part_named(Kind::Field)?;
                (Within::Index { index, data }, [Some(index), Some(data)])
            }
            _ => {
                let value = self.pop_integer()?;
                let bank = self.part_named(Kind::Field)?;
                let region = self.part_named(Kind::Region)?;
                (Within::Bank { region, bank, value }, [Some(bank), None])
            }
        };
        let mut behind = 0;
        for register in registers.into_iter().flatten() {
            behind = behind.max(1 + self.region_field(register)?.behind);
        }
        if behind > MOST_BEHIND {
            return Err(Why::TooDeep);
        }
        self.weigh(4 * (part.end - part.body.min(part.end)) as usize)?;
        let depth = self.machine.limits.depth;
        let frame = self.frames.last().ok_or(Why::Gone)?;
        let table = self.machine.tables.get(usize::from(frame.table)).ok_or(Why::Gone)?;
        let (fields, whole) = field::fields(&table.code, part.body, part.end, depth, manner.access);
        for listed in fields {
            let manner = Manner { access: listed.access, ..manner };
            let field = Field { within, bit: listed.bit, bits: listed.bits, manner, behind };
            self.create(&Path { start: crate::Start::Here, segs: alloc::vec![listed.seg] }, Object::Field(field))?;
        }
        whole
    }
}
