//! The user coordinate system (3D.5): an origin and three perpendicular unit axes.
//!
//! It decides where clicks in the 3D view land (on the plane `Z = elevation` of the UCS), and the
//! solid commands read points in it and build their solids in it. Points are stored in world
//! coordinates everywhere else.

use mcad_cmd::solidcmd::{Frame, parse_point3};

/// An origin and three unit axes (right-handed), all in world coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ucs {
    /// The UCS origin.
    pub origin: [f64; 3],
    /// The UCS X axis.
    pub x: [f64; 3],
    /// The UCS Y axis.
    pub y: [f64; 3],
    /// The UCS Z axis (normal of the drawing plane).
    pub z: [f64; 3],
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(v: [f64; 3]) -> Option<[f64; 3]> {
    let l = dot(v, v).sqrt();
    (l > 1e-12 && l.is_finite()).then(|| [v[0] / l, v[1] / l, v[2] / l])
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// Rotates `v` about the unit `axis` by `deg` degrees (Rodrigues).
fn rotate(v: [f64; 3], axis: [f64; 3], deg: f64) -> [f64; 3] {
    let (s, c) = deg.to_radians().sin_cos();
    let k = cross(axis, v);
    let d = dot(axis, v) * (1.0 - c);
    [
        v[0] * c + k[0] * s + axis[0] * d,
        v[1] * c + k[1] * s + axis[1] * d,
        v[2] * c + k[2] * s + axis[2] * d,
    ]
}

impl Ucs {
    /// The world coordinate system.
    pub const WORLD: Ucs = Ucs {
        origin: [0.0; 3],
        x: [1.0, 0.0, 0.0],
        y: [0.0, 1.0, 0.0],
        z: [0.0, 0.0, 1.0],
    };

    /// True for the world system.
    #[must_use]
    pub fn is_world(&self) -> bool {
        *self == Self::WORLD
    }

    /// A UCS point in world coordinates.
    #[must_use]
    pub fn to_world(&self, p: [f64; 3]) -> [f64; 3] {
        [
            self.origin[0] + self.x[0] * p[0] + self.y[0] * p[1] + self.z[0] * p[2],
            self.origin[1] + self.x[1] * p[0] + self.y[1] * p[1] + self.z[1] * p[2],
            self.origin[2] + self.x[2] * p[0] + self.y[2] * p[1] + self.z[2] * p[2],
        ]
    }

    /// A world point in UCS coordinates.
    #[must_use]
    pub fn to_local(&self, p: [f64; 3]) -> [f64; 3] {
        let d = sub(p, self.origin);
        [dot(d, self.x), dot(d, self.y), dot(d, self.z)]
    }

    /// The frame handed to the solid commands.
    #[must_use]
    pub fn frame(&self) -> Frame {
        [self.origin, self.x, self.y, self.z]
    }

    /// Rotates the axes about the UCS axis `axis` (0, 1 or 2) by `deg` degrees.
    pub fn rotate_about(&mut self, axis: usize, deg: f64) {
        let about = [self.x, self.y, self.z][axis.min(2)];
        let (x, y, z) = (
            rotate(self.x, about, deg),
            rotate(self.y, about, deg),
            rotate(self.z, about, deg),
        );
        // Re-orthogonalise so repeated turns do not drift.
        let zz = unit(z).unwrap_or(self.z);
        let xx = unit(cross(y, zz)).unwrap_or(self.x);
        let yy = cross(zz, xx);
        let _ = x;
        self.x = xx;
        self.y = yy;
        self.z = zz;
    }

    /// Applies one UCS command (the text after `UCS`), returning a message for the log.
    ///
    /// # Errors
    ///
    /// A message when the options are not understood or the points do not span a plane.
    pub fn apply(&mut self, text: &str) -> Result<String, String> {
        let parts: Vec<&str> = text.split_whitespace().collect();
        let word = parts.first().map(|s| s.to_ascii_uppercase());
        let pt = |s: &str| parse_point3(s, None).ok_or_else(|| format!("'{s}' is not a point"));
        let msg = match (word.as_deref(), parts.len()) {
            (None, _) | (Some("W" | "WORLD"), _) => {
                *self = Self::WORLD;
                "UCS is the world system.".to_string()
            }
            (Some("ORIGIN" | "O"), 2) => {
                self.origin = pt(parts[1])?;
                format!("UCS origin moved to {}.", parts[1])
            }
            (Some(a @ ("X" | "Y" | "Z")), 2) => {
                let deg: f64 = parts[1]
                    .parse()
                    .ok()
                    .filter(|d: &f64| d.is_finite())
                    .ok_or_else(|| format!("'{}' is not an angle", parts[1]))?;
                self.rotate_about(
                    ["X", "Y", "Z"].iter().position(|n| *n == a).unwrap_or(2),
                    deg,
                );
                format!("UCS turned {deg} degrees about its {a} axis.")
            }
            (Some("3POINT" | "3"), 4) => {
                let (o, px, py) = (pt(parts[1])?, pt(parts[2])?, pt(parts[3])?);
                let x = unit(sub(px, o)).ok_or("the X point is on the origin")?;
                let z = unit(cross(x, sub(py, o))).ok_or("the three points are in a line")?;
                *self = Ucs {
                    origin: o,
                    x,
                    y: cross(z, x),
                    z,
                };
                "UCS set from three points.".to_string()
            }
            (Some("ZAXIS" | "ZA"), 3) => {
                let (o, pz) = (pt(parts[1])?, pt(parts[2])?);
                let z = unit(sub(pz, o)).ok_or("the Z point is on the origin")?;
                let helper = if z[2].abs() > 0.999 {
                    [1.0, 0.0, 0.0]
                } else {
                    [0.0, 0.0, 1.0]
                };
                let x = unit(cross(helper, z)).ok_or("no X axis")?;
                *self = Ucs {
                    origin: o,
                    x,
                    y: cross(z, x),
                    z,
                };
                "UCS set from its Z axis.".to_string()
            }
            _ => {
                return Err(
                    "UCS options: WORLD, ORIGIN x,y,z, X|Y|Z angle, 3POINT origin xpoint ypoint, ZAXIS origin zpoint."
                        .to_string(),
                );
            }
        };
        Ok(msg)
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn near(a: [f64; 3], b: [f64; 3]) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-9)
    }

    #[test]
    fn rotate_x_90_maps_local_y_to_world_z() {
        let mut u = Ucs::WORLD;
        u.apply("X 90").expect("ok");
        assert!(near(u.to_world([0.0, 1.0, 0.0]), [0.0, 0.0, 1.0]));
        assert!(near(u.to_local([0.0, 0.0, 1.0]), [0.0, 1.0, 0.0]));
    }

    #[test]
    fn round_trip_and_three_points() {
        let mut u = Ucs::WORLD;
        u.apply("3POINT 1,1,1 2,1,1 1,2,1").expect("ok");
        assert!(near(u.to_world([0.0, 0.0, 0.0]), [1.0, 1.0, 1.0]));
        let p = [3.0, -2.0, 5.0];
        assert!(near(u.to_local(u.to_world(p)), p));
        u.apply("Y 33").expect("ok");
        u.apply("Z -10").expect("ok");
        assert!(near(u.to_local(u.to_world(p)), p));
        assert!(near(u.z, unit(u.z).expect("unit")));
    }

    #[test]
    fn bad_input_is_refused_and_world_resets() {
        let mut u = Ucs::WORLD;
        assert!(u.apply("3POINT 0,0,0 1,0,0 2,0,0").is_err());
        assert!(u.apply("X nope").is_err());
        assert!(u.apply("FOO").is_err());
        assert!(u.is_world());
        u.apply("ORIGIN 1,2,3").expect("ok");
        assert!(!u.is_world());
        u.apply("WORLD").expect("ok");
        assert!(u.is_world());
    }
}
