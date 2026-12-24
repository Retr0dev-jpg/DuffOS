//! The users of the computer of a scenario (`option users`). Their list and their folders
//! are on the volume as the system itself would have left them there.
//!
//! The passwords are kept in the weakest way there is. How strong it is stands beside each
//! of them, so the system does with these what it does with any other, in a moment.

use duffos_guard::homes::{COPY, FILE};
use duffos_guard::users::{Kind, New, Password, Users};
use duffos_guard::view::{KEPT_BIN, KEPT_REGISTRY, View, home_of, kept_of};
use duffos_secrets::password::{self, Strength};

use crate::Result;

const WEAKEST: Strength = Strength { memory_kib: 1024, rounds: 1 };

/// Adds the user that a script calls `<name>[:<password>][:standard]`, as `Anna:secret` or
/// `Bruno::standard`.
pub fn add(users: &mut Users, words: &str) -> Result<()> {
    let mut words = words.split(':');
    let name = words.next().unwrap_or_default();
    let kept = match words.next() {
        None | Some("") => Password::None,
        Some(password) => {
            let mut memory = vec![Default::default(); WEAKEST.memory_kib as usize];
            // The same each time, so that the same script has the same disk.
            let salt = [users.len() as u8; 16];
            let kept = password::make(password.as_bytes(), salt, WEAKEST, &mut memory);
            Password::Hash(kept.map_err(|error| format!("the password of {name}: {error:?}"))?)
        }
    };
    let kind = match (words.next(), words.next()) {
        (None, _) => Kind::Administrator,
        (Some("standard"), None) => Kind::Standard,
        _ => return Err("a user is <name>[:<password>][:standard]".into()),
    };
    if users.is_empty() && kind == Kind::Standard {
        return Err(format!("{name} is the first user, who is an administrator").into());
    }
    let picture = users.len() as u8;
    let new = New { name: name.into(), kind, picture, password: kept };
    users.add(new, |_| false).map_err(|error| format!("the user {name:?}: {}", error.words()))?;
    // Nothing is left to do for the system: the files are put on the disk as his.
    users.has_moved();
    Ok(())
}

/// Where the files of the user of the computer are: those of the first one, or in `/Home`.
pub fn view(users: &Users) -> View {
    users.iter().next().map_or(View::without_accounts(), |first| View::of_user(first.number, &first.folder))
}

/// The folders that each user has.
pub fn folders(users: &Users) -> impl Iterator<Item = String> {
    users.iter().flat_map(|user| {
        let kept = kept_of(user.number);
        [home_of(&user.folder), format!("{kept}/{KEPT_REGISTRY}"), format!("{kept}/{KEPT_BIN}")]
    })
}

/// The files that say who the users are, both the same.
pub fn lists(users: &Users) -> impl Iterator<Item = (&'static str, String)> {
    [FILE, COPY].into_iter().filter(|_| !users.is_empty()).map(|file| (file, users.to_text()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn users(words: &[&str]) -> Result<Users> {
        let mut users = Users::default();
        words.iter().try_for_each(|words| add(&mut users, words)).map(|()| users)
    }

    #[test]
    fn a_script_says_who_uses_the_computer() {
        let users = users(&["Anna:secret", "Bruno::standard", "Eve Rossi"]).unwrap();
        let said: Vec<_> = users.iter().map(|user| (user.name.as_str(), user.folder.as_str(), user.kind)).collect();
        assert_eq!(
            said,
            [
                ("Anna", "anna", Kind::Administrator),
                ("Bruno", "bruno", Kind::Standard),
                ("Eve Rossi", "everossi", Kind::Administrator)
            ]
        );
        let kept = |number| users.get(number).unwrap().password.hash();
        let mut memory = vec![Default::default(); WEAKEST.memory_kib as usize];
        assert_eq!(password::check(b"secret", kept(1).unwrap(), &mut memory), Ok(true));
        assert_eq!((kept(2), kept(3)), (None, None));

        // The system reads the list as it is, and has nothing to move.
        let [(_, list), (_, copy)] = lists(&users).collect::<Vec<_>>().try_into().unwrap();
        assert_eq!(Users::parse(list.as_bytes()), Ok(users.clone()));
        assert_eq!(list, copy);
        assert!(!users.is_moving());
        assert_eq!(view(&users).to_disk("/Home/Desktop"), "/Users/anna/Desktop");
        assert_eq!(folders(&users).nth(2).as_deref(), Some("/System/Users/1/Recycle"));
    }

    #[test]
    fn what_is_no_user_is_refused() {
        for wrong in [&["Anna:secret:guest"][..], &[""], &["Bruno::standard"], &["Anna", "anna"], &["Anna:a:standard:b"]] {
            assert!(users(wrong).is_err(), "{wrong:?}");
        }
        assert!(lists(&Users::default()).next().is_none());
        assert_eq!(view(&Users::default()), View::without_accounts());
    }
}
