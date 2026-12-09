//! Booleans on planar bodies (P10.3, first step): union, intersection and difference of two
//! closed polyhedra whose faces are planar.
//!
//! Method: every face of each body is triangulated, and each triangle is split by the planes of
//! the other body's faces. Each resulting fragment lies wholly inside or wholly outside the other
//! body, or lies in one of its face planes. Fragments are kept or dropped by the usual rules,
//! and the kept triangles are joined. T-junctions created by the splits are repaired by splitting
//! edges at the vertices that lie on them.
//!
//! The result is a closed triangle set, not a [`crate::topo::Solid`]. Its closure and volume are
//! checked, but it is not yet rebuilt as shared topology. Curved faces are not supported.
//!
//! Not done: curved faces, tangent and near-degenerate contacts beyond the tolerance, and
//! rebuilding the result as a [`crate::topo::Solid`]. Nothing here is compared with a reference application.

use std::collections::HashMap;
use std::fmt;

use crate::topo::newell_normal;
use crate::{Body, Point3, TopologyError};

/// A triangle as three corners, with its winding giving the outward side.
pub type Tri = [Point3; 3];

/// The boolean operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    /// Points in either body.
    Union,
    /// Points in both bodies.
    Intersect,
    /// Points in the first body and not in the second.
    Subtract,
}

/// Why a boolean could not be done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BooleanError {
    /// An input body is not a closed, oriented surface.
    Body(TopologyError),
    /// A face could not be triangulated, or a plane or triangle is degenerate.
    Degenerate(&'static str),
}

impl fmt::Display for BooleanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BooleanError::Body(e) => write!(f, "{e}"),
            BooleanError::Degenerate(what) => write!(f, "{what} is degenerate"),
        }
    }
}

impl std::error::Error for BooleanError {}

impl From<TopologyError> for BooleanError {
    fn from(e: TopologyError) -> Self {
        BooleanError::Body(e)
    }
}

/// A closed triangle set: the boundary of a boolean result.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Mesh {
    /// The triangles, oriented outward.
    pub triangles: Vec<Tri>,
}

impl Mesh {
    /// The signed volume by the divergence theorem. Positive for an outward boundary. A result
    /// with an inner shell (such as a body minus one inside it) has that shell subtracted.
    #[must_use]
    pub fn volume(&self) -> f64 {
        self.triangles
            .iter()
            .map(|t| t[0].dot(t[1].sub(t[0]).cross(t[2].sub(t[0]))) / 6.0)
            .sum()
    }

    /// True when, after welding corners within `tol`, every directed edge has an opposite partner
    /// and no triangle is degenerate.
    #[must_use]
    pub fn is_closed(&self, tol: f64) -> bool {
        let mut verts: Vec<Point3> = Vec::new();
        let id = |p: Point3, verts: &mut Vec<Point3>| -> usize {
            if let Some(i) = verts.iter().position(|q| dist(*q, p) <= tol) {
                i
            } else {
                verts.push(p);
                verts.len() - 1
            }
        };
        let mut uses: HashMap<(usize, usize), usize> = HashMap::new();
        for t in &self.triangles {
            let ids = [
                id(t[0], &mut verts),
                id(t[1], &mut verts),
                id(t[2], &mut verts),
            ];
            if ids[0] == ids[1] || ids[1] == ids[2] || ids[2] == ids[0] {
                return false;
            }
            for k in 0..3 {
                *uses.entry((ids[k], ids[(k + 1) % 3])).or_insert(0) += 1;
            }
        }
        uses.iter()
            .all(|(&(a, b), &n)| uses.get(&(b, a)).copied().unwrap_or(0) == n)
    }
}

/// Union, intersection or difference of two closed planar bodies.
///
/// # Errors
///
/// Returns [`BooleanError::Body`] when an input is not closed and oriented, and
/// [`BooleanError::Degenerate`] when a face cannot be triangulated.
pub fn boolean(a: &Body, b: &Body, op: Op) -> Result<Mesh, BooleanError> {
    a.validate_with_holes()?;
    b.validate_with_holes()?;
    let scale = diagonal(a).max(diagonal(b)).max(1.0);
    let eps = 1e-9 * scale;
    let tris_a = triangulate(a)?;
    let tris_b = triangulate(b)?;
    let planes_a = body_planes(a)?;
    let planes_b = body_planes(b)?;

    let boxes_a = face_boxes(a);
    let boxes_b = face_boxes(b);
    let frags_a = split_all(&tris_a, &planes_b, &boxes_b, eps);
    let frags_b = split_all(&tris_b, &planes_a, &boxes_a, eps);

    let ctx_b = Classifier {
        tris: &tris_b,
        planes: &planes_b,
        eps,
        scale,
    };
    let ctx_a = Classifier {
        tris: &tris_a,
        planes: &planes_a,
        eps,
        scale,
    };

    let mut out: Vec<Tri> = Vec::new();
    for poly in &frags_a {
        let cat = ctx_b.category(poly);
        if keep_a(op, cat) {
            push_fan(&mut out, poly, false);
        }
    }
    for poly in &frags_b {
        let cat = ctx_a.category(poly);
        if keep_b(op, cat) {
            push_fan(&mut out, poly, op == Op::Subtract);
        }
    }
    let out = repair_t_junctions(out, eps);
    Ok(Mesh { triangles: out })
}

/// Where a fragment of one body lies relative to the other body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Category {
    /// Strictly outside the other body.
    Outside,
    /// Strictly inside the other body.
    Inside,
    /// In a face plane of the other body, with the other body on the fragment's outward side.
    Opposite,
    /// In a face plane of the other body, with the other body on the fragment's inner side.
    Same,
}

fn keep_a(op: Op, cat: Category) -> bool {
    use Category::{Inside, Opposite, Outside, Same};
    match op {
        Op::Union => matches!(cat, Outside | Same),
        Op::Intersect => matches!(cat, Inside | Same),
        Op::Subtract => matches!(cat, Outside | Opposite),
    }
}

fn keep_b(op: Op, cat: Category) -> bool {
    use Category::Inside;
    match op {
        Op::Union => cat == Category::Outside,
        Op::Intersect => cat == Inside,
        Op::Subtract => cat == Inside,
    }
}

/// Fan-triangulates a convex fragment into `out`, reversing it when asked.
fn push_fan(out: &mut Vec<Tri>, poly: &[Point3], reverse: bool) {
    for k in 1..poly.len() - 1 {
        let t = [poly[0], poly[k], poly[k + 1]];
        out.push(if reverse { [t[0], t[2], t[1]] } else { t });
    }
}

struct Classifier<'a> {
    tris: &'a [Tri],
    planes: &'a [Plane],
    eps: f64,
    scale: f64,
}

impl Classifier<'_> {
    fn category(&self, poly: &[Point3]) -> Category {
        let m = poly.len() as f64;
        let centre = poly.iter().fold(Point3::new(0.0, 0.0, 0.0), |acc, p| {
            Point3::new(acc.x + p.x / m, acc.y + p.y / m, acc.z + p.z / m)
        });
        let normal = match newell_normal(poly) {
            Some(n) => n,
            None => return Category::Outside,
        };
        let on_plane = self
            .planes
            .iter()
            .any(|pl| poly.iter().all(|&p| dist_plane(pl, p).abs() <= self.eps));
        if !on_plane {
            return if inside(self.tris, centre) {
                Category::Inside
            } else {
                Category::Outside
            };
        }
        let h = 1e-6 * self.scale;
        let plus = inside(self.tris, offset(centre, normal, h));
        let minus = inside(self.tris, offset(centre, normal, -h));
        match (plus, minus) {
            (true, false) => Category::Opposite,
            (false, true) => Category::Same,
            (true, true) => Category::Inside,
            (false, false) => Category::Outside,
        }
    }
}

fn offset(p: Point3, n: Point3, h: f64) -> Point3 {
    Point3::new(p.x + n.x * h, p.y + n.y * h, p.z + n.z * h)
}

/// Point-in-solid by ray parity against a closed triangle set. Three generic directions are
/// used and the majority wins, which guards against a ray that grazes an edge.
fn inside(tris: &[Tri], p: Point3) -> bool {
    const DIRS: [(f64, f64, f64); 3] = [
        (0.2718, 0.3142, 0.9511),
        (0.6180, -0.7090, 0.3390),
        (-0.4444, 0.5773, 0.6862),
    ];
    let votes = DIRS
        .iter()
        .filter(|&&(x, y, z)| {
            let d = Point3::new(x, y, z);
            let hits = tris.iter().filter(|t| ray_hits(p, d, t)).count();
            hits % 2 == 1
        })
        .count();
    votes * 2 > DIRS.len()
}

/// Möller–Trumbore: whether the ray from `o` along `d` hits the triangle in front of `o`.
fn ray_hits(o: Point3, d: Point3, t: &Tri) -> bool {
    let e1 = t[1].sub(t[0]);
    let e2 = t[2].sub(t[0]);
    let pvec = d.cross(e2);
    let det = e1.dot(pvec);
    if det.abs() < 1e-14 {
        return false;
    }
    let inv = 1.0 / det;
    let tvec = o.sub(t[0]);
    let u = tvec.dot(pvec) * inv;
    if !(0.0..=1.0).contains(&u) {
        return false;
    }
    let q = tvec.cross(e1);
    let v = d.dot(q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return false;
    }
    e2.dot(q) * inv > 1e-12
}

/// A plane with unit normal `n` and offset `d`, so that a point `p` is on it when `p·n = d`.
#[derive(Debug, Clone, Copy)]
struct Plane {
    n: Point3,
    d: f64,
}

fn dist_plane(pl: &Plane, p: Point3) -> f64 {
    p.dot(pl.n) - pl.d
}

fn body_planes(body: &Body) -> Result<Vec<Plane>, BooleanError> {
    body.faces
        .iter()
        .map(|ring| {
            let pts: Vec<Point3> = ring.iter().map(|&v| body.vertices[v]).collect();
            let n = newell_normal(&pts).ok_or(BooleanError::Degenerate("face plane"))?;
            Ok(Plane {
                n,
                d: pts[0].dot(n),
            })
        })
        .collect()
}

/// Triangulates every face of a body, keeping each ring's winding.
fn triangulate(body: &Body) -> Result<Vec<Tri>, BooleanError> {
    let mut out = Vec::new();
    for ring in &body.faces {
        let pts: Vec<Point3> = ring.iter().map(|&v| body.vertices[v]).collect();
        out.extend(ear_clip(&pts)?);
    }
    Ok(out)
}

/// Ear clipping of a simple planar ring. Triangles keep the ring's winding.
fn ear_clip(ring: &[Point3]) -> Result<Vec<Tri>, BooleanError> {
    let n = ring.len();
    if n < 3 {
        return Err(BooleanError::Degenerate("face"));
    }
    let normal = newell_normal(ring).ok_or(BooleanError::Degenerate("face"))?;
    // Project onto the plane by dropping the axis of largest normal component.
    let (ax, ay, az) = (normal.x.abs(), normal.y.abs(), normal.z.abs());
    let proj = |p: Point3| -> (f64, f64) {
        if az >= ax && az >= ay {
            (p.x, p.y)
        } else if ax >= ay {
            (p.y, p.z)
        } else {
            (p.z, p.x)
        }
    };
    let pts2: Vec<(f64, f64)> = ring.iter().map(|&p| proj(p)).collect();
    let cross2 = |o: (f64, f64), a: (f64, f64), b: (f64, f64)| -> f64 {
        (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
    };
    let area2: f64 = (0..n)
        .map(|i| {
            let (p, q) = (pts2[i], pts2[(i + 1) % n]);
            p.0 * q.1 - q.0 * p.1
        })
        .sum();
    let sign = if area2 >= 0.0 { 1.0 } else { -1.0 };
    let mut idx: Vec<usize> = (0..n).collect();
    let mut out = Vec::with_capacity(n - 2);
    while idx.len() > 3 {
        let m = idx.len();
        let mut clipped = false;
        for k in 0..m {
            let (ip, ic, inx) = (idx[(k + m - 1) % m], idx[k], idx[(k + 1) % m]);
            let (a, b, c) = (pts2[ip], pts2[ic], pts2[inx]);
            if cross2(a, b, c) * sign <= 0.0 {
                continue;
            }
            let blocked = idx.iter().any(|&j| {
                j != ip && j != ic && j != inx && {
                    let p = pts2[j];
                    cross2(a, b, p) * sign >= 0.0
                        && cross2(b, c, p) * sign >= 0.0
                        && cross2(c, a, p) * sign >= 0.0
                }
            });
            if blocked {
                continue;
            }
            out.push([ring[ip], ring[ic], ring[inx]]);
            idx.remove(k);
            clipped = true;
            break;
        }
        if !clipped {
            return Err(BooleanError::Degenerate("ear clipping"));
        }
    }
    out.push([ring[idx[0]], ring[idx[1]], ring[idx[2]]]);
    Ok(out)
}

/// The box around each face of a body.
fn face_boxes(body: &Body) -> Vec<([f64; 3], [f64; 3])> {
    body.faces
        .iter()
        .map(|ring| {
            let mut lo = [f64::INFINITY; 3];
            let mut hi = [f64::NEG_INFINITY; 3];
            for &v in ring {
                let p = body.vertices[v];
                for (k, x) in [p.x, p.y, p.z].into_iter().enumerate() {
                    lo[k] = lo[k].min(x);
                    hi[k] = hi[k].max(x);
                }
            }
            (lo, hi)
        })
        .collect()
}

/// True when the box around `poly`, grown by `eps`, meets `bx`.
fn meets(poly: &[Point3], bx: &([f64; 3], [f64; 3]), eps: f64) -> bool {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in poly {
        for (k, x) in [p.x, p.y, p.z].into_iter().enumerate() {
            lo[k] = lo[k].min(x);
            hi[k] = hi[k].max(x);
        }
    }
    (0..3).all(|k| lo[k] <= bx.1[k] + eps && hi[k] >= bx.0[k] - eps)
}

/// Splits every triangle by the planes of the other body's faces. A plane only cuts a fragment
/// whose box meets the box of that face: the other body's surface can cross a fragment only
/// where one of its faces is, so a fragment away from a face needs no cut by that face's plane.
/// Returns convex fragments.
fn split_all(
    tris: &[Tri],
    planes: &[Plane],
    boxes: &[([f64; 3], [f64; 3])],
    eps: f64,
) -> Vec<Vec<Point3>> {
    let mut cur: Vec<Vec<Point3>> = tris.iter().map(|t| t.to_vec()).collect();
    for (pl, bx) in planes.iter().zip(boxes) {
        let mut next = Vec::with_capacity(cur.len());
        for poly in cur {
            if !meets(&poly, bx, eps) {
                next.push(poly);
                continue;
            }
            match split_poly(&poly, pl, eps) {
                None => next.push(poly),
                Some((a, b)) => {
                    if a.len() >= 3 {
                        next.push(a);
                    }
                    if b.len() >= 3 {
                        next.push(b);
                    }
                }
            }
        }
        cur = next;
    }
    cur
}

/// Splits a convex polygon by a plane, or returns `None` when the plane does not cut its
/// interior. Crossing points are computed from the edge's endpoints in a fixed order, so the two
/// fragments that share an edge get identical points.
fn split_poly(poly: &[Point3], pl: &Plane, eps: f64) -> Option<(Vec<Point3>, Vec<Point3>)> {
    let s: Vec<f64> = poly.iter().map(|&p| dist_plane(pl, p)).collect();
    if !(s.iter().any(|&x| x > eps) && s.iter().any(|&x| x < -eps)) {
        return None;
    }
    let m = poly.len();
    let mut pos = Vec::new();
    let mut neg = Vec::new();
    for k in 0..m {
        let k2 = (k + 1) % m;
        let (p, q, sp, sq) = (poly[k], poly[k2], s[k], s[k2]);
        if sp > eps {
            pos.push(p);
        } else if sp < -eps {
            neg.push(p);
        } else {
            pos.push(p);
            neg.push(p);
        }
        if (sp > eps && sq < -eps) || (sp < -eps && sq > eps) {
            let x = crossing(p, q, sp, sq);
            pos.push(x);
            neg.push(x);
        }
    }
    Some((tidy(pos, eps), tidy(neg, eps)))
}

fn crossing(p: Point3, q: Point3, sp: f64, sq: f64) -> Point3 {
    let ((a, b), (sa, sb)) = if lex(p) <= lex(q) {
        ((p, q), (sp, sq))
    } else {
        ((q, p), (sq, sp))
    };
    let t = sa / (sa - sb);
    Point3::new(
        a.x + (b.x - a.x) * t,
        a.y + (b.y - a.y) * t,
        a.z + (b.z - a.z) * t,
    )
}

fn lex(p: Point3) -> (f64, f64, f64) {
    (p.x, p.y, p.z)
}

/// Drops corners that repeat within `eps`, and drops pieces with no area.
fn tidy(mut pts: Vec<Point3>, eps: f64) -> Vec<Point3> {
    pts.dedup_by(|a, b| dist(*a, *b) <= eps);
    while pts.len() > 1 && dist(pts[0], pts[pts.len() - 1]) <= eps {
        pts.pop();
    }
    if pts.len() < 3 {
        return Vec::new();
    }
    let p0 = pts[0];
    let area: f64 = (1..pts.len() - 1)
        .map(|k| {
            let c = pts[k].sub(p0).cross(pts[k + 1].sub(p0));
            c.dot(c).sqrt()
        })
        .sum::<f64>()
        / 2.0;
    if area <= eps * eps.sqrt() {
        return Vec::new();
    }
    pts
}

/// Splits every triangle edge at any vertex that lies strictly inside it, until no T-junction is
/// left. Each split is applied on both sides, since the neighbour's edge holds the same vertex.
fn repair_t_junctions(mut tris: Vec<Tri>, eps: f64) -> Vec<Tri> {
    for _ in 0..64 {
        let mut verts: Vec<Point3> = Vec::new();
        for t in &tris {
            for &p in t {
                if !verts.iter().any(|q| dist(*q, p) <= eps) {
                    verts.push(p);
                }
            }
        }
        let mut changed = false;
        let mut out: Vec<Tri> = Vec::with_capacity(tris.len());
        for t in &tris {
            let mut done = false;
            for k in 0..3 {
                let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                if let Some(w) = verts
                    .iter()
                    .copied()
                    .find(|&w| strictly_between(a, b, w, eps))
                {
                    out.push([a, w, c]);
                    out.push([w, b, c]);
                    done = true;
                    changed = true;
                    break;
                }
            }
            if !done {
                out.push(*t);
            }
        }
        tris = out;
        if !changed {
            break;
        }
    }
    tris
}

/// Whether `w` lies on the open segment from `a` to `b`, within `eps`.
fn strictly_between(a: Point3, b: Point3, w: Point3, eps: f64) -> bool {
    let ab = b.sub(a);
    let len2 = ab.dot(ab);
    if len2 <= 0.0 {
        return false;
    }
    let t = w.sub(a).dot(ab) / len2;
    if t <= 1e-9 || t >= 1.0 - 1e-9 {
        return false;
    }
    let foot = Point3::new(a.x + ab.x * t, a.y + ab.y * t, a.z + ab.z * t);
    dist(foot, w) <= eps && dist(w, a) > eps && dist(w, b) > eps
}

fn dist(a: Point3, b: Point3) -> f64 {
    a.sub(b).dot(a.sub(b)).sqrt()
}

fn diagonal(body: &Body) -> f64 {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in &body.vertices {
        for (k, v) in [p.x, p.y, p.z].into_iter().enumerate() {
            lo[k] = lo[k].min(v);
            hi[k] = hi[k].max(v);
        }
    }
    (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f64>().sqrt()
}

/// Turns a closed triangle set back into a body, welding corners within `tol`, so that further
/// booleans and blends can use it as an input.
///
/// # Errors
///
/// Returns [`BooleanError::Degenerate`] when a triangle repeats a corner after welding.
pub fn mesh_to_body(mesh: &Mesh, tol: f64) -> Result<Body, BooleanError> {
    let mut vertices: Vec<Point3> = Vec::new();
    let mut faces: Vec<Vec<usize>> = Vec::with_capacity(mesh.triangles.len());
    for t in &mesh.triangles {
        let mut ids = [0usize; 3];
        for (slot, &p) in ids.iter_mut().zip(t.iter()) {
            *slot = match vertices.iter().position(|q| dist(*q, p) <= tol) {
                Some(i) => i,
                None => {
                    vertices.push(p);
                    vertices.len() - 1
                }
            };
        }
        if ids[0] == ids[1] || ids[1] == ids[2] || ids[2] == ids[0] {
            return Err(BooleanError::Degenerate("triangle"));
        }
        faces.push(ids.to_vec());
    }
    Ok(Body { vertices, faces })
}

/// The triangles of a planar body, as a mesh, with each face ear-clipped.
///
/// # Errors
///
/// Returns [`BooleanError::Body`] when the body is not closed and oriented, and
/// [`BooleanError::Degenerate`] when a face cannot be triangulated.
pub fn to_mesh(body: &Body) -> Result<Mesh, BooleanError> {
    body.validate_with_holes()?;
    Ok(Mesh {
        triangles: triangulate(body)?,
    })
}
