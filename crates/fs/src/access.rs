//! Who may do what with the files of a volume that keeps it for each of them: section 6
//! of `docs/DUFFFS.md`.
//!
//! This is about people. What a program may do is another question, which the zones of the
//! system answer (`duffos_guard::rules`), and both have to say yes. A volume with FAT32 has
//! no place for any of it, so there the zones are alone.
//!
//! The numbers of the owners mean something on the volume that the system runs from. On
//! every other one nobody is asked for: whoever lets somebody at files there does it for
//! the system ([`Who::SYSTEM`]).

use crate::name::names_equal;
use crate::words::PROTECTED;
use crate::{Access, FileSystem, FsError, Reach, Rights, VolumeKind, path};

/// The number of the system.
pub const SYSTEM: u32 = 0;
/// The user of a computer without accounts, and the first one of a computer that has them.
pub const FIRST_USER: u32 = 1;
/// Nobody: no user has this number, and nothing belongs to him. For a computer that has
/// accounts while none of them is signed in.
pub const NOBODY: u32 = u32::MAX;

/// Somebody who wants something of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Who<'a> {
    /// The number of the user.
    pub user: u32,
    /// Whether an administrator stands behind it. Then only what is his own can be
    /// closed to him, and that only against changes.
    pub is_administrator: bool,
    /// Whether nobody else uses the computer, because it has no accounts. Then all that is not
    /// the system's is his: the numbers are those of users who are gone.
    pub is_alone: bool,
    /// His home folder on the volume. What is in it is his, whatever number it has, and
    /// he reaches it whatever is above it: a number can have been that of somebody who
    /// was removed, and a repair can have made a folder anew.
    pub home: Option<&'a str>,
    /// His Recycle Bin, where nothing keeps him from deleting for good.
    pub bin: Option<&'a str>,
    /// Why he is not let at what is not his, for the one who reads it.
    pub refusal: &'static str,
}

/// What somebody wants of a file or a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Want {
    /// To know that it is there, how large it is and whose.
    See,
    /// Its contents, or the list of a folder.
    Read,
    /// To write its contents, whether it is there already or not.
    Write,
    /// To make a folder, or to give something another name, take it elsewhere or remove
    /// it.
    Change,
}

impl<'a> Who<'a> {
    /// The system itself, which may do everything.
    pub const SYSTEM: Who<'static> = Who { user: SYSTEM, is_administrator: false, is_alone: false, home: None, bin: None, refusal: "" };

    /// Whose something new at `path` is, for [`FileSystem::set_maker`]. What an
    /// administrator or the system makes in the folder of somebody else is made for him,
    /// and what is made in the folder of the system is a part of that.
    pub fn maker(&self, path: &str) -> Option<u32> {
        let is_at_the_top = path::parent(path) == path::ROOT;
        (is_at_the_top || self.user != SYSTEM && !self.is_administrator).then_some(self.user)
    }

    /// Whether `path`, a normalized one, is a place where all is his.
    fn has_place(&self, path: &str) -> bool {
        [self.home, self.bin].iter().any(|place| down_to(*place, path).is_some())
    }

    /// What he is told where something of which he has these rights does not let him.
    fn refused(&self, rights: Rights) -> FsError {
        FsError::NotAllowed(if rights.is_his { PROTECTED } else { self.refusal })
    }

    /// What he may do with the things on the way to `path`, a normalized one, and with
    /// what is there.
    pub(crate) fn on_the_way(&self, path: &str) -> OnTheWay<'_, 'a> {
        let is_below = |place: Option<usize>| place.unwrap_or(usize::MAX);
        OnTheWay { who: self, home: is_below(down_to(self.home, path)), bin: is_below(down_to(self.bin, path)) }
    }
}

/// How many names lead down to `folder`, if `path` is that folder or in it.
fn down_to(folder: Option<&str>, path: &str) -> Option<usize> {
    let mut names = path::components(path);
    let mut count = 0;
    for name in path::components(folder?) {
        names.next().filter(|typed| names_equal(typed, name))?;
        count += 1;
    }
    Some(count)
}

/// Somebody and one path. Each thing on it is known by how many names lead to it.
pub(crate) struct OnTheWay<'w, 'a> {
    who: &'w Who<'a>,
    home: usize,
    bin: usize,
}

impl OnTheWay<'_, '_> {
    /// Whether what `depth` names lead to is his own, if this is what the volume says of it.
    pub fn is_his(&self, depth: usize, access: Access) -> bool {
        let is_of_a_user = access.owner != SYSTEM;
        access.owner == self.who.user || self.who.is_alone && is_of_a_user || depth >= self.home.min(self.bin)
    }

    /// What he may do with it. A folder above his own is open for him to go through.
    pub fn may(&self, depth: usize, access: Access) -> Rights {
        let can = |right: u16| access.mode & right != 0;
        let is_his = self.is_his(depth, access);
        let leads_to_his = self.home.min(self.bin) != usize::MAX && depth < self.home.min(self.bin);
        let (read, write) = if self.who.user == SYSTEM || depth >= self.bin {
            (true, true)
        } else if is_his {
            (self.who.is_administrator || leads_to_his || can(Access::OWNER_READS), can(Access::OWNER_WRITES))
        } else if self.who.is_administrator {
            (true, true)
        } else {
            (leads_to_his || can(Access::OTHERS_READ), can(Access::OTHERS_WRITE))
        };
        Rights { read, write, is_his }
    }
}

/// Somebody and one thing on the way down from a folder to everything in it. Each comes from
/// the one it is in ([`Self::step`]), so nobody needs the whole path of any of them.
#[derive(Clone, Copy)]
pub(crate) struct GoingDown<'w, 'a> {
    who: &'w Who<'a>,
    /// How many names have led here.
    depth: usize,
    /// Whether these are the names that lead to his home folder and to his bin, as far as those
    /// have any.
    leads: [bool; 2],
}

impl<'w, 'a> GoingDown<'w, 'a> {
    /// The thing at `path`, a normalized one.
    pub fn at(who: &'w Who<'a>, path: &str) -> Self {
        let root = Self { who, depth: 0, leads: [who.home.is_some(), who.bin.is_some()] };
        path::components(path).fold(root, |way, name| way.step(name))
    }

    /// The thing with this name in it.
    pub fn step(self, name: &str) -> Self {
        let is_next = |place: Option<&str>| {
            place.and_then(|place| path::components(place).nth(self.depth)).is_none_or(|own| names_equal(own, name))
        };
        let Who { home, bin, .. } = *self.who;
        let leads = [self.leads[0] && is_next(home), self.leads[1] && is_next(bin)];
        Self { depth: self.depth + 1, leads, ..self }
    }

    /// What he may do with it by itself, if this is what the volume says of it. That he gets
    /// there at all is another question.
    pub fn may(&self, access: Access) -> Rights {
        let begins = |leads: bool, place: Option<&str>| {
            let depth = path::components(place.unwrap_or_default()).count();
            if leads && depth <= self.depth { depth } else { usize::MAX }
        };
        let Who { home, bin, .. } = *self.who;
        let way = OnTheWay { who: self.who, home: begins(self.leads[0], home), bin: begins(self.leads[1], bin) };
        way.may(self.depth, access)
    }
}

/// Fails unless `who` may do this with what is at `path`, a normalized one. The error is
/// the one that the volume would have answered where nothing is there.
pub fn ask(volume: &mut (impl FileSystem + ?Sized), who: &Who<'_>, path: &str, want: Want) -> Result<(), FsError> {
    if who.user == SYSTEM || volume.kind() == VolumeKind::Fat32 {
        return Ok(());
    }
    if want == Want::See && path == path::ROOT {
        return Ok(());
    }
    let Reach { folder, thing } = volume.rights(path, who)?;
    let (is_allowed, rights) = match (want, thing) {
        (Want::See, _) => (folder.read, folder),
        (Want::Read, None) => return Err(FsError::NotFound),
        (Want::Read, Some(thing)) => (thing.read, thing),
        (Want::Write, Some(thing)) => (thing.write, thing),
        (Want::Write, None) | (Want::Change, _) => (folder.read && folder.write, folder),
    };
    if is_allowed { Ok(()) } else { Err(who.refused(rights)) }
}

/// Fails unless `who` may take what is at `from` to `to`, two normalized paths, or with
/// `replacing` put it in the place of the file that is there.
///
/// It takes the right to change both folders. That is no right to look into the thing
/// itself, and where it comes to must not make one of it: in his home folder and in his bin
/// all is his, and in the place of another file it has the rights of that one. So there he
/// has to be allowed to read it before, with everything in it, as for a copy.
pub fn ask_to_take(
    volume: &mut (impl FileSystem + ?Sized),
    who: &Who<'_>,
    from: &str,
    to: &str,
    replacing: bool,
) -> Result<(), FsError> {
    ask(volume, who, from, Want::Change)?;
    ask(volume, who, to, Want::Change)?;
    if who.user == SYSTEM || volume.kind() == VolumeKind::Fat32 {
        return Ok(());
    }
    if from == path::ROOT {
        return Err(FsError::RootFolder);
    }
    let is_in_the_way = replacing && volume.rights(to, who)?.thing.is_some();
    if is_in_the_way {
        ask(volume, who, to, Want::Write)?;
    }
    let becomes_his = who.has_place(to) && !who.has_place(from);
    if is_in_the_way || becomes_his {
        ask(volume, who, from, Want::Read)?;
    }
    // An administrator can read it all.
    if becomes_his
        && !who.is_administrator
        && let Some(closed) = volume.closed_in(from, who)?
    {
        return Err(who.refused(closed));
    }
    Ok(())
}

/// Whose a folder is on the volume of a new system, if that is not what it gets from the
/// folder it is made in: what the system is made of belongs to the system, and everybody
/// may read it.
pub fn on_a_new_system(path: &str) -> Option<Access> {
    let is_of_the_system = ["/System", "/Apps"].iter().any(|folder| names_equal(folder, path));
    is_of_the_system.then_some(Access {
        owner: SYSTEM,
        mode: Access::OWNER_READS | Access::OWNER_WRITES | Access::OTHERS_READ,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: u16 = 15;
    const NOT_HIS: &str = "it belongs to another user";

    fn anna<'a>() -> Who<'a> {
        Who {
            user: 1,
            is_administrator: false,
            is_alone: false,
            home: Some("/Users/anna"),
            bin: Some("/System/Users/1/Recycle"),
            refusal: NOT_HIS,
        }
    }

    /// What `who` may do with something at `path` that is said to be of `owner`.
    fn may(who: &Who<'_>, path: &str, owner: u32, mode: u16) -> (bool, bool) {
        let rights = who.on_the_way(path).may(path::components(path).count(), Access { owner, mode });
        (rights.read, rights.write)
    }

    #[test]
    fn the_bits_of_the_owner_are_for_him_and_the_others_for_everybody_else() {
        for mode in 0..=ALL {
            let bit = |right: u16| mode & right != 0;
            assert_eq!(may(&anna(), "/shared/plan.txt", 1, mode), (bit(1), bit(2)));
            assert_eq!(may(&anna(), "/shared/plan.txt", 2, mode), (bit(4), bit(8)));
            assert_eq!(may(&anna(), "/shared/plan.txt", 0, mode), (bit(4), bit(8)));
            assert_eq!(may(&Who::SYSTEM, "/shared/plan.txt", 1, mode), (true, true));
            // An administrator is held back by nothing but what he has protected himself.
            let elevated = Who { is_administrator: true, ..anna() };
            assert_eq!(may(&elevated, "/shared/plan.txt", 1, mode), (true, bit(2)));
            assert_eq!(may(&elevated, "/shared/plan.txt", 2, mode), (true, true));
        }
    }

    #[test]
    fn what_is_in_the_home_folder_is_his_whatever_number_it_has() {
        for path in ["/Users/anna", "/users/ANNA/Documents/plan.txt"] {
            assert_eq!(may(&anna(), path, 7, 3), (true, true));
            assert_eq!(may(&anna(), path, 7, 1 | 4 | 8), (true, false), "he has protected it");
        }
        for path in ["/Users/annabel", "/Users/bruno/plan.txt", "/anna"] {
            assert_eq!(may(&anna(), path, 7, 3), (false, false), "{path}");
        }
        // The way there is open, but nothing can be put beside the home folders.
        let way = anna();
        let way = way.on_the_way("/Users/anna/plan.txt");
        let closed = Access { owner: 0, mode: 3 };
        assert_eq!([0, 1].map(|depth| way.may(depth, closed).read), [true, true]);
        assert!(!way.may(1, closed).write);
        assert_eq!(may(&anna(), "/Users", 0, 3), (false, false), "to go through is not to look around");
    }

    /// Whoever goes down from folder to folder comes to the same as whoever has the whole path,
    /// but for the way to his own places: that is open to go through, and this looks at things.
    #[test]
    fn going_down_comes_to_the_same_as_the_whole_path() {
        let paths = [
            "/", "/Users", "/users/ANNA", "/Users/anna/a/b", "/Users/annabel", "/Users/bruno/anna", "/anna", "/x/Users/anna",
            "/System/Users/1", "/System/Users/1/recycle", "/System/Users/1/Recycle/3/x", "/System/Users/2/Recycle",
        ];
        let elevated = Who { is_administrator: true, ..anna() };
        let nobody = Who { home: None, bin: None, ..anna() };
        let alone = Who { is_alone: true, ..anna() };
        for who in [anna(), elevated, nobody, alone, Who::SYSTEM] {
            for path in paths {
                for (owner, mode) in (0..3).flat_map(|owner| (0..=ALL).map(move |mode| (owner, mode))) {
                    let access = Access { owner, mode };
                    let whole = who.on_the_way(path).may(path::components(path).count(), access);
                    assert_eq!(GoingDown::at(&who, path).may(access), whole, "{path} {access:?}");
                }
            }
        }
    }

    #[test]
    fn what_users_have_left_who_are_gone_is_his_who_is_left_alone() {
        let alone = Who { is_alone: true, home: Some("/Home"), ..anna() };
        let elevated = Who { is_administrator: true, ..alone };
        for mode in 0..=ALL {
            let bit = |right: u16| mode & right != 0;
            for owner in [1, 2, 7] {
                assert_eq!(may(&alone, "/tmp/plan.txt", owner, mode), (bit(1), bit(2)));
                assert_eq!(may(&elevated, "/tmp/plan.txt", owner, mode), (true, bit(2)));
            }
            assert_eq!(may(&alone, "/System/plan.txt", 0, mode), (bit(4), bit(8)));
            assert_eq!(may(&elevated, "/System/plan.txt", 0, mode), (true, true));
        }
    }

    #[test]
    fn nothing_in_the_bin_is_protected_from_being_deleted() {
        assert_eq!(may(&anna(), "/System/Users/1/Recycle/3/plan.txt", 1, 1), (true, true));
        assert_eq!(may(&anna(), "/System/Users/2/Recycle/3/plan.txt", 2, 3), (false, false));
        let nobody = Who { home: None, bin: None, ..anna() };
        assert_eq!(may(&nobody, "/Users/anna/plan.txt", 2, 3), (false, false));
    }

    #[test]
    fn something_new_is_of_whoever_makes_it_or_makes_it_for() {
        let elevated = Who { is_administrator: true, ..anna() };
        assert_eq!(anna().maker("/shared/plan.txt"), Some(1));
        assert_eq!(elevated.maker("/shared/plan.txt"), None);
        assert_eq!(Who::SYSTEM.maker("/shared/plan.txt"), None);
        assert_eq!([anna(), elevated, Who::SYSTEM].map(|who| who.maker("/shared")), [Some(1), Some(1), Some(0)]);
    }

    #[test]
    fn a_new_system_keeps_its_own_folders() {
        assert_eq!(on_a_new_system("/system"), Some(Access { owner: 0, mode: 7 }));
        assert_eq!(on_a_new_system("/Apps"), Some(Access { owner: 0, mode: 7 }));
        assert_eq!(["/", "/Home", "/System/Apps"].map(on_a_new_system), [None; 3]);
    }
}
