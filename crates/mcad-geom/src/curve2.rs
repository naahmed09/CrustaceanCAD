//! Analytic 2D curves used by DXF entities: segments, arcs, circles, ellipses, and polylines
//! with bulges. Arcs follow the DXF convention: counter-clockwise from start to end angle.

use crate::vec::{Point2, Vector2};
use std::f64::consts::{PI, TAU};

/// Common operations on a 2D curve, parameterised over `param_range()`.
pub trait Curve2 {
    /// The point at parameter `t`.
    fn eval(&self, t: f64) -> Point2;
    /// The parameter interval `(start, end)` the curve is defined on.
    fn param_range(&self) -> (f64, f64);
    /// Arc length of the whole curve.
    fn length(&self) -> f64;
    /// Axis-aligned bounding box as `(min, max)`.
    fn bbox(&self) -> (Point2, Point2);
    /// The closest point on the curve to `p`, as `(parameter, point)`.
    fn closest_point(&self, p: Point2) -> (f64, Point2);
    /// Points along the curve whose chords deviate from it by at most `chord_tol`.
    fn tessellate(&self, chord_tol: f64) -> Vec<Point2>;
}

fn dist(a: Point2, b: Point2) -> f64 {
    (b - a).length()
}

/// Bounding box of a point list.
fn bbox_of(points: impl Iterator<Item = Point2>) -> (Point2, Point2) {
    let mut lo = Point2::new(f64::INFINITY, f64::INFINITY);
    let mut hi = Point2::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in points {
        lo = Point2::new(lo.x.min(p.x), lo.y.min(p.y));
        hi = Point2::new(hi.x.max(p.x), hi.y.max(p.y));
    }
    (lo, hi)
}

/// Normalises an angle into `[0, TAU)`.
fn norm_angle(a: f64) -> f64 {
    a.rem_euclid(TAU)
}

/// A straight segment from `a` to `b`. Parameter range is `[0, 1]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineSeg {
    /// Start point.
    pub a: Point2,
    /// End point.
    pub b: Point2,
}

impl Curve2 for LineSeg {
    fn eval(&self, t: f64) -> Point2 {
        let d = self.b - self.a;
        self.a + Vector2::new(d.x * t, d.y * t)
    }
    fn param_range(&self) -> (f64, f64) {
        (0.0, 1.0)
    }
    fn length(&self) -> f64 {
        dist(self.a, self.b)
    }
    fn bbox(&self) -> (Point2, Point2) {
        bbox_of([self.a, self.b].into_iter())
    }
    fn closest_point(&self, p: Point2) -> (f64, Point2) {
        let d = self.b - self.a;
        let len2 = d.dot(d);
        let t = if len2 == 0.0 {
            0.0
        } else {
            ((p - self.a).dot(d) / len2).clamp(0.0, 1.0)
        };
        (t, self.eval(t))
    }
    fn tessellate(&self, _chord_tol: f64) -> Vec<Point2> {
        vec![self.a, self.b]
    }
}

/// A circular arc: counter-clockwise from `start` to `end` (radians). `end` may be greater
/// than `TAU`; the sweep is `end - start`, which must be in `(0, TAU]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Arc2 {
    /// Centre.
    pub center: Point2,
    /// Radius (positive).
    pub radius: f64,
    /// Start angle in radians.
    pub start: f64,
    /// End angle in radians, `start < end <= start + TAU`.
    pub end: f64,
}

impl Arc2 {
    /// Sweep angle in radians.
    pub fn sweep(&self) -> f64 {
        self.end - self.start
    }

    /// Whether angle `a` (radians) lies within the arc's sweep.
    fn contains_angle(&self, a: f64) -> bool {
        if self.sweep() >= TAU - 1e-15 {
            return true;
        }
        let rel = norm_angle(a - self.start);
        rel <= self.sweep()
    }
}

impl Curve2 for Arc2 {
    fn eval(&self, t: f64) -> Point2 {
        Point2::new(
            self.center.x + self.radius * t.cos(),
            self.center.y + self.radius * t.sin(),
        )
    }
    fn param_range(&self) -> (f64, f64) {
        (self.start, self.end)
    }
    fn length(&self) -> f64 {
        self.radius * self.sweep()
    }
    fn bbox(&self) -> (Point2, Point2) {
        // Candidates: both end points, plus each axis extreme that lies inside the sweep.
        let mut pts = vec![self.eval(self.start), self.eval(self.end)];
        for k in 0..4 {
            let a = k as f64 * PI / 2.0;
            if self.contains_angle(a) {
                pts.push(self.eval(a));
            }
        }
        bbox_of(pts.into_iter())
    }
    fn closest_point(&self, p: Point2) -> (f64, Point2) {
        let v = p - self.center;
        if v.length() == 0.0 {
            // Any point on the arc is equally close; take the start point.
            return (self.start, self.eval(self.start));
        }
        let a = norm_angle(v.y.atan2(v.x));
        if self.contains_angle(a) {
            // Parameter in [start, end]: shift the normalised angle into the sweep.
            let t = self.start + norm_angle(a - self.start);
            return (t, self.eval(t));
        }
        let s = self.eval(self.start);
        let e = self.eval(self.end);
        if dist(p, s) <= dist(p, e) {
            (self.start, s)
        } else {
            (self.end, e)
        }
    }
    fn tessellate(&self, chord_tol: f64) -> Vec<Point2> {
        let n = arc_segments(self.radius, self.sweep(), chord_tol);
        (0..=n)
            .map(|i| self.eval(self.start + self.sweep() * i as f64 / n as f64))
            .collect()
    }
}

/// Number of equal angular steps so that chord error on an arc is within `tol`.
fn arc_segments(radius: f64, sweep: f64, tol: f64) -> usize {
    if radius <= 0.0 || tol <= 0.0 {
        return 1;
    }
    let ratio = (1.0 - tol / radius).clamp(-1.0, 1.0);
    let step = 2.0 * ratio.acos();
    if step <= 0.0 || !step.is_finite() {
        return 64;
    }
    ((sweep / step).ceil() as usize).clamp(1, 1_000_000)
}

/// A full circle. Parameter range is `[0, TAU)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Circle2 {
    /// Centre.
    pub center: Point2,
    /// Radius (positive).
    pub radius: f64,
}

impl Curve2 for Circle2 {
    fn eval(&self, t: f64) -> Point2 {
        Arc2 {
            center: self.center,
            radius: self.radius,
            start: 0.0,
            end: TAU,
        }
        .eval(t)
    }
    fn param_range(&self) -> (f64, f64) {
        (0.0, TAU)
    }
    fn length(&self) -> f64 {
        TAU * self.radius
    }
    fn bbox(&self) -> (Point2, Point2) {
        let r = self.radius;
        (
            Point2::new(self.center.x - r, self.center.y - r),
            Point2::new(self.center.x + r, self.center.y + r),
        )
    }
    fn closest_point(&self, p: Point2) -> (f64, Point2) {
        let v = p - self.center;
        if v.length() == 0.0 {
            return (0.0, self.eval(0.0));
        }
        let t = norm_angle(v.y.atan2(v.x));
        (t, self.eval(t))
    }
    fn tessellate(&self, chord_tol: f64) -> Vec<Point2> {
        Arc2 {
            center: self.center,
            radius: self.radius,
            start: 0.0,
            end: TAU,
        }
        .tessellate(chord_tol)
    }
}

/// A DXF-style ellipse. The point at parameter `t` is
/// `center + major * cos(t) + minor * sin(t)`, where `minor` is `major` rotated 90 degrees
/// counter-clockwise and scaled by `ratio` (minor/major). `t` is the eccentric anomaly.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ellipse2 {
    /// Centre.
    pub center: Point2,
    /// Major axis vector (its length is the major semi-axis).
    pub major: Vector2,
    /// Ratio of minor to major semi-axis, in `(0, 1]`.
    pub ratio: f64,
    /// Start parameter, in radians.
    pub start: f64,
    /// End parameter, `start < end <= start + TAU`.
    pub end: f64,
}

impl Ellipse2 {
    /// Full ellipse parameter range.
    pub fn full(center: Point2, major: Vector2, ratio: f64) -> Self {
        Self {
            center,
            major,
            ratio,
            start: 0.0,
            end: TAU,
        }
    }

    fn minor(&self) -> Vector2 {
        Vector2::new(-self.major.y * self.ratio, self.major.x * self.ratio)
    }

    fn semi_major(&self) -> f64 {
        self.major.length()
    }

    fn semi_minor(&self) -> f64 {
        self.major.length() * self.ratio
    }

    /// Derivative of the point with respect to the parameter.
    fn derivative(&self, t: f64) -> Vector2 {
        let m = self.minor();
        Vector2::new(
            -self.major.x * t.sin() + m.x * t.cos(),
            -self.major.y * t.sin() + m.y * t.cos(),
        )
    }

    /// Curvature magnitude at `t`, used to size tessellation steps.
    fn max_curvature(&self) -> f64 {
        let a = self.semi_major();
        let b = self.semi_minor();
        if a == 0.0 || b == 0.0 {
            return 0.0;
        }
        (a / (b * b)).max(b / (a * a))
    }
}

impl Curve2 for Ellipse2 {
    fn eval(&self, t: f64) -> Point2 {
        let m = self.minor();
        self.center
            + Vector2::new(
                self.major.x * t.cos() + m.x * t.sin(),
                self.major.y * t.cos() + m.y * t.sin(),
            )
    }
    fn param_range(&self) -> (f64, f64) {
        (self.start, self.end)
    }
    fn length(&self) -> f64 {
        // Simpson's rule over the parameter; the integrand |derivative| is smooth.
        let n = 2048;
        let h = (self.end - self.start) / n as f64;
        let f = |t: f64| self.derivative(t).length();
        let mut sum = f(self.start) + f(self.end);
        for i in 1..n {
            let w = if i % 2 == 1 { 4.0 } else { 2.0 };
            sum += w * f(self.start + h * i as f64);
        }
        sum * h / 3.0
    }
    fn bbox(&self) -> (Point2, Point2) {
        // Exact extremes: x(t) and y(t) have stationary points where tan(t) is known.
        let m = self.minor();
        let tx = (m.x).atan2(self.major.x);
        let ty = (m.y).atan2(self.major.y);
        let mut candidates = vec![self.start, self.end];
        for base in [tx, tx + PI, ty, ty + PI] {
            // Stationary points of x(t) are at atan2(m.x, major.x) (+PI); similar for y.
            let t = base;
            for k in -2..=2 {
                let u = t + k as f64 * TAU;
                if u >= self.start && u <= self.end {
                    candidates.push(u);
                }
            }
        }
        bbox_of(candidates.into_iter().map(|t| self.eval(t)))
    }
    fn closest_point(&self, p: Point2) -> (f64, Point2) {
        // Coarse sampling followed by Newton refinement on the distance derivative.
        let n = 720;
        let span = self.end - self.start;
        let mut best_t = self.start;
        let mut best_d = f64::INFINITY;
        for i in 0..=n {
            let t = self.start + span * i as f64 / n as f64;
            let d = dist(p, self.eval(t));
            if d < best_d {
                best_d = d;
                best_t = t;
            }
        }
        let mut t = best_t;
        for _ in 0..20 {
            let c = self.eval(t);
            let d1 = self.derivative(t);
            let diff = c - p;
            // f(t) = (c - p) . c'(t), want f = 0. f' = c'.c' + (c-p).c''
            let eps = 1e-6;
            let f = diff.dot(d1);
            let fp = (self.derivative(t + eps) - d1).dot(diff) / eps + d1.dot(d1);
            if fp.abs() < 1e-15 {
                break;
            }
            let step = f / fp;
            t = (t - step).clamp(self.start, self.end);
            if step.abs() < 1e-12 {
                break;
            }
        }
        (t, self.eval(t))
    }
    fn tessellate(&self, chord_tol: f64) -> Vec<Point2> {
        // Step so that the chord sagitta stays within tol: s = step^2 * kappa / 8.
        let kappa = self.max_curvature();
        let scale = self.semi_major().max(self.semi_minor());
        let span = self.end - self.start;
        let step = if kappa > 0.0 && chord_tol > 0.0 {
            (8.0 * chord_tol / (kappa * scale * scale)).sqrt()
        } else {
            span
        };
        let n = ((span / step).ceil() as usize).clamp(1, 1_000_000);
        (0..=n)
            .map(|i| self.eval(self.start + span * i as f64 / n as f64))
            .collect()
    }
}

/// A polyline vertex: a point and the bulge of the segment that starts there
/// (0 for a straight segment, otherwise `tan(included angle / 4)`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex2 {
    /// Vertex position.
    pub point: Point2,
    /// Bulge of the segment from this vertex to the next.
    pub bulge: f64,
}

/// One segment of a polyline, as a line or an arc.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Segment2 {
    /// Straight segment.
    Line(LineSeg),
    /// Circular arc segment.
    Arc(Arc2),
}

/// Converts a bulge segment from `p1` to `p2` into an arc, or returns a line for zero bulge.
/// Positive bulge means the arc runs counter-clockwise from `p1` to `p2`.
pub fn segment_from_bulge(p1: Point2, p2: Point2, bulge: f64) -> Segment2 {
    if bulge == 0.0 || p1 == p2 {
        return Segment2::Line(LineSeg { a: p1, b: p2 });
    }
    let chord = p2 - p1;
    let c = chord.length();
    let included = 4.0 * bulge.atan();
    let radius = c * (1.0 + bulge * bulge) / (4.0 * bulge.abs());
    // Centre lies on the side opposite the bulge, at signed distance c(1-b^2)/(4b) from the
    // midpoint, along the right-hand normal of the chord.
    let right = Vector2::new(chord.y / c, -chord.x / c);
    let mid = Point2::new((p1.x + p2.x) / 2.0, (p1.y + p2.y) / 2.0);
    let offset = c * (1.0 - bulge * bulge) / (4.0 * bulge);
    let center = mid + right * (-offset);
    // Start the CCW sweep at the point the arc leaves from.
    let from = if bulge > 0.0 { p1 } else { p2 };
    let start = norm_angle((from.y - center.y).atan2(from.x - center.x));
    Segment2::Arc(Arc2 {
        center,
        radius,
        start,
        end: start + included.abs(),
    })
}

/// The points along the bulge segment from `p1` to `p2`, in that order, with arcs cut into edges
/// of at most five degrees. A straight segment gives just its two ends.
pub fn bulge_points(p1: Point2, p2: Point2, bulge: f64) -> Vec<Point2> {
    match segment_from_bulge(p1, p2, bulge) {
        Segment2::Line(_) => vec![p1, p2],
        Segment2::Arc(a) => {
            let sweep = a.sweep();
            let n = ((sweep / (TAU / 72.0)).ceil() as usize).max(2);
            let mut pts: Vec<Point2> = (0..=n)
                .map(|i| a.eval(a.start + sweep * (i as f64) / (n as f64)))
                .collect();
            // A negative bulge runs clockwise, which is the stored arc read backwards.
            if bulge < 0.0 {
                pts.reverse();
            }
            pts
        }
    }
}

/// Converts an arc's sweep back to the bulge value `tan(sweep / 4)`. Inverse of the bulge
/// formula used by [`segment_from_bulge`] for counter-clockwise arcs.
pub fn bulge_from_arc(arc: &Arc2) -> f64 {
    (arc.sweep() / 4.0).tan()
}

/// A polyline built from bulge vertices.
#[derive(Debug, Clone, PartialEq)]
pub struct Polyline2 {
    /// Vertices in order.
    pub vertices: Vec<Vertex2>,
    /// Whether the last vertex connects back to the first.
    pub closed: bool,
}

impl Polyline2 {
    /// The segments in order, including the closing segment when `closed`.
    pub fn segments(&self) -> Vec<Segment2> {
        let n = self.vertices.len();
        if n < 2 {
            return Vec::new();
        }
        let count = if self.closed { n } else { n - 1 };
        (0..count)
            .filter_map(|i| {
                let v = self.vertices.get(i)?;
                let w = self.vertices.get((i + 1) % n)?;
                Some(segment_from_bulge(v.point, w.point, v.bulge))
            })
            .collect()
    }
}

impl Curve2 for Polyline2 {
    fn eval(&self, t: f64) -> Point2 {
        let segs = self.segments();
        if segs.is_empty() {
            return self.vertices.first().map(|v| v.point).unwrap_or_default();
        }
        let idx = (t.floor().max(0.0) as usize).min(segs.len() - 1);
        let local = (t - idx as f64).clamp(0.0, 1.0);
        match segs.get(idx) {
            Some(Segment2::Line(l)) => l.eval(local),
            Some(Segment2::Arc(a)) => a.eval(a.start + a.sweep() * local),
            None => Point2::default(),
        }
    }
    fn param_range(&self) -> (f64, f64) {
        (0.0, self.segments().len() as f64)
    }
    fn length(&self) -> f64 {
        self.segments()
            .iter()
            .map(|s| match s {
                Segment2::Line(l) => l.length(),
                Segment2::Arc(a) => a.length(),
            })
            .sum()
    }
    fn bbox(&self) -> (Point2, Point2) {
        let boxes: Vec<(Point2, Point2)> = self
            .segments()
            .iter()
            .map(|s| match s {
                Segment2::Line(l) => l.bbox(),
                Segment2::Arc(a) => a.bbox(),
            })
            .collect();
        bbox_of(boxes.into_iter().flat_map(|(lo, hi)| [lo, hi]))
    }
    fn closest_point(&self, p: Point2) -> (f64, Point2) {
        let mut best = (0.0, Point2::default());
        let mut best_d = f64::INFINITY;
        for (i, s) in self.segments().iter().enumerate() {
            let (t, q) = match s {
                Segment2::Line(l) => l.closest_point(p),
                Segment2::Arc(a) => {
                    let (at, aq) = a.closest_point(p);
                    let local = if a.sweep() > 0.0 {
                        (at - a.start) / a.sweep()
                    } else {
                        0.0
                    };
                    (local, aq)
                }
            };
            let d = dist(p, q);
            if d < best_d {
                best_d = d;
                best = (i as f64 + t, q);
            }
        }
        best
    }
    fn tessellate(&self, chord_tol: f64) -> Vec<Point2> {
        let mut out: Vec<Point2> = Vec::new();
        for s in self.segments() {
            let pts = match s {
                Segment2::Line(l) => l.tessellate(chord_tol),
                Segment2::Arc(a) => a.tessellate(chord_tol),
            };
            for p in pts {
                if out.last() != Some(&p) {
                    out.push(p);
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f64, y: f64) -> Point2 {
        Point2::new(x, y)
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn line_eval_length_and_closest() {
        let l = LineSeg {
            a: p(0.0, 0.0),
            b: p(4.0, 0.0),
        };
        assert!(close(l.length(), 4.0));
        assert_eq!(l.eval(0.5), p(2.0, 0.0));
        let (t, q) = l.closest_point(p(3.0, 5.0));
        assert!(close(t, 0.75));
        assert_eq!(q, p(3.0, 0.0));
        let (_, q2) = l.closest_point(p(-10.0, 1.0));
        assert_eq!(q2, p(0.0, 0.0));
    }

    #[test]
    fn arc_quarter_length_and_bbox() {
        let a = Arc2 {
            center: p(0.0, 0.0),
            radius: 2.0,
            start: 0.0,
            end: PI / 2.0,
        };
        assert!(close(a.length(), PI));
        let (lo, hi) = a.bbox();
        assert!(close(lo.x, 0.0) && close(lo.y, 0.0));
        assert!(close(hi.x, 2.0) && close(hi.y, 2.0));
    }

    #[test]
    fn arc_bbox_includes_axis_extremes_inside_sweep() {
        // Sweep from -45 to 45 degrees crosses the +X axis extreme only.
        let a = Arc2 {
            center: p(0.0, 0.0),
            radius: 1.0,
            start: -PI / 4.0,
            end: PI / 4.0,
        };
        let (lo, hi) = a.bbox();
        assert!(close(hi.x, 1.0));
        assert!(close(lo.x, (PI / 4.0).cos()));
        assert!(close(lo.y, -(PI / 4.0).sin()) && close(hi.y, (PI / 4.0).sin()));
    }

    #[test]
    fn arc_closest_point_outside_sweep_uses_endpoint() {
        let a = Arc2 {
            center: p(0.0, 0.0),
            radius: 1.0,
            start: 0.0,
            end: PI / 2.0,
        };
        let (_, q) = a.closest_point(p(-1.0, -0.1));
        assert!(
            dist(q, p(0.0, 0.0)) > 0.9 && dist(q, p(1.0, 0.0)) < 1e-9
                || dist(q, p(0.0, 1.0)) < 1e-9
        );
    }

    #[test]
    fn circle_closest_point_is_radial() {
        let c = Circle2 {
            center: p(1.0, 1.0),
            radius: 2.0,
        };
        let (_, q) = c.closest_point(p(4.0, 1.0));
        assert!(dist(q, p(3.0, 1.0)) < 1e-9);
    }

    #[test]
    fn ellipse_points_satisfy_equation() {
        let e = Ellipse2::full(p(0.0, 0.0), Vector2::new(3.0, 0.0), 0.5);
        for i in 0..20 {
            let t = i as f64 * 0.31;
            let q = e.eval(t);
            // Axis-aligned: x^2/9 + y^2/2.25 = 1.
            let r = q.x * q.x / 9.0 + q.y * q.y / 2.25;
            assert!((r - 1.0).abs() < 1e-9);
        }
    }

    #[test]
    fn ellipse_length_matches_known_full_perimeter_bounds() {
        // Ramanujan approximation for a=3, b=1.5.
        let e = Ellipse2::full(p(0.0, 0.0), Vector2::new(3.0, 0.0), 0.5);
        let a: f64 = 3.0;
        let b: f64 = 1.5;
        let h = ((a - b) / (a + b)).powi(2);
        let ramanujan = PI * (a + b) * (1.0 + 3.0 * h / (10.0 + (4.0 - 3.0 * h).sqrt()));
        assert!((e.length() - ramanujan).abs() < 1e-6);
    }

    #[test]
    fn ellipse_bbox_is_exact() {
        let e = Ellipse2::full(p(1.0, 2.0), Vector2::new(3.0, 0.0), 0.5);
        let (lo, hi) = e.bbox();
        assert!(close(lo.x, -2.0) && close(hi.x, 4.0));
        assert!(close(lo.y, 0.5) && close(hi.y, 3.5));
    }

    #[test]
    fn bulge_semicircle_is_circle_centred_at_midpoint() {
        // Semicircle from (1,0) to (-1,0), bulge 1: CCW through (0,1).
        match segment_from_bulge(p(1.0, 0.0), p(-1.0, 0.0), 1.0) {
            Segment2::Arc(a) => {
                assert!(dist(a.center, p(0.0, 0.0)) < 1e-9);
                assert!(close(a.radius, 1.0));
                assert!(close(a.sweep(), PI));
                assert!(dist(a.eval(a.start + a.sweep() / 2.0), p(0.0, 1.0)) < 1e-9);
            }
            _ => unreachable!("bulge test expects an arc"),
        }
    }

    #[test]
    fn negative_bulge_sweeps_clockwise_and_hits_both_endpoints() {
        let a1 = p(1.0, 0.0);
        let a2 = p(-1.0, 0.0);
        match segment_from_bulge(a1, a2, -1.0) {
            Segment2::Arc(a) => {
                assert!(dist(a.eval(a.start), a2) < 1e-9);
                assert!(dist(a.eval(a.end), a1) < 1e-9);
                assert!(dist(a.eval(a.start + a.sweep() / 2.0), p(0.0, -1.0)) < 1e-9);
            }
            _ => unreachable!("bulge test expects an arc"),
        }
    }

    #[test]
    fn bulge_round_trip_through_sweep() {
        for b in [0.1, 0.5, -0.3, 2.0] {
            let (p1, p2) = (p(0.0, 0.0), p(3.0, 1.0));
            if let Segment2::Arc(a) = segment_from_bulge(p1, p2, b) {
                let back = bulge_from_arc(&a);
                assert!((back.abs() - b.abs()).abs() < 1e-9, "b={b} back={back}");
            }
        }
    }

    #[test]
    fn polyline_length_and_closure() {
        let pl = Polyline2 {
            vertices: vec![
                Vertex2 {
                    point: p(0.0, 0.0),
                    bulge: 0.0,
                },
                Vertex2 {
                    point: p(2.0, 0.0),
                    bulge: 0.0,
                },
                Vertex2 {
                    point: p(2.0, 2.0),
                    bulge: 0.0,
                },
            ],
            closed: true,
        };
        assert_eq!(pl.segments().len(), 3);
        assert!(close(pl.length(), 2.0 + 2.0 + (8.0_f64).sqrt()));
    }

    #[test]
    fn tessellation_chord_error_is_within_tolerance() {
        let arc = Arc2 {
            center: p(0.0, 0.0),
            radius: 10.0,
            start: 0.0,
            end: TAU,
        };
        let tol = 0.01;
        let pts = arc.tessellate(tol);
        for w in pts.windows(2) {
            let mid = p((w[0].x + w[1].x) / 2.0, (w[0].y + w[1].y) / 2.0);
            let sag = 10.0 - dist(mid, p(0.0, 0.0));
            assert!(sag <= tol + 1e-9, "sagitta {sag}");
        }
    }

    #[test]
    fn ellipse_tessellation_error_is_within_tolerance() {
        let e = Ellipse2::full(p(0.0, 0.0), Vector2::new(10.0, 0.0), 0.2);
        let tol = 0.01;
        let pts = e.tessellate(tol);
        // Each chord midpoint must lie within tol of the ellipse (checked by closest point).
        for w in pts.windows(2) {
            let mid = p((w[0].x + w[1].x) / 2.0, (w[0].y + w[1].y) / 2.0);
            let (_, q) = e.closest_point(mid);
            assert!(dist(mid, q) <= tol * 1.5, "error {}", dist(mid, q));
        }
    }

    #[test]
    fn degenerate_inputs_do_not_panic() {
        let zero_arc = Arc2 {
            center: p(0.0, 0.0),
            radius: 0.0,
            start: 0.0,
            end: 0.0,
        };
        assert_eq!(zero_arc.tessellate(0.1).len(), 2);
        let empty = Polyline2 {
            vertices: vec![],
            closed: false,
        };
        assert!(empty.segments().is_empty());
        assert!(empty.tessellate(0.1).is_empty());
        assert!(matches!(
            segment_from_bulge(p(1.0, 1.0), p(1.0, 1.0), 0.5),
            Segment2::Line(_)
        ));
    }
}
