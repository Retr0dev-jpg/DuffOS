//! The grid of the desktop: the cells its icons stand in.
//!
//! The desktop is divided into cells of [`CELL`] pixels, with a margin of
//! [`MARGIN`] pixels around the lot. Cells are counted from the top right
//! corner, where the first icon stands: column 0 is the one at the right
//! edge, row 0 the one at the top. An icon without a place of its own
//! takes the first free cell going down the first column, then down the
//! next one to the left, and so on ([`Grid::first_free`]).
//!
//! The columns reach from one side of the desktop to the other: the first
//! ends at the margin of the right edge, the last begins at the margin of
//! the left edge, and where the width is more than the columns need, what
//! is over lies between them in equal parts. A screen of 1280 pixels has
//! nothing over; one of 1440 has four or five pixels between two columns,
//! and no strip at the left that icons cannot be put on. The rows are counted
//! down from the top, one right below the other, and what is over is
//! above the taskbar.
//!
//! Icons that the user moves go where they are put, as far as there is
//! room: [`Grid::dropped`] for icons that were dragged, [`Grid::stepped`]
//! for icons that an arrow key moves by a cell.

use alloc::vec::Vec;

/// Width and height of a cell in pixels.
pub const CELL: (i32, i32) = (96, 88);
/// What is left free around the cells, in pixels.
pub const MARGIN: i32 = 16;

/// How many characters a line of the name of an icon can have, for characters
/// that are `width` pixels wide. A line leaves a little of the cell free at both
/// ends; it does not where a word of the name would lose its last letter for
/// that and fits into the whole cell.
pub fn name_columns(name: &str, width: i32) -> usize {
    let columns = |room: i32| usize::try_from(room / width.max(1)).unwrap_or(0).max(4);
    let (usual, most) = (columns(CELL.0 - 4), columns(CELL.0));
    let fills = |word: &str| (usual + 1..=most).contains(&duffos_text::width(word));
    if name.split(' ').any(fills) { most } else { usual }
}

/// A cell of the grid.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Cell {
    /// Counted from the right edge of the desktop.
    pub column: u16,
    /// Counted from the top.
    pub row: u16,
}

impl Cell {
    pub const fn new(column: u16, row: u16) -> Cell {
        Cell { column, row }
    }

    /// How far two cells are apart, for comparing: the square of the
    /// straight way between them, in cells.
    fn distance(self, other: Cell) -> u32 {
        let columns = u32::from(self.column.abs_diff(other.column));
        let rows = u32::from(self.row.abs_diff(other.row));
        columns * columns + rows * rows
    }
}

/// A way to go on the desktop, as the arrow keys name it. Left and right
/// are those of the screen: the columns are counted the other way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

/// A rectangle of the desktop, in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// The cells of a desktop of one size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    width: i32,
    columns: u16,
    rows: u16,
}

impl Grid {
    /// The grid of a desktop of `width` by `height` pixels: the part of
    /// the screen above the taskbar.
    pub fn new(width: usize, height: usize) -> Grid {
        let fit = |pixels: usize, cell: i32| {
            let pixels = i32::try_from(pixels).unwrap_or(i32::MAX);
            ((pixels - 2 * MARGIN).max(0) / cell).min(i32::from(u16::MAX)) as u16
        };
        Grid {
            width: i32::try_from(width).unwrap_or(i32::MAX),
            columns: fit(width, CELL.0),
            rows: fit(height, CELL.1),
        }
    }

    pub fn columns(&self) -> u16 {
        self.columns
    }

    pub fn rows(&self) -> u16 {
        self.rows
    }

    /// How many cells there are, which is how many icons can be shown.
    pub fn cells(&self) -> usize {
        usize::from(self.columns) * usize::from(self.rows)
    }

    /// Whether the desktop has this cell.
    pub fn has(&self, cell: Cell) -> bool {
        cell.column < self.columns && cell.row < self.rows
    }

    /// The left edge of a column, in pixels: the first column ends at the
    /// margin of the right edge, the last begins at the margin of the left
    /// edge, and the others lie between them at equal steps, which are as
    /// wide as a cell or a little wider.
    fn left_of(&self, column: u16) -> i32 {
        let first = self.width - MARGIN - CELL.0;
        if self.columns < 2 {
            return first;
        }
        let way = i64::from(first - MARGIN);
        first - (i64::from(column) * way / i64::from(self.columns - 1)) as i32
    }

    /// Where a cell is on the desktop. `None` for a cell the desktop does
    /// not have.
    pub fn area(&self, cell: Cell) -> Option<Area> {
        self.has(cell).then(|| Area {
            x: self.left_of(cell.column),
            y: MARGIN + i32::from(cell.row) * CELL.1,
            width: CELL.0,
            height: CELL.1,
        })
    }

    /// The cell a point of the desktop lies in, if it lies in one.
    pub fn cell_at(&self, x: i32, y: i32) -> Option<Cell> {
        let from_top = y - MARGIN;
        if from_top < 0 {
            return None;
        }
        let row = u16::try_from(from_top / CELL.1).ok()?;
        if row >= self.rows {
            return None;
        }
        let column = (0..self.columns).find(|&column| {
            let left = self.left_of(column);
            x >= left && x < left + CELL.0
        })?;
        Some(Cell { column, row })
    }

    /// The cell a point lies in or is nearest to: for an icon that is let
    /// go of anywhere on the desktop. `None` for a desktop without cells.
    pub fn nearest_cell(&self, x: i32, y: i32) -> Option<Cell> {
        if self.cells() == 0 {
            return None;
        }
        // The column whose middle is nearest. Of two that are equally near
        // the one further right: a point on the left edge of a cell
        // belongs to that cell.
        let column = (0..self.columns).min_by_key(|&column| (i64::from(self.left_of(column)) + i64::from(CELL.0 / 2) - i64::from(x)).abs())?;
        let from_top = (y - MARGIN).max(0) / CELL.1;
        Some(Cell {
            column,
            row: from_top.min(i32::from(self.rows) - 1) as u16,
        })
    }

    /// All cells in the order in which icons take them: down the first
    /// column, then down the next.
    pub fn order(&self) -> impl Iterator<Item = Cell> + use<> {
        let (columns, rows) = (self.columns, self.rows);
        (0..columns).flat_map(move |column| (0..rows).map(move |row| Cell { column, row }))
    }

    /// The first cell in the order of [`Self::order`] that is not taken.
    pub fn first_free(&self, taken: impl Fn(Cell) -> bool) -> Option<Cell> {
        self.order().find(|cell| !taken(*cell))
    }

    /// The free cell that is nearest to `wanted`, which may be a cell this
    /// desktop does not have: where an icon is shown whose own place is on
    /// a larger screen. Of two that are equally near, the earlier one in
    /// the order of [`Self::order`].
    pub fn nearest_free(&self, wanted: Cell, taken: impl Fn(Cell) -> bool) -> Option<Cell> {
        self.order().filter(|cell| !taken(*cell)).min_by_key(|cell| cell.distance(wanted))
    }

    /// The icon an arrow key goes to from the icon in `from`. `icons` are
    /// the cells that hold an icon.
    ///
    /// Up and down stay in the column and go to the next icon there. Left
    /// and right go to the nearest column in that direction that holds an
    /// icon, and in it to the icon whose row is nearest; of two that are
    /// equally near, the upper one. `None` where there is no icon to go
    /// to.
    pub fn neighbour(from: Cell, direction: Direction, icons: &[Cell]) -> Option<Cell> {
        let others = icons.iter().copied().filter(|cell| *cell != from);
        match direction {
            Direction::Up => others.filter(|cell| cell.column == from.column && cell.row < from.row).max_by_key(|cell| cell.row),
            Direction::Down => others.filter(|cell| cell.column == from.column && cell.row > from.row).min_by_key(|cell| cell.row),
            // The columns are counted from the right: the one to the left
            // has the greater number.
            Direction::Left => others
                .filter(|cell| cell.column > from.column)
                .min_by_key(|cell| (cell.column, cell.row.abs_diff(from.row), cell.row)),
            Direction::Right => others
                .filter(|cell| cell.column < from.column)
                .min_by_key(|cell| (core::cmp::Reverse(cell.column), cell.row.abs_diff(from.row), cell.row)),
        }
    }

    /// The cell that lies `columns` columns and `rows` rows from a cell, if
    /// the desktop has it. Columns are counted from the right: a positive
    /// number of columns leads to the left.
    fn offset(&self, cell: Cell, columns: i32, rows: i32) -> Option<Cell> {
        let moved = Cell {
            column: u16::try_from(i32::from(cell.column) + columns).ok()?,
            row: u16::try_from(i32::from(cell.row) + rows).ok()?,
        };
        self.has(moved).then_some(moved)
    }

    /// Where icons stand after the user has dragged them together and let
    /// go: `moving` are the cells they stood in, and each is wanted
    /// `columns` columns and `rows` rows from there. `standing` are the
    /// cells of the icons that were not moved. Returns the new cell of
    /// every moved icon, in the order of `moving`.
    ///
    /// The icons keep their places among each other: if some of them would
    /// leave the desktop, all of them go only as far as the edge. One that
    /// would land on an icon that stays takes the free cell nearest to
    /// where it was wanted. No two icons get the same cell.
    pub fn dropped(&self, standing: &[Cell], moving: &[Cell], columns: i32, rows: i32) -> Vec<Cell> {
        let Some(first) = moving.first() else {
            return Vec::new();
        };
        // As far as the one nearest to an edge can go.
        let mut least = (i32::from(first.column), i32::from(first.row));
        let mut most = least;
        for cell in moving {
            least = (least.0.min(i32::from(cell.column)), least.1.min(i32::from(cell.row)));
            most = (most.0.max(i32::from(cell.column)), most.1.max(i32::from(cell.row)));
        }
        let room = |by: i32, least: i32, most: i32, cells: u16| by.max(-least).min((i32::from(cells) - 1 - most).max(-least));
        let columns = room(columns, least.0, most.0, self.columns);
        let rows = room(rows, least.1, most.1, self.rows);

        // The ones whose cell is free get it; they cannot want the same
        // cell, because they all moved the same way.
        let wanted: Vec<Option<Cell>> = moving
            .iter()
            .map(|cell| self.offset(*cell, columns, rows).filter(|wanted| !standing.contains(wanted)))
            .collect();
        let mut given: Vec<Cell> = wanted.iter().flatten().copied().collect();
        // The others, each as near as there is room.
        let mut placed = Vec::with_capacity(moving.len());
        for (cell, wanted) in moving.iter().zip(&wanted) {
            placed.push(match wanted {
                Some(wanted) => *wanted,
                None => {
                    let aim = Cell {
                        column: (i32::from(cell.column) + columns).max(0) as u16,
                        row: (i32::from(cell.row) + rows).max(0) as u16,
                    };
                    let near = self.nearest_free(aim, |other| standing.contains(&other) || given.contains(&other));
                    let near = near.unwrap_or(*cell);
                    given.push(near);
                    near
                }
            });
        }
        placed
    }

    /// Where icons stand after an arrow key has moved them together by one
    /// step: into the next cells in that direction that hold no icon that
    /// stays, past the ones that do. `None` if there is no room that way:
    /// then nothing moves.
    pub fn stepped(&self, standing: &[Cell], moving: &[Cell], direction: Direction) -> Option<Vec<Cell>> {
        let (columns, rows) = match direction {
            Direction::Up => (0, -1),
            Direction::Down => (0, 1),
            // The columns are counted from the right.
            Direction::Left => (1, 0),
            Direction::Right => (-1, 0),
        };
        if moving.is_empty() {
            return None;
        }
        for steps in 1..=i32::from(self.columns.max(self.rows)) {
            let cells: Option<Vec<Cell>> = moving.iter().map(|cell| self.offset(*cell, columns * steps, rows * steps)).collect();
            // Past the edge: further steps lead no nearer.
            let cells = cells?;
            if cells.iter().all(|cell| !standing.contains(cell)) {
                return Some(cells);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;

    #[test]
    fn a_word_that_fits_into_the_whole_cell_stays_whole() {
        // With letters of 8 pixels 11 of them leave something free, and 12 fill it.
        for (name, columns) in [
            ("Home", 11),
            ("Command Prompt", 11),
            ("Impostazioni", 12),
            ("Impostazioni 2", 12),
            ("Nuovo file di testo.txt", 11),
            ("Proprietà di", 11),
            // This one is broken either way.
            ("Installazione", 11),
            ("", 11),
        ] {
            assert_eq!(name_columns(name, 8), columns, "{name:?}");
        }
        // Letters that leave nothing over; and none so wide that nothing fits.
        assert_eq!(name_columns("Impostazioni", 10), 9);
        assert_eq!(name_columns("Home", 200), 4);
    }

    /// The desktop of a screen: what is above the taskbar of 44 pixels.
    fn of_screen(width: usize, height: usize) -> Grid {
        Grid::new(width, height - 44)
    }

    #[test]
    fn the_screens_have_the_cells_the_plan_counts() {
        let usual = of_screen(1280, 800);
        assert_eq!((usual.columns(), usual.rows(), usual.cells()), (13, 8, 104));
        let small = of_screen(640, 480);
        assert_eq!((small.columns(), small.rows(), small.cells()), (6, 4, 24));
        let middle = of_screen(800, 600);
        assert_eq!((middle.columns(), middle.rows()), (8, 5));
        let large = of_screen(1920, 1080);
        assert_eq!((large.columns(), large.rows()), (19, 11));
    }

    #[test]
    fn a_desktop_that_is_too_small_has_no_cells() {
        for (width, height) in [(0, 0), (100, 100), (127, 1000), (1000, 119), (32, 32)] {
            let grid = Grid::new(width, height);
            assert_eq!(grid.cells(), 0, "{width}x{height}");
            assert_eq!(grid.first_free(|_| false), None);
            assert_eq!(grid.nearest_free(Cell::new(0, 0), |_| false), None);
            assert_eq!(grid.cell_at(10, 10), None);
            assert_eq!(grid.nearest_cell(10, 10), None);
            assert_eq!(grid.area(Cell::new(0, 0)), None);
        }
        // One cell fits exactly.
        let one = Grid::new(128, 120);
        assert_eq!((one.columns(), one.rows()), (1, 1));
        assert_eq!(one.area(Cell::new(0, 0)), Some(Area { x: 16, y: 16, width: 96, height: 88 }));
    }

    #[test]
    fn the_first_cell_is_at_the_top_right() {
        let grid = of_screen(1280, 800);
        // Where the first icon of DuffOS 0.4 stood.
        assert_eq!(grid.area(Cell::new(0, 0)), Some(Area { x: 1168, y: 16, width: 96, height: 88 }));
        assert_eq!(grid.area(Cell::new(1, 0)), Some(Area { x: 1072, y: 16, width: 96, height: 88 }));
        assert_eq!(grid.area(Cell::new(0, 2)), Some(Area { x: 1168, y: 192, width: 96, height: 88 }));
        assert_eq!(grid.area(Cell::new(12, 7)), Some(Area { x: 16, y: 632, width: 96, height: 88 }));
        assert_eq!(grid.area(Cell::new(13, 0)), None);
        assert_eq!(grid.area(Cell::new(0, 8)), None);
    }

    #[test]
    fn the_columns_reach_from_one_side_to_the_other() {
        // A width the cells fill: one right beside the other, as before.
        let usual = of_screen(1280, 800);
        for column in 0..13 {
            assert_eq!(usual.area(Cell::new(column, 0)).unwrap().x, 1168 - 96 * i32::from(column));
        }
        // Widths with something over: the first column at the right
        // margin, the last at the left one, and no two over each other.
        for (width, height) in [(1440, 900), (1920, 1080), (1366, 768), (1024, 768), (640, 480), (2560, 1600), (1001, 777)] {
            let grid = of_screen(width, height);
            let lefts: Vec<i32> = (0..grid.columns()).map(|column| grid.area(Cell::new(column, 0)).unwrap().x).collect();
            assert_eq!(lefts[0], width as i32 - 16 - 96, "{width}");
            assert_eq!(*lefts.last().unwrap(), 16, "{width}");
            for pair in lefts.windows(2) {
                let step = pair[0] - pair[1];
                assert!((96..96 + 16).contains(&step), "{width}: a step of {step}");
            }
        }
        let wide = of_screen(1440, 900);
        assert_eq!((wide.columns(), wide.rows()), (14, 9));
        assert_eq!(wide.area(Cell::new(1, 0)).unwrap().x, 1328 - 100);
        // Between two columns there is desktop that belongs to none, and
        // is nearest to one of the two.
        assert_eq!(wide.cell_at(1326, 60), None);
        assert_eq!(wide.nearest_cell(1326, 60), Some(Cell::new(0, 0)));
        assert_eq!(wide.nearest_cell(1325, 60), Some(Cell::new(1, 0)));
        assert_eq!(wide.nearest_cell(3, 850), Some(Cell::new(13, 8)));
    }

    #[test]
    fn every_point_of_a_cell_leads_back_to_it() {
        for grid in [of_screen(1280, 800), of_screen(640, 480), of_screen(1024, 768), of_screen(1440, 900), Grid::new(1001, 733)] {
            for cell in grid.order() {
                let area = grid.area(cell).unwrap();
                for (x, y) in [
                    (area.x, area.y),
                    (area.x + area.width - 1, area.y),
                    (area.x, area.y + area.height - 1),
                    (area.x + area.width - 1, area.y + area.height - 1),
                    (area.x + 40, area.y + 40),
                ] {
                    assert_eq!(grid.cell_at(x, y), Some(cell), "{x} {y}");
                    assert_eq!(grid.nearest_cell(x, y), Some(cell), "{x} {y}");
                }
            }
        }
    }

    #[test]
    fn a_point_outside_the_cells_is_in_none_but_near_one() {
        let grid = of_screen(1280, 800);
        // The margins, and the strip at the left that is narrower than a cell.
        for (x, y) in [(1270, 50), (700, 5), (5, 300), (700, 730), (-10, 50), (700, -3), (1280, 50)] {
            assert_eq!(grid.cell_at(x, y), None, "{x} {y}");
        }
        assert_eq!(grid.nearest_cell(1270, 50), Some(Cell::new(0, 0)));
        assert_eq!(grid.nearest_cell(5000, -40), Some(Cell::new(0, 0)));
        assert_eq!(grid.nearest_cell(700, 5), grid.cell_at(700, 20));
        assert_eq!(grid.nearest_cell(5, 300), Some(Cell::new(12, 3)));
        assert_eq!(grid.nearest_cell(-300, 5000), Some(Cell::new(12, 7)));
    }

    #[test]
    fn icons_take_the_cells_down_the_columns() {
        let grid = of_screen(640, 480);
        let order: Vec<Cell> = grid.order().collect();
        assert_eq!(order.len(), 24);
        assert_eq!(&order[..6], &[Cell::new(0, 0), Cell::new(0, 1), Cell::new(0, 2), Cell::new(0, 3), Cell::new(1, 0), Cell::new(1, 1)]);
        assert_eq!(order[23], Cell::new(5, 3));

        let mut taken: Vec<Cell> = Vec::new();
        for expected in &order {
            let free = grid.first_free(|cell| taken.contains(&cell)).unwrap();
            assert_eq!(free, *expected);
            taken.push(free);
        }
        assert_eq!(grid.first_free(|cell| taken.contains(&cell)), None);
        // A cell that was given up is the first free one again.
        taken.retain(|cell| *cell != Cell::new(2, 1));
        assert_eq!(grid.first_free(|cell| taken.contains(&cell)), Some(Cell::new(2, 1)));
    }

    #[test]
    fn an_icon_from_a_larger_screen_stands_in_the_nearest_free_cell() {
        let grid = of_screen(640, 480);
        // Its own cell, if the screen has it and it is free.
        assert_eq!(grid.nearest_free(Cell::new(3, 2), |_| false), Some(Cell::new(3, 2)));
        // A row the screen does not have: the last row of the same column.
        assert_eq!(grid.nearest_free(Cell::new(0, 6), |_| false), Some(Cell::new(0, 3)));
        // A column it does not have: the last column, the same row.
        assert_eq!(grid.nearest_free(Cell::new(11, 1), |_| false), Some(Cell::new(5, 1)));
        // Neither: the far corner.
        assert_eq!(grid.nearest_free(Cell::new(12, 7), |_| false), Some(Cell::new(5, 3)));
        // The nearest cell is taken: the next nearest, and of two that are
        // equally near the earlier one.
        let taken = [Cell::new(0, 3)];
        assert_eq!(grid.nearest_free(Cell::new(0, 6), |cell| taken.contains(&cell)), Some(Cell::new(1, 3)));
        let taken = [Cell::new(0, 3), Cell::new(1, 3)];
        assert_eq!(grid.nearest_free(Cell::new(0, 6), |cell| taken.contains(&cell)), Some(Cell::new(2, 3)));
        let taken = [Cell::new(5, 3)];
        assert_eq!(grid.nearest_free(Cell::new(6, 4), |cell| taken.contains(&cell)), Some(Cell::new(4, 3)));
        // Nothing is free.
        assert_eq!(grid.nearest_free(Cell::new(0, 0), |_| true), None);
    }

    #[test]
    fn the_arrow_keys_go_to_the_next_icon() {
        // Seven in the first column, as on a new desktop, and three further
        // to the left.
        let mut icons: Vec<Cell> = (0..7).map(|row| Cell::new(0, row)).collect();
        icons.extend([Cell::new(2, 1), Cell::new(2, 5), Cell::new(4, 3)]);
        let go = |from: Cell, direction| Grid::neighbour(from, direction, &icons);

        assert_eq!(go(Cell::new(0, 0), Direction::Down), Some(Cell::new(0, 1)));
        assert_eq!(go(Cell::new(0, 6), Direction::Down), None);
        assert_eq!(go(Cell::new(0, 3), Direction::Up), Some(Cell::new(0, 2)));
        assert_eq!(go(Cell::new(0, 0), Direction::Up), None);
        // Past cells without an icon.
        assert_eq!(go(Cell::new(2, 1), Direction::Down), Some(Cell::new(2, 5)));
        assert_eq!(go(Cell::new(2, 5), Direction::Up), Some(Cell::new(2, 1)));

        // To the left: the nearest column with an icon, the nearest row in it.
        assert_eq!(go(Cell::new(0, 0), Direction::Left), Some(Cell::new(2, 1)));
        assert_eq!(go(Cell::new(0, 6), Direction::Left), Some(Cell::new(2, 5)));
        // Equally near: the upper one.
        assert_eq!(go(Cell::new(0, 3), Direction::Left), Some(Cell::new(2, 1)));
        assert_eq!(go(Cell::new(2, 5), Direction::Left), Some(Cell::new(4, 3)));
        assert_eq!(go(Cell::new(4, 3), Direction::Left), None);

        // And back to the right.
        assert_eq!(go(Cell::new(4, 3), Direction::Right), Some(Cell::new(2, 1)));
        assert_eq!(go(Cell::new(2, 5), Direction::Right), Some(Cell::new(0, 5)));
        assert_eq!(go(Cell::new(2, 1), Direction::Right), Some(Cell::new(0, 1)));
        assert_eq!(go(Cell::new(0, 1), Direction::Right), None);

        // From a cell that holds no icon, as after its icon was removed.
        assert_eq!(go(Cell::new(1, 2), Direction::Left), Some(Cell::new(2, 1)));
        assert_eq!(go(Cell::new(1, 2), Direction::Right), Some(Cell::new(0, 2)));
        // One icon alone has no neighbour.
        for direction in [Direction::Up, Direction::Down, Direction::Left, Direction::Right] {
            assert_eq!(Grid::neighbour(Cell::new(0, 0), direction, &[Cell::new(0, 0)]), None);
            assert_eq!(Grid::neighbour(Cell::new(0, 0), direction, &[]), None);
        }
    }

    #[test]
    fn dragged_icons_stand_where_they_are_let_go() {
        let grid = of_screen(640, 480);
        let standing = [Cell::new(0, 0), Cell::new(0, 1), Cell::new(2, 2)];
        // One icon, three columns to the left and one row up.
        assert_eq!(grid.dropped(&standing, &[Cell::new(0, 2)], 3, -1), [Cell::new(3, 1)]);
        // Not moved at all: it stays.
        assert_eq!(grid.dropped(&standing, &[Cell::new(0, 2)], 0, 0), [Cell::new(0, 2)]);
        // Three together keep their places among each other.
        let three = [Cell::new(0, 2), Cell::new(0, 3), Cell::new(1, 3)];
        assert_eq!(
            grid.dropped(&standing, &three, 3, -2),
            [Cell::new(3, 0), Cell::new(3, 1), Cell::new(4, 1)]
        );
        // Further than the desktop goes: as far as the edge, all of them.
        assert_eq!(
            grid.dropped(&standing, &three, 30, -30),
            [Cell::new(4, 0), Cell::new(4, 1), Cell::new(5, 1)]
        );
        assert_eq!(
            grid.dropped(&[], &three, -30, 30),
            [Cell::new(0, 2), Cell::new(0, 3), Cell::new(1, 3)]
        );
        // Nothing moved is nothing placed.
        assert_eq!(grid.dropped(&standing, &[], 1, 1), []);
    }

    #[test]
    fn a_dragged_icon_does_not_land_on_one_that_stays() {
        let grid = of_screen(640, 480);
        let standing = [Cell::new(0, 0), Cell::new(0, 1), Cell::new(2, 2)];
        // Onto the icon in (2, 2): the nearest free cell, and of several
        // that are equally near the earliest.
        assert_eq!(grid.dropped(&standing, &[Cell::new(0, 2)], 2, 0), [Cell::new(1, 2)]);
        // Two, of which one lands on it: the other one gets its cell, and
        // the first the nearest that is left. Its own old cell is free.
        let two = [Cell::new(1, 2), Cell::new(1, 3)];
        let placed = grid.dropped(&standing, &two, 1, 0);
        assert_eq!(placed, [Cell::new(1, 2), Cell::new(2, 3)]);
        // Never two in one cell, and never on one that stays, whatever
        // the way.
        let many: Vec<Cell> = (0..4).flat_map(|row| [Cell::new(3, row), Cell::new(4, row)]).collect();
        let standing: Vec<Cell> = (0..4).flat_map(|row| [Cell::new(0, row), Cell::new(1, row)]).collect();
        for columns in -6..=6 {
            for rows in -4..=4 {
                let placed = grid.dropped(&standing, &many, columns, rows);
                assert_eq!(placed.len(), many.len());
                for (index, cell) in placed.iter().enumerate() {
                    assert!(grid.has(*cell), "{columns} {rows}: {cell:?}");
                    assert!(!standing.contains(cell), "{columns} {rows}: {cell:?}");
                    assert!(!placed[..index].contains(cell), "{columns} {rows}: {cell:?} twice");
                }
            }
        }
    }

    #[test]
    fn an_arrow_key_moves_icons_by_a_cell() {
        let grid = of_screen(640, 480);
        let standing = [Cell::new(0, 0), Cell::new(2, 2), Cell::new(3, 2)];
        let step = |moving: &[Cell], direction| grid.stepped(&standing, moving, direction);
        assert_eq!(step(&[Cell::new(1, 1)], Direction::Down), Some(vec![Cell::new(1, 2)]));
        assert_eq!(step(&[Cell::new(1, 1)], Direction::Up), Some(vec![Cell::new(1, 0)]));
        // Left is towards the higher columns.
        assert_eq!(step(&[Cell::new(1, 1)], Direction::Left), Some(vec![Cell::new(2, 1)]));
        assert_eq!(step(&[Cell::new(1, 1)], Direction::Right), Some(vec![Cell::new(0, 1)]));
        // Past the icons that stay: to the first cell behind them.
        assert_eq!(step(&[Cell::new(1, 2)], Direction::Left), Some(vec![Cell::new(4, 2)]));
        assert_eq!(step(&[Cell::new(0, 1)], Direction::Up), None);
        // At the edge nothing moves.
        assert_eq!(step(&[Cell::new(1, 0)], Direction::Up), None);
        assert_eq!(step(&[Cell::new(5, 3)], Direction::Left), None);
        assert_eq!(step(&[Cell::new(5, 3)], Direction::Down), None);
        assert_eq!(step(&[Cell::new(1, 3)], Direction::Right), Some(vec![Cell::new(0, 3)]));
        assert_eq!(step(&[Cell::new(0, 3)], Direction::Right), None);
        // Several move together or not at all.
        let two = [Cell::new(1, 1), Cell::new(1, 2)];
        assert_eq!(step(&two, Direction::Down), Some(vec![Cell::new(1, 2), Cell::new(1, 3)]));
        assert_eq!(step(&[Cell::new(1, 2), Cell::new(1, 3)], Direction::Down), None);
        // One of the two would land on an icon that stays: both go on to
        // where there is room for both.
        assert_eq!(step(&two, Direction::Left), Some(vec![Cell::new(4, 1), Cell::new(4, 2)]));
        assert_eq!(step(&[], Direction::Left), None);
    }
}
