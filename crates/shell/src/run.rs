//! Runs the tree of commands that [`crate::syntax`] has made of a text.
//!
//! The commands of the shell run one after the other: the first one of a
//! pipeline to its end before the second one begins, with what is between
//! them in memory. The programs of a pipeline are all started before the
//! first command begins, and run at the same time. Whenever a command has to
//! wait for one of them, or the shell for the last of them, all of them get
//! what they wait for ([`crate::jobs`]). `( )`, `$( )` and the parts of a
//! pipeline work on a copy of the shell, so that nothing they change stays.

use alloc::boxed::Box;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::mem;

use duffos_fs::FsError;
use duffos_lang::{self as lang, Plain, Said, Say, said, t};

use crate::commands::{self, Command};
use crate::io::{self, Given, Io, Kept, LooksAfter, MAX_KEPT, NOWHERE, Source, Target};
use crate::jobs::{self, Flow, Jobs, Program};
use crate::lex::Word;
use crate::memory::{Memory, NO_MEMORY, Room};
use crate::output::{About, FAILED, Output, WRONG_CALL};
use crate::programs::{Reads, Start, Stream, Writes};
use crate::script::{self, is_script};
use crate::stack::{Stack, TOO_DEEP};
use crate::syntax::{self, Join, Kind, Move, Node, Simple, SyntaxError, Tree, What};
use crate::vars::{Arguments, Variable, Variables};
use crate::{Env, Outcome, Shell, file_to_run};

/// How a command ended that could not be started, one that is not known, and
/// one that was stopped with Ctrl+C. The numbers are those of other shells.
const NOT_STARTED: i32 = 126;
pub(crate) const NOT_FOUND: i32 = 127;
pub(crate) const INTERRUPTED: i32 = 130;

/// What everything that runs for one line of the prompt has in common.
pub(crate) struct State {
    /// Whether the last thing shown in the terminal ended a line.
    pub at_line_start: bool,
    /// Ctrl+C was pressed while something ran.
    pub interrupted: bool,
    /// What runs was typed at the prompt, by somebody who is there to answer
    /// a question.
    pub typed: bool,
    /// The script that runs, as it was named. `None` at the prompt.
    pub file: Option<Rc<str>>,
    /// The line of it, or of what was typed, that runs.
    pub line: u32,
    pub stack: Stack,
    /// How many loops are around what runs, as far as `break` can see.
    pub loops: u32,
    /// The words that were put together last had a `$(...)` in them.
    pub substituted: bool,
    /// How much output is kept in memory.
    pub kept: Memory,
    /// The programs that run.
    pub jobs: Jobs,
}

impl State {
    /// To be called where a line begins.
    pub fn new(jobs: Jobs) -> Self {
        Self {
            at_line_start: true,
            interrupted: false,
            typed: false,
            file: None,
            line: 1,
            stack: Stack::new(),
            loops: 0,
            substituted: false,
            kept: Memory::with_most(MAX_KEPT),
            jobs,
        }
    }
}

/// Why the commands that would come next do not run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Leave {
    /// `break`: this many loops end.
    Break(u32),
    /// `continue`: all but the outermost of this many loops end, and that
    /// one goes on with its next turn.
    Continue(u32),
    /// `return`: the function or the file that was read with `.` ends.
    Return,
    /// `exit`: the shell ends.
    Exit,
    /// Something went wrong that a script cannot go on after, such as a sum
    /// with a mistake. It ends the script, and at the prompt the line.
    Failed,
    /// Everything ends: Ctrl+C was pressed, or there was a limit that the
    /// next command would only meet again.
    Stopped,
    /// The computer is to be turned off or restarted.
    Power(Outcome),
}

/// What a command asks the shell to do when it is over.
#[derive(Debug)]
pub(crate) enum Request {
    Leave(Leave),
    /// Runs a text as commands.
    Commands(String),
    /// Runs the commands in a file in this very shell: the path of the file,
    /// and how it was named.
    File { path: String, shown: String },
    /// Runs the program at this path, which does the work of the command: the first word
    /// is the name of the command. What went wrong it says itself.
    Program { path: &'static str, words: Vec<String>, _room: Room },
    /// Runs these words as a command that has these variables, all of them
    /// exported, and no others.
    With { variables: Variables, words: Vec<String>, _room: Room },
}

/// A function, with the script it stands in.
#[derive(Clone)]
pub(crate) struct Function {
    body: Rc<Tree>,
    file: Option<Rc<str>>,
}

/// What can be switched on with `set`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Switches {
    /// `-e`: a command that fails ends the script.
    pub stop_on_errors: bool,
    /// `-f`: patterns are not looked up among the files.
    pub no_patterns: bool,
    /// `-u`: a variable that has no value is an error.
    pub unset_is_an_error: bool,
    /// `-x`: every command is shown before it runs.
    pub trace: bool,
}

impl Switches {
    /// The switch with this letter.
    pub fn by_letter(&mut self, letter: char) -> Option<&mut bool> {
        match letter {
            'e' => Some(&mut self.stop_on_errors),
            'f' => Some(&mut self.no_patterns),
            'u' => Some(&mut self.unset_is_an_error),
            'x' => Some(&mut self.trace),
            _ => None,
        }
    }

    /// The letters of those that are on.
    pub fn letters(mut self) -> String {
        "efux".chars().filter(|&letter| self.by_letter(letter).is_some_and(|on| *on)).collect()
    }
}

/// What the first word of a command names.
enum Found {
    Function(Function),
    Command(&'static Command),
    /// The file of a program or of a script, by its path.
    Program(String),
    Script(String),
}

/// A part of a pipeline.
enum Stage<'t> {
    /// Commands of the shell, or a script.
    Commands(&'t Node),
    Program(Box<Prepared<'t>>),
    /// It did not come to run, which has been told, and this is how it ended.
    Over(i32),
}

/// A program that is about to be started, with the shell in which that is to
/// happen.
struct Prepared<'t> {
    shell: Box<Shell>,
    moves: &'t [Move],
    line: u32,
    path: String,
    words: Vec<String>,
    _room: Room,
    /// See [`Program::says_it`].
    says_it: bool,
}

/// What stands between two parts of a pipeline: a pipe if one of them is a
/// program, and else what the first of them has left in memory.
#[derive(Default)]
struct Joint {
    reads: Option<Rc<dyn Stream>>,
    writes: Option<Rc<dyn Stream>>,
    kept: Option<Rc<RefCell<Kept>>>,
}

/// A variable that a command has another value of: its name, what it was
/// before, and the room that takes.
type Before<'s> = (&'s str, Option<Variable>, Room);

/// A shell that runs something, with the system it does it on.
pub(crate) struct Run<'a> {
    pub shell: &'a mut Shell,
    pub env: &'a mut dyn Env,
    pub state: &'a mut State,
}

impl Run<'_> {
    /// Does something inside of what is being done, if that does not go
    /// too deep and there is memory for it.
    pub fn deeper<T>(&mut self, io: &Io, work: impl FnOnce(&mut Self) -> Result<T, Leave>) -> Result<T, Leave> {
        if self.state.stack.is_full() {
            return Err(self.give_up(io, &TOO_DEEP));
        }
        if self.shell.memory.is_full() {
            return Err(self.give_up(io, &NO_MEMORY));
        }
        work(self)
    }

    /// Shows an error that ends everything that runs. With `Failed` a script
    /// that starts itself twice would try all ways to come down here again.
    fn give_up(&mut self, io: &Io, reason: &dyn Say) -> Leave {
        self.fail(io, reason);
        Leave::Stopped
    }

    /// Shows an error that ends the script, or at the prompt the line.
    pub fn fail(&mut self, io: &Io, reason: &dyn Say) -> Leave {
        self.output(io, None).failure(reason);
        self.shell.status = WRONG_CALL;
        Leave::Failed
    }

    /// Shows something that is wrong, and no reason to end anything.
    pub fn tell(&mut self, io: &Io, reason: &dyn Say) {
        self.output(io, None).failure(reason);
    }

    fn output(&mut self, io: &Io, command: Option<&'static Command>) -> Output<'_> {
        Output::new(self.env, self.state, io.clone(), command)
    }

    /// Stores a value in a variable.
    pub fn set(&mut self, name: &str, value: String, io: &Io) -> Result<(), Leave> {
        let stored = Rc::make_mut(&mut self.shell.variables).set(name, value);
        stored.map_err(|error| self.fail(io, &About(name, &error)))
    }

    /// Ends everything if Ctrl+C was pressed.
    pub fn look_up(&mut self) -> Result<(), Leave> {
        self.state.interrupted |= self.env.interrupted();
        if self.state.interrupted {
            self.shell.status = INTERRUPTED;
            return Err(Leave::Stopped);
        }
        Ok(())
    }

    /// Reads a text and runs the commands in it. Its first line has the
    /// number `line`.
    pub fn commands_in(&mut self, text: &str, line: u32, io: &Io, tested: bool) -> Result<(), Leave> {
        let _room = self.shell.memory.hold(text.len());
        match syntax::parse(text, line, self.state.stack, &self.shell.memory) {
            Ok(Some(tree)) => self.node(&tree.node, io, tested),
            Ok(None) => {
                self.shell.status = 0;
                Ok(())
            }
            Err(error) => Err(self.syntax_error(&error, io)),
        }
    }

    pub fn syntax_error(&mut self, error: &SyntaxError, io: &Io) -> Leave {
        self.state.line = error.line;
        if matches!(error.what, What::TooDeep | What::NoMemory) {
            // The text can be fine, and what is around it too much.
            return self.give_up(io, &error.what);
        }
        self.fail(io, &said!("syntax error: {what}", what = error.what))
    }

    /// Runs a command and whatever is in it. `tested` says that somebody
    /// looks at how it ends, such as `if` or `&&`: a bad end is an answer
    /// then, and nothing that has to be told or ends a script.
    pub fn node(&mut self, node: &Node, io: &Io, tested: bool) -> Result<(), Leave> {
        self.deeper(io, |run| run.node_there(node, io, tested))
    }

    fn node_there(&mut self, node: &Node, io: &Io, tested: bool) -> Result<(), Leave> {
        self.state.line = node.line;
        match &node.kind {
            Kind::Simple(simple) => self.simple(simple, node.line, io, tested)?,
            Kind::Apart(body) => self.apart(body, io, tested)?,
            Kind::Pipe { stages, not } => {
                self.pipe(stages, io, tested || *not)?;
                if *not {
                    self.shell.status = (self.shell.status == 0) as i32;
                    return Ok(());
                }
            }
            Kind::Background { body, text } => self.background(body, text, io)?,
            // The commands in these have been looked at when they ended.
            Kind::List(list) => return self.list(list, io, tested),
            Kind::If { arms, other } => return self.choose(arms, other.as_deref(), io, tested),
            Kind::Loop { until, condition, body } => {
                return self.in_a_loop(|run| run.repeat(*until, condition, body, io, tested));
            }
            Kind::For { name, words, body } => {
                return self.in_a_loop(|run| run.for_each(name, words.as_deref(), body, io, tested));
            }
            Kind::Case { word, arms } => return self.case(word, arms, io, tested),
            Kind::Moved { body, moves } => return self.moved(body, moves, io, tested),
            Kind::Function { name, body } => {
                // A loop can make one after the other.
                if !self.shell.memory.can_keep(0) {
                    return Err(self.give_up(io, &NO_MEMORY));
                }
                let function = Function {
                    body: body.clone(),
                    file: self.state.file.clone(),
                };
                Rc::make_mut(&mut self.shell.functions).insert(name.clone(), function);
                self.shell.status = 0;
            }
        }
        if self.shell.status != 0 && !tested && self.shell.switches.stop_on_errors {
            return Err(Leave::Failed);
        }
        Ok(())
    }

    fn list(&mut self, list: &[(Join, Node)], io: &Io, tested: bool) -> Result<(), Leave> {
        for (index, (join, node)) in list.iter().enumerate() {
            let runs = match join {
                Join::Then => true,
                Join::And => self.shell.status == 0,
                Join::Or => self.shell.status != 0,
            };
            if !runs {
                continue;
            }
            if index > 0 {
                self.look_up()?;
            }
            let asked = matches!(list.get(index + 1), Some((Join::And | Join::Or, _)));
            self.node(node, io, tested || asked)?;
        }
        Ok(())
    }

    fn choose(&mut self, arms: &[(Node, Node)], other: Option<&Node>, io: &Io, tested: bool) -> Result<(), Leave> {
        for (condition, body) in arms {
            self.node(condition, io, true)?;
            if self.shell.status == 0 {
                return self.node(body, io, tested);
            }
        }
        match other {
            Some(body) => self.node(body, io, tested),
            None => {
                self.shell.status = 0;
                Ok(())
            }
        }
    }

    fn in_a_loop(&mut self, work: impl FnOnce(&mut Self) -> Result<(), Leave>) -> Result<(), Leave> {
        self.state.loops += 1;
        let result = work(self);
        self.state.loops -= 1;
        result
    }

    /// What is looked at before every turn of a loop.
    fn next_turn(&mut self, io: &Io) -> Result<(), Leave> {
        self.look_up()?;
        // A loop whose output does not get anywhere, because the disk is
        // full for example, would go on for nothing. It has been told.
        if io.out.failed() { Err(Leave::Failed) } else { Ok(()) }
    }

    /// `while` and `until`.
    fn repeat(&mut self, until: bool, condition: &Node, body: &Node, io: &Io, tested: bool) -> Result<(), Leave> {
        let mut status = 0;
        loop {
            self.next_turn(io)?;
            if let Err(leave) = self.node(condition, io, true) {
                if goes_on(Err(leave))? {
                    continue;
                }
                break;
            }
            if (self.shell.status == 0) == until {
                break;
            }
            let turn = self.node(body, io, tested);
            status = self.shell.status;
            if !goes_on(turn)? {
                break;
            }
        }
        self.shell.status = status;
        Ok(())
    }

    fn for_each(&mut self, name: &str, words: Option<&[Word]>, body: &Node, io: &Io, tested: bool) -> Result<(), Leave> {
        let words = match words {
            Some(words) => self.words(words, io)?,
            None => self.shell.arguments.words.to_vec(),
        };
        let _room = self.shell.memory.hold_words(&words);
        if words.is_empty() {
            self.shell.status = 0;
        }
        for word in words {
            self.next_turn(io)?;
            self.set(name, word, io)?;
            let turn = self.node(body, io, tested);
            if !goes_on(turn)? {
                break;
            }
        }
        Ok(())
    }

    fn case(&mut self, word: &Word, arms: &[(Vec<Word>, Option<Node>)], io: &Io, tested: bool) -> Result<(), Leave> {
        let text = self.text(word, io)?;
        let _room = self.shell.memory.hold(text.len());
        for (patterns, body) in arms {
            for pattern in patterns {
                if self.pattern(pattern, io)?.matches(&text) {
                    // The commands can still ask how the last one ended.
                    if let Some(body) = body {
                        return self.node(body, io, tested);
                    }
                    self.shell.status = 0;
                    return Ok(());
                }
            }
        }
        self.shell.status = 0;
        Ok(())
    }

    /// Runs commands on a copy of the shell.
    pub fn apart(&mut self, node: &Node, io: &Io, tested: bool) -> Result<(), Leave> {
        // On the heap: there can be many of them, one in the other.
        let mut copy = Box::new(self.shell.copy());
        let result = self.with(&mut copy, io, |run| run.node(node, io, tested));
        self.shell.status = copy.status;
        result
    }

    /// Runs something in another shell, up to the end of that.
    pub fn with(
        &mut self,
        shell: &mut Shell,
        io: &Io,
        work: impl FnOnce(&mut Run<'_>) -> Result<(), Leave>,
    ) -> Result<(), Leave> {
        let loops = mem::take(&mut self.state.loops);
        let mut run = Run {
            shell,
            env: &mut *self.env,
            state: &mut *self.state,
        };
        let result = work(&mut run);
        let result = run.end(result, io);
        self.state.loops = loops;
        result
    }

    /// The end of a shell: runs what `trap` has asked for, and lets through
    /// only what ends the shells around this one as well.
    pub fn end(&mut self, mut result: Result<(), Leave>, io: &Io) -> Result<(), Leave> {
        if let Some((commands, _room)) = self.shell.at_end.take()
            && !matches!(result, Err(Leave::Power(_)))
        {
            // It runs after Ctrl+C too: that is when there is something to
            // clear away. Pressing it again ends this as well.
            let interrupted = mem::take(&mut self.state.interrupted);
            let status = self.shell.status;
            let last = self.commands_in(&commands, self.state.line, io, true);
            // It was not asked how these commands end, unless they say so.
            if !matches!(last, Err(Leave::Exit | Leave::Stopped)) {
                self.shell.status = status;
            }
            self.state.interrupted |= interrupted;
            if let Err(Leave::Stopped | Leave::Power(_)) = last {
                result = last;
            }
        }
        match result {
            Err(Leave::Stopped | Leave::Power(_)) => result,
            _ => Ok(()),
        }
    }

    fn pipe(&mut self, nodes: &[Node], io: &Io, tested: bool) -> Result<(), Leave> {
        if let [only] = nodes {
            return self.node(only, io, tested);
        }
        let job = self.state.jobs.begin(None);
        let result = self.stages(nodes, io, tested, job);
        if result.is_err() {
            // The rest of it does not come any more.
            self.state.jobs.end(job, self.env);
        }
        self.wait_for_job(job, tested, *result.as_ref().unwrap_or(&None));
        self.look_up_after(result.map(|_| ()))
    }

    /// Runs the parts of a pipeline, but does not wait for the programs among
    /// them. Answers which program of the job is the last part, if that is one.
    fn stages(&mut self, nodes: &[Node], io: &Io, tested: bool, job: u32) -> Result<Option<usize>, Leave> {
        let mut stages = Vec::with_capacity(nodes.len());
        for (index, node) in nodes.iter().enumerate() {
            stages.push(self.look_at(node, index > 0, false, io)?);
        }
        let mut joints = Vec::new();
        let programs = self.start_programs(&mut stages, &mut joints, io, job)?;
        for (index, stage) in stages.iter().enumerate() {
            let node = match stage {
                Stage::Commands(node) => node,
                Stage::Program(_) => continue,
                Stage::Over(status) => {
                    self.shell.status = *status;
                    continue;
                }
            };
            // What is still to come from the program in front of it.
            let mut stream = None;
            let input = match index.checked_sub(1).map(|before| &mut joints[before]) {
                None => io.input.clone(),
                Some(joint) => {
                    stream = joint.reads.take().filter(|stream| self.state.jobs.drop_flow(job, stream));
                    if joint.kept.as_ref().is_some_and(|kept| kept.borrow().failed) {
                        // There was too much of it, which was told.
                        self.shell.status = FAILED;
                        return Err(Leave::Failed);
                    }
                    let source = joint.kept.take().map_or_else(Source::empty, |kept| Source::kept(&kept, stream.clone()));
                    Some(Rc::new(RefCell::new(source)))
                }
            };
            let mut kept = None;
            let out = match joints.get_mut(index) {
                None => io.out.clone(),
                Some(joint) => match joint.writes.take() {
                    Some(writes) => Target::stream(writes, LooksAfter::All),
                    None => {
                        let (out, place) = Target::kept(&self.state.kept, &self.shell.memory);
                        kept = Some(place);
                        out
                    }
                },
            };
            let stage_io = Io { input, out, ..io.clone() };
            let result = self.apart(node, &stage_io, tested);
            if let Some(from) = stream
                && let Some(of) = programs[index - 1]
            {
                self.state.jobs.add_flow(job, Flow::watch(of, from, None));
            }
            result?;
            if let Some(kept) = kept {
                self.wait_for_all_of(&kept)?;
                joints[index].kept = Some(kept);
            }
        }
        Ok(programs.last().copied().flatten())
    }

    /// Finds out what a part of a pipeline is. With `is_fed`, something else
    /// stands in front of it. What a command is can only be known now if its name
    /// is written there or in a variable, because its words are looked up when it
    /// runs. If commands in its words may read what comes out of the part in front,
    /// it waits for its turn like a command of the shell: nothing may be written
    /// yet, and nothing ever would be while the shell waits for that here. But if it
    /// `must` be a program, everything in it is looked up now and finds nothing to
    /// read, and it is told where it is none.
    fn look_at<'t>(&mut self, node: &'t Node, is_fed: bool, must: bool, io: &Io) -> Result<Stage<'t>, Leave> {
        let Kind::Simple(simple) = &node.kind else {
            return Ok(Stage::Commands(node));
        };
        let is_harmless = simple.is_harmless();
        let Some(first) = simple.words.first().filter(|first| must || is_harmless || !is_fed && first.is_harmless()) else {
            return Ok(Stage::Commands(node));
        };
        let io = &Io {
            input: if is_fed { Some(Rc::new(RefCell::new(Source::empty()))) } else { io.input.clone() },
            ..io.clone()
        };
        let mut shell = Box::new(self.shell.copy());
        let mut stage = None;
        let mut found = None;
        self.state.line = node.line;
        self.with(&mut shell, io, |run| {
            // Nothing is to run twice that stands in the words.
            let at_once = must || is_harmless && !run.shell.switches.trace;
            let mut words = run.words(if at_once { &simple.words } else { core::slice::from_ref(first) }, io)?;
            let mut has_sets = false;
            loop {
                match words.first().map(|name| run.find(name)) {
                    Some(Ok(Found::Program(path))) => {
                        let words = if at_once { words } else { run.words(&simple.words, io)? };
                        if !has_sets {
                            run.sets(simple, io, &mut Some(&mut Vec::new()))?;
                        }
                        found = Some((path, words, false));
                    }
                    Some(Err((status, reason))) if must => {
                        run.output(io, None).failure(&About(&words[0], &reason));
                        run.shell.status = status;
                    }
                    // Some commands only find out which program does it.
                    Some(Ok(Found::Command(command))) if at_once && commands::PROGRAMS.contains(&command.name) => {
                        if !has_sets {
                            run.sets(simple, io, &mut Some(&mut Vec::new()))?;
                            has_sets = true;
                        }
                        // It says for itself what is wrong, if it runs once more.
                        let (out, err) = if must { (&io.out, &io.err) } else { (&Target::Nowhere, &Target::Nowhere) };
                        let io = Io { out: out.clone(), err: err.clone(), ..io.clone() };
                        run.command(command, &words[1..], &io)?;
                        match run.shell.request.take() {
                            Some(Request::Program { path, words, _room }) => found = Some((path.into(), words, true)),
                            Some(Request::With { variables, words: behind, _room }) => {
                                run.look_up()?;
                                run.trace(&words, &io);
                                *run.shell = run.shell.with_variables(variables);
                                words = behind;
                                continue;
                            }
                            _ if must => {}
                            _ => stage = Some(Stage::Commands(node)),
                        }
                    }
                    _ => stage = Some(Stage::Commands(node)),
                }
                return Ok(());
            }
        })?;
        Ok(match (stage, found) {
            (Some(stage), _) => stage,
            (None, None) => Stage::Over(shell.status),
            (None, Some((path, words, says_it))) => Stage::Program(Box::new(Prepared {
                says_it,
                shell,
                moves: &simple.moves,
                line: node.line,
                path,
                _room: self.shell.memory.hold_words(&words),
                words,
            })),
        })
    }

    /// Starts all programs of a pipeline, and makes what is between its parts.
    /// Answers for each part which program of the job it is.
    fn start_programs(
        &mut self,
        stages: &mut [Stage<'_>],
        joints: &mut Vec<Joint>,
        io: &Io,
        job: u32,
    ) -> Result<Vec<Option<usize>>, Leave> {
        for pair in stages.windows(2) {
            let mut joint = Joint::default();
            if pair.iter().any(|stage| matches!(stage, Stage::Program(_))) {
                match self.env.pipe() {
                    Ok((reads, writes)) => (joint.reads, joint.writes) = (Some(reads), Some(writes)),
                    Err(reason) => return Err(self.fail(io, &Plain(reason))),
                }
            }
            joints.push(joint);
        }
        let mut programs = alloc::vec![None; stages.len()];
        for index in 0..stages.len() {
            let Stage::Program(prepared) = &mut stages[index] else {
                continue;
            };
            let input = match index.checked_sub(1).and_then(|before| joints[before].reads.clone()) {
                Some(reads) => Some(Rc::new(RefCell::new(Source::stream(reads)))),
                None => io.input.clone(),
            };
            let out = match joints.get_mut(index).and_then(|joint| joint.writes.take()) {
                Some(writes) => Target::stream(writes, LooksAfter::Nobody),
                None => io.out.clone(),
            };
            programs[index] = self.start_stage(prepared, &Io { input, out, ..io.clone() }, io, job)?;
            if programs[index].is_none() {
                stages[index] = Stage::Over(self.shell.status);
            }
        }
        for (index, joint) in joints.iter_mut().enumerate() {
            let is_command = matches!(stages[index + 1], Stage::Commands(_));
            let Some(of) = programs[index] else {
                // Only the program behind it has this end now, so a command
                // notices when that does not read any more.
                joint.reads = None;
                if !matches!(stages[index], Stage::Commands(_)) {
                    joint.writes = None;
                }
                continue;
            };
            let Some(from) = joint.reads.clone() else {
                continue;
            };
            // Until the command begins that reads it, it is kept in memory:
            // whatever runs before that may be waiting for this program.
            let flow = if is_command {
                let (to, kept) = Target::kept(&self.state.kept, &self.shell.memory);
                joint.kept = Some(kept);
                Flow::out(of, from, to)
            } else {
                joint.reads = None;
                Flow::watch(of, from, programs[index + 1])
            };
            self.state.jobs.add_flow(job, flow);
        }
        Ok(programs)
    }

    /// Starts a program that is a part of a pipeline, with these streams.
    /// `around` are those of the whole pipeline.
    fn start_stage(
        &mut self,
        prepared: &mut Prepared<'_>,
        io: &Io,
        around: &Io,
        job: u32,
    ) -> Result<Option<usize>, Leave> {
        let Prepared { shell, moves, line, path, words, says_it, .. } = prepared;
        let mut started = None;
        self.state.line = *line;
        let result = self.with(shell, io, |run| {
            run.trace(words, io);
            if let Some(new) = run.redirect(moves, io, None)? {
                // A message about the program is for the user, and not for
                // whoever reads what it writes.
                let err = if new.err.is_the_same(&io.out) { &around.err } else { &new.err };
                started = run.start(path, words, &new, err, job);
                if *says_it && let Some(place) = started {
                    run.state.jobs.says_it(job, place);
                }
            }
            Ok(())
        });
        if started.is_none() {
            self.shell.status = shell.status;
        }
        result.map(|()| started)
    }

    /// Starts programs that nobody waits for.
    fn background(&mut self, body: &Node, text: &Rc<str>, io: &Io) -> Result<(), Leave> {
        let nodes = match &body.kind {
            Kind::Pipe { stages, not: false } => &stages[..],
            _ => core::slice::from_ref(body),
        };
        let mut stages = Vec::with_capacity(nodes.len());
        for node in nodes {
            let stage = self.look_at(node, true, true, io)?;
            match stage {
                Stage::Program(_) => stages.push(stage),
                Stage::Over(status) => {
                    self.shell.status = status;
                    return Ok(());
                }
                Stage::Commands(_) => {
                    self.output(io, None).failure(&lang::Word(t!(
                        "only programs can run in the background, and no commands of the shell"
                    )));
                    self.shell.status = NOT_STARTED;
                    return Ok(());
                }
            }
        }
        // What is typed is for the prompt.
        let io = &Io {
            input: Some(Rc::new(RefCell::new(Source::empty()))),
            ..io.clone()
        };
        let job = self.state.jobs.begin(Some((self.shell.number(), text)));
        let result = self.start_programs(&mut stages, &mut Vec::new(), io, job);
        let Some(number) = self.state.jobs.program(job) else {
            self.state.jobs.remove(job);
            return result.map(|_| ());
        };
        self.shell.status = match stages.last() {
            Some(Stage::Over(status)) => *status,
            _ => 0,
        };
        self.shell.last_started = Some(number);
        if let Some(place) = self.state.jobs.number_of(job)
            && self.output(io, None).can_ask()
        {
            self.output(io, None).remark(&format!("[{place}] {number}\n"));
        }
        result.map(|_| ())
    }

    /// Waits for the programs of a job in front, and takes the end of the one
    /// at this place as that of the whole.
    fn wait_for_job(&mut self, job: u32, tested: bool, last: Option<usize>) {
        jobs::wait_until_over(job, true, self.env, self.state);
        let ends = jobs::close(job, tested, self.env, self.state);
        if let Some(status) = last.and_then(|last| ends.get(last)) {
            self.shell.status = *status;
        }
    }

    /// Waits until all is there that programs in the background write to a place
    /// in memory.
    pub fn wait_for_all_of(&mut self, kept: &Rc<RefCell<Kept>>) -> Result<(), Leave> {
        while self.state.jobs.fills(kept) {
            jobs::carry_on(None, true, self.env, self.state);
            self.look_up()?;
        }
        Ok(())
    }

    /// What comes of something that may have been stopped with Ctrl+C.
    fn look_up_after(&mut self, result: Result<(), Leave>) -> Result<(), Leave> {
        if self.state.interrupted && result.is_ok() {
            self.shell.status = INTERRUPTED;
            return Err(Leave::Stopped);
        }
        result
    }

    /// Something other than a simple command whose streams go elsewhere.
    fn moved(&mut self, body: &Node, moves: &[Move], io: &Io, tested: bool) -> Result<(), Leave> {
        let Some(io) = self.redirect(moves, io, None)? else {
            return Ok(());
        };
        let result = self.node(body, &io, tested);
        self.flush(&io, None, None);
        result
    }

    /// Writes what was collected for the files of a command that is over.
    fn flush(&mut self, io: &Io, command: Option<&'static Command>, program: Option<&str>) {
        let mut output = self.output(io, command);
        if let Some(name) = program {
            output.of_program(name);
        }
        output.flush();
        if output.status() != 0 {
            self.shell.status = FAILED;
        }
    }

    /// Opens what the streams of a command are sent to. `None` if that did
    /// not work, which has been told then.
    fn redirect(
        &mut self,
        moves: &[Move],
        io: &Io,
        command: Option<&'static Command>,
    ) -> Result<Option<Io>, Leave> {
        let mut new = io.clone();
        for to in moves {
            let (shown, error) = match to {
                Move::From(file) => {
                    let shown = self.text(file, io)?;
                    match io::open_input(self.shell, &shown, self.env) {
                        Ok(source) => {
                            new.input = Some(Rc::new(RefCell::new(source)));
                            continue;
                        }
                        Err(error) => (shown, error),
                    }
                }
                Move::Here(text) => {
                    let text = match text.get() {
                        Some(text) => self.text(text, io)?,
                        None => String::new(),
                    };
                    new.input = Some(Rc::new(RefCell::new(Source::text(text, &self.shell.memory))));
                    continue;
                }
                Move::To { stream, file, append } => {
                    let shown = self.text(file, io)?;
                    match io::open_output(self.shell, &shown, *append, self.env) {
                        Ok(target) if *stream == 1 => {
                            new.out = target;
                            continue;
                        }
                        Ok(target) => {
                            new.err = target;
                            continue;
                        }
                        Err(error) => (shown, error),
                    }
                }
                Move::BothTo(file) => {
                    let shown = self.text(file, io)?;
                    match io::open_output(self.shell, &shown, false, self.env) {
                        Ok(target) => {
                            new.out = target.clone();
                            new.err = target;
                            continue;
                        }
                        Err(error) => (shown, error),
                    }
                }
                Move::SameAs { stream: 1, other: 2 } => {
                    new.out = new.err.clone();
                    continue;
                }
                Move::SameAs { stream: 2, other: 1 } => {
                    new.err = new.out.clone();
                    continue;
                }
                // It goes where it went.
                Move::SameAs { .. } => continue,
            };
            self.output(io, command).error(&shown, &error);
            self.shell.status = FAILED;
            return Ok(None);
        }
        Ok(Some(new))
    }

    /// Where the message about a command goes that does not exist. The file
    /// its output would go to is left alone: a misspelled name does not
    /// empty it.
    fn streams_of_the_unknown(&mut self, moves: &[Move], io: &Io) -> Result<Io, Leave> {
        let mut new = io.clone();
        for to in moves {
            match to {
                Move::From(_) | Move::Here(_) => {}
                Move::To { stream: 1, file, .. } => {
                    if self.text(file, io)? == NOWHERE {
                        new.out = Target::Nowhere;
                    }
                }
                other => match self.redirect(core::slice::from_ref(other), &new, None)? {
                    Some(io) => new = io,
                    None => break,
                },
            }
        }
        Ok(new)
    }

    fn simple(&mut self, simple: &Simple, line: u32, io: &Io, tested: bool) -> Result<(), Leave> {
        self.state.substituted = false;
        let words = self.words(&simple.words, io)?;
        let _room = self.shell.memory.hold_words(&words);
        let mut before = Vec::new();
        if words.is_empty() {
            if self.redirect(&simple.moves, io, None)?.is_none() {
                return Ok(());
            }
            self.sets(simple, io, &mut None)?;
            if !self.state.substituted {
                self.shell.status = 0;
            }
            return Ok(());
        }
        let mut result = self.sets(simple, io, &mut Some(&mut before));
        if result.is_ok() {
            // Commands in the words had lines of their own.
            self.state.line = line;
            result = self.call(&words, &simple.moves, io, tested);
        }
        // What stands in front of a command holds for that command only.
        for (name, variable, _room) in before.into_iter().rev() {
            Rc::make_mut(&mut self.shell.variables).restore(name, variable);
        }
        result
    }

    /// Carries out the `name=value` of a command. What the variables were
    /// before is kept if somebody asks for it.
    fn sets<'s>(
        &mut self,
        simple: &'s Simple,
        io: &Io,
        before: &mut Option<&mut Vec<Before<'s>>>,
    ) -> Result<(), Leave> {
        for (name, word) in &simple.sets {
            let value = self.text(word, io)?;
            if self.shell.switches.trace {
                self.output(io, None).remark(&format!("+ {name}={value}\n"));
            }
            if let Some(before) = before {
                let variable = Rc::make_mut(&mut self.shell.variables).remove(name);
                let room = self.shell.memory.hold(variable.as_ref().map_or(0, Variable::bytes));
                before.push((name, variable, room));
            }
            self.set(name, value, io)?;
            if before.is_some() {
                // It is there now, so there is room for it.
                let _ = Rc::make_mut(&mut self.shell.variables).export(name);
            }
        }
        Ok(())
    }

    /// Finds out what the first word of a command names. The error is how
    /// the command ends, and why.
    fn find(&mut self, name: &str) -> Result<Found, (i32, Said)> {
        if let Some(function) = self.shell.functions.get(name) {
            return Ok(Found::Function(function.clone()));
        }
        if let Some(command) = commands::by_name(name) {
            return Ok(Found::Command(command));
        }
        let Some(file) = file_to_run(self.shell, name, self.env) else {
            return Err((NOT_FOUND, said!("unknown command (type \"help\" for the list)")));
        };
        // Whether the file is a program at all is for the system to say.
        match file.and_then(|path| commands::stored_path(self.env, &path)) {
            Ok((_, true)) => Err((NOT_STARTED, Said::of(&FsError::IsAFolder))),
            // A script can do without the ending if its first line says what
            // it is.
            Ok((path, false)) if is_script(name) || script::says_so(&path, self.env) => Ok(Found::Script(path)),
            Ok((path, false)) => Ok(Found::Program(path)),
            Err(error) => Err((NOT_FOUND, Said::of(&error))),
        }
    }

    /// Shows a command before it runs, if that was asked for.
    fn trace(&mut self, words: &[String], io: &Io) {
        if self.shell.switches.trace {
            self.output(io, None).remark(&format!("+ {}\n", words.join(" ")));
        }
    }

    /// Runs a command that stands alone: its name and its arguments.
    fn call(&mut self, words: &[String], moves: &[Move], io: &Io, tested: bool) -> Result<(), Leave> {
        let name = &words[0];
        self.trace(words, io);
        // It is looked up before the output file is touched, so that a
        // misspelled command does not empty a file.
        let found = match self.find(name) {
            Ok(found) => found,
            Err((status, reason)) => {
                let io = self.streams_of_the_unknown(moves, io)?;
                self.output(&io, None).failure(&About(name, &reason));
                self.flush(&io, None, None);
                self.shell.status = status;
                return Ok(());
            }
        };
        let command = match &found {
            Found::Command(command) => Some(*command),
            _ => None,
        };
        let Some(io) = self.redirect(moves, io, command)? else {
            return Ok(());
        };
        let result = match found {
            Found::Command(command) => self.command(command, &words[1..], &io),
            Found::Program(path) => self.program(&path, words, &io, tested),
            Found::Script(path) => self.script(&path, words, &io),
            Found::Function(function) => self.function(&function, words, &io, tested),
        };
        // What a command of the language has asked for still belongs to it,
        // and writes where it was to write.
        let request = self.shell.request.take();
        let result = match request {
            Some(request) if result.is_ok() && !self.state.interrupted => self.carry_out(request, &io, tested),
            _ => result,
        };
        if !moves.is_empty() {
            self.flush(&io, command, Some(name));
        }
        self.look_up_after(result)
    }

    fn command(&mut self, command: &'static Command, arguments: &[String], io: &Io) -> Result<(), Leave> {
        let mut output = Output::new(self.env, self.state, io.clone(), Some(command));
        let outcome = (command.run)(self.shell, arguments, &mut output);
        // What was shown last can be a character that has no end.
        output.end_of_bytes();
        self.shell.status = output.status();
        match outcome {
            Outcome::Continue => Ok(()),
            other => Err(Leave::Power(other)),
        }
    }

    /// Does what a command of the language has asked for.
    fn carry_out(&mut self, request: Request, io: &Io, tested: bool) -> Result<(), Leave> {
        match request {
            Request::Leave(leave) => Err(leave),
            Request::Commands(text) => self.commands_in(&text, self.state.line, io, tested),
            Request::File { path, shown } => {
                let Some(text) = self.read_script(&path, &shown, io) else {
                    return Ok(());
                };
                let file = self.state.file.replace(shown.into());
                let result = self.commands_in(&text, 1, io, tested);
                self.state.file = file;
                if result == Err(Leave::Return) { Ok(()) } else { result }
            }
            Request::Program { path, words, _room } => self.program(path, &words, io, true),
            Request::With { variables, words, _room } => {
                let mut shell = Box::new(self.shell.with_variables(variables));
                // The command can be the same one again, and so on.
                let result = self.with(&mut shell, io, |run| run.deeper(io, |run| run.call(&words, &[], io, tested)));
                self.shell.status = shell.status;
                result
            }
        }
    }

    fn function(&mut self, function: &Function, words: &[String], io: &Io, tested: bool) -> Result<(), Leave> {
        let arguments = Arguments::new(words[1..].to_vec(), &self.shell.memory);
        let arguments = mem::replace(&mut self.shell.arguments, Rc::new(arguments));
        let file = mem::replace(&mut self.state.file, function.file.clone());
        let loops = mem::take(&mut self.state.loops);
        let result = self.node(&function.body.node, io, tested);
        self.shell.arguments = arguments;
        self.state.file = file;
        self.state.loops = loops;
        if result == Err(Leave::Return) { Ok(()) } else { result }
    }

    /// Reads the file of a script. `None` if that did not work, which has
    /// been told then.
    pub fn read_script(&mut self, path: &str, shown: &str, io: &Io) -> Option<String> {
        match script::read(path, self.env) {
            Ok(text) => Some(text),
            Err(reason) => {
                self.output(io, None).error(shown, &reason);
                self.shell.status = NOT_STARTED;
                None
            }
        }
    }

    /// Runs a script in a shell of its own, which gets the folder of this
    /// one and the variables that are exported.
    pub fn script(&mut self, path: &str, words: &[String], io: &Io) -> Result<(), Leave> {
        let Some(text) = self.read_script(path, &words[0], io) else {
            return Ok(());
        };
        let mut shell = Box::new(self.shell.for_a_script(words));
        let file = self.state.file.replace(shell.name.clone());
        let line = self.state.line;
        let result = self.with(&mut shell, io, |run| run.commands_in(&text, 1, io, false));
        self.state.file = file;
        self.state.line = line;
        self.shell.status = shell.status;
        result
    }

    /// Runs the program at `path` to its end. What it writes goes where the
    /// output of a command goes; Ctrl+C ends it.
    fn program(&mut self, path: &str, words: &[String], io: &Io, tested: bool) -> Result<(), Leave> {
        let job = self.state.jobs.begin(None);
        let place = self.start(path, words, io, &io.err, job);
        self.wait_for_job(job, tested, place);
        Ok(())
    }

    /// Starts the program at `path` as the next one of a job, and answers its
    /// place there. What becomes of it is told where `err` goes. `None` if it
    /// was not started, which has been told then.
    fn start(&mut self, path: &str, words: &[String], io: &Io, err: &Target, job: u32) -> Option<usize> {
        let name = &words[0];
        // The program may read a file that was just written, and the system
        // has room for more when it knows that others are over.
        self.flush(io, None, None);
        jobs::carry_on(None, false, self.env, self.state);
        let place = self.state.jobs.next_place(job);
        let in_front = self.state.jobs.number_of(job).is_none();
        let mut flows = Vec::new();
        let started = self.streams(io, place, in_front, &mut flows).and_then(|(input, output, errors)| {
            let variables: Vec<_> = self.shell.variables.iter().filter(|(_, _, exported)| *exported).collect();
            let variables: Vec<_> = variables.into_iter().map(|(name, value, _)| (name, value)).collect();
            let start = Start {
                path,
                arguments: &words[1..],
                folder: &self.shell.cwd,
                variables: &variables,
                input,
                output,
                errors,
            };
            self.env.start(&start).map_err(|reason| Said::of(&Plain(reason)))
        });
        let started = match started {
            Ok(started) => started,
            Err(reason) => {
                self.output(io, None).error(name, &reason);
                self.shell.status = NOT_STARTED;
                return None;
            }
        };
        flows.extend(started.shown.map(|shown| Flow::out(place, shown, Target::Screen)));
        // What a job in the background comes to stands in the list.
        let err = if in_front { err.clone() } else { Target::Screen };
        self.state.jobs.add(job, Program::new(started.program, name, err), flows);
        Some(place)
    }

    /// What a program gets for its three streams, and what this shell has to
    /// hand on for that.
    fn streams(
        &mut self,
        io: &Io,
        of: usize,
        in_front: bool,
        flows: &mut Vec<Flow>,
    ) -> Result<(Reads, Writes, Writes), Said> {
        let input = match &io.input {
            None if in_front => Reads::Typed,
            None => Reads::Nothing,
            Some(source) => self.reads(source, of, flows)?,
        };
        let output = self.writes(&io.out, of, in_front, flows)?;
        let errors = if io.err.is_the_same(&io.out) { output.clone() } else { self.writes(&io.err, of, in_front, flows)? };
        Ok((input, output, errors))
    }

    fn reads(&mut self, source: &Rc<RefCell<Source>>, of: usize, flows: &mut Vec<Flow>) -> Result<Reads, Said> {
        let given = source.borrow().for_a_program();
        Ok(Reads::From(match given {
            Given::Nothing => return Ok(Reads::Nothing),
            Given::Stream(stream) => stream,
            Given::File { path, shown, place } => {
                let file = self.env.open_to_read(&path, place).map_err(|error| Said::of(&About(&shown, &error)))?;
                flows.push(Flow::Place { of, file: file.clone(), source: source.clone() });
                file
            }
            Given::Pieces => {
                let (reads, writes) = self.env.pipe().map_err(|reason| Said::of(&Plain(reason)))?;
                flows.push(Flow::In {
                    of,
                    from: source.clone(),
                    to: Some(writes),
                    back: reads.clone(),
                    later: None,
                });
                reads
            }
        }))
    }

    fn writes(&mut self, target: &Target, of: usize, in_front: bool, flows: &mut Vec<Flow>) -> Result<Writes, Said> {
        Ok(Writes::To(match target {
            Target::Screen => return Ok(Writes::Shown),
            Target::Nowhere => return Ok(Writes::Nowhere),
            Target::Stream(to) if to.looks_after == LooksAfter::Nobody || to.looks_after == LooksAfter::InFront && !in_front => {
                to.stream.clone()
            }
            // It may write there when this shell is over.
            Target::File(file) if !in_front => {
                let file = file.borrow();
                self.env.open_to_add(&file.path).map_err(|error| Said::of(&About(&file.shown, &error)))?
            }
            Target::Stream(_) | Target::File(_) | Target::Kept(_) => {
                let (reads, writes) = self.env.pipe().map_err(|reason| Said::of(&Plain(reason)))?;
                flows.push(Flow::out(of, reads, target.clone()));
                writes
            }
        }))
    }
}

/// Runs a command for another one that is not over yet, such as `find`. Its
/// words are known already, and what it changes in the shell does not stay.
/// Answers how it ended; the error is for whatever would still run.
pub(crate) fn run_inside(
    shell: &Shell,
    words: &[String],
    env: &mut dyn Env,
    state: &mut State,
    io: &Io,
) -> Result<i32, Leave> {
    let mut copy = Box::new(shell.copy());
    let _room = copy.memory.hold_words(words);
    let loops = mem::take(&mut state.loops);
    let line = state.line;
    let mut run = Run {
        shell: &mut copy,
        env: &mut *env,
        state: &mut *state,
    };
    // Whoever has asked for it looks at how it ends.
    let result = run.deeper(io, |run| run.call(words, &[], io, true));
    let result = run.end(result, io);
    state.loops = loops;
    state.line = line;
    result.map(|()| copy.status)
}

/// Whether a loop goes on after a turn that ended like this. What was meant
/// for a loop further out goes on to that.
fn goes_on(turn: Result<(), Leave>) -> Result<bool, Leave> {
    match turn {
        Ok(()) | Err(Leave::Continue(1)) => Ok(true),
        Err(Leave::Break(1)) => Ok(false),
        Err(Leave::Break(loops)) => Err(Leave::Break(loops - 1)),
        Err(Leave::Continue(loops)) => Err(Leave::Continue(loops - 1)),
        Err(leave) => Err(leave),
    }
}
