//! OFFSET, TRIM, EXTEND, FILLET and EXPLODE, run by the application.
//!
//! Limits: TRIM and EXTEND act on lines, and cut or extend to lines, circles, arcs and the
//! straight parts of polylines. FILLET joins two lines. OFFSET takes lines, circles and arcs.
//! EXPLODE breaks polylines into lines and arcs.

use super::{App, Pending, replace_geometry};
use mcad_db::{Entity, Handle};
use mcad_geom::{Arc2, Circle2, LineSeg, Point2};
use std::f64::consts::TAU;

/// Which edit is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Offset,
    Trim,
    Extend,
    Fillet,
}

impl Kind {
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "OFFSET" => Self::Offset,
            "TRIM" => Self::Trim,
            "EXTEND" => Self::Extend,
            "FILLET" => Self::Fillet,
            _ => return None,
        })
    }
}

/// A running edit and what it has collected so far.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Op {
    pub kind: Kind,
    /// Offset distance, or fillet radius.
    pub value: f64,
    /// Offset: the object chosen, waiting for a side. Fillet: the first line and where it was picked.
    pub first: Option<(Handle, [f64; 2])>,
    /// Offset only: the distance has been entered.
    pub have_value: bool,
}

type P = [f64; 2];

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}
fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn len(a: P) -> f64 {
    a[0].hypot(a[1])
}
fn pt(p: Point2) -> P {
    [p.x, p.y]
}
fn p2(p: P) -> Point2 {
    Point2::new(p[0], p[1])
}

/// Parameters `t` along the infinite line `a`-`b` where it meets `edge`, with the point on the
/// edge's real extent. `t` is 0 at `a` and 1 at `b`.
fn hits(a: P, b: P, edge: &Entity) -> Vec<f64> {
    let d = sub(b, a);
    let mut out = Vec::new();
    let seg = |out: &mut Vec<f64>, p: P, q: P| {
        let e = sub(q, p);
        let den = d[0] * e[1] - d[1] * e[0];
        if den.abs() < 1e-12 {
            return;
        }
        let w = sub(p, a);
        let t = (w[0] * e[1] - w[1] * e[0]) / den;
        let s = (w[0] * d[1] - w[1] * d[0]) / den;
        if (-1e-9..=1.0 + 1e-9).contains(&s) {
            out.push(t);
        }
    };
    let circle = |out: &mut Vec<f64>, c: P, r: f64, range: Option<(f64, f64)>| {
        let f = sub(a, c);
        let qa = dot(d, d);
        let qb = 2.0 * dot(f, d);
        let qc = dot(f, f) - r * r;
        let disc = qb * qb - 4.0 * qa * qc;
        if qa == 0.0 || disc < 0.0 {
            return;
        }
        let sq = disc.sqrt();
        for t in [(-qb - sq) / (2.0 * qa), (-qb + sq) / (2.0 * qa)] {
            let x = [a[0] + t * d[0], a[1] + t * d[1]];
            let ang = (x[1] - c[1]).atan2(x[0] - c[0]);
            let ok = range.is_none_or(|(s, e)| (ang - s).rem_euclid(TAU) <= e - s + 1e-9);
            if ok && !out.iter().any(|u: &f64| (u - t).abs() < 1e-9) {
                out.push(t);
            }
        }
    };
    match edge {
        Entity::Line(l) => seg(&mut out, pt(l.a), pt(l.b)),
        Entity::Circle(c) => circle(&mut out, pt(c.center), c.radius, None),
        Entity::Arc { arc, .. } => circle(
            &mut out,
            pt(arc.center),
            arc.radius,
            Some((arc.start, arc.end)),
        ),
        Entity::Polyline(pl) => {
            let v = &pl.vertices;
            for w in v.windows(2) {
                seg(&mut out, pt(w[0].point), pt(w[1].point));
            }
            if pl.closed && v.len() > 2 {
                seg(&mut out, pt(v[v.len() - 1].point), pt(v[0].point));
            }
        }
        _ => {}
    }
    out
}

fn normalise_arc(start: f64, end: f64) -> (f64, f64) {
    let s = start.rem_euclid(TAU);
    let mut e = end.rem_euclid(TAU);
    if e <= s {
        e += TAU;
    }
    (s, e)
}

impl App {
    fn erase_handle(&mut self, h: Handle) {
        if let Some(doc) = self.session.document_mut() {
            let mut txn = mcad_db::txn::Transaction::new();
            if txn.erase(&mut doc.db, h).is_ok() {
                txn.commit(&mut doc.history);
                doc.record_db_change();
            }
        }
    }

    fn pick_at(&self, point: P) -> Option<(Handle, Entity)> {
        let h = self.pick(point, super::PICK_RADIUS_PX / self.view.px_per_unit)?;
        Some((h, self.entity_of(h)?))
    }

    /// Starts one of the edits.
    pub(crate) fn start_edit(&mut self, kind: Kind) {
        let mut op = Op {
            kind,
            value: if kind == Kind::Fillet {
                self.fillet_radius
            } else {
                0.0
            },
            first: None,
            have_value: false,
        };
        self.prompt = match kind {
            Kind::Offset => {
                op.have_value = false;
                "Specify offset distance:".to_string()
            }
            Kind::Trim => "Select object to trim:".to_string(),
            Kind::Extend => "Select object to extend:".to_string(),
            Kind::Fillet => {
                self.log
                    .push(format!("Current settings: Radius = {}", op.value));
                "Select first object or [Radius]:".to_string()
            }
        };
        self.pending = Some(Pending::Edit(op));
    }

    /// Typed input while an edit runs.
    pub(crate) fn edit_input(&mut self, mut op: Op, text: &str) {
        if text.is_empty() {
            // Enter ends the command.
            self.prompt.clear();
            return;
        }
        match op.kind {
            Kind::Offset if !op.have_value => match text.parse::<f64>().ok().filter(|d| *d > 0.0) {
                Some(d) => {
                    op.value = d;
                    op.have_value = true;
                    self.prompt = "Select object to offset or <exit>:".to_string();
                }
                None => self
                    .log
                    .push("Requires a positive numeric distance.".to_string()),
            },
            Kind::Fillet
                if text.eq_ignore_ascii_case("R") || text.eq_ignore_ascii_case("RADIUS") =>
            {
                self.prompt = "Specify fillet radius:".to_string();
                op.first = None;
                op.have_value = false;
                self.pending = Some(Pending::Edit(op));
                self.fillet_radius_pending = true;
                return;
            }
            Kind::Fillet if self.fillet_radius_pending => {
                match text.parse::<f64>().ok().filter(|d| *d >= 0.0) {
                    Some(r) => {
                        self.fillet_radius = r;
                        op.value = r;
                        self.fillet_radius_pending = false;
                        self.prompt = "Select first object or [Radius]:".to_string();
                    }
                    None => self.log.push("Requires a non-negative radius.".to_string()),
                }
            }
            _ => self
                .log
                .push("Click an object, or press Enter to finish.".to_string()),
        }
        self.pending = Some(Pending::Edit(op));
    }

    /// A click at a world point while an edit runs.
    pub(crate) fn edit_click(&mut self, op: Op, point: P) {
        match op.kind {
            Kind::Offset => self.offset_click(op, point),
            Kind::Trim => {
                self.trim_click(point);
                self.pending = Some(Pending::Edit(op));
            }
            Kind::Extend => {
                self.extend_click(point);
                self.pending = Some(Pending::Edit(op));
            }
            Kind::Fillet => self.fillet_click(op, point),
        }
        self.after_change();
    }

    /// The ghost of the running edit with the cursor at `cursor`: OFFSET shows the copy on the
    /// side the cursor is on, once the object is chosen.
    pub(crate) fn edit_preview(&self, cursor: P) -> Vec<Entity> {
        let Some(Pending::Edit(op)) = &self.pending else {
            return Vec::new();
        };
        match (op.kind, op.first) {
            (Kind::Offset, Some((h, _))) if op.have_value => self
                .local_in_plane_of(h, cursor)
                .and_then(|side| {
                    let e = self.entity_of(h)?;
                    let n = offset_entity(&e, op.value, side)?;
                    let ex = self.extra_of(h);
                    Some(
                        crate::view3::plan_standin(&n, &{
                            let mut ex2 = ex.clone();
                            mcad_db::plane::set_plane(
                                &n,
                                &mut ex2,
                                mcad_db::plane::plane_of(&e, &ex),
                            );
                            ex2
                        })
                        .unwrap_or(n),
                    )
                })
                .into_iter()
                .collect(),
            (Kind::Fillet, Some((h1, c1))) => match self.pick_at(cursor) {
                Some((h2, Entity::Line(_))) if h2 != h1 => self
                    .fillet_result(h1, c1, h2, cursor, op.value)
                    .map(|(a, b, arc)| [Some(a), Some(b), arc])
                    .into_iter()
                    .flatten()
                    .flatten()
                    .collect(),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    fn offset_click(&mut self, mut op: Op, point: P) {
        if !op.have_value {
            self.log
                .push("Enter the offset distance first.".to_string());
            self.pending = Some(Pending::Edit(op));
            return;
        }
        match op.first.take() {
            None => {
                if let Some((h, _)) = self.pick_at(point) {
                    op.first = Some((h, point));
                    self.prompt = "Specify point on side to offset:".to_string();
                }
            }
            Some((h, _)) => {
                if let Some(e) = self.entity_of(h) {
                    let side = self.local_in_plane_of(h, point);
                    match side.and_then(|s| offset_entity(&e, op.value, s)) {
                        // The copy lies in the same plane as the original.
                        Some(n) => {
                            let extra =
                                if mcad_db::plane::plane_of(&e, &self.extra_of(h)).is_world() {
                                    Vec::new()
                                } else {
                                    self.extra_of(h)
                                };
                            self.add_entity_with(n, extra);
                        }
                        None => self
                            .log
                            .push("Offset needs a line, circle or arc.".to_string()),
                    }
                }
                self.prompt = "Select object to offset or <exit>:".to_string();
            }
        }
        self.pending = Some(Pending::Edit(op));
    }

    /// The other entities as TRIM and EXTEND see them: what is drawn on the plan. An entity in a
    /// tilted (or lifted) object plane stands in as its outline dropped onto the plan.
    fn other_entities(&self, skip: Handle) -> Vec<Entity> {
        self.entities()
            .into_iter()
            .filter(|(h, _)| *h != skip)
            .map(|(h, e)| crate::view3::plan_standin(&e, &self.extra_of(h)).unwrap_or(e))
            .collect()
    }

    /// The point `plan` of the plan view as a point in the plane of `h`: the point of that plane
    /// straight above or below it. `None` for a plane that stands on edge in the plan.
    fn local_in_plane_of(&self, h: Handle, plan: P) -> Option<P> {
        let e = self.entity_of(h)?;
        let plane = mcad_db::plane::plane_of(&e, &self.extra_of(h));
        if plane.is_world() {
            return Some(plan);
        }
        let n = plane.normal;
        if n[2].abs() < 1e-6 {
            return None;
        }
        let z = (plane.elevation - n[0] * plan[0] - n[1] * plan[1]) / n[2];
        let l = plane.from_world([plan[0], plan[1], z]);
        Some([l[0], l[1]])
    }

    fn trim_click(&mut self, point: P) {
        let Some((h, Entity::Line(l))) = self.pick_at(point) else {
            self.log.push("Pick a line to trim.".to_string());
            return;
        };
        let (a, b) = (pt(l.a), pt(l.b));
        let d = sub(b, a);
        let dd = dot(d, d);
        if dd == 0.0 {
            return;
        }
        let tc = dot(sub(point, a), d) / dd;
        let mut ts: Vec<f64> = Vec::new();
        for e in self.other_entities(h) {
            ts.extend(
                hits(a, b, &e)
                    .into_iter()
                    .filter(|t| *t > 1e-9 && *t < 1.0 - 1e-9),
            );
        }
        let lo = ts
            .iter()
            .copied()
            .filter(|t| *t < tc)
            .fold(f64::MIN, f64::max);
        let hi = ts
            .iter()
            .copied()
            .filter(|t| *t > tc)
            .fold(f64::MAX, f64::min);
        let at = |t: f64| p2([a[0] + t * d[0], a[1] + t * d[1]]);
        let (has_lo, has_hi) = (lo > f64::MIN, hi < f64::MAX);
        if !has_lo && !has_hi {
            self.log.push("No edge to trim to.".to_string());
            return;
        }
        if has_lo && has_hi {
            if let Some(doc) = self.session.document_mut() {
                replace_geometry(doc, h, Entity::Line(LineSeg { a: l.a, b: at(lo) }));
            }
            self.add_entity(Entity::Line(LineSeg { a: at(hi), b: l.b }));
        } else if has_lo {
            if let Some(doc) = self.session.document_mut() {
                replace_geometry(doc, h, Entity::Line(LineSeg { a: l.a, b: at(lo) }));
            }
        } else if let Some(doc) = self.session.document_mut() {
            replace_geometry(doc, h, Entity::Line(LineSeg { a: at(hi), b: l.b }));
        }
    }

    fn extend_click(&mut self, point: P) {
        let Some((h, Entity::Line(l))) = self.pick_at(point) else {
            self.log.push("Pick a line to extend.".to_string());
            return;
        };
        let (a, b) = (pt(l.a), pt(l.b));
        let d = sub(b, a);
        let dd = dot(d, d);
        if dd == 0.0 {
            return;
        }
        let tc = dot(sub(point, a), d) / dd;
        let toward_end = tc >= 0.5;
        let mut best: Option<f64> = None;
        for e in self.other_entities(h) {
            for t in hits(a, b, &e) {
                let ok = if toward_end {
                    t > 1.0 + 1e-9
                } else {
                    t < -1e-9
                };
                if ok && best.is_none_or(|b| if toward_end { t < b } else { t > b }) {
                    best = Some(t);
                }
            }
        }
        let Some(t) = best else {
            self.log.push("No edge to extend to.".to_string());
            return;
        };
        let np = p2([a[0] + t * d[0], a[1] + t * d[1]]);
        let new = if toward_end {
            LineSeg { a: l.a, b: np }
        } else {
            LineSeg { a: np, b: l.b }
        };
        if let Some(doc) = self.session.document_mut() {
            replace_geometry(doc, h, Entity::Line(new));
        }
    }

    fn fillet_click(&mut self, mut op: Op, point: P) {
        let Some((h, Entity::Line(_))) = self.pick_at(point) else {
            self.log.push("Pick a line.".to_string());
            self.pending = Some(Pending::Edit(op));
            return;
        };
        match op.first.take() {
            None => {
                op.first = Some((h, point));
                self.prompt = "Select second object:".to_string();
                self.pending = Some(Pending::Edit(op));
            }
            Some((h1, p1)) => {
                if h1 == h {
                    self.log.push("Pick a different line.".to_string());
                    op.first = Some((h1, p1));
                    self.pending = Some(Pending::Edit(op));
                    return;
                }
                self.fillet_lines(h1, p1, h, point, op.value);
                self.prompt = "Select first object or [Radius]:".to_string();
                self.pending = Some(Pending::Edit(op));
            }
        }
    }

    /// What FILLET would leave: the two trimmed lines and the arc, if the radius is not zero.
    /// `None` for lines that are parallel or not both lines.
    pub(crate) fn fillet_result(
        &self,
        h1: Handle,
        c1: P,
        h2: Handle,
        c2: P,
        r: f64,
    ) -> Option<(Entity, Entity, Option<Entity>)> {
        let (Some(Entity::Line(l1)), Some(Entity::Line(l2))) =
            (self.entity_of(h1), self.entity_of(h2))
        else {
            return None;
        };
        let (a1, b1, a2, b2) = (pt(l1.a), pt(l1.b), pt(l2.a), pt(l2.b));
        let (d1, d2) = (sub(b1, a1), sub(b2, a2));
        let den = d1[0] * d2[1] - d1[1] * d2[0];
        if den.abs() < 1e-12 {
            return None;
        }
        let w = sub(a2, a1);
        let t = (w[0] * d2[1] - w[1] * d2[0]) / den;
        let corner = [a1[0] + t * d1[0], a1[1] + t * d1[1]];
        // Direction from the corner along each line, toward the side that was picked.
        let toward = |d: P, click: P| {
            let n = len(d);
            let u = [d[0] / n, d[1] / n];
            if dot(sub(click, corner), u) >= 0.0 {
                u
            } else {
                [-u[0], -u[1]]
            }
        };
        let (u1, u2) = (toward(d1, c1), toward(d2, c2));
        let far = |a: P, b: P, u: P| {
            if dot(sub(a, corner), u) >= dot(sub(b, corner), u) {
                a
            } else {
                b
            }
        };
        let (f1, f2) = (far(a1, b1, u1), far(a2, b2, u2));
        let cos_t = dot(u1, u2).clamp(-1.0, 1.0);
        let theta = cos_t.acos();
        let mut arc = None;
        let (n1, n2) = if r > 0.0 && theta > 1e-6 && (std::f64::consts::PI - theta) > 1e-6 {
            let dist = r / (theta / 2.0).tan();
            let tp1 = [corner[0] + u1[0] * dist, corner[1] + u1[1] * dist];
            let tp2 = [corner[0] + u2[0] * dist, corner[1] + u2[1] * dist];
            let bis = [u1[0] + u2[0], u1[1] + u2[1]];
            let bl = len(bis);
            let k = r / (theta / 2.0).sin();
            let centre = [corner[0] + bis[0] / bl * k, corner[1] + bis[1] / bl * k];
            let ang1 = (tp1[1] - centre[1]).atan2(tp1[0] - centre[0]);
            let ang2 = (tp2[1] - centre[1]).atan2(tp2[0] - centre[0]);
            let cross = (tp1[0] - centre[0]) * (tp2[1] - centre[1])
                - (tp1[1] - centre[1]) * (tp2[0] - centre[0]);
            let (s, e) = if cross > 0.0 {
                (ang1, ang2)
            } else {
                (ang2, ang1)
            };
            let (s, e) = normalise_arc(s, e);
            arc = Some(Entity::Arc {
                arc: Arc2 {
                    center: p2(centre),
                    radius: r,
                    start: s,
                    end: e,
                },
                start_deg: s.to_degrees(),
                end_deg: e.to_degrees(),
            });
            (tp1, tp2)
        } else {
            (corner, corner)
        };
        let line = |a: P, b: P| Entity::Line(LineSeg { a: p2(a), b: p2(b) });
        Some((line(f1, n1), line(f2, n2), arc))
    }

    fn fillet_lines(&mut self, h1: Handle, c1: P, h2: Handle, c2: P, r: f64) {
        let Some((n1, n2, arc)) = self.fillet_result(h1, c1, h2, c2, r) else {
            if matches!(
                (self.entity_of(h1), self.entity_of(h2)),
                (Some(Entity::Line(_)), Some(Entity::Line(_)))
            ) {
                self.log.push("The lines are parallel.".to_string());
            }
            return;
        };
        if let Some(arc) = arc {
            self.add_entity(arc);
        }
        if let Some(doc) = self.session.document_mut() {
            replace_geometry(doc, h1, n1);
            replace_geometry(doc, h2, n2);
        }
    }

    /// EXPLODE: breaks each selected polyline into lines and arcs.
    pub(crate) fn explode_selection(&mut self) {
        let items: Vec<(Handle, Entity)> = self
            .selected_handles()
            .into_iter()
            .filter_map(|h| Some((h, self.entity_of(h)?)))
            .collect();
        if items.is_empty() {
            self.log
                .push("Select objects first, then run EXPLODE.".to_string());
            return;
        }
        let mut done = 0;
        for (h, e) in items {
            if let Entity::Polyline(pl) = e {
                let v = &pl.vertices;
                let mut pieces: Vec<Entity> = Vec::new();
                let count = if pl.closed {
                    v.len()
                } else {
                    v.len().saturating_sub(1)
                };
                for i in 0..count {
                    let (p, q) = (v[i], v[(i + 1) % v.len()]);
                    if p.bulge.abs() < 1e-12 {
                        pieces.push(Entity::Line(LineSeg {
                            a: p.point,
                            b: q.point,
                        }));
                    } else {
                        self.log
                            .push("An arc segment was left as a line.".to_string());
                        pieces.push(Entity::Line(LineSeg {
                            a: p.point,
                            b: q.point,
                        }));
                    }
                }
                self.erase_handle(h);
                for n in pieces {
                    self.add_entity(n);
                }
                done += 1;
            }
        }
        self.set_selected(Vec::new());
        self.log.push(format!("{done} object(s) exploded."));
        self.after_change();
    }
}

/// The offset copy of an entity at distance `d`, on the side of `side`.
fn offset_entity(e: &Entity, d: f64, side: P) -> Option<Entity> {
    match e {
        Entity::Line(l) => {
            let (a, b) = (pt(l.a), pt(l.b));
            let dir = sub(b, a);
            let n = len(dir);
            if n == 0.0 {
                return None;
            }
            let mut nrm = [-dir[1] / n, dir[0] / n];
            if dot(sub(side, a), nrm) < 0.0 {
                nrm = [-nrm[0], -nrm[1]];
            }
            Some(Entity::Line(LineSeg {
                a: p2([a[0] + nrm[0] * d, a[1] + nrm[1] * d]),
                b: p2([b[0] + nrm[0] * d, b[1] + nrm[1] * d]),
            }))
        }
        Entity::Circle(c) => {
            let outside = len(sub(side, pt(c.center))) > c.radius;
            let r = if outside { c.radius + d } else { c.radius - d };
            (r > 0.0).then_some(Entity::Circle(Circle2 {
                center: c.center,
                radius: r,
            }))
        }
        Entity::Arc {
            arc,
            start_deg,
            end_deg,
        } => {
            let outside = len(sub(side, pt(arc.center))) > arc.radius;
            let r = if outside {
                arc.radius + d
            } else {
                arc.radius - d
            };
            (r > 0.0).then_some(Entity::Arc {
                arc: Arc2 { radius: r, ..*arc },
                start_deg: *start_deg,
                end_deg: *end_deg,
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(a: [f64; 2], b: [f64; 2]) -> Entity {
        Entity::Line(LineSeg { a: p2(a), b: p2(b) })
    }

    fn lines(app: &App) -> Vec<([f64; 2], [f64; 2])> {
        app.entities()
            .into_iter()
            .filter_map(|(_, e)| match e {
                Entity::Line(l) => Some((pt(l.a), pt(l.b))),
                _ => None,
            })
            .collect()
    }

    fn app() -> App {
        let mut a = App::new();
        a.view = crate::View {
            center: [0.0, 0.0],
            px_per_unit: 20.0,
            twist: 0.0,
        };
        a
    }

    #[test]
    fn offset_a_line_to_the_clicked_side() {
        let mut a = app();
        a.add_entity(line([0.0, 0.0], [4.0, 0.0]));
        a.submit("O");
        a.submit("2");
        a.click_world([2.0, 0.0]);
        a.click_world([2.0, 5.0]);
        assert!(lines(&a).iter().any(|(p, q)| p[1] == 2.0 && q[1] == 2.0));
        a.submit("");
        assert!(a.prompt.is_empty());
    }

    #[test]
    fn offset_previews_the_copy_on_the_cursor_side() {
        let mut a = app();
        a.add_entity(line([0.0, 0.0], [4.0, 0.0]));
        assert!(a.edit_preview([2.0, 5.0]).is_empty());
        a.submit("O");
        a.submit("2");
        a.click_world([2.0, 0.0]);
        let up = a.edit_preview([2.0, 5.0]);
        let down = a.edit_preview([2.0, -5.0]);
        assert!(matches!(up.as_slice(), [Entity::Line(l)] if l.a.y == 2.0));
        assert!(matches!(down.as_slice(), [Entity::Line(l)] if l.a.y == -2.0));
        assert_eq!(lines(&a).len(), 1, "a preview adds nothing");
    }

    #[test]
    fn fillet_previews_the_rounded_corner_over_the_second_line() {
        let mut a = app();
        a.add_entity(line([0.0, 0.0], [5.0, 0.0]));
        a.add_entity(line([5.0, 0.0], [5.0, 5.0]));
        a.submit("F");
        a.submit("R");
        a.submit("1");
        a.click_world([2.0, 0.0]);
        let g = a.edit_preview([5.0, 3.0]);
        assert!(g.iter().any(|e| matches!(e, Entity::Arc { .. })));
        assert_eq!(g.len(), 3);
        assert_eq!(lines(&a).len(), 2, "a preview changes nothing");
    }

    #[test]
    fn trim_removes_the_part_beyond_the_cutting_edge() {
        let mut a = app();
        a.add_entity(line([0.0, 0.0], [6.0, 0.0]));
        a.add_entity(line([3.0, -2.0], [3.0, 2.0]));
        a.submit("TR");
        a.click_world([5.0, 0.0]);
        let found = lines(&a)
            .iter()
            .any(|(p, q)| p[1] == 0.0 && q[1] == 0.0 && (q[0] - 3.0).abs() < 1e-9);
        assert!(found);
    }

    #[test]
    fn extend_reaches_the_boundary() {
        let mut a = app();
        a.add_entity(line([0.0, 0.0], [2.0, 0.0]));
        a.add_entity(line([5.0, -2.0], [5.0, 2.0]));
        a.submit("EX");
        a.click_world([1.9, 0.0]);
        assert!(
            lines(&a)
                .iter()
                .any(|(p, q)| p[1] == 0.0 && (q[0] - 5.0).abs() < 1e-9 && p[0] == 0.0)
        );
    }

    #[test]
    fn fillet_with_zero_radius_makes_a_sharp_corner_and_with_a_radius_adds_an_arc() {
        let mut a = app();
        a.add_entity(line([0.0, 0.0], [3.0, 0.0]));
        a.add_entity(line([5.0, 1.0], [5.0, 4.0]));
        a.submit("F");
        a.click_world([1.0, 0.0]);
        a.click_world([5.0, 3.0]);
        assert!(
            lines(&a)
                .iter()
                .any(|(_, q)| (q[0] - 5.0).abs() < 1e-9 && q[1].abs() < 1e-9)
        );

        let mut a = app();
        a.add_entity(line([0.0, 0.0], [5.0, 0.0]));
        a.add_entity(line([5.0, 0.0], [5.0, 5.0]));
        a.submit("F");
        a.submit("R");
        a.submit("1");
        a.click_world([1.0, 0.0]);
        a.click_world([5.0, 4.0]);
        let arcs = a
            .entities()
            .iter()
            .filter(|(_, e)| matches!(e, Entity::Arc { .. }))
            .count();
        assert_eq!(arcs, 1);
    }

    #[test]
    fn explode_turns_a_polyline_into_lines() {
        let mut a = app();
        a.add_entity(Entity::Polyline(mcad_geom::Polyline2 {
            vertices: vec![
                mcad_geom::Vertex2 {
                    point: p2([0.0, 0.0]),
                    bulge: 0.0,
                },
                mcad_geom::Vertex2 {
                    point: p2([2.0, 0.0]),
                    bulge: 0.0,
                },
                mcad_geom::Vertex2 {
                    point: p2([2.0, 2.0]),
                    bulge: 0.0,
                },
            ],
            closed: false,
        }));
        a.select_all();
        a.submit("X");
        assert_eq!(lines(&a).len(), 2);
    }

    fn tilted_circle(a: &mut App, r: f64) {
        let c = Entity::Circle(Circle2 {
            center: Point2::new(0.0, 0.0),
            radius: r,
        });
        let mut extra = Vec::new();
        let s = std::f64::consts::FRAC_1_SQRT_2;
        mcad_db::plane::set_plane(&c, &mut extra, mcad_db::plane::Plane::new([s, 0.0, s], 0.0));
        a.add_entity_with(c, extra);
    }

    #[test]
    fn trim_uses_a_tilted_circle_as_seen_on_the_plan() {
        let mut a = app();
        tilted_circle(&mut a, 2.0);
        a.add_entity(line([-5.0, 0.0], [5.0, 0.0]));
        a.submit("TR");
        a.click_world([4.0, 0.0]);
        // The circle shows on the plan as an ellipse reaching x = 2 cos 45 degrees.
        let r = 2.0 * std::f64::consts::FRAC_1_SQRT_2;
        assert!(
            lines(&a)
                .iter()
                .any(|(p, q)| p[0] == -5.0 && (q[0] - r).abs() < 1e-3),
            "{:?}",
            lines(&a)
        );
    }

    #[test]
    fn offset_of_a_tilted_circle_stays_in_its_plane() {
        let mut a = app();
        tilted_circle(&mut a, 2.0);
        a.submit("O");
        a.submit("0.5");
        a.click_world([0.0, 2.0]);
        a.click_world([0.1, 0.1]);
        let found: Vec<_> = a
            .entities()
            .into_iter()
            .filter_map(|(h, e)| match e {
                Entity::Circle(c) => Some((c.radius, mcad_db::plane::plane_of(&e, &a.extra_of(h)))),
                _ => None,
            })
            .collect();
        assert_eq!(found.len(), 2, "{:?}", a.log);
        let small = found
            .iter()
            .find(|(r, _)| (*r - 1.5).abs() < 1e-9)
            .expect("1.5");
        assert!(!small.1.is_world());
    }

    #[test]
    fn plan_edits_skip_tilted_entities_but_not_lifted_ones() {
        let mut a = app();
        tilted_circle(&mut a, 2.0);
        let lifted = Entity::Circle(Circle2 {
            center: Point2::new(0.0, 0.0),
            radius: 1.0,
        });
        let mut extra = Vec::new();
        mcad_db::plane::set_plane(
            &lifted,
            &mut extra,
            mcad_db::plane::Plane::new([0.0, 0.0, 1.0], 3.0),
        );
        a.add_entity_with(lifted, extra);
        a.add_entity(line([0.0, 0.0], [1.0, 0.0]));
        let got: Vec<bool> = a
            .entities()
            .into_iter()
            .map(|(h, _)| a.flat_entity_of(h).is_some())
            .collect();
        assert_eq!(got.iter().filter(|b| **b).count(), 2, "{got:?}");
        assert_eq!(got.iter().filter(|b| !**b).count(), 1);
    }
}
