use super::*;

/// The examples of the standard: their names, and their bytes.
fn examples() -> Vec<(&'static str, Vec<u8>)> {
    let text = include_str!("../../tests/samples/rfc8010.txt");
    let examples = text.split("\n\n").skip(1).map(|example| {
        let (name, digits) = example.trim().split_once('\n').unwrap();
        let digits: Vec<u8> = digits.bytes().filter_map(|digit| char::from(digit).to_digit(16)).map(|digit| digit as u8).collect();
        (name, digits.as_chunks::<2>().0.iter().map(|[high, low]| high * 16 + low).collect())
    });
    examples.collect()
}

fn bytes(message: &Message) -> Vec<u8> {
    let mut out = Vec::new();
    message.write(&mut out);
    out
}

fn group(kind: u8, attributes: &[(&str, &[Value])]) -> Group {
    let attributes = attributes.iter().map(|(name, values)| Attribute { name: (*name).into(), values: values.to_vec() });
    Group { kind, attributes: attributes.collect() }
}

fn text(kind: u8, text: &str) -> Value {
    Value::Text(kind, text.into())
}

fn keywords(words: &[&str]) -> Vec<Value> {
    words.iter().map(|word| Value::keyword(word)).collect()
}

fn answer(groups: Vec<Group>) -> Message {
    Message { version: (2, 0), code: 0, number: 1, groups }
}

/// RFC 8010, appendix A: each of the nine messages is read, and written again byte for
/// byte.
#[test]
fn the_examples_of_the_standard_are_read_and_written() {
    let examples = examples();
    assert_eq!(examples.len(), 9);
    for (name, example) in &examples {
        let (message, length) = Message::read(example).unwrap();
        assert_eq!(length, example.len(), "{name}");
        assert_eq!(message.version, (1, 1));
        assert_eq!(message.text(1, "attributes-charset"), Some("utf-8"), "{name}");
        assert_eq!(&bytes(&message), example, "{name}");
        // A document behind it is no part of it.
        let with_document = [example, &b"%!PDF..."[..]].concat();
        assert_eq!(Message::read(&with_document), Ok((message, example.len())));
    }
}

#[test]
fn what_the_examples_say_is_understood() {
    let examples = examples();
    let read = |at: usize| Message::read(&examples[at].1).unwrap().0;

    let request = read(0);
    assert_eq!((request.code, request.number), (operation::PRINT_JOB, 1));
    let front = [
        ("attributes-charset", &[text(kind::CHARSET, "utf-8")][..]),
        ("attributes-natural-language", &[text(kind::LANGUAGE, "en-us")]),
        ("printer-uri", &[text(kind::URI, "ipp://printer.example.com/ipp/print/pinetree")]),
    ];
    let more: [(&str, &[Value]); 2] = [("job-name", &[text(kind::NAME, "foobar")]), ("ipp-attribute-fidelity", &[Value::Boolean(true)])];
    let job: [(&str, &[Value]); 2] = [("copies", &[Value::Integer(20)]), ("sides", &[Value::keyword("two-sided-long-edge")])];
    assert_eq!(request.groups, [group(1, &[&front[..], &more].concat()), group(2, &job)]);

    // It went well.
    let done = read(1);
    assert_eq!(Refusal::read(&done), Ok(()));
    assert_eq!(Job::read(&done), Ok(Job { number: 147, state: JobState::Waiting, reasons: vec![], pages: None }));

    // It did not, and the printer says what it does not know.
    let refused = read(2);
    assert_eq!(Refusal::read(&refused), Err(Refusal::Other(0x040B)));
    assert_eq!(Refusal::Other(0x040B).to_string(), "it gives the error 0x040b of IPP");
    let unknown: [(&str, &[Value]); 2] = [("copies", &[Value::Integer(20)]), ("sides", &[Value::Other(kind::UNSUPPORTED, vec![])])];
    assert_eq!(refused.groups[1], group(5, &unknown));
    assert_eq!(Job::read(&refused), Err(PrintError::CONTRADICTS));

    // It went well with something left out.
    assert_eq!(Refusal::read(&read(3)), Ok(()));

    let size = [
        Attribute { name: "x-dimension".into(), values: vec![Value::Integer(21000)] },
        Attribute { name: "y-dimension".into(), values: vec![Value::Integer(29700)] },
    ];
    let paper = [
        Attribute { name: "media-size".into(), values: vec![Value::Collection(size.into())] },
        Attribute { name: "media-type".into(), values: vec![Value::keyword("stationery")] },
    ];
    assert_eq!(read(6).get(1, "media-col"), Some(&[Value::Collection(paper.into())][..]));

    assert_eq!(read(7).texts(1, "requested-attributes").collect::<Vec<_>>(), ["job-id", "job-name", "document-format"]);
    let jobs = read(8);
    assert_eq!(jobs.groups.iter().map(|group| (group.kind, group.attributes.len())).collect::<Vec<_>>(), [(1, 3), (2, 2), (2, 0), (2, 2)]);
    assert_eq!(jobs.groups[3].attributes[1].values, [Value::In(kind::NAME_IN, "de-CH".into(), "isch guet".into())]);
    assert_eq!(jobs.text(2, "job-name"), Some("fou"));
}

/// Values of every kind, in and outside of collections.
#[test]
fn every_kind_of_value_comes_back() {
    let values = vec![
        Value::Integer(-5),
        Value::Enum(i32::MAX),
        Value::Boolean(false),
        Value::Range(1, 99),
        Value::Resolution(300, 600, 3),
        text(kind::TEXT, "però"),
        Value::In(kind::TEXT_IN, "it".into(), "è".into()),
        Value::Other(0x31, vec![7, 0xEA, 12, 24]),
        Value::Other(0x13, vec![]),
        text(0x5F, "a kind nobody knows"),
    ];
    let inside = Attribute { name: "inside".into(), values: values.clone() };
    let deep = Value::Collection(vec![inside.clone(), Attribute { name: "deeper".into(), values: vec![Value::Collection(vec![inside]), Value::Collection(vec![])] }]);
    let all = [&values[..], &[deep]].concat();
    let message = answer(vec![group(1, &[("all", &all)]), group(4, &[]), group(4, &[("one", &values[..1])])]);
    let bytes = bytes(&message);
    assert_eq!(Message::read(&bytes), Ok((message, bytes.len())));
}

/// Printers do odd things. What has the wrong length is there, without a meaning, and
/// does not make the rest unreadable.
#[test]
fn a_value_with_a_wrong_length_has_no_meaning() {
    let mut out = vec![2, 0, 0, 0, 0, 0, 0, 1, 4];
    for (kind, value) in [(kind::INTEGER, &[1, 2][..]), (kind::BOOLEAN, &[]), (kind::RESOLUTION, &[0; 8]), (kind::NAME_IN, &[0, 9, b'e', b'n'])] {
        out.extend([kind, 0, 1, b'x', 0, value.len() as u8]);
        out.extend(value);
    }
    out.extend([kind::KEYWORD, 0, 1, b'y', 0, 2, 0xC3, b'!', group::END]);
    let (message, _) = Message::read(&out).unwrap();
    assert!(message.groups[0].attributes[..4].iter().all(|attribute| matches!(attribute.values[..], [Value::Other(..)])));
    assert_eq!(message.text(4, "y"), Some("\u{FFFD}!"));
    assert_eq!(message.number(4, "x"), None);
}

/// Whatever comes: a message or an error, and nothing that goes on for ever.
#[test]
fn any_answer_is_read_or_refused() {
    let mut read = 0;
    for (name, example) in examples() {
        for end in 0..example.len() {
            assert_eq!(Message::read(&example[..end]), Err(PrintError::ENDS), "{name}: {end}");
        }
        for at in 0..example.len() {
            for value in 0..=255 {
                let mut changed = example.clone();
                changed[at] = value;
                if let Ok((message, _)) = Message::read(&changed) {
                    read += 1;
                    let _ = (Job::read(&message), Printer::read(&message));
                    // What was read is written in one way.
                    let again = bytes(&message);
                    assert_eq!(Message::read(&again).map(|(again, _)| bytes(&again)), Ok(again));
                }
            }
        }
    }
    assert!(read > 100_000);

    let head = [2, 0, 0, 0, 0, 0, 0, 1];
    let inside = [kind::MEMBER, 0, 0, 0, 1, b'm', kind::COLLECTION, 0, 0, 0, 0];
    let deep = |count: usize| [&head[..], &[4, kind::COLLECTION, 0, 1, b'c', 0, 0], &inside.repeat(count)].concat();
    assert_eq!(Message::read(&deep(7)), Err(PrintError::ENDS));
    assert!(matches!(Message::read(&deep(100_000)), Err(PrintError::NotSupported(_))));
    // A value without a group, one more value for nothing, the end of nothing.
    for rest in [&[kind::KEYWORD, 0, 1, b'x', 0, 0][..], &[4, kind::KEYWORD, 0, 0, 0, 0], &[4, kind::END_COLLECTION, 0, 1, b'x', 0, 0]] {
        assert_eq!(Message::read(&[&head[..], rest].concat()), Err(PrintError::CONTRADICTS));
    }
}

/// What a laser printer with AirPrint says, shortened.
fn laser() -> Message {
    let attributes: &[(&str, Vec<Value>)] = &[
        ("printer-name", vec![text(kind::NAME, "print")]),
        ("printer-info", vec![text(kind::TEXT, "Printer in the hall")]),
        ("printer-make-and-model", vec![text(kind::TEXT, "HP LaserJet 400 M401dn")]),
        ("printer-state", vec![Value::Enum(3)]),
        ("printer-state-reasons", keywords(&["none"])),
        ("printer-is-accepting-jobs", vec![Value::Boolean(true)]),
        (
            "document-format-supported",
            ["application/octet-stream", "application/vnd.hp-PCL", "application/postscript", "image/urf", "image/pwg-raster"]
                .map(|format| text(kind::FORMAT, format))
                .into(),
        ),
        ("color-supported", vec![Value::Boolean(false)]),
        ("copies-supported", vec![Value::Range(1, 99)]),
        ("media-supported", keywords(&["na_letter_8.5x11in", "iso_a4_210x297mm", "jis_b5_182x257mm", "custom_min_76.2x127mm"])),
        ("print-color-mode-supported", keywords(&["monochrome", "auto"])),
        ("sides-supported", keywords(&["one-sided", "two-sided-long-edge", "two-sided-short-edge"])),
        ("pwg-raster-document-resolution-supported", vec![Value::Resolution(600, 600, 3), Value::Resolution(300, 300, 3), Value::Resolution(118, 118, 4)]),
        ("pwg-raster-document-sheet-back", keywords(&["rotated"])),
        ("pwg-raster-document-type-supported", keywords(&["black_1", "sgray_8"])),
        ("urf-supported", keywords(&["V1.4", "CP99", "W8", "OB10", "PQ3-4-5", "DM2", "IS1-20", "MT1-2-3", "RS600"])),
    ];
    let attributes: Vec<(&str, &[Value])> = attributes.iter().map(|(name, values)| (*name, &values[..])).collect();
    answer(vec![group(1, &[]), group(4, &attributes)])
}

/// The same with something else in it, or without something.
fn laser_with(name: &str, values: Vec<Value>) -> Printer {
    let mut message = laser();
    let attributes = &mut message.groups[1].attributes;
    attributes.retain(|attribute| attribute.name != name);
    if !values.is_empty() {
        attributes.push(Attribute { name: name.into(), values });
    }
    Printer::read(&message).unwrap()
}

#[test]
fn a_printer_says_what_it_can_do() {
    let printer = Printer::read(&laser()).unwrap();
    assert_eq!((&printer.name[..], &printer.model[..]), ("Printer in the hall", "HP LaserJet 400 M401dn"));
    assert_eq!((printer.state, printer.trouble(), printer.reasons.len()), (PrinterState::Idle, None, 0));
    assert_eq!(printer.papers, [Paper::A4, Paper::Letter]);
    assert_eq!((printer.colour, printer.both_sides, printer.most_copies, printer.accepts_jobs), (false, true, 99, true));
    assert_eq!(laser_with("printer-info", vec![text(kind::TEXT, " ")]).name, "HP LaserJet 400 M401dn");
    // Nothing it sends can begin a new line in the log.
    let odd = laser_with("printer-info", vec![text(kind::TEXT, "\r\nHall\n[ OK ] ")]);
    assert_eq!(odd.name, "Hall[ OK ]");
    assert_eq!(laser_with("printer-state-reasons", keywords(&["none", "a\nb"])).reasons, ["ab"]);
    // Whoever makes the copies divides by it, so it is never 0, whatever a printer says.
    let copies = |value: Value| laser_with("copies-supported", vec![value]).most_copies;
    assert_eq!([Value::Range(0, 0), Value::Range(1, -1), Value::Range(1, 1), Value::Integer(99)].map(copies), [1; 4]);
    assert_eq!(laser_with("copies-supported", vec![]).most_copies, 1);
    assert_eq!(Printer::read(&answer(vec![group(4, &[])])), Err(PrintError::CONTRADICTS));
}

#[test]
fn a_document_goes_the_best_way_the_printer_has() {
    let way = |printer: &Printer, colours| printer.way(colours).map(|way| (way.language, way.dpi, way.colours, way.back));
    let formats = |formats: &[&str]| laser_with("document-format-supported", formats.iter().map(|format| text(kind::FORMAT, format)).collect());

    // It has no colours, so none are sent.
    let printer = Printer::read(&laser()).unwrap();
    assert_eq!(way(&printer, Colours::Rgb), Some((Language::Pwg, 300, Colours::Grey, Back::Rotated)));
    let urf = formats(&["IMAGE/URF", "application/PostScript"]);
    assert_eq!(way(&urf, Colours::Grey), Some((Language::Urf, 600, Colours::Grey, Back::Flipped)));
    assert_eq!(urf.way(Colours::Grey).unwrap().format, "IMAGE/URF");
    assert_eq!(way(&formats(&["application/vnd.hp-pcl", "application/pdf"]), Colours::Grey), Some((Language::Pcl, 300, Colours::Grey, Back::Same)));
    assert_eq!(way(&formats(&["application/pdf"]), Colours::Grey), Some((Language::Pdf, 300, Colours::Grey, Back::Same)));
    assert_eq!(way(&formats(&["application/octet-stream", "image/jpeg"]), Colours::Grey), None);

    // Raster it does not say enough about is no way.
    assert_eq!(way(&laser_with("pwg-raster-document-type-supported", vec![]), Colours::Grey).unwrap().0, Language::Urf);
    assert_eq!(way(&laser_with("pwg-raster-document-resolution-supported", vec![]), Colours::Grey).unwrap().0, Language::Urf);
    let resolutions = |values: &[i32]| {
        let values = values.iter().map(|&dpi| Value::Resolution(dpi, dpi, 3)).collect();
        way(&laser_with("pwg-raster-document-resolution-supported", values), Colours::Grey).unwrap().1
    };
    assert_eq!([resolutions(&[1200, 600]), resolutions(&[150, 180]), resolutions(&[360, 180, 720])], [600, 180, 360]);
    // What cannot be: URF is left, with its 600.
    assert_eq!([resolutions(&[i32::MAX, 0, -300, 1]), resolutions(&[1_000_000, 150])], [600, 150]);
}

#[test]
fn colours_are_sent_to_who_has_them() {
    let colourful = |types: &[&str], urf: &str| {
        let mut message = laser();
        for attribute in &mut message.groups[1].attributes {
            match &attribute.name[..] {
                "color-supported" => attribute.values = vec![Value::Boolean(true)],
                "pwg-raster-document-type-supported" => attribute.values = keywords(types),
                // Some send all of it as one text.
                "urf-supported" => attribute.values = keywords(&[urf]),
                _ => {}
            }
        }
        Printer::read(&message).unwrap()
    };
    let both = colourful(&["sgray_8", "srgb_8", "srgb_16"], "");
    assert_eq!([Colours::Rgb, Colours::Grey].map(|colours| both.way(colours).unwrap().colours), [Colours::Rgb, Colours::Grey]);
    let only = colourful(&["srgb_8"], "");
    assert_eq!([Colours::Rgb, Colours::Grey].map(|colours| only.way(colours).unwrap().colours), [Colours::Rgb; 2]);
    let urf = colourful(&["cmyk_8"], "W8,SRGB24, RS300-600,DM3").way(Colours::Rgb).unwrap();
    assert_eq!((urf.language, urf.dpi, urf.colours, urf.back), (Language::Urf, 300, Colours::Rgb, Back::Rotated));
}

#[test]
fn a_printer_that_stops_says_why() {
    let trouble = |state: i32, reasons: &[&str]| {
        let mut message = laser();
        for attribute in &mut message.groups[1].attributes {
            match &attribute.name[..] {
                "printer-state" => attribute.values = vec![Value::Enum(state)],
                "printer-state-reasons" => attribute.values = keywords(reasons),
                _ => {}
            }
        }
        Printer::read(&message).unwrap().trouble()
    };
    assert_eq!(trouble(5, &["media-empty-error"]), Some(Trouble::NoPaper));
    assert_eq!(trouble(5, &["toner-low-warning", "media-needed"]), Some(Trouble::NoPaper));
    assert_eq!(trouble(4, &["toner-low-warning", "media-empty-report", "cover-open"]), None);
    assert_eq!(trouble(4, &["media-jam-error"]), Some(Trouble::PaperStuck));
    assert_eq!(trouble(5, &["toner-low-warning", "door-open-warning"]), Some(Trouble::Open));
    assert_eq!(trouble(5, &["paused"]), Some(Trouble::Paused));
    assert_eq!(trouble(5, &["com.example.lamp-error"]), Some(Trouble::Other));
    assert_eq!(trouble(5, &["none"]), Some(Trouble::Other));
    assert_eq!(trouble(3, &["none"]), None);
}

#[test]
fn a_document_is_sent_with_what_the_printer_knows() {
    let mut asker = Asker::new("ipp://192.168.1.20/ipp/print", "marta");
    let about = asker.about();
    assert_eq!((about.version, about.code, about.number), ((2, 0), 0x000B, 1));
    let names = |group: &Group| group.attributes.iter().map(|attribute| attribute.name.clone()).collect::<Vec<_>>();
    let front = ["attributes-charset", "attributes-natural-language", "printer-uri", "requesting-user-name"];
    assert_eq!(names(&about.groups[0]), [&front[..], &["requested-attributes"]].concat());

    let printer = Printer::read(&laser()).unwrap();
    let way = printer.way(Colours::Rgb).unwrap();
    let long = "è".repeat(200);
    let ticket = Ticket { title: &long, way: &way, paper: Paper::A4, copies: 2, both_sides: true };
    let print = asker.print(&printer, &ticket);
    assert_eq!((print.code, print.number), (0x0002, 2));
    assert_eq!(names(&print.groups[0]), [&front[..], &["job-name", "document-format"]].concat());
    // 127 letters of two bytes are what 255 have room for.
    assert_eq!(print.text(1, "job-name"), Some(&long[..254]));
    assert_eq!(print.text(1, "document-format"), Some("image/pwg-raster"));
    let wanted: [(&str, &[Value]); 4] = [
        ("copies", &[Value::Integer(2)]),
        ("media", &[Value::keyword("iso_a4_210x297mm")]),
        ("sides", &[Value::keyword("two-sided-long-edge")]),
        ("print-color-mode", &[Value::keyword("monochrome")]),
    ];
    assert_eq!(print.groups[1..], [group(2, &wanted)]);

    // To one that has said nothing about itself nothing is said.
    let silent = [("printer-state", &[Value::Enum(3)][..]), ("document-format-supported", &[text(kind::FORMAT, "application/pdf")])];
    let silent = Printer::read(&answer(vec![group(4, &silent)])).unwrap();
    let way = silent.way(Colours::Grey).unwrap();
    let print = asker.print(&silent, &Ticket { title: "a.txt", way: &way, paper: Paper::A5, copies: 9, both_sides: false });
    assert_eq!(print.groups[1..], [group(2, &[])]);

    asker.speak_older();
    for (message, code) in [(asker.job(147), 0x0009), (asker.cancel(147), 0x0008)] {
        assert_eq!((message.version, message.code, message.number(1, "job-id")), ((1, 1), code, Some(147)));
        assert_eq!(names(&message.groups[0])[2..4], ["printer-uri", "job-id"]);
    }
}

#[test]
fn a_job_is_followed_to_its_end() {
    let job = |attributes: &[(&str, &[Value])]| Job::read(&answer(vec![group(1, &[]), group(2, attributes)]));
    let states = [3, 4, 5, 6, 7, 8, 9].map(|state| job(&[("job-id", &[Value::Integer(1)]), ("job-state", &[Value::Enum(state)])]).unwrap().state);
    use JobState::*;
    assert_eq!(states, [Waiting, Waiting, Printing, Stopped, Cancelled, Failed, Printed]);
    assert_eq!(states.map(JobState::is_over), [false, false, false, false, true, true, true]);
    let printing = [
        ("job-state", &[Value::Enum(5)][..]),
        ("job-id", &[Value::Integer(9)]),
        ("job-state-reasons", &[Value::keyword("job-printing")]),
        ("job-impressions-completed", &[Value::Integer(2)]),
    ];
    assert_eq!(job(&printing), Ok(Job { number: 9, state: Printing, reasons: vec!["job-printing".into()], pages: Some(2) }));
    assert_eq!(job(&printing[..1]), Err(PrintError::CONTRADICTS));
    assert_eq!(job(&[("job-id", &[Value::Integer(1)]), ("job-state", &[Value::Enum(10)])]), Err(PrintError::CONTRADICTS));
}

#[test]
fn a_refusal_has_words() {
    let refusals = [0x0401, 0x0403, 0x0406, 0x0407, 0x040A, 0x0503, 0x0506, 0x0507].map(|code| {
        let refusal = Refusal::read(&Message { code, ..answer(vec![]) }).unwrap_err();
        assert!(!refusal.to_string().is_empty());
        refusal
    });
    use Refusal::*;
    assert_eq!(refusals, [SignIn, SignIn, NotFound, NotFound, Format, Version, Closed, Busy]);
}
