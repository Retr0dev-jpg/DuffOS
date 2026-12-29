//! The report that a repair leaves on the volume, for whoever uses the computer: which
//! files are damaged, what is somewhere else now, and what can be done about it.
//!
//! On FAT32 it is written before the first change is made ([`fat32::Repair`](crate::fat32::Repair)),
//! and says what is true after the last one. On DuffFS it is a file like others, that is
//! written when the volume is in order ([`duff::leave_report`](crate::duff::leave_report)).

use alloc::string::String;

use duffos_lang::{fill, t};

use crate::duff::Paths;

/// So many characters fit into a line of a window that nobody has made larger.
const WIDTH: usize = 72;

/// What there is to say of a repair.
pub(crate) struct Repaired<'a> {
    /// The first thing that was wrong, if there is anything to say about it.
    pub damage: Option<&'static str>,
    pub was_cut_off: bool,
    /// What has become of what, each with its heading.
    pub lists: &'a [(&'a Paths, &'static str)],
    /// What can be done now, for whoever has something in the folder with the report.
    pub advice: Option<&'static str>,
}

/// Writes the report. `when` says when the repair was made, and `tr` gives a text in the
/// language of the reader, as `when` is.
pub(crate) fn text<'t>(repaired: &Repaired<'_>, when: &str, tr: &dyn Fn(&'static str) -> &'t str) -> String {
    let mut report = String::new();
    let mut say = |text: &str| {
        let mut width = 0;
        for (index, word) in text.split(' ').enumerate() {
            let length = word.chars().count();
            // A path stays in one piece: it follows blanks at the start of its line.
            if width > 0 && width + 1 + length > WIDTH && !text.starts_with(' ') {
                report.push('\n');
                width = 0;
            } else if index > 0 {
                report.push(' ');
                width += 1;
            }
            report.push_str(word);
            width += length;
        }
        report.push('\n');
    };
    say(tr(t!("The disk was damaged, and DuffOS has repaired it.")));
    say("");
    say(when);
    if let Some(damage) = repaired.damage {
        say(&fill(tr(t!("What was found first: {damage}.")), &[("damage", &tr(damage))]));
    }
    if repaired.was_cut_off {
        say("");
        say(tr(t!(
            "An earlier repair was interrupted. If that one has found something, it is written in a report of its own."
        )));
    }
    for (paths, heading) in repaired.lists.iter().filter(|(paths, _)| paths.count > 0) {
        say("");
        say(tr(heading));
        for path in &paths.first {
            say(&fill("    {path}", &[("path", path)]));
        }
        let more = paths.count as usize - paths.first.len();
        if more > 0 {
            say(&fill(tr(t!("    and {count} more")), &[("count", &more)]));
        }
    }
    if let Some(advice) = repaired.advice {
        say("");
        say(tr(advice));
    }
    report
}
