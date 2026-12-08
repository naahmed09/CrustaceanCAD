//! Clipboard commands: COPYCLIP, CUTCLIP, PASTECLIP and PASTEORIG, with Ctrl+C, Ctrl+X and
//! Ctrl+V. The clipboard is held inside the application, so it works the same on every target.
//! A copy is placed in the drawing by its lower-left corner, which PASTECLIP asks a point for.

use super::modify::{Xf, parse_point, transform};
use super::{App, Pending, pick};
use mcad_db::Entity;

/// Which clipboard command is waiting for objects to be selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ClipKind {
    Copy,
    Cut,
}

/// Objects held by the clipboard.
#[derive(Debug, Clone, Default)]
pub(crate) struct Clipboard {
    pub items: Vec<Entity>,
    /// Lower-left corner of the copied objects, where they came from.
    pub base: [f64; 2],
}

fn lower_left(items: &[Entity]) -> [f64; 2] {
    let mut min = [f64::MAX; 2];
    for e in items {
        for p in pick::outline(e) {
            min = [min[0].min(p[0]), min[1].min(p[1])];
        }
    }
    if min[0] == f64::MAX { [0.0, 0.0] } else { min }
}

impl App {
    /// COPYCLIP and CUTCLIP: use the selection, or ask for objects first.
    pub(crate) fn start_clip(&mut self, kind: ClipKind) {
        if self.selected_handles().is_empty() {
            self.prompt = "Select objects:".to_string();
            self.pending = Some(Pending::Clip(kind));
        } else {
            self.finish_clip(kind);
        }
    }

    pub(crate) fn finish_clip(&mut self, kind: ClipKind) {
        self.prompt.clear();
        let items: Vec<Entity> = self
            .selected_entities()
            .into_iter()
            .map(|(_, e)| e)
            .collect();
        if items.is_empty() {
            self.log.push("Nothing selected.".to_string());
            return;
        }
        self.log.push(format!("{} found", items.len()));
        self.clipboard = Clipboard {
            base: lower_left(&items),
            items,
        };
        if kind == ClipKind::Cut {
            self.delete_selection();
        }
    }

    /// PASTECLIP asks for an insertion point; PASTEORIG pastes at the original coordinates.
    pub(crate) fn start_paste(&mut self, original: bool) {
        if self.clipboard.items.is_empty() {
            self.log.push("The clipboard is empty.".to_string());
        } else if original {
            self.paste_at(self.clipboard.base);
        } else {
            self.prompt = "Specify insertion point:".to_string();
            self.pending = Some(Pending::Paste);
        }
    }

    /// Typed input while PASTECLIP waits for its point.
    pub(crate) fn paste_input(&mut self, text: &str) {
        if text.is_empty() {
            self.prompt.clear();
        } else if let Some(p) = parse_point(text, None) {
            self.paste_at(p);
        } else {
            self.log
                .push("Point or option keyword required.".to_string());
            self.pending = Some(Pending::Paste);
        }
    }

    /// Places the clipboard with its lower-left corner at `at`.
    pub(crate) fn paste_at(&mut self, at: [f64; 2]) {
        self.prompt.clear();
        let base = self.clipboard.base;
        let xf = Xf::Translate([at[0] - base[0], at[1] - base[1]]);
        let (mut added, mut skipped) = (0, 0);
        for e in self.clipboard.items.clone() {
            match transform(&e, xf) {
                Some(n) => {
                    self.add_entity(n);
                    added += 1;
                }
                None => skipped += 1,
            }
        }
        if skipped > 0 {
            self.log.push(format!(
                "{skipped} object(s) of a kind paste does not handle yet were left out."
            ));
        }
        self.log.push(format!("{added} object(s) pasted."));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app_with_two_lines() -> App {
        let mut app = App::new();
        for line in ["LINE", "2,3", "4,3", ""] {
            app.submit(line);
        }
        app
    }

    fn count(app: &App) -> usize {
        app.entities().len()
    }

    #[test]
    fn copy_then_paste_at_a_point_adds_a_moved_copy() {
        let mut app = app_with_two_lines();
        app.select_all();
        app.submit("COPYCLIP");
        app.submit("PASTECLIP");
        assert_eq!(app.prompt, "Specify insertion point:");
        app.click_world([10.0, 10.0]);
        assert_eq!(count(&app), 2);
        let moved = app
            .entities()
            .into_iter()
            .any(|(_, e)| matches!(e, Entity::Line(l) if l.a.x == 10.0 && l.a.y == 10.0 && l.b.x == 12.0));
        assert!(moved);
    }

    #[test]
    fn cut_removes_the_selection_and_paste_to_original_puts_it_back() {
        let mut app = app_with_two_lines();
        app.select_all();
        app.submit("CUTCLIP");
        assert_eq!(count(&app), 0);
        app.submit("PASTEORIG");
        assert_eq!(count(&app), 1);
    }

    #[test]
    fn paste_with_an_empty_clipboard_says_so() {
        let mut app = App::new();
        app.submit("PASTECLIP");
        assert!(app.log.iter().any(|l| l.contains("clipboard is empty")));
    }
}
