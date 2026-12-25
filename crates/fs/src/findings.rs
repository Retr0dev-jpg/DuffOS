//! What a check has found, for whoever has a volume and does not know which file system it
//! has ([`FileSystem::inspect`](crate::FileSystem::inspect)).

use crate::FsError;
use crate::duff::DuffReport;
use crate::fat32::{CheckReport, Repair};

/// What a check of a volume has found, and what was done about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Findings {
    /// A FAT32 volume that is in order. A check has put away what a power cut leaves,
    /// which costs nobody anything.
    Fat32(CheckReport),
    /// A FAT32 volume on which the check has found damage.
    DamagedFat32 {
        /// The first thing that was found.
        damage: &'static str,
        report: CheckReport,
        /// What a repair has done about it, or would do, or why there can be none.
        repair: Result<Repair, FsError>,
        /// Whether that was done.
        is_repaired: bool,
    },
    Duff {
        report: DuffReport,
        /// Whether what the report is about was done, or would only have to be.
        is_repaired: bool,
    },
}

impl Findings {
    /// Whether something was wrong with the volume, also if it is in order again.
    pub fn was_damaged(&self) -> bool {
        match self {
            Findings::Fat32(report) => report.rescue.is_some(),
            Findings::DamagedFat32 { .. } => true,
            Findings::Duff { report, .. } => report.damage.is_some(),
        }
    }

    /// Whether something is wrong with the volume now.
    pub fn is_damaged(&self) -> bool {
        match self {
            Findings::Fat32(_) => false,
            Findings::DamagedFat32 { is_repaired, .. } => !is_repaired,
            Findings::Duff { report, is_repaired } => report.damage.is_some() && !is_repaired,
        }
    }
}
