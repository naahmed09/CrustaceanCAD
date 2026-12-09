//! mcad-brep: the B-rep topology spike (P10.0, partial). See ADR-0013.
//!
//! A body is a list of vertices and a list of faces. Each face is a closed ring of vertex
//! indices, with its outward normal given by the right-hand rule on the ring order. A body is
//! valid when it is a closed, consistently oriented surface: every undirected edge is used by
//! exactly two faces, traversed once in each direction, and the Euler characteristic
//! `V - E + F` is 2 for a sphere-like body.
//!
//! Builders: [`Body::cuboid`] (8 vertices, 6 faces) and [`Body::prism`] (a convex regular
//! polygon extruded along z). [`Body::volume`] uses the divergence theorem on the face rings.
//!
//! Not done: geometry on edges and faces (the spike uses straight edges and planar faces only),
//! booleans, fillets, chamfers, sweeps, lofts, and SAT I/O. See STATUS.md for the spike's
//! findings.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

pub mod blend;
pub mod boolean;
pub mod curved;
pub mod primitives;
pub mod section;
pub mod solids;
pub mod topo;

/// A point in 3D space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point3 {
    /// X coordinate.
    pub x: f64,
    /// Y coordinate.
    pub y: f64,
    /// Z coordinate.
    pub z: f64,
}

impl Point3 {
    /// A point at `(x, y, z)`.
    #[must_use]
    pub fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    fn sub(self, o: Point3) -> Point3 {
        Point3::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }

    fn cross(self, o: Point3) -> Point3 {
        Point3::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    fn dot(self, o: Point3) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    fn add(self, o: Point3) -> Point3 {
        Point3::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }

    fn scale(self, k: f64) -> Point3 {
        Point3::new(self.x * k, self.y * k, self.z * k)
    }
}

/// Edge counts: undirected uses, then directed uses.
type EdgeUses = (
    BTreeMap<(usize, usize), usize>,
    BTreeMap<(usize, usize), usize>,
);

/// A body: its vertices and its faces, each face being a ring of vertex indices.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Body {
    /// Vertex positions.
    pub vertices: Vec<Point3>,
    /// Faces as rings of indices into `vertices`, outward by the right-hand rule.
    pub faces: Vec<Vec<usize>>,
}

/// Why a body is not a valid closed surface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TopologyError {
    /// A face has fewer than three vertices.
    FaceTooSmall {
        /// The face index.
        face: usize,
    },
    /// A face names a vertex that does not exist, or repeats one.
    BadRing {
        /// The face index.
        face: usize,
    },
    /// A vertex is not used by any face.
    UnusedVertex(usize),
    /// An edge is not used by exactly two faces, or is not traversed once in each direction.
    NotClosedOrOriented {
        /// The edge's two vertex indices, lower first.
        edge: (usize, usize),
    },
    /// `V - E + F` is not 2.
    Euler {
        /// Vertices.
        v: usize,
        /// Edges.
        e: usize,
        /// Faces.
        f: usize,
    },
}

impl std::fmt::Display for TopologyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TopologyError::FaceTooSmall { face } => {
                write!(f, "face {face} has fewer than 3 vertices")
            }
            TopologyError::BadRing { face } => write!(f, "face {face} has a bad vertex ring"),
            TopologyError::UnusedVertex(v) => write!(f, "vertex {v} is not used by any face"),
            TopologyError::NotClosedOrOriented { edge } => {
                write!(
                    f,
                    "edge {edge:?} is not shared by two faces traversed in opposite directions"
                )
            }
            TopologyError::Euler { v, e, f: faces } => {
                write!(f, "V - E + F = {v} - {e} + {faces} is not 2")
            }
        }
    }
}

impl std::error::Error for TopologyError {}

impl Body {
    /// An axis-aligned box from `min` to `max`, with outward faces.
    #[must_use]
    pub fn cuboid(min: Point3, max: Point3) -> Self {
        let corner = |i: usize| {
            Point3::new(
                if i & 1 == 1 { max.x } else { min.x },
                if i & 2 == 2 { max.y } else { min.y },
                if i & 4 == 4 { max.z } else { min.z },
            )
        };
        let vertices = (0..8).map(corner).collect();
        let faces = vec![
            vec![0, 2, 3, 1],
            vec![4, 5, 7, 6],
            vec![0, 1, 5, 4],
            vec![2, 6, 7, 3],
            vec![0, 4, 6, 2],
            vec![1, 3, 7, 5],
        ];
        Self { vertices, faces }
    }

    /// A prism: the regular `sides`-gon of `radius` in the XY plane, extruded by `height` along z.
    /// `sides` below 3 gives an empty body.
    #[must_use]
    pub fn prism(sides: usize, radius: f64, height: f64) -> Self {
        if sides < 3 {
            return Self::default();
        }
        let mut vertices = Vec::with_capacity(2 * sides);
        for i in 0..sides {
            let a = std::f64::consts::TAU * i as f64 / sides as f64;
            vertices.push(Point3::new(radius * a.cos(), radius * a.sin(), 0.0));
        }
        for i in 0..sides {
            let p = vertices[i];
            vertices.push(Point3::new(p.x, p.y, height));
        }
        let mut faces = Vec::with_capacity(sides + 2);
        faces.push((0..sides).rev().collect::<Vec<_>>());
        faces.push((sides..2 * sides).collect::<Vec<_>>());
        for i in 0..sides {
            let j = (i + 1) % sides;
            faces.push(vec![i, j, sides + j, sides + i]);
        }
        Self { vertices, faces }
    }

    /// The undirected edges with their use counts, and the directed edges seen.
    fn edge_uses(&self) -> EdgeUses {
        let mut undirected = BTreeMap::new();
        let mut directed = BTreeMap::new();
        for ring in &self.faces {
            for (k, &a) in ring.iter().enumerate() {
                let Some(&b) = ring.get((k + 1) % ring.len()) else {
                    continue;
                };
                *undirected.entry((a.min(b), a.max(b))).or_insert(0) += 1;
                *directed.entry((a, b)).or_insert(0) += 1;
            }
        }
        (undirected, directed)
    }

    /// Checks that the body is a closed, consistently oriented surface with Euler characteristic
    /// 2.
    ///
    /// # Errors
    ///
    /// Returns the first [`TopologyError`] found.
    pub fn validate(&self) -> Result<(), TopologyError> {
        self.validate_genus(false)
    }

    /// Like [`Body::validate`], but a body with holes through it is allowed: the Euler
    /// characteristic may be `2 - 2 * genus` for any genus (a torus has 0). More than one piece
    /// (a characteristic above 2) is still refused.
    ///
    /// # Errors
    ///
    /// Returns the first [`TopologyError`] found.
    pub fn validate_with_holes(&self) -> Result<(), TopologyError> {
        self.validate_genus(true)
    }

    fn validate_genus(&self, holes: bool) -> Result<(), TopologyError> {
        let mut used = vec![false; self.vertices.len()];
        for (face, ring) in self.faces.iter().enumerate() {
            if ring.len() < 3 {
                return Err(TopologyError::FaceTooSmall { face });
            }
            let mut seen = Vec::with_capacity(ring.len());
            for &v in ring {
                match used.get_mut(v) {
                    Some(slot) if !seen.contains(&v) => {
                        *slot = true;
                        seen.push(v);
                    }
                    _ => return Err(TopologyError::BadRing { face }),
                }
            }
        }
        if let Some(v) = used.iter().position(|u| !u) {
            return Err(TopologyError::UnusedVertex(v));
        }
        let (undirected, directed) = self.edge_uses();
        for (&(lo, hi), &count) in &undirected {
            let forward = directed.get(&(lo, hi)).copied().unwrap_or(0);
            let backward = directed.get(&(hi, lo)).copied().unwrap_or(0);
            if count != 2 || forward != 1 || backward != 1 {
                return Err(TopologyError::NotClosedOrOriented { edge: (lo, hi) });
            }
        }
        let (v, e, f) = (self.vertices.len(), undirected.len(), self.faces.len());
        let chi = v as i64 - e as i64 + f as i64;
        let ok = if holes {
            chi <= 2 && chi % 2 == 0
        } else {
            chi == 2
        };
        if !ok {
            return Err(TopologyError::Euler { v, e, f });
        }
        Ok(())
    }

    /// The enclosed volume, by the divergence theorem over fan triangles of each face. It is
    /// positive for a body with outward faces.
    #[must_use]
    pub fn volume(&self) -> f64 {
        let mut total = 0.0;
        for ring in &self.faces {
            let Some(&first) = ring.first() else {
                continue;
            };
            let Some(p0) = self.vertices.get(first).copied() else {
                continue;
            };
            for k in 1..ring.len().saturating_sub(1) {
                let (Some(&a), Some(&b)) = (ring.get(k), ring.get(k + 1)) else {
                    continue;
                };
                if let (Some(pa), Some(pb)) = (self.vertices.get(a), self.vertices.get(b)) {
                    total += p0.dot(pa.sub(p0).cross(pb.sub(p0))) / 6.0;
                }
            }
        }
        total
    }
}
