//! The equations behind each constraint. A constraint is satisfied when all its residuals are
//! zero. Residuals are scaled to be dimensionless where that is natural (angles, directions), so
//! one tolerance works for all of them.

use crate::model::{Constraint, Geom, GeomId, Item, PointId, Sketch};

const TINY: f64 = 1e-12;

type V2 = (f64, f64);

struct View<'a> {
    s: &'a Sketch,
    x: &'a [f64],
}

impl View<'_> {
    fn p(&self, id: PointId) -> V2 {
        match self.s.points.get(id.0) {
            Some([i, j]) => (
                self.x.get(*i).copied().unwrap_or(0.0),
                self.x.get(*j).copied().unwrap_or(0.0),
            ),
            None => (0.0, 0.0),
        }
    }

    fn line(&self, g: GeomId) -> Option<(V2, V2)> {
        match self.s.geom(g)? {
            Geom::Line { a, b } => Some((self.p(a), self.p(b))),
            _ => None,
        }
    }

    /// Centre and radius of a circle or arc.
    fn round(&self, g: GeomId) -> Option<(V2, f64)> {
        match self.s.geom(g)? {
            Geom::Circle { center, radius } => {
                Some((self.p(center), self.x.get(radius).copied().unwrap_or(0.0)))
            }
            Geom::Arc { center, start, .. } => {
                let (c, s) = (self.p(center), self.p(start));
                Some((c, (s.0 - c.0).hypot(s.1 - c.1)))
            }
            _ => None,
        }
    }

    /// The tangent direction of a line or arc at one of its end points.
    fn tangent_at(&self, g: GeomId, at: PointId) -> Option<V2> {
        match self.s.geom(g)? {
            Geom::Line { a, b } => {
                let (p, q) = (self.p(a), self.p(b));
                Some((q.0 - p.0, q.1 - p.1))
            }
            Geom::Arc { center, .. } => {
                let (c, p) = (self.p(center), self.p(at));
                Some((-(p.1 - c.1), p.0 - c.0))
            }
            _ => None,
        }
    }
}

fn cross(a: V2, b: V2) -> f64 {
    a.0 * b.1 - a.1 * b.0
}
fn dot(a: V2, b: V2) -> f64 {
    a.0 * b.0 + a.1 * b.1
}
fn sub(a: V2, b: V2) -> V2 {
    (a.0 - b.0, a.1 - b.1)
}
fn len(a: V2) -> f64 {
    a.0.hypot(a.1)
}
fn unit_len(a: V2) -> f64 {
    len(a).max(TINY)
}

/// Signed distance of `p` from the infinite line through `a` and `b`.
fn line_dist(a: V2, b: V2, p: V2) -> f64 {
    let d = sub(b, a);
    cross(d, sub(p, a)) / unit_len(d)
}

fn wrap_rad(a: f64) -> f64 {
    let t = std::f64::consts::TAU;
    let r = a.rem_euclid(t);
    if r > std::f64::consts::PI { r - t } else { r }
}

/// How many residuals a constraint contributes.
#[must_use]
pub fn arity(c: &Constraint) -> usize {
    use Constraint as C;
    match c {
        C::Coincident(..)
        | C::Collinear(..)
        | C::Fixed { .. }
        | C::Concentric(..)
        | C::Symmetric(..) => 2,
        C::Smooth { .. } => 3,
        _ => 1,
    }
}

/// The residuals of one constraint at the variable values `x`, appended to `out`.
pub fn eval(s: &Sketch, c: &Constraint, x: &[f64], out: &mut Vec<f64>) {
    use Constraint as C;
    let v = View { s, x };
    match c {
        C::Coincident(a, b) => {
            let (p, q) = (v.p(*a), v.p(*b));
            out.extend([p.0 - q.0, p.1 - q.1]);
        }
        C::PointOnCurve(p, g) => {
            let pt = v.p(*p);
            if let Some((a, b)) = v.line(*g) {
                out.push(line_dist(a, b, pt));
            } else if let Some((c, r)) = v.round(*g) {
                out.push(len(sub(pt, c)) - r);
            } else {
                out.push(0.0);
            }
        }
        C::Collinear(a, b) => match (v.line(*a), v.line(*b)) {
            (Some((p, q)), Some((r, t))) => {
                out.extend([line_dist(p, q, r), line_dist(p, q, t)]);
            }
            _ => out.extend([0.0, 0.0]),
        },
        C::Parallel(a, b) => out.push(match (v.line(*a), v.line(*b)) {
            (Some((p, q)), Some((r, t))) => {
                let (d1, d2) = (sub(q, p), sub(t, r));
                cross(d1, d2) / (unit_len(d1) * unit_len(d2))
            }
            _ => 0.0,
        }),
        C::Perpendicular(a, b) => out.push(match (v.line(*a), v.line(*b)) {
            (Some((p, q)), Some((r, t))) => {
                let (d1, d2) = (sub(q, p), sub(t, r));
                dot(d1, d2) / (unit_len(d1) * unit_len(d2))
            }
            _ => 0.0,
        }),
        C::Horizontal(g) => out.push(v.line(*g).map_or(0.0, |(a, b)| a.1 - b.1)),
        C::Vertical(g) => out.push(v.line(*g).map_or(0.0, |(a, b)| a.0 - b.0)),
        C::HorizontalPoints(a, b) => out.push(v.p(*a).1 - v.p(*b).1),
        C::VerticalPoints(a, b) => out.push(v.p(*a).0 - v.p(*b).0),
        C::Equal(a, b) => out.push(match (v.line(*a), v.line(*b)) {
            (Some((p, q)), Some((r, t))) => len(sub(q, p)) - len(sub(t, r)),
            _ => match (v.round(*a), v.round(*b)) {
                (Some((_, r1)), Some((_, r2))) => r1 - r2,
                _ => 0.0,
            },
        }),
        C::Fixed { p, x: fx, y: fy } => {
            let q = v.p(*p);
            out.extend([q.0 - fx, q.1 - fy]);
        }
        C::FixedRadius { g, value } => out.push(v.round(*g).map_or(0.0, |(_, r)| r - value)),
        C::Concentric(a, b) => match (v.round(*a), v.round(*b)) {
            (Some((c1, _)), Some((c2, _))) => out.extend([c1.0 - c2.0, c1.1 - c2.1]),
            _ => out.extend([0.0, 0.0]),
        },
        C::Tangent { a, b, kind } => out.push(tangent(&v, *a, *b, kind.k)),
        C::Symmetric(p, q, g) => match v.line(*g) {
            Some((a, b)) => {
                let (pp, qq) = (v.p(*p), v.p(*q));
                let mid = ((pp.0 + qq.0) / 2.0, (pp.1 + qq.1) / 2.0);
                let d = sub(b, a);
                // The midpoint is on the axis, and the chord is perpendicular to it.
                out.push(line_dist(a, b, mid));
                out.push(dot(sub(qq, pp), d) / unit_len(d));
            }
            None => out.extend([0.0, 0.0]),
        },
        C::Smooth { a, pa, b, pb } => {
            let (p, q) = (v.p(*pa), v.p(*pb));
            out.extend([p.0 - q.0, p.1 - q.1]);
            out.push(match (v.tangent_at(*a, *pa), v.tangent_at(*b, *pb)) {
                (Some(d1), Some(d2)) => cross(d1, d2) / (unit_len(d1) * unit_len(d2)),
                _ => 0.0,
            });
        }
        C::Distance(a, b, d) => out.push(len(sub(v.p(*b), v.p(*a))) - d.value),
        C::HorizontalDistance(a, b, d) => out.push(v.p(*b).0 - v.p(*a).0 - d.value),
        C::VerticalDistance(a, b, d) => out.push(v.p(*b).1 - v.p(*a).1 - d.value),
        C::Radius(g, d) => out.push(v.round(*g).map_or(0.0, |(_, r)| r - d.value)),
        C::Diameter(g, d) => out.push(v.round(*g).map_or(0.0, |(_, r)| 2.0 * r - d.value)),
        C::Angle(a, b, d) => out.push(match (v.line(*a), v.line(*b)) {
            (Some((p, q)), Some((r, t))) => {
                let (d1, d2) = (sub(q, p), sub(t, r));
                let ang = cross(d1, d2).atan2(dot(d1, d2));
                wrap_rad(ang - d.value.to_radians())
            }
            _ => 0.0,
        }),
    }
}

fn tangent(v: &View<'_>, a: GeomId, b: GeomId, k: [f64; 2]) -> f64 {
    if let (Some((p, q)), Some((c, r))) = (v.line(a), v.round(b)) {
        return line_dist(p, q, c).abs() - r;
    }
    if let (Some((c, r)), Some((p, q))) = (v.round(a), v.line(b)) {
        return line_dist(p, q, c).abs() - r;
    }
    if let (Some((c1, r1)), Some((c2, r2))) = (v.round(a), v.round(b)) {
        return len(sub(c1, c2)) - (k[0] * r1 + k[1] * r2);
    }
    0.0
}

fn push_point(s: &Sketch, p: PointId, out: &mut Vec<usize>) {
    if let Some([i, j]) = s.points.get(p.0) {
        out.extend([*i, *j]);
    }
}

/// The variable indices of a curve.
fn push_geom(s: &Sketch, g: GeomId, out: &mut Vec<usize>) {
    match s.geom(g) {
        Some(Geom::Point(p)) => push_point(s, p, out),
        Some(Geom::Line { a, b }) => {
            push_point(s, a, out);
            push_point(s, b, out);
        }
        Some(Geom::Circle { center, radius }) => {
            push_point(s, center, out);
            out.push(radius);
        }
        Some(Geom::Arc { center, start, end }) => {
            push_point(s, center, out);
            push_point(s, start, out);
            push_point(s, end, out);
        }
        None => {}
    }
}

/// The variable indices a constraint depends on, sorted and without repeats.
#[must_use]
pub fn vars_of(s: &Sketch, c: &Constraint) -> Vec<usize> {
    let mut out = Vec::new();
    for it in c.items() {
        match it {
            Item::Point(p) => push_point(s, p, &mut out),
            Item::Geom(g) => push_geom(s, g, &mut out),
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// The residual of an arc's own rule: the end is as far from the centre as the start.
pub fn eval_arc_rule(s: &Sketch, g: GeomId, x: &[f64], out: &mut Vec<f64>) {
    let v = View { s, x };
    if let Some(Geom::Arc { center, start, end }) = s.geom(g) {
        let c = v.p(center);
        out.push(len(sub(v.p(end), c)) - len(sub(v.p(start), c)));
    } else {
        out.push(0.0);
    }
}

/// Each arc and the variable indices its own rule depends on.
#[must_use]
pub fn arc_rule_vars(s: &Sketch) -> Vec<(GeomId, Vec<usize>)> {
    s.geoms
        .iter()
        .enumerate()
        .filter(|(_, g)| matches!(g, Geom::Arc { .. }))
        .map(|(i, _)| {
            let mut v = Vec::new();
            push_geom(s, GeomId(i), &mut v);
            (GeomId(i), v)
        })
        .collect()
}
