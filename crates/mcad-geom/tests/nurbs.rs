//! Property tests for P1.3: NURBS evaluation, knot insertion and interpolation.
#![allow(clippy::expect_used)]

use mcad_geom::{Curve2, NurbsCurve, Point2};
use proptest::prelude::*;

fn pt() -> impl Strategy<Value = Point2> {
    (-50.0..50.0f64, -50.0..50.0f64).prop_map(|(x, y)| Point2::new(x, y))
}

proptest! {
    #[test]
    fn circle_nurbs_stays_on_the_circle(t in 0.0..1.0f64, cx in -20.0..20.0f64, r in 0.5..20.0f64) {
        let c = NurbsCurve::circle(Point2::new(cx, 0.0), r);
        let (a, b) = c.domain();
        let p = c.eval(a + (b - a) * t);
        let d = ((p.x - cx).powi(2) + p.y.powi(2)).sqrt();
        prop_assert!((d - r).abs() < 1e-9, "d={d} r={r}");
    }

    #[test]
    fn knot_insertion_preserves_shape(pts in prop::collection::vec(pt(), 4..8), u in 0.05..0.95f64) {
        let n = pts.len();
        let mut knots = vec![0.0; 3];
        let inner = n - 3;
        for i in 1..=inner {
            knots.push(i as f64 / (inner + 1) as f64);
        }
        knots.extend([1.0; 3]);
        let c = NurbsCurve::new(2, knots, pts, vec![]).expect("valid");
        let d = c.insert_knot(u);
        for i in 0..=20 {
            let t = i as f64 / 20.0;
            let a = c.eval(t);
            let b = d.eval(t);
            prop_assert!(((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt() < 1e-7);
        }
    }

    #[test]
    fn interpolation_passes_through_fit_points(pts in prop::collection::vec(pt(), 4..9)) {
        // Require distinct, reasonably spaced points.
        for w in pts.windows(2) {
            prop_assume!((w[1] - w[0]).length() > 1.0);
        }
        let c = NurbsCurve::interpolate(&pts, 3).expect("interpolates");
        // Each fit point is on the curve: its closest point is itself (within solver error).
        for q in &pts {
            let (_, p) = c.closest_point(*q);
            prop_assert!((p - *q).length() < 1e-3, "{p:?} vs {q:?}");
        }
    }

    #[test]
    fn bbox_contains_sampled_points(pts in prop::collection::vec(pt(), 3..7)) {
        let n = pts.len();
        let mut knots = vec![0.0; 3];
        let inner = n - 3;
        for i in 1..=inner {
            knots.push(i as f64 / (inner + 1) as f64);
        }
        knots.extend([1.0; 3]);
        let c = NurbsCurve::new(2, knots, pts, vec![]).expect("valid");
        let (lo, hi) = c.bbox();
        for i in 0..=50 {
            let p = c.eval(i as f64 / 50.0);
            prop_assert!(p.x >= lo.x - 1e-9 && p.x <= hi.x + 1e-9);
            prop_assert!(p.y >= lo.y - 1e-9 && p.y <= hi.y + 1e-9);
        }
    }
}

#[test]
fn rejects_bad_input() {
    let pts = vec![Point2::new(0.0, 0.0), Point2::new(1.0, 1.0)];
    assert!(NurbsCurve::new(2, vec![0.0, 0.0, 1.0, 1.0, 1.0], pts.clone(), vec![]).is_err());
    assert!(NurbsCurve::new(1, vec![0.0, 1.0], pts.clone(), vec![1.0]).is_err());
    assert!(NurbsCurve::new(1, vec![1.0, 0.0, 1.0, 2.0], pts, vec![]).is_err());
}
