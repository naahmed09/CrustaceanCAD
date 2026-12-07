//! Planar primitives (P10.2): extrusion along any direction, wedges, and volumes checked
//! against analytic values.

use mcad_brep::Point3;
use mcad_brep::primitives::{PrimitiveError, extrude, polygon_area, wedge};
use mcad_brep::topo::Solid;
use proptest::prelude::*;

fn square(side: f64) -> Vec<Point3> {
    vec![
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(side, 0.0, 0.0),
        Point3::new(side, side, 0.0),
        Point3::new(0.0, side, 0.0),
    ]
}

#[test]
fn extruding_a_square_up_gives_a_box() {
    let body = extrude(&square(2.0), Point3::new(0.0, 0.0, 3.0)).expect("builds");
    assert_eq!(body.validate(), Ok(()));
    assert!((body.volume() - 12.0).abs() < 1e-9);
    assert_eq!(Solid::from_body(&body).expect("solid").validate(), Ok(()));
}

#[test]
fn an_oblique_extrusion_keeps_its_volume() {
    // A square extruded along (1, 0, 1) has volume area * height along its normal: 4 * 1 = 4.
    let body = extrude(&square(2.0), Point3::new(1.0, 0.0, 1.0)).expect("builds");
    assert_eq!(body.validate(), Ok(()));
    assert!((body.volume() - 4.0).abs() < 1e-9, "got {}", body.volume());
}

#[test]
fn a_polygon_given_clockwise_still_gives_a_valid_body() {
    let mut cw = square(2.0);
    cw.reverse();
    let body = extrude(&cw, Point3::new(0.0, 0.0, 1.0)).expect("builds");
    assert_eq!(body.validate(), Ok(()));
    assert!((body.volume() - 4.0).abs() < 1e-9);
}

#[test]
fn a_downward_extrusion_is_valid_too() {
    let body = extrude(&square(2.0), Point3::new(0.0, 0.0, -2.0)).expect("builds");
    assert_eq!(body.validate(), Ok(()));
    assert!((body.volume() - 8.0).abs() < 1e-9);
}

#[test]
fn a_wedge_has_half_the_volume_of_its_box() {
    let body = wedge(4.0, 3.0, 5.0).expect("builds");
    assert_eq!(body.validate(), Ok(()));
    assert!((body.volume() - 30.0).abs() < 1e-9);
    assert_eq!(body.faces.len(), 5);
}

#[test]
fn bad_input_is_refused() {
    assert_eq!(
        extrude(&square(1.0)[..2], Point3::new(0.0, 0.0, 1.0)),
        Err(PrimitiveError::TooFewPoints)
    );
    assert_eq!(
        extrude(&square(1.0), Point3::new(0.0, 0.0, 0.0)),
        Err(PrimitiveError::ZeroDirection)
    );
    assert_eq!(
        extrude(&square(1.0), Point3::new(1.0, 0.0, 0.0)),
        Err(PrimitiveError::ParallelDirection)
    );
    let mut bent = square(1.0);
    bent[2].z = 0.5;
    assert_eq!(
        extrude(&bent, Point3::new(0.0, 0.0, 1.0)),
        Err(PrimitiveError::NotPlanar)
    );
    assert_eq!(wedge(0.0, 1.0, 1.0), Err(PrimitiveError::NotPlanar));
}

#[test]
fn polygon_area_matches_the_formula() {
    assert!((polygon_area(&square(3.0)) - 9.0).abs() < 1e-12);
}

proptest! {
    #[test]
    fn random_tilted_extrusions_are_valid_with_the_expected_volume(
        side in 0.5f64..5.0,
        dx in -3.0f64..3.0, dy in -3.0f64..3.0, dz in 0.5f64..4.0,
    ) {
        let poly = square(side);
        let dir = Point3::new(dx, dy, dz);
        let body = extrude(&poly, dir).expect("builds");
        prop_assert_eq!(body.validate(), Ok(()));
        prop_assert_eq!(Solid::from_body(&body).expect("solid").validate(), Ok(()));
        // Volume = area times the height of the prism measured along the normal.
        let expected = side * side * dz;
        prop_assert!((body.volume() - expected).abs() < 1e-6 * (1.0 + expected));
    }
}
