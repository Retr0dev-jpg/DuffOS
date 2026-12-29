//! The files of all volumes, as somebody may use them.
//!
//! On the root volume, if it keeps rights, the volume is asked first whether he may
//! ([`duffos_fs::access`]), under the same lock under which it is done then: nothing can
//! be put in the place of what was judged. What a program may do at all was asked before,
//! by where the file is ([`crate::rights`]); both have to say yes.
//!
//! The users that a volume means are those of the system it was made for. So on the others,
//! a stick or a second disk, nobody is asked for: who may use them at all may do everything
//! there.
//!
//! What somebody has open stays where it is, and he can keep others from a part of it
//! ([`super::opened`]). That is asked here as well, once it is known that the file may be used.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::access::{self, SYSTEM, Want, Who};
use duffos_fs::name::names_equal;
use duffos_fs::opened::Program;
use duffos_fs::{Access, FsError, Listing, Metadata, Timestamp, VolumeKind, WriteMode, path, words};

use super::opened::{self, How, Opened};
use super::{
    AnyVolume, FOLLOWED, IN_THE_FOLDER_OF_VOLUMES, modifying, not_a_volume, note_change_at, place_for_new, reading,
};
use crate::room;
use crate::volumes::{self, At, PULLED_OUT};

/// The files of all volumes for this one.
#[derive(Debug, Clone, Copy)]
pub struct Files<'a> {
    who: Who<'a>,
    /// The program that works for him.
    program: Option<Program<'a>>,
}

impl<'a> Files<'a> {
    /// For the system itself.
    pub const OF_THE_SYSTEM: Files<'static> = Files { who: Who::SYSTEM, program: None };

    /// For whoever this program works for.
    pub fn new(who: Who<'a>, program: Program<'a>) -> Self {
        Self { who, program: Some(program) }
    }

    /// Who is asked for on the volume that a path has led to.
    fn on(&self, at: &At) -> Who<'_> {
        if matches!(at, At::Root | At::Reserved) { self.who } else { Who::SYSTEM }
    }

    /// Lets `f` read something at `path`, which has led to `at`, if he may do what he wants
    /// with it.
    fn read<R>(
        &self,
        at: At,
        path: &str,
        want: Want,
        f: impl FnOnce(&mut AnyVolume, &str) -> Result<R, FsError>,
    ) -> Result<R, FsError> {
        let who = self.on(&at);
        reading(at, path, |volume, path| {
            access::ask(volume, &who, path, want)?;
            f(volume, path)
        })
    }

    /// Lets `f` change something at `path`, which has led to `at`, if he may do that. What
    /// is new then is his.
    fn change(
        &self,
        at: At,
        path: &str,
        want: Want,
        f: impl FnOnce(&mut AnyVolume, &str) -> Result<(), FsError>,
    ) -> Result<(), FsError> {
        let is_root = matches!(at, At::Root | At::Reserved);
        let who = self.on(&at);
        modifying(at, path, |volume, path| {
            access::ask(volume, &who, path, want)?;
            volume.set_maker(if is_root { who.maker(path) } else { None });
            let result = f(volume, path);
            volume.set_maker(None);
            result
        })
    }

    /// Fails unless he may do this with what is at `path`. The folder that the other volumes
    /// are in is on none, and open to everybody.
    pub fn ask(&self, path: &str, want: Want) -> Result<(), FsError> {
        match volumes::find(path) {
            At::Folder => Ok(()),
            at => self.read(at, path, want, |_, _| Ok(())),
        }
    }

    /// Lists a folder, or says why something in it may be missing from the list. While there
    /// are other volumes than the root, the folder they are in is at its top.
    pub fn list(&self, path: &str) -> Result<Vec<Metadata>, FsError> {
        self.list_readable(path)?.all()
    }

    /// Lists what can be read of a folder, and says why there may be more in it
    /// ([`FileSystem::list_readable`]).
    pub fn list_readable(&self, path: &str) -> Result<Listing, FsError> {
        let at = volumes::find(path);
        if let At::Folder = at {
            return Ok(Listing::whole(room::gather(volumes::names()?.into_iter().map(folder))?));
        }
        let mut listing = self.read(at, path, Want::Read, |volume, path| volume.list_readable(path))?;
        if path::components(path).next().is_none() && volumes::are_open() {
            listing.entries.retain(|entry| !names_equal(&entry.name, volumes::FOLDER));
            room::push(&mut listing.entries, folder(volumes::FOLDER.into()))?;
        }
        Ok(listing)
    }

    /// Describes one file or folder.
    pub fn metadata(&self, path: &str) -> Result<Metadata, FsError> {
        match volumes::find(path) {
            At::Folder => Ok(folder(volumes::FOLDER.into())),
            // The volume itself has no name for the folder at its top.
            At::Volume(volume, inside) if inside == path::ROOT => Ok(folder(volume.name().into())),
            at => self.read(at, path, Want::See, |volume, path| volume.metadata(path)),
        }
    }

    /// A number that changes whenever what this one would read at `path` may have changed: a file,
    /// or what is right in a folder. No disk is asked for it but for whether he may read that.
    pub fn changes(&self, path: &str) -> Result<u64, FsError> {
        let at = volumes::find(path);
        if let Some((volume, place)) = at.place(path) {
            if matches!(at, At::Root | At::Reserved) {
                self.ask(path, Want::Read)?;
            }
            return Ok(FOLLOWED.lock().number_of(volume, place));
        }
        reading(at, path, |_, _| Err(FsError::NotFound))
    }

    /// Reads from a file starting at `offset`; returns the number of bytes read.
    pub fn read_at(&self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
        let at = volumes::find(path);
        let on = at.number();
        self.read(at, path, Want::Read, |volume, path| {
            let bytes = offset..offset.saturating_add(buffer.len() as u64);
            opened::ask(volume, on, path, self.program, bytes, false)?;
            volume.read_at(path, offset, buffer)
        })
    }

    /// Writes `data` to a file, creating it if necessary.
    pub fn write(&self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError> {
        let at = place_for_new(path)?;
        let on = at.number();
        self.change(at, path, Want::Write, |volume, path| {
            opened::ask_to_write(volume, on, path, self.program, mode)?;
            volume.write(path, data, mode)
        })
    }

    /// Opens a file as `how` says. Whether he may do with it what he wants to is asked here;
    /// afterwards what is open is the right to it.
    pub fn open(&self, path: &str, how: &How) -> Result<Opened, FsError> {
        let at = if how.makes.is_some() { place_for_new(path)? } else { volumes::find(path) };
        let (on, who) = (at.number(), self.on(&at));
        // No program has the number 0.
        let program = self.program.unwrap_or(Program { number: 0, name: "DuffOS" });
        let mut opened = None;
        let open = |volume: &mut AnyVolume, path: &str| {
            let (is_there, is_folder) = match volume.metadata(path) {
                Ok(found) => (true, found.is_dir),
                Err(FsError::NotFound) if how.makes.is_some() => (false, false),
                Err(error) => {
                    // Whether something is there is not for everybody to know.
                    access::ask(volume, &who, path, Want::See)?;
                    return Err(error);
                }
            };
            let wants = [(Want::Read, how.reads && is_there), (Want::Write, how.writes), (Want::Change, how.passes)];
            for (want, _) in wants.into_iter().filter(|(_, is_wanted)| *is_wanted) {
                access::ask(volume, &who, path, want)?;
            }
            if is_folder {
                return Err(FsError::IsAFolder);
            }
            if is_there && how.makes == Some(opened::Make::New) {
                return Err(FsError::AlreadyExists);
            }
            if !is_there {
                volume.set_maker(if on == 0 { who.maker(path) } else { None });
                let made = volume.write(path, b"", WriteMode::Replace);
                volume.set_maker(None);
                made?;
            } else if how.empties {
                opened::ask_to_write(volume, on, path, self.program, WriteMode::Replace)?;
                volume.set_len(path, 0)?;
            }
            match Opened::enter(volume, on, path, program, how) {
                Ok(new) => opened = Some(new),
                Err(error) => {
                    if !is_there {
                        volume.remove(path)?;
                    }
                    return Err(error);
                }
            }
            Ok(())
        };
        if how.makes.is_some() || how.empties { modifying(at, path, open) } else { reading(at, path, open) }?;
        opened.ok_or(FsError::NotFound)
    }

    /// Changes when the thing at `path` was changed last, as it says of itself.
    pub fn set_modified(&self, path: &str, time: Timestamp) -> Result<(), FsError> {
        self.change(not_a_volume(volumes::find(path))?, path, Want::Write, |volume, path| {
            volume.set_modified(path, time)
        })
    }

    /// Creates an empty folder. One of those that the system keeps itself in is the system's,
    /// whoever makes it: the first program that is installed makes the one for programs.
    pub fn create_dir(&self, path: &str) -> Result<(), FsError> {
        let at = place_for_new(path)?;
        if matches!(&at, At::Folder) || matches!(&at, At::Volume(_, inside) if inside == path::ROOT) {
            return Err(FsError::AlreadyExists);
        }
        let its_own = access::on_a_new_system(path).filter(|_| matches!(at, At::Root));
        self.change(at, path, Want::Change, |volume, path| {
            volume.create_dir(path)?;
            match its_own {
                Some(rights) if volume.kind() != VolumeKind::Fat32 => volume.set_access(path, rights),
                _ => Ok(()),
            }
        })
    }

    /// Removes a file or an empty folder.
    pub fn remove(&self, path: &str) -> Result<(), FsError> {
        let at = not_a_volume(volumes::find(path))?;
        let on = at.number();
        self.change(at, path, Want::Change, |volume, path| {
            opened::may_go(volume, on, path)?;
            volume.remove(path)
        })
    }

    /// Gives a file or a folder another name, another folder, or both. It stays whose it is.
    pub fn rename(&self, from: &str, to: &str) -> Result<(), FsError> {
        self.take(from, to, false, |volume, from, to| volume.rename(from, to))
    }

    /// Puts a file in the place of another one, if there is one at `to`.
    pub fn replace(&self, from: &str, to: &str) -> Result<(), FsError> {
        self.take(from, to, true, |volume, from, to| volume.replace(from, to))
    }

    /// Lets `f` take something from one place to another, both of which have to be on one
    /// volume, if he may do that.
    fn take(
        &self,
        from: &str,
        to: &str,
        replacing: bool,
        f: impl FnOnce(&mut AnyVolume, &str, &str) -> Result<(), FsError>,
    ) -> Result<(), FsError> {
        let (at, target) = (not_a_volume(volumes::find(from))?, not_a_volume(place_for_new(to)?)?);
        let to = match (&at, &target) {
            (At::Root | At::Reserved, At::Root) => to,
            (At::Volume(one, _), At::Volume(other, inside)) if one.id() == other.id() => inside,
            (At::Folder, _) | (_, At::Folder) => return Err(IN_THE_FOLDER_OF_VOLUMES),
            (At::Nothing, _) | (_, At::Nothing) => return Err(FsError::NotFound),
            (At::PulledOut, _) | (_, At::PulledOut) => return Err(PULLED_OUT),
            _ => return Err(FsError::OtherVolume),
        };
        let (on, who) = (at.number(), self.on(&at));
        let result = modifying(at, from, |volume, from| {
            access::ask_to_take(volume, &who, from, to, replacing)?;
            opened::may_go(volume, on, from)?;
            if replacing {
                opened::may_go(volume, on, to)?;
            }
            f(volume, from, to)
        });
        note_change_at((on, to));
        result
    }

    /// Whose the thing at `path` is and who may do what with it, as it counts for this one:
    /// what is in his home folder is his.
    pub fn access(&self, path: &str) -> Result<Access, FsError> {
        reading(where_rights_count(path)?, path, |volume, path| access_for(volume, &self.who, path))
    }

    /// Changes whose the thing at `path` is, or who may do what with it, and answers what
    /// that was before. The mode is for its owner to change and for an administrator, the
    /// owner for an administrator alone.
    pub fn set_access(&self, path: &str, owner: Option<u32>, mode: Option<u16>) -> Result<Access, FsError> {
        let who = &self.who;
        let mut before = Access { owner: SYSTEM, mode: 0 };
        modifying(where_rights_count(path)?, path, |volume, path| {
            before = access_for(volume, who, path)?;
            let is_its_owner = before.owner == who.user && owner.is_none();
            if !(is_its_owner || who.is_administrator || who.user == SYSTEM) {
                return Err(FsError::NotAllowed(who.refusal));
            }
            let access = Access { owner: owner.unwrap_or(before.owner), mode: mode.unwrap_or(before.mode) };
            volume.set_access(path, access)
        })?;
        Ok(before)
    }
}

/// Where `path` leads to, if the owners of the files there are users of this system.
fn where_rights_count(path: &str) -> Result<At, FsError> {
    match volumes::find(path) {
        at @ (At::Root | At::Reserved) => Ok(at),
        _ => Err(FsError::Unsupported(words::RIGHTS_OF_ANOTHER_SYSTEM)),
    }
}

/// What the volume says of the thing at `path`, with this one as the owner of what is his.
fn access_for(volume: &mut AnyVolume, who: &Who<'_>, path: &str) -> Result<Access, FsError> {
    if volume.kind() == VolumeKind::Fat32 {
        return Err(FsError::Unsupported(words::NO_PLACE_FOR_RIGHTS));
    }
    access::ask(volume, who, path, Want::See)?;
    let access = volume.access(path)?;
    let is_his = volume.rights(path, who)?.thing.is_some_and(|thing| thing.is_his);
    Ok(Access { owner: if is_his { who.user } else { access.owner }, ..access })
}

/// What a listing says about a folder that is on no volume.
fn folder(name: String) -> Metadata {
    Metadata { name, is_dir: true, size: 0, modified: None }
}
