//! mcad-app: the application model behind the desktop shells (P11.5, item 5 native host).
//!
//! [`App`] holds one drawing session, its collaboration state and the shell's state. It implements
//! `mcad_ui::shell::ShellApp`, so the native host can run it:
//!
//! - The ribbon, palettes, sheet set and conflicts panels are drawn by `mcad_ui::shell`.
//! - The command line at the bottom sends typed lines to the command session.
//! - The central panel draws the drawing's lines, circles, arcs, polylines and points with egui's
//!   painter. Clicks give world points to a waiting command, or drop an armed palette tool.
//! - Every change to the drawing is published to the collaboration layer, and conflicts are shown
//!   in the conflicts panel.
//!
//! Limits, labelled in docs/STATUS.md: entities other than the ones listed above are not drawn,
//! there is no pan with the mouse, and there is no network transport. `SYNCDEMO` on the command
//! line simulates a second replica that edits the same line, to produce a conflict to look at.

use mcad_cmd::collab::{Collab, Shared};
use mcad_cmd::{Document, Outcome, Session};
use mcad_db::sync::Op;
use mcad_db::txn::Transaction;
use mcad_db::{Database, Entity, Handle, ObjectKind};
use mcad_geom::Point2;
use mcad_plot::sheetset::{SheetSet, SheetStatus};
use mcad_ui::conflicts::ConflictLine;
use mcad_ui::palette::{default_palettes, drop_tool};
use mcad_ui::ribbon::drafting_ribbon;
use mcad_ui::shell::{self, ConflictAction, ShellState};

/// The view of the drawing: the world point at the centre of the viewport and the scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// World point at the centre of the viewport.
    pub center: [f64; 2],
    /// Screen pixels per world unit.
    pub px_per_unit: f64,
}

impl Default for View {
    fn default() -> Self {
        Self {
            center: [0.0, 0.0],
            px_per_unit: 20.0,
        }
    }
}

/// The application: session, collaboration and shell state, and the command line.
pub struct App {
    /// The command session, which owns the drawing.
    pub session: Session,
    /// Collaboration state for the drawing. The local replica id is 2, and the simulated peer in
    /// [`App::demo_conflict`] is 1. At equal clock values the higher replica id wins, so the peer's
    /// change is the one discarded in the demo.
    pub collab: Collab,
    /// The shell's state: ribbon, palettes, sheet list and conflicts.
    pub shell: ShellState,
    /// The viewport's view.
    pub view: View,
    /// Text typed in the command line and not yet sent.
    pub command_line: String,
    /// Lines shown above the command line: what was typed and what the session said.
    pub log: Vec<String>,
    /// Ops made by local changes, for a transport to send. Drained with [`App::take_outbox`].
    outbox: Vec<Op<Shared>>,
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

impl App {
    /// A new application with an empty drawing, the drafting ribbon and the default palettes.
    #[must_use]
    pub fn new() -> Self {
        let mut session = Session::new();
        mcad_cmd::dbcmd::install(&mut session);
        session.attach_document(Database::new());
        let mut sheets = SheetSet::new();
        // Sheet rows are demonstration data until a sheet set is opened from a file.
        let _ = sheets.add("A-101", "Plan", "LEVEL1.DWG", "A1");
        let _ = sheets.add("A-102", "Section", "SECTION-A.DWG", "A1");
        let sheet_lines = sheets
            .status_rows(&["LEVEL1.DWG"])
            .into_iter()
            .map(|r| {
                let status = match r.status {
                    SheetStatus::Ready => "ready",
                    SheetStatus::MissingDrawing => "drawing missing",
                };
                (format!("{} {}", r.number, r.title), status.to_string())
            })
            .collect();
        let shell = ShellState {
            ribbon: drafting_ribbon(),
            palettes: default_palettes(),
            sheet_lines,
            ..ShellState::default()
        };
        Self {
            session,
            collab: Collab::new(2),
            shell,
            view: View::default(),
            command_line: String::new(),
            log: vec!["RustCad. Type a command, or click a ribbon button.".to_string()],
            outbox: Vec::new(),
        }
    }

    /// The drawing.
    #[must_use]
    pub fn document(&self) -> Option<&Document> {
        self.session.document()
    }

    /// Takes the ops made by local changes since the last call.
    pub fn take_outbox(&mut self) -> Vec<Op<Shared>> {
        std::mem::take(&mut self.outbox)
    }

    /// Sends one line to the command session, as if typed and entered. An empty line is sent only
    /// while a command is waiting for input, because an empty line ends most commands.
    pub fn submit(&mut self, line: &str) {
        let trimmed = line.trim();
        if trimmed.is_empty() && self.session.active_command().is_none() {
            return;
        }
        if trimmed.eq_ignore_ascii_case("SYNCDEMO") {
            self.log.push("> SYNCDEMO".to_string());
            self.demo_conflict();
            return;
        }
        self.log.push(format!("> {trimmed}"));
        match self.session.input(trimmed) {
            Outcome::Done | Outcome::Cancelled => {}
            Outcome::Ask(prompt) => self.log.push(prompt),
            Outcome::Error(message) => self.log.push(message),
        }
        self.after_change();
    }

    /// Publishes local changes and refreshes the conflicts panel.
    fn after_change(&mut self) {
        if let Some(doc) = self.session.document_mut() {
            match self.collab.publish(doc) {
                Ok(ops) => self.outbox.extend(ops),
                Err(e) => self.log.push(format!("sync: {e}")),
            }
        }
        self.refresh_conflicts();
    }

    fn refresh_conflicts(&mut self) {
        let lines = self
            .collab
            .conflict_rows()
            .into_iter()
            .map(|r| ConflictLine {
                title: r.title,
                detail: r.detail,
            })
            .collect();
        self.shell.set_conflicts(lines);
    }

    /// Carries out the conflict actions chosen in the panel.
    pub fn apply_actions(&mut self, actions: Vec<ConflictAction>) {
        for action in actions {
            match action {
                ConflictAction::Keep(i) => {
                    if let Some(doc) = self.session.document_mut() {
                        match self.collab.keep_lost(doc, i) {
                            Ok(ops) => self.outbox.extend(ops),
                            Err(e) => self.log.push(format!("conflict: {e}")),
                        }
                    }
                }
                ConflictAction::Dismiss(i) => {
                    self.collab.dismiss(i);
                }
            }
        }
        self.after_change();
    }

    /// A click on the drawing at a world point: an armed palette tool is dropped there, or the
    /// point is given to a command that is waiting for one.
    pub fn click_world(&mut self, point: [f64; 2]) {
        let [x, y] = point;
        if let Some((palette, index)) = self.shell.armed.take() {
            let known: Vec<&str> = [
                "LINE", "CIRCLE", "ARC", "TEXT", "MOVE", "COPY", "ROTATE", "SCALE", "MIRROR",
                "INSERT",
            ]
            .into_iter()
            .filter(|c| self.session.has_command(c))
            .collect();
            match drop_tool(&self.shell.palettes, &palette, index, point, &known) {
                Ok(req) => {
                    self.submit(&req.command);
                    for arg in &req.args {
                        self.submit(arg);
                    }
                    self.submit(&format!("{x:.4},{y:.4}"));
                }
                Err(e) => self.log.push(e.to_string()),
            }
        } else if self.session.active_command().is_some() {
            self.submit(&format!("{x:.4},{y:.4}"));
        }
    }

    /// Simulates a second replica editing the first line of the drawing, so that a conflict
    /// appears in the panel. Does nothing useful when the drawing has no line; a line is added.
    pub fn demo_conflict(&mut self) {
        // Make sure there is a line to fight over.
        let has_line = self.document().is_some_and(|d| {
            d.db.objects().any(|o| {
                matches!(
                    &o.kind,
                    ObjectKind::Entity {
                        geometry: Entity::Line(_),
                        ..
                    }
                )
            })
        });
        if !has_line {
            self.add_line([0.0, 0.0], [10.0, 0.0]);
            self.after_change();
        }
        let Some(handle) = self.document().and_then(first_line) else {
            self.log.push("no line to edit".to_string());
            return;
        };

        // The peer starts from the same history: the local op log, replayed in full.
        let mut peer = Collab::new(1);
        let mut peer_doc = Document::default();
        let history = self.collab.sync().log().to_vec();
        peer.apply(&mut peer_doc, history);

        // Both sides move the same line before seeing each other's edit.
        let before = self.outbox.len();
        self.move_line(handle, [0.0, 5.0], [10.0, 5.0]);
        self.after_change();
        let local_ops: Vec<Op<Shared>> = self
            .outbox
            .get(before..)
            .map(<[_]>::to_vec)
            .unwrap_or_default();

        let peer_line =
            first_line(&peer_doc).or_else(|| peer_doc.db.objects().next().map(|o| o.handle));
        if let Some(ph) = peer_line {
            move_line_in(&mut peer_doc, ph, [0.0, -5.0], [10.0, -5.0]);
        }
        let peer_ops = peer.publish(&peer_doc).unwrap_or_default();

        if let Some(doc) = self.session.document_mut() {
            self.collab.apply(doc, peer_ops);
        }
        peer.apply(&mut peer_doc, local_ops);
        self.refresh_conflicts();
        let n = self.collab.conflicts().len();
        self.log.push(format!(
            "A second replica edited the same line. {n} conflict(s) shown in the panel."
        ));
    }

    fn add_line(&mut self, a: [f64; 2], b: [f64; 2]) {
        if let Some(doc) = self.session.document_mut() {
            let mut txn = Transaction::new();
            let kind = ObjectKind::Entity {
                geometry: Entity::Line(mcad_geom::LineSeg {
                    a: Point2::new(a[0], a[1]),
                    b: Point2::new(b[0], b[1]),
                }),
                layer: "0".to_string(),
                extra: Vec::new(),
            };
            if txn.add(&mut doc.db, kind, None).is_ok() {
                txn.commit(&mut doc.history);
                doc.record_db_change();
            }
        }
    }

    fn move_line(&mut self, h: Handle, a: [f64; 2], b: [f64; 2]) {
        if let Some(doc) = self.session.document_mut() {
            move_line_in(doc, h, a, b);
        }
    }
}

fn first_line(doc: &Document) -> Option<Handle> {
    doc.db.objects().find_map(|o| match &o.kind {
        ObjectKind::Entity {
            geometry: Entity::Line(_),
            ..
        } => Some(o.handle),
        _ => None,
    })
}

fn move_line_in(doc: &mut Document, h: Handle, a: [f64; 2], b: [f64; 2]) {
    let kind = ObjectKind::Entity {
        geometry: Entity::Line(mcad_geom::LineSeg {
            a: Point2::new(a[0], a[1]),
            b: Point2::new(b[0], b[1]),
        }),
        layer: "0".to_string(),
        extra: Vec::new(),
    };
    let mut txn = Transaction::new();
    if txn.modify(&mut doc.db, h, kind).is_ok() {
        txn.commit(&mut doc.history);
        doc.record_db_change();
    }
}

/// Converts a world point to a screen point for a viewport rectangle.
fn to_screen(view: &View, center: egui::Pos2, p: [f64; 2]) -> egui::Pos2 {
    egui::pos2(
        center.x + ((p[0] - view.center[0]) * view.px_per_unit) as f32,
        center.y - ((p[1] - view.center[1]) * view.px_per_unit) as f32,
    )
}

fn to_world(view: &View, center: egui::Pos2, s: egui::Pos2) -> [f64; 2] {
    [
        view.center[0] + f64::from(s.x - center.x) / view.px_per_unit,
        view.center[1] - f64::from(s.y - center.y) / view.px_per_unit,
    ]
}

impl App {
    /// Draws the drawing into the viewport. Returns the world point of a click, if any.
    fn draw_viewport(&mut self, ui: &mut egui::Ui) -> Option<[f64; 2]> {
        let (response, painter) = ui.allocate_painter(ui.available_size(), egui::Sense::click());
        let rect = response.rect;
        let center = rect.center();
        if response.hovered() {
            let d = ui.input(|i| i.smooth_scroll_delta.y);
            if d != 0.0 {
                let factor = (1.0 + f64::from(d) * 0.002).clamp(0.5, 2.0);
                self.view.px_per_unit = (self.view.px_per_unit * factor).clamp(0.5, 5000.0);
            }
        }
        painter.rect_filled(rect, 0.0, egui::Color32::from_gray(24));
        let stroke = egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(220, 220, 220));
        let view = self.view;
        if let Some(doc) = self.session.document() {
            for o in doc.db.objects() {
                let ObjectKind::Entity { geometry, .. } = &o.kind else {
                    continue;
                };
                match geometry {
                    Entity::Line(l) => {
                        painter.line_segment(
                            [
                                to_screen(&view, center, [l.a.x, l.a.y]),
                                to_screen(&view, center, [l.b.x, l.b.y]),
                            ],
                            stroke,
                        );
                    }
                    Entity::Circle(c) => {
                        let pts = circle_points(
                            c.center.x,
                            c.center.y,
                            c.radius,
                            std::f64::consts::TAU,
                            0.0,
                        );
                        painter.add(egui::Shape::line(
                            pts.iter().map(|p| to_screen(&view, center, *p)).collect(),
                            stroke,
                        ));
                    }
                    Entity::Arc { arc, .. } => {
                        let pts = circle_points(
                            arc.center.x,
                            arc.center.y,
                            arc.radius,
                            arc.sweep(),
                            arc.start,
                        );
                        painter.add(egui::Shape::line(
                            pts.iter().map(|p| to_screen(&view, center, *p)).collect(),
                            stroke,
                        ));
                    }
                    Entity::Polyline(pl) => {
                        let mut pts: Vec<egui::Pos2> = pl
                            .vertices
                            .iter()
                            .map(|v| to_screen(&view, center, [v.point.x, v.point.y]))
                            .collect();
                        if pl.closed {
                            if let Some(first) = pts.first().copied() {
                                pts.push(first);
                            }
                        }
                        if pts.len() >= 2 {
                            painter.add(egui::Shape::line(pts, stroke));
                        }
                    }
                    Entity::Point(p) => {
                        let s = to_screen(&view, center, [p.x, p.y]);
                        painter.line_segment(
                            [s - egui::vec2(4.0, 0.0), s + egui::vec2(4.0, 0.0)],
                            stroke,
                        );
                        painter.line_segment(
                            [s - egui::vec2(0.0, 4.0), s + egui::vec2(0.0, 4.0)],
                            stroke,
                        );
                    }
                    _ => {}
                }
            }
        }
        if response.clicked() {
            return response
                .interact_pointer_pos()
                .map(|p| to_world(&self.view, center, p));
        }
        None
    }
}

/// Points along a circle or arc, from `start` over `sweep` radians, for drawing.
fn circle_points(cx: f64, cy: f64, r: f64, sweep: f64, start: f64) -> Vec<[f64; 2]> {
    let n = (sweep.abs() / std::f64::consts::TAU * 96.0).ceil().max(8.0) as usize;
    (0..=n)
        .map(|i| {
            let t = start + sweep * (i as f64) / (n as f64);
            [cx + r * t.cos(), cy + r * t.sin()]
        })
        .collect()
}

/// Opens the desktop shell in a window and runs it until the window closes. With `smoke`, draws one
/// frame and exits, as the CI smoke test does.
///
/// # Errors
///
/// Returns a message when the window or GPU cannot be set up.
#[cfg(not(target_arch = "wasm32"))]
pub fn run(smoke: bool) -> Result<(), String> {
    mcad_ui::host::run(
        Box::new(App::new()),
        mcad_ui::host::HostOptions {
            title: "RustCad".to_string(),
            smoke,
        },
    )
}

impl mcad_ui::shell::ShellApp for App {
    fn ui(&mut self, ctx: &egui::Context) {
        shell::draw(ctx, &mut self.shell);

        let mut typed: Option<String> = None;
        egui::TopBottomPanel::bottom("mcad_command_line").show(ctx, |ui| {
            let start = self.log.len().saturating_sub(4);
            for line in self.log.iter().skip(start) {
                ui.monospace(line);
            }
            let edit = egui::TextEdit::singleline(&mut self.command_line)
                .hint_text("Command")
                .desired_width(f32::INFINITY);
            let response = ui.add(edit);
            if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                typed = Some(std::mem::take(&mut self.command_line));
                response.request_focus();
            }
        });

        let mut clicked: Option<[f64; 2]> = None;
        egui::CentralPanel::default().show(ctx, |ui| {
            clicked = self.draw_viewport(ui);
        });

        for command in self.shell.take_commands() {
            self.submit(&command);
        }
        let actions = self.shell.take_actions();
        if !actions.is_empty() {
            self.apply_actions(actions);
        }
        if let Some(line) = typed {
            self.submit(&line);
        }
        if let Some(point) = clicked {
            self.click_world(point);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(app: &mut App, script: &[&str]) {
        for line in script {
            app.submit(line);
        }
    }

    fn entity_count(app: &App) -> usize {
        app.document().map_or(0, |d| d.db.objects().count())
    }

    #[test]
    fn typed_line_command_adds_a_line() {
        let mut app = App::new();
        run(&mut app, &["LINE", "0,0", "10,0", ""]);
        assert_eq!(entity_count(&app), 1);
        assert!(app.log.iter().any(|l| l.starts_with("> LINE")));
    }

    #[test]
    fn a_command_that_is_waiting_gets_a_clicked_point() {
        let mut app = App::new();
        app.submit("LINE");
        app.click_world([1.0, 2.0]);
        app.click_world([4.0, 2.0]);
        app.submit("");
        assert_eq!(entity_count(&app), 1);
    }

    #[test]
    fn an_empty_line_is_ignored_when_no_command_waits() {
        let mut app = App::new();
        app.submit("   ");
        assert_eq!(app.log.len(), 1);
    }

    #[test]
    fn changes_are_published_once() {
        let mut app = App::new();
        run(&mut app, &["LINE", "0,0", "10,0", ""]);
        assert!(!app.take_outbox().is_empty());
        assert!(app.take_outbox().is_empty());
    }

    #[test]
    fn syncdemo_produces_one_conflict_on_the_local_panel() {
        let mut app = App::new();
        app.submit("SYNCDEMO");
        assert_eq!(app.collab.conflicts().len(), 1);
        assert_eq!(app.shell.conflicts.rows().len(), 1);
        // Keeping the discarded change clears the conflict and keeps the drawing consistent.
        app.apply_actions(vec![ConflictAction::Keep(0)]);
        assert!(app.collab.conflicts().is_empty());
        assert_eq!(entity_count(&app), 1);
    }

    #[test]
    fn dismiss_removes_the_row_only() {
        let mut app = App::new();
        app.submit("SYNCDEMO");
        app.apply_actions(vec![ConflictAction::Dismiss(0)]);
        assert!(app.collab.conflicts().is_empty());
    }

    #[test]
    fn an_armed_palette_tool_drops_its_command_at_the_click() {
        let mut app = App::new();
        app.shell.armed = Some(("Draw".to_string(), 0));
        // Draw tool 0 is LINE: the drop gives the command, then the point, then a point to end.
        app.click_world([0.0, 0.0]);
        assert!(app.shell.armed.is_none());
        assert!(app.log.iter().any(|l| l.starts_with("> LINE")));
    }

    #[test]
    fn ui_frame_draws_without_a_window() {
        let ctx = egui::Context::default();
        let mut app = App::new();
        app.submit("LINE");
        app.click_world([0.0, 0.0]);
        app.click_world([5.0, 5.0]);
        app.submit("");
        let raw = egui::RawInput::default();
        let out = ctx.run(raw, |c| mcad_ui::shell::ShellApp::ui(&mut app, c));
        assert!(!out.shapes.is_empty());
    }

    /// Draws the populated shell with the software rasteriser. The image is written as a PNG when
    /// `MCAD_SCREENSHOT_DIR` is set. The rendering has not been viewed by a person from this test.
    #[test]
    fn shell_screenshot_has_content() -> Result<(), Box<dyn std::error::Error>> {
        use mcad_ui::shell::ShellApp;
        let mut app = App::new();
        app.submit("LINE");
        app.click_world([0.0, 0.0]);
        app.click_world([10.0, 5.0]);
        app.submit("");
        app.submit("CIRCLE");
        app.click_world([5.0, -5.0]);
        app.submit("3");
        app.submit("SYNCDEMO");
        let background = [23u8, 25, 30];
        let img = mcad_ui::soft::screenshot(|ctx| app.ui(ctx), 1280.0, 800.0, 1.0, 3, background);
        assert_eq!((img.width, img.height), (1280, 800));
        assert!(img.count_not([background[0], background[1], background[2], 255]) > 5000);
        if let Ok(dir) = std::env::var("MCAD_SCREENSHOT_DIR") {
            let path = std::path::Path::new(&dir).join("shell.png");
            let file = std::fs::File::create(&path)?;
            let mut enc = png::Encoder::new(std::io::BufWriter::new(file), 1280, 800);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header()?;
            writer.write_image_data(&img.rgba)?;
        }
        Ok(())
    }
}
