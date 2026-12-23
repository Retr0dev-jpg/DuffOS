//! Everything that stands alone: the descriptions of things, which make a new
//! object in the tree, and the few statements without a value.

use crate::code::{Op, op};
use crate::error::Why;
use crate::field;
use crate::name::Path;
use crate::namespace::{Body, Kind, Namespace, NodeId, Object};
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
                if op.code == op::REGION {
                    self.pop_integer()?;
                }
                let path = self.pop_name()?;
                self.create(&path, Object::Region)?;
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
            op::NOTIFY | op::RELEASE | op::UNLOAD => return Err(Why::Unsupported(op.name)),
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
        match self.machine.tree.insert(scope, path, object.clone()) {
            Ok(id) => {
                self.has_made(id);
                Ok(id)
            }
            // In a loop a method comes by the same description twice. The
            // object is its own, so it can have it anew.
            Err(Why::Exists(path)) if made_here > 0 => {
                self.weigh(made_here * size_of::<NodeId>())?;
                let old = self.machine.tree.standing_at(scope, &path);
                let own = self.frames.last().and_then(|frame| frame.made.iter().position(|&made| Some(made) == old));
                let (Some(old), Some(own)) = (old, own) else { return Err(Why::Exists(path)) };
                self.remark(format_args!("{path} is made a second time by the same method, and is made anew"));
                self.machine.tree.remove(old);
                let id = self.machine.tree.insert(scope, &path, object)?;
                if let Some(made) = self.frame()?.made.get_mut(own) {
                    *made = id;
                }
                Ok(id)
            }
            Err(why) => Err(why),
        }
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

    /// Adds the fields of a region. Those before a fault in the list are
    /// there.
    fn create_fields(&mut self, op: &Op, part: Part) -> Result<(), Why> {
        self.pop_integer()?;
        if op.code == op::BANK_FIELD {
            self.pop_integer()?;
        }
        // What it is a field of: a region, or the fields that lead to one.
        for _ in 0..if op.code == op::FIELD { 1 } else { 2 } {
            let path = self.pop_name()?;
            if self.find(&path).is_none() {
                return Err(Why::NotFound(path));
            }
        }
        self.weigh(4 * (part.end - part.body.min(part.end)) as usize)?;
        let depth = self.machine.limits.depth;
        let frame = self.frames.last().ok_or(Why::Gone)?;
        let table = self.machine.tables.get(usize::from(frame.table)).ok_or(Why::Gone)?;
        let (names, whole) = field::names(&table.code, part.body, part.end, depth);
        for seg in names {
            self.create(&Path { start: crate::Start::Here, segs: alloc::vec![seg] }, Object::Field)?;
        }
        whole
    }
}
