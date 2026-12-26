use std::string::ToString;
use std::vec::Vec;

use super::*;

fn words(asks: Asks) -> Vec<&'static str> {
    asks.words().map(Word::name).collect()
}

#[test]
fn every_word_is_read_as_it_is_written() {
    for word in WORDS {
        let asks = Asks::parse(word.name()).unwrap();
        assert_eq!(asks, Asks::of(&[word]));
        assert_eq!(asks, Asks::read(word.name()));
        assert_eq!(asks.to_string(), word.name());
        assert_eq!(words(asks), [word.name()]);
        assert!(asks.has(word) && !asks.is_empty());
        assert!(word.refusal().starts_with("it has no permission to "), "{word:?}");
    }
    // No two words are the same thing, except that `files` holds the others
    // about files.
    for (word, other) in WORDS.iter().flat_map(|word| WORDS.map(|other| (*word, other))) {
        let holds = word == Word::Files && matches!(other, Word::FilesRead | Word::Documents | Word::Pictures);
        assert_eq!(Asks::of(&[word]).has(other), word == other || holds, "{word:?} and {other:?}");
    }
}

#[test]
fn a_line_has_words_between_commas() {
    let asks = Asks::parse(" network ,documents,, network").unwrap();
    assert_eq!(asks.to_string(), "documents, network");
    // Whoever may change everything need not be told that he may read it.
    assert_eq!(Asks::parse("pictures, files, files-read, camera").unwrap().to_string(), "files, camera");
    for nothing in ["", "  ", "nothing", "none", " nothing ", ","] {
        assert_eq!(Asks::parse(nothing), Ok(Asks::NONE), "{nothing:?}");
        assert_eq!(Asks::read(nothing), Asks::NONE, "{nothing:?}");
    }
    assert_eq!(Asks::NONE.to_string(), "none");
}

#[test]
fn a_word_nobody_knows_gives_nothing() {
    for word in ["Network", "net work", "networks", "file", "nothing at all", "*", "all"] {
        assert_eq!(Asks::parse(word), Err(BadWord::Unknown(word)));
        assert_eq!(Asks::read(word), Asks::NONE, "{word}");
    }
    for word in RESERVED {
        assert_eq!(Asks::parse(word), Err(BadWord::Reserved(word)));
        assert_eq!(Asks::read(word), Asks::NONE);
    }
    // The others on the line count, for a program that a later version of the
    // kit has built; and "nothing" beside something is a word like any other.
    assert_eq!(Asks::read("network, telepathy, printer").to_string(), "network, printer");
    assert_eq!(Asks::read("nothing, network"), Asks::of(&[Word::Network]));
    assert_eq!(
        Asks::parse("network, telepathy").unwrap_err().to_string(),
        "\"telepathy\" is no permission; there are files, files-read, documents, pictures, network, network-listen, \
         programs, printer, camera, usb, microphone"
    );
    assert!(Asks::parse("location").unwrap_err().to_string().starts_with("\"location\" cannot be asked for yet"));
}

#[test]
fn what_is_new_in_a_program_is_told() {
    let had = Asks::parse("network, documents").unwrap();
    assert!(Asks::parse("documents, network").unwrap().beyond(had).is_empty());
    assert_eq!(words(Asks::parse("documents, camera").unwrap().beyond(had)), ["camera"]);
    // From some files to all of them is new. From all to some is not.
    assert_eq!(words(Asks::parse("files").unwrap().beyond(had)), ["files"]);
    assert!(had.beyond(Asks::parse("files, network").unwrap()).is_empty());
}

#[test]
fn a_program_gets_what_it_asks_for_and_what_it_was_given() {
    let network = Asks::of(&[Word::Network]);
    let both = Asks::read("network, documents");
    let said = |about, may| Some(Answered { about: Asks::read(about), may: Asks::read(may) });
    // Not asked yet: nothing, and all of it can be asked for.
    let rights = Rights::of_other(both, None);
    assert_eq!(rights, Rights { system: false, may: Asks::NONE, unasked: both });
    // The user said yes to a part, or no.
    let rights = Rights::of_other(both, said("network, documents", "network"));
    assert_eq!(rights, Rights { system: false, may: network, unasked: Asks::NONE });
    let rights = Rights::of_other(network, said("network", "none"));
    assert_eq!(rights, Rights { system: false, may: Asks::NONE, unasked: Asks::NONE });
    // An answer with more than is asked for gives no more.
    let rights = Rights::of_other(network, said("files, network, camera", "files, network, camera"));
    assert_eq!((rights.may, rights.unasked), (network, Asks::NONE));
    let rights = Rights::of_other(Asks::of_note(Some("nothing")), said("files", "files"));
    assert_eq!((rights.may, rights.unasked), (Asks::NONE, Asks::NONE));
    // A later version of it asks for more: the user is asked about what is new.
    let rights = Rights::of_other(Asks::read("network, files"), said("network, documents", "documents"));
    assert_eq!(rights.may.to_string(), "documents");
    assert_eq!(rights.unasked.to_string(), "files");
    // A program from before there were permissions asks for what programs could
    // do then.
    let rights = Rights::of_other(Asks::of_note(None), None);
    assert_eq!(rights.unasked.to_string(), "files, network, network-listen, programs");
}

#[test]
fn of_two_answers_no_is_the_one_that_holds() {
    let said = |about, may| Answered { about: Asks::read(about), may: Asks::read(may) };
    let text = |answered: Answered| (answered.about.to_string(), answered.may.to_string());
    for (own, common, about, may) in [
        ("network", "network", "network", "none"),
        ("none", "network", "network", "none"),
    ] {
        let both = said("network", own).and(said("network", common));
        assert_eq!(both, said("network", common).and(said("network", own)));
        let is_yes = own == common;
        assert_eq!(text(both), (about.into(), if is_yes { "network".into() } else { may.into() }));
    }
    // What only one of them is about is as that one says.
    let both = said("network, camera", "network").and(said("documents", "documents"));
    assert_eq!(text(both), ("documents, network, camera".into(), "documents, network".into()));
    // Some of all files are allowed, and one folder of these is refused by the other.
    let both = said("files", "documents, pictures").and(said("documents", "none"));
    assert_eq!(text(both), ("files".into(), "pictures".into()));
    // Who has refused that folder has not allowed all files, whoever says yes to those: a program that could change
    // all files could change it as well.
    let both = said("documents", "none").and(said("files, network", "files, network"));
    assert_eq!(text(both), ("files, network".into(), "files-read, pictures, network".into()));
    assert!(said("documents", "none").refuses(Word::Files) && !said("documents", "none").refuses(Word::FilesRead));
    assert!(!said("files", "files").refuses(Word::Documents));
    // The next answer of the same user is about what is new, and takes nothing back.
    let later = said("documents", "documents").then(said("files", "none"));
    assert_eq!(text(later), ("files".into(), "documents".into()));
    let later = said("network", "none").then(said("camera", "camera"));
    assert_eq!(text(later), ("network, camera".into(), "camera".into()));
}

#[test]
fn a_refusal_says_which_word_it_was() {
    for word in WORDS {
        let found = Word::refused_with(word.refusal()).unwrap();
        let is_one_of_reading = matches!(word, Word::Documents | Word::Pictures);
        assert_eq!(found, if is_one_of_reading { Word::FilesRead } else { word });
    }
    assert_eq!(Word::refused_with("it belongs to another user"), None);
}

#[test]
fn a_program_of_the_system_can_limit_itself() {
    let free = Rights { system: true, may: Asks::NONE, unasked: Asks::NONE };
    for note in [None, Some("nothing"), Some(""), Some(" , ")] {
        assert_eq!(Rights::of_system(note), free, "{note:?}");
    }
    let rights = Rights::of_system(Some("network"));
    assert_eq!(rights, Rights { system: false, may: Asks::of(&[Word::Network]), unasked: Asks::NONE });
    // A word from a later version, or a wrong one, is no way to have no limit.
    for note in ["location", "netwrok", "nothing at all"] {
        assert_eq!(Rights::of_system(Some(note)), Rights { system: false, ..free }, "{note}");
    }
}

#[test]
fn nobody_does_more_by_way_of_another_program() {
    let system = Rights::of_system(None);
    let held_to = |words| Rights { system: false, may: Asks::read(words), unasked: Asks::NONE };
    let (some, other) = (held_to("network"), held_to("network, camera"));
    let new = Rights::of_other(Asks::read("network, camera"), None);
    // The system gives everything on.
    for rights in [system, some, other, new] {
        assert_eq!(rights.under(system), rights);
    }
    // A program of the system is one like its starter.
    assert_eq!(system.under(some), Rights { system: false, may: Asks::read("network"), unasked: Asks::NONE });
    assert_eq!(system.under(new), Rights { system: false, may: Asks::NONE, unasked: Asks::NONE });
    // Of another one, only what both may do; and it is not asked for more.
    assert_eq!(other.under(some).may, Asks::read("network"));
    assert_eq!(new.under(some), Rights { system: false, may: Asks::NONE, unasked: Asks::read("network") });
    assert_eq!(some.under(new).may, Asks::NONE);
    // A chain has the rights of its weakest member.
    assert_eq!(system.under(other).under(some).may, Asks::read("network"));
}
