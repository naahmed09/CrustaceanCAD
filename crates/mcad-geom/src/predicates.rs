//! Robust orientation predicates (Shewchuk's adaptive method, via the `robust` crate).
//! Sign convention: positive when the points turn counter-clockwise, negative when clockwise,
//! zero when collinear (or coplanar for `orient3d`). The sign is exact, not approximate.

use crate::vec::{Point2, Point3};

/// Exact orientation sign of three 2D points: +1 counter-clockwise, -1 clockwise, 0 collinear.
pub fn orient2d(a: Point2, b: Point2, c: Point2) -> i8 {
    sign(robust::orient2d(coord(a), coord(b), coord(c)))
}

/// Exact orientation of four 3D points: the sign of the signed volume of tetrahedron abcd.
pub fn orient3d(a: Point3, b: Point3, c: Point3, d: Point3) -> i8 {
    sign(robust::orient3d(coord3(a), coord3(b), coord3(c), coord3(d)))
}

fn coord(p: Point2) -> robust::Coord<f64> {
    robust::Coord { x: p.x, y: p.y }
}

fn coord3(p: Point3) -> robust::Coord3D<f64> {
    robust::Coord3D {
        x: p.x,
        y: p.y,
        z: p.z,
    }
}

fn sign(v: f64) -> i8 {
    if v > 0.0 {
        1
    } else if v < 0.0 {
        -1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orient2d_signs() {
        let o = Point2::new(0.0, 0.0);
        assert_eq!(orient2d(o, Point2::new(1.0, 0.0), Point2::new(0.0, 1.0)), 1);
        assert_eq!(
            orient2d(o, Point2::new(0.0, 1.0), Point2::new(1.0, 0.0)),
            -1
        );
        assert_eq!(orient2d(o, Point2::new(1.0, 1.0), Point2::new(2.0, 2.0)), 0);
    }

    #[test]
    fn orient3d_detects_coplanar() {
        let a = Point3::new(0.0, 0.0, 0.0);
        let b = Point3::new(1.0, 0.0, 0.0);
        let c = Point3::new(0.0, 1.0, 0.0);
        assert_eq!(orient3d(a, b, c, Point3::new(0.3, 0.3, 0.0)), 0);
        assert_ne!(orient3d(a, b, c, Point3::new(0.3, 0.3, 1.0)), 0);
    }
}
