//! A grid of character cells in a window, the way a terminal shows text.
//!
//! Only the measures are here: the program that draws such a grid and the
//! desktop, which gives the first Command Prompt a window that holds whole
//! rows and columns, have to agree on them.

use super::font::{CELL_H, CELL_W};

/// Blank space between the edge of the window and the text, in pixels.
pub const PADDING: usize = 8;

/// Size of the client area that holds a grid of the given size.
pub const fn client_size(columns: usize, rows: usize) -> (usize, usize) {
    (columns * CELL_W + 2 * PADDING, rows * CELL_H + 2 * PADDING)
}

/// The largest grid that fits into a client area of the given size; one
/// cell at least.
pub const fn grid_size(width: usize, height: usize) -> (usize, usize) {
    let columns = width.saturating_sub(2 * PADDING) / CELL_W;
    let rows = height.saturating_sub(2 * PADDING) / CELL_H;
    (
        if columns == 0 { 1 } else { columns },
        if rows == 0 { 1 } else { rows },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_made_for_a_grid_holds_exactly_that_grid() {
        for (columns, rows) in [(1, 1), (24, 4), (80, 25), (132, 50)] {
            let (width, height) = client_size(columns, rows);
            assert_eq!(grid_size(width, height), (columns, rows));
            // One pixel less, and the last column and row do not fit.
            assert_eq!(
                grid_size(width - 1, height - 1),
                ((columns - 1).max(1), (rows - 1).max(1))
            );
        }
    }

    #[test]
    fn a_window_too_small_for_a_cell_still_has_one() {
        assert_eq!(grid_size(0, 0), (1, 1));
        assert_eq!(grid_size(2 * PADDING, 2 * PADDING), (1, 1));
    }
}
