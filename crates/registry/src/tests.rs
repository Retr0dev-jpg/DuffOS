use super::key::{self, KeyError};
use super::value::{MAX_ITEM_BYTES, MAX_ITEMS, MAX_TEXT_BYTES};
use super::*;

fn text(value: &str) -> Value {
    Value::Text(value.to_string())
}

fn list(items: &[&str]) -> Value {
    Value::List(items.iter().map(|item| item.to_string()).collect())
}

fn text_of_branch(registry: &Registry, branch: &str) -> String {
    let mut out = String::new();
    registry.write_branch(branch, &mut out).unwrap();
    out
}

/// The lines of a branch's text that are values.
fn value_lines(registry: &Registry, branch: &str) -> Vec<String> {
    text_of_branch(registry, branch)
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(String::from)
        .collect()
}

/// A stream of numbers that is the same in every run.
struct Numbers(u64);

impl Numbers {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }
}

// --- Keys -------------------------------------------------------------------

#[test]
fn keys_are_brought_into_one_form() {
    assert_eq!(
        key::normalize("system/display/screen size").unwrap(),
        "system/display/screen size"
    );
    assert_eq!(
        key::normalize("  System / Display /screen size ").unwrap(),
        "System/Display/screen size"
    );
    assert_eq!(
        key::normalize("apps/my-tool_2/window.width").unwrap(),
        "apps/my-tool_2/window.width"
    );
    assert_eq!(key::normalize("a").unwrap(), "a");
    for (key, error) in [
        ("", KeyError::Empty),
        ("   ", KeyError::Empty),
        ("/", KeyError::EmptyName),
        ("system//x", KeyError::EmptyName),
        ("/system/x", KeyError::EmptyName),
        ("system/x/", KeyError::EmptyName),
        ("system/ /x", KeyError::EmptyName),
        ("system/a=b", KeyError::BadCharacter('=')),
        ("system/a\"b", KeyError::BadCharacter('"')),
        ("system/a\\b", KeyError::BadCharacter('\\')),
        ("system/[x]", KeyError::BadCharacter('[')),
        ("system/#x", KeyError::BadCharacter('#')),
        ("system/caf\u{e9}", KeyError::BadCharacter('\u{e9}')),
        ("system/a\tb", KeyError::BadCharacter('\t')),
        ("system/a:b", KeyError::BadCharacter(':')),
        ("system/..", KeyError::Dots),
        ("apps/./x", KeyError::Dots),
        ("apps/.hidden/x", KeyError::Dots),
        ("apps/name./x", KeyError::Dots),
    ] {
        assert_eq!(key::normalize(key), Err(error), "{key:?}");
    }
    let long_name = "n".repeat(key::MAX_NAME_BYTES);
    assert!(key::normalize(&format!("system/{long_name}")).is_ok());
    assert_eq!(
        key::normalize(&format!("system/{long_name}n")),
        Err(KeyError::NameTooLong)
    );
    assert!(key::normalize("a/b/c/d/e/f/g/h").is_ok());
    assert_eq!(key::normalize("a/b/c/d/e/f/g/h/i"), Err(KeyError::TooDeep));
    let part = "p".repeat(40);
    assert_eq!(
        key::normalize(&[part.as_str(); 4].join("/")),
        Err(KeyError::TooLong)
    );
    assert!(key::normalize(&[part.as_str(); 3].join("/")).is_ok());
    // Every error can be put into words.
    for error in [
        KeyError::Empty,
        KeyError::EmptyName,
        KeyError::BadCharacter('\n'),
        KeyError::Dots,
        KeyError::NameTooLong,
        KeyError::TooLong,
        KeyError::TooDeep,
        KeyError::NoSuchBranch,
        KeyError::NoValueName,
    ] {
        let words = error.to_string();
        assert!(!words.is_empty() && !words.contains('\n'), "{error:?}");
    }
}

#[test]
fn a_branch_belongs_to_the_computer_or_to_whoever_uses_it() {
    for branch in ["user", "types", "apps/clock", "apps/my tool"] {
        assert!(key::is_personal(branch), "{branch}");
    }
    for branch in ["system", "secret"] {
        assert!(!key::is_personal(branch), "{branch}");
    }
}

#[test]
fn a_prefix_may_be_nothing_or_end_in_a_separator() {
    assert_eq!(key::normalize_prefix("").unwrap(), "");
    assert_eq!(key::normalize_prefix("  ").unwrap(), "");
    assert_eq!(key::normalize_prefix("/").unwrap(), "");
    assert_eq!(key::normalize_prefix("system/").unwrap(), "system");
    assert_eq!(
        key::normalize_prefix(" apps / clock / ").unwrap(),
        "apps/clock"
    );
    assert_eq!(key::normalize_prefix("system//"), Err(KeyError::EmptyName));
    assert_eq!(
        key::normalize_prefix("a=b"),
        Err(KeyError::BadCharacter('='))
    );
}

#[test]
fn a_key_belongs_to_a_branch_and_a_branch_to_a_file() {
    assert_eq!(
        key::place("system/display/screen size").unwrap(),
        ("system".to_string(), "display/screen size")
    );
    assert_eq!(key::place("SYSTEM/x").unwrap(), ("system".to_string(), "x"));
    assert_eq!(
        key::place("types/txt/open with").unwrap(),
        ("types".to_string(), "txt/open with")
    );
    assert_eq!(
        key::place("apps/Clock/format").unwrap(),
        ("apps/clock".to_string(), "format")
    );
    assert_eq!(
        key::place("Apps/my tool/a/b").unwrap(),
        ("apps/my tool".to_string(), "a/b")
    );
    assert_eq!(key::place("User/desktop/colour").unwrap(), ("user".to_string(), "desktop/colour"));
    assert_eq!(key::place("secret/bluetooth/key").unwrap(), ("secret".to_string(), "bluetooth/key"));
    for key in ["system", "types", "user", "secret", "apps", "apps/clock"] {
        assert_eq!(key::place(key), Err(KeyError::NoValueName), "{key}");
    }
    for key in ["other/x", "sys/x", "systems/x", "app/clock/x"] {
        assert_eq!(key::place(key), Err(KeyError::NoSuchBranch), "{key}");
    }

    assert_eq!(key::file_of_branch("system"), "system.txt");
    assert_eq!(key::file_of_branch("apps/clock"), "apps/clock.txt");
    assert_eq!(key::branch_of_file("system.txt").as_deref(), Some("system"));
    assert_eq!(key::branch_of_file("TYPES.TXT").as_deref(), Some("types"));
    assert_eq!(key::branch_of_file("user.txt").as_deref(), Some("user"));
    assert_eq!(key::branch_of_file("secret.txt").as_deref(), Some("secret"));
    assert_eq!(
        key::branch_of_file("apps/Clock.txt").as_deref(),
        Some("apps/clock")
    );
    assert_eq!(
        key::branch_of_file("Apps/my.tool.TXT").as_deref(),
        Some("apps/my.tool")
    );
    for file in [
        "",
        ".txt",
        "system",
        "system.new",
        "system.txt.new",
        "other.txt",
        "apps.txt",
        "apps/.txt",
        "apps/a/b.txt",
        "apps/ clock.txt",
        "apps/caf\u{e9}.txt",
        "system/x.txt",
        "readme.md",
    ] {
        assert_eq!(key::branch_of_file(file), None, "{file:?}");
    }
    // Every branch finds its way back from its file.
    for branch in [
        "system",
        "types",
        "apps/clock",
        "apps/my tool",
        "apps/a.b-c_d",
    ] {
        assert_eq!(
            key::branch_of_file(&key::file_of_branch(branch)).as_deref(),
            Some(branch)
        );
    }
    assert_eq!(
        key::branch_of_program(" Clock ").as_deref(),
        Some("apps/clock")
    );
    assert_eq!(key::branch_of_program(""), None);
    assert_eq!(key::branch_of_program("a/b"), None);
    assert_eq!(key::branch_of_program(".."), None);
}

#[test]
fn below_means_whole_names() {
    assert!(key::is_under("system/desktop/colour", "system/desktop"));
    assert!(key::is_under("system/desktop", "system/desktop"));
    assert!(key::is_under("system/desktop", ""));
    assert!(!key::is_under("system/desktop icons", "system/desktop"));
    assert!(!key::is_under("system/desk", "system/desktop"));
    assert!(!key::is_under("system", "system/desktop"));
    assert!(key::same("display/screen size", " Display / SCREEN SIZE "));
    assert!(!key::same("display/screen size", "display/screen"));
    assert!(!key::same("display", "display/screen size"));
    assert!(!key::same("display/screen size", "display/screen  size"));
}

// --- Values -----------------------------------------------------------------

#[test]
fn values_are_read_from_their_text() {
    for (written, value) in [
        ("yes", Value::YesNo(true)),
        ("No", Value::YesNo(false)),
        ("YES", Value::YesNo(true)),
        ("0", Value::Number(0)),
        ("42", Value::Number(42)),
        ("-7", Value::Number(-7)),
        ("+7", Value::Number(7)),
        ("007", Value::Number(7)),
        ("9223372036854775807", Value::Number(i64::MAX)),
        ("-9223372036854775808", Value::Number(i64::MIN)),
        // Too large for a number: text.
        ("9223372036854775808", text("9223372036854775808")),
        ("1920x1080", text("1920x1080")),
        ("automatic", text("automatic")),
        ("Mist", text("Mist")),
        ("1.5", text("1.5")),
        ("- 7", text("- 7")),
        ("--7", text("--7")),
        ("yes please", text("yes please")),
        ("#ff8800", text("#ff8800")),
        ("a = b", text("a = b")),
        ("C:\\not\\an\\escape", text("C:\\not\\an\\escape")),
        ("say \"hi\"", text("say \"hi\"")),
        ("", text("")),
        ("\"\"", text("")),
        ("\"yes\"", text("yes")),
        ("\"42\"", text("42")),
        ("\"  kept  \"", text("  kept  ")),
        (
            "\"a \\\"quote\\\", a \\\\ and\\ttwo\\nlines\"",
            text("a \"quote\", a \\ and\ttwo\nlines"),
        ),
        ("\"[not a list]\"", text("[not a list]")),
        ("[]", list(&[])),
        ("[ ]", list(&[])),
        ("[one]", list(&["one"])),
        ("[one, two,three ]", list(&["one", "two", "three"])),
        (
            "[ \"with, a comma\" , plain, \"\", \" blanks \"]",
            list(&["with, a comma", "plain", "", " blanks "]),
        ),
        ("[yes, 42, a b]", list(&["yes", "42", "a b"])),
        ("[\"]\", \"[\"]", list(&["]", "["])),
    ] {
        assert_eq!(Value::parse(written), Ok(value.clone()), "{written:?}");
        // Blanks around a value do not count.
        assert_eq!(
            Value::parse(&format!("  {written}\t")),
            Ok(value),
            "{written:?} with blanks"
        );
    }
}

#[test]
fn what_is_no_value_is_refused_with_the_reason() {
    for (written, error) in [
        ("\"open", ValueError::UnfinishedText),
        ("\"", ValueError::UnfinishedText),
        ("\"ends in a backslash\\", ValueError::UnfinishedText),
        ("\"a\" b", ValueError::Trailing),
        ("\"a\"\"b\"", ValueError::Trailing),
        ("\"bad \\x escape\"", ValueError::BadEscape),
        ("[", ValueError::UnfinishedList),
        ("[a, b", ValueError::UnfinishedList),
        ("[\"a\"", ValueError::UnfinishedList),
        ("[\"a", ValueError::UnfinishedText),
        ("[a] b", ValueError::Trailing),
        ("[] []", ValueError::Trailing),
        ("[a,,b]", ValueError::BadItem),
        ("[,]", ValueError::BadItem),
        ("[a,]", ValueError::BadItem),
        ("[a \"b\"]", ValueError::BadItem),
        ("[\"a\" b]", ValueError::BadItem),
        ("[[a]]", ValueError::BadItem),
        ("bell\u{7}", ValueError::ControlCharacter),
        ("\"bell\u{7}\"", ValueError::ControlCharacter),
        ("[\"bell\u{7}\"]", ValueError::ControlCharacter),
    ] {
        assert_eq!(Value::parse(written), Err(error), "{written:?}");
        assert!(!error.to_string().is_empty());
    }
    let long = "x".repeat(MAX_TEXT_BYTES);
    assert_eq!(Value::parse(&long), Ok(text(&long)));
    assert_eq!(
        Value::parse(&format!("{long}x")),
        Err(ValueError::TextTooLong)
    );
    assert_eq!(
        Value::parse(&format!("\"{long}x\"")),
        Err(ValueError::TextTooLong)
    );
    let items = vec!["i"; MAX_ITEMS];
    assert_eq!(
        Value::parse(&format!("[{}]", items.join(","))),
        Ok(list(&items))
    );
    assert_eq!(
        Value::parse(&format!("[{},i]", items.join(","))),
        Err(ValueError::TooManyItems)
    );
    let item = "i".repeat(MAX_ITEM_BYTES);
    assert!(Value::parse(&format!("[{item}]")).is_ok());
    assert_eq!(
        Value::parse(&format!("[{item}i]")),
        Err(ValueError::ItemTooLong)
    );
    // The same limits hold for values that never were text.
    assert_eq!(
        text(&format!("{long}x")).check(),
        Err(ValueError::TextTooLong)
    );
    assert_eq!(
        Value::List(vec![String::new(); MAX_ITEMS + 1]).check(),
        Err(ValueError::TooManyItems)
    );
    assert_eq!(text("nul\0").check(), Err(ValueError::ControlCharacter));
    assert_eq!(text("two\nlines and a\ttab").check(), Ok(()));
}

#[test]
fn values_are_written_so_that_they_read_back() {
    for (value, written) in [
        (Value::YesNo(true), "yes"),
        (Value::YesNo(false), "no"),
        (Value::Number(0), "0"),
        (Value::Number(-12), "-12"),
        (Value::Number(i64::MIN), "-9223372036854775808"),
        (text("1920x1080"), "1920x1080"),
        (text("Mist"), "Mist"),
        (text("two words"), "two words"),
        (text("a = b"), "a = b"),
        (text("#ff8800"), "#ff8800"),
        (text("C:\\path"), "C:\\path"),
        (text("it's"), "it's"),
        // Text that would be taken for something else stands in quotes.
        (text(""), "\"\""),
        (text("yes"), "\"yes\""),
        (text("NO"), "\"NO\""),
        (text("42"), "\"42\""),
        (text("+1"), "\"+1\""),
        (text(" padded"), "\" padded\""),
        (text("padded "), "\"padded \""),
        (text("\"quoted\""), "\"\\\"quoted\\\"\""),
        (text("[x]"), "\"[x]\""),
        (text("two\nlines"), "\"two\\nlines\""),
        (text("a\ttab"), "\"a\\ttab\""),
        (list(&[]), "[]"),
        (list(&["one", "two words"]), "[one, two words]"),
        (
            list(&["a,b", "", " x", "q\"q", "[", "]", "yes", "12"]),
            "[\"a,b\", \"\", \" x\", \"q\\\"q\", \"[\", \"]\", yes, 12]",
        ),
    ] {
        assert_eq!(value.to_string(), written, "{value:?}");
        assert_eq!(Value::parse(written), Ok(value), "{written:?}");
    }
    assert_eq!(text("x").kind(), "text");
    assert_eq!(Value::Number(1).kind(), "number");
    assert_eq!(Value::YesNo(true).kind(), "yes or no");
    assert_eq!(list(&[]).kind(), "list");
    assert_eq!(text("x").as_text(), Some("x"));
    assert_eq!(Value::Number(3).as_number(), Some(3));
    assert_eq!(Value::YesNo(false).as_yes_no(), Some(false));
    assert_eq!(list(&["a"]).as_list(), Some(&["a".to_string()][..]));
    assert_eq!(Value::Number(3).as_text(), None);
    assert_eq!(text("3").as_number(), None);
    assert_eq!(Value::from("t"), text("t"));
    assert_eq!(Value::from(true), Value::YesNo(true));
    assert_eq!(Value::from(5), Value::Number(5));
}

#[test]
fn any_value_survives_being_written_and_read() {
    let pieces = [
        "a",
        "B",
        "z",
        "0",
        "7",
        " ",
        "  ",
        "\"",
        "\\",
        ",",
        "[",
        "]",
        "=",
        "#",
        "/",
        "-",
        "+",
        "yes",
        "no",
        "\n",
        "\t",
        "\u{e9}",
        "\u{1f600}",
        "'",
        ".",
        "x1",
    ];
    let mut numbers = Numbers(7);
    let any_text = |numbers: &mut Numbers, most: usize| -> String {
        (0..numbers.below(most + 1))
            .map(|_| pieces[numbers.below(pieces.len())])
            .collect()
    };
    for round in 0..4000 {
        let value = match numbers.below(4) {
            0 => Value::Text(any_text(&mut numbers, 6)),
            1 => Value::Number(numbers.next() as i64 - (1 << 30)),
            2 => Value::YesNo(numbers.below(2) == 0),
            _ => Value::List(
                (0..numbers.below(5))
                    .map(|_| any_text(&mut numbers, 4))
                    .collect(),
            ),
        };
        let written = value.to_string();
        assert!(
            !written.contains('\n'),
            "round {round}: {value:?} is written on more than one line"
        );
        assert_eq!(
            Value::parse(&written),
            Ok(value.clone()),
            "round {round}: {written:?}"
        );
        // And as a line of a file.
        let line = format!("some key = {written}");
        match split_line(&line) {
            Line::Value { key, value: read } => {
                assert_eq!(key, "some key");
                assert_eq!(Value::parse(read), Ok(value), "round {round}: {line:?}");
            }
            other => panic!("round {round}: {line:?} was read as {other:?}"),
        }
    }
}

// --- The text of a branch -----------------------------------------------------

#[test]
fn lines_are_taken_apart() {
    assert_eq!(split_line(""), Line::Blank);
    assert_eq!(split_line("  \t "), Line::Blank);
    assert_eq!(split_line("# a remark"), Line::Remark);
    assert_eq!(split_line("   #key = value"), Line::Remark);
    assert_eq!(
        split_line("key = value"),
        Line::Value {
            key: "key",
            value: "value"
        }
    );
    assert_eq!(
        split_line("  a/b c=  d = e  "),
        Line::Value {
            key: "a/b c",
            value: "d = e"
        }
    );
    assert_eq!(
        split_line("key ="),
        Line::Value {
            key: "key",
            value: ""
        }
    );
    assert_eq!(
        split_line("key=\"x # y\""),
        Line::Value {
            key: "key",
            value: "\"x # y\""
        }
    );
    assert_eq!(split_line("no equals sign"), Line::Nothing);
    assert_eq!(split_line("= value"), Line::Nothing);
    assert_eq!(split_line("  = "), Line::Nothing);
}

#[test]
fn a_value_is_found_in_a_text_without_building_anything() {
    let text = "# The registry\n\
                display/screen size = 1024x768\n\
                desktop/colour = \"Sage\"\n\
                desktop/note = \"with \\\"quotes\\\" inside\"\n\
                garbage line\n\
                Display / Screen Size = 800x600\n\
                display/screen = wrong key\n";
    assert_eq!(find_in_text(text, "display/screen size"), Some("800x600"));
    assert_eq!(find_in_text(text, "DISPLAY/SCREEN SIZE"), Some("800x600"));
    assert_eq!(find_in_text(text, "desktop/colour"), Some("Sage"));
    // Quotes that need reading stay: the caller gets what stands there.
    assert_eq!(
        find_in_text(text, "desktop/note"),
        Some("\"with \\\"quotes\\\" inside\"")
    );
    assert_eq!(find_in_text(text, "display/screen"), Some("wrong key"));
    assert_eq!(find_in_text(text, "display"), None);
    assert_eq!(find_in_text(text, "taskbar/date"), None);
    assert_eq!(find_in_text("", "display/screen size"), None);
    assert_eq!(
        find_in_text("display/screen size =", "display/screen size"),
        Some("")
    );
    assert_eq!(
        find_in_text("display/screen size = \"", "display/screen size"),
        Some("\"")
    );
    // Line ends of every kind.
    assert_eq!(find_in_text("a = 1\r\nb = 2\r\n", "b"), Some("2"));
}

#[test]
fn a_branch_is_read_from_its_text_and_written_back() {
    let mut registry = Registry::new();
    let loaded = registry.load_branch(
        "system",
        "# remarks and blank lines do not count\n\
         \n\
         display/screen size = 1920x1080\n\
         taskbar/group windows = no\n\
         Desktop/Colour = Sage\n\
         desktop/icons = yes\n\
         launcher/pinned = [notepad, \"file explorer\"]\n\
         uptime/boots = 12\n",
    );
    assert_eq!(
        loaded,
        Loaded {
            values: 6,
            ignored: 0
        }
    );
    assert_eq!(registry.len(), 6);
    assert_eq!(
        registry
            .get("system/display/screen size")
            .unwrap()
            .unwrap()
            .value,
        text("1920x1080")
    );
    assert_eq!(
        registry
            .get("SYSTEM/TASKBAR/GROUP WINDOWS")
            .unwrap()
            .unwrap()
            .value,
        Value::YesNo(false)
    );
    assert_eq!(
        registry.get("system/desktop/colour").unwrap().unwrap().key,
        "system/Desktop/Colour"
    );
    assert_eq!(
        registry
            .get("system/launcher/pinned")
            .unwrap()
            .unwrap()
            .value,
        list(&["notepad", "file explorer"])
    );
    assert_eq!(
        registry.get("system/uptime/boots").unwrap().unwrap().value,
        Value::Number(12)
    );
    assert_eq!(registry.get("system/nothing").unwrap(), None);
    assert_eq!(registry.get("system//x"), Err(KeyError::EmptyName));

    let written = text_of_branch(&registry, "system");
    assert!(written.starts_with("# The registry of DuffOS, branch \"system\".\n"));
    assert!(
        written.lines().all(|line| line.len() < 80),
        "a line is too long for a window:\n{written}"
    );
    assert_eq!(
        value_lines(&registry, "system"),
        [
            "Desktop/Colour = Sage",
            "desktop/icons = yes",
            "display/screen size = 1920x1080",
            "launcher/pinned = [notepad, file explorer]",
            "taskbar/group windows = no",
            "uptime/boots = 12",
        ]
    );
    // What was written reads back as the same registry.
    let mut again = Registry::new();
    assert_eq!(
        again.load_branch("system", &written),
        Loaded {
            values: 6,
            ignored: 0
        }
    );
    assert_eq!(text_of_branch(&again, "system"), written);
    assert!(again.list("").unwrap().eq(registry.list("").unwrap()));
}

#[test]
fn lines_that_say_nothing_are_counted_and_passed_over() {
    let mut registry = Registry::new();
    let loaded = registry.load_branch(
        "system",
        "display/screen size = 800x600\n\
         this line has no equals sign\n\
         = a value without a key\n\
         bad=key/with = an equals sign in what would be the value\n\
         desktop//colour = Mist\n\
         desktop/col:our = Mist\n\
         desktop/note = \"never closed\n\
         desktop/list = [a, b\n\
         desktop/colour = Sand\n\
         display/screen size = 640x480\n\
         ../types/txt = sneaking out\n\
         a/b/c/d/e/f/g/h/i = too deep\n",
    );
    // "bad=key/with = ..." is the key "bad" with a value: it counts. Eight
    // lines say nothing, and the first size of the screen is the ninth:
    // the line further down took its place.
    assert_eq!(
        loaded,
        Loaded {
            values: 3,
            ignored: 9
        }
    );
    assert_eq!(
        value_lines(&registry, "system"),
        [
            "bad = key/with = an equals sign in what would be the value",
            "desktop/colour = Sand",
            // The line further down counts.
            "display/screen size = 640x480",
        ]
    );
}

#[test]
fn damaged_texts_do_no_harm() {
    let good = "display/screen size = 1024x768\ndesktop/colour = Sage\ntaskbar/date = no\n";
    // Cut off at every byte: what is whole is read, and nothing panics.
    for cut in 0..=good.len() {
        let mut registry = Registry::new();
        let loaded = registry.load_branch("system", &good[..cut]);
        assert!(
            loaded.values <= 3 && loaded.ignored <= 1,
            "cut at {cut}: {loaded:?}"
        );
        // The lines before the cut are all there.
        assert!(
            loaded.values >= good[..cut].matches('\n').count(),
            "cut at {cut}: {loaded:?}"
        );
    }
    // Bytes that are not text at all, as the kernel hands them over: the
    // parts that are not UTF-8 replaced.
    let noise: Vec<u8> = (0..=255u8).cycle().take(5000).collect();
    let mut registry = Registry::new();
    let loaded = registry.load_branch("system", &String::from_utf8_lossy(&noise));
    assert_eq!(loaded.values, registry.len());
    // Noise of the kind a text can hold.
    let pieces = [
        "a", "=", "/", " ", "\n", "\"", "[", "]", ",", "#", "\\", "yes", "9", "\r\n", "\t",
        "\u{0}", "\u{fffd}",
    ];
    let mut numbers = Numbers(99);
    for _ in 0..300 {
        let text: String = (0..numbers.below(200))
            .map(|_| pieces[numbers.below(pieces.len())])
            .collect();
        let mut registry = Registry::new();
        let loaded = registry.load_branch("apps/noise", &text);
        assert_eq!(loaded.values, registry.len(), "{text:?}");
        // Whatever was read can be written and read again as it is.
        let written = text_of_branch(&registry, "apps/noise");
        let mut again = Registry::new();
        assert_eq!(
            again.load_branch("apps/noise", &written),
            Loaded {
                values: registry.len(),
                ignored: 0
            },
            "{text:?}"
        );
        assert_eq!(
            again.list("").unwrap().collect::<Vec<_>>(),
            registry.list("").unwrap().collect::<Vec<_>>(),
            "{text:?}"
        );
    }
    // One long line, and very many lines.
    let mut registry = Registry::new();
    let long_line = format!("key = {}\nother = fine\n", "x".repeat(MAX_FILE_BYTES));
    assert_eq!(
        registry.load_branch("system", &long_line),
        Loaded {
            values: 1,
            ignored: 1
        }
    );
    let many: String = (0..MAX_BRANCH_VALUES + 10)
        .map(|index| format!("value {index} = {index}\n"))
        .collect();
    assert_eq!(
        registry.load_branch("system", &many),
        Loaded {
            values: MAX_BRANCH_VALUES,
            ignored: 10
        }
    );
    assert_eq!(registry.len(), MAX_BRANCH_VALUES);
}

#[test]
fn every_branch_has_a_text_of_its_own() {
    let mut registry = Registry::new();
    registry.load_branch("system", "desktop/colour = Sage\n");
    registry.load_branch("apps/Clock", "format = 24h\nwindow/x = 40\n");
    registry.load_branch("apps/clock2", "format = 12h\n");
    registry.load_branch("types", "txt/open with = notepad\n");
    assert_eq!(
        registry.branches(),
        ["apps/clock", "apps/clock2", "system", "types"]
    );
    assert_eq!(registry.count_in("apps/clock"), 2);
    assert_eq!(registry.count_in("apps/clock2"), 1);
    assert_eq!(registry.count_in("apps"), 3);
    assert_eq!(
        value_lines(&registry, "apps/clock"),
        ["format = 24h", "window/x = 40"]
    );
    assert_eq!(value_lines(&registry, "APPS/CLOCK2"), ["format = 12h"]);
    assert_eq!(value_lines(&registry, "apps/nobody"), [] as [&str; 0]);
    // Reading a branch again replaces what it held, and nothing else.
    assert_eq!(
        registry.load_branch("apps/clock", "format = 12h\n"),
        Loaded {
            values: 1,
            ignored: 0
        }
    );
    assert_eq!(registry.len(), 4);
    assert_eq!(registry.get("apps/clock/window/x").unwrap(), None);
    assert_eq!(
        registry.get("apps/clock2/format").unwrap().unwrap().value,
        text("12h")
    );
    // An empty text empties the branch.
    assert_eq!(registry.load_branch("types", ""), Loaded::default());
    assert_eq!(registry.branches(), ["apps/clock", "apps/clock2", "system"]);
    assert_eq!(registry.remove_branch("apps/clock"), 1);
    assert_eq!(registry.remove_branch("apps/clock"), 0);
    assert_eq!(registry.branches(), ["apps/clock2", "system"]);
}

// --- Reading and changing -----------------------------------------------------

#[test]
fn values_are_set_replaced_and_removed() {
    let mut registry = Registry::new();
    assert!(registry.is_empty());
    assert_eq!(
        registry.set("system/desktop/colour", text("Sage")),
        Ok((Change::Added, "system".to_string()))
    );
    assert_eq!(
        registry.set("System/Desktop/Colour", text("Sage")),
        Ok((Change::Unchanged, "system".to_string()))
    );
    assert_eq!(
        registry.set(" system / DESKTOP / colour ", text("Sand")),
        Ok((Change::Replaced, "system".to_string()))
    );
    // The first spelling stays.
    assert_eq!(
        registry.get("system/desktop/colour").unwrap().unwrap().key,
        "system/desktop/colour"
    );
    // Another kind of value may take the place.
    assert_eq!(
        registry.set("system/desktop/colour", Value::Number(3)),
        Ok((Change::Replaced, "system".to_string()))
    );
    assert_eq!(
        registry.set("apps/Clock/format", text("24h")),
        Ok((Change::Added, "apps/clock".to_string()))
    );
    assert_eq!(registry.len(), 2);

    assert_eq!(
        registry.set("other/x", text("v")),
        Err(Error::Key(KeyError::NoSuchBranch))
    );
    assert_eq!(
        registry.set("system", text("v")),
        Err(Error::Key(KeyError::NoValueName))
    );
    assert_eq!(
        registry.set("apps/clock", text("v")),
        Err(Error::Key(KeyError::NoValueName))
    );
    assert_eq!(
        registry.set("system/a=b", text("v")),
        Err(Error::Key(KeyError::BadCharacter('=')))
    );
    assert_eq!(
        registry.set("system/x", text("bell\u{7}")),
        Err(Error::Value(ValueError::ControlCharacter))
    );
    assert_eq!(registry.len(), 2);

    assert_eq!(
        registry.remove("SYSTEM/desktop/COLOUR"),
        Ok(Some("system".to_string()))
    );
    assert_eq!(registry.remove("system/desktop/colour"), Ok(None));
    assert_eq!(
        registry.remove("system"),
        Err(Error::Key(KeyError::NoValueName))
    );
    assert_eq!(
        registry.remove("nowhere/x"),
        Err(Error::Key(KeyError::NoSuchBranch))
    );
    assert_eq!(registry.len(), 1);
    for error in [
        Error::Key(KeyError::Empty),
        Error::Value(ValueError::BadItem),
        Error::BranchFull,
    ] {
        assert!(!error.to_string().is_empty());
    }
}

#[test]
fn a_branch_takes_no_more_than_its_share() {
    let mut registry = Registry::new();
    for index in 0..MAX_BRANCH_VALUES {
        assert_eq!(
            registry
                .set(&format!("apps/greedy/v{index}"), Value::Number(1))
                .unwrap()
                .0,
            Change::Added
        );
    }
    assert_eq!(
        registry.set("apps/greedy/one more", Value::Number(1)),
        Err(Error::BranchFull)
    );
    // Values that are there can still be changed, and other branches filled.
    assert_eq!(
        registry.set("apps/greedy/v0", Value::Number(2)).unwrap().0,
        Change::Replaced
    );
    assert_eq!(
        registry.set("apps/modest/v", Value::Number(1)).unwrap().0,
        Change::Added
    );
    assert_eq!(
        registry.remove("apps/greedy/v1"),
        Ok(Some("apps/greedy".to_string()))
    );
    assert_eq!(
        registry
            .set("apps/greedy/one more", Value::Number(1))
            .unwrap()
            .0,
        Change::Added
    );
}

#[test]
fn listing_goes_by_whole_names_in_the_order_of_the_keys() {
    let mut registry = Registry::new();
    for key in [
        "system/desktop/icons",
        "system/desktop/colour",
        "system/desktop icons/size",
        "system/display/screen size",
        "apps/clock/format",
        "apps/clock2/format",
        "types/txt/name",
    ] {
        registry.set(key, Value::YesNo(true)).unwrap();
    }
    let keys = |prefix: &str| -> Vec<String> {
        registry
            .list(prefix)
            .unwrap()
            .map(|entry| entry.key.clone())
            .collect()
    };
    assert_eq!(keys("").len(), 7);
    assert_eq!(keys("/").len(), 7);
    assert_eq!(
        keys("system/desktop"),
        ["system/desktop/colour", "system/desktop/icons"]
    );
    assert_eq!(
        keys("System/Desktop/"),
        ["system/desktop/colour", "system/desktop/icons"]
    );
    assert_eq!(keys("system/desktop/colour"), ["system/desktop/colour"]);
    assert_eq!(keys("system/desk"), [] as [&str; 0]);
    assert_eq!(keys("apps"), ["apps/clock/format", "apps/clock2/format"]);
    assert_eq!(keys("apps/clock"), ["apps/clock/format"]);
    assert_eq!(keys("nowhere"), [] as [&str; 0]);
    assert_eq!(
        registry.list("a=b").err(),
        Some(KeyError::BadCharacter('='))
    );
    let all = keys("");
    let mut sorted = all.clone();
    sorted.sort_by_key(|key| key.to_ascii_lowercase());
    assert_eq!(all, sorted);
}

#[test]
fn changes_are_counted_for_those_who_wait() {
    let mut registry = Registry::new();
    assert_eq!(registry.generation(), 0);
    assert!(!registry.changed_since("", 0));
    registry.set("system/desktop/colour", text("Sage")).unwrap();
    let first = registry.generation();
    assert_eq!(first, 1);
    assert!(registry.changed_since("", 0));
    assert!(registry.changed_since("system", 0));
    assert!(registry.changed_since("system/desktop", 0));
    assert!(registry.changed_since("System/Desktop/Colour", 0));
    assert!(!registry.changed_since("system/display", 0));
    assert!(!registry.changed_since("apps", 0));
    assert!(!registry.changed_since("", first));
    // The same value again is no change.
    registry.set("system/desktop/colour", text("Sage")).unwrap();
    assert_eq!(registry.generation(), first);
    // A removal is one; removing nothing is none.
    registry.remove("system/desktop/colour").unwrap();
    assert_eq!(registry.generation(), first + 1);
    registry.remove("system/desktop/colour").unwrap();
    assert_eq!(registry.generation(), first + 1);
    assert!(registry.changed_since("system/desktop", first));
    assert!(!registry.changed_since("system/desktop", first + 1));

    // A branch that is read again counts for everything in it.
    let before = registry.generation();
    registry.load_branch("apps/clock", "format = 24h\n");
    assert!(registry.changed_since("apps/clock/format", before));
    assert!(registry.changed_since("apps/clock", before));
    assert!(registry.changed_since("apps", before));
    assert!(!registry.changed_since("apps/clock2", before));
    assert!(!registry.changed_since("system", before));
    let before = registry.generation();
    registry.remove_branch("apps/clock");
    assert!(registry.changed_since("apps/clock/window/x", before));

    // More changes than are remembered: the answer is yes for everybody.
    let before = registry.generation();
    for index in 0..200 {
        registry
            .set("apps/busy/counter", Value::Number(index))
            .unwrap();
    }
    assert!(registry.changed_since("system", before));
    assert!(registry.changed_since("apps/busy", before));
    // But not for those who are nearly up to date.
    assert!(!registry.changed_since("system", registry.generation() - 10));
    assert!(registry.changed_since("apps/busy", registry.generation() - 10));
}

// --- A text that was not written to its end ------------------------------------

#[test]
fn a_text_says_whether_it_was_written_to_its_end() {
    let mut registry = Registry::new();
    registry.set("system/desktop/colour", text("Sage")).unwrap();
    registry
        .set("system/taskbar/date", Value::YesNo(false))
        .unwrap();
    let whole = text_of_branch(&registry, "system");
    assert!(whole.ends_with(&format!("{END_MARK}\n")));
    assert!(is_complete(&whole));
    assert!(is_complete(&format!("{whole}\n\n  \n")));
    assert!(is_complete(&whole.replace('\n', "\r\n")));
    // Cut anywhere before the end of the mark, it is not.
    let mark_ends = whole.trim_end().len();
    for cut in 0..mark_ends {
        assert!(!is_complete(&whole[..cut]), "cut at {cut}");
    }
    assert!(is_complete(&whole[..mark_ends]));
    assert!(!is_complete(""));
    assert!(!is_complete("desktop/colour = Sage\n"));
    assert!(!is_complete(&format!(
        "{END_MARK}\ndesktop/colour = Sage\n"
    )));
    // An empty branch has a whole text too.
    assert!(is_complete(&text_of_branch(&Registry::new(), "types")));
}

// --- Looking for one value in pieces of a text -----------------------------------

fn search(pieces: &[&[u8]], key: &str) -> Option<String> {
    let mut search = TextSearch::new(key);
    for piece in pieces {
        search.push(piece);
    }
    search.finish().map(String::from)
}

#[test]
fn a_value_is_found_in_a_text_that_comes_in_pieces() {
    let text = "# The registry of DuffOS, branch \"system\".\r\n\
                desktop/colour = Sage\r\n\
                display/screen size = 1024x768\n\
                taskbar/date = \"no\"\n\
                display/screen size = 800x600\n\
                # End of the branch.\n";
    let bytes = text.as_bytes();
    for key in [
        "display/screen size",
        "desktop/colour",
        "taskbar/date",
        "Display / Screen Size",
        "missing",
        "display",
    ] {
        let whole = find_in_text(text, key).map(String::from);
        assert_eq!(search(&[bytes], key), whole, "{key}");
        // Cut into two pieces at every byte, and into single bytes.
        for cut in 0..=bytes.len() {
            assert_eq!(
                search(&[&bytes[..cut], &bytes[cut..]], key),
                whole,
                "{key}, cut at {cut}"
            );
        }
        let single: Vec<&[u8]> = bytes.chunks(1).collect();
        assert_eq!(search(&single, key), whole, "{key}, byte by byte");
        let sevens: Vec<&[u8]> = bytes.chunks(7).collect();
        assert_eq!(search(&sevens, key), whole, "{key}, seven bytes at a time");
    }
    assert_eq!(
        search(&[bytes], "display/screen size").as_deref(),
        Some("800x600")
    );
    assert_eq!(search(&[], "display/screen size"), None);
    // The last line needs no line end.
    assert_eq!(
        search(&[b"screen size = 640x480"], "screen size").as_deref(),
        Some("640x480")
    );
}

#[test]
fn a_search_is_not_thrown_by_what_is_no_text() {
    // A line that is too long is passed over, and the lines after it count.
    let mut text = format!("display/screen size = {}\n", "9".repeat(1000)).into_bytes();
    assert_eq!(search(&[&text], "display/screen size"), None);
    text.extend_from_slice(b"display/screen size = 800x600\n");
    assert_eq!(
        search(&[&text], "display/screen size").as_deref(),
        Some("800x600")
    );
    // A value that is longer than anything that is looked for comes cut off.
    let long = format!("display/screen size = {}\n", "x".repeat(200));
    let found = search(&[long.as_bytes()], "display/screen size").unwrap();
    assert!(found.len() <= 64 && found.chars().all(|ch| ch == 'x'));
    let long = format!("k = {}\n", "\u{e9}".repeat(100));
    let found = search(&[long.as_bytes()], "k").unwrap();
    assert!(found.len() <= 64 && found.chars().all(|ch| ch == '\u{e9}'));
    // Bytes that are no text.
    let mut noise: Vec<u8> = (0..=255u8).cycle().take(3000).collect();
    assert_eq!(search(&[&noise], "display/screen size"), None);
    noise.extend_from_slice(b"\ndisplay/screen size = automatic\n\xff\xfe = \xff\n");
    assert_eq!(
        search(&[&noise], "display/screen size").as_deref(),
        Some("automatic")
    );
    // The old file of 0.3 is found by its own name.
    let old = b"# The settings of DuffOS.\nscreen size = 1920x1080\ngroup windows = yes\n";
    assert_eq!(
        search(&[old], old_settings::SCREEN_SIZE).as_deref(),
        Some("1920x1080")
    );
}

// --- The settings file of DuffOS 0.3 -------------------------------------------

#[test]
fn the_old_settings_file_is_taken_over() {
    // The file as 0.3 wrote it.
    let taken = old_settings::read(
        "# The settings of DuffOS. The Settings program writes this file;\n\
         # what it does not know is gone the next time it does.\n\
         screen size = 1024x768\n\
         group windows = no\n\
         date on taskbar = yes\n\
         desktop icons = no\n\
         desktop colour = Sage\n",
    );
    assert_eq!(taken.ignored, 0);
    assert_eq!(
        taken.values,
        [
            ("system/display/screen size", text("1024x768")),
            ("system/taskbar/group windows", Value::YesNo(false)),
            ("system/taskbar/date", Value::YesNo(true)),
            ("system/desktop/icons", Value::YesNo(false)),
            ("system/desktop/colour", text("Sage")),
        ]
    );
    // Every key it names is one the registry takes.
    let mut registry = Registry::new();
    for (key, value) in taken.values {
        assert_eq!(registry.set(key, value).unwrap().1, "system");
    }
    assert_eq!(registry.len(), 5);

    // One that a person wrote: other spellings, lines that say nothing.
    let taken = old_settings::read(
        "SCREEN SIZE=automatic\n\
         \n\
         something else = 3\n\
         no equals sign\n\
         Desktop Colour =   Lilac  \n\
         screen size = huge\n\
         date on taskbar = \"unfinished\n",
    );
    assert_eq!(taken.ignored, 3);
    assert_eq!(
        taken.values,
        [
            ("system/display/screen size", text("automatic")),
            ("system/desktop/colour", text("Lilac")),
            // What the value means is for the one who reads the key.
            ("system/display/screen size", text("huge")),
        ]
    );
    assert_eq!(old_settings::read(""), old_settings::TakenOver::default());
    assert_eq!(old_settings::read("\u{0}\u{1}binary\u{fffd}").ignored, 1);
}

/// All of what belongs together, or nothing: also when the branch has no room for the last of it.
#[test]
fn what_belongs_together_is_stored_whole_or_not_at_all() {
    let text = |text: &str| Value::Text(text.into());
    let mut registry = Registry::new();
    for index in 0..MAX_BRANCH_VALUES - 2 {
        registry.set(&format!("user/v{index}"), Value::Number(1)).unwrap();
    }
    let content = |registry: &Registry| registry.list("").unwrap().cloned().collect::<Vec<_>>();
    let (before, count) = (content(&registry), registry.generation());
    let three = || vec![("user/x/asks".into(), text("a")), ("user/x/name".into(), text("b")), ("user/x/may".into(), text("c"))];
    assert_eq!(registry.set_together(three(), &[]), Err(Error::BranchFull));
    // What cannot be stored for another reason, behind something that can.
    let long = "x".repeat(MAX_TEXT_BYTES + 1);
    for (key, value) in [("user/x/name", text(&long)), ("user/x/name", text("\u{7}")), ("user", text("b"))] {
        let error = registry.set_together(vec![("user/x/asks".into(), text("a")), (key.into(), value)], &["user/v1".into()]);
        assert!(error.is_err(), "{key}");
    }
    assert_eq!((content(&registry), registry.generation()), (before, count));

    // One that goes makes room, whatever letters its key is written with; one that is there needs none.
    assert_eq!(registry.set_together(three(), &["USER/v0".into(), "user/none".into()]), Ok(Some("user".into())));
    assert_eq!(registry.count_in("user"), MAX_BRANCH_VALUES);
    assert_eq!(registry.get("user/v0").unwrap(), None);
    assert_eq!(registry.get("user/x/may").unwrap().unwrap().value, text("c"));
    let count = registry.generation();
    assert_eq!(registry.set_together(three(), &[]), Ok(None));
    assert_eq!(registry.set_together(Vec::new(), &[]), Ok(None));
    assert_eq!(registry.generation(), count);
    // Taken out and stored again in one go, it is there.
    assert_eq!(registry.set_together(three(), &["user/x/may".into()]), Ok(Some("user".into())));
    assert_eq!(registry.get("user/x/may").unwrap().unwrap().value, text("c"));
}

#[test]
fn nothing_is_left_of_a_value_that_is_wiped() {
    let mut lines = Value::List(vec!["key 0011".into(), "name Lab".into()]);
    lines.wipe();
    assert_eq!(lines, Value::List(vec![String::new(), String::new()]));
    let mut word = text("0011");
    word.wipe();
    assert_eq!(word, text(""));
    // A secret can be replaced and taken away like everything else.
    let mut registry = Registry::new();
    let key = "secret/bluetooth/one";
    for (value, change) in [("a", Change::Added), ("a", Change::Unchanged), ("b", Change::Replaced)] {
        assert_eq!(registry.set(key, text(value)), Ok((change, "secret".into())));
        assert_eq!(registry.get(key).unwrap().unwrap().value, text(value));
    }
    assert_eq!(registry.remove(key), Ok(Some("secret".into())));
    assert_eq!(registry.get(key).unwrap(), None);
}
