//! Topology spike (P10.0): valid closed bodies, analytic volumes, and rejected broken bodies.

use mcad_brep::{Body, Point3, TopologyError};
use proptest::prelude::*;

#[test]
fn a_cuboid_is_a_valid_closed_body_with_the_right_counts() {
    let b = Body::cuboid(Point3::new(0.0, 0.0, 0.0), Point3::new(2.0, 3.0, 4.0));
    assert_eq!(b.validate(), Ok(()));
    assert_eq!(b.vertices.len(), 8);
    assert_eq!(b.faces.len(), 6);
}

#[test]
fn a_cuboid_volume_matches_the_analytic_value_and_is_positive() {
    let b = Body::cuboid(Point3::new(-1.0, 0.0, 2.0), Point3::new(2.0, 3.0, 4.5));
    let expected = 3.0 * 3.0 * 2.5;
    assert!((b.volume() - expected).abs() < 1e-9, "got {}", b.volume());
}

#[test]
fn a_prism_is_valid_and_its_volume_matches_the_polygon_area_times_height() {
    for sides in 3..=24 {
        let radius = 2.0;
        let height = 5.0;
        let b = Body::prism(sides, radius, height);
        assert_eq!(b.validate(), Ok(()), "sides {sides}");
        let area =
            0.5 * sides as f64 * radius * radius * (std::f64::consts::TAU / sides as f64).sin();
        assert!(
            (b.volume() - area * height).abs() < 1e-9,
            "sides {sides}: {}",
            b.volume()
        );
    }
}

#[test]
fn a_degenerate_prism_is_empty() {
    assert_eq!(Body::prism(2, 1.0, 1.0), Body::default());
}

#[test]
fn a_missing_face_leaves_an_open_surface() {
    let mut b = Body::cuboid(Point3::new(0.0, 0.0, 0.0), Point3::new(1.0, 1.0, 1.0));
    b.faces.pop();
    assert!(matches!(
        b.validate(),
        Err(TopologyError::NotClosedOrOriented { .. }) | Err(TopologyError::Euler { .. })
    ));
}

#[test]
fn a_flipped_face_breaks_orientation() {
    let mut b = Body::cuboid(Point3::new(0.0, 0.0, 0.0), Point3::new(1.0, 1.0, 1.0));
    b.faces[0].reverse();
    assert!(matches!(
        b.validate(),
        Err(TopologyError::NotClosedOrOriented { .. })
    ));
}

#[test]
fn a_bad_ring_is_refused() {
    let mut b = Body::cuboid(Point3::new(0.0, 0.0, 0.0), Point3::new(1.0, 1.0, 1.0));
    b.faces[1] = vec![4, 5, 99];
    assert_eq!(b.validate(), Err(TopologyError::BadRing { face: 1 }));
    b.faces[1] = vec![4, 5, 5, 6];
    assert_eq!(b.validate(), Err(TopologyError::BadRing { face: 1 }));
    b.faces[1] = vec![4, 5];
    assert_eq!(b.validate(), Err(TopologyError::FaceTooSmall { face: 1 }));
}

#[test]
fn an_unused_vertex_is_refused() {
    let mut b = Body::cuboid(Point3::new(0.0, 0.0, 0.0), Point3::new(1.0, 1.0, 1.0));
    b.vertices.push(Point3::new(9.0, 9.0, 9.0));
    assert_eq!(b.validate(), Err(TopologyError::UnusedVertex(8)));
}

proptest! {
    #[test]
    fn random_boxes_are_valid_with_positive_volume(
        x in 0.1f64..10.0, y in 0.1f64..10.0, z in 0.1f64..10.0,
    ) {
        let b = Body::cuboid(Point3::new(0.0, 0.0, 0.0), Point3::new(x, y, z));
        prop_assert_eq!(b.validate(), Ok(()));
        prop_assert!((b.volume() - x * y * z).abs() < 1e-6 * (1.0 + x * y * z));
    }

    #[test]
    fn random_prisms_are_valid(sides in 3usize..40, radius in 0.1f64..10.0, height in 0.1f64..10.0) {
        let b = Body::prism(sides, radius, height);
        prop_assert_eq!(b.validate(), Ok(()));
        prop_assert!(b.volume() > 0.0);
    }
}
