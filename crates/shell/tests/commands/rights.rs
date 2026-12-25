//! `rights`, on a volume that says whose its files are.

use std::collections::BTreeMap;

use duffos_fs::Access;
use duffos_shell::Shell;

use crate::common::TestEnv;

/// A computer with two users, where /letters is Anna's, with a file of Bruno in it.
fn with_users() -> (TestEnv, Shell) {
    let (mut env, mut shell) = (TestEnv::new(), Shell::new());
    env.quiet(&mut shell, "mkdir letters letters/old; touch letters/plan.txt letters/old/first.txt /system.txt");
    env.users = vec![(1, "Anna".into()), (2, "Bruno".into())];
    env.rights = Some(BTreeMap::from([
        ("/letters/plan.txt".into(), Access { owner: 2, mode: 7 }),
        ("/system.txt".into(), Access { owner: 0, mode: 7 }),
    ]));
    (env, shell)
}

#[test]
fn rights_are_shown_for_what_is_named_and_for_everything_in_it() {
    let (mut env, mut shell) = with_users();
    assert_eq!(
        env.run(&mut shell, "rights letters LETTERS/PLAN.txt /system.txt"),
        "rw rw  Anna              letters\n\
         rw r-  Bruno             LETTERS/PLAN.txt\n\
         rw r-  DuffOS            /system.txt\n"
    );
    assert_eq!(
        env.run(&mut shell, "rights -r letters"),
        "rw rw  Anna              letters\n\
         rw rw  Anna              letters/old\n\
         rw rw  Anna              letters/old/first.txt\n\
         rw r-  Bruno             letters/plan.txt\n"
    );
    // Whoever is gone has left a number behind, and without accounts there are no names.
    env.users.pop();
    let gone = env.run(&mut shell, "rights letters/plan.txt");
    assert!(gone.contains("  a user who is gone (2)  "), "{gone}");
    env.users.clear();
    let nobody = env.run(&mut shell, "rights letters");
    assert!(nobody.contains("  whoever uses the computer  "), "{nobody}");
}

#[test]
fn rights_are_changed_for_the_owner_and_for_the_others() {
    let (mut env, mut shell) = with_users();
    env.quiet(&mut shell, "rights -o r -a - letters/plan.txt");
    assert_eq!(env.run(&mut shell, "rights letters/plan.txt"), "r- --  Bruno             letters/plan.txt\n");
    env.quiet(&mut shell, "rights -r -a r letters");
    assert_eq!(
        env.run(&mut shell, "rights -r letters"),
        "rw r-  Anna              letters\n\
         rw r-  Anna              letters/old\n\
         rw r-  Anna              letters/old/first.txt\n\
         r- r-  Bruno             letters/plan.txt\n"
    );
    env.quiet(&mut shell, "rights -u bruno letters");
    env.quiet(&mut shell, "rights -u DuffOS letters/old");
    assert_eq!(
        env.run(&mut shell, "rights letters letters/old"),
        "rw r-  Bruno             letters\nrw r-  DuffOS            letters/old\n"
    );
}

#[test]
fn what_cannot_be_said_or_done_is_told() {
    let (mut env, mut shell) = with_users();
    let missing = env.run(&mut shell, "rights -r; echo $?");
    assert!(missing.starts_with("rights: missing path (usage: rights [-r] [-o <rights>]") && missing.ends_with("\n2\n"));
    let mut told = |line: &str| {
        let said = env.run(&mut shell, line);
        assert_eq!(env.run(&mut shell, "echo $?"), "1\n", "{line}: {said}");
        said
    };
    assert_eq!(told("rights -o rwx letters"), "rights: rwx: rights are rw, r, w, or - for nothing\n");
    assert_eq!(told("rights -u Eve letters"), "rights: Eve: there is no such user\n");
    assert_eq!(told("rights nothing"), "rights: nothing: no such file or folder\n");
    assert_eq!(told("rights -a r nothing"), "rights: nothing: no such file or folder\n");
    // The others are done all the same.
    let refused = told("rights -a - /system.txt letters");
    assert_eq!(refused, "rights: /system.txt: not allowed (only an administrator may do this)\n");
    assert_eq!(env.run(&mut shell, "rights letters"), "rw --  Anna              letters\n");
    env.rights = None;
    assert_eq!(
        env.run(&mut shell, "rights letters"),
        "rights: letters: unsupported volume (FAT32 has no place for the rights of a file)\n"
    );
}
