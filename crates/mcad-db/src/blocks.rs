//! Block instancing, MINSERT arrays and attribute values (P3.6, partial).
//!
//! A block definition is a list of items: entities, nested inserts, and
//! attribute definitions. [`expand`] flattens an insert into world-space
//! entities. It applies the reference application's order of operations (scale, rotate, then
//! translate), handles MINSERT rows and columns, replaces attribute text with
//! the values carried by the insert, and stops on cycles and excess nesting.
//!
//! Not done: non-uniform scale on circles and arcs (they would become ellipses),
//! and the text height scale. Both are reported as errors or left as-is.

use std::collections::BTreeMap;

use mcad_geom::{Arc2, Circle2, LineSeg, Point2};

use crate::{Database, Entity, Handle, ObjectKind};

/// Deepest nesting allowed before expansion stops.
pub const MAX_DEPTH: usize = 32;

/// A 2D affine transform, stored as `[a, b, c, d, e, f]` with
/// `x' = a*x + c*y + e` and `y' = b*x + d*y + f`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform2 {
    m: [f64; 6],
}

impl Transform2 {
    /// The identity.
    #[must_use]
    pub fn identity() -> Self {
        Self {
            m: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        }
    }

    /// The INSERT transform: scale, then rotate by `rotation_deg`, then translate to `at`.
    #[must_use]
    pub fn insert(at: Point2, sx: f64, sy: f64, rotation_deg: f64) -> Self {
        let (s, c) = rotation_deg.to_radians().sin_cos();
        Self {
            m: [c * sx, s * sx, -s * sy, c * sy, at.x, at.y],
        }
    }

    /// Applies this transform to a point.
    #[must_use]
    pub fn apply(&self, p: Point2) -> Point2 {
        let [a, b, c, d, e, f] = self.m;
        Point2::new(a * p.x + c * p.y + e, b * p.x + d * p.y + f)
    }

    /// The uniform scale of the transform: the square root of the absolute determinant. Text
    /// height is scaled by this.
    #[must_use]
    pub fn scale_factor(&self) -> f64 {
        let [a, b, c, d, _, _] = self.m;
        (a * d - b * c).abs().sqrt()
    }

    /// The rotation of the transform in degrees, counter-clockwise, from its x axis.
    #[must_use]
    pub fn rotation_deg(&self) -> f64 {
        let [a, b, _, _, _, _] = self.m;
        b.atan2(a).to_degrees()
    }

    /// Returns `self` followed by `next`: a point is first transformed by `self`, then by `next`.
    #[must_use]
    pub fn then(&self, next: &Self) -> Self {
        let [a1, b1, c1, d1, e1, f1] = self.m;
        let [a2, b2, c2, d2, e2, f2] = next.m;
        Self {
            m: [
                a1 * a2 + b1 * c2,
                a1 * b2 + b1 * d2,
                c1 * a2 + d1 * c2,
                c1 * b2 + d1 * d2,
                e1 * a2 + f1 * c2 + e2,
                e1 * b2 + f1 * d2 + f2,
            ],
        }
    }

    /// The factor by which areas scale, the absolute determinant of the linear part.
    #[must_use]
    pub fn area_factor(&self) -> f64 {
        (self.m[0] * self.m[3] - self.m[1] * self.m[2]).abs()
    }
}

/// An INSERT or MINSERT reference.
#[derive(Debug, Clone, PartialEq)]
pub struct InsertSpec {
    /// Name of the block definition, upper-cased.
    pub block: String,
    /// Insertion point.
    pub at: Point2,
    /// X scale.
    pub sx: f64,
    /// Y scale.
    pub sy: f64,
    /// Rotation in degrees.
    pub rotation_deg: f64,
    /// Array rows, at least 1 (MINSERT).
    pub rows: u32,
    /// Array columns, at least 1 (MINSERT).
    pub cols: u32,
    /// Spacing between rows, in block units.
    pub row_spacing: f64,
    /// Spacing between columns, in block units.
    pub col_spacing: f64,
    /// Attribute values by tag, from the ATTRIB entities of this insert.
    pub attribs: BTreeMap<String, String>,
}

/// One item inside a block definition.
#[derive(Debug, Clone, PartialEq)]
pub enum BlockItem {
    /// A drawing entity on layer 0.
    Entity(Entity),
    /// A drawing entity on a named layer. Written to DXF with its layer.
    Layered {
        /// The geometry.
        geometry: Entity,
        /// The layer name.
        layer: String,
    },
    /// A nested insert.
    Insert(InsertSpec),
    /// An attribute definition: text drawn when the insert carries no value for its tag.
    AttDef {
        /// Attribute tag.
        tag: String,
        /// Default text.
        default: String,
        /// Position in block units.
        at: Point2,
    },
}

/// Why expansion failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockError {
    /// An insert names a block that is not defined.
    UndefinedBlock(String),
    /// A block contains itself, directly or through other blocks.
    Cycle(String),
    /// Nesting is deeper than [`MAX_DEPTH`].
    TooDeep,
    /// A circle or arc would become an ellipse under non-uniform scale.
    NonUniformScale,
    /// A spline or polyline could not be rebuilt after the transform.
    Rebuild(String),
}

impl std::fmt::Display for BlockError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Rebuild(what) => write!(f, "could not transform {what}"),
            Self::UndefinedBlock(n) => write!(f, "insert refers to undefined block {n}"),
            Self::Cycle(n) => write!(f, "block {n} contains itself"),
            Self::TooDeep => write!(f, "block nesting is deeper than {MAX_DEPTH}"),
            Self::NonUniformScale => write!(
                f,
                "non-uniform scale of a circle or arc is not supported yet"
            ),
        }
    }
}

impl std::error::Error for BlockError {}

/// Flattens an insert into world-space entities.
///
/// # Errors
/// See [`BlockError`].
pub fn expand(
    defs: &BTreeMap<String, Vec<BlockItem>>,
    insert: &InsertSpec,
) -> Result<Vec<Entity>, BlockError> {
    let mut out = Vec::new();
    let mut stack = Vec::new();
    expand_into(defs, insert, &Transform2::identity(), &mut stack, &mut out)?;
    Ok(out)
}

fn expand_into(
    defs: &BTreeMap<String, Vec<BlockItem>>,
    insert: &InsertSpec,
    parent: &Transform2,
    stack: &mut Vec<String>,
    out: &mut Vec<Entity>,
) -> Result<(), BlockError> {
    if stack.len() >= MAX_DEPTH {
        return Err(BlockError::TooDeep);
    }
    if stack.iter().any(|n| n == &insert.block) {
        return Err(BlockError::Cycle(insert.block.clone()));
    }
    let items = defs
        .get(&insert.block)
        .ok_or_else(|| BlockError::UndefinedBlock(insert.block.clone()))?;
    stack.push(insert.block.clone());
    let rows = insert.rows.max(1);
    let cols = insert.cols.max(1);
    for row in 0..rows {
        for col in 0..cols {
            // Each array cell is offset in block units before the insert transform.
            let offset = Transform2::insert(
                Point2::new(
                    f64::from(col) * insert.col_spacing,
                    f64::from(row) * insert.row_spacing,
                ),
                1.0,
                1.0,
                0.0,
            );
            let local = Transform2::insert(insert.at, insert.sx, insert.sy, insert.rotation_deg);
            let cell = offset.then(&local).then(parent);
            for item in items {
                match item {
                    BlockItem::Entity(e) | BlockItem::Layered { geometry: e, .. } => {
                        out.push(transform_entity(e, &cell)?);
                    }
                    BlockItem::Insert(nested) => {
                        expand_into(defs, nested, &cell, stack, out)?;
                    }
                    BlockItem::AttDef { tag, default, at } => {
                        let value = insert
                            .attribs
                            .get(tag)
                            .cloned()
                            .unwrap_or_else(|| default.clone());
                        out.push(Entity::Text {
                            at: cell.apply(*at),
                            value,
                            height: crate::DEFAULT_TEXT_HEIGHT * cell.scale_factor(),
                            rotation_deg: cell.rotation_deg(),
                        });
                    }
                }
            }
        }
    }
    stack.pop();
    Ok(())
}

/// Transforms one entity by `t`. Arcs keep their counter-clockwise direction, so reflections of arcs must be handled separately (see mcad-cmd::modify::mirror_entities).
pub fn transform_entity(e: &Entity, t: &Transform2) -> Result<Entity, BlockError> {
    Ok(match e {
        Entity::Line(seg) => Entity::Line(LineSeg {
            a: t.apply(seg.a),
            b: t.apply(seg.b),
        }),
        Entity::Circle(c) => {
            let r = scaled_radius(c.radius, t)?;
            Entity::Circle(Circle2 {
                center: t.apply(c.center),
                radius: r,
            })
        }
        Entity::Arc {
            arc,
            start_deg,
            end_deg,
        } => {
            let r = scaled_radius(arc.radius, t)?;
            let rotation = uniform_rotation(t);
            Entity::Arc {
                arc: Arc2 {
                    center: t.apply(arc.center),
                    radius: r,
                    start: arc.start + rotation,
                    end: arc.end + rotation,
                },
                start_deg: start_deg + rotation.to_degrees(),
                end_deg: end_deg + rotation.to_degrees(),
            }
        }
        Entity::Text {
            at,
            value,
            height,
            rotation_deg,
        } => Entity::Text {
            at: t.apply(*at),
            value: value.clone(),
            height: height * t.scale_factor(),
            rotation_deg: rotation_deg + t.rotation_deg(),
        },
        Entity::Point(p) => Entity::Point(t.apply(*p)),
        // A 2D transform moves a 3D entity in plan and leaves its Z values alone.
        Entity::Line3 { a, b } => {
            let (pa, pb) = (
                t.apply(Point2::new(a.x, a.y)),
                t.apply(Point2::new(b.x, b.y)),
            );
            Entity::Line3 {
                a: mcad_geom::Point3::new(pa.x, pa.y, a.z),
                b: mcad_geom::Point3::new(pb.x, pb.y, b.z),
            }
        }
        Entity::Point3(p) => {
            let q = t.apply(Point2::new(p.x, p.y));
            Entity::Point3(mcad_geom::Point3::new(q.x, q.y, p.z))
        }
        // The plan transform moves every vertex in X and Y. A reflection turns the solid inside
        // out, so its triangles are reversed. Z is scaled with the plan, so a uniform scale
        // keeps the shape.
        Entity::Solid3(s) => {
            let [a, b, c, d, _, _] = t.m;
            let flip = a * d - b * c < 0.0;
            let k = t.scale_factor();
            Entity::Solid3(s.map_points(flip, |p| {
                let q = t.apply(Point2::new(p[0], p[1]));
                [q.x, q.y, p[2] * k]
            }))
        }
        Entity::Ray { origin, direction } => Entity::Ray {
            origin: t.apply(*origin),
            direction: apply_vector(t, *direction),
        },
        Entity::Xline { origin, direction } => Entity::Xline {
            origin: t.apply(*origin),
            direction: apply_vector(t, *direction),
        },
        Entity::Polyline(pl) => {
            // A bulge is an arc's shape, so it survives only uniform scale. A reflection
            // turns it the other way round, so its sign flips.
            scaled_radius(1.0, t)?;
            let [a, b, c, d, _, _] = t.m;
            let mirrored = a * d - b * c < 0.0;
            Entity::Polyline(mcad_geom::Polyline2 {
                vertices: pl
                    .vertices
                    .iter()
                    .map(|v| mcad_geom::Vertex2 {
                        point: t.apply(v.point),
                        bulge: if mirrored { -v.bulge } else { v.bulge },
                    })
                    .collect(),
                closed: pl.closed,
            })
        }
        Entity::Ellipse(el) => {
            scaled_radius(1.0, t)?;
            Entity::Ellipse(mcad_geom::Ellipse2 {
                center: t.apply(el.center),
                major: apply_vector(t, el.major),
                ratio: el.ratio,
                start: el.start,
                end: el.end,
            })
        }
        Entity::Spline(curve) => {
            let points: Vec<Point2> = curve.control_points().iter().map(|p| t.apply(*p)).collect();
            let rebuilt = mcad_geom::NurbsCurve::new(
                curve.degree(),
                curve.knots().to_vec(),
                points,
                curve.weights().to_vec(),
            )
            .map_err(|e| BlockError::Rebuild(format!("spline: {e}")))?;
            Entity::Spline(rebuilt)
        }
    })
}

/// The linear part of `t` applied to a vector (no translation).
fn apply_vector(t: &Transform2, v: mcad_geom::Vector2) -> mcad_geom::Vector2 {
    let [a, b, c, d, _, _] = t.m;
    mcad_geom::Vector2 {
        x: a * v.x + c * v.y,
        y: b * v.x + d * v.y,
    }
}

/// The radius after `t`. A transform that is a uniform scale and rotation keeps circles round.
fn scaled_radius(radius: f64, t: &Transform2) -> Result<f64, BlockError> {
    let [a, b, c, d, _, _] = t.m;
    let x_len = (a * a + b * b).sqrt();
    let y_len = (c * c + d * d).sqrt();
    if (x_len - y_len).abs() > 1e-9 * x_len.max(y_len).max(1.0) {
        return Err(BlockError::NonUniformScale);
    }
    Ok(radius * x_len)
}

/// The rotation part of a uniform-scale transform, in radians.
fn uniform_rotation(t: &Transform2) -> f64 {
    t.m[1].atan2(t.m[0])
}

/// The block definitions in a database, keyed by upper-case name.
#[must_use]
pub fn definitions(db: &Database) -> BTreeMap<String, Vec<BlockItem>> {
    db.objects()
        .filter_map(|rec| match &rec.kind {
            ObjectKind::Block { name, items } => Some((name.clone(), items.clone())),
            _ => None,
        })
        .collect()
}

/// The entities an insert draws now, expanded from its definition in `db` (ADR-0016).
///
/// # Errors
/// [`BlockError::UndefinedBlock`] when the handle is not an insert, or any error from [`expand`].
pub fn drawn_entities(db: &Database, insert: Handle) -> Result<Vec<Entity>, BlockError> {
    let Some(ObjectKind::Insert { spec, .. }) = db.get(insert).map(|r| &r.kind) else {
        return Err(BlockError::UndefinedBlock(format!("{insert}")));
    };
    expand(&definitions(db), spec)
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn spec(block: &str, at: Point2) -> InsertSpec {
        InsertSpec {
            block: block.to_string(),
            at,
            sx: 1.0,
            sy: 1.0,
            rotation_deg: 0.0,
            rows: 1,
            cols: 1,
            row_spacing: 0.0,
            col_spacing: 0.0,
            attribs: BTreeMap::new(),
        }
    }

    fn unit_line_block() -> BTreeMap<String, Vec<BlockItem>> {
        let mut defs = BTreeMap::new();
        defs.insert(
            "L".to_string(),
            vec![BlockItem::Entity(Entity::Line(LineSeg {
                a: Point2::new(0.0, 0.0),
                b: Point2::new(1.0, 0.0),
            }))],
        );
        defs
    }

    #[test]
    fn insert_applies_scale_then_rotate_then_translate() {
        let t = Transform2::insert(Point2::new(10.0, 0.0), 2.0, 2.0, 90.0);
        let p = t.apply(Point2::new(1.0, 0.0));
        assert!((p.x - 10.0).abs() < 1e-9 && (p.y - 2.0).abs() < 1e-9);
    }

    #[test]
    fn then_composes_in_order() {
        let a = Transform2::insert(Point2::new(1.0, 0.0), 1.0, 1.0, 0.0);
        let b = Transform2::insert(Point2::new(0.0, 1.0), 1.0, 1.0, 0.0);
        let p = a.then(&b).apply(Point2::new(0.0, 0.0));
        assert_eq!((p.x, p.y), (1.0, 1.0));
    }

    #[test]
    fn minsert_makes_a_grid_of_copies() {
        let mut s = spec("L", Point2::new(0.0, 0.0));
        s.rows = 2;
        s.cols = 3;
        s.row_spacing = 5.0;
        s.col_spacing = 2.0;
        let out = expand(&unit_line_block(), &s).expect("expands");
        assert_eq!(out.len(), 6);
    }

    #[test]
    fn attributes_use_insert_values_or_defaults() {
        let mut defs = BTreeMap::new();
        defs.insert(
            "B".to_string(),
            vec![
                BlockItem::AttDef {
                    tag: "TAG".to_string(),
                    default: "none".to_string(),
                    at: Point2::new(0.0, 0.0),
                },
                BlockItem::AttDef {
                    tag: "OTHER".to_string(),
                    default: "x".to_string(),
                    at: Point2::new(1.0, 0.0),
                },
            ],
        );
        let mut s = spec("B", Point2::new(0.0, 0.0));
        s.attribs.insert("TAG".to_string(), "A-101".to_string());
        let out = expand(&defs, &s).expect("expands");
        let texts: Vec<String> = out
            .iter()
            .filter_map(|e| match e {
                Entity::Text { value, .. } => Some(value.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(texts, vec!["A-101".to_string(), "x".to_string()]);
    }

    #[test]
    fn nested_blocks_compose_transforms() {
        let mut defs = unit_line_block();
        defs.insert(
            "OUTER".to_string(),
            vec![BlockItem::Insert(spec("L", Point2::new(0.0, 5.0)))],
        );
        let out = expand(&defs, &spec("OUTER", Point2::new(10.0, 0.0))).expect("expands");
        match out.first() {
            Some(Entity::Line(seg)) => {
                assert_eq!((seg.a.x, seg.a.y), (10.0, 5.0));
            }
            other => panic!("expected a line, found {other:?}"),
        }
    }

    #[test]
    fn cycles_and_missing_blocks_are_errors() {
        let mut defs = BTreeMap::new();
        defs.insert(
            "SELF".to_string(),
            vec![BlockItem::Insert(spec("SELF", Point2::new(0.0, 0.0)))],
        );
        assert!(matches!(
            expand(&defs, &spec("SELF", Point2::new(0.0, 0.0))),
            Err(BlockError::Cycle(_))
        ));
        assert!(matches!(
            expand(&defs, &spec("NOPE", Point2::new(0.0, 0.0))),
            Err(BlockError::UndefinedBlock(_))
        ));
    }

    #[test]
    fn circles_stay_round_under_uniform_scale_but_not_otherwise() {
        let mut defs = BTreeMap::new();
        defs.insert(
            "C".to_string(),
            vec![BlockItem::Entity(Entity::Circle(Circle2 {
                center: Point2::new(0.0, 0.0),
                radius: 1.0,
            }))],
        );
        let mut s = spec("C", Point2::new(0.0, 0.0));
        s.sx = 3.0;
        s.sy = 3.0;
        match expand(&defs, &s).expect("uniform").first() {
            Some(Entity::Circle(c)) => assert!((c.radius - 3.0).abs() < 1e-9),
            other => panic!("expected circle, found {other:?}"),
        }
        s.sy = 1.0;
        assert_eq!(expand(&defs, &s), Err(BlockError::NonUniformScale));
    }
}
