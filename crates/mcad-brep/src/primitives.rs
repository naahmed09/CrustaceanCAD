//! Primitives on planar geometry (P10.2, partial): EXTRUDE of a planar polygon along any
//! direction not parallel to its plane, and WEDGE (a right-triangle prism).
//!
//! Every face of an extrusion is planar, so the results are exact in the planar model of P10.1.
//! Curved primitives (CYLINDER, CONE, SPHERE, TORUS), REVOLVE, SWEEP and LOFT need curved surface
//! types, which are not in the model yet.
//!
//! The polygon may be non-convex, provided it does not cross itself. Self-intersection is not
//! checked.

use crate::{Body, Point3};

/// Why an extrusion could not be built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrimitiveError {
    /// Fewer than three points.
    TooFewPoints,
    /// The points do not lie in one plane, or have no area.
    NotPlanar,
    /// The direction is zero.
    ZeroDirection,
    /// The direction lies in the polygon's plane, so the solid would have no depth.
    ParallelDirection,
}

impl std::fmt::Display for PrimitiveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PrimitiveError::TooFewPoints => write!(f, "a polygon needs at least 3 points"),
            PrimitiveError::NotPlanar => write!(f, "the polygon is not planar, or has no area"),
            PrimitiveError::ZeroDirection => write!(f, "the extrusion direction is zero"),
            PrimitiveError::ParallelDirection => {
                write!(f, "the extrusion direction lies in the polygon's plane")
            }
        }
    }
}

impl std::error::Error for PrimitiveError {}

fn newell(points: &[Point3]) -> Point3 {
    let mut n = Point3::new(0.0, 0.0, 0.0);
    for (i, p) in points.iter().enumerate() {
        let q = points[(i + 1) % points.len()];
        n.x += (p.y - q.y) * (p.z + q.z);
        n.y += (p.z - q.z) * (p.x + q.x);
        n.z += (p.x - q.x) * (p.y + q.y);
    }
    n
}

fn length(v: Point3) -> f64 {
    v.dot(v).sqrt()
}

/// The area of a planar polygon.
#[must_use]
pub fn polygon_area(points: &[Point3]) -> f64 {
    0.5 * length(newell(points))
}

/// Extrudes a planar polygon along `dir`. The result is a closed body with the bottom polygon
/// (the input, reversed when needed so its normal faces away from `dir`), the top polygon moved by
/// `dir`, and one quad per edge.
///
/// # Errors
///
/// See [`PrimitiveError`].
pub fn extrude(polygon: &[Point3], dir: Point3) -> Result<Body, PrimitiveError> {
    if polygon.len() < 3 {
        return Err(PrimitiveError::TooFewPoints);
    }
    let n = newell(polygon);
    let area2 = length(n);
    if area2 < 1e-12 {
        return Err(PrimitiveError::NotPlanar);
    }
    let nu = Point3::new(n.x / area2, n.y / area2, n.z / area2);
    let dir_len = length(dir);
    if dir_len < 1e-12 {
        return Err(PrimitiveError::ZeroDirection);
    }
    let du = Point3::new(dir.x / dir_len, dir.y / dir_len, dir.z / dir_len);
    let along = nu.dot(du);
    if along.abs() < 1e-9 {
        return Err(PrimitiveError::ParallelDirection);
    }
    let scale = polygon
        .iter()
        .flat_map(|p| [p.x.abs(), p.y.abs(), p.z.abs()])
        .fold(1.0_f64, f64::max);
    let tol = 1e-9 * scale;
    let p0 = polygon[0];
    if polygon.iter().any(|p| p.sub(p0).dot(nu).abs() > tol) {
        return Err(PrimitiveError::NotPlanar);
    }
    let mut base: Vec<Point3> = polygon.to_vec();
    if along < 0.0 {
        base.reverse();
    }
    let sides = base.len();
    let mut vertices = base.clone();
    vertices.extend(
        base.iter()
            .map(|p| Point3::new(p.x + dir.x, p.y + dir.y, p.z + dir.z)),
    );
    let mut faces = Vec::with_capacity(sides + 2);
    faces.push((0..sides).rev().collect::<Vec<_>>());
    faces.push((sides..2 * sides).collect::<Vec<_>>());
    for i in 0..sides {
        let j = (i + 1) % sides;
        faces.push(vec![i, j, sides + j, sides + i]);
    }
    Ok(Body { vertices, faces })
}

/// A WEDGE: a right triangle with legs `width` (along x) and `depth` (along y), extruded by
/// `height` along z.
///
/// # Errors
///
/// Returns [`PrimitiveError::NotPlanar`] when a leg is zero, which leaves no area.
pub fn wedge(width: f64, depth: f64, height: f64) -> Result<Body, PrimitiveError> {
    let tri = [
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(width, 0.0, 0.0),
        Point3::new(0.0, depth, 0.0),
    ];
    extrude(&tri, Point3::new(0.0, 0.0, height))
}
