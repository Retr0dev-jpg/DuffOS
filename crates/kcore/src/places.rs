//! The places a window can be put in: the whole screen, a half of it or a
//! quarter.
//!
//! A window that is dragged to an edge of the screen is given one of them
//! ([`zone`]), and so is one that is sent there with the system key and an
//! arrow ([`by_arrow`]). While a window has a place, its frame follows from
//! the place ([`frame_of`]) and the desktop keeps the frame it had before,
//! which it gets back when it leaves the place.
//!
//! A window is also given another size by its edges ([`pulled`]), and all of them may
//! have to move when the screen is given another size ([`carried_over`]).

use crate::keyboard::Key;
use crate::rect::Rect;

/// How close the pointer has to come to an edge of the screen with a window,
/// in pixels: the first two. The pointer stops at the edge, so that it can
/// simply be thrown there.
const REACH: i32 = 2;

/// A place for a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// All of the screen that windows can use.
    Full,
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// Where a place lies from one side to the other, or from the top to the
/// bottom.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    /// The left or the upper half.
    First,
    /// The right or the lower half.
    Second,
    Whole,
}

impl Place {
    pub const ALL: [Place; 7] = [
        Place::Full,
        Place::Left,
        Place::Right,
        Place::TopLeft,
        Place::TopRight,
        Place::BottomLeft,
        Place::BottomRight,
    ];

    /// What the place is called in the lines the tests read.
    pub const fn name(self) -> &'static str {
        match self {
            Place::Full => "maximized",
            Place::Left => "left",
            Place::Right => "right",
            Place::TopLeft => "top left",
            Place::TopRight => "top right",
            Place::BottomLeft => "bottom left",
            Place::BottomRight => "bottom right",
        }
    }

    /// Its part of the width, and its part of the height.
    const fn parts(self) -> (Part, Part) {
        match self {
            Place::Full => (Part::Whole, Part::Whole),
            Place::Left => (Part::First, Part::Whole),
            Place::Right => (Part::Second, Part::Whole),
            Place::TopLeft => (Part::First, Part::First),
            Place::TopRight => (Part::Second, Part::First),
            Place::BottomLeft => (Part::First, Part::Second),
            Place::BottomRight => (Part::Second, Part::Second),
        }
    }

    /// The place of the same height on the other side of the screen.
    const fn across(self) -> Self {
        match self {
            Place::Full => Place::Full,
            Place::Left => Place::Right,
            Place::Right => Place::Left,
            Place::TopLeft => Place::TopRight,
            Place::TopRight => Place::TopLeft,
            Place::BottomLeft => Place::BottomRight,
            Place::BottomRight => Place::BottomLeft,
        }
    }
}

/// The place that letting go of a window gives it while the pointer is at
/// `pointer`: a half at the left and the right edge of the screen, a quarter
/// there within a quarter of the height from a corner, and all of it at the
/// top. `None` everywhere else, where the window stays as it is.
///
/// `work` is the part of `screen` that windows can use: the lower corners are
/// those of that part, and the taskbar below it belongs to them.
pub fn zone(pointer: (i32, i32), screen: Rect, work: Rect) -> Option<Place> {
    let (x, y) = pointer;
    let corner = work.h / 4;
    let place = |half, upper, lower| {
        if y < work.y + corner {
            upper
        } else if y >= work.bottom() - corner {
            lower
        } else {
            half
        }
    };
    if x < screen.x + REACH {
        Some(place(Place::Left, Place::TopLeft, Place::BottomLeft))
    } else if x >= screen.right() - REACH {
        Some(place(Place::Right, Place::TopRight, Place::BottomRight))
    } else {
        (y < screen.y + REACH).then_some(Place::Full)
    }
}

/// The frame of a window in a place. `work` is the part of the screen that
/// windows can use and `min` the smallest frame the window can have. A window
/// that cannot become as small as its half keeps its least size and lies at
/// the edge its place is at; larger than `work` it does not become, as it
/// does not when it fills the screen.
pub fn frame_of(place: Place, work: Rect, min: (i32, i32)) -> Rect {
    let along = |part, start: i32, length: i32, min: i32| {
        let half = length / 2;
        match part {
            Part::Whole => (start, length),
            Part::First => (start, half.max(min).min(length)),
            Part::Second => {
                // The pixel that is over when the length is odd is here.
                let size = (length - half).max(min).min(length);
                (start + length - size, size)
            }
        }
    };
    let (across, down) = place.parts();
    let (x, w) = along(across, work.x, work.w, min.0);
    let (y, h) = along(down, work.y, work.h, min.1);
    Rect::new(x, y, w, h)
}

/// What the system key with an arrow does with a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// The window is given a place.
    To(Place),
    /// It gets back the frame it had before it had a place.
    Loose,
    /// It is taken off the screen.
    Minimize,
}

/// What the system key with an arrow does with a window that has `place`, or
/// none. `None` if nothing: the key is no arrow, or there is nowhere further
/// to go.
///
/// To the left and to the right a window takes that half, and from there the
/// other one; a quarter stays a quarter. Up and down it goes through a half,
/// a quarter and what lies beyond them: all of the screen at the top, and at
/// the bottom its own frame and then the taskbar.
pub fn by_arrow(place: Option<Place>, arrow: Key) -> Option<Change> {
    let to_side = |side: Place| match place {
        None | Some(Place::Full) => side,
        // Also from the side the arrow points to: over to the other one.
        Some(place) => place.across(),
    };
    Some(match (arrow, place) {
        (Key::Left, _) => Change::To(to_side(Place::Left)),
        (Key::Right, _) => Change::To(to_side(Place::Right)),

        (Key::Up, Some(Place::Full)) => return None,
        (Key::Up, None | Some(Place::TopLeft | Place::TopRight)) => Change::To(Place::Full),
        (Key::Up, Some(Place::Left)) => Change::To(Place::TopLeft),
        (Key::Up, Some(Place::Right)) => Change::To(Place::TopRight),
        (Key::Up, Some(Place::BottomLeft)) => Change::To(Place::Left),
        (Key::Up, Some(Place::BottomRight)) => Change::To(Place::Right),

        (Key::Down, None) => Change::Minimize,
        (Key::Down, Some(Place::Full | Place::BottomLeft | Place::BottomRight)) => Change::Loose,
        (Key::Down, Some(Place::Left)) => Change::To(Place::BottomLeft),
        (Key::Down, Some(Place::Right)) => Change::To(Place::BottomRight),
        (Key::Down, Some(Place::TopLeft)) => Change::To(Place::Left),
        (Key::Down, Some(Place::TopRight)) => Change::To(Place::Right),

        _ => return None,
    })
}

/// Where the pointer holds a window whose width becomes another one while it
/// is dragged by its title: over the same part of the title. `grab` is where
/// it holds the window now, counted from its left edge, `width` how wide the
/// window is and `new` how wide it will be; `buttons` is what the buttons
/// take of the title at its right end, which stay as wide as they are.
pub fn grab_in(grab: i32, width: i32, new: i32, buttons: i32) -> i32 {
    let title = |width: i32| i64::from((width - buttons).max(1));
    let same = i64::from(grab.max(0)) * title(new) / title(width);
    same.min(title(new) - 1) as i32
}

/// The edges of a window the pointer holds while it changes its size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Edges {
    pub left: bool,
    pub right: bool,
    pub top: bool,
    pub bottom: bool,
}

impl Edges {
    pub fn any(self) -> bool {
        self.left || self.right || self.top || self.bottom
    }

    /// Those of the edges that are among the `others` as well.
    pub fn among(self, others: Edges) -> Self {
        Self {
            left: self.left && others.left,
            right: self.right && others.right,
            top: self.top && others.top,
            bottom: self.bottom && others.bottom,
        }
    }
}

/// The frame of a window that is pulled by its `edges`: `frame` is what it
/// was when that began, and `by` how far the pointer has gone since. The
/// other edges stay where they are. The window becomes no smaller than `min`,
/// and goes neither beyond the top of `work`, the part of the screen that
/// windows can use, nor below it. Where these are at odds, because a program
/// says that its window cannot be as small as this screen is, the screen
/// comes first.
pub fn pulled(frame: Rect, edges: Edges, by: (i32, i32), min: (i32, i32), work: Rect) -> Rect {
    let (mut left, mut top, mut right, mut bottom) = (frame.x, frame.y, frame.right(), frame.bottom());
    if edges.left {
        left = (left + by.0).min(right - min.0);
    }
    if edges.right {
        right = (right + by.0).max(left + min.0);
    }
    if edges.top {
        top = (top + by.1).min(bottom - min.1).max(work.y);
    }
    if edges.bottom {
        bottom = (bottom + by.1).max(top + min.1).min(work.bottom());
    }
    Rect::new(left, top, right - left, bottom - top)
}

/// The frame a window without a place has after the part of the screen that windows can use
/// has gone from `from` to `to`. It becomes smaller only if there is less room than it
/// takes. A window that was all to be seen is again, and stays where it is if that is
/// so there. One that was partly outside stays at least as far inside as it can be
/// dragged out: `grip` is how much of its width and of its height, from the top, has to be
/// left to take hold of.
pub fn carried_over(frame: Rect, from: Rect, to: Rect, grip: (i32, i32)) -> Rect {
    let (w, h) = (frame.w.min(to.w), frame.h.min(to.h));
    let across = frame.x >= from.x && frame.right() <= from.right();
    let (least, most) = if across { (to.x, to.right() - w) } else { (to.x + grip.0 - w, to.right() - grip.0) };
    let x = frame.x.min(most).max(least);
    let lowest = if frame.bottom() <= from.bottom() { to.bottom() - h } else { to.bottom() - grip.1 };
    Rect::new(x, frame.y.min(lowest).max(to.y), w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: Edges = Edges { left: true, right: false, top: false, bottom: false };
    const RIGHT: Edges = Edges { left: false, right: true, top: false, bottom: false };
    const TOP: Edges = Edges { left: false, right: false, top: true, bottom: false };
    const BOTTOM: Edges = Edges { left: false, right: false, top: false, bottom: true };

    /// A screen, and what the taskbar leaves of it.
    fn screen(width: i32, height: i32) -> (Rect, Rect) {
        (Rect::new(0, 0, width, height), Rect::new(0, 0, width, height - 44))
    }

    /// The sizes of real screens, the smallest one there is included, and
    /// one that is not even in either direction.
    const SIZES: [(i32, i32); 5] = [(640, 480), (1024, 768), (1280, 800), (3840, 2160), (1367, 767)];

    #[test]
    fn the_edges_of_the_screen_give_places() {
        let (all, work) = screen(1280, 800);
        let at = |x, y| zone((x, y), all, work);
        // The work area is 756 pixels high, a quarter of that is 189.
        for (y, left, right) in [
            (0, Place::TopLeft, Place::TopRight),
            (188, Place::TopLeft, Place::TopRight),
            (189, Place::Left, Place::Right),
            (566, Place::Left, Place::Right),
            (567, Place::BottomLeft, Place::BottomRight),
            // On the taskbar as well.
            (799, Place::BottomLeft, Place::BottomRight),
        ] {
            assert_eq!([at(0, y), at(1, y)], [Some(left); 2], "{y}");
            assert_eq!([at(1278, y), at(1279, y)], [Some(right); 2], "{y}");
        }
        for x in [2, 640, 1277] {
            assert_eq!([at(x, 0), at(x, 1)], [Some(Place::Full); 2], "{x}");
            // Nothing in the middle, nor at the taskbar.
            assert_eq!([at(x, 2), at(x, 400), at(x, 755), at(x, 799)], [None; 4], "{x}");
        }
    }

    #[test]
    fn the_smallest_screen_has_them_too() {
        let (all, work) = screen(640, 480);
        let at = |x, y| zone((x, y), all, work);
        // The work area is 436 pixels high, a quarter of that is 109.
        assert_eq!([at(0, 108), at(0, 109)], [Some(Place::TopLeft), Some(Place::Left)]);
        assert_eq!([at(639, 326), at(639, 327)], [Some(Place::Right), Some(Place::BottomRight)]);
        assert_eq!([at(320, 1), at(320, 2)], [Some(Place::Full), None]);
    }

    #[test]
    fn a_screen_beside_another_one_has_its_own_edges() {
        let all = Rect::new(1280, 100, 1024, 768);
        let work = Rect::new(1280, 100, 1024, 724);
        assert_eq!(zone((1281, 400), all, work), Some(Place::Left));
        assert_eq!(zone((1281, 101), all, work), Some(Place::TopLeft));
        assert_eq!(zone((2303, 860), all, work), Some(Place::BottomRight));
        assert_eq!(zone((1500, 101), all, work), Some(Place::Full));
        assert_eq!(zone((1500, 102), all, work), None);
        assert_eq!(frame_of(Place::BottomRight, work, (0, 0)), Rect::new(1792, 462, 512, 362));
    }

    #[test]
    fn the_frames_on_the_usual_screen() {
        let (_, work) = screen(1280, 800);
        let frame = |place| frame_of(place, work, (200, 100));
        assert_eq!(frame(Place::Full), Rect::new(0, 0, 1280, 756));
        assert_eq!(frame(Place::Left), Rect::new(0, 0, 640, 756));
        assert_eq!(frame(Place::Right), Rect::new(640, 0, 640, 756));
        assert_eq!(frame(Place::TopLeft), Rect::new(0, 0, 640, 378));
        assert_eq!(frame(Place::TopRight), Rect::new(640, 0, 640, 378));
        assert_eq!(frame(Place::BottomLeft), Rect::new(0, 378, 640, 378));
        assert_eq!(frame(Place::BottomRight), Rect::new(640, 378, 640, 378));
    }

    #[test]
    fn the_halves_and_the_quarters_fill_the_screen_without_a_gap() {
        for (width, height) in SIZES {
            let (_, work) = screen(width, height);
            for places in [
                &[Place::Left, Place::Right][..],
                &[Place::TopLeft, Place::TopRight, Place::BottomLeft, Place::BottomRight],
                &[Place::Left, Place::TopRight, Place::BottomRight],
            ] {
                let frames: Vec<Rect> = places.iter().map(|&place| frame_of(place, work, (100, 80))).collect();
                let area: i32 = frames.iter().map(|frame| frame.w * frame.h).sum();
                assert_eq!(area, work.w * work.h, "{width}x{height} {places:?}");
                for (index, frame) in frames.iter().enumerate() {
                    assert_eq!(frame.intersect(&work), *frame);
                    assert!(frames[..index].iter().all(|other| other.intersect(frame).is_empty()));
                }
            }
        }
    }

    #[test]
    fn a_window_that_cannot_become_so_small_lies_at_its_edge() {
        let (_, work) = screen(640, 480);
        // The least frame of the File Explorer.
        let min = (482, 314);
        let frame = |place| frame_of(place, work, min);
        assert_eq!(frame(Place::Full), work);
        assert_eq!(frame(Place::Left), Rect::new(0, 0, 482, 436));
        assert_eq!(frame(Place::Right), Rect::new(158, 0, 482, 436));
        assert_eq!(frame(Place::TopLeft), Rect::new(0, 0, 482, 314));
        assert_eq!(frame(Place::BottomLeft), Rect::new(0, 122, 482, 314));
        assert_eq!(frame(Place::BottomRight), Rect::new(158, 122, 482, 314));
        // One direction can be too small and the other not.
        assert_eq!(frame_of(Place::TopRight, work, (400, 100)), Rect::new(240, 0, 400, 218));
    }

    #[test]
    fn no_frame_leaves_the_screen_and_each_touches_its_edges() {
        for (width, height) in SIZES {
            let (_, work) = screen(width, height);
            for min in [(0, 0), (322, 202), (642, 402), (5000, 5000)] {
                for place in Place::ALL {
                    let frame = frame_of(place, work, min);
                    assert_eq!(frame.intersect(&work), frame, "{width}x{height} {place:?} {min:?}");
                    assert!(!frame.is_empty());
                    assert!(frame.w >= min.0.min(work.w) && frame.h >= min.1.min(work.h));
                    let (across, down) = place.parts();
                    assert!(across == Part::Second || frame.x == work.x);
                    assert!(across == Part::First || frame.right() == work.right());
                    assert!(down == Part::Second || frame.y == work.y);
                    assert!(down == Part::First || frame.bottom() == work.bottom());
                }
            }
        }
    }

    #[test]
    fn each_place_has_a_name_of_its_own() {
        for (index, place) in Place::ALL.into_iter().enumerate() {
            assert!(Place::ALL[..index].iter().all(|other| other.name() != place.name()));
            assert_eq!(place.across().across(), place);
        }
    }

    #[test]
    fn the_arrows_to_the_sides() {
        let to = |place, arrow| match by_arrow(place, arrow) {
            Some(Change::To(place)) => place,
            other => panic!("{place:?} {arrow:?}: {other:?}"),
        };
        for from in [None, Some(Place::Full)] {
            assert_eq!(to(from, Key::Left), Place::Left);
            assert_eq!(to(from, Key::Right), Place::Right);
        }
        // Towards the middle and, asked again, over to the other side.
        for arrow in [Key::Left, Key::Right] {
            assert_eq!(to(Some(Place::Left), arrow), Place::Right);
            assert_eq!(to(Some(Place::Right), arrow), Place::Left);
            assert_eq!(to(Some(Place::TopLeft), arrow), Place::TopRight);
            assert_eq!(to(Some(Place::BottomRight), arrow), Place::BottomLeft);
        }
    }

    #[test]
    fn the_arrows_up_and_down() {
        /// Presses an arrow until nothing more comes of it.
        fn all(mut place: Option<Place>, arrow: Key) -> Vec<Change> {
            let mut changes = Vec::new();
            while let Some(change) = by_arrow(place, arrow) {
                changes.push(change);
                place = match change {
                    Change::To(place) => Some(place),
                    Change::Loose => None,
                    Change::Minimize => break,
                };
            }
            changes
        }
        let to = Change::To;
        assert_eq!(all(None, Key::Up), [to(Place::Full)]);
        assert_eq!(all(Some(Place::Full), Key::Up), []);
        assert_eq!(all(Some(Place::Left), Key::Up), [to(Place::TopLeft), to(Place::Full)]);
        assert_eq!(all(Some(Place::BottomRight), Key::Up), [to(Place::Right), to(Place::TopRight), to(Place::Full)]);

        assert_eq!(all(None, Key::Down), [Change::Minimize]);
        assert_eq!(all(Some(Place::Full), Key::Down), [Change::Loose, Change::Minimize]);
        assert_eq!(all(Some(Place::Left), Key::Down), [to(Place::BottomLeft), Change::Loose, Change::Minimize]);
        assert_eq!(
            all(Some(Place::TopRight), Key::Down),
            [to(Place::Right), to(Place::BottomRight), Change::Loose, Change::Minimize]
        );
    }

    #[test]
    fn other_keys_do_nothing_with_a_window() {
        for place in Place::ALL.into_iter().map(Some).chain([None]) {
            for key in [Key::Enter, Key::Home, Key::Character('a'), Key::System, Key::Shift] {
                assert_eq!(by_arrow(place, key), None);
            }
        }
    }

    #[test]
    fn the_pointer_stays_over_the_same_part_of_the_title() {
        const BUTTONS: i32 = 126;
        // From the whole screen to a window half as wide.
        assert_eq!(grab_in(0, 1280, 660, BUTTONS), 0);
        assert_eq!(grab_in(577, 1280, 660, BUTTONS), 267);
        assert_eq!(grab_in(1153, 1280, 660, BUTTONS), 533);
        // From a quarter to a window that is wider.
        assert_eq!(grab_in(257, 640, 1154, BUTTONS), 514);
        assert_eq!(grab_in(300, 640, 640, BUTTONS), 300);
        // Never over the buttons, nor outside of the window, also where a
        // window is hardly wider than its buttons.
        for (width, new) in [(1280, 208), (640, 208), (208, 3840), (3840, 130), (126, 640), (100, 100)] {
            for grab in [-5, 0, 1, width / 2, width - BUTTONS - 1, width] {
                let held = grab_in(grab, width, new, BUTTONS);
                assert!(held >= 0 && held < (new - BUTTONS).max(1), "{grab} {width} {new}: {held}");
            }
        }
    }

    #[test]
    fn an_edge_is_pulled_and_the_others_stay() {
        let (_, work) = screen(1280, 800);
        let frame = Rect::new(100, 50, 400, 300);
        let pull = |edges, by| pulled(frame, edges, by, (200, 100), work);
        assert_eq!(pull(LEFT, (-30, 99)), Rect::new(70, 50, 430, 300));
        assert_eq!(pull(RIGHT, (30, 99)), Rect::new(100, 50, 430, 300));
        assert_eq!(pull(TOP, (99, -20)), Rect::new(100, 30, 400, 320));
        assert_eq!(pull(BOTTOM, (99, -20)), Rect::new(100, 50, 400, 280));
        let corner = Edges { right: true, bottom: true, ..Edges::default() };
        assert_eq!(pull(corner, (10, 20)), Rect::new(100, 50, 410, 320));
        assert_eq!(pull(Edges::default(), (10, 20)), frame);
        // As far as the window can become small, and the edge that is not
        // held does not move even then.
        assert_eq!(pull(LEFT, (900, 0)), Rect::new(300, 50, 200, 300));
        assert_eq!(pull(RIGHT, (-900, 0)), Rect::new(100, 50, 200, 300));
        assert_eq!(pull(TOP, (0, 900)), Rect::new(100, 250, 400, 100));
        assert_eq!(pull(BOTTOM, (0, -900)), Rect::new(100, 50, 400, 100));
        // Up to the top of the screen, and down to the taskbar.
        assert_eq!(pull(TOP, (0, -900)), Rect::new(100, 0, 400, 350));
        assert_eq!(pull(BOTTOM, (0, 900)), Rect::new(100, 50, 400, 706));
    }

    #[test]
    fn a_window_that_should_be_larger_than_the_screen_can_be_pulled() {
        let (_, work) = screen(640, 480);
        // What the desktop makes of a window of a program that says it can
        // be no smaller than 4096x4096.
        let (frame, min) = (Rect::new(8, 8, 624, 420), (4098, 4130));
        for edges in [LEFT, RIGHT, TOP, BOTTOM] {
            for by in [-5000, -1, 0, 1, 5000] {
                let new = pulled(frame, edges, (by, by), min, work);
                assert!(!new.is_empty() && new.y >= work.y && new.bottom() <= work.bottom(), "{edges:?} {by}: {new:?}");
            }
        }
        assert_eq!(pulled(frame, TOP, (0, 1), min, work), Rect::new(8, 0, 624, 428));
    }

    #[test]
    fn only_edges_that_are_among_the_others_count() {
        let corner = Edges { left: true, top: true, ..Edges::default() };
        assert_eq!(corner.among(LEFT), LEFT);
        assert_eq!(corner.among(corner), corner);
        assert!(corner.any() && !corner.among(BOTTOM).any());
    }

    #[test]
    fn a_window_stays_where_it_is_if_the_screen_still_has_that_place() {
        let (small, large) = (screen(1024, 768).1, screen(1920, 1080).1);
        for frame in [Rect::new(0, 0, 400, 300), Rect::new(624, 424, 400, 300), Rect::new(-300, 100, 400, 300)] {
            assert_eq!(carried_over(frame, small, large, (80, 32)), frame);
        }
        // Also on a smaller one.
        assert_eq!(carried_over(Rect::new(30, 40, 400, 300), large, small, (80, 32)), Rect::new(30, 40, 400, 300));
    }

    #[test]
    fn on_a_smaller_screen_a_window_is_pulled_in() {
        let (_, large) = screen(1920, 1080);
        let (_, small) = screen(800, 600);
        let after = |frame| carried_over(frame, large, small, (80, 32));
        // All of it was there and has room.
        assert_eq!(after(Rect::new(1500, 700, 400, 300)), Rect::new(400, 256, 400, 300));
        // It has no room as large as it is.
        assert_eq!(after(Rect::new(100, 100, 1200, 700)), Rect::new(0, 0, 800, 556));
        // It was partly outside: at the right, at the left, and below the taskbar.
        assert_eq!(after(Rect::new(1800, 50, 400, 300)), Rect::new(720, 50, 400, 300));
        assert_eq!(after(Rect::new(-350, 50, 400, 300)), Rect::new(-320, 50, 400, 300));
        assert_eq!(after(Rect::new(100, 1000, 400, 300)), Rect::new(100, 524, 400, 300));
    }

    #[test]
    fn whatever_the_sizes_a_window_can_be_taken_hold_of() {
        let grip = (80, 32);
        for from in SIZES {
            for to in SIZES {
                let (from, to) = (screen(from.0, from.1).1, screen(to.0, to.1).1);
                for x in [-400, -320, 0, 300, from.right() - 400, from.right() - 80] {
                    for y in [0, 200, from.bottom() - 300, from.bottom() - 32] {
                        for (w, h) in [(400, 300), (208, 34), (from.w, from.h)] {
                            let frame = Rect::new(x.max(80 - w), y, w, h);
                            let after = carried_over(frame, from, to, grip);
                            let title = Rect::new(after.x, after.y, after.w, 32).intersect(&to);
                            assert!(title.w >= 80 && title.h == 32, "{frame:?} {from:?} {to:?}: {after:?}");
                            assert!(after.w <= to.w && after.h <= to.h);
                            // And again it is where it is.
                            assert_eq!(carried_over(after, to, to, grip), after);
                        }
                    }
                }
            }
        }
    }
}
