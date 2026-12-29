//! From the name of a server to a connection, on a network that is made up.

use duffos_fetch::{Network, PatientWire, PlainWire, Wire, WireError};
use duffos_lang::said;
use duffos_net::{IpAddress, Ipv4, State};

/// The servers of a name, and what each of them does.
struct Lab {
    state: State,
    addresses: Result<Vec<IpAddress>, WireError>,
    /// Only the server with this last number answers.
    answers: u8,
    refuses: Option<u8>,
    now_ms: u64,
    /// What was done, and how long it could have taken.
    log: Vec<String>,
    /// How many bytes are taken at once; none: it is silent.
    takes: usize,
    /// It takes nothing from the first moment to the second.
    busy_ms: (u64, u64),
    /// What it has taken.
    taken: Vec<u8>,
    /// From this moment on it has everything that was sent.
    has_all_ms: u64,
}

impl Lab {
    fn new() -> Self {
        Self {
            state: State::Connected,
            addresses: Ok((1..=4).map(|last| Ipv4::new(10, 0, 0, last).into()).collect()),
            answers: 1,
            refuses: None,
            now_ms: 0,
            log: Vec::new(),
            takes: 1000,
            busy_ms: (0, 0),
            taken: Vec::new(),
            has_all_ms: 0,
        }
    }
}

impl Network for &mut Lab {
    type Socket = u8;

    fn offline(&mut self) -> Option<&'static str> {
        (self.state != State::Connected).then(|| self.state.sentence())
    }

    fn resolve(&mut self, name: &str, port: u16, ms: u64) -> Result<Vec<IpAddress>, WireError> {
        self.log.push(format!("resolve {name}:{port} {ms}"));
        if self.addresses.is_err() {
            self.now_ms += ms;
        }
        self.addresses.clone()
    }

    fn connect(&mut self, address: IpAddress, port: u16, ms: u64) -> Result<u8, WireError> {
        self.log.push(format!("connect {address}:{port} {ms}"));
        let last = address.to_mapped()[15];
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
        if self.takes == 0 || (self.busy_ms.0..self.busy_ms.1).contains(&self.now_ms) {
            self.now_ms += ms;
            return Err(WireError::Quiet);
        }
        self.now_ms += 100;
        let count = self.takes.min(bytes.len());
        self.taken.extend(&bytes[..count]);
        Ok(count)
    }

    fn flush(&mut self, _: &mut u8, ms: u64) -> Result<(), WireError> {
        self.log.push(format!("flush {ms}"));
        if self.now_ms >= self.has_all_ms {
            return Ok(());
        }
        self.now_ms += ms;
        Err(WireError::Quiet)
    }

    fn receive(&mut self, _: &mut u8, buffer: &mut [u8], ms: u64) -> Result<usize, WireError> {
        if (self.busy_ms.0..self.busy_ms.1).contains(&self.now_ms) {
            self.now_ms += ms;
            return Err(WireError::Quiet);
        }
        Ok(if self.busy_ms.1 == 0 { 0 } else { buffer.len() })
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
    assert_eq!(log, ["resolve files.lab:80 12000", "connect 10.0.0.1:80 2000", "close 1"]);
    // Two that say nothing leave time for the third.
    lab.answers = 3;
    let (result, log) = open(&mut lab, false, "files.lab");
    assert_eq!(result, Ok(()));
    assert_eq!(log[1..], ["connect 10.0.0.1:80 2000", "connect 10.0.0.2:80 2000", "connect 10.0.0.3:80 2000", "close 3"]);
    // One that refuses takes no time. Behind the last one nobody waits: it has what is left.
    (lab.refuses, lab.answers, lab.now_ms) = (Some(1), 4, 0);
    let (_, log) = open(&mut lab, false, "files.lab");
    assert_eq!((log[2].as_str(), log[4].as_str()), ("connect 10.0.0.2:80 2000", "connect 10.0.0.4:80 16000"));
}

#[test]
fn an_address_of_the_new_kind_that_leads_nowhere() {
    let mut lab = Lab::new();
    lab.addresses = Ok(vec![IpAddress::parse("2001:db8::9").unwrap(), Ipv4::new(10, 0, 0, 1).into()]);
    let (result, log) = open(&mut lab, false, "files.lab");
    assert_eq!((result, lab.now_ms), (Ok(()), 2_000));
    assert_eq!(log[1..], ["connect 2001:db8::9:80 2000", "connect 10.0.0.1:80 18000", "close 1"]);
}

#[test]
fn an_address_in_brackets() {
    let mut lab = Lab::new();
    lab.addresses = Ok(vec![IpAddress::parse("2001:db8::1").unwrap()]);
    let (result, log) = open(&mut lab, false, "[2001:db8::1]");
    assert_eq!(result, Ok(()));
    assert_eq!(log[..2], ["resolve 2001:db8::1:80 12000", "connect 2001:db8::1:80 20000"]);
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
            "send 100 30000", "send 60 29900", "send 20 29800", "close 1", "resolve files.lab:81 12000",
            "connect 10.0.0.1:81 2000", "close 1",
        ]
    );

    let mut lab = Lab::new();
    lab.takes = 0;
    let mut wire = PlainWire::new(&mut lab);
    wire.open(false, "files.lab", 80, 20_000).unwrap();
    assert_eq!(failed(&wire.send(b"x")), "the server does not answer");
}

#[test]
fn what_a_slow_machine_did_not_take_goes_out_first_with_the_next() {
    let mut lab = Lab::new();
    lab.busy_ms = (300, 13_000);
    let mut wire = PatientWire::new(&mut lab, || true);
    wire.open(false, "printer.lab", 9100, 1000).unwrap();
    // Three thousand bytes are taken, and then it is out of paper. That is said, and is no error.
    let (first, second) = (vec![1; 5000], vec![2; 10]);
    assert_eq!(wire.send(&first), Err(WireError::Quiet));
    assert_eq!(wire.now_ms(), 5300);
    assert_eq!(wire.send(&second), Err(WireError::Quiet));
    assert_eq!(wire.send(&[]), Ok(()));
    assert_eq!(wire.send(&[]), Ok(()));
    drop(wire);
    assert_eq!(lab.taken, [first, second].concat());
}

#[test]
fn whoever_wants_to_know_waits_until_a_slow_machine_has_everything() {
    let mut lab = Lab::new();
    (lab.busy_ms, lab.has_all_ms) = ((0, 6000), 20_000);
    let mut wire = PatientWire::new(&mut lab, || true);
    wire.open(false, "printer.lab", 9100, 1000).unwrap();
    // What was kept goes out before anybody asks whether it is there.
    assert_eq!(wire.send(&[1; 100]), Err(WireError::Quiet));
    assert_eq!((wire.flush(3000), wire.now_ms()), (Err(WireError::Quiet), 9100));
    assert_eq!((wire.flush(3000), wire.now_ms()), (Err(WireError::Quiet), 12_100));
    assert_eq!((wire.flush(30_000), wire.now_ms()), (Ok(()), 20_100));
    drop(wire);
    assert_eq!(lab.taken, [1; 100]);
}

#[test]
fn nobody_waits_for_a_slow_machine_who_does_not_want_to() {
    let mut lab = Lab::new();
    lab.busy_ms = (300, u64::MAX);
    let mut asked = 0;
    let mut wire = PatientWire::new(&mut lab, || {
        asked += 1;
        asked <= 10
    });
    wire.open(false, "printer.lab", 9100, 1000).unwrap();
    assert_eq!(wire.send(&[0; 5000]), Err(WireError::Stopped));
    // Whoever has said it once has said it for good, whatever is tried.
    assert_eq!(wire.receive(&mut [0; 4], 1000), Err(WireError::Stopped));
    assert_eq!(wire.flush(1000), Err(WireError::Stopped));
    assert_eq!(wire.open(false, "printer.lab", 9100, 1000), Err(WireError::Stopped));
    assert!(wire.now_ms() < 2000);
}

#[test]
fn an_answer_is_waited_for_as_long_as_was_said() {
    let mut lab = Lab::new();
    lab.busy_ms = (0, 3000);
    let mut wire = PatientWire::new(&mut lab, || true);
    wire.open(false, "printer.lab", 631, 1000).unwrap();
    assert_eq!((wire.receive(&mut [0; 4], 1000), wire.now_ms()), (Err(WireError::Quiet), 1000));
    assert_eq!((wire.receive(&mut [0; 4], 10_000), wire.now_ms()), (Ok(4), 3000));
}
