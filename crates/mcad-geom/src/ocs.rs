//! Object coordinate system (OCS) support, as used by DXF entities.
//!
//! The arbitrary axis algorithm below follows the DXF Reference's published description: the
//! OCS X axis is derived from the extrusion direction, so the same drawing always gets the
//! same OCS. This is what DXF files assume when they store a 2D entity with an extrusion.

use crate::vec::{Point3, Vector3};

/// Threshold below which the extrusion direction is considered "near the Z axis".
const SMALL: f64 = 1.0 / 64.0;

/// Returns the OCS X axis for an extrusion direction `n` (need not be unit length, but must be
/// non-zero). This is the "arbitrary axis algorithm" from the DXF Reference.
pub fn arbitrary_axis_x(n: Vector3) -> Vector3 {
    let world_y = Vector3::new(0.0, 1.0, 0.0);
    let world_z = Vector3::new(0.0, 0.0, 1.0);
    let reference = if n.x.abs() < SMALL && n.y.abs() < SMALL {
        world_y
    } else {
        world_z
    };
    reference
        .cross(n)
        .normalized()
        .unwrap_or(Vector3::new(1.0, 0.0, 0.0))
}

/// Full OCS basis for extrusion `n`: returns `(x, y, z)` unit axes, with `z` = normalized `n`.
/// Returns `None` when `n` is zero.
pub fn ocs_basis(n: Vector3) -> Option<(Vector3, Vector3, Vector3)> {
    let z = n.normalized()?;
    let x = arbitrary_axis_x(z);
    let y = z.cross(x);
    Some((x, y, z))
}

/// Converts an OCS point `(x, y, z)` to WCS, given the OCS origin is at WCS zero.
pub fn ocs_to_wcs(p: Point3, n: Vector3) -> Option<Point3> {
    let (x, y, z) = ocs_basis(n)?;
    Some(Point3::new(0.0, 0.0, 0.0) + x * p.x + y * p.y + z * p.z)
}

/// Converts a WCS point to OCS coordinates for extrusion `n`.
pub fn wcs_to_ocs(p: Point3, n: Vector3) -> Option<Point3> {
    let (x, y, z) = ocs_basis(n)?;
    let d = p - Point3::new(0.0, 0.0, 0.0);
    Some(Point3::new(d.dot(x), d.dot(y), d.dot(z)))
}
