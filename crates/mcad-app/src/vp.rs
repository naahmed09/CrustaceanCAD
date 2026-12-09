//! The drawing area: grid, entities, selection (window and crossing), grips, object snap,
//! ortho, the cross-hair cursor with its pick box, the UCS icon and the widgets drawn over it.

use super::{App, GRIP_RADIUS_PX, PICK_RADIUS_PX, Pending, draw_entity, pick, to_screen, to_world};
use egui::{Align2, Color32, FontId, Pos2, Rect, Shape, Stroke, pos2, vec2};
use mcad_db::{Entity, Handle, ObjectKind};
use mcad_ui::cad::{self, NavAction};

/// Kinds of object snap, with the marker each one draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SnapKind {
    Endpoint,
    Midpoint,
    Center,
    Quadrant,
    Intersection,
    Perpendicular,
    Tangent,
    Nearest,
}

impl SnapKind {
    /// The kind a typed override such as `PER` or `END` asks for.
    pub(crate) fn from_code(code: &str) -> Option<Self> {
        Some(match code {
            "END" | "ENDP" | "ENDPOINT" => Self::Endpoint,
            "MID" | "MIDPOINT" => Self::Midpoint,
            "CEN" | "CENTER" => Self::Center,
            "QUA" | "QUADRANT" => Self::Quadrant,
            "INT" | "INTERSECTION" => Self::Intersection,
            "PER" | "PERPENDICULAR" => Self::Perpendicular,
            "TAN" | "TANGENT" => Self::Tangent,
            "NEA" | "NEAREST" => Self::Nearest,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Self::Endpoint => "Endpoint",
            Self::Midpoint => "Midpoint",
            Self::Center => "Center",
            Self::Quadrant => "Quadrant",
            Self::Intersection => "Intersection",
            Self::Perpendicular => "Perpendicular",
            Self::Tangent => "Tangent",
            Self::Nearest => "Nearest",
        }
    }
}

const SNAP_GREEN: Color32 = Color32::from_rgb(40, 230, 90);
const GRIP_COLD: Color32 = Color32::from_rgb(38, 129, 224);
const GRIP_HOVER: Color32 = Color32::from_rgb(255, 150, 30);
const GRIP_HOT: Color32 = Color32::from_rgb(240, 40, 40);
const ENTITY: Color32 = Color32::from_rgb(236, 239, 243);

fn osnap_points(e: &Entity) -> Vec<([f64; 2], SnapKind)> {
    let mut out = Vec::new();
    match e {
        Entity::Line(l) => {
            out.push(([l.a.x, l.a.y], SnapKind::Endpoint));
            out.push(([l.b.x, l.b.y], SnapKind::Endpoint));
            out.push((
                [(l.a.x + l.b.x) / 2.0, (l.a.y + l.b.y) / 2.0],
                SnapKind::Midpoint,
            ));
        }
        Entity::Circle(c) => {
            out.push(([c.center.x, c.center.y], SnapKind::Center));
            for (dx, dy) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)] {
                out.push((
                    [c.center.x + dx * c.radius, c.center.y + dy * c.radius],
                    SnapKind::Quadrant,
                ));
            }
        }
        Entity::Arc { arc, .. } => {
            out.push(([arc.center.x, arc.center.y], SnapKind::Center));
            let o = pick::outline(e);
            if let (Some(a), Some(b)) = (o.first(), o.last()) {
                out.push((*a, SnapKind::Endpoint));
                out.push((*b, SnapKind::Endpoint));
            }
        }
        Entity::Polyline(pl) => {
            let v: Vec<[f64; 2]> = pl.vertices.iter().map(|v| [v.point.x, v.point.y]).collect();
            for (i, p) in v.iter().enumerate() {
                out.push((*p, SnapKind::Endpoint));
                if let Some(n) = v.get(i + 1) {
                    out.push((
                        [(p[0] + n[0]) / 2.0, (p[1] + n[1]) / 2.0],
                        SnapKind::Midpoint,
                    ));
                }
            }
        }
        other => {
            for g in pick::grips(other) {
                out.push((g, SnapKind::Endpoint));
            }
        }
    }
    out
}

/// True when the segment `a`-`b` touches the rectangle.
fn segment_hits_rect(a: Pos2, b: Pos2, r: Rect) -> bool {
    if r.contains(a) || r.contains(b) {
        return true;
    }
    let (mut t0, mut t1) = (0.0_f32, 1.0_f32);
    let d = b - a;
    for (p, q) in [
        (-d.x, a.x - r.min.x),
        (d.x, r.max.x - a.x),
        (-d.y, a.y - r.min.y),
        (d.y, r.max.y - a.y),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return false;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                if t > t1 {
                    return false;
                }
                t0 = t0.max(t);
            } else {
                if t < t0 {
                    return false;
                }
                t1 = t1.min(t);
            }
        }
    }
    t0 <= t1
}

impl App {
    /// The entities on layers that are shown (on and not frozen).
    pub(crate) fn entities(&self) -> Vec<(Handle, Entity)> {
        self.document()
            .map(|d| {
                d.db.objects()
                    .filter_map(|o| match &o.kind {
                        ObjectKind::Entity {
                            geometry, layer, ..
                        } if self.layer_visible(layer) => Some((o.handle, geometry.clone())),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The shown entities that are not on a locked layer: the ones a selection can take.
    pub(crate) fn selectable_entities(&self) -> Vec<(Handle, Entity)> {
        self.entities()
            .into_iter()
            .filter(|(h, _)| {
                self.props_of_handle(*h)
                    .is_some_and(|p| !self.layer_locked(&p.layer))
            })
            .collect()
    }

    pub(crate) fn entity_of(&self, h: Handle) -> Option<Entity> {
        match &self.document()?.db.get(h)?.kind {
            ObjectKind::Entity { geometry, .. } => Some(geometry.clone()),
            _ => None,
        }
    }

    /// Like `entity_of`, but `None` for an entity whose plane is not parallel to the plan with
    /// its normal up (tilted, or flipped). Edits that work on the plan's 2D coordinates use this,
    /// so they leave such an entity alone instead of changing it with the wrong coordinates. A
    /// plane that is only lifted along Z is fine.
    pub(crate) fn flat_entity_of(&self, h: Handle) -> Option<Entity> {
        let e = self.entity_of(h)?;
        let up = mcad_db::plane::plane_of(&e, &self.extra_of(h)).normal[2];
        (up > 1.0 - 1e-12).then_some(e)
    }

    /// True when what is pending (or nothing) takes a click as picking objects.
    pub(crate) fn pending_selecting(&self) -> bool {
        match &self.pending {
            None
            | Some(super::Pending::Erase | super::Pending::Clip(_) | super::Pending::Edit(_)) => {
                true
            }
            Some(super::Pending::Solid(op)) => !op.wants_point(),
            Some(super::Pending::Modify(op)) => op.stage == super::modify::Stage::Select,
            Some(super::Pending::Edit2(op)) => op.selecting(),
            Some(super::Pending::Tool(op)) => op.selecting(),
            Some(super::Pending::Sweep(op)) => op.selecting(),
            _ => false,
        }
    }

    /// Every selected handle: the selection set plus the single selection, without repeats.
    pub(crate) fn selected_handles(&self) -> Vec<Handle> {
        let mut v = self.selected.clone();
        if let Some(h) = self.selection {
            if !v.contains(&h) {
                v.push(h);
            }
        }
        v
    }

    /// Replaces the selection set.
    pub(crate) fn set_selected(&mut self, v: Vec<Handle>) {
        if v.is_empty() && !self.selected.is_empty() {
            self.prev_selection = self.selected.clone();
        }
        self.selection = v.last().copied();
        self.selected = v;
    }

    /// Selects everything, as Ctrl+A does.
    pub fn select_all(&mut self) {
        let all: Vec<Handle> = self
            .selectable_entities()
            .into_iter()
            .map(|(h, _)| h)
            .collect();
        self.set_selected(all);
    }

    /// Entities picked by a screen rectangle. A window (`crossing` false) takes entities wholly
    /// inside; a crossing takes any entity the rectangle touches.
    fn select_in_rect(&self, rect: Rect, center: Pos2, crossing: bool) -> Vec<Handle> {
        let mut out = Vec::new();
        for (h, e) in self.selectable_entities() {
            let flat = self.document().and_then(|d| match &d.db.get(h)?.kind {
                ObjectKind::Entity { extra, .. } => crate::view3::plan_standin(&e, extra),
                _ => None,
            });
            let e = flat.unwrap_or(e);
            let pts: Vec<Pos2> = match &e {
                Entity::Text { at, .. } => vec![to_screen(&self.view, center, [at.x, at.y])],
                _ => pick::outline(&e)
                    .iter()
                    .map(|p| to_screen(&self.view, center, *p))
                    .collect(),
            };
            if pts.is_empty() {
                continue;
            }
            let hit = if crossing {
                pts.len() == 1 && rect.contains(pts[0])
                    || pts.windows(2).any(|w| segment_hits_rect(w[0], w[1], rect))
            } else {
                pts.iter().all(|p| rect.contains(*p))
            };
            if hit {
                out.push(h);
            }
        }
        out
    }

    /// The object snap under a screen position, if object snap is on and one is close.
    fn osnap_at(&self, center: Pos2, pos: Pos2) -> Option<([f64; 2], SnapKind)> {
        if let Some(kind) = self.snap_override.get() {
            return self.override_snap(kind, center, pos);
        }
        if !self.shell.cad.osnap {
            return None;
        }
        let mut best: Option<(f32, [f64; 2], SnapKind)> = None;
        for (h, e) in self.entities() {
            let flat = self.document().and_then(|d| match &d.db.get(h)?.kind {
                ObjectKind::Entity { extra, .. } => crate::view3::plan_standin(&e, extra),
                _ => None,
            });
            for (p, k) in osnap_points(flat.as_ref().unwrap_or(&e)) {
                let d = to_screen(&self.view, center, p).distance(pos);
                if d <= 11.0 && best.is_none_or(|b| d < b.0) {
                    best = Some((d, p, k));
                }
            }
        }
        if best.is_some() {
            return best.map(|(_, p, k)| (p, k));
        }
        // Intersections are running snaps; perpendicular, tangent and nearest are one-shot
        // overrides (typed PER, TAN, NEA).
        let raw = to_world(&self.view, center, pos);
        let tol = 11.0 / self.view.px_per_unit;
        let ents: Vec<Entity> = self.entities().into_iter().map(|(_, e)| e).collect();
        super::osnap::dynamic_snaps(&ents, raw, self.last_point, tol)
            .into_iter()
            .find(|(_, k)| *k == SnapKind::Intersection)
    }

    /// The snap for a one-shot override: only that kind, with a wider reach, and whether or not
    /// object snap is on.
    fn override_snap(
        &self,
        kind: SnapKind,
        center: Pos2,
        pos: Pos2,
    ) -> Option<([f64; 2], SnapKind)> {
        let raw = to_world(&self.view, center, pos);
        let tol = 24.0 / self.view.px_per_unit;
        let ents: Vec<Entity> = self.entities().into_iter().map(|(_, e)| e).collect();
        let mut best: Option<(f64, [f64; 2])> = None;
        let mut consider = |p: [f64; 2]| {
            let d = (p[0] - raw[0]).hypot(p[1] - raw[1]);
            if d <= tol && best.is_none_or(|b| d < b.0) {
                best = Some((d, p));
            }
        };
        for e in &ents {
            for (p, k) in osnap_points(e) {
                if k == kind {
                    consider(p);
                }
            }
        }
        for (p, k) in super::osnap::dynamic_snaps(&ents, raw, self.last_point, tol) {
            if k == kind {
                consider(p);
            }
        }
        best.map(|(_, p)| (p, kind))
    }

    /// The point a click at `pos` gives: object snap first, then polar or ortho from the last
    /// point, then grid snap.
    pub(crate) fn resolve_point(
        &self,
        center: Pos2,
        pos: Pos2,
        shift: bool,
    ) -> ([f64; 2], Option<SnapKind>) {
        let raw = to_world(&self.view, center, pos);
        if let Some((p, k)) = self.osnap_at(center, pos) {
            return (p, Some(k));
        }
        // Object snap tracking: a point on a line from an acquired snap point.
        if let Some((p, _)) = self.tracked(raw) {
            return (p, None);
        }
        let mut p = raw;
        let a = &self.shell.cad;
        if let Some(from) = self.last_point {
            let (dx, dy) = (p[0] - from[0], p[1] - from[1]);
            let ortho = a.ortho != shift;
            if ortho && a.iso {
                p = super::track::iso_ortho(from, p, a.draft.iso_axes());
            } else if ortho {
                if dx.abs() >= dy.abs() {
                    p = [p[0], from[1]];
                } else {
                    p = [from[0], p[1]];
                }
            } else if a.polar {
                if let Some(q) = super::track::polar_snap(from, p, a.draft.polar_increment, 5.0) {
                    p = q;
                }
            }
        }
        if a.snap {
            let constrained = a.ortho != shift || (a.polar && p != raw);
            match self.last_point {
                // Along an ortho or polar line, snap the distance so the line stays straight.
                Some(from) if constrained => {
                    let (dx, dy) = (p[0] - from[0], p[1] - from[1]);
                    let len = dx.hypot(dy);
                    if len > 0.0 {
                        let s = a.draft.snap_spacing;
                        let k = (len / s).round() * s / len;
                        p = [from[0] + dx * k, from[1] + dy * k];
                    }
                }
                _ => p = self.grid_snap(p),
            }
        }
        (p, None)
    }

    /// Fits the whole drawing in the viewport.
    pub fn zoom_extents(&mut self) {
        let mut min = [f64::MAX; 2];
        let mut max = [f64::MIN; 2];
        // Measure in the turned frame of the view, so a twisted view still fits.
        let twist = self.view.twist;
        let (sin, cos) = twist.to_radians().sin_cos();
        for (_, e) in self.entities() {
            for p in pick::outline(&e) {
                let p = [p[0] * cos - p[1] * sin, p[0] * sin + p[1] * cos];
                min = [min[0].min(p[0]), min[1].min(p[1])];
                max = [max[0].max(p[0]), max[1].max(p[1])];
            }
        }
        if min[0] > max[0] {
            self.view = super::View {
                twist,
                ..super::View::default()
            };
            return;
        }
        let rect = self
            .viewport_rect
            .unwrap_or(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0)));
        let w = (max[0] - min[0]).max(1e-6);
        let h = (max[1] - min[1]).max(1e-6);
        let ppu = (f64::from(rect.width()) / w).min(f64::from(rect.height()) / h) * 0.85;
        let (mx, my) = ((min[0] + max[0]) / 2.0, (min[1] + max[1]) / 2.0);
        self.view = super::View {
            center: [mx * cos + my * sin, -mx * sin + my * cos],
            px_per_unit: ppu.clamp(0.5, 5000.0),
            twist,
        };
    }

    /// Draws the acquired tracking points and the lines the cursor is following.
    fn draw_tracking(&self, painter: &egui::Painter, rect: Rect, center: Pos2, cursor: Pos2) {
        if !(self.shell.cad.otrack && self.shell.cad.osnap) {
            return;
        }
        let col = Color32::from_rgb(120, 230, 150);
        let clip = painter.with_clip_rect(rect);
        for a in &self.track.acquired {
            let s = to_screen(&self.view, center, *a);
            let ms = Stroke::new(1.5_f32, col);
            clip.line_segment([s - vec2(4.0, 0.0), s + vec2(4.0, 0.0)], ms);
            clip.line_segment([s - vec2(0.0, 4.0), s + vec2(0.0, 4.0)], ms);
        }
        let world = to_world(&self.view, center, cursor);
        if let Some((_, guides)) = self.tracked(world) {
            for g in guides {
                let from = to_screen(&self.view, center, g.from);
                let r = g.angle.to_radians();
                let d = vec2(r.cos() as f32, -(r.sin() as f32)) * 4000.0;
                clip.add(Shape::dashed_line(
                    &[from - d, from + d],
                    Stroke::new(1.0_f32, col),
                    2.0,
                    4.0,
                ));
            }
        }
    }

    /// Draws an isometric grid: lines along the two axes of the current plane.
    fn draw_iso_grid(&self, painter: &egui::Painter, rect: Rect, center: Pos2, step: f64) {
        let axes = self.shell.cad.draft.iso_axes();
        let (u, v) = (axes[0].to_radians(), axes[1].to_radians());
        let (ud, vd) = ([u.cos(), u.sin()], [v.cos(), v.sin()]);
        let det = ud[0] * vd[1] - ud[1] * vd[0];
        let ppu = self.view.px_per_unit;
        let (hw, hh) = (
            f64::from(rect.width()) / 2.0 / ppu,
            f64::from(rect.height()) / 2.0 / ppu,
        );
        let c = self.view.center;
        // Range of lattice coordinates covered by the view corners.
        let (mut amin, mut amax, mut bmin, mut bmax) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let (px, py) = (c[0] + sx * hw, c[1] + sy * hh);
            let a = (px * vd[1] - py * vd[0]) / det;
            let b = (ud[0] * py - ud[1] * px) / det;
            amin = amin.min(a);
            amax = amax.max(a);
            bmin = bmin.min(b);
            bmax = bmax.max(b);
        }
        let clip = painter.with_clip_rect(rect);
        let minor = Color32::from_rgb(44, 53, 63);
        let major = Color32::from_rgb(60, 71, 84);
        let far = (hw + hh) * 2.0;
        for (lo, hi, along, other) in [(amin, amax, vd, ud), (bmin, bmax, ud, vd)] {
            let mut i = (lo / step).floor() as i64;
            let mut n = 0;
            while (i as f64) * step <= hi && n < 600 {
                let t = i as f64 * step;
                let o = [other[0] * t, other[1] * t];
                let a = to_screen(
                    &self.view,
                    center,
                    [o[0] - along[0] * far, o[1] - along[1] * far],
                );
                let b = to_screen(
                    &self.view,
                    center,
                    [o[0] + along[0] * far, o[1] + along[1] * far],
                );
                let col = if i % 5 == 0 { major } else { minor };
                clip.line_segment([a, b], Stroke::new(1.0_f32, col));
                i += 1;
                n += 1;
            }
        }
    }

    fn draw_grid(&self, painter: &egui::Painter, rect: Rect, center: Pos2) {
        let ppu = self.view.px_per_unit;
        let mut step = self.shell.cad.draft.grid_spacing.max(1e-6);
        while step * ppu < 9.0 {
            step *= 5.0;
        }
        if self.shell.cad.iso {
            self.draw_iso_grid(painter, rect, center, step);
            return;
        }
        let minor = Color32::from_rgb(44, 53, 63);
        let major = Color32::from_rgb(60, 71, 84);
        // World bounds of the visible area, which may be turned.
        let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for corner in [
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ] {
            let w = to_world(&self.view, center, corner);
            x0 = x0.min(w[0]);
            x1 = x1.max(w[0]);
            y0 = y0.min(w[1]);
            y1 = y1.max(w[1]);
        }
        let turned = self.view.twist != 0.0;
        let mut i = (x0 / step).floor() as i64;
        let mut n = 0;
        while (i as f64) * step <= x1 && n < 600 {
            let col = if i % 5 == 0 { major } else { minor };
            let x = i as f64 * step;
            let line = if turned {
                [
                    to_screen(&self.view, center, [x, y0]),
                    to_screen(&self.view, center, [x, y1]),
                ]
            } else {
                let sx = to_screen(&self.view, center, [x, 0.0]).x.round() + 0.5;
                [pos2(sx, rect.min.y), pos2(sx, rect.max.y)]
            };
            painter.line_segment(line, Stroke::new(1.0_f32, col));
            i += 1;
            n += 1;
        }
        let mut j = (y0 / step).floor() as i64;
        n = 0;
        while (j as f64) * step <= y1 && n < 600 {
            let col = if j % 5 == 0 { major } else { minor };
            let y = j as f64 * step;
            let line = if turned {
                [
                    to_screen(&self.view, center, [x0, y]),
                    to_screen(&self.view, center, [x1, y]),
                ]
            } else {
                let sy = to_screen(&self.view, center, [0.0, y]).y.round() + 0.5;
                [pos2(rect.min.x, sy), pos2(rect.max.x, sy)]
            };
            painter.line_segment(line, Stroke::new(1.0_f32, col));
            j += 1;
            n += 1;
        }
    }

    fn draw_ucs_icon(&self, painter: &egui::Painter, rect: Rect) {
        let o = pos2(rect.min.x + 44.0, rect.max.y - 44.0);
        let red = Color32::from_rgb(235, 70, 70);
        let green = Color32::from_rgb(80, 210, 90);
        let s = Stroke::new(1.6_f32, Color32::from_rgb(225, 228, 235));
        painter.line_segment([o, o + vec2(40.0, 0.0)], Stroke::new(1.6_f32, red));
        painter.line_segment([o, o - vec2(0.0, 40.0)], Stroke::new(1.6_f32, green));
        painter.add(Shape::convex_polygon(
            vec![
                o + vec2(40.0, 0.0),
                o + vec2(32.0, -4.0),
                o + vec2(32.0, 4.0),
            ],
            red,
            Stroke::NONE,
        ));
        painter.add(Shape::convex_polygon(
            vec![
                o - vec2(0.0, 40.0),
                o - vec2(4.0, 32.0),
                o - vec2(-4.0, 32.0),
            ],
            green,
            Stroke::NONE,
        ));
        painter.text(
            o + vec2(48.0, 0.0),
            Align2::CENTER_CENTER,
            "X",
            FontId::proportional(12.0),
            red,
        );
        painter.text(
            o - vec2(0.0, 48.0),
            Align2::CENTER_CENTER,
            "Y",
            FontId::proportional(12.0),
            green,
        );
        painter.rect_stroke(
            Rect::from_min_size(o - vec2(0.0, 8.0), vec2(8.0, 8.0)),
            0.0,
            s,
            egui::StrokeKind::Inside,
        );
    }

    /// Draws the drawing area. Returns the world point of a click, if any.
    pub(crate) fn draw_viewport(&mut self, ui: &mut egui::Ui) -> Option<[f64; 2]> {
        let (response, painter) =
            ui.allocate_painter(ui.available_size(), egui::Sense::click_and_drag());
        let rect = response.rect;
        if self.shell.cad.layout > 0 {
            return self.draw_layout(ui, &response, &painter, rect);
        }
        self.draw_model(ui, &response, painter, rect)
    }

    /// Draws and handles model space in `rect`. On a layout this runs inside an active viewport,
    /// with `self.view` set to that viewport's view and `self.paper.embedded` set to its rectangle.
    pub(crate) fn draw_model(
        &mut self,
        ui: &mut egui::Ui,
        response: &egui::Response,
        painter: egui::Painter,
        rect: Rect,
    ) -> Option<[f64; 2]> {
        if self.view3.is_some() && self.paper.embedded.is_none() {
            return self.draw_model3(ui, response, painter, rect);
        }
        let center = rect.center();
        self.viewport_rect = Some(rect);
        // Inside a layout viewport: drawn as ink on paper, with no grid or navigation widgets,
        // and only pointer input inside the viewport counts.
        let emb = self.paper.embedded;
        let inside = |p: Pos2| emb.is_none_or(|r| r.contains(p));

        let shift = ui.input(|i| i.modifiers.shift);
        self.shift_held = shift;
        // Remember settled views for the wheel's Rewind.
        self.nav.observe(self.view, ui.input(|i| i.time));
        if self.nav.pending() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(450));
        }
        let hover = response.hover_pos().filter(|p| {
            // Not over the navigation widgets on the right edge.
            inside(*p)
                && !(emb.is_none()
                    && self.shell.cad.show_navbar
                    && p.x > rect.max.x - 40.0
                    && (p.y - rect.center().y).abs() < 84.0)
        });
        let pan_tool = self.shell.cad.pan_mode;

        // Wheel zoom about the cursor.
        if let Some(h) = response.hover_pos().filter(|p| inside(*p)) {
            let d = ui.input(|i| i.smooth_scroll_delta.y);
            if d != 0.0 {
                let factor = (1.0 + f64::from(d) * 0.002).clamp(0.5, 2.0);
                self.zoom_about(center, h, factor);
            }
        }
        // Middle-button drag (or the hand tool) pans. A double click of the middle button fits
        // the drawing.
        if (response.dragged_by(egui::PointerButton::Middle) && !shift)
            || (pan_tool && response.dragged_by(egui::PointerButton::Primary))
        {
            self.pan_by(center, response.drag_delta());
        }
        // The wheel, the Orbit tool and Shift with the middle button.
        let orbit_tool = self.shell.cad.orbit_mode;
        let wheel_took = self.navigate(response, rect, response.hover_pos(), orbit_tool, shift);
        let pan_tool = pan_tool || orbit_tool || wheel_took || self.shell.cad.wheel;
        if response.hovered()
            && ui.input(|i| i.pointer.button_double_clicked(egui::PointerButton::Middle))
        {
            self.zoom_extents();
        }

        let selecting = self.pending_selecting();
        let idle =
            self.session.active_command().is_none() && self.shell.armed.is_none() && selecting;
        // A primary drag from a grip moves it; from empty space it draws a selection window.
        if response.drag_started_by(egui::PointerButton::Primary)
            && idle
            && !pan_tool
            && !matches!(self.pending, Some(Pending::Edit(_)))
            && !matches!(&self.pending, Some(Pending::Edit2(op)) if op.stage != super::edit2::Stage::Select)
        {
            if let Some(origin) = ui
                .input(|i| i.pointer.press_origin())
                .filter(|p| inside(*p))
            {
                self.start_grip_drag(center, origin);
                if self.grip_drag.is_none() {
                    self.window_start = Some(origin);
                }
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
            if let (Some(a), Some(b)) = (self.window_start.take(), response.interact_pointer_pos())
            {
                let r = Rect::from_two_pos(a, b);
                let crossing = b.x < a.x;
                let found = self.select_in_rect(r, center, crossing);
                let mut set = if shift {
                    self.selected_handles()
                } else {
                    Vec::new()
                };
                if shift {
                    set.retain(|h| !found.contains(h));
                } else {
                    for h in found {
                        if !set.contains(&h) {
                            set.push(h);
                        }
                    }
                }
                self.log.push(format!("{} found", set.len()));
                self.set_selected(set);
            }
        }
        if response.secondary_clicked() {
            if self.session.active_command().is_some() || self.pending.is_some() {
                self.right_click_enter = true;
            } else if let Some(p) = response.interact_pointer_pos() {
                self.shell.cad.popup = Some("ctx".to_string());
                self.shell.popup_anchor = Some(p);
            }
        }

        // ---- paint ----
        painter.rect_filled(
            rect,
            0.0,
            if emb.is_some() {
                Color32::WHITE
            } else {
                cad::VIEWPORT
            },
        );
        if self.shell.cad.grid && emb.is_none() {
            self.draw_grid(&painter, rect, center);
        }
        let view = self.view;
        let selected = self.selected_handles();
        // Lineweight display is applied per object by `entity_style`. Inside a layout viewport
        // the default ink is dark, to show on paper.
        let lw = 1.2_f32;
        let ink = if emb.is_some() {
            Color32::from_gray(25)
        } else {
            ENTITY
        };
        let pre = Stroke::new(2.4_f32, Color32::from_rgb(190, 225, 255));
        let preview = Stroke::new(1.2_f32, Color32::from_rgb(130, 200, 255));

        let (cursor, snap_kind) = hover.map_or((None, None), |h| {
            if idle {
                (Some(h), None)
            } else {
                let (p, k) = self.resolve_point(center, h, shift);
                (Some(to_screen(&view, center, p)), k)
            }
        });
        // Object snap tracking: hold on a snap point to acquire it.
        let a = &self.shell.cad;
        if a.otrack && a.osnap && !idle {
            let now = ui.input(|i| i.time);
            let at = snap_kind.and(cursor).map(|c| to_world(&view, center, c));
            self.track.hover_snap(at, now);
            if self.track.hover.is_some_and(|(_, t)| t.is_finite()) {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(120));
            }
        } else if !self.track.acquired.is_empty() || self.track.hover.is_some() {
            self.track.acquired.clear();
            self.track.hover = None;
        }
        let hovered_entity = if idle {
            hover.and_then(|h| {
                let w = to_world(&view, center, h);
                self.pick(w, PICK_RADIUS_PX / view.px_per_unit)
            })
        } else {
            None
        };

        // Solid hatches are filled first, so their outlines and the drawing show on top.
        if let Some(doc) = self.session.document() {
            for o in doc.db.objects() {
                let ObjectKind::Annotation(mcad_db::Annotation {
                    layer,
                    shape: mcad_db::AnnotShape::Hatch { loops, pattern, .. },
                }) = &o.kind
                else {
                    continue;
                };
                if pattern.eq_ignore_ascii_case("SOLID") && self.layer_visible(layer) {
                    let color = self.entity_style(layer, &[], ink).0.gamma_multiply(0.6);
                    fill_loops(&painter, &view, center, loops, color);
                }
            }
        }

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
                // An entity in a tilted object plane draws as its projection onto the plan.
                let flat = crate::view3::plan_standin(geometry, extra);
                let geometry = flat.as_ref().unwrap_or(geometry);
                let (color, width, pattern) = self.entity_style(layer, extra, ink);
                // Objects on a locked layer are drawn dimmer.
                let color = if self.layer_locked(layer) {
                    color.gamma_multiply(0.55)
                } else {
                    color
                };
                let stroke = Stroke::new(width, color);
                let is_sel = selected.contains(&o.handle);
                let dragging = self.grip_drag.as_ref().filter(|d| d.handle == o.handle);
                if let Some(d) = dragging {
                    draw_entity(&painter, &view, center, &d.original, stroke, false);
                    if let Some(moved) = pick::move_grip(&d.original, d.grip, d.current) {
                        draw_entity(&painter, &view, center, &moved, preview, false);
                    }
                } else if is_sel {
                    draw_entity(
                        &painter,
                        &view,
                        center,
                        geometry,
                        Stroke::new(
                            lw + 0.4,
                            if emb.is_some() {
                                Color32::from_rgb(20, 90, 200)
                            } else {
                                Color32::from_rgb(235, 245, 255)
                            },
                        ),
                        true,
                    );
                } else if hovered_entity == Some(o.handle) {
                    draw_entity(&painter, &view, center, geometry, pre, false);
                } else {
                    App::draw_patterned(&painter, &view, center, geometry, stroke, pattern);
                }
            }
            // Grips.
            for h in &selected {
                let Some(geometry) = doc.db.get(*h).and_then(|r| match &r.kind {
                    // No grips on entities in a tilted plane yet.
                    ObjectKind::Entity {
                        geometry, extra, ..
                    } if mcad_db::plane::plane_of(geometry, extra).is_world() => Some(geometry),
                    _ => None,
                }) else {
                    continue;
                };
                for (gi, g) in pick::grips(geometry).into_iter().enumerate() {
                    let s = to_screen(&view, center, g);
                    let hot = self
                        .grip_drag
                        .as_ref()
                        .is_some_and(|d| d.handle == *h && d.grip == gi);
                    let hov = hover.is_some_and(|p| p.distance(s) <= GRIP_RADIUS_PX);
                    let col = if hot {
                        GRIP_HOT
                    } else if hov {
                        GRIP_HOVER
                    } else {
                        GRIP_COLD
                    };
                    let r = Rect::from_center_size(s, vec2(7.0, 7.0));
                    painter.rect_filled(r, 0.0, col);
                    painter.rect_stroke(
                        r,
                        0.0,
                        Stroke::new(1.0_f32, Color32::from_rgb(20, 30, 45)),
                        egui::StrokeKind::Outside,
                    );
                }
            }
        }

        // Constraint bars and dimension labels.
        if emb.is_none() {
            self.sync_pick_aperture();
            self.draw_constraints(&painter, center, hover);
        }

        // Ghost of the objects as the running edit would leave them.
        if let Some(xf) = self.modify_preview(self.shell.cad.cursor) {
            let ghost = Stroke::new(1.2_f32, Color32::from_rgb(130, 200, 255));
            for h in &selected {
                if let Some(e) = self.entity_of(*h) {
                    if let Some(g) = super::modify::transform(&e, xf) {
                        draw_entity(&painter, &view, center, &g, ghost, true);
                    }
                }
            }
        }
        if let Some(cur) = cursor {
            let w = to_world(&view, center, cur);
            for g in self
                .edit_preview(w)
                .into_iter()
                .chain(self.edit2_preview(w))
            {
                draw_entity(&painter, &view, center, &g, preview, false);
            }
        }
        if let (Some(Pending::Modify(op)), Some(cur)) = (&self.pending, cursor) {
            if let Some(b) = op.base {
                let f = to_screen(&view, center, b);
                painter.add(Shape::dashed_line(
                    &[f, cur],
                    Stroke::new(1.0_f32, Color32::from_rgb(190, 215, 240)),
                    5.0,
                    4.0,
                ));
            }
        }

        // Live preview of the command in progress: what the next point would add.
        if let Some(cur) = cursor.filter(|_| self.session.active_command().is_some()) {
            let w = to_world(&view, center, cur);
            for g in self.session.preview(mcad_geom::Point2::new(w[0], w[1])) {
                draw_entity(&painter, &view, center, &g, preview, false);
            }
            // The radius of a circle is also shown as a guide line.
            if let (Some(from), "CIRCLE") =
                (self.last_point, self.session.active_command().unwrap_or(""))
            {
                painter.line_segment(
                    [to_screen(&view, center, from), cur],
                    Stroke::new(1.0_f32, Color32::from_rgb(190, 215, 240)),
                );
            }
        }

        // Selection window.
        if let (Some(a), Some(b)) = (self.window_start, response.interact_pointer_pos()) {
            let r = Rect::from_two_pos(a, b);
            if b.x < a.x {
                painter.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(60, 200, 100, 40));
                let c = [
                    r.left_top(),
                    r.right_top(),
                    r.right_bottom(),
                    r.left_bottom(),
                    r.left_top(),
                ];
                painter.extend(Shape::dashed_line(
                    &c,
                    Stroke::new(1.0_f32, Color32::from_rgb(90, 230, 130)),
                    6.0,
                    4.0,
                ));
            } else {
                painter.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(60, 130, 255, 40));
                painter.rect_stroke(
                    r,
                    0.0,
                    Stroke::new(1.0_f32, Color32::from_rgb(110, 170, 255)),
                    egui::StrokeKind::Middle,
                );
            }
        }

        // UCS icon, view label, view cube and navigation bar.
        if emb.is_none() {
            self.draw_ucs_icon(&painter, rect);
        }
        let label_y = rect.min.y + 8.0;
        let mut lx = rect.min.x + 10.0;
        let style_names = [
            "2D Wireframe",
            "Wireframe",
            "Hidden",
            "Realistic",
            "Shaded",
            "Shaded with Edges",
            "Shades of Gray",
            "Sketchy",
            "X-ray",
        ];
        let style = style_names
            .get(self.shell.cad.visual_style)
            .copied()
            .unwrap_or("2D Wireframe");
        for (key, text) in [
            ("vpmenu", "[-]"),
            ("view", "[Top]"),
            ("style", &format!("[{style}]")),
        ]
        .into_iter()
        .filter(|_| emb.is_none())
        {
            let font = FontId::proportional(12.0);
            let w = painter
                .layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE)
                .size()
                .x;
            let r = Rect::from_min_size(pos2(lx, label_y), vec2(w + 4.0, 16.0));
            let resp = ui.interact(r, egui::Id::new(("vplabel", key)), egui::Sense::click());
            painter.text(
                r.min + vec2(2.0, 8.0),
                Align2::LEFT_CENTER,
                text,
                font,
                if resp.hovered() {
                    Color32::WHITE
                } else {
                    Color32::from_rgb(190, 198, 210)
                },
            );
            if resp.clicked() {
                self.shell.cad.popup = Some(format!("vp:{key}"));
                self.shell.popup_anchor = Some(pos2(r.min.x, r.max.y));
            }
            lx += w + 6.0;
        }
        if self.shell.cad.show_navcube && emb.is_none() {
            let action = mcad_ui::nav::view_cube(ui, rect, self.view.twist);
            self.apply_cube(action);
        }
        if self.shell.cad.show_navbar && emb.is_none() {
            match cad::nav_bar(ui, rect, &mut self.shell) {
                NavAction::ZoomExtents => self.zoom_extents(),
                NavAction::ZoomIn => {
                    self.view.px_per_unit = (self.view.px_per_unit * 1.5).min(5000.0)
                }
                NavAction::ZoomOut => {
                    self.view.px_per_unit = (self.view.px_per_unit / 1.5).max(0.5)
                }
                NavAction::None => {}
            }
        }

        // The wheel replaces the cross-hair while it is open.
        let wheel_pointer = response.hover_pos();
        self.draw_wheel(&painter, wheel_pointer);
        let hover = hover.filter(|_| !self.shell.cad.wheel);
        // Cross-hair cursor, pick box, snap marker and dynamic input prompt.
        if let Some(h) = hover {
            ui.ctx().set_cursor_icon(egui::CursorIcon::None);
            let c = cursor.unwrap_or(h);
            self.shell.cad.cursor = to_world(&view, center, c);
            let arm = (rect.width().max(rect.height()) * 0.025).max(14.0);
            let cross = Stroke::new(
                1.0_f32,
                if emb.is_some() {
                    Color32::from_gray(30)
                } else {
                    Color32::from_rgb(245, 247, 250)
                },
            );
            if self.shell.cad.iso {
                // Isometric drafting: the cross-hair follows the axes of the current plane.
                for deg in self.shell.cad.draft.iso_axes() {
                    let r = deg.to_radians();
                    let d = vec2(r.cos() as f32, -(r.sin() as f32)) * arm;
                    painter.line_segment([c - d, c + d], cross);
                }
            } else {
                painter.line_segment([c - vec2(arm, 0.0), c + vec2(arm, 0.0)], cross);
                painter.line_segment([c - vec2(0.0, arm), c + vec2(0.0, arm)], cross);
            }
            self.draw_tracking(&painter, rect, center, c);
            if idle {
                painter.rect_stroke(
                    Rect::from_center_size(c, vec2(10.0, 10.0)),
                    0.0,
                    cross,
                    egui::StrokeKind::Middle,
                );
            }
            if let Some(k) = snap_kind {
                let m = Rect::from_center_size(c, vec2(14.0, 14.0));
                let ms = Stroke::new(2.0_f32, SNAP_GREEN);
                match k {
                    SnapKind::Endpoint => {
                        painter.rect_stroke(m, 0.0, ms, egui::StrokeKind::Middle);
                    }
                    SnapKind::Midpoint => {
                        painter.add(Shape::closed_line(
                            vec![c + vec2(0.0, -8.0), c + vec2(8.0, 6.0), c + vec2(-8.0, 6.0)],
                            ms,
                        ));
                    }
                    SnapKind::Center => {
                        painter.circle_stroke(c, 7.0, ms);
                    }
                    SnapKind::Intersection => {
                        painter.line_segment([c + vec2(-7.0, -7.0), c + vec2(7.0, 7.0)], ms);
                        painter.line_segment([c + vec2(-7.0, 7.0), c + vec2(7.0, -7.0)], ms);
                    }
                    SnapKind::Perpendicular => {
                        painter.line_segment([c + vec2(-7.0, 7.0), c + vec2(-7.0, -7.0)], ms);
                        painter.line_segment([c + vec2(-7.0, 7.0), c + vec2(7.0, 7.0)], ms);
                        painter.line_segment([c + vec2(-7.0, 0.0), c + vec2(0.0, 0.0)], ms);
                        painter.line_segment([c + vec2(0.0, 0.0), c + vec2(0.0, 7.0)], ms);
                    }
                    SnapKind::Tangent => {
                        painter.circle_stroke(c, 6.0, ms);
                        painter.line_segment([c + vec2(-8.0, -7.0), c + vec2(8.0, -7.0)], ms);
                    }
                    SnapKind::Nearest => {
                        painter.add(Shape::closed_line(
                            vec![
                                c + vec2(-7.0, -7.0),
                                c + vec2(7.0, -7.0),
                                c + vec2(-7.0, 7.0),
                                c + vec2(7.0, 7.0),
                            ],
                            ms,
                        ));
                    }
                    SnapKind::Quadrant => {
                        painter.add(Shape::closed_line(
                            vec![
                                c + vec2(0.0, -8.0),
                                c + vec2(8.0, 0.0),
                                c + vec2(0.0, 8.0),
                                c + vec2(-8.0, 0.0),
                            ],
                            ms,
                        ));
                    }
                }
                let t = painter.layout_no_wrap(
                    k.name().to_string(),
                    FontId::proportional(12.0),
                    Color32::from_rgb(20, 30, 20),
                );
                let tr = Rect::from_min_size(c + vec2(14.0, 12.0), t.size() + vec2(10.0, 6.0));
                painter.rect_filled(tr, 2.0, Color32::from_rgb(250, 250, 200));
                painter.rect_stroke(
                    tr,
                    2.0,
                    Stroke::new(1.0_f32, Color32::from_gray(120)),
                    egui::StrokeKind::Inside,
                );
                painter.galley(tr.min + vec2(5.0, 3.0), t, Color32::BLACK);
            }
            if self.shell.cad.dynin && !self.prompt.is_empty() {
                let mut text = self.prompt.clone();
                let world = to_world(&view, center, c);
                if let Some(from) = self.last_point {
                    let (dx, dy) = (world[0] - from[0], world[1] - from[1]);
                    text = format!(
                        "{}\n{:.4} < {:.0}\u{b0}",
                        self.prompt,
                        dx.hypot(dy),
                        dy.atan2(dx).to_degrees().rem_euclid(360.0)
                    );
                }
                let t = painter.layout(
                    text,
                    FontId::proportional(12.0),
                    Color32::from_rgb(235, 238, 242),
                    280.0,
                );
                let tr = Rect::from_min_size(
                    c + vec2(18.0, 20.0 + if snap_kind.is_some() { 22.0 } else { 0.0 }),
                    t.size() + vec2(12.0, 8.0),
                );
                painter.rect_filled(tr, 2.0, Color32::from_rgba_unmultiplied(36, 42, 52, 235));
                painter.rect_stroke(
                    tr,
                    2.0,
                    Stroke::new(1.0_f32, Color32::from_rgb(120, 135, 160)),
                    egui::StrokeKind::Inside,
                );
                painter.galley(tr.min + vec2(6.0, 4.0), t, Color32::WHITE);
            }
        }

        if response.clicked() && !pan_tool {
            return response
                .interact_pointer_pos()
                .filter(|p| inside(*p))
                .map(|p| {
                    if idle {
                        to_world(&self.view, center, p)
                    } else {
                        let (w, _) = self.resolve_point(center, p, shift);
                        self.snap_override.set(None);
                        w
                    }
                });
        }
        None
    }
}

/// Fills the area inside closed polygons (even-odd, so inner loops are holes) one screen row at
/// a time, within the painter's clip rectangle.
fn fill_loops(
    painter: &egui::Painter,
    view: &crate::View,
    center: Pos2,
    loops: &[Vec<mcad_geom::Point2>],
    color: Color32,
) {
    let screen: Vec<Vec<Pos2>> = loops
        .iter()
        .map(|l| {
            l.iter()
                .map(|p| to_screen(view, center, [p.x, p.y]))
                .collect()
        })
        .collect();
    let clip = painter.clip_rect();
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for p in screen.iter().flatten() {
        lo = lo.min(p.y);
        hi = hi.max(p.y);
    }
    if lo > hi {
        return;
    }
    let mut y = lo.max(clip.min.y).floor();
    let end = hi.min(clip.max.y);
    while y < end {
        let probe = y + 0.5;
        let mut xs: Vec<f32> = Vec::new();
        for l in &screen {
            for (i, a) in l.iter().enumerate() {
                let Some(b) = l.get((i + 1) % l.len()) else {
                    continue;
                };
                if (a.y > probe) != (b.y > probe) {
                    xs.push(a.x + (probe - a.y) / (b.y - a.y) * (b.x - a.x));
                }
            }
        }
        xs.sort_by(f32::total_cmp);
        for pair in xs.chunks(2) {
            if let [x0, x1] = pair {
                let r = Rect::from_min_max(pos2(*x0, y), pos2(*x1, y + 1.0));
                painter.rect_filled(r, 0.0, color);
            }
        }
        y += 1.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcad_geom::{LineSeg, Point2};

    fn app_with_two_lines() -> App {
        let mut app = App::new();
        app.add_entity(Entity::Line(LineSeg {
            a: Point2::new(0.0, 0.0),
            b: Point2::new(2.0, 0.0),
        }));
        app.add_entity(Entity::Line(LineSeg {
            a: Point2::new(1.0, -1.0),
            b: Point2::new(6.0, 4.0),
        }));
        app.view = crate::View {
            center: [0.0, 0.0],
            px_per_unit: 20.0,
            twist: 0.0,
        };
        app
    }

    #[test]
    fn window_takes_only_whole_entities_and_crossing_takes_touched_ones() {
        let app = app_with_two_lines();
        let c = pos2(500.0, 300.0);
        // Covers world x -1..3, y -2..1: the first line is inside, the second only crosses.
        let r = Rect::from_two_pos(
            to_screen(&app.view, c, [-1.0, 1.0]),
            to_screen(&app.view, c, [3.0, -2.0]),
        );
        assert_eq!(app.select_in_rect(r, c, false).len(), 1);
        assert_eq!(app.select_in_rect(r, c, true).len(), 2);
    }

    #[test]
    fn erase_with_a_selection_removes_it_and_zoom_extents_fits_the_drawing() {
        let mut app = app_with_two_lines();
        app.select_all();
        assert_eq!(app.selected_handles().len(), 2);
        app.submit("E");
        assert!(app.selected_handles().is_empty());
        assert_eq!(app.entities().len(), 0);
        let mut app = app_with_two_lines();
        app.submit("Z");
        app.submit("E");
        assert!((app.view.center[0] - 3.0).abs() < 1e-9);
    }

    #[test]
    fn osnap_finds_an_endpoint_and_a_midpoint() {
        let app = app_with_two_lines();
        let c = pos2(500.0, 300.0);
        let near_end = to_screen(&app.view, c, [2.0, 0.0]) + vec2(3.0, 2.0);
        assert_eq!(
            app.osnap_at(c, near_end),
            Some(([2.0, 0.0], SnapKind::Endpoint))
        );
        let near_mid = to_screen(&app.view, c, [1.0, 0.0]) + vec2(-2.0, 3.0);
        assert_eq!(
            app.osnap_at(c, near_mid).map(|(_, k)| k),
            Some(SnapKind::Midpoint)
        );
    }

    #[test]
    fn circle_takes_its_radius_from_the_second_click() {
        let mut app = App::new();
        app.submit("C");
        app.click_world([1.0, 1.0]);
        app.click_world([4.0, 5.0]);
        let circles: Vec<_> = app
            .entities()
            .into_iter()
            .filter_map(|(_, e)| match e {
                Entity::Circle(c) => Some(c),
                _ => None,
            })
            .collect();
        assert_eq!(circles.len(), 1);
        assert!((circles[0].radius - 5.0).abs() < 1e-9);
        assert_eq!((circles[0].center.x, circles[0].center.y), (1.0, 1.0));
        assert!(app.session.active_command().is_none());
    }

    #[test]
    fn short_names_run_commands_and_missing_ones_say_so() {
        let mut app = App::new();
        app.submit("L");
        assert_eq!(app.session.active_command(), Some("LINE"));
        app.submit("ESC");
        app.submit("PU");
        assert!(app.log.iter().any(|l| l.contains("unused")));
        assert!(
            app.explain_error("no handler for WIPEOUT")
                .contains("WIPEOUT is not available")
        );
        app.submit("NOSUCHTHING");
        assert!(app.log.iter().any(|l| l.contains("Unknown command")));
    }
}

#[cfg(test)]
mod shots {
    use super::*;
    use egui::{Event, PointerButton};
    use mcad_ui::shell::ShellApp;

    fn mv(x: f32, y: f32) -> Event {
        Event::PointerMoved(pos2(x, y))
    }
    fn btn(x: f32, y: f32, pressed: bool) -> Event {
        Event::PointerButton {
            pos: pos2(x, y),
            button: PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn save(name: &str, img: &mcad_ui::soft::Image) -> Result<(), Box<dyn std::error::Error>> {
        let Ok(dir) = std::env::var("MCAD_SCREENSHOT_DIR") else {
            return Ok(());
        };
        let file = std::fs::File::create(std::path::Path::new(&dir).join(name))?;
        let mut enc = png::Encoder::new(
            std::io::BufWriter::new(file),
            img.width as u32,
            img.height as u32,
        );
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()?.write_image_data(&img.rgba)?;
        Ok(())
    }

    fn shot(app: &mut App, frames: Vec<Vec<Event>>) -> mcad_ui::soft::Image {
        mcad_ui::soft::screenshot_with_input(
            |ctx| app.ui(ctx),
            1440.0,
            860.0,
            1.0,
            frames,
            [33, 40, 48],
        )
    }

    /// A solid hatch is filled: inside the outline the screen is not the background, a hole stays
    /// empty, and outside is untouched.
    #[test]
    fn a_solid_hatch_fills_its_outline_but_not_its_island() {
        let mut app = App::new();
        for line in [
            "RECTANG", "0,0", "10,10", "CIRCLE", "5,5", "2", "HATCH", "T", "SOLID", "1", "0",
            "1,1", "",
        ] {
            app.submit(line);
        }
        let _ = shot(&mut app, vec![vec![]]);
        let r = app
            .viewport_rect
            .unwrap_or(Rect::from_min_size(pos2(0.0, 0.0), vec2(1440.0, 860.0)));
        let c = r.center();
        let img = shot(&mut app, vec![vec![]]);
        let at = |x: f64, y: f64| {
            let p = to_screen(&app.view, c, [x, y]);
            img.pixel(p.x as usize, p.y as usize)
        };
        let _ = save("solid-hatch.png", &img);
        let bright = |x: f64, y: f64| at(x, y).map_or(0, |p| u32::from(p[0]) + u32::from(p[1]));
        assert!(bright(1.5, 1.5) > 300, "inside the outline");
        assert!(bright(5.0, 5.0) < 200, "the circle is a hole");
        assert!(bright(-5.0, -5.0) < 200, "outside");
    }

    /// Layers: coloured objects, dashed linetypes and heavy lineweights, with the Layer Properties
    /// Manager and the Properties palette open.
    #[test]
    fn layer_windows_draw() -> Result<(), Box<dyn std::error::Error>> {
        let mut app = App::new();
        app.load_sample_drawing();
        app.submit("CLAYER");
        app.submit("Walls");
        app.shell
            .cad
            .props
            .edits
            .push(mcad_ui::layers_ui::UiEdit::SetColor(1));
        app.shell
            .cad
            .props
            .edits
            .push(mcad_ui::layers_ui::UiEdit::SetLinetype(
                "DASHED".to_string(),
            ));
        app.apply_ui_edits();
        app.submit("LINE");
        app.submit("0,0");
        app.submit("10,6");
        app.submit("");
        app.submit("CLAYER");
        app.submit("Hidden");
        app.shell
            .cad
            .props
            .edits
            .push(mcad_ui::layers_ui::UiEdit::SetColor(4));
        app.shell
            .cad
            .props
            .edits
            .push(mcad_ui::layers_ui::UiEdit::SetLinetype(
                "CENTER".to_string(),
            ));
        app.apply_ui_edits();
        app.submit("LINE");
        app.submit("0,6");
        app.submit("10,0");
        app.submit("");
        app.shell.cad.lweight = true;
        app.submit("LAYER");
        app.submit("PROPERTIES");
        let img = shot(&mut app, vec![vec![], vec![], vec![]]);
        assert!(img.count_not([33, 40, 48, 255]) > 20_000);
        save("layers-and-properties.png", &img)?;
        Ok(())
    }

    /// Writes the workspace screenshots when `MCAD_SCREENSHOT_DIR` is set; always checks that each
    /// state draws something.
    #[test]
    fn workspace_states_draw() -> Result<(), Box<dyn std::error::Error>> {
        // Home, with the sample room and the cross-hair over the drawing.
        let mut app = App::new();
        app.load_sample_drawing();
        let img = shot(
            &mut app,
            vec![vec![], vec![mv(700.0, 450.0)], vec![mv(702.0, 452.0)]],
        );
        assert!(img.count_not([33, 40, 48, 255]) > 20_000);
        save("workspace-home.png", &img)?;

        // A LINE in progress: rubber band, snap marker and the prompt beside the cursor.
        let mut app = App::new();
        app.load_sample_drawing();
        app.submit("L");
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(1440.0, 860.0));
        let _ = shot(&mut app, vec![vec![]]);
        let r = app.viewport_rect.unwrap_or(rect);
        let c = r.center();
        let corner = to_screen(&app.view, c, [10.0, 0.0]);
        app.click_world([0.0, 0.0]);
        let img = shot(
            &mut app,
            vec![
                vec![],
                vec![mv(corner.x + 2.0, corner.y + 3.0)],
                vec![mv(corner.x + 3.0, corner.y + 3.0)],
            ],
        );
        save("workspace-line-snap.png", &img)?;

        // A crossing window selecting walls, with grips.
        let mut app = App::new();
        app.load_sample_drawing();
        let _ = shot(&mut app, vec![vec![]]);
        let r = app.viewport_rect.unwrap_or(rect);
        let c = r.center();
        let a = to_screen(&app.view, c, [9.0, 6.0]);
        let b = to_screen(&app.view, c, [11.0, 3.0]);
        let img = shot(
            &mut app,
            vec![
                vec![],
                vec![mv(a.x + 60.0, a.y)],
                vec![btn(a.x + 60.0, a.y, true)],
                vec![mv(a.x + 20.0, a.y + 30.0)],
                vec![mv(b.x - 60.0, b.y + 60.0)],
                vec![btn(b.x - 60.0, b.y + 60.0, false)],
                vec![mv(b.x - 40.0, b.y + 20.0)],
                vec![mv(b.x - 39.0, b.y + 20.0)],
            ],
        );
        save("workspace-crossing-window.png", &img)?;
        let _ = (a, b);

        // Insert tab and the application menu open.
        let mut app = App::new();
        app.load_sample_drawing();
        app.shell.active_tab = 2;
        app.shell.cad.menu_open = true;
        app.shell.cad.menubar = true;
        let img = shot(
            &mut app,
            vec![vec![], vec![], vec![], vec![], vec![], vec![]],
        );
        assert!(img.count_not([33, 40, 48, 255]) > 20_000);
        save("workspace-menu-annotate.png", &img)?;

        // A layout tab.
        let mut app = App::new();
        app.load_sample_drawing();
        app.shell.cad.layout = 1;
        let img = shot(&mut app, vec![vec![], vec![]]);
        save("workspace-layout.png", &img)?;
        Ok(())
    }

    /// The 3D wireframe view: commands switch it on and off, and it draws the sample drawing
    /// and a 3D line. Screenshots are written when `MCAD_SCREENSHOT_DIR` is set.
    #[test]
    fn the_3d_view_draws_and_commands_switch_it() -> Result<(), Box<dyn std::error::Error>> {
        let mut app = App::new();
        app.load_sample_drawing();
        let plan = shot(&mut app, vec![vec![]]);
        assert!(app.view3.is_none());
        app.submit("3DORBIT");
        assert!(app.view3.is_some(), "3DORBIT shows the 3D view");
        let iso = shot(&mut app, vec![vec![], vec![]]);
        assert!(
            iso.count_not([33, 40, 48, 255]) > 5_000,
            "the 3D view draws something"
        );
        assert_ne!(
            plan.count_not([33, 40, 48, 255]),
            iso.count_not([33, 40, 48, 255])
        );
        save("view3-iso.png", &iso)?;

        app.submit("VIEW3D FRONT");
        let v = app.view3.expect("still in 3D");
        assert!(
            (v.pitch).abs() < 1e-12,
            "the front view looks along the ground"
        );
        app.submit("PERSPECTIVE");
        assert!(app.view3.is_some_and(|v| v.perspective));
        let persp = shot(&mut app, vec![vec![], vec![]]);
        save("view3-front-perspective.png", &persp)?;
        app.submit("VIEW3D sideways");
        assert!(app.log.last().is_some_and(|l| l.contains("VIEW3D name")));

        app.submit("PLAN");
        assert!(app.view3.is_none(), "PLAN returns to the plan view");
        Ok(())
    }

    /// Solids made by the primitive commands show in the plan view and the 3D view.
    #[test]
    fn solids_draw_in_plan_and_in_3d() -> Result<(), Box<dyn std::error::Error>> {
        let mut app = App::new();
        for line in [
            "BOX", "0,0", "4,3", "2", "CYLINDER", "8,1.5", "1.5", "3", "SPHERE", "13,1.5,1", "1.5",
            "CONE", "18,1.5", "1.5", "3", "TORUS", "23,1.5", "1.5", "0.5",
        ] {
            app.submit(line);
        }
        assert_eq!(
            app.entities()
                .iter()
                .filter(|(_, e)| matches!(e, Entity::Solid3(_)))
                .count(),
            5
        );
        app.zoom_extents();
        let plan = shot(&mut app, vec![vec![], vec![]]);
        assert!(
            plan.count_not([33, 40, 48, 255]) > 3_000,
            "plan view draws edges"
        );
        save("solids-plan.png", &plan)?;
        app.submit("3DORBIT");
        let iso = shot(&mut app, vec![vec![], vec![]]);
        assert!(iso.count_not([33, 40, 48, 255]) > 3_000);
        save("solids-3d.png", &iso)?;
        Ok(())
    }

    /// The three visual styles show the same solids differently: wireframe, hidden line and
    /// shaded. Screenshots are written when `MCAD_SCREENSHOT_DIR` is set.
    #[test]
    fn visual_styles_draw_solids() -> Result<(), Box<dyn std::error::Error>> {
        let mut app = App::new();
        for line in [
            "BOX", "0,0", "4,3", "2", "CYLINDER", "8,1.5", "1.5", "3", "SPHERE", "13,1.5,1", "1.5",
            "CONE", "18,1.5", "1.5", "3",
        ] {
            app.submit(line);
        }
        app.submit("3DORBIT");
        let bg = [33, 40, 48, 255];
        let wire = shot(&mut app, vec![vec![], vec![]]);
        app.submit("VSCURRENT HIDDEN");
        assert_eq!(
            app.view3.map(|v| v.style),
            Some(crate::view3::VisualStyle::Hidden)
        );
        let hidden = shot(&mut app, vec![vec![], vec![]]);
        app.submit("VSCURRENT SHADED");
        let shaded = shot(&mut app, vec![vec![], vec![]]);
        save("style-wireframe.png", &wire)?;
        save("style-hidden.png", &hidden)?;
        save("style-shaded.png", &shaded)?;
        let (w, h, s) = (
            wire.count_not(bg),
            hidden.count_not(bg),
            shaded.count_not(bg),
        );
        assert!(
            s > h && s > w,
            "shaded fills much more than lines do: {w} {h} {s}"
        );
        assert!(h != w, "hidden line differs from wireframe: {w} {h}");
        app.submit("VSCURRENT nonsense");
        assert!(app.log.last().is_some_and(|l| l.contains("VSCURRENT name")));
        app.submit("HIDE");
        assert_eq!(
            app.view3.map(|v| v.style),
            Some(crate::view3::VisualStyle::Hidden)
        );
        app.submit("SHADE");
        assert_eq!(
            app.view3.map(|v| v.style),
            Some(crate::view3::VisualStyle::Shaded)
        );
        Ok(())
    }

    /// Navigation and isometric states, written when `MCAD_SCREENSHOT_DIR` is set.
    #[test]
    fn navigation_and_isometric_states_draw() -> Result<(), Box<dyn std::error::Error>> {
        // A turned view with the navigation wheel open.
        let mut app = App::new();
        app.load_sample_drawing();
        app.view.twist = 30.0;
        app.shell.cad.wheel = true;
        let img = shot(
            &mut app,
            vec![vec![], vec![mv(700.0, 450.0)], vec![mv(702.0, 452.0)]],
        );
        assert!(img.count_not([33, 40, 48, 255]) > 20_000);
        save("navigation-twisted-wheel.png", &img)?;

        // Isometric drafting: the grid and cross-hair follow the plane while a line is drawn.
        let mut app = App::new();
        app.load_sample_drawing();
        app.shell.cad.iso = true;
        app.shell.cad.snap = true;
        app.submit("L");
        let _ = shot(&mut app, vec![vec![]]);
        app.click_world([0.0, 0.0]);
        let img = shot(
            &mut app,
            vec![vec![], vec![mv(800.0, 400.0)], vec![mv(801.0, 400.0)]],
        );
        save("status-isometric.png", &img)?;
        Ok(())
    }

    /// A layout with two viewports at different scales, one active, written when
    /// `MCAD_SCREENSHOT_DIR` is set.
    #[test]
    fn layout_viewports_draw() -> Result<(), Box<dyn std::error::Error>> {
        let mut app = App::new();
        app.load_sample_drawing();
        app.shell.cad.layout = 1;
        let _ = shot(&mut app, vec![vec![], vec![]]);
        app.submit("MVIEW");
        app.submit("2");
        app.submit("MSPACE");
        let img = shot(
            &mut app,
            vec![vec![], vec![mv(700.0, 420.0)], vec![mv(701.0, 420.0)]],
        );
        assert!(img.count_not([33, 40, 48, 255]) > 20_000);
        save("layout-viewports.png", &img)?;
        Ok(())
    }
}
