//! What a check has found, for whoever has a volume and does not know which file system it
//! has ([`FileSystem::inspect`](crate::FileSystem::inspect)).

use crate::duff::DuffReport;
use crate::fat32::CheckReport;

/// What a check of a volume has found, and what was done about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Findings {
    /// On FAT32 a check puts in order what a power cut leaves, which costs nobody
    /// anything. Real damage is only found.
    Fat32(CheckReport),
    Duff {
        report: DuffReport,
        /// Whether what the report is about was done, or would only have to be.
        is_repaired: bool,
    },
}

impl Findings {
    /// Whether something is wrong with the volume now.
    pub fn is_damaged(&self) -> bool {
        match self {
            Findings::Fat32(report) => report.damage.is_some(),
            Findings::Duff { report, is_repaired } => report.damage.is_some() && !is_repaired,
        }
    }
}
