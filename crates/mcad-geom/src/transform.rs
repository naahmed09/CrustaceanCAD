//! Affine transforms in 3D: a 3x3 linear part plus a translation.

use crate::vec::{Point3, Vector3};

/// An affine transform: `p' = m * p + t`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Affine3 {
    /// Row-major 3x3 linear part.
    pub m: [[f64; 3]; 3],
    /// Translation applied after the linear part.
    pub t: Vector3,
}

/// Returned when a transform has no inverse (its linear part is singular).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Singular;

impl Affine3 {
    /// The identity transform.
    pub const IDENTITY: Self = Self {
        m: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        t: Vector3::new(0.0, 0.0, 0.0),
    };

    /// A pure translation.
    pub const fn translation(t: Vector3) -> Self {
        Self {
            t,
            ..Self::IDENTITY
        }
    }

    /// Applies the transform to a point.
    pub fn apply_point(&self, p: Point3) -> Point3 {
        let v = self.apply_vector(Vector3::new(p.x, p.y, p.z)) + self.t;
        Point3::new(v.x, v.y, v.z)
    }

    /// Applies only the linear part to a vector (translation does not affect vectors).
    pub fn apply_vector(&self, v: Vector3) -> Vector3 {
        let m = &self.m;
        Vector3::new(
            m[0][0] * v.x + m[0][1] * v.y + m[0][2] * v.z,
            m[1][0] * v.x + m[1][1] * v.y + m[1][2] * v.z,
            m[2][0] * v.x + m[2][1] * v.y + m[2][2] * v.z,
        )
    }

    /// Returns `self` followed by `other`: `(other ∘ self)(p)`.
    pub fn then(&self, other: &Affine3) -> Affine3 {
        let mut m = [[0.0; 3]; 3];
        for (i, row) in m.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().enumerate() {
                *cell = (0..3).map(|k| other.m[i][k] * self.m[k][j]).sum();
            }
        }
        let t = other.apply_vector(self.t) + other.t;
        Affine3 { m, t }
    }

    /// The inverse transform, or `Err(Singular)` if the linear part has no inverse.
    pub fn inverse(&self) -> Result<Affine3, Singular> {
        let a = &self.m;
        let det = a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1])
            - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0])
            + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0]);
        if det == 0.0 || !det.is_finite() {
            return Err(Singular);
        }
        let inv_det = 1.0 / det;
        let mut m = [[0.0; 3]; 3];
        m[0][0] = (a[1][1] * a[2][2] - a[1][2] * a[2][1]) * inv_det;
        m[0][1] = (a[0][2] * a[2][1] - a[0][1] * a[2][2]) * inv_det;
        m[0][2] = (a[0][1] * a[1][2] - a[0][2] * a[1][1]) * inv_det;
        m[1][0] = (a[1][2] * a[2][0] - a[1][0] * a[2][2]) * inv_det;
        m[1][1] = (a[0][0] * a[2][2] - a[0][2] * a[2][0]) * inv_det;
        m[1][2] = (a[0][2] * a[1][0] - a[0][0] * a[1][2]) * inv_det;
        m[2][0] = (a[1][0] * a[2][1] - a[1][1] * a[2][0]) * inv_det;
        m[2][1] = (a[0][1] * a[2][0] - a[0][0] * a[2][1]) * inv_det;
        m[2][2] = (a[0][0] * a[1][1] - a[0][1] * a[1][0]) * inv_det;
        let inv = Affine3 {
            m,
            t: Vector3::new(0.0, 0.0, 0.0),
        };
        let t = inv.apply_vector(self.t) * -1.0;
        Ok(Affine3 { m, t })
    }
}
