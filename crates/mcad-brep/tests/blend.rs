//! Edge blends (P10.4, first step): chamfer and round volumes on box and prism edges, several
//! edges, refusals, and a property test on chamfers.

use std::f64::consts::PI;

use mcad_brep::blend::{Blend, BlendError, blend};
use mcad_brep::primitives::extrude;
use mcad_brep::{Body, Point3};
use proptest::prelude::*;

fn bx(lo: [f64; 3], hi: [f64; 3]) -> Body {
    Body::cuboid(
        Point3::new(lo[0], lo[1], lo[2]),
        Point3::new(hi[0], hi[1], hi[2]),
    )
}

fn vid(body: &Body, x: f64, y: f64, z: f64) -> usize {
    body.vertices
        .iter()
        .position(|p| (p.x - x).abs() < 1e-12 && (p.y - y).abs() < 1e-12 && (p.z - z).abs() < 1e-12)
        .expect("vertex")
}

fn edge(body: &Body, a: (f64, f64, f64), b: (f64, f64, f64)) -> (usize, usize) {
    (vid(body, a.0, a.1, a.2), vid(body, b.0, b.1, b.2))
}

#[test]
fn chamfer_on_a_box_edge_removes_a_triangular_prism() {
    let b = bx([0.0; 3], [2.0; 3]);
    let e = edge(&b, (0.0, 0.0, 0.0), (0.0, 0.0, 2.0));
    let m = blend(&b, &[e], Blend::Chamfer { distance: 0.5 }).expect("chamfer");
    assert!(m.is_closed(1e-7));
    // Triangle area d²/2 = 0.125, times edge length 2.
    assert!(
        (m.volume() - (8.0 - 0.25)).abs() < 1e-9,
        "volume {}",
        m.volume()
    );
}

#[test]
fn round_on_a_box_edge_removes_the_corner_outside_the_arc() {
    let b = bx([0.0; 3], [2.0; 3]);
    let e = edge(&b, (0.0, 0.0, 0.0), (0.0, 0.0, 2.0));
    let r = 0.5;
    let m = blend(
        &b,
        &[e],
        Blend::Round {
            radius: r,
            segments: 16,
        },
    )
    .expect("round");
    assert!(m.is_closed(1e-7));
    let removed_exact = r * r * (1.0 - PI / 4.0) * 2.0;
    let removed = 8.0 - m.volume();
    let rel = (removed - removed_exact).abs() / removed_exact;
    assert!(rel < 0.015, "relative error {rel} in the removed volume");
}

#[test]
fn two_non_adjacent_edges_remove_both_prisms() {
    let b = bx([0.0; 3], [2.0; 3]);
    let e1 = edge(&b, (0.0, 0.0, 0.0), (0.0, 0.0, 2.0));
    let e2 = edge(&b, (2.0, 2.0, 0.0), (2.0, 2.0, 2.0));
    let m = blend(&b, &[e1, e2], Blend::Chamfer { distance: 0.5 }).expect("two chamfers");
    assert!(m.is_closed(1e-7));
    assert!(
        (m.volume() - (8.0 - 0.5)).abs() < 1e-9,
        "volume {}",
        m.volume()
    );
}

#[test]
fn a_concave_edge_is_refused() {
    let l = [
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(2.0, 0.0, 0.0),
        Point3::new(2.0, 1.0, 0.0),
        Point3::new(1.0, 1.0, 0.0),
        Point3::new(1.0, 2.0, 0.0),
        Point3::new(0.0, 2.0, 0.0),
    ];
    let prism = extrude(&l, Point3::new(0.0, 0.0, 1.0)).expect("L prism");
    let e = edge(&prism, (1.0, 1.0, 0.0), (1.0, 1.0, 1.0));
    assert!(matches!(
        blend(&prism, &[e], Blend::Chamfer { distance: 0.2 }),
        Err(BlendError::Concave(_, _))
    ));
}

#[test]
fn a_pair_that_is_not_an_edge_is_refused() {
    let b = bx([0.0; 3], [2.0; 3]);
    let diagonal = edge(&b, (0.0, 0.0, 0.0), (2.0, 2.0, 2.0));
    assert!(matches!(
        blend(&b, &[diagonal], Blend::Chamfer { distance: 0.5 }),
        Err(BlendError::NoSuchEdge(_, _))
    ));
}

#[test]
fn bad_parameters_are_refused() {
    let b = bx([0.0; 3], [2.0; 3]);
    let e = edge(&b, (0.0, 0.0, 0.0), (0.0, 0.0, 2.0));
    assert!(matches!(
        blend(&b, &[e], Blend::Chamfer { distance: 0.0 }),
        Err(BlendError::Degenerate(_))
    ));
    assert!(matches!(
        blend(
            &b,
            &[e],
            Blend::Round {
                radius: -1.0,
                segments: 4
            }
        ),
        Err(BlendError::Degenerate(_))
    ));
    assert!(matches!(
        blend(&b, &[], Blend::Chamfer { distance: 0.5 }),
        Err(BlendError::Degenerate(_))
    ));
}

proptest! {
    /// A chamfer on the vertical edge at the origin of a random box removes d²/2 times the edge
    /// length, for any setback d smaller than both perpendicular sides.
    #[test]
    fn chamfer_volume_matches_the_prism(w in 1.0f64..4.0, dpt in 1.0f64..4.0, h in 1.0f64..4.0, frac in 0.1f64..0.9) {
        let b = bx([0.0; 3], [w, dpt, h]);
        let d = frac * w.min(dpt);
        let e = edge(&b, (0.0, 0.0, 0.0), (0.0, 0.0, h));
        let m = blend(&b, &[e], Blend::Chamfer { distance: d }).expect("chamfer");
        prop_assert!(m.is_closed(1e-7));
        let expected = w * dpt * h - d * d / 2.0 * h;
        prop_assert!((m.volume() - expected).abs() < 1e-8);
    }
}
