//! The standard solid meshes: closed, outward, and the right volume (3D.7).
#![allow(clippy::expect_used, clippy::unwrap_used)]

use mcad_brep::solids::*;

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs()
}

#[test]
fn box_is_exact() {
    let m = box_mesh(2.0, 3.0, 4.0).unwrap();
    assert_eq!(m.len(), 12);
    assert!(is_closed_oriented(&m));
    assert!((volume(&m) - 24.0).abs() < 1e-12);
    assert!((surface_area(&m) - 2.0 * (6.0 + 8.0 + 12.0)).abs() < 1e-12);
}

#[test]
fn wedge_is_half_a_box() {
    let m = wedge_mesh(2.0, 3.0, 4.0).unwrap();
    assert!(is_closed_oriented(&m));
    assert!((volume(&m) - 12.0).abs() < 1e-12);
}

#[test]
fn cylinder_cone_and_pyramid() {
    let c = cylinder_mesh(2.0, 5.0, 96).unwrap();
    assert!(is_closed_oriented(&c));
    assert!(rel(volume(&c), cylinder_volume(2.0, 5.0)) < 0.001);
    // An inscribed prism is a little smaller than the true cylinder, never larger.
    assert!(volume(&c) < cylinder_volume(2.0, 5.0));

    let cone = frustum_mesh(2.0, 0.0, 6.0, 96).unwrap();
    assert!(is_closed_oriented(&cone));
    assert!(rel(volume(&cone), cone_volume(2.0, 6.0)) < 0.001);

    // A four-sided pyramid with corner radius r has base area 2 r^2.
    let p = frustum_mesh(3.0, 0.0, 6.0, 4).unwrap();
    assert!(is_closed_oriented(&p));
    assert!((volume(&p) - 2.0 * 9.0 * 6.0 / 3.0).abs() < 1e-9);

    // A frustum: exact for a polygonal one (a four-sided frustum).
    let f = frustum_mesh(2.0, 1.0, 3.0, 4).unwrap();
    assert!(is_closed_oriented(&f));
    let (a1, a2): (f64, f64) = (2.0 * 4.0, 2.0 * 1.0);
    assert!((volume(&f) - 3.0 / 3.0 * (a1 + a2 + (a1 * a2).sqrt())).abs() < 1e-9);
}

#[test]
fn sphere_and_torus_converge_on_the_analytic_volume() {
    let s = sphere_mesh(3.0, 64).unwrap();
    assert!(is_closed_oriented(&s));
    assert!(rel(volume(&s), sphere_volume(3.0)) < 0.01);
    assert!(volume(&s) < sphere_volume(3.0));
    let coarse = volume(&sphere_mesh(3.0, 16).unwrap());
    assert!(volume(&s) > coarse, "more segments give a better sphere");

    let t = torus_mesh(5.0, 1.5, 64).unwrap();
    assert!(is_closed_oriented(&t));
    assert!(rel(volume(&t), torus_volume(5.0, 1.5)) < 0.02);
}

#[test]
fn bad_sizes_are_refused() {
    assert_eq!(box_mesh(0.0, 1.0, 1.0), Err(SolidError::BadSize("length")));
    assert!(box_mesh(f64::NAN, 1.0, 1.0).is_err());
    assert!(cylinder_mesh(1.0, -1.0, 12).is_err());
    assert_eq!(cylinder_mesh(1.0, 1.0, 2), Err(SolidError::TooFewSegments));
    assert!(
        torus_mesh(1.0, 2.0, 12).is_err(),
        "a tube fatter than the ring"
    );
    assert!(sphere_mesh(1.0, 2).is_err());
}

#[test]
fn translate_moves_and_keeps_the_volume() {
    let m = translate(&box_mesh(1.0, 1.0, 1.0).unwrap(), [5.0, 6.0, 7.0]);
    assert!((volume(&m) - 1.0).abs() < 1e-12);
    assert!(is_closed_oriented(&m));
    assert!(m.iter().flatten().all(|p| p[0] >= 5.0 && p[2] >= 7.0));
}

#[test]
fn a_flipped_triangle_or_a_hole_is_not_closed_oriented() {
    let mut m = box_mesh(1.0, 1.0, 1.0).unwrap();
    let mut hole = m.clone();
    hole.pop();
    assert!(!is_closed_oriented(&hole));
    m[0].swap(1, 2);
    assert!(!is_closed_oriented(&m));
}

#[test]
fn a_box_shows_twelve_edges_and_a_cylinder_hides_its_facets() {
    let b = box_mesh(1.0, 2.0, 3.0).unwrap();
    assert_eq!(feature_edges(&b, 0.35).len(), 12);
    // 48 sides: each side bends 7.5 degrees, below the 20 degree limit. Only the two rims show.
    let c = cylinder_mesh(1.0, 2.0, 48).unwrap();
    assert_eq!(feature_edges(&c, 20f64.to_radians()).len(), 96);
}
