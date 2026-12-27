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

use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::access::{self, SYSTEM, Want, Who};
use duffos_fs::name::names_equal;
use duffos_fs::{Access, FsError, Listing, Metadata, VolumeKind, WriteMode, path, words};

use super::{AnyVolume, modifying, not_a_volume, place_for_new, reading, IN_THE_FOLDER_OF_VOLUMES};
use crate::volumes::{self, At, PULLED_OUT};

/// The files of all volumes for this one.
#[derive(Debug, Clone, Copy)]
pub struct Files<'a>(pub Who<'a>);

impl Files<'_> {
    /// For the system itself.
    pub const OF_THE_SYSTEM: Files<'static> = Files(Who::SYSTEM);

    /// Who is asked for on the volume that a path has led to.
    fn on(&self, at: &At) -> Who<'_> {
        if matches!(at, At::Root | At::Reserved) { self.0 } else { Who::SYSTEM }
    }

    /// Lets `f` read something at `path`, if he may do what he wants with it.
    fn read<R>(
        &self,
        path: &str,
        want: Want,
        f: impl FnOnce(&mut AnyVolume, &str) -> Result<R, FsError>,
    ) -> Result<R, FsError> {
        let at = volumes::find(path);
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
            _ => self.read(path, want, |_, _| Ok(())),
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
        if let At::Folder = volumes::find(path) {
            return Ok(Listing::whole(volumes::names().into_iter().map(folder).collect()));
        }
        let mut listing = self.read(path, Want::Read, |volume, path| volume.list_readable(path))?;
        if path::components(path).next().is_none() && volumes::are_open() {
            listing.entries.retain(|entry| !names_equal(&entry.name, volumes::FOLDER));
            listing.entries.push(folder(volumes::FOLDER.into()));
        }
        Ok(listing)
    }

    /// Describes one file or folder.
    pub fn metadata(&self, path: &str) -> Result<Metadata, FsError> {
        match volumes::find(path) {
            At::Folder => return Ok(folder(volumes::FOLDER.into())),
            // The volume itself has no name for the folder at its top.
            At::Volume(volume, inside) if inside == path::ROOT => return Ok(folder(volume.name().into())),
            _ => {}
        }
        self.read(path, Want::See, |volume, path| volume.metadata(path))
    }

    /// Reads from a file starting at `offset`; returns the number of bytes read.
    pub fn read_at(&self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
        self.read(path, Want::Read, |volume, path| volume.read_at(path, offset, buffer))
    }

    /// Writes `data` to a file, creating it if necessary.
    pub fn write(&self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError> {
        self.change(place_for_new(path)?, path, Want::Write, |volume, path| volume.write(path, data, mode))
    }

    /// Writes over a part of a file, where it is on the disk.
    pub fn overwrite(&self, path: &str, offset: u64, data: &[u8]) -> Result<(), FsError> {
        self.change(not_a_volume(volumes::find(path))?, path, Want::Write, |volume, path| volume.overwrite(path, offset, data))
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
        self.change(not_a_volume(volumes::find(path))?, path, Want::Change, |volume, path| volume.remove(path))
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
        let who = self.on(&at);
        modifying(at, from, |volume, from| {
            access::ask_to_take(volume, &who, from, to, replacing)?;
            f(volume, from, to)
        })
    }

    /// Whose the thing at `path` is and who may do what with it, as it counts for this one:
    /// what is in his home folder is his.
    pub fn access(&self, path: &str) -> Result<Access, FsError> {
        reading(where_rights_count(path)?, path, |volume, path| access_for(volume, &self.0, path))
    }

    /// Changes whose the thing at `path` is, or who may do what with it, and answers what
    /// that was before. The mode is for its owner to change and for an administrator, the
    /// owner for an administrator alone.
    pub fn set_access(&self, path: &str, owner: Option<u32>, mode: Option<u16>) -> Result<Access, FsError> {
        let who = &self.0;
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
