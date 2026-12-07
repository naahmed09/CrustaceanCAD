//! Full topology for solids (P10.1, partial): lumps, shells, faces, loops, coedges, edges and
//! vertices, each linked by index, with a line bound to each edge and a plane to each face.
//!
//! A [`Solid`] is built from a spike [`Body`] with [`Solid::from_body`]. A coedge is one use of an
//! edge by one loop. Its partner is the coedge on the other side of the edge, traversed the other
//! way. Loops are cyclic lists of coedges. [`Solid::validate`] checks every link and binding: ids
//! in range, partner symmetry, loop continuity, one shell per face, Euler characteristic 2 per
//! shell, and that vertices lie on their edge's line and their face's plane.
//!
//! Ids are plain indices into the solid's vectors. The fields are public so that tests can break
//! them, but a solid is only meaningful after [`Solid::validate`] passes.
//!
//! Not done: curves other than lines and surfaces other than planes, topology edits (add, split,
//! merge), and the boolean operations (P10.3).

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

/// Distance within which a point counts as on a line or plane.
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
}

/// Geometry bound to a face.
#[derive(Debug, Clone, PartialEq)]
pub enum Surface {
    /// A plane through `origin` with unit normal `normal`.
    Plane {
        /// A point on the plane.
        origin: Point3,
        /// The unit normal, outward for an outward face.
        normal: Point3,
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
    /// The coedge on the other face, traversed the other way.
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

/// A face: its loops, its plane and its shell.
#[derive(Debug, Clone, PartialEq)]
pub struct Face {
    /// The bound plane, if any.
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
    /// A shell does not have Euler characteristic 2.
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
    /// A vertex is not on its edge's line.
    OffCurve(EdgeId),
    /// A vertex of a face is not on its plane.
    OffSurface(FaceId),
    /// A plane or line has a zero normal or direction.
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
                write!(f, "shell {shell}: V - E + F = {v} - {e} + {faces} is not 2")
            }
            TopoError::OffCurve(e) => write!(f, "edge {e} has a vertex off its line"),
            TopoError::OffSurface(x) => write!(f, "face {x} has a vertex off its plane"),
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
fn newell_normal(points: &[Point3]) -> Option<Point3> {
    let mut n = Point3::new(0.0, 0.0, 0.0);
    for (i, p) in points.iter().enumerate() {
        let q = points.get((i + 1) % points.len())?;
        n.x += (p.y - q.y) * (p.z + q.z);
        n.y += (p.z - q.z) * (p.x + q.x);
        n.z += (p.x - q.x) * (p.y + q.y);
    }
    let len = n.dot(n).sqrt();
    if len < 1e-12 {
        None
    } else {
        Some(Point3::new(n.x / len, n.y / len, n.z / len))
    }
}

fn unit(v: Point3) -> Option<Point3> {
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

fn distance_to_plane(p: Point3, origin: Point3, normal: Point3) -> f64 {
    p.sub(origin).dot(normal).abs()
}

fn get<'a, T>(v: &'a [T], index: usize, what: &'static str) -> Result<&'a T, TopoError> {
    v.get(index).ok_or(TopoError::BadIndex { what, index })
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
        let mut s = Solid {
            vertices: body
                .vertices
                .iter()
                .map(|&point| Vertex { point })
                .collect(),
            lumps: vec![Lump { shells: vec![0] }],
            shells: vec![Shell {
                faces: Vec::new(),
                lump: 0,
            }],
            ..Solid::default()
        };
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
                edge_of.insert((lo, hi), s.edges.len());
                s.edges.push(Edge {
                    start: lo,
                    end: hi,
                    curve,
                    coedges: Vec::new(),
                });
            }
        }
        let mut directed: BTreeMap<(usize, usize), CoedgeId> = BTreeMap::new();
        for ring in &body.faces {
            let face_id = s.faces.len();
            let loop_id = s.loops.len();
            let first = s.coedges.len();
            let n = ring.len();
            for (k, &a) in ring.iter().enumerate() {
                let b = ring[(k + 1) % n];
                let edge = edge_of[&(a.min(b), a.max(b))];
                let reversed = a != s.edges[edge].start;
                let cid = s.coedges.len();
                s.coedges.push(Coedge {
                    edge,
                    reversed,
                    next: first + (k + 1) % n,
                    prev: first + (k + n - 1) % n,
                    partner: cid,
                    loop_id,
                });
                s.edges[edge].coedges.push(cid);
                directed.insert((a, b), cid);
            }
            s.loops.push(Loop {
                first,
                face: face_id,
            });
            let points: Vec<Point3> = ring.iter().map(|&v| body.vertices[v]).collect();
            let surface = newell_normal(&points).map(|normal| Surface::Plane {
                origin: points[0],
                normal,
            });
            s.faces.push(Face {
                surface,
                loops: vec![loop_id],
                shell: 0,
            });
            s.shells[0].faces.push(face_id);
        }
        for (&(a, b), &cid) in &directed {
            let partner = *directed.get(&(b, a)).ok_or(TopoError::Body(
                TopologyError::NotClosedOrOriented {
                    edge: (a.min(b), a.max(b)),
                },
            ))?;
            s.coedges[cid].partner = partner;
        }
        Ok(s)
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

    /// The vertices of a face's first loop, in loop order.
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
            if let Some(Curve::Line { origin, dir }) = &edge.curve {
                if unit(*dir).is_none() {
                    return Err(TopoError::Degenerate("edge line"));
                }
                for v in [edge.start, edge.end] {
                    let p = self.vertices[v].point;
                    if distance_to_line(p, *origin, *dir) > TOLERANCE {
                        return Err(TopoError::OffCurve(i));
                    }
                }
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
                if let Some(Surface::Plane { origin, normal }) = &face.surface {
                    if unit(*normal).is_none() {
                        return Err(TopoError::Degenerate("face plane"));
                    }
                    for p in self.face_points(fid) {
                        if distance_to_plane(p, *origin, *normal) > TOLERANCE {
                            return Err(TopoError::OffSurface(fid));
                        }
                    }
                }
            }
            let (v, e, f) = (vertices.len(), edges.len(), shell.faces.len());
            if v as i64 - e as i64 + f as i64 != 2 {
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

    /// The enclosed volume, by the divergence theorem over the face loops. Positive for outward
    /// faces.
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
