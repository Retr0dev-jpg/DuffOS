//! The processors.

use super::Setting;
use crate::Value;

/// What the number of processors is called inside the branch `system`.
macro_rules! processors_in_branch {
    () => {
        "processors/use"
    };
}

/// How many processors are used from the next start on; 0 for all there are.
pub const PROCESSORS: &str = concat!("system/", processors_in_branch!());
/// The same key as the file of the branch has it, from below the branch on. The
/// processors are started long before there is a disk, so the kernel looks for it
/// there while the firmware can still read files.
pub const PROCESSORS_IN_FILE: &str = processors_in_branch!();

/// The number that the text of a value stands for; `None` if it is none.
pub fn parse_processors(text: &str) -> Option<u32> {
    text.parse().ok()
}

pub(super) const SETTINGS: &[Setting] = &[Setting {
    key: PROCESSORS,
    wanted: "a number of processors, or 0 for all of them",
    take: |value, settings| {
        settings.processors = match value {
            Value::Number(count) => u32::try_from(*count).ok()?,
            // The Registry Editor keeps what was a text a text.
            Value::Text(text) => parse_processors(text)?,
            _ => return None,
        };
        Some(())
    },
    give: |settings| Value::Number(settings.processors.into()),
}];

#[cfg(test)]
mod tests {
    use alloc::format;

    use super::*;
    use crate::TextSearch;
    use crate::system::tests::{Example, check};

    #[test]
    fn the_names_and_what_they_do() {
        check(
            SETTINGS,
            &[Example {
                key: "system/processors/use",
                value: "2",
                does: |settings| settings.processors = 2,
                wrong: "-1",
                told: "system/processors/use = -1 is not a number of processors, or 0 for all of them",
            }],
        );
    }

    #[test]
    fn the_key_in_the_file_is_the_key_without_its_branch() {
        assert_eq!(PROCESSORS, format!("system/{PROCESSORS_IN_FILE}"));
    }

    #[test]
    fn what_was_set_is_found_in_the_file_of_the_branch() {
        for (line, wanted) in [
            ("processors/use = 1", Some(1)),
            ("processors/use = \"4\"", Some(4)),
            ("processors/use = all", None),
            ("processors/used = 1", None),
        ] {
            let mut search = TextSearch::new(PROCESSORS_IN_FILE);
            search.push(format!("language = en\n{line}\ntaskbar/date = no\n").as_bytes());
            assert_eq!(search.finish().and_then(parse_processors), wanted, "{line}");
        }
    }
}
