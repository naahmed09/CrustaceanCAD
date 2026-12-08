//! Sections, slices, flatten and mesh editing (P10.7): outline areas, slice volumes, a property
//! test on boxes, and refusals.

use mcad_brep::boolean::{Mesh, to_mesh};
use mcad_brep::primitives::extrude;
use mcad_brep::section::{SectionError, SectionPlane, flatten, flip, section, slice, translate};
use mcad_brep::{Body, Point3};
use proptest::prelude::*;

fn bx(lo: [f64; 3], hi: [f64; 3]) -> Body {
    Body::cuboid(
        Point3::new(lo[0], lo[1], lo[2]),
        Point3::new(hi[0], hi[1], hi[2]),
    )
}

fn mesh(body: &Body) -> Mesh {
    to_mesh(body).expect("mesh")
}

fn plane(origin: [f64; 3], normal: [f64; 3]) -> SectionPlane {
    SectionPlane::new(
        Point3::new(origin[0], origin[1], origin[2]),
        Point3::new(normal[0], normal[1], normal[2]),
    )
    .expect("plane")
}

/// The area of a closed planar loop, by Newell's method.
fn loop_area(points: &[Point3]) -> f64 {
    let mut n = [0.0f64; 3];
    for (i, p) in points.iter().enumerate() {
        let q = points[(i + 1) % points.len()];
        n[0] += (p.y - q.y) * (p.z + q.z);
        n[1] += (p.z - q.z) * (p.x + q.x);
        n[2] += (p.x - q.x) * (p.y + q.y);
    }
    (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt() / 2.0
}

#[test]
fn a_section_through_a_box_is_its_square() {
    let m = mesh(&bx([0.0; 3], [2.0; 3]));
    let loops = section(&m.triangles, &plane([0.0, 0.0, 1.0], [0.0, 0.0, 1.0]));
    assert_eq!(loops.len(), 1);
    assert!(loops[0].closed);
    assert_eq!(loops[0].points.len(), 4);
    assert!((loop_area(&loops[0].points) - 4.0).abs() < 1e-9);
}

#[test]
fn a_section_through_an_l_prism_is_its_l() {
    let l = [
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(2.0, 0.0, 0.0),
        Point3::new(2.0, 1.0, 0.0),
        Point3::new(1.0, 1.0, 0.0),
        Point3::new(1.0, 2.0, 0.0),
        Point3::new(0.0, 2.0, 0.0),
    ];
    let prism = extrude(&l, Point3::new(0.0, 0.0, 1.0)).expect("L prism");
    let m = mesh(&prism);
    let loops = section(&m.triangles, &plane([0.0, 0.0, 0.5], [0.0, 0.0, 1.0]));
    assert_eq!(loops.len(), 1);
    assert!(loops[0].closed);
    assert_eq!(loops[0].points.len(), 6);
    assert!((loop_area(&loops[0].points) - 3.0).abs() < 1e-9);
}

#[test]
fn a_diagonal_section_is_a_rectangle_of_diagonal_by_height() {
    let m = mesh(&bx([0.0; 3], [2.0; 3]));
    let loops = section(&m.triangles, &plane([1.0, 1.0, 0.0], [1.0, 1.0, 0.0]));
    assert_eq!(loops.len(), 1);
    // The plane x + y = 2 cuts the square in a diagonal of length 2√2, over a height of 2.
    let expected = 2.0 * 2f64.sqrt() * 2.0;
    assert!((loop_area(&loops[0].points) - expected).abs() < 1e-9 * expected);
}

#[test]
fn a_plane_that_misses_the_mesh_gives_no_loops() {
    let m = mesh(&bx([0.0; 3], [2.0; 3]));
    assert!(section(&m.triangles, &plane([0.0, 0.0, 5.0], [0.0, 0.0, 1.0])).is_empty());
}

#[test]
fn slicing_a_box_in_half_keeps_either_side() {
    let m = mesh(&bx([0.0; 3], [2.0; 3]));
    let p = plane([0.0, 0.0, 1.0], [0.0, 0.0, 1.0]);
    let above = slice(&m, &p, true).expect("above");
    let below = slice(&m, &p, false).expect("below");
    assert!(above.is_closed(1e-7) && below.is_closed(1e-7));
    assert!(
        (above.volume() - 4.0).abs() < 1e-9,
        "above {}",
        above.volume()
    );
    assert!(
        (below.volume() - 4.0).abs() < 1e-9,
        "below {}",
        below.volume()
    );
}

#[test]
fn an_oblique_slice_of_a_box_keeps_half_of_it() {
    let m = mesh(&bx([0.0; 3], [2.0; 3]));
    let p = plane([1.0, 1.0, 0.0], [1.0, 1.0, 0.0]);
    let kept = slice(&m, &p, false).expect("oblique");
    assert!(kept.is_closed(1e-7));
    // The diagonal plane cuts the square into two equal triangles, so half the volume is kept.
    assert!(
        (kept.volume() - 4.0).abs() < 1e-9,
        "volume {}",
        kept.volume()
    );
}

#[test]
fn flatten_projects_the_box_edges_onto_the_xy_plane() {
    let m = mesh(&bx([0.0; 3], [2.0; 3]));
    let segs = flatten(&m.triangles);
    // A box has twelve edges, each between two faces with different normals.
    assert_eq!(segs.len(), 12);
    for (a, b) in segs {
        for p in [a, b] {
            assert!((0.0..=2.0).contains(&p[0]) && (0.0..=2.0).contains(&p[1]));
        }
    }
}

#[test]
fn flip_reverses_and_translate_keeps_the_volume() {
    let m = mesh(&bx([0.0; 3], [2.0; 3]));
    assert!((flip(&m).volume() + m.volume()).abs() < 1e-9);
    let moved = translate(&m, Point3::new(5.0, -3.0, 2.0));
    assert!((moved.volume() - m.volume()).abs() < 1e-9);
}

#[test]
fn a_zero_normal_is_refused() {
    assert!(matches!(
        SectionPlane::new(Point3::new(0.0, 0.0, 0.0), Point3::new(0.0, 0.0, 0.0)),
        Err(SectionError::Plane(_))
    ));
}

proptest! {
    /// A box cut at height t: the section is the w by d rectangle, and the two slices add up to
    /// the whole box.
    #[test]
    fn box_slices_add_up(w in 1.0f64..4.0, d in 1.0f64..4.0, h in 1.0f64..4.0, frac in 0.1f64..0.9) {
        let body = bx([0.0; 3], [w, d, h]);
        let m = mesh(&body);
        let t = frac * h;
        let p = plane([0.0, 0.0, t], [0.0, 0.0, 1.0]);
        let loops = section(&m.triangles, &p);
        prop_assert_eq!(loops.len(), 1);
        prop_assert!((loop_area(&loops[0].points) - w * d).abs() < 1e-8);
        let above = slice(&m, &p, true).expect("above");
        let below = slice(&m, &p, false).expect("below");
        prop_assert!((above.volume() - w * d * (h - t)).abs() < 1e-7);
        prop_assert!((above.volume() + below.volume() - body.volume()).abs() < 1e-7);
    }
}
