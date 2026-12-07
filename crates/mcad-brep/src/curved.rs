//! Curved solids (P10.2, curved part): cylinders, cone frusta, spheres, tori and solids of
//! revolution. Each builder gives exact surfaces and curves, and its result passes
//! [`Solid::validate`]. The axis of every builder is +Z, with the base at the origin.
//!
//! Volumes come from the analytic functions in this module, not from [`Solid::volume`], which is
//! exact only for planar faces.
//!
//! Not done: cone apexes (every radius must be positive), partial revolutions, sweeps, lofts,
//! and face orientation checks. Validation checks the topology and the vertices, not the
//! orientation of the faces.

use std::f64::consts::PI;

use crate::Point3;
use crate::topo::{Curve, EdgeSpec, FaceSpec, Solid, Surface, TopoError, assemble, unit};

/// A cylinder of the given radius and height, with its axis on +Z and its base at the origin.
///
/// # Errors
///
/// Returns [`TopoError::Degenerate`] when the radius or height is not positive and finite.
pub fn cylinder(radius: f64, height: f64) -> Result<Solid, TopoError> {
    capped(radius, radius, height)
}

/// A frustum of a cone with base radius `bottom` at z = 0 and top radius `top` at z = `height`.
/// When the radii are equal the lateral face is a cylinder.
///
/// # Errors
///
/// Returns [`TopoError::Degenerate`] when a radius or the height is not positive and finite.
pub fn frustum(bottom: f64, top: f64, height: f64) -> Result<Solid, TopoError> {
    capped(bottom, top, height)
}

/// A sphere of the given radius, centred at the origin. Its two hemispheres meet on one equator
/// circle, which has a single vertex.
///
/// # Errors
///
/// Returns [`TopoError::Degenerate`] when the radius is not positive and finite.
pub fn sphere(radius: f64) -> Result<Solid, TopoError> {
    positive(radius, "sphere radius")?;
    let v = Point3::new(radius, 0.0, 0.0);
    let origin = Point3::new(0.0, 0.0, 0.0);
    let equator = Curve::Circle {
        center: origin,
        normal: axis_z(),
        radius,
    };
    let edges: Vec<EdgeSpec> = vec![(0, 0, Some(equator))];
    let surface = Surface::Sphere {
        center: origin,
        radius,
    };
    let faces: Vec<FaceSpec> = vec![
        (Some(surface.clone()), vec![(0, false)]),
        (Some(surface), vec![(0, true)]),
    ];
    Ok(assemble(vec![v], edges, faces, 0))
}

/// A torus about the +Z axis with centre-circle radius `major` and tube radius `minor`. Its one
/// face has two seams, a meridian circle and a longitude circle, which meet at one vertex.
///
/// # Errors
///
/// Returns [`TopoError::Degenerate`] unless `major` and `minor` are positive, finite, and
/// `major` exceeds `minor` (a spindle torus would self-intersect).
pub fn torus(major: f64, minor: f64) -> Result<Solid, TopoError> {
    positive(minor, "torus radii")?;
    positive(major, "torus radii")?;
    if major <= minor {
        return Err(TopoError::Degenerate("torus radii"));
    }
    let origin = Point3::new(0.0, 0.0, 0.0);
    let p = Point3::new(major + minor, 0.0, 0.0);
    let meridian = Curve::Circle {
        center: Point3::new(major, 0.0, 0.0),
        normal: Point3::new(0.0, 1.0, 0.0),
        radius: minor,
    };
    let longitude = Curve::Circle {
        center: origin,
        normal: axis_z(),
        radius: major + minor,
    };
    let edges: Vec<EdgeSpec> = vec![(0, 0, Some(meridian)), (0, 0, Some(longitude))];
    let surface = Surface::Torus {
        center: origin,
        axis: axis_z(),
        major,
        minor,
    };
    let loop_uses = vec![(0, false), (1, false), (0, true), (1, true)];
    Ok(assemble(
        vec![p],
        edges,
        vec![(Some(surface), loop_uses)],
        1,
    ))
}

/// A solid of revolution about the +Z axis, from a closed profile given as (radius, height)
/// points in order. Every radius must be positive, so the solid does not touch the axis and has
/// the topology of a torus. Each profile segment sweeps out an exact face: a cylinder when it is
/// vertical, a plane when it is horizontal, and a cone otherwise.
///
/// # Errors
///
/// Returns [`TopoError::Degenerate`] for fewer than three points, a radius that is not positive,
/// or a repeated point.
pub fn revolve(profile: &[(f64, f64)]) -> Result<Solid, TopoError> {
    let n = profile.len();
    if n < 3 {
        return Err(TopoError::Degenerate("revolve profile"));
    }
    for &(r, z) in profile {
        positive(r, "revolve radius")?;
        if !z.is_finite() {
            return Err(TopoError::Degenerate("revolve height"));
        }
    }
    let vertices: Vec<Point3> = profile
        .iter()
        .map(|&(r, z)| Point3::new(r, 0.0, z))
        .collect();
    // Edges 0..n are the circles at each profile vertex; edges n..2n are the seams, the profile
    // segments at angle zero.
    let mut edges: Vec<EdgeSpec> = Vec::with_capacity(2 * n);
    for (i, &(r, z)) in profile.iter().enumerate() {
        let curve = Curve::Circle {
            center: Point3::new(0.0, 0.0, z),
            normal: axis_z(),
            radius: r,
        };
        edges.push((i, i, Some(curve)));
    }
    for i in 0..n {
        let j = (i + 1) % n;
        let (a, b) = (vertices[i], vertices[j]);
        let dir = unit(b.sub(a)).ok_or(TopoError::Degenerate("revolve segment"))?;
        edges.push((i, j, Some(Curve::Line { origin: a, dir })));
    }
    let mut faces: Vec<FaceSpec> = Vec::with_capacity(n);
    for i in 0..n {
        let j = (i + 1) % n;
        let surface = segment_surface(profile[i], profile[j])?;
        let seam = n + i;
        let uses = vec![(seam, false), (j, false), (seam, true), (i, true)];
        faces.push((Some(surface), uses));
    }
    Ok(assemble(vertices, edges, faces, 1))
}

/// The volume of a cylinder: π r² h.
#[must_use]
pub fn cylinder_volume(radius: f64, height: f64) -> f64 {
    PI * radius * radius * height
}

/// The volume of a cone frustum: π h (r₁² + r₁ r₂ + r₂²) / 3.
#[must_use]
pub fn frustum_volume(bottom: f64, top: f64, height: f64) -> f64 {
    PI * height * (bottom * bottom + bottom * top + top * top) / 3.0
}

/// The volume of a sphere: 4/3 π r³.
#[must_use]
pub fn sphere_volume(radius: f64) -> f64 {
    4.0 / 3.0 * PI * radius * radius * radius
}

/// The volume of a torus: 2 π² R r².
#[must_use]
pub fn torus_volume(major: f64, minor: f64) -> f64 {
    2.0 * PI * PI * major * minor * minor
}

/// The volume of the solid of revolution of a closed profile, by Pappus's theorem applied to the
/// polygon: V = π/3 · |Σ cᵢ (rᵢ + rᵢ₊₁)| with cᵢ = rᵢ zᵢ₊₁ − rᵢ₊₁ zᵢ. Exact for the solid that
/// [`revolve`] builds from the same profile.
#[must_use]
pub fn revolve_volume(profile: &[(f64, f64)]) -> f64 {
    let n = profile.len();
    let mut sum = 0.0;
    for i in 0..n {
        let (r0, z0) = profile[i];
        let (r1, z1) = profile[(i + 1) % n];
        sum += (r0 * z1 - r1 * z0) * (r0 + r1);
    }
    PI / 3.0 * sum.abs()
}

fn axis_z() -> Point3 {
    Point3::new(0.0, 0.0, 1.0)
}

fn positive(x: f64, what: &'static str) -> Result<(), TopoError> {
    if x > 0.0 && x.is_finite() {
        Ok(())
    } else {
        Err(TopoError::Degenerate(what))
    }
}

/// A capped solid of two circular rings at z = 0 and z = `height`, joined by one lateral face.
/// Its topology is that of a sphere: two vertices, three edges and three faces.
fn capped(bottom: f64, top: f64, height: f64) -> Result<Solid, TopoError> {
    positive(bottom, "base radius")?;
    positive(top, "top radius")?;
    positive(height, "height")?;
    let origin = Point3::new(0.0, 0.0, 0.0);
    let v0 = Point3::new(bottom, 0.0, 0.0);
    let v1 = Point3::new(top, 0.0, height);
    let dir = unit(v1.sub(v0)).ok_or(TopoError::Degenerate("seam"))?;
    let bottom_circle = Curve::Circle {
        center: origin,
        normal: axis_z(),
        radius: bottom,
    };
    let top_circle = Curve::Circle {
        center: Point3::new(0.0, 0.0, height),
        normal: axis_z(),
        radius: top,
    };
    let edges: Vec<EdgeSpec> = vec![
        (0, 0, Some(bottom_circle)),
        (1, 1, Some(top_circle)),
        (0, 1, Some(Curve::Line { origin: v0, dir })),
    ];
    let side = lateral_surface(bottom, top, height);
    let faces: Vec<FaceSpec> = vec![
        (
            Some(Surface::Plane {
                origin,
                normal: Point3::new(0.0, 0.0, -1.0),
            }),
            vec![(0, true)],
        ),
        (
            Some(Surface::Plane {
                origin: Point3::new(0.0, 0.0, height),
                normal: axis_z(),
            }),
            vec![(1, false)],
        ),
        (
            Some(side),
            vec![(0, false), (2, false), (1, true), (2, true)],
        ),
    ];
    Ok(assemble(vec![v0, v1], edges, faces, 0))
}

/// The lateral surface of a frustum: a cylinder for equal radii, otherwise a double cone whose
/// apex lies on the axis where the radius reaches zero.
fn lateral_surface(bottom: f64, top: f64, height: f64) -> Surface {
    if (top - bottom).abs() < 1e-12 {
        return Surface::Cylinder {
            origin: Point3::new(0.0, 0.0, 0.0),
            axis: axis_z(),
            radius: bottom,
        };
    }
    let apex_z = -bottom * height / (top - bottom);
    Surface::Cone {
        apex: Point3::new(0.0, 0.0, apex_z),
        axis: axis_z(),
        slope: (top - bottom).abs() / height,
    }
}

/// The surface swept by a profile segment from `a` to `b`, both given as (radius, height).
fn segment_surface(a: (f64, f64), b: (f64, f64)) -> Result<Surface, TopoError> {
    let (r1, z1) = a;
    let (r2, z2) = b;
    let dr = r2 - r1;
    let dz = z2 - z1;
    if dr.abs() < 1e-12 {
        return Ok(Surface::Cylinder {
            origin: Point3::new(0.0, 0.0, 0.0),
            axis: axis_z(),
            radius: r1,
        });
    }
    if dz.abs() < 1e-12 {
        // Counter-clockwise profiles have their interior on the left, so a face that moves
        // outward points down and one that moves inward points up.
        let normal = if dr > 0.0 {
            Point3::new(0.0, 0.0, -1.0)
        } else {
            axis_z()
        };
        return Ok(Surface::Plane {
            origin: Point3::new(0.0, 0.0, z1),
            normal,
        });
    }
    // The line through the segment meets the axis where r = 0, which gives the apex.
    let apex_z = z1 - r1 * dz / dr;
    Ok(Surface::Cone {
        apex: Point3::new(0.0, 0.0, apex_z),
        axis: axis_z(),
        slope: (dr / dz).abs(),
    })
}
