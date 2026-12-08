//! Corner chamfers, hidden-line flatten, and booleans with a polygonal approximation of a
//! cylinder (P11.11 partial). Expected values are analytic where stated; see each test.
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use mcad_brep::blend::{Blend, blend};
use mcad_brep::boolean::{Op, boolean, to_mesh};
use mcad_brep::section::flatten_visible;
use mcad_brep::{Body, Point3};

fn cube(lo: f64, hi: f64) -> Body {
    Body::cuboid(Point3::new(lo, lo, lo), Point3::new(hi, hi, hi))
}

fn vid(body: &Body, x: f64, y: f64, z: f64) -> usize {
    body.vertices
        .iter()
        .position(|p| (p.x - x).abs() < 1e-12 && (p.y - y).abs() < 1e-12 && (p.z - z).abs() < 1e-12)
        .expect("vertex")
}

#[test]
fn three_chamfers_at_one_corner_remove_the_union_of_three_prisms() {
    // Corner at the origin of a 2-cube, chamfer setback 0.5 on the three edges that meet there.
    // Each chamfer removes {x+y<d}, {y+z<d} or {x+z<d} inside the corner. Inclusion-exclusion:
    // 3·d² − 3·(d³/3) + d³·(1/4) = 0.625 + 0.03125 = 0.65625 removed, so 8 − 0.65625 remains.
    let b = cube(0.0, 2.0);
    let o = vid(&b, 0.0, 0.0, 0.0);
    let edges = [
        (o, vid(&b, 2.0, 0.0, 0.0)),
        (o, vid(&b, 0.0, 2.0, 0.0)),
        (o, vid(&b, 0.0, 0.0, 2.0)),
    ];
    let m = blend(&b, &edges, Blend::Chamfer { distance: 0.5 }).expect("corner chamfer");
    assert!(m.is_closed(1e-7), "the result must be closed");
    assert!(
        (m.volume() - 7.34375).abs() < 1e-9,
        "volume {} expected 7.34375",
        m.volume()
    );
}

#[test]
fn hidden_line_flatten_keeps_only_the_top_outline_of_a_cube() {
    // Viewed from +z, the top square is visible and the bottom square lies under it.
    let mesh = to_mesh(&cube(0.0, 2.0)).expect("mesh");
    let segs = flatten_visible(&mesh.triangles, 8);
    let total: f64 = segs
        .iter()
        .map(|(a, b)| ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt())
        .sum();
    assert!(
        (total - 8.0).abs() < 1e-9,
        "visible length {total} expected 8 (top square)"
    );
    for (a, b) in &segs {
        // Every visible piece lies on the square outline, not inside it.
        let on_edge = |p: &[f64; 2]| {
            p[0].abs() < 1e-9
                || (p[0] - 2.0).abs() < 1e-9
                || p[1].abs() < 1e-9
                || (p[1] - 2.0).abs() < 1e-9
        };
        assert!(
            on_edge(a) && on_edge(b),
            "piece {a:?} {b:?} is not on the outline"
        );
    }
}

#[test]
fn a_block_in_front_hides_the_lines_under_it() {
    // A tall block sits on the ground square, and a second cube (lower) is in its shadow
    // from above: its top outline inside the block's footprint is hidden.
    let mut tris = to_mesh(&cube(0.0, 2.0)).expect("mesh").triangles;
    let raised = Body::cuboid(Point3::new(0.5, 0.5, 0.0), Point3::new(1.5, 1.5, 3.0));
    tris.extend(to_mesh(&raised).expect("mesh").triangles);
    let segs = flatten_visible(&tris, 8);
    let total: f64 = segs
        .iter()
        .map(|(a, b)| ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt())
        .sum();
    // Outline of the big cube (8) plus the top of the raised block (4). The big cube's top
    // edges are not under the block (they lie on its outer boundary), so none are hidden.
    assert!(
        (total - 12.0).abs() < 1e-9,
        "visible length {total} expected 12"
    );
}

#[test]
fn boolean_with_a_polygonal_cylinder_has_the_polygon_volume() {
    // A cylinder of radius 1 and height 2 approximated by a 48-sided prism. The prism's volume
    // is (n/2)·r²·sin(2π/n)·h, which is about 0.3 percent below the true π·r²·h here.
    let n = 48usize;
    let r = 1.0;
    let h = 2.0;
    let cyl = Body::prism(n, r, h);
    let block = cube(-2.0, 2.0);
    let m = boolean(&block, &cyl, Op::Subtract).expect("boolean");
    assert!(m.is_closed(1e-7));
    let poly = (n as f64 / 2.0) * r * r * (2.0 * std::f64::consts::PI / n as f64).sin() * h;
    let expected = 64.0 - poly;
    assert!(
        (m.volume() - expected).abs() < 1e-6,
        "volume {} expected {expected}",
        m.volume()
    );
    let true_gap =
        (std::f64::consts::PI * r * r * h - poly).abs() / (std::f64::consts::PI * r * r * h);
    assert!(true_gap < 5e-3, "approximation error {true_gap}");
}
