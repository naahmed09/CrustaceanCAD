//! Drafting aids: object snaps, Tab cycling, ortho, polar and tracking (P5.4, partial).
//!
//! Object snaps use the shapes' geometry, with an R-tree of their boxes to limit
//! candidates near the cursor. Implemented modes: endpoint, midpoint, centre,
//! quadrant, nearest, perpendicular and intersection (line to line). Not yet:
//! tangent, extension, parallel, apparent intersection, insertion, node and the
//! extension tracking. Dynamic input is a UI feature and is not implemented.
//!
//! Every mode here is unit tested. The 8 ms latency budget is only measured on
//! reference hardware (see the plan), not enforced by these tests.

use mcad_geom::Point2;
use mcad_index::{Bounds2, SpatialIndex};

/// A shape a snap can attach to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    /// A line segment.
    Line(Point2, Point2),
    /// A full circle.
    Circle {
        /// Centre.
        center: Point2,
        /// Radius.
        radius: f64,
    },
}

/// The object snap modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SnapKind {
    /// End of a line.
    Endpoint,
    /// Middle of a line.
    Midpoint,
    /// Centre of a circle.
    Center,
    /// Four points on a circle, at 0, 90, 180 and 270 degrees.
    Quadrant,
    /// Nearest point on the shape.
    Nearest,
    /// Foot of the perpendicular from a base point.
    Perpendicular,
    /// Crossing of two lines.
    Intersection,
}

/// A snap found near the cursor.
#[derive(Debug, Clone, PartialEq)]
pub struct Snap {
    /// Which mode found it.
    pub kind: SnapKind,
    /// The snapped point.
    pub point: Point2,
    /// Distance from the cursor.
    pub distance: f64,
}

fn dist(a: Point2, b: Point2) -> f64 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt()
}

fn bounds_of(shape: &Shape) -> Bounds2 {
    match shape {
        Shape::Line(a, b) => Bounds2::from_corners(*a, *b),
        Shape::Circle { center, radius } => Bounds2::from_corners(
            Point2::new(center.x - radius, center.y - radius),
            Point2::new(center.x + radius, center.y + radius),
        ),
    }
}

/// Candidate snap points a shape offers for the enabled modes, given the cursor and an optional base point.
fn candidates(
    shape: &Shape,
    cursor: Point2,
    base: Option<Point2>,
    modes: &[SnapKind],
) -> Vec<(SnapKind, Point2)> {
    let mut out = Vec::new();
    match *shape {
        Shape::Line(a, b) => {
            for &m in modes {
                match m {
                    SnapKind::Endpoint => {
                        out.push((m, a));
                        out.push((m, b));
                    }
                    SnapKind::Midpoint => {
                        out.push((m, Point2::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0)))
                    }
                    SnapKind::Nearest => out.push((m, closest_on_segment(cursor, a, b))),
                    SnapKind::Perpendicular => {
                        if let Some(base) = base {
                            out.push((m, closest_on_segment(base, a, b)));
                        }
                    }
                    _ => {}
                }
            }
        }
        Shape::Circle { center, radius } => {
            for &m in modes {
                match m {
                    SnapKind::Center => out.push((m, center)),
                    SnapKind::Quadrant => {
                        for (dx, dy) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)] {
                            out.push((
                                m,
                                Point2::new(center.x + dx * radius, center.y + dy * radius),
                            ));
                        }
                    }
                    SnapKind::Nearest => {
                        let d = dist(cursor, center);
                        if d > 0.0 {
                            let t = radius / d;
                            out.push((
                                m,
                                Point2::new(
                                    center.x + (cursor.x - center.x) * t,
                                    center.y + (cursor.y - center.y) * t,
                                ),
                            ));
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    out
}

fn closest_on_segment(p: Point2, a: Point2, b: Point2) -> Point2 {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len2 = dx * dx + dy * dy;
    if len2 == 0.0 {
        return a;
    }
    let t = (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0);
    Point2::new(a.x + t * dx, a.y + t * dy)
}

/// Intersection of two infinite lines through `a1a2` and `b1b2`, if they are not parallel.
fn line_intersection(a1: Point2, a2: Point2, b1: Point2, b2: Point2) -> Option<Point2> {
    let d1x = a2.x - a1.x;
    let d1y = a2.y - a1.y;
    let d2x = b2.x - b1.x;
    let d2y = b2.y - b1.y;
    let denom = d1x * d2y - d1y * d2x;
    if denom.abs() < 1e-15 {
        return None;
    }
    let t = ((b1.x - a1.x) * d2y - (b1.y - a1.y) * d2x) / denom;
    Some(Point2::new(a1.x + t * d1x, a1.y + t * d1y))
}

/// The drawing's snap index: shapes plus an R-tree over their boxes.
#[derive(Debug)]
pub struct SnapIndex {
    shapes: Vec<Shape>,
    index: SpatialIndex<usize>,
}

impl SnapIndex {
    /// Builds the index from shapes.
    #[must_use]
    pub fn build(shapes: Vec<Shape>) -> Self {
        let index =
            SpatialIndex::bulk_load(shapes.iter().enumerate().map(|(i, s)| (i, bounds_of(s))));
        Self { shapes, index }
    }

    /// Finds the nearest enabled snap within `aperture` of `cursor`. `base` is the
    /// point for perpendicular snaps. Ties prefer the mode listed first in `modes`.
    #[must_use]
    pub fn nearest_snap(
        &self,
        cursor: Point2,
        aperture: f64,
        base: Option<Point2>,
        modes: &[SnapKind],
    ) -> Option<Snap> {
        self.all_snaps(cursor, aperture, base, modes)
            .into_iter()
            .next()
    }

    /// Every snap within `aperture`, nearest first. Tab cycles through this list.
    #[must_use]
    pub fn all_snaps(
        &self,
        cursor: Point2,
        aperture: f64,
        base: Option<Point2>,
        modes: &[SnapKind],
    ) -> Vec<Snap> {
        let aperture = if aperture.is_finite() && aperture >= 0.0 {
            aperture
        } else {
            0.0
        };
        let window = Bounds2::from_corners(
            Point2::new(cursor.x - aperture, cursor.y - aperture),
            Point2::new(cursor.x + aperture, cursor.y + aperture),
        );
        let mut found: Vec<Snap> = Vec::new();
        for i in self.index.query(&window) {
            let Some(shape) = self.shapes.get(i) else {
                continue;
            };
            for (kind, point) in candidates(shape, cursor, base, modes) {
                let d = dist(cursor, point);
                if d <= aperture {
                    found.push(Snap {
                        kind,
                        point,
                        distance: d,
                    });
                }
            }
        }
        // Intersections come from pairs of lines near the cursor.
        if modes.contains(&SnapKind::Intersection) {
            let lines: Vec<(Point2, Point2)> = found_lines(&self.shapes, &self.index, &window);
            for (i, (a1, a2)) in lines.iter().enumerate() {
                for (b1, b2) in lines.iter().skip(i + 1) {
                    if let Some(p) = line_intersection(*a1, *a2, *b1, *b2) {
                        let d = dist(cursor, p);
                        if d <= aperture
                            && within_segments(p, *a1, *a2)
                            && within_segments(p, *b1, *b2)
                        {
                            found.push(Snap {
                                kind: SnapKind::Intersection,
                                point: p,
                                distance: d,
                            });
                        }
                    }
                }
            }
        }
        found.sort_by(|a, b| {
            a.distance
                .total_cmp(&b.distance)
                .then(a.kind.cmp(&b.kind))
                .then(a.point.x.total_cmp(&b.point.x))
                .then(a.point.y.total_cmp(&b.point.y))
        });
        found.dedup_by(|a, b| a.kind == b.kind && dist(a.point, b.point) < 1e-12);
        found
    }
}

fn found_lines(
    shapes: &[Shape],
    index: &SpatialIndex<usize>,
    window: &Bounds2,
) -> Vec<(Point2, Point2)> {
    index
        .query(window)
        .into_iter()
        .filter_map(|i| match shapes.get(i) {
            Some(Shape::Line(a, b)) => Some((*a, *b)),
            _ => None,
        })
        .collect()
}

fn within_segments(p: Point2, a: Point2, b: Point2) -> bool {
    let eps = 1e-9;
    p.x >= a.x.min(b.x) - eps
        && p.x <= a.x.max(b.x) + eps
        && p.y >= a.y.min(b.y) - eps
        && p.y <= a.y.max(b.y) + eps
}

/// Ortho: constrains the cursor to the horizontal or vertical axis from `base`, whichever is nearer.
#[must_use]
pub fn ortho(base: Point2, cursor: Point2) -> Point2 {
    if (cursor.x - base.x).abs() >= (cursor.y - base.y).abs() {
        Point2::new(cursor.x, base.y)
    } else {
        Point2::new(base.x, cursor.y)
    }
}

/// Polar tracking: snaps the direction from `base` to the nearest multiple of `increment_deg`
/// when it is within `tolerance_deg`. Returns the constrained point, or `None` if no angle is close enough.
#[must_use]
pub fn polar(
    base: Point2,
    cursor: Point2,
    increment_deg: f64,
    tolerance_deg: f64,
) -> Option<Point2> {
    if !(increment_deg.is_finite() && increment_deg > 0.0) {
        return None;
    }
    let d = dist(base, cursor);
    if d == 0.0 {
        return None;
    }
    let angle = (cursor.y - base.y).atan2(cursor.x - base.x).to_degrees();
    let nearest = (angle / increment_deg).round() * increment_deg;
    if (angle - nearest).abs() > tolerance_deg {
        return None;
    }
    let r = nearest.to_radians();
    Some(Point2::new(base.x + d * r.cos(), base.y + d * r.sin()))
}

/// Object snap tracking: given up to two acquired points, returns the point where a horizontal
/// line from one and a vertical line from the other cross, if the cursor is within `aperture` of it.
#[must_use]
pub fn tracking_point(acquired: &[Point2], cursor: Point2, aperture: f64) -> Option<Point2> {
    let [a, b] = acquired else { return None };
    let candidates = [Point2::new(b.x, a.y), Point2::new(a.x, b.y)];
    candidates
        .into_iter()
        .filter(|p| dist(*p, cursor) <= aperture)
        .min_by(|p, q| dist(*p, cursor).total_cmp(&dist(*q, cursor)))
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn p(x: f64, y: f64) -> Point2 {
        Point2::new(x, y)
    }

    fn all_modes() -> Vec<SnapKind> {
        vec![
            SnapKind::Endpoint,
            SnapKind::Midpoint,
            SnapKind::Center,
            SnapKind::Quadrant,
            SnapKind::Nearest,
            SnapKind::Perpendicular,
            SnapKind::Intersection,
        ]
    }

    #[test]
    fn endpoint_and_midpoint_of_a_line() {
        let idx = SnapIndex::build(vec![Shape::Line(p(0.0, 0.0), p(10.0, 0.0))]);
        let end = idx
            .nearest_snap(p(0.1, 0.1), 0.5, None, &[SnapKind::Endpoint])
            .expect("endpoint");
        assert_eq!(end.point, p(0.0, 0.0));
        let mid = idx
            .nearest_snap(p(5.1, 0.1), 0.5, None, &[SnapKind::Midpoint])
            .expect("midpoint");
        assert_eq!(mid.point, p(5.0, 0.0));
    }

    #[test]
    fn centre_and_quadrants_of_a_circle() {
        let idx = SnapIndex::build(vec![Shape::Circle {
            center: p(0.0, 0.0),
            radius: 2.0,
        }]);
        let c = idx
            .nearest_snap(p(0.1, 0.1), 0.5, None, &[SnapKind::Center])
            .expect("centre");
        assert_eq!(c.point, p(0.0, 0.0));
        let q = idx
            .nearest_snap(p(2.1, 0.0), 0.5, None, &[SnapKind::Quadrant])
            .expect("quadrant");
        assert_eq!(q.point, p(2.0, 0.0));
    }

    #[test]
    fn nearest_and_perpendicular_points_on_a_line() {
        let idx = SnapIndex::build(vec![Shape::Line(p(0.0, 0.0), p(10.0, 0.0))]);
        let n = idx
            .nearest_snap(p(3.0, 0.4), 1.0, None, &[SnapKind::Nearest])
            .expect("nearest");
        assert_eq!(n.point, p(3.0, 0.0));
        let perp = idx
            .nearest_snap(
                p(4.0, 0.4),
                1.0,
                Some(p(4.0, 5.0)),
                &[SnapKind::Perpendicular],
            )
            .expect("perpendicular");
        assert_eq!(perp.point, p(4.0, 0.0));
    }

    #[test]
    fn intersection_of_two_crossing_lines() {
        let idx = SnapIndex::build(vec![
            Shape::Line(p(0.0, 0.0), p(10.0, 10.0)),
            Shape::Line(p(0.0, 10.0), p(10.0, 0.0)),
        ]);
        let hit = idx
            .nearest_snap(p(5.1, 4.9), 0.5, None, &[SnapKind::Intersection])
            .expect("intersection");
        assert!((hit.point.x - 5.0).abs() < 1e-9 && (hit.point.y - 5.0).abs() < 1e-9);
    }

    #[test]
    fn parallel_lines_have_no_intersection() {
        let idx = SnapIndex::build(vec![
            Shape::Line(p(0.0, 0.0), p(10.0, 0.0)),
            Shape::Line(p(0.0, 1.0), p(10.0, 1.0)),
        ]);
        assert!(
            idx.nearest_snap(p(5.0, 0.5), 1.0, None, &[SnapKind::Intersection])
                .is_none()
        );
    }

    #[test]
    fn tab_cycles_through_candidates_nearest_first() {
        let idx = SnapIndex::build(vec![
            Shape::Line(p(0.0, 0.0), p(10.0, 0.0)),
            Shape::Line(p(0.2, 0.0), p(0.2, 5.0)),
        ]);
        let list = idx.all_snaps(p(0.1, 0.0), 1.0, None, &all_modes());
        assert!(list.len() >= 2);
        assert!(list.windows(2).all(|w| w[0].distance <= w[1].distance));
    }

    #[test]
    fn ortho_picks_the_dominant_axis() {
        assert_eq!(ortho(p(0.0, 0.0), p(5.0, 1.0)), p(5.0, 0.0));
        assert_eq!(ortho(p(0.0, 0.0), p(1.0, 5.0)), p(0.0, 5.0));
    }

    #[test]
    fn polar_snaps_to_increments_within_tolerance() {
        let snapped = polar(p(0.0, 0.0), p(10.0, 0.6), 45.0, 5.0).expect("near 0 degrees");
        assert!(
            snapped.y.abs() < 1e-9 && (snapped.x - dist(p(0.0, 0.0), p(10.0, 0.6))).abs() < 1e-9
        );
        assert!(polar(p(0.0, 0.0), p(10.0, 5.0), 45.0, 2.0).is_none());
        assert!(polar(p(0.0, 0.0), p(0.0, 0.0), 45.0, 2.0).is_none());
    }

    #[test]
    fn tracking_finds_the_alignment_point() {
        let acquired = [p(0.0, 0.0), p(5.0, 5.0)];
        assert_eq!(
            tracking_point(&acquired, p(5.1, 0.1), 0.5),
            Some(p(5.0, 0.0))
        );
        assert!(tracking_point(&acquired, p(20.0, 20.0), 0.5).is_none());
        assert!(tracking_point(&[p(0.0, 0.0)], p(0.0, 0.0), 0.5).is_none());
    }

    /// Measures one osnap query over 100 000 lines. Ignored by default; run with
    /// `cargo test -p mcad-cmd -- --ignored --nocapture`. The 8 ms budget is only
    /// judged on reference hardware.
    #[test]
    #[ignore = "latency measurement, run on demand"]
    fn osnap_latency_on_100k_lines() {
        let shapes: Vec<Shape> = (0..100_000)
            .map(|i| {
                let x = f64::from(i % 1000) * 2.0;
                let y = f64::from(i / 1000) * 2.0;
                Shape::Line(p(x, y), p(x + 1.5, y + 0.5))
            })
            .collect();
        let idx = SnapIndex::build(shapes);
        let start = std::time::Instant::now();
        let hit = idx.nearest_snap(p(500.2, 100.1), 0.5, None, &all_modes());
        let elapsed = start.elapsed();
        println!("osnap query over 100k lines: {elapsed:?}, hit: {hit:?}");
        assert!(hit.is_some());
    }
}
