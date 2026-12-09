//! Constraint bars on the canvas and the Parameters Manager window.

use std::collections::BTreeMap;

use egui::{Align2, Color32, Context, FontId, Pos2, Rect, Stroke, pos2, vec2};
use mcad_cmd::constraintcmd::{ParamRow, edit_in_document, parameter_rows};
use mcad_cmd::constraints::{Overlay, overlay};

use super::{App, PICK_RADIUS_PX, to_screen};

/// State of the constraint display and the Parameters Manager.
#[derive(Debug)]
pub(crate) struct ConsUi {
    /// Constraint bars and dimension labels are drawn.
    pub show: bool,
    /// The Parameters Manager window is open.
    pub params_open: bool,
    /// The text being edited in each expression cell, by parameter name.
    drafts: BTreeMap<String, String>,
    new_name: String,
    new_expr: String,
    /// The last refusal, shown under the table.
    error: Option<String>,
}

impl Default for ConsUi {
    fn default() -> Self {
        Self {
            show: true,
            params_open: false,
            drafts: BTreeMap::new(),
            new_name: String::new(),
            new_expr: String::new(),
            error: None,
        }
    }
}

const BADGE_BG: Color32 = Color32::from_rgb(40, 52, 70);
const BADGE_LINE: Color32 = Color32::from_rgb(120, 170, 230);
const BADGE_TEXT: Color32 = Color32::from_rgb(220, 235, 255);
const DIM_COLOR: Color32 = Color32::from_rgb(255, 205, 110);

impl App {
    /// Runs the commands that show or hide the constraint display and open the Parameters
    /// Manager. Returns true for one of them.
    pub(crate) fn run_constraint_ui_command(&mut self, name: &str) -> bool {
        match name {
            "SHOWCONSTRAINTS" => self.cons.show = true,
            "HIDECONSTRAINTS" => self.cons.show = false,
            "CONSTRAINTBAR" => self.cons.show = !self.cons.show,
            "PARAMETERS" => self.cons.params_open = !self.cons.params_open,
            "PARAMETERSCLOSE" => self.cons.params_open = false,
            _ => return false,
        }
        true
    }

    /// The constraint overlay of the open drawing, or nothing when it is hidden.
    pub(crate) fn constraint_overlay(&self) -> Overlay {
        if !self.cons.show {
            return Overlay::default();
        }
        self.document()
            .map_or_else(Overlay::default, |d| overlay(&d.db))
    }

    /// Draws the bars and dimension labels. `hover` is the pointer position, for hover text.
    pub(crate) fn draw_constraints(
        &self,
        painter: &egui::Painter,
        center: Pos2,
        hover: Option<Pos2>,
    ) {
        let ov = self.constraint_overlay();
        let view = self.view;
        let font = FontId::monospace(11.0);
        let mut tip: Option<(Pos2, String)> = None;
        for bar in &ov.bars {
            let base = to_screen(&view, center, [bar.at.x, bar.at.y]) + vec2(8.0, -16.0);
            let mut x = base.x;
            for b in &bar.badges {
                let w = 8.0 + 7.0 * b.text.chars().count() as f32;
                let r = Rect::from_min_size(pos2(x, base.y), vec2(w, 15.0));
                painter.rect_filled(r, 3.0, BADGE_BG);
                painter.rect_stroke(
                    r,
                    3.0,
                    Stroke::new(1.0_f32, BADGE_LINE),
                    egui::StrokeKind::Inside,
                );
                painter.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    &b.text,
                    font.clone(),
                    BADGE_TEXT,
                );
                if hover.is_some_and(|h| r.contains(h)) {
                    tip = Some((r.left_bottom(), b.tip.clone()));
                }
                x += w + 2.0;
            }
        }
        for d in &ov.dims {
            let a = to_screen(&view, center, [d.from.x, d.from.y]);
            let b = to_screen(&view, center, [d.to.x, d.to.y]);
            let mid = pos2((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
            let line = Stroke::new(1.0_f32, DIM_COLOR);
            if a.distance(b) > 1.0 {
                painter.line_segment([a, b], Stroke::new(0.8_f32, DIM_COLOR.gamma_multiply(0.6)));
            }
            painter.circle_stroke(a, 2.5, line);
            painter.circle_stroke(b, 2.5, line);
            painter.text(
                mid + vec2(0.0, -8.0),
                Align2::CENTER_BOTTOM,
                &d.text,
                font.clone(),
                DIM_COLOR,
            );
        }
        if let Some((at, text)) = tip {
            let galley = painter.layout_no_wrap(text, font, BADGE_TEXT);
            let r = Rect::from_min_size(at + vec2(0.0, 4.0), galley.size() + vec2(8.0, 4.0));
            painter.rect_filled(r, 2.0, Color32::from_rgb(20, 26, 36));
            painter.galley(r.min + vec2(4.0, 2.0), galley, BADGE_TEXT);
        }
    }

    /// Tells the constraint commands how far a click may be from an object and still pick it.
    pub(crate) fn sync_pick_aperture(&self) {
        mcad_cmd::constraintcmd::set_pick_aperture(PICK_RADIUS_PX / self.view.px_per_unit);
    }

    /// The Parameters Manager: a table of the named parameters and dimensions.
    pub(crate) fn parameters_window(&mut self, ctx: &Context) {
        if !self.cons.params_open {
            return;
        }
        let rows: Vec<ParamRow> = self
            .document()
            .map(|d| parameter_rows(&d.db))
            .unwrap_or_default();
        let mut open = true;
        let mut edits: Vec<String> = Vec::new();
        egui::Window::new("Parameters Manager")
            .open(&mut open)
            .default_width(380.0)
            .show(ctx, |ui| {
                if rows.is_empty() {
                    ui.label("No parameters yet. Add a dimensional constraint, or add one below.");
                }
                egui::Grid::new("params_grid")
                    .num_columns(4)
                    .striped(true)
                    .show(ui, |ui| {
                        ui.strong("Name");
                        ui.strong("Expression");
                        ui.strong("Value");
                        ui.label("");
                        ui.end_row();
                        for r in &rows {
                            let kind = r.dimension.as_deref().unwrap_or("User");
                            ui.label(&r.name).on_hover_text(kind);
                            let draft = self
                                .cons
                                .drafts
                                .entry(r.name.clone())
                                .or_insert_with(|| r.expr.clone());
                            let resp =
                                ui.add(egui::TextEdit::singleline(draft).desired_width(150.0));
                            if resp.lost_focus() && *draft != r.expr {
                                edits.push(format!("{}={}", r.name, draft));
                            } else if !resp.has_focus() && *draft != r.expr {
                                // The drawing changed under the cell; show the stored text.
                                *draft = r.expr.clone();
                            }
                            ui.label(
                                r.value
                                    .map_or_else(|| "?".to_string(), |v| format!("{v:.4}")),
                            );
                            if r.dimension.is_none() && ui.small_button("Delete").clicked() {
                                edits.push(format!("DELETE {}", r.name));
                            }
                            ui.end_row();
                        }
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.cons.new_name)
                            .hint_text("name")
                            .desired_width(80.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.cons.new_expr)
                            .hint_text("expression")
                            .desired_width(150.0),
                    );
                    if ui.button("Add").clicked() && !self.cons.new_name.trim().is_empty() {
                        edits.push(format!(
                            "{}={}",
                            self.cons.new_name.trim(),
                            self.cons.new_expr.trim()
                        ));
                    }
                });
                if let Some(e) = &self.cons.error {
                    ui.colored_label(Color32::from_rgb(255, 130, 120), e);
                }
            });
        self.cons.params_open = open;
        for text in edits {
            let was_new = text
                .split_once('=')
                .is_some_and(|(n, _)| n.trim() == self.cons.new_name.trim());
            let result = self
                .session
                .document_mut()
                .map_or(Err("no drawing is open".to_string()), |d| {
                    edit_in_document(d, &text)
                });
            match result {
                Ok(()) => {
                    self.cons.error = None;
                    self.cons.drafts.clear();
                    if was_new {
                        self.cons.new_name.clear();
                        self.cons.new_expr.clear();
                    }
                }
                Err(e) => {
                    self.cons.error = Some(e);
                    self.cons.drafts.clear();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcad_ui::shell::ShellApp;

    fn frame(ctx: &egui::Context, app: &mut App) {
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0))),
            ..egui::RawInput::default()
        };
        let _ = ctx.run(raw, |c| app.ui(c));
    }

    fn run(app: &mut App, script: &[&str]) {
        for line in script {
            app.submit(line);
        }
    }

    #[test]
    fn bars_and_dimension_labels_follow_the_constraints_and_can_be_hidden() {
        let mut app = App::new();
        run(&mut app, &["LINE", "0,0", "10,0.2", ""]);
        run(&mut app, &["GCHORIZONTAL", "5,0.1"]);
        run(&mut app, &["DCALIGNED", "0,0", "10,0", "25"]);
        let ov = app.constraint_overlay();
        assert!(
            ov.bars
                .iter()
                .any(|b| b.badges.iter().any(|t| t.text == "H"))
        );
        assert!(ov.dims.iter().any(|d| d.text.starts_with("d1 = ")));
        run(&mut app, &["HIDECONSTRAINTS"]);
        assert!(app.constraint_overlay().bars.is_empty());
        run(&mut app, &["SHOWCONSTRAINTS"]);
        assert!(!app.constraint_overlay().bars.is_empty());
    }

    #[test]
    fn the_parameters_manager_opens_draws_and_edits() {
        let ctx = egui::Context::default();
        let mut app = App::new();
        run(&mut app, &["LINE", "0,0", "10,0", ""]);
        run(&mut app, &["GCFIXED", "0,0"]);
        run(&mut app, &["DCALIGNED", "0,0", "10,0", "12"]);
        run(&mut app, &["PARAMETERS"]);
        assert!(app.cons.params_open);
        frame(&ctx, &mut app);
        frame(&ctx, &mut app);
        let doc = app.session.document_mut().expect("document");
        edit_in_document(doc, "w=7").expect("add parameter");
        edit_in_document(doc, "d1=w+1").expect("drive the dimension");
        let rows = parameter_rows(&doc.db);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].value, Some(8.0));
        assert!(edit_in_document(doc, "d1=nope").is_err());
        frame(&ctx, &mut app);
        run(&mut app, &["PARAMETERS"]);
        assert!(!app.cons.params_open);
    }
}
