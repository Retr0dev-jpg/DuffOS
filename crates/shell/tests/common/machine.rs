//! Programs that are made up, and the pipes between them. They run at the
//! same time as the shell: whenever it waits, each of them does the next one
//! of its steps, or waits itself where a pipe has nothing or no room. If the
//! shell waits for something that cannot happen any more, the test is over
//! with that.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::rc::{Rc, Weak};

use duffos_fs::block::MemoryDisk;
use duffos_fs::fat32::Fat32;
use duffos_fs::{FileSystem, WriteMode};
use duffos_kcore::pipe::{Pipe, Room, There};
use duffos_shell::{Await, Awaited, Ends, Passed, ProgramEnd, Reads, Start, Started, Stream, Woken, Writes};

/// What a program does, one after the other.
#[derive(Clone)]
pub enum Step {
    /// It writes these bytes.
    Write(Vec<u8>),
    /// It writes this where the messages about errors go.
    Complain(String),
    /// It does nothing for a moment.
    Quiet,
    /// It reads, and the user types this line for it.
    Reads(&'static str),
    /// It reads one line, and writes it.
    Line,
    /// It writes all that it reads.
    Copy,
    /// It reads up to the end, and writes how many bytes that were.
    Count,
    /// It writes this again and again, and does not notice that nobody reads.
    Forever(String),
    /// It writes what a variable of its environment is.
    Variable(String),
    /// It leaves another one behind that has its output from it, and writes there faster
    /// than anybody reads. The shell knows nothing of that one.
    Leave,
    /// It does nothing until it is ended from outside.
    Hang,
    /// It is over.
    End(ProgramEnd),
}

/// The steps of a program that writes `text` and ends with `code`.
pub fn writes(text: &str, code: i32) -> Vec<Step> {
    vec![Step::Write(text.as_bytes().to_vec()), Step::End(ProgramEnd::Exited(code))]
}

/// The folder of the programs that every test can have.
pub const FOLDER: &str = "/bin";

/// What one of them does when it is started with these arguments.
fn steps_of(path: &str, arguments: &[String]) -> Option<Vec<Step>> {
    let name = path.strip_prefix(FOLDER)?.strip_prefix('/')?;
    let text = arguments.join(" ") + "\n";
    let first = || arguments.first().cloned().unwrap_or_default();
    Some(match name {
        // The words behind it, to one place or the other.
        "say.app" => vec![Step::Write(text.into())],
        "grumble.app" => vec![Step::Complain(text)],
        "cat.app" => vec![Step::Copy],
        // One line, and it is over.
        "line.app" => vec![Step::Line],
        "count.app" => vec![Step::Count],
        "yes.app" => vec![Step::Forever("y\n".repeat(STEP_BYTES / 2))],
        "value.app" => vec![Step::Variable(first())],
        "hang.app" => vec![Step::Hang],
        "exit.app" => vec![Step::Quiet, Step::End(ProgramEnd::Exited(first().parse().unwrap()))],
        "leave.app" => vec![Step::Leave, Step::Quiet],
        "crash.app" => vec![Step::End(ProgramEnd::Faulted("divided by zero".into()))],
        _ => return None,
    })
}

/// What the system of the tests lets run at the same time.
const MOST_PROGRAMS: usize = 8;
/// A program that did so many steps while the shell waited for something else
/// goes on for ever.
const MOST_ROUNDS: usize = 200_000;
/// So many bytes a program reads and writes in one step at the most.
const STEP_BYTES: usize = 4096;

struct Between {
    pipe: RefCell<Pipe<Vec<u8>>>,
    /// So much is written at once, or nothing.
    together: usize,
    /// Whoever reads finds something, whenever that is.
    is_flooded: Cell<bool>,
}

impl Between {
    /// Writes as much as there is room for. `None`: nobody reads any more.
    fn put(&self, data: &[u8]) -> Option<usize> {
        let mut done = 0;
        for part in data.chunks(self.together) {
            match self.pipe.borrow_mut().put(part) {
                Room::Enough => done += part.len(),
                Room::Broken if done == 0 => return None,
                Room::TooLittle | Room::Broken => break,
            }
        }
        Some(done)
    }

    fn take(&self, buffer: &mut [u8]) -> Passed {
        if self.is_flooded.get() {
            buffer.fill(b'b');
            return Passed::Bytes(buffer.len());
        }
        let mut pipe = self.pipe.borrow_mut();
        match pipe.look() {
            There::Bytes(_) => Passed::Bytes(pipe.take(buffer).0),
            There::Nothing { .. } => Passed::Nothing,
            There::End => Passed::Over,
        }
    }
}

/// The ends of a pipe. Each is closed when nobody has it any more.
struct Reader(Rc<Between>);
struct Writer(Rc<Between>);

impl Drop for Reader {
    fn drop(&mut self) {
        self.0.pipe.borrow_mut().close_reader();
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.0.pipe.borrow_mut().close_writer();
    }
}

/// What stands behind a stream.
enum Thing {
    Reads(Reader),
    Writes(Writer),
    /// A file by its path, and the place in it.
    File(String, Cell<u64>),
}

struct Opened {
    number: u32,
    thing: Thing,
}

impl Stream for Opened {
    fn id(&self) -> (u32, u32) {
        (0, self.number)
    }

    fn read(&self, buffer: &mut [u8]) -> Passed {
        match &self.thing {
            Thing::Reads(end) => end.0.take(buffer),
            _ => panic!("the shell reads from what is not for that"),
        }
    }

    fn write(&self, data: &[u8]) -> Passed {
        match &self.thing {
            Thing::Writes(end) => match end.0.put(data) {
                None => Passed::Over,
                Some(0) => Passed::Nothing,
                Some(count) => Passed::Bytes(count),
            },
            _ => panic!("the shell writes to what is not for that"),
        }
    }

    fn place(&self) -> Option<u64> {
        match &self.thing {
            Thing::File(_, place) => Some(place.get()),
            _ => None,
        }
    }

    fn is_a_pipe(&self) -> bool {
        !matches!(self.thing, Thing::File(..))
    }
}

struct Running {
    path: String,
    steps: VecDeque<Step>,
    /// `None`: it is at the end from the start.
    input: Option<Rc<Opened>>,
    is_typed_for: bool,
    /// The output, and where it complains. `None`: that goes nowhere.
    outputs: [Option<Rc<Opened>>; 2],
    variables: BTreeMap<String, String>,
    /// What it is about to write, and to which of the two.
    writing: (Vec<u8>, usize),
    has_read: usize,
    end: Option<ProgramEnd>,
}

/// What a program finds when it reads.
enum Found {
    Bytes(Vec<u8>),
    End,
    Nothing,
}

impl Running {
    fn read(&mut self, most: usize, volume: &mut Fat32<MemoryDisk>) -> Found {
        assert!(!self.is_typed_for, "{} waits for what nobody types", self.path);
        let mut buffer = vec![0; most];
        let count = match self.input.as_ref().map(|input| &input.thing) {
            None => 0,
            Some(Thing::Reads(end)) => match end.0.take(&mut buffer) {
                Passed::Bytes(count) => count,
                Passed::Nothing => return Found::Nothing,
                Passed::Over => 0,
            },
            Some(Thing::File(path, place)) => {
                let count = volume.read_at(path, place.get(), &mut buffer).unwrap();
                place.set(place.get() + count as u64);
                count
            }
            Some(Thing::Writes(_)) => panic!("{} was given what is not to be read", self.path),
        };
        buffer.truncate(count);
        self.has_read += count;
        if count == 0 { Found::End } else { Found::Bytes(buffer) }
    }

    /// Writes what is still to be written. `false`: there is no room.
    fn write(&mut self, volume: &mut Fat32<MemoryDisk>) -> bool {
        let (bytes, to) = &mut self.writing;
        let now = bytes.len().min(STEP_BYTES);
        let count = match self.outputs[*to].as_ref().map(|output| &output.thing) {
            // What nobody reads is written all the same.
            None => now,
            Some(Thing::Writes(end)) => end.0.put(&bytes[..now]).unwrap_or(now),
            Some(Thing::File(path, _)) => {
                FileSystem::write(volume, path, &bytes[..now], WriteMode::Append).unwrap();
                now
            }
            Some(Thing::Reads(_)) => panic!("{} was given what is not to be written", self.path),
        };
        bytes.drain(..count);
        count > 0
    }

    /// Does one step. `false`: it cannot go on at the moment.
    fn step(&mut self, volume: &mut Fat32<MemoryDisk>) -> bool {
        if !self.writing.0.is_empty() {
            return self.write(volume);
        }
        let step = self.steps.pop_front().unwrap_or(Step::End(ProgramEnd::Exited(0)));
        match step {
            Step::Write(bytes) => self.writing = (bytes, 0),
            Step::Complain(text) => self.writing = (text.into_bytes(), 1),
            Step::Quiet => {}
            Step::Leave => {
                if let Some(Thing::Writes(end)) = self.outputs[0].as_ref().map(|output| &output.thing) {
                    end.0.is_flooded.set(true);
                }
            }
            Step::Reads(_) | Step::Hang => {
                self.steps.push_front(step);
                return false;
            }
            Step::Line => match self.read(1, volume) {
                Found::Bytes(byte) => {
                    if byte != *b"\n" {
                        self.steps.push_front(Step::Line);
                    }
                    self.writing = (byte, 0);
                }
                Found::End => {}
                Found::Nothing => {
                    self.steps.push_front(Step::Line);
                    return false;
                }
            },
            Step::Copy | Step::Count => match self.read(STEP_BYTES, volume) {
                Found::Bytes(bytes) => {
                    if matches!(step, Step::Copy) {
                        self.writing = (bytes, 0);
                    }
                    self.steps.push_front(step);
                }
                Found::End if matches!(step, Step::Copy) => {}
                Found::End => self.writing = (format!("{}\n", self.has_read).into(), 0),
                Found::Nothing => {
                    self.steps.push_front(step);
                    return false;
                }
            },
            Step::Forever(ref text) => {
                self.writing = (text.clone().into_bytes(), 0);
                self.steps.push_front(step);
            }
            Step::Variable(name) => {
                let value = self.variables.get(&name).map_or("(none)", String::as_str);
                self.writing = (format!("{value}\n").into(), 0);
            }
            Step::End(end) => {
                // With that its ends of the pipes are closed.
                (self.input, self.outputs) = (None, [None, None]);
                self.end = Some(end);
            }
        }
        true
    }
}

/// Everything that runs, and what is open.
pub struct Machine {
    running: BTreeMap<u32, Running>,
    /// How many streams were opened. The number of each is behind the last.
    opened: u32,
    /// The number of the program that was started last.
    last_program: u32,
    /// So much is in a pipe at the most.
    pub pipe_bytes: usize,
    /// Those that were started last go first.
    pub is_backwards: bool,
    /// What a program does when it is asked to end. If this is empty it ends.
    pub last_steps: Vec<Step>,
    /// How often a program was asked to end.
    pub asked_to_end: usize,
    /// Every pipe there was, and is no more once nobody has an end of it.
    pipes: Vec<Weak<Between>>,
}

impl Machine {
    pub fn new() -> Self {
        Self {
            running: BTreeMap::new(),
            opened: 0,
            last_program: 100,
            pipe_bytes: 64 * 1024,
            is_backwards: false,
            last_steps: Vec::new(),
            asked_to_end: 0,
            pipes: Vec::new(),
        }
    }

    /// How many programs run.
    pub fn runs(&self) -> usize {
        self.running.values().filter(|program| program.end.is_none()).count()
    }

    /// How many pipes are open at one end or the other.
    pub fn open_pipes(&self) -> usize {
        self.pipes.iter().filter(|pipe| pipe.strong_count() > 0).count()
    }

    pub fn pipe(&mut self) -> Ends {
        let between = Rc::new(Between {
            pipe: RefCell::new(Pipe::new(vec![0; self.pipe_bytes], false)),
            together: (self.pipe_bytes / 4).clamp(1, STEP_BYTES),
            is_flooded: Cell::new(false),
        });
        self.pipes.push(Rc::downgrade(&between));
        let mut open = |thing| self.keep(thing);
        (open(Thing::Reads(Reader(between.clone()))), open(Thing::Writes(Writer(between))))
    }

    pub fn file(&mut self, path: &str, place: u64) -> Rc<dyn Stream> {
        self.keep(Thing::File(path.into(), Cell::new(place)))
    }

    /// Opens something, and remembers it as long as anybody has it.
    fn keep(&mut self, thing: Thing) -> Rc<dyn Stream> {
        self.opened += 1;
        let opened = Rc::new(Opened { number: self.opened, thing });
        OPEN.with_borrow_mut(|open| {
            open.retain(|other| other.strong_count() > 0);
            open.push(Rc::downgrade(&opened));
        });
        opened
    }

    /// Starts a program that does this, unless it is one of those in [`FOLDER`].
    pub fn start(&mut self, start: &Start<'_>, script: &mut Vec<Step>) -> Result<Started, String> {
        if self.running.len() == MOST_PROGRAMS {
            return Err("too many programs are running".into());
        }
        let steps = steps_of(start.path, start.arguments).unwrap_or_else(|| std::mem::take(script));
        let mut shown = None;
        let mut to = |writes: &Writes, machine: &mut Self| match writes {
            Writes::Nowhere => None,
            Writes::Shown => {
                let (_, writes) = shown.get_or_insert_with(|| machine.pipe());
                Some(opened(writes))
            }
            Writes::To(stream) => Some(opened(stream)),
        };
        let outputs = [to(&start.output, self), to(&start.errors, self)];
        let program = Running {
            path: start.path.into(),
            steps: steps.into(),
            input: match &start.input {
                Reads::From(stream) => Some(opened(stream)),
                Reads::Nothing | Reads::Typed => None,
            },
            is_typed_for: matches!(start.input, Reads::Typed),
            outputs,
            variables: start.variables.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect(),
            writing: (Vec::new(), 0),
            has_read: 0,
            end: None,
        };
        let typed_for = self.running.values().chain([&program]).filter(|program| program.is_typed_for && program.end.is_none());
        assert!(typed_for.count() < 2, "two programs read what the user types");
        self.last_program += 1;
        self.running.insert(self.last_program, program);
        Ok(Started { program: self.last_program, shown: shown.map(|(reads, _)| reads) })
    }

    pub fn how_it_ended(&mut self, program: u32) -> Option<ProgramEnd> {
        let end = self.running.get(&program).expect("the shell asks for a program that is gone").end.clone();
        if end.is_some() {
            self.running.remove(&program);
        }
        end
    }

    pub fn end(&mut self, program: u32) {
        self.asked_to_end += 1;
        if let Some(program) = self.running.get_mut(&program).filter(|program| program.end.is_none()) {
            program.writing.0.clear();
            program.steps = self.last_steps.clone().into();
            program.steps.push_back(Step::End(ProgramEnd::Killed));
        }
    }

    /// The user types a line for the program that waits for one: the line.
    fn typed(&mut self) -> Option<&'static str> {
        let mut waiting = self.running.values_mut().filter(|program| program.is_typed_for && program.writing.0.is_empty());
        let program = waiting.find(|program| matches!(program.steps.front(), Some(Step::Reads(_))))?;
        match program.steps.pop_front() {
            Some(Step::Reads(line)) => Some(line),
            _ => None,
        }
    }

    /// Whether this is so.
    fn is_so(&self, what: &Await) -> bool {
        match what {
            Await::End(number) => self.running[number].end.is_some(),
            Await::Read(stream) => match &opened(stream).thing {
                Thing::Reads(end) => {
                    end.0.is_flooded.get() || !matches!(end.0.pipe.borrow_mut().look(), There::Nothing { .. })
                }
                _ => true,
            },
            Await::Write(stream) => match &opened(stream).thing {
                Thing::Writes(end) => end.0.pipe.borrow_mut().look_for_room(end.0.together) != Room::TooLittle,
                _ => true,
            },
            Await::Question(stream) => match &opened(stream).thing {
                Thing::Writes(end) => end.0.pipe.borrow().is_asked(),
                _ => panic!("nobody can ask for that"),
            },
        }
    }

    /// Lets the programs go on until one of these things is so. Answers what
    /// the user has typed for one of them meanwhile. If the test has him press
    /// Ctrl+C at some time, the shell is to look for that now and then.
    pub fn wait(
        &mut self,
        things: &mut [Awaited],
        waits: bool,
        looks_up: bool,
        volume: &mut Fat32<MemoryDisk>,
    ) -> (Woken, Option<&'static str>) {
        for round in 0..MOST_ROUNDS {
            let mut goes_on = false;
            let mut numbers: Vec<u32> = self.running.keys().copied().collect();
            if self.is_backwards {
                numbers.reverse();
            }
            for number in numbers {
                if let Some(program) = self.running.get_mut(&number).filter(|program| program.end.is_none()) {
                    goes_on |= program.step(volume);
                }
            }
            for thing in things.iter_mut() {
                thing.happened = self.is_so(&thing.what);
            }
            if things.iter().any(|thing| thing.happened) || !waits {
                return (Woken::Up, None);
            }
            if let Some(line) = self.typed() {
                return (Woken::Typed, Some(line));
            }
            if looks_up && (!goes_on || round > 100) {
                return (Woken::Up, None);
            }
            assert!(goes_on, "the shell waits for ever");
        }
        panic!("a program goes on for ever, and nobody ends it");
    }
}

thread_local! {
    /// Everything that is open, so that a stream which comes back from the
    /// shell is known again.
    static OPEN: RefCell<Vec<Weak<Opened>>> = const { RefCell::new(Vec::new()) };
}

/// What a stream is that comes back from the shell.
fn opened(stream: &Rc<dyn Stream>) -> Rc<Opened> {
    OPEN.with_borrow(|open| open.iter().filter_map(Weak::upgrade).find(|opened| opened.id() == stream.id()))
        .expect("the shell has what was never opened")
}
