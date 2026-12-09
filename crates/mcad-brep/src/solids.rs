//! Triangle meshes of the standard solids (3D.7): box, wedge, cylinder, cone, pyramid, sphere
//! and torus. Curved solids are faceted with a chosen number of segments; the analytic volume of
//! each is given beside it so tests can compare.
//!
//! All meshes are closed and wound counter-clockwise seen from outside. The base sits on the
//! plane Z = 0 (the sphere and torus are centred on the origin); callers move them with
//! [`translate`]. Triangles are plain `[[f64; 3]; 3]` arrays, so callers need no kernel types.

use std::collections::HashMap;
use std::f64::consts::TAU;

/// One triangle: three points, counter-clockwise seen from outside.
pub type Tri = [[f64; 3]; 3];

/// Why a solid could not be made.
#[derive(Debug, Clone, PartialEq)]
pub enum SolidError {
    /// A size was zero, negative or not a number.
    BadSize(&'static str),
    /// Too few segments to close a solid.
    TooFewSegments,
}

impl std::fmt::Display for SolidError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SolidError::BadSize(what) => write!(f, "{what} must be a positive number"),
            SolidError::TooFewSegments => write!(f, "at least 3 sides are needed"),
        }
    }
}

impl std::error::Error for SolidError {}

fn positive(v: f64, what: &'static str) -> Result<f64, SolidError> {
    if v.is_finite() && v > 0.0 {
        Ok(v)
    } else {
        Err(SolidError::BadSize(what))
    }
}

/// An indexed mesh being built.
struct Builder {
    pts: Vec<[f64; 3]>,
    tris: Vec<[usize; 3]>,
}

impl Builder {
    fn new() -> Self {
        Self {
            pts: Vec::new(),
            tris: Vec::new(),
        }
    }
    fn point(&mut self, p: [f64; 3]) -> usize {
        self.pts.push(p);
        self.pts.len() - 1
    }
    fn tri(&mut self, a: usize, b: usize, c: usize) {
        self.tris.push([a, b, c]);
    }
    /// A quad `a b c d` (counter-clockwise from outside) as two triangles.
    fn quad(&mut self, a: usize, b: usize, c: usize, d: usize) {
        self.tri(a, b, c);
        self.tri(a, c, d);
    }
    fn finish(self) -> Vec<Tri> {
        self.tris
            .iter()
            .map(|t| [self.pts[t[0]], self.pts[t[1]], self.pts[t[2]]])
            .collect()
    }
}

/// A box with one corner at the origin and sides `length` (X), `width` (Y), `height` (Z).
///
/// # Errors
///
/// A size is not a positive number.
pub fn box_mesh(length: f64, width: f64, height: f64) -> Result<Vec<Tri>, SolidError> {
    let (l, w, h) = (
        positive(length, "length")?,
        positive(width, "width")?,
        positive(height, "height")?,
    );
    let mut b = Builder::new();
    let v: Vec<usize> = [
        [0.0, 0.0, 0.0],
        [l, 0.0, 0.0],
        [l, w, 0.0],
        [0.0, w, 0.0],
        [0.0, 0.0, h],
        [l, 0.0, h],
        [l, w, h],
        [0.0, w, h],
    ]
    .into_iter()
    .map(|p| b.point(p))
    .collect();
    b.quad(v[0], v[3], v[2], v[1]); // bottom, facing down
    b.quad(v[4], v[5], v[6], v[7]); // top
    b.quad(v[0], v[1], v[5], v[4]); // front (y = 0)
    b.quad(v[1], v[2], v[6], v[5]); // right (x = l)
    b.quad(v[2], v[3], v[7], v[6]); // back (y = w)
    b.quad(v[3], v[0], v[4], v[7]); // left (x = 0)
    Ok(b.finish())
}

/// A wedge: a right triangle in X and Z (full `height` at x = 0, falling to nothing at
/// x = `length`) extended `width` along Y.
///
/// # Errors
///
/// A size is not a positive number.
pub fn wedge_mesh(length: f64, width: f64, height: f64) -> Result<Vec<Tri>, SolidError> {
    let (l, w, h) = (
        positive(length, "length")?,
        positive(width, "width")?,
        positive(height, "height")?,
    );
    let mut b = Builder::new();
    let a0 = b.point([0.0, 0.0, 0.0]);
    let a1 = b.point([l, 0.0, 0.0]);
    let a2 = b.point([0.0, 0.0, h]);
    let c0 = b.point([0.0, w, 0.0]);
    let c1 = b.point([l, w, 0.0]);
    let c2 = b.point([0.0, w, h]);
    b.tri(a0, a2, a1); // front end (y = 0), facing -Y
    b.tri(c0, c1, c2); // back end, facing +Y
    b.quad(a0, a1, c1, c0); // bottom
    b.quad(a0, c0, c2, a2); // vertical back wall (x = 0)
    b.quad(a1, a2, c2, c1); // the slope
    // The faces above are listed as seen from inside; turn every triangle round.
    for t in &mut b.tris {
        t.swap(1, 2);
    }
    Ok(b.finish())
}

/// A frustum standing on Z = 0 with `sides` flat sides, radius `bottom` at the base and `top`
/// at the height. A `top` of zero gives a cone or pyramid with an apex. The radius is the
/// circumscribed one: the corners lie on it.
///
/// # Errors
///
/// A size is not positive (`top` may be zero), or `sides` is below 3.
pub fn frustum_mesh(
    bottom: f64,
    top: f64,
    height: f64,
    sides: usize,
) -> Result<Vec<Tri>, SolidError> {
    let rb = positive(bottom, "radius")?;
    let h = positive(height, "height")?;
    if !(top.is_finite() && top >= 0.0) {
        return Err(SolidError::BadSize("top radius"));
    }
    if sides < 3 {
        return Err(SolidError::TooFewSegments);
    }
    let mut b = Builder::new();
    let ring = |b: &mut Builder, r: f64, z: f64| -> Vec<usize> {
        (0..sides)
            .map(|i| {
                let a = TAU * i as f64 / sides as f64;
                b.point([r * a.cos(), r * a.sin(), z])
            })
            .collect()
    };
    let lo = ring(&mut b, rb, 0.0);
    let centre_lo = b.point([0.0, 0.0, 0.0]);
    for i in 0..sides {
        // Base fan, facing down.
        b.tri(centre_lo, lo[(i + 1) % sides], lo[i]);
    }
    if top > 0.0 {
        let hi = ring(&mut b, top, h);
        let centre_hi = b.point([0.0, 0.0, h]);
        for i in 0..sides {
            let j = (i + 1) % sides;
            b.quad(lo[i], lo[j], hi[j], hi[i]);
            b.tri(centre_hi, hi[i], hi[j]);
        }
    } else {
        let apex = b.point([0.0, 0.0, h]);
        for i in 0..sides {
            b.tri(lo[i], lo[(i + 1) % sides], apex);
        }
    }
    Ok(b.finish())
}

/// A cylinder standing on Z = 0 with `sides` facets.
///
/// # Errors
///
/// See [`frustum_mesh`].
pub fn cylinder_mesh(radius: f64, height: f64, sides: usize) -> Result<Vec<Tri>, SolidError> {
    frustum_mesh(radius, radius, height, sides)
}

/// A sphere centred on the origin, with `segments` around the equator and half as many rings.
///
/// # Errors
///
/// `radius` is not positive, or `segments` is below 3.
pub fn sphere_mesh(radius: f64, segments: usize) -> Result<Vec<Tri>, SolidError> {
    let r = positive(radius, "radius")?;
    if segments < 4 {
        return Err(SolidError::TooFewSegments);
    }
    let rings = (segments / 2).max(2);
    let mut b = Builder::new();
    let south = b.point([0.0, 0.0, -r]);
    let north = b.point([0.0, 0.0, r]);
    let mut grid: Vec<Vec<usize>> = Vec::new();
    for k in 1..rings {
        let phi = std::f64::consts::PI * k as f64 / rings as f64 - std::f64::consts::FRAC_PI_2;
        let (z, rho) = (r * phi.sin(), r * phi.cos());
        grid.push(
            (0..segments)
                .map(|i| {
                    let a = TAU * i as f64 / segments as f64;
                    b.point([rho * a.cos(), rho * a.sin(), z])
                })
                .collect(),
        );
    }
    for i in 0..segments {
        let j = (i + 1) % segments;
        if let Some(first) = grid.first() {
            b.tri(south, first[j], first[i]);
        }
        if let Some(last) = grid.last() {
            b.tri(north, last[i], last[j]);
        }
    }
    for pair in grid.windows(2) {
        for i in 0..segments {
            let j = (i + 1) % segments;
            b.quad(pair[0][i], pair[0][j], pair[1][j], pair[1][i]);
        }
    }
    Ok(b.finish())
}

/// A torus centred on the origin in the XY plane: `major` is the distance from the centre to
/// the middle of the tube, `minor` the tube radius. `segments` go round the ring and round the
/// tube.
///
/// # Errors
///
/// A radius is not positive, `minor` is not less than `major`, or `segments` is below 3.
pub fn torus_mesh(major: f64, minor: f64, segments: usize) -> Result<Vec<Tri>, SolidError> {
    let (big, small) = (
        positive(major, "major radius")?,
        positive(minor, "tube radius")?,
    );
    if small >= big {
        return Err(SolidError::BadSize(
            "tube radius (it must be less than the major radius)",
        ));
    }
    if segments < 3 {
        return Err(SolidError::TooFewSegments);
    }
    let mut b = Builder::new();
    let mut grid: Vec<Vec<usize>> = Vec::new();
    for i in 0..segments {
        let a = TAU * i as f64 / segments as f64;
        grid.push(
            (0..segments)
                .map(|k| {
                    let t = TAU * k as f64 / segments as f64;
                    let rho = big + small * t.cos();
                    b.point([rho * a.cos(), rho * a.sin(), small * t.sin()])
                })
                .collect(),
        );
    }
    for i in 0..segments {
        let i2 = (i + 1) % segments;
        for k in 0..segments {
            let k2 = (k + 1) % segments;
            b.quad(grid[i][k], grid[i2][k], grid[i2][k2], grid[i][k2]);
        }
    }
    Ok(b.finish())
}

/// A prism: the closed `polygon` in the plane Z = 0 pushed up by `height` (down when negative).
/// The polygon may be concave but must not cross itself.
///
/// # Errors
///
/// A message when the polygon has fewer than three distinct corners, has no area, crosses itself
/// (it cannot be split into triangles), or the height is zero.
pub fn extrude_mesh(polygon: &[[f64; 2]], height: f64) -> Result<Vec<Tri>, String> {
    use crate::{Point3, boolean::to_mesh, primitives::extrude};
    if !height.is_finite() || height == 0.0 {
        return Err("the height must be a non-zero number".to_string());
    }
    let mut pts: Vec<Point3> = Vec::new();
    for p in polygon {
        let q = Point3::new(p[0], p[1], 0.0);
        let dup = pts
            .last()
            .is_some_and(|l| (l.x - q.x).hypot(l.y - q.y) < 1e-12);
        if !dup {
            pts.push(q);
        }
    }
    if pts.len() > 1 {
        if let (Some(f), Some(l)) = (pts.first(), pts.last()) {
            if (f.x - l.x).hypot(f.y - l.y) < 1e-12 {
                pts.pop();
            }
        }
    }
    let body = extrude(&pts, Point3::new(0.0, 0.0, height)).map_err(|e| format!("{e}"))?;
    let mesh = to_mesh(&body).map_err(|e| e.to_string())?;
    let mut tris: Vec<Tri> = mesh
        .triangles
        .iter()
        .map(|t| t.map(|p| [p.x, p.y, p.z]))
        .collect();
    if volume(&tris) < 0.0 {
        for t in &mut tris {
            t.swap(1, 2);
        }
    }
    if !is_closed_oriented(&tris) {
        return Err(
            "the outline cannot be turned into a solid (does it cross itself?)".to_string(),
        );
    }
    Ok(tris)
}

/// A solid of revolution. `profile` is a closed ring of (s, r) pairs: `s` runs along the axis
/// and `r` is the distance from it, never negative. The ring may touch the axis (`r` = 0) but
/// must not cross it. The solid is swept a full turn in `segments` steps about the X axis (the
/// X axis is `s`), so callers move it into place with a frame of their own.
///
/// # Errors
///
/// A message when the ring has fewer than three points, crosses the axis (a negative `r`), or
/// `segments` is below 3.
pub fn revolve_mesh(profile: &[[f64; 2]], segments: usize) -> Result<Vec<Tri>, String> {
    if profile.len() < 3 {
        return Err("the profile needs at least three points".to_string());
    }
    if segments < 3 {
        return Err("at least 3 segments are needed".to_string());
    }
    let scale = profile
        .iter()
        .flatten()
        .fold(1.0_f64, |m, v| m.max(v.abs()));
    let tol = 1e-9 * scale;
    if profile.iter().any(|p| p[1] < -tol) {
        return Err("the profile crosses the axis".to_string());
    }
    let mut b = Builder::new();
    // grid[k][i] is ring point i at step k. Points on the axis share one vertex.
    let on_axis = |p: &[f64; 2]| p[1].abs() <= tol;
    let mut axis_vertex: Vec<Option<usize>> = vec![None; profile.len()];
    let mut grid: Vec<Vec<usize>> = Vec::new();
    for k in 0..segments {
        let a = TAU * k as f64 / segments as f64;
        let mut row = Vec::with_capacity(profile.len());
        for (i, p) in profile.iter().enumerate() {
            if on_axis(p) {
                let id = match axis_vertex.get(i).copied().flatten() {
                    Some(id) => id,
                    None => {
                        let id = b.point([p[0], 0.0, 0.0]);
                        if let Some(slot) = axis_vertex.get_mut(i) {
                            *slot = Some(id);
                        }
                        id
                    }
                };
                row.push(id);
            } else {
                row.push(b.point([p[0], p[1] * a.cos(), p[1] * a.sin()]));
            }
        }
        grid.push(row);
    }
    let m = profile.len();
    for k in 0..segments {
        let k2 = (k + 1) % segments;
        for i in 0..m {
            let j = (i + 1) % m;
            let (a, bb, c, d) = (grid[k][i], grid[k2][i], grid[k2][j], grid[k][j]);
            // A quad, or a triangle where an end of the edge sits on the axis, or nothing where
            // the edge lies along the axis.
            let (pi, pj) = (&profile[i], &profile[j]);
            match (on_axis(pi), on_axis(pj)) {
                (true, true) => {}
                (true, false) => b.tri(a, c, d),
                (false, true) => b.tri(a, bb, c),
                (false, false) => b.quad(a, bb, c, d),
            }
        }
    }
    let mut tris = b.finish();
    if volume(&tris) < 0.0 {
        for t in &mut tris {
            t.swap(1, 2);
        }
    }
    if !is_closed_oriented(&tris) {
        return Err("the profile cannot be revolved (does it cross itself?)".to_string());
    }
    Ok(tris)
}

/// A line segment shown on a curved surface.
pub type Seg = [[f64; 3]; 2];

fn polyline_segs(pts: &[[f64; 3]], out: &mut Vec<Seg>) {
    for w in pts.windows(2) {
        out.push([w[0], w[1]]);
    }
}

/// Surface lines for a faceted cone or cylinder: four lines from the base to the top (or apex).
/// With a smooth surface these stand in for the lines a wireframe cannot take from the facets.
#[must_use]
pub fn frustum_isolines(bottom: f64, top: f64, height: f64, sides: usize) -> Vec<Seg> {
    (0..4)
        .map(|q| {
            let a = TAU * (q * sides / 4) as f64 / sides as f64;
            [
                [bottom * a.cos(), bottom * a.sin(), 0.0],
                [top * a.cos(), top * a.sin(), height],
            ]
        })
        .collect()
}

/// Surface lines for a faceted sphere: the equator and four meridians.
#[must_use]
pub fn sphere_isolines(radius: f64, segments: usize) -> Vec<Seg> {
    let rings = (segments / 2).max(2);
    let mut out = Vec::new();
    let equator: Vec<[f64; 3]> = (0..=segments)
        .map(|i| {
            let a = TAU * i as f64 / segments as f64;
            [radius * a.cos(), radius * a.sin(), 0.0]
        })
        .collect();
    polyline_segs(&equator, &mut out);
    for q in 0..4 {
        let a = TAU * (q * segments / 4) as f64 / segments as f64;
        let meridian: Vec<[f64; 3]> = (0..=rings)
            .map(|k| {
                let phi =
                    std::f64::consts::PI * k as f64 / rings as f64 - std::f64::consts::FRAC_PI_2;
                [
                    radius * phi.cos() * a.cos(),
                    radius * phi.cos() * a.sin(),
                    radius * phi.sin(),
                ]
            })
            .collect();
        polyline_segs(&meridian, &mut out);
    }
    out
}

/// Surface lines for a faceted torus: four circles round the tube and four round the ring.
#[must_use]
pub fn torus_isolines(major: f64, minor: f64, segments: usize) -> Vec<Seg> {
    let mut out = Vec::new();
    for q in 0..4 {
        let a = TAU * (q * segments / 4) as f64 / segments as f64;
        let tube: Vec<[f64; 3]> = (0..=segments)
            .map(|k| {
                let t = TAU * k as f64 / segments as f64;
                let rho = major + minor * t.cos();
                [rho * a.cos(), rho * a.sin(), minor * t.sin()]
            })
            .collect();
        polyline_segs(&tube, &mut out);
        let t = TAU * (q * segments / 4) as f64 / segments as f64;
        let rho = major + minor * t.cos();
        let ring: Vec<[f64; 3]> = (0..=segments)
            .map(|i| {
                let a = TAU * i as f64 / segments as f64;
                [rho * a.cos(), rho * a.sin(), minor * t.sin()]
            })
            .collect();
        polyline_segs(&ring, &mut out);
    }
    out
}

/// The meshes moved by `offset`.
#[must_use]
pub fn translate(tris: &[Tri], offset: [f64; 3]) -> Vec<Tri> {
    tris.iter()
        .map(|t| {
            let m = |p: [f64; 3]| [p[0] + offset[0], p[1] + offset[1], p[2] + offset[2]];
            [m(t[0]), m(t[1]), m(t[2])]
        })
        .collect()
}

/// Segments moved by `offset`.
#[must_use]
pub fn translate_segs(segs: &[Seg], offset: [f64; 3]) -> Vec<Seg> {
    let m = |p: [f64; 3]| [p[0] + offset[0], p[1] + offset[1], p[2] + offset[2]];
    segs.iter().map(|s| [m(s[0]), m(s[1])]).collect()
}

/// The enclosed volume of a closed, outward-wound mesh (signed: negative when wound inwards).
#[must_use]
pub fn volume(tris: &[Tri]) -> f64 {
    tris.iter()
        .map(|t| {
            let (a, b, c) = (t[0], t[1], t[2]);
            (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.0
        })
        .sum()
}

/// The total surface area.
#[must_use]
pub fn surface_area(tris: &[Tri]) -> f64 {
    tris.iter()
        .map(|t| {
            let u = [t[1][0] - t[0][0], t[1][1] - t[0][1], t[1][2] - t[0][2]];
            let v = [t[2][0] - t[0][0], t[2][1] - t[0][1], t[2][2] - t[0][2]];
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt() / 2.0
        })
        .sum()
}

type Key = [i64; 3];

fn key(p: [f64; 3]) -> Key {
    let q = |v: f64| (v * 1e9).round() as i64;
    [q(p[0]), q(p[1]), q(p[2])]
}

/// True when every edge is used exactly once in each direction: the mesh is closed and
/// consistently oriented (no holes, no flipped triangle). Points are matched to 1e-9.
#[must_use]
pub fn is_closed_oriented(tris: &[Tri]) -> bool {
    let mut count: HashMap<(Key, Key), i32> = HashMap::new();
    for t in tris {
        for i in 0..3 {
            let (a, b) = (key(t[i]), key(t[(i + 1) % 3]));
            if a == b {
                return false;
            }
            *count.entry((a, b)).or_insert(0) += 1;
        }
    }
    count
        .iter()
        .all(|(&(a, b), &n)| n == 1 && count.get(&(b, a)) == Some(&1))
}

/// The edges where the surface bends by more than `angle` radians, plus the open boundary of
/// the mesh, as pairs of points. These are the lines a wireframe of the solid shows: flat faces
/// split into triangles do not show their diagonals.
#[must_use]
pub fn feature_edges(tris: &[Tri], angle: f64) -> Vec<([f64; 3], [f64; 3])> {
    type Normals = Vec<[f64; 3]>;
    type Entry = (([f64; 3], [f64; 3]), Normals);
    let mut edges: HashMap<(Key, Key), Entry> = HashMap::new();
    for t in tris {
        let u = [t[1][0] - t[0][0], t[1][1] - t[0][1], t[1][2] - t[0][2]];
        let v = [t[2][0] - t[0][0], t[2][1] - t[0][1], t[2][2] - t[0][2]];
        let mut n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if len <= 0.0 {
            continue;
        }
        n = [n[0] / len, n[1] / len, n[2] / len];
        for i in 0..3 {
            let (p, q) = (t[i], t[(i + 1) % 3]);
            let (kp, kq) = (key(p), key(q));
            let k = if kp <= kq { (kp, kq) } else { (kq, kp) };
            edges.entry(k).or_insert(((p, q), Vec::new())).1.push(n);
        }
    }
    let cos_limit = angle.cos();
    let mut out: Vec<([f64; 3], [f64; 3])> = edges
        .into_values()
        .filter(|(_, ns)| {
            ns.len() != 2
                || ns[0][0] * ns[1][0] + ns[0][1] * ns[1][1] + ns[0][2] * ns[1][2] < cos_limit
        })
        .map(|(e, _)| e)
        .collect();
    out.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    out
}

/// Which boolean to do.
pub use crate::boolean::Op as BoolOp;

/// Union, intersection or difference of two closed solids given as triangle meshes. Each input
/// must be a closed, outward mesh of one piece; holes through it are allowed (a torus, or a box
/// with a hole drilled through). The result is a closed mesh, so it can feed another boolean.
///
/// # Errors
///
/// A message when an input is not a valid closed solid, a triangle is degenerate, or the result
/// is not closed (the operation then leaves the inputs unchanged).
pub fn mesh_boolean(a: &[Tri], b: &[Tri], op: BoolOp) -> Result<Vec<Tri>, String> {
    use crate::Point3;
    use crate::boolean::{Mesh, boolean, mesh_to_body};
    let to_mesh = |t: &[Tri]| Mesh {
        triangles: t
            .iter()
            .map(|tri| {
                let p = |q: [f64; 3]| Point3::new(q[0], q[1], q[2]);
                [p(tri[0]), p(tri[1]), p(tri[2])]
            })
            .collect(),
    };
    let scale = {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in a.iter().chain(b.iter()).flatten() {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        (0..3)
            .map(|k| (hi[k] - lo[k]).powi(2))
            .sum::<f64>()
            .sqrt()
            .max(1.0)
    };
    let tol = 1e-9 * scale;
    let body = |t: &[Tri], which: &str| {
        mesh_to_body(&to_mesh(t), tol).map_err(|e| format!("the {which} solid is not valid: {e}"))
    };
    let (ba, bb) = (body(a, "first")?, body(b, "second")?);
    let result = boolean(&ba, &bb, op).map_err(|e| e.to_string())?;
    if !result.is_closed(tol * 10.0) {
        return Err("the result is not a closed solid".to_string());
    }
    Ok(result
        .triangles
        .iter()
        .map(|t| t.map(|p| [p.x, p.y, p.z]))
        .collect())
}

/// The analytic volume of a cylinder.
#[must_use]
pub fn cylinder_volume(radius: f64, height: f64) -> f64 {
    std::f64::consts::PI * radius * radius * height
}

/// The analytic volume of a sphere.
#[must_use]
pub fn sphere_volume(radius: f64) -> f64 {
    4.0 / 3.0 * std::f64::consts::PI * radius.powi(3)
}

/// The analytic volume of a torus.
#[must_use]
pub fn torus_volume(major: f64, minor: f64) -> f64 {
    2.0 * std::f64::consts::PI.powi(2) * major * minor * minor
}

/// The analytic volume of a cone of radius `r` and height `h`.
#[must_use]
pub fn cone_volume(r: f64, h: f64) -> f64 {
    std::f64::consts::PI * r * r * h / 3.0
}

/// Volume, centroid and inertia of a closed triangle mesh of unit density.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MassProps {
    /// Enclosed volume.
    pub volume: f64,
    /// Surface area.
    pub area: f64,
    /// Centre of mass.
    pub centroid: [f64; 3],
    /// Inertia tensor about the centroid (rows xx, yy, zz, xy, yz, zx products as
    /// `[ixx, iyy, izz, ixy, iyz, izx]` with the usual sign: products are negated sums).
    pub inertia: [f64; 6],
}

/// Mass properties by summing signed tetrahedra from the origin (exact for the mesh).
#[must_use]
pub fn mass_properties(tris: &[Tri]) -> MassProps {
    let mut vol = 0.0;
    let mut c = [0.0; 3];
    // Second moments about the origin: xx, yy, zz, xy, yz, zx integrals of the products.
    let mut m = [0.0; 6];
    for t in tris {
        let (a, b, d) = (t[0], t[1], t[2]);
        let v = (a[0] * (b[1] * d[2] - b[2] * d[1]) - a[1] * (b[0] * d[2] - b[2] * d[0])
            + a[2] * (b[0] * d[1] - b[1] * d[0]))
            / 6.0;
        vol += v;
        for k in 0..3 {
            c[k] += v * (a[k] + b[k] + d[k]) / 4.0;
        }
        // Integral over the tetrahedron (0,a,b,d) of x_i x_j = v/20 * (sum_p p_i p_j + S_i S_j).
        let s = [a[0] + b[0] + d[0], a[1] + b[1] + d[1], a[2] + b[2] + d[2]];
        let pair =
            |i: usize, j: usize| v / 20.0 * (a[i] * a[j] + b[i] * b[j] + d[i] * d[j] + s[i] * s[j]);
        m[0] += pair(0, 0);
        m[1] += pair(1, 1);
        m[2] += pair(2, 2);
        m[3] += pair(0, 1);
        m[4] += pair(1, 2);
        m[5] += pair(2, 0);
    }
    let centroid = if vol.abs() > 1e-300 {
        [c[0] / vol, c[1] / vol, c[2] / vol]
    } else {
        [0.0; 3]
    };
    // Shift to the centroid: integral of x_i x_j about g = m_ij - vol * g_i g_j.
    let g = centroid;
    let s = [
        m[0] - vol * g[0] * g[0],
        m[1] - vol * g[1] * g[1],
        m[2] - vol * g[2] * g[2],
        m[3] - vol * g[0] * g[1],
        m[4] - vol * g[1] * g[2],
        m[5] - vol * g[2] * g[0],
    ];
    MassProps {
        volume: vol,
        area: surface_area(tris),
        centroid,
        inertia: [s[1] + s[2], s[0] + s[2], s[0] + s[1], -s[3], -s[4], -s[5]],
    }
}

/// What kind of edge blend to make on a solid mesh.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EdgeBlend {
    /// A flat cut `distance` from the edge on both faces.
    Chamfer(f64),
    /// A round of `radius`.
    Fillet(f64),
}

/// Chamfers or rounds the edge of a closed triangle mesh whose ends are at `p` and `q`. Each end
/// is matched to the nearest mesh corner, which must lie within 0.1% of the mesh's size. The
/// edge must run between two faces that meet at a convex angle (a flat face split into
/// triangles has no edge across it), and the mesh must be a single closed piece as for
/// [`mesh_boolean`].
///
/// # Errors
///
/// A message when the mesh is not valid, an end does not match a corner, the points are not an
/// edge, the edge is concave, or the size does not fit.
pub fn blend_edge(
    tris: &[Tri],
    p: [f64; 3],
    q: [f64; 3],
    kind: EdgeBlend,
) -> Result<Vec<Tri>, String> {
    use crate::Point3;
    use crate::blend::{Blend, blend};
    use crate::boolean::{Mesh, mesh_to_body};
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for pt in tris.iter().flatten() {
        for k in 0..3 {
            lo[k] = lo[k].min(pt[k]);
            hi[k] = hi[k].max(pt[k]);
        }
    }
    let size = (0..3)
        .map(|k| (hi[k] - lo[k]).powi(2))
        .sum::<f64>()
        .sqrt()
        .max(1.0);
    let mesh = Mesh {
        triangles: tris
            .iter()
            .map(|t| t.map(|v| Point3::new(v[0], v[1], v[2])))
            .collect(),
    };
    let body =
        mesh_to_body(&mesh, 1e-9 * size).map_err(|e| format!("the solid is not valid: {e}"))?;
    let nearest = |at: [f64; 3]| {
        body.vertices
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let d =
                    ((v.x - at[0]).powi(2) + (v.y - at[1]).powi(2) + (v.z - at[2]).powi(2)).sqrt();
                (i, d)
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .filter(|(_, d)| *d <= 1e-3 * size)
            .map(|(i, _)| i)
    };
    let (Some(a), Some(b)) = (nearest(p), nearest(q)) else {
        return Err("the points are not at corners of the solid".to_string());
    };
    if a == b {
        return Err("the two points are the same corner".to_string());
    }
    let kind = match kind {
        EdgeBlend::Chamfer(distance) => Blend::Chamfer { distance },
        EdgeBlend::Fillet(radius) => Blend::Round {
            radius,
            segments: 12,
        },
    };
    let result = blend(&body, &[(a, b)], kind)
        .or_else(|_| blend(&body, &[(b, a)], kind))
        .map_err(|e| format!("{e}"))?;
    let out: Vec<Tri> = result
        .triangles
        .iter()
        .map(|t| t.map(|v| [v.x, v.y, v.z]))
        .collect();
    if !is_closed_oriented(&out) {
        return Err("the result is not a closed solid".to_string());
    }
    // The size must be smaller than how far each face beside the edge reaches from it.
    let (va, vb) = (body.vertices[a], body.vertices[b]);
    let ev = [vb.x - va.x, vb.y - va.y, vb.z - va.z];
    let elen = (ev[0] * ev[0] + ev[1] * ev[1] + ev[2] * ev[2]).sqrt();
    let e = [ev[0] / elen, ev[1] / elen, ev[2] / elen];
    let (name, wanted) = match kind {
        Blend::Chamfer { distance } => ("chamfer", distance),
        Blend::Round { radius, .. } => ("fillet", radius),
    };
    for face in body
        .faces
        .iter()
        .filter(|f| f.contains(&a) && f.contains(&b))
    {
        let (p0, p1, p2) = (
            body.vertices[face[0]],
            body.vertices[face[1]],
            body.vertices[face[2]],
        );
        let (u, w) = (
            [p1.x - p0.x, p1.y - p0.y, p1.z - p0.z],
            [p2.x - p0.x, p2.y - p0.y, p2.z - p0.z],
        );
        let n = [
            u[1] * w[2] - u[2] * w[1],
            u[2] * w[0] - u[0] * w[2],
            u[0] * w[1] - u[1] * w[0],
        ];
        let nl = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if nl < 1e-12 {
            continue;
        }
        let mut reach = 0.0_f64;
        for v in &body.vertices {
            let d = [v.x - va.x, v.y - va.y, v.z - va.z];
            let off = (d[0] * n[0] + d[1] * n[1] + d[2] * n[2]) / nl;
            if off.abs() > 1e-6 * size {
                continue;
            }
            let along = d[0] * e[0] + d[1] * e[1] + d[2] * e[2];
            let perp = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2] - along * along)
                .max(0.0)
                .sqrt();
            reach = reach.max(perp);
        }
        if wanted >= reach {
            return Err(format!("the {name} does not fit the faces beside the edge"));
        }
    }
    Ok(out)
}

fn signed_area(p: &[[f64; 2]]) -> f64 {
    let n = p.len();
    (0..n)
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        / 2.0
}

/// The outline counter-clockwise and starting where a ray from its mean point along +X leaves
/// it, so two outlines line up when they are lofted.
fn aligned_outline(poly: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut p: Vec<[f64; 2]> = poly.to_vec();
    if signed_area(&p) < 0.0 {
        p.reverse();
    }
    let n = p.len();
    let c = [
        p.iter().map(|q| q[0]).sum::<f64>() / n as f64,
        p.iter().map(|q| q[1]).sum::<f64>() / n as f64,
    ];
    let mut best: Option<(f64, usize, [f64; 2])> = None;
    for i in 0..n {
        let (a, b) = (p[i], p[(i + 1) % n]);
        if (a[1] - c[1]) * (b[1] - c[1]) > 0.0 || (a[1] - b[1]).abs() < 1e-14 {
            continue;
        }
        let t = (c[1] - a[1]) / (b[1] - a[1]);
        if !(0.0..1.0).contains(&t) {
            continue;
        }
        let x = a[0] + t * (b[0] - a[0]);
        if x > c[0] && best.is_none_or(|(bx, _, _)| x < bx) {
            best = Some((x, i, [x, c[1]]));
        }
    }
    let Some((_, i, hit)) = best else { return p };
    let mut out = vec![hit];
    for k in 1..=n {
        out.push(p[(i + k) % n]);
    }
    out.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-12);
    if out.len() > 1 {
        if let (Some(f), Some(l)) = (out.first(), out.last()) {
            if (f[0] - l[0]).hypot(f[1] - l[1]) < 1e-12 {
                out.pop();
            }
        }
    }
    out
}

/// Arc-length fractions (0 to below 1) of each corner of a closed outline.
fn corner_fractions(p: &[[f64; 2]]) -> Vec<f64> {
    let n = p.len();
    let mut cum = vec![0.0];
    for i in 0..n {
        let (a, b) = (p[i], p[(i + 1) % n]);
        let last = cum.last().copied().unwrap_or(0.0);
        cum.push(last + (a[0] - b[0]).hypot(a[1] - b[1]));
    }
    let total = cum.last().copied().unwrap_or(1.0).max(1e-300);
    cum.iter().take(n).map(|d| d / total).collect()
}

/// The point at arc-length fraction `t` on a closed outline.
fn point_at(p: &[[f64; 2]], fr: &[f64], t: f64) -> [f64; 2] {
    let n = p.len();
    let i = fr.iter().rposition(|f| *f <= t + 1e-12).unwrap_or(0);
    let end = if i + 1 < n { fr[i + 1] } else { 1.0 };
    let span = (end - fr[i]).max(1e-300);
    let u = ((t - fr[i]) / span).clamp(0.0, 1.0);
    let (a, b) = (p[i], p[(i + 1) % n]);
    [a[0] + u * (b[0] - a[0]), a[1] + u * (b[1] - a[1])]
}

/// A solid joining the outline `bottom` at Z = 0 to the outline `top` at Z = `height` with
/// ruled sides. The outlines may differ in shape and number of corners; corners of both are
/// kept (each outline gets the other's corner positions by arc length from the point where a
/// ray from its mean point along +X crosses it). Both are simple closed outlines; `height` may
/// be negative.
///
/// # Errors
///
/// A message when an outline has fewer than three corners or no area, the height is zero, or the
/// sides cross so the result is not a closed solid.
pub fn loft_mesh(bottom: &[[f64; 2]], top: &[[f64; 2]], height: f64) -> Result<Vec<Tri>, String> {
    use crate::{Body, Point3, boolean::to_mesh};
    if !height.is_finite() || height == 0.0 {
        return Err("the height must be a non-zero number".to_string());
    }
    for p in [bottom, top] {
        if p.len() < 3 || signed_area(p).abs() < 1e-12 {
            return Err("an outline needs at least three corners and an area".to_string());
        }
    }
    let (a, b) = (aligned_outline(bottom), aligned_outline(top));
    let (fa, fb) = (corner_fractions(&a), corner_fractions(&b));
    let mut ts: Vec<f64> = fa.iter().chain(fb.iter()).copied().collect();
    ts.sort_by(f64::total_cmp);
    ts.dedup_by(|x, y| (*x - *y).abs() < 1e-9);
    let m = ts.len();
    let mut vertices: Vec<Point3> = Vec::with_capacity(2 * m);
    for t in &ts {
        let p = point_at(&a, &fa, *t);
        vertices.push(Point3::new(p[0], p[1], 0.0));
    }
    for t in &ts {
        let p = point_at(&b, &fb, *t);
        vertices.push(Point3::new(p[0], p[1], height));
    }
    let mut faces: Vec<Vec<usize>> = Vec::new();
    faces.push((0..m).rev().collect());
    faces.push((m..2 * m).collect());
    for i in 0..m {
        let j = (i + 1) % m;
        faces.push(vec![i, j, m + j]);
        faces.push(vec![i, m + j, m + i]);
    }
    let body = Body { vertices, faces };
    let mut tris: Vec<Tri> = to_mesh(&body)
        .map_err(|e| e.to_string())?
        .triangles
        .iter()
        .map(|t| t.map(|p| [p.x, p.y, p.z]))
        .collect();
    if volume(&tris) < 0.0 {
        for t in &mut tris {
            t.swap(1, 2);
        }
    }
    if !is_closed_oriented(&tris) || volume(&tris) <= 0.0 {
        return Err("the outlines cannot be joined into a solid".to_string());
    }
    Ok(tris)
}

/// The outline `poly` scaled by `factor` about its mean point (for a tapered extrusion).
#[must_use]
pub fn scaled_outline(poly: &[[f64; 2]], factor: f64) -> Vec<[f64; 2]> {
    let n = poly.len().max(1) as f64;
    let c = [
        poly.iter().map(|q| q[0]).sum::<f64>() / n,
        poly.iter().map(|q| q[1]).sum::<f64>() / n,
    ];
    poly.iter()
        .map(|q| [c[0] + (q[0] - c[0]) * factor, c[1] + (q[1] - c[1]) * factor])
        .collect()
}

fn v3_sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn v3_dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn v3_cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn v3_unit(a: [f64; 3]) -> Option<[f64; 3]> {
    let l = v3_dot(a, a).sqrt();
    (l > 1e-12 && l.is_finite()).then(|| [a[0] / l, a[1] / l, a[2] / l])
}

/// A solid made by moving an outline along an open path. The outline (its own 2D coordinates,
/// taken about its mean point) stands square to the path at the start and is carried along by
/// parallel transport, so it does not twist; at a bend it turns to the average of the two
/// directions (the sides pinch a little at sharp bends). The ends are flat caps square to the
/// path. The path is a list of 3D points, at least two apart.
///
/// # Errors
///
/// A message when the outline has fewer than three corners or no area, the path has fewer than
/// two distinct points, or the sweep crosses itself so the result is not a closed solid.
pub fn sweep_mesh(profile: &[[f64; 2]], path: &[[f64; 3]]) -> Result<Vec<Tri>, String> {
    use crate::{Body, Point3, boolean::to_mesh};
    if profile.len() < 3 || signed_area(profile).abs() < 1e-12 {
        return Err("the outline needs at least three corners and an area".to_string());
    }
    let mut pts: Vec<[f64; 3]> = Vec::new();
    for p in path {
        if pts.last().is_none_or(|l| {
            let d = v3_sub(*p, *l);
            v3_dot(d, d).sqrt() > 1e-9
        }) {
            pts.push(*p);
        }
    }
    if pts.len() < 2 {
        return Err("the path needs two different points".to_string());
    }
    let mut prof: Vec<[f64; 2]> = profile.to_vec();
    if signed_area(&prof) < 0.0 {
        prof.reverse();
    }
    let n = prof.len();
    let c = [
        prof.iter().map(|q| q[0]).sum::<f64>() / n as f64,
        prof.iter().map(|q| q[1]).sum::<f64>() / n as f64,
    ];
    // Direction of each segment, then at each point the average of its two segments.
    let seg: Vec<[f64; 3]> = pts
        .windows(2)
        .map(|w| v3_unit(v3_sub(w[1], w[0])).ok_or("the path has a zero-length piece"))
        .collect::<Result<_, _>>()?;
    let m = pts.len();
    let mut tan: Vec<[f64; 3]> = Vec::with_capacity(m);
    for i in 0..m {
        let t = if i == 0 {
            seg[0]
        } else if i == m - 1 {
            seg[m - 2]
        } else {
            let s = [
                seg[i - 1][0] + seg[i][0],
                seg[i - 1][1] + seg[i][1],
                seg[i - 1][2] + seg[i][2],
            ];
            v3_unit(s).ok_or("the path doubles back on itself")?
        };
        tan.push(t);
    }
    // Starting normal: the world Z projected square to the path (or X when the path is vertical).
    let up = if tan[0][2].abs() < 0.99 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let d = v3_dot(up, tan[0]);
    let mut nrm = v3_unit([
        up[0] - tan[0][0] * d,
        up[1] - tan[0][1] * d,
        up[2] - tan[0][2] * d,
    ])
    .ok_or("no starting direction")?;
    let mut vertices: Vec<Point3> = Vec::with_capacity(m * n);
    for i in 0..m {
        if i > 0 {
            // Parallel transport: remove the part of the normal along the new tangent.
            let d = v3_dot(nrm, tan[i]);
            nrm = v3_unit([
                nrm[0] - tan[i][0] * d,
                nrm[1] - tan[i][1] * d,
                nrm[2] - tan[i][2] * d,
            ])
            .ok_or("the path turns back on itself")?;
        }
        let b = v3_cross(tan[i], nrm);
        for q in &prof {
            let (u, v) = (q[0] - c[0], q[1] - c[1]);
            vertices.push(Point3::new(
                pts[i][0] + nrm[0] * u + b[0] * v,
                pts[i][1] + nrm[1] * u + b[1] * v,
                pts[i][2] + nrm[2] * u + b[2] * v,
            ));
        }
    }
    let mut faces: Vec<Vec<usize>> = Vec::new();
    faces.push((0..n).rev().collect());
    faces.push(((m - 1) * n..m * n).collect());
    for i in 0..m - 1 {
        for k in 0..n {
            let l = (k + 1) % n;
            let (a, b, c2, d2) = (i * n + k, i * n + l, (i + 1) * n + l, (i + 1) * n + k);
            faces.push(vec![a, b, c2]);
            faces.push(vec![a, c2, d2]);
        }
    }
    let body = Body { vertices, faces };
    let mut tris: Vec<Tri> = to_mesh(&body)
        .map_err(|e| e.to_string())?
        .triangles
        .iter()
        .map(|t| t.map(|p| [p.x, p.y, p.z]))
        .collect();
    if volume(&tris) < 0.0 {
        for t in &mut tris {
            t.swap(1, 2);
        }
    }
    if !is_closed_oriented(&tris) || volume(&tris) <= 0.0 {
        return Err("the sweep is not a closed solid (does it cross itself?)".to_string());
    }
    Ok(tris)
}

fn quant(p: [f64; 3], q: f64) -> (i64, i64, i64) {
    (
        (p[0] / q).round() as i64,
        (p[1] / q).round() as i64,
        (p[2] / q).round() as i64,
    )
}

/// The flat face of the closed mesh `tris` that triangle `start` belongs to: every triangle
/// reached over shared edges that lies in the same plane. Returns the triangle indices and the
/// outer outline as 3D points in order (as the triangles run, counter-clockwise from outside).
///
/// # Errors
///
/// A message when `start` is not a triangle, or the face has holes or touches itself (its
/// outline is not one simple loop).
pub fn flat_face(tris: &[Tri], start: usize) -> Result<(Vec<usize>, Vec<[f64; 3]>), String> {
    use std::collections::{HashMap, HashSet};
    let t0 = tris.get(start).ok_or("no such triangle")?;
    let normal = |t: &Tri| {
        let (u, w) = (v3_sub(t[1], t[0]), v3_sub(t[2], t[0]));
        v3_unit(v3_cross(u, w))
    };
    let n0 = normal(t0).ok_or("the triangle has no area")?;
    let mut scale = 0.0_f64;
    for p in tris.iter().flatten() {
        for k in 0..3 {
            scale = scale.max(p[k].abs());
        }
    }
    let q = 1e-9 * scale.max(1.0);
    let d0 = v3_dot(n0, t0[0]);
    let coplanar = |t: &Tri| {
        normal(t).is_some_and(|n| v3_dot(n, n0) > 1.0 - 1e-9)
            && t.iter()
                .all(|p| (v3_dot(n0, *p) - d0).abs() < 1e-7 * scale.max(1.0))
    };
    // Triangles by directed edge, to walk across shared edges.
    let mut by_edge: HashMap<((i64, i64, i64), (i64, i64, i64)), usize> = HashMap::new();
    for (i, t) in tris.iter().enumerate() {
        for k in 0..3 {
            by_edge.insert((quant(t[k], q), quant(t[(k + 1) % 3], q)), i);
        }
    }
    let mut region: Vec<usize> = vec![start];
    let mut seen: HashSet<usize> = HashSet::from([start]);
    let mut at = 0;
    while at < region.len() {
        let t = &tris[region[at]];
        at += 1;
        for k in 0..3 {
            // The neighbour across edge a->b holds b->a.
            if let Some(&j) = by_edge.get(&(quant(t[(k + 1) % 3], q), quant(t[k], q))) {
                if !seen.contains(&j) && coplanar(&tris[j]) {
                    seen.insert(j);
                    region.push(j);
                }
            }
        }
    }
    // Boundary edges: those whose reverse is not inside the region.
    let mut next: HashMap<(i64, i64, i64), [f64; 3]> = HashMap::new();
    let mut at_key: HashMap<(i64, i64, i64), [f64; 3]> = HashMap::new();
    let mut starts: Vec<(i64, i64, i64)> = Vec::new();
    for &i in &region {
        let t = &tris[i];
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let rev = by_edge.get(&(quant(b, q), quant(a, q)));
            if rev.is_some_and(|j| seen.contains(j)) {
                continue;
            }
            let ka = quant(a, q);
            if next.insert(ka, b).is_some() {
                return Err("the face touches itself".to_string());
            }
            at_key.insert(ka, a);
            starts.push(ka);
        }
    }
    let first = *starts.first().ok_or("the face has no outline")?;
    let mut loop_pts = vec![at_key[&first]];
    let mut cur = quant(next[&first], q);
    let mut guard = 0;
    while cur != first {
        loop_pts.push(*at_key.get(&cur).ok_or("the face outline is broken")?);
        cur = quant(*next.get(&cur).ok_or("the face outline is broken")?, q);
        guard += 1;
        if guard > starts.len() + 1 {
            return Err("the face outline is broken".to_string());
        }
    }
    if loop_pts.len() != starts.len() {
        return Err("the face has a hole or several outlines".to_string());
    }
    Ok((region, loop_pts))
}

/// Pushes or pulls the flat face holding triangle `start` by `distance` along its outward
/// normal (positive pulls out and adds material, negative pushes in and removes it). The face
/// must be a plain face with one outline. The result is a boolean of the solid and a prism over
/// the face, so the solid must be valid for [`mesh_boolean`].
///
/// # Errors
///
/// A message when the face is not usable, the distance is zero, or the boolean fails.
pub fn press_pull(tris: &[Tri], start: usize, distance: f64) -> Result<Vec<Tri>, String> {
    if !distance.is_finite() || distance == 0.0 {
        return Err("the distance must be a non-zero number".to_string());
    }
    let (_, outline) = flat_face(tris, start)?;
    let t0 = &tris[start];
    let n = v3_unit(v3_cross(v3_sub(t0[1], t0[0]), v3_sub(t0[2], t0[0]))).ok_or("no normal")?;
    // A frame u, v, n with u x v = n, so the prism comes out the right way round.
    let helper = if n[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let u = v3_unit(v3_cross(helper, n)).ok_or("no frame")?;
    let v = v3_cross(n, u);
    let origin = outline[0];
    let poly: Vec<[f64; 2]> = outline
        .iter()
        .map(|p| {
            let d = v3_sub(*p, origin);
            [v3_dot(d, u), v3_dot(d, v)]
        })
        .collect();
    // The prism reaches a little into the solid, so its end does not lie on the face.
    let extent = outline
        .iter()
        .map(|p| {
            ((p[0] - origin[0]).powi(2) + (p[1] - origin[1]).powi(2) + (p[2] - origin[2]).powi(2))
                .sqrt()
        })
        .fold(0.0_f64, f64::max)
        .max(distance.abs());
    let lap = 1e-3 * extent;
    let (z0, h) = if distance > 0.0 {
        (-lap, distance + lap)
    } else {
        (distance, -distance + lap)
    };
    let prism = extrude_mesh(&poly, h)?;
    let back = |p: [f64; 3]| {
        let z = p[2] + z0;
        [
            origin[0] + u[0] * p[0] + v[0] * p[1] + n[0] * z,
            origin[1] + u[1] * p[0] + v[1] * p[1] + n[1] * z,
            origin[2] + u[2] * p[0] + v[2] * p[1] + n[2] * z,
        ]
    };
    let prism: Vec<Tri> = prism.iter().map(|t| t.map(back)).collect();
    let op = if distance > 0.0 {
        BoolOp::Union
    } else {
        BoolOp::Subtract
    };
    let out = mesh_boolean(tris, &prism, op)?;
    if out.is_empty() {
        return Err("nothing is left of the solid".to_string());
    }
    Ok(out)
}
