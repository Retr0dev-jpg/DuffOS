//! Which icon stands in which cell.
//!
//! The registry keeps the places, in the branch of the program that draws
//! the icons. There is one key for a cell, named by its column and its
//! row, and its value is the name of the file or the folder that stands
//! there:
//!
//! ```text
//! apps/desktop/places/0.3 = Recycle Bin.link
//! ```
//!
//! One key for a cell, so that no two icons can have the same place; and
//! the name is the value, which may hold any character a name can have.
//!
//! [`lay_out`] works out from the places that are kept where every icon
//! is shown on the screen there is now:
//!
//! * an icon whose cell the screen has stands in it;
//! * an icon without a place takes the first free cell and keeps it;
//! * an icon whose cell the screen does not have (the place was chosen on
//!   a larger screen) is shown in the free cell nearest to its own, and
//!   its place stays as it is kept, so that the larger screen shows
//!   everything where it was;
//! * an icon for which no cell is left is not shown.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::grid::{Cell, Grid};

/// The keys of the places begin with this.
pub const BRANCH: &str = "apps/desktop/places";

/// The key that holds what stands in a cell.
pub fn key(cell: Cell) -> String {
    format!("{BRANCH}/{}", name_of(cell))
}

/// The last name of the key of a cell: its column and its row.
pub fn name_of(cell: Cell) -> String {
    format!("{}.{}", cell.column, cell.row)
}

/// The cell that the last name of a key stands for. `None` for a name that
/// [`name_of`] would not have made: such a key is none of the places.
pub fn cell_of(name: &str) -> Option<Cell> {
    let (column, row) = name.split_once('.')?;
    let cell = Cell {
        column: column.parse().ok()?,
        row: row.parse().ok()?,
    };
    // "+1.02" is read as a cell as well, and is not the name of one.
    (name_of(cell) == name).then_some(cell)
}

/// The cell a whole key stands for, if it is the key of a place. Capital
/// and small letters in the branch are the same, as everywhere in the
/// registry.
pub fn cell_of_key(key: &str) -> Option<Cell> {
    let (branch, name) = key.rsplit_once('/')?;
    branch.eq_ignore_ascii_case(BRANCH).then(|| cell_of(name)).flatten()
}

/// Where the icons are shown, and what has to change in the registry for
/// that.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    /// For every name that was given, in the same order: the cell its icon
    /// is shown in. `None` for an icon that no cell is left for.
    pub shown: Vec<Option<Cell>>,
    /// The icons that had no place and took one: the cell, and the number
    /// of the name in the list that was given. These places are to be
    /// kept.
    pub taken: Vec<(Cell, usize)>,
    /// The cells whose key names something that is not on the desktop, or
    /// something that another key names already. These keys are to be
    /// removed.
    pub stale: Vec<Cell>,
}

impl Layout {
    /// How many icons are not shown.
    pub fn hidden(&self) -> usize {
        self.shown.iter().filter(|cell| cell.is_none()).count()
    }
}

/// Works out where the icons stand.
///
/// `names` are the things on the desktop, in the order in which those
/// without a place take theirs. `kept` are the places the registry holds:
/// a cell and the name that stands in it.
pub fn lay_out(grid: &Grid, names: &[&str], kept: &[(Cell, &str)]) -> Layout {
    let mut layout = Layout {
        shown: vec![None; names.len()],
        ..Layout::default()
    };
    // The place each thing has, as it is kept.
    let mut own: Vec<Option<Cell>> = vec![None; names.len()];
    let mut cells: Vec<Cell> = Vec::new();
    for &(cell, name) in kept {
        let free = names.iter().zip(&own).position(|(other, place)| *other == name && place.is_none());
        match free {
            // A cell that two keys name (they differ in their spelling
            // only) belongs to the first.
            Some(index) if !cells.contains(&cell) => {
                own[index] = Some(cell);
                cells.push(cell);
            }
            _ => layout.stale.push(cell),
        }
    }

    // First the icons whose cells are there.
    let mut occupied: Vec<Cell> = Vec::new();
    for (index, place) in own.iter().enumerate() {
        if let Some(cell) = place.filter(|cell| grid.has(*cell)) {
            layout.shown[index] = Some(cell);
            occupied.push(cell);
        }
    }
    // Then those without a place: what they take is theirs from now on.
    for (index, place) in own.iter().enumerate() {
        if place.is_none()
            && let Some(cell) = grid.first_free(|cell| occupied.contains(&cell))
        {
            layout.shown[index] = Some(cell);
            layout.taken.push((cell, index));
            occupied.push(cell);
        }
    }
    // Then the guests: icons whose own cells this screen does not have.
    for (index, place) in own.iter().enumerate() {
        if let Some(wanted) = place.filter(|cell| !grid.has(*cell))
            && let Some(cell) = grid.nearest_free(wanted, |cell| occupied.contains(&cell))
        {
            layout.shown[index] = Some(cell);
            occupied.push(cell);
        }
    }
    layout
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEVEN: [&str; 7] = [
        "Computer.link",
        "Home.link",
        "Documents.link",
        "Recycle Bin.link",
        "Notepad.link",
        "Command Prompt.link",
        "Settings.link",
    ];

    fn usual() -> Grid {
        Grid::new(1280, 756)
    }

    fn small() -> Grid {
        Grid::new(640, 436)
    }

    /// The places as the registry would hold them after `layout` was
    /// carried out on top of `kept`.
    fn carried_out<'a>(names: &[&'a str], kept: &[(Cell, &'a str)], layout: &Layout) -> Vec<(Cell, &'a str)> {
        let mut places: Vec<(Cell, &str)> = kept.iter().copied().filter(|(cell, _)| !layout.stale.contains(cell)).collect();
        for &(cell, index) in &layout.taken {
            assert!(!places.iter().any(|(other, _)| *other == cell), "{cell:?} is taken twice");
            places.push((cell, names[index]));
        }
        places.sort();
        places
    }

    #[test]
    fn the_key_of_a_cell_is_read_back() {
        assert_eq!(key(Cell::new(0, 3)), "apps/desktop/places/0.3");
        assert_eq!(key(Cell::new(12, 7)), "apps/desktop/places/12.7");
        for cell in [Cell::new(0, 0), Cell::new(12, 7), Cell::new(65535, 65535)] {
            assert_eq!(cell_of(&name_of(cell)), Some(cell));
            assert_eq!(cell_of_key(&key(cell)), Some(cell));
            // A name in a key of the registry may hold these characters.
            assert!(duffos_registry::key::check_name(&name_of(cell)).is_ok());
            assert!(duffos_registry::key::normalize(&key(cell)).is_ok());
        }
        assert_eq!(cell_of_key("Apps/Desktop/Places/3.2"), Some(Cell::new(3, 2)));
        for name in ["", "3", "3.", ".2", "3.2.1", "a.b", "+1.2", "01.2", "1.02", "1 .2", "-1.2", "65536.0", "3,2"] {
            assert_eq!(cell_of(name), None, "{name:?}");
        }
        for key in ["apps/desktop/3.2", "apps/desktop/places", "apps/clock/places/3.2", "3.2", "apps/desktop/places/more/3.2"] {
            assert_eq!(cell_of_key(key), None, "{key:?}");
        }
    }

    #[test]
    fn a_new_desktop_has_its_icons_down_the_first_column() {
        let layout = lay_out(&usual(), &SEVEN, &[]);
        let expected: Vec<Option<Cell>> = (0..7).map(|row| Some(Cell::new(0, row))).collect();
        assert_eq!(layout.shown, expected);
        assert_eq!(layout.taken, (0..7).map(|row| (Cell::new(0, row as u16), row)).collect::<Vec<_>>());
        assert!(layout.stale.is_empty());
        assert_eq!(layout.hidden(), 0);

        // With the places kept, nothing is left to do.
        let kept = carried_out(&SEVEN, &[], &layout);
        let again = lay_out(&usual(), &SEVEN, &kept);
        assert_eq!(again.shown, expected);
        assert!(again.taken.is_empty() && again.stale.is_empty());
    }

    #[test]
    fn icons_stay_where_they_were_put() {
        let names = ["Notes.txt", "Computer.link", "Work"];
        let kept = [(Cell::new(5, 2), "Work"), (Cell::new(0, 1), "Computer.link")];
        let layout = lay_out(&usual(), &names, &kept);
        // The new one takes the first free cell, which is not one of theirs.
        assert_eq!(layout.shown, [Some(Cell::new(0, 0)), Some(Cell::new(0, 1)), Some(Cell::new(5, 2))]);
        assert_eq!(layout.taken, [(Cell::new(0, 0), 0)]);
        assert!(layout.stale.is_empty());

        // The first free cell is the first that nobody has, not the first
        // of all.
        let kept = [(Cell::new(0, 0), "Work"), (Cell::new(0, 1), "Computer.link"), (Cell::new(0, 3), "Notes.txt")];
        let layout = lay_out(&usual(), &["Work", "Computer.link", "Notes.txt", "New folder"], &kept);
        assert_eq!(layout.shown[3], Some(Cell::new(0, 2)));
        assert_eq!(layout.taken, [(Cell::new(0, 2), 3)]);
    }

    #[test]
    fn a_place_whose_icon_is_gone_is_given_up() {
        let names = ["Home.link", "Notes.txt"];
        let kept = [
            (Cell::new(0, 0), "Computer.link"),
            (Cell::new(0, 1), "Home.link"),
            (Cell::new(3, 3), "notes.txt"),
            (Cell::new(4, 4), "Home.link"),
        ];
        let layout = lay_out(&usual(), &names, &kept);
        // "notes.txt" is another spelling than the folder has: not its place.
        assert_eq!(layout.stale, [Cell::new(0, 0), Cell::new(3, 3), Cell::new(4, 4)]);
        assert_eq!(layout.shown, [Some(Cell::new(0, 1)), Some(Cell::new(0, 0))]);
        assert_eq!(layout.taken, [(Cell::new(0, 0), 1)]);
        let after = carried_out(&names, &kept, &layout);
        assert_eq!(after, [(Cell::new(0, 0), "Notes.txt"), (Cell::new(0, 1), "Home.link")]);
    }

    #[test]
    fn a_smaller_screen_shows_the_icons_near_their_places_and_forgets_none() {
        let names = ["A", "B", "C", "D"];
        let kept = [
            (Cell::new(0, 0), "A"),
            // Both beyond the last row of the small screen, in one column.
            (Cell::new(0, 6), "B"),
            (Cell::new(0, 7), "C"),
            // Beyond its last column.
            (Cell::new(12, 1), "D"),
        ];
        let layout = lay_out(&small(), &names, &kept);
        assert_eq!(
            layout.shown,
            [Some(Cell::new(0, 0)), Some(Cell::new(0, 3)), Some(Cell::new(1, 3)), Some(Cell::new(5, 1))]
        );
        // Nothing is written: the places are those of the larger screen.
        assert!(layout.taken.is_empty() && layout.stale.is_empty());
        // Back on the larger screen everything stands as before.
        let back = lay_out(&usual(), &names, &kept);
        assert_eq!(back.shown, kept.map(|(cell, _)| Some(cell)));
        assert!(back.taken.is_empty() && back.stale.is_empty());
    }

    #[test]
    fn a_new_icon_on_the_smaller_screen_gets_a_place_before_the_guests() {
        let names = ["Guest", "New"];
        let kept = [(Cell::new(9, 0), "Guest")];
        let layout = lay_out(&small(), &names, &kept);
        assert_eq!(layout.shown, [Some(Cell::new(5, 0)), Some(Cell::new(0, 0))]);
        assert_eq!(layout.taken, [(Cell::new(0, 0), 1)]);
        // On the larger screen both have their own cells.
        let kept = carried_out(&names, &kept, &layout);
        let back = lay_out(&usual(), &names, &kept);
        assert_eq!(back.shown, [Some(Cell::new(9, 0)), Some(Cell::new(0, 0))]);
        assert!(back.taken.is_empty());
    }

    #[test]
    fn more_icons_than_cells_are_not_all_shown() {
        let grid = small();
        let names: Vec<String> = (0..30).map(|number| format!("file {number:02}.txt")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let layout = lay_out(&grid, &names, &[]);
        assert_eq!(layout.hidden(), 6);
        assert_eq!(layout.taken.len(), 24);
        // The first twenty-four, in the order of the cells.
        let cells: Vec<Cell> = grid.order().collect();
        for (index, cell) in cells.iter().enumerate() {
            assert_eq!(layout.shown[index], Some(*cell));
        }
        assert!(layout.shown[24..].iter().all(Option::is_none));

        // The ones that were left out have no place, and take one as soon
        // as there is room.
        let kept = carried_out(&names, &[], &layout);
        let large = lay_out(&usual(), &names, &kept);
        assert_eq!(large.hidden(), 0);
        assert_eq!(large.taken.len(), 6);
        // A guest for which nothing is free is left out too.
        let kept = [(Cell::new(12, 7), "guest")];
        let mut with_guest = names[..24].to_vec();
        with_guest.push("guest");
        let kept_all: Vec<(Cell, &str)> = carried_out(&names, &[], &layout).into_iter().chain(kept).collect();
        let full = lay_out(&grid, &with_guest, &kept_all);
        assert_eq!(full.hidden(), 1);
        assert_eq!(full.shown[24], None);
        assert!(full.taken.is_empty() && full.stale.is_empty());
    }

    #[test]
    fn no_two_icons_are_shown_in_one_cell() {
        // A mix of everything, on both screens.
        let names = ["a", "b", "c", "d", "e", "f", "g", "h"];
        let kept = [
            (Cell::new(0, 0), "a"),
            (Cell::new(0, 5), "b"),
            (Cell::new(0, 6), "c"),
            (Cell::new(7, 3), "d"),
            (Cell::new(2, 2), "gone"),
            (Cell::new(5, 3), "e"),
        ];
        for grid in [usual(), small(), Grid::new(200, 200), Grid::new(10, 10)] {
            let layout = lay_out(&grid, &names, &kept);
            let mut cells: Vec<Cell> = layout.shown.iter().flatten().copied().collect();
            assert!(cells.iter().all(|cell| grid.has(*cell)));
            let shown = cells.len();
            cells.sort();
            cells.dedup();
            assert_eq!(cells.len(), shown);
            assert_eq!(shown, names.len().min(grid.cells()));
            assert_eq!(layout.stale, [Cell::new(2, 2)]);
            // What is kept afterwards names every cell once and every name once.
            let after = carried_out(&names, &kept, &layout);
            let mut names_kept: Vec<&str> = after.iter().map(|(_, name)| *name).collect();
            names_kept.sort_unstable();
            names_kept.dedup();
            assert_eq!(names_kept.len(), after.len());
        }
    }
}
