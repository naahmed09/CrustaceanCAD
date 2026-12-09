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

mod bedit;
mod clip;
mod cons_ui;
mod drawx;
mod edit;
mod edit2;
pub mod file;
mod help;
mod inquiry;
mod layers;
mod modify;
mod nav;
mod osnap;
mod overkill;
mod paper;
mod pedit;
pub mod pick;
mod plot;
mod purge;
mod selopts;
mod solidops;
mod solidsweep;
mod tools;
mod track;
pub mod ucs;
mod ucsdraw;
mod units;
pub mod view3;
mod vp;
mod vp3;

/// The view of the drawing: the world point at the centre of the viewport and the scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// World point at the centre of the viewport.
    pub center: [f64; 2],
    /// Screen pixels per world unit.
    pub px_per_unit: f64,
    /// Angle in degrees the drawing is turned counter-clockwise on screen. 0 is the plan view.
    pub twist: f64,
}

impl Default for View {
    fn default() -> Self {
        Self {
            center: [0.0, 0.0],
            px_per_unit: 20.0,
            twist: 0.0,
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
    /// The 3D wireframe view, when it is showing instead of the plan view.
    pub view3: Option<view3::View3>,
    /// The height of the drawing plane: clicks in the 3D view land on `Z = elevation`.
    pub elevation: f64,
    /// The user coordinate system for clicks in the 3D view and the solid commands.
    pub ucs: ucs::Ucs,
    /// Where the running command started, for drawing on the UCS.
    ucs_run: ucsdraw::UcsRun,
    /// The Z of the last click in the 3D view when it snapped to a point off the drawing plane.
    pub click_z: Option<f64>,
    /// The picture of the solids in the 3D view, with the fingerprint it was drawn for.
    view3_tex: Option<(u64, egui::TextureHandle)>,
    /// Text typed in the command line and not yet sent.
    pub command_line: String,
    /// Lines shown above the command line: what was typed and what the session said.
    pub log: Vec<String>,
    /// Every failure the command session reported, in order, as it was worded in `log`. Scripts
    /// and agents read this to tell a failed command from a finished one.
    pub errors: Vec<String>,
    /// Ops made by local changes, for a transport to send. Drained with [`App::take_outbox`].
    outbox: Vec<Op<Shared>>,
    /// The selected entity, if any.
    pub selection: Option<Handle>,
    grip_drag: Option<GripDrag>,
    /// Screen rectangle of the viewport, from the last frame. Hosts and tests use it to aim pointer events.
    pub viewport_rect: Option<egui::Rect>,
    /// Every selected entity. `selection` is the last one chosen.
    selected: Vec<Handle>,
    /// Corner where a selection window started, in screen points.
    window_start: Option<egui::Pos2>,
    /// The last point given to the running command, for the rubber band, ortho and polar.
    last_point: Option<[f64; 2]>,
    /// The prompt of the running command, shown on the command line.
    pub prompt: String,
    /// A command the application itself runs (ZOOM, ERASE, and the mode toggles).
    pending: Option<Pending>,
    /// Shift was held on the last frame.
    shift_held: bool,
    /// The right button was clicked in the viewport while a command ran: it means Enter.
    right_click_enter: bool,
    /// DONUT's inside and outside diameters.
    donut: (f64, f64),
    /// REVCLOUD's arc length.
    cloud_len: f64,
    /// MLINE scale and justification (0 Top, 1 Zero, 2 Bottom).
    mline: (f64, usize),
    /// The last selection that was cleared, for the Previous option.
    prev_selection: Vec<Handle>,
    /// A one-shot object snap typed at a point prompt (PER, TAN, NEA, ...).
    snap_override: std::cell::Cell<Option<vp::SnapKind>>,
    /// QUIT was confirmed: the window closes on the next frame.
    quit: bool,
    styled: bool,
    /// Constraint bars and the Parameters Manager.
    cons: cons_ui::ConsUi,
    /// Radius FILLET uses.
    fillet_radius: f64,
    fillet_radius_pending: bool,
    /// Distances CHAMFER uses.
    chamfer_d: (f64, f64),
    /// Groups made with GROUP, for this session.
    groups: Vec<Vec<Handle>>,
    /// The block open in BEDIT, if any.
    block_edit: Option<bedit::Edit>,
    file: file::FileState,
    clipboard: clip::Clipboard,
    /// Object snap tracking and selection cycling state.
    track: track::TrackState,
    /// Earlier views for the Rewind wedge, and the wheel's drag in progress.
    nav: nav::NavState,
    /// Layout tabs: sheets, viewports and paper/model space.
    paper: paper::PaperState,
    /// Layer settings, and which entities have been seen.
    lay: layers::LayerState,
}

/// Commands the application runs itself, because the command session does not have them.
#[derive(Debug, Clone, PartialEq)]
enum Pending {
    Zoom,
    Erase,
    Clip(clip::ClipKind),
    Paste,
    Modify(modify::Op),
    Edit(edit::Op),
    Edit2(edit2::Op),
    Inquiry(inquiry::Op),
    Block(bedit::Op),
    Qsel(selopts::Op),
    Tool(tools::Op),
    Drawx(drawx::Op),
    Mode(&'static str),
    SaveAs,
    PlotName(plot::Format),
    Units,
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    OpenName,
    ConfirmSave(file::Then),
    Mview,
    Layer(layers::LayerOp),
    Match(layers::MatchStage),
    Solid(solidops::Op),
    Sweep(solidsweep::Op),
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
        mcad_cmd::solidcmd::set_frame(ucs::Ucs::WORLD.frame());
        let mut session = Session::new();
        mcad_cmd::dbcmd::install(&mut session);
        session.attach_document(Database::new());
        for (alias, target) in mcad_ui::cad::ALIASES {
            session.alias(alias, target);
        }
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
            active_tab: 0,
            ..ShellState::default()
        };
        Self {
            session,
            collab: Collab::new(2),
            shell,
            view: View::default(),
            view3: None,
            elevation: 0.0,
            ucs: ucs::Ucs::WORLD,
            ucs_run: ucsdraw::UcsRun::default(),
            click_z: None,
            view3_tex: None,
            command_line: String::new(),
            log: vec![
                "CrustaceanCAD. Type a command, or click a ribbon button.".to_string(),
                "Press F1 for help.".to_string(),
            ],
            errors: Vec::new(),
            outbox: Vec::new(),
            selection: None,
            grip_drag: None,
            viewport_rect: None,
            selected: Vec::new(),
            window_start: None,
            last_point: None,
            prompt: String::new(),
            pending: None,
            shift_held: false,
            right_click_enter: false,
            donut: (0.5, 1.0),
            cloud_len: 0.5,
            mline: (1.0, 0),
            prev_selection: Vec::new(),
            snap_override: std::cell::Cell::new(None),
            quit: false,
            styled: false,
            cons: cons_ui::ConsUi::default(),
            fillet_radius: 0.0,
            fillet_radius_pending: false,
            chamfer_d: (0.0, 0.0),
            groups: Vec::new(),
            block_edit: None,
            file: file::FileState::default(),
            clipboard: clip::Clipboard::default(),
            track: track::TrackState::default(),
            nav: nav::NavState::default(),
            paper: paper::PaperState::default(),
            lay: layers::LayerState::default(),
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
            twist: 0.0,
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
        self.with_ucs_drawing(|app| app.submit_line(line));
    }

    fn submit_line(&mut self, line: &str) {
        let trimmed = line.trim();
        let idle = self.session.active_command().is_none() && self.pending.is_none();
        if trimmed.is_empty() && idle && self.session.last_command().is_none() {
            return;
        }
        if trimmed.eq_ignore_ascii_case("SYNCDEMO") {
            self.log.push("Command: SYNCDEMO".to_string());
            self.demo_conflict();
            return;
        }
        // "ZOOM E" and "CLAYER name" typed in one line are two inputs.
        if idle {
            if let Some((first, rest)) = trimmed.split_once(' ') {
                if matches!(first.to_ascii_uppercase().as_str(), "ZOOM" | "Z" | "CLAYER") {
                    self.submit(first);
                    self.submit(rest.trim());
                    return;
                }
            }
        }
        let echo = if self.prompt.is_empty() {
            format!("Command: {trimmed}")
        } else {
            format!("{} {trimmed}", self.prompt)
        };
        self.log.push(echo);
        if self.run_app_command(trimmed) {
            return;
        }
        match self.session.input(trimmed) {
            Outcome::Done | Outcome::Cancelled => {
                self.prompt.clear();
                self.last_point = None;
            }
            Outcome::Ask(prompt) => self.prompt = prompt,
            Outcome::Error(message) => {
                let line = self.explain_error(&message);
                self.errors.push(line.clone());
                self.log.push(line);
                if self.session.active_command().is_none() {
                    self.prompt.clear();
                    self.last_point = None;
                }
            }
        }
        self.after_change();
        self.sync_tab();
    }

    /// Words for an error from the command session. A command that exists in the ribbon but is
    /// not built yet says so, instead of claiming it does not exist.
    fn explain_error(&self, message: &str) -> String {
        if let Some(name) = message.strip_prefix("no handler for ") {
            return format!("{} is not available in this edition yet.", name.trim());
        }
        let Some(name) = message.strip_prefix("unknown command ") else {
            return message.to_string();
        };
        let up = name.trim().to_ascii_uppercase();
        let target = mcad_ui::cad::ALIASES
            .iter()
            .find(|(a, _)| *a == up)
            .map_or(up.clone(), |(_, t)| (*t).to_string());
        if mcad_ui::cad::ribbon_commands().contains(&target) || target != up {
            format!("{target} is not available in this edition yet.")
        } else {
            format!("Unknown command \"{name}\".  Press F1 for help.")
        }
    }

    /// Commands the application runs itself. Returns true when `text` was one.
    fn run_app_command(&mut self, text: &str) -> bool {
        let up = text.to_ascii_uppercase();
        if self.select_option(&up) {
            return true;
        }
        // A typed object snap override applies to the next point.
        if let Some(kind) = vp::SnapKind::from_code(&up) {
            // Commands that take free text (names, tags, text) keep the word as typed.
            let takes_points = match self.session.active_command() {
                Some(name) => !matches!(
                    name,
                    "TEXT" | "MTEXT" | "BLOCK" | "INSERT" | "LAYER" | "HATCH" | "TABLE" | "MLEADER"
                ),
                None => matches!(
                    self.pending,
                    Some(
                        Pending::Modify(_)
                            | Pending::Edit(_)
                            | Pending::Edit2(_)
                            | Pending::Inquiry(_)
                            | Pending::Paste
                    )
                ),
            };
            if takes_points {
                self.snap_override.set(Some(kind));
                self.log
                    .push(format!("Object snap override: {kind:?}. Pick a point."));
                return true;
            }
        }
        if let Some(p) = self.pending.take() {
            match p {
                Pending::Zoom => {
                    self.prompt.clear();
                    match up.as_str() {
                        "E" | "EXTENTS" | "A" | "ALL" | "O" => self.zoom_extents(),
                        "" => {}
                        _ => {
                            let n = up.trim_end_matches('X');
                            if let Ok(f) = n.parse::<f64>() {
                                if f > 0.0 {
                                    self.view.px_per_unit =
                                        (self.view.px_per_unit * f).clamp(0.5, 5000.0);
                                }
                            } else {
                                self.log.push("Option not available yet. Use E, A, or a scale factor such as 2X.".to_string());
                            }
                        }
                    }
                }
                Pending::Erase => {
                    if up.is_empty() {
                        self.prompt.clear();
                        self.delete_selection();
                    } else {
                        self.pending = Some(Pending::Erase);
                    }
                }
                Pending::PlotName(f) => self.plot_input(f, text),
                Pending::Units => self.units_input(text),
                Pending::Sweep(op) => self.sweep_input(op, text),
                Pending::Solid(op) => {
                    if op.is_slicing() {
                        self.slice_input(op, text);
                    } else if up.is_empty() {
                        self.solid_op_enter(op);
                    } else {
                        self.pending = Some(Pending::Solid(op));
                    }
                }
                Pending::Clip(kind) => {
                    if up.is_empty() {
                        self.finish_clip(kind);
                    } else {
                        self.pending = Some(Pending::Clip(kind));
                    }
                }
                Pending::Paste => self.paste_input(text),
                Pending::SaveAs | Pending::OpenName | Pending::ConfirmSave(_) => {
                    self.file_input(p, text);
                }
                Pending::Mview => self.mview_input(&up),
                Pending::Modify(op) => self.modify_input(op, text),
                Pending::Edit(op) => self.edit_input(op, text),
                Pending::Edit2(op) => self.edit2_input(op, text),
                Pending::Inquiry(op) => self.inquiry_input(op, text),
                Pending::Block(op) => self.block_input(op, text),
                Pending::Qsel(op) => self.qselect_input(op, text),
                Pending::Tool(op) => self.tool_input(op, text),
                Pending::Drawx(op) => self.drawx_input(op, text),
                Pending::Layer(op) => self.layer_input(op, text),
                Pending::Match(stage) => self.match_input(&stage, text),
                Pending::Mode(name) => {
                    self.prompt.clear();
                    let a = &mut self.shell.cad;
                    let flag = match name {
                        "ORTHO" => &mut a.ortho,
                        "POLAR" => &mut a.polar,
                        "GRID" => &mut a.grid,
                        "SNAP" => &mut a.snap,
                        _ => &mut a.osnap,
                    };
                    match up.as_str() {
                        "ON" => *flag = true,
                        "OFF" => *flag = false,
                        _ => *flag = !*flag,
                    }
                }
            }
            return true;
        }
        if self.session.active_command().is_some() {
            return false;
        }
        if self.run_view3_command(text) {
            return true;
        }
        let resolved = mcad_ui::cad::ALIASES
            .iter()
            .find(|(a, _)| *a == up)
            .map_or(up.clone(), |(_, t)| (*t).to_string());
        if self.run_layer_command(&resolved) || self.run_constraint_ui_command(&resolved) {
            return true;
        }
        match resolved.as_str() {
            "ZOOM" => {
                self.prompt = "Specify corner of window, enter a scale factor (nX or nXP), or [All/Center/Dynamic/Extents/Previous/Scale/Window/Object] <real time>:".to_string();
                self.pending = Some(Pending::Zoom);
            }
            "PAN" => {
                self.shell.cad.pan_mode = true;
                self.log
                    .push("Drag with the left button to pan. Press Esc to exit.".to_string());
            }
            "UNION" | "SUBTRACT" | "INTERSECT" | "SLICE" | "CHAMFEREDGE" | "FILLETEDGE"
            | "PRESSPULL" | "3DMOVE" | "3DROTATE" | "3DALIGN" | "INTERFERE" | "SECTIONPLANE"
            | "FLATTEN" => self.start_solid_op(&resolved),
            "EXTRUDE" | "REVOLVE" | "LOFT" | "SWEEP" => self.start_sweep(&resolved),
            "ERASE" => {
                if self.selected_handles().is_empty() {
                    self.prompt = "Select objects:".to_string();
                    self.pending = Some(Pending::Erase);
                } else {
                    let n = self.selected_handles().len();
                    self.log.push(format!("{n} found"));
                    self.delete_selection();
                }
            }
            "MOVE" | "COPY" | "ROTATE" | "SCALE" | "MIRROR" => {
                if let Some(kind) = modify::Kind::from_name(&resolved) {
                    self.start_modify(kind);
                }
            }
            "OFFSET" | "TRIM" | "EXTEND" | "FILLET" => {
                if let Some(kind) = edit::Kind::from_name(&resolved) {
                    self.start_edit(kind);
                }
            }
            "CHAMFER" | "BREAK" | "JOIN" | "STRETCH" | "ARRAY" | "PEDIT" => {
                if let Some(kind) = edit2::Kind::from_name(&resolved) {
                    self.start_edit2(kind);
                }
            }
            "DIST" | "MEASUREGEOM" | "AREA" | "ID" | "CAL" | "QUICKCALC" => {
                if let Some(kind) = inquiry::Kind::from_name(&resolved) {
                    self.start_inquiry(kind);
                }
            }
            "BEDIT" | "BSAVE" | "BCLOSE" | "ATTDEF" | "EATTEDIT" => self.start_block_cmd(&resolved),
            "ARRAYRECT" | "ARRAYPOLAR" | "ARRAYPATH" => self.start_array_variant(&resolved),
            "BREAKATPOINT" => self.start_break_at_point(),
            "DIVIDE" | "MEASURE" | "LENGTHEN" | "ALIGN" => {
                if let Some(kind) = tools::Kind::from_name(&resolved) {
                    self.start_tool(kind);
                }
            }
            "DONUT" => self.start_drawx(drawx::Kind::Donut),
            "REVCLOUD" => self.start_drawx(drawx::Kind::Revcloud),
            "MLINE" => self.start_drawx(drawx::Kind::Mline),
            "PURGE" => self.purge(),
            "OVERKILL" => self.overkill(),
            "SELECTSIMILAR" => self.select_similar(),
            "QSELECT" => self.start_qselect(),
            "LIST" => self.list_selection(),
            "MASSPROP" => self.massprop(),
            "GROUP" => self.group_selection(),
            "UNGROUP" => self.ungroup_selection(),
            "EXPLODE" => self.explode_selection(),
            "COPYCLIP" => self.start_clip(clip::ClipKind::Copy),
            "CUTCLIP" => self.start_clip(clip::ClipKind::Cut),
            "PASTECLIP" => self.start_paste(false),
            "PASTEORIG" => self.start_paste(true),
            "AI_SELALL" => {
                self.select_all();
                let n = self.selected_handles().len();
                self.log.push(format!("{n} found"));
            }
            "REGEN" | "REGENALL" => self.log.push("Regenerating model.".to_string()),
            "ORTHO" | "POLAR" | "GRID" | "SNAP" | "OSNAP" => {
                let name: &'static str = match resolved.as_str() {
                    "ORTHO" => "ORTHO",
                    "POLAR" => "POLAR",
                    "GRID" => "GRID",
                    "SNAP" => "SNAP",
                    _ => "OSNAP",
                };
                self.prompt = "Enter mode [ON/OFF]:".to_string();
                self.pending = Some(Pending::Mode(name));
            }
            "DSETTINGS" => self.shell.cad.draft.open_on(0),
            "MVIEW" => self.start_mview(),
            "MSPACE" => self.mspace(),
            "PSPACE" => self.pspace(),
            "MENUBAR" => self.shell.cad.menubar = !self.shell.cad.menubar,
            "COMMANDLINE" => self.shell.cad.show_cmdline = true,
            "TOOLPALETTES" => self.shell.cad.show_palettes = !self.shell.cad.show_palettes,
            "HELP" => self.show_help(),
            "ABOUT" => self.show_about(),
            "UNITS" => self.start_units(),
            "CLOSE" => self.begin_replace(file::Then::New),
            "QUIT" => self.begin_replace(file::Then::Quit),
            "NEW" | "OPEN" | "QSAVE" | "SAVEAS" | "SAVE" => {
                self.run_file_command(&resolved);
            }
            "PLOT" | "EXPORT" | "EXPORTPDF" => self.start_plot(plot::Format::Pdf),
            "SVGOUT" => self.start_plot(plot::Format::Svg),
            "PNGOUT" => self.start_plot(plot::Format::Png),
            "PUBLISH" | "OPTIONS" | "DWGPROPS" => {
                self.log.push(format!(
                    "{resolved} needs file access, which this edition does not have yet."
                ));
            }
            _ => return false,
        }
        true
    }

    /// Publishes local changes and refreshes the conflicts panel.
    fn after_change(&mut self) {
        self.stamp_new_entities();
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
            let solid = matches!(
                self.session.active_command(),
                Some("BOX" | "WEDGE" | "CYLINDER" | "CONE" | "SPHERE" | "TORUS" | "PYRAMID")
            );
            let z = self.click_z.take().unwrap_or(self.elevation);
            if solid && z != 0.0 {
                self.submit(&format!("{x:.4},{y:.4},{z:.4}"));
            } else {
                self.submit(&format!("{x:.4},{y:.4}"));
            }
            self.last_point = self.session.active_command().is_some().then_some(point);
        } else if matches!(&self.pending, Some(Pending::Solid(op)) if op.wants_point()) {
            let z = self.click_z.take().unwrap_or(self.elevation);
            self.submit(&format!("{x:.4},{y:.4},{z:.4}"));
        } else if matches!(self.pending, Some(Pending::Paste)) {
            self.pending = None;
            self.paste_at(point);
        } else if matches!(&self.pending, Some(Pending::Edit2(op)) if op.stage != edit2::Stage::Select)
        {
            if let Some(Pending::Edit2(op)) = self.pending.take() {
                if op.selecting() {
                    self.edit2_pick(op, point);
                } else {
                    self.pending = Some(Pending::Edit2(op));
                    self.submit(&format!("{x:.4},{y:.4}"));
                    if self.pending.is_some() {
                        self.last_point = self.last_point.or(Some(point));
                    }
                }
            }
        } else if matches!(
            self.pending,
            Some(Pending::Match(_))
                | Some(Pending::Layer(
                    layers::LayerOp::MakeCurrent
                        | layers::LayerOp::Off
                        | layers::LayerOp::Freeze
                        | layers::LayerOp::Lock
                        | layers::LayerOp::Isolate
                        | layers::LayerOp::Delete
                        | layers::LayerOp::MatchDest
                ))
        ) {
            self.layer_click(point);
        } else if matches!(&self.pending, Some(Pending::Tool(op)) if op.picking()) {
            let tol = PICK_RADIUS_PX / self.view.px_per_unit;
            let hit = self.pick_for_click(point, tol);
            if let Some(Pending::Tool(op)) = self.pending.take() {
                self.tool_pick(op, hit, point);
            }
        } else if matches!(&self.pending, Some(Pending::Tool(op)) if !op.selecting()) {
            self.submit(&format!("{x:.4},{y:.4}"));
        } else if matches!(&self.pending, Some(Pending::Block(op)) if op.picking()) {
            let tol = PICK_RADIUS_PX / self.view.px_per_unit;
            let hit = self.pick_for_click(point, tol);
            if let Some(Pending::Block(op)) = self.pending.take() {
                self.block_pick(op, hit);
            }
        } else if matches!(
            self.pending,
            Some(Pending::Block(_) | Pending::Inquiry(_) | Pending::Drawx(_))
        ) {
            self.submit(&format!("{x:.4},{y:.4}"));
        } else if matches!(self.pending, Some(Pending::Edit(_))) {
            if let Some(Pending::Edit(op)) = self.pending.take() {
                self.edit_click(op, point);
            }
        } else if matches!(&self.pending, Some(Pending::Modify(op)) if op.stage != modify::Stage::Select)
        {
            self.submit(&format!("{x:.4},{y:.4}"));
            if self.pending.is_some() {
                self.last_point = self.last_point.or(Some(point));
            }
        } else {
            let tol = PICK_RADIUS_PX / self.view.px_per_unit;
            let hit = self.pick_for_click(point, tol);
            let mut set = if self.shift_held || self.pending.is_some() {
                self.selected_handles()
            } else {
                Vec::new()
            };
            if let Some(h) = hit {
                if self.shift_held && set.contains(&h) {
                    set.retain(|x| *x != h);
                } else if !set.contains(&h) {
                    set.push(h);
                }
            } else if !self.shift_held && self.pending.is_none() {
                set.clear();
            }
            let set = self.expand_groups(set);
            self.set_selected(set);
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
/// Replaces entity `h`'s geometry and its unmodelled group codes (as an edit of a tilted entity does).
pub(crate) fn replace_entity(
    doc: &mut Document,
    h: Handle,
    geometry: Entity,
    extra: Vec<(i32, mcad_db::RawValue)>,
) {
    let layer = match doc.db.get(h).map(|r| &r.kind) {
        Some(ObjectKind::Entity { layer, .. }) => layer.clone(),
        _ => return,
    };
    let kind = ObjectKind::Entity {
        geometry,
        layer,
        extra,
    };
    let mut txn = Transaction::new();
    if txn.modify(&mut doc.db, h, kind).is_ok() {
        txn.commit(&mut doc.history);
        doc.record_db_change();
    }
}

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
    let (sin, cos) = view.twist.to_radians().sin_cos();
    let (dx, dy) = (p[0] - view.center[0], p[1] - view.center[1]);
    let (rx, ry) = (dx * cos - dy * sin, dx * sin + dy * cos);
    egui::pos2(
        center.x + (rx * view.px_per_unit) as f32,
        center.y - (ry * view.px_per_unit) as f32,
    )
}

fn to_world(view: &View, center: egui::Pos2, s: egui::Pos2) -> [f64; 2] {
    let (sin, cos) = view.twist.to_radians().sin_cos();
    let rx = f64::from(s.x - center.x) / view.px_per_unit;
    let ry = -f64::from(s.y - center.y) / view.px_per_unit;
    [
        view.center[0] + rx * cos + ry * sin,
        view.center[1] - rx * sin + ry * cos,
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
        self.pick_entity(p, tol, true)
    }

    /// Erases the selected entities as one undo step each.
    pub fn delete_selection(&mut self) {
        if self.shell.cad.layout > 0 && self.paper.active.is_none() {
            self.delete_viewport();
            return;
        }
        let handles = self.selected_handles();
        self.selection = None;
        self.selected.clear();
        if handles.is_empty() {
            return;
        }
        if let Some(doc) = self.session.document_mut() {
            for h in handles {
                let mut txn = Transaction::new();
                if txn.erase(&mut doc.db, h).is_ok() {
                    txn.commit(&mut doc.history);
                    doc.record_db_change();
                }
            }
        }
        self.after_change();
    }

    /// Adds an entity on the current layer, as one undo step.
    pub fn add_entity(&mut self, geometry: Entity) {
        self.add_entity_with(geometry, Vec::new());
    }

    /// Adds an entity with its unmodelled group codes (an object plane, say) on the current layer.
    pub(crate) fn add_entity_with(
        &mut self,
        geometry: Entity,
        extra: Vec<(i32, mcad_db::RawValue)>,
    ) {
        if let Some(doc) = self.session.document_mut() {
            let layer = doc.current_layer.clone();
            let kind = ObjectKind::Entity {
                geometry,
                layer,
                extra,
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
        for h in self.selected_handles() {
            let Some(geometry) = self.document().and_then(|d| match &d.db.get(h)?.kind {
                // Entities in a tilted plane have no grips yet (their raw 2D points are not
                // where they are drawn).
                ObjectKind::Entity {
                    geometry, extra, ..
                } if mcad_db::plane::plane_of(geometry, extra).is_world() => Some(geometry.clone()),
                _ => None,
            }) else {
                continue;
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
    dashed: bool,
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
            shape.angle = -((*rotation_deg + view.twist) as f32).to_radians();
            painter.add(egui::Shape::Text(shape));
        }
        Entity::Solid3(s) => {
            // In plan, a solid shows its edges seen from above.
            for (a, b) in view3::solid_edges(s) {
                painter.line_segment(
                    [
                        to_screen(view, center, [a[0], a[1]]),
                        to_screen(view, center, [b[0], b[1]]),
                    ],
                    stroke,
                );
            }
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
                if dashed {
                    painter.extend(egui::Shape::dashed_line(&screen, stroke, 6.0, 4.0));
                } else {
                    painter.add(egui::Shape::line(screen, stroke));
                }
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
            title: "CrustaceanCAD".to_string(),
            smoke,
        },
    )
}

impl mcad_ui::shell::ShellApp for App {
    fn ui(&mut self, ctx: &egui::Context) {
        use mcad_ui::cad;
        if !self.styled {
            cad::apply_style(ctx);
            self.styled = true;
        }
        // Typing anywhere goes to the command line, as in other drafting programs.
        let typing_now = ctx.wants_keyboard_input();
        if !typing_now
            && ctx.input(|i| {
                i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::Text(t) if !t.trim().is_empty()))
            })
        {
            ctx.memory_mut(|m| m.request_focus(cad::command_input_id()));
        }
        // Function keys toggle the drafting modes.
        for key in [
            egui::Key::F3,
            egui::Key::F5,
            egui::Key::F7,
            egui::Key::F8,
            egui::Key::F9,
            egui::Key::F10,
            egui::Key::F11,
            egui::Key::F12,
        ] {
            if ctx.input(|i| i.key_pressed(key)) {
                if let Some(line) = self.shell.cad.function_key(key) {
                    self.log.push(line);
                }
            }
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F1)) {
            self.submit("HELP");
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z)) {
            self.submit("UNDO");
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y)) {
            self.submit("REDO");
        }
        for (key, command) in [
            (egui::Key::N, "NEW"),
            (egui::Key::O, "OPEN"),
            (egui::Key::S, "QSAVE"),
        ] {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, key)) {
                self.submit(command);
            }
        }
        if ctx.input_mut(|i| {
            i.consume_key(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                egui::Key::S,
            )
        }) {
            self.submit("SAVEAS");
        }
        // Ctrl+C, Ctrl+X and Ctrl+V act on the drawing unless the command line has text to copy.
        // Hosts that turn these chords into Copy, Cut and Paste events are handled too.
        if !ctx.wants_keyboard_input() || self.command_line.is_empty() {
            let (mut copy, mut cut, mut paste) = (false, false, false);
            ctx.input_mut(|i| {
                copy |= i.consume_key(egui::Modifiers::COMMAND, egui::Key::C);
                cut |= i.consume_key(egui::Modifiers::COMMAND, egui::Key::X);
                paste |= i.consume_key(egui::Modifiers::COMMAND, egui::Key::V);
                i.events.retain(|e| {
                    match e {
                        egui::Event::Copy => copy = true,
                        egui::Event::Cut => cut = true,
                        egui::Event::Paste(_) => paste = true,
                        _ => return true,
                    }
                    false
                });
            });
            if copy {
                self.submit("COPYCLIP");
            } else if cut {
                self.submit("CUTCLIP");
            } else if paste {
                self.submit("PASTECLIP");
            }
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::A)) {
            self.select_all();
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if !self.command_line.is_empty() {
                self.command_line.clear();
            } else if self.session.active_command().is_some() {
                self.submit("ESC");
            } else {
                self.pending = None;
                self.last_point = None;
                self.prompt.clear();
                self.selection = None;
                self.selected.clear();
                self.grip_drag = None;
                self.window_start = None;
                self.shell.cad.pan_mode = false;
                self.shell.cad.orbit_mode = false;
                self.shell.cad.wheel = false;
                self.paper_escape();
            }
        }
        // Delete, or Backspace when no command is running, erases the selection while the
        // command line is empty.
        let idle = self.session.active_command().is_none() && self.pending.is_none();
        if ctx.input(|i| {
            i.key_pressed(egui::Key::Delete) || (idle && i.key_pressed(egui::Key::Backspace))
        }) && (!ctx.wants_keyboard_input() || self.command_line.is_empty())
        {
            self.delete_selection();
        }

        if std::mem::take(&mut self.quit) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let note_lines: Vec<String> = std::mem::take(&mut self.shell.cad.notes);
        self.log.extend(note_lines);
        self.shell.cad.current_layer = self
            .document()
            .map_or_else(|| "0".to_string(), |d| d.current_layer.clone());
        self.sync_props_ui();

        cad::top(ctx, &mut self.shell, "CrustaceanCAD");
        cad::status_bar(ctx, &mut self.shell);
        let mut typed = cad::command_line(
            ctx,
            &mut self.shell,
            &self.log,
            &mut self.command_line,
            &self.prompt,
        );
        // Space acts as Enter, except while text is being typed.
        if self.command_line.ends_with(' ') && !self.prompt.to_ascii_lowercase().contains("text") {
            let t = std::mem::take(&mut self.command_line);
            typed = Some(t.trim().to_string());
        }
        if !self.shell.conflicts.rows().is_empty() {
            shell::draw_conflicts(ctx, &mut self.shell);
        }
        if self.shell.cad.show_palettes {
            shell::draw_palettes(ctx, &mut self.shell);
        }
        mcad_ui::layers_ui::draw(ctx, &mut self.shell);
        self.parameters_window(ctx);
        self.apply_ui_edits();

        let mut clicked: Option<[f64; 2]> = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(cad::VIEWPORT))
            .show(ctx, |ui| {
                if self.shell.cad.active_doc == 0 {
                    cad::start_page(ui, &mut self.shell);
                } else {
                    clicked = self.draw_viewport(ui);
                }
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
        if std::mem::take(&mut self.right_click_enter) {
            self.submit("");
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
        assert!(app.log.iter().any(|l| l.starts_with("Command: LINE")));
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
        let before = app.log.len();
        app.submit("   ");
        assert_eq!(app.log.len(), before);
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
        assert!(app.log.iter().any(|l| l.starts_with("Command: LINE")));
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

    fn key(k: egui::Key) -> egui::Event {
        egui::Event::Key {
            key: k,
            physical_key: Some(k),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::default(),
        }
    }

    #[test]
    fn delete_and_backspace_erase_the_selection_when_idle() {
        for k in [egui::Key::Delete, egui::Key::Backspace] {
            let ctx = egui::Context::default();
            let (mut app, h) = app_with_line();
            frame(&ctx, &mut app, vec![]);
            app.set_selected(vec![h]);
            frame(&ctx, &mut app, vec![key(k)]);
            assert!(
                app.entity_of(h).is_none(),
                "{k:?} should erase the selection"
            );
        }
    }

    #[test]
    fn the_shortcut_menu_opens_where_the_mouse_was_clicked() {
        let ctx = egui::Context::default();
        let (mut app, _h) = app_with_line();
        frame(&ctx, &mut app, vec![]);
        let at = egui::pos2(640.0, 500.0);
        frame(&ctx, &mut app, vec![egui::Event::PointerMoved(at)]);
        frame(
            &ctx,
            &mut app,
            vec![press(at, egui::PointerButton::Secondary, true)],
        );
        frame(
            &ctx,
            &mut app,
            vec![press(at, egui::PointerButton::Secondary, false)],
        );
        frame(&ctx, &mut app, vec![]);
        assert_eq!(app.shell.cad.popup.as_deref(), Some("ctx"));
        assert_eq!(app.shell.popup_anchor, Some(at));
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
