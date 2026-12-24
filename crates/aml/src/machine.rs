//! What the tables describe, and the questions that can be asked about it.

use alloc::borrow::Cow;
use alloc::collections::BTreeSet;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::code::HEADER;
use crate::error::{Error, Why};
use crate::host::Host;
use crate::name::{Path, Seg, eisa_text};
use crate::namespace::{Body, Kind, Namespace, NodeId, Object, ROOT};
use crate::run::Run;
use crate::start::Spaces;
use crate::value::{Rules, Value};

/// How far a table can go. A real one stays far below all of this.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Steps of one evaluation, or of loading one table. An operation is about
    /// one step for each thing it takes; large values cost more.
    pub steps: u32,
    /// How many things may be begun and not finished: calls, blocks, and
    /// operations that wait for the value of another.
    pub depth: usize,
    /// The size of a single object with everything in it.
    pub object_bytes: usize,
    /// What all tables together may hold in memory, with what a method that
    /// is running needs for itself.
    pub memory_bytes: usize,
    /// How long one evaluation takes, with what it sleeps.
    pub time_ms: u64,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits { steps: 4_000_000, depth: 512, object_bytes: 1 << 20, memory_bytes: 16 << 20, time_ms: 10_000 }
    }
}

/// What came of loading a table.
#[derive(Debug, Default)]
pub struct Loaded {
    /// How many objects it has added to the tree.
    pub objects: u32,
    /// What was passed over because it is wrong, the first ones of it. If one
    /// was the end of the whole table, it is the last one here.
    pub faults: Vec<Error>,
    /// How many more there were.
    pub more_faults: u32,
}

/// When an event of the firmware counts as raised.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    /// For as long as its line is on: `_Lxx`.
    Level,
    /// The moment it goes on: `_Exx`.
    Edge,
}

/// The names a device goes by.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ids {
    /// Its own: `_HID`.
    pub own: Option<String>,
    /// Those of what it can be used as: `_CID`.
    pub compatible: Vec<String>,
}

impl Ids {
    pub fn has(&self, id: &str) -> bool {
        self.own.iter().chain(&self.compatible).any(|own| own == id)
    }
}

pub(crate) struct Table {
    pub name: String,
    pub code: Cow<'static, [u8]>,
}

/// Lines for the log about what was forgiven. A method is run again and
/// again, for the battery twice a minute, so each place gets one line.
#[derive(Default)]
pub(crate) struct Remarks {
    places: BTreeSet<(u16, u32)>,
    lines: Vec<String>,
}

impl Remarks {
    /// More places than this are not told apart, and nobody would read them.
    const MOST: usize = 256;

    /// Whether this place is to get a line, which it then has to be given.
    pub fn wants(&mut self, table: u16, offset: u32) -> bool {
        self.places.len() < Self::MOST && self.places.insert((table, offset))
    }

    pub fn add(&mut self, line: String) {
        self.lines.push(line);
    }
}

/// The interpreter with everything the tables have told it.
///
/// It does one thing at a time: a method that is running has it for itself.
pub struct Machine {
    pub(crate) tree: Namespace,
    pub(crate) tables: Vec<Table>,
    /// The bytes of those tables that are a copy of their own.
    copied_tables: usize,
    pub(crate) limits: Limits,
    pub(crate) wide: bool,
    pub(crate) remarks: Remarks,
    /// How many methods have been run: each run has its number.
    pub(crate) runs: u64,
    /// `\_GL`, the mutex that the firmware shares with the system.
    pub(crate) global_lock: NodeId,
    /// What the tables have said about devices, and nobody has asked for yet.
    notifications: Vec<(NodeId, u32)>,
    pub(crate) spaces: Spaces,
    /// What the run before had not given back, which must be nothing.
    #[cfg(test)]
    pub(crate) left_over: usize,
}

impl Machine {
    /// A machine that knows no table yet, only the names every table counts
    /// on. The revision of the DSDT decides how wide numbers are, in all other
    /// tables too: 32 bits with 1, else 64.
    pub fn new(revision_of_dsdt: u8, limits: Limits) -> Machine {
        let mut machine = Machine {
            tree: Namespace::new(),
            tables: Vec::new(),
            copied_tables: 0,
            limits,
            wide: revision_of_dsdt >= 2,
            remarks: Remarks::default(),
            runs: 0,
            global_lock: ROOT,
            notifications: Vec::new(),
            spaces: Spaces::default(),
            #[cfg(test)]
            left_over: 0,
        };
        // What the firmware is told about the system it runs under. Tables are
        // tried with Windows and go wrong with other answers, so every other
        // system gives these too.
        let system = Value::Text(b"Microsoft Windows NT".to_vec());
        let known = [
            (*b"_GPE", Object::Scope),
            (*b"_PR_", Object::Scope),
            (*b"_SB_", Object::Scope),
            (*b"_SI_", Object::Scope),
            (*b"_TZ_", Object::Scope),
            (*b"_GL_", Object::Mutex),
            (*b"_OS_", Object::Data(system)),
            (*b"_REV", Object::Data(Value::Integer(2))),
            (*b"_OSI", Object::Method { arguments: 1, body: Body::KnowsSystem }),
        ];
        for (letters, object) in known {
            let path = Path { start: crate::Start::Root, segs: alloc::vec![Seg(letters)] };
            // The tree is empty, so there is nothing these could collide with.
            let _ = machine.tree.insert(ROOT, &path, object);
        }
        if let Some(lock) = machine.tree.child(ROOT, Seg(*b"_GL_")) {
            machine.global_lock = lock;
        }
        machine
    }

    pub(crate) fn rules(&self) -> Rules {
        Rules { wide: self.wide, object_bytes: self.limits.object_bytes }
    }

    /// The memory that the tables hold: the tree, and the tables that are not
    /// lying in memory anyway.
    pub fn held_bytes(&self) -> usize {
        self.tree.bytes() + self.copied_tables
    }

    /// Gives every evaluation from here on so much time, and says how much each
    /// had before ([`Limits::time_ms`]). For whoever cannot wait as long as others.
    pub fn limit_time(&mut self, time_ms: u64) -> u64 {
        core::mem::replace(&mut self.limits.time_ms, time_ms)
    }

    /// Reads a table: everything it describes is added to the tree. `name` is
    /// for the log ("SSDT 2"), `body` what follows the header of 36 bytes.
    ///
    /// What is wrong in it is passed over and stands in the answer; an error
    /// means that the table was not begun at all.
    pub fn load(&mut self, host: &mut dyn Host, name: &str, body: impl Into<Cow<'static, [u8]>>) -> Result<Loaded, Error> {
        let (number, end) = self.add_table(name.to_string(), body.into())?;
        let loaded = Run::new(self, host).load(number, end);
        self.tables_came(host);
        Ok(loaded)
    }

    /// Keeps the bytes of a table, and gives its number and its length.
    pub(crate) fn add_table(&mut self, name: String, code: Cow<'static, [u8]>) -> Result<(u16, u32), Why> {
        let number = u16::try_from(self.tables.len()).map_err(|_| Why::TooManyTables)?;
        let end = u32::try_from(code.len()).ok().filter(|end| end.checked_add(HEADER).is_some()).ok_or(Why::TooLarge)?;
        if let Cow::Owned(copy) = &code {
            if self.held_bytes().saturating_add(copy.len()) > self.limits.memory_bytes {
                return Err(Why::OutOfMemory);
            }
            self.copied_tables += copy.len();
        }
        self.tables.push(Table { name, code });
        Ok((number, end))
    }

    /// Asks for the value of an object, or runs a method. A method gets the
    /// arguments, seven at most; what it takes and does not get counts as 0.
    ///
    /// A package in the answer has the values of the names that stand in it.
    /// Names of things without a value, such as devices, stay
    /// [`Value::Name`]; one that leads nowhere stays [`Value::Unresolved`].
    pub fn evaluate(&mut self, host: &mut dyn Host, path: &str, arguments: &[Value]) -> Result<Value, Error> {
        let path = Path::parse(path).ok_or(Why::BadName)?;
        let id = self.tree.find(ROOT, &path).ok_or(Why::NotFound(path))?;
        self.evaluate_object(host, id, arguments)
    }

    /// The same for something directly below an object, such as `_STA` of a
    /// device. `None` if there is no such thing, which is the rule for most.
    pub fn evaluate_at(&mut self, host: &mut dyn Host, node: NodeId, name: &str, arguments: &[Value]) -> Result<Option<Value>, Error> {
        let Some(id) = self.child(node, name) else { return Ok(None) };
        self.evaluate_object(host, id, arguments).map(Some)
    }

    fn evaluate_object(&mut self, host: &mut dyn Host, id: NodeId, arguments: &[Value]) -> Result<Value, Error> {
        let tables = self.tables.len();
        let answer = Run::new(self, host).evaluate(id, arguments);
        if self.tables.len() > tables {
            self.tables_came(host);
        }
        answer
    }

    /// The object of this name, counted from the root.
    pub fn find(&self, path: &str) -> Option<NodeId> {
        self.tree.find(ROOT, &Path::parse(path)?)
    }

    /// The object that a name means where another object uses it, for instance
    /// the controller that a resource names.
    pub fn find_from(&self, node: NodeId, path: &Path) -> Option<NodeId> {
        self.tree.find(node, path)
    }

    /// What is directly below an object under this name.
    pub fn child(&self, node: NodeId, name: &str) -> Option<NodeId> {
        self.tree.child(node, Seg::parse(name)?)
    }

    /// Everything directly below an object, by name.
    pub fn children(&self, node: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        self.tree.children(node).map(|(_, id)| id)
    }

    pub fn parent(&self, node: NodeId) -> Option<NodeId> {
        self.tree.parent(node)
    }

    /// What an object is; `None` if it is gone.
    pub fn kind(&self, node: NodeId) -> Option<Kind> {
        self.tree.kind(node)
    }

    /// The way to an object, as the log shows it.
    pub fn path(&self, node: NodeId) -> Path {
        self.tree.path(node)
    }

    /// How many objects there are, with the few that are always there.
    pub fn objects(&self) -> usize {
        self.tree.all().count()
    }

    /// All devices, thermal zones and processors, in the order the tables
    /// describe them.
    pub fn devices(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.tree.all().filter(|&id| matches!(self.kind(id), Some(Kind::Device | Kind::ThermalZone | Kind::Processor { .. })))
    }

    /// Whether a device is there and works: the bits of `_STA`, 0 being "is
    /// there", 1 "is switched on", 2 "is to be shown", 3 "works", 4 "has a
    /// battery in it". Without `_STA` it is there. If `_STA` fails, nobody
    /// knows, and what nobody knows is better left alone.
    pub fn status(&mut self, host: &mut dyn Host, node: NodeId) -> u32 {
        self.evaluate_at(host, node, "_STA", &[]).map_or(0, |status| self.status_of(status))
    }

    /// What `_STA` has answered, as a number.
    pub(crate) fn status_of(&self, status: Option<Value>) -> u32 {
        match status {
            None => 0xf,
            // Some answer with a text or a buffer, and mean the number in it.
            Some(value) => self.rules().integer(&value, true).unwrap_or(0) as u32,
        }
    }

    /// The names a device goes by, written like `PNP0C0A` whichever way the
    /// table keeps them.
    pub fn ids(&mut self, host: &mut dyn Host, node: NodeId) -> Ids {
        let own = self.evaluate_at(host, node, "_HID", &[]).ok().flatten();
        let compatible = self.evaluate_at(host, node, "_CID", &[]).ok().flatten();
        Ids { own: own.as_ref().and_then(id_text), compatible: compatible.as_ref().map(ids_in).unwrap_or_default() }
    }

    /// The events that the firmware has a method for, by their number.
    pub fn event_methods(&self) -> Vec<(u16, Trigger)> {
        let events = self.tree.child(ROOT, Seg(*b"_GPE"));
        let mut found: Vec<(u16, Trigger)> = events
            .into_iter()
            .flat_map(|events| self.tree.children(events))
            .filter(|&(_, id)| matches!(self.kind(id), Some(Kind::Method { .. })))
            .filter_map(|(Seg(letters), _)| {
                let trigger = match letters[..2] {
                    [b'_', b'L'] => Trigger::Level,
                    [b'_', b'E'] => Trigger::Edge,
                    _ => return None,
                };
                let digit = |letter: u8| char::from(letter).to_digit(16);
                Some(((digit(letters[2])? << 4 | digit(letters[3])?) as u16, trigger))
            })
            .collect();
        found.sort_by_key(|&(number, _)| number);
        found
    }

    /// Keeps what a table says about a device; `false` if nobody has asked
    /// for so long that there is no room for more.
    pub(crate) fn notify(&mut self, id: NodeId, value: u32) -> bool {
        const MOST: usize = 256;
        let room = self.notifications.len() < MOST;
        if room {
            self.notifications.push((id, value));
        }
        room
    }

    /// What the tables have said about their devices since the last call, in
    /// its order: "the battery has changed" is 0x80 for a battery. What the
    /// numbers mean depends on the device.
    pub fn take_notifications(&mut self) -> Vec<(NodeId, u32)> {
        let mut notifications = core::mem::take(&mut self.notifications);
        // A method can have made the device itself, and then it is gone.
        notifications.retain(|&(id, _)| self.kind(id).is_some());
        notifications
    }

    /// Whether there is something to be taken with [`Machine::take_notifications`].
    pub fn has_notifications(&self) -> bool {
        !self.notifications.is_empty()
    }

    /// Lines for the log about what was forgiven since the last call.
    pub fn take_remarks(&mut self) -> Vec<String> {
        core::mem::take(&mut self.remarks.lines)
    }
}

/// All ids in a value: one, or a package of them.
pub(crate) fn ids_in(ids: &Value) -> Vec<String> {
    match ids {
        Value::Package(ids) => ids.iter().filter_map(id_text).collect(),
        id => id_text(id).into_iter().collect(),
    }
}

/// An id as text. Some tables put a `*` before it or write it in small
/// letters; what cannot be shown makes it no id.
fn id_text(id: &Value) -> Option<String> {
    match id {
        &Value::Integer(number) => Some(eisa_text(number as u32)),
        Value::Text(text) => {
            let text = text.strip_prefix(b"*").unwrap_or(text);
            let good = !text.is_empty() && text.len() <= 32 && text.iter().all(u8::is_ascii_graphic);
            good.then(|| text.iter().map(|&letter| char::from(letter.to_ascii_uppercase())).collect())
        }
        _ => None,
    }
}
