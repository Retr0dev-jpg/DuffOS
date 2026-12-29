use std::collections::BTreeMap;

use duffos_audio::RATE;

use super::*;
use crate::testing::{Ear, Song, song};

/// A disk with songs on it that are made up. The third letter of a name says what happens.
#[derive(Default)]
struct Disk {
    songs: BTreeMap<String, Song>,
    /// The next song that is asked for is called off.
    is_called_off: bool,
    is_gone: bool,
    opened: Vec<String>,
}

const GONE: &str = "the disk is gone";

impl Files for Disk {
    type Why = &'static str;

    fn open(&mut self, path: &str) -> Result<Box<dyn Source>, Option<&'static str>> {
        self.opened.push(path.into());
        if core::mem::take(&mut self.is_called_off) {
            return Err(None);
        }
        if self.is_gone {
            return Err(Some(GONE));
        }
        let song = self.songs.get(path).ok_or(Some("there is no such song"))?;
        Ok(Box::new(song.clone()))
    }

    fn why(&mut self, _: MediaError) -> &'static str {
        if self.is_gone { GONE } else { "it breaks off" }
    }

    fn may_be_over(why: &&'static str) -> bool {
        [GONE, "the disk stutters"].contains(why)
    }

    fn is_gone(why: &&'static str) -> bool {
        *why == GONE
    }
}

/// So many tenths of a second.
fn tenths(count: u64) -> u64 {
    count * u64::from(RATE) / 10
}

/// Three songs, of two, three and one seconds.
fn disk() -> Disk {
    let songs = [("a", 20), ("b", 30), ("c", 10)].into_iter().zip(1..);
    let songs = songs.map(|((name, len), mark)| (name.into(), song(mark, RATE, tenths(len)))).collect();
    Disk { songs, ..Disk::default() }
}

fn player(disk: Disk, files: &[&str]) -> (Player<Ear, Disk>, Ear) {
    let ear = Ear::new();
    let mut player = Player::new(ear.clone(), disk);
    player.set_list(files.iter().map(|&file| file.into()));
    (player, ear)
}

/// Lets so many hundredths of a second go by.
fn pass(player: &mut Player<Ear, Disk>, ear: &Ear, hundredths: usize) {
    for _ in 0..hundredths {
        for turn in 0.. {
            assert!(turn < 1_000, "it does not come to rest");
            if player.work() != Some(0) {
                break;
            }
        }
        ear.listen(1);
    }
}

/// What is heard, whether it is, and where it is, in hundredths of a second.
fn seen(player: &mut Player<Ear, Disk>) -> (String, Now, u64) {
    let shown = player.shown();
    (shown.path.unwrap_or_default(), shown.now, shown.ms / 10)
}

fn file(path: &str, why: &'static str) -> Option<Wrong<&'static str, std::convert::Infallible>> {
    Some(Wrong::File { path: path.into(), why })
}

#[test]
fn the_list_from_its_beginning_to_its_end() {
    let (mut player, ear) = player(disk(), &["a", "b", "c"]);
    assert_eq!(seen(&mut player), (String::new(), Now::Stopped, 0));
    // Whoever only presses the button hears the first one.
    player.toggle();
    pass(&mut player, &ear, 150);
    assert_eq!(seen(&mut player), ("a".into(), Now::Playing, 150));
    assert_eq!((player.list().current(), player.shown().info.unwrap().frames), (Some(0), Some(tenths(20))));
    pass(&mut player, &ear, 100);
    assert_eq!((seen(&mut player), player.list().current()), (("b".into(), Now::Playing, 50), Some(1)));
    pass(&mut player, &ear, 300);
    assert_eq!(seen(&mut player), ("c".into(), Now::Playing, 50));
    pass(&mut player, &ear, 60);
    // The last one is still to be seen, and begins again.
    assert_eq!((seen(&mut player), player.shown().info.is_some()), (("c".into(), Now::Stopped, 0), true));
    assert_eq!(ear.heard().len() as u64, tenths(60) + 480);
    player.toggle();
    pass(&mut player, &ear, 20);
    assert_eq!(seen(&mut player), ("c".into(), Now::Playing, 20));
}

#[test]
fn again_and_again() {
    let (mut player, ear) = player(disk(), &["b", "c"]);
    player.set_repeat(Repeat::One);
    player.play(1);
    pass(&mut player, &ear, 350);
    assert_eq!((seen(&mut player), player.list().current()), (("c".into(), Now::Playing, 50), Some(1)));
    // It is not one that begins anew each time: nothing is missing between the two.
    assert_eq!(ear.heard().len() as u64, tenths(35));
    // What is on its way already is heard once more.
    player.set_repeat(Repeat::All);
    pass(&mut player, &ear, 200);
    assert_eq!(seen(&mut player), ("b".into(), Now::Playing, 50));
}

#[test]
fn a_song_of_no_length_is_not_played_again_and_again() {
    let mut disk = disk();
    disk.songs.insert("empty".into(), song(9, RATE, 0));
    let (mut player, ear) = player(disk, &["empty"]);
    for repeat in [Repeat::One, Repeat::All] {
        player.set_repeat(repeat);
        player.play(0);
        pass(&mut player, &ear, 10);
        assert_eq!(player.shown().now, Now::Stopped);
        assert_eq!(player.shown().wrong, file("empty", "it breaks off"));
    }
}

#[test]
fn what_the_buttons_do() {
    let (mut player, ear) = player(disk(), &["a", "b", "c"]);
    player.play(0);
    player.next();
    pass(&mut player, &ear, 10);
    assert_eq!(seen(&mut player), ("b".into(), Now::Playing, 10));
    player.toggle();
    pass(&mut player, &ear, 50);
    // One block more was heard while it became silent; so it is after a jump.
    assert_eq!(seen(&mut player), ("b".into(), Now::Paused, 11));
    // In another place it is still stopped. Another song is heard at once.
    player.seek(2_000);
    pass(&mut player, &ear, 50);
    assert_eq!(seen(&mut player), ("b".into(), Now::Paused, 200));
    player.toggle();
    pass(&mut player, &ear, 11);
    assert_eq!(seen(&mut player).0, "b");
    player.toggle();
    player.previous();
    pass(&mut player, &ear, 10);
    assert_eq!(seen(&mut player).0, "a");
    // In front of the first there is none.
    player.previous();
    pass(&mut player, &ear, 5);
    assert_eq!(seen(&mut player), ("a".into(), Now::Playing, 6));
    player.play(2);
    player.next();
    pass(&mut player, &ear, 5);
    assert_eq!(seen(&mut player), ("c".into(), Now::Playing, 6));
    player.stop();
    pass(&mut player, &ear, 5);
    assert_eq!(seen(&mut player), ("c".into(), Now::Stopped, 0));
    // From somewhere in the middle, once it is over.
    player.seek(500);
    pass(&mut player, &ear, 10);
    assert_eq!(seen(&mut player), ("c".into(), Now::Playing, 60));
}

#[test]
fn back_in_a_song_when_the_next_one_is_there_already() {
    let (mut player, ear) = player(disk(), &["a", "b"]);
    player.play(0);
    pass(&mut player, &ear, 170);
    assert_eq!((seen(&mut player).0, player.files.opened.len()), ("a".into(), 2));
    player.seek(500);
    pass(&mut player, &ear, 10);
    assert_eq!(seen(&mut player), ("a".into(), Now::Playing, 61));
    pass(&mut player, &ear, 150);
    assert_eq!(seen(&mut player), ("b".into(), Now::Playing, 10));
    player.play(0);
    pass(&mut player, &ear, 170);
    player.toggle();
    player.seek(1_000);
    pass(&mut player, &ear, 10);
    assert_eq!(seen(&mut player), ("a".into(), Now::Paused, 101));
}

#[test]
fn a_file_that_cannot_be_played() {
    let (mut player, ear) = player(disk(), &["x", "a", "y", "z", "c"]);
    // Asked for, it is where it ends, and the reason is said.
    player.play(0);
    pass(&mut player, &ear, 10);
    assert_eq!((seen(&mut player), player.shown().wrong), (("x".into(), Now::Stopped, 0), file("x", "there is no such song")));
    assert!(player.list().is_bad(0) && player.shown().info.is_none());
    // The next one is another matter.
    player.next();
    assert_eq!(player.shown().wrong, None);
    pass(&mut player, &ear, 210);
    // What only follows is passed over.
    assert_eq!((seen(&mut player), player.shown().wrong), (("c".into(), Now::Playing, 10), file("z", "there is no such song")));
    assert_eq!([0, 1, 2, 3, 4].map(|at| player.list().is_bad(at)), [true, false, true, true, false]);
    // Nothing but such files, round and round: that comes to an end as well.
    player.set_repeat(Repeat::All);
    player.set_list(["x", "y", "z"].map(String::from));
    player.play(1);
    pass(&mut player, &ear, 10);
    assert_eq!(seen(&mut player), ("y".into(), Now::Stopped, 0));
}

#[test]
fn a_disk_that_goes_and_comes_back() {
    let (mut player, ear) = player(disk(), &["a", "x", "b", "c"]);
    player.play(0);
    player.files.is_gone = true;
    pass(&mut player, &ear, 210);
    // The song is over. The one behind it was tried and is named, and no other.
    assert_eq!((seen(&mut player), player.shown().wrong), (("a".into(), Now::Stopped, 0), file("x", GONE)));
    assert_eq!(player.files.opened, ["a", "x"]);
    assert_eq!([0, 1, 2, 3].map(|at| player.list().is_bad(at)), [false; 4]);
    // Whoever tries it too early is told, and has lost nothing.
    player.toggle();
    assert_eq!((seen(&mut player), player.shown().wrong), (("a".into(), Now::Stopped, 0), file("a", GONE)));
    player.files.is_gone = false;
    player.toggle();
    pass(&mut player, &ear, 210);
    // What could not be read for want of the disk follows again. The other one is missing still.
    assert_eq!(seen(&mut player), ("b".into(), Now::Playing, 10));
    assert_eq!([0, 1, 2, 3].map(|at| player.list().is_bad(at)), [false, true, false, false]);
    // That one song is missing says nothing about the others: what is known of them stays.
    player.play(1);
    player.play(3);
    assert!(player.list().is_bad(1));
}

/// The disk goes while a song is read, and while the one behind it is.
#[test]
fn a_disk_that_goes_in_the_middle_of_a_song() {
    // More than a second is read ahead: both break off behind that.
    for (broken, mark, len, at, heard) in [("a", 1, 20, 16, 16), ("b", 2, 30, 12, 32)] {
        let mut disk = disk();
        disk.songs.insert(broken.into(), song(mark, RATE, tenths(len)).broken(tenths(at)));
        let (mut player, ear) = player(disk, &["a", "b", "c"]);
        player.play(0);
        // By then something is read of the second one as well.
        pass(&mut player, &ear, if broken == "a" { 1 } else { 150 });
        player.files.is_gone = true;
        pass(&mut player, &ear, if broken == "a" { 30 } else { 60 });
        assert_eq!((seen(&mut player).1, player.shown().wrong), (Now::Playing, file(broken, GONE)));
        // Whoever changes what follows has it looked for once more, and no other song is named.
        player.set_repeat(Repeat::All);
        pass(&mut player, &ear, 300);
        // What was read is heard, and that is the end.
        assert_eq!((seen(&mut player), player.shown().wrong), ((broken.into(), Now::Stopped, 0), file(broken, GONE)));
        assert_eq!(ear.heard().len() as u64, tenths(heard) + 480, "{broken}");
        assert_eq!([0, 1, 2].map(|at| player.list().is_bad(at)), [false; 3]);
        // The same disk again, and everything is as it was.
        player.files.is_gone = false;
        player.files.songs.insert(broken.into(), song(mark, RATE, tenths(len)));
        player.play(0);
        pass(&mut player, &ear, 510);
        assert_eq!((seen(&mut player), player.shown().wrong), (("c".into(), Now::Playing, 10), None));
    }
}

/// It is back before the song that is heard is over: the next one follows after all, and
/// nothing is wrong any more.
#[test]
fn a_disk_that_was_gone_for_a_moment() {
    let (mut player, ear) = player(disk(), &["a", "b"]);
    player.play(0);
    player.files.is_gone = true;
    pass(&mut player, &ear, 150);
    assert_eq!((seen(&mut player).1, player.shown().wrong), (Now::Playing, file("b", GONE)));
    player.files.is_gone = false;
    player.set_list(["a", "b"].map(String::from));
    pass(&mut player, &ear, 60);
    assert_eq!((seen(&mut player), player.shown().wrong), (("b".into(), Now::Playing, 10), None));
}

#[test]
fn a_file_that_breaks_off() {
    let mut disk = disk();
    disk.songs.insert("a".into(), song(1, RATE, tenths(20)).broken(tenths(5)));
    let (mut player, ear) = player(disk, &["a", "b"]);
    player.play(0);
    pass(&mut player, &ear, 60);
    assert_eq!((seen(&mut player), player.shown().wrong), (("b".into(), Now::Playing, 10), file("a", "it breaks off")));
    assert!(player.list().is_bad(0));
}

#[test]
fn what_was_called_off_is_no_error() {
    // Something else is wanted: this one is not opened again.
    let (mut player, ear) = player(disk(), &["a", "b", "c"]);
    player.files.is_called_off = true;
    player.play(0);
    assert_eq!((seen(&mut player), player.shown().wrong), (("a".into(), Now::Stopped, 0), None));
    player.stop();
    pass(&mut player, &ear, 10);
    assert_eq!((seen(&mut player).1, player.files.opened.len()), (Now::Stopped, 1));
    // The next song is still there when what called it off has come to nothing.
    player.play(1);
    player.files.is_called_off = true;
    pass(&mut player, &ear, 310);
    assert_eq!((seen(&mut player), player.files.opened.len()), (("c".into(), Now::Playing, 10), 4));
}

#[test]
fn what_is_called_off_for_nothing_is_played_after_all() {
    let (mut player, ear) = player(disk(), &["a", "b", "c"]);
    player.files.is_called_off = true;
    player.play(2);
    // There is none behind the last one, so it was called off for nothing.
    player.next();
    pass(&mut player, &ear, 10);
    assert_eq!((seen(&mut player), player.files.opened.len()), (("c".into(), Now::Playing, 10), 2));
    // The same with a place in a song that is over.
    pass(&mut player, &ear, 100);
    assert_eq!(seen(&mut player).1, Now::Stopped);
    player.files.is_called_off = true;
    player.seek(500);
    pass(&mut player, &ear, 10);
    assert_eq!(seen(&mut player), ("c".into(), Now::Playing, 60));
}

#[test]
fn a_song_with_nothing_in_it_ends_it_if_it_was_asked_for() {
    let mut disk = disk();
    disk.songs.insert("empty".into(), song(9, RATE, 0));
    disk.songs.insert("empty 2".into(), song(9, RATE, 0));
    let (mut player, ear) = player(disk, &["empty", "c", "empty 2", "a"]);
    player.play(0);
    pass(&mut player, &ear, 10);
    assert_eq!((seen(&mut player), player.shown().wrong), (("empty".into(), Now::Stopped, 0), file("empty", "it breaks off")));
    // In the middle of others it is passed over.
    player.next();
    pass(&mut player, &ear, 110);
    assert_eq!((seen(&mut player), player.shown().wrong), (("a".into(), Now::Playing, 10), file("empty 2", "it breaks off")));
}

#[test]
fn what_comes_next_is_said_while_the_last_song_is_nearly_over() {
    // It is read to its end by then, and nothing was to follow it.
    let (mut player, ear) = player(disk(), &["b", "c"]);
    player.play(1);
    pass(&mut player, &ear, 50);
    player.set_repeat(Repeat::All);
    pass(&mut player, &ear, 60);
    assert_eq!(seen(&mut player), ("b".into(), Now::Playing, 10));
    assert_eq!(ear.heard().len() as u64, tenths(11));
    // There is another file behind it all at once.
    player.set_repeat(Repeat::Off);
    player.play(1);
    pass(&mut player, &ear, 50);
    player.set_list(["b", "c", "a"].map(String::from));
    pass(&mut player, &ear, 60);
    assert_eq!(seen(&mut player), ("a".into(), Now::Playing, 10));
}

#[test]
fn the_same_file_twice_is_there_once() {
    let (mut player, ear) = player(disk(), &["c", "c", "a", "c"]);
    assert_eq!(player.list().paths().collect::<Vec<_>>(), ["c", "a"]);
    player.play(0);
    pass(&mut player, &ear, 310);
    // Else it would go from the first to the second, which has the same name, for ever.
    assert_eq!((seen(&mut player), player.files.opened.len()), (("a".into(), Now::Stopped, 0), 2));
}

#[test]
fn another_place_in_a_song_that_is_not_in_the_list_any_more() {
    let (mut player, ear) = player(disk(), &["b", "c"]);
    player.play(0);
    pass(&mut player, &ear, 10);
    player.set_list(["c".into()]);
    player.seek(1_000);
    pass(&mut player, &ear, 10);
    assert_eq!(seen(&mut player), ("b".into(), Now::Playing, 111));
}

#[test]
fn another_list_while_a_song_is_heard() {
    let (mut player, ear) = player(disk(), &["a", "b", "c"]);
    player.play(1);
    pass(&mut player, &ear, 10);
    player.set_list(["b", "a"].map(String::from));
    pass(&mut player, &ear, 300);
    assert_eq!((seen(&mut player), player.list().current()), (("a".into(), Now::Playing, 10), Some(1)));
    // It is not in the list any more, and still heard to its end.
    player.set_list(["c".into()]);
    pass(&mut player, &ear, 100);
    assert_eq!((seen(&mut player), player.list().current()), (("a".into(), Now::Playing, 110), None));
}
