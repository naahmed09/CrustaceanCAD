//! The plane a flat entity lies in (the object coordinate system, OCS).
//!
//! A circle, arc, polyline or text keeps its 2D coordinates in an object plane: a normal (DXF
//! group codes 210, 220, 230, defaulting to the world Z axis) and an elevation along that normal
//! (group 30 for circle, arc and text, group 38 for a polyline). The plane's X and Y axes follow
//! from the normal by the "arbitrary axis algorithm" every DXF reader uses, so an entity written
//! with a normal and read back, or read from another program, lands in the same place.
//!
//! The groups are kept in the entity's `extra` list (they are not modelled elsewhere), so files
//! round-trip. This module reads them, writes them, and converts between plane and world points.

use crate::{Entity, RawValue};

/// The plane of a flat entity: a unit normal and the elevation of the plane along it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plane {
    /// The unit normal.
    pub normal: [f64; 3],
    /// Distance of the plane from the world origin measured in the plane's own Z: the Z
    /// coordinate of points of the entity in the plane's coordinates.
    pub elevation: f64,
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

impl Plane {
    /// The world plane: normal Z, elevation 0.
    pub const WORLD: Plane = Plane {
        normal: [0.0, 0.0, 1.0],
        elevation: 0.0,
    };

    /// A plane from a normal (any length; a zero vector gives the world normal) and elevation.
    #[must_use]
    pub fn new(normal: [f64; 3], elevation: f64) -> Self {
        Self {
            normal: unit(normal).unwrap_or([0.0, 0.0, 1.0]),
            elevation: if elevation.is_finite() {
                elevation
            } else {
                0.0
            },
        }
    }

    /// True for the world plane at elevation 0 (what every plan entity has today).
    #[must_use]
    pub fn is_world(&self) -> bool {
        self.normal == [0.0, 0.0, 1.0] && self.elevation == 0.0
    }

    /// The plane's X, Y and Z axes in world coordinates: the arbitrary axis algorithm.
    #[must_use]
    pub fn axes(&self) -> ([f64; 3], [f64; 3], [f64; 3]) {
        let n = self.normal;
        let ax = if n[0].abs() < 1.0 / 64.0 && n[1].abs() < 1.0 / 64.0 {
            unit(cross([0.0, 1.0, 0.0], n))
        } else {
            unit(cross([0.0, 0.0, 1.0], n))
        }
        .unwrap_or([1.0, 0.0, 0.0]);
        (ax, cross(n, ax), n)
    }

    /// A point in the plane's coordinates (`x`, `y`, and Z = the elevation) in the world.
    #[must_use]
    pub fn to_world(&self, x: f64, y: f64) -> [f64; 3] {
        let (ax, ay, az) = self.axes();
        let z = self.elevation;
        [
            ax[0] * x + ay[0] * y + az[0] * z,
            ax[1] * x + ay[1] * y + az[1] * z,
            ax[2] * x + ay[2] * y + az[2] * z,
        ]
    }

    /// A world point as plane coordinates `[x, y, z]` (z is the height above the plane's
    /// zero, so it equals the elevation for points on the plane).
    #[must_use]
    pub fn from_world(&self, p: [f64; 3]) -> [f64; 3] {
        let (ax, ay, az) = self.axes();
        [dot(p, ax), dot(p, ay), dot(p, az)]
    }

    /// The group that holds the elevation for this kind of entity, or `None` when the entity
    /// has no object plane (lines, points, ellipses and splines are in world coordinates).
    #[must_use]
    pub fn elevation_group(e: &Entity) -> Option<i32> {
        match e {
            Entity::Circle(_) | Entity::Arc { .. } | Entity::Text { .. } => Some(30),
            Entity::Polyline(_) => Some(38),
            _ => None,
        }
    }
}

fn real(extra: &[(i32, RawValue)], code: i32) -> Option<f64> {
    extra.iter().find_map(|(c, v)| match (c, v) {
        (c, RawValue::Real(r)) if *c == code => Some(*r),
        _ => None,
    })
}

/// The object plane of entity `e` whose unmodelled group codes are `extra`.
#[must_use]
pub fn plane_of(e: &Entity, extra: &[(i32, RawValue)]) -> Plane {
    let Some(eg) = Plane::elevation_group(e) else {
        return Plane::WORLD;
    };
    let n = [
        real(extra, 210).unwrap_or(0.0),
        real(extra, 220).unwrap_or(0.0),
        real(extra, 230).unwrap_or(1.0),
    ];
    Plane::new(n, real(extra, eg).unwrap_or(0.0))
}

/// Sets the object plane of entity `e` in `extra`: the normal groups (left out for the world
/// normal) and the elevation group. Does nothing for entities that have no object plane.
pub fn set_plane(e: &Entity, extra: &mut Vec<(i32, RawValue)>, plane: Plane) {
    let Some(eg) = Plane::elevation_group(e) else {
        return;
    };
    extra.retain(|(c, _)| !matches!(*c, 210 | 220 | 230) && *c != eg);
    if plane.elevation != 0.0 {
        extra.push((eg, RawValue::Real(plane.elevation)));
    }
    if plane.normal != [0.0, 0.0, 1.0] {
        for (c, v) in [210, 220, 230].into_iter().zip(plane.normal) {
            extra.push((c, RawValue::Real(v)));
        }
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use mcad_geom::{Circle2, Point2};

    fn near(a: [f64; 3], b: [f64; 3]) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-9)
    }

    fn circle() -> Entity {
        Entity::Circle(Circle2 {
            center: Point2::new(1.0, 2.0),
            radius: 3.0,
        })
    }

    #[test]
    fn the_arbitrary_axis_algorithm_matches_the_dxf_rules() {
        let (x, y, z) = Plane::WORLD.axes();
        assert!(near(x, [1.0, 0.0, 0.0]) && near(y, [0.0, 1.0, 0.0]) && near(z, [0.0, 0.0, 1.0]));
        // Normal along Y: X is Wy x N = -X, so Y is N x X = Z.
        let (x, y, _) = Plane::new([0.0, 1.0, 0.0], 0.0).axes();
        assert!(
            near(x, [-1.0, 0.0, 0.0]) && near(y, [0.0, 0.0, 1.0]),
            "{x:?} {y:?}"
        );
        // Normal along -Z: the near-vertical branch (Wy x N).
        let (x, y, _) = Plane::new([0.0, 0.0, -1.0], 0.0).axes();
        assert!(
            near(x, [-1.0, 0.0, 0.0]) && near(y, [0.0, 1.0, 0.0]),
            "{x:?} {y:?}"
        );
    }

    #[test]
    fn axes_are_unit_perpendicular_and_right_handed() {
        for n in [
            [1.0, 2.0, 3.0],
            [0.1, 0.0, 1.0],
            [-3.0, 1.0, -0.2],
            [0.0, 0.0, 5.0],
        ] {
            let p = Plane::new(n, 0.0);
            let (x, y, z) = p.axes();
            assert!((dot(x, x) - 1.0).abs() < 1e-9 && (dot(y, y) - 1.0).abs() < 1e-9);
            assert!(dot(x, y).abs() < 1e-9 && dot(x, z).abs() < 1e-9);
            assert!(near(cross(x, y), z), "{n:?}");
        }
    }

    #[test]
    fn world_and_plane_points_round_trip() {
        let p = Plane::new([1.0, 1.0, 1.0], 2.5);
        let w = p.to_world(3.0, -4.0);
        let l = p.from_world(w);
        assert!(
            (l[0] - 3.0).abs() < 1e-9 && (l[1] + 4.0).abs() < 1e-9 && (l[2] - 2.5).abs() < 1e-9
        );
        // A plain world plane keeps points where they are.
        assert!(near(Plane::WORLD.to_world(3.0, -4.0), [3.0, -4.0, 0.0]));
    }

    #[test]
    fn the_plane_is_read_from_and_written_to_the_extra_groups() {
        let e = circle();
        assert!(plane_of(&e, &[]).is_world());
        let mut extra = vec![(62, RawValue::Int(3))];
        set_plane(&e, &mut extra, Plane::new([0.0, 1.0, 0.0], 4.0));
        assert!(extra.contains(&(62, RawValue::Int(3))), "other groups stay");
        let p = plane_of(&e, &extra);
        assert!(near(p.normal, [0.0, 1.0, 0.0]) && (p.elevation - 4.0).abs() < 1e-12);
        // Back to the world plane removes the groups.
        set_plane(&e, &mut extra, Plane::WORLD);
        assert_eq!(extra, vec![(62, RawValue::Int(3))]);
        // A line has no object plane.
        let l = Entity::Line(crate::LineSeg {
            a: Point2::new(0.0, 0.0),
            b: Point2::new(1.0, 0.0),
        });
        let mut ex = Vec::new();
        set_plane(&l, &mut ex, Plane::new([1.0, 0.0, 0.0], 1.0));
        assert!(ex.is_empty() && plane_of(&l, &ex).is_world());
    }
}
