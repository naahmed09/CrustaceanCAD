//! In-place MTEXT editing model (P6.5, partial).
//!
//! The editor works on MTEXT source, so what it saves is the codes the user sees
//! as formatting. Typed text is escaped, so a typed backslash or brace is text, not a
//! code. Formatting a selection wraps it in a group with the code.
//!
//! - Positions are character indices into the source.
//! - Input method composition (the marked text) is kept apart from the source and only
//!   joins it on commit. The platform side is the `ImeInput` trait in `mcad-platform`,
//!   which no edition implements yet.
//! - Backspace and delete remove one source character. Removing part of a code can
//!   leave it unread. Code-aware deletion is not done.
//!
//! Not done: rendering the caret and selection, undo inside the editor (the drawing's
//! undo covers the committed text), and fields inside MTEXT.

use crate::mtext::escape;

/// Formatting that can be applied to a selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// Underline (`\L`).
    Underline,
    /// Overline (`\O`).
    Overline,
    /// Strike-through (`\K`).
    Strike,
}

impl Style {
    fn code(self) -> &'static str {
        match self {
            Style::Underline => "\\L",
            Style::Overline => "\\O",
            Style::Strike => "\\K",
        }
    }
}

/// The editing state of one MTEXT object.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Editor {
    source: Vec<char>,
    cursor: usize,
    anchor: Option<usize>,
    marked: String,
}

impl Editor {
    /// Starts editing `source` with the caret at the end.
    #[must_use]
    pub fn new(source: &str) -> Self {
        let source: Vec<char> = source.chars().collect();
        let cursor = source.len();
        Self {
            source,
            cursor,
            anchor: None,
            marked: String::new(),
        }
    }

    /// The MTEXT source, without any uncommitted composition.
    #[must_use]
    pub fn source(&self) -> String {
        self.source.iter().collect()
    }

    /// The caret position, in source characters.
    #[must_use]
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// The selected range as (start, end), when there is a non-empty selection.
    #[must_use]
    pub fn selection(&self) -> Option<(usize, usize)> {
        let len = self.source.len();
        let a = self.anchor?.min(len);
        let cursor = self.cursor.min(len);
        if a == cursor {
            None
        } else {
            Some((a.min(cursor), a.max(cursor)))
        }
    }

    /// The source with the composition shown at the caret.
    #[must_use]
    pub fn display(&self) -> String {
        let head: String = self.source.iter().take(self.cursor).collect();
        let tail: String = self.source.iter().skip(self.cursor).collect();
        format!("{head}{}{tail}", self.marked)
    }

    /// Moves the caret, extending the selection when `extend` is true.
    pub fn move_to(&mut self, pos: usize, extend: bool) {
        let pos = pos.min(self.source.len());
        if extend {
            self.anchor.get_or_insert(self.cursor);
        } else {
            self.anchor = None;
        }
        self.cursor = pos;
    }

    /// Selects the whole source.
    pub fn select_all(&mut self) {
        self.anchor = Some(0);
        self.cursor = self.source.len();
    }

    fn delete_selection(&mut self) {
        if let Some((s, e)) = self.selection() {
            self.source.drain(s..e);
            self.cursor = s;
        }
        self.anchor = None;
    }

    /// Types plain text at the caret, replacing any selection. The text is escaped, and
    /// a newline becomes a paragraph break (`\P`).
    pub fn insert(&mut self, text: &str) {
        self.delete_selection();
        let escaped: Vec<char> = escape(text).replace('\n', "\\P").chars().collect();
        let n = escaped.len();
        self.source.splice(self.cursor..self.cursor, escaped);
        self.cursor += n;
    }

    /// Deletes the selection, or the character before the caret.
    pub fn backspace(&mut self) {
        if self.selection().is_some() {
            self.delete_selection();
        } else if self.cursor > 0 && self.cursor <= self.source.len() {
            self.anchor = None;
            self.cursor -= 1;
            self.source.remove(self.cursor);
        }
    }

    /// Deletes the selection, or the character after the caret.
    pub fn delete(&mut self) {
        if self.selection().is_some() {
            self.delete_selection();
        } else if self.cursor < self.source.len() {
            self.anchor = None;
            self.source.remove(self.cursor);
        }
    }

    /// Wraps the selection in a group with the style code. Returns false when there
    /// is no selection.
    pub fn style_selection(&mut self, style: Style) -> bool {
        let Some((s, e)) = self.selection() else {
            return false;
        };
        let open: Vec<char> = format!("{{{}", style.code()).chars().collect();
        let close = ['}'];
        let added = open.len() + close.len();
        self.source.splice(e..e, close);
        self.source.splice(s..s, open);
        self.anchor = None;
        self.cursor = e + added;
        true
    }

    /// Shows `text` as the uncommitted composition at the caret.
    pub fn set_marked(&mut self, text: &str) {
        self.marked = text.to_string();
    }

    /// Commits `text` at the caret, replacing any selection and clearing the composition.
    pub fn commit(&mut self, text: &str) {
        self.marked.clear();
        self.insert(text);
    }

    /// Clears the composition without changing the source.
    pub fn cancel_marked(&mut self) {
        self.marked.clear();
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use crate::mtext::{Run, RunStyle, parse};

    #[test]
    fn typing_appends_and_escapes_codes() {
        let mut e = Editor::new("");
        e.insert("a\\b{c}");
        assert_eq!(e.source(), "a\\\\b\\{c\\}");
        assert_eq!(parse(&e.source()).plain(), "a\\b{c}");
    }

    #[test]
    fn backspace_and_delete_work_on_the_caret() {
        let mut e = Editor::new("abc");
        e.move_to(1, false);
        e.backspace();
        assert_eq!(e.source(), "bc");
        e.delete();
        assert_eq!(e.source(), "c");
        assert_eq!(e.cursor(), 0);
    }

    #[test]
    fn typing_replaces_a_selection() {
        let mut e = Editor::new("hello world");
        e.move_to(6, false);
        e.move_to(11, true);
        e.insert("there");
        assert_eq!(e.source(), "hello there");
        assert_eq!(e.selection(), None);
    }

    #[test]
    fn underlining_a_selection_round_trips_through_the_parser() {
        let mut e = Editor::new("one two");
        e.move_to(4, false);
        e.move_to(7, true);
        assert!(e.style_selection(Style::Underline));
        assert_eq!(e.source(), "one {\\Ltwo}");
        let m = parse(&e.source());
        assert_eq!(
            m.paragraphs[0][1],
            Run {
                text: "two".into(),
                style: RunStyle {
                    underline: true,
                    ..RunStyle::default()
                },
            }
        );
    }

    #[test]
    fn formatting_without_a_selection_does_nothing() {
        let mut e = Editor::new("x");
        assert!(!e.style_selection(Style::Strike));
        assert_eq!(e.source(), "x");
    }

    #[test]
    fn composition_is_shown_but_not_saved_until_commit() {
        let mut e = Editor::new("ab");
        e.move_to(1, false);
        e.set_marked("に");
        assert_eq!(e.display(), "aにb");
        assert_eq!(e.source(), "ab");
        e.commit("日本");
        assert_eq!(e.source(), "a日本b");
        assert_eq!(e.display(), "a日本b");
    }

    #[test]
    fn cancelled_composition_leaves_the_source_alone() {
        let mut e = Editor::new("ab");
        e.set_marked("zz");
        e.cancel_marked();
        assert_eq!(e.display(), "ab");
    }

    #[test]
    fn caret_moves_are_clamped() {
        let mut e = Editor::new("ab");
        e.move_to(99, false);
        assert_eq!(e.cursor(), 2);
    }
}

#[cfg(test)]
mod fuzz_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn random_edits_never_panic_and_the_caret_stays_in_range(
            ops in prop::collection::vec((0u8..8, 0usize..40, "[ -~\\\\{}\\n]{0,6}"), 0..60)
        ) {
            let mut e = Editor::new("start");
            for (op, n, text) in ops {
                match op {
                    0 => e.insert(&text),
                    1 => e.backspace(),
                    2 => e.delete(),
                    3 => e.move_to(n, false),
                    4 => e.move_to(n, true),
                    5 => { let _ = e.style_selection(Style::Underline); }
                    6 => e.set_marked(&text),
                    _ => e.commit(&text),
                }
                prop_assert!(e.cursor() <= e.source().chars().count());
            }
        }
    }
}
