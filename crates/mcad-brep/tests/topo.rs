//! Full topology (P10.1): counts, geometry binding, volume, and rejection of broken links.

use mcad_brep::topo::{Solid, Surface, TopoError};
use mcad_brep::{Body, Point3};
use proptest::prelude::*;

fn cuboid() -> Solid {
    let body = Body::cuboid(Point3::new(0.0, 0.0, 0.0), Point3::new(2.0, 3.0, 4.0));
    Solid::from_body(&body).expect("builds")
}

#[test]
fn a_cuboid_has_the_expected_records_and_validates() {
    let s = cuboid();
    assert_eq!(s.vertices.len(), 8);
    assert_eq!(s.edges.len(), 12);
    assert_eq!(s.coedges.len(), 24);
    assert_eq!(s.loops.len(), 6);
    assert_eq!(s.faces.len(), 6);
    assert_eq!(s.shells.len(), 1);
    assert_eq!(s.lumps.len(), 1);
    assert_eq!(s.validate(), Ok(()));
}

#[test]
fn every_face_is_bound_to_a_plane_and_every_edge_to_a_line() {
    let s = cuboid();
    assert!(
        s.faces
            .iter()
            .all(|f| matches!(f.surface, Some(Surface::Plane { .. })))
    );
    assert!(s.edges.iter().all(|e| e.curve.is_some()));
}

#[test]
fn face_normals_point_away_from_the_centre() {
    let s = cuboid();
    let centre = Point3::new(1.0, 1.5, 2.0);
    for face in &s.faces {
        let Some(Surface::Plane { origin, normal }) = &face.surface else {
            panic!("unbound face");
        };
        let out = (origin.x - centre.x) * normal.x
            + (origin.y - centre.y) * normal.y
            + (origin.z - centre.z) * normal.z;
        assert!(out > 0.0, "a normal points inward");
    }
}

#[test]
fn the_volume_matches_the_spike_body() {
    let body = Body::cuboid(Point3::new(-1.0, 0.0, 2.0), Point3::new(2.0, 3.0, 4.5));
    let s = Solid::from_body(&body).expect("builds");
    assert!((s.volume() - body.volume()).abs() < 1e-9);
    assert!((s.volume() - 3.0 * 3.0 * 2.5).abs() < 1e-9);
}

#[test]
fn a_broken_partner_is_refused() {
    let mut s = cuboid();
    let other = s.coedges[0].partner;
    s.coedges[0].partner = (other + 1) % s.coedges.len();
    assert!(matches!(s.validate(), Err(TopoError::PartnerMismatch(_))));
}

#[test]
fn a_broken_loop_link_is_refused() {
    let mut s = cuboid();
    s.coedges[2].next = 0;
    assert!(s.validate().is_err());
}

#[test]
fn a_vertex_moved_off_its_plane_is_refused() {
    let mut s = cuboid();
    let v = s.edges[0].start;
    s.vertices[v].point.z += 0.5;
    assert!(s.validate().is_err());
}

#[test]
fn a_face_missing_from_its_shell_is_refused() {
    let mut s = cuboid();
    s.shells[0].faces.pop();
    assert!(matches!(
        s.validate(),
        Err(TopoError::ShellMembership(_)) | Err(TopoError::Euler { .. })
    ));
}

#[test]
fn a_dangling_index_is_refused() {
    let mut s = cuboid();
    s.faces[0].loops = vec![999];
    assert!(matches!(s.validate(), Err(TopoError::BadIndex { .. })));
}

#[test]
fn a_bad_body_does_not_build() {
    let mut body = Body::cuboid(Point3::new(0.0, 0.0, 0.0), Point3::new(1.0, 1.0, 1.0));
    body.faces.pop();
    assert!(matches!(Solid::from_body(&body), Err(TopoError::Body(_))));
}

proptest! {
    #[test]
    fn random_prisms_build_validate_and_match_the_spike_volume(
        sides in 3usize..30, radius in 0.1f64..10.0, height in 0.1f64..10.0,
    ) {
        let body = Body::prism(sides, radius, height);
        let s = Solid::from_body(&body).expect("builds");
        prop_assert_eq!(s.validate(), Ok(()));
        prop_assert_eq!(s.vertices.len(), 2 * sides);
        prop_assert_eq!(s.edges.len(), 3 * sides);
        prop_assert_eq!(s.faces.len(), sides + 2);
        prop_assert!((s.volume() - body.volume()).abs() < 1e-6 * (1.0 + body.volume()));
    }
}
