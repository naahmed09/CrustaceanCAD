//! Curved solids (P10.2, curved part): cylinders, cone frusta, spheres, tori and solids of
//! revolution. Each builder gives exact surfaces and curves, and its result passes
//! [`Solid::validate`]. The axis of every builder is +Z, with the base at the origin.
//!
//! Volumes come from the analytic functions in this module, not from [`Solid::volume`], which is
//! exact only for planar faces.
//!
//! SWEEP here means a turn about the Z axis through a given angle (a partial revolve), and LOFT
//! joins two planar polygons with triangulated ruled sides. Straight-path sweeps are extrusions,
//! which live in [`crate::primitives`].
//!
//! Not done: cone apexes (every radius must be positive), sweeps along paths other than arcs
//! about Z, lofts with curved sides, and face orientation checks. Validation checks the topology
//! and the vertices, not the orientation of the faces.

use std::f64::consts::PI;

use crate::Point3;
use crate::topo::{
    Curve, EdgeSpec, FaceSpec, Solid, Surface, TopoError, assemble, newell_normal, unit,
};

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
    sweep_volume(profile, 2.0 * PI)
}

/// A solid swept by a closed (radius, height) profile through `angle` radians about the Z axis,
/// with 0 < `angle` < 2π. The two end positions of the profile become planar caps, and each
/// profile segment sweeps out an exact face, as in [`revolve`]. The result is a ball, with
/// genus 0.
///
/// # Errors
///
/// Returns [`TopoError::Degenerate`] for a bad profile (as in [`revolve`]) or an angle outside
/// (0, 2π).
pub fn sweep(profile: &[(f64, f64)], angle: f64) -> Result<Solid, TopoError> {
    check_profile(profile)?;
    if !(angle > 0.0 && angle < 2.0 * PI) {
        return Err(TopoError::Degenerate("sweep angle"));
    }
    let n = profile.len();
    let (sin, cos) = angle.sin_cos();
    // Vertices 0..n lie at angle zero, and n..2n at the end angle.
    let at_zero: Vec<Point3> = profile
        .iter()
        .map(|&(r, z)| Point3::new(r, 0.0, z))
        .collect();
    let at_end: Vec<Point3> = profile
        .iter()
        .map(|&(r, z)| Point3::new(r * cos, r * sin, z))
        .collect();
    let vertices: Vec<Point3> = at_zero.iter().chain(at_end.iter()).copied().collect();
    // Edges 0..n are arcs from each zero vertex to its end vertex. Edges n..2n are the profile
    // segments at angle zero, and edges 2n..3n are the segments at the end angle.
    let mut edges: Vec<EdgeSpec> = Vec::with_capacity(3 * n);
    for (i, &(r, z)) in profile.iter().enumerate() {
        let curve = Curve::Circle {
            center: Point3::new(0.0, 0.0, z),
            normal: axis_z(),
            radius: r,
        };
        edges.push((i, n + i, Some(curve)));
    }
    for (points, offset) in [(&at_zero, 0), (&at_end, n)] {
        for i in 0..n {
            let j = (i + 1) % n;
            let (a, b) = (points[i], points[j]);
            let dir = unit(b.sub(a)).ok_or(TopoError::Degenerate("sweep segment"))?;
            edges.push((offset + i, offset + j, Some(Curve::Line { origin: a, dir })));
        }
    }
    let mut faces: Vec<FaceSpec> = Vec::with_capacity(n + 2);
    for i in 0..n {
        let j = (i + 1) % n;
        let surface = segment_surface(profile[i], profile[j])?;
        let seam_zero = n + i;
        let seam_end = 2 * n + i;
        // Along the zero seam, up the arc at j, back along the end seam, down the arc at i.
        let uses = vec![(seam_zero, false), (j, false), (seam_end, true), (i, true)];
        faces.push((Some(surface), uses));
    }
    // The zero cap is traversed against its seams and the end cap along them, so that each seam
    // is used once in each direction.
    let zero_cap: Vec<FaceSpec> = vec![(
        Some(Surface::Plane {
            origin: at_zero[0],
            normal: Point3::new(0.0, -1.0, 0.0),
        }),
        (0..n).rev().map(|i| (n + i, true)).collect(),
    )];
    faces.extend(zero_cap);
    let end_normal = Point3::new(-sin, cos, 0.0);
    faces.push((
        Some(Surface::Plane {
            origin: at_end[0],
            normal: end_normal,
        }),
        (0..n).map(|i| (2 * n + i, false)).collect(),
    ));
    Ok(assemble(vertices, edges, faces, 0))
}

/// The volume of the solid [`sweep`] builds: (angle / 6) |Σ cᵢ (rᵢ + rᵢ₊₁)|, by Pappus.
#[must_use]
pub fn sweep_volume(profile: &[(f64, f64)], angle: f64) -> f64 {
    let sum: f64 = profile
        .iter()
        .zip(profile.iter().cycle().skip(1))
        .map(|(&(r0, z0), &(r1, z1))| (r0 * z1 - r1 * z0) * (r0 + r1))
        .sum();
    angle / 6.0 * sum.abs()
}

/// A solid joining two planar polygons with the same number of vertices, `bottom` and `top`.
/// Each side quad is split into two triangles, so every face is planar and the volume is exact
/// by [`Solid::volume`]. The vertices of each polygon must be coplanar and in the same order.
/// The result is a ball, with genus 0.
///
/// # Errors
///
/// Returns [`TopoError::Degenerate`] when the polygons have fewer than three vertices or do not
/// match in count, a polygon is not planar, or a triangle is degenerate.
pub fn loft(bottom: &[Point3], top: &[Point3]) -> Result<Solid, TopoError> {
    let n = bottom.len();
    if n < 3 || top.len() != n {
        return Err(TopoError::Degenerate("loft profile"));
    }
    let bottom_plane = cap_plane(bottom)?;
    let top_plane = cap_plane(top)?;
    // Vertices: a_i = i (bottom), b_i = n + i (top).
    let vertices: Vec<Point3> = bottom.iter().chain(top.iter()).copied().collect();
    // Edges: E_i = a_i→a_j (bottom ring), T_i = b_i→b_j (top ring), R_i = a_i→b_i (rung), and
    // D_i = a_i→b_j (diagonal), with j = i + 1 throughout.
    let mut edges: Vec<EdgeSpec> = Vec::with_capacity(4 * n);
    let ring = |points: &[Point3], offset: usize| -> Result<Vec<EdgeSpec>, TopoError> {
        (0..n)
            .map(|i| {
                let j = (i + 1) % n;
                let (a, b) = (points[i], points[j]);
                let dir = unit(b.sub(a)).ok_or(TopoError::Degenerate("loft edge"))?;
                Ok((offset + i, offset + j, Some(Curve::Line { origin: a, dir })))
            })
            .collect()
    };
    edges.extend(ring(bottom, 0)?);
    edges.extend(ring(top, n)?);
    for i in 0..n {
        let (a, b) = (bottom[i], top[i]);
        let dir = unit(b.sub(a)).ok_or(TopoError::Degenerate("loft rung"))?;
        edges.push((i, n + i, Some(Curve::Line { origin: a, dir })));
    }
    for (i, &a) in bottom.iter().enumerate() {
        let j = (i + 1) % n;
        let b = top[j];
        let dir = unit(b.sub(a)).ok_or(TopoError::Degenerate("loft diagonal"))?;
        edges.push((i, n + j, Some(Curve::Line { origin: a, dir })));
    }
    let (e_base, t_base, r_base, d_base) = (0, n, 2 * n, 3 * n);
    let mut faces: Vec<FaceSpec> = Vec::with_capacity(2 * n + 2);
    // The bottom cap runs against the bottom ring and the top cap along the top ring.
    faces.push((
        Some(bottom_plane),
        (0..n).rev().map(|i| (e_base + i, true)).collect(),
    ));
    faces.push((
        Some(top_plane),
        (0..n).map(|i| (t_base + i, false)).collect(),
    ));
    for i in 0..n {
        let j = (i + 1) % n;
        // Triangle (a_i, a_j, b_j): bottom edge, rung j, then the diagonal back.
        let t1 = [bottom[i], bottom[j], top[j]];
        let t1_uses = vec![(e_base + i, false), (r_base + j, false), (d_base + i, true)];
        faces.push((Some(triangle_plane(t1)?), t1_uses));
        // Triangle (a_i, b_j, b_i): diagonal, top edge backwards, then rung i backwards.
        let t2 = [bottom[i], top[j], top[i]];
        let t2_uses = vec![(d_base + i, false), (t_base + i, true), (r_base + i, true)];
        faces.push((Some(triangle_plane(t2)?), t2_uses));
    }
    Ok(assemble(vertices, edges, faces, 0))
}

/// The plane of a polygon, checked to contain every vertex.
fn cap_plane(points: &[Point3]) -> Result<Surface, TopoError> {
    let normal = newell_normal(points).ok_or(TopoError::Degenerate("loft cap"))?;
    let origin = points[0];
    for p in points {
        if p.sub(origin).dot(normal).abs() > 1e-9 {
            return Err(TopoError::Degenerate("loft cap not planar"));
        }
    }
    Ok(Surface::Plane { origin, normal })
}

/// The plane through three points, which must not be collinear.
fn triangle_plane(t: [Point3; 3]) -> Result<Surface, TopoError> {
    let normal =
        unit(t[1].sub(t[0]).cross(t[2].sub(t[0]))).ok_or(TopoError::Degenerate("loft triangle"))?;
    Ok(Surface::Plane {
        origin: t[0],
        normal,
    })
}

fn check_profile(profile: &[(f64, f64)]) -> Result<(), TopoError> {
    if profile.len() < 3 {
        return Err(TopoError::Degenerate("revolve profile"));
    }
    for &(r, z) in profile {
        positive(r, "revolve radius")?;
        if !z.is_finite() {
            return Err(TopoError::Degenerate("revolve height"));
        }
    }
    Ok(())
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
