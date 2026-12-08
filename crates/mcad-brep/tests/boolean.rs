//! Planar booleans (P10.3, first step): fixed cases for overlap, containment, disjoint, touching
//! and coplanar faces, and a property test against analytic box overlaps.

use mcad_brep::boolean::{Mesh, Op, boolean};
use mcad_brep::{Body, Point3};
use proptest::prelude::*;

fn bx(lo: [f64; 3], hi: [f64; 3]) -> Body {
    Body::cuboid(
        Point3::new(lo[0], lo[1], lo[2]),
        Point3::new(hi[0], hi[1], hi[2]),
    )
}

fn run(a: &Body, b: &Body, op: Op) -> Mesh {
    let m = boolean(a, b, op).expect("boolean");
    assert!(m.is_closed(1e-7), "{op:?} result is not closed");
    m
}

fn assert_volume(m: &Mesh, expected: f64) {
    let v = m.volume();
    assert!(
        (v - expected).abs() < 1e-9,
        "volume {v} should be {expected}"
    );
}

#[test]
fn overlapping_boxes() {
    let a = bx([0.0; 3], [2.0; 3]);
    let b = bx([1.0; 3], [3.0; 3]);
    assert_volume(&run(&a, &b, Op::Union), 15.0);
    assert_volume(&run(&a, &b, Op::Intersect), 1.0);
    assert_volume(&run(&a, &b, Op::Subtract), 7.0);
}

#[test]
fn a_box_inside_another() {
    let a = bx([0.0; 3], [4.0; 3]);
    let b = bx([1.0; 3], [2.0; 3]);
    assert_volume(&run(&a, &b, Op::Union), 64.0);
    assert_volume(&run(&a, &b, Op::Intersect), 1.0);
    // A cavity: the outer shell and the inner shell, reversed.
    assert_volume(&run(&a, &b, Op::Subtract), 63.0);
}

#[test]
fn disjoint_boxes() {
    let a = bx([0.0; 3], [1.0; 3]);
    let b = bx([2.0; 3], [3.0; 3]);
    assert_volume(&run(&a, &b, Op::Union), 2.0);
    assert_volume(&run(&a, &b, Op::Intersect), 0.0);
    assert_volume(&run(&a, &b, Op::Subtract), 1.0);
}

#[test]
fn boxes_touching_on_opposite_faces() {
    let a = bx([0.0; 3], [2.0; 3]);
    let b = bx([0.0, 0.0, 2.0], [2.0, 2.0, 4.0]);
    assert_volume(&run(&a, &b, Op::Union), 16.0);
    assert_volume(&run(&a, &b, Op::Intersect), 0.0);
    assert_volume(&run(&a, &b, Op::Subtract), 8.0);
}

#[test]
fn overlapping_boxes_sharing_a_face_plane_on_the_same_side() {
    let a = bx([0.0; 3], [2.0; 3]);
    let b = bx([1.0, 1.0, 0.0], [3.0, 3.0, 2.0]);
    assert_volume(&run(&a, &b, Op::Union), 14.0);
    assert_volume(&run(&a, &b, Op::Intersect), 2.0);
    assert_volume(&run(&a, &b, Op::Subtract), 6.0);
}

#[test]
fn overlapping_boxes_meeting_on_opposite_sides_of_a_plane() {
    let a = bx([0.0; 3], [2.0; 3]);
    let b = bx([1.0, 1.0, 2.0], [3.0, 3.0, 4.0]);
    assert_volume(&run(&a, &b, Op::Union), 16.0);
    assert_volume(&run(&a, &b, Op::Intersect), 0.0);
    assert_volume(&run(&a, &b, Op::Subtract), 8.0);
}

#[test]
fn identical_boxes() {
    let a = bx([0.0; 3], [2.0; 3]);
    let b = a.clone();
    assert_volume(&run(&a, &b, Op::Union), 8.0);
    assert_volume(&run(&a, &b, Op::Intersect), 8.0);
    assert_volume(&run(&a, &b, Op::Subtract), 0.0);
}

#[test]
fn an_open_or_inverted_body_is_refused() {
    let mut a = bx([0.0; 3], [2.0; 3]);
    a.faces.pop();
    let b = bx([1.0; 3], [3.0; 3]);
    assert!(boolean(&a, &b, Op::Union).is_err());
}

fn overlap(a: ([i32; 3], [i32; 3]), b: ([i32; 3], [i32; 3])) -> f64 {
    (0..3)
        .map(|k| {
            let lo = a.0[k].max(b.0[k]);
            let hi = a.1[k].min(b.1[k]);
            f64::from((hi - lo).max(0))
        })
        .product()
}

fn volume_of(b: ([i32; 3], [i32; 3])) -> f64 {
    (0..3).map(|k| f64::from(b.1[k] - b.0[k])).product()
}

prop_compose! {
    fn small_box()(
        x0 in 0i32..3, dx in 1i32..3,
        y0 in 0i32..3, dy in 1i32..3,
        z0 in 0i32..3, dz in 1i32..3,
    ) -> ([i32; 3], [i32; 3]) {
        ([x0, y0, z0], [x0 + dx, y0 + dy, z0 + dz])
    }
}

fn to_body(b: ([i32; 3], [i32; 3])) -> Body {
    let f = |v: [i32; 3]| [f64::from(v[0]), f64::from(v[1]), f64::from(v[2])];
    bx(f(b.0), f(b.1))
}

proptest! {
    /// Integer boxes on a small grid, so that faces are often coplanar. Every result is closed,
    /// the intersection matches the analytic overlap, and inclusion-exclusion holds.
    #[test]
    fn random_integer_boxes_agree_with_analytic_overlaps(a in small_box(), b in small_box()) {
        let (ba, bb) = (to_body(a), to_body(b));
        let inter = overlap(a, b);
        let union_mesh = boolean(&ba, &bb, Op::Union).expect("union");
        let inter_mesh = boolean(&ba, &bb, Op::Intersect).expect("intersect");
        let sub_mesh = boolean(&ba, &bb, Op::Subtract).expect("subtract");
        prop_assert!(union_mesh.is_closed(1e-7));
        prop_assert!(inter_mesh.is_closed(1e-7));
        prop_assert!(sub_mesh.is_closed(1e-7));
        prop_assert!((inter_mesh.volume() - inter).abs() < 1e-9);
        prop_assert!((union_mesh.volume() - (volume_of(a) + volume_of(b) - inter)).abs() < 1e-9);
        prop_assert!((sub_mesh.volume() - (volume_of(a) - inter)).abs() < 1e-9);
    }
}

#[test]
fn a_non_convex_l_prism_against_a_box() {
    use mcad_brep::primitives::extrude;
    let l = [
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(2.0, 0.0, 0.0),
        Point3::new(2.0, 1.0, 0.0),
        Point3::new(1.0, 1.0, 0.0),
        Point3::new(1.0, 2.0, 0.0),
        Point3::new(0.0, 2.0, 0.0),
    ];
    let l_prism = extrude(&l, Point3::new(0.0, 0.0, 1.0)).expect("L prism");
    let a = bx([0.5, 0.5, 0.0], [1.5, 1.5, 1.0]);
    // The L has area 3, and the box overlaps it in 1 - 0.25 = 0.75 of the footprint.
    assert_volume(&run(&l_prism, &a, Op::Union), 3.25);
    assert_volume(&run(&l_prism, &a, Op::Intersect), 0.75);
    assert_volume(&run(&l_prism, &a, Op::Subtract), 2.25);
}

#[test]
fn an_oblique_wedge_against_a_box_satisfies_the_volume_identities() {
    use mcad_brep::primitives::wedge;
    let w = wedge(2.0, 2.0, 2.0).expect("wedge");
    let a = bx([0.5, 0.5, 0.5], [1.5, 1.5, 1.5]);
    let union = run(&w, &a, Op::Union).volume();
    let inter = run(&w, &a, Op::Intersect).volume();
    let sub = run(&w, &a, Op::Subtract).volume();
    let vw = w.volume();
    let va = a.volume();
    assert!(
        (union + inter - vw - va).abs() < 1e-9,
        "inclusion-exclusion"
    );
    assert!((sub + inter - vw).abs() < 1e-9, "difference");
    assert!(
        inter > 0.0 && inter < va,
        "intersection is a proper part of the box"
    );
}
