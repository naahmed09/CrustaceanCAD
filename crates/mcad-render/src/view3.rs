//! 3D camera for P10.6: an orbit camera about a target, with perspective or orthographic
//! projection. World up is +Z. Points are plain `[f64; 3]` arrays, so the module does not depend
//! on the B-rep crate.
//!
//! Not done: near-plane clipping (the renderer skips triangles that touch the camera's plane),
//! roll, and interactive input handling.

/// How points are projected onto the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Projection {
    /// Perspective with a vertical field of view in radians.
    Perspective {
        /// The full vertical field of view, in radians, in (0, π).
        fov_y: f64,
    },
    /// Orthographic with a visible world height.
    Orthographic {
        /// The world height visible across the full frame height.
        height: f64,
    },
}

/// A point projected to the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenPoint {
    /// Pixels from the left edge.
    pub x: f64,
    /// Pixels from the top edge, growing downwards.
    pub y: f64,
    /// Distance in front of the eye along the view direction.
    pub depth: f64,
}

/// An orbit camera. The eye sits at `distance` from `target`, at the given yaw (about +Z) and
/// pitch (up from the horizontal).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera3 {
    target: [f64; 3],
    distance: f64,
    yaw: f64,
    pitch: f64,
    projection: Projection,
}

/// Pitch is kept this far from the poles, so the view basis never degenerates.
const PITCH_LIMIT: f64 = std::f64::consts::FRAC_PI_2 - 1e-3;

impl Camera3 {
    /// A camera looking at `target` from `distance` away. Pitch is clamped to avoid the poles,
    /// and a non-positive distance is raised to a small positive value.
    #[must_use]
    pub fn new(
        target: [f64; 3],
        distance: f64,
        yaw: f64,
        pitch: f64,
        projection: Projection,
    ) -> Self {
        Self {
            target,
            distance: if distance.is_finite() && distance > 1e-9 {
                distance
            } else {
                1e-9
            },
            yaw,
            pitch: pitch.clamp(-PITCH_LIMIT, PITCH_LIMIT),
            projection,
        }
    }

    /// The eye position in world space.
    #[must_use]
    pub fn eye(&self) -> [f64; 3] {
        let (cp, sp) = (self.pitch.cos(), self.pitch.sin());
        let (cy, sy) = (self.yaw.cos(), self.yaw.sin());
        [
            self.target[0] + self.distance * cp * cy,
            self.target[1] + self.distance * cp * sy,
            self.target[2] + self.distance * sp,
        ]
    }

    /// Orbits the eye about the target by `dyaw` and `dpitch` radians.
    pub fn orbit(&mut self, dyaw: f64, dpitch: f64) {
        self.yaw += dyaw;
        self.pitch = (self.pitch + dpitch).clamp(-PITCH_LIMIT, PITCH_LIMIT);
    }

    /// The projection in use.
    #[must_use]
    pub fn projection(&self) -> Projection {
        self.projection
    }

    /// The view direction, and the camera's right and up axes, as unit vectors.
    #[must_use]
    pub fn basis(&self) -> ([f64; 3], [f64; 3], [f64; 3]) {
        let eye = self.eye();
        let forward = unit(sub(self.target, eye));
        let right = unit(cross(forward, [0.0, 0.0, 1.0]));
        let up = cross(right, forward);
        (forward, right, up)
    }

    /// The point in view coordinates: x right, y up, and z ahead of the eye.
    #[must_use]
    pub fn to_view(&self, p: [f64; 3]) -> [f64; 3] {
        let (forward, right, up) = self.basis();
        let d = sub(p, self.eye());
        [dot(d, right), dot(d, up), dot(d, forward)]
    }

    /// The ray through screen pixel (`x`, `y`) of a `width` by `height` view: its origin and unit
    /// direction in world space.
    #[must_use]
    pub fn ray(&self, x: f64, y: f64, width: f64, height: f64) -> ([f64; 3], [f64; 3]) {
        let (forward, right, up) = self.basis();
        let aspect = width / height;
        let nx = x / width * 2.0 - 1.0;
        let ny = 1.0 - y / height * 2.0;
        let eye = self.eye();
        match self.projection {
            Projection::Perspective { fov_y } => {
                let t = (fov_y / 2.0).tan();
                let d = [
                    forward[0] + right[0] * nx * t * aspect + up[0] * ny * t,
                    forward[1] + right[1] * nx * t * aspect + up[1] * ny * t,
                    forward[2] + right[2] * nx * t * aspect + up[2] * ny * t,
                ];
                (eye, unit(d))
            }
            Projection::Orthographic { height: h } => {
                let half = h / 2.0;
                let o = [
                    eye[0] + right[0] * nx * half * aspect + up[0] * ny * half,
                    eye[1] + right[1] * nx * half * aspect + up[1] * ny * half,
                    eye[2] + right[2] * nx * half * aspect + up[2] * ny * half,
                ];
                (o, forward)
            }
        }
    }

    /// Where the ray through pixel (`x`, `y`) meets the plane through `origin` with `normal`.
    /// `None` when the ray is parallel to it or the plane is behind the eye.
    #[must_use]
    pub fn point_on_plane(
        &self,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        origin: [f64; 3],
        normal: [f64; 3],
    ) -> Option<[f64; 3]> {
        let (o, d) = self.ray(x, y, width, height);
        let denom = dot(d, normal);
        if denom.abs() < 1e-9 {
            return None;
        }
        let t = dot(sub(origin, o), normal) / denom;
        if !t.is_finite() || (matches!(self.projection, Projection::Perspective { .. }) && t <= 0.0)
        {
            return None;
        }
        Some([o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t])
    }

    /// Where the ray through pixel (`x`, `y`) meets the horizontal plane `Z = z`.
    #[must_use]
    pub fn point_on_plane_z(
        &self,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        z: f64,
    ) -> Option<[f64; 3]> {
        self.point_on_plane(x, y, width, height, [0.0, 0.0, z], [0.0, 0.0, 1.0])
    }

    /// Projects a world point to the screen of `width` by `height` pixels. Returns `None` for
    /// points on or behind the eye.
    #[must_use]
    pub fn project(&self, p: [f64; 3], width: f64, height: f64) -> Option<ScreenPoint> {
        let v = self.to_view(p);
        if v[2] <= 1e-12 {
            return None;
        }
        let aspect = width / height;
        let (nx, ny) = match self.projection {
            Projection::Perspective { fov_y } => {
                let t = (fov_y / 2.0).tan();
                (v[0] / (v[2] * t * aspect), v[1] / (v[2] * t))
            }
            Projection::Orthographic { height: h } => {
                let half = h / 2.0;
                (v[0] / (half * aspect), v[1] / half)
            }
        };
        Some(ScreenPoint {
            x: (nx + 1.0) / 2.0 * width,
            y: (1.0 - ny) / 2.0 * height,
            depth: v[2],
        })
    }
}

pub(crate) fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(crate) fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The unit vector along `v`, or the zero vector when `v` is zero.
pub(crate) fn unit(v: [f64; 3]) -> [f64; 3] {
    let len = dot(v, v).sqrt();
    if len <= 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [v[0] / len, v[1] / len, v[2] / len]
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::indexing_slicing)]
mod ray_tests {
    use super::*;

    #[test]
    fn picking_inverts_projection() {
        for proj in [
            Projection::Perspective { fov_y: 0.8 },
            Projection::Orthographic { height: 20.0 },
        ] {
            let cam = Camera3::new([1.0, 2.0, 0.0], 30.0, 0.7, 0.6, proj);
            for p in [[0.0, 0.0, 0.0], [3.0, -2.0, 0.0], [-4.0, 5.5, 0.0]] {
                let s = cam.project(p, 800.0, 600.0).expect("visible");
                let q = cam
                    .point_on_plane_z(s.x, s.y, 800.0, 600.0, 0.0)
                    .expect("hit");
                assert!(
                    (q[0] - p[0]).abs() < 1e-6 && (q[1] - p[1]).abs() < 1e-6,
                    "{p:?} {q:?}"
                );
            }
        }
    }

    #[test]
    fn side_view_does_not_pick() {
        let cam = Camera3::new(
            [0.0; 3],
            10.0,
            0.0,
            0.0,
            Projection::Orthographic { height: 10.0 },
        );
        assert!(
            cam.point_on_plane_z(400.0, 300.0, 800.0, 600.0, 0.0)
                .is_none()
        );
    }
}
