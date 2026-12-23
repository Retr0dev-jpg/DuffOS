//! Runs a method, or a table, from its beginning to its end.
//!
//! What has been begun stands in the list [`Run::work`], the newest last: a
//! block of statements, in it an operation that waits for the values it takes,
//! in it a method that is called to get one of them. [`Run::advance`] takes the
//! next small step with the newest and comes back. So nothing in a table can
//! make the interpreter call itself, however deep the table nests.
//!
//! Loading a table is the same as running a method, except that what it makes
//! stays, and that a statement which fails is passed over.
//!
//! Only one thing is done in the middle of another: when a field is read whose
//! region has not been found yet, its address is worked out there and then
//! ([`Run::aside`]). That calls the interpreter again, a few levels deep at
//! most.

use alloc::collections::BTreeMap;
use alloc::string::ToString;
use alloc::vec::Vec;
use core::fmt;
use core::mem;

use crate::code::{self, DEBUG, HEADER, Op, Reader, Simple, Take, begins_name, op, operation, simple};
use crate::error::{Error, Spot, Why};
use crate::host::Host;
use crate::machine::{Loaded, Machine};
use crate::name::Path;
use crate::namespace::{Body, NodeId, Object, ROOT};
use crate::regions::{Area, Region};
use crate::tables::Afterwards;
use crate::value::{NESTING, Place, Root, Unresolved, Value, copy_of, room};

/// What `_OSI` says yes to. The first group is what tables are tried with; a
/// table that hears "no" to all of them takes the system for one of 1999. What
/// is not here gets a "no", "Linux" too: that is asked for to work around old
/// faults of Linux.
const KNOWN_SYSTEMS: &[&str] = &[
    "Windows 2000",
    "Windows 2001",
    "Windows 2001 SP1",
    "Windows 2001.1",
    "Windows 2001 SP2",
    "Windows 2001.1 SP1",
    "Windows 2006",
    "Windows 2006.1",
    "Windows 2006 SP1",
    "Windows 2006 SP2",
    "Windows 2009",
    "Windows 2012",
    "Windows 2013",
    "Windows 2015",
    "Windows 2016",
    "Windows 2017",
    "Windows 2017.2",
    "Windows 2018",
    "Windows 2018.2",
    "Windows 2019",
    "Windows 2020",
    "Windows 2021",
    "Windows 2022",
    // Parts of the specification.
    "Module Device",
    "Processor Device",
    "3.0 Thermal Model",
    "Extended Address Space Descriptor",
];

/// The arguments follow the eight locals.
pub(crate) const FIRST_ARGUMENT: usize = 8;
const SLOTS: usize = 15;

/// How many faults of a table are kept in full.
pub(crate) const FAULTS: usize = 8;

/// How often the interpreter may be called in the middle of itself. A region
/// whose address is in a field of another region is one level, a device whose
/// place on the bus a method works out is one more. Each takes up to 12 KiB of
/// the stack: a method may answer with a field that is in packages within each
/// other.
const ASIDES: usize = 4;

/// The longest `Sleep` in milliseconds. Tables are tried with systems that
/// have this limit, and some ask for much more by mistake.
const LONGEST_SLEEP: u64 = 2000;
/// The longest `Stall` in microseconds; the specification allows 100.
const LONGEST_STALL: u64 = 1000;

/// What an operation has been given.
#[derive(Debug)]
pub(crate) enum Operand {
    /// A value of its own.
    Here(Value),
    /// The value that is in this place. It is read when it is used, and not
    /// copied before.
    At(Place),
    /// A name that need not lead anywhere yet.
    Name(Path),
    /// No place for a result.
    Nowhere,
    /// A thing that is not there, for the one operation that asks.
    Missing,
}

impl Operand {
    fn bytes(&self) -> usize {
        let inside = match self {
            Operand::Here(value) => value.bytes() - size_of::<Value>(),
            Operand::At(place) => place.bytes(),
            Operand::Name(path) => size_of_val(path.segs.as_slice()),
            Operand::Nowhere | Operand::Missing => 0,
        };
        size_of::<Operand>() + inside
    }
}

/// A local or an argument.
#[derive(Debug, Default)]
pub(crate) enum Slot {
    #[default]
    Empty,
    Holds(Value),
    /// An argument that is a text, a buffer or a package is not copied: a
    /// method that changes something in it changes it for the caller. The
    /// place is never such an argument itself.
    Shared(Place),
}

impl Slot {
    fn bytes(&self) -> usize {
        match self {
            Slot::Empty => 0,
            Slot::Holds(value) => value.bytes(),
            Slot::Shared(place) => place.bytes(),
        }
    }
}

/// A method that is running, or a table that is being loaded.
pub(crate) struct Frame {
    /// The number of this run, by which references know its slots.
    pub run: u64,
    pub table: u16,
    /// Where it is in the table, and where the part ends that it is in.
    pub at: u32,
    pub end: u32,
    /// Where the statement began that is running.
    statement: u32,
    /// Where the operation began that is running, for the log.
    pub current: u32,
    /// Where names are looked for and made.
    pub scope: NodeId,
    /// None for a table, or a part of one that stands for itself.
    pub method: Option<NodeId>,
    /// Which piece of work it is, and what others had been given before.
    base: usize,
    operands: usize,
    pub slots: [Slot; SLOTS],
    /// The objects a method has made. They go when it ends.
    pub made: Vec<NodeId>,
    /// The value of the last statement, for a method without `Return`.
    last: Option<Value>,
    /// For a table that another has loaded: what is to be done when it is
    /// through.
    afterwards: Option<Afterwards>,
}

/// Something that has been begun.
enum Work {
    /// Statements up to `end`. The part around them goes on to `outer`.
    Block { end: u32, outer: u32, then: Then },
    /// An operation that has got the first `taken` of what it takes.
    Operation { op: &'static Op, start: u32, taken: usize, outer: u32 },
    /// A package that gets its elements, which stand behind `base`.
    Package { count: usize, start: u32, base: usize, outer: u32 },
    /// A method that still needs `left` arguments.
    Call { method: NodeId, start: u32, left: u8, arguments: u8 },
    /// Whoever called the interpreter in the middle of something waits here,
    /// for so many values more.
    Aside { left: u8 },
}

/// What happens at the end of a block.
#[derive(Clone, Copy)]
pub(crate) enum Then {
    /// Whatever stands behind it.
    GoOn,
    /// The loop is looked at again, which begins here.
    Again(u32),
    /// Names are looked for where they were before.
    Scope(NodeId),
    /// The method is over, or the table.
    Leave,
    /// The table is over, which another has loaded.
    Loaded,
}

/// The part of the table that belongs to an operation.
#[derive(Clone, Copy)]
pub(crate) struct Part {
    /// Behind what the operation takes.
    pub body: u32,
    pub end: u32,
    outer: u32,
}

pub(crate) struct Run<'a> {
    pub machine: &'a mut Machine,
    pub host: &'a mut dyn Host,
    pub frames: Vec<Frame>,
    work: Vec<Work>,
    operands: Vec<Operand>,
    /// The memory of everything above.
    bytes: usize,
    steps: u32,
    /// How many of them there were when somebody last looked at the clock.
    looked: u32,
    began: u64,
    /// How many calls in the middle of something there are.
    asides: usize,
    /// The mutexes that are taken, and how often each. They belong to all
    /// methods together: some have one that takes and one that gives back.
    pub held: BTreeMap<NodeId, u32>,
    /// What came out at the end.
    result: Option<Value>,
    /// What tables have made.
    made: Vec<NodeId>,
    /// What came of the table that is being loaded from outside.
    loaded: Loaded,
}

impl<'a> Run<'a> {
    pub fn new(machine: &'a mut Machine, host: &'a mut dyn Host) -> Run<'a> {
        let began = host.now_100ns();
        Run {
            machine,
            host,
            frames: Vec::new(),
            work: Vec::new(),
            operands: Vec::new(),
            bytes: 0,
            steps: 0,
            looked: 0,
            began,
            asides: 0,
            held: BTreeMap::new(),
            result: None,
            made: Vec::new(),
            loaded: Loaded::default(),
        }
    }

    // What can be asked for.

    pub fn load(mut self, table: u16, end: u32) -> Loaded {
        let done = self.enter(None, table, 0, end, ROOT, Default::default()).and_then(|()| self.go(0));
        if let Err(why) = done {
            // Without this one nobody would know that a part of the table is
            // missing.
            let error = self.error(why);
            self.loaded.faults.push(error);
        }
        self.loaded.objects = self.made.len() as u32;
        let loaded = mem::take(&mut self.loaded);
        self.finish();
        loaded
    }

    pub fn evaluate(mut self, id: NodeId, arguments: &[Value]) -> Result<Value, Error> {
        let answer = self.answer(id, arguments);
        let answer = answer.map_err(|why| self.error(why));
        self.finish();
        answer
    }

    /// Finds out where a region is, if a table has left that for later.
    pub fn find_region(mut self, region: NodeId) -> Result<(), Error> {
        let settled = self.settle_region(region).map(|_| ());
        let settled = settled.map_err(|why| Error { why, spot: self.spot_of(region) });
        self.finish();
        settled
    }

    fn answer(&mut self, id: NodeId, arguments: &[Value]) -> Result<Value, Why> {
        if let Some(&Object::Method { body, .. }) = self.machine.tree.object(id) {
            let mut slots: [Slot; SLOTS] = Default::default();
            for (slot, argument) in slots[FIRST_ARGUMENT..].iter_mut().zip(arguments) {
                *slot = Slot::Holds(match argument {
                    // Whoever asks may not know how wide numbers are here.
                    &Value::Integer(number) => Value::Integer(self.machine.rules().cut(number)),
                    other => self.copy(other)?,
                });
            }
            self.start(id, body, slots)?;
            self.go(self.frames.len())?;
        } else {
            self.result = Some(self.value(Operand::At(Place::node(id)))?);
        }
        let Some(answer) = self.result.take() else { return Ok(Value::Uninit) };
        // Nobody outside can do anything with a reference.
        let answer = self.data(Operand::Here(answer))?;
        let value = self.value(answer)?;
        self.with_names(value, NESTING, 0)
    }

    /// Ends everything that is still running. Nothing may be left when a run
    /// is over; the tests look.
    fn finish(mut self) {
        self.fall_back((0, 0, 0));
        self.release_all();
        // Names in packages may lead to what came further down in the table.
        for id in mem::take(&mut self.made) {
            self.settle_package(id);
        }
        #[cfg(test)]
        {
            self.machine.left_over = self.bytes + self.operands.len() + self.work.len() + self.frames.len() + self.held.len();
        }
    }

    // Limits.

    /// Counts steps, and looks at the clock now and then.
    pub fn step(&mut self, count: usize) -> Result<(), Why> {
        self.steps = self.steps.saturating_add(u32::try_from(count).unwrap_or(u32::MAX));
        // Counting ends at the largest number, and with it the looks at the clock.
        if self.steps > self.machine.limits.steps || self.steps == u32::MAX {
            return Err(Why::TooManySteps);
        }
        if self.steps - self.looked >= 1024 {
            self.looked = self.steps;
            self.time_left()?;
        }
        Ok(())
    }

    /// Counts the work of going through so many bytes.
    pub fn weigh(&mut self, bytes: usize) -> Result<(), Why> {
        self.step(bytes / 64)
    }

    /// The time that is left, in milliseconds. None is an error.
    pub fn time_left(&mut self) -> Result<u64, Why> {
        let gone = self.host.now_100ns().saturating_sub(self.began) / 10_000;
        self.machine.limits.time_ms.checked_sub(gone).filter(|&left| left > 0).ok_or(Why::TooLong)
    }

    /// Asks whether there is room for so many bytes more.
    pub fn has_room(&self, bytes: usize) -> Result<(), Why> {
        let held = self.machine.held_bytes().saturating_add(self.bytes);
        if held.saturating_add(bytes) > self.machine.limits.memory_bytes { Err(Why::OutOfMemory) } else { Ok(()) }
    }

    /// Takes so many bytes for what is running.
    pub fn spend(&mut self, bytes: usize) -> Result<(), Why> {
        self.has_room(bytes)?;
        self.bytes += bytes;
        Ok(())
    }

    pub fn give_back(&mut self, bytes: usize) {
        self.bytes = self.bytes.saturating_sub(bytes);
    }

    // The log.

    fn spot(&self) -> Option<Spot> {
        let frame = self.frames.last()?;
        Some(Spot {
            table: self.machine.tables.get(usize::from(frame.table))?.name.clone(),
            offset: frame.current.saturating_add(HEADER),
            method: frame.method.map(|method| self.machine.tree.path_text(method)),
        })
    }

    fn error(&self, why: Why) -> Error {
        Error { why, spot: self.spot() }
    }

    /// Where the description of a region stands that has not been found.
    fn spot_of(&self, region: NodeId) -> Option<Spot> {
        let Some(&Object::Region(Region { area: Area::Later { table, at, .. }, .. })) = self.machine.tree.object(region) else { return None };
        Some(Spot { table: self.machine.tables.get(usize::from(table))?.name.clone(), offset: at.saturating_add(HEADER), method: None })
    }

    /// Writes down that something was forgiven here.
    pub fn remark(&mut self, text: fmt::Arguments<'_>) {
        let Some(frame) = self.frames.last() else { return };
        if self.machine.remarks.wants(frame.table, frame.current)
            && let Some(spot) = self.spot()
        {
            self.machine.remarks.add(alloc::format!("{text} ({spot})"));
        }
    }

    // Reading the table.

    pub fn frame(&mut self) -> Result<&mut Frame, Why> {
        self.frames.last_mut().ok_or(Why::Gone)
    }

    /// Reads where the frame is, and moves it on if that worked.
    pub fn read<T>(&mut self, with: impl FnOnce(&mut Reader<'_>) -> Result<T, Why>) -> Result<T, Why> {
        let frame = self.frames.last_mut().ok_or(Why::Gone)?;
        let table = self.machine.tables.get(usize::from(frame.table)).ok_or(Why::Gone)?;
        let mut reader = Reader::new(&table.code, frame.at, frame.end);
        let read = with(&mut reader)?;
        frame.at = reader.at;
        Ok(read)
    }

    fn peek(&mut self) -> Result<u8, Why> {
        self.read(|reader| reader.peek().ok_or(Why::CutOff))
    }

    fn path(&mut self) -> Result<Path, Why> {
        let (path, repaired, length) = self.read(|reader| {
            let from = reader.at;
            let (path, repaired) = reader.name()?;
            Ok((path, repaired, reader.at - from))
        })?;
        self.step(length as usize / 16)?;
        if repaired {
            self.remark(format_args!("letters that cannot be in a name were replaced: {path}"));
        }
        Ok(path)
    }

    pub fn find(&self, path: &Path) -> Option<NodeId> {
        self.machine.tree.find(self.frames.last()?.scope, path)
    }

    // One step after the other.

    /// Goes on until everything that was begun is done, or what somebody in
    /// the middle of something waits for. A table that is being loaded is at
    /// `floor` among the frames or above: what is below is not for this call.
    fn go(&mut self, floor: usize) -> Result<(), Why> {
        while !matches!(self.work.last(), None | Some(Work::Aside { left: 0 })) {
            if let Err(why) = self.advance() {
                self.pass_over(why, floor)?;
            }
        }
        Ok(())
    }

    /// Works something out in the middle of something else: `begin` begins
    /// with it, and `end` takes what came out. Whatever comes of it, all the
    /// rest is as it was before.
    pub fn aside<T>(&mut self, begin: impl FnOnce(&mut Self) -> Result<(), Why>, end: impl FnOnce(&mut Self) -> Result<T, Why>) -> Result<T, Why> {
        if self.asides >= ASIDES {
            return Err(Why::TooDeep);
        }
        let before = (self.frames.len(), self.operands.len(), self.work.len());
        self.asides += 1;
        let begun = self.begin(Work::Aside { left: 0 }).and_then(|()| begin(self));
        let done = begun.and_then(|()| self.go(self.frames.len())).and_then(|()| end(self));
        self.asides -= 1;
        self.fall_back(before);
        done
    }

    /// Says how many values, one behind the other in the table, somebody in
    /// the middle of something waits for.
    pub fn ask_for(&mut self, values: u8) -> Result<(), Why> {
        match self.work.last_mut() {
            Some(Work::Aside { left }) => *left = values,
            _ => return Err(Why::Gone),
        }
        Ok(())
    }

    fn advance(&mut self) -> Result<(), Why> {
        self.step(1)?;
        let frame = self.frames.last().ok_or(Why::Gone)?;
        let at_end = frame.at >= frame.end;
        match self.work.last_mut() {
            None => Ok(()),
            Some(Work::Block { .. }) if at_end => self.close(),
            Some(Work::Block { .. }) => self.statement(),
            Some(Work::Operation { op, taken, .. }) => match op.takes.get(*taken) {
                Some(&take) => {
                    *taken += 1;
                    self.take(take)
                }
                None => self.carry_out(),
            },
            Some(Work::Package { count, base, .. }) => {
                if at_end || self.operands.len().saturating_sub(*base) >= *count {
                    self.finish_package()
                } else {
                    self.element()
                }
            }
            Some(Work::Call { left: 0, .. }) => self.call(),
            Some(Work::Call { left, .. } | Work::Aside { left }) => {
                *left = left.saturating_sub(1);
                self.term()
            }
        }
    }

    fn begin(&mut self, work: Work) -> Result<(), Why> {
        if self.work.len() >= self.machine.limits.depth {
            return Err(Why::TooDeep);
        }
        self.work.push(work);
        Ok(())
    }

    fn statement(&mut self) -> Result<(), Why> {
        let frame = self.frame()?;
        frame.statement = frame.at;
        match self.term() {
            Err(Why::UnknownOpcode(code)) => {
                // Linux goes on behind the byte, and so tables are in use that
                // have one.
                self.remark(format_args!("the opcode {code:#04x} is not known and was passed over"));
                let frame = self.frame()?;
                frame.at = frame.statement + if code > 0xff { 2 } else { 1 };
                Ok(())
            }
            done => done,
        }
    }

    /// Begins with whatever comes next. If it is something simple, that is
    /// all; else it stands at the end of the list of work then.
    fn term(&mut self) -> Result<(), Why> {
        let frame = self.frame()?;
        frame.current = frame.at;
        let (start, outer) = (frame.at, frame.end);
        if begins_name(self.peek()?) {
            let path = self.path()?;
            let Some(id) = self.find(&path) else { return Err(Why::NotFound(path)) };
            if let Some(&Object::Method { arguments, .. }) = self.machine.tree.object(id) {
                return self.begin(Work::Call { method: id, start, left: arguments, arguments });
            }
            let operand = self.number_now(Operand::At(Place::node(id)))?;
            return self.deliver(operand);
        }
        if let Some(operand) = self.simple()? {
            // Alone it does nothing, and is not the value of a statement.
            return if self.in_a_block() { Ok(()) } else { self.deliver(operand) };
        }
        let code = self.read(|reader| reader.opcode())?;
        if code == DEBUG {
            return self.deliver(Operand::At(Place { root: Root::Debug, path: Vec::new() }));
        }
        let op = operation(code).ok_or(Why::UnknownOpcode(code))?;
        if !op.has_value && !self.in_a_block() {
            return Err(Why::Misplaced(op.name));
        }
        self.begin(Work::Operation { op, start, taken: 0, outer })
    }

    /// Whether the place itself is waited for, and not the value in it.
    pub fn wants_a_place(&self) -> bool {
        let Some(&Work::Operation { op, taken, .. }) = self.work.last() else { return false };
        matches!(taken.checked_sub(1).and_then(|at| op.takes.get(at)), Some(Take::Thing | Take::Target))
    }

    fn in_a_block(&self) -> bool {
        matches!(self.work.last(), Some(Work::Block { .. }))
    }

    /// Reads a constant, a local or an argument.
    fn simple(&mut self) -> Result<Option<Operand>, Why> {
        let rules = self.machine.rules();
        let mut cut = None;
        let operand = self.read(|reader| {
            Ok(match simple(reader)? {
                None => None,
                Some(Simple::Slot(slot)) => Some(Err(slot)),
                Some(Simple::Ones) => Some(Ok(rules.truth(true))),
                Some(Simple::Text(text)) => {
                    rules.fits(text.len())?;
                    Some(Ok(Value::Text(copy_of(text)?)))
                }
                Some(Simple::Integer(number)) => {
                    cut = Some(number).filter(|&number| rules.cut(number) != number);
                    Some(Ok(Value::Integer(rules.cut(number))))
                }
            })
        })?;
        if let Some(number) = cut {
            self.remark(format_args!("the number {number:#x} was cut to 32 bits"));
        }
        Ok(match operand {
            None => None,
            Some(Ok(value)) => {
                self.weigh(value.bytes())?;
                Some(Operand::Here(value))
            }
            Some(Err(slot)) => {
                let place = Place { root: Root::Slot { run: self.frame()?.run, slot }, path: Vec::new() };
                Some(Operand::At(self.canonical(place)))
            }
        })
    }

    /// Reads the next thing that an operation takes.
    fn take(&mut self, take: Take) -> Result<(), Why> {
        match take {
            Take::Term => self.term(),
            Take::Target if self.peek()? == 0 => {
                self.read(|reader| reader.byte())?;
                self.push(Operand::Nowhere)
            }
            Take::Thing | Take::Target => self.thing(),
            Take::Name => {
                let path = self.path()?;
                self.push(Operand::Name(path))
            }
            Take::Byte => self.number(1),
            Take::Word => self.number(2),
            Take::DWord => self.number(4),
            Take::Part => {
                let (end, most) = self.read(|reader| Ok((reader.part()?, reader.end())))?;
                if end > most {
                    self.remark(format_args!("a part ends {} bytes behind the end of what it is in, and ends with it", end - most));
                }
                self.frame()?.end = end.min(most);
                Ok(())
            }
            // What a method has in its locals is gone when it has ended, and
            // so is the region.
            Take::Later if self.frame()?.method.is_some() => self.term(),
            Take::Later => {
                let depth = self.machine.limits.depth;
                let frame = self.frames.last_mut().ok_or(Why::Gone)?;
                let table = self.machine.tables.get(usize::from(frame.table)).ok_or(Why::Gone)?;
                let tree = &self.machine.tree;
                let scope = frame.scope;
                let end = code::skip(&table.code, frame.at, frame.end, depth, |path| tree.arguments(scope, path)).ok_or(Why::CutOff)?;
                let from = mem::replace(&mut frame.at, end);
                self.step((end - from) as usize / 4)?;
                self.push(Operand::Here(Value::Integer(u64::from(from))))
            }
        }
    }

    fn number(&mut self, bytes: u32) -> Result<(), Why> {
        let number = self.read(|reader| reader.number(bytes))?;
        self.push(Operand::Here(Value::Integer(number)))
    }

    /// Reads something that is meant as itself and not as its value: the name
    /// of a method does not call it, an argument is not what it was given.
    fn thing(&mut self) -> Result<(), Why> {
        let frame = self.frame()?;
        frame.current = frame.at;
        let first = self.peek()?;
        if let 0x60..=0x6e = first {
            self.read(|reader| reader.byte())?;
            let run = self.frame()?.run;
            return self.push(Operand::At(Place { root: Root::Slot { run, slot: first - 0x60 }, path: Vec::new() }));
        }
        // A 0 is a number here and not the name of the scope.
        if first == 0 || !begins_name(first) {
            return self.term();
        }
        let path = self.path()?;
        if let Some(id) = self.find(&path) {
            return self.push(Operand::At(Place::node(id)));
        }
        match self.work.last() {
            Some(Work::Operation { op, .. }) if op.code == op::COND_REF_OF => self.push(Operand::Missing),
            _ => Err(Why::NotFound(path)),
        }
    }

    // What an operation has been given.

    pub fn push(&mut self, operand: Operand) -> Result<(), Why> {
        self.spend(operand.bytes())?;
        self.operands.push(operand);
        Ok(())
    }

    /// The last thing that was given. There always is one, because an
    /// operation is carried out only when it has all it takes.
    pub fn pop(&mut self) -> Operand {
        let operand = self.operands.pop().unwrap_or(Operand::Nowhere);
        self.give_back(operand.bytes());
        operand
    }

    pub fn pop_integer(&mut self) -> Result<u64, Why> {
        let operand = self.pop();
        self.integer(operand)
    }

    /// The last thing given, as a value that belongs to nobody else.
    pub fn pop_value(&mut self) -> Result<Value, Why> {
        let operand = self.pop();
        self.value(operand)
    }

    pub fn pop_name(&mut self) -> Result<Path, Why> {
        match self.pop() {
            Operand::Name(path) => Ok(path),
            _ => Err(Why::BadName),
        }
    }

    /// Hands a value to whoever waits for it. After a statement nobody does,
    /// but it may be the last one of its method.
    pub fn deliver(&mut self, operand: Operand) -> Result<(), Why> {
        if !self.in_a_block() {
            return self.push(operand);
        }
        if self.frame()?.method.is_none() || matches!(operand, Operand::At(Place { root: Root::Debug, .. })) {
            return Ok(());
        }
        let value = self.value(operand)?;
        self.spend(value.bytes())?;
        let old = self.frame()?.last.replace(value);
        self.give_back(old.map_or(0, |old| old.bytes()));
        Ok(())
    }

    // Operations.

    fn carry_out(&mut self) -> Result<(), Why> {
        let Some(Work::Operation { op, start, outer, .. }) = self.work.pop() else { return Err(Why::Gone) };
        let frame = self.frame()?;
        frame.current = start;
        let part = Part { body: frame.at, end: frame.end, outer };
        frame.end = outer;
        if op.takes.first() == Some(&Take::Part) {
            // Who wants to do something with what is in there goes back.
            frame.at = part.end;
        }
        match op.code {
            op::IF => {
                if self.test()? {
                    return self.open(part, Then::GoOn);
                }
                // The other way, if there is one.
                if self.read(|reader| Ok(reader.peek() == Some(op::ELSE as u8)))? {
                    self.frame()?.current = part.end;
                    self.read(|reader| reader.opcode())?;
                    self.take(Take::Part)?;
                    let frame = self.frame()?;
                    let part = Part { body: frame.at, end: frame.end, outer };
                    return self.open(part, Then::GoOn);
                }
                Ok(())
            }
            // Comes into sight only after its `If` has run.
            op::ELSE => Ok(()),
            op::WHILE => {
                if self.test()? {
                    return self.open(part, Then::Again(start));
                }
                Ok(())
            }
            op::BREAK => self.end_of_loop(op, false),
            op::CONTINUE => self.end_of_loop(op, true),
            op::RETURN => {
                let operand = self.pop();
                let value = self.answer_of(operand)?;
                self.leave(Some(value))
            }
            op::NOOP | op::BREAK_POINT => Ok(()),
            op::PACKAGE | op::VAR_PACKAGE => {
                let count = usize::try_from(self.pop_integer()?).map_err(|_| Why::TooLarge)?;
                self.machine.rules().fits(count.saturating_mul(size_of::<Value>()))?;
                let base = self.operands.len();
                self.begin(Work::Package { count, start, base, outer })?;
                let frame = self.frame()?;
                (frame.at, frame.end) = (part.body, part.end);
                Ok(())
            }
            op::LOAD => self.load_from(),
            op::LOAD_TABLE => self.load_table(),
            _ if op.has_value => {
                let operand = self.operate(op, part)?;
                self.deliver(operand)
            }
            _ => self.define(op, part),
        }
    }

    /// Whether what stands behind an `If` or a `While` is true. For a method
    /// without `Return` this is the value of a statement like others.
    fn test(&mut self) -> Result<bool, Why> {
        let number = self.pop_integer()?;
        self.deliver(Operand::Here(Value::Integer(number)))?;
        Ok(number != 0)
    }

    /// Goes into a part as a block of statements.
    pub fn open(&mut self, part: Part, then: Then) -> Result<(), Why> {
        self.begin(Work::Block { end: part.end, outer: part.outer, then })?;
        let frame = self.frame()?;
        (frame.at, frame.end) = (part.body, part.end);
        Ok(())
    }

    /// The end of a block has been reached.
    fn close(&mut self) -> Result<(), Why> {
        let Some(&Work::Block { outer, then, .. }) = self.work.last() else { return Err(Why::Gone) };
        let frame = self.frame()?;
        match then {
            Then::Leave => {
                let last = frame.last.take();
                self.give_back(last.as_ref().map_or(0, Value::bytes));
                let last = last.map(|last| self.answer_of(Operand::Here(last))).transpose()?;
                return self.leave(last);
            }
            Then::Loaded => {
                self.work.pop();
                return self.end_of_table();
            }
            Then::GoOn => {}
            Then::Again(start) => frame.at = start,
            Then::Scope(scope) => frame.scope = scope,
        }
        frame.end = outer;
        self.work.pop();
        Ok(())
    }

    /// `Break` and `Continue`: out of all blocks up to the loop.
    fn end_of_loop(&mut self, op: &Op, again: bool) -> Result<(), Why> {
        let inside = self.work.iter().rev().take_while(|work| matches!(work, Work::Block { then: Then::GoOn | Then::Scope(_), .. })).count();
        let place = self.work.len() - inside;
        if !matches!(place.checked_sub(1).and_then(|place| self.work.get(place)), Some(Work::Block { then: Then::Again(_), .. })) {
            return Err(Why::Misplaced(op.name));
        }
        for _ in 0..=inside {
            let Some(Work::Block { end, outer, then }) = self.work.pop() else { return Err(Why::Gone) };
            let frame = self.frame()?;
            match then {
                Then::Again(start) => frame.at = if again { start } else { end },
                Then::Scope(scope) => frame.scope = scope,
                Then::GoOn | Then::Leave | Then::Loaded => {}
            }
            frame.end = outer;
        }
        Ok(())
    }

    // Packages.

    fn element(&mut self) -> Result<(), Why> {
        if !begins_name(self.peek()?) {
            return self.term();
        }
        let frame = self.frame()?;
        frame.current = frame.at;
        let (scope, in_method) = (frame.scope, frame.method.is_some());
        let path = self.path()?;
        // While a table is loaded, what a name leads to may come further down.
        let element = match if in_method { self.find(&path) } else { None } {
            Some(id) => self.element_named(id)?,
            None => Value::Unresolved(alloc::boxed::Box::new(Unresolved { scope, path })),
        };
        self.push(Operand::Here(element))
    }

    fn finish_package(&mut self) -> Result<(), Why> {
        let Some(Work::Package { count, start, base, outer }) = self.work.pop() else { return Err(Why::Gone) };
        let frame = self.frame()?;
        frame.current = start;
        let left = frame.at < frame.end;
        frame.at = frame.end;
        frame.end = outer;
        if left {
            self.remark(format_args!("a package has more than its {count} elements, and keeps those"));
        }
        let mut elements = room(count)?;
        elements.resize_with(count, Value::default);
        for at in (0..self.operands.len().saturating_sub(base)).rev() {
            let value = match self.pop() {
                // A name is not looked for yet.
                Operand::Here(value) => value,
                other => self.value(other)?,
            };
            if let Some(element) = elements.get_mut(at) {
                *element = value;
            }
        }
        let package = Value::Package(elements);
        // One that says it has thousands of elements and gives none of them
        // is as much work as one that has them.
        self.weigh(self.machine.rules().fits(package.bytes())?)?;
        if package.nesting() > NESTING {
            return Err(Why::TooDeep);
        }
        self.deliver(Operand::Here(package))
    }

    // Methods.

    fn call(&mut self) -> Result<(), Why> {
        let Some(Work::Call { method, start, arguments, .. }) = self.work.pop() else { return Err(Why::Gone) };
        self.frame()?.current = start;
        let mut slots: [Slot; SLOTS] = Default::default();
        for at in (0..usize::from(arguments)).rev() {
            let operand = self.pop();
            slots[FIRST_ARGUMENT + at] = self.argument(operand)?;
        }
        match self.machine.tree.object(method) {
            Some(&Object::Method { body, .. }) => self.start(method, body, slots),
            _ => Err(Why::Gone),
        }
    }

    pub fn start(&mut self, method: NodeId, body: Body, mut slots: [Slot; SLOTS]) -> Result<(), Why> {
        match body {
            Body::Code { table, start, end } => self.enter(Some(method), table, start, end, method, slots),
            Body::KnowsSystem => {
                let asked = match mem::take(&mut slots[FIRST_ARGUMENT]) {
                    Slot::Empty => Value::Uninit,
                    Slot::Holds(value) => value,
                    Slot::Shared(place) => self.value(Operand::At(place))?,
                };
                let known = asked.text().is_some_and(|text| KNOWN_SYSTEMS.iter().any(|system| system.as_bytes() == text));
                let answer = self.machine.rules().truth(known);
                if self.work.is_empty() {
                    self.result = Some(answer);
                    return Ok(());
                }
                self.deliver(Operand::Here(answer))
            }
        }
    }

    fn enter(&mut self, method: Option<NodeId>, table: u16, at: u32, end: u32, scope: NodeId, slots: [Slot; SLOTS]) -> Result<(), Why> {
        self.push_frame(method, table, at, end, scope, slots)?;
        let begun = self.begin(Work::Block { end, outer: end, then: Then::Leave });
        if begun.is_err() {
            self.drop_frame();
        }
        begun
    }

    /// Goes to a place in a table where values stand that are to be worked out
    /// in the middle of something.
    pub fn enter_terms(&mut self, table: u16, at: u32, end: u32, scope: NodeId) -> Result<(), Why> {
        self.push_frame(None, table, at, end, scope, Default::default())
    }

    /// Goes into a table that another has loaded.
    pub fn enter_table(&mut self, table: u16, end: u32, scope: NodeId, afterwards: Option<Afterwards>) -> Result<(), Why> {
        self.spend(afterwards.as_ref().map_or(0, afterwards_bytes))?;
        self.push_frame(None, table, 0, end, scope, Default::default())?;
        self.frame()?.afterwards = afterwards;
        self.begin(Work::Block { end, outer: end, then: Then::Loaded })
    }

    fn push_frame(&mut self, method: Option<NodeId>, table: u16, at: u32, end: u32, scope: NodeId, slots: [Slot; SLOTS]) -> Result<(), Why> {
        self.spend(size_of::<Frame>() + slots.iter().map(Slot::bytes).sum::<usize>())?;
        self.machine.runs += 1;
        self.frames.push(Frame {
            run: self.machine.runs,
            table,
            at,
            end,
            statement: at,
            current: at,
            scope,
            method,
            base: self.work.len(),
            operands: self.operands.len(),
            slots,
            made: Vec::new(),
            last: None,
            afterwards: None,
        });
        Ok(())
    }

    /// Ends the method that is running, with its value.
    fn leave(&mut self, value: Option<Value>) -> Result<(), Why> {
        let value = value.map(|value| self.outlive(value, NESTING, 0)).transpose()?;
        while let Some(work) = self.work.pop() {
            match work {
                Work::Block { then: Then::Leave, .. } => break,
                Work::Block { then: Then::Loaded, .. } => return self.end_of_table(),
                _ => {}
            }
        }
        self.drop_frame();
        if self.work.is_empty() {
            self.result = value;
            return Ok(());
        }
        match value {
            Some(value) => self.deliver(Operand::Here(value)),
            None if self.in_a_block() => Ok(()),
            None => {
                self.remark(format_args!("a method without a value is asked for one, and gives 0"));
                self.deliver(Operand::Here(Value::Integer(0)))
            }
        }
    }

    /// Goes back to where a table was loaded that is through now.
    fn end_of_table(&mut self) -> Result<(), Why> {
        let afterwards = self.frame()?.afterwards.take();
        self.give_back(afterwards.as_ref().map_or(0, afterwards_bytes));
        self.drop_frame();
        self.table_is_loaded(afterwards)
    }

    /// Takes the newest frame away with all it has made.
    fn drop_frame(&mut self) {
        let Some(frame) = self.frames.pop() else { return };
        for &id in frame.made.iter().rev() {
            self.machine.tree.remove(id);
        }
        let slots: usize = frame.slots.iter().map(Slot::bytes).sum();
        self.give_back(size_of::<Frame>() + slots + frame.last.map_or(0, |last| last.bytes()) + frame.afterwards.as_ref().map_or(0, afterwards_bytes));
    }

    /// Puts something else into a local or an argument.
    pub fn set_slot(&mut self, run: u64, slot: u8, new: Slot) -> Result<(), Why> {
        self.has_room(new.bytes())?;
        let frame = self.frames.iter_mut().rev().find(|frame| frame.run == run).ok_or(Why::Gone)?;
        let slot = frame.slots.get_mut(usize::from(slot)).ok_or(Why::Gone)?;
        let (before, after) = (slot.bytes(), new.bytes());
        *slot = new;
        self.value_changed(before, after);
        Ok(())
    }

    /// Keeps account of a value in a slot that was changed in its place.
    pub fn value_changed(&mut self, before: usize, after: usize) {
        self.bytes = (self.bytes + after).saturating_sub(before);
    }

    // After a fault.

    /// Ends all that is running but so many frames, things that were given and
    /// pieces of work.
    fn fall_back(&mut self, (frames, operands, work): (usize, usize, usize)) {
        while self.frames.len() > frames {
            self.drop_frame();
        }
        while self.operands.len() > operands {
            self.pop();
        }
        self.work.truncate(work);
    }

    /// What fails while a table is loaded costs only the statement it is in,
    /// also if that is deep in methods the table has called. What fails
    /// elsewhere goes to whoever has asked.
    fn pass_over(&mut self, why: Why, floor: usize) -> Result<(), Why> {
        let table = self.frames.iter().skip(floor).rposition(|frame| frame.method.is_none());
        let Some(table) = table.filter(|_| !why.ends_everything()) else { return Err(why) };
        let table = floor + table;
        if table > 0 {
            // Nobody outside waits for what comes of this one.
            self.remark(format_args!("a statement of a table was passed over: {why}"));
        } else if self.loaded.faults.len() < FAULTS {
            let error = self.error(why);
            self.loaded.faults.push(error);
        } else {
            self.loaded.more_faults += 1;
        }
        self.go_on_behind_the_fault(table);
        Ok(())
    }

    /// Goes on with a table behind the statement that failed. If nobody can
    /// tell where that ends, the rest of the block it is in is lost.
    fn go_on_behind_the_fault(&mut self, table: usize) {
        // The blocks of the methods that were running go with them.
        let work = self.frames.get(table + 1).map_or(self.work.len(), |method| method.base);
        let operands = self.frames.get(table).map_or(0, |table| table.operands);
        self.fall_back((table + 1, operands, work));
        while !self.work.is_empty() && !self.in_a_block() {
            self.work.pop();
        }
        let Some(&Work::Block { end, .. }) = self.work.last() else { return };
        let depth = self.machine.limits.depth;
        let Some(frame) = self.frames.last_mut() else { return };
        let tree = &self.machine.tree;
        let next = self.machine.tables.get(usize::from(frame.table)).and_then(|table| {
            let scope = frame.scope;
            code::skip(&table.code, frame.statement, end, depth, |path| tree.arguments(scope, path))
        });
        let next = next.unwrap_or(end);
        let passed = next.saturating_sub(frame.statement);
        frame.at = next;
        frame.end = end;
        // In a loop this happens again and again, so it counts as well. If it
        // was too much, or took too long, the next step says so.
        self.steps = self.steps.saturating_add(passed / 4);
    }

    /// Notes an object that was made: a method takes it along when it ends.
    pub fn has_made(&mut self, id: NodeId) {
        match self.frames.last_mut() {
            Some(frame) if frame.method.is_some() => frame.made.push(id),
            _ => self.made.push(id),
        }
    }

    // Time.

    pub fn sleep(&mut self, ms: u64) -> Result<(), Why> {
        if ms > LONGEST_SLEEP {
            self.remark(format_args!("a sleep of {ms} ms was cut to {LONGEST_SLEEP}"));
        }
        self.pause(ms.min(LONGEST_SLEEP))
    }

    /// Sleeps for as long as there is time, and is an error if that was not
    /// long enough.
    pub fn pause(&mut self, ms: u64) -> Result<(), Why> {
        let left = self.time_left()?;
        self.host.sleep_ms(ms.min(left));
        self.time_left().map(|_| ())
    }

    pub fn stall(&mut self, us: u64) -> Result<(), Why> {
        if us > LONGEST_STALL {
            self.remark(format_args!("a stall of {us} us was cut to {LONGEST_STALL}"));
        }
        self.host.stall_us(us.min(LONGEST_STALL));
        self.time_left().map(|_| ())
    }

    /// Tells the system that something has happened to a device.
    pub fn notify(&mut self, id: NodeId, value: u32) {
        if !self.machine.notify(id, value) {
            self.remark(format_args!("there are too many notifications, and one was lost"));
        }
    }

    /// Writes a value for whoever writes tables.
    pub fn say(&mut self, value: &Value) {
        let text = match value {
            &Value::Name(id) => self.machine.tree.path_text(id),
            value => value.to_string(),
        };
        self.host.debug(&text);
    }
}

fn afterwards_bytes((value, target): &Afterwards) -> usize {
    value.bytes() + target.bytes()
}
