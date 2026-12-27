//! Making an archive of files and folders of the volume, and adding to one.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::Cell;

use duffos_explorer::{Files, names};
use duffos_fs::{FsError, Listing, Metadata, Timestamp, path};
use duffos_net::time::Zone;

use super::contents::rest_of;
use super::{Answer, Contents, Done, Failure, File, Kind, Taken, Watch, Work, Written, free_path};
use crate::names::folded;
use crate::tar::{self, Source};
use crate::{ArchiveError, Stop, gzip, zip};

/// So many bytes of a file are read to be packed in one go.
const PIECE_BYTES: usize = 256 * 1024;

/// A thing of the volume that goes into the archive.
struct Thing {
    path: String,
    /// What it is called in the archive.
    name: String,
    is_dir: bool,
    size: u64,
    modified: Option<Timestamp>,
}

/// Packs these files and folders, with everything in the folders, into the
/// archive at `archive`, whose name says of what kind it is. If there is one,
/// they are added to it: into its folder `folder`, or at its top if that is
/// empty.
///
/// The archive is made beside its place and put there at the end. So nothing
/// has changed if the answer is an error, and what is in an archive that is
/// there is not packed anew. A file that cannot be read is left out and named in
/// the answer, unless that shows in the middle of a tar.
pub fn pack(
    files: &mut dyn Files,
    archive: &str,
    folder: &str,
    things: &[String],
    zone: Zone,
    watch: &mut dyn Watch,
) -> (Done, Result<(), Failure>) {
    let mut done = Done::default();
    let work = Work::new(files, watch);
    let end = pack_with(&work, &path::normalize(path::ROOT, archive), folder, things, zone, &mut done);
    if end.is_err() {
        // What was packed until then went away with the archive.
        done = Done { skipped: done.skipped, failed: done.failed, ..Done::default() };
    }
    (done, end)
}

fn pack_with(work: &Work<'_>, archive: &str, folder: &str, things: &[String], zone: Zone, done: &mut Done) -> Result<(), Failure> {
    let kind = Kind::of(archive).ok_or(Failure::NoKind)?;
    work.may_write(path::parent(archive))?;
    let there = match work.with(|files| files.metadata(archive)) {
        Ok(found) if found.is_dir => return Err(FsError::IsAFolder.into()),
        Ok(found) => Some(found),
        Err(FsError::NotFound) => None,
        Err(error) => return Err(error.into()),
    };
    let old = there.as_ref().map(|_| Contents::read_with(work, archive, zone)).transpose()?;
    if kind == Kind::Gz && old.is_some() {
        return Err(Failure::OneFile);
    }
    let things = gather(work, archive, folder, things, done)?;
    if kind == Kind::Gz && (things.len() != 1 || things[0].is_dir) {
        return Err(Failure::OneFile);
    }
    let Some((things, replaced)) = settle(work, old.as_ref(), things, done)? else {
        // Nothing is left to be added.
        return Ok(());
    };
    // The new archive is called as nothing is that is there.
    let part = work.with(|files| free_path(files, &alloc::format!("{archive}.part")))?;
    let mut written = Written::new(work, part);
    let total = things.iter().map(|thing| thing.size).sum::<u64>() + old.as_ref().map_or(0, |old| old.size);
    let mut packing = Packing { work, kind, things, old: old.as_ref().map(|old| (old, replaced)), zone, done, behind: 0, total };
    let result = match kind {
        Kind::Zip => packing.zip(&mut written),
        Kind::Tar => packing.tar(&mut |piece| written.write(piece)),
        Kind::TarGz => packing.tar_gz(&mut written),
        Kind::Gz => packing.gzip(&mut written),
    };
    let result = result.and_then(|()| written.finish().map_err(|_| work.stopped()));
    let result = result.and_then(|()| {
        work.with(|files| match &there {
            // What somebody else has added to it meanwhile would be lost.
            Some(there) if files.metadata(archive).as_ref() != Ok(there) => Err(Failure::Changed),
            Some(_) => Ok(files.replace(&written.path, archive)?),
            None => Ok(files.rename(&written.path, archive)?),
        })
    });
    if result.is_err() {
        written.give_up();
    }
    result
}

/// Finds everything that is to be packed, folders before what is in them. The
/// archive itself is not, if it lies in one of the folders.
fn gather(work: &Work<'_>, archive: &str, folder: &str, wanted: &[String], done: &mut Done) -> Result<Vec<Thing>, Failure> {
    let folder = folder.trim_matches('/');
    // The volume does not tell large letters from small ones.
    let own = folded(archive);
    let mut things = Vec::new();
    let mut tops: BTreeSet<String> = BTreeSet::new();
    for wanted in wanted {
        let wanted = path::normalize(path::ROOT, wanted);
        let found = work.with(|files| files.metadata(&wanted));
        let (found, name) = match (found, path::file_name(&wanted)) {
            (_, None) => return Err(FsError::RootFolder.into()),
            (Ok(found), Some(name)) => (found, name),
            (Err(error), Some(_)) => {
                note(done, &wanted, error.into())?;
                continue;
            }
        };
        if folded(&wanted) == own {
            continue;
        }
        // Two things of one name can come from two folders.
        let name = names::free(name, &mut |name| tops.contains(&folded(name)));
        tops.insert(folded(&name));
        let name = if folder.is_empty() { name } else { alloc::format!("{folder}/{name}") };
        let mut pending = Vec::from([(wanted, name, found)]);
        while let Some((path, name, found)) = pending.pop() {
            let Metadata { is_dir, size, modified, .. } = found;
            if is_dir {
                work.tell(&name, 0, 0).map_err(|_| work.stopped())?;
                match work.with(|files| files.list_readable(&path)) {
                    // The last one is the first that is taken out again.
                    Ok(Listing { entries: mut inside, missing }) => {
                        // What can be read of a folder is packed, and the folder is named.
                        if let Some(why) = missing {
                            note(done, &path, why.into())?;
                        }
                        inside.sort_by(|a, b| b.name.cmp(&a.name));
                        for found in inside {
                            let path = path::join(&path, &found.name);
                            if folded(&path) != own {
                                pending.push((path, alloc::format!("{name}/{}", found.name), found));
                            }
                        }
                    }
                    Err(error) => {
                        note(done, &path, error.into())?;
                        continue;
                    }
                }
            }
            things.push(Thing { path, name, is_dir, size, modified });
        }
    }
    Ok(things)
}

/// Keeps what is wrong with one thing that is to be packed, or gives it back if it ends
/// everything. A disk that cannot read one place of it may well read the others, and whoever
/// saves files from it wants those.
fn note(done: &mut Done, name: &str, failure: Failure) -> Result<(), Failure> {
    let is_of_one_place = matches!(&failure, Failure::Disk(error) if error.is_of_one_place());
    if failure.is_the_end() && !is_of_one_place {
        return Err(failure);
    }
    done.failed.push((String::from(name), failure));
    Ok(())
}

/// What becomes of the things whose names are taken in the archive: what is left
/// to be added, and the numbers of the entries that go. `None` if there is
/// nothing to be done any more.
type Settled = Option<(Vec<Thing>, Vec<usize>)>;

fn settle(work: &Work<'_>, old: Option<&Contents>, things: Vec<Thing>, done: &mut Done) -> Result<Settled, Failure> {
    let Some(old) = old else {
        return Ok((!things.is_empty()).then_some((things, Vec::new())));
    };
    // All by their folded ways: the files with the numbers of their entries, the
    // folders, and what is to be added.
    let mut there: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut folders: BTreeSet<String> = BTreeSet::new();
    for (index, way) in old.ways.iter().enumerate() {
        let Some(way) = way else { continue };
        if old.entries[index].is_dir {
            folders.insert(folded(way));
        } else {
            there.entry(folded(way)).or_default().push(index);
        }
        folders.extend(way.match_indices('/').map(|(at, _)| folded(&way[..at])));
    }
    let mut coming: BTreeSet<String> = things.iter().map(|thing| folded(&thing.name)).collect();
    let mut left = Vec::with_capacity(things.len());
    let mut replaced = Vec::new();
    // Folders that have got another name, because a file has theirs.
    let mut moved: Vec<(String, String)> = Vec::new();
    for mut thing in things {
        if let Some((from, to)) = moved.iter().find(|(from, _)| rest_of(&thing.name, from).is_some()) {
            thing.name = alloc::format!("{to}{}", &thing.name[from.len()..]);
        }
        let key = folded(&thing.name);
        let is_folder = folders.contains(&key);
        let files = there.get(&key);
        if thing.is_dir && is_folder {
            // What is in it is added to the one that is there.
            continue;
        }
        let answer = match files.and_then(|files| files.last()).map(|&index| &old.entries[index]) {
            None if is_folder => Answer::KeepBoth,
            None => {
                left.push(thing);
                continue;
            }
            Some(_) if thing.is_dir => Answer::KeepBoth,
            Some(file) => work.watch.borrow_mut().taken(Taken {
                path: &thing.name,
                there: (file.size, file.modified),
                new: (thing.size, thing.modified),
            }),
        };
        match answer {
            Answer::Replace => replaced.extend(files.into_iter().flatten()),
            Answer::KeepBoth => {
                let (front, name) = thing.name.split_at(thing.name.rfind('/').map_or(0, |at| at + 1));
                let name = names::free(name, &mut |name| {
                    let key = folded(&alloc::format!("{front}{name}"));
                    there.contains_key(&key) || folders.contains(&key) || coming.contains(&key)
                });
                let name = alloc::format!("{front}{name}");
                coming.insert(folded(&name));
                let before = core::mem::replace(&mut thing.name, name.clone());
                if thing.is_dir {
                    moved.push((before, name));
                }
            }
            Answer::Skip => {
                done.skipped += 1;
                continue;
            }
            Answer::Cancel => return Err(Failure::Cancelled),
        }
        left.push(thing);
    }
    replaced.sort_unstable();
    Ok((!left.is_empty()).then_some((left, replaced)))
}

/// What an error costs that comes while something is packed.
enum Cost {
    /// The one thing it is about.
    Thing(Failure),
    /// The archive.
    All(Failure),
}

/// Puts one thing into the archive; what comes with it are the bytes of a file.
type Add<'a> = dyn FnMut(&Thing, Option<&mut Reading<'_, '_>>) -> Result<(), Cost> + 'a;

struct Packing<'a, 'w> {
    work: &'a Work<'w>,
    kind: Kind,
    things: Vec<Thing>,
    /// The archive that is there, and the numbers of its entries that go.
    old: Option<(&'a Contents, Vec<usize>)>,
    zone: Zone,
    done: &'a mut Done,
    /// The bytes that are read, and all there are: those of the files, and of
    /// the old archive.
    behind: u64,
    total: u64,
}

/// A file that is being read to be packed.
struct Reading<'a, 'w> {
    work: &'a Work<'w>,
    thing: &'a Thing,
    behind: u64,
    total: u64,
    piece: Vec<u8>,
    /// How many bytes of the piece are used, and of the file are read.
    used: usize,
    at: u64,
}

impl<'a, 'w> Reading<'a, 'w> {
    /// Reads the first piece. What cannot be read at all shows here, before
    /// anything of it is in the archive.
    fn open(work: &'a Work<'w>, thing: &'a Thing, behind: u64, total: u64) -> Result<Self, Failure> {
        let mut read = Self { work, thing, behind, total, piece: Vec::new(), used: 0, at: 0 };
        read.fill().map_err(|_| work.stopped())?;
        Ok(read)
    }

    fn fill(&mut self) -> Result<(), Stop> {
        // Someone may stop also while a large file is read that packs to
        // nothing.
        self.work.tell(&self.thing.name, self.behind + self.at.min(self.thing.size), self.total)?;
        let bytes = PIECE_BYTES.min(self.thing.size.max(1) as usize);
        self.piece.clear();
        self.piece.try_reserve_exact(bytes).map_err(|_| self.work.stop(FsError::NoMemory))?;
        self.piece.resize(bytes, 0);
        let read = self.work.with(|files| files.read_at(&self.thing.path, self.at, &mut self.piece));
        self.piece.truncate(read.map_err(|error| self.work.stop(error))?);
        self.at += self.piece.len() as u64;
        self.used = 0;
        Ok(())
    }

    fn read(&mut self, buffer: &mut [u8]) -> Result<usize, Stop> {
        if self.used == self.piece.len() && self.used > 0 {
            self.fill()?;
        }
        let count = (self.piece.len() - self.used).min(buffer.len());
        buffer[..count].copy_from_slice(&self.piece[self.used..self.used + count]);
        self.used += count;
        Ok(count)
    }
}

impl Packing<'_, '_> {
    /// Hands everything that is to be packed to `add`, and counts it. What costs
    /// only one thing is noted.
    fn all(&mut self, add: &mut Add<'_>) -> Result<(), Failure> {
        for thing in core::mem::take(&mut self.things) {
            let result = if thing.is_dir {
                add(&thing, None)
            } else {
                match Reading::open(self.work, &thing, self.behind, self.total) {
                    Ok(mut reading) => add(&thing, Some(&mut reading)),
                    Err(failure) => Err(Cost::Thing(failure)),
                }
            };
            self.behind += thing.size;
            match result {
                Ok(()) if thing.is_dir => self.done.folders += 1,
                Ok(()) => {
                    self.done.files += 1;
                    self.done.bytes += thing.size;
                }
                Err(Cost::Thing(failure)) => note(self.done, &thing.path, failure)?,
                Err(Cost::All(failure)) => return Err(failure),
            }
        }
        Ok(())
    }

    fn zip(&mut self, written: &mut Written<'_, '_>) -> Result<(), Failure> {
        let work = self.work;
        // A disk that does not take the archive ends it; one that does not give
        // a file costs only that. The writer calls both the same.
        let broken = Cell::new(false);
        let mut out = |piece: &[u8]| written.write(piece).inspect_err(|_| broken.set(true));
        let mut writer = zip::Writer::new(&mut out);
        if let Some((old, replaced)) = self.old.take() {
            let mut file = File::open(work, &old.path, false)?;
            for (index, entry) in old.entries.iter().enumerate() {
                if replaced.binary_search(&index).is_ok() {
                    continue;
                }
                work.tell(&entry.name, entry.from, self.total).map_err(|_| work.stopped())?;
                writer.add_packed(&mut file, entry).map_err(|error| work.failure(error))?;
            }
            self.behind = old.size;
        }
        self.all(&mut |thing, reading| {
            let result = match reading {
                None => writer.add_folder(&thing.name, thing.modified),
                Some(reading) => writer.add_file(&thing.name, thing.modified, thing.size, &mut |buffer| reading.read(buffer)),
            };
            result.map_err(|error| work.failure(error)).map_err(if broken.get() { Cost::All } else { Cost::Thing })
        })?;
        writer.finish().map_err(|error| work.failure(error))?;
        Ok(())
    }

    fn tar_gz(&mut self, written: &mut Written<'_, '_>) -> Result<(), Failure> {
        let work = self.work;
        let mut out = |piece: &[u8]| written.write(piece);
        let mut packer = gzip::Writer::new(&mut out, None, None, self.zone).map_err(|error| work.failure(error))?;
        self.tar(&mut |piece| packer.write(piece).map_err(|error| work.stop(work.failure(error))))?;
        packer.finish().map_err(|error| work.failure(error))
    }

    /// Makes a tar. Whether it is packed again is the business of `out`.
    fn tar(&mut self, out: &mut dyn FnMut(&[u8]) -> Result<(), Stop>) -> Result<(), Failure> {
        let work = self.work;
        if let Some((old, replaced)) = self.old.take() {
            let mut file = File::open(work, &old.path, false)?;
            let total = self.total;
            let mut copy = |source: &mut dyn Source| {
                copy_tar(source, old, &replaced, out, &mut |at| work.tell(&old.path, at.min(old.size), total))
            };
            let result = if self.kind == Kind::Tar {
                copy(&mut tar::Plain::new(&mut file))
            } else {
                gzip::Reader::open(&mut file, u64::MAX).and_then(|mut source| copy(&mut source))
            };
            result.map_err(|error| work.failure(error))?;
            self.behind = old.size;
        }
        let mut writer = tar::Writer::new(out, self.zone);
        self.all(&mut |thing, reading| {
            let result = match reading {
                None => writer.add_folder(&thing.name, thing.modified),
                Some(reading) => writer.add_file(&thing.name, thing.modified, thing.size, &mut |buffer| reading.read(buffer)),
            };
            // In the middle of a file there is no way back.
            let cost = if result == Err(ArchiveError::Stopped) { Cost::All } else { Cost::Thing };
            result.map_err(|error| cost(work.failure(error)))
        })?;
        writer.finish().map_err(|error| work.failure(error))
    }

    fn gzip(&mut self, written: &mut Written<'_, '_>) -> Result<(), Failure> {
        let (work, zone) = (self.work, self.zone);
        // What was not there when it was looked for is named already.
        let missing = self.done.failed.len();
        let mut out = |piece: &[u8]| written.write(piece);
        self.all(&mut |thing, reading| {
            // Whoever calls has looked that it is one file.
            let reading = reading.ok_or(Cost::All(Failure::OneFile))?;
            let name = path::file_name(&thing.path);
            let result = gzip::Writer::new(&mut out, name, thing.modified, zone).and_then(|mut packer| {
                let mut piece = alloc::vec![0; crate::PIECE_BYTES];
                loop {
                    match reading.read(&mut piece)? {
                        0 => return packer.finish(),
                        count => packer.write(&piece[..count])?,
                    }
                }
            });
            result.map_err(|error| Cost::All(work.failure(error)))
        })?;
        // The only one could not be read.
        self.done.failed.drain(missing..).next().map_or(Ok(()), |(_, failure)| Err(failure))
    }
}

/// Copies a tar up to its end, byte by byte, without the entries that go. What
/// is only passed over when a tar is read goes along: a link is still one.
fn copy_tar(
    source: &mut dyn Source,
    old: &Contents,
    replaced: &[usize],
    out: &mut dyn FnMut(&[u8]) -> Result<(), Stop>,
    tell: &mut dyn FnMut(u64) -> Result<(), Stop>,
) -> Result<(), ArchiveError> {
    let mut buffer = alloc::vec![0; crate::PIECE_BYTES];
    let mut at = 0;
    let gaps = replaced.iter().map(|&index| (old.entries[index].from, old.entries[index].to));
    for (from, to) in gaps.chain([(old.end, old.end)]) {
        while at < from {
            tell(at)?;
            let most = (from - at).min(buffer.len() as u64) as usize;
            match source.read(&mut buffer[..most])? {
                0 => return Err(ArchiveError::ENDS),
                count => {
                    out(&buffer[..count])?;
                    at += count as u64;
                }
            }
        }
        source.skip(to - at)?;
        at = to;
    }
    Ok(())
}
