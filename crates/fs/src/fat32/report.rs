//! The report that a repair leaves on the volume, for whoever uses the computer: which
//! files are damaged, what is somewhere else now, and what can be done about it.
//!
//! It is written before the first change is made ([`repair`](super::repair)), and says what
//! is true after the last one.

use alloc::string::String;

use duffos_lang::{fill, t};

use super::Repair;
use super::check::NOT_FINISHED;
use crate::duff::Paths;

/// So many characters fit into a line of a window that nobody has made larger.
const WIDTH: usize = 72;

/// Writes the report. `when` says when the repair was made, and `tr` gives a text in the
/// language of the reader, as `when` is.
pub fn report_text<'a>(repair: &Repair, when: &str, tr: &dyn Fn(&'static str) -> &'a str) -> String {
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
    if let Some(damage) = repair.damage.filter(|damage| *damage != NOT_FINISHED) {
        say(&fill(tr(t!("What was found first: {damage}.")), &[("damage", &tr(damage))]));
    }
    if repair.was_cut_off {
        say("");
        say(tr(t!(
            "An earlier repair was interrupted. If that one has found something, it is written in a report of its own."
        )));
    }
    let lists: [(&Paths, &'static str); 5] = [
        (&repair.shortened, t!("These files have lost their end, or everything that was in them:")),
        (&repair.lost, t!("Something that was in these folders is not in them any more:")),
        (
            &repair.copied,
            t!(
                "Each of these files had a part in common with another one. Both have it now, and in one of them it is wrong:"
            ),
        ),
        (&repair.recovered, t!("This has lost its name and its folder. It is here now:")),
        (&repair.renamed, t!("These had a name that cannot be used, or that something else has. This is the new one:")),
    ];
    for (paths, heading) in lists.into_iter().filter(|(paths, _)| paths.count > 0) {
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
    if repair.recovered.count > 0 {
        say("");
        say(tr(t!(
            "Open what is in this folder. What you still need can go back to its place and get its old name; the rest can be deleted."
        )));
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(names: &[&str], count: u32) -> Paths {
        Paths { first: names.iter().map(|name| String::from(*name)).collect(), count }
    }

    #[test]
    fn a_report_says_what_became_of_what() {
        let repair = Repair {
            damage: Some("two chains share a cluster"),
            shortened: paths(&["/Home/a.txt", "/Home/b.txt"], 7),
            recovered: paths(&["/Recovered/part-0001.bin"], 1),
            ..Repair::default()
        };
        let expected = "The disk was damaged, and DuffOS has repaired it.\n\n6 May 2026, 12:50\n\
            What was found first: two chains share a cluster.\n\n\
            These files have lost their end, or everything that was in them:\n    /Home/a.txt\n    /Home/b.txt\n    and 5 more\n\n\
            This has lost its name and its folder. It is here now:\n    /Recovered/part-0001.bin\n\n\
            Open what is in this folder. What you still need can go back to its\nplace and get its old name; the rest can be deleted.\n";
        assert_eq!(report_text(&repair, "6 May 2026, 12:50", &|text| text), expected);
    }

    #[test]
    fn a_path_stays_in_one_piece() {
        let path = "/Home/a folder with a long name/another one with a long name/a file with a long name.txt";
        let repair = Repair { shortened: paths(&[path], 1), ..Repair::default() };
        assert!(report_text(&repair, "", &|text| text).lines().any(|line| line == format!("    {path}")));
    }

    #[test]
    fn it_is_in_the_language_of_the_reader() {
        let tr = |text: &'static str| match text {
            "The disk was damaged, and DuffOS has repaired it." => "Il disco era danneggiato e DuffOS l'ha riparato.",
            "What was found first: {damage}." => "La prima cosa trovata: {damage}.",
            "a folder that is gone" => "una cartella che non c'è più",
            text => text,
        };
        let repair = Repair { damage: Some("a folder that is gone"), ..Repair::default() };
        let said = report_text(&repair, "6 maggio 2026", &tr);
        assert_eq!(
            said,
            "Il disco era danneggiato e DuffOS l'ha riparato.\n\n6 maggio 2026\nLa prima cosa trovata: una cartella che non c'è più.\n"
        );
        let mut repair = Repair { damage: Some(NOT_FINISHED), was_cut_off: true, ..Repair::default() };
        let said = report_text(&repair, "", &tr);
        assert!(said.contains("An earlier repair was interrupted.") && !said.contains(NOT_FINISHED));
        assert!(said.lines().all(|line| line.chars().count() <= WIDTH), "{said}");
        repair.damage = Some("folder is too large");
        let said = report_text(&repair, "", &tr);
        assert!(said.contains("An earlier repair was interrupted.") && said.contains("folder is too large"));
    }
}
