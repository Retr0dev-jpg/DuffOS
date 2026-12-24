//! `curl`: fetches what an address names, to the screen or into a file.
//!
//! It is a program, which this command starts with the same words. Where
//! that program is not there, the prompt does the work itself, with the same
//! code ([`duffos_fetch::curl`]) and the calls it has anyway.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::{RefCell, RefMut};

use duffos_fetch::{Network, PlainWire, Store, WireError, curl};
use duffos_fs::{FsError, WriteMode};
use duffos_lang::{Plain, Said};
use duffos_net::Ipv4;

use super::{Command, start_program};
use crate::net::{NetError, interrupted};
use crate::output::Output;
use crate::{Env, Outcome, Shell};

/// Where the program is.
const PROGRAM: &str = "/System/Apps/curl.app";

pub(super) const CURL: Command = Command {
    name: "curl",
    arguments: curl::ARGUMENTS,
    summary: "fetch what an address on the web names (-o: into a file)",
    run,
};

fn run(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    if output.env().metadata(PROGRAM).is_ok_and(|entry| !entry.is_dir) {
        start_program(shell, CURL.name, PROGRAM, arguments.iter().map(String::as_str));
        return Outcome::Continue;
    }
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let agent = format!("curl (DuffOS {})", env!("CARGO_PKG_VERSION"));
    let output = RefCell::new(output);
    // How it ends has been said by then.
    let _ = curl::run(
        &mut PlainWire::new(Connections(&output)),
        &mut Files { shell, output: &output },
        &mut Terminal(&output),
        &words,
        &agent,
    );
    output.into_inner().end_of_bytes();
    Outcome::Continue
}

/// The output of the command, which is its way to the network, to the files
/// and to the terminal alike. Each call takes it for itself and gives it back.
type Shared<'a, 'b, 'c> = &'a RefCell<&'b mut Output<'c>>;

struct Connections<'a, 'b, 'c>(Shared<'a, 'b, 'c>);

impl<'a, 'b, 'c> Connections<'a, 'b, 'c> {
    /// Asks the system for something, and says why it did not work.
    fn ask<T>(&self, call: impl FnOnce(&mut dyn Env) -> Result<T, NetError>) -> Result<T, WireError> {
        let mut output: RefMut<'_, &'b mut Output<'c>> = self.0.borrow_mut();
        call(output.env()).map_err(|error| match error {
            NetError::TimedOut => WireError::Quiet,
            NetError::Interrupted => {
                interrupted(&mut output);
                WireError::Stopped
            }
            error => WireError::Failed(Said::of(&Plain(error))),
        })
    }
}

impl Network for Connections<'_, '_, '_> {
    /// The number by which the system knows the connection.
    type Socket = u32;

    fn offline(&mut self) -> Option<&'static str> {
        let status = self.0.borrow_mut().env().net_status();
        (!status.is_connected()).then(|| status.sentence())
    }

    fn resolve(&mut self, name: &str, ms: u64) -> Result<Vec<Ipv4>, WireError> {
        match Ipv4::parse(name) {
            Some(address) => Ok(vec![address]),
            None => self.ask(|env| env.net_resolve(name, ms)),
        }
    }

    fn connect(&mut self, address: Ipv4, port: u16, ms: u64) -> Result<u32, WireError> {
        self.ask(|env| env.net_connect(address, port, ms))
    }

    fn send(&mut self, socket: &mut u32, bytes: &[u8], ms: u64) -> Result<usize, WireError> {
        self.ask(|env| env.net_send(*socket, bytes, ms))
    }

    fn receive(&mut self, socket: &mut u32, buffer: &mut [u8], ms: u64) -> Result<usize, WireError> {
        self.ask(|env| env.net_receive(*socket, buffer, ms))
    }

    fn close(&mut self, socket: u32) {
        self.0.borrow_mut().env().net_close(socket);
    }

    fn now_ms(&mut self) -> u64 {
        self.0.borrow_mut().env().now_ms()
    }
}

struct Files<'a, 'b, 'c> {
    /// Knows the folder that the paths are read from.
    shell: &'a Shell,
    output: Shared<'a, 'b, 'c>,
}

impl Files<'_, '_, '_> {
    /// Asks the system for something about the file at `path`, as it was
    /// typed.
    fn ask<T>(&self, path: &str, call: impl FnOnce(&mut dyn Env, &str) -> Result<T, FsError>) -> Result<T, Said> {
        self.shell
            .resolve(path)
            .and_then(|path| call(self.output.borrow_mut().env(), &path))
            .map_err(|error| Said::of(&Plain(error)))
    }
}

impl Store for Files<'_, '_, '_> {
    fn size(&mut self, path: &str) -> Result<Option<u64>, Said> {
        self.ask(path, |env, path| match env.metadata(path) {
            Ok(entry) if entry.is_dir => Err(FsError::IsAFolder),
            Ok(entry) => Ok(Some(entry.size)),
            Err(FsError::NotFound) => Ok(None),
            Err(error) => Err(error),
        })
    }

    fn read(&mut self, path: &str) -> Result<Vec<u8>, Said> {
        self.ask(path, |env, path| {
            let mut bytes = Vec::new();
            let mut buffer = [0u8; 1024];
            loop {
                match env.read_at(path, bytes.len() as u64, &mut buffer)? {
                    0 => return Ok(bytes),
                    count => bytes.extend_from_slice(&buffer[..count.min(buffer.len())]),
                }
            }
        })
    }

    fn write(&mut self, path: &str, bytes: &[u8]) -> Result<(), Said> {
        self.ask(path, |env, path| env.write(path, bytes, WriteMode::Replace))
    }

    fn append(&mut self, path: &str, bytes: &[u8]) -> Result<(), Said> {
        self.ask(path, |env, path| env.write(path, bytes, WriteMode::Append))
    }

    fn replace(&mut self, from: &str, to: &str) -> Result<(), Said> {
        let to = self.ask(to, |_, to| Ok(String::from(to)))?;
        self.ask(from, |env, from| env.replace(from, &to))
    }

    fn remove(&mut self, path: &str) -> Result<(), Said> {
        self.ask(path, |env, path| env.remove(path))
    }
}

struct Terminal<'a, 'b, 'c>(Shared<'a, 'b, 'c>);

impl curl::Place for Terminal<'_, '_, '_> {
    fn output(&mut self, bytes: &[u8]) {
        self.0.borrow_mut().bytes(bytes);
    }

    fn say(&mut self, line: &str) {
        self.0.borrow_mut().text(&format!("{line}\n"));
    }

    fn complain(&mut self, line: &str) {
        let mut output = self.0.borrow_mut();
        // What has come of a page stands before what is said about it.
        output.end_of_bytes();
        output.failure(line);
    }

    fn stopped(&mut self) -> bool {
        self.0.borrow_mut().stopped()
    }

    fn now_ms(&mut self) -> u64 {
        self.0.borrow_mut().env().now_ms()
    }
}
