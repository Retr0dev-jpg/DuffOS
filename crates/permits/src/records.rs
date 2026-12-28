//! What has been said about all the programs together: what the Installer writes down when a program
//! is installed, and what the user looks through and changes in Settings.
//!
//! The records themselves are in [`crate::identity`]. Here they are read the other way round: not what the
//! registry says about one program, but which programs it says something about.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::asks::{Answered, Asks, Word};
use crate::identity::{
    ASKS, FILES, FROM, ID, MAKERS, MAY, MOST_PATH_BYTES, NAME, PERMISSIONS, Unsigned, Whose, kept, values_at,
};

/// A program about which something was said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// Where its record lies, in the branch of the user as in that of the computer
    /// ([`crate::identity::Identity::place`]).
    pub place: String,
    /// What it calls itself.
    pub name: String,
    /// Where its file was. Nothing for one that is known by who has signed it.
    pub from: Option<String>,
    /// The id that it was installed with, if it was, and is known by its file.
    pub id: Option<String>,
    /// What the user has said, for himself.
    pub own: Option<Answered>,
    /// What an administrator has said, for everybody.
    pub common: Option<Answered>,
}

/// How a program stands to one permission.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stand {
    /// Nobody has said anything about it. The user is asked when the program needs it.
    Open,
    Yes,
    /// The user has said no.
    No,
    /// An administrator has said no, for everybody. The user cannot say anything else.
    NoForAll,
}

/// How a program stands to a permission, of which the user has said `own` and an administrator `common`.
pub fn stand(own: Option<Answered>, common: Option<Answered>, word: Word) -> Stand {
    let refuses = |answered: Option<Answered>| answered.is_some_and(|answered| answered.refuses(word));
    // One that nobody was asked about as a whole is still to be asked about, whatever was said about a part of it.
    if !own.into_iter().chain(common).any(|answered| answered.about.has(word)) {
        Stand::Open
    } else if refuses(common) {
        Stand::NoForAll
    } else if refuses(own) {
        Stand::No
    } else {
        Stand::Yes
    }
}

impl Record {
    pub fn stand(&self, word: Word) -> Stand {
        stand(self.own, self.common, word)
    }

    fn unsigned(&self) -> Option<Unsigned<'_>> {
        Some(Unsigned { file: self.from.as_deref()?, id: self.id.as_deref().unwrap_or_default() })
    }

    /// What one of the two has said.
    pub fn said_by(&self, whose: Whose) -> Option<Answered> {
        match whose {
            Whose::User => self.own,
            Whose::Computer => self.common,
        }
    }
}

/// The key that the records of all programs lie below.
pub fn all_of(whose: Whose) -> String {
    format!("{}/{PERMISSIONS}", whose.branch())
}

/// The place that a key belongs to, and the name of the value there. `None` for a key that is
/// none of a record.
fn place_of(key: &str) -> Option<(Whose, &str, &str)> {
    let (branch, rest) = key.split_once('/')?;
    let whose = [Whose::User, Whose::Computer].into_iter().find(|whose| whose.branch().eq_ignore_ascii_case(branch))?;
    let (place, what) = rest.rsplit_once('/')?;
    let mut names = place.split('/');
    let is_permission = names.next()?.eq_ignore_ascii_case(PERMISSIONS);
    let kind = names.next()?;
    let names_more = match names.count() {
        1 => FILES,
        2 => MAKERS,
        _ => return None,
    };
    (is_permission && kind.eq_ignore_ascii_case(names_more)).then_some((whose, place, what))
}

/// The programs about which something was said, by their names. `held` has the keys and the texts that the
/// registry has below [`all_of`] the user and the computer.
pub fn records(held: &[(String, String)]) -> Vec<Record> {
    let mut records: Vec<Record> = each(held).collect();
    records.sort_by_key(in_order);
    records
}

/// By what they are put in order.
fn in_order(record: &Record) -> (String, String) {
    (record.name.to_lowercase(), record.place.clone())
}

/// The same one by one, as the registry has them. The kernel looks for one of them, and has no list of all for that:
/// there can be as many as programs were ever asked about.
fn each(held: &[(String, String)]) -> impl Iterator<Item = Record> {
    let mut places: Vec<&str> = Vec::new();
    for (_, place, _) in held.iter().filter_map(|(key, _)| place_of(key)) {
        if !places.iter().any(|known| known.eq_ignore_ascii_case(place)) {
            places.push(place);
        }
    }
    places.into_iter().map(|place| record_at(held, place)).filter(|record| record.own.is_some() || record.common.is_some())
}

/// What is said at this place, by both of them.
fn record_at(held: &[(String, String)], place: &str) -> Record {
    let text = |whose: Whose, what: &str| {
        let is_it = |key: &str| {
            place_of(key).is_some_and(|(other, at, value)| {
                other == whose && at.eq_ignore_ascii_case(place) && value.eq_ignore_ascii_case(what)
            })
        };
        held.iter().find(|(key, _)| is_it(key)).map(|(_, text)| text.as_str())
    };
    let either = |what: &str| text(Whose::User, what).or_else(|| text(Whose::Computer, what)).map(String::from);
    let said = |whose: Whose| {
        let may = Asks::read(text(whose, MAY)?);
        let about = text(whose, ASKS).map_or(Asks::ALL, Asks::read);
        Some(Answered { about, may })
    };
    Record {
        place: String::from(place),
        // One without a name is called like what is known of it.
        name: either(NAME)
            .or_else(|| either(FROM))
            .unwrap_or_else(|| String::from(place.rsplit('/').next().unwrap_or(place))),
        from: either(FROM),
        id: either(ID),
        own: said(Whose::User),
        common: said(Whose::Computer),
    }
}

/// What is to be written when the user, or an administrator, says something else about one permission of a
/// program: the keys and the texts, in this order. Nothing holds that nobody has said, however far
/// the writing comes: the program has one permission less then, and never one more.
pub fn change(whose: Whose, record: &Record, word: Word, on: bool) -> Vec<(String, String)> {
    let before = record.said_by(whose).unwrap_or_default();
    let after = before.with(word, on);
    let mut values = values_at(whose, &record.place, after, &record.name, record.unsigned());
    if !before.may.beyond(after.may).is_empty() {
        // Less than before: that comes first.
        values.rotate_right(1);
    }
    values
}

/// The keys of a record, for whoever takes back all that it says. With the first one gone nothing is
/// said any more.
pub fn keys_of(whose: Whose, place: &str) -> [String; 5] {
    [MAY, ASKS, NAME, FROM, ID].map(|what| format!("{}/{place}/{what}", whose.branch()))
}

/// What the user agrees to when he installs a program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Agreed {
    /// What the program asks for that the version before has not asked for. For one that is new on the
    /// computer it is all.
    pub new: Asks,
    /// What was said for everybody before, and now with that.
    pub answered: Answered,
}

impl Agreed {
    /// `asks` is what the program asks for. `before` is what the version that it replaces has asked for, if it replaces
    /// one, and what an administrator has said about that.
    ///
    /// Who has said no once is not overruled by the next version: that is about what is new.
    pub fn to(asks: Asks, before: Option<(Asks, Option<Answered>)>) -> Self {
        let Some((had, said)) = before else {
            return Self { new: asks, answered: Answered { about: asks, may: asks } };
        };
        let said = said.unwrap_or_default();
        let new = asks.beyond(had.with(said.about));
        Self { new, answered: said.then(Answered { about: new, may: new }) }
    }

    /// Whether there is anything to be written down.
    pub fn is_something(&self) -> bool {
        !self.answered.about.is_empty()
    }

    /// The keys and the texts for the program at this place, in the order in which they are written.
    pub fn values(&self, place: &str, name: &str, unsigned: Option<Unsigned<'_>>) -> Vec<(String, String)> {
        values_at(Whose::Computer, place, self.answered, name, unsigned)
    }
}

/// The records about what was in one of these `files` until now, unless that is the program at `place`: another one
/// has been installed over it, and the one before is gone.
fn before<'a>(files: &[&str], place: &str, held: &'a [(String, String)]) -> impl Iterator<Item = Record> + use<'a> {
    let files: Vec<String> = files.iter().map(|file| kept(file, MOST_PATH_BYTES)).collect();
    let place = String::from(place);
    let was_there = move |record: &Record| {
        let is_it = |from: &str| files.iter().any(|file| file.eq_ignore_ascii_case(from));
        !record.place.eq_ignore_ascii_case(&place) && record.from.as_deref().is_some_and(is_it)
    };
    each(held).filter(was_there)
}

/// The keys of what was said for everybody about the program that was in one of these `files` until now, unless
/// that is the one at `place`.
pub fn gone_with(files: &[&str], place: &str, held: &[(String, String)]) -> Vec<String> {
    let gone = before(files, place, held).filter(|record| record.common.is_some());
    gone.flat_map(|record| keys_of(Whose::Computer, &record.place)).collect()
}

/// What is to be done so that a program goes on with what was said about the one before it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TakenOver {
    /// The keys and the texts to be written, in this order.
    pub values: Vec<(String, String)>,
    /// The keys that go then.
    pub gone: Vec<String>,
}

/// What the user has said for himself about the version before of the program at `place`, which was
/// installed with this `id`. So what he has refused stays refused, as it does with a program that is known by
/// who has signed it. `file` is where the new one is, if that is what it is known by.
///
/// The version before is the one that was in one of these `files` until now. It can have been in
/// another folder, or under another name, and whoever comes later than the one who has replaced it knows nothing
/// of that: then it is the one with the same id. That one may have been removed long ago, and this be a program of somebody
/// else with its id. So of what was said about it only a no holds, and about the rest the user is asked again.
///
/// `None` if he has said nothing about any of them, or has said something about the new one already.
pub fn taken_over(files: &[&str], id: &str, place: &str, file: Option<&str>, held: &[(String, String)]) -> Option<TakenOver> {
    let of_user = |record: &Record| record.own.is_some();
    let is_it = |record: &Record| record.place.eq_ignore_ascii_case(place);
    if let Some(record) = each(held).filter(of_user).find(is_it) {
        // One that was written down before an id was. The version after this one is to find it.
        let lacks_it = file.is_some() && record.id.is_none();
        let value = (format!("{}/{place}/{ID}", Whose::User.branch()), String::from(id));
        return lacks_it.then(|| TakenOver { values: Vec::from([value]), gone: Vec::new() });
    }
    let mut here: Vec<Record> = before(files, place, held).filter(of_user).collect();
    here.sort_by_key(in_order);
    let has_id = |record: &Record| record.id.as_deref().is_some_and(|known| known.eq_ignore_ascii_case(id));
    let is_another = |record: &Record| has_id(record) && !here.iter().any(|known| known.place == record.place);
    let mut others: Vec<Record> = each(held).filter(of_user).filter(is_another).collect();
    others.sort_by_key(in_order);
    let said = here.iter().filter_map(|record| record.own);
    let refused = others.iter().filter_map(|record| record.own).map(Answered::only_refused);
    let name = &here.iter().chain(&others).next()?.name;
    let said = said.chain(refused).reduce(Answered::and)?;
    let unsigned = file.map(|file| Unsigned { file, id });
    let values = if said.about.is_empty() { Vec::new() } else { values_at(Whose::User, place, said, name, unsigned) };
    Some(TakenOver { values, gone: here.iter().chain(&others).flat_map(|record| keys_of(Whose::User, &record.place)).collect() })
}

#[cfg(test)]
mod tests;
