//! mcad-geom: f64 geometry for CrustaceanCAD. Points, vectors, tolerances, affine transforms,
//! OCS (object coordinate system) helpers and robust orientation predicates.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

pub mod curve2;
pub mod intersect;
pub mod nurbs;
pub mod ocs;
pub mod predicates;
pub mod tolerance;
pub mod transform;
pub mod vec;

pub use curve2::{
    Arc2, Circle2, Curve2, Ellipse2, LineSeg, Polyline2, Segment2, Vertex2, bulge_from_arc,
    segment_from_bulge,
};
pub use nurbs::{NurbsCurve, NurbsError};
pub use ocs::{arbitrary_axis_x, ocs_basis, ocs_to_wcs, wcs_to_ocs};
pub use predicates::{orient2d, orient3d};
pub use tolerance::Tolerance;
pub use transform::{Affine3, Singular};
pub use vec::{Point2, Point3, Vector2, Vector3};

/// Crate identifier, used by smoke tests and diagnostics.
pub const CRATE_NAME: &str = "mcad-geom";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crate_name_is_set() {
        assert!(!CRATE_NAME.is_empty());
    }

    #[test]
    fn arbitrary_axis_for_z_is_world_x() {
        let x = arbitrary_axis_x(Vector3::new(0.0, 0.0, 1.0));
        assert!((x.x - 1.0).abs() < 1e-12 || (x.x + 1.0).abs() < 1e-12);
        assert!(x.y.abs() < 1e-12 && x.z.abs() < 1e-12);
    }
}
