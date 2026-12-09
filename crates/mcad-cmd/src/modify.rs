//! Transform modify commands on entities (P5.6, partial).
//!
//! Each function takes entities and returns new ones. MOVE, ROTATE, SCALE and
//! MIRROR are built on the block transform in `mcad_db::blocks`. MIRROR of an
//! arc needs its own handling, since reflection reverses its direction. COPY is
//! a MOVE applied to a copy, so the caller keeps both. ERASE removes entities by
//! index. ARRAY makes a rectangular grid of copies. STRETCH moves the points of
//! entities that lie inside a window.
//!
//! Not done: MATCHPROP, which needs layer and colour on each entity. The model's
//! entities do not carry those yet.

use std::f64::consts::TAU;

use mcad_db::Entity;
use mcad_db::blocks::{BlockError, Transform2, transform_entity};
use mcad_geom::{Arc2, Point2};
use mcad_index::Bounds2;

fn translate(d: Point2) -> Transform2 {
    Transform2::insert(d, 1.0, 1.0, 0.0)
}

/// A transform that acts about `base`: move `base` to the origin, apply `t`, move back.
fn about(base: Point2, t: Transform2) -> Transform2 {
    translate(Point2::new(-base.x, -base.y))
        .then(&t)
        .then(&translate(base))
}

fn apply_all(entities: &[Entity], t: &Transform2) -> Result<Vec<Entity>, BlockError> {
    entities.iter().map(|e| transform_entity(e, t)).collect()
}

/// MOVE: displaces entities from `base` to `dest`. Returns the moved copies.
///
/// # Errors
/// [`BlockError::NonUniformScale`] is never returned for moves; the signature matches the other transforms.
pub fn move_entities(
    entities: &[Entity],
    base: Point2,
    dest: Point2,
) -> Result<Vec<Entity>, BlockError> {
    apply_all(
        entities,
        &translate(Point2::new(dest.x - base.x, dest.y - base.y)),
    )
}

/// ROTATE: turns entities about `base` by `angle_deg`, counter-clockwise.
///
/// # Errors
/// Returns an error only if an entity cannot be represented after rotation, which does not happen for rotations.
pub fn rotate_entities(
    entities: &[Entity],
    base: Point2,
    angle_deg: f64,
) -> Result<Vec<Entity>, BlockError> {
    apply_all(
        entities,
        &about(
            base,
            Transform2::insert(Point2::new(0.0, 0.0), 1.0, 1.0, angle_deg),
        ),
    )
}

/// SCALE: scales entities about `base` by a uniform `factor`.
///
/// # Errors
/// [`BlockError::NonUniformScale`] only if the scale is not uniform, which it always is here.
pub fn scale_entities(
    entities: &[Entity],
    base: Point2,
    factor: f64,
) -> Result<Vec<Entity>, BlockError> {
    apply_all(
        entities,
        &about(
            base,
            Transform2::insert(Point2::new(0.0, 0.0), factor, factor, 0.0),
        ),
    )
}

/// MIRROR: reflects entities across the line through `p1` and `p2`.
///
/// # Errors
/// Returns an error if `p1` and `p2` coincide.
pub fn mirror_entities(
    entities: &[Entity],
    p1: Point2,
    p2: Point2,
) -> Result<Vec<Entity>, BlockError> {
    let (dx, dy) = (p2.x - p1.x, p2.y - p1.y);
    let len = dx.hypot(dy);
    if len == 0.0 {
        return Err(BlockError::NonUniformScale);
    }
    let phi = dy.atan2(dx).to_degrees();
    // Reflect across the axis: rotate it to the x-axis, flip y, rotate back.
    let reflect = about(
        p1,
        Transform2::insert(Point2::new(0.0, 0.0), 1.0, 1.0, -phi)
            .then(&Transform2::insert(Point2::new(0.0, 0.0), 1.0, -1.0, 0.0))
            .then(&Transform2::insert(Point2::new(0.0, 0.0), 1.0, 1.0, phi)),
    );
    let mut out = Vec::with_capacity(entities.len());
    for e in entities {
        out.push(match e {
            Entity::Arc { arc, .. } => mirror_arc(arc, phi, &reflect),
            other => transform_entity(other, &reflect)?,
        });
    }
    Ok(out)
}

/// A reflected arc runs counter-clockwise from the reflection of its old end to the reflection of its old start.
fn mirror_arc(arc: &Arc2, axis_deg: f64, reflect: &Transform2) -> Entity {
    let phi = axis_deg.to_radians();
    let flip = |a: f64| (2.0 * phi - a).rem_euclid(TAU);
    let start = flip(arc.end);
    let end = flip(arc.start);
    Entity::Arc {
        arc: Arc2 {
            center: reflect.apply(arc.center),
            radius: arc.radius,
            start,
            end,
        },
        start_deg: start.to_degrees(),
        end_deg: end.to_degrees(),
    }
}

/// COPY: returns copies of `entities` displaced from `base` to `dest`. The originals are not changed.
///
/// # Errors
/// See [`move_entities`].
pub fn copy_entities(
    entities: &[Entity],
    base: Point2,
    dest: Point2,
) -> Result<Vec<Entity>, BlockError> {
    move_entities(entities, base, dest)
}

/// ERASE: returns the entities whose indices are not in `remove`.
#[must_use]
pub fn erase(entities: &[Entity], remove: &[usize]) -> Vec<Entity> {
    entities
        .iter()
        .enumerate()
        .filter(|(i, _)| !remove.contains(i))
        .map(|(_, e)| e.clone())
        .collect()
}

/// ARRAY (rectangular): `rows` by `cols` copies, spaced `row_step` and `col_step` apart.
/// The first copy is the original, as in a reference application.
///
/// # Errors
/// See [`move_entities`].
pub fn array_rect(
    entities: &[Entity],
    rows: u32,
    cols: u32,
    row_step: f64,
    col_step: f64,
) -> Result<Vec<Entity>, BlockError> {
    let mut out = Vec::new();
    for r in 0..rows.max(1) {
        for c in 0..cols.max(1) {
            let d = Point2::new(f64::from(c) * col_step, f64::from(r) * row_step);
            out.extend(apply_all(entities, &translate(d))?);
        }
    }
    Ok(out)
}

/// STRETCH: moves the points of entities inside `window` by `(dx, dy)`. Line endpoints,
/// circle and arc centres, and text anchors inside the window move. Other points stay.
#[must_use]
pub fn stretch(entities: &[Entity], window: &Bounds2, dx: f64, dy: f64) -> Vec<Entity> {
    let inside = |p: Point2| {
        p.x >= window.min.x && p.x <= window.max.x && p.y >= window.min.y && p.y <= window.max.y
    };
    let shift = |p: Point2| {
        if inside(p) {
            Point2::new(p.x + dx, p.y + dy)
        } else {
            p
        }
    };
    entities
        .iter()
        .map(|e| match e {
            Entity::Line(seg) => Entity::Line(mcad_geom::LineSeg {
                a: shift(seg.a),
                b: shift(seg.b),
            }),
            Entity::Circle(c) => Entity::Circle(mcad_geom::Circle2 {
                center: shift(c.center),
                radius: c.radius,
            }),
            Entity::Arc {
                arc,
                start_deg,
                end_deg,
            } => Entity::Arc {
                arc: Arc2 {
                    center: shift(arc.center),
                    ..*arc
                },
                start_deg: *start_deg,
                end_deg: *end_deg,
            },
            Entity::Text {
                at,
                value,
                height,
                rotation_deg,
            } => Entity::Text {
                at: shift(*at),
                value: value.clone(),
                height: *height,
                rotation_deg: *rotation_deg,
            },
            Entity::Point(p) => Entity::Point(shift(*p)),
            Entity::Line3 { a, b } => {
                let (pa, pb) = (shift(Point2::new(a.x, a.y)), shift(Point2::new(b.x, b.y)));
                Entity::Line3 {
                    a: mcad_geom::Point3::new(pa.x, pa.y, a.z),
                    b: mcad_geom::Point3::new(pb.x, pb.y, b.z),
                }
            }
            Entity::Point3(p) => {
                let q = shift(Point2::new(p.x, p.y));
                Entity::Point3(mcad_geom::Point3::new(q.x, q.y, p.z))
            }
            Entity::Solid3(s) => Entity::Solid3(s.map_points(false, |p| {
                let q = shift(Point2::new(p[0], p[1]));
                [q.x, q.y, p[2]]
            })),
            Entity::Ray { origin, direction } => Entity::Ray {
                origin: shift(*origin),
                direction: *direction,
            },
            Entity::Xline { origin, direction } => Entity::Xline {
                origin: shift(*origin),
                direction: *direction,
            },
            Entity::Polyline(pl) => Entity::Polyline(mcad_geom::Polyline2 {
                vertices: pl
                    .vertices
                    .iter()
                    .map(|v| mcad_geom::Vertex2 {
                        point: shift(v.point),
                        bulge: v.bulge,
                    })
                    .collect(),
                closed: pl.closed,
            }),
            Entity::Ellipse(el) => Entity::Ellipse(mcad_geom::Ellipse2 {
                center: shift(el.center),
                ..*el
            }),
            Entity::Spline(c) => {
                let points: Vec<Point2> = c.control_points().iter().map(|p| shift(*p)).collect();
                // Shifting keeps the knots and weights valid, so the rebuild cannot fail.
                match mcad_geom::NurbsCurve::new(
                    c.degree(),
                    c.knots().to_vec(),
                    points,
                    c.weights().to_vec(),
                ) {
                    Ok(curve) => Entity::Spline(curve),
                    Err(_) => e.clone(),
                }
            }
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use mcad_geom::{Circle2, LineSeg};

    fn p(x: f64, y: f64) -> Point2 {
        Point2::new(x, y)
    }

    fn line(a: (f64, f64), b: (f64, f64)) -> Entity {
        Entity::Line(LineSeg {
            a: p(a.0, a.1),
            b: p(b.0, b.1),
        })
    }

    fn near(a: Point2, b: Point2) -> bool {
        (a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9
    }

    #[test]
    fn move_displaces_by_base_to_dest() {
        let out = move_entities(&[line((0.0, 0.0), (1.0, 0.0))], p(0.0, 0.0), p(5.0, 2.0))
            .expect("moves");
        match out[0] {
            Entity::Line(s) => assert!(near(s.a, p(5.0, 2.0)) && near(s.b, p(6.0, 2.0))),
            _ => panic!("expected a line"),
        }
    }

    #[test]
    fn rotate_turns_about_the_base_point() {
        let out =
            rotate_entities(&[line((1.0, 0.0), (2.0, 0.0))], p(0.0, 0.0), 90.0).expect("rotates");
        match out[0] {
            Entity::Line(s) => assert!(near(s.a, p(0.0, 1.0)) && near(s.b, p(0.0, 2.0))),
            _ => panic!("expected a line"),
        }
    }

    #[test]
    fn scale_grows_about_the_base_point() {
        let c = Entity::Circle(Circle2 {
            center: p(2.0, 0.0),
            radius: 1.0,
        });
        let out = scale_entities(&[c], p(0.0, 0.0), 3.0).expect("scales");
        match out[0] {
            Entity::Circle(circle) => {
                assert!(near(circle.center, p(6.0, 0.0)));
                assert!((circle.radius - 3.0).abs() < 1e-9);
            }
            _ => panic!("expected a circle"),
        }
    }

    #[test]
    fn mirror_reflects_a_line_across_the_axis() {
        let out = mirror_entities(&[line((1.0, 1.0), (2.0, 3.0))], p(0.0, 0.0), p(1.0, 0.0))
            .expect("mirrors");
        match out[0] {
            Entity::Line(s) => assert!(near(s.a, p(1.0, -1.0)) && near(s.b, p(2.0, -3.0))),
            _ => panic!("expected a line"),
        }
    }

    #[test]
    fn mirror_reverses_an_arc_so_it_stays_counter_clockwise() {
        // The top-right quarter circle, from 0 to 90 degrees, mirrored across the x-axis
        // becomes the bottom-right quarter, from 270 to 360 degrees.
        let arc = Entity::Arc {
            arc: Arc2 {
                center: p(0.0, 0.0),
                radius: 1.0,
                start: 0.0,
                end: std::f64::consts::FRAC_PI_2,
            },
            start_deg: 0.0,
            end_deg: 90.0,
        };
        let out = mirror_entities(&[arc], p(0.0, 0.0), p(1.0, 0.0)).expect("mirrors");
        match out[0] {
            Entity::Arc {
                start_deg, end_deg, ..
            } => {
                assert!((start_deg - 270.0).abs() < 1e-9, "start {start_deg}");
                assert!(
                    (end_deg - 360.0).abs() < 1e-9 || end_deg.abs() < 1e-9,
                    "end {end_deg}"
                );
            }
            _ => panic!("expected an arc"),
        }
    }

    #[test]
    fn mirror_needs_two_distinct_points() {
        assert!(
            mirror_entities(&[line((0.0, 0.0), (1.0, 0.0))], p(0.0, 0.0), p(0.0, 0.0)).is_err()
        );
    }

    #[test]
    fn copy_keeps_the_originals() {
        let src = [line((0.0, 0.0), (1.0, 0.0))];
        let copies = copy_entities(&src, p(0.0, 0.0), p(0.0, 3.0)).expect("copies");
        assert_eq!(src.len(), 1);
        assert_eq!(copies.len(), 1);
    }

    #[test]
    fn erase_removes_by_index() {
        let src = [
            line((0.0, 0.0), (1.0, 0.0)),
            line((0.0, 1.0), (1.0, 1.0)),
            line((0.0, 2.0), (1.0, 2.0)),
        ];
        assert_eq!(erase(&src, &[1]).len(), 2);
    }

    #[test]
    fn rectangular_array_makes_rows_times_cols_including_the_original() {
        let out = array_rect(&[line((0.0, 0.0), (1.0, 0.0))], 2, 3, 5.0, 2.0).expect("arrays");
        assert_eq!(out.len(), 6);
    }

    #[test]
    fn stretch_moves_only_points_inside_the_window() {
        let window = Bounds2::from_corners(p(-1.0, -1.0), p(1.0, 1.0));
        let out = stretch(&[line((0.0, 0.0), (5.0, 0.0))], &window, 2.0, 0.0);
        match out[0] {
            Entity::Line(s) => assert!(near(s.a, p(2.0, 0.0)) && near(s.b, p(5.0, 0.0))),
            _ => panic!("expected a line"),
        }
    }
}
