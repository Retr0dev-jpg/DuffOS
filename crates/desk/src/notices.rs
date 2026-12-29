//! Notices: what the system and the programs tell the user in a corner of the
//! screen. Which of them are on the screen, for how long, and which are only
//! in the list that is kept of them.
//!
//! What a notice looks like and where it stands is up to the desktop, which
//! also has the clock and the mouse. Here is what follows from them. A notice
//! is on the screen for a while ([`SHOWN_MS`]), or, if something is wrong,
//! until the user answers it; at most [`SHOWN`] are there at the same time.
//! A new one makes older ones go if it has to, but one about something that is
//! wrong only goes for another such one: whatever matters less is in the list
//! at once if there is no place beside it.
//! All are kept, up to [`KEPT`], until the user clears the list or the system
//! ends. One that has gone from the screen by itself has been missed, as far as
//! anybody can know, and stays so until the user has looked at the list.
//!
//! While the pointer is on one of them, time stands still for all, and nothing
//! moves: the user is about to click.

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;

/// The most notices on the screen at the same time.
pub const SHOWN: usize = 3;
/// The most that are kept.
pub const KEPT: usize = 50;
/// How long one is on the screen, in milliseconds.
pub const SHOWN_MS: u64 = 8000;
/// A program can tell so many things within [`SPAN_MS`], and no more.
pub const AT_ONCE: usize = 5;
pub const SPAN_MS: u64 = 10_000;
/// The longest title, in characters.
pub const TITLE_CHARS: usize = 80;

/// How much a notice matters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    /// Good to know.
    #[default]
    Info,
    /// Something needs attention.
    Warning,
    /// Something is wrong: it stays on the screen until the user answers it.
    Problem,
}

/// What a notice says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words {
    /// What happened, in one line. Empty for a few notices of the system that
    /// are nothing but a sentence.
    pub title: String,
    /// What there is to say about it, in as many lines as it was given.
    pub text: String,
}

impl Words {
    /// Takes the words apart that a program handed over: the first line is the
    /// title, the others are the text. Characters that are none are left out.
    /// `None` if there is no title.
    pub fn read(words: &str) -> Option<Self> {
        let clean = |line: &str| -> String {
            let line: String = line.chars().map(|ch| if ch == '\t' { ' ' } else { ch }).filter(|ch| !ch.is_control()).collect();
            String::from(line.trim())
        };
        let (title, text) = words.split_once('\n').unwrap_or((words, ""));
        let title: String = clean(title).chars().take(TITLE_CHARS).collect();
        if title.is_empty() {
            return None;
        }
        let lines: Vec<String> = text.trim().split('\n').map(clean).collect();
        Some(Self { title: String::from(title.trim_end()), text: lines.join("\n") })
    }

    /// All of it in one line, for whoever reads it out.
    pub fn in_one_line(&self) -> String {
        let mut line = self.title.clone();
        if !self.title.is_empty() && !self.text.is_empty() {
            line.push_str(". ");
        }
        for (place, word) in self.text.split_whitespace().enumerate() {
            if place > 0 {
                line.push(' ');
            }
            line.push_str(word);
        }
        line
    }
}

/// Where a notice is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// Nobody has looked yet whether it can be shown.
    Waiting,
    /// On the screen, until this moment; without one, until it is answered.
    OnScreen(Option<u64>),
    /// In the list only, and the user has not looked at it.
    Missed,
    /// In the list only, and the user has looked at it.
    Seen,
}

/// A notice, with whatever the desktop knows about it besides: `about`.
#[derive(Clone, Debug)]
pub struct Notice<T> {
    /// Its number, which no other one had since the start of the system.
    pub number: u32,
    pub kind: Kind,
    pub words: Words,
    pub about: T,
    state: State,
    /// It is on the screen, or has been.
    was_shown: bool,
}

/// What is to become of new notices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Welcome {
    /// They come on the screen.
    Show,
    /// The user does not want to be disturbed: they go into the list only.
    Keep,
    /// The user has the list in front of him, and sees them there.
    Seen,
}

/// Whether there is a place on the screen for one more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Free,
    /// Not as long as the user has the pointer on one of those that are there.
    Later,
    /// Not beside what is wrong and was not answered yet.
    Never,
}

/// The notices of the system.
pub struct Notices<T> {
    /// All that are kept, the oldest first.
    kept: VecDeque<Notice<T>>,
    /// The number of the last one.
    last: u32,
    /// How many were on the screen since the start.
    shown: usize,
    /// When [`Self::pass`] last looked at the time.
    looked: u64,
}

/// A list one of whose notices the user looks at has changed: how much further down in it that notice begins now,
/// or further up if that is less than nothing. By so much the list has to be moved for it to stay where it is on
/// the screen, or a click that was meant for it lands on another one.
///
/// Each notice of `before` and `after` is its number and where it begins, the newest first; `at` is the
/// place of that notice in `before`. If it is gone, the one above it stays where it is, so that those
/// below come up to its place, and if none above it is left, one below it. `None` if nothing of the list is left.
pub fn moved_down(before: &[(u32, i32)], at: usize, after: &[(u32, i32)]) -> Option<i32> {
    let (above, below) = before.split_at((at + 1).min(before.len()));
    above.iter().rev().chain(below).find_map(|&(number, top)| {
        let &(_, now) = after.iter().find(|(other, _)| *other == number)?;
        Some(now - top)
    })
}

impl<T> Default for Notices<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> Notices<T> {
    pub const fn new() -> Self {
        Self {
            kept: VecDeque::new(),
            last: 0,
            shown: 0,
            looked: 0,
        }
    }

    /// Takes the memory for all that are kept, once and for good: programs bring notices about, and those must not need
    /// more of it when there is none.
    pub fn make_room(&mut self) {
        self.kept.reserve_exact(KEPT);
    }

    /// Takes in a notice and gives it a number. It waits for
    /// [`Self::take_in`].
    pub fn add(&mut self, kind: Kind, words: Words, about: T) -> u32 {
        if self.kept.len() >= KEPT {
            // The oldest makes room. One that is on the screen stays as long as
            // there is another.
            let oldest = self.kept.iter().position(|notice| !notice.is_on_screen()).unwrap_or(0);
            self.kept.remove(oldest);
        }
        self.last = self.last.wrapping_add(1);
        self.kept.push_back(Notice {
            number: self.last,
            kind,
            words,
            about,
            state: State::Waiting,
            was_shown: false,
        });
        self.last
    }

    /// Whether there are notices that [`Self::take_in`] has not dealt with.
    pub fn is_waiting(&self) -> bool {
        self.kept.iter().any(|notice| notice.state == State::Waiting)
    }

    /// Deals with the notices that are new, and returns their numbers. If they
    /// are to be shown, there have to be a place and room: `height` says how
    /// much one takes of `room`. Older ones leave the screen for them, those
    /// first that are no problem; a problem leaves it for another one only, and
    /// what finds no place beside it goes into the list. While the user has the
    /// pointer on one (`held`) none leaves, and what finds no place waits.
    pub fn take_in(
        &mut self,
        now: u64,
        welcome: Welcome,
        held: bool,
        room: i32,
        height: impl Fn(&Notice<T>) -> i32,
    ) -> Vec<u32> {
        if !self.kept.iter().any(Notice::is_on_screen) {
            self.looked = now;
        }
        let mut taken = Vec::new();
        for index in 0..self.kept.len() {
            if self.kept[index].state != State::Waiting {
                continue;
            }
            self.kept[index].state = match welcome {
                Welcome::Keep => State::Missed,
                Welcome::Seen => State::Seen,
                Welcome::Show => {
                    let (kind, wanted) = (self.kept[index].kind, height(&self.kept[index]));
                    match self.make_place(kind, wanted, held, room, &height) {
                        Place::Free => {
                            self.shown += 1;
                            self.kept[index].was_shown = true;
                            State::OnScreen((kind != Kind::Problem).then_some(now + SHOWN_MS))
                        }
                        Place::Later => break,
                        Place::Never => State::Missed,
                    }
                }
            };
            taken.push(self.kept[index].number);
        }
        taken
    }

    /// Sees to it that one more notice, of this kind and `wanted` high, has a
    /// place on the screen, if it can have one. A notice that is alone gets its
    /// place however high it is.
    fn make_place(
        &mut self,
        kind: Kind,
        wanted: i32,
        held: bool,
        room: i32,
        height: &impl Fn(&Notice<T>) -> i32,
    ) -> Place {
        // Whether there is a place beside those on the screen that `stays` says
        // stay there.
        let fits = |notices: &Self, stays: fn(&Notice<T>) -> bool| {
            let heights = notices.on_screen().filter(|notice| stays(notice)).map(height);
            let (count, taken) = heights.fold((0, 0), |(count, taken), one| (count + 1, taken + one));
            count == 0 || (count < SHOWN && taken + wanted <= room)
        };
        let is_problem = |notice: &Notice<T>| notice.kind == Kind::Problem;
        // Looked at first, so that nothing leaves the screen in vain.
        if kind != Kind::Problem && !fits(self, is_problem) {
            return Place::Never;
        }
        while !fits(self, |_| true) {
            if held {
                return Place::Later;
            }
            let on_screen = |notice: &Notice<T>| notice.is_on_screen();
            let goes = self
                .kept
                .iter()
                .position(|notice| on_screen(notice) && !is_problem(notice))
                .or_else(|| self.kept.iter().position(on_screen));
            if let Some(goes) = goes {
                self.kept[goes].state = State::Missed;
            }
        }
        Place::Free
    }

    /// Lets the time go on up to `now`, and returns the notices whose time on
    /// the screen is over. With the pointer on one of them (`held`) the time
    /// does not count.
    pub fn pass(&mut self, now: u64, held: bool) -> Vec<u32> {
        let passed = now.saturating_sub(self.looked);
        self.looked = now;
        let mut gone = Vec::new();
        for notice in &mut self.kept {
            if let State::OnScreen(Some(until)) = &mut notice.state {
                if held {
                    *until += passed;
                } else if *until <= now {
                    notice.state = State::Missed;
                    gone.push(notice.number);
                }
            }
        }
        gone
    }

    /// The notices on the screen, the oldest first.
    pub fn on_screen(&self) -> impl Iterator<Item = &Notice<T>> {
        self.kept.iter().filter(|notice| notice.is_on_screen())
    }

    /// Everything that is kept, the newest first.
    pub fn kept(&self) -> impl Iterator<Item = &Notice<T>> {
        self.kept.iter().rev()
    }

    /// The notice with this number, if it is still kept.
    pub fn get(&self, number: u32) -> Option<&Notice<T>> {
        self.kept.iter().find(|notice| notice.number == number)
    }

    /// The user has answered a notice: it leaves the screen, and has been
    /// looked at.
    pub fn answered(&mut self, number: u32) {
        if let Some(notice) = self.kept.iter_mut().find(|notice| notice.number == number) {
            notice.state = State::Seen;
        }
    }

    /// Takes a notice back, wherever it is. `false` if there is none with this
    /// number.
    pub fn withdraw(&mut self, number: u32) -> bool {
        let found = self.kept.iter().position(|notice| notice.number == number);
        found.is_some_and(|index| self.kept.remove(index).is_some())
    }

    /// Takes back all that are about something that is not there any more, wherever they are.
    /// Returns their numbers.
    pub fn withdraw_about(&mut self, is_over: impl Fn(&T) -> bool) -> Vec<u32> {
        let mut withdrawn = Vec::new();
        self.kept.retain(|notice| {
            let goes = is_over(&notice.about);
            withdrawn.extend(goes.then_some(notice.number));
            !goes
        });
        withdrawn
    }

    /// The user looks at the list: nothing in it has been missed, and nothing
    /// has to be on the screen besides.
    pub fn look(&mut self) {
        for notice in self.kept.iter_mut().filter(|notice| notice.state != State::Waiting) {
            notice.state = State::Seen;
        }
    }

    /// Throws all of them away.
    pub fn clear(&mut self) {
        self.kept.clear();
    }

    /// How many have been missed.
    pub fn missed(&self) -> usize {
        self.kept.iter().filter(|notice| notice.state == State::Missed).count()
    }

    /// How many were on the screen since the start.
    pub fn shown(&self) -> usize {
        self.shown
    }
}

impl<T> Notice<T> {
    /// Whether it is on the screen.
    pub fn is_on_screen(&self) -> bool {
        matches!(self.state, State::OnScreen(_))
    }

    /// Whether it is on the screen, or has been.
    pub fn was_shown(&self) -> bool {
        self.was_shown
    }
}

/// Sees to it that nobody tells the user too much at once.
pub struct Limit<K> {
    /// Who told something within the last [`SPAN_MS`], and when.
    told: VecDeque<(K, u64)>,
}

impl<K: PartialEq> Default for Limit<K> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: PartialEq> Limit<K> {
    pub const fn new() -> Self {
        Self { told: VecDeque::new() }
    }

    /// Whether `who` may tell something now. If so, it counts as told.
    pub fn allows(&mut self, who: K, now: u64) -> bool {
        while self.told.front().is_some_and(|(_, at)| now.saturating_sub(*at) >= SPAN_MS) {
            self.told.pop_front();
        }
        if self.told.iter().filter(|(other, _)| *other == who).count() >= AT_ONCE {
            return false;
        }
        self.told.push_back((who, now));
        true
    }
}

#[cfg(test)]
mod tests {
    use alloc::format;

    use super::*;

    /// Room for as many as there may be.
    const ROOM: i32 = 1000;

    fn words(title: &str) -> Words {
        Words { title: String::from(title), text: String::new() }
    }

    /// Notices, each as high as the number that goes with it.
    fn add(notices: &mut Notices<i32>, kind: Kind) -> u32 {
        notices.add(kind, words("Something"), 100)
    }

    fn take_in(notices: &mut Notices<i32>, now: u64, welcome: Welcome) -> Vec<u32> {
        notices.take_in(now, welcome, false, ROOM, |notice| notice.about)
    }

    fn on_screen(notices: &Notices<i32>) -> Vec<u32> {
        notices.on_screen().map(|notice| notice.number).collect()
    }

    #[test]
    fn what_somebody_looks_at_in_the_list_stays_where_it_is() {
        // Each is as many lines high as its number says, plus two.
        let list = |numbers: &[u32]| {
            let mut top = 0;
            let place = |&number: &u32| {
                let place = (number, top);
                top += (number as i32 + 2) * 18;
                place
            };
            numbers.iter().map(place).collect::<Vec<_>>()
        };
        let before = list(&[5, 4, 3, 2]);
        for at in 0..before.len() {
            // Nothing new; something new above; that, and the oldest had to go for it.
            assert_eq!(moved_down(&before, at, &before), Some(0));
            assert_eq!(moved_down(&before, at, &list(&[6, 5, 4, 3, 2])), Some(8 * 18));
            assert_eq!(moved_down(&before, at.min(2), &list(&[7, 6, 5, 4, 3])), Some((9 + 8) * 18));
        }
        // One is taken back: whatever is below it comes up, and what is looked at stays if that is one of these.
        assert_eq!([1, 2, 3].map(|at| moved_down(&before, at, &list(&[4, 3, 2]))), [Some(-7 * 18); 3]);
        assert_eq!(moved_down(&before, 0, &list(&[5, 3, 2])), Some(0));
        // It is the one itself, thrown away with its cross: the next one comes to its place.
        assert_eq!([1, 2, 3].map(|at| moved_down(&before, at, &list(&[5, 9]))), [Some(0); 3]);
        assert_eq!(moved_down(&before, 0, &list(&[4, 3, 2])), Some(-7 * 18));
        // Nothing is left, and nothing was there.
        assert_eq!(moved_down(&before, 1, &list(&[8])), None);
        assert_eq!((moved_down(&[], 0, &before), moved_down(&before, 1, &[]), moved_down(&[], 0, &[])), (None, None, None));
    }

    #[test]
    fn once_there_is_room_no_notice_needs_more_of_it() {
        let mut notices = Notices::new();
        notices.make_room();
        let room = notices.kept.capacity();
        for _ in 0..3 * KEPT {
            add(&mut notices, Kind::Info);
        }
        assert_eq!((notices.kept.len(), notices.kept.capacity()), (KEPT, room));
        notices.clear();
        assert_eq!(notices.kept.capacity(), room);
    }

    #[test]
    fn the_first_line_is_the_title() {
        let read = Words::read("Alarm 07:00\nWake up\n").unwrap();
        assert_eq!((read.title.as_str(), read.text.as_str()), ("Alarm 07:00", "Wake up"));
        assert_eq!(read.in_one_line(), "Alarm 07:00. Wake up");

        let read = Words::read("  Done \u{7}\nthe first\tline\r\n\nand\u{1b} another  ").unwrap();
        assert_eq!((read.title.as_str(), read.text.as_str()), ("Done", "the first line\n\nand another"));
        assert_eq!(read.in_one_line(), "Done. the first line and another");

        let read = Words::read("Only a title").unwrap();
        assert_eq!((read.title.as_str(), read.text.as_str()), ("Only a title", ""));
        assert_eq!(read.in_one_line(), "Only a title");

        assert_eq!(Words::read(""), None);
        assert_eq!(Words::read("\nno title"), None);
        assert_eq!(Words::read(" \u{1}\t\nno title"), None);

        // Counted in characters, and none is cut in two.
        let long = "è".repeat(TITLE_CHARS + 10);
        assert_eq!(Words::read(&long).unwrap().title, "è".repeat(TITLE_CHARS));
        assert_eq!(Words { title: String::new(), text: String::from("A  sentence.") }.in_one_line(), "A sentence.");
    }

    #[test]
    fn one_is_on_the_screen_for_a_while_and_kept_then() {
        let mut notices = Notices::new();
        let first = add(&mut notices, Kind::Info);
        assert_eq!((on_screen(&notices), notices.is_waiting()), (Vec::new(), true));
        assert_eq!(take_in(&mut notices, 5000, Welcome::Show), [first]);
        assert_eq!((on_screen(&notices), notices.is_waiting()), (alloc::vec![first], false));
        // Nothing is new any more.
        assert_eq!(take_in(&mut notices, 5000, Welcome::Show), []);

        // As long as it is there nobody has missed it.
        assert_eq!((notices.pass(5000 + SHOWN_MS - 1, false), notices.missed()), (Vec::new(), 0));
        assert_eq!((notices.pass(5000 + SHOWN_MS, false), notices.missed()), (alloc::vec![first], 1));
        assert_eq!(on_screen(&notices), []);
        assert_eq!(notices.kept().count(), 1);
        notices.look();
        assert_eq!((notices.missed(), notices.kept().count(), notices.shown()), (0, 1, 1));
    }

    #[test]
    fn a_problem_stays_until_it_is_answered() {
        let mut notices = Notices::new();
        let problem = add(&mut notices, Kind::Problem);
        let warning = add(&mut notices, Kind::Warning);
        assert_eq!(take_in(&mut notices, 0, Welcome::Show), [problem, warning]);
        assert_eq!(notices.pass(1_000_000, false), [warning]);
        assert_eq!(on_screen(&notices), [problem]);
        notices.answered(problem);
        assert_eq!(on_screen(&notices), []);
        // The answered one was looked at, the other was not.
        assert_eq!((notices.missed(), notices.kept().count()), (1, 2));
        // A number that is gone is nobody's.
        notices.answered(77);
    }

    #[test]
    fn the_time_stands_still_under_the_pointer() {
        let mut notices = Notices::new();
        let first = add(&mut notices, Kind::Info);
        take_in(&mut notices, 1000, Welcome::Show);
        assert_eq!(notices.pass(2000, false), []);
        for now in (2000..60_000).step_by(250) {
            assert_eq!(notices.pass(now, true), []);
        }
        // The pointer left at the last of them: seven of the eight seconds
        // are left.
        let left_at = 59_750;
        assert_eq!(notices.pass(left_at + SHOWN_MS - 1001, false), []);
        assert_eq!(notices.pass(left_at + SHOWN_MS - 1000, false), [first]);
        // The time between two notices does not count for the next.
        let second = add(&mut notices, Kind::Info);
        take_in(&mut notices, 100_000, Welcome::Show);
        assert_eq!(notices.pass(100_010, true), []);
        assert_eq!(notices.pass(100_010 + SHOWN_MS - 1, false), []);
        assert_eq!(notices.pass(100_010 + SHOWN_MS, false), [second]);
    }

    #[test]
    fn a_new_one_takes_the_place_of_the_oldest() {
        let mut notices = Notices::new();
        let problem = add(&mut notices, Kind::Problem);
        let second = add(&mut notices, Kind::Info);
        let third = add(&mut notices, Kind::Info);
        assert_eq!(take_in(&mut notices, 0, Welcome::Show), [problem, second, third]);
        assert_eq!((on_screen(&notices), notices.missed()), (alloc::vec![problem, second, third], 0));
        // The problem is older, and stays.
        let fourth = add(&mut notices, Kind::Info);
        assert_eq!(take_in(&mut notices, 10, Welcome::Show), [fourth]);
        assert_eq!((on_screen(&notices), notices.missed()), (alloc::vec![problem, third, fourth], 1));
        // Four problems: then the oldest has to go after all.
        let others: Vec<u32> = (0..3).map(|_| add(&mut notices, Kind::Problem)).collect();
        take_in(&mut notices, 20, Welcome::Show);
        assert_eq!(on_screen(&notices), others);
        assert_eq!(notices.shown(), 7);
    }

    #[test]
    fn a_problem_makes_room_for_another_problem_only() {
        let mut notices = Notices::new();
        let room = |notices: &mut Notices<i32>, held| notices.take_in(0, Welcome::Show, held, 1000, |notice| notice.about);
        let problems: Vec<u32> = (0..SHOWN).map(|_| add(&mut notices, Kind::Problem)).collect();
        assert_eq!(room(&mut notices, false), problems);
        // There is no place beside them: what matters less is in the list, and
        // does not wait, whatever the pointer is on.
        for held in [false, true] {
            let news = add(&mut notices, Kind::Warning);
            assert_eq!(room(&mut notices, held), [news]);
            assert_eq!((on_screen(&notices), notices.is_waiting()), (problems.clone(), false));
        }
        assert_eq!((notices.missed(), notices.shown()), (2, SHOWN));

        // One that is as high as it may be next to the problem has a place, and
        // one that is higher drives nothing away in vain.
        let mut notices = Notices::new();
        let problem = notices.add(Kind::Problem, words("Wrong"), 400);
        let low = notices.add(Kind::Info, words("Low"), 300);
        assert_eq!(room(&mut notices, false), [problem, low]);
        let too_high = notices.add(Kind::Info, words("High"), 601);
        assert_eq!(room(&mut notices, false), [too_high]);
        assert_eq!((on_screen(&notices), notices.missed()), (alloc::vec![problem, low], 1));
        assert!(!notices.get(too_high).unwrap().was_shown() && notices.get(low).unwrap().was_shown());
        let high = notices.add(Kind::Info, words("High"), 600);
        assert_eq!(room(&mut notices, false), [high]);
        assert_eq!((on_screen(&notices), notices.missed()), (alloc::vec![problem, high], 2));
        // Another problem takes the place of both.
        let worse = notices.add(Kind::Problem, words("Worse"), 700);
        assert_eq!(room(&mut notices, false), [worse]);
        assert_eq!(on_screen(&notices), [worse]);
    }

    #[test]
    fn what_has_no_room_makes_others_go() {
        let mut notices = Notices::new();
        let high = notices.add(Kind::Info, words("High"), 700);
        let low = notices.add(Kind::Info, words("Low"), 300);
        let room = |notices: &mut Notices<i32>, room| notices.take_in(0, Welcome::Show, false, room, |notice| notice.about);
        assert_eq!(room(&mut notices, 1000), [high, low]);
        assert_eq!(on_screen(&notices), [high, low]);
        let more = notices.add(Kind::Info, words("Low"), 300);
        assert_eq!(room(&mut notices, 1000), [more]);
        assert_eq!(on_screen(&notices), [low, more]);
        // Higher than the screen: it is alone there, and it is there.
        let too_high = notices.add(Kind::Info, words("Higher"), 2000);
        assert_eq!(room(&mut notices, 1000), [too_high]);
        assert_eq!(on_screen(&notices), [too_high]);
    }

    #[test]
    fn nothing_moves_under_the_pointer() {
        let mut notices = Notices::new();
        let held = |notices: &mut Notices<i32>, held| notices.take_in(0, Welcome::Show, held, ROOM, |notice| notice.about);
        let first = add(&mut notices, Kind::Info);
        assert_eq!(held(&mut notices, false), [first]);
        // There is place above it.
        let (second, third) = (add(&mut notices, Kind::Info), add(&mut notices, Kind::Info));
        assert_eq!(held(&mut notices, true), [second, third]);
        // And now there is none: the next ones wait, in their order.
        let (fourth, fifth) = (add(&mut notices, Kind::Info), add(&mut notices, Kind::Info));
        assert_eq!(held(&mut notices, true), []);
        assert!(notices.is_waiting());
        assert_eq!((on_screen(&notices), notices.missed()), (alloc::vec![first, second, third], 0));
        assert_eq!(held(&mut notices, false), [fourth, fifth]);
        assert_eq!(on_screen(&notices), [third, fourth, fifth]);
    }

    #[test]
    fn who_does_not_want_to_be_disturbed_finds_them_in_the_list() {
        let mut notices = Notices::new();
        let first = add(&mut notices, Kind::Problem);
        assert_eq!(take_in(&mut notices, 0, Welcome::Keep), [first]);
        assert_eq!((on_screen(&notices), notices.missed(), notices.shown()), (Vec::new(), 1, 0));
        // With the list open, the next one is seen there.
        notices.look();
        let second = add(&mut notices, Kind::Info);
        assert_eq!(take_in(&mut notices, 0, Welcome::Seen), [second]);
        assert_eq!((on_screen(&notices), notices.missed()), (Vec::new(), 0));
        assert_eq!(notices.kept().map(|notice| notice.number).collect::<Vec<_>>(), [second, first]);
    }

    #[test]
    fn looking_at_the_list_takes_them_off_the_screen() {
        let mut notices = Notices::new();
        add(&mut notices, Kind::Problem);
        add(&mut notices, Kind::Info);
        take_in(&mut notices, 0, Welcome::Show);
        // One that came at this very moment is not passed over.
        let third = add(&mut notices, Kind::Info);
        notices.look();
        assert_eq!((on_screen(&notices), notices.missed()), (Vec::new(), 0));
        assert_eq!(take_in(&mut notices, 0, Welcome::Seen), [third]);
        notices.clear();
        assert_eq!((notices.kept().count(), notices.missed(), notices.shown()), (0, 0, 2));
        // The numbers go on.
        assert_eq!(add(&mut notices, Kind::Info), third + 1);
    }

    #[test]
    fn what_is_about_something_that_has_gone_is_taken_back() {
        let mut notices = Notices::new();
        let mut about = |about| notices.add(Kind::Info, words("Something"), about);
        let (first, other, second) = (about(1), about(2), about(1));
        take_in(&mut notices, 0, Welcome::Show);
        notices.answered(first);
        // One that nobody has looked at yet goes as well, and never comes on the screen.
        let waiting = notices.add(Kind::Problem, words("Something"), 1);
        assert_eq!(notices.withdraw_about(|&about| about == 1), [first, second, waiting]);
        assert_eq!((on_screen(&notices), notices.is_waiting()), (alloc::vec![other], false));
        assert_eq!(notices.withdraw_about(|&about| about == 1), []);
    }

    #[test]
    fn one_is_taken_back_wherever_it_is() {
        let mut notices = Notices::new();
        let numbers: Vec<u32> = (0..3).map(|_| add(&mut notices, Kind::Info)).collect();
        take_in(&mut notices, 0, Welcome::Show);
        let waiting = add(&mut notices, Kind::Info);
        assert!(notices.withdraw(numbers[1]) && notices.withdraw(waiting));
        assert_eq!(on_screen(&notices), [numbers[0], numbers[2]]);
        notices.pass(SHOWN_MS, false);
        assert_eq!(notices.missed(), 2);
        assert!(notices.withdraw(numbers[0]));
        assert_eq!((notices.missed(), notices.kept().count()), (1, 1));
        assert!(!notices.withdraw(numbers[0]) && !notices.withdraw(99));
        assert!(notices.get(numbers[2]).is_some() && notices.get(numbers[0]).is_none());
    }

    #[test]
    fn the_oldest_goes_when_there_are_too_many() {
        let mut notices = Notices::new();
        let problem = add(&mut notices, Kind::Problem);
        take_in(&mut notices, 0, Welcome::Show);
        for _ in 1..KEPT {
            add(&mut notices, Kind::Info);
            take_in(&mut notices, 0, Welcome::Keep);
        }
        assert_eq!(notices.kept().count(), KEPT);
        let last = add(&mut notices, Kind::Info);
        assert_eq!(notices.kept().count(), KEPT);
        // The problem on the screen is the oldest and not answered yet.
        assert!(notices.get(problem).is_some() && notices.get(problem + 1).is_none());
        assert_eq!(notices.kept().next().unwrap().number, last);
    }

    #[test]
    fn nobody_tells_too_much_at_once() {
        let mut limit = Limit::new();
        for at in 0..AT_ONCE as u64 {
            assert!(limit.allows("clock", 1000 * at), "{at}");
        }
        assert!(!limit.allows("clock", 4500));
        // Others are not kept from anything by that.
        assert!(limit.allows("installer", 4500));
        // What was refused does not count, and the first is forgotten after a
        // while.
        assert!(!limit.allows("clock", SPAN_MS - 1));
        assert!(limit.allows("clock", SPAN_MS));
        assert!(!limit.allows("clock", SPAN_MS + 999));
        assert!(limit.allows("clock", SPAN_MS + 1000));
        assert!(limit.allows(&format!("clock{}", 2), SPAN_MS + 1000));
    }
}
