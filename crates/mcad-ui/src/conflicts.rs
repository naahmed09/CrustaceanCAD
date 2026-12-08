//! The conflicts panel model (P11.6, item 5): a list of rows, one per conflict, with a selection.
//!
//! The rows come from the collaboration layer as plain text, so this crate does not depend on
//! the command layer. The panel decides which row is selected and what the user's next choice
//! applies to. The actual keep and dismiss work happens in `mcad_cmd::collab`. Drawing the panel
//! has not been viewed; only the selection logic is tested.

/// One row of the conflicts panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictLine {
    /// The entity the conflict touches.
    pub title: String,
    /// Which change was kept and which was discarded.
    pub detail: String,
}

/// The conflicts panel: its rows and the selected one.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConflictPanel {
    rows: Vec<ConflictLine>,
    selected: Option<usize>,
}

impl ConflictPanel {
    /// An empty panel.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Replaces the rows. The first row is selected when there is one. A selection that is still
    /// in range is kept, so a refresh does not jump the user's place.
    pub fn set_rows(&mut self, rows: impl IntoIterator<Item = ConflictLine>) {
        self.rows = rows.into_iter().collect();
        self.selected = match self.selected {
            Some(i) if i < self.rows.len() => Some(i),
            _ if self.rows.is_empty() => None,
            _ => Some(0),
        };
    }

    /// The rows, in order.
    #[must_use]
    pub fn rows(&self) -> &[ConflictLine] {
        &self.rows
    }

    /// The index of the selected row.
    #[must_use]
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// The selected row.
    #[must_use]
    pub fn selected_row(&self) -> Option<&ConflictLine> {
        self.selected.and_then(|i| self.rows.get(i))
    }

    /// Selects the next row, stopping at the last one.
    pub fn select_next(&mut self) {
        if let Some(i) = self.selected {
            if i + 1 < self.rows.len() {
                self.selected = Some(i + 1);
            }
        }
    }

    /// Selects the previous row, stopping at the first one.
    pub fn select_prev(&mut self) {
        if let Some(i) = self.selected {
            self.selected = Some(i.saturating_sub(1));
        }
    }

    /// Selects a row by index. Returns whether the index was in range.
    pub fn select(&mut self, index: usize) -> bool {
        if index < self.rows.len() {
            self.selected = Some(index);
            true
        } else {
            false
        }
    }

    /// A one-line summary for a status bar, such as "2 conflicts; row 1 selected".
    #[must_use]
    pub fn summary(&self) -> String {
        match self.rows.len() {
            0 => "No conflicts".to_string(),
            1 => "1 conflict".to_string(),
            n => match self.selected {
                Some(i) => format!("{n} conflicts; row {} selected", i + 1),
                None => format!("{n} conflicts"),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(t: &str) -> ConflictLine {
        ConflictLine {
            title: t.to_string(),
            detail: String::new(),
        }
    }

    #[test]
    fn empty_panel_has_no_selection_and_says_so() {
        let mut p = ConflictPanel::new();
        assert_eq!(p.selected(), None);
        p.select_next();
        assert_eq!(p.selected(), None);
        assert_eq!(p.summary(), "No conflicts");
        assert!(p.selected_row().is_none());
    }

    #[test]
    fn first_row_is_selected_and_moves_clamp_at_the_ends() {
        let mut p = ConflictPanel::new();
        p.set_rows(vec![line("a"), line("b")]);
        assert_eq!(p.selected(), Some(0));
        p.select_prev();
        assert_eq!(p.selected(), Some(0));
        p.select_next();
        p.select_next();
        assert_eq!(p.selected(), Some(1));
        assert_eq!(p.selected_row().map(|r| r.title.as_str()), Some("b"));
        assert_eq!(p.summary(), "2 conflicts; row 2 selected");
    }

    #[test]
    fn a_refresh_keeps_a_valid_selection_and_resets_an_invalid_one() {
        let mut p = ConflictPanel::new();
        p.set_rows(vec![line("a"), line("b"), line("c")]);
        assert!(p.select(2));
        p.set_rows(vec![line("a"), line("b"), line("c")]);
        assert_eq!(p.selected(), Some(2));
        p.set_rows(vec![line("a")]);
        assert_eq!(p.selected(), Some(0));
        assert!(!p.select(5));
        assert_eq!(p.summary(), "1 conflict");
    }

    #[test]
    fn rows_are_replaced_not_appended() {
        let mut p = ConflictPanel::new();
        p.set_rows(vec![line("a"), line("b")]);
        p.set_rows(Vec::new());
        assert!(p.rows().is_empty());
        assert_eq!(p.selected(), None);
    }
}
