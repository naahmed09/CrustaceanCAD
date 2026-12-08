//! Edge blends on planar bodies (P10.4, first step): chamfers and rounds on straight, convex
//! edges where two planar faces meet.
//!
//! Method: for each edge, a cutter prism is built along the edge. Its cross-section is the corner
//! region that the blend removes: a triangle for a chamfer, and the corner outside a polygonal arc
//! for a round. The cutter runs past both ends of the edge by half its length, so the cut ends
//! cleanly on the body's faces. The cutters are subtracted from the body one at a time, with the
//! planar boolean from [`crate::boolean`].
//!
//! Not done: concave edges (refused, because a concave blend adds material), corner blends where
//! three or more edges meet (the result has flat ends there, not a blended corner), curved faces,
//! and variable-radius or setback blends. The round is a polygon with `segments` sides, so it is
//! exact only in the limit of many sides. Nothing here is compared with a reference application.

use std::fmt;

use crate::boolean::{BooleanError, Mesh, Op, boolean, mesh_to_body};
use crate::primitives::{PrimitiveError, extrude};
use crate::topo::{TopoError, newell_normal, unit};
use crate::{Body, Point3, TopologyError};

/// The kind of blend and its size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Blend {
    /// A flat cut at `distance` from the edge on each face.
    Chamfer {
        /// The setback from the edge along each face.
        distance: f64,
    },
    /// A round of `radius` with `segments` straight sides.
    Round {
        /// The radius of the round.
        radius: f64,
        /// How many straight sides the round has (at least 1).
        segments: usize,
    },
}

/// Why a blend could not be done.
#[derive(Debug, Clone, PartialEq)]
pub enum BlendError {
    /// The body is not a closed, oriented surface.
    Body(TopologyError),
    /// A boolean failed.
    Boolean(BooleanError),
    /// The two vertices given are not the ends of an edge between two faces, in that direction.
    NoSuchEdge(usize, usize),
    /// The edge is concave, so a blend would add material, which is not supported.
    Concave(usize, usize),
    /// A parameter, or the geometry of an edge, is degenerate.
    Degenerate(&'static str),
}

impl fmt::Display for BlendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BlendError::Body(e) => write!(f, "{e}"),
            BlendError::Boolean(e) => write!(f, "{e}"),
            BlendError::NoSuchEdge(a, b) => write!(f, "no edge from vertex {a} to vertex {b}"),
            BlendError::Concave(a, b) => write!(f, "edge {a} to {b} is concave"),
            BlendError::Degenerate(what) => write!(f, "{what} is degenerate"),
        }
    }
}

impl std::error::Error for BlendError {}

impl From<TopologyError> for BlendError {
    fn from(e: TopologyError) -> Self {
        BlendError::Body(e)
    }
}

impl From<BooleanError> for BlendError {
    fn from(e: BooleanError) -> Self {
        BlendError::Boolean(e)
    }
}

impl From<TopoError> for BlendError {
    fn from(_: TopoError) -> Self {
        BlendError::Degenerate("topology")
    }
}

/// Blends each listed edge of a planar body, given as a pair of vertex indices, and returns the
/// closed triangle result. Each pair must be an edge of the body in that direction, between two
/// faces that meet at a convex angle.
///
/// # Errors
///
/// Returns [`BlendError::Body`] for an invalid body, [`BlendError::NoSuchEdge`] when a pair is
/// not an edge, [`BlendError::Concave`] for a concave edge, and [`BlendError::Degenerate`] for a
/// bad parameter, an empty edge list, or a degenerate face.
pub fn blend(body: &Body, edges: &[(usize, usize)], kind: Blend) -> Result<Mesh, BlendError> {
    body.validate()?;
    check_kind(kind)?;
    if edges.is_empty() {
        return Err(BlendError::Degenerate("edge list"));
    }
    let scale = diagonal(body).max(1.0);
    let cutters = edges
        .iter()
        .map(|&(a, b)| cutter(body, a, b, kind))
        .collect::<Result<Vec<Body>, BlendError>>()?;
    let mut current = body.clone();
    let mut result = None;
    for c in &cutters {
        let mesh = boolean(&current, c, Op::Subtract)?;
        current = mesh_to_body(&mesh, 1e-9 * scale)?;
        result = Some(mesh);
    }
    result.ok_or(BlendError::Degenerate("edge list"))
}

fn check_kind(kind: Blend) -> Result<(), BlendError> {
    match kind {
        Blend::Chamfer { distance } => {
            if distance > 0.0 && distance.is_finite() {
                Ok(())
            } else {
                Err(BlendError::Degenerate("chamfer distance"))
            }
        }
        Blend::Round { radius, segments } => {
            if !(radius > 0.0 && radius.is_finite()) {
                Err(BlendError::Degenerate("round radius"))
            } else if segments == 0 {
                Err(BlendError::Degenerate("round segments"))
            } else {
                Ok(())
            }
        }
    }
}

/// The cutter prism for one edge: its cross-section extruded along the edge, past both ends.
fn cutter(body: &Body, ia: usize, ib: usize, kind: Blend) -> Result<Body, BlendError> {
    let pa = body.vertices[ia];
    let pb = body.vertices[ib];
    let e = unit(pb.sub(pa)).ok_or(BlendError::Degenerate("edge"))?;
    let (f1, k1) = find_directed(body, ia, ib).ok_or(BlendError::NoSuchEdge(ia, ib))?;
    let (f2, k2) = find_directed(body, ib, ia).ok_or(BlendError::NoSuchEdge(ia, ib))?;
    let ring1 = &body.faces[f1];
    let ring2 = &body.faces[f2];
    let prev_on_1 = ring1[(k1 + ring1.len() - 1) % ring1.len()];
    let next_on_2 = ring2[(k2 + 2) % ring2.len()];
    let n1 = face_normal(body, f1)?;
    let n2 = face_normal(body, f2)?;
    // Directions from the edge into each face. Each must lie inside the other face's half-space
    // for the edge to be convex.
    let w1 = unit(in_plane_perp(body.vertices[prev_on_1].sub(pa), e))
        .ok_or(BlendError::Degenerate("face"))?;
    let w2 = unit(in_plane_perp(body.vertices[next_on_2].sub(pa), e))
        .ok_or(BlendError::Degenerate("face"))?;
    if w1.dot(n2) >= 0.0 || w2.dot(n1) >= 0.0 {
        return Err(BlendError::Concave(ia, ib));
    }
    let profile = match kind {
        Blend::Chamfer { distance } => {
            vec![pa, pa.add(w1.scale(distance)), pa.add(w2.scale(distance))]
        }
        Blend::Round { radius, segments } => round_profile(pa, n1, n2, radius, segments)?,
    };
    let length = pb.sub(pa).dot(pb.sub(pa)).sqrt();
    let margin = 0.5 * length;
    let shifted: Vec<Point3> = profile.iter().map(|p| p.add(e.scale(-margin))).collect();
    let dir = e.scale(length + 2.0 * margin);
    extrude(&shifted, dir).map_err(|err| match err {
        PrimitiveError::NotPlanar
        | PrimitiveError::TooFewPoints
        | PrimitiveError::ZeroDirection
        | PrimitiveError::ParallelDirection => BlendError::Degenerate("cutter"),
    })
}

/// The corner region outside a polygonal arc tangent to both faces, from the edge at `pa`.
/// Returns the edge point followed by the arc points, from one tangent point to the other.
fn round_profile(
    pa: Point3,
    n1: Point3,
    n2: Point3,
    radius: f64,
    segments: usize,
) -> Result<Vec<Point3>, BlendError> {
    // Inward normals of the two faces.
    let m1 = n1.scale(-1.0);
    let m2 = n2.scale(-1.0);
    let c = m1.dot(m2);
    let theta = c.clamp(-1.0, 1.0).acos();
    let sin_theta = theta.sin();
    if sin_theta.abs() < 1e-12 {
        return Err(BlendError::Degenerate("round angle"));
    }
    // The arc centre lies at distance `radius` inside both faces.
    let k = radius / (1.0 + c);
    let centre = pa.add(m1.add(m2).scale(k));
    // Unit vectors from the centre to the two tangent points.
    let a1 = n1;
    let a2 = n2;
    let mut profile = vec![pa];
    for i in 0..=segments {
        let t = i as f64 / segments as f64;
        let s1 = ((1.0 - t) * theta).sin() / sin_theta;
        let s2 = (t * theta).sin() / sin_theta;
        profile.push(centre.add(a1.scale(radius * s1)).add(a2.scale(radius * s2)));
    }
    Ok(profile)
}

fn in_plane_perp(v: Point3, e: Point3) -> Point3 {
    v.sub(e.scale(v.dot(e)))
}

/// The face and ring index where `from` is followed by `to`.
fn find_directed(body: &Body, from: usize, to: usize) -> Option<(usize, usize)> {
    body.faces.iter().enumerate().find_map(|(fi, ring)| {
        let n = ring.len();
        ring.iter()
            .enumerate()
            .find(|&(k, &v)| v == from && ring[(k + 1) % n] == to)
            .map(|(k, _)| (fi, k))
    })
}

fn face_normal(body: &Body, face: usize) -> Result<Point3, BlendError> {
    let pts: Vec<Point3> = body.faces[face].iter().map(|&v| body.vertices[v]).collect();
    newell_normal(&pts).ok_or(BlendError::Degenerate("face"))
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
