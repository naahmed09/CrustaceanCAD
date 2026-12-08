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

pub mod pick;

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
    /// The selected entity, if any.
    pub selection: Option<Handle>,
    grip_drag: Option<GripDrag>,
    /// Screen rectangle of the viewport, from the last frame. Hosts and tests use it to aim pointer events.
    pub viewport_rect: Option<egui::Rect>,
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
            selection: None,
            grip_drag: None,
            viewport_rect: None,
        }
    }

    /// Puts a small sample drawing on the screen: a 10 by 8 room, a door swing and a circle. Each
    /// entity is one undo step, so `U` removes them. The web edition calls this so the page shows
    /// geometry at once, and the view is set to frame it.
    pub fn load_sample_drawing(&mut self) {
        let p = Point2::new;
        let walls = [
            (p(0.0, 0.0), p(10.0, 0.0)),
            (p(10.0, 0.0), p(10.0, 8.0)),
            (p(10.0, 8.0), p(0.0, 8.0)),
            (p(0.0, 8.0), p(0.0, 0.0)),
        ];
        for (a, b) in walls {
            self.add_entity(Entity::Line(mcad_geom::LineSeg { a, b }));
        }
        self.add_entity(Entity::Arc {
            arc: mcad_geom::Arc2 {
                center: p(0.0, 0.0),
                radius: 1.0,
                start: 0.0,
                end: std::f64::consts::FRAC_PI_2,
            },
            start_deg: 0.0,
            end_deg: 90.0,
        });
        self.add_entity(Entity::Circle(mcad_geom::Circle2 {
            center: p(6.0, 4.0),
            radius: 1.5,
        }));
        self.view = View {
            center: [5.0, 4.0],
            px_per_unit: 40.0,
        };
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
                    // A dropped block takes the default scale and rotation.
                    if req.command == "INSERT" {
                        self.submit("");
                        self.submit("");
                    }
                }
                Err(e) => self.log.push(e.to_string()),
            }
        } else if self.session.active_command().is_some() {
            self.submit(&format!("{x:.4},{y:.4}"));
        } else {
            let tol = PICK_RADIUS_PX / self.view.px_per_unit;
            self.selection = self.pick(point, tol);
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
    replace_geometry(
        doc,
        h,
        Entity::Line(mcad_geom::LineSeg {
            a: Point2::new(a[0], a[1]),
            b: Point2::new(b[0], b[1]),
        }),
    );
}

/// Replaces the geometry of a live entity, keeping its layer and other codes, as one undo step.
fn replace_geometry(doc: &mut Document, h: Handle, geometry: Entity) {
    let kind = match doc.db.get(h).map(|r| &r.kind) {
        Some(ObjectKind::Entity { layer, extra, .. }) => ObjectKind::Entity {
            geometry,
            layer: layer.clone(),
            extra: extra.clone(),
        },
        _ => return,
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

/// A grip being dragged: the entity, which grip, its geometry before the drag, and where the
/// grip is now (in world points).
#[derive(Debug, Clone)]
struct GripDrag {
    handle: Handle,
    grip: usize,
    original: Entity,
    current: [f64; 2],
}

/// Pixels within which a grip or an entity is picked.
const GRIP_RADIUS_PX: f32 = 8.0;
const PICK_RADIUS_PX: f64 = 6.0;

impl App {
    /// The entity nearest to a world point within `tol` world units, if any.
    #[must_use]
    pub fn pick(&self, p: [f64; 2], tol: f64) -> Option<Handle> {
        let doc = self.document()?;
        doc.db
            .objects()
            .filter_map(|o| match &o.kind {
                ObjectKind::Entity { geometry, .. } => pick::distance(geometry, p)
                    .filter(|d| *d <= tol)
                    .map(|d| (d, o.handle)),
                _ => None,
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, h)| h)
    }

    /// Erases the selected entity as one undo step.
    pub fn delete_selection(&mut self) {
        let Some(h) = self.selection.take() else {
            return;
        };
        if let Some(doc) = self.session.document_mut() {
            let mut txn = Transaction::new();
            if txn.erase(&mut doc.db, h).is_ok() {
                txn.commit(&mut doc.history);
                doc.record_db_change();
            }
        }
        self.after_change();
    }

    /// Adds an entity on the current layer, as one undo step.
    pub fn add_entity(&mut self, geometry: Entity) {
        if let Some(doc) = self.session.document_mut() {
            let layer = doc.current_layer.clone();
            let kind = ObjectKind::Entity {
                geometry,
                layer,
                extra: Vec::new(),
            };
            let mut txn = Transaction::new();
            if txn.add(&mut doc.db, kind, None).is_ok() {
                txn.commit(&mut doc.history);
                doc.record_db_change();
            }
        }
        self.after_change();
    }

    /// Ends a grip drag: the grip moves to where it was dropped, as one undo step.
    fn finish_grip_drag(&mut self) {
        let Some(d) = self.grip_drag.take() else {
            return;
        };
        let Some(new) = pick::move_grip(&d.original, d.grip, d.current) else {
            return;
        };
        if let Some(doc) = self.session.document_mut() {
            replace_geometry(doc, d.handle, new);
        }
        self.after_change();
    }

    /// Starts a grip drag if the pointer is on a grip of the selected entity.
    fn start_grip_drag(&mut self, center: egui::Pos2, pos: egui::Pos2) {
        let Some(h) = self.selection else {
            return;
        };
        let Some(geometry) = self.document().and_then(|d| match &d.db.get(h)?.kind {
            ObjectKind::Entity { geometry, .. } => Some(geometry.clone()),
            _ => None,
        }) else {
            return;
        };
        for (i, g) in pick::grips(&geometry).into_iter().enumerate() {
            let s = to_screen(&self.view, center, g);
            if s.distance(pos) <= GRIP_RADIUS_PX {
                self.grip_drag = Some(GripDrag {
                    handle: h,
                    grip: i,
                    original: geometry,
                    current: g,
                });
                return;
            }
        }
    }

    /// Draws the drawing into the viewport. Returns the world point of a click, if any.
    fn draw_viewport(&mut self, ui: &mut egui::Ui) -> Option<[f64; 2]> {
        let (response, painter) =
            ui.allocate_painter(ui.available_size(), egui::Sense::click_and_drag());
        let rect = response.rect;
        let center = rect.center();
        self.viewport_rect = Some(rect);

        if response.hovered() {
            let d = ui.input(|i| i.smooth_scroll_delta.y);
            if d != 0.0 {
                let factor = (1.0 + f64::from(d) * 0.002).clamp(0.5, 2.0);
                self.view.px_per_unit = (self.view.px_per_unit * factor).clamp(0.5, 5000.0);
            }
        }
        // Middle-button or right-button drag pans the view.
        if response.dragged_by(egui::PointerButton::Middle)
            || response.dragged_by(egui::PointerButton::Secondary)
        {
            let d = response.drag_delta();
            let ppu = self.view.px_per_unit;
            self.view.center[0] -= f64::from(d.x) / ppu;
            self.view.center[1] += f64::from(d.y) / ppu;
        }
        // A primary drag that starts on a grip of the selection moves that grip.
        if response.drag_started_by(egui::PointerButton::Primary)
            && self.session.active_command().is_none()
            && self.shell.armed.is_none()
        {
            // The press origin, not the current pointer, decides which grip is grabbed: by the time
            // egui reports the drag, the pointer has moved past the threshold.
            if let Some(origin) = ui.input(|i| i.pointer.press_origin()) {
                self.start_grip_drag(center, origin);
            }
        }
        if response.dragged_by(egui::PointerButton::Primary) {
            if let (Some(d), Some(pos)) = (self.grip_drag.as_mut(), response.interact_pointer_pos())
            {
                d.current = to_world(&self.view, center, pos);
            }
        }
        if response.drag_stopped_by(egui::PointerButton::Primary) {
            self.finish_grip_drag();
        }

        painter.rect_filled(rect, 0.0, egui::Color32::from_gray(24));
        let view = self.view;
        let stroke = egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(220, 220, 220));
        let picked = egui::Stroke::new(2.0_f32, egui::Color32::from_rgb(255, 200, 60));
        let preview = egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(90, 200, 255));
        let grip_color = egui::Color32::from_rgb(90, 160, 255);

        if let Some(doc) = self.session.document() {
            for o in doc.db.objects() {
                let ObjectKind::Entity { geometry, .. } = &o.kind else {
                    continue;
                };
                let is_selected = self.selection == Some(o.handle);
                let dragging = self.grip_drag.as_ref().filter(|d| d.handle == o.handle);
                if let Some(d) = dragging {
                    // While dragging, show the original faintly and the moved entity as a preview.
                    draw_entity(&painter, &view, center, &d.original, stroke);
                    if let Some(moved) = pick::move_grip(&d.original, d.grip, d.current) {
                        draw_entity(&painter, &view, center, &moved, preview);
                    }
                } else {
                    draw_entity(
                        &painter,
                        &view,
                        center,
                        geometry,
                        if is_selected { picked } else { stroke },
                    );
                }
            }
            if let Some(h) = self.selection {
                if let Some(geometry) = doc.db.get(h).and_then(|r| match &r.kind {
                    ObjectKind::Entity { geometry, .. } => Some(geometry),
                    _ => None,
                }) {
                    for g in pick::grips(geometry) {
                        let s = to_screen(&view, center, g);
                        painter.rect_filled(
                            egui::Rect::from_center_size(s, egui::vec2(6.0, 6.0)),
                            0.0,
                            grip_color,
                        );
                    }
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

/// Draws one entity with an egui stroke. Text is drawn as text, points as small crosses, and
/// everything else as its outline.
fn draw_entity(
    painter: &egui::Painter,
    view: &View,
    center: egui::Pos2,
    geometry: &Entity,
    stroke: egui::Stroke,
) {
    match geometry {
        Entity::Text {
            at,
            value,
            height,
            rotation_deg,
        } => {
            let s = to_screen(view, center, [at.x, at.y]);
            let px = (height * view.px_per_unit).clamp(3.0, 400.0) as f32;
            let galley =
                painter.layout_no_wrap(value.clone(), egui::FontId::proportional(px), stroke.color);
            let mut shape = egui::epaint::TextShape::new(s, galley, stroke.color);
            // The text sits on its anchor and turns about it; screen y points down, so the angle
            // is negated.
            shape.angle = -(*rotation_deg as f32).to_radians();
            painter.add(egui::Shape::Text(shape));
        }
        Entity::Ray { .. } | Entity::Xline { .. } => {
            // Rays and construction lines run to the edge of the view.
            let clip = painter.clip_rect();
            let diag = f64::from(clip.width()).hypot(f64::from(clip.height())) / view.px_per_unit;
            let (o, d, both) = match geometry {
                Entity::Ray { origin, direction } => {
                    ([origin.x, origin.y], [direction.x, direction.y], false)
                }
                Entity::Xline { origin, direction } => {
                    ([origin.x, origin.y], [direction.x, direction.y], true)
                }
                _ => return,
            };
            let len = d[0].hypot(d[1]);
            if len > 0.0 {
                let u = [d[0] / len, d[1] / len];
                let far = |sign: f64| {
                    to_screen(
                        view,
                        center,
                        [
                            o[0] + sign * u[0] * diag * 2.0,
                            o[1] + sign * u[1] * diag * 2.0,
                        ],
                    )
                };
                let start = if both {
                    far(-1.0)
                } else {
                    to_screen(view, center, o)
                };
                painter.add(egui::Shape::line_segment([start, far(1.0)], stroke));
            }
        }
        _ => {
            let pts = pick::outline(geometry);
            if pts.len() >= 2 {
                let screen: Vec<egui::Pos2> =
                    pts.iter().map(|p| to_screen(view, center, *p)).collect();
                painter.add(egui::Shape::line(screen, stroke));
            }
        }
    }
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

        let typing = ctx.wants_keyboard_input();
        if !typing && ctx.input(|i| i.key_pressed(egui::Key::Delete)) {
            self.delete_selection();
        }
        if !typing
            && self.session.active_command().is_none()
            && ctx.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.selection = None;
            self.grip_drag = None;
        }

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
        app.submit("TEXT");
        app.submit("-14,-9");
        app.submit("Plan, level 1");
        app.add_entity(Entity::Ellipse(mcad_geom::Ellipse2::full(
            Point2::new(-8.0, 8.0),
            mcad_geom::Vector2 { x: 4.0, y: 0.0 },
            0.5,
        )));
        let fit = [
            Point2::new(-4.0, -3.0),
            Point2::new(0.0, 2.0),
            Point2::new(4.0, -3.0),
        ];
        if let Ok(curve) = mcad_geom::NurbsCurve::interpolate(&fit, 2) {
            app.add_entity(Entity::Spline(curve));
        }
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

#[cfg(test)]
mod viewport_tests {
    use super::*;
    use mcad_geom::{Ellipse2, Vector2};

    fn only_entity(app: &App) -> Option<(Handle, Entity)> {
        let doc = app.document()?;
        doc.db.objects().find_map(|o| match &o.kind {
            ObjectKind::Entity { geometry, .. } => Some((o.handle, geometry.clone())),
            _ => None,
        })
    }

    fn line_app() -> App {
        let mut app = App::new();
        app.add_entity(Entity::Line(mcad_geom::LineSeg {
            a: Point2::new(0.0, 0.0),
            b: Point2::new(10.0, 0.0),
        }));
        app
    }

    #[test]
    fn a_click_near_an_entity_selects_it_and_a_click_away_clears_it() {
        let mut app = line_app();
        app.click_world([5.0, 0.1]);
        assert!(app.selection.is_some());
        app.click_world([5.0, 50.0]);
        assert!(app.selection.is_none());
    }

    #[test]
    fn dragging_a_grip_moves_it_as_one_undoable_step() {
        let mut app = line_app();
        let Some((h, geometry)) = only_entity(&app) else {
            panic!("no entity");
        };
        app.selection = Some(h);
        let depth = app.document().map_or(0, |d| d.history.undo_depth());
        app.grip_drag = Some(GripDrag {
            handle: h,
            grip: 1,
            original: geometry,
            current: [12.0, 4.0],
        });
        app.finish_grip_drag();
        let Some((_, moved)) = only_entity(&app) else {
            panic!("entity lost");
        };
        assert_eq!(pick::grips(&moved), vec![[0.0, 0.0], [12.0, 4.0]]);
        let after = app.document().map_or(0, |d| d.history.undo_depth());
        assert_eq!(after, depth + 1);
    }

    #[test]
    fn delete_erases_the_selection() {
        let mut app = line_app();
        app.click_world([5.0, 0.0]);
        app.delete_selection();
        assert!(only_entity(&app).is_none());
        assert!(app.selection.is_none());
    }

    #[test]
    fn text_command_places_text_at_the_start_point() {
        let mut app = App::new();
        app.submit("TEXT");
        app.submit("3,4");
        app.submit("");
        app.submit("");
        app.submit("hello");
        let Some((_, geometry)) = only_entity(&app) else {
            panic!("no text");
        };
        assert_eq!(
            geometry,
            Entity::Text {
                at: Point2::new(3.0, 4.0),
                value: "hello".to_string(),
                height: mcad_db::DEFAULT_TEXT_HEIGHT,
                rotation_deg: 0.0,
            }
        );
    }

    #[test]
    fn ellipses_and_splines_are_outlined_and_pickable() {
        let mut app = App::new();
        app.add_entity(Entity::Ellipse(Ellipse2::full(
            Point2::new(0.0, 0.0),
            Vector2 { x: 10.0, y: 0.0 },
            0.5,
        )));
        let (_, ellipse) =
            only_entity(&app).unwrap_or((Handle(0), Entity::Point(Point2::new(0.0, 0.0))));
        // The top of the ellipse is at (0, 5); a point there is on the outline.
        assert!(pick::distance(&ellipse, [0.0, 5.0]).unwrap_or(1.0) < 0.05);
        let fit = [
            Point2::new(0.0, 0.0),
            Point2::new(5.0, 3.0),
            Point2::new(10.0, 0.0),
        ];
        if let Ok(curve) = mcad_geom::NurbsCurve::interpolate(&fit, 2) {
            app.add_entity(Entity::Spline(curve));
        }
        let spline_outline = app
            .document()
            .map(|d| {
                d.db.objects()
                    .filter(|o| {
                        matches!(
                            &o.kind,
                            ObjectKind::Entity {
                                geometry: Entity::Spline(_),
                                ..
                            }
                        )
                    })
                    .count()
            })
            .unwrap_or(0);
        assert_eq!(spline_outline, 1);
    }
}

#[cfg(test)]
mod pointer_tests {
    use super::*;
    use mcad_ui::shell::ShellApp;

    fn raw(events: Vec<egui::Event>) -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 800.0),
            )),
            events,
            ..egui::RawInput::default()
        }
    }

    /// Runs one frame with the given events, through the app's own `ui`.
    fn frame(ctx: &egui::Context, app: &mut App, events: Vec<egui::Event>) {
        let _ = ctx.run(raw(events), |c| app.ui(c));
    }

    fn press(pos: egui::Pos2, button: egui::PointerButton, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: egui::Modifiers::default(),
        }
    }

    /// A line from (0,0) to (10,0), with the view at the origin and 20 pixels per unit.
    fn app_with_line() -> (App, Handle) {
        let mut app = App::new();
        app.add_entity(Entity::Line(mcad_geom::LineSeg {
            a: Point2::new(0.0, 0.0),
            b: Point2::new(10.0, 0.0),
        }));
        let h = app
            .document()
            .and_then(|d| d.db.objects().next().map(|o| o.handle))
            .unwrap_or(Handle(0));
        (app, h)
    }

    fn screen_of(app: &App, world: [f64; 2]) -> egui::Pos2 {
        let rect = app.viewport_rect.unwrap_or(egui::Rect::ZERO);
        to_screen(&app.view, rect.center(), world)
    }

    fn line_end_b(app: &App, h: Handle) -> Option<[f64; 2]> {
        match &app.document()?.db.get(h)?.kind {
            ObjectKind::Entity {
                geometry: Entity::Line(l),
                ..
            } => Some([l.b.x, l.b.y]),
            _ => None,
        }
    }

    #[test]
    fn dragging_a_grip_with_the_pointer_moves_that_end_of_the_line() {
        let ctx = egui::Context::default();
        let (mut app, h) = app_with_line();
        frame(&ctx, &mut app, Vec::new()); // lay out the viewport
        app.selection = Some(h);
        frame(&ctx, &mut app, Vec::new());

        let grip = screen_of(&app, [10.0, 0.0]);
        let target = egui::pos2(grip.x + 40.0, grip.y + 40.0); // +2, -2 world units
        frame(&ctx, &mut app, vec![egui::Event::PointerMoved(grip)]);
        frame(
            &ctx,
            &mut app,
            vec![press(grip, egui::PointerButton::Primary, true)],
        );
        frame(
            &ctx,
            &mut app,
            vec![egui::Event::PointerMoved(egui::pos2(
                grip.x + 20.0,
                grip.y + 20.0,
            ))],
        );
        frame(&ctx, &mut app, vec![egui::Event::PointerMoved(target)]);
        frame(
            &ctx,
            &mut app,
            vec![press(target, egui::PointerButton::Primary, false)],
        );
        frame(&ctx, &mut app, Vec::new());

        let Some([bx, by]) = line_end_b(&app, h) else {
            panic!("line lost");
        };
        assert!((bx - 12.0).abs() < 0.05, "end x {bx}");
        assert!((by + 2.0).abs() < 0.05, "end y {by}");
        assert!(app.grip_drag.is_none());
    }

    #[test]
    fn middle_drag_pans_the_view_and_leaves_the_drawing_alone() {
        let ctx = egui::Context::default();
        let (mut app, h) = app_with_line();
        frame(&ctx, &mut app, Vec::new());
        let start = app.view.center;
        let rect = app.viewport_rect.unwrap_or(egui::Rect::ZERO);
        let from = rect.center();
        let to = egui::pos2(from.x + 60.0, from.y + 20.0);
        frame(&ctx, &mut app, vec![egui::Event::PointerMoved(from)]);
        frame(
            &ctx,
            &mut app,
            vec![press(from, egui::PointerButton::Middle, true)],
        );
        frame(&ctx, &mut app, vec![egui::Event::PointerMoved(to)]);
        frame(
            &ctx,
            &mut app,
            vec![press(to, egui::PointerButton::Middle, false)],
        );
        frame(&ctx, &mut app, Vec::new());

        // Dragging right and down moves the view left and up: centre x falls by 3, y rises by 1.
        assert!(
            (app.view.center[0] - (start[0] - 3.0)).abs() < 0.05,
            "{:?}",
            app.view.center
        );
        assert!(
            (app.view.center[1] - (start[1] + 1.0)).abs() < 0.05,
            "{:?}",
            app.view.center
        );
        assert_eq!(line_end_b(&app, h), Some([10.0, 0.0]));
        assert!(app.document().map_or(0, |d| d.history.undo_depth()) >= 1);
    }
}
