//! What a program needs: the value of a line `needs`.

use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;

use duffos_lang::t;
use duffos_pack::{compare_versions, is_id, is_version};

/// Stands for DuffOS itself in a need. No program can have this id in a
/// catalogue.
pub const SYSTEM: &str = "system";
/// The most things a program may need by itself.
pub const MAX_NEEDS: usize = 32;

/// Something that has to be there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Need {
    /// The id of a program, or [`SYSTEM`].
    pub id: String,
    /// The first version that will do. Without one, each will.
    pub at_least: Option<String>,
}

impl Need {
    /// Whether this version will do.
    pub fn is_met_by(&self, version: &str) -> bool {
        self.at_least
            .as_ref()
            .is_none_or(|at_least| compare_versions(version, at_least) != Ordering::Less)
    }

    /// Reads what stands behind `needs =`: ids with commas between them, each
    /// with `>=` and a version if not every version will do. The error says what
    /// is wrong with it.
    pub fn list(text: &str) -> Result<Vec<Self>, &'static str> {
        let mut needs: Vec<Self> = Vec::new();
        if text.trim().is_empty() {
            return Ok(needs);
        }
        for part in text.split(',') {
            let (id, at_least) = match part.split_once(">=") {
                Some((id, version)) => (id.trim(), Some(version.trim())),
                None => (part.trim(), None),
            };
            if !is_id(id) || at_least.is_some_and(|version| !is_version(version)) {
                return Err(t!("what it needs is not a list like \"dictionary >= 1.0, system >= 0.8.0\""));
            }
            // Which of the two would count?
            if needs.iter().any(|need| need.id == id) {
                return Err(t!("it needs the same thing twice"));
            }
            if needs.len() == MAX_NEEDS {
                return Err(t!("it needs too many things"));
            }
            needs.push(Self { id: id.into(), at_least: at_least.map(String::from) });
        }
        Ok(needs)
    }
}
