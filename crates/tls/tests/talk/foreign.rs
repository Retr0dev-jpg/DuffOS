//! Against a server that shares nothing with this project, nor with `rustls`
//! or RustCrypto: OpenSSL. It has to be installed, so this is only run when
//! asked for:
//!
//! ```text
//! cargo test -p duffos-tls --test talk -- --ignored openssl
//! ```

use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use duffos_fetch::{Wire, WireError};
use duffos_lang::said;
use duffos_tls::{Session, TlsError};

use crate::{NOW, trust};

/// A connection of the computer the tests run on.
struct Socket {
    stream: TcpStream,
    begun: Instant,
}

impl Socket {
    fn to(port: u16) -> Self {
        Self { stream: TcpStream::connect(("127.0.0.1", port)).unwrap(), begun: Instant::now() }
    }
}

impl Wire for Socket {
    fn open(&mut self, _: bool, _: &str, _: u16, _: u64) -> Result<(), WireError> {
        Ok(())
    }

    fn send(&mut self, bytes: &[u8]) -> Result<(), WireError> {
        self.stream.write_all(bytes).map_err(|_| WireError::Failed(said!("the connection was cut before the end")))
    }

    fn flush(&mut self, _: u64) -> Result<(), WireError> {
        Ok(())
    }

    fn receive(&mut self, buffer: &mut [u8], ms: u64) -> Result<usize, WireError> {
        self.stream.set_read_timeout(Some(Duration::from_millis(ms.max(1)))).unwrap();
        self.stream.read(buffer).map_err(|error| match error.kind() {
            ErrorKind::WouldBlock | ErrorKind::TimedOut => WireError::Quiet,
            _ => WireError::Failed(said!("the connection was cut before the end")),
        })
    }

    fn close(&mut self) {}

    fn now_ms(&mut self) -> u64 {
        self.begun.elapsed().as_millis() as u64
    }
}

/// `openssl s_server`, for as long as this is there.
struct OpenSsl {
    child: Child,
    port: u16,
}

impl OpenSsl {
    /// Shows `certificate`, whose key is `key`, and answers a request for a
    /// page with one that says how it is encrypted.
    fn start(certificate: &str, key: &str, more: &[&str]) -> Self {
        Self::with(certificate, key, &[&["-www"], more].concat())
    }

    /// Shows `certificate`, whose key is `key`, and sends what it is given.
    fn with(certificate: &str, key: &str, more: &[&str]) -> Self {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/certificates/");
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let mut child = Command::new("openssl")
            .args(["s_server", "-certform", "DER", "-keyform", "DER", "-accept", &port.to_string()])
            .args(["-cert", &format!("{folder}{certificate}.der"), "-key", &format!("{folder}{key}.key.der")])
            .args(["-cert_chain", &format!("{folder}middle.der")])
            .args(more)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("openssl is not installed");
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        assert!(lines.any(|line| line.unwrap() == "ACCEPT"), "openssl does not take {more:?}");
        // What it says goes nowhere from here on, but somebody has to take it.
        std::thread::spawn(move || lines.for_each(drop));
        Self { child, port }
    }

    /// Fetches the page.
    fn page(&self) -> Result<String, TlsError> {
        let mut socket = Socket::to(self.port);
        let mut session = Session::connect(&mut socket, "files.lab", &trust(), NOW, 10_000)?;
        session.send(&mut socket, b"GET / HTTP/1.0\r\n\r\n")?;
        let (mut page, mut buffer) = (Vec::new(), [0; 1000]);
        loop {
            match session.receive(&mut socket, &mut buffer, 10_000)? {
                0 => return Ok(String::from_utf8(page).unwrap()),
                count => page.extend_from_slice(&buffer[..count]),
            }
        }
    }
}

impl Drop for OpenSsl {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

const CURVES: [&str; 3] = ["X25519", "P-256", "P-384"];

#[test]
#[ignore = "needs OpenSSL"]
fn openssl_with_every_cipher_curve_and_key_of_tls_1_3() {
    for suite in ["TLS_CHACHA20_POLY1305_SHA256", "TLS_AES_128_GCM_SHA256", "TLS_AES_256_GCM_SHA384"] {
        for curve in CURVES {
            for (certificate, key) in KEYS {
                let server = OpenSsl::start(certificate, key, &["-tls1_3", "-ciphersuites", suite, "-groups", curve]);
                let page = server.page().unwrap_or_else(|error| panic!("{suite}, {curve}, {key}: {error}"));
                assert!(page.starts_with("HTTP/1.0 200 ok") && page.contains(&format!("New, TLSv1.3, Cipher is {suite}")), "{page}");
            }
        }
    }
}

const KEYS: [(&str, &str); 4] =
    [("good", "p256"), ("good-p384", "p384"), ("good-rsa2048", "rsa2048"), ("good-rsa4096", "rsa4096")];

#[test]
#[ignore = "needs OpenSSL"]
fn openssl_with_every_cipher_curve_and_key_of_tls_1_2() {
    for (certificate, key) in KEYS {
        let kind = if key.starts_with("rsa") { "RSA" } else { "ECDSA" };
        for suite in ["CHACHA20-POLY1305", "AES128-GCM-SHA256", "AES256-GCM-SHA384"] {
            let suite = format!("ECDHE-{kind}-{suite}");
            for curve in CURVES {
                let server = OpenSsl::start(certificate, key, &["-tls1_2", "-cipher", &suite, "-groups", curve]);
                let page = server.page().unwrap_or_else(|error| panic!("{suite}, {curve}, {key}: {error}"));
                assert!(page.contains(&format!("New, TLSv1.2, Cipher is {suite}")), "{page}");
            }
        }
    }
}

#[test]
#[ignore = "needs OpenSSL"]
fn openssl_that_takes_new_keys_on_the_way() {
    let mut server = OpenSsl::with("good", "p256", &["-tls1_3"]);
    let mut socket = Socket::to(server.port);
    let mut session = Session::connect(&mut socket, "files.lab", &trust(), NOW, 10_000).unwrap();
    let mut keyboard = server.child.stdin.take().unwrap();
    // It takes what it finds at once for one order or one piece of text, so
    // each has to be there whole and alone.
    let mut write = |text: &str| {
        keyboard.write_all(text.as_bytes()).unwrap();
        std::thread::sleep(Duration::from_millis(700));
    };
    // "k": the server takes a new key. "K": it wants one of the client as
    // well, which it gets with the next thing that is sent.
    for order in ["k\n", "K\n", "k\n", "K\n"] {
        session.send(&mut socket, b"hello\n").unwrap();
        write(order);
        write("here\n");
        let mut buffer = [0; 100];
        assert_eq!(session.receive(&mut socket, &mut buffer, 10_000), Ok(5));
        assert_eq!(buffer[..5], *b"here\n");
    }
    session.end(&mut socket).unwrap();
}

#[test]
#[ignore = "needs OpenSSL"]
fn openssl_with_what_is_out_of_date_is_refused() {
    for (certificate, words) in [
        ("expired", "the certificate was good until 1 Jan 2021 (it is 22 Dec 2026)"),
        ("othername", "the certificate is for www.example.org, example.org, not for files.lab"),
    ] {
        assert_eq!(OpenSsl::start(certificate, "p256", &[]).page().unwrap_err().to_string(), words);
    }
    // Versions and ciphers that are not safe any more.
    let nothing = "the server and this computer have no encryption in common";
    for more in [
        &["-tls1_1", "-cipher", "DEFAULT:@SECLEVEL=0"][..],
        &["-tls1_2", "-cipher", "ECDHE-ECDSA-AES128-SHA256"],
        &["-groups", "P-521"],
    ] {
        assert_eq!(OpenSsl::start("good", "p256", more).page().unwrap_err().to_string(), nothing, "{more:?}");
    }
}
