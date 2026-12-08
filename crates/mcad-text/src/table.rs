//! Tables: cells, merging and a text round trip (P6.6, partial).
//!
//! - A [`Table`] is a grid of cells with column widths and row heights. Each cell holds
//!   MTEXT source (see `mtext`), so cell text can carry formatting codes.
//! - [`Table::merge`] joins a rectangle of cells into one. The top-left cell keeps its
//!   text. The text of the other cells is dropped. This is our rule and must be checked
//!   against a reference application (needs reference files).
//! - [`Table::to_text`] and [`Table::from_text`] write and read a line-based form. A
//!   round trip gives back the same table.
//! - [`Table::run_script`] applies `CELL`, `MERGE` and `UNMERGE` lines, so a test can
//!   describe a table in a few lines.
//!
//! Not done: TABLE and TABLESTYLE commands and the in-place cell editor (see the editor
//! in `editor`), storing tables as ACAD_TABLE entities in a drawing, cell formats such as
//! borders and fills, and DWG round trips (need reference files).

use std::fmt;

/// How a cell relates to the merge that covers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Span {
    /// A cell that stands alone, or the top-left of a merge covering `rows` by `cols` cells.
    Own {
        /// Rows covered, at least 1.
        rows: usize,
        /// Columns covered, at least 1.
        cols: usize,
    },
    /// A cell covered by the merge whose top-left cell is at `anchor` (row, column).
    Covered {
        /// Row and column of the top-left cell of the merge.
        anchor: (usize, usize),
    },
}

/// One cell: its MTEXT source and how it is merged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    /// MTEXT source. It contains no newlines (use `\P` for a paragraph break).
    pub text: String,
    /// The merge state.
    pub span: Span,
}

/// Errors from table editing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableError {
    /// A row or column count of zero, or a non-positive size.
    BadSize,
    /// The cell is outside the table.
    OutOfRange(usize, usize),
    /// The cell is covered by a merge, so its text cannot change. Edit the top-left cell.
    Covered(usize, usize),
    /// A merge overlaps an existing merge.
    Overlap(usize, usize),
    /// The text has a newline or a tab, which the line form cannot hold.
    BadText,
    /// A line of a table text or script could not be read.
    BadLine(String),
}

impl fmt::Display for TableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadSize => write!(
                f,
                "a table needs at least one row and one column, with positive sizes"
            ),
            Self::OutOfRange(r, c) => write!(f, "cell {r},{c} is outside the table"),
            Self::Covered(r, c) => write!(f, "cell {r},{c} is covered by a merge"),
            Self::Overlap(r, c) => write!(f, "the merge at {r},{c} overlaps another merge"),
            Self::BadText => write!(f, "cell text cannot contain a newline or a tab"),
            Self::BadLine(l) => write!(f, "cannot read table line: {l}"),
        }
    }
}

impl std::error::Error for TableError {}

/// A table: a grid of cells with column widths and row heights.
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    rows: usize,
    cols: usize,
    col_widths: Vec<f64>,
    row_heights: Vec<f64>,
    cells: Vec<Cell>,
}

impl Table {
    /// A table of empty cells, all columns `col_width` wide and all rows `row_height` high.
    ///
    /// # Errors
    /// [`TableError::BadSize`] for zero rows or columns, or a size that is not positive.
    pub fn new(
        rows: usize,
        cols: usize,
        col_width: f64,
        row_height: f64,
    ) -> Result<Self, TableError> {
        if rows == 0
            || cols == 0
            || col_width <= 0.0
            || row_height <= 0.0
            || !col_width.is_finite()
            || !row_height.is_finite()
        {
            return Err(TableError::BadSize);
        }
        Ok(Self {
            rows,
            cols,
            col_widths: vec![col_width; cols],
            row_heights: vec![row_height; rows],
            cells: vec![
                Cell {
                    text: String::new(),
                    span: Span::Own { rows: 1, cols: 1 },
                };
                rows * cols
            ],
        })
    }

    /// Row count.
    #[must_use]
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Column count.
    #[must_use]
    pub fn cols(&self) -> usize {
        self.cols
    }

    /// Total width and height.
    #[must_use]
    pub fn size(&self) -> (f64, f64) {
        (self.col_widths.iter().sum(), self.row_heights.iter().sum())
    }

    fn index(&self, r: usize, c: usize) -> Result<usize, TableError> {
        if r < self.rows && c < self.cols {
            Ok(r * self.cols + c)
        } else {
            Err(TableError::OutOfRange(r, c))
        }
    }

    /// The cell at (row, column), if it is in the table.
    #[must_use]
    pub fn cell(&self, r: usize, c: usize) -> Option<&Cell> {
        self.index(r, c).ok().and_then(|i| self.cells.get(i))
    }

    /// Sets a cell's text. Covered cells cannot be changed directly.
    ///
    /// # Errors
    /// [`TableError::OutOfRange`], [`TableError::Covered`] or [`TableError::BadText`].
    pub fn set_text(&mut self, r: usize, c: usize, text: &str) -> Result<(), TableError> {
        if text.contains('\n') || text.contains('\t') || text.contains('\r') {
            return Err(TableError::BadText);
        }
        let i = self.index(r, c)?;
        match self.cells.get_mut(i) {
            Some(cell) => match cell.span {
                Span::Covered { .. } => Err(TableError::Covered(r, c)),
                Span::Own { .. } => {
                    cell.text = text.to_string();
                    Ok(())
                }
            },
            None => Err(TableError::OutOfRange(r, c)),
        }
    }

    /// Merges the rectangle from (r1, c1) to (r2, c2), inclusive, into one cell. The
    /// corners may be given in either order.
    ///
    /// # Errors
    /// [`TableError::OutOfRange`] or [`TableError::Overlap`] when a cell in the rectangle
    /// is already part of a merge.
    pub fn merge(&mut self, r1: usize, c1: usize, r2: usize, c2: usize) -> Result<(), TableError> {
        let (top, bottom) = (r1.min(r2), r1.max(r2));
        let (left, right) = (c1.min(c2), c1.max(c2));
        self.index(bottom, right)?;
        for r in top..=bottom {
            for c in left..=right {
                let i = self.index(r, c)?;
                if let Some(cell) = self.cells.get(i) {
                    if cell.span != (Span::Own { rows: 1, cols: 1 }) {
                        return Err(TableError::Overlap(r, c));
                    }
                }
            }
        }
        let rows = bottom - top + 1;
        let cols = right - left + 1;
        for r in top..=bottom {
            for c in left..=right {
                let i = self.index(r, c)?;
                let is_anchor = r == top && c == left;
                if let Some(cell) = self.cells.get_mut(i) {
                    if is_anchor {
                        cell.span = Span::Own { rows, cols };
                    } else {
                        cell.span = Span::Covered {
                            anchor: (top, left),
                        };
                        cell.text.clear();
                    }
                }
            }
        }
        Ok(())
    }

    /// Splits the merge that contains (r, c) back into single cells. The top-left text is
    /// kept. Does nothing for a cell that is not merged.
    ///
    /// # Errors
    /// [`TableError::OutOfRange`].
    pub fn unmerge(&mut self, r: usize, c: usize) -> Result<(), TableError> {
        let i = self.index(r, c)?;
        let anchor = match self.cells.get(i).map(|cell| cell.span) {
            Some(Span::Own { .. }) => (r, c),
            Some(Span::Covered { anchor }) => anchor,
            None => return Err(TableError::OutOfRange(r, c)),
        };
        let (ar, ac) = anchor;
        let (rows, cols) = match self.cells.get(ar * self.cols + ac).map(|cell| cell.span) {
            Some(Span::Own { rows, cols }) => (rows, cols),
            _ => (1, 1),
        };
        for rr in ar..ar + rows {
            for cc in ac..ac + cols {
                let idx = self.index(rr, cc)?;
                if let Some(cell) = self.cells.get_mut(idx) {
                    cell.span = Span::Own { rows: 1, cols: 1 };
                }
            }
        }
        Ok(())
    }

    /// Writes the table as lines: a header, the sizes, then one line per cell.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut out = format!("TABLE {} {}\n", self.rows, self.cols);
        out.push('W');
        for w in &self.col_widths {
            out.push_str(&format!(" {w}"));
        }
        out.push('\n');
        out.push('H');
        for h in &self.row_heights {
            out.push_str(&format!(" {h}"));
        }
        out.push('\n');
        for r in 0..self.rows {
            for c in 0..self.cols {
                if let Some(cell) = self.cell(r, c) {
                    match cell.span {
                        Span::Own { rows, cols } => {
                            out.push_str(&format!("C {r} {c} {rows} {cols}\t{}\n", cell.text))
                        }
                        Span::Covered { anchor } => {
                            out.push_str(&format!("K {r} {c} {} {}\n", anchor.0, anchor.1))
                        }
                    }
                }
            }
        }
        out
    }

    /// Reads a table written by [`Table::to_text`].
    ///
    /// # Errors
    /// [`TableError::BadLine`] for a line that cannot be read, or [`TableError::BadSize`].
    pub fn from_text(text: &str) -> Result<Self, TableError> {
        let mut lines = text.lines();
        let bad = |l: &str| TableError::BadLine(l.to_string());
        let head = lines.next().ok_or_else(|| bad(""))?;
        let mut h = head.split_whitespace();
        if h.next() != Some("TABLE") {
            return Err(bad(head));
        }
        let rows: usize = h
            .next()
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| bad(head))?;
        let cols: usize = h
            .next()
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| bad(head))?;
        let mut table = Self::new(rows, cols, 1.0, 1.0)?;
        let widths = lines.next().ok_or_else(|| bad("W"))?;
        let heights = lines.next().ok_or_else(|| bad("H"))?;
        let ws: Vec<f64> = widths
            .strip_prefix('W')
            .ok_or_else(|| bad(widths))?
            .split_whitespace()
            .map(|v| v.parse().map_err(|_| bad(widths)))
            .collect::<Result<_, _>>()?;
        let hs: Vec<f64> = heights
            .strip_prefix('H')
            .ok_or_else(|| bad(heights))?
            .split_whitespace()
            .map(|v| v.parse().map_err(|_| bad(heights)))
            .collect::<Result<_, _>>()?;
        if ws.len() != cols
            || hs.len() != rows
            || ws.iter().chain(&hs).any(|v| *v <= 0.0 || !v.is_finite())
        {
            return Err(bad(widths));
        }
        table.col_widths = ws;
        table.row_heights = hs;
        for line in lines {
            if let Some(rest) = line.strip_prefix("C ") {
                let (nums, text) = rest.split_once('\t').unwrap_or((rest, ""));
                let v: Vec<usize> = nums
                    .split_whitespace()
                    .map(|x| x.parse().map_err(|_| bad(line)))
                    .collect::<Result<_, _>>()?;
                let [r, c, rs, cs] = v[..] else {
                    return Err(bad(line));
                };
                let i = table.index(r, c).map_err(|_| bad(line))?;
                if let Some(slot) = table.cells.get_mut(i) {
                    *slot = Cell {
                        text: text.to_string(),
                        span: Span::Own { rows: rs, cols: cs },
                    };
                }
            } else if let Some(rest) = line.strip_prefix("K ") {
                let v: Vec<usize> = rest
                    .split_whitespace()
                    .map(|x| x.parse().map_err(|_| bad(line)))
                    .collect::<Result<_, _>>()?;
                let [r, c, ar, ac] = v[..] else {
                    return Err(bad(line));
                };
                let i = table.index(r, c).map_err(|_| bad(line))?;
                if let Some(slot) = table.cells.get_mut(i) {
                    *slot = Cell {
                        text: String::new(),
                        span: Span::Covered { anchor: (ar, ac) },
                    };
                }
            } else if !line.is_empty() {
                return Err(bad(line));
            }
        }
        Ok(table)
    }

    /// Applies script lines to a table: `CELL r c text`, `MERGE r1 c1 r2 c2` and
    /// `UNMERGE r c`. Blank lines and lines starting with `;` are skipped.
    ///
    /// # Errors
    /// The first line that cannot be read or applied.
    pub fn run_script(&mut self, script: &str) -> Result<(), TableError> {
        for raw in script.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with(';') {
                continue;
            }
            let bad = || TableError::BadLine(line.to_string());
            let (cmd, rest) = line.split_once(' ').unwrap_or((line, ""));
            match cmd.to_ascii_uppercase().as_str() {
                "CELL" => {
                    let mut parts = rest.splitn(3, ' ');
                    let r: usize = parts.next().and_then(|v| v.parse().ok()).ok_or_else(bad)?;
                    let c: usize = parts.next().and_then(|v| v.parse().ok()).ok_or_else(bad)?;
                    let text = parts.next().unwrap_or("");
                    self.set_text(r, c, text)?;
                }
                "MERGE" => {
                    let v: Vec<usize> = rest
                        .split_whitespace()
                        .map(|x| x.parse().map_err(|_| bad()))
                        .collect::<Result<_, _>>()?;
                    let [r1, c1, r2, c2] = v[..] else {
                        return Err(bad());
                    };
                    self.merge(r1, c1, r2, c2)?;
                }
                "UNMERGE" => {
                    let v: Vec<usize> = rest
                        .split_whitespace()
                        .map(|x| x.parse().map_err(|_| bad()))
                        .collect::<Result<_, _>>()?;
                    let [r, c] = v[..] else { return Err(bad()) };
                    self.unmerge(r, c)?;
                }
                _ => return Err(bad()),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn a_new_table_has_empty_cells_and_the_right_size() {
        let t = Table::new(2, 3, 10.0, 4.0).expect("table");
        assert_eq!(t.size(), (30.0, 8.0));
        assert_eq!(t.cell(1, 2).expect("cell").text, "");
        assert!(Table::new(0, 3, 1.0, 1.0).is_err());
        assert!(Table::new(2, 2, -1.0, 1.0).is_err());
    }

    #[test]
    fn merging_keeps_the_top_left_text_and_covers_the_rest() {
        let mut t = Table::new(3, 3, 10.0, 4.0).expect("table");
        t.set_text(0, 0, "Title").expect("set");
        t.set_text(0, 1, "dropped").expect("set");
        t.merge(0, 0, 0, 2).expect("merge");
        assert_eq!(
            t.cell(0, 0).expect("cell").span,
            Span::Own { rows: 1, cols: 3 }
        );
        assert_eq!(t.cell(0, 0).expect("cell").text, "Title");
        assert_eq!(
            t.cell(0, 1).expect("cell").span,
            Span::Covered { anchor: (0, 0) }
        );
        assert_eq!(t.cell(0, 1).expect("cell").text, "");
        assert_eq!(t.set_text(0, 1, "x"), Err(TableError::Covered(0, 1)));
    }

    #[test]
    fn overlapping_merges_are_refused_and_corners_can_be_in_any_order() {
        let mut t = Table::new(3, 3, 10.0, 4.0).expect("table");
        t.merge(1, 1, 0, 0).expect("merge reversed corners");
        assert_eq!(
            t.cell(0, 0).expect("cell").span,
            Span::Own { rows: 2, cols: 2 }
        );
        assert_eq!(t.merge(1, 1, 2, 2), Err(TableError::Overlap(1, 1)));
        assert_eq!(t.merge(0, 0, 5, 5), Err(TableError::OutOfRange(5, 5)));
    }

    #[test]
    fn unmerge_splits_a_merge_from_any_of_its_cells() {
        let mut t = Table::new(2, 2, 10.0, 4.0).expect("table");
        t.set_text(0, 0, "A").expect("set");
        t.merge(0, 0, 1, 1).expect("merge");
        t.unmerge(1, 1).expect("unmerge from a covered cell");
        assert_eq!(
            t.cell(0, 0).expect("cell").span,
            Span::Own { rows: 1, cols: 1 }
        );
        assert_eq!(t.cell(0, 0).expect("cell").text, "A");
        assert_eq!(
            t.cell(1, 1).expect("cell").span,
            Span::Own { rows: 1, cols: 1 }
        );
        t.set_text(1, 1, "now editable").expect("set");
    }

    #[test]
    fn the_text_form_round_trips() {
        let mut t = Table::new(2, 3, 12.5, 6.0).expect("table");
        t.set_text(0, 0, "{\\LHeader\\l}").expect("set");
        t.set_text(1, 2, "3.5 \\P second").expect("set");
        t.merge(0, 0, 0, 1).expect("merge");
        let text = t.to_text();
        assert_eq!(Table::from_text(&text).expect("read back"), t);
    }

    #[test]
    fn bad_text_is_refused_and_bad_input_is_an_error() {
        let mut t = Table::new(1, 1, 1.0, 1.0).expect("table");
        assert_eq!(t.set_text(0, 0, "a\nb"), Err(TableError::BadText));
        assert!(Table::from_text("NOPE").is_err());
        assert!(Table::from_text("TABLE 1 1\nW 1\nH 1\nC 9 9 1 1\t").is_err());
    }

    #[test]
    fn a_script_describes_a_table() {
        let mut t = Table::new(3, 2, 20.0, 5.0).expect("table");
        t.run_script(
            "; a title row over two columns\nCELL 0 0 Schedule\nMERGE 0 0 0 1\nCELL 1 0 Door\nCELL 1 1 D1\nCELL 2 0 Window\nUNMERGE 0 1\n",
        )
        .expect("script");
        assert_eq!(t.cell(0, 0).expect("cell").text, "Schedule");
        assert_eq!(
            t.cell(0, 0).expect("cell").span,
            Span::Own { rows: 1, cols: 1 }
        );
        assert_eq!(t.cell(2, 0).expect("cell").text, "Window");
        assert!(t.run_script("MERGE 0 0\n").is_err());
        assert!(t.run_script("FROBNICATE\n").is_err());
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod fuzz_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn random_edits_round_trip_through_the_text_form(
            ops in prop::collection::vec((0u8..3, 0usize..4, 0usize..4, 0usize..4, 0usize..4), 0..30)
        ) {
            let mut t = Table::new(4, 4, 10.0, 5.0).expect("table");
            for (op, a, b, c, d) in ops {
                match op {
                    0 => { let _ = t.set_text(a, b, "x"); }
                    1 => { let _ = t.merge(a, b, c, d); }
                    _ => { let _ = t.unmerge(a, b); }
                }
            }
            prop_assert_eq!(Table::from_text(&t.to_text()).expect("read back"), t);
        }
    }
}
