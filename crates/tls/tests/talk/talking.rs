//! Connections on which all is well, and what becomes of them on the way.

use duffos_fetch::{Wire, WireError};
use duffos_tls::{Session, TlsError};
use rustls::crypto::CryptoProvider;
use rustls::version::{TLS12, TLS13};
use rustls::{CipherSuite, NamedGroup};

use crate::lab_tls::{self, Shown};
use crate::line::{Answer, Line, gone};
use crate::{BOTH, NOW, all, connect, mixed, row, showing, trust};

/// The cryptography of the server, with this cipher and this curve alone.
fn only(suite: CipherSuite, group: NamedGroup) -> CryptoProvider {
    let mut provider = rustls_rustcrypto::provider();
    provider.cipher_suites.retain(|known| known.suite() == suite);
    provider.kx_groups.retain(|known| known.name() == group);
    assert_eq!((provider.cipher_suites.len(), provider.kx_groups.len()), (1, 1));
    provider
}

const GROUPS: [NamedGroup; 3] = [NamedGroup::X25519, NamedGroup::secp256r1, NamedGroup::secp384r1];

/// Has a client and a server that knows only these send bytes to each other
/// and back.
fn talk(suite: CipherSuite, group: NamedGroup, shown: &str, version: &str) {
    let versions = if version == "TLSv1_3" { &[&TLS13] } else { &[&TLS12] };
    let config = lab_tls::config_with(only(suite, group), Shown::named(shown).unwrap(), versions).unwrap();
    let mut line = Line::open(config, Answer::Echo);
    let mut session = connect(&mut line, "files.lab").unwrap_or_else(|error| panic!("{suite:?}, {group:?}, {shown}: {error}"));
    // More than one record, and not a whole number of them.
    let sent = row(40_000);
    session.send(&mut line, &sent).unwrap();
    let (mut came, mut buffer) = (Vec::new(), [0; 5000]);
    while came.len() < sent.len() {
        let count = session.receive(&mut line, &mut buffer, 100).unwrap();
        came.extend_from_slice(&buffer[..count]);
    }
    assert!(came == sent && line.heard == sent, "{suite:?}, {group:?}");
    assert_eq!(session.receive(&mut line, &mut buffer, 100), Err(TlsError::Wire(WireError::Quiet)));
    session.end(&mut line).unwrap();
    let server = line.server.as_ref().unwrap();
    assert!(server.agreed && server.ended && line.complaint.is_none());
    assert_eq!(server.agreement().unwrap(), format!("{version}, {suite:?}"));
}

#[test]
fn every_cipher_and_every_curve_of_tls_1_3() {
    for suite in [
        CipherSuite::TLS13_CHACHA20_POLY1305_SHA256,
        CipherSuite::TLS13_AES_128_GCM_SHA256,
        CipherSuite::TLS13_AES_256_GCM_SHA384,
    ] {
        for group in GROUPS {
            talk(suite, group, "good", "TLSv1_3");
        }
    }
}

#[test]
fn every_cipher_and_every_curve_of_tls_1_2() {
    for (suite, shown) in [
        (CipherSuite::TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256, "good"),
        (CipherSuite::TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256, "good-p384"),
        (CipherSuite::TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384, "good"),
        (CipherSuite::TLS_ECDHE_RSA_WITH_CHACHA20_POLY1305_SHA256, "good-rsa2048"),
        (CipherSuite::TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256, "good-rsa4096"),
        (CipherSuite::TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384, "good-rsa2048"),
    ] {
        for group in GROUPS {
            talk(suite, group, shown, "TLSv1_2");
        }
    }
}

#[test]
fn every_kind_of_key_under_a_certificate() {
    for shown in ["good", "good-p384", "good-rsa2048", "good-rsa4096"] {
        talk(CipherSuite::TLS13_CHACHA20_POLY1305_SHA256, NamedGroup::X25519, shown, "TLSv1_3");
    }
}

#[test]
fn what_the_two_like_best() {
    for (versions, agreement) in [
        (BOTH, "TLSv1_3, TLS13_CHACHA20_POLY1305_SHA256"),
        (&[&TLS12], "TLSv1_2, TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256"),
    ] {
        let mut line = Line::open(showing("good", versions), Answer::Echo);
        connect(&mut line, "files.lab").unwrap();
        assert_eq!(line.server.as_ref().unwrap().agreement().unwrap(), agreement);
    }
}

#[test]
fn a_server_is_known_by_its_address_and_by_a_name_of_a_kind() {
    for (shown, host) in [("good", "gateway.lab"), ("good", "FILES.LAB"), ("good", "files.lab."), ("good-address", "10.77.0.1"), ("good-star", "a.files.lab")] {
        let mut line = Line::open(showing(shown, BOTH), Answer::Echo);
        assert!(connect(&mut line, host).is_ok(), "{host}");
    }
}

#[test]
fn an_answer_that_is_whole_and_one_that_was_cut_off() {
    for versions in [BOTH, &[&TLS12]] {
        let answer = row(50_000);
        for piece in [1, 17, 4096, usize::MAX] {
            let mut line = Line::open(showing("good", versions), Answer::Whole(answer.clone()));
            line.piece = piece;
            let mut session = connect(&mut line, "files.lab").unwrap();
            session.send(&mut line, b"please").unwrap();
            assert_eq!(line.heard, b"please");
            assert!(all(&mut session, &mut line).unwrap() == answer, "in pieces of {piece}");
            // It stays so, and there is still something that can be said.
            assert_eq!(session.receive(&mut line, &mut [0; 10], 100), Ok(0));
            session.send(&mut line, b"thank you").unwrap();
            session.end(&mut line).unwrap();
            assert_eq!(line.heard, b"pleasethank you");
        }
        // All of it came, and the server did not say that it was all.
        let mut line = Line::open(showing("good", versions), Answer::Cut(answer.clone()));
        let mut session = connect(&mut line, "files.lab").unwrap();
        session.send(&mut line, b"please").unwrap();
        assert_eq!(all(&mut session, &mut line), Err(TlsError::CutOff));
    }
}

/// How many bytes a server sends until all is said, and until the two have
/// agreed.
fn lengths(versions: &[&'static rustls::SupportedProtocolVersion]) -> (usize, usize) {
    let mut line = Line::open(showing("good", versions), Answer::Whole(row(100)));
    let mut session = connect(&mut line, "files.lab").unwrap();
    let agreed = line.came;
    session.send(&mut line, b"please").unwrap();
    all(&mut session, &mut line).unwrap();
    (line.sent_by_server, agreed)
}

/// What comes of a connection that is broken in one place.
fn attempt(line: &mut Line) -> Result<Vec<u8>, TlsError> {
    let mut session = connect(line, "files.lab")?;
    session.send(line, b"please")?;
    all(&mut session, line)
}

#[test]
fn a_line_that_ends_anywhere_is_never_taken_for_the_end() {
    for versions in [BOTH, &[&TLS12]] {
        let (total, _) = lengths(versions);
        for cut in (0..total).step_by(if cfg!(debug_assertions) { 7 } else { 1 }) {
            let mut line = Line::open(showing("good", versions), Answer::Whole(row(100)));
            line.cut_after = Some(cut);
            let came = attempt(&mut line);
            // A signature has a byte more or less each time, and so has the
            // whole: this may have been the end.
            let expected = if line.sent_by_server > cut { Err(TlsError::CutOff) } else { Ok(row(100)) };
            assert_eq!(came, expected, "after {cut} of {total}");
        }
    }
}

#[test]
fn after_a_line_that_nothing_can_be_sent_on_there_is_no_going_on() {
    for versions in [BOTH, &[&TLS12]] {
        let mut agreed = 0;
        for sends in 0..8 {
            let mut line = Line::open(showing("good", versions), Answer::Echo);
            line.sends_left = sends;
            let gone = Err(TlsError::Wire(gone()));
            let Ok(mut session) = connect(&mut line, "files.lab") else {
                continue;
            };
            agreed += 1;
            let (mut failed, mut buffer) = (None, [0; 100]);
            for _ in 0..8 {
                match session.send(&mut line, b"please") {
                    // What came before it is there; nothing is waited for
                    // after it, and nothing is sent any more.
                    Err(error) => {
                        assert_eq!(Err(&error), gone.as_ref());
                        line.sends_left = usize::MAX;
                        let went = *failed.get_or_insert(line.went);
                        let before_ms = line.now_ms;
                        assert_eq!(session.receive(&mut line, &mut buffer, 100).map(drop), gone);
                        assert_eq!(session.end(&mut line), gone);
                        assert_eq!((line.went, line.now_ms), (went, before_ms));
                    }
                    Ok(()) => assert_eq!(session.receive(&mut line, &mut buffer, 100), Ok(6)),
                }
            }
            assert!(failed.is_some());
        }
        assert!(agreed > 3, "{agreed}");
    }
}

#[test]
fn what_came_before_a_mistake_is_handed_on() {
    for versions in [BOTH, &[&TLS12]] {
        let mut line = Line::open(showing("good", versions), Answer::Whole(row(100)));
        let mut session = connect(&mut line, "files.lab").unwrap();
        // The answer and the goodbye come together, and this is the end of
        // the goodbye.
        line.meddler = Some(Box::new(|_, bytes| {
            if let Some(last) = bytes.last_mut() {
                *last ^= 1;
            }
        }));
        session.send(&mut line, b"please").unwrap();
        let mut buffer = [0; 200];
        assert_eq!(session.receive(&mut line, &mut buffer, 100), Ok(100));
        assert!(buffer[..100] == row(100));
        for _ in 0..2 {
            assert!(matches!(session.receive(&mut line, &mut buffer, 100), Err(TlsError::Broken(_))));
        }
    }
}

/// Turns one bit of what the server sends, in every `step`th of its bytes.
fn turn_bits(step: usize) {
    for versions in [BOTH, &[&TLS12]] {
        let (total, _) = lengths(versions);
        for place in (0..total).step_by(step) {
            let mut line = Line::open(showing("good", versions), Answer::Whole(row(100)));
            line.meddler = Some(Box::new(move |before, bytes| {
                if let Some(byte) = place.checked_sub(before).and_then(|at| bytes.get_mut(at)) {
                    *byte ^= 1 << (mixed(place as u64) % 8);
                }
            }));
            let came = attempt(&mut line);
            // The number of the version in front of a record says nothing any
            // more, and nobody looks at it. Everything else is noticed.
            if let Ok(came) = came {
                assert_eq!(came, row(100), "byte {place} of {total}");
            }
        }
    }
}

#[test]
fn a_bit_that_is_turned_on_the_way_changes_nothing_that_is_believed() {
    turn_bits(11);
}

#[test]
#[ignore = "takes a minute, or twelve seconds with --release"]
fn every_byte_with_a_bit_turned() {
    turn_bits(1);
}

#[test]
fn whatever_comes_the_client_gives_up_in_good_order() {
    let mut number = 0;
    let mut dice = |below: usize| {
        number += 1;
        mixed(number) as usize % below
    };
    for round in 0..if cfg!(debug_assertions) { 20_000 } else { 200_000 } {
        let mut line = Line::open(showing("good", BOTH), Answer::Silent);
        line.dead = true;
        // Often it begins as a record does, so that somebody reads on.
        if round % 4 != 0 {
            let length = dice(300);
            line.put(&[[20, 21, 22, 23][dice(4)], 3, dice(5) as u8, (length >> 8) as u8, length as u8, dice(25) as u8, 0, 0]);
        }
        let noise: Vec<u8> = (0..dice(400)).map(|_| dice(256) as u8).collect();
        line.put(&noise);
        assert!(connect(&mut line, "files.lab").is_err());
    }
}

#[test]
fn a_message_without_an_end_is_given_up() {
    let mut line = Line::open(showing("good", BOTH), Answer::Silent);
    line.dead = true;
    // The beginning of a message of 60,000 bytes, and records that go on with it.
    let mut record = vec![22, 3, 3, 0x40, 0];
    record.extend([2, 0, 0xEA, 0x60]);
    record.extend(vec![0; 0x4000 - 4]);
    line.put(&record);
    record[5..9].fill(0);
    for _ in 0..20 {
        line.put(&record);
    }
    let error = connect(&mut line, "files.lab").unwrap_err();
    assert!(matches!(error, TlsError::Broken(_)), "{error}");
    assert!(line.came < 200_000, "{} bytes were taken", line.came);
}

#[test]
fn a_server_that_says_nothing_is_given_up_in_time() {
    let mut line = Line::open(showing("good", BOTH), Answer::Silent);
    line.dead = true;
    assert_eq!(connect(&mut line, "files.lab").unwrap_err(), TlsError::Wire(WireError::Quiet));
    assert_eq!(line.now_ms(), 11_000);
}

#[test]
fn whoever_waits_is_asked_in_time_whatever_comes() {
    let mut line = Line::open(showing("good", BOTH), Answer::Whole(row(16_000)));
    let mut session = connect(&mut line, "files.lab").unwrap();
    session.send(&mut line, b"please").unwrap();
    // One record, of which there is always something more.
    (line.piece, line.piece_ms) = (100, 30);
    let (mut buffer, mut waits) = ([0; 16_000], 0);
    let count = loop {
        let before_ms = line.now_ms;
        let came = session.receive(&mut line, &mut buffer, 100);
        assert!(line.now_ms - before_ms <= 120);
        match came {
            Err(TlsError::Wire(WireError::Quiet)) => waits += 1,
            other => break other.unwrap(),
        }
    };
    assert_eq!((count, waits), (16_000, 40));
    assert!(buffer[..] == row(16_000));
}

#[test]
fn a_server_that_takes_its_time_gets_everything_in_its_order() {
    // The wire keeps what is not taken, and goes on with it when it is told to.
    let sent = row(100_000);
    for (stalls, versions) in [(1, BOTH), (3, BOTH), (3, &[&TLS12])] {
        let mut line = Line::open(showing("good", versions), Answer::Echo);
        let mut session = connect(&mut line, "files.lab").unwrap();
        line.stalls = stalls;
        // The first is more than one record.
        for piece in [&sent[..40_000], &sent[40_000..50_000], &sent[50_000..]] {
            match session.send(&mut line, piece) {
                Err(TlsError::Wire(WireError::Quiet)) => while line.send(&[]).is_err() {},
                other => other.unwrap(),
            }
        }
        assert!(line.complaint.is_none() && line.heard == sent, "{:?}, {} bytes", line.complaint, line.heard.len());
        let mut came = vec![0; sent.len()];
        let mut count = 0;
        while count < came.len() {
            count += session.receive(&mut line, &mut came[count..], 100).unwrap();
        }
        assert!(came == sent);
    }
}

#[test]
fn an_answer_is_heard_while_the_server_takes_nothing() {
    let mut line = Line::open(showing("good", BOTH), Answer::Silent);
    let mut session = connect(&mut line, "files.lab").unwrap();
    line.stalls = usize::MAX;
    assert_eq!(session.send(&mut line, b"a document"), Err(TlsError::Wire(WireError::Quiet)));
    let mut buffer = [0; 100];
    let begun_ms = line.now_ms;
    assert_eq!(session.receive(&mut line, &mut buffer, 0), Err(TlsError::Wire(WireError::Quiet)));
    line.say(b"no more of it");
    assert_eq!(session.receive(&mut line, &mut buffer, 0), Ok(13));
    assert_eq!((&buffer[..13], line.now_ms), (&b"no more of it"[..], begun_ms));
}

#[test]
fn two_connections_at_once() {
    let mut lines = [showing("good", BOTH), showing("good-rsa2048", &[&TLS12])].map(|config| Line::open(config, Answer::Echo));
    let mut sessions: Vec<Session> = lines.iter_mut().map(|line| connect(line, "files.lab").unwrap()).collect();
    for round in 1..20 {
        for (session, line) in sessions.iter_mut().zip(&mut lines) {
            session.send(line, &row(round * 100)).unwrap();
        }
        for (session, line) in sessions.iter_mut().zip(&mut lines) {
            let mut came = vec![0; round * 100];
            assert_eq!(session.receive(line, &mut came, 100), Ok(round * 100));
            assert!(came == row(round * 100));
        }
    }
}

#[test]
fn a_connection_fits_into_the_stack_of_a_program() {
    // A program has 256 KiB. The largest numbers are those of RSA with 4096
    // bits and of the curve P-384. The server is on the same stack here.
    let talking = || {
        for shown in ["good-rsa4096", "good-p384"] {
            let mut line = Line::open(showing(shown, BOTH), Answer::Echo);
            Session::connect(&mut line, "files.lab", &trust(), NOW, 1000).unwrap();
        }
    };
    std::thread::Builder::new().stack_size(160 * 1024).spawn(talking).unwrap().join().unwrap();
}
