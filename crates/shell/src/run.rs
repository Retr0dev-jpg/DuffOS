//! Runs the tree of commands that [`crate::syntax`] has made of a text.
//!
//! Everything runs one after the other: the first command of a pipeline to
//! its end before the second one begins, with what is between them in
//! memory. `( )`, `$( )` and the commands of a pipeline work on a copy of
//! the shell, so that nothing they change stays.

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
use crate::io::{self, Io, MAX_KEPT, NOWHERE, Source, Target};
use crate::lex::Word;
use crate::memory::{Memory, NO_MEMORY, Room};
use crate::output::{About, FAILED, Output, WRONG_CALL};
use crate::script::{self, is_script};
use crate::stack::{Stack, TOO_DEEP};
use crate::syntax::{self, Join, Kind, Move, Node, Simple, SyntaxError, Tree, What};
use crate::vars::{Arguments, Variable};
use crate::{Env, Outcome, ProgramEnd, ProgramRead, Shell, names_a_program};

/// What a program writes is taken in pieces of this size.
const PROGRAM_READ_BYTES: usize = 1024;

/// How a command ended that could not be started, one that is not known,
/// one that was stopped with Ctrl+C, and a program that was ended by
/// somebody else or by the system. The numbers are those of other shells.
const NOT_STARTED: i32 = 126;
const NOT_FOUND: i32 = 127;
const INTERRUPTED: i32 = 130;
const KILLED: i32 = 137;
const FAULTED: i32 = 139;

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
}

impl State {
    pub fn new(stack: Stack) -> Self {
        Self {
            at_line_start: true,
            interrupted: false,
            typed: false,
            file: None,
            line: 1,
            stack,
            loops: 0,
            substituted: false,
            kept: Memory::with_most(MAX_KEPT),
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

    fn pipe(&mut self, stages: &[Node], io: &Io, tested: bool) -> Result<(), Leave> {
        if let [only] = stages {
            return self.node(only, io, tested);
        }
        let mut input = io.input.clone();
        for (index, stage) in stages.iter().enumerate() {
            let mut kept = None;
            let mut stage_io = Io {
                input: input.take(),
                fed: index > 0 && matches!(stage.kind, Kind::Simple(_)),
                ..io.clone()
            };
            if index + 1 < stages.len() {
                let (out, place) = Target::kept(&self.state.kept, &self.shell.memory);
                stage_io.out = out;
                kept = Some(place);
            }
            self.apart(stage, &stage_io, tested)?;
            if let Some(kept) = kept {
                if stage_io.out.failed() {
                    self.shell.status = FAILED;
                    return Err(Leave::Failed);
                }
                input = Some(Rc::new(RefCell::new(Source::kept(&kept))));
            }
        }
        Ok(())
    }

    /// Something other than a simple command whose streams go elsewhere.
    fn moved(&mut self, body: &Node, moves: &[Move], io: &Io, tested: bool) -> Result<(), Leave> {
        let Some(io) = self.redirect(moves, io, None)? else {
            return Ok(());
        };
        // That is for a command that stands alone.
        let io = Io { fed: false, ..io };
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
                            new.fed = true;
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
                    new.fed = true;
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
        if !names_a_program(name) {
            return Err((NOT_FOUND, said!("unknown command (type \"help\" for the list)")));
        }
        // Whether the file is a program at all is for the system to say.
        let found = self.shell.resolve(name).and_then(|path| commands::stored_path(self.env, &path));
        match found {
            Ok((_, true)) => Err((NOT_STARTED, Said::of(&FsError::IsAFolder))),
            Ok((path, false)) if is_script(name) => Ok(Found::Script(path)),
            Ok((path, false)) => Ok(Found::Program(path)),
            Err(error) => Err((NOT_FOUND, Said::of(&error))),
        }
    }

    /// Runs a command that stands alone: its name and its arguments.
    fn call(&mut self, words: &[String], moves: &[Move], io: &Io, tested: bool) -> Result<(), Leave> {
        let name = &words[0];
        if self.shell.switches.trace {
            self.output(io, None).remark(&format!("+ {}\n", words.join(" ")));
        }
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
        if self.state.interrupted && result.is_ok() {
            self.shell.status = INTERRUPTED;
            return Err(Leave::Stopped);
        }
        result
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
        let io = &Io { fed: false, ..io.clone() };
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
        }
    }

    fn function(&mut self, function: &Function, words: &[String], io: &Io, tested: bool) -> Result<(), Leave> {
        let io = &Io { fed: false, ..io.clone() };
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
        let io = &Io { fed: false, ..io.clone() };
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
        let name = &words[0];
        if io.fed {
            self.output(io, None).error(name, &lang::Word(t!("a program cannot be given input yet")));
            self.shell.status = NOT_STARTED;
            return Ok(());
        }
        // The program may read a file that was just written.
        self.flush(io, None, None);
        if let Err(reason) = self.env.start_program(path, &words[1..], &self.shell.cwd) {
            // A script can do without the ending if its first line says what
            // it is. That is only looked up where nothing else has worked.
            if script::says_so(path, self.env) {
                return self.script(path, words, io);
            }
            self.output(io, None).error(name, &Plain(reason));
            self.shell.status = NOT_STARTED;
            return Ok(());
        }
        let mut output = self.output(io, None);
        output.of_program(name);
        self.shell.status = watch(&mut output, tested);
        Ok(())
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
    let io = &Io { fed: false, ..io.clone() };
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

/// Stays with the program that was started until it is over, and answers
/// how it ended.
fn watch(output: &mut Output<'_>, tested: bool) -> i32 {
    let mut buffer = [0u8; PROGRAM_READ_BYTES];
    // Whether this prompt has asked for the program to be ended.
    let mut told_to_end = false;
    let end = loop {
        match output.env().read_program(&mut buffer) {
            ProgramRead::Bytes(count) => output.bytes(&buffer[..count.min(PROGRAM_READ_BYTES)]),
            ProgramRead::Nothing => {}
            ProgramRead::Ended(end) => break end,
        }
        // Ctrl+C, or a file that takes no more of what the program writes.
        if !told_to_end && output.stopped() {
            told_to_end = true;
            output.env().end_program();
        }
    };
    output.end_of_bytes();
    match end {
        ProgramEnd::Exited(0) => return output.status(),
        ProgramEnd::Exited(code) => {
            // Whoever asks how it ended gets the number.
            if !tested {
                output.failure(&said!("ended with code {code}", code = Plain(code)));
            }
            return code;
        }
        ProgramEnd::Faulted(reason) => {
            output.failure(&said!("the system ended it: {reason}", reason = Plain(reason)));
            return FAULTED;
        }
        // What was asked for here needs no words.
        ProgramEnd::Killed if told_to_end => {}
        ProgramEnd::Killed => output.failure(&lang::Word(t!("was ended from outside"))),
    }
    KILLED
}
