//! What [`fetch`] makes of the answers of servers, good and bad.

use duffos_fetch::{About, Done, FetchError, Sink, Stop, Trouble, Wanted, WireError, fetch};
use duffos_lang::said;
use duffos_net::State;
use duffos_net::http::{HttpError, UrlError};

use crate::web::{Answer, Chance, End, Web, moved, ok, row, with_ranges};

/// Keeps what it is given.
#[derive(Default)]
struct Kept {
    /// Where it was found, how many bytes are left out, how many there are,
    /// and the tag.
    about: Option<(String, u64, Option<u64>, Option<String>)>,
    bytes: Vec<u8>,
    progress: Vec<(u64, Option<u64>)>,
    /// Wants no more than this many bytes.
    enough: Option<usize>,
    /// Stops when it was asked how far it is so often.
    patience: Option<usize>,
}

impl Sink for Kept {
    fn start(&mut self, about: &About<'_>) -> Result<(), Stop> {
        assert_eq!(self.about, None, "it began twice");
        self.about = Some((about.url.to_string(), about.from, about.total, about.tag.map(String::from)));
        Ok(())
    }

    fn data(&mut self, bytes: &[u8]) -> Result<(), Stop> {
        assert!(self.about.is_some() && !bytes.is_empty());
        self.bytes.extend_from_slice(bytes);
        match self.enough {
            Some(enough) if self.bytes.len() > enough => Err(Stop::Because(said!("no space left"))),
            _ => Ok(()),
        }
    }

    fn progress(&mut self, done: u64, total: Option<u64>) -> Result<(), Stop> {
        self.progress.push((done, total));
        if self.patience.is_some_and(|patience| self.progress.len() > patience) { Err(Stop::ByUser) } else { Ok(()) }
    }
}

fn wanted(url: &str) -> Wanted<'_> {
    Wanted::new(url, "tests")
}

/// Fetches into memory, and sees to it that no connection stays open.
fn get(web: &mut Web, wanted: &Wanted<'_>) -> (Result<Done, FetchError>, Kept) {
    let mut kept = Kept::default();
    let result = fetch(web, &mut kept, wanted);
    assert!(!web.is_open());
    (result, kept)
}

fn words(result: &Result<Done, FetchError>) -> String {
    result.as_ref().map(|done| format!("{done:?}")).unwrap_or_else(|error| error.to_string())
}

#[test]
fn a_thing_comes_whole_however_it_is_sent() {
    let body = row(20_000);
    let chunks = {
        let mut bytes = Vec::new();
        for piece in body.chunks(777) {
            bytes.extend_from_slice(format!("{:x};x=y\r\n", piece.len()).as_bytes());
            bytes.extend_from_slice(piece);
            bytes.extend_from_slice(b"\r\n");
        }
        bytes.extend_from_slice(b"0\r\nX: y\r\n\r\n");
        bytes
    };
    let answers = [
        (ok(&body), Some(20_000)),
        // A server that says the length and leaves the connection open.
        (ok(&body).ending(End::Silent), Some(20_000)),
        (Answer::new("HTTP/1.1 200 OK\nTransfer-Encoding: chunked\n", &chunks).ending(End::Silent), None),
        (Answer::new("HTTP/1.0 200 OK\n", &body), None),
    ];
    for (answer, total) in answers {
        for piece in [1, 2, 7, 100, usize::MAX] {
            let mut web = Web::new({
                let answer = answer.clone();
                move |_| answer.clone()
            });
            web.piece = piece;
            let (result, kept) = get(&mut web, &wanted("http://files.lab/a.bin"));
            let done = result.unwrap();
            assert_eq!((done.status, done.from, done.bytes, done.url.as_str()), (200, 0, 20_000, "http://files.lab/a.bin"));
            assert!(kept.bytes == body);
            assert_eq!(kept.about, Some(("http://files.lab/a.bin".into(), 0, total, None)));
            assert_eq!(kept.progress.last(), Some(&(20_000, total)));
            assert!(kept.progress.is_sorted());
            assert_eq!(web.opened, 1);
        }
    }
    // Nothing at all is a thing too.
    let (result, kept) = get(&mut Web::new(|_| ok(b"")), &wanted("files.lab/empty"));
    assert_eq!((result.unwrap().bytes, kept.about.unwrap().2), (0, Some(0)));
    let (result, _) = get(&mut Web::new(|_| Answer::new("HTTP/1.1 204 No Content\n", b"")), &wanted("files.lab/empty"));
    assert_eq!(result.unwrap().status, 204);
}

#[test]
fn the_request_that_is_sent() {
    let mut web = Web::new(|_| ok(b"x"));
    get(&mut web, &wanted("https://Files.lab:8443/a?b#c")).0.unwrap();
    let asked = &web.asked[0];
    assert_eq!((asked.secure, asked.host.as_str(), asked.port), (true, "files.lab", 8443));
    assert!(asked.request.starts_with("GET /a?b HTTP/1.1\r\nHost: files.lab:8443\r\nUser-Agent: tests\r\n"), "{}", asked.request);
    assert_eq!((asked.header("Range"), asked.header("Accept-Encoding")), (None, Some("identity")));
}

#[test]
fn only_the_head_is_asked_for() {
    let mut web = Web::new(|asked| {
        assert!(asked.request.starts_with("HEAD /a HTTP/1.1\r\n") && asked.header("Range").is_none());
        Answer::new("HTTP/1.1 200 OK\nETag: \"7\"\nContent-Length: 1000\n", b"")
    });
    let wanted = Wanted { only_head: true, resume: Some((10, "\"7\"")), limit: 5, ..wanted("files.lab/a") };
    let (result, kept) = get(&mut web, &wanted);
    let done = result.unwrap();
    assert_eq!((done.status, done.bytes, done.tag.as_deref()), (200, 0, Some("\"7\"")));
    assert_eq!((kept.about, kept.bytes), (None, vec![]));
}

#[test]
fn an_answer_that_is_cut_anywhere_is_an_error() {
    let body = row(300);
    let whole = with_ranges(
        &crate::web::Asked { secure: false, host: String::new(), port: 80, request: String::new() },
        &body,
        "\"1\"",
    );
    let chunked = Answer::new("HTTP/1.1 200 OK\nTransfer-Encoding: chunked\n", &[b"12c\r\n", &body[..], b"\r\n0\r\n\r\n"].concat());
    for answer in [whole, chunked] {
        for cut in 0..answer.bytes.len() {
            for end in [End::Closed, End::Broken, End::Silent] {
                let mut web = Web::new({
                    let answer = answer.clone().cut(cut).ending(end);
                    move |_| answer.clone()
                });
                let (result, kept) = get(&mut web, &wanted("files.lab/a"));
                let said = words(&result);
                assert!(result.is_err(), "cut after {cut}: {said}");
                assert!(body.starts_with(&kept.bytes));
                let expected = match end {
                    End::Closed => "files.lab: the server closed the connection before the answer was whole",
                    End::Broken => "files.lab: the connection was cut before the end",
                    End::Silent if kept.about.is_none() => "files.lab: the server has not answered within 30 s",
                    End::Silent => "files.lab: the server sent nothing for 30 s",
                };
                assert_eq!(said, expected, "cut after {cut}");
            }
        }
    }
    // Without a length only a connection that breaks says that it was cut.
    let open = Answer::new("HTTP/1.0 200 OK\n", &body).ending(End::Broken);
    let (result, _) = get(&mut Web::new(move |_| open.clone()), &wanted("files.lab/a"));
    assert_eq!(words(&result), "files.lab: the connection was cut before the end");
}

#[test]
fn a_server_sends_on_to_another_address() {
    for status in [301, 302, 303, 307, 308] {
        let mut web = Web::new(move |asked| match (asked.host.as_str(), asked.path()) {
            ("files.lab", "/old/a") => moved(status, "../new/b?c"),
            ("files.lab", "/new/b?c") => moved(status, "//other.lab:81/x"),
            ("other.lab", "/x") => moved(status, "https://safe.lab/y"),
            ("safe.lab", "/y") => ok(b"here"),
            other => panic!("{other:?}"),
        });
        let (result, kept) = get(&mut web, &wanted("http://files.lab/old/a"));
        assert_eq!(result.unwrap().url, "https://safe.lab/y");
        assert_eq!((kept.bytes.as_slice(), kept.about.unwrap().0.as_str()), (&b"here"[..], "https://safe.lab/y"));
        assert_eq!((web.opened, web.asked[2].port, web.asked[3].secure), (4, 81, true));
    }
    // One that does not say where to.
    let (result, kept) = get(&mut Web::new(|_| Answer::new("HTTP/1.1 302 Found\nContent-Length: 0\n", b"")), &wanted("files.lab"));
    assert_eq!(words(&result), "files.lab: the server answered 302 Found");
    assert_eq!(kept.about, None);
    // An address with another number is not one to follow.
    let (result, _) = get(&mut Web::new(|_| moved(300, "/b")), &wanted("files.lab"));
    assert_eq!(words(&result), "files.lab: the server answered 300 Moved");
}

#[test]
fn a_ring_of_addresses_ends() {
    // Two that send on to each other, and one that sends on to itself.
    let mut ring = Web::new(|asked| moved(302, if asked.path() == "/a" { "/b" } else { "/a" }));
    let (result, kept) = get(&mut ring, &wanted("files.lab/a"));
    assert_eq!(words(&result), "files.lab: the server sends on from one address to the next, more than 5 times");
    assert_eq!((ring.opened, kept.about), (6, None));
    let mut itself = Web::new(|_| moved(301, ""));
    assert!(matches!(get(&mut itself, &wanted("files.lab/a")).0, Err(FetchError::Server { trouble: Trouble::Around(5), .. })));

    // Exactly as many as are allowed.
    let steps = |count: usize| {
        Web::new(move |asked| {
            let at: usize = asked.path()[1..].parse().unwrap();
            if at == count { ok(b"here") } else { moved(302, &(at + 1).to_string()) }
        })
    };
    assert!(get(&mut steps(5), &wanted("files.lab/0")).0.is_ok());
    assert!(get(&mut steps(6), &wanted("files.lab/0")).0.is_err());
    let none = Wanted { redirects: 0, ..wanted("files.lab/0") };
    assert!(get(&mut steps(0), &none).0.is_ok());
    assert!(get(&mut steps(1), &none).0.is_err());
}

#[test]
fn where_a_server_may_not_send_on_to() {
    let to = |from: &str, address: &'static str| {
        let mut web = Web::new(move |_| moved(302, address));
        let result = get(&mut web, &wanted(from)).0;
        assert_eq!(web.opened, 1);
        words(&result)
    };
    assert_eq!(
        to("https://safe.lab/a", "http://safe.lab/b"),
        "safe.lab: the server sends on to http://safe.lab/b, which is not encrypted as this address is"
    );
    assert_eq!(
        to("files.lab", "ftp://files.lab/b"),
        "files.lab: the server sends on to ftp://files.lab/b: only addresses that begin with http:// or https:// can be fetched"
    );
    assert!(to("files.lab", "file:///System/registry").contains("only addresses that begin with http://"));
    assert!(to("files.lab", "http://me:secret@files.lab/").ends_with("the address names no server"));
    assert!(to("files.lab", "/two words").ends_with("the address has a sign in it that cannot be in an address"));
    // An address nobody would read to its end is not shown to its end.
    let long: &'static str = Box::leak(format!("ftp://{}", "a".repeat(9000)).into_boxed_str());
    let said = to("files.lab", long);
    assert!(said.len() < 400 && said.contains("aaa...: only addresses"), "{said}");

    // A way that cannot encrypt says so before it asks anybody.
    let mut plain = Web::new(|_| moved(301, "https://files.lab/new"));
    plain.secure = false;
    let (result, _) = get(&mut plain, &wanted("http://files.lab/old"));
    assert_eq!(result, Err(FetchError::NoSecure { address: "https://files.lab/new".into() }));
    assert_eq!(
        words(&result),
        "https://files.lab/new: an encrypted connection needs the program curl.app, which is not in /System/Apps"
    );
    assert_eq!(plain.opened, 1);
}

#[test]
fn only_encrypted_connections() {
    let only = |url| Wanted { secure_only: true, ..wanted(url) };
    assert!(get(&mut Web::new(|_| ok(b"x")), &only("https://safe.lab/")).0.is_ok());
    let mut web = Web::new(|_| ok(b"x"));
    let (result, _) = get(&mut web, &only("http://files.lab/"));
    assert_eq!(result, Err(FetchError::Server { server: "files.lab".into(), trouble: Trouble::NotSecure }));
    assert_eq!(web.opened, 0);
}

#[test]
fn what_is_no_address_is_not_asked_for() {
    let mut web = Web::new(|_| ok(b"x"));
    let (result, _) = get(&mut web, &wanted("ftp://files.lab/"));
    assert_eq!(result, Err(FetchError::Address { address: "ftp://files.lab/".into(), error: UrlError::Scheme }));
    assert_eq!(words(&result), "ftp://files.lab/: only addresses that begin with http:// or https:// can be fetched");
    assert_eq!(web.opened, 0);
}

#[test]
fn what_a_server_answers_that_is_not_the_thing() {
    let answer = |head: &'static str| words(&get(&mut Web::new(move |_| Answer::new(head, b"x")), &wanted("files.lab:81/")).0);
    assert_eq!(answer("HTTP/1.1 404 Not Found\nContent-Length: 1\n"), "files.lab:81: the server answered 404 Not Found");
    assert_eq!(answer("HTTP/1.1 500\n"), "files.lab:81: the server answered 500");
    assert_eq!(answer("SSH-2.0-OpenSSH\n"), "files.lab:81: what the server sent is not the answer of a web server");
    assert_eq!(answer("HTTP/1.1 200 OK\nContent-Length: 1\nContent-Length: 2\n"), "files.lab:81: the answer of the server cannot be read");
    assert_eq!(answer("HTTP/1.1 200 OK\nTransfer-Encoding: gzip\n"), "files.lab:81: the server sent the answer packed, which nobody asked for");
    // The words are the server's, and it may have many.
    let many = Answer::new(&format!("HTTP/1.1 404 {}\n", "No ".repeat(3000)), b"");
    assert!(words(&get(&mut Web::new(move |_| many.clone()), &wanted("files.lab/")).0).len() < 300);
}

#[test]
fn an_answer_that_is_still_to_come() {
    let early = |count: usize| {
        let mut bytes = b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 103 Early Hints\r\nLink: </a.css>\r\n\r\n".repeat(count);
        bytes.extend_from_slice(&ok(b"here").bytes);
        Answer { bytes, end: End::Closed }
    };
    for piece in [1, 10, usize::MAX] {
        let mut web = Web::new(move |_| early(1));
        web.piece = piece;
        let (result, kept) = get(&mut web, &wanted("files.lab/"));
        assert_eq!((result.unwrap().status, kept.bytes.as_slice()), (200, &b"here"[..]));
    }
    let (result, _) = get(&mut Web::new(move |_| early(500)), &wanted("files.lab/"));
    assert_eq!(result, Err(FetchError::Server { server: "files.lab".into(), trouble: Trouble::Http(HttpError::HeadTooLong) }));
    let (result, _) = get(&mut Web::new(|_| Answer::new("HTTP/1.1 101 Switching Protocols\n", b"")), &wanted("files.lab/"));
    assert!(result.is_err());
}

#[test]
fn only_the_rest_is_asked_for() {
    let body = row(1000);
    let rest = |there: usize, tag: &'static str, serve: fn(&crate::web::Asked) -> Answer| {
        let mut web = Web::new(serve);
        let (result, kept) = get(&mut web, &Wanted { resume: Some((there as u64, tag)), ..wanted("files.lab/a") });
        (result, kept, web)
    };
    let serve = |asked: &crate::web::Asked| with_ranges(asked, &row(1000), "\"new\"");

    let (result, kept, web) = rest(400, "\"new\"", serve);
    let done = result.unwrap();
    assert_eq!((done.status, done.from, done.bytes, done.tag.as_deref()), (206, 400, 1000, Some("\"new\"")));
    assert!(kept.bytes == body[400..]);
    assert_eq!(kept.about.unwrap(), ("http://files.lab/a".into(), 400, Some(1000), Some("\"new\"".into())));
    assert_eq!(kept.progress.last(), Some(&(1000, Some(1000))));
    assert_eq!((web.asked[0].header("Range"), web.asked[0].header("If-Range")), (Some("bytes=400-"), Some("\"new\"")));

    // The server has another thing by now, and sends all of it.
    let (result, kept, web) = rest(400, "\"old\"", serve);
    assert_eq!((result.unwrap().status, kept.about.unwrap().1, web.opened), (200, 0, 1));
    assert!(kept.bytes == body);

    // Nothing is missing any more.
    let (result, kept, web) = rest(1000, "\"new\"", serve);
    let done = result.unwrap();
    assert_eq!((done.status, done.from, done.bytes, web.opened), (416, 1000, 1000, 1));
    assert_eq!((kept.about.unwrap().1, kept.bytes.len()), (1000, 0));

    // There is more than the thing has: that is no beginning of it.
    let (result, kept, web) = rest(1001, "\"new\"", serve);
    assert_eq!((result.unwrap().status, kept.about.unwrap().1, web.opened), (200, 0, 2));
    assert!(kept.bytes == body);
    assert_eq!(web.asked[1].header("Range"), None);

    // No byte is no beginning, and what is no tag is not sent.
    for (there, tag) in [(0, "\"new\""), (400, ""), (400, "\"a\r\nCookie: b\"")] {
        let (result, _, web) = rest(there, tag, serve);
        assert_eq!((result.unwrap().status, web.asked[0].header("Range")), (200, None));
    }

    // It is sent on to another address, and asks for the rest there.
    let (result, kept, web) = rest(400, "\"new\"", |asked| {
        if asked.path() == "/a" { moved(302, "/b") } else { with_ranges(asked, &row(1000), "\"new\"") }
    });
    assert_eq!((result.unwrap().from, kept.bytes.len(), web.opened), (400, 600, 2));
}

#[test]
fn a_part_that_is_not_the_rest() {
    let rest = |head: &'static str, body: &'static [u8]| {
        let mut web = Web::new(move |asked| if asked.header("Range").is_some() { Answer::new(head, body) } else { ok(b"all of it") });
        let (result, kept) = get(&mut web, &Wanted { resume: Some((4, "\"t\"")), ..wanted("files.lab/a") });
        (words(&result), kept.bytes, web.opened)
    };
    let other = "files.lab: the server sent another part than the one it was asked for";
    let garbled = "files.lab: the answer of the server cannot be read";
    let short = "files.lab: the server closed the connection before the answer was whole";
    // From another place, from no place, several parts in one: all of it is
    // asked for instead.
    for (head, body) in [
        ("HTTP/1.1 206 Partial Content\nContent-Range: bytes 0-3/8\n", &b"abcd"[..]),
        ("HTTP/1.1 206 Partial Content\nContent-Range: bytes 5-7/8\n", b"abc"),
        ("HTTP/1.1 206 Partial Content\nContent-Range: bytes 4-9/8\n", b"abcd"),
        ("HTTP/1.1 206 Partial Content\nContent-Type: multipart/byteranges; boundary=x\n", b"--x"),
    ] {
        let (_, bytes, opened) = rest(head, body);
        assert_eq!((bytes.as_slice(), opened), (&b"all of it"[..], 2), "{head}");
    }
    // Two lengths that do not fit each other.
    assert_eq!(rest("HTTP/1.1 206 Partial Content\nContent-Range: bytes 4-7/8\nContent-Length: 5\n", b"abcde").0, garbled);
    // More than was said is not handed on, less is not enough.
    let (said, bytes, _) = rest("HTTP/1.1 206 Partial Content\nContent-Range: bytes 4-7/8\n", b"abcde");
    assert_eq!((said.as_str(), bytes.as_slice()), (other, &b""[..]));
    let (said, bytes, _) = rest("HTTP/1.1 206 Partial Content\nContent-Range: bytes 4-7/8\n", b"abc");
    assert_eq!((said.as_str(), bytes.as_slice()), (short, &b"abc"[..]));
    // It is the part it says, and the thing is longer.
    let (said, bytes, _) = rest("HTTP/1.1 206 Partial Content\nContent-Range: bytes 4-7/20\nContent-Length: 4\n", b"abcd");
    assert_eq!((said.as_str(), bytes.as_slice()), (short, &b"abcd"[..]));
    // Nobody says how long the thing is, and so nobody knows whether something
    // follows this part: all of it is fetched.
    let (_, bytes, opened) = rest("HTTP/1.1 206 Partial Content\nContent-Range: bytes 4-7/*\nContent-Length: 4\n", b"abcd");
    assert_eq!((bytes.as_slice(), opened), (&b"all of it"[..], 2));
    // The rest of another thing: all of it is fetched.
    let (_, bytes, opened) = rest("HTTP/1.1 206 Partial Content\nETag: \"u\"\nContent-Range: bytes 4-7/8\n", b"abcd");
    assert_eq!((bytes.as_slice(), opened), (&b"all of it"[..], 2));
    // As many bytes as there are, of another thing.
    let (_, bytes, opened) = rest("HTTP/1.1 416 No\nETag: \"u\"\nContent-Range: bytes */4\n", b"");
    assert_eq!((bytes.as_slice(), opened), (&b"all of it"[..], 2));
    let (_, bytes, opened) = rest("HTTP/1.1 416 No\nContent-Length: 0\n", b"");
    assert_eq!((bytes.as_slice(), opened), (&b"all of it"[..], 2));

    // A part that nobody has asked for, and "nothing of it" for all of it.
    let (result, kept) = get(
        &mut Web::new(|_| Answer::new("HTTP/1.1 206 Partial Content\nContent-Range: bytes 0-3/8\n", b"abcd")),
        &wanted("files.lab/a"),
    );
    assert_eq!((words(&result).as_str(), kept.about), (other, None));
    let (result, _) = get(&mut Web::new(|_| Answer::new("HTTP/1.1 416 No\nContent-Range: bytes */0\n", b"")), &wanted("files.lab/a"));
    assert_eq!(words(&result), "files.lab: the server answered 416 No");
}

#[test]
fn a_thing_is_no_longer_than_allowed() {
    let up_to = |limit| Wanted { limit, ..wanted("files.lab/a") };
    let too_long = |result: &Result<Done, FetchError>, limit| {
        *result == Err(FetchError::Server { server: "files.lab".into(), trouble: Trouble::TooLong(limit) })
    };
    let said_so = || Web::new(|_| ok(&row(3000)));
    assert!(get(&mut said_so(), &up_to(3000)).0.is_ok());
    let (result, kept) = get(&mut said_so(), &up_to(2999));
    assert!(too_long(&result, 2999) && kept.about.is_none(), "it is refused before it begins");
    assert_eq!(words(&result), "files.lab: it is longer than the 3 KB that are allowed");

    // A server that says nothing, or something else.
    let endless = |head: &'static str, piece: &'static [u8]| Web::new(move |_| Answer::new(head, &piece.repeat(1000)).ending(End::Silent));
    for mut web in [
        endless("HTTP/1.0 200 OK\n", b"abcdefghij"),
        endless("HTTP/1.1 200 OK\nTransfer-Encoding: chunked\n", b"a\r\nabcdefghij\r\n"),
    ] {
        web.piece = 123;
        let (result, kept) = get(&mut web, &up_to(5000));
        assert!(too_long(&result, 5000), "{}", words(&result));
        assert!(kept.bytes.len() <= 5000 && web.now_ms < 2000);
    }
    // One that says the largest number there is.
    let (result, _) = get(&mut Web::new(|_| Answer::new("HTTP/1.1 200 OK\nContent-Length: 999999999999999999\n", b"x")), &up_to(5000));
    assert!(too_long(&result, 5000));

    // What was there before counts as well.
    let rest = |limit| Wanted { resume: Some((400, "\"t\"")), ..up_to(limit) };
    let serve = || Web::new(|asked| with_ranges(asked, &row(1000), "\"t\""));
    assert!(get(&mut serve(), &rest(1000)).0.is_ok());
    assert!(too_long(&get(&mut serve(), &rest(999)).0, 999));
    let (result, _) = get(
        &mut Web::new(|_| Answer::new("HTTP/1.1 206 Partial Content\nContent-Range: bytes 400-999999999999999998/999999999999999999\n", b"x")),
        &rest(999),
    );
    assert!(too_long(&result, 999));
}

#[test]
fn a_server_that_takes_its_time_is_given_up() {
    let begun = wanted("files.lab/a");
    // Nothing at all.
    let mut web = Web::new(|_| Answer::new("", b"").cut(0).ending(End::Silent));
    let (result, kept) = get(&mut web, &begun);
    assert_eq!(result, Err(FetchError::Server { server: "files.lab".into(), trouble: Trouble::NoAnswer(30_000) }));
    assert_eq!(web.now_ms, 31_000);
    assert_eq!(kept.progress.len(), 1 + 300, "whoever looks on is asked before the server is, and then ten times a second");
    assert!(kept.progress.iter().all(|&progress| progress == (0, None)));

    // One byte of the head every twenty seconds.
    let mut web = Web::new(|_| ok(&row(50)));
    (web.piece, web.piece_ms) = (1, 20_000);
    assert_eq!(words(&get(&mut web, &begun).0), "files.lab: the server has not answered within 30 s");
    assert!(web.now_ms <= 41_000);

    // Between the pieces of the body it may take that long, but not longer.
    let slow = |piece_ms| {
        let mut web = Web::new(|_| ok(&row(50_000)));
        web.piece_ms = piece_ms;
        get(&mut web, &begun).0
    };
    assert!(slow(29_000).is_ok());
    let mut web = Web::new(|_| Answer::new("HTTP/1.1 200 OK\nContent-Length: 100\n", b"half").ending(End::Silent));
    let (result, kept) = get(&mut web, &Wanted { silence_ms: 500, ..begun });
    assert_eq!(words(&result), "files.lab: the server sent nothing for 1 s");
    assert_eq!((kept.bytes.as_slice(), web.now_ms), (&b"half"[..], 1500));
}

#[test]
fn a_head_without_an_end() {
    for line in [&b"X: y\r\n"[..], b"x", b" x\r\n", b"\0"] {
        let bytes = [b"HTTP/1.1 200 OK\r\n", line.repeat(100_000).as_slice()].concat();
        let answer = Answer { bytes, end: End::Silent };
        let mut web = Web::new(move |_| answer.clone());
        web.piece = 1000;
        let (result, kept) = get(&mut web, &wanted("files.lab/"));
        assert_eq!(words(&result), "files.lab: the head of the answer is too long");
        assert_eq!((kept.about, web.now_ms), (None, 1000));
    }
}

#[test]
fn whoever_takes_it_can_stop() {
    let web = || Web::new(|_| ok(&row(50_000)));
    let mut kept = Kept { enough: Some(10_000), ..Kept::default() };
    let mut full = web();
    assert_eq!(fetch(&mut full, &mut kept, &wanted("files.lab/")), Err(FetchError::Taker(said!("no space left"))));
    assert!(!full.is_open() && kept.bytes.len() < 20_000);

    for patience in 0..5 {
        let mut kept = Kept { patience: Some(patience), ..Kept::default() };
        let mut web = web();
        assert_eq!(fetch(&mut web, &mut kept, &wanted("files.lab/")), Err(FetchError::Stopped));
        assert_eq!((web.is_open(), kept.progress.len()), (false, patience + 1));
    }
}

#[test]
fn a_way_that_is_closed() {
    for (why, said) in [
        (WireError::Failed(said!("no computer of that name is known")), "files.lab: no computer of that name is known"),
        (WireError::Offline(State::NoCable.sentence()), "The network cable is not connected"),
        (WireError::Stopped, "stopped"),
    ] {
        let mut web = Web::new(|_| ok(b"x"));
        web.closed = Some(why);
        assert_eq!(words(&get(&mut web, &wanted("files.lab/")).0), said);
    }
}

/// Answers that are good, with some of their bytes changed, left out, put in
/// or doubled: whatever comes of it, it ends, it never panics, and it is never
/// more than it may be.
fn damaged_answers(rounds: usize) {
    let mut chance = Chance(0x5EED_0707);
    let body = row(600);
    let base = {
        let asked = |request: &str| crate::web::Asked { secure: false, host: String::new(), port: 80, request: request.into() };
        [
            ok(&body),
            with_ranges(&asked("GET / HTTP/1.1\r\nRange: bytes=100-\r\n"), &body, "\"t\""),
            with_ranges(&asked("GET / HTTP/1.1\r\nRange: bytes=600-\r\n"), &body, "\"t\""),
            moved(302, "http://files.lab:80/a/../b?c#d"),
            Answer::new("HTTP/1.1 200 OK\nTransfer-Encoding: chunked\n", b"5;a\r\nhello\r\n1f\r\nabcdefghijklmnopqrstuvwxyz01234\r\n0\r\nX: y\r\n\r\n"),
            Answer::new("HTTP/1.1 100 Continue\n", &Answer::new("HTTP/1.0 200 OK\nETag: \"t\"\n", &body).bytes),
        ]
    };
    let signs = b"\r\n :;/-*0123456789abcdefABCDEF\"\0\xFFHTTP";
    let (mut fine, mut refused) = (0, 0);
    for _ in 0..rounds {
        let mut answer = base[chance.below(base.len())].clone();
        for _ in 0..chance.below(6) {
            let length = answer.bytes.len().max(1);
            // Most of it goes into the head, where most can go wrong.
            let at = if chance.below(3) == 0 { chance.below(length) } else { chance.below(length.min(120)) };
            let sign = signs[chance.below(signs.len())];
            match chance.below(5) {
                0 => answer.bytes.insert(at.min(answer.bytes.len()), sign),
                1 if at < answer.bytes.len() => drop(answer.bytes.remove(at)),
                2 => answer.bytes.truncate(at),
                3 if at < answer.bytes.len() => {
                    let end = (at + chance.below(40)).min(answer.bytes.len());
                    let again = answer.bytes[at..end].to_vec();
                    answer.bytes.splice(at..at, again);
                }
                _ => {
                    if let Some(byte) = answer.bytes.get_mut(at) {
                        *byte = sign;
                    }
                }
            }
        }
        answer.end = [End::Closed, End::Broken, End::Silent][chance.below(3)];
        let mut web = Web::new(move |_| answer.clone());
        web.piece = [1, 3, 50, usize::MAX][chance.below(4)];
        let resume = (chance.below(2) == 0).then_some(([100, 600][chance.below(2)], "\"t\""));
        let (result, kept) = get(&mut web, &Wanted { resume, limit: 5000, ..wanted("http://files.lab/a") });
        assert!(web.opened <= 12 && kept.bytes.len() <= 5000);
        match result {
            Ok(done) => {
                fine += 1;
                let (_, from, total, _) = kept.about.expect("it began");
                assert_eq!((done.from, done.bytes), (from, from + kept.bytes.len() as u64));
                assert!(total.is_none_or(|total| total == done.bytes));
            }
            Err(error) => {
                refused += 1;
                assert!(!error.to_string().is_empty());
            }
        }
    }
    // Both happen, or the damage is not what it should be.
    assert!(fine > rounds / 20 && refused > rounds / 5, "{fine} fine, {refused} refused");
}

#[test]
fn damaged_answers_do_no_harm() {
    damaged_answers(20_000);
}

#[test]
#[ignore = "takes half a minute"]
fn many_damaged_answers_do_no_harm() {
    damaged_answers(2_000_000);
}
