//! The list somebody can choose from, in the language of the user.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_boot::manager::{Notice, Question, Refusal, Row};
use duffos_boot::sector::SECTOR_BYTES;
use duffos_boot::settings::StartSettings;
use duffos_bootui::choices::{self, Choice};
use duffos_bootui::console::FirmwareConsole;
use duffos_bootui::files;
use duffos_bootui::menu::{self, Answer, Entry, Frame};
use duffos_bootui::notices;
use duffos_bootui::words::Words;
use duffos_lang::fill;
use duffos_registry::TextSearch;
use duffos_registry::system::LANGUAGE_IN_FILE;
use uefi::{CStr16, Handle, cstr16};

/// The copy of the settings that a start has to know, beside this program. What is in it
/// is in [`duffos_boot::settings`].
const SETTINGS: &CStr16 = cstr16!("\\DUFFOS\\SETTINGS.TXT");
/// The file of the registry with the settings of the system, on the volume of the
/// system. The firmware can read it if that volume is FAT32.
const REGISTRY: &CStr16 = cstr16!("\\System\\Registry\\system.txt");

/// Shows lists.
pub struct List {
    /// The volume this program was started from.
    own_volume: Handle,
    /// Looked for when something is shown for the first time: at nearly every start
    /// nothing is.
    words: Option<Words>,
}

impl List {
    pub fn new(own_volume: Handle) -> Self {
        Self { own_volume, words: None }
    }

    /// Shows a list until something is chosen. `None` if nobody is there, or no console
    /// to show it on.
    pub fn show(&mut self, question: &Question<'_>) -> Option<usize> {
        let words = *self.words.get_or_insert_with(|| words_of_user(self.own_volume));
        let mut title = String::from("DuffOS");
        if let Some(version) = question.version {
            title.push(' ');
            title.push_str(version);
        }
        let notice = question.notice.map(|notice| in_words(notice, words)).unwrap_or_default();
        let names: Vec<String> = question.rows.iter().map(beside).collect();
        let entries: Vec<Entry<'_>> = question.rows.iter().zip(&names).map(|(row, beside)| entry(row, beside, words)).collect();
        let frame = Frame {
            title: &title,
            notice: &notice,
            marked: question.marked,
            seconds: question.seconds.map(u32::from),
            words,
        };
        match menu::choose(&mut FirmwareConsole::open()?, frame, &entries) {
            Answer::Chosen(index) => Some(index),
            Answer::NobodyThere => None,
        }
    }
}

/// What stands beside the name of a row: something that only this computer knows.
fn beside(row: &Row) -> String {
    match row {
        Row::Before(version) | Row::Version(version) => version.clone(),
        Row::Others(names) => names.join(", "),
        Row::Start | Row::Safe | Row::Recovery | Row::Settings | Row::TurnOff | Row::System(_) | Row::Back => String::new(),
    }
}

fn entry<'a>(row: &'a Row, beside: &'a str, words: Words) -> Entry<'a> {
    match row {
        Row::Start => Choice::Start.entry(words),
        Row::Safe => Choice::Safe.entry(words),
        Row::Recovery => Choice::Recovery.entry(words),
        Row::Before(_) => Entry { name: words.say(choices::BEFORE), about: beside },
        Row::Version(_) => Entry { name: words.say(choices::VERSION), about: beside },
        Row::Others(_) => Entry { name: words.say(choices::OTHERS), about: beside },
        Row::Settings => Choice::Firmware.entry(words),
        Row::TurnOff => Choice::TurnOff.entry(words),
        Row::Back => Entry { name: words.say(choices::BACK), about: beside },
        Row::System(name) => Entry { name, about: beside },
    }
}

fn in_words(notice: &Notice, words: Words) -> String {
    let of_version = |text, version: &str| fill(words.say(text), &[("version", &version)]);
    match notice {
        Notice::Unfinished(starts) => fill(words.say(notices::UNFINISHED), &[("count", starts)]),
        Notice::NoRecord => words.say(notices::NO_RECORD).to_string(),
        Notice::CannotStart(version) => of_version(notices::CANNOT_START, version),
        Notice::Refused(version, Refusal::Signature) => of_version(notices::NOT_SIGNED, version),
        Notice::Refused(version, Refusal::Other(why)) => {
            fill(words.say(notices::REFUSED), &[("version", version), ("why", why)])
        }
        Notice::CameBack(version) => of_version(notices::CAME_BACK, version),
        Notice::NotTried(version) => of_version(notices::NOT_TRIED, version),
        Notice::NoVersion => words.say(notices::NO_VERSION).to_string(),
        Notice::NoSettings => words.say(notices::NO_SETTINGS).to_string(),
        Notice::NoOther => words.say(notices::NO_OTHER).to_string(),
    }
}

/// The language the user has chosen: from the copy for the start, or where there is none
/// that can be used from the volume of the system beside this one. If nobody can say, the
/// list is in English. The kernel writes into its log what is wrong with the copy, and
/// puts it right.
fn words_of_user(own_volume: Handle) -> Words {
    // A byte more than there can be is enough to see that it is something else.
    let mut bytes = [0; SECTOR_BYTES + 1];
    if let Ok(Some(length)) = files::read_beginning(own_volume, SETTINGS, &mut bytes)
        && let Ok(settings) = StartSettings::parse(&bytes[..length])
    {
        return Words::of(settings.language.tag());
    }
    for volume in files::volumes_beside(own_volume) {
        let mut search = TextSearch::new(LANGUAGE_IN_FILE);
        let read = files::read_pieces(volume, REGISTRY, duffos_registry::MAX_FILE_BYTES, &mut |piece| search.push(piece));
        if read == Ok(true) {
            return Words::of(search.finish().unwrap_or_default());
        }
    }
    Words::of("")
}
