//! The volumes, as the commands about them see them: `disks`, `eject`, `check` and `sync`.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::name::names_equal;
use duffos_fs::path;
use duffos_fs::probe::Content;
use duffos_lang::{Word, t};

use crate::Shell;
use crate::options::{Told, failed};
use crate::output::Output;

/// A volume, or a part of a disk that could be one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Volume {
    /// The number that [`crate::Env`] knows it by.
    pub id: u32,
    pub name: String,
    /// The folder that its files are in, if it is open.
    pub path: Option<String>,
    pub content: Content,
    /// The room for files on it, or if it is not open the size of its place on the disk.
    pub total_bytes: u64,
    /// Zero if it is not open.
    pub free_bytes: u64,
    /// Its disk may be taken out once it is closed.
    pub is_removable: bool,
    pub is_read_only: bool,
    pub is_damaged: bool,
    /// Nothing can be written to its disk.
    pub is_write_protected: bool,
    /// The computer starts from it, or another system keeps it for itself.
    pub is_system: bool,
    /// How far a check of it is, in thousandths, while there is one.
    pub progress: Option<u32>,
}

impl Volume {
    /// Whether it is of a kind that can be opened, or open already.
    pub(crate) fn can_be_opened(&self) -> bool {
        let is_known = matches!(self.content, Content::Fat32 | Content::Duff | Content::Encrypted);
        self.path.is_some() || !self.is_system && is_known
    }
}

/// The volumes there are. If nobody can say, that has been told.
pub(crate) fn all(output: &mut Output<'_>) -> Result<Vec<Volume>, Told> {
    output.env().volumes().map_err(|error| {
        output.failure(&error);
        Told
    })
}

/// The volume that `word` means: its name, or a path that leads to it.
pub(crate) fn called(shell: &Shell, word: &str, output: &mut Output<'_>) -> Result<Volume, Told> {
    let volumes = all(output)?;
    let typed = shell.resolve(word).ok();
    let is_it = |volume: &&Volume| {
        names_equal(&volume.name, word)
            || typed.as_deref().zip(volume.path.as_deref()).is_some_and(|(typed, path)| is_same_path(typed, path))
    };
    volumes.iter().find(is_it).cloned().ok_or_else(|| failed(output, word, &Word(t!("there is no such volume"))))
}

/// Whether two paths are the same but for capital and small letters.
fn is_same_path(one: &str, other: &str) -> bool {
    let (mut one, mut other) = (path::components(one), path::components(other));
    loop {
        match (one.next(), other.next()) {
            (None, None) => return true,
            (Some(one), Some(other)) if names_equal(one, other) => {}
            _ => return false,
        }
    }
}
