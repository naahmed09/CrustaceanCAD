//! Full topology for solids (P10.1, extended in P10.2): lumps, shells, faces, loops, coedges,
//! edges and vertices, each linked by index, with curves bound to edges and surfaces to faces.
//!
//! Curves: lines and circles. Surfaces: planes, cylinders, cones (given by apex, axis and slope),
//! spheres and tori. A coedge is one use of an edge by one loop. Its partner is the coedge on the
//! other side of the edge, traversed the other way. [`Solid::validate`] checks every link and
//! binding: ids in range, partner symmetry, loop continuity, edges used by exactly two coedges,
//! one shell per face, Euler characteristic `2 - 2 * genus` per shell, and vertices on their
//! curves and surfaces.
//!
//! [`Solid::from_body`] builds a planar solid from the spike [`Body`]. Curved solids are built by
//! the functions in [`crate::curved`], which use the crate-private `assemble`.
//!
//! Ids are plain indices into the solid's vectors. The fields are public so that tests can break
//! them, but a solid is only meaningful after [`Solid::validate`] passes.
//!
//! Not done: topology edits (add, split, merge, remove), curves other than lines and circles,
//! surfaces other than the five above, and the boolean operations (P10.3).

use std::collections::{BTreeMap, BTreeSet};

use crate::{Body, Point3, TopologyError};

/// Index of a vertex in [`Solid::vertices`].
pub type VertexId = usize;
/// Index of an edge in [`Solid::edges`].
pub type EdgeId = usize;
/// Index of a coedge in [`Solid::coedges`].
pub type CoedgeId = usize;
/// Index of a loop in [`Solid::loops`].
pub type LoopId = usize;
/// Index of a face in [`Solid::faces`].
pub type FaceId = usize;
/// Index of a shell in [`Solid::shells`].
pub type ShellId = usize;

/// Distance within which a point counts as on a curve or surface.
pub const TOLERANCE: f64 = 1e-7;

/// Geometry bound to an edge.
#[derive(Debug, Clone, PartialEq)]
pub enum Curve {
    /// A line through `origin` with unit direction `dir`.
    Line {
        /// A point on the line.
        origin: Point3,
        /// The unit direction.
        dir: Point3,
    },
    /// A circle with centre `center`, unit normal `normal` and radius `radius`.
    Circle {
        /// The centre.
        center: Point3,
        /// The unit normal of the circle's plane.
        normal: Point3,
        /// The radius.
        radius: f64,
    },
}

/// Geometry bound to a face.
#[derive(Debug, Clone, PartialEq)]
pub enum Surface {
    /// A plane through `origin` with unit normal `normal`.
    Plane {
        /// A point on the plane.
        origin: Point3,
        /// The unit normal.
        normal: Point3,
    },
    /// An infinite circular cylinder about the line through `origin` with unit direction `axis`.
    Cylinder {
        /// A point on the axis.
        origin: Point3,
        /// The unit axis.
        axis: Point3,
        /// The radius.
        radius: f64,
    },
    /// A cone with apex `apex`, unit axis `axis` and slope `slope`, the radius divided by the
    /// distance from the apex along the axis. Both nappes are included.
    Cone {
        /// The apex.
        apex: Point3,
        /// The unit axis.
        axis: Point3,
        /// Radius per unit distance from the apex.
        slope: f64,
    },
    /// A sphere.
    Sphere {
        /// The centre.
        center: Point3,
        /// The radius.
        radius: f64,
    },
    /// A torus about the axis through `center` with unit direction `axis`.
    Torus {
        /// The centre.
        center: Point3,
        /// The unit axis.
        axis: Point3,
        /// Distance from the axis to the tube's centre circle.
        major: f64,
        /// Radius of the tube.
        minor: f64,
    },
}

/// A vertex.
#[derive(Debug, Clone, PartialEq)]
pub struct Vertex {
    /// Its position.
    pub point: Point3,
}

/// An edge between two vertices, with its curve and its two coedges.
#[derive(Debug, Clone, PartialEq)]
pub struct Edge {
    /// The start vertex.
    pub start: VertexId,
    /// The end vertex.
    pub end: VertexId,
    /// The bound curve, if any.
    pub curve: Option<Curve>,
    /// The coedges that use this edge.
    pub coedges: Vec<CoedgeId>,
}

/// One use of an edge by a loop.
#[derive(Debug, Clone, PartialEq)]
pub struct Coedge {
    /// The edge used.
    pub edge: EdgeId,
    /// True when the loop traverses the edge from its end to its start.
    pub reversed: bool,
    /// The next coedge in the loop.
    pub next: CoedgeId,
    /// The previous coedge in the loop.
    pub prev: CoedgeId,
    /// The coedge on the other side of the edge, traversed the other way.
    pub partner: CoedgeId,
    /// The loop this coedge belongs to.
    pub loop_id: LoopId,
}

/// A closed cycle of coedges that bounds a face.
#[derive(Debug, Clone, PartialEq)]
pub struct Loop {
    /// Any coedge of the loop; walking `next` from it visits the whole loop.
    pub first: CoedgeId,
    /// The face the loop bounds.
    pub face: FaceId,
}

/// A face: its loops, its surface and its shell.
#[derive(Debug, Clone, PartialEq)]
pub struct Face {
    /// The bound surface, if any.
    pub surface: Option<Surface>,
    /// The loops that bound it.
    pub loops: Vec<LoopId>,
    /// The shell it belongs to.
    pub shell: ShellId,
}

/// A closed set of faces.
#[derive(Debug, Clone, PartialEq)]
pub struct Shell {
    /// The faces, which must each name this shell.
    pub faces: Vec<FaceId>,
    /// The lump the shell belongs to.
    pub lump: usize,
    /// The genus: 0 for a sphere-like shell, 1 for a torus-like one.
    pub genus: u32,
}

/// A connected solid region bounded by shells.
#[derive(Debug, Clone, PartialEq)]
pub struct Lump {
    /// The shells that bound it.
    pub shells: Vec<ShellId>,
}

/// A solid: the full set of topology records.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Solid {
    /// Vertices.
    pub vertices: Vec<Vertex>,
    /// Edges.
    pub edges: Vec<Edge>,
    /// Coedges.
    pub coedges: Vec<Coedge>,
    /// Loops.
    pub loops: Vec<Loop>,
    /// Faces.
    pub faces: Vec<Face>,
    /// Shells.
    pub shells: Vec<Shell>,
    /// Lumps.
    pub lumps: Vec<Lump>,
}

/// Why a solid is not valid, or could not be built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TopoError {
    /// The spike body is not a closed surface.
    Body(TopologyError),
    /// A link points at a record that does not exist.
    BadIndex {
        /// Which kind of record and field.
        what: &'static str,
        /// The bad index.
        index: usize,
    },
    /// A coedge's partner does not point back, or is on the same edge in the same direction.
    PartnerMismatch(CoedgeId),
    /// A loop is empty, does not close, or its coedges disagree about their loop.
    LoopBroken(LoopId),
    /// A loop's coedges do not meet end to start.
    LoopNotContinuous(LoopId),
    /// An edge is not used by exactly two coedges.
    EdgeUse(EdgeId),
    /// A face has no loop, or a loop names another face.
    FaceLoop(FaceId),
    /// A face is missing from its shell, or a shell lists a face that names another shell.
    ShellMembership(FaceId),
    /// A shell does not have Euler characteristic `2 - 2 * genus`.
    Euler {
        /// The shell.
        shell: ShellId,
        /// Vertices.
        v: usize,
        /// Edges.
        e: usize,
        /// Faces.
        f: usize,
    },
    /// A vertex is not on its edge's curve.
    OffCurve(EdgeId),
    /// A vertex of a face is not on its surface.
    OffSurface(FaceId),
    /// A curve or surface has a zero normal, direction, or a non-positive radius.
    Degenerate(&'static str),
}

impl std::fmt::Display for TopoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TopoError::Body(e) => write!(f, "{e}"),
            TopoError::BadIndex { what, index } => write!(f, "{what} {index} does not exist"),
            TopoError::PartnerMismatch(c) => write!(f, "coedge {c} has a bad partner"),
            TopoError::LoopBroken(l) => write!(f, "loop {l} is broken"),
            TopoError::LoopNotContinuous(l) => write!(f, "loop {l} does not meet end to start"),
            TopoError::EdgeUse(e) => write!(f, "edge {e} is not used by exactly two coedges"),
            TopoError::FaceLoop(x) => write!(f, "face {x} has a bad loop"),
            TopoError::ShellMembership(x) => write!(f, "face {x} is not in exactly its shell"),
            TopoError::Euler {
                shell,
                v,
                e,
                f: faces,
            } => {
                write!(
                    f,
                    "shell {shell}: V - E + F = {v} - {e} + {faces} is not 2 - 2g"
                )
            }
            TopoError::OffCurve(e) => write!(f, "edge {e} has a vertex off its curve"),
            TopoError::OffSurface(x) => write!(f, "face {x} has a vertex off its surface"),
            TopoError::Degenerate(what) => write!(f, "{what} is degenerate"),
        }
    }
}

impl std::error::Error for TopoError {}

impl From<TopologyError> for TopoError {
    fn from(e: TopologyError) -> Self {
        TopoError::Body(e)
    }
}

/// The unit normal of a planar ring by Newell's method, which is outward for an outward ring.
pub(crate) fn newell_normal(points: &[Point3]) -> Option<Point3> {
    let mut n = Point3::new(0.0, 0.0, 0.0);
    for (i, p) in points.iter().enumerate() {
        let q = points.get((i + 1) % points.len())?;
        n.x += (p.y - q.y) * (p.z + q.z);
        n.y += (p.z - q.z) * (p.x + q.x);
        n.z += (p.x - q.x) * (p.y + q.y);
    }
    unit(n)
}

/// The unit vector along `v`, or `None` for a zero vector.
#[must_use]
pub fn unit(v: Point3) -> Option<Point3> {
    let len = v.dot(v).sqrt();
    if len < 1e-12 {
        None
    } else {
        Some(Point3::new(v.x / len, v.y / len, v.z / len))
    }
}

fn distance_to_line(p: Point3, origin: Point3, dir: Point3) -> f64 {
    let w = p.sub(origin);
    let along = w.dot(dir);
    let perp = Point3::new(
        w.x - dir.x * along,
        w.y - dir.y * along,
        w.z - dir.z * along,
    );
    perp.dot(perp).sqrt()
}

/// Distance from `p` to a circle: the larger of its offset from the circle's plane and its
/// radial error within that plane.
fn distance_to_circle(p: Point3, center: Point3, normal: Point3, radius: f64) -> f64 {
    let w = p.sub(center);
    let off = w.dot(normal);
    let in_plane = Point3::new(
        w.x - normal.x * off,
        w.y - normal.y * off,
        w.z - normal.z * off,
    );
    (in_plane.dot(in_plane).sqrt() - radius)
        .abs()
        .max(off.abs())
}

/// Distance from `p` to a surface, measured as the defining function's error. It is zero on the
/// surface and is a usable tolerance test, not an exact Euclidean distance.
#[must_use]
pub fn distance_to_surface(p: Point3, surface: &Surface) -> f64 {
    match surface {
        Surface::Plane { origin, normal } => p.sub(*origin).dot(*normal).abs(),
        Surface::Cylinder {
            origin,
            axis,
            radius,
        } => {
            let w = p.sub(*origin);
            let along = w.dot(*axis);
            let perp = radial(w, *axis, along);
            (perp - radius).abs()
        }
        Surface::Cone { apex, axis, slope } => {
            let w = p.sub(*apex);
            let along = w.dot(*axis);
            let perp = radial(w, *axis, along);
            (perp - (slope * along).abs()).abs()
        }
        Surface::Sphere { center, radius } => {
            (p.sub(*center).dot(p.sub(*center)).sqrt() - radius).abs()
        }
        Surface::Torus {
            center,
            axis,
            major,
            minor,
        } => {
            let w = p.sub(*center);
            let z = w.dot(*axis);
            let rho = radial(w, *axis, z);
            (((rho - major).powi(2) + z * z).sqrt() - minor).abs()
        }
    }
}

/// The length of `w` perpendicular to `axis`, given its component `along` on the axis.
fn radial(w: Point3, axis: Point3, along: f64) -> f64 {
    let perp = Point3::new(
        w.x - axis.x * along,
        w.y - axis.y * along,
        w.z - axis.z * along,
    );
    perp.dot(perp).sqrt()
}

fn get<'a, T>(v: &'a [T], index: usize, what: &'static str) -> Result<&'a T, TopoError> {
    v.get(index).ok_or(TopoError::BadIndex { what, index })
}

/// A face as given to [`assemble`]: its surface and its loop, as (edge, reversed) pairs.
pub(crate) type FaceSpec = (Option<Surface>, Vec<(EdgeId, bool)>);

/// An edge as given to [`assemble`]: its start and end vertices and its curve.
pub(crate) type EdgeSpec = (VertexId, VertexId, Option<Curve>);

/// Builds a one-shell, one-lump solid from edges and faces that each have a single loop. The
/// partners are set by pairing the two uses of each edge, so the caller must give the two uses
/// opposite `reversed` flags. [`Solid::validate`] checks that.
pub(crate) fn assemble(
    vertices: Vec<Point3>,
    edges: Vec<EdgeSpec>,
    faces: Vec<FaceSpec>,
    genus: u32,
) -> Solid {
    let mut s = Solid {
        vertices: vertices.into_iter().map(|point| Vertex { point }).collect(),
        lumps: vec![Lump { shells: vec![0] }],
        shells: vec![Shell {
            faces: Vec::new(),
            lump: 0,
            genus,
        }],
        ..Solid::default()
    };
    for (start, end, curve) in edges {
        s.edges.push(Edge {
            start,
            end,
            curve,
            coedges: Vec::new(),
        });
    }
    for (surface, uses) in faces {
        let face_id = s.faces.len();
        let loop_id = s.loops.len();
        let first = s.coedges.len();
        let n = uses.len();
        for (k, (edge, reversed)) in uses.into_iter().enumerate() {
            let cid = s.coedges.len();
            s.coedges.push(Coedge {
                edge,
                reversed,
                next: first + (k + 1) % n,
                prev: first + (k + n - 1) % n,
                partner: usize::MAX,
                loop_id,
            });
            if let Some(e) = s.edges.get_mut(edge) {
                e.coedges.push(cid);
            }
        }
        s.loops.push(Loop {
            first,
            face: face_id,
        });
        s.faces.push(Face {
            surface,
            loops: vec![loop_id],
            shell: 0,
        });
        s.shells[0].faces.push(face_id);
    }
    for edge in &s.edges {
        if let [a, b] = edge.coedges.as_slice() {
            let (a, b) = (*a, *b);
            if let Some(c) = s.coedges.get_mut(a) {
                c.partner = b;
            }
            if let Some(c) = s.coedges.get_mut(b) {
                c.partner = a;
            }
        }
    }
    s
}

impl Solid {
    /// A solid with one lump and one shell, built from a spike body. Edges get lines through
    /// their end points, and faces get planes from Newell's normal of their rings.
    ///
    /// # Errors
    ///
    /// Returns [`TopoError::Body`] when the body is not a closed, oriented surface, and
    /// [`TopoError::Degenerate`] when a face has no normal.
    pub fn from_body(body: &Body) -> Result<Solid, TopoError> {
        body.validate()?;
        let mut edges: Vec<EdgeSpec> = Vec::new();
        let mut edge_of: BTreeMap<(usize, usize), EdgeId> = BTreeMap::new();
        for ring in &body.faces {
            for (k, &a) in ring.iter().enumerate() {
                let b = ring[(k + 1) % ring.len()];
                let (lo, hi) = (a.min(b), a.max(b));
                if edge_of.contains_key(&(lo, hi)) {
                    continue;
                }
                let p_lo = body.vertices[lo];
                let p_hi = body.vertices[hi];
                let curve = unit(p_hi.sub(p_lo)).map(|dir| Curve::Line { origin: p_lo, dir });
                edge_of.insert((lo, hi), edges.len());
                edges.push((lo, hi, curve));
            }
        }
        let mut faces: Vec<FaceSpec> = Vec::new();
        for ring in &body.faces {
            let mut uses = Vec::with_capacity(ring.len());
            for (k, &a) in ring.iter().enumerate() {
                let b = ring[(k + 1) % ring.len()];
                let edge = edge_of[&(a.min(b), a.max(b))];
                let reversed = a != edges[edge].0;
                uses.push((edge, reversed));
            }
            let points: Vec<Point3> = ring.iter().map(|&v| body.vertices[v]).collect();
            let surface = newell_normal(&points).map(|normal| Surface::Plane {
                origin: points[0],
                normal,
            });
            faces.push((surface, uses));
        }
        Ok(assemble(body.vertices.clone(), edges, faces, 0))
    }

    /// True when every face is planar, so [`Solid::volume`] is exact.
    #[must_use]
    pub fn is_planar(&self) -> bool {
        self.faces.iter().all(|f| {
            !matches!(
                f.surface,
                Some(
                    Surface::Cylinder { .. }
                        | Surface::Cone { .. }
                        | Surface::Sphere { .. }
                        | Surface::Torus { .. }
                )
            )
        })
    }

    /// The start vertex of a coedge, in the direction its loop traverses it.
    fn start_of(&self, c: &Coedge) -> Option<VertexId> {
        let e = self.edges.get(c.edge)?;
        Some(if c.reversed { e.end } else { e.start })
    }

    /// The end vertex of a coedge, in the direction its loop traverses it.
    fn end_of(&self, c: &Coedge) -> Option<VertexId> {
        let e = self.edges.get(c.edge)?;
        Some(if c.reversed { e.start } else { e.end })
    }

    /// The start vertices of a face's first loop, in loop order.
    #[must_use]
    pub fn face_points(&self, face: FaceId) -> Vec<Point3> {
        let Some(f) = self.faces.get(face) else {
            return Vec::new();
        };
        let Some(&lid) = f.loops.first() else {
            return Vec::new();
        };
        let Some(lp) = self.loops.get(lid) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut cid = lp.first;
        for _ in 0..self.coedges.len() {
            let Some(c) = self.coedges.get(cid) else {
                break;
            };
            if let Some(v) = self.start_of(c).and_then(|v| self.vertices.get(v)) {
                out.push(v.point);
            }
            cid = c.next;
            if cid == lp.first {
                break;
            }
        }
        out
    }

    /// Checks every link and binding in the solid.
    ///
    /// # Errors
    ///
    /// Returns the first [`TopoError`] found.
    pub fn validate(&self) -> Result<(), TopoError> {
        for c in &self.coedges {
            get(&self.edges, c.edge, "edge")?;
            get(&self.loops, c.loop_id, "loop")?;
        }
        for (i, edge) in self.edges.iter().enumerate() {
            get(&self.vertices, edge.start, "vertex")?;
            get(&self.vertices, edge.end, "vertex")?;
            for &cid in &edge.coedges {
                get(&self.coedges, cid, "coedge")?;
            }
            if edge.coedges.len() != 2 {
                return Err(TopoError::EdgeUse(i));
            }
            match &edge.curve {
                Some(Curve::Line { origin, dir }) => {
                    if unit(*dir).is_none() {
                        return Err(TopoError::Degenerate("edge line"));
                    }
                    for v in [edge.start, edge.end] {
                        if distance_to_line(self.vertices[v].point, *origin, *dir) > TOLERANCE {
                            return Err(TopoError::OffCurve(i));
                        }
                    }
                }
                Some(Curve::Circle {
                    center,
                    normal,
                    radius,
                }) => {
                    if unit(*normal).is_none() || *radius <= 0.0 {
                        return Err(TopoError::Degenerate("edge circle"));
                    }
                    for v in [edge.start, edge.end] {
                        if distance_to_circle(self.vertices[v].point, *center, *normal, *radius)
                            > TOLERANCE
                        {
                            return Err(TopoError::OffCurve(i));
                        }
                    }
                }
                None => {}
            }
        }
        for (cid, c) in self.coedges.iter().enumerate() {
            let partner = get(&self.coedges, c.partner, "coedge")?;
            let next = get(&self.coedges, c.next, "coedge")?;
            let prev = get(&self.coedges, c.prev, "coedge")?;
            if partner.partner != cid || partner.edge != c.edge || partner.reversed == c.reversed {
                return Err(TopoError::PartnerMismatch(cid));
            }
            if next.prev != cid || prev.next != cid {
                return Err(TopoError::LoopBroken(c.loop_id));
            }
        }
        for (lid, lp) in self.loops.iter().enumerate() {
            get(&self.faces, lp.face, "face")?;
            let mut cid = lp.first;
            let mut steps = 0usize;
            loop {
                let c = get(&self.coedges, cid, "coedge")?;
                if c.loop_id != lid {
                    return Err(TopoError::LoopBroken(lid));
                }
                let next = get(&self.coedges, c.next, "coedge")?;
                let end = self.end_of(c).ok_or(TopoError::LoopBroken(lid))?;
                let next_start = self.start_of(next).ok_or(TopoError::LoopBroken(lid))?;
                if end != next_start {
                    return Err(TopoError::LoopNotContinuous(lid));
                }
                cid = c.next;
                steps += 1;
                if cid == lp.first {
                    break;
                }
                if steps > self.coedges.len() {
                    return Err(TopoError::LoopBroken(lid));
                }
            }
        }
        let mut in_shell = vec![0usize; self.faces.len()];
        for (sid, shell) in self.shells.iter().enumerate() {
            get(&self.lumps, shell.lump, "lump")?;
            let mut vertices = BTreeSet::new();
            let mut edges = BTreeSet::new();
            for &fid in &shell.faces {
                let face = get(&self.faces, fid, "face")?;
                if face.shell != sid {
                    return Err(TopoError::ShellMembership(fid));
                }
                in_shell[fid] += 1;
                if face.loops.is_empty() {
                    return Err(TopoError::FaceLoop(fid));
                }
                for &lid in &face.loops {
                    let lp = get(&self.loops, lid, "loop")?;
                    if lp.face != fid {
                        return Err(TopoError::FaceLoop(fid));
                    }
                    let mut cid = lp.first;
                    for _ in 0..=self.coedges.len() {
                        let c = get(&self.coedges, cid, "coedge")?;
                        edges.insert(c.edge);
                        vertices.insert(self.start_of(c).ok_or(TopoError::FaceLoop(fid))?);
                        cid = c.next;
                        if cid == lp.first {
                            break;
                        }
                    }
                }
                if let Some(surface) = &face.surface {
                    match surface {
                        Surface::Plane { normal, .. } => {
                            if unit(*normal).is_none() {
                                return Err(TopoError::Degenerate("face plane"));
                            }
                        }
                        Surface::Cylinder { radius, .. } => {
                            if *radius <= 0.0 {
                                return Err(TopoError::Degenerate("cylinder radius"));
                            }
                        }
                        Surface::Cone { slope, .. } => {
                            if *slope <= 0.0 {
                                return Err(TopoError::Degenerate("cone slope"));
                            }
                        }
                        Surface::Sphere { radius, .. } => {
                            if *radius <= 0.0 {
                                return Err(TopoError::Degenerate("sphere radius"));
                            }
                        }
                        Surface::Torus { major, minor, .. } => {
                            if *minor <= 0.0 || *major <= 0.0 {
                                return Err(TopoError::Degenerate("torus radii"));
                            }
                        }
                    }
                    for p in self.face_points(fid) {
                        if distance_to_surface(p, surface) > TOLERANCE {
                            return Err(TopoError::OffSurface(fid));
                        }
                    }
                }
            }
            let (v, e, f) = (vertices.len(), edges.len(), shell.faces.len());
            if v as i64 - e as i64 + f as i64 != 2 - 2 * i64::from(shell.genus) {
                return Err(TopoError::Euler {
                    shell: sid,
                    v,
                    e,
                    f,
                });
            }
        }
        for (fid, count) in in_shell.iter().enumerate() {
            if *count != 1 {
                return Err(TopoError::ShellMembership(fid));
            }
        }
        Ok(())
    }

    /// The enclosed volume, by the divergence theorem over the face loops, where each face is a
    /// polygon through its loop's vertices. Exact for planar solids and positive for outward
    /// faces. For a solid with curved faces it is not exact, and the analytic volume functions in
    /// [`crate::curved`] should be used instead.
    #[must_use]
    pub fn volume(&self) -> f64 {
        let mut total = 0.0;
        for fid in 0..self.faces.len() {
            let pts = self.face_points(fid);
            let Some(&p0) = pts.first() else {
                continue;
            };
            for w in pts.windows(2).skip(1) {
                if let [pa, pb] = w {
                    total += p0.dot(pa.sub(p0).cross(pb.sub(p0))) / 6.0;
                }
            }
        }
        total
    }
}
