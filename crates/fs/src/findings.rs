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
    /// How many files and folders there are on the volume.
    pub fn files_and_folders(&self) -> (u32, u32) {
        match self {
            Findings::Fat32(report) => (report.files, report.folders),
            Findings::Duff { report, .. } => (report.files, report.folders),
        }
    }

    /// The first thing that was found to be wrong, if anything was.
    pub fn damage(&self) -> Option<&'static str> {
        match self {
            Findings::Fat32(report) => report.damage,
            Findings::Duff { report, .. } => report.damage,
        }
    }

    /// Whether something is wrong with the volume now.
    pub fn is_damaged(&self) -> bool {
        match self {
            Findings::Fat32(report) => report.damage.is_some(),
            Findings::Duff { report, is_repaired } => report.damage.is_some() && !is_repaired,
        }
    }
}
