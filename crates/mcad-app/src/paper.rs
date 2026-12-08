//! Layout tabs with real viewports: MVIEW, MSPACE and PSPACE.
//!
//! A layout is a sheet of paper (millimetres) holding viewports. Each viewport shows the model
//! at its own scale and position. In paper space you create (MVIEW), select, move, resize and
//! delete viewports and pan and zoom the sheet. Double-click inside a viewport, or run MSPACE, to
//! work in model space through it: drawing, selecting and snapping use the viewport's view, and
//! panning and zooming change what that viewport shows, unless it is locked. Double-click outside
//! or run PSPACE to return to paper space.
//!
//! Viewports live in the application, not in the drawing, so they are not saved to DXF yet. A
//! viewport's clip is its rectangle; polygonal clips, per-viewport layer overrides and
//! twisted viewports are not done.

use super::{App, Pending, View, draw_entity, pick};
use egui::{Color32, Pos2, Rect, Stroke, pos2, vec2};
use mcad_geom::Point2;
use mcad_render::viewport::{Layout, Viewport};

/// Paper size of a new layout: A3 landscape, in millimetres.
const A3: (f64, f64) = (420.0, 297.0);
/// Space left blank around the printable area.
const MARGIN: f64 = 10.0;
/// Smallest viewport side, in paper units.
const MIN_SIDE: f64 = 5.0;
/// Pixels within which a viewport border or corner is picked.
const GRAB_PX: f32 = 6.0;

/// The prompt of MVIEW.
pub(crate) const MVIEW_PROMPT: &str =
    "Specify corner of viewport or [ON/OFF/Fit/Lock/2/3/4] <Fit>:";

/// One layout tab's sheet and viewports.
#[derive(Debug, Clone)]
pub(crate) struct PaperLayout {
    pub layout: Layout,
    /// The first viewport has been made.
    init: bool,
    /// The sheet has been fitted to the window.
    fitted: bool,
    /// Paper point at the middle of the window, and pixels per paper unit.
    center: [f64; 2],
    ppu: f64,
    locked: Vec<u32>,
    hidden: Vec<u32>,
    next_id: u32,
}

impl PaperLayout {
    fn new(name: &str) -> Self {
        Self {
            layout: Layout {
                name: name.to_string(),
                paper: A3,
                viewports: Vec::new(),
            },
            init: false,
            fitted: false,
            center: [A3.0 / 2.0, A3.1 / 2.0],
            ppu: 1.0,
            locked: Vec::new(),
            hidden: Vec::new(),
            next_id: 1,
        }
    }

    fn vp(&self, id: u32) -> Option<&Viewport> {
        self.layout.viewports.iter().find(|v| v.id == id)
    }

    fn vp_mut(&mut self, id: u32) -> Option<&mut Viewport> {
        self.layout.viewports.iter_mut().find(|v| v.id == id)
    }

    /// The topmost viewport whose rectangle holds a paper point.
    fn topmost_at(&self, p: [f64; 2]) -> Option<u32> {
        self.layout
            .viewports
            .iter()
            .rev()
            .find(|v| v.contains_paper(Point2::new(p[0], p[1])))
            .map(|v| v.id)
    }

    fn add(&mut self, min: [f64; 2], max: [f64; 2], view_center: [f64; 2], scale: f64) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        self.layout.viewports.push(Viewport {
            id,
            paper_center: Point2::new((min[0] + max[0]) / 2.0, (min[1] + max[1]) / 2.0),
            paper_size: (max[0] - min[0], max[1] - min[1]),
            view_center: Point2::new(view_center[0], view_center[1]),
            scale,
            clip_polygon: None,
        });
        id
    }
}

/// Where MVIEW is in drawing a viewport rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Create {
    First,
    Second([f64; 2]),
}

/// A drag of a viewport in paper space.
#[derive(Debug, Clone, Copy)]
enum Drag {
    Move {
        id: u32,
        grab: [f64; 2],
        orig: [f64; 2],
    },
    Resize {
        id: u32,
        /// The corner that stays put.
        fixed: [f64; 2],
    },
}

/// Layout state of the application.
#[derive(Debug, Default)]
pub(crate) struct PaperState {
    layouts: Vec<PaperLayout>,
    /// Viewport being worked in through MSPACE.
    pub active: Option<u32>,
    selected: Option<u32>,
    create: Option<Create>,
    drag: Option<Drag>,
    /// Set while model space is drawn inside a viewport: that viewport's screen rectangle.
    pub embedded: Option<Rect>,
    /// The scale label last applied to or read from a viewport.
    seen_scale: String,
    /// The layout tab drawn last frame.
    seen_tab: usize,
}

/// Parses a scale such as `1:50` or `2:1` as paper units per model unit.
#[must_use]
pub(crate) fn parse_scale(s: &str) -> Option<f64> {
    let (a, b) = s.split_once(':')?;
    let (a, b) = (a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?);
    (a > 0.0 && b > 0.0).then(|| a / b)
}

/// The label of a scale: `1:50`, `2:1`, or a decimal ratio when it is not a round one.
#[must_use]
pub(crate) fn scale_label(scale: f64) -> String {
    let round = |v: f64| (v - v.round()).abs() < 1e-6 * v.max(1.0);
    if scale >= 1.0 && round(scale) {
        format!("{scale:.0}:1")
    } else if scale < 1.0 && round(1.0 / scale) {
        format!("1:{:.0}", 1.0 / scale)
    } else if scale < 1.0 {
        format!("1:{:.2}", 1.0 / scale)
    } else {
        format!("{scale:.2}:1")
    }
}

/// Splits the printable area into `n` (2 to 4) viewport rectangles.
#[must_use]
pub(crate) fn tiles(paper: (f64, f64), n: u8) -> Vec<([f64; 2], [f64; 2])> {
    let (x0, y0, x1, y1) = (MARGIN, MARGIN, paper.0 - MARGIN, paper.1 - MARGIN);
    let (xm, ym) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    match n {
        2 => vec![([x0, y0], [xm, y1]), ([xm, y0], [x1, y1])],
        3 => vec![
            ([x0, y0], [xm, y1]),
            ([xm, y0], [x1, ym]),
            ([xm, ym], [x1, y1]),
        ],
        4 => vec![
            ([x0, y0], [xm, ym]),
            ([xm, y0], [x1, ym]),
            ([x0, ym], [xm, y1]),
            ([xm, ym], [x1, y1]),
        ],
        _ => vec![([x0, y0], [x1, y1])],
    }
}

impl App {
    /// The model's extents as `(min, max)`, if the drawing has anything.
    fn model_extents(&self) -> Option<([f64; 2], [f64; 2])> {
        let mut min = [f64::MAX; 2];
        let mut max = [f64::MIN; 2];
        for (_, e) in self.entities() {
            for p in pick::outline(&e) {
                min = [min[0].min(p[0]), min[1].min(p[1])];
                max = [max[0].max(p[0]), max[1].max(p[1])];
            }
        }
        (min[0] <= max[0]).then_some((min, max))
    }

    /// View centre and scale that fit the model into a paper rectangle.
    fn fit_model(&self, min: [f64; 2], max: [f64; 2]) -> ([f64; 2], f64) {
        match self.model_extents() {
            Some((lo, hi)) => {
                let (w, h) = ((hi[0] - lo[0]).max(1e-6), (hi[1] - lo[1]).max(1e-6));
                let scale = ((max[0] - min[0]) / w).min((max[1] - min[1]) / h) * 0.85;
                ([(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0], scale)
            }
            None => ([0.0, 0.0], 1.0 / 50.0),
        }
    }

    /// Makes sure every layout tab has a sheet.
    fn ensure_layouts(&mut self) {
        let names = self.shell.acad.layouts.clone();
        while self.paper.layouts.len() < names.len() {
            let n = self.paper.layouts.len();
            self.paper.layouts.push(PaperLayout::new(&names[n]));
        }
    }

    /// The sheet of the current layout tab.
    fn paper_layout(&mut self) -> Option<&mut PaperLayout> {
        let li = self.shell.acad.layout.checked_sub(1)?;
        self.ensure_layouts();
        self.paper.layouts.get_mut(li)
    }

    /// The viewports of a layout tab (1 is the first layout), for tests and callers.
    #[cfg(test)]
    pub(crate) fn viewports(&mut self, tab: usize) -> Vec<Viewport> {
        self.ensure_layouts();
        self.paper
            .layouts
            .get(tab - 1)
            .map(|l| l.layout.viewports.clone())
            .unwrap_or_default()
    }

    /// MVIEW: draw a viewport by two corners, or type an option.
    pub(crate) fn start_mview(&mut self) {
        if self.shell.acad.layout == 0 {
            self.log
                .push("MVIEW works on a layout tab. Click a layout tab first.".to_string());
            return;
        }
        self.paper.active = None;
        self.paper.create = Some(Create::First);
        self.prompt = MVIEW_PROMPT.to_string();
        self.pending = Some(Pending::Mview);
    }

    /// Typed input while MVIEW waits for a corner.
    pub(crate) fn mview_input(&mut self, up: &str) {
        let keep = |app: &mut Self| app.pending = Some(Pending::Mview);
        let selected = self.paper.selected;
        match up {
            "" | "F" | "FIT" => self.make_viewports(1),
            "2" => self.make_viewports(2),
            "3" => self.make_viewports(3),
            "4" => self.make_viewports(4),
            "ON" | "OFF" | "L" | "LOCK" => {
                let Some(id) = selected else {
                    self.log
                        .push("Select a viewport first, then run MVIEW again.".to_string());
                    self.finish_mview();
                    return;
                };
                let on = up == "ON";
                if let Some(pl) = self.paper_layout() {
                    let list = if up.starts_with('L') {
                        &mut pl.locked
                    } else {
                        &mut pl.hidden
                    };
                    let present = list.contains(&id);
                    // ON shows the viewport; OFF hides it; Lock toggles.
                    let want = if up.starts_with('L') { !present } else { !on };
                    if want && !present {
                        list.push(id);
                    } else if !want {
                        list.retain(|x| *x != id);
                    }
                }
                self.log.push(match up {
                    "ON" => "Viewport on.".to_string(),
                    "OFF" => "Viewport off.".to_string(),
                    _ => "Viewport lock toggled.".to_string(),
                });
                self.finish_mview();
            }
            _ => {
                self.log.push(
                    "Option not available yet. Use Fit, 2, 3, 4, ON, OFF, Lock, or click two corners."
                        .to_string(),
                );
                keep(self);
            }
        }
    }

    fn finish_mview(&mut self) {
        self.paper.create = None;
        self.pending = None;
        self.prompt.clear();
    }

    /// Makes `n` viewports filling the printable area, each showing the whole model.
    fn make_viewports(&mut self, n: u8) {
        let Some(paper) = self.paper_layout().map(|l| l.layout.paper) else {
            self.finish_mview();
            return;
        };
        let mut last = None;
        for (min, max) in tiles(paper, n) {
            let (vc, scale) = self.fit_model(min, max);
            if let Some(pl) = self.paper_layout() {
                last = Some(pl.add(min, max, vc, scale));
            }
        }
        self.paper.selected = last;
        self.log.push(format!("{n} viewport(s) created."));
        self.finish_mview();
    }

    /// MSPACE: work in model space through the selected viewport (or the last one).
    pub(crate) fn mspace(&mut self) {
        let sel = self.paper.selected;
        let Some(pl) = self.paper_layout() else {
            self.log
                .push("MSPACE works on a layout tab. You are already in model space.".to_string());
            return;
        };
        let id = sel
            .filter(|id| pl.vp(*id).is_some())
            .or_else(|| pl.layout.viewports.last().map(|v| v.id));
        match id {
            Some(id) => {
                self.paper.active = Some(id);
                self.paper.selected = Some(id);
            }
            None => self
                .log
                .push("This layout has no viewport. Use MVIEW to make one.".to_string()),
        }
    }

    /// PSPACE: back to paper space.
    pub(crate) fn pspace(&mut self) {
        if self.shell.acad.layout == 0 {
            self.log.push("PSPACE works on a layout tab.".to_string());
        } else {
            self.paper.active = None;
        }
    }

    /// Erases the selected viewport. Returns true when there was one.
    pub(crate) fn delete_viewport(&mut self) -> bool {
        let Some(id) = self.paper.selected.take() else {
            return false;
        };
        if self.paper.active == Some(id) {
            self.paper.active = None;
        }
        if let Some(pl) = self.paper_layout() {
            pl.layout.viewports.retain(|v| v.id != id);
        }
        self.log.push("Viewport erased.".to_string());
        true
    }

    /// Drops the layout state when the layout tab changes.
    fn reset_modes(&mut self) {
        self.paper.active = None;
        self.paper.selected = None;
        self.paper.create = None;
        self.paper.drag = None;
    }

    /// Cancels MVIEW and leaves model space inside a viewport. Called for Esc.
    pub(crate) fn paper_escape(&mut self) {
        self.paper.create = None;
        self.paper.drag = None;
    }

    /// Draws a layout tab and handles the pointer on it. Returns nothing: clicks inside an active
    /// viewport are handled by model space there.
    pub(crate) fn draw_layout(
        &mut self,
        ui: &mut egui::Ui,
        response: &egui::Response,
        painter: &egui::Painter,
        rect: Rect,
    ) -> Option<[f64; 2]> {
        self.viewport_rect = Some(rect);
        let tab = self.shell.acad.layout;
        // Leaving a layout, or changing to another, resets the modes.
        if self.paper.seen_tab != tab {
            self.reset_modes();
            self.paper.seen_tab = tab;
        }
        self.ensure_layouts();
        let li = tab - 1;
        // Populate and fit the sheet on first sight.
        if !self.paper.layouts[li].init {
            let (w, h) = self.paper.layouts[li].layout.paper;
            let (min, max) = ([MARGIN, MARGIN], [w - MARGIN, h - MARGIN]);
            let (vc, scale) = self.fit_model(min, max);
            let pl = &mut self.paper.layouts[li];
            pl.add(min, max, vc, scale);
            pl.init = true;
        }
        {
            let pl = &mut self.paper.layouts[li];
            if !pl.fitted {
                let (w, h) = pl.layout.paper;
                pl.ppu = (f64::from(rect.width()) / (w * 1.12))
                    .min(f64::from(rect.height()) / (h * 1.12))
                    .max(0.05);
                pl.center = [w / 2.0, h / 2.0];
                pl.fitted = true;
            }
        }
        // A scale picked on the status bar applies to the selected viewport.
        self.apply_status_scale(li);

        let rc = rect.center();
        let (c, ppu) = (self.paper.layouts[li].center, self.paper.layouts[li].ppu);
        let ps = move |p: [f64; 2]| {
            pos2(
                rc.x + ((p[0] - c[0]) * ppu) as f32,
                rc.y - ((p[1] - c[1]) * ppu) as f32,
            )
        };
        let pw = move |s: Pos2| {
            [
                c[0] + f64::from(s.x - rc.x) / ppu,
                c[1] - f64::from(s.y - rc.y) / ppu,
            ]
        };
        let vp_rect = move |v: &Viewport| {
            Rect::from_two_pos(
                ps([
                    v.paper_center.x - v.paper_size.0 / 2.0,
                    v.paper_center.y - v.paper_size.1 / 2.0,
                ]),
                ps([
                    v.paper_center.x + v.paper_size.0 / 2.0,
                    v.paper_center.y + v.paper_size.1 / 2.0,
                ]),
            )
        };

        // Sheet.
        let (pw_, ph_) = self.paper.layouts[li].layout.paper;
        let sheet = Rect::from_two_pos(ps([0.0, 0.0]), ps([pw_, ph_]));
        painter.rect_filled(rect, 0.0, Color32::from_rgb(118, 122, 130));
        painter.rect_filled(
            sheet.translate(vec2(5.0, 5.0)),
            0.0,
            Color32::from_black_alpha(70),
        );
        painter.rect_filled(sheet, 0.0, Color32::WHITE);
        painter.rect_stroke(
            Rect::from_two_pos(ps([MARGIN, MARGIN]), ps([pw_ - MARGIN, ph_ - MARGIN])),
            0.0,
            Stroke::new(1.0_f32, Color32::from_gray(205)),
            egui::StrokeKind::Inside,
        );
        let clip_sheet = painter.with_clip_rect(rect);

        // Viewports. The active one is drawn by model space itself, further down.
        let entities = self.entities();
        let vps = self.paper.layouts[li].layout.viewports.clone();
        let hidden = self.paper.layouts[li].hidden.clone();
        for v in &vps {
            if self.paper.active == Some(v.id) || hidden.contains(&v.id) {
                continue;
            }
            let r = vp_rect(v);
            let view = View {
                center: [v.view_center.x, v.view_center.y],
                px_per_unit: v.scale * ppu,
                twist: 0.0,
            };
            let clip = painter.with_clip_rect(r.intersect(rect));
            for (_, e) in &entities {
                draw_entity(
                    &clip,
                    &view,
                    r.center(),
                    e,
                    Stroke::new(1.1_f32, Color32::from_gray(20)),
                    false,
                );
            }
        }

        // The active viewport: model space inside it, with its view swapped in.
        let mut result = None;
        if let Some(id) = self.paper.active {
            if let Some(v) = vps.iter().find(|v| v.id == id) {
                let r = vp_rect(v);
                let saved = self.view;
                self.view = View {
                    center: [v.view_center.x, v.view_center.y],
                    px_per_unit: v.scale * ppu,
                    twist: 0.0,
                };
                self.paper.embedded = Some(r);
                result =
                    self.draw_model(ui, response, painter.with_clip_rect(r.intersect(rect)), r);
                self.paper.embedded = None;
                let locked = self.paper.layouts[li].locked.contains(&id);
                let shown = self.view;
                self.view = saved;
                self.viewport_rect = Some(rect);
                if !locked {
                    if let Some(vm) = self.paper.layouts[li].vp_mut(id) {
                        vm.view_center = Point2::new(shown.center[0], shown.center[1]);
                        vm.scale = shown.px_per_unit / ppu;
                    }
                } else if shown != saved {
                    // A locked viewport keeps its view.
                    self.shell
                        .acad
                        .notes
                        .push("The viewport is locked.".to_string());
                }
                if shown.px_per_unit != v.scale * ppu {
                    let label = scale_label(shown.px_per_unit / ppu);
                    self.paper.seen_scale.clone_from(&label);
                    self.shell.acad.anno_scale = label;
                }
            }
        }

        // Frames, grips and labels.
        let selected = self.paper.selected;
        for v in &vps {
            let r = vp_rect(v);
            let is_sel = selected == Some(v.id);
            let is_active = self.paper.active == Some(v.id);
            let (w, col) = if is_active {
                (3.0, Color32::from_rgb(40, 120, 230))
            } else if is_sel {
                (2.2, Color32::from_rgb(40, 120, 230))
            } else {
                (1.4_f32, Color32::from_gray(15))
            };
            let dash = hidden.contains(&v.id);
            if dash {
                clip_sheet.extend(egui::Shape::dashed_line(
                    &[
                        r.left_top(),
                        r.right_top(),
                        r.right_bottom(),
                        r.left_bottom(),
                        r.left_top(),
                    ],
                    Stroke::new(w, col),
                    6.0,
                    4.0,
                ));
            } else {
                clip_sheet.rect_stroke(r, 0.0, Stroke::new(w, col), egui::StrokeKind::Middle);
            }
            if is_sel && !is_active {
                for corner in [
                    r.left_top(),
                    r.right_top(),
                    r.right_bottom(),
                    r.left_bottom(),
                ] {
                    let g = Rect::from_center_size(corner, vec2(8.0, 8.0));
                    clip_sheet.rect_filled(g, 0.0, Color32::from_rgb(38, 129, 224));
                }
            }
            if is_sel {
                let lock = if self.paper.layouts[li].locked.contains(&v.id) {
                    "  locked"
                } else {
                    ""
                };
                clip_sheet.text(
                    r.left_top() + vec2(4.0, 3.0),
                    egui::Align2::LEFT_TOP,
                    format!("Viewport {}  {}{lock}", v.id, scale_label(v.scale)),
                    egui::FontId::proportional(11.0),
                    Color32::from_rgb(40, 120, 230),
                );
            }
        }
        let mode = if self.paper.active.is_some() {
            "MODEL"
        } else {
            "PAPER"
        };
        clip_sheet.text(
            rect.min + vec2(12.0, 12.0),
            egui::Align2::LEFT_TOP,
            format!("[{}][{mode} space]", self.paper.layouts[li].layout.name),
            egui::FontId::proportional(12.0),
            Color32::WHITE,
        );

        // Pointer in paper space.
        let hover = response.hover_pos();
        let active_now = self.paper.active;
        let in_active = |p: Pos2| {
            active_now
                .and_then(|id| vps.iter().find(|v| v.id == id))
                .is_some_and(|v| vp_rect(v).contains(p))
        };
        if response.double_clicked_by(egui::PointerButton::Primary) && self.paper.create.is_none() {
            if let Some(pos) = response.interact_pointer_pos() {
                if !in_active(pos) {
                    let hit = self.paper.layouts[li].topmost_at(pw(pos));
                    self.paper.active = hit;
                    if hit.is_some() {
                        self.paper.selected = hit;
                    }
                }
            }
        }
        // Wheel and middle drag move the sheet when not inside the active viewport.
        if let Some(h) = hover.filter(|h| !in_active(*h)) {
            let d = ui.input(|i| i.smooth_scroll_delta.y);
            if d != 0.0 {
                let factor = (1.0 + f64::from(d) * 0.002).clamp(0.5, 2.0);
                let before = pw(h);
                let pl = &mut self.paper.layouts[li];
                pl.ppu = (pl.ppu * factor).clamp(0.05, 400.0);
                pl.center = [
                    before[0] - f64::from(h.x - rc.x) / pl.ppu,
                    before[1] + f64::from(h.y - rc.y) / pl.ppu,
                ];
            }
        }
        if response.dragged_by(egui::PointerButton::Middle) && !hover.is_some_and(in_active) {
            let d = response.drag_delta();
            let pl = &mut self.paper.layouts[li];
            pl.center[0] -= f64::from(d.x) / pl.ppu;
            pl.center[1] += f64::from(d.y) / pl.ppu;
        }
        if response.double_clicked_by(egui::PointerButton::Middle) {
            self.paper.layouts[li].fitted = false;
        }

        if self.paper.active.is_none() {
            self.paper_pointer(ui, response, li, &vps, &pw, &vp_rect);
            // MVIEW rubber band and cross-hair.
            if let (Some(Create::Second(a)), Some(h)) = (self.paper.create, hover) {
                let r = Rect::from_two_pos(ps(a), h);
                clip_sheet.rect_stroke(
                    r,
                    0.0,
                    Stroke::new(1.2_f32, Color32::from_rgb(40, 120, 230)),
                    egui::StrokeKind::Middle,
                );
            }
            if self.paper.create.is_some() {
                if let Some(h) = hover {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                    let cross = Stroke::new(1.0_f32, Color32::from_gray(30));
                    clip_sheet.line_segment([h - vec2(14.0, 0.0), h + vec2(14.0, 0.0)], cross);
                    clip_sheet.line_segment([h - vec2(0.0, 14.0), h + vec2(0.0, 14.0)], cross);
                }
            }
        }
        if ui.input(|i| i.key_pressed(egui::Key::Delete))
            && self.paper.active.is_none()
            && !ui.ctx().wants_keyboard_input()
        {
            self.delete_viewport();
        }
        result
    }

    /// Clicks and drags on viewports in paper space, and MVIEW corners.
    fn paper_pointer(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        li: usize,
        vps: &[Viewport],
        pw: &dyn Fn(Pos2) -> [f64; 2],
        vp_rect: &dyn Fn(&Viewport) -> Rect,
    ) {
        // Which border or corner of a viewport is under a point.
        let selected_now = self.paper.selected;
        let near = |p: Pos2| -> Option<(u32, Option<[f64; 2]>)> {
            for v in vps.iter().rev() {
                let r = vp_rect(v);
                let corners = [
                    (r.left_top(), r.right_bottom()),
                    (r.right_top(), r.left_bottom()),
                    (r.right_bottom(), r.left_top()),
                    (r.left_bottom(), r.right_top()),
                ];
                if selected_now == Some(v.id) {
                    for (corner, opposite) in corners {
                        if corner.distance(p) <= GRAB_PX + 2.0 {
                            return Some((v.id, Some(pw(opposite))));
                        }
                    }
                }
                let on_border = r.expand(GRAB_PX).contains(p) && !r.shrink(GRAB_PX).contains(p);
                if on_border {
                    return Some((v.id, None));
                }
            }
            None
        };
        if let Some(stage) = self.paper.create {
            if response.clicked() {
                if let Some(p) = response.interact_pointer_pos().map(pw) {
                    match stage {
                        Create::First => self.paper.create = Some(Create::Second(p)),
                        Create::Second(a) => {
                            let min = [a[0].min(p[0]), a[1].min(p[1])];
                            let max = [a[0].max(p[0]), a[1].max(p[1])];
                            if max[0] - min[0] < MIN_SIDE || max[1] - min[1] < MIN_SIDE {
                                self.log.push("The viewport is too small.".to_string());
                                self.paper.create = Some(Create::First);
                            } else {
                                let (vc, scale) = self.fit_model(min, max);
                                if let Some(pl) = self.paper.layouts.get_mut(li) {
                                    let id = pl.add(min, max, vc, scale);
                                    self.paper.selected = Some(id);
                                }
                                self.log.push("Viewport created.".to_string());
                                self.finish_mview();
                            }
                        }
                    }
                }
            }
            return;
        }
        if response.drag_started_by(egui::PointerButton::Primary) {
            if let Some(origin) = ui.input(|i| i.pointer.press_origin()) {
                match near(origin) {
                    Some((id, Some(fixed))) => {
                        self.paper.selected = Some(id);
                        self.paper.drag = Some(Drag::Resize { id, fixed });
                    }
                    Some((id, None)) => {
                        self.paper.selected = Some(id);
                        if let Some(v) = self.paper.layouts[li].vp(id) {
                            self.paper.drag = Some(Drag::Move {
                                id,
                                grab: pw(origin),
                                orig: [v.paper_center.x, v.paper_center.y],
                            });
                        }
                    }
                    None => {}
                }
            }
        }
        if response.dragged_by(egui::PointerButton::Primary) {
            if let (Some(d), Some(pos)) = (self.paper.drag, response.interact_pointer_pos()) {
                let p = pw(pos);
                if let Some(pl) = self.paper.layouts.get_mut(li) {
                    match d {
                        Drag::Move { id, grab, orig } => {
                            if let Some(v) = pl.vp_mut(id) {
                                v.paper_center =
                                    Point2::new(orig[0] + p[0] - grab[0], orig[1] + p[1] - grab[1]);
                            }
                        }
                        Drag::Resize { id, fixed } => {
                            let w = (p[0] - fixed[0]).abs().max(MIN_SIDE);
                            let h = (p[1] - fixed[1]).abs().max(MIN_SIDE);
                            let sx = if p[0] >= fixed[0] { 1.0 } else { -1.0 };
                            let sy = if p[1] >= fixed[1] { 1.0 } else { -1.0 };
                            if let Some(v) = pl.vp_mut(id) {
                                v.paper_size = (w, h);
                                v.paper_center =
                                    Point2::new(fixed[0] + sx * w / 2.0, fixed[1] + sy * h / 2.0);
                            }
                        }
                    }
                }
            }
        }
        if response.drag_stopped() {
            self.paper.drag = None;
        }
        if response.clicked() {
            if let Some(pos) = response.interact_pointer_pos() {
                self.paper.selected = near(pos).map(|(id, _)| id);
                if let Some(label) = self
                    .paper
                    .selected
                    .and_then(|id| self.paper.layouts[li].vp(id).map(|v| scale_label(v.scale)))
                {
                    self.paper.seen_scale.clone_from(&label);
                    self.shell.acad.anno_scale = label;
                }
            }
        }
    }

    /// A scale chosen on the status bar goes to the selected viewport of a layout.
    fn apply_status_scale(&mut self, li: usize) {
        let label = self.shell.acad.anno_scale.clone();
        if label == self.paper.seen_scale {
            return;
        }
        self.paper.seen_scale.clone_from(&label);
        let target = self.paper.active.or(self.paper.selected);
        let (Some(id), Some(scale)) = (target, parse_scale(&label)) else {
            return;
        };
        if self.paper.layouts[li].locked.contains(&id) {
            self.log.push("The viewport is locked.".to_string());
            return;
        }
        if let Some(v) = self.paper.layouts[li].vp_mut(id) {
            v.scale = scale;
            self.log.push(format!("Viewport scale {label}."));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcad_ui::shell::ShellApp;

    fn frame(ctx: &egui::Context, app: &mut App, events: Vec<egui::Event>) {
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0))),
            events,
            ..egui::RawInput::default()
        };
        let _ = ctx.run(raw, |c| app.ui(c));
    }

    fn app_on_layout() -> (App, egui::Context) {
        let mut app = App::new();
        app.load_sample_drawing();
        app.shell.acad.layout = 1;
        let ctx = egui::Context::default();
        frame(&ctx, &mut app, Vec::new());
        frame(&ctx, &mut app, Vec::new());
        (app, ctx)
    }

    #[test]
    fn scales_parse_and_print() {
        assert_eq!(parse_scale("1:50"), Some(0.02));
        assert_eq!(parse_scale("2:1"), Some(2.0));
        assert_eq!(parse_scale("1:0"), None);
        assert_eq!(parse_scale("big"), None);
        assert_eq!(scale_label(0.02), "1:50");
        assert_eq!(scale_label(2.0), "2:1");
        assert_eq!(scale_label(1.0), "1:1");
        assert_eq!(scale_label(1.0 / 37.5), "1:37.50");
    }

    #[test]
    fn tiles_fill_the_printable_area() {
        for n in 1..=4u8 {
            let t = tiles(A3, n);
            assert_eq!(t.len(), usize::from(n));
            let area: f64 = t.iter().map(|(a, b)| (b[0] - a[0]) * (b[1] - a[1])).sum();
            assert!((area - (A3.0 - 20.0) * (A3.1 - 20.0)).abs() < 1e-6, "{n}");
        }
    }

    #[test]
    fn a_layout_starts_with_one_viewport_fitting_the_model() {
        let (mut app, _) = app_on_layout();
        let v = app.viewports(1);
        assert_eq!(v.len(), 1);
        assert!(v[0].scale > 0.0);
        // The sample room is centred near (5, 4).
        assert!(
            (v[0].view_center.x - 5.0).abs() < 2.0,
            "{:?}",
            v[0].view_center
        );
    }

    #[test]
    fn mview_options_make_tiled_viewports() {
        let (mut app, ctx) = app_on_layout();
        app.submit("MVIEW");
        assert_eq!(app.pending, Some(Pending::Mview));
        app.submit("4");
        assert!(app.pending.is_none());
        frame(&ctx, &mut app, Vec::new());
        assert_eq!(app.viewports(1).len(), 5);
        // On the Model tab it says where it works.
        app.shell.acad.layout = 0;
        app.submit("MVIEW");
        assert!(app.log.last().is_some_and(|l| l.contains("layout tab")));
    }

    #[test]
    fn mview_corners_make_a_viewport_where_clicked() {
        let (mut app, ctx) = app_on_layout();
        app.submit("MV");
        let rect = app.viewport_rect.unwrap_or(Rect::ZERO);
        let (a, b) = (
            rect.center() + vec2(-300.0, -200.0),
            rect.center() + vec2(-200.0, -120.0),
        );
        let click = |p: Pos2, down: bool| egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed: down,
            modifiers: egui::Modifiers::default(),
        };
        for p in [a, b] {
            frame(&ctx, &mut app, vec![egui::Event::PointerMoved(p)]);
            frame(&ctx, &mut app, vec![click(p, true)]);
            frame(&ctx, &mut app, vec![click(p, false)]);
        }
        frame(&ctx, &mut app, Vec::new());
        assert_eq!(app.viewports(1).len(), 2, "{:?}", app.log);
        assert!(app.pending.is_none());
    }

    #[test]
    fn mspace_zoom_changes_the_viewport_scale_and_lock_stops_it() {
        let (mut app, ctx) = app_on_layout();
        app.submit("MSPACE");
        assert!(app.paper.active.is_some());
        let before = app.viewports(1)[0].scale;
        let rect = app.viewport_rect.unwrap_or(Rect::ZERO);
        frame(
            &ctx,
            &mut app,
            vec![egui::Event::PointerMoved(rect.center())],
        );
        for _ in 0..3 {
            frame(
                &ctx,
                &mut app,
                vec![egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0.0, 120.0),
                    modifiers: egui::Modifiers::default(),
                }],
            );
        }
        let after = app.viewports(1)[0].scale;
        assert!(after > before, "{before} -> {after}");
        // Locked: the same wheel does nothing.
        let id = app.paper.active.unwrap_or(0);
        app.paper.layouts[0].locked.push(id);
        for _ in 0..3 {
            frame(
                &ctx,
                &mut app,
                vec![egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0.0, 120.0),
                    modifiers: egui::Modifiers::default(),
                }],
            );
        }
        assert_eq!(app.viewports(1)[0].scale, after);
    }

    #[test]
    fn a_selected_viewport_can_be_erased_and_scaled() {
        let (mut app, ctx) = app_on_layout();
        app.paper.selected = app.viewports(1).first().map(|v| v.id);
        app.shell.acad.anno_scale = "1:100".to_string();
        frame(&ctx, &mut app, Vec::new());
        assert!((app.viewports(1)[0].scale - 0.01).abs() < 1e-9);
        app.delete_selection();
        assert!(app.viewports(1).is_empty());
    }
}
