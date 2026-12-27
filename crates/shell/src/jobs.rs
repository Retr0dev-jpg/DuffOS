//! The programs that run, in front and in the background, and what the shell
//! does for them meanwhile.
//!
//! Neighbours in a pipeline have a pipe of the system between them, and what
//! goes through it is none of the shell's business. But what a program writes
//! for the window, for a file or for a command, or where others write as well,
//! and what it reads out of the memory of the shell, has to be handed on. Each of
//! these is a [`Flow`].
//! Whenever the shell waits for something, it waits for all of them as well
//! ([`carry_on`]), so none of the programs waits for one of the others in
//! vain: it does not matter in which order they read and write.

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::mem;

use duffos_lang::{Plain, Word, said, t, tf, tr};

use crate::Env;
use crate::io::{Filled, Io, Kept, Lost, Source, StreamTarget, Target};
use crate::output::{FAILED, Output, Utf8Decoder};
use crate::programs::{Await, Awaited, Passed, ProgramEnd, Stream, Woken};
use crate::run::State;

/// How a program ended that was ended by somebody else or by the system. The
/// numbers are those of other shells.
const KILLED: i32 = 137;
const FAULTED: i32 = 139;

/// What a program writes is taken in pieces of this size.
const PIECE_BYTES: usize = 16 * 1024;
/// More than this is in no pipe. Whoever has taken so much out of one has
/// taken something that was written meanwhile.
const PIPE_BYTES: usize = 64 * 1024;
/// So many jobs of a script are kept after their end for a `wait`.
const MOST_OVER: usize = 64;

/// One program of a job.
pub(crate) struct Program {
    /// The number the system knows it by.
    pub number: u32,
    pub name: Rc<str>,
    /// Where it is told what has become of it.
    pub err: Target,
    end: Option<ProgramEnd>,
    /// This shell has asked for it to be ended.
    was_ended: bool,
    /// Something that it has written did not get where it was to go.
    is_lost: bool,
    /// It does the work of a command, and says like that what goes wrong: how it
    /// ended needs no words.
    pub says_it: bool,
}

impl Program {
    pub fn new(number: u32, name: &str, err: Target) -> Self {
        Self {
            number,
            name: name.into(),
            err,
            end: None,
            was_ended: false,
            is_lost: false,
            says_it: false,
        }
    }

    fn runs(&self) -> bool {
        self.end.is_none()
    }

    /// The number that says how it has ended.
    fn status(&self) -> i32 {
        match &self.end {
            // It may have been ended because of that.
            Some(ProgramEnd::Exited(0) | ProgramEnd::Killed) if self.is_lost => FAILED,
            Some(ProgramEnd::Exited(code)) => *code,
            Some(ProgramEnd::Faulted(_)) => FAULTED,
            Some(ProgramEnd::Killed) | None => KILLED,
        }
    }

    fn end(&mut self, env: &mut dyn Env) {
        if self.runs() && !self.was_ended {
            self.was_ended = true;
            env.end(self.number);
        }
    }
}

/// What the shell hands on for a program, which is named by its place in the
/// job. It is over with the program at the latest.
pub(crate) enum Flow {
    /// What the program writes.
    Out {
        of: usize,
        from: Rc<dyn Stream>,
        to: Target,
        decoder: Utf8Decoder,
    },
    /// What the program writes, to a stream that is not for it alone: others
    /// write there before it or after it, or the shell was given it. If nobody
    /// reads that any more, the program is ended, as with a `Watch`.
    Pass {
        of: usize,
        /// `None` once all of it was read.
        from: Option<Rc<dyn Stream>>,
        to: Rc<StreamTarget>,
        /// There was no room for this yet.
        held: Vec<u8>,
    },
    /// What the program reads, out of the memory of the shell. It gets the
    /// next piece when it asks for it: what it does not want is for whoever
    /// reads after it.
    In {
        of: usize,
        from: Rc<RefCell<Source>>,
        /// `None` once there is no more.
        to: Option<Rc<dyn Stream>>,
        /// The end that the program reads from.
        back: Rc<dyn Stream>,
        /// The program has asked, and it is this that has nothing yet.
        later: Option<Rc<dyn Stream>>,
    },
    /// The program reads a file. Whoever reads after it goes on where it
    /// stopped.
    Place {
        of: usize,
        file: Rc<dyn Stream>,
        source: Rc<RefCell<Source>>,
    },
    /// The program writes into a pipe, and whoever read from it is over: the
    /// program at the place `reader`, or a command. A program that writes for
    /// nobody has nothing left to do, and is ended. On other systems the
    /// signal SIGPIPE does that.
    Watch {
        of: usize,
        from: Rc<dyn Stream>,
        reader: Option<usize>,
        /// How much was taken out of the pipe since then.
        taken: usize,
        /// All of it was, so what comes now was written after that.
        is_empty: bool,
    },
}

impl Flow {
    /// The end of what a program writes, on its way to a target.
    pub fn out(of: usize, from: Rc<dyn Stream>, to: Target) -> Self {
        match to {
            Target::Stream(to) => Flow::Pass {
                of,
                from: Some(from),
                to,
                held: Vec::new(),
            },
            to => Flow::Out {
                of,
                from,
                to,
                decoder: Utf8Decoder::default(),
            },
        }
    }

    pub fn watch(of: usize, from: Rc<dyn Stream>, reader: Option<usize>) -> Self {
        Flow::Watch {
            of,
            from,
            reader,
            taken: 0,
            is_empty: false,
        }
    }

    /// What has to happen before something can be done.
    fn waits_for(&self, programs: &[Program]) -> Option<Await> {
        match self {
            Flow::Out { from, .. } => Some(Await::Read(from.clone())),
            Flow::Pass { from, held, .. } if held.is_empty() => from.clone().map(Await::Read),
            Flow::Pass { to, .. } => Some(Await::Write(to.stream.clone())),
            Flow::In { later: Some(stream), .. } => Some(Await::Read(stream.clone())),
            Flow::In { to, .. } => to.clone().map(Await::Question),
            Flow::Place { .. } => None,
            Flow::Watch { from, reader, .. } => {
                let is_read = reader.is_some_and(|reader| programs[reader].runs());
                (!is_read).then(|| Await::Read(from.clone()))
            }
        }
    }
}

/// How many pieces of what a program writes are taken at once. What one has
/// written that is over is all there, and in no more pieces than these: what comes
/// after them is of somebody who has the end of the pipe from it, and does not count.
fn pieces_of(program: &Program, is_time: bool) -> usize {
    if program.runs() { usize::from(is_time) } else { 2 * PIPE_BYTES / PIECE_BYTES }
}

/// What the flows share while something is handed on.
struct Carrier<'a> {
    things: &'a [Awaited],
    buffer: Vec<u8>,
    env: &'a mut dyn Env,
    state: &'a mut State,
    /// What did not get where it was to go: the name of the program, where
    /// that is told, and what it was.
    lost: Vec<(Rc<str>, Target, Lost)>,
}

impl Carrier<'_> {
    fn has_happened(&self, what: &Await) -> bool {
        self.things.iter().any(|thing| thing.happened && thing.what == *what)
    }

    /// Does for a flow what can be done without waiting. `false`: it is over.
    fn carry(&mut self, flow: &mut Flow, programs: &mut [Program]) -> bool {
        let is_time = flow.waits_for(programs).is_some_and(|what| self.has_happened(&what));
        match flow {
            Flow::Out { of, from, to, decoder } => {
                let program = &mut programs[*of];
                for _ in 0..pieces_of(program, is_time) {
                    match from.read(&mut self.buffer) {
                        Passed::Bytes(count) => self.hand_on(count, to, decoder, program),
                        Passed::Nothing if program.runs() => return true,
                        Passed::Nothing | Passed::Over => {
                            self.end_of_output(to, decoder, program);
                            return false;
                        }
                    }
                }
                if !program.runs() {
                    self.end_of_output(to, decoder, program);
                }
                program.runs()
            }
            Flow::Pass { of, from, to, held } => {
                let program = &mut programs[*of];
                if let Some(reads) = from.as_ref().filter(|_| held.is_empty() || !program.runs()) {
                    let mut is_over = !program.runs();
                    for _ in 0..pieces_of(program, is_time) {
                        match reads.read(&mut self.buffer) {
                            Passed::Bytes(count) => held.extend_from_slice(&self.buffer[..count]),
                            Passed::Nothing => break,
                            Passed::Over => {
                                is_over = true;
                                break;
                            }
                        }
                    }
                    if is_over {
                        *from = None;
                    }
                }
                if !held.is_empty() {
                    match to.stream.write(held) {
                        Passed::Bytes(count) => drop(held.drain(..count.min(held.len()))),
                        Passed::Nothing => {}
                        Passed::Over => {
                            program.end(self.env);
                            return false;
                        }
                    }
                }
                from.is_some() || !held.is_empty()
            }
            Flow::In { of, from, to, back, later } => {
                let program = &programs[*of];
                if !program.runs() {
                    let mut left = Vec::new();
                    while let Passed::Bytes(count) = back.read(&mut self.buffer) {
                        left.extend_from_slice(&self.buffer[..count]);
                    }
                    from.borrow_mut().give_back(left);
                    return false;
                }
                let Some(writer) = to.as_ref().filter(|_| is_time) else {
                    return true;
                };
                *later = None;
                let filled = from.borrow_mut().fill(false, self.env);
                match filled {
                    Ok(Filled::Something) => from.borrow_mut().offer(|bytes| match writer.write(bytes) {
                        Passed::Bytes(count) => count,
                        Passed::Nothing | Passed::Over => 0,
                    }),
                    Ok(Filled::Later(stream)) => *later = Some(stream),
                    Ok(Filled::End) => *to = None,
                    Err((shown, error)) => {
                        *to = None;
                        self.lost.push((program.name.clone(), program.err.clone(), Lost::File(shown, error)));
                    }
                }
                true
            }
            Flow::Place { of, file, source } => {
                let runs = programs[*of].runs();
                if !runs && let Some(place) = file.place() {
                    source.borrow_mut().go_to(place);
                }
                runs
            }
            Flow::Watch { of, from, reader, taken, is_empty } => {
                if reader.is_some_and(|reader| programs[reader].runs()) {
                    return programs[*of].runs();
                }
                while programs[*of].runs() {
                    match from.read(&mut self.buffer) {
                        Passed::Bytes(count) => *taken += count,
                        Passed::Nothing => {
                            *is_empty = true;
                            return true;
                        }
                        Passed::Over => return false,
                    }
                    if *is_empty || *taken > PIPE_BYTES {
                        programs[*of].end(self.env);
                        return false;
                    }
                }
                false
            }
        }
    }

    /// Does something with where the output of a program goes.
    fn at_the_target(
        &mut self,
        to: &Target,
        decoder: &mut Utf8Decoder,
        program: &mut Program,
        work: impl FnOnce(&mut Output<'_>, &[u8]) -> Result<(), Lost>,
    ) {
        let io = Io {
            input: None,
            out: to.clone(),
            err: program.err.clone(),
        };
        let mut output = Output::new(self.env, self.state, io, None);
        mem::swap(&mut output.decoder, decoder);
        let result = work(&mut output, &self.buffer);
        mem::swap(&mut output.decoder, decoder);
        if let Err(lost) = result {
            program.is_lost = true;
            self.lost.push((program.name.clone(), program.err.clone(), lost));
        }
        if to.failed() {
            // It would go on for nothing.
            program.end(self.env);
        }
    }

    fn hand_on(&mut self, count: usize, to: &Target, decoder: &mut Utf8Decoder, program: &mut Program) {
        self.at_the_target(to, decoder, program, |output, buffer| output.write(&buffer[..count]));
    }

    fn end_of_output(&mut self, to: &Target, decoder: &mut Utf8Decoder, program: &mut Program) {
        self.at_the_target(to, decoder, program, |output, _| {
            // The last character may have no end.
            output.end_of_bytes();
            to.flush(output.env())
        });
    }
}

/// Programs that were started together.
struct Job {
    id: u32,
    /// `None`: it is in front, and somebody waits for it.
    entry: Option<Entry>,
    programs: Vec<Program>,
    flows: Vec<Flow>,
}

/// How a job in the background stands in the list.
struct Entry {
    /// The number behind `%`.
    number: u32,
    /// The shell that has started it.
    shell: u32,
    /// What was typed.
    text: Rc<str>,
}

impl Job {
    fn is_over(&self) -> bool {
        self.flows.is_empty() && !self.programs.iter().any(Program::runs)
    }

    /// How it goes, in a word or two.
    fn state(&self) -> String {
        if !self.is_over() {
            return tr("running").into();
        }
        match self.programs.last().and_then(|program| program.end.as_ref()) {
            Some(ProgramEnd::Exited(0)) => tr("done").into(),
            Some(ProgramEnd::Exited(code)) => tf!("ended with code {code}", code = code),
            Some(ProgramEnd::Faulted(reason)) => tf!("the system ended it: {reason}", reason = reason),
            Some(ProgramEnd::Killed) | None => tr("was ended").into(),
        }
    }

    /// Its line in the list.
    fn line(&self) -> Option<String> {
        let entry = self.entry.as_ref()?;
        Some(format!("[{}] {}  {}\n", entry.number, self.state(), entry.text))
    }
}

/// What is known of all programs that a prompt has started, and of those
/// that the scripts in it have.
#[derive(Clone, Default)]
pub struct Jobs(Rc<RefCell<All>>);

#[derive(Default)]
struct All {
    jobs: Vec<Job>,
    /// The last numbers that were given to a job and to a shell.
    last_id: u32,
    last_shell: u32,
    /// How often something was handed on.
    turn: usize,
}

impl Jobs {
    /// What the programs wait for that the shell has to do something about.
    pub fn awaited(&self) -> Vec<Awaited> {
        let mut things = Vec::new();
        for job in &self.0.borrow().jobs {
            let ends = job.programs.iter().filter(|program| program.runs()).map(|program| Await::End(program.number));
            let flows = job.flows.iter().filter_map(|flow| flow.waits_for(&job.programs));
            things.extend(ends.chain(flows).map(Awaited::new));
        }
        things
    }

    /// Does what can be done now that these things have happened, while the
    /// prompt waits for a line. What is shown ends with the end of a line.
    pub fn go_on(&self, things: &[Awaited], env: &mut dyn Env) {
        let mut state = State::new(self.clone());
        self.carry(things, env, &mut state);
        if !state.at_line_start {
            env.print("\n");
        }
    }

    fn carry(&self, things: &[Awaited], env: &mut dyn Env, state: &mut State) {
        let (mut jobs, turn) = {
            let mut all = self.0.borrow_mut();
            all.turn = all.turn.wrapping_add(1);
            (mem::take(&mut all.jobs), all.turn)
        };
        let mut carrier = Carrier {
            things,
            buffer: if jobs.iter().any(|job| !job.flows.is_empty()) { alloc::vec![0; PIECE_BYTES] } else { Vec::new() },
            env,
            state,
            lost: Vec::new(),
        };
        // Two of them can write to one pipe, and the first one takes all the room
        // that there is. So another one is the first each time.
        let first = turn % jobs.len().max(1);
        let (before, after) = jobs.split_at_mut(first);
        for job in after.iter_mut().chain(before) {
            for program in job.programs.iter_mut().filter(|program| program.runs()) {
                if carrier.has_happened(&Await::End(program.number)) {
                    program.end = carrier.env.how_it_ended(program.number);
                }
            }
            let programs = &mut job.programs;
            job.flows.retain_mut(|flow| carrier.carry(flow, programs));
        }
        let Carrier { env, state, lost, .. } = carrier;
        self.0.borrow_mut().jobs = jobs;
        for (name, err, lost) in lost {
            let mut output = about(&name, err, env, state);
            output.lost(lost);
            output.flush();
        }
    }

    /// A number for a shell, so that its jobs are told from those of others.
    pub(crate) fn new_shell(&self) -> u32 {
        let mut all = self.0.borrow_mut();
        all.last_shell += 1;
        all.last_shell
    }

    /// Makes a job that has no programs yet, and answers its number here. One
    /// in the background has the shell that starts it, and what was typed.
    pub(crate) fn begin(&self, background: Option<(u32, &Rc<str>)>) -> u32 {
        let mut all = self.0.borrow_mut();
        let all = &mut *all;
        all.last_id += 1;
        let entry = background.map(|(shell, text)| {
            // Nobody may ever ask how these have ended.
            let over = |job: &Job| job.entry.is_some() && job.is_over();
            if all.jobs.iter().filter(|job| over(job)).count() >= MOST_OVER
                && let Some(oldest) = all.jobs.iter().position(over)
            {
                all.jobs.remove(oldest);
            }
            let numbers = all.jobs.iter().filter_map(|job| job.entry.as_ref()).map(|entry| entry.number);
            Entry {
                number: numbers.max().unwrap_or(0) + 1,
                shell,
                text: text.clone(),
            }
        });
        all.jobs.push(Job {
            id: all.last_id,
            entry,
            programs: Vec::new(),
            flows: Vec::new(),
        });
        all.last_id
    }

    fn with<T>(&self, id: u32, work: impl FnOnce(&mut Job) -> T) -> Option<T> {
        self.0.borrow_mut().jobs.iter_mut().find(|job| job.id == id).map(work)
    }

    /// How many programs the job has: the place that the next one gets.
    pub(crate) fn next_place(&self, id: u32) -> usize {
        self.with(id, |job| job.programs.len()).unwrap_or(0)
    }

    /// Adds a program that was started.
    pub(crate) fn add(&self, id: u32, program: Program, flows: Vec<Flow>) {
        self.with(id, |job| {
            job.programs.push(program);
            job.flows.extend(flows);
        });
    }

    /// The program at this place does the work of a command.
    pub(crate) fn says_it(&self, id: u32, place: usize) {
        self.with(id, |job| job.programs[place].says_it = true);
    }

    pub(crate) fn add_flow(&self, id: u32, flow: Flow) {
        self.with(id, |job| job.flows.push(flow));
    }

    /// Lets go of the flow out of this stream, because a command reads from it
    /// now. `false` if that is over.
    pub(crate) fn drop_flow(&self, id: u32, stream: &Rc<dyn Stream>) -> bool {
        let is_it = |flow: &Flow| matches!(flow, Flow::Out { from, .. } if from.id() == stream.id());
        self.with(id, |job| {
            let place = job.flows.iter().position(is_it);
            place.map(|place| job.flows.remove(place)).is_some()
        })
        .unwrap_or(false)
    }

    /// Whether a program still writes to this place in memory.
    pub(crate) fn fills(&self, kept: &Rc<RefCell<Kept>>) -> bool {
        let is_it = |flow: &Flow| matches!(flow, Flow::Out { to: Target::Kept(to), .. } if Rc::ptr_eq(to, kept));
        self.0.borrow().jobs.iter().any(|job| job.flows.iter().any(is_it))
    }

    /// Asks for all programs of a job to be ended.
    pub(crate) fn end(&self, id: u32, env: &mut dyn Env) {
        self.with(id, |job| job.programs.iter_mut().for_each(|program| program.end(env)));
    }

    /// Forgets what the programs of a job have written for whoever has not read
    /// it yet, and perhaps never does.
    fn forget_the_rest(&self, id: u32) {
        self.with(id, |job| job.flows.retain(|flow| !matches!(flow, Flow::Pass { .. })));
    }

    pub(crate) fn is_over(&self, id: u32) -> bool {
        self.with(id, |job| job.is_over()).unwrap_or(true)
    }

    /// Makes a job in the background one that somebody waits for, and answers
    /// what was typed for it.
    pub(crate) fn bring_to_front(&self, id: u32) -> Option<Rc<str>> {
        self.with(id, |job| job.entry.take()).flatten().map(|entry| entry.text)
    }

    /// The jobs in the background that one of these shells has started, the
    /// oldest first.
    pub(crate) fn of_shells(&self, shells: &[u32]) -> Vec<u32> {
        let all = self.0.borrow();
        let is_theirs = |job: &&Job| job.entry.as_ref().is_some_and(|entry| shells.contains(&entry.shell));
        all.jobs.iter().filter(is_theirs).map(|job| job.id).collect()
    }

    /// The number behind `%` of a job.
    pub(crate) fn number_of(&self, id: u32) -> Option<u32> {
        self.with(id, |job| job.entry.as_ref().map(|entry| entry.number)).flatten()
    }

    /// Finds one among these jobs by what somebody has typed: `%2`, `%%`,
    /// `%-`, how its text begins, or the number of a program.
    pub(crate) fn find(&self, jobs: &[u32], word: &str) -> Option<u32> {
        let Some(name) = word.strip_prefix('%') else {
            let number: u32 = word.parse().ok()?;
            return jobs.iter().copied().rfind(|&id| {
                self.with(id, |job| job.programs.iter().any(|program| program.number == number)) == Some(true)
            });
        };
        match name {
            "" | "%" | "+" => jobs.last().copied(),
            "-" => jobs.iter().rev().nth(1).copied(),
            _ => match name.parse() {
                Ok(number) => jobs.iter().copied().find(|&id| self.number_of(id) == Some(number)),
                Err(_) => jobs.iter().copied().rfind(|&id| {
                    self.with(id, |job| job.entry.as_ref().is_some_and(|entry| entry.text.starts_with(name))) == Some(true)
                }),
            },
        }
    }

    /// The line of a job in the list.
    pub(crate) fn line(&self, id: u32) -> Option<String> {
        self.with(id, |job| job.line()).flatten()
    }

    /// The number of the last program of a job.
    pub(crate) fn program(&self, id: u32) -> Option<u32> {
        self.with(id, |job| job.programs.last().map(|program| program.number)).flatten()
    }

    /// How a job that is over has ended, for whoever asks with a number.
    pub(crate) fn status(&self, id: u32) -> i32 {
        self.with(id, |job| job.programs.last().map_or(0, Program::status)).unwrap_or(0)
    }

    /// Takes a job out of the list.
    pub(crate) fn remove(&self, id: u32) {
        self.0.borrow_mut().jobs.retain(|job| job.id != id);
    }

    /// The lines of the jobs of a shell that are over, which are out of the
    /// list then, like those that are left of shells that are over themselves.
    pub(crate) fn told(&self, shell: u32) -> String {
        let mut lines = String::new();
        self.0.borrow_mut().jobs.retain(|job| {
            let is_over = job.is_over();
            if is_over && job.entry.as_ref().is_some_and(|entry| entry.shell == shell) {
                lines.extend(job.line());
            }
            !is_over
        });
        lines
    }
}

/// What says something about a program where the messages about it go. That can
/// be a file which nobody else writes to any more, so it has to be flushed.
fn about<'a>(name: &str, err: Target, env: &'a mut dyn Env, state: &'a mut State) -> Output<'a> {
    let io = Io {
        input: None,
        out: Target::Nowhere,
        err,
    };
    let mut output = Output::new(env, state, io, None);
    output.of_program(name);
    output
}

/// Hands on what programs read and write, as far as that can be done now.
/// With `waits`, it waits until something can be. Answers whether `what` has
/// happened.
pub(crate) fn carry_on(what: Option<&Await>, waits: bool, env: &mut dyn Env, state: &mut State) -> bool {
    let jobs = state.jobs.clone();
    let mut things = jobs.awaited();
    let count = things.len();
    things.extend(what.cloned().map(Awaited::new));
    if things.is_empty() {
        return false;
    }
    if env.wait(&mut things, waits) == Woken::Typed {
        state.at_line_start = true;
    }
    if things[..count].iter().any(|thing| thing.happened) {
        jobs.carry(&things[..count], env, state);
    }
    things.get(count).is_some_and(|thing| thing.happened)
}

/// Waits until a job is over. Ctrl+C ends the job if it is `in_front`, and
/// else only the wait: `false` then.
pub(crate) fn wait_until_over(id: u32, in_front: bool, env: &mut dyn Env, state: &mut State) -> bool {
    let jobs = state.jobs.clone();
    while !jobs.is_over(id) {
        if state.interrupted {
            if !in_front {
                return false;
            }
            jobs.end(id, env);
            jobs.forget_the_rest(id);
        }
        carry_on(None, true, env, state);
        state.interrupted |= env.interrupted();
    }
    true
}

/// Takes a job that is over out of the list, and says how its programs have
/// ended. Whoever asks for that himself (`tested`) needs no words for a
/// number. Answers the numbers.
pub(crate) fn close(id: u32, tested: bool, env: &mut dyn Env, state: &mut State) -> Vec<i32> {
    let jobs = state.jobs.clone();
    let programs = jobs.with(id, |job| mem::take(&mut job.programs)).unwrap_or_default();
    jobs.remove(id);
    programs.iter().map(|program| tell(program, tested, env, state)).collect()
}

fn tell(program: &Program, tested: bool, env: &mut dyn Env, state: &mut State) -> i32 {
    let mut output = about(&program.name, program.err.clone(), env, state);
    match &program.end {
        Some(ProgramEnd::Exited(code)) => {
            if *code != 0 && !tested && !program.says_it {
                output.failure(&said!("ended with code {code}", code = Plain(code)));
            }
        }
        Some(ProgramEnd::Faulted(reason)) => {
            output.failure(&said!("the system ended it: {reason}", reason = Plain(reason)));
        }
        // What was asked for here needs no words.
        Some(ProgramEnd::Killed) | None if program.was_ended => {}
        Some(ProgramEnd::Killed) | None => output.failure(&Word(t!("was ended from outside"))),
    }
    output.flush();
    program.status()
}
