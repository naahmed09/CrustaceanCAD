//! The 3D wireframe viewport (3D.2): orbit, pan and zoom over the model, preset views, and the
//! commands that enter and leave it.
//!
//! Limits, listed in docs/STATUS.md: wireframe only; 2D editing, picking and point input are
//! switched off while the 3D view is showing (PLAN returns to them); selection is not shown.

use super::App;
use crate::view3::{self, View3, VisualStyle};
use egui::{Align2, Color32, FontId, Rect, Shape, Stroke, pos2, vec2};
use mcad_db::{Entity, Handle, ObjectKind};
use mcad_ui::cad::{self, NavAction};
use mcad_ui::nav::CubeAction;

const INK: Color32 = Color32::from_rgb(236, 239, 243);

/// Triangles, edge segments and a change stamp of the visible solids.
type SolidGeometry = (Vec<[[f64; 3]; 3]>, Vec<([f64; 3], [f64; 3])>, u64);

/// How close, in pixels, the cursor must be to snap in the 3D view.
const SNAP_PX: f64 = 10.0;

/// How close, in pixels, a click must be to a line to pick it in the 3D view.
const PICK_PX: f64 = 8.0;

fn dist_to_segment(px: f64, py: f64, a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 < 1e-12 {
        0.0
    } else {
        (((px - a[0]) * dx + (py - a[1]) * dy) / l2).clamp(0.0, 1.0)
    };
    (px - (a[0] + t * dx)).hypot(py - (a[1] + t * dy))
}

/// Distance along the ray to the triangle (Moller-Trumbore), if it is hit in front of the origin.
fn ray_triangle(o: [f64; 3], d: [f64; 3], t: &[[f64; 3]; 3]) -> Option<f64> {
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let (e1, e2) = (sub(t[1], t[0]), sub(t[2], t[0]));
    let p = cross(d, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-14 {
        return None;
    }
    let inv = 1.0 / det;
    let s = sub(o, t[0]);
    let u = dot(s, p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = cross(s, e1);
    let v = dot(d, q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let tt = dot(e2, q) * inv;
    (tt > 0.0).then_some(tt)
}

/// True when the segment `p`-`q` touches the rectangle `(x0, y0, x1, y1)`.
fn segment_hits_rect(p: [f64; 2], q: [f64; 2], (x0, y0, x1, y1): (f64, f64, f64, f64)) -> bool {
    // Liang-Barsky clipping.
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    let d = [q[0] - p[0], q[1] - p[1]];
    for (pk, qk) in [
        (-d[0], p[0] - x0),
        (d[0], x1 - p[0]),
        (-d[1], p[1] - y0),
        (d[1], y1 - p[1]),
    ] {
        if pk == 0.0 {
            if qk < 0.0 {
                return false;
            }
        } else {
            let r = qk / pk;
            if pk < 0.0 {
                t0 = t0.max(r);
            } else {
                t1 = t1.min(r);
            }
            if t0 > t1 {
                return false;
            }
        }
    }
    true
}

impl App {
    /// Shows the 3D view, turning it to the named preset (see `view3::preset_angles`). The first
    /// time, it fits the drawing. Returns false for an unknown name.
    pub(crate) fn enter_3d(&mut self, name: &str) -> bool {
        let mut v = self.view3.unwrap_or_else(|| {
            let mut v = View3::default();
            if let Some((lo, hi)) = self.bounds3() {
                v.fit(lo, hi);
            }
            v
        });
        if !v.set_preset(name) {
            return false;
        }
        self.view3 = Some(v);
        true
    }

    /// PLAN Current: looks straight down the UCS Z axis at the UCS origin, with the UCS X axis to
    /// the right when the UCS is flat. A tilted UCS is seen face on, but the 3D camera keeps world Z
    /// up, so its X axis can be turned away from the right (no roll yet).
    pub(crate) fn plan_ucs(&mut self) {
        let mut v = self.view3.unwrap_or_else(|| {
            let mut v = View3::default();
            if let Some((lo, hi)) = self.bounds3() {
                v.fit(lo, hi);
            }
            v
        });
        let (x, z) = (self.ucs.x, self.ucs.z);
        let pole = std::f64::consts::FRAC_PI_2 - 1e-3;
        let flat = z[2].abs() > 0.9999;
        v.pitch = if flat {
            pole.copysign(z[2])
        } else {
            z[2].clamp(-1.0, 1.0).asin()
        };
        v.yaw = if flat {
            (-x[0]).atan2(x[1])
        } else {
            z[1].atan2(z[0])
        };
        v.target = self.ucs.origin;
        self.view3 = Some(v);
        self.log.push("Plan view of the UCS.".to_string());
    }

    /// Leaves the 3D view for the plan view.
    pub(crate) fn exit_3d(&mut self) {
        self.view3 = None;
    }

    /// The 3D view commands. Returns true when `text` was one. 3DORBIT shows the 3D view,
    /// PLAN returns to the plan view, VIEW3D takes a preset name, and PERSPECTIVE switches
    /// between parallel and perspective projection.
    pub(crate) fn run_view3_command(&mut self, text: &str) -> bool {
        let (first, rest) = text
            .trim()
            .split_once(' ')
            .map_or((text.trim(), ""), |(a, b)| (a, b.trim()));
        match first.to_ascii_uppercase().as_str() {
            "3DORBIT" | "3DO" => {
                // Already in 3D: keep the angle.
                if self.view3.is_none() {
                    self.enter_3d("SE");
                }
                self.log
                    .push("Drag to orbit, middle button to pan, wheel to zoom. PLAN returns to the plan view.".to_string());
                true
            }
            "UCS" => {
                match self.ucs.apply(rest) {
                    Ok(msg) => {
                        mcad_cmd::solidcmd::set_frame(self.ucs.frame());
                        self.log.push(msg);
                    }
                    Err(e) => self.log.push(e),
                }
                true
            }
            "ELEV" | "ELEVATION" => {
                if rest.is_empty() {
                    self.log.push(format!(
                        "Elevation is {:.4}. ELEV z sets it.",
                        self.elevation
                    ));
                } else if let Some(z) = rest.parse::<f64>().ok().filter(|z| z.is_finite()) {
                    self.elevation = z;
                    self.log.push(format!(
                        "Elevation {z:.4}: clicks in the 3D view and solid points use Z = {z:.4}."
                    ));
                } else {
                    self.log
                        .push("ELEV needs a number, like ELEV 2.5.".to_string());
                }
                true
            }
            "PLAN"
                if matches!(
                    rest.to_ascii_uppercase().as_str(),
                    "C" | "CURRENT" | "U" | "UCS"
                ) =>
            {
                self.plan_ucs();
                true
            }
            "PLAN" => {
                self.exit_3d();
                self.log.push("Plan view.".to_string());
                true
            }
            "VIEW3D" => {
                if rest.is_empty() || !self.enter_3d(rest) {
                    self.log.push(
                        "VIEW3D name: TOP, BOTTOM, FRONT, BACK, LEFT, RIGHT, SW, SE, NE or NW."
                            .to_string(),
                    );
                }
                true
            }
            "VSCURRENT" | "SHADEMODE" | "VISUALSTYLES" | "HIDE" | "SHADE" => {
                let arg = match first.to_ascii_uppercase().as_str() {
                    "HIDE" => "HIDDEN",
                    "SHADE" => "SHADED",
                    _ => rest,
                };
                match VisualStyle::parse(arg) {
                    Some(style) => {
                        let v = self.view3.get_or_insert_with(View3::default);
                        v.style = style;
                        self.log.push(format!("Visual style: {}.", style.label()));
                    }
                    None => self.log.push(
                        "VSCURRENT name: WIREFRAME, HIDDEN or SHADED (the 3D view shows it)."
                            .to_string(),
                    ),
                }
                true
            }
            "PERSPECTIVE" | "3DPERSP" => {
                let v = self.view3.get_or_insert_with(View3::default);
                v.perspective = !v.perspective;
                let word = if v.perspective {
                    "Perspective"
                } else {
                    "Parallel"
                };
                self.log.push(format!("{word} projection."));
                true
            }
            _ => false,
        }
    }

    /// Draws and handles the 3D view in `rect`. Returns no click: points cannot be entered here.
    pub(crate) fn draw_model3(
        &mut self,
        ui: &mut egui::Ui,
        response: &egui::Response,
        painter: egui::Painter,
        rect: Rect,
    ) -> Option<[f64; 2]> {
        let mut v = self.view3?;
        self.viewport_rect = Some(rect);
        let (w, h) = (f64::from(rect.width()), f64::from(rect.height()));
        let shift = ui.input(|i| i.modifiers.shift);
        let d = response.drag_delta();
        let (dx, dy) = (f64::from(d.x), f64::from(d.y));
        // Primary drag, or Shift with the middle button, orbits. The middle button pans.
        let ctrl = ui.input(|i| i.modifiers.command);
        let win_id = response.id.with("win3");
        if ctrl && response.drag_started_by(egui::PointerButton::Primary) {
            if let Some(p) = response.interact_pointer_pos() {
                ui.data_mut(|m| m.insert_temp(win_id, p));
            }
        }
        let win_start: Option<egui::Pos2> = ui.data(|m| m.get_temp(win_id));
        if let (Some(a), Some(b)) = (win_start, response.interact_pointer_pos()) {
            if response.dragged_by(egui::PointerButton::Primary) {
                let crossing = b.x < a.x;
                let col = if crossing {
                    Color32::from_rgb(110, 220, 130)
                } else {
                    Color32::from_rgb(110, 170, 255)
                };
                let r = Rect::from_two_pos(a, b);
                painter.rect_filled(r, 0.0, col.gamma_multiply(0.15));
                painter.rect_stroke(r, 0.0, Stroke::new(1.0_f32, col), egui::StrokeKind::Middle);
            }
        }
        if response.drag_stopped() {
            if let (Some(a), Some(b)) = (win_start, response.interact_pointer_pos()) {
                let o = rect.min;
                self.select_window3(
                    &v,
                    [f64::from(a.x - o.x), f64::from(a.y - o.y)],
                    [f64::from(b.x - o.x), f64::from(b.y - o.y)],
                    (w, h),
                    shift,
                );
            }
            ui.data_mut(|m| m.remove::<egui::Pos2>(win_id));
        }
        if response.dragged_by(egui::PointerButton::Middle) && !shift {
            v.pan_by_pixels(dx, dy, h);
        } else if win_start.is_some() {
            // Ctrl-drag draws a selection window instead of orbiting.
        } else if response.dragged_by(egui::PointerButton::Primary)
            || (shift && response.dragged_by(egui::PointerButton::Middle))
        {
            v.orbit_by_pixels(dx, dy);
        }
        if response.hovered() {
            let s = ui.input(|i| i.smooth_scroll_delta.y);
            if s != 0.0 {
                v.zoom((1.0 + f64::from(s) * 0.002).clamp(0.5, 2.0));
            }
            if ui.input(|i| i.pointer.button_double_clicked(egui::PointerButton::Middle)) {
                self.fit_3d(&mut v);
            }
        }

        // Navigation widgets.
        if self.shell.cad.show_navbar {
            match cad::nav_bar(ui, rect, &mut self.shell) {
                NavAction::ZoomExtents => self.fit_3d(&mut v),
                NavAction::ZoomIn => v.zoom(1.5),
                NavAction::ZoomOut => v.zoom(1.0 / 1.5),
                NavAction::None => {}
            }
        }
        if self.shell.cad.show_navcube {
            let twist = (-(v.yaw + std::f64::consts::FRAC_PI_2))
                .to_degrees()
                .rem_euclid(360.0);
            match mcad_ui::nav::view_cube(ui, rect, twist) {
                CubeAction::None => {}
                CubeAction::Home => {
                    self.exit_3d();
                    return None;
                }
                CubeAction::Needs3d(name) => {
                    v.set_preset(name);
                }
                CubeAction::TwistTo(t) => v.yaw = -std::f64::consts::FRAC_PI_2 - t.to_radians(),
                CubeAction::TwistBy(t) => v.yaw -= t.to_radians(),
            }
        }
        self.view3 = Some(v);

        // Paint.
        painter.rect_filled(rect, 0.0, cad::VIEWPORT);
        if v.style != VisualStyle::Wireframe {
            self.paint_solids(ui, &painter, rect, &v);
        }
        let origin = rect.min;
        let ink = INK;
        let selected = self.selected_handles();
        if let Some(doc) = self.session.document() {
            for o in doc.db.objects() {
                let ObjectKind::Entity {
                    geometry,
                    layer,
                    extra,
                } = &o.kind
                else {
                    continue;
                };
                if !self.layer_visible(layer) {
                    continue;
                }
                let (color, width, _) = self.entity_style(layer, extra, ink);
                let is_sel = selected.contains(&o.handle);
                let stroke = if is_sel {
                    Stroke::new(width + 1.0, Color32::from_rgb(70, 150, 255))
                } else {
                    Stroke::new(width, color)
                };
                // Shaded and hidden-line views draw solids as a picture, above (a selected one
                // also shows its edges).
                if v.style != VisualStyle::Wireframe
                    && matches!(geometry, Entity::Solid3(_))
                    && !is_sel
                {
                    continue;
                }
                for line in view3::wire_polylines_in(geometry, extra) {
                    for run in view3::project_polyline(&v, &line, w, h) {
                        let pts: Vec<egui::Pos2> = run
                            .iter()
                            .map(|p| pos2(origin.x + p[0] as f32, origin.y + p[1] as f32))
                            .collect();
                        match pts.as_slice() {
                            [] => {}
                            [p] => {
                                painter.line_segment(
                                    [*p - vec2(3.0, 0.0), *p + vec2(3.0, 0.0)],
                                    stroke,
                                );
                                painter.line_segment(
                                    [*p - vec2(0.0, 3.0), *p + vec2(0.0, 3.0)],
                                    stroke,
                                );
                            }
                            _ => {
                                painter.add(Shape::line(pts, stroke));
                            }
                        }
                    }
                }
            }
        }
        self.draw_triad(&painter, rect, &v);
        self.draw_ucs_axes(&painter, rect, &v);
        painter.text(
            rect.min + vec2(12.0, 10.0),
            Align2::LEFT_TOP,
            format!(
                "[{}] [{}]",
                v.style.label(),
                if v.perspective {
                    "Perspective"
                } else {
                    "Parallel"
                }
            ),
            FontId::proportional(12.0),
            Color32::from_rgb(190, 198, 210),
        );
        // A click while a command waits for a point gives the point on the ground plane (Z = 0)
        // under the cursor (Z = ELEV). Without a command the click does nothing (drag orbits).
        let busy = self.session.active_command().is_some()
            || (self.pending.is_some() && !self.pending_selecting());
        let wants_face =
            matches!(&self.pending, Some(crate::Pending::Solid(op)) if op.wants_face());
        if wants_face && response.clicked() {
            if let Some(p) = response.interact_pointer_pos() {
                let (w, h) = (f64::from(rect.width()), f64::from(rect.height()));
                let (px, py) = (f64::from(p.x - rect.min.x), f64::from(p.y - rect.min.y));
                match self.pick_face3(&v, px, py, w, h) {
                    Some((solid, tri)) => self.presspull_face(solid, tri),
                    None => self.log.push("No solid face there. Click one.".to_string()),
                }
            }
        } else if !busy && response.clicked() {
            if let Some(p) = response.interact_pointer_pos() {
                let (w, h) = (f64::from(rect.width()), f64::from(rect.height()));
                let (px, py) = (f64::from(p.x - rect.min.x), f64::from(p.y - rect.min.y));
                let hit = self.pick3(&v, px, py, w, h);
                let mut set = if shift {
                    self.selected_handles()
                } else {
                    Vec::new()
                };
                if let Some(h) = hit {
                    if let Some(i) = set.iter().position(|x| *x == h) {
                        if shift {
                            set.remove(i);
                        }
                    } else {
                        set.push(h);
                    }
                }
                self.set_selected(set);
            }
        }
        if busy && response.hovered() {
            let (w, h) = (f64::from(rect.width()), f64::from(rect.height()));
            if let Some(hover) = response.hover_pos() {
                let (px, py) = (
                    f64::from(hover.x - rect.min.x),
                    f64::from(hover.y - rect.min.y),
                );
                let snap = self.snap3(&v, px, py, w, h);
                if let Some((q, kind)) = snap {
                    if let Some(s) = v.camera().project(q, w, h) {
                        let c = pos2(rect.min.x + s.x as f32, rect.min.y + s.y as f32);
                        let r = Rect::from_center_size(c, vec2(10.0, 10.0));
                        painter.rect_stroke(
                            r,
                            0.0,
                            Stroke::new(1.5_f32, Color32::from_rgb(255, 220, 60)),
                            egui::StrokeKind::Middle,
                        );
                        painter.text(
                            c + vec2(10.0, -12.0),
                            Align2::LEFT_BOTTOM,
                            kind,
                            FontId::proportional(11.0),
                            Color32::from_rgb(255, 220, 60),
                        );
                    }
                }
                if response.clicked() {
                    self.click_z = None;
                    // The point goes to the command in UCS coordinates.
                    let world = match snap {
                        Some((q, _)) => Some(q),
                        None => {
                            let u = self.ucs;
                            let o = u.to_world([0.0, 0.0, self.elevation]);
                            v.camera().point_on_plane(px, py, w, h, o, u.z)
                        }
                    };
                    return world.map(|q| {
                        let l = self.ucs.to_local(q);
                        self.click_z = Some(l[2]);
                        [l[0], l[1]]
                    });
                }
            }
        }
        None
    }

    /// The UCS icon at its origin: X red, Y green, Z blue. Not drawn for the world system.
    fn draw_ucs_axes(&self, painter: &egui::Painter, rect: Rect, v: &View3) {
        if self.ucs.is_world() {
            return;
        }
        let (w, h) = (f64::from(rect.width()), f64::from(rect.height()));
        let cam = v.camera();
        let len = v.size * 0.12;
        let u = self.ucs;
        let Some(o) = cam.project(u.origin, w, h) else {
            return;
        };
        let at = |s: mcad_render::view3::ScreenPoint| {
            pos2(rect.min.x + s.x as f32, rect.min.y + s.y as f32)
        };
        for (axis, color, name) in [
            (u.x, Color32::from_rgb(230, 70, 70), "X"),
            (u.y, Color32::from_rgb(80, 200, 90), "Y"),
            (u.z, Color32::from_rgb(90, 140, 240), "Z"),
        ] {
            let tip = [
                u.origin[0] + axis[0] * len,
                u.origin[1] + axis[1] * len,
                u.origin[2] + axis[2] * len,
            ];
            if let Some(t) = cam.project(tip, w, h) {
                painter.line_segment([at(o), at(t)], Stroke::new(2.0_f32, color));
                painter.text(
                    at(t),
                    Align2::LEFT_BOTTOM,
                    name,
                    FontId::proportional(11.0),
                    color,
                );
            }
        }
    }

    /// The solid and triangle under pixel (`px`, `py`): the nearest one the view ray hits.
    pub(crate) fn pick_face3(
        &self,
        v: &View3,
        px: f64,
        py: f64,
        w: f64,
        h: f64,
    ) -> Option<(Handle, usize)> {
        let doc = self.session.document()?;
        let (ro, rd) = v.camera().ray(px, py, w, h);
        let mut best: Option<(f64, Handle, usize)> = None;
        for o in doc.db.objects() {
            let ObjectKind::Entity {
                geometry: Entity::Solid3(s),
                layer,
                ..
            } = &o.kind
            else {
                continue;
            };
            if !self.layer_visible(layer) {
                continue;
            }
            for (i, t) in s.triangles.iter().enumerate() {
                if let Some(tt) = ray_triangle(ro, rd, t) {
                    if best.is_none_or(|(d, _, _)| tt < d) {
                        best = Some((tt, o.handle, i));
                    }
                }
            }
        }
        best.map(|(_, h, i)| (h, i))
    }

    /// The object under pixel (`px`, `py`) of the 3D view. A line, curve or point within a few
    /// pixels wins; then the nearest solid face the cursor ray hits; then a solid's edge within
    /// a few pixels.
    /// Selects what a window drawn in the 3D view takes, corners in viewport pixels. Dragging
    /// left to right takes only objects whose every point is inside; right to left takes any
    /// object that touches the window. `add` keeps the current selection. A drag too small to
    /// be a window does nothing.
    pub(crate) fn select_window3(
        &mut self,
        v: &View3,
        a: [f64; 2],
        b: [f64; 2],
        (w, h): (f64, f64),
        add: bool,
    ) {
        if (a[0] - b[0]).abs() < 3.0 && (a[1] - b[1]).abs() < 3.0 {
            return;
        }
        let crossing = b[0] < a[0];
        let (x0, x1) = (a[0].min(b[0]), a[0].max(b[0]));
        let (y0, y1) = (a[1].min(b[1]), a[1].max(b[1]));
        let inside = |p: [f64; 2]| p[0] >= x0 && p[0] <= x1 && p[1] >= y0 && p[1] <= y1;
        let cam = v.camera();
        let mut hits: Vec<Handle> = Vec::new();
        if let Some(doc) = self.session.document() {
            for o in doc.db.objects() {
                let ObjectKind::Entity {
                    geometry,
                    layer,
                    extra,
                } = &o.kind
                else {
                    continue;
                };
                if !self.layer_visible(layer) {
                    continue;
                }
                let mut any_in = false;
                let mut all_in = true;
                let mut seen = false;
                for line in view3::wire_polylines_in(geometry, extra) {
                    let pts: Vec<Option<[f64; 2]>> = line
                        .iter()
                        .map(|p| cam.project(*p, w, h).map(|s| [s.x, s.y]))
                        .collect();
                    for p in &pts {
                        seen = true;
                        match p {
                            Some(p) if inside(*p) => any_in = true,
                            _ => all_in = false,
                        }
                    }
                    for s in pts.windows(2) {
                        if let (Some(p), Some(q)) = (s[0], s[1]) {
                            if segment_hits_rect(p, q, (x0, y0, x1, y1)) {
                                any_in = true;
                            }
                        }
                    }
                }
                if seen && (if crossing { any_in } else { all_in }) {
                    hits.push(o.handle);
                }
            }
        }
        let mut set = if add {
            self.selected_handles()
        } else {
            Vec::new()
        };
        for hnd in hits {
            if !set.contains(&hnd) {
                set.push(hnd);
            }
        }
        self.set_selected(set);
    }

    pub(crate) fn pick3(&self, v: &View3, px: f64, py: f64, w: f64, h: f64) -> Option<Handle> {
        let doc = self.session.document()?;
        let cam = v.camera();
        let (ro, rd) = cam.ray(px, py, w, h);
        let mut wire: Option<(f64, Handle)> = None;
        let mut face: Option<(f64, Handle)> = None;
        let mut edge: Option<(f64, Handle)> = None;
        for o in doc.db.objects() {
            let ObjectKind::Entity {
                geometry,
                layer,
                extra,
            } = &o.kind
            else {
                continue;
            };
            if !self.layer_visible(layer) {
                continue;
            }
            let solid = matches!(geometry, Entity::Solid3(_));
            let mut best = f64::MAX;
            for line in view3::wire_polylines_in(geometry, extra) {
                let pts: Vec<_> = line.iter().filter_map(|p| cam.project(*p, w, h)).collect();
                if pts.len() == 1 {
                    best = best.min((pts[0].x - px).hypot(pts[0].y - py));
                }
                for s in pts.windows(2) {
                    best = best.min(dist_to_segment(px, py, [s[0].x, s[0].y], [s[1].x, s[1].y]));
                }
            }
            let slot = if solid { &mut edge } else { &mut wire };
            let limit = if solid { 6.0 } else { PICK_PX };
            if best <= limit && slot.is_none_or(|(d, _)| best < d) {
                *slot = Some((best, o.handle));
            }
            if let Entity::Solid3(s) = geometry {
                for t in s.triangles.iter() {
                    if let Some(tt) = ray_triangle(ro, rd, t) {
                        if face.is_none_or(|(d, _)| tt < d) {
                            face = Some((tt, o.handle));
                        }
                    }
                }
            }
        }
        wire.or(face).or(edge).map(|(_, h)| h)
    }

    /// The object snap under pixel (`px`, `py`) of the 3D view: an endpoint or midpoint of the
    /// wireframe within a few pixels, with its name. `None` when snapping is off or nothing is
    /// near. The nearest on screen wins; ties go to endpoints.
    pub(crate) fn snap3(
        &self,
        v: &View3,
        px: f64,
        py: f64,
        w: f64,
        h: f64,
    ) -> Option<([f64; 3], &'static str)> {
        if !self.shell.cad.osnap {
            return None;
        }
        let doc = self.session.document()?;
        let cam = v.camera();
        let mut best: Option<(f64, [f64; 3], &'static str)> = None;
        let mut offer = |q: [f64; 3], name: &'static str| {
            if let Some(s) = cam.project(q, w, h) {
                let d = ((s.x - px).powi(2) + (s.y - py).powi(2)).sqrt();
                if d <= SNAP_PX && best.is_none_or(|(bd, _, _)| d < bd - 1e-9) {
                    best = Some((d, q, name));
                }
            }
        };
        for o in doc.db.objects() {
            let ObjectKind::Entity {
                geometry,
                layer,
                extra,
            } = &o.kind
            else {
                continue;
            };
            if !self.layer_visible(layer) {
                continue;
            }
            for line in view3::wire_polylines_in(geometry, extra) {
                if let (Some(a), Some(b)) = (line.first(), line.last()) {
                    offer(*a, "Endpoint");
                    offer(*b, "Endpoint");
                    if line.len() == 2 {
                        offer(
                            [
                                (a[0] + b[0]) / 2.0,
                                (a[1] + b[1]) / 2.0,
                                (a[2] + b[2]) / 2.0,
                            ],
                            "Midpoint",
                        );
                    }
                }
            }
        }
        best.map(|(_, q, n)| (q, n))
    }

    /// The triangles and wireframe edges of the solids on visible layers, and a fingerprint of
    /// which solids they are.
    fn solid_geometry(&self) -> SolidGeometry {
        use std::hash::{Hash, Hasher};
        let mut tris = Vec::new();
        let mut edges = Vec::new();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        if let Some(doc) = self.session.document() {
            for o in doc.db.objects() {
                let ObjectKind::Entity {
                    geometry: Entity::Solid3(s),
                    layer,
                    ..
                } = &o.kind
                else {
                    continue;
                };
                if !self.layer_visible(layer) {
                    continue;
                }
                tris.extend(s.triangles.iter().copied());
                edges.extend(view3::solid_edges(s));
                (std::sync::Arc::as_ptr(&s.triangles) as usize).hash(&mut hasher);
                s.triangles.len().hash(&mut hasher);
            }
        }
        (tris, edges, hasher.finish())
    }

    /// Draws the solids as a picture made by the software renderer: hidden-line or shaded.
    fn paint_solids(&mut self, ui: &egui::Ui, painter: &egui::Painter, rect: Rect, v: &View3) {
        use mcad_render::mesh_view::{INK as RENDER_INK, Style, WHITE, render_edges};
        use std::hash::{Hash, Hasher};
        let (tris, edges, solids_hash) = self.solid_geometry();
        if tris.is_empty() {
            return;
        }
        // A big viewport is drawn at half size and scaled up, to keep the frame quick.
        let (mut w, mut h) = (
            rect.width().max(1.0) as usize,
            rect.height().max(1.0) as usize,
        );
        if w * h > 1_200_000 {
            w = (w / 2).max(1);
            h = (h / 2).max(1);
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        solids_hash.hash(&mut hasher);
        for x in [
            v.target[0],
            v.target[1],
            v.target[2],
            v.size,
            v.yaw,
            v.pitch,
        ] {
            x.to_bits().hash(&mut hasher);
        }
        (v.perspective, v.style, w, h).hash(&mut hasher);
        let key = hasher.finish();
        if self.view3_tex.as_ref().is_none_or(|(k, _)| *k != key) {
            let style = if v.style == VisualStyle::Shaded {
                Style::Shaded
            } else {
                Style::HiddenLine
            };
            let frame = render_edges(&tris, &edges, &v.camera(), w, h, style);
            // The frame is on white. White becomes see-through, and black ink becomes the
            // drawing's own ink, so the view sits on the dark background.
            let mut rgba = frame.rgba;
            for px in rgba.chunks_exact_mut(4) {
                if px == WHITE {
                    px.copy_from_slice(&[0, 0, 0, 0]);
                } else if px == RENDER_INK {
                    px.copy_from_slice(&[INK.r(), INK.g(), INK.b(), 255]);
                }
            }
            let image = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
            let tex = ui
                .ctx()
                .load_texture("view3-solids", image, egui::TextureOptions::LINEAR);
            self.view3_tex = Some((key, tex));
        }
        if let Some((_, tex)) = &self.view3_tex {
            painter.image(
                tex.id(),
                rect,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
    }

    fn fit_3d(&self, v: &mut View3) {
        if let Some((lo, hi)) = self.bounds3() {
            v.fit(lo, hi);
        }
    }

    /// The box around everything drawn in 3D, object planes included.
    fn bounds3(&self) -> Option<([f64; 3], [f64; 3])> {
        let doc = self.session.document()?;
        view3::bounds_in(doc.db.objects().filter_map(|o| match &o.kind {
            ObjectKind::Entity {
                geometry, extra, ..
            } => Some((geometry, extra.as_slice())),
            _ => None,
        }))
    }

    /// The axis triad at the bottom left, turned with the camera: X red, Y green, Z blue.
    fn draw_triad(&self, painter: &egui::Painter, rect: Rect, v: &View3) {
        let o = pos2(rect.min.x + 54.0, rect.max.y - 54.0);
        let (_, right, up) = v.camera().basis();
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        for (axis, label, color) in [
            ([1.0, 0.0, 0.0], "X", Color32::from_rgb(235, 70, 70)),
            ([0.0, 1.0, 0.0], "Y", Color32::from_rgb(80, 210, 90)),
            ([0.0, 0.0, 1.0], "Z", Color32::from_rgb(90, 140, 255)),
        ] {
            let end = o + vec2(
                (dot(axis, right) * 36.0) as f32,
                (-dot(axis, up) * 36.0) as f32,
            );
            painter.line_segment([o, end], Stroke::new(1.8_f32, color));
            painter.text(
                o + (end - o) * 1.25,
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(12.0),
                color,
            );
        }
    }
}
