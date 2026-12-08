//! The egui shell for the ribbon, tool palettes, sheet set list and conflicts panel (P11.5, item 5).
//!
//! [`draw`] lays the panels out with egui and records what the user did in [`ShellState`]: ribbon
//! commands to run, a palette tool armed for a drop, and conflict actions for the host to carry
//! out with `mcad_cmd::collab`. The shell does not run commands itself, so it does not depend on
//! the command layer.
//!
//! This module has no window of its own. A host passes it an egui context and its input. The
//! tests drive it headlessly through egui's input events, which covers the wiring: a click on a
//! button reaches the state. What the panels look like on screen has not been viewed.

use crate::conflicts::{ConflictLine, ConflictPanel};
use crate::palette::PaletteSet;
use crate::ribbon::Ribbon;

/// A conflict action chosen in the panel. The index is of the selected row when it was chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictAction {
    /// Make the discarded change of this row win.
    Keep(usize),
    /// Remove this row without changing the drawing.
    Dismiss(usize),
}

/// Installs the bundled fonts: Liberation Sans for proportional text and Liberation Mono for
/// monospace. Both are under the SIL Open Font License 1.1, and the licence text is in
/// `assets/fonts/LICENSE-Liberation-OFL.txt`. Without this, egui has no font and draws no text.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "liberation-sans".to_string(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/fonts/LiberationSans-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "liberation-mono".to_string(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/fonts/LiberationMono-Regular.ttf"
        ))),
    );
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .insert(0, "liberation-sans".to_string());
    fonts
        .families
        .entry(egui::FontFamily::Monospace)
        .or_default()
        .insert(0, "liberation-mono".to_string());
    ctx.set_fonts(fonts);
}

/// What an application provides to a host: one function that draws a frame. Hosts (the native
/// window, or a browser test) call it once per frame with an egui context.
pub trait ShellApp {
    /// Draws one frame into `ctx`. Clicks and typing are handled here, through egui's responses.
    fn ui(&mut self, ctx: &egui::Context);
}

/// Everything the shell shows, and what the user has asked for since the host last took it.
#[derive(Debug, Default)]
pub struct ShellState {
    /// The ribbon shown in the top panels.
    pub ribbon: Ribbon,
    /// The palettes shown on the left.
    pub palettes: PaletteSet,
    /// Index of the ribbon tab that is open.
    pub active_tab: usize,
    /// Sheet set rows as `(sheet, status)` text, shown on the right.
    pub sheet_lines: Vec<(String, String)>,
    /// The conflicts panel.
    pub conflicts: ConflictPanel,
    /// Commands clicked on the ribbon, in order. The host takes these with [`ShellState::take_commands`].
    pub commands: Vec<String>,
    /// The palette tool armed for a drop, as `(palette name, tool index)`.
    pub armed: Option<(String, usize)>,
    /// Conflict actions chosen, in order. The host takes these with [`ShellState::take_actions`].
    pub actions: Vec<ConflictAction>,
    /// Screen rectangles of the ribbon buttons drawn in the last frame, by command. Hosts and tests
    /// use these to locate a button.
    pub button_rects: Vec<(String, egui::Rect)>,
    /// Screen rectangles of the palette tools drawn in the last frame, by palette and index.
    pub tool_rects: Vec<((String, usize), egui::Rect)>,
    /// Screen rectangles of the conflict action buttons drawn in the last frame.
    pub action_rects: Vec<(ConflictAction, egui::Rect)>,
    /// State of the drafting workspace chrome (menus, toggles, tabs).
    pub acad: crate::acad::AcadState,
    /// Where the open drop-down should appear.
    pub popup_anchor: Option<egui::Pos2>,
}

impl ShellState {
    /// Takes the ribbon commands clicked since the last call.
    pub fn take_commands(&mut self) -> Vec<String> {
        std::mem::take(&mut self.commands)
    }

    /// Takes the conflict actions chosen since the last call.
    pub fn take_actions(&mut self) -> Vec<ConflictAction> {
        std::mem::take(&mut self.actions)
    }

    /// Replaces the conflict rows shown in the panel.
    pub fn set_conflicts(&mut self, rows: Vec<ConflictLine>) {
        self.conflicts.set_rows(rows);
    }
}

/// Draws the shell into `ctx` and records what the user clicked.
pub fn draw(ctx: &egui::Context, st: &mut ShellState) {
    st.button_rects.clear();
    st.tool_rects.clear();
    st.action_rects.clear();

    egui::TopBottomPanel::top("mcad_ribbon_tabs").show(ctx, |ui| {
        ui.horizontal(|ui| {
            for (i, tab) in st.ribbon.tabs.iter().enumerate() {
                if ui
                    .selectable_label(i == st.active_tab, &tab.title)
                    .clicked()
                {
                    st.active_tab = i;
                }
            }
        });
    });

    let active = st.ribbon.tabs.get(st.active_tab).cloned();
    egui::TopBottomPanel::top("mcad_ribbon_body").show(ctx, |ui| {
        ui.horizontal_wrapped(|ui| {
            for panel in active.iter().flat_map(|t| t.panels.iter()) {
                ui.group(|ui| {
                    ui.vertical(|ui| {
                        ui.small(&panel.title);
                        ui.horizontal(|ui| {
                            for b in &panel.buttons {
                                let r = ui.button(&b.label);
                                st.button_rects.push((b.command.clone(), r.rect));
                                if r.clicked() {
                                    st.commands.push(b.command.clone());
                                }
                            }
                        });
                    });
                });
            }
        });
    });

    draw_palettes(ctx, st);
    egui::SidePanel::right("mcad_sheets").show(ctx, |ui| {
        ui.strong("Sheet set");
        for (sheet, status) in &st.sheet_lines {
            ui.label(format!("{sheet}: {status}"));
        }
    });

    draw_conflicts(ctx, st);
}

/// Draws the tool palettes panel on the left and records armed tools.
pub fn draw_palettes(ctx: &egui::Context, st: &mut ShellState) {
    egui::SidePanel::left("mcad_palettes").show(ctx, |ui| {
        let names: Vec<String> = st.palettes.names().iter().map(|s| s.to_string()).collect();
        for name in names {
            ui.strong(&name);
            let tools = st
                .palettes
                .get(&name)
                .map(|p| p.tools.clone())
                .unwrap_or_default();
            for (i, tool) in tools.iter().enumerate() {
                let r = ui.button(&tool.label);
                st.tool_rects.push(((name.clone(), i), r.rect));
                if r.clicked() {
                    st.armed = Some((name.clone(), i));
                }
            }
            ui.separator();
        }
    });
}

/// Draws the conflicts panel along the bottom.
pub fn draw_conflicts(ctx: &egui::Context, st: &mut ShellState) {
    egui::TopBottomPanel::bottom("mcad_conflicts").show(ctx, |ui| {
        ui.label(st.conflicts.summary());
        let rows: Vec<ConflictLine> = st.conflicts.rows().to_vec();
        let selected = st.conflicts.selected();
        ui.horizontal(|ui| {
            for (i, row) in rows.iter().enumerate() {
                if ui
                    .selectable_label(selected == Some(i), &row.title)
                    .on_hover_text(&row.detail)
                    .clicked()
                {
                    st.conflicts.select(i);
                }
            }
        });
        if let Some(i) = selected {
            ui.horizontal(|ui| {
                let keep = ui.button("Keep discarded change");
                st.action_rects.push((ConflictAction::Keep(i), keep.rect));
                if keep.clicked() {
                    st.actions.push(ConflictAction::Keep(i));
                }
                let dismiss = ui.button("Dismiss");
                st.action_rects
                    .push((ConflictAction::Dismiss(i), dismiss.rect));
                if dismiss.clicked() {
                    st.actions.push(ConflictAction::Dismiss(i));
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::default_palettes;
    use crate::ribbon::drafting_ribbon;
    use egui::{Event, PointerButton, Pos2, RawInput};

    fn state() -> ShellState {
        ShellState {
            ribbon: drafting_ribbon(),
            palettes: default_palettes(),
            ..ShellState::default()
        }
    }

    /// Runs one frame with the given events.
    fn frame(ctx: &egui::Context, st: &mut ShellState, events: Vec<Event>) -> usize {
        let raw = RawInput {
            events,
            ..RawInput::default()
        };
        let out = ctx.run(raw, |c| draw(c, st));
        out.shapes.len()
    }

    fn click_events(pos: Pos2) -> (Vec<Event>, Vec<Event>) {
        let press = vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            },
        ];
        let release = vec![Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        }];
        (press, release)
    }

    /// Clicks at the centre of a rectangle: a press frame, then a release frame.
    fn click(ctx: &egui::Context, st: &mut ShellState, rect: egui::Rect) {
        let (press, release) = click_events(rect.center());
        frame(ctx, st, press);
        frame(ctx, st, release);
    }

    #[test]
    fn a_frame_draws_something() {
        let ctx = egui::Context::default();
        let mut st = state();
        assert!(frame(&ctx, &mut st, Vec::new()) > 0);
        assert!(!st.button_rects.is_empty());
        assert!(!st.tool_rects.is_empty());
    }

    #[test]
    fn clicking_a_ribbon_button_queues_its_command() {
        let ctx = egui::Context::default();
        let mut st = state();
        frame(&ctx, &mut st, Vec::new());
        let rect = st
            .button_rects
            .iter()
            .find(|(c, _)| c == "LINE")
            .map(|(_, r)| *r);
        assert!(rect.is_some(), "LINE button was not drawn");
        if let Some(rect) = rect {
            click(&ctx, &mut st, rect);
        }
        assert_eq!(st.take_commands(), vec!["LINE".to_string()]);
        assert!(st.take_commands().is_empty());
    }

    #[test]
    fn clicking_a_palette_tool_arms_it() {
        let ctx = egui::Context::default();
        let mut st = state();
        frame(&ctx, &mut st, Vec::new());
        let rect = st
            .tool_rects
            .iter()
            .find(|((p, i), _)| p == "Draw" && *i == 1)
            .map(|(_, r)| *r);
        assert!(rect.is_some(), "Draw tool 1 was not drawn");
        if let Some(rect) = rect {
            click(&ctx, &mut st, rect);
        }
        assert_eq!(st.armed, Some(("Draw".to_string(), 1)));
    }

    #[test]
    fn conflict_rows_select_and_keep_is_queued_for_the_selected_row() {
        let ctx = egui::Context::default();
        let mut st = state();
        st.set_conflicts(vec![
            ConflictLine {
                title: "Entity 1.0".to_string(),
                detail: String::new(),
            },
            ConflictLine {
                title: "Entity 1.1".to_string(),
                detail: String::new(),
            },
        ]);
        frame(&ctx, &mut st, Vec::new());
        assert_eq!(st.conflicts.selected(), Some(0));
        st.conflicts.select_next();
        frame(&ctx, &mut st, Vec::new());
        let keep = st
            .action_rects
            .iter()
            .find(|(a, _)| *a == ConflictAction::Keep(1))
            .map(|(_, r)| *r);
        assert!(keep.is_some(), "Keep for row 1 was not drawn");
        if let Some(keep) = keep {
            click(&ctx, &mut st, keep);
        }
        assert_eq!(st.take_actions(), vec![ConflictAction::Keep(1)]);
    }

    #[test]
    fn sheet_lines_are_shown_without_error() {
        let ctx = egui::Context::default();
        let mut st = state();
        st.sheet_lines = vec![("A-101".to_string(), "Ready".to_string())];
        assert!(frame(&ctx, &mut st, Vec::new()) > 0);
    }
}
