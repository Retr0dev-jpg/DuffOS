//! The command `curl`, from its words to what it shows.

use duffos_fetch::WireError;
use duffos_fetch::curl::{Place, run};
use duffos_lang::said;

use crate::web::{Answer, Disk, End, Web, moved, ok, row, with_ranges};

/// A terminal, and somebody who may press Ctrl+C.
#[derive(Default)]
struct Terminal {
    shown: String,
    now_ms: u64,
    /// The time that passes from one look at the clock to the next.
    tick_ms: u64,
    /// How often it was asked whether to stop, and when it says yes.
    asked: usize,
    stops_after: Option<usize>,
}

impl Place for Terminal {
    fn output(&mut self, bytes: &[u8]) {
        self.shown.push_str(std::str::from_utf8(bytes).unwrap());
    }

    fn say(&mut self, line: &str) {
        self.shown.push_str(&format!("{line}\n"));
    }

    fn complain(&mut self, line: &str) {
        self.shown.push_str(&format!("curl: {line}\n"));
    }

    fn stopped(&mut self) -> bool {
        self.asked += 1;
        self.stops_after.is_some_and(|stops_after| self.asked > stops_after)
    }

    fn now_ms(&mut self) -> u64 {
        self.now_ms += self.tick_ms;
        self.now_ms
    }
}

/// Runs the command, and gives what it has shown and the code it ended with.
fn curl_in(terminal: &mut Terminal, web: &mut Web, disk: &mut Disk, line: &str) -> (String, i32) {
    let code = run(web, disk, terminal, &line.split_whitespace().collect::<Vec<_>>(), "curl (tests)");
    (std::mem::take(&mut terminal.shown), code)
}

fn curl(web: &mut Web, disk: &mut Disk, line: &str) -> (String, i32) {
    curl_in(&mut Terminal { tick_ms: 125, ..Terminal::default() }, web, disk, line)
}

#[test]
fn a_page_goes_to_the_screen() {
    let mut web = Web::new(|asked| if asked.path() == "/old" { moved(301, "/hello.txt") } else { ok(b"hello world\n") });
    assert_eq!(curl(&mut web, &mut Disk::default(), "http://files.lab/old"), ("hello world\n".into(), 0));
    assert_eq!(web.asked[1].header("User-Agent"), Some("curl (tests)"));
    let mut none = Web::new(|_| Answer::new("HTTP/1.1 404 Not Found\n", b"not here"));
    assert_eq!(
        curl(&mut none, &mut Disk::default(), "files.lab/none"),
        ("curl: files.lab: the server answered 404 Not Found\n".into(), 1)
    );
}

#[test]
fn the_head_alone_is_shown() {
    let mut web = Web::new(|asked| match asked.path() {
        "/old" => moved(302, "/new"),
        "/new" => Answer::new("HTTP/1.1 200 OK\nContent-Type: text/plain\nX-Mood: caf\u{e9}\nContent-Length: 70000\n", b""),
        // One that does not know the request, and sends what nobody asked for.
        _ => Answer::new("HTTP/1.1 501 Not Implemented\n", b"never heard of it"),
    });
    assert_eq!(
        curl(&mut web, &mut Disk::default(), "-I files.lab/old"),
        (
            "HTTP/1.1 302 Moved\nLocation: /new\nContent-Length: 5\n\n\
             HTTP/1.1 200 OK\nContent-Type: text/plain\nX-Mood: caf\u{e9}\nContent-Length: 70000\n\n"
                .into(),
            0
        )
    );
    assert!(web.asked.iter().all(|asked| asked.request.starts_with("HEAD /")), "{:?}", web.asked);
    assert_eq!(curl(&mut web, &mut Disk::default(), "files.lab/a -I"), ("HTTP/1.1 501 Not Implemented\n\n".into(), 0));
    // What a terminal would take for an order is not repeated.
    let mut wild = Web::new(|_| Answer::new("HTTP/1.1 200 OK\nX: \u{1b}[2J\n", b""));
    assert_eq!(
        curl(&mut wild, &mut Disk::default(), "-I files.lab/"),
        ("curl: files.lab: the answer of the server cannot be read\n".into(), 1)
    );
}

#[test]
fn a_file_is_written_and_gone_on_with() {
    let mut disk = Disk::default();
    let serve = |after: usize| {
        Web::new(move |asked| {
            let answer = with_ranges(asked, &row(300_000), "\"1\"");
            let head = answer.bytes.windows(4).position(|window| window == b"\r\n\r\n").unwrap() + 4;
            answer.cut(head + after)
        })
    };
    let (shown, code) = curl(&mut serve(300_000), &mut disk, "-o big.bin files.lab/big.bin");
    assert!(shown.starts_with("Wrote 293 KB to big.bin in ") && shown.ends_with("/s).\n"), "{shown}");
    assert_eq!((code, disk.names()), (0, vec!["big.bin"]));

    let mut disk = Disk::default();
    let (shown, code) = curl(&mut serve(100_000), &mut disk, "-o big.bin files.lab/big.bin");
    assert_eq!(
        (shown.as_str(), code),
        (
            "curl: files.lab: the server closed the connection before the answer was whole; big.bin.part holds the first \
             98 KB, and curl -C goes on from there\n",
            1
        )
    );
    // The server is gone for a while, and there again.
    let mut away = serve(0);
    away.closed = Some(WireError::Failed(said!("the server does not answer")));
    let (shown, _) = curl(&mut away, &mut disk, "-C -o big.bin files.lab/big.bin");
    assert_eq!(shown, "curl: files.lab: the server does not answer; big.bin.part holds the first 98 KB, and curl -C goes on from there\n");
    let (shown, code) = curl(&mut serve(300_000), &mut disk, "-C - -o big.bin http://files.lab/big.bin");
    assert!(shown.starts_with("Wrote 293 KB to big.bin in ") && shown.ends_with("; the first 98 KB were there already.\n"), "{shown}");
    assert_eq!((code, disk.names()), (0, vec!["big.bin"]));
    assert!(disk.files["big.bin"] == row(300_000));
    // `-C` where there is nothing to go on with.
    let (shown, code) = curl(&mut serve(300_000), &mut disk, "-C -o other.bin files.lab/big.bin");
    assert!(shown.starts_with("Wrote 293 KB to other.bin in ") && shown.ends_with("/s).\n"), "{shown}");
    assert_eq!(code, 0);
}

#[test]
fn what_going_on_would_not_help_is_not_told_of_it() {
    let mut disk = Disk::default();
    let mut cut = Web::new(|asked| with_ranges(asked, &row(1000), "\"1\"").cut(200));
    let begun = curl(&mut cut, &mut disk, "-o a files.lab/a").0;
    assert!(begun.contains("a.part holds the first "), "{begun}");
    let mut none = Web::new(|_| Answer::new("HTTP/1.1 404 Not Found\n", b""));
    assert_eq!(curl(&mut none, &mut disk, "-C -o a files.lab/a").0, "curl: files.lab: the server answered 404 Not Found\n");
    let (shown, code) = curl(&mut none, &mut disk, "-C -o a ftp://files.lab/a");
    assert_eq!((shown.as_str(), code), ("curl: ftp://files.lab/a: only addresses that begin with http:// or https:// can be fetched\n", 1));
    // What is there is of another address.
    let mut away = Web::new(|_| ok(b""));
    away.closed = Some(WireError::Failed(said!("the server does not answer")));
    assert_eq!(curl(&mut away, &mut disk, "-C -o a files.lab/b").0, "curl: files.lab: the server does not answer\n");
}

#[test]
fn a_way_the_command_does_not_know() {
    let mut web = Web::new(|_| ok(b""));
    let mut wrong = |line: &str| {
        let (shown, code) = curl(&mut web, &mut Disk::default(), line);
        assert_eq!(code, 2);
        shown
    };
    assert_eq!(wrong(""), "curl: missing address (usage: curl [-I] [-C] [-o <file>] <address>)\n");
    assert_eq!(wrong("-o"), "curl: -o takes the name of a file, once (usage: curl [-I] [-C] [-o <file>] <address>)\n");
    assert_eq!(wrong("-k a.lab"), "curl: unexpected argument \"-k\" (usage: curl [-I] [-C] [-o <file>] <address>)\n");
    assert_eq!(web.opened, 0);
}

#[test]
fn ctrl_c_stops_it() {
    let silent = || Web::new(|asked| with_ranges(asked, &row(1000), "\"1\"").cut(200).ending(End::Silent));
    let mut terminal = Terminal { stops_after: Some(20), ..Terminal::default() };
    let (_, code) = curl_in(&mut terminal, &mut Web::new(|_| ok(b"half").cut(40).ending(End::Silent)), &mut Disk::default(), "files.lab/a");
    assert_eq!((code, terminal.asked), (1, 21));
    // Whoever stopped it is only told what there is to go on with.
    let mut terminal = Terminal { stops_after: Some(20), ..Terminal::default() };
    let mut disk = Disk::default();
    let (shown, code) = curl_in(&mut terminal, &mut silent(), &mut disk, "-o a files.lab/a");
    assert!(shown.starts_with("curl: stopped; a.part holds the first ") && shown.ends_with(" bytes, and curl -C goes on from there\n"), "{shown}");
    assert_eq!(code, 1);
    let mut terminal = Terminal { stops_after: Some(0), ..Terminal::default() };
    let nothing = curl_in(&mut terminal, &mut Web::new(|_| ok(b"").cut(5).ending(End::Silent)), &mut disk, "-o b files.lab/b");
    assert_eq!(nothing, (String::new(), 1));
}

#[test]
fn a_long_file_says_on_the_way_how_far_it_is() {
    let mut web = Web::new(|asked| with_ranges(asked, &row(3 << 20), "\"1\""));
    web.piece = 8192;
    // 384 pieces, and half a minute for all of them.
    let mut terminal = Terminal { tick_ms: 80, ..Terminal::default() };
    let (shown, code) = curl_in(&mut terminal, &mut web, &mut Disk::default(), "-o a files.lab/a");
    let lines: Vec<&str> = shown.lines().collect();
    assert_eq!(code, 0);
    assert_eq!((lines.len(), lines[0]), (10, "312 KB of 3.0 MB (10%)"), "{shown}");
    assert!(lines[8].ends_with("of 3.0 MB (90%)") && lines[9].starts_with("Wrote 3.0 MB to a in 30 s ("), "{shown}");
}

#[test]
fn what_was_there_before_is_not_said_to_have_come() {
    let body = || row(4 << 20);
    let mut disk = Disk::default();
    curl(&mut Web::new(move |asked| with_ranges(asked, &body(), "\"1\"").cut(3 << 20)), &mut disk, "-o a files.lab/a");
    // A server that thinks for ten seconds before it sends the rest.
    let mut slow = Web::new(|_| ok(b"").cut(0).ending(End::Silent));
    let mut terminal = Terminal { tick_ms: 100, stops_after: Some(100), ..Terminal::default() };
    let (shown, _) = curl_in(&mut terminal, &mut slow, &mut disk, "-C -o a files.lab/a");
    assert_eq!(shown, "curl: stopped; a.part holds the first 3.0 MB, and curl -C goes on from there\n");
    // The next line comes at the next tenth.
    let mut web = Web::new(move |asked| with_ranges(asked, &body(), "\"1\""));
    web.piece = 8192;
    let mut terminal = Terminal { tick_ms: 100, ..Terminal::default() };
    let (shown, code) = curl_in(&mut terminal, &mut web, &mut disk, "-C -o a files.lab/a");
    let lines: Vec<&str> = shown.lines().collect();
    assert_eq!((code, lines.len()), (0, 3), "{shown}");
    assert!(lines[0].ends_with("of 4.0 MB (80%)") && lines[1].ends_with("of 4.0 MB (90%)"), "{shown}");
}
