//! AUTOCONSTRAIN: finds the geometric constraints that the drawing already satisfies, within a
//! tolerance, and adds them.

use std::collections::BTreeMap;

use crate::model::{Constraint, Geom, GeomId, PointId, Sketch};

/// How close geometry must be to count as constrained.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AutoOptions {
    /// Largest distance, in drawing units, that still counts as touching or equal.
    pub distance: f64,
    /// Largest angle, in degrees, that still counts as parallel, perpendicular or level.
    pub angle_deg: f64,
    /// Also add Equal for lines of equal length and circles of equal radius.
    pub equal: bool,
}

impl Default for AutoOptions {
    fn default() -> Self {
        Self {
            distance: 1e-3,
            angle_deg: 0.1,
            equal: true,
        }
    }
}

/// True when two constraints say the same thing (the same kind on the same things, in either
/// order where order does not matter).
#[must_use]
pub fn same(a: &Constraint, b: &Constraint) -> bool {
    use Constraint as C;
    let pair = |x: usize, y: usize, u: usize, v: usize| (x == u && y == v) || (x == v && y == u);
    match (a, b) {
        (C::Coincident(a1, a2), C::Coincident(b1, b2))
        | (C::HorizontalPoints(a1, a2), C::HorizontalPoints(b1, b2))
        | (C::VerticalPoints(a1, a2), C::VerticalPoints(b1, b2)) => pair(a1.0, a2.0, b1.0, b2.0),
        (C::Collinear(a1, a2), C::Collinear(b1, b2))
        | (C::Parallel(a1, a2), C::Parallel(b1, b2))
        | (C::Perpendicular(a1, a2), C::Perpendicular(b1, b2))
        | (C::Equal(a1, a2), C::Equal(b1, b2))
        | (C::Concentric(a1, a2), C::Concentric(b1, b2)) => pair(a1.0, a2.0, b1.0, b2.0),
        (C::Tangent { a: a1, b: a2, .. }, C::Tangent { a: b1, b: b2, .. }) => {
            pair(a1.0, a2.0, b1.0, b2.0)
        }
        (C::Horizontal(x), C::Horizontal(y)) | (C::Vertical(x), C::Vertical(y)) => x == y,
        (C::Fixed { p: x, .. }, C::Fixed { p: y, .. }) => x == y,
        (C::FixedRadius { g: x, .. }, C::FixedRadius { g: y, .. }) => x == y,
        (C::Smooth { pa: a1, pb: a2, .. }, C::Smooth { pa: b1, pb: b2, .. }) => {
            pair(a1.0, a2.0, b1.0, b2.0)
        }
        _ => false,
    }
}

type Seg = ((f64, f64), (f64, f64));

fn dist(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// Points that can meet another curve: ends of lines and arcs, bare points. A circle's centre
/// and an arc's centre are not joined to other curves by coincidence.
fn joinable(s: &Sketch, g: GeomId) -> Vec<PointId> {
    match s.geom(g) {
        Some(Geom::Point(p)) => vec![p],
        Some(Geom::Line { a, b }) => vec![a, b],
        Some(Geom::Arc { start, end, .. }) => vec![start, end],
        _ => Vec::new(),
    }
}

/// Union-find over points linked by coincidence.
struct Joined(BTreeMap<usize, usize>);

impl Joined {
    fn find(&mut self, p: usize) -> usize {
        let mut r = p;
        while let Some(&up) = self.0.get(&r) {
            if up == r {
                break;
            }
            r = up;
        }
        r
    }
    fn union(&mut self, a: usize, b: usize) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra != rb {
            self.0.insert(ra, rb);
        }
    }
}

fn line_endpoints(s: &Sketch, g: GeomId) -> Option<Seg> {
    match s.geom(g)? {
        Geom::Line { a, b } => Some((s.point(a)?, s.point(b)?)),
        _ => None,
    }
}

fn line_angle(l: Seg) -> f64 {
    (l.1.1 - l.0.1).atan2(l.1.0 - l.0.0)
}

/// The smallest angle between two undirected lines, in degrees, in `0..=90`.
fn line_gap_deg(a: f64, b: f64) -> f64 {
    let d = (a - b).to_degrees().rem_euclid(180.0);
    d.min(180.0 - d)
}

fn point_line_dist(l: Seg, p: (f64, f64)) -> f64 {
    let d = (l.1.0 - l.0.0, l.1.1 - l.0.1);
    let len = d.0.hypot(d.1).max(1e-12);
    ((p.0 - l.0.0) * d.1 - (p.1 - l.0.1) * d.0).abs() / len
}

/// The constraints the geometry already satisfies and the sketch does not already have.
#[must_use]
pub fn find_constraints(s: &Sketch, opt: &AutoOptions) -> Vec<Constraint> {
    let mut out: Vec<Constraint> = Vec::new();
    let have = |out: &[Constraint], c: &Constraint| {
        s.constraints().iter().chain(out.iter()).any(|e| same(e, c))
    };
    let n = s.geom_count();

    // Points that already meet.
    let mut joined = Joined(BTreeMap::new());
    for c in s.constraints() {
        if let Constraint::Coincident(a, b) = c {
            joined.union(a.0, b.0);
        }
        if let Constraint::Smooth { pa, pb, .. } = c {
            joined.union(pa.0, pb.0);
        }
    }

    // Coincident ends, or Smooth where a line and an arc meet along a common tangent.
    let mut meets: Vec<(PointId, PointId, GeomId, GeomId)> = Vec::new();
    for i in 0..n {
        for j in i + 1..n {
            for pa in joinable(s, GeomId(i)) {
                for pb in joinable(s, GeomId(j)) {
                    let (Some(x), Some(y)) = (s.point(pa), s.point(pb)) else {
                        continue;
                    };
                    if dist(x, y) <= opt.distance && joined.find(pa.0) != joined.find(pb.0) {
                        joined.union(pa.0, pb.0);
                        meets.push((pa, pb, GeomId(i), GeomId(j)));
                    }
                }
            }
        }
    }
    for (pa, pb, ga, gb) in meets {
        let either_arc = matches!(s.geom(ga), Some(Geom::Arc { .. }))
            || matches!(s.geom(gb), Some(Geom::Arc { .. }));
        if either_arc {
            let c = Constraint::Smooth {
                a: ga,
                pa,
                b: gb,
                pb,
            };
            if smooth_holds(s, &c, opt) {
                out.push(c);
                continue;
            }
        }
        out.push(Constraint::Coincident(pa, pb));
    }

    // Lines: level, upright, then pairs.
    let lines: Vec<(GeomId, Seg)> = (0..n)
        .filter_map(|i| line_endpoints(s, GeomId(i)).map(|l| (GeomId(i), l)))
        .collect();
    let mut level = Vec::new();
    let mut upright = Vec::new();
    for (g, l) in &lines {
        if dist(l.0, l.1) <= opt.distance {
            continue;
        }
        let a = line_angle(*l);
        if line_gap_deg(a, 0.0) <= opt.angle_deg {
            level.push(*g);
            let c = Constraint::Horizontal(*g);
            if !have(&out, &c) {
                out.push(c);
            }
        } else if line_gap_deg(a, std::f64::consts::FRAC_PI_2) <= opt.angle_deg {
            upright.push(*g);
            let c = Constraint::Vertical(*g);
            if !have(&out, &c) {
                out.push(c);
            }
        }
    }
    // Level and upright lines already are in a known relation to each other, as far as the
    // existing constraints say; do not repeat them as parallel or perpendicular.
    let level_before: Vec<GeomId> = s
        .constraints()
        .iter()
        .filter_map(|c| match c {
            Constraint::Horizontal(g) => Some(*g),
            _ => None,
        })
        .collect();
    let upright_before: Vec<GeomId> = s
        .constraints()
        .iter()
        .filter_map(|c| match c {
            Constraint::Vertical(g) => Some(*g),
            _ => None,
        })
        .collect();
    let is_level = |g: GeomId| level.contains(&g) || level_before.contains(&g);
    let is_upright = |g: GeomId| upright.contains(&g) || upright_before.contains(&g);
    for (i, (ga, la)) in lines.iter().enumerate() {
        for (gb, lb) in lines.iter().skip(i + 1) {
            if dist(la.0, la.1) <= opt.distance || dist(lb.0, lb.1) <= opt.distance {
                continue;
            }
            let gap = line_gap_deg(line_angle(*la), line_angle(*lb));
            let same_dir = (is_level(*ga) && is_level(*gb)) || (is_upright(*ga) && is_upright(*gb));
            let crossed = (is_level(*ga) && is_upright(*gb)) || (is_upright(*ga) && is_level(*gb));
            if gap <= opt.angle_deg {
                let on_one_line = point_line_dist(*la, lb.0) <= opt.distance
                    && point_line_dist(*la, lb.1) <= opt.distance;
                let c = if on_one_line {
                    Constraint::Collinear(*ga, *gb)
                } else if same_dir {
                    continue;
                } else {
                    Constraint::Parallel(*ga, *gb)
                };
                if !have(&out, &c) {
                    out.push(c);
                }
            } else if (90.0 - gap).abs() <= opt.angle_deg && !crossed {
                let c = Constraint::Perpendicular(*ga, *gb);
                if !have(&out, &c) {
                    out.push(c);
                }
            }
        }
    }

    // Circles and arcs: concentric, equal radius.
    let rounds: Vec<GeomId> = (0..n)
        .map(GeomId)
        .filter(|g| s.radius(*g).is_some())
        .collect();
    for (i, &a) in rounds.iter().enumerate() {
        for &b in rounds.iter().skip(i + 1) {
            let (Some(ca), Some(cb)) = (s.center(a), s.center(b)) else {
                continue;
            };
            if dist(ca, cb) <= opt.distance {
                let c = Constraint::Concentric(a, b);
                if !have(&out, &c) {
                    out.push(c);
                }
            }
            if opt.equal {
                if let (Some(ra), Some(rb)) = (s.radius(a), s.radius(b)) {
                    if (ra - rb).abs() <= opt.distance {
                        let c = Constraint::Equal(a, b);
                        if !have(&out, &c) {
                            out.push(c);
                        }
                    }
                }
            }
        }
    }
    if opt.equal {
        for (i, (ga, la)) in lines.iter().enumerate() {
            for (gb, lb) in lines.iter().skip(i + 1) {
                if (dist(la.0, la.1) - dist(lb.0, lb.1)).abs() <= opt.distance {
                    let c = Constraint::Equal(*ga, *gb);
                    if !have(&out, &c) {
                        out.push(c);
                    }
                }
            }
        }
    }

    // Tangent: a line that touches a circle or arc along its length, and curves that touch.
    // Joints already made Smooth are left alone.
    let smooth_pairs: Vec<(GeomId, GeomId)> = s
        .constraints()
        .iter()
        .chain(out.iter())
        .filter_map(|c| match c {
            Constraint::Smooth { a, b, .. } => Some((*a, *b)),
            _ => None,
        })
        .collect();
    for &r in &rounds {
        let (Some(cr), Some(rr)) = (s.center(r), s.radius(r)) else {
            continue;
        };
        for (g, l) in &lines {
            if smooth_pairs.contains(&(*g, r)) || smooth_pairs.contains(&(r, *g)) {
                continue;
            }
            if (point_line_dist(*l, cr) - rr).abs() > opt.distance {
                continue;
            }
            // The touching point must lie on the segment.
            let d = (l.1.0 - l.0.0, l.1.1 - l.0.1);
            let len2 = (d.0 * d.0 + d.1 * d.1).max(1e-24);
            let t = ((cr.0 - l.0.0) * d.0 + (cr.1 - l.0.1) * d.1) / len2;
            let slack = opt.distance / len2.sqrt();
            if t < -slack || t > 1.0 + slack {
                continue;
            }
            if let Ok(c) = s.tangent(*g, r) {
                if !have(&out, &c) {
                    out.push(c);
                }
            }
        }
    }
    for (i, &a) in rounds.iter().enumerate() {
        for &b in rounds.iter().skip(i + 1) {
            if smooth_pairs.contains(&(a, b)) || smooth_pairs.contains(&(b, a)) {
                continue;
            }
            let (Some(ca), Some(cb), Some(ra), Some(rb)) =
                (s.center(a), s.center(b), s.radius(a), s.radius(b))
            else {
                continue;
            };
            let d = dist(ca, cb);
            if d <= opt.distance {
                continue;
            }
            let touching = (d - (ra + rb)).abs() <= opt.distance
                || (d - (ra - rb).abs()).abs() <= opt.distance;
            if touching {
                if let Ok(c) = s.tangent(a, b) {
                    if !have(&out, &c) {
                        out.push(c);
                    }
                }
            }
        }
    }
    out
}

fn smooth_holds(s: &Sketch, c: &Constraint, opt: &AutoOptions) -> bool {
    let Constraint::Smooth { a, pa, b, pb } = c else {
        return false;
    };
    let dir = |g: GeomId, at: PointId| -> Option<(f64, f64)> {
        match s.geom(g)? {
            Geom::Line { a, b } => {
                let (p, q) = (s.point(a)?, s.point(b)?);
                Some((q.0 - p.0, q.1 - p.1))
            }
            Geom::Arc { center, .. } => {
                let (c, p) = (s.point(center)?, s.point(at)?);
                Some((-(p.1 - c.1), p.0 - c.0))
            }
            _ => None,
        }
    };
    match (dir(*a, *pa), dir(*b, *pb)) {
        (Some(d1), Some(d2)) => {
            let ang = (d1.0 * d2.1 - d1.1 * d2.0).atan2(d1.0 * d2.0 + d1.1 * d2.1);
            line_gap_deg(ang, 0.0) <= opt.angle_deg
        }
        _ => false,
    }
}

impl Sketch {
    /// Adds every constraint [`find_constraints`] finds that the solver accepts, then solves.
    /// Returns how many were added.
    pub fn auto_constrain(&mut self, opt: &AutoOptions) -> usize {
        let found = find_constraints(self, opt);
        let before = self.constraints.len();
        let snapshot = self.clone();
        for c in &found {
            self.constraints.push(c.clone());
        }
        if self.solve().is_ok() {
            return self.constraints.len() - before;
        }
        // Something found does not fit with the rest: add them one at a time, keeping those
        // that solve.
        *self = snapshot;
        for c in found {
            let backup = self.clone();
            self.constraints.push(c);
            if self.solve().is_err() {
                *self = backup;
            }
        }
        self.constraints.len() - before
    }
}
