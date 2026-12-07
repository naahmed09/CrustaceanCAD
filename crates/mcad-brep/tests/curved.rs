//! Curved solids (P10.2, curved part): validity, topology counts, surface kinds, analytic volumes,
//! revolve convergence, and rejection of broken or degenerate input.

use std::f64::consts::PI;

use mcad_brep::Point3;
use mcad_brep::curved::{
    cylinder, cylinder_volume, frustum, frustum_volume, revolve, revolve_volume, sphere,
    sphere_volume, torus, torus_volume,
};
use mcad_brep::topo::{Solid, Surface, TopoError};
use proptest::prelude::*;

/// A closed circle profile of `n` points around (`major`, 0) with tube radius `minor`, in the
/// (radius, height) form that [`revolve`] takes.
fn circle_profile(major: f64, minor: f64, n: usize) -> Vec<(f64, f64)> {
    (0..n)
        .map(|k| {
            let t = 2.0 * PI * k as f64 / n as f64;
            (major + minor * t.cos(), minor * t.sin())
        })
        .collect()
}

fn valid(s: &Solid) {
    if let Err(e) = s.validate() {
        panic!("solid should validate: {e}");
    }
}

#[test]
fn each_curved_builder_produces_a_valid_solid() {
    valid(&cylinder(2.0, 3.0).expect("cylinder"));
    valid(&frustum(2.0, 1.0, 3.0).expect("frustum narrowing"));
    valid(&frustum(1.0, 2.5, 3.0).expect("frustum widening"));
    valid(&sphere(1.5).expect("sphere"));
    valid(&torus(3.0, 1.0).expect("torus"));
    valid(&revolve(&circle_profile(3.0, 1.0, 64)).expect("revolve"));
}

#[test]
fn cylinder_and_sphere_have_the_expected_records() {
    let c = cylinder(2.0, 3.0).expect("cylinder");
    assert_eq!((c.vertices.len(), c.edges.len(), c.faces.len()), (2, 3, 3));
    assert_eq!(c.shells[0].genus, 0);
    assert!(matches!(c.faces[2].surface, Some(Surface::Cylinder { .. })));
    assert!(!c.is_planar());

    let s = sphere(1.5).expect("sphere");
    assert_eq!((s.vertices.len(), s.edges.len(), s.faces.len()), (1, 1, 2));
    assert!(
        s.faces
            .iter()
            .all(|f| matches!(f.surface, Some(Surface::Sphere { .. })))
    );
}

#[test]
fn torus_has_one_face_and_genus_one() {
    let t = torus(3.0, 1.0).expect("torus");
    assert_eq!((t.vertices.len(), t.edges.len(), t.faces.len()), (1, 2, 1));
    assert_eq!(t.shells[0].genus, 1);
    assert!(matches!(t.faces[0].surface, Some(Surface::Torus { .. })));
}

#[test]
fn frustum_uses_a_cone_unless_its_radii_are_equal() {
    let cone = frustum(2.0, 1.0, 3.0).expect("frustum");
    assert!(matches!(cone.faces[2].surface, Some(Surface::Cone { .. })));
    let straight = frustum(2.0, 2.0, 3.0).expect("frustum");
    assert!(matches!(
        straight.faces[2].surface,
        Some(Surface::Cylinder { .. })
    ));
}

#[test]
fn analytic_volumes_match_the_formulas() {
    assert!((cylinder_volume(2.0, 3.0) - 12.0 * PI).abs() < 1e-12);
    assert!((frustum_volume(2.0, 1.0, 3.0) - 7.0 * PI).abs() < 1e-12);
    assert!((frustum_volume(2.0, 2.0, 3.0) - cylinder_volume(2.0, 3.0)).abs() < 1e-12);
    assert!((sphere_volume(1.5) - 4.5 * PI).abs() < 1e-12);
    assert!((torus_volume(3.0, 1.0) - 6.0 * PI * PI).abs() < 1e-12);
}

#[test]
fn revolve_of_a_64_sided_circle_converges_to_the_torus_volume() {
    let exact = torus_volume(3.0, 1.0);
    let approx = revolve_volume(&circle_profile(3.0, 1.0, 64));
    let rel = (approx - exact).abs() / exact;
    assert!(rel < 0.01, "relative error {rel} is above 1%");
}

#[test]
fn revolve_of_a_rectangle_gives_a_ring() {
    let ring = [(1.0, 0.0), (2.0, 0.0), (2.0, 1.0), (1.0, 1.0)];
    let s = revolve(&ring).expect("ring");
    valid(&s);
    assert_eq!((s.vertices.len(), s.edges.len(), s.faces.len()), (4, 8, 4));
    assert!((revolve_volume(&ring) - 3.0 * PI).abs() < 1e-12);
    // Top and bottom are planes, the two radii are cylinders.
    assert!(matches!(s.faces[0].surface, Some(Surface::Plane { .. })));
    assert!(matches!(s.faces[1].surface, Some(Surface::Cylinder { .. })));
    assert!(matches!(s.faces[2].surface, Some(Surface::Plane { .. })));
    assert!(matches!(s.faces[3].surface, Some(Surface::Cylinder { .. })));
}

#[test]
fn revolve_of_a_slanted_segment_gives_a_cone() {
    let frustum_profile = [(1.0, 0.0), (2.0, 0.0), (1.0, 2.0)];
    let s = revolve(&frustum_profile).expect("cone profile");
    valid(&s);
    assert!(matches!(s.faces[1].surface, Some(Surface::Cone { .. })));
}

#[test]
fn a_moved_vertex_is_off_its_curve() {
    let mut c = cylinder(2.0, 3.0).expect("cylinder");
    c.vertices[1].point = Point3::new(5.0, 0.0, 3.0);
    assert!(matches!(c.validate(), Err(TopoError::OffCurve(_))));
}

#[test]
fn a_wrong_surface_radius_is_off_the_surface() {
    let mut c = cylinder(2.0, 3.0).expect("cylinder");
    c.faces[2].surface = Some(Surface::Cylinder {
        origin: Point3::new(0.0, 0.0, 0.0),
        axis: Point3::new(0.0, 0.0, 1.0),
        radius: 9.0,
    });
    assert_eq!(c.validate(), Err(TopoError::OffSurface(2)));
}

#[test]
fn a_wrong_genus_fails_euler() {
    let mut t = torus(3.0, 1.0).expect("torus");
    t.shells[0].genus = 0;
    assert!(matches!(t.validate(), Err(TopoError::Euler { .. })));
}

#[test]
fn a_flipped_coedge_breaks_its_partner() {
    let mut s = sphere(1.5).expect("sphere");
    s.coedges[0].reversed = !s.coedges[0].reversed;
    assert_eq!(s.validate(), Err(TopoError::PartnerMismatch(0)));
}

#[test]
fn a_degenerate_surface_is_refused() {
    let mut s = sphere(1.5).expect("sphere");
    s.faces[0].surface = Some(Surface::Sphere {
        center: Point3::new(0.0, 0.0, 0.0),
        radius: -1.0,
    });
    assert_eq!(s.validate(), Err(TopoError::Degenerate("sphere radius")));
}

#[test]
fn bad_inputs_are_refused() {
    assert!(matches!(cylinder(0.0, 1.0), Err(TopoError::Degenerate(_))));
    assert!(matches!(cylinder(1.0, -2.0), Err(TopoError::Degenerate(_))));
    assert!(matches!(
        frustum(1.0, 0.0, 2.0),
        Err(TopoError::Degenerate(_))
    ));
    assert!(matches!(sphere(f64::NAN), Err(TopoError::Degenerate(_))));
    assert!(matches!(torus(1.0, 2.0), Err(TopoError::Degenerate(_))));
    assert!(matches!(torus(2.0, 2.0), Err(TopoError::Degenerate(_))));
    assert!(matches!(
        revolve(&[(1.0, 0.0), (2.0, 0.0)]),
        Err(TopoError::Degenerate(_))
    ));
    assert!(matches!(
        revolve(&[(0.0, 0.0), (2.0, 0.0), (2.0, 1.0)]),
        Err(TopoError::Degenerate(_))
    ));
    assert!(matches!(
        revolve(&[(1.0, 0.0), (1.0, 0.0), (2.0, 1.0)]),
        Err(TopoError::Degenerate(_))
    ));
}

proptest! {
    #[test]
    fn random_tori_validate_and_converge(major in 1.5f64..10.0, minor in 0.1f64..1.0) {
        let t = torus(major, minor).expect("torus");
        prop_assert!(t.validate().is_ok());
        let exact = torus_volume(major, minor);
        let approx = revolve_volume(&circle_profile(major, minor, 64));
        prop_assert!((approx - exact).abs() / exact < 0.01);
    }

    #[test]
    fn random_frusta_validate(bottom in 0.1f64..5.0, top in 0.1f64..5.0, height in 0.1f64..5.0) {
        let f = frustum(bottom, top, height).expect("frustum");
        prop_assert!(f.validate().is_ok());
        prop_assert!(frustum_volume(bottom, top, height) > 0.0);
    }
}
