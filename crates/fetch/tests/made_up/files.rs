//! Fetching into a file, cut off, gone on with, and with a disk that fails.

use duffos_fetch::{Done, FetchError, Trouble, Wanted, begun, to_file};

use crate::web::{Answer, Asked, Disk, End, Meddler, Web, ok, row, with_ranges};

const ADDRESS: &str = "http://files.lab/a.bin";

/// Fetches into `a.bin`.
fn get(web: &mut Web, disk: &mut Disk, go_on: bool) -> Result<Done, FetchError> {
    let result = to_file(web, disk, &Wanted::new(ADDRESS, "tests"), "a.bin", go_on, &mut |_, _| true);
    assert!(!web.is_open());
    result
}

/// A server that ends the connection after so many bytes of the body.
fn cutting(body: Vec<u8>, tag: &'static str, after: usize) -> Web {
    Web::new(move |asked| {
        let answer = with_ranges(asked, &body, tag);
        let head = answer.bytes.windows(4).position(|window| window == b"\r\n\r\n").unwrap() + 4;
        answer.cut(head + after)
    })
}

#[test]
fn a_file_has_its_name_when_it_is_whole() {
    let mut disk = Disk::default();
    disk.files.insert("a.bin".into(), b"what was there before".to_vec());
    let body = row(200_000);
    let mut looked = Vec::new();
    let mut web = Web::new({
        let body = body.clone();
        move |asked| with_ranges(asked, &body, "\"1\"")
    });
    let done = to_file(&mut web, &mut disk, &Wanted::new("files.lab/a.bin", "tests"), "a.bin", false, &mut |done, total| {
        looked.push((done, total));
        true
    })
    .unwrap();
    assert_eq!((done.from, done.bytes), (0, 200_000));
    assert_eq!(disk.names(), ["a.bin"]);
    assert!(disk.files["a.bin"] == body);
    // Before anybody is asked nobody knows how much it is.
    assert_eq!(looked.first(), Some(&(0, None)));
    assert!(looked.is_sorted() && looked[1..].iter().all(|&(_, total)| total == Some(200_000)));
    assert_eq!(looked.last(), Some(&(200_000, Some(200_000))));
    assert!(disk.appended <= 4, "it was written in {} pieces", disk.appended);

    // One that is not there leaves all as it was.
    let mut none = Web::new(|_| Answer::new("HTTP/1.1 404 Not Found\n", b"no"));
    assert_eq!(get(&mut none, &mut disk, false).unwrap_err().to_string(), "files.lab: the server answered 404 Not Found");
    assert_eq!(disk.names(), ["a.bin"]);
    assert!(disk.files["a.bin"] == body);

    // An empty one.
    assert_eq!(get(&mut Web::new(|_| ok(b"")), &mut disk, false).unwrap().bytes, 0);
    assert_eq!((disk.names(), disk.text("a.bin")), (vec!["a.bin"], Some("")));
}

#[test]
fn a_file_is_gone_on_with() {
    let body = row(1000);
    for after in 1..1000 {
        let mut disk = Disk::default();
        disk.files.insert("a.bin".into(), b"old".to_vec());
        let error = get(&mut cutting(body.clone(), "\"1\"", after), &mut disk, false).unwrap_err();
        assert_eq!(error.to_string(), "files.lab: the server closed the connection before the answer was whole");
        assert_eq!(disk.names(), ["a.bin", "a.bin.part", "a.bin.part.txt"]);
        assert_eq!(disk.text("a.bin"), Some("old"));
        assert_eq!(disk.text("a.bin.part.txt"), Some("address = http://files.lab/a.bin\ntag = \"1\"\nlength = 1000\n"));
        let kept = begun(&mut disk, "a.bin").unwrap();
        assert_eq!((kept.part.as_str(), kept.bytes, kept.address.as_str()), ("a.bin.part", after as u64, ADDRESS));

        // Cut again in the rest of it, as often as it takes.
        let mut attempts = 1;
        let done = loop {
            let mut web = cutting(body.clone(), "\"1\"", 300);
            attempts += 1;
            match get(&mut web, &mut disk, true) {
                Ok(done) => break done,
                Err(_) => assert_eq!(web.asked[0].header("If-Range"), Some("\"1\"")),
            }
        };
        assert_eq!((done.bytes, attempts), (1000, 1 + (1000 - after).div_ceil(300)));
        assert_eq!(disk.names(), ["a.bin"]);
        assert!(disk.files["a.bin"] == body);
    }
}

#[test]
fn a_part_that_only_lacks_its_name() {
    // The computer went off between the last byte and the new name.
    let body = row(1000);
    let mut disk = Disk::default();
    get(&mut cutting(body.clone(), "\"1\"", 999), &mut disk, false).unwrap_err();
    disk.files.insert("a.bin.part".into(), body.clone());
    let done = get(&mut cutting(body.clone(), "\"1\"", 1000), &mut disk, true).unwrap();
    assert_eq!((done.status, done.from, done.bytes), (416, 1000, 1000));
    assert_eq!(disk.names(), ["a.bin"]);
    assert!(disk.files["a.bin"] == body);
}

#[test]
fn what_is_there_may_be_no_beginning_of_it() {
    let begin = |disk: &mut Disk| get(&mut cutting(row(1000), "\"1\"", 400), disk, false).unwrap_err();
    let new = || cutting([b"new ".as_slice(), &row(700)].concat(), "\"2\"", 704);

    // The server has another thing under this address by now.
    let mut disk = Disk::default();
    begin(&mut disk);
    assert_eq!(get(&mut new(), &mut disk, true).unwrap().from, 0);
    assert!(disk.files["a.bin"].starts_with(b"new ") && disk.files["a.bin"].len() == 704);

    // Another address: what is there is not even spoken of.
    let mut disk = Disk::default();
    begin(&mut disk);
    let mut web = new();
    to_file(&mut web, &mut disk, &Wanted::new("http://files.lab/b.bin", "tests"), "a.bin", true, &mut |_, _| true).unwrap();
    assert_eq!(web.asked[0].header("Range"), None);
    assert_eq!(disk.names(), ["a.bin"]);

    // Nobody said that it is to be gone on with.
    let mut disk = Disk::default();
    begin(&mut disk);
    let mut web = cutting(row(1000), "\"1\"", 1000);
    assert_eq!(get(&mut web, &mut disk, false).unwrap().from, 0);
    assert_eq!(web.asked[0].header("Range"), None);

    // The server cannot be reached: what is there stays, with either way.
    for go_on in [false, true] {
        let mut disk = Disk::default();
        begin(&mut disk);
        let mut web = Web::new(|_| Answer::new("", b"").cut(0));
        assert!(get(&mut web, &mut disk, go_on).is_err());
        assert_eq!(begun(&mut disk, "a.bin").unwrap().bytes, 400);
    }
}

#[test]
fn notes_that_say_something_else() {
    let good = "address = http://files.lab/a.bin\ntag = \"1\"\nlength = 1000\n";
    let sent = |note: &[u8], part: usize| {
        let mut disk = Disk::default();
        disk.files.insert("a.bin.part".into(), row(1000)[..part].to_vec());
        disk.files.insert("a.bin.part.txt".into(), note.to_vec());
        let mut web = cutting(row(1000), "\"1\"", 1000);
        get(&mut web, &mut disk, true).unwrap();
        assert_eq!(disk.names(), ["a.bin"]);
        assert!(disk.files["a.bin"] == row(1000));
        web.asked[0].header("Range").map(String::from)
    };
    assert_eq!(sent(good.as_bytes(), 400).as_deref(), Some("bytes=400-"));
    // The lines may stand in any order, and others may stand between them.
    assert_eq!(sent(b"tag = \"1\"\r\nhello\nx = y\naddress = http://files.lab/a.bin", 400).as_deref(), Some("bytes=400-"));
    for (note, part) in [
        (good, 0),
        ("", 400),
        ("tag = \"1\"\n", 400),
        ("address = http://files.lab/a.bin\n", 400),
        ("address = http://files.lab/a.bin\ntag = \n", 400),
        ("address = http://files.lab/a.bin\ntag = caf\u{e9}\n", 400),
        ("address = not an address\ntag = \"1\"\n", 400),
        // More is there than the whole of it would be.
        ("address = http://files.lab/a.bin\ntag = \"1\"\nlength = 399\n", 400),
        ("address = http://files.lab/a.bin\ntag = \"1\"\nlength = many\n", 400),
    ] {
        assert_eq!(sent(note.as_bytes(), part), None, "{note:?}");
    }
    assert_eq!(sent(b"address = http://files.lab/a.bin\ntag = \"1\xFF\"\n", 400), None);
    assert_eq!(sent(&[good.as_bytes(), &[b' '; 40_000]].concat(), 400), None);
    // A tag that would be a header of its own.
    assert_eq!(sent(b"address = http://files.lab/a.bin\ntag = \"1\"\rCookie: x\n", 400), None);
}

#[test]
fn without_a_tag_nothing_is_kept_of_half_a_file() {
    let mut disk = Disk::default();
    let mut web = Web::new(|_| Answer::new("HTTP/1.1 200 OK\nContent-Length: 1000\n", &row(500)));
    assert!(get(&mut web, &mut disk, false).is_err());
    assert_eq!(disk.names(), [""; 0]);
    // A tag that only says that two things mean the same is none.
    let mut web = Web::new(|_| Answer::new("HTTP/1.1 200 OK\nETag: W/\"1\"\nContent-Length: 1000\n", &row(500)));
    assert!(get(&mut web, &mut disk, false).is_err());
    assert_eq!(disk.names(), [""; 0]);
    // What an earlier attempt with a tag has left goes when a server without
    // one has begun to send something else.
    get(&mut cutting(row(1000), "\"1\"", 400), &mut disk, false).unwrap_err();
    let mut web = Web::new(|_| Answer::new("HTTP/1.1 200 OK\nContent-Length: 1000\n", &row(500)));
    assert!(get(&mut web, &mut disk, true).is_err());
    assert_eq!(disk.names(), [""; 0]);
}

#[test]
fn a_disk_that_does_not_take_it() {
    let full = "the file cannot be written (no space left)";
    let serve = || cutting(row(300_000), "\"1\"", 300_000);
    // Full in the middle: what has come stays, and can be gone on with.
    let mut disk = Disk { room: Some(150_000), ..Disk::default() };
    let error = get(&mut serve(), &mut disk, false).unwrap_err();
    assert_eq!(error.to_string(), full);
    let there = begun(&mut disk, "a.bin").unwrap().bytes as usize;
    assert!(there > 100_000 && disk.files["a.bin.part"] == row(300_000)[..there]);
    disk.room = None;
    assert_eq!(get(&mut serve(), &mut disk, true).unwrap().from, there as u64);
    assert!(disk.files["a.bin"] == row(300_000));
    // Full at the very last piece, which is written after everything has come.
    let mut disk = Disk { room: Some(299_999), ..Disk::default() };
    assert_eq!(get(&mut serve(), &mut disk, false).unwrap_err().to_string(), full);
    assert!(!disk.files.contains_key("a.bin"));
    // Full from the beginning, or in the middle of the note: nothing can be gone
    // on with, and nothing is left lying about.
    for room in [0, 20] {
        let mut disk = Disk { room: Some(room), ..Disk::default() };
        assert_eq!(get(&mut serve(), &mut disk, false).unwrap_err().to_string(), full);
        assert_eq!(disk.names(), [""; 0]);
    }

    // The name belongs to something that stays.
    let mut disk = Disk { locked: Some("a.bin".into()), ..Disk::default() };
    assert_eq!(get(&mut serve(), &mut disk, false).unwrap_err().to_string(), "the file cannot be written (not allowed)");
    assert_eq!(begun(&mut disk, "a.bin").unwrap().bytes, 300_000);
    // A folder is no file, and nobody is asked for anything.
    let mut web = serve();
    let error = to_file(&mut web, &mut disk, &Wanted::new(ADDRESS, "tests"), "folder", false, &mut |_, _| true).unwrap_err();
    assert_eq!((error.to_string().as_str(), web.opened), ("the file cannot be written (is a folder)", 0));
}

#[test]
fn a_part_that_somebody_else_changes_does_not_become_the_file() {
    let taken_away: Meddler = |files| drop(files.remove("a.bin.part"));
    let begun_anew: Meddler = |files| drop(files.insert("a.bin.part".into(), row(1000)));
    let added_to: Meddler = |files| files.get_mut("a.bin.part").unwrap().extend_from_slice(b"more");
    let error = "the file cannot be written (something else has changed a.bin.part)";
    for (meddle, is_there) in [(taken_away, false), (begun_anew, true), (added_to, true)] {
        // On the way, and between the last byte and the new name.
        for after in [1, 3, 5] {
            let mut disk = Disk { meddler: Some((after, meddle)), ..Disk::default() };
            disk.files.insert("a.bin".into(), b"old".to_vec());
            let result = get(&mut cutting(row(300_000), "\"1\"", 300_000), &mut disk, false);
            assert_eq!(result.unwrap_err().to_string(), error, "after {after}");
            assert_eq!(disk.text("a.bin"), Some("old"));
            // Nobody goes on with that, and it is not this one's to remove.
            assert_eq!(begun(&mut disk, "a.bin"), None);
            assert_eq!(disk.files.contains_key("a.bin.part"), after < 5 || is_there);
        }
        // What went wrong before is what is said, but the part is no beginning
        // of the thing any more.
        let mut disk = Disk { meddler: Some((1, meddle)), ..Disk::default() };
        let result = get(&mut cutting(row(300_000), "\"1\"", 200_000), &mut disk, false);
        assert_eq!(result.unwrap_err().to_string(), "files.lab: the server closed the connection before the answer was whole");
        assert_eq!(begun(&mut disk, "a.bin"), None);
    }

    // The same when it was gone on with.
    let mut disk = Disk::default();
    get(&mut cutting(row(300_000), "\"1\"", 100_000), &mut disk, false).unwrap_err();
    disk.meddler = Some((disk.appended + 1, taken_away));
    assert_eq!(get(&mut cutting(row(300_000), "\"1\"", 300_000), &mut disk, true).unwrap_err().to_string(), error);
    assert!(!disk.files.contains_key("a.bin"));
}

#[test]
fn whoever_looks_on_can_stop_it() {
    let mut disk = Disk::default();
    let mut web = cutting(row(300_000), "\"1\"", 300_000);
    let wanted = Wanted::new(ADDRESS, "tests");
    let result = to_file(&mut web, &mut disk, &wanted, "a.bin", false, &mut |done, _| done < 200_000);
    assert_eq!(result, Err(FetchError::Stopped));
    assert!(!web.is_open());
    // All that had come by then is there.
    let there = begun(&mut disk, "a.bin").unwrap().bytes;
    assert!((200_000..220_000).contains(&there), "{there}");
    assert_eq!(get(&mut web, &mut disk, true).unwrap().from, there);
    assert!(disk.files["a.bin"] == row(300_000));
}

#[test]
fn a_file_that_would_be_too_long_leaves_nothing() {
    let mut disk = Disk::default();
    let mut web = Web::new(|_| Answer::new("HTTP/1.1 200 OK\nETag: \"1\"\n", &row(300_000)).ending(End::Silent));
    let wanted = Wanted { limit: 200_000, ..Wanted::new(ADDRESS, "tests") };
    let result = to_file(&mut web, &mut disk, &wanted, "a.bin", false, &mut |_, _| true);
    assert!(matches!(result, Err(FetchError::Server { trouble: Trouble::TooLong(200_000), .. })));
    assert_eq!(disk.names(), [""; 0]);
}

#[test]
fn the_note_names_the_address_that_was_asked_for() {
    // The server that a request is sent on to may be another one each time.
    let mut disk = Disk::default();
    let serve = |after: usize| {
        Web::new(move |asked: &Asked| match asked.host.as_str() {
            "files.lab" => crate::web::moved(302, "http://mirror.lab/x"),
            _ => {
                let answer = with_ranges(asked, &row(1000), "\"1\"");
                let head = answer.bytes.windows(4).position(|window| window == b"\r\n\r\n").unwrap() + 4;
                answer.cut(head + after)
            }
        })
    };
    get(&mut serve(300), &mut disk, false).unwrap_err();
    assert!(disk.text("a.bin.part.txt").unwrap().starts_with("address = http://files.lab/a.bin\n"));
    assert_eq!(get(&mut serve(1000), &mut disk, true).unwrap().from, 300);
    assert!(disk.files["a.bin"] == row(1000));
}
