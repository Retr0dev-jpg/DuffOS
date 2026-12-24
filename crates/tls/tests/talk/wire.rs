//! Fetching from a server that encrypts, with `duffos-fetch` on top.

use duffos_fetch::{About, Sink, Stop, Wanted, fetch};
use duffos_tls::{Computer, Library, Seconds, SecureWire, TlsError};
use rustls::version::TLS12;

use crate::line::{Answer, Line};
use crate::{BOTH, Dice, NOW, ROOT, row, showing};

/// A computer with this clock and these files among its certificates.
struct Lab(Option<Seconds>, &'static [&'static [u8]]);

impl Computer for Lab {
    fn library(&mut self) -> Result<Library, TlsError> {
        Ok(Library::built_in::<Dice>())
    }

    fn utc(&mut self) -> Option<Seconds> {
        self.0
    }

    fn certificates(&mut self) -> Vec<(String, Vec<u8>)> {
        self.1.iter().enumerate().map(|(at, bytes)| (format!("{at}.der"), bytes.to_vec())).collect()
    }
}

/// Keeps what comes.
#[derive(Default)]
struct Kept(Vec<u8>);

impl Sink for Kept {
    fn start(&mut self, _: &About<'_>) -> Result<(), Stop> {
        Ok(())
    }

    fn data(&mut self, bytes: &[u8]) -> Result<(), Stop> {
        self.0.extend_from_slice(bytes);
        Ok(())
    }

    fn progress(&mut self, _: u64, _: Option<u64>) -> Result<(), Stop> {
        Ok(())
    }
}

/// Fetches this address, and says what came or what was said instead.
fn get(line: Line, computer: Lab, address: &str) -> Result<Vec<u8>, String> {
    let mut wire = SecureWire::new(line, computer);
    let mut kept = Kept::default();
    fetch(&mut wire, &mut kept, &Wanted::new(address, "test")).map_err(|error| error.to_string())?;
    Ok(kept.0)
}

fn page(head: &str, body: &[u8]) -> Vec<u8> {
    [format!("HTTP/1.1 200 OK\r\n{head}\r\n").as_bytes(), body].concat()
}

fn said(name: &str, answer: Answer) -> Line {
    Line::new(showing(name, BOTH), answer)
}

#[test]
fn a_page_comes_over_an_encrypted_connection() {
    let body = row(100_000);
    for head in ["Content-Length: 100000\r\n", ""] {
        for versions in [BOTH, &[&TLS12]] {
            let line = Line::new(showing("good", versions), Answer::Whole(page(head, &body)));
            assert!(get(line, Lab(Some(NOW), &[ROOT]), "https://files.lab/a").unwrap() == body);
        }
    }
    // A file among the certificates that is none, or that is damaged, does not
    // keep the others from being trusted.
    let line = said("good", Answer::Whole(page("", b"hello")));
    assert_eq!(get(line, Lab(Some(NOW), &[b"", b"read me", &[0x30; 40], ROOT]), "https://files.lab/").unwrap(), b"hello");
}

#[test]
fn a_page_without_a_length_that_was_cut_off_is_no_page() {
    let cut = |head: &str| {
        let line = said("good", Answer::Cut(page(head, b"half of it")));
        get(line, Lab(Some(NOW), &[ROOT]), "https://files.lab/").unwrap_err()
    };
    assert_eq!(cut(""), "files.lab: the connection was cut before the end");
    assert_eq!(cut("Content-Length: 30\r\n"), "files.lab: the connection was cut before the end");
    // One that is all there needs no goodbye.
    let line = said("good", Answer::Cut(page("Content-Length: 5\r\n", b"hello")));
    assert_eq!(get(line, Lab(Some(NOW), &[ROOT]), "https://files.lab/").unwrap(), b"hello");
}

#[test]
fn what_is_wrong_is_said_behind_the_name_of_the_server() {
    let answer = || Answer::Whole(page("", b"secret"));
    let ask = |name, computer| get(said(name, answer()), computer, "https://files.lab/").unwrap_err();
    assert_eq!(
        ask("expired", Lab(Some(NOW), &[ROOT])),
        "files.lab: the certificate was good until 1 Jan 2021 (it is 22 Dec 2026)"
    );
    assert_eq!(
        ask("good", Lab(Some(NOW), &[])),
        "files.lab: the certificate is not signed by anybody this computer trusts"
    );
    assert_eq!(
        ask("unknown", Lab(Some(NOW), &[ROOT, b"-----BEGIN CERTIFICATE-----"])),
        "files.lab: the certificate is not signed by anybody this computer trusts; 1.der holds no certificate it can use"
    );
    assert_eq!(
        ask("good", Lab(Some(1_577_836_800), &[ROOT])),
        "files.lab: the clock of this computer says 1 Jan 2020, and a certificate cannot be checked by it; set the clock"
    );
    assert_eq!(
        ask("good", Lab(None, &[ROOT])),
        "files.lab: the clock of this computer cannot be read, and without it a certificate cannot be checked"
    );
    let mut dead = said("good", answer());
    dead.dead = true;
    assert_eq!(get(dead, Lab(Some(NOW), &[ROOT]), "https://files.lab/").unwrap_err(), "files.lab: the server does not answer");
}

#[test]
fn an_encrypted_page_sends_to_none_that_is_not() {
    let answer = b"HTTP/1.1 302 Found\r\nLocation: http://files.lab/\r\nContent-Length: 0\r\n\r\n".to_vec();
    let line = said("good", Answer::Whole(answer));
    let error = get(line, Lab(Some(NOW), &[ROOT]), "https://files.lab/").unwrap_err();
    assert!(error.starts_with("files.lab: ") && error.contains("http://files.lab/"), "{error}");
}

/// A computer on which the library is not where it should be.
struct Without;

impl Computer for Without {
    fn library(&mut self) -> Result<Library, TlsError> {
        Err(TlsError::NoLibrary("there is no such file".into()))
    }

    fn utc(&mut self) -> Option<Seconds> {
        Some(NOW)
    }

    fn certificates(&mut self) -> Vec<(String, Vec<u8>)> {
        panic!("nobody is asked who is trusted")
    }
}

#[test]
fn without_the_library_only_what_is_encrypted_is_not_fetched() {
    let ask = |line, address: &str| {
        let mut kept = Kept::default();
        let mut wire = SecureWire::new(line, Without);
        fetch(&mut wire, &mut kept, &Wanted::new(address, "test")).map(|_| kept.0).map_err(|error| error.to_string())
    };
    let error = ask(said("good", Answer::Whole(page("", b"secret"))), "https://files.lab/").unwrap_err();
    assert_eq!(error, "files.lab: the library tls of the system, which encrypts, cannot be used (there is no such file)");
}
