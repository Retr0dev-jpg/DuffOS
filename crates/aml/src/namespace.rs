//! The tree of everything the tables describe.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::error::Why;
use crate::field::Field;
use crate::name::{Path, Seg, Start};
use crate::regions::Region;
use crate::value::{Place, Value};

/// How far below the root a name can be. It bounds how long a search upwards
/// takes, and how long the way to an object can become in a line of the log.
const LEVELS: u32 = 255;

/// What an object of the tree costs in memory besides its value: itself, and
/// its line in the table of children.
const OBJECT_BYTES: usize = size_of::<Entry>() + 2 * size_of::<((u32, Seg), NodeId)>();

/// An object of the tree. It stays valid for as long as the object is there;
/// if a method made it, that is until the method ends, and after that it leads
/// to nothing instead of to whatever took its place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct NodeId {
    index: u32,
    /// How many objects were in this place before.
    turn: u32,
}

/// The root of the tree, `\`.
pub const ROOT: NodeId = NodeId { index: 0, turn: 0 };

/// What an object is, for those outside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Only a place other things are in.
    Scope,
    Device,
    ThermalZone,
    /// `port`: of the registers that tell the processor to sleep, 0 for none.
    Processor { id: u8, port: u32 },
    /// `level`: the deepest sleep in which it must stay on; `order`: which one
    /// is switched first.
    PowerResource { level: u8, order: u16 },
    Method { arguments: u8 },
    /// A value with a name.
    Data,
    /// Some bits of a buffer.
    BufferField,
    /// A part of memory, of the ports or of another space.
    Region,
    /// Some bits of a region.
    Field,
    Mutex,
    Event,
}

impl Kind {
    /// The words for it in an error.
    pub(crate) fn words(self) -> &'static str {
        match self {
            Kind::Scope => "a scope",
            Kind::Device => "a device",
            Kind::ThermalZone => "a thermal zone",
            Kind::Processor { .. } => "a processor",
            Kind::PowerResource { .. } => "a power resource",
            Kind::Method { .. } => "a method",
            Kind::Data => "a value",
            Kind::BufferField => "a field of a buffer",
            Kind::Region => "a region",
            Kind::Field => "a field of a region",
            Kind::Mutex => "a mutex",
            Kind::Event => "an event",
        }
    }
}

/// What a method consists of.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Body {
    /// These bytes of a table.
    Code { table: u16, start: u32, end: u32 },
    /// `_OSI`, which the tables expect to be there.
    KnowsSystem,
}

#[derive(Debug, Clone)]
pub(crate) enum Object {
    Scope,
    Device,
    ThermalZone,
    Processor { id: u8, port: u32 },
    PowerResource { level: u8, order: u16 },
    Method { arguments: u8, body: Body },
    Data(Value),
    /// The bits from `bit` on, `bits` of them, of the buffer at `place`. What
    /// `CreateField` has made is a buffer again when it is read, however short;
    /// all others are numbers.
    BufferField { place: Place, bit: u32, bits: u32, is_buffer: bool },
    Region(Region),
    Field(Field),
    Mutex,
    /// How often it was signalled without anybody having waited for it.
    Event(u32),
    /// Another name for an object, which is never an alias itself.
    Alias(NodeId),
}

impl Object {
    /// The memory it holds besides itself.
    fn bytes(&self) -> usize {
        match self {
            Object::Data(value) => value.bytes(),
            Object::BufferField { place, .. } => place.bytes(),
            _ => 0,
        }
    }
}

#[derive(Debug)]
struct Entry {
    turn: u32,
    /// Empty if the place is free.
    node: Option<Node>,
}

#[derive(Debug)]
struct Node {
    seg: Seg,
    parent: NodeId,
    /// How many levels below the root.
    level: u32,
    object: Object,
}

#[derive(Debug)]
pub(crate) struct Namespace {
    entries: Vec<Entry>,
    free: Vec<u32>,
    children: BTreeMap<(u32, Seg), NodeId>,
    /// The memory all of it takes, about.
    bytes: usize,
}

impl Namespace {
    /// A tree with nothing but its root.
    pub fn new() -> Namespace {
        let root = Node { seg: Seg(*b"____"), parent: ROOT, level: 0, object: Object::Scope };
        Namespace {
            entries: alloc::vec![Entry { turn: 0, node: Some(root) }],
            free: Vec::new(),
            children: BTreeMap::new(),
            bytes: OBJECT_BYTES,
        }
    }

    /// The memory the tree takes with all its values.
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// What a new object takes of it.
    pub fn cost(object: &Object) -> usize {
        OBJECT_BYTES + object.bytes()
    }

    /// Tells the tree that a value in it was changed in its place.
    pub fn value_changed(&mut self, before: usize, after: usize) {
        self.bytes = (self.bytes + after).saturating_sub(before);
    }

    fn node(&self, id: NodeId) -> Option<&Node> {
        let entry = self.entries.get(id.index as usize)?;
        entry.node.as_ref().filter(|_| entry.turn == id.turn)
    }

    pub fn object(&self, id: NodeId) -> Option<&Object> {
        self.node(id).map(|node| &node.object)
    }

    /// The object, to change what is in it. Whoever changes how much memory it
    /// holds says so with [`Self::value_changed`].
    pub fn object_mut(&mut self, id: NodeId) -> Option<&mut Object> {
        let entry = self.entries.get_mut(id.index as usize)?;
        entry.node.as_mut().filter(|_| entry.turn == id.turn).map(|node| &mut node.object)
    }

    /// Puts another object in the place of one, with the same name and the
    /// same things below it.
    pub fn replace(&mut self, id: NodeId, object: Object) {
        let after = object.bytes();
        if let Some(old) = self.object_mut(id) {
            let before = core::mem::replace(old, object).bytes();
            self.value_changed(before, after);
        }
    }

    pub fn kind(&self, id: NodeId) -> Option<Kind> {
        Some(match self.object(id)? {
            Object::Scope => Kind::Scope,
            Object::Device => Kind::Device,
            Object::ThermalZone => Kind::ThermalZone,
            &Object::Processor { id, port } => Kind::Processor { id, port },
            &Object::PowerResource { level, order } => Kind::PowerResource { level, order },
            &Object::Method { arguments, .. } => Kind::Method { arguments },
            Object::Data(_) => Kind::Data,
            Object::BufferField { .. } => Kind::BufferField,
            Object::Region(_) => Kind::Region,
            Object::Field(_) => Kind::Field,
            Object::Mutex => Kind::Mutex,
            Object::Event(_) => Kind::Event,
            // A search never ends at an alias but at what it stands for, and
            // that has a kind of its own.
            Object::Alias(_) => return None,
        })
    }

    /// The last part of its name.
    pub fn seg(&self, id: NodeId) -> Option<Seg> {
        self.node(id).map(|node| node.seg)
    }

    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.node(id).filter(|_| id != ROOT).map(|node| node.parent)
    }

    /// Everything directly below an object, by name; for an alias, what it
    /// stands for.
    pub fn children(&self, id: NodeId) -> impl Iterator<Item = (Seg, NodeId)> + '_ {
        self.below(id).filter_map(|(seg, child)| Some((seg, self.stands_for(child)?)))
    }

    fn below(&self, id: NodeId) -> impl Iterator<Item = (Seg, NodeId)> + '_ {
        // An object that is gone has no children, and must not be shown those
        // of the one that took its place.
        let known = self.node(id).is_some();
        let range = (id.index, Seg([0; 4]))..=(id.index, Seg([0xff; 4]));
        self.children.range(range).filter(move |_| known).map(|(&(_, seg), &child)| (seg, child))
    }

    /// Every object, in the order they were made.
    pub fn all(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.entries.iter().enumerate().filter(|(_, entry)| entry.node.is_some()).map(|(index, entry)| NodeId { index: index as u32, turn: entry.turn })
    }

    /// The object itself, or what it is another name for.
    fn stands_for(&self, id: NodeId) -> Option<NodeId> {
        match self.object(id)? {
            &Object::Alias(target) => self.node(target).map(|_| target),
            _ => Some(id),
        }
    }

    /// The child of this name; for an alias, what it stands for.
    pub fn child(&self, parent: NodeId, seg: Seg) -> Option<NodeId> {
        self.node(parent)?;
        self.stands_for(*self.children.get(&(parent.index, seg))?)
    }

    /// The place a path begins at.
    fn start(&self, scope: NodeId, start: Start) -> Option<NodeId> {
        match start {
            Start::Here => Some(scope),
            Start::Root => Some(ROOT),
            Start::Up(levels) => {
                let mut at = scope;
                for _ in 0..levels {
                    // Ends at the root at the latest.
                    at = self.parent(at)?;
                }
                Some(at)
            }
        }
    }

    /// Finds an object from `scope` on. A single segment is looked for in the
    /// scope, then in the one around it, up to the root.
    pub fn find(&self, scope: NodeId, path: &Path) -> Option<NodeId> {
        let mut at = self.start(scope, path.start)?;
        if path.is_searched_for() {
            let seg = *path.segs.first()?;
            loop {
                if let Some(found) = self.child(at, seg) {
                    return Some(found);
                }
                at = self.parent(at)?;
            }
        }
        for &seg in &path.segs {
            at = self.child(at, seg)?;
        }
        Some(at)
    }

    /// How many arguments a method of this name takes, 0 if it is no method.
    pub fn arguments(&self, scope: NodeId, path: &Path) -> u8 {
        match self.find(scope, path).and_then(|id| self.object(id)) {
            Some(&Object::Method { arguments, .. }) => arguments,
            _ => 0,
        }
    }

    /// Below which object the last segment of a path is made.
    fn place_for(&self, scope: NodeId, path: &Path) -> Result<(NodeId, Seg), Why> {
        let (&seg, way) = path.segs.split_last().ok_or(Why::BadName)?;
        let mut parent = self.start(scope, path.start).ok_or_else(|| Why::NotFound(path.clone()))?;
        for &seg in way {
            parent = self.child(parent, seg).ok_or_else(|| Why::NotFound(path.clone()))?;
        }
        Ok((parent, seg))
    }

    /// What stands where this path would be made, be it an alias itself.
    pub fn standing_at(&self, scope: NodeId, path: &Path) -> Option<NodeId> {
        let (parent, seg) = self.place_for(scope, path).ok()?;
        self.children.get(&(parent.index, seg)).copied()
    }

    /// Makes a new object. The way to it has to be there already.
    pub fn insert(&mut self, scope: NodeId, path: &Path, object: Object) -> Result<NodeId, Why> {
        let (parent, seg) = self.place_for(scope, path)?;
        if self.children.contains_key(&(parent.index, seg)) {
            return Err(Why::Exists(path.clone()));
        }
        let level = self.node(parent).ok_or(Why::Gone)?.level + 1;
        if level > LEVELS {
            return Err(Why::TooDeep);
        }
        let bytes = Self::cost(&object);
        let node = Some(Node { seg, parent, level, object });
        let id = match self.free.pop() {
            Some(index) => {
                let entry = &mut self.entries[index as usize];
                entry.turn = entry.turn.wrapping_add(1);
                entry.node = node;
                NodeId { index, turn: entry.turn }
            }
            None => {
                let index = u32::try_from(self.entries.len()).map_err(|_| Why::OutOfMemory)?;
                self.entries.push(Entry { turn: 0, node });
                NodeId { index, turn: 0 }
            }
        };
        self.children.insert((parent.index, seg), id);
        self.bytes += bytes;
        Ok(id)
    }

    /// Takes an object away, and everything below it.
    pub fn remove(&mut self, id: NodeId) {
        let mut waiting = alloc::vec![id];
        while let Some(id) = waiting.pop() {
            if self.node(id).is_none() || id == ROOT {
                continue;
            }
            waiting.extend(self.below(id).map(|(_, child)| child));
            let entry = &mut self.entries[id.index as usize];
            if let Some(node) = entry.node.take() {
                self.children.remove(&(node.parent.index, node.seg));
                self.bytes = self.bytes.saturating_sub(Self::cost(&node.object));
                self.free.push(id.index);
            }
        }
    }

    /// The way to an object from the root.
    pub fn path(&self, id: NodeId) -> Path {
        let mut segs = Vec::new();
        let mut at = id;
        while let Some(node) = self.node(at).filter(|_| at != ROOT) {
            segs.push(node.seg);
            at = node.parent;
        }
        segs.reverse();
        Path { start: Start::Root, segs }
    }

    pub fn path_text(&self, id: NodeId) -> String {
        self.path(id).to_string()
    }

    /// The memory counted anew, to hold against what was kept account of.
    #[cfg(test)]
    pub fn counted_bytes(&self) -> usize {
        self.entries.iter().filter_map(|entry| entry.node.as_ref()).map(|node| Self::cost(&node.object)).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(text: &str) -> Path {
        Path::parse(text).unwrap()
    }

    fn data(number: u64) -> Object {
        Object::Data(Value::Integer(number))
    }

    #[test]
    fn a_single_name_is_looked_for_up_to_the_root_and_a_way_is_not() {
        let mut tree = Namespace::new();
        let bus = tree.insert(ROOT, &path("_SB"), Object::Scope).unwrap();
        let bridge = tree.insert(bus, &path("PCI0"), Object::Device).unwrap();
        let number = tree.insert(bus, &path("NUM"), data(1)).unwrap();
        assert_eq!(tree.find(bridge, &path("NUM")), Some(number));
        assert_eq!(tree.find(bridge, &path("^NUM")), Some(number));
        assert_eq!(tree.find(ROOT, &path("\\_SB.NUM")), Some(number));
        assert_eq!(tree.find(ROOT, &path("NUM")), None);
        assert_eq!(tree.find(bridge, &path("PCI0.NUM")), None);
        assert_eq!(tree.find(bridge, &path("^^^NUM")), None);
        assert_eq!(tree.path_text(bridge), "\\_SB.PCI0");
        assert_eq!(tree.path_text(ROOT), "\\");
        assert_eq!(tree.parent(ROOT), None);
    }

    #[test]
    fn a_name_can_be_given_once_and_its_way_has_to_exist() {
        let mut tree = Namespace::new();
        tree.insert(ROOT, &path("A"), Object::Device).unwrap();
        assert_eq!(tree.insert(ROOT, &path("\\A"), data(1)), Err(Why::Exists(path("\\A"))));
        assert_eq!(tree.insert(ROOT, &path("B.C"), data(1)), Err(Why::NotFound(path("B.C"))));
        assert_eq!(tree.insert(ROOT, &path("^C"), data(1)), Err(Why::NotFound(path("^C"))));
        assert_eq!(tree.insert(ROOT, &path("\\"), data(1)), Err(Why::BadName));
    }

    #[test]
    fn an_alias_leads_to_what_it_stands_for() {
        let mut tree = Namespace::new();
        let device = tree.insert(ROOT, &path("A"), Object::Device).unwrap();
        let inside = tree.insert(device, &path("X"), data(1)).unwrap();
        tree.insert(ROOT, &path("B"), Object::Alias(device)).unwrap();
        assert_eq!(tree.find(ROOT, &path("B")), Some(device));
        assert_eq!(tree.find(ROOT, &path("B.X")), Some(inside));
        tree.remove(device);
        assert_eq!(tree.find(ROOT, &path("B")), None);
    }

    #[test]
    fn what_is_gone_is_not_taken_for_what_came_after_it() {
        let mut tree = Namespace::new();
        let empty = tree.bytes();
        let old = tree.insert(ROOT, &path("A"), Object::Device).unwrap();
        let inside = tree.insert(old, &path("X"), data(1)).unwrap();
        tree.remove(old);
        assert_eq!(tree.bytes(), empty);
        assert_eq!((tree.kind(old), tree.kind(inside)), (None, None));
        for name in ["B", "C"] {
            let new = tree.insert(ROOT, &path(name), Object::Scope).unwrap();
            assert!(new != old && new != inside);
            tree.insert(new, &path("Y"), data(2)).unwrap();
        }
        assert_eq!(tree.object(old).map(|_| ()), None);
        assert_eq!(tree.children(old).count(), 0);
        assert_eq!(tree.find(old, &path("Y")), None);
        assert_eq!(tree.path_text(old), "\\");
        assert_eq!(tree.bytes(), tree.counted_bytes());
    }

    #[test]
    fn names_go_only_so_deep() {
        let mut tree = Namespace::new();
        let mut at = ROOT;
        for _ in 0..LEVELS {
            at = tree.insert(at, &path("A"), Object::Scope).unwrap();
        }
        assert_eq!(tree.insert(at, &path("A"), Object::Scope), Err(Why::TooDeep));
    }

    #[test]
    fn children_come_by_name_and_all_objects_as_they_were_made() {
        let mut tree = Namespace::new();
        let device = tree.insert(ROOT, &path("DEV"), Object::Device).unwrap();
        let second = tree.insert(device, &path("Z"), data(1)).unwrap();
        let first = tree.insert(device, &path("A"), data(2)).unwrap();
        let children: Vec<NodeId> = tree.children(device).map(|(_, id)| id).collect();
        assert_eq!(children, [first, second]);
        assert_eq!(tree.all().collect::<Vec<_>>(), [ROOT, device, second, first]);
    }
}
