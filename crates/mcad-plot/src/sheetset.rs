//! Sheet sets for P11.4: an ordered list of sheets, each naming a drawing and a layout, with a
//! text format, validation, a check of drawing references, and the link to batch publish.
//!
//! The text format is ours:
//!
//! ```text
//! # CrustaceanCAD sheet set v1
//! SHEET A-101 | Ground floor plan | floor1.dxf | Plan
//! ```
//!
//! Fields are separated by `|`, and a title cannot contain `|`. A sheet number must be unique
//! without regard to case, and it becomes part of the output file name, so it cannot contain a
//! character that a file name cannot hold.
//!
//! Not done: the sheet set manager window, sheet-set templates, sheet cross-references, and
//! publishing to a real folder (the virtual folder of [`crate::publish`] is used). Nothing here
//! is compared with the reference application's sheet set files.

use std::collections::BTreeMap;
use std::fmt;

use crate::PageSetup;
use crate::publish::SheetList;

/// The header written at the top of every sheet set file.
pub const HEADER: &str = "# CrustaceanCAD sheet set v1";

/// One sheet: its number, title, drawing and layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetEntry {
    /// The sheet number, unique in the set without regard to case.
    pub number: String,
    /// The sheet title.
    pub title: String,
    /// The drawing file the sheet comes from.
    pub drawing: String,
    /// The layout of the drawing to publish.
    pub layout: String,
}

/// Why a sheet set operation was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SheetSetError {
    /// A required field is blank.
    Blank(&'static str),
    /// A sheet number is not allowed in a file name.
    BadNumber(String),
    /// Another sheet has this number, without regard to case.
    DuplicateNumber(String),
    /// A title contains the field separator.
    SeparatorInTitle(String),
    /// No sheet has this number.
    UnknownSheet(String),
    /// The move target is past the end of the set.
    BadPosition(usize),
    /// A sheet's layout has no page setup in the list given to publish.
    MissingSetup(String),
    /// A line of the text format could not be read.
    Parse {
        /// The 1-based line number.
        line: usize,
        /// What was wrong.
        message: String,
    },
}

impl fmt::Display for SheetSetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SheetSetError::Blank(field) => write!(f, "the {field} cannot be blank"),
            SheetSetError::BadNumber(n) => write!(f, "{n:?} cannot be a sheet number"),
            SheetSetError::DuplicateNumber(n) => write!(f, "sheet {n} is already in the set"),
            SheetSetError::SeparatorInTitle(t) => write!(f, "title {t:?} contains |"),
            SheetSetError::UnknownSheet(n) => write!(f, "no sheet numbered {n}"),
            SheetSetError::BadPosition(p) => write!(f, "position {p} is past the end of the set"),
            SheetSetError::MissingSetup(l) => write!(f, "no page setup for layout {l}"),
            SheetSetError::Parse { line, message } => write!(f, "line {line}: {message}"),
        }
    }
}

impl std::error::Error for SheetSetError {}

/// Whether a sheet's drawing can be found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetStatus {
    /// The sheet's drawing is among the available drawings.
    Ready,
    /// The sheet names a drawing that is not available.
    MissingDrawing,
}

/// One row of a sheet set panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetRow {
    /// The sheet number.
    pub number: String,
    /// The sheet title.
    pub title: String,
    /// The drawing the sheet shows.
    pub drawing: String,
    /// Whether the drawing is available.
    pub status: SheetStatus,
}

/// A sheet set: the sheets, in order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SheetSet {
    sheets: Vec<SheetEntry>,
}

impl SheetSet {
    /// An empty sheet set.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a sheet at the end. The number is trimmed and must be unique.
    ///
    /// # Errors
    ///
    /// Returns [`SheetSetError::Blank`] for a blank drawing or layout, [`SheetSetError::BadNumber`]
    /// for a number with a character a file name cannot hold, [`SheetSetError::DuplicateNumber`],
    /// and [`SheetSetError::SeparatorInTitle`] for a title with `|`.
    pub fn add(
        &mut self,
        number: &str,
        title: &str,
        drawing: &str,
        layout: &str,
    ) -> Result<(), SheetSetError> {
        let number = number.trim();
        if number.is_empty() {
            return Err(SheetSetError::Blank("sheet number"));
        }
        if number
            .chars()
            .any(|c| "/\\:*?\"<>|".contains(c) || c.is_control())
        {
            return Err(SheetSetError::BadNumber(number.to_string()));
        }
        if self
            .sheets
            .iter()
            .any(|s| s.number.eq_ignore_ascii_case(number))
        {
            return Err(SheetSetError::DuplicateNumber(number.to_string()));
        }
        if title.contains('|') {
            return Err(SheetSetError::SeparatorInTitle(title.to_string()));
        }
        if drawing.trim().is_empty() {
            return Err(SheetSetError::Blank("drawing"));
        }
        if layout.trim().is_empty() {
            return Err(SheetSetError::Blank("layout"));
        }
        self.sheets.push(SheetEntry {
            number: number.to_string(),
            title: title.trim().to_string(),
            drawing: drawing.trim().to_string(),
            layout: layout.trim().to_string(),
        });
        Ok(())
    }

    /// Removes the sheet with this number. Returns whether it was there.
    pub fn remove(&mut self, number: &str) -> bool {
        let before = self.sheets.len();
        self.sheets
            .retain(|s| !s.number.eq_ignore_ascii_case(number.trim()));
        self.sheets.len() != before
    }

    /// Moves the sheet with this number to position `to` (0-based, and at most the last index).
    ///
    /// # Errors
    ///
    /// Returns [`SheetSetError::UnknownSheet`] or [`SheetSetError::BadPosition`].
    pub fn move_to(&mut self, number: &str, to: usize) -> Result<(), SheetSetError> {
        let from = self
            .position(number)
            .ok_or_else(|| SheetSetError::UnknownSheet(number.trim().to_string()))?;
        if to >= self.sheets.len() {
            return Err(SheetSetError::BadPosition(to));
        }
        let sheet = self.sheets.remove(from);
        self.sheets.insert(to, sheet);
        Ok(())
    }

    /// Changes the title of a sheet.
    ///
    /// # Errors
    ///
    /// Returns [`SheetSetError::UnknownSheet`] or [`SheetSetError::SeparatorInTitle`].
    pub fn set_title(&mut self, number: &str, title: &str) -> Result<(), SheetSetError> {
        if title.contains('|') {
            return Err(SheetSetError::SeparatorInTitle(title.to_string()));
        }
        let i = self
            .position(number)
            .ok_or_else(|| SheetSetError::UnknownSheet(number.trim().to_string()))?;
        self.sheets[i].title = title.trim().to_string();
        Ok(())
    }

    /// The sheets, in order.
    #[must_use]
    pub fn sheets(&self) -> &[SheetEntry] {
        &self.sheets
    }

    /// The sheet with this number, without regard to case.
    #[must_use]
    pub fn get(&self, number: &str) -> Option<&SheetEntry> {
        self.position(number).map(|i| &self.sheets[i])
    }

    /// The drawings that the sheets name and that are not in `available`, without repeats, in
    /// order of first mention.
    #[must_use]
    pub fn missing_drawings(&self, available: &[&str]) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for s in &self.sheets {
            let found = available.iter().any(|a| a.eq_ignore_ascii_case(&s.drawing));
            if !found && !out.iter().any(|o| o.eq_ignore_ascii_case(&s.drawing)) {
                out.push(s.drawing.clone());
            }
        }
        out
    }

    /// One row per sheet for a sheet set panel: the sheet's own fields, and whether its drawing
    /// is among `available`.
    #[must_use]
    pub fn status_rows(&self, available: &[&str]) -> Vec<SheetRow> {
        self.sheets
            .iter()
            .map(|s| {
                let found = available.iter().any(|a| a.eq_ignore_ascii_case(&s.drawing));
                SheetRow {
                    number: s.number.clone(),
                    title: s.title.clone(),
                    drawing: s.drawing.clone(),
                    status: if found {
                        SheetStatus::Ready
                    } else {
                        SheetStatus::MissingDrawing
                    },
                }
            })
            .collect()
    }

    /// The sheets as a publish list, in sheet order. Each sheet's name is its number and title,
    /// and its page setup is the one for its layout in `setups`.
    ///
    /// # Errors
    ///
    /// Returns [`SheetSetError::MissingSetup`] for the first sheet whose layout has no setup.
    pub fn publish_list(
        &self,
        setups: &BTreeMap<String, PageSetup>,
    ) -> Result<SheetList, SheetSetError> {
        let mut list = SheetList::default();
        for s in &self.sheets {
            let setup = setups
                .get(&s.layout)
                .ok_or_else(|| SheetSetError::MissingSetup(s.layout.clone()))?;
            let name = if s.title.is_empty() {
                s.number.clone()
            } else {
                format!("{} - {}", s.number, s.title)
            };
            list.push(&name, setup.clone());
        }
        Ok(list)
    }

    /// The file text: the header, then one `SHEET number | title | drawing | layout` line each.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut out = String::from(HEADER);
        out.push('\n');
        for s in &self.sheets {
            out.push_str(&format!(
                "SHEET {} | {} | {} | {}\n",
                s.number, s.title, s.drawing, s.layout
            ));
        }
        out
    }

    /// Reads the text format. Blank lines and `#` comments are skipped. The first bad line stops
    /// the read and is reported with its number.
    ///
    /// # Errors
    ///
    /// Returns [`SheetSetError::Parse`] for a bad line, or the error from [`SheetSet::add`]
    /// wrapped the same way.
    pub fn from_text(text: &str) -> Result<Self, SheetSetError> {
        let mut set = SheetSet::new();
        for (i, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let number = i + 1;
            let body = line
                .strip_prefix("SHEET ")
                .ok_or_else(|| SheetSetError::Parse {
                    line: number,
                    message: "expected SHEET number | title | drawing | layout".to_string(),
                })?;
            let fields: Vec<&str> = body.split('|').map(str::trim).collect();
            let [sheet_number, title, drawing, layout] = fields.as_slice() else {
                return Err(SheetSetError::Parse {
                    line: number,
                    message: "expected four fields separated by |".to_string(),
                });
            };
            set.add(sheet_number, title, drawing, layout)
                .map_err(|e| SheetSetError::Parse {
                    line: number,
                    message: e.to_string(),
                })?;
        }
        Ok(set)
    }

    fn position(&self, number: &str) -> Option<usize> {
        self.sheets
            .iter()
            .position(|s| s.number.eq_ignore_ascii_case(number.trim()))
    }
}

#[cfg(test)]
mod status_row_tests {
    use super::*;

    #[test]
    fn status_rows_mark_sheets_whose_drawing_is_missing() {
        let mut set = SheetSet::new();
        set.add("A-101", "Plan", "level1.dwg", "A1").ok();
        set.add("A-102", "Section", "missing.dwg", "A1").ok();
        let rows = set.status_rows(&["LEVEL1.DWG"]);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows.first().map(|r| r.status), Some(SheetStatus::Ready));
        assert_eq!(
            rows.get(1).map(|r| r.status),
            Some(SheetStatus::MissingDrawing)
        );
        assert_eq!(rows.get(1).map(|r| r.number.as_str()), Some("A-102"));
    }
}
