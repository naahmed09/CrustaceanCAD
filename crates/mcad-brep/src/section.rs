//! Sections, slices, flattening and simple mesh editing (P10.7) for triangle meshes.
//!
//! - [`section()`]: the outline loops where a plane cuts a closed mesh (SECTIONPLANE).
//! - [`slice()`]: the part of a closed mesh on one side of a plane (SLICE), by a planar boolean
//!   with a large half-space cutter.
//! - [`flatten`]: the feature edges of a mesh projected onto the XY plane (FLATTEN). Hidden lines
//!   are not removed here.
//! - [`flip`] and [`translate`]: the mesh editing that is done. Splitting and merging faces is not.
//!
//! Not done: a plane lying in a face gives a degenerate section (no loop area), open meshes are
//! sliced as if closed, and hidden-line removal in [`flatten`]. Nothing here is compared with
//! the reference application output.

use crate::Point3;
use crate::boolean::{BooleanError, Mesh, Op, boolean, mesh_to_body};
use crate::primitives::{PrimitiveError, extrude};
use crate::topo::unit;

/// A triangle as three corners.
pub type Tri = [Point3; 3];

/// An infinite plane with a unit normal, through `origin`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SectionPlane {
    /// A point on the plane.
    pub origin: Point3,
    /// The unit normal. Points with a positive signed distance are on its side.
    pub normal: Point3,
}

impl SectionPlane {
    /// A plane through `origin` with the given normal, which is normalised.
    ///
    /// # Errors
    ///
    /// Returns [`SectionError::Plane`] when the normal is zero or not finite.
    pub fn new(origin: Point3, normal: Point3) -> Result<Self, SectionError> {
        let n = unit(normal).ok_or(SectionError::Plane("normal"))?;
        Ok(Self { origin, normal: n })
    }

    fn signed(&self, p: Point3) -> f64 {
        let d = p.sub(self.origin);
        d.dot(self.normal)
    }
}

/// One outline of a section: its points in order, and whether it closes back on its start.
#[derive(Debug, Clone, PartialEq)]
pub struct Loop {
    /// The corners in order. A closed loop does not repeat its first point at the end.
    pub points: Vec<Point3>,
    /// True when the loop closes.
    pub closed: bool,
}

/// Why a section, slice or edit could not be done.
#[derive(Debug, Clone, PartialEq)]
pub enum SectionError {
    /// The plane or a parameter is degenerate.
    Plane(&'static str),
    /// A boolean failed, or the mesh could not be turned into a body.
    Boolean(BooleanError),
    /// A cutter prism could not be built.
    Cutter,
}

impl std::fmt::Display for SectionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SectionError::Plane(what) => write!(f, "{what} is degenerate"),
            SectionError::Boolean(e) => write!(f, "{e}"),
            SectionError::Cutter => write!(f, "cutter could not be built"),
        }
    }
}

impl std::error::Error for SectionError {}

impl From<BooleanError> for SectionError {
    fn from(e: BooleanError) -> Self {
        SectionError::Boolean(e)
    }
}

/// The outline loops where `plane` cuts a mesh. Each triangle that crosses the plane gives one
/// segment, and the segments are chained into loops by matching end points within a tolerance
/// scaled to the mesh.
#[must_use]
pub fn section(triangles: &[Tri], plane: &SectionPlane) -> Vec<Loop> {
    let scale = extent(triangles).max(1.0);
    let tol = 1e-9 * scale;
    let mut segments: Vec<(Point3, Point3)> = Vec::new();
    for t in triangles {
        let s = [plane.signed(t[0]), plane.signed(t[1]), plane.signed(t[2])];
        let mut pts: Vec<Point3> = Vec::with_capacity(2);
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let (sa, sb) = (s[k], s[(k + 1) % 3]);
            // A corner on the plane counts as the positive side, so each crossing is found once.
            if (sa >= 0.0) != (sb >= 0.0) {
                let x = a.add(b.sub(a).scale(sa / (sa - sb)));
                pts.push(x);
            }
        }
        if pts.len() == 2 && dist(pts[0], pts[1]) > tol {
            segments.push((pts[0], pts[1]));
        }
    }
    chain(&segments, tol)
}

/// Joins segments into loops by end point.
fn chain(segments: &[(Point3, Point3)], tol: f64) -> Vec<Loop> {
    let mut used = vec![false; segments.len()];
    let mut loops = Vec::new();
    for i in 0..segments.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let (a, b) = segments[i];
        let mut pts = vec![a, b];
        let mut closed = false;
        loop {
            let last = pts[pts.len() - 1];
            if pts.len() > 2 && dist(last, pts[0]) <= tol {
                pts.pop();
                closed = true;
                break;
            }
            let next = (0..segments.len()).find(|&j| {
                !used[j] && (dist(segments[j].0, last) <= tol || dist(segments[j].1, last) <= tol)
            });
            let Some(j) = next else {
                break;
            };
            used[j] = true;
            let (p, q) = segments[j];
            pts.push(if dist(p, last) <= tol { q } else { p });
        }
        loops.push(Loop {
            points: drop_collinear(pts, closed),
            closed,
        });
    }
    loops
}

/// Removes corners that lie on a straight run of the loop. Triangulated faces split a straight
/// outline into collinear pieces, and those corners are not part of the outline.
fn drop_collinear(mut pts: Vec<Point3>, closed: bool) -> Vec<Point3> {
    let mut changed = true;
    while changed && pts.len() > 2 {
        changed = false;
        let mut i = 0;
        while i < pts.len() && pts.len() > 2 {
            let n = pts.len();
            if !closed && (i == 0 || i == n - 1) {
                i += 1;
                continue;
            }
            let prev = pts[(i + n - 1) % n];
            let cur = pts[i];
            let next = pts[(i + 1) % n];
            let a = cur.sub(prev);
            let b = next.sub(cur);
            let la = a.dot(a).sqrt();
            let lb = b.dot(b).sqrt();
            let turn = a.cross(b);
            if la > 0.0 && lb > 0.0 && turn.dot(turn).sqrt() / (la * lb) < 1e-9 {
                pts.remove(i);
                changed = true;
            } else {
                i += 1;
            }
        }
    }
    pts
}

/// The part of a closed mesh on one side of `plane`. With `keep_positive` the side the normal
/// points to is kept, otherwise the other side. The mesh is turned into a body, and the cut is a
/// planar boolean against a large cutter prism.
///
/// # Errors
///
/// Returns [`SectionError::Boolean`] when the mesh is not closed or the boolean fails.
pub fn slice(mesh: &Mesh, plane: &SectionPlane, keep_positive: bool) -> Result<Mesh, SectionError> {
    let (centre, radius) = bounds(&mesh.triangles);
    let scale = (radius
        + centre
            .sub(plane.origin)
            .dot(centre.sub(plane.origin))
            .sqrt())
        * 2.0
        + 1.0;
    let body = mesh_to_body(mesh, 1e-9 * scale)?;
    let (u, v) = basis(plane.normal);
    let o = plane.origin;
    let at = |a: f64, b: f64| o.add(u.scale(a)).add(v.scale(b));
    let corners = [
        at(-scale, -scale),
        at(scale, -scale),
        at(scale, scale),
        at(-scale, scale),
    ];
    let sign = if keep_positive { 1.0 } else { -1.0 };
    let cutter = extrude(&corners, plane.normal.scale(sign * scale)).map_err(|e| match e {
        PrimitiveError::NotPlanar
        | PrimitiveError::TooFewPoints
        | PrimitiveError::ZeroDirection
        | PrimitiveError::ParallelDirection => SectionError::Cutter,
    })?;
    Ok(boolean(&body, &cutter, Op::Intersect)?)
}

/// The feature edges of a mesh (boundary edges and creases), projected onto the XY plane.
#[must_use]
pub fn flatten(triangles: &[Tri]) -> Vec<([f64; 2], [f64; 2])> {
    feature_edges(triangles)
        .into_iter()
        .map(|(a, b)| ([a.x, a.y], [b.x, b.y]))
        .collect()
}

/// The feature edges of a mesh projected onto XY, with the parts hidden from +z removed (P11.11).
///
/// Each feature edge is sampled at `samples` equal steps (at least 1). A sample is hidden when
/// some triangle, seen from +z, covers its XY position with a surface above it. A piece is kept
/// when both of its end samples are visible. The result is accurate to one sample step along
/// each edge: a hidden part shorter than a step can be kept, and the ends of a visible run can
/// be off by up to one step. Triangles that are vertical in projection are ignored.
#[must_use]
pub fn flatten_visible(triangles: &[Tri], samples: usize) -> Vec<([f64; 2], [f64; 2])> {
    let steps = samples.max(1);
    let scale = mesh_scale(triangles);
    let eps = 1e-9 * scale;
    let mut out = Vec::new();
    for (a, b) in feature_edges(triangles) {
        let mut prev: Option<(Point3, bool)> = None;
        for i in 0..=steps {
            let t = i as f64 / steps as f64;
            let p = Point3::new(
                a.x + (b.x - a.x) * t,
                a.y + (b.y - a.y) * t,
                a.z + (b.z - a.z) * t,
            );
            let visible = !triangles.iter().any(|tri| covers_above(tri, p, eps));
            if let Some((q, q_visible)) = prev {
                let len = ((p.x - q.x).powi(2) + (p.y - q.y).powi(2)).sqrt();
                if q_visible && visible && len > 0.0 {
                    out.push(([q.x, q.y], [p.x, p.y]));
                }
            }
            prev = Some((p, visible));
        }
    }
    out
}

/// The largest extent of the mesh's bounding box, at least 1.
fn mesh_scale(triangles: &[Tri]) -> f64 {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for t in triangles {
        for p in t {
            for (k, v) in [p.x, p.y, p.z].into_iter().enumerate() {
                lo[k] = lo[k].min(v);
                hi[k] = hi[k].max(v);
            }
        }
    }
    (0..3)
        .map(|k| hi[k] - lo[k])
        .filter(|v| v.is_finite())
        .fold(1.0, f64::max)
}

/// True when the triangle, seen from +z, covers the XY position of `p` with a surface more than
/// `eps` above `p`.
fn covers_above(tri: &Tri, p: Point3, eps: f64) -> bool {
    let [a, b, c] = *tri;
    let det = (b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y);
    if det.abs() < 1e-14 {
        return false;
    }
    let u = ((p.x - a.x) * (c.y - a.y) - (c.x - a.x) * (p.y - a.y)) / det;
    let v = ((b.x - a.x) * (p.y - a.y) - (p.x - a.x) * (b.y - a.y)) / det;
    let w = 1.0 - u - v;
    let tol = 1e-9;
    if u < -tol || v < -tol || w < -tol {
        return false;
    }
    let z = w * a.z + u * b.z + v * c.z;
    z > p.z + eps
}

/// The mesh with every triangle's winding reversed, so its outward side is inverted.
#[must_use]
pub fn flip(mesh: &Mesh) -> Mesh {
    Mesh {
        triangles: mesh.triangles.iter().map(|t| [t[0], t[2], t[1]]).collect(),
    }
}

/// The mesh moved by `offset`.
#[must_use]
pub fn translate(mesh: &Mesh, offset: Point3) -> Mesh {
    Mesh {
        triangles: mesh
            .triangles
            .iter()
            .map(|t| [t[0].add(offset), t[1].add(offset), t[2].add(offset)])
            .collect(),
    }
}

/// Feature edges, welded to a grid of 1e-6 world units. An edge is a feature when it has one
/// triangle, or two triangles whose normals differ.
fn feature_edges(triangles: &[Tri]) -> Vec<(Point3, Point3)> {
    type Key = [i64; 3];
    fn key(p: Point3) -> Key {
        [
            (p.x * 1e6).round() as i64,
            (p.y * 1e6).round() as i64,
            (p.z * 1e6).round() as i64,
        ]
    }
    type Entry = ((Point3, Point3), Vec<Point3>);
    let mut map: std::collections::HashMap<(Key, Key), Entry> = std::collections::HashMap::new();
    for t in triangles {
        let n = unit(t[1].sub(t[0]).cross(t[2].sub(t[0]))).unwrap_or(Point3::new(0.0, 0.0, 0.0));
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let (ka, kb) = (key(a), key(b));
            let (lo, hi) = if ka <= kb { (ka, kb) } else { (kb, ka) };
            map.entry((lo, hi))
                .or_insert_with(|| ((a, b), Vec::new()))
                .1
                .push(n);
        }
    }
    let mut keys: Vec<_> = map.keys().copied().collect();
    keys.sort();
    keys.into_iter()
        .filter_map(|k| {
            let (points, normals) = &map[&k];
            let feature = normals.len() != 2 || normals[0].dot(normals[1]) < 1.0 - 1e-9;
            feature.then_some(*points)
        })
        .collect()
}

/// Any two orthonormal vectors perpendicular to the unit vector `n`.
fn basis(n: Point3) -> (Point3, Point3) {
    let helper = if n.x.abs() < 0.9 {
        Point3::new(1.0, 0.0, 0.0)
    } else {
        Point3::new(0.0, 1.0, 0.0)
    };
    let u = unit(helper.cross(n)).unwrap_or(Point3::new(1.0, 0.0, 0.0));
    let v = n.cross(u);
    (u, v)
}

fn bounds(triangles: &[Tri]) -> (Point3, f64) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in triangles.iter().flatten() {
        for (k, v) in [p.x, p.y, p.z].into_iter().enumerate() {
            lo[k] = lo[k].min(v);
            hi[k] = hi[k].max(v);
        }
    }
    if !lo[0].is_finite() {
        return (Point3::new(0.0, 0.0, 0.0), 0.0);
    }
    let centre = Point3::new(
        (lo[0] + hi[0]) / 2.0,
        (lo[1] + hi[1]) / 2.0,
        (lo[2] + hi[2]) / 2.0,
    );
    let radius =
        ((hi[0] - lo[0]).powi(2) + (hi[1] - lo[1]).powi(2) + (hi[2] - lo[2]).powi(2)).sqrt() / 2.0;
    (centre, radius)
}

fn extent(triangles: &[Tri]) -> f64 {
    2.0 * bounds(triangles).1
}

fn dist(a: Point3, b: Point3) -> f64 {
    let d = a.sub(b);
    d.dot(d).sqrt()
}
