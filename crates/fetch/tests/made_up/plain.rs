//! From the name of a server to a connection, on a network that is made up.

use duffos_fetch::{Network, PlainWire, Wire, WireError};
use duffos_lang::said;
use duffos_net::{Ipv4, State};

/// The servers of a name, and what each of them does.
struct Lab {
    state: State,
    addresses: Result<Vec<Ipv4>, WireError>,
    /// Only the server with this last number answers.
    answers: u8,
    refuses: Option<u8>,
    now_ms: u64,
    /// What was done, and how long it could have taken.
    log: Vec<String>,
    /// How many bytes are taken at once; none: it is silent.
    takes: usize,
}

impl Lab {
    fn new() -> Self {
        Self {
            state: State::Connected,
            addresses: Ok((1..=4).map(|last| Ipv4::new(10, 0, 0, last)).collect()),
            answers: 1,
            refuses: None,
            now_ms: 0,
            log: Vec::new(),
            takes: 1000,
        }
    }
}

impl Network for &mut Lab {
    type Socket = u8;

    fn offline(&mut self) -> Option<&'static str> {
        (self.state != State::Connected).then(|| self.state.sentence())
    }

    fn resolve(&mut self, name: &str, ms: u64) -> Result<Vec<Ipv4>, WireError> {
        self.log.push(format!("resolve {name} {ms}"));
        if self.addresses.is_err() {
            self.now_ms += ms;
        }
        self.addresses.clone()
    }

    fn connect(&mut self, address: Ipv4, port: u16, ms: u64) -> Result<u8, WireError> {
        self.log.push(format!("connect {address}:{port} {ms}"));
        let last = address.0[3];
        if last == self.answers {
            Ok(last)
        } else if Some(last) == self.refuses {
            Err(WireError::Failed(said!("the other computer refused the connection")))
        } else {
            self.now_ms += ms;
            Err(WireError::Quiet)
        }
    }

    fn send(&mut self, _: &mut u8, bytes: &[u8], ms: u64) -> Result<usize, WireError> {
        self.log.push(format!("send {} {ms}", bytes.len()));
        if self.takes == 0 {
            self.now_ms += ms;
            return Err(WireError::Quiet);
        }
        self.now_ms += 100;
        Ok(self.takes.min(bytes.len()))
    }

    fn receive(&mut self, _: &mut u8, _: &mut [u8], _: u64) -> Result<usize, WireError> {
        Ok(0)
    }

    fn close(&mut self, socket: u8) {
        self.log.push(format!("close {socket}"));
    }

    fn now_ms(&mut self) -> u64 {
        self.now_ms
    }
}

/// Opens a connection to files.lab, and gives what came of it and what was
/// done for it.
fn open(lab: &mut Lab, secure: bool, host: &str) -> (Result<(), WireError>, Vec<String>) {
    let result = PlainWire::new(&mut *lab).open(secure, host, 80, 20_000);
    (result, std::mem::take(&mut lab.log))
}

fn failed(result: &Result<(), WireError>) -> String {
    match result {
        Err(WireError::Failed(words)) => words.to_string(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_first_server_that_answers() {
    let mut lab = Lab::new();
    let (result, log) = open(&mut lab, false, "files.lab");
    assert_eq!(result, Ok(()));
    // The connection ends with the wire.
    assert_eq!(log, ["resolve files.lab 12000", "connect 10.0.0.1:80 5000", "close 1"]);
    // Two that say nothing leave time for the third.
    lab.answers = 3;
    let (result, log) = open(&mut lab, false, "files.lab");
    assert_eq!(result, Ok(()));
    assert_eq!(log[1..], ["connect 10.0.0.1:80 5000", "connect 10.0.0.2:80 5000", "connect 10.0.0.3:80 5000", "close 3"]);
    // One that refuses takes no time.
    lab.refuses = Some(1);
    let (_, log) = open(&mut lab, false, "files.lab");
    assert_eq!(log[2], "connect 10.0.0.2:80 6666");
}

#[test]
fn a_server_that_cannot_be_reached() {
    let mut lab = Lab::new();
    lab.answers = 0;
    assert_eq!(failed(&open(&mut lab, false, "files.lab").0), "the server does not answer");
    assert_eq!(lab.now_ms, 20_000);
    lab.refuses = Some(4);
    assert_eq!(failed(&open(&mut lab, false, "files.lab").0), "the other computer refused the connection");
    lab.addresses = Err(WireError::Quiet);
    assert_eq!(failed(&open(&mut lab, false, "files.lab").0), "no name server answered");
    lab.addresses = Ok(Vec::new());
    assert_eq!(failed(&open(&mut lab, false, "files.lab").0), "no computer of that name is known");
    lab.addresses = Err(WireError::Stopped);
    assert_eq!(open(&mut lab, false, "files.lab").0, Err(WireError::Stopped));
}

#[test]
fn what_is_not_even_tried() {
    let mut lab = Lab::new();
    assert_eq!(open(&mut lab, true, "files.lab"), (Err(WireError::NoSecure), vec![]));
    let (result, log) = open(&mut lab, false, "[2001:db8::1]");
    assert_eq!((failed(&result).as_str(), log.len()), ("DuffOS does not reach addresses of IPv6", 0));
    lab.state = State::NoCable;
    assert_eq!(open(&mut lab, false, "files.lab"), (Err(WireError::Offline(State::NoCable.sentence())), vec![]));
}

#[test]
fn all_of_the_request_is_sent() {
    let mut lab = Lab::new();
    lab.takes = 40;
    let mut wire = PlainWire::new(&mut lab);
    wire.open(false, "files.lab", 80, 20_000).unwrap();
    wire.send(&[0; 100]).unwrap();
    // What is opened next ends what was open.
    wire.open(false, "files.lab", 81, 20_000).unwrap();
    wire.close();
    assert_eq!(failed(&wire.send(b"x")), "the connection is closed");
    assert!(matches!(wire.receive(&mut [0], 10), Err(WireError::Failed(_))));
    drop(wire);
    assert_eq!(
        lab.log[2..],
        [
            "send 100 30000", "send 60 29900", "send 20 29800", "close 1", "resolve files.lab 12000",
            "connect 10.0.0.1:81 5000", "close 1",
        ]
    );

    let mut lab = Lab::new();
    lab.takes = 0;
    let mut wire = PlainWire::new(&mut lab);
    wire.open(false, "files.lab", 80, 20_000).unwrap();
    assert_eq!(failed(&wire.send(b"x")), "the server does not answer");
}
