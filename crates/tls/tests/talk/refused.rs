//! Servers that are not believed, and what is said about them.

use duffos_tls::{CertificateError, LIST_MADE, Library, NoRandom, Random, Session, TlsError, Trust};
use rustls::CipherSuite;
use rustls::version::{TLS12, TLS13};
use std::sync::Arc;

use crate::lab_tls::{self, Shown};
use crate::line::{Answer, Broken, Line};
use crate::{BOTH, Dice, NOW, ROOT, connect, showing, trust};

/// What is said when a server shows this for `host`.
fn refused(name: &str, host: &str) -> String {
    let said = [BOTH, &[&TLS12]].map(|versions| {
        let mut line = Line::open(showing(name, versions), Answer::Whole(b"secret".to_vec()));
        let error = connect(&mut line, host).unwrap_err();
        // The server is told that something is wrong with its certificate, and
        // gets to hear nothing else.
        let complaint = line.complaint.expect("the server was not told");
        assert!(complaint.contains("alert"), "{complaint}");
        assert!(line.heard.is_empty() && !line.server.unwrap().agreed);
        error.to_string()
    });
    assert_eq!(said[0], said[1]);
    said[0].clone()
}

#[test]
fn a_certificate_that_is_wrong_is_refused_in_words() {
    for (name, words) in [
        ("expired", "the certificate was good until 1 Jan 2021 (it is 22 Dec 2026)"),
        ("notyet", "the certificate is not good before 1 Jan 2048 (it is 22 Dec 2026)"),
        ("othername", "the certificate is for www.example.org, example.org, not for files.lab"),
        ("unknown", "the certificate is not signed by anybody this computer trusts"),
        ("alone", "the certificate is not signed by anybody this computer trusts"),
        ("short", "the certificate rests on a key of 1536 bits, which is too short to be safe"),
        ("short-signer", "the certificate rests on a key of 1024 bits, which is too short to be safe"),
        ("wrongorder", "the server sends its certificates in the wrong order"),
        ("homemade", "the certificate is not signed by anybody this computer trusts"),
        ("selfmade", "the server shows a certificate for signing others, and none for a server"),
        ("client", "the certificate is not meant for a server"),
        // Signed by somebody who may not sign, and over a sum nobody takes any
        // more.
        ("cheat", "the certificate of the server cannot be used for this"),
        ("sha1", "the certificate of the server cannot be used for this"),
        ("good-address", "the certificate is for 10.77.0.1, not for files.lab"),
    ] {
        assert_eq!(refused(name, "files.lab"), words, "{name}");
    }
    assert_eq!(refused("good", "10.77.0.1"), "the certificate is for files.lab, gateway.lab, not for 10.77.0.1");
    // One name for all of a kind does not stand for what lies deeper, nor for
    // what is above.
    for host in ["files.lab", "a.b.files.lab", "files.lab.example.org"] {
        assert_eq!(refused("good-star", host), format!("the certificate is for *.files.lab, not for {host}"));
    }
}

#[test]
fn those_everybody_trusts_do_not_know_the_lab() {
    let mozilla = Arc::new(Trust::mozilla(Library::built_in::<Dice>()));
    let mut line = Line::open(showing("good", BOTH), Answer::Echo);
    let error = Session::connect(&mut line, "files.lab", &mozilla, NOW, 1000).unwrap_err();
    assert_eq!(error, TlsError::Certificate(CertificateError::NotTrusted));
    // With one of the computer's own beside them the lab is known.
    let mut both = Trust::mozilla(Library::built_in::<Dice>());
    both.add(ROOT).unwrap();
    let mut line = Line::open(showing("good", BOTH), Answer::Echo);
    Session::connect(&mut line, "files.lab", &Arc::new(both), NOW, 1000).unwrap();
}

#[test]
fn a_server_that_has_signed_for_itself_can_be_added() {
    let homemade = include_bytes!("../../../../tests/certificates/homemade.der");
    let selfmade = include_bytes!("../../../../tests/certificates/selfmade.der");
    let mut trust = Trust::nobody(Library::built_in::<Dice>());
    trust.add(homemade).unwrap();
    trust.add(selfmade).unwrap();
    let trust = Arc::new(trust);
    let connect_to = |name, host| {
        let mut line = Line::open(showing(name, BOTH), Answer::Echo);
        Session::connect(&mut line, host, &trust, NOW, 1000)
    };
    let connect = |name| connect_to(name, "files.lab");
    connect("homemade").unwrap();
    // One that may sign for others is none for a server, whoever trusts it.
    assert_eq!(connect("selfmade").unwrap_err(), TlsError::Certificate(CertificateError::ForSigning));
    // Whoever has the key of that server cannot be another one with it.
    assert_eq!(connect_to("neighbour", "www.example.org").unwrap_err(), TlsError::Certificate(CertificateError::NotTrusted));
    // The two have one key, but not one name.
    assert_eq!(connect("good").unwrap_err(), TlsError::Certificate(CertificateError::NotTrusted));
}

#[test]
fn whoever_signs_is_believed_only_between_the_days_of_its_certificate() {
    let past = include_bytes!("../../../../tests/certificates/past-root.der");
    let coming = include_bytes!("../../../../tests/certificates/coming-root.der");
    let mut trust = Trust::mozilla(Library::built_in::<Dice>());
    for signer in [&past[..], coming, ROOT] {
        trust.add(signer).unwrap();
    }
    let trust = Arc::new(trust);
    let connect_at = |name, utc| {
        let mut line = Line::open(showing(name, BOTH), Answer::Echo);
        Session::connect(&mut line, "files.lab", &trust, utc, 1000).map(drop).map_err(|error| error.to_string())
    };
    let said = |words: &str| Err(format!("the certificate on this computer that vouches for the server {words}"));
    // Their servers show certificates that are good themselves.
    assert_eq!(connect_at("under-past", NOW), said("was good until 1 Jan 2021 (it is 22 Dec 2026)"));
    assert_eq!(connect_at("under-coming", NOW), said("is not good before 1 Jan 2048 (it is 22 Dec 2026)"));
    // Beside them the one that is good is believed as ever.
    assert_eq!(connect_at("good", NOW), Ok(()));
    // From the first second of its first day to the last one: 1 January 2048 and 31 December 2049.
    let (first, last) = (2_461_449_600, 2_524_607_999);
    assert_eq!(connect_at("under-coming", first - 1), said("is not good before 1 Jan 2048 (it is 31 Dec 2047)"));
    assert_eq!(connect_at("under-coming", first), Ok(()));
    assert_eq!(connect_at("under-coming", last), Ok(()));
    // That was the last second of the server's own as well, which is what is looked at first.
    let words = "the certificate was good until 31 Dec 2049 (it is 1 Jan 2050)";
    assert_eq!(connect_at("under-coming", last + 1), Err(words.into()));
    // Whoever is called by another name is told that nobody knows it, not that a date is wrong.
    assert_eq!(connect_at("unknown", NOW), Err("the certificate is not signed by anybody this computer trusts".into()));
}

#[test]
fn whoever_is_added_has_to_have_a_certificate_and_a_good_key() {
    let mut trust = Trust::nobody(Library::built_in::<Dice>());
    assert_eq!(trust.add(b"-----BEGIN CERTIFICATE-----"), Err(CertificateError::Unreadable));
    assert_eq!(trust.add(&ROOT[..ROOT.len() - 1]), Err(CertificateError::Unreadable));
    assert_eq!(trust.add(&[]), Err(CertificateError::Unreadable));
    let weak = include_bytes!("../../../../tests/certificates/weak-middle.der");
    assert_eq!(trust.add(weak), Err(CertificateError::ShortKey { bits: 1024 }));
}

#[test]
fn a_clock_that_cannot_be_right_is_named() {
    // 3 January 2020, and the day before the program was made: not a word is
    // sent.
    for (utc, day) in [(1_578_009_600, "3 Jan 2020"), (LIST_MADE - 1, "9 Nov 2026"), (0, "1 Jan 1970")] {
        let error = Session::connect(&mut Broken, "files.lab", &trust(), utc, 1000).unwrap_err();
        let words = format!("the clock of this computer says {day}, and a certificate cannot be checked by it; set the clock");
        assert_eq!(error.to_string(), words);
    }
    let mut line = Line::open(showing("good", BOTH), Answer::Echo);
    Session::connect(&mut line, "files.lab", &trust(), LIST_MADE, 1000).unwrap();
    // A clock that is far ahead can only be told by what it says of the
    // certificates; a year with five digits does no harm.
    for utc in [2_600_000_000, 1 << 40, u64::MAX] {
        let mut line = Line::open(showing("good", BOTH), Answer::Echo);
        let error = Session::connect(&mut line, "files.lab", &trust(), utc, 1000).unwrap_err();
        assert!(matches!(error, TlsError::Certificate(CertificateError::Expired { .. })), "{utc}: {error}");
    }
}

#[test]
fn without_random_numbers_there_is_no_connection() {
    struct Nothing;

    impl Random for Nothing {
        fn fill(_: &mut [u8]) -> Result<(), NoRandom> {
            Err(NoRandom)
        }
    }

    let error = Session::connect(&mut Broken, "files.lab", &Arc::new(Trust::mozilla(Library::built_in::<Nothing>())), NOW, 1000).unwrap_err();
    assert_eq!(error, TlsError::NoRandom);
    assert!(error.to_string().ends_with("move the mouse and try again"));
}

#[test]
fn nothing_in_common() {
    // A server that wants a cipher for RSA, and has a certificate for another
    // kind of key.
    let mut provider = rustls_rustcrypto::provider();
    provider.cipher_suites.retain(|known| known.suite() == CipherSuite::TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256);
    let config = lab_tls::config_with(provider, Shown::named("good").unwrap(), &[&TLS12]).unwrap();
    let mut line = Line::open(config, Answer::Echo);
    let error = connect(&mut line, "files.lab").unwrap_err();
    assert_eq!(error.to_string(), "the server and this computer have no encryption in common");
}

#[test]
fn a_server_that_does_not_encrypt_is_none() {
    let mut line = Line::open(showing("good", &[&TLS13]), Answer::Silent);
    line.dead = true;
    line.put(b"HTTP/1.1 400 Bad Request\r\n\r\n");
    let error = connect(&mut line, "files.lab").unwrap_err();
    assert_eq!(error.to_string(), "what the server sent is not an encrypted connection");
}

#[test]
fn a_name_that_no_certificate_can_be_for() {
    for host in ["", "a b", "files..lab"] {
        let error = Session::connect(&mut Broken, host, &trust(), NOW, 1000).unwrap_err();
        assert_eq!(error.to_string(), format!("the certificate is not for {host}"));
    }
}
