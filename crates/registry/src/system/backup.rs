//! What is backed up, where to and how often. The program Backup writes and reads it, and the
//! desktop reads the disk, to start that program when it is plugged in; what the values mean is
//! in `duffos-backup`.
//!
//! What was chosen is a matter of each user ([`super::personal`]): a backup is one of his own files.
//! What has come of it is not, and has no value here: the last backup of the computer is none of
//! a user, and the other way round.

/// The top of the volume that the backups are on: `/`, or `/Volumes/STICK`.
pub const BACKUP_TARGET: &str = "system/backup/target";
/// How often one is made without being asked for: `never`, `day`, `week` or `month`.
pub const BACKUP_EVERY: &str = "system/backup/every";
/// The folders that are backed up, as a list. Without a value it is the home folder.
pub const BACKUP_FOLDERS: &str = "system/backup/folders";
/// What the computer is called among the backups, where that is not its name.
pub const BACKUP_NAME: &str = "system/backup/name";
/// What the backups of this computer are known by.
pub const BACKUP_ID: &str = "system/backup/id";
