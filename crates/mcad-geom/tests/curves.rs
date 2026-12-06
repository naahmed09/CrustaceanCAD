//! Property tests for P1.2: curve points lie on the curve, closest points are minimal, and
//! tessellation stays within tolerance.
#![allow(clippy::expect_used)]

use mcad_geom::{Arc2, Curve2, Ellipse2, Point2, Segment2, Vector2, segment_from_bulge};
use proptest::prelude::*;
use std::f64::consts::TAU;

fn coord() -> impl Strategy<Value = f64> {
    -100.0..100.0f64
}

fn arc() -> impl Strategy<Value = Arc2> {
    (coord(), coord(), 0.5..50.0f64, 0.0..TAU, 0.01..TAU).prop_map(|(x, y, r, start, sweep)| Arc2 {
        center: Point2::new(x, y),
        radius: r,
        start,
        end: start + sweep,
    })
}

fn ellipse() -> impl Strategy<Value = Ellipse2> {
    (coord(), coord(), 0.5..50.0f64, 0.0..TAU, 0.2..1.0f64).prop_map(|(x, y, a, ang, ratio)| {
        Ellipse2::full(
            Point2::new(x, y),
            Vector2::new(a * ang.cos(), a * ang.sin()),
            ratio,
        )
    })
}

proptest! {
    #[test]
    fn arc_points_lie_on_the_circle(a in arc(), t in 0.0..1.0f64) {
        let p = a.eval(a.start + a.sweep() * t);
        let d = ((p.x - a.center.x).powi(2) + (p.y - a.center.y).powi(2)).sqrt();
        prop_assert!((d - a.radius).abs() < 1e-9);
    }

    #[test]
    fn arc_closest_point_is_minimal(a in arc(), px in coord(), py in coord()) {
        let p = Point2::new(px, py);
        let (_, q) = a.closest_point(p);
        let d = ((q.x - px).powi(2) + (q.y - py).powi(2)).sqrt();
        // Sample the arc densely; no sample may be closer than the reported point.
        for i in 0..=400 {
            let s = a.eval(a.start + a.sweep() * i as f64 / 400.0);
            let ds = ((s.x - px).powi(2) + (s.y - py).powi(2)).sqrt();
            prop_assert!(d <= ds + 1e-9);
        }
    }

    #[test]
    fn ellipse_points_lie_on_the_ellipse(e in ellipse(), t in 0.0..TAU) {
        // Transform the point into the ellipse frame and check the implicit equation.
        let p = e.eval(t);
        let a = e.major.length();
        let u = Vector2::new(p.x - e.center.x, p.y - e.center.y);
        let along = (u.x * e.major.x + u.y * e.major.y) / a;
        let perp = (-u.x * e.major.y + u.y * e.major.x) / a;
        let r = (along / a).powi(2) + (perp / (a * e.ratio)).powi(2);
        prop_assert!((r - 1.0).abs() < 1e-7);
    }

    #[test]
    fn ellipse_closest_point_is_near_minimal(e in ellipse(), px in coord(), py in coord()) {
        let p = Point2::new(px, py);
        let (_, q) = e.closest_point(p);
        let d = ((q.x - px).powi(2) + (q.y - py).powi(2)).sqrt();
        for i in 0..=720 {
            let s = e.eval(e.start + (e.end - e.start) * i as f64 / 720.0);
            let ds = ((s.x - px).powi(2) + (s.y - py).powi(2)).sqrt();
            prop_assert!(d <= ds + 1e-6, "d={d} ds={ds}");
        }
    }

    #[test]
    fn arc_tessellation_error_within_tolerance(a in arc()) {
        let tol = 0.05;
        let pts = a.tessellate(tol);
        for w in pts.windows(2) {
            let mid = Point2::new((w[0].x + w[1].x) / 2.0, (w[0].y + w[1].y) / 2.0);
            let sag = a.radius - ((mid.x - a.center.x).powi(2) + (mid.y - a.center.y).powi(2)).sqrt();
            prop_assert!(sag <= tol + 1e-9);
        }
    }

    #[test]
    fn bulge_arc_hits_its_endpoints(
        x1 in coord(), y1 in coord(), x2 in coord(), y2 in coord(), b in -5.0..5.0f64,
    ) {
        let p1 = Point2::new(x1, y1);
        let p2 = Point2::new(x2, y2);
        prop_assume!(((x2 - x1).powi(2) + (y2 - y1).powi(2)).sqrt() > 1e-3);
        prop_assume!(b.abs() > 1e-3);
        if let Segment2::Arc(a) = segment_from_bulge(p1, p2, b) {
            let (from, to) = if b > 0.0 { (p1, p2) } else { (p2, p1) };
            let s = a.eval(a.start);
            let e = a.eval(a.end);
            prop_assert!(((s.x - from.x).powi(2) + (s.y - from.y).powi(2)).sqrt() < 1e-6);
            prop_assert!(((e.x - to.x).powi(2) + (e.y - to.y).powi(2)).sqrt() < 1e-6);
        }
    }
}
