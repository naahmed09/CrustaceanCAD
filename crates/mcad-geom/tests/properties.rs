//! Property tests for P1.1: transforms, OCS round trips and predicate exactness.
#![allow(clippy::expect_used)]

use mcad_geom::{Affine3, Point2, Point3, Vector3, ocs_to_wcs, orient2d, wcs_to_ocs};
use proptest::prelude::*;

fn finite() -> impl Strategy<Value = f64> {
    -1.0e3..1.0e3f64
}

fn vec3() -> impl Strategy<Value = Vector3> {
    (finite(), finite(), finite()).prop_map(|(x, y, z)| Vector3::new(x, y, z))
}

fn point3() -> impl Strategy<Value = Point3> {
    (finite(), finite(), finite()).prop_map(|(x, y, z)| Point3::new(x, y, z))
}

/// A random well-conditioned affine transform (diagonal dominant keeps det away from 0).
fn affine() -> impl Strategy<Value = Affine3> {
    (prop::array::uniform9(-1.0..1.0f64), vec3()).prop_map(|(v, t)| {
        let mut m = [[0.0; 3]; 3];
        for (i, row) in m.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().enumerate() {
                *cell = v[i * 3 + j] + if i == j { 3.0 } else { 0.0 };
            }
        }
        Affine3 { m, t }
    })
}

fn close(a: Point3, b: Point3, tol: f64) -> bool {
    (a.x - b.x).abs() <= tol && (a.y - b.y).abs() <= tol && (a.z - b.z).abs() <= tol
}

proptest! {
    #[test]
    fn transform_inverse_round_trips(t in affine(), p in point3()) {
        let inv = t.inverse().expect("well-conditioned");
        let back = inv.apply_point(t.apply_point(p));
        prop_assert!(close(back, p, 1e-6), "{back:?} != {p:?}");
    }

    #[test]
    fn composing_with_inverse_is_identity(t in affine()) {
        let inv = t.inverse().expect("well-conditioned");
        let id = t.then(&inv);
        for (i, row) in id.m.iter().enumerate() {
            for (j, &cell) in row.iter().enumerate() {
                let want = if i == j { 1.0 } else { 0.0 };
                prop_assert!((cell - want).abs() < 1e-8);
            }
        }
        prop_assert!(id.t.length() < 1e-6);
    }

    #[test]
    fn ocs_round_trips(n in vec3(), p in point3()) {
        prop_assume!(n.length() > 1e-3);
        let wcs = ocs_to_wcs(p, n).expect("nonzero extrusion");
        let ocs = wcs_to_ocs(wcs, n).expect("nonzero extrusion");
        prop_assert!(close(ocs, p, 1e-6), "{ocs:?} != {p:?}");
    }

    #[test]
    fn orient2d_matches_exact_integer_reference(
        ax in -1000i64..1000, ay in -1000i64..1000,
        bx in -1000i64..1000, by in -1000i64..1000,
        cx in -1000i64..1000, cy in -1000i64..1000,
    ) {
        let cross = (bx - ax) as i128 * (cy - ay) as i128 - (by - ay) as i128 * (cx - ax) as i128;
        let want = cross.signum() as i8;
        let got = orient2d(
            Point2::new(ax as f64, ay as f64),
            Point2::new(bx as f64, by as f64),
            Point2::new(cx as f64, cy as f64),
        );
        prop_assert_eq!(got, want);
    }
}
