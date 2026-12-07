//! SWEEP (a turn about Z) and LOFT (ruled, triangulated, planar faces): validity, counts,
//! volumes, corruption, and refusals.

use std::f64::consts::PI;

use mcad_brep::Point3;
use mcad_brep::curved::{loft, revolve_volume, sweep, sweep_volume, torus_volume};
use mcad_brep::topo::{Solid, Surface, TopoError};

fn circle_profile(major: f64, minor: f64, n: usize) -> Vec<(f64, f64)> {
    (0..n)
        .map(|k| {
            let t = 2.0 * PI * k as f64 / n as f64;
            (major + minor * t.cos(), minor * t.sin())
        })
        .collect()
}

fn ring() -> Vec<(f64, f64)> {
    vec![(1.0, 0.0), (2.0, 0.0), (2.0, 1.0), (1.0, 1.0)]
}

fn square(side: f64, z: f64, dx: f64, dy: f64) -> Vec<Point3> {
    vec![
        Point3::new(dx, dy, z),
        Point3::new(dx + side, dy, z),
        Point3::new(dx + side, dy + side, z),
        Point3::new(dx, dy + side, z),
    ]
}

fn valid(s: &Solid) {
    if let Err(e) = s.validate() {
        panic!("solid should validate: {e}");
    }
}

#[test]
fn a_half_turn_of_a_rectangle_is_a_valid_ball() {
    let s = sweep(&ring(), PI).expect("sweep");
    valid(&s);
    assert_eq!((s.vertices.len(), s.edges.len(), s.faces.len()), (8, 12, 6));
    assert_eq!(s.shells[0].genus, 0);
    assert!((sweep_volume(&ring(), PI) - 1.5 * PI).abs() < 1e-12);
    // Half of the full ring volume, which is 3π.
    assert!((sweep_volume(&ring(), PI) * 2.0 - 3.0 * PI).abs() < 1e-12);
}

#[test]
fn a_full_sweep_matches_revolve_volume() {
    let profile = circle_profile(3.0, 1.0, 64);
    let almost_full = sweep_volume(&profile, 2.0 * PI - 1e-9);
    assert!((almost_full - revolve_volume(&profile)).abs() / revolve_volume(&profile) < 1e-6);
}

#[test]
fn a_half_sweep_of_a_64_sided_circle_is_half_a_torus() {
    let profile = circle_profile(3.0, 1.0, 64);
    let s = sweep(&profile, PI).expect("sweep");
    valid(&s);
    let exact = torus_volume(3.0, 1.0) / 2.0;
    let rel = (sweep_volume(&profile, PI) - exact).abs() / exact;
    assert!(rel < 0.01, "relative error {rel} is above 1%");
}

#[test]
fn sweep_has_cylinder_cone_and_cap_faces() {
    let s = sweep(&[(1.0, 0.0), (2.0, 0.0), (1.0, 2.0)], PI / 2.0).expect("sweep");
    valid(&s);
    assert!(matches!(s.faces[1].surface, Some(Surface::Cone { .. })));
    // The two caps are planes, and they are the last two faces.
    assert!(matches!(s.faces[3].surface, Some(Surface::Plane { .. })));
    assert!(matches!(s.faces[4].surface, Some(Surface::Plane { .. })));
}

#[test]
fn a_flipped_coedge_in_a_sweep_is_refused() {
    let mut s = sweep(&ring(), PI).expect("sweep");
    s.coedges[0].reversed = !s.coedges[0].reversed;
    assert_eq!(s.validate(), Err(TopoError::PartnerMismatch(0)));
}

#[test]
fn a_bad_sweep_angle_is_refused() {
    assert!(matches!(sweep(&ring(), 0.0), Err(TopoError::Degenerate(_))));
    assert!(matches!(
        sweep(&ring(), 2.0 * PI),
        Err(TopoError::Degenerate(_))
    ));
    assert!(matches!(
        sweep(&ring(), -1.0),
        Err(TopoError::Degenerate(_))
    ));
    assert!(matches!(
        sweep(&[(1.0, 0.0), (2.0, 0.0)], PI),
        Err(TopoError::Degenerate(_))
    ));
}

#[test]
fn a_square_frustum_loft_has_the_pyramid_frustum_volume() {
    let bottom = square(2.0, 0.0, 0.0, 0.0);
    let top = square(1.0, 3.0, 0.0, 0.0);
    let s = loft(&bottom, &top).expect("loft");
    valid(&s);
    assert_eq!(
        (s.vertices.len(), s.edges.len(), s.faces.len()),
        (8, 16, 10)
    );
    assert!(s.is_planar());
    // h/3 (A1 + A2 + sqrt(A1 A2)) = 3/3 (4 + 1 + 2) = 7
    assert!((s.volume().abs() - 7.0).abs() < 1e-9);
}

#[test]
fn a_shifted_top_keeps_the_same_volume() {
    let bottom = square(2.0, 0.0, 0.0, 0.0);
    let top = square(1.0, 3.0, 0.5, 0.3);
    let s = loft(&bottom, &top).expect("loft");
    valid(&s);
    assert!((s.volume().abs() - 7.0).abs() < 1e-9);
}

#[test]
fn a_non_planar_loft_cap_is_refused() {
    let mut bottom = square(2.0, 0.0, 0.0, 0.0);
    bottom[2].z = 0.5;
    let top = square(1.0, 3.0, 0.0, 0.0);
    assert!(matches!(loft(&bottom, &top), Err(TopoError::Degenerate(_))));
}

#[test]
fn mismatched_or_short_loft_profiles_are_refused() {
    let bottom = square(2.0, 0.0, 0.0, 0.0);
    let three = &bottom[..3];
    assert!(matches!(
        loft(&bottom, three),
        Err(TopoError::Degenerate(_))
    ));
    assert!(matches!(
        loft(&bottom[..2], &bottom[..2]),
        Err(TopoError::Degenerate(_))
    ));
}

#[test]
fn a_moved_loft_vertex_is_refused() {
    let mut s = loft(&square(2.0, 0.0, 0.0, 0.0), &square(1.0, 3.0, 0.0, 0.0)).expect("loft");
    s.vertices[5].point = Point3::new(9.0, 9.0, 9.0);
    assert!(s.validate().is_err());
}
