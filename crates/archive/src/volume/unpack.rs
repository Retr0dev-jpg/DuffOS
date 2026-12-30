//! Unpacking an archive into a folder of the volume.
//!
//! The accents of a name are put together ([`crate::names`]). If something in the folder
//! has the very name that the archive has, that is what it is about: whoever unpacks is
//! asked about it, as always. If something there only looks the same, nobody is asked, and
//! nothing is replaced: what is unpacked gets a number. The window of an archive does it in
//! another way with the copies it has made itself ([`Watch::looks_the_same`]).

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

use duffos_explorer::Files;
use duffos_fs::{FsError, VolumeInfo, path};
use duffos_net::time::Zone;

use super::contents::{rest_of, tops, way};
use super::{Answer, Contents, Done, Failure, File, Kind, Taken, Watch, Work, Written, facts, free_path};
use crate::names::{Names, folded, put_together, safe_name};
use crate::tar::{self, Source};
use crate::{ArchiveError, Bytes, Entry, Stop, gzip, zip};

/// What is to be unpacked, and where to.
#[derive(Clone, Copy, Debug)]
pub struct Unpacking<'a> {
    pub contents: &'a Contents,
    /// The numbers of the entries, the smaller ones first, or none for all of
    /// them.
    pub chosen: Option<&'a [usize]>,
    /// The folder of the archive the names are seen from: what lies at
    /// "photos/sea/1.jpg" lands at "sea/1.jpg" if this is "photos". Nothing at
    /// all for the top.
    pub from: &'a str,
    /// The folder on the volume. It is made if it is not there.
    pub into: &'a str,
    /// The volume, to compare the room on it with what is needed.
    pub volume: &'a VolumeInfo,
    pub zone: Zone,
}

/// Where the things of an archive go that are unpacked "here": into this folder
/// itself if everything is in one folder already or is one file, and else into
/// a new one that is called as the archive. So nobody has a hundred files
/// between their own.
pub fn folder_for(contents: &Contents, here: &str) -> String {
    let name = path::file_name(&contents.path).unwrap_or_default();
    if tops(contents, "").len() < 2 { String::from(here) } else { path::join(here, Kind::stem(name)) }
}

/// Hands the bytes of one file to whoever it is given.
type Extract<'a> = dyn FnMut(&mut dyn FnMut(&[u8]) -> Result<(), Stop>) -> Result<(), ArchiveError> + 'a;

/// What one entry becomes.
enum Plan {
    /// It is not one of the chosen.
    Not,
    /// It is written at this way from the folder. The other one is the same with the
    /// accents as the archive has them, if it has some that were put together.
    At(String, Option<String>),
    /// Its name cannot be used.
    Refused(ArchiveError),
}

/// Unpacks. What fails for one file is named in the answer, and the others are
/// unpacked; an error means that it ended there. Then what was unpacked until
/// then stays, but nothing that is not whole.
///
/// Before the first file is written it is known that everything has room and
/// that nothing lands in a folder of the system.
pub fn unpack(files: &mut dyn Files, unpacking: &Unpacking<'_>, watch: &mut dyn Watch) -> (Done, Result<(), Failure>) {
    let mut job = Job {
        work: &Work::new(files, watch),
        unpacking,
        folder: path::normalize(path::ROOT, unpacking.into),
        done: Done::default(),
        folders: BTreeMap::new(),
        written: BTreeSet::new(),
        behind: 0,
        total: 0,
    };
    let end = job.run();
    (job.done, end)
}

struct Job<'a, 'w> {
    work: &'a Work<'w>,
    unpacking: &'a Unpacking<'a>,
    /// The folder on the volume.
    folder: String,
    done: Done,
    /// Where the folders of the archive are on the volume, by their ways.
    folders: BTreeMap<String, String>,
    /// The files that were written, folded: they are not asked about.
    written: BTreeSet<String>,
    /// The bytes of the files that are done, and of all.
    behind: u64,
    total: u64,
}

/// The last name of a way, and what is in front of it.
fn last_of(way: &str) -> (&str, &str) {
    way.rsplit_once('/').unwrap_or(("", way))
}

/// The same of [`Plan::At`]'s other way, and no last name if nothing was put together in it.
fn last_apart(way: Option<&str>) -> (Option<&str>, Option<&str>) {
    let (front, name) = way.map(last_of).unzip();
    (front, name.filter(|name| put_together(name) != **name))
}

impl Job<'_, '_> {
    fn run(&mut self) -> Result<(), Failure> {
        let plans = self.plan()?;
        self.check(&plans)?;
        self.make_folder("", None)?;
        let contents = self.unpacking.contents;
        let mut file = File::open(self.work, &contents.path, false)?;
        if contents.kind == Kind::Zip {
            for (entry, plan) in contents.entries.iter().zip(plans) {
                self.one(entry, plan, &mut |out| zip::extract(&mut file, entry, out))?;
            }
            return Ok(());
        }
        match contents.kind {
            Kind::Tar => self.tar(&mut tar::Plain::new(&mut file), plans),
            Kind::TarGz => {
                let mut source = self.gzip(&mut file, u64::MAX)?;
                self.tar(&mut source, plans)
            }
            Kind::Zip | Kind::Gz => {
                let Some((entry, plan)) = contents.entries.iter().zip(plans).next() else { return Ok(()) };
                // It is known how long it is; if it is longer now, it is another.
                let mut source = self.gzip(&mut file, entry.size)?;
                let mut piece = alloc::vec![0; crate::PIECE_BYTES];
                self.one(entry, plan, &mut |out| {
                    loop {
                        match source.read(&mut piece)? {
                            0 => return Ok(()),
                            count => out(&piece[..count])?,
                        }
                    }
                })
            }
        }
    }

    fn gzip<'b>(&self, file: &'b mut dyn Bytes, limit: u64) -> Result<gzip::Reader<'b>, Failure> {
        gzip::Reader::open(file, limit).map_err(|error| self.work.failure(error))
    }

    /// Finds a name for everything that is to be unpacked.
    fn plan(&self) -> Result<Vec<Plan>, Failure> {
        let contents = self.unpacking.contents;
        let from = way(self.unpacking.from);
        let mut names = Names::new();
        let mut plans = Vec::with_capacity(contents.entries.len());
        let mut chosen = self.unpacking.chosen.map(|chosen| chosen.iter().copied().peekable());
        for (index, (entry, way)) in contents.entries.iter().zip(&contents.ways).enumerate() {
            if let Some(chosen) = &mut chosen
                && chosen.next_if_eq(&index).is_none()
            {
                plans.push(Plan::Not);
                continue;
            }
            let name = match way {
                Some(way) => match rest_of(way, &from) {
                    Some(rest) if !rest.is_empty() => rest,
                    _ => {
                        plans.push(Plan::Not);
                        continue;
                    }
                },
                // Whether it would be in this folder nobody can say, and whoever
                // has asked for the folder has seen that it is not.
                None if !from.is_empty() => {
                    plans.push(Plan::Not);
                    continue;
                }
                // The crate says what is wrong with it.
                None => &entry.name,
            };
            plans.push(match names.add(name, entry.is_dir) {
                Ok(here) => Plan::At(here, safe_name(name).ok().filter(|there| put_together(there) != *there)),
                Err(error @ ArchiveError::Name { .. }) => Plan::Refused(error),
                Err(error) => return Err(error.into()),
            });
        }
        Ok(plans)
    }

    /// Whether all of it may be written, and has room.
    fn check(&mut self, plans: &[Plan]) -> Result<(), Failure> {
        self.work.may_write(&self.folder)?;
        let cluster = u64::from(self.unpacking.volume.cluster_bytes).max(1);
        let mut needed = 0u64;
        for (entry, plan) in self.unpacking.contents.entries.iter().zip(plans) {
            let Plan::At(name, _) = plan else { continue };
            if self.folder == path::ROOT {
                self.work.may_write(&path::join(path::ROOT, name))?;
            }
            // A file takes whole clusters, and a folder takes one at least.
            let clusters = if entry.is_dir { 1 } else { entry.size.div_ceil(cluster) };
            needed = needed.saturating_add(clusters.saturating_mul(cluster));
            self.total = self.total.saturating_add(entry.size);
        }
        let free = self.unpacking.volume.free_bytes;
        if needed > free { Err(Failure::NoRoom { needed, free }) } else { Ok(()) }
    }

    fn tar(&mut self, source: &mut dyn Source, plans: Vec<Plan>) -> Result<(), Failure> {
        let mut reader = tar::Reader::new(source, self.unpacking.zone);
        let mut entries = self.unpacking.contents.entries.iter().zip(plans);
        loop {
            let found = reader.next_entry().map_err(|error| self.work.failure(error))?;
            let (entry, plan) = match (found, entries.next()) {
                (None, None) => return Ok(()),
                (Some(found), Some((entry, plan))) if found == *entry => (entry, plan),
                _ => return Err(ArchiveError::Damaged(duffos_lang::t!("it has changed since it was opened")).into()),
            };
            self.one(entry, plan, &mut |out| reader.extract(out))?;
        }
    }

    /// Does what is planned for one entry. An error that costs only this one is
    /// noted.
    fn one(
        &mut self,
        entry: &Entry,
        plan: Plan,
        extract: &mut Extract<'_>,
    ) -> Result<(), Failure> {
        let result = match plan {
            Plan::Not => return Ok(()),
            Plan::Refused(error) => Err(Failure::Archive(error)),
            Plan::At(name, apart) if entry.is_dir => self.make_folder(&name, apart.as_deref()).map(|_| self.done.folders += 1),
            Plan::At(name, apart) => self.file(entry, &name, apart.as_deref(), extract),
        };
        match result {
            Err(failure) if failure.is_the_end() => Err(failure),
            Err(failure) => {
                self.done.failed.push((entry.name.clone(), failure));
                Ok(())
            }
            Ok(()) => Ok(()),
        }
    }

    /// The folder on the volume for one of the archive, with those it lies in;
    /// for nothing, the one that is unpacked into. `apart` is as in [`Plan::At`].
    fn make_folder(&mut self, way: &str, apart: Option<&str>) -> Result<String, Failure> {
        if let Some(made) = self.folders.get(way) {
            return Ok(made.clone());
        }
        if way.is_empty() {
            let mut folder = String::from(path::ROOT);
            for part in path::components(&self.folder.clone()) {
                folder = self.folder_at(path::join(&folder, part), false)?;
            }
            self.folders.insert(String::new(), folder.clone());
            return Ok(folder);
        }
        let ((front, name), (front_apart, apart)) = (last_of(way), last_apart(apart));
        let folder = self.make_folder(front, front_apart)?;
        let made = match self.found_as(&folder, apart) {
            Some((found, true)) => found,
            _ => self.folder_at(path::join(&folder, name), true)?,
        };
        self.folders.insert(String::from(way), made.clone());
        Ok(made)
    }

    /// What is in a folder under the very name that the archive has, if that is another
    /// one than it gets here, and whether it is a folder.
    fn found_as(&self, folder: &str, apart: Option<&str>) -> Option<(String, bool)> {
        let path = path::join(folder, apart?);
        let found = self.work.with(|files| files.metadata(&path)).ok()?;
        Some((path, found.is_dir))
    }

    /// Makes a folder if there is none. One of the archive that finds a file in
    /// its place is called something else; for the folder that somebody has named
    /// that would not be what was asked for.
    fn folder_at(&self, wanted: String, or_another: bool) -> Result<String, Failure> {
        self.work.with(|files| match files.metadata(&wanted) {
            Ok(found) if found.is_dir => Ok(wanted),
            Ok(_) if or_another => {
                let free = free_path(files, &wanted)?;
                files.create_dir(&free)?;
                Ok(free)
            }
            Ok(_) => Err(FsError::NotAFolder.into()),
            Err(FsError::NotFound) => {
                files.create_dir(&wanted)?;
                Ok(wanted)
            }
            Err(error) => Err(error.into()),
        })
    }

    /// Whether what is at a path is the archive that is being unpacked. If it
    /// were replaced by a file out of itself, there would be neither. The path
    /// could be another one for the same file, so its name, length and date say
    /// it.
    fn is_the_archive(&self, there: &duffos_fs::Metadata) -> bool {
        let contents = self.unpacking.contents;
        let name = path::file_name(&contents.path).unwrap_or_default();
        folded(&there.name) == folded(name)
            && there.size == contents.size
            && self.work.with(|files| files.metadata(&contents.path)).is_ok_and(|archive| archive.modified == there.modified)
    }

    /// Unpacks a file. `apart` is as in [`Plan::At`].
    fn file(
        &mut self,
        entry: &Entry,
        way: &str,
        apart: Option<&str>,
        extract: &mut Extract<'_>,
    ) -> Result<(), Failure> {
        let ((front, name), (front_apart, apart)) = (last_of(way), last_apart(apart));
        let folder = self.make_folder(front, front_apart)?;
        let found = self.found_as(&folder, apart).map(|(path, _)| path);
        // What is at the name with the accents put together is something else then.
        let only_looks_so = found.is_none() && apart.is_some();
        let mut target = found.unwrap_or_else(|| path::join(&folder, name));
        self.work.tell(&entry.name, self.behind, self.total).map_err(|_| self.work.stopped())?;
        let mut replaces = false;
        match self.work.with(|files| files.metadata(&target)) {
            Err(FsError::NotFound) => {}
            Err(error) => return Err(error.into()),
            Ok(there) => {
                let nobody_asks = there.is_dir || self.written.contains(&folded(&target)) || self.is_the_archive(&there);
                let answer = if nobody_asks {
                    Answer::KeepBoth
                } else {
                    let taken = Taken { path: &target, there: facts(&there), new: (entry.size, entry.modified) };
                    let mut watch = self.work.watch.borrow_mut();
                    if only_looks_so { watch.looks_the_same(taken) } else { watch.taken(taken) }
                };
                match answer {
                    Answer::Replace => replaces = true,
                    Answer::Skip => {
                        self.done.skipped += 1;
                        self.behind += entry.size;
                        return Ok(());
                    }
                    Answer::KeepBoth => target = self.work.with(|files| free_path(files, &target))?,
                    Answer::Cancel => return Err(Failure::Cancelled),
                }
            }
        }
        // What is replaced stays until the new one is whole.
        let path = if replaces { self.work.with(|files| free_path(files, &target))? } else { target.clone() };
        let mut written = Written::new(self.work, path);
        let mut done = 0;
        let result = extract(&mut |piece| {
            self.work.tell(&entry.name, self.behind + done, self.total)?;
            done += piece.len() as u64;
            written.write(piece)
        });
        let mut result = result.and_then(|()| Ok(written.finish()?));
        if result.is_ok() && replaces {
            result = self.work.with(|files| files.replace(&written.path, &target)).map_err(|error| self.work.stop(error).into());
        }
        self.behind += entry.size;
        if let Err(error) = result {
            let failure = self.work.failure(error);
            written.give_up();
            return Err(failure);
        }
        self.written.insert(folded(&target));
        self.done.files += 1;
        self.done.bytes += entry.size;
        Ok(())
    }
}
