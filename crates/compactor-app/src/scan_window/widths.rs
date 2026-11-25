//! Column widths by position in the window: the first column, the second, and so on. A width
//! belongs to the position, not to the folder shown there, so it survives navigation, rescans
//! and re-sorts. A new window starts from the widths saved in the preferences, the last width
//! the user set for each position.

use gpui::{Pixels, px};

use crate::theme::{COLUMN_MAX_WIDTH, COLUMN_MIN_WIDTH, COLUMN_WIDTH};

/// A width within the column limits.
pub fn clamp(width: Pixels) -> Pixels {
    width.clamp(COLUMN_MIN_WIDTH, COLUMN_MAX_WIDTH)
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct ColumnWidths {
    /// Positions past the end use [`COLUMN_WIDTH`].
    widths: Vec<Pixels>,
}

impl ColumnWidths {
    /// The widths saved in the preferences, in pixels by position.
    pub fn from_saved(saved: &[f32]) -> ColumnWidths {
        ColumnWidths {
            widths: saved.iter().map(|width| clamp(px(*width))).collect(),
        }
    }

    pub fn get(&self, position: usize) -> Pixels {
        self.widths.get(position).copied().unwrap_or(COLUMN_WIDTH)
    }

    /// Where the column at `position` starts: the widths of the columns before it.
    pub fn left(&self, position: usize) -> Pixels {
        (0..position).map(|at| self.get(at)).sum()
    }

    /// Sets a position's width within the limits and returns what it became.
    pub fn set(&mut self, position: usize, width: Pixels) -> Pixels {
        if self.widths.len() <= position {
            self.widths.resize(position + 1, COLUMN_WIDTH);
        }
        let width = clamp(width);
        self.widths[position] = width;
        width
    }

    /// Back to the default width for every position.
    pub fn reset(&mut self) {
        self.widths.clear();
    }
}

/// The width that fits a row's longest name: the name plus everything else in the row, which is
/// `chrome` and holds the size cell.
pub fn fit(longest_name: Pixels, chrome: Pixels) -> Pixels {
    clamp((longest_name + chrome).ceil())
}

/// Records `width` as the last width used for `position` in the saved widths, which keep the
/// default for positions in between.
pub fn save(saved: &mut Vec<f32>, position: usize, width: Pixels) {
    if saved.len() <= position {
        saved.resize(position + 1, f32::from(COLUMN_WIDTH));
    }
    saved[position] = f32::from(clamp(width));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_stay_within_the_limits() {
        let mut widths = ColumnWidths::default();
        assert_eq!(widths.set(0, px(40.)), COLUMN_MIN_WIDTH);
        assert_eq!(widths.set(1, px(5000.)), COLUMN_MAX_WIDTH);
        assert_eq!(widths.set(2, px(300.)), px(300.));
        assert_eq!(
            ColumnWidths::from_saved(&[10., 900.]).get(0),
            COLUMN_MIN_WIDTH
        );
    }

    #[test]
    fn a_position_keeps_its_width_and_the_others_their_default() {
        let mut widths = ColumnWidths::default();
        widths.set(1, px(200.));
        assert_eq!(widths.get(0), COLUMN_WIDTH);
        assert_eq!(widths.get(1), px(200.));
        assert_eq!(widths.get(7), COLUMN_WIDTH);
        assert_eq!(widths.left(2), COLUMN_WIDTH + px(200.));
        assert_eq!(widths.left(0), px(0.));
    }

    #[test]
    fn fitting_adds_the_row_around_the_name_within_the_limits() {
        let chrome = px(133.);
        assert_eq!(fit(px(100.), chrome), px(233.));
        assert_eq!(fit(px(100.2), chrome), px(234.));
        assert_eq!(fit(px(4.), chrome), COLUMN_MIN_WIDTH);
        assert_eq!(fit(px(2000.), chrome), COLUMN_MAX_WIDTH);
    }

    #[test]
    fn the_last_width_per_position_is_saved_for_new_windows() {
        let mut saved = Vec::new();
        save(&mut saved, 1, px(380.));
        assert_eq!(saved, [252., 380.]);
        save(&mut saved, 0, px(100.));
        save(&mut saved, 1, px(300.));
        assert_eq!(saved, [160., 300.]);
        let widths = ColumnWidths::from_saved(&saved);
        assert_eq!(widths.get(0), px(160.));
        assert_eq!(widths.get(1), px(300.));
        assert_eq!(widths.get(2), COLUMN_WIDTH);
    }

    #[test]
    fn reset_brings_back_the_default() {
        let mut widths = ColumnWidths::from_saved(&[380., 160.]);
        widths.reset();
        assert_eq!(widths, ColumnWidths::default());
        assert_eq!(widths.get(1), COLUMN_WIDTH);
    }
}
