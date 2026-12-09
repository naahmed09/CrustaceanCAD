//! Geometry for the viewport: outlines for drawing and picking, grips for editing, and moving a grip
//! (P11.5 viewport work). Pure functions over `mcad_db::Entity`, so they can be tested without a
//! window.
//!
//! Curves are approximated by points. Polyline bulges are drawn as arcs (sampled), so an arc
//! segment follows its circle. Rays and construction lines have no finite outline; they are
//! drawn to the edge of the view by the caller, and picked by their distance here.

use mcad_db::Entity;
use mcad_geom::{Curve2, Point2};

/// A world point as `[x, y]`.
pub type World = [f64; 2];

const CURVE_STEPS: usize = 96;

fn samples(start: f64, end: f64, steps: usize) -> impl Iterator<Item = f64> {
    (0..=steps).map(move |i| start + (end - start) * (i as f64) / (steps as f64))
}

/// Points along the entity, in order, for drawing and for picking. Entities that are not drawn
/// (rays and construction lines) give no points.
#[must_use]
pub fn outline(e: &Entity) -> Vec<World> {
    match e {
        Entity::Line(l) => vec![[l.a.x, l.a.y], [l.b.x, l.b.y]],
        Entity::Circle(c) => samples(0.0, std::f64::consts::TAU, CURVE_STEPS)
            .map(|t| {
                [
                    c.center.x + c.radius * t.cos(),
                    c.center.y + c.radius * t.sin(),
                ]
            })
            .collect(),
        Entity::Arc { arc, .. } => samples(arc.start, arc.end, CURVE_STEPS)
            .map(|t| {
                [
                    arc.center.x + arc.radius * t.cos(),
                    arc.center.y + arc.radius * t.sin(),
                ]
            })
            .collect(),
        Entity::Ellipse(el) => {
            let (a, b) = el.param_range();
            samples(a, b, CURVE_STEPS)
                .map(|t| {
                    let p = el.eval(t);
                    [p.x, p.y]
                })
                .collect()
        }
        Entity::Spline(n) => {
            let (a, b) = n.domain();
            samples(a, b, CURVE_STEPS)
                .map(|t| {
                    let p = n.eval(t);
                    [p.x, p.y]
                })
                .collect()
        }
        Entity::Polyline(pl) => polyline_outline(pl),
        Entity::Point(p) => vec![[p.x, p.y]],
        // 3D entities show and pick in plan view (their X and Y).
        Entity::Point3(p) => vec![[p.x, p.y]],
        Entity::Line3 { a, b } => vec![[a.x, a.y], [b.x, b.y]],
        // Picking a solid in plan: its footprint box (drawing uses the real edges).
        Entity::Solid3(s) => s.bounds().map_or_else(Vec::new, |(lo, hi)| {
            vec![
                [lo[0], lo[1]],
                [hi[0], lo[1]],
                [hi[0], hi[1]],
                [lo[0], hi[1]],
                [lo[0], lo[1]],
            ]
        }),
        Entity::Text { at, .. } => vec![[at.x, at.y]],
        _ => Vec::new(),
    }
}

fn point_segment_distance(p: World, a: World, b: World) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 {
        0.0
    } else {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
    };
    let (x, y) = (a[0] + t * dx, a[1] + t * dy);
    ((p[0] - x).powi(2) + (p[1] - y).powi(2)).sqrt()
}

fn line_distance(p: World, o: World, d: [f64; 2]) -> f64 {
    let len = d[0].hypot(d[1]);
    if len == 0.0 {
        return ((p[0] - o[0]).powi(2) + (p[1] - o[1]).powi(2)).sqrt();
    }
    let cross = (p[0] - o[0]) * d[1] - (p[1] - o[1]) * d[0];
    cross.abs() / len
}

fn half_line_distance(p: World, o: World, d: [f64; 2]) -> f64 {
    let len2 = d[0] * d[0] + d[1] * d[1];
    if len2 == 0.0 {
        return ((p[0] - o[0]).powi(2) + (p[1] - o[1]).powi(2)).sqrt();
    }
    let t = ((p[0] - o[0]) * d[0] + (p[1] - o[1]) * d[1]) / len2;
    if t < 0.0 {
        ((p[0] - o[0]).powi(2) + (p[1] - o[1]).powi(2)).sqrt()
    } else {
        line_distance(p, o, d)
    }
}

/// The centre and radius of the circle through three points, or `None` when they are collinear.
fn circumcircle(a: World, b: World, c: World) -> Option<(World, f64)> {
    let d = 2.0 * (a[0] * (b[1] - c[1]) + b[0] * (c[1] - a[1]) + c[0] * (a[1] - b[1]));
    if d.abs() < 1e-12 {
        return None;
    }
    let (a2, b2, c2) = (
        a[0] * a[0] + a[1] * a[1],
        b[0] * b[0] + b[1] * b[1],
        c[0] * c[0] + c[1] * c[1],
    );
    let ux = (a2 * (b[1] - c[1]) + b2 * (c[1] - a[1]) + c2 * (a[1] - b[1])) / d;
    let uy = (a2 * (c[0] - b[0]) + b2 * (a[0] - c[0]) + c2 * (b[0] - a[0])) / d;
    let r = (a[0] - ux).hypot(a[1] - uy);
    Some(([ux, uy], r))
}

/// Points of the arc from `p1` to `p2` with the given bulge (DXF: the tangent of a quarter of the
/// included angle; positive is counter-clockwise). Excludes `p1` and includes `p2`.
#[must_use]
pub fn bulge_points(p1: World, p2: World, bulge: f64) -> Vec<World> {
    let (dx, dy) = (p2[0] - p1[0], p2[1] - p1[1]);
    let chord = dx.hypot(dy);
    if bulge == 0.0 || chord == 0.0 || !bulge.is_finite() {
        return vec![p2];
    }
    let sagitta = bulge.abs() * chord / 2.0;
    // The arc lies to the right of the chord for a positive bulge, and to the left otherwise.
    let side = if bulge > 0.0 { 1.0 } else { -1.0 };
    let normal = [side * dy / chord, -side * dx / chord];
    let mid = [(p1[0] + p2[0]) / 2.0, (p1[1] + p2[1]) / 2.0];
    let m = [mid[0] + normal[0] * sagitta, mid[1] + normal[1] * sagitta];
    let Some((c, r)) = circumcircle(p1, p2, m) else {
        return vec![p2];
    };
    let tau = std::f64::consts::TAU;
    let a1 = (p1[1] - c[1]).atan2(p1[0] - c[0]);
    let a2 = (p2[1] - c[1]).atan2(p2[0] - c[0]);
    let am = (m[1] - c[1]).atan2(m[0] - c[0]);
    let ccw2 = (a2 - a1).rem_euclid(tau);
    let ccwm = (am - a1).rem_euclid(tau);
    // Going counter-clockwise from p1 reaches the arc's middle before p2 only for a counter-clockwise
    // arc; otherwise the arc runs clockwise.
    let sweep = if ccwm < ccw2 { ccw2 } else { ccw2 - tau };
    let steps = ((sweep.abs() / tau * 64.0).ceil() as usize).max(4);
    (1..=steps)
        .map(|i| {
            let a = a1 + sweep * (i as f64) / (steps as f64);
            [c[0] + r * a.cos(), c[1] + r * a.sin()]
        })
        .collect()
}

fn polyline_outline(pl: &mcad_geom::Polyline2) -> Vec<World> {
    let n = pl.vertices.len();
    let Some(first) = pl.vertices.first() else {
        return Vec::new();
    };
    let mut out = vec![[first.point.x, first.point.y]];
    let segments = if pl.closed { n } else { n.saturating_sub(1) };
    for i in 0..segments {
        let (Some(v), Some(w)) = (pl.vertices.get(i), pl.vertices.get((i + 1) % n)) else {
            continue;
        };
        let a = [v.point.x, v.point.y];
        let b = [w.point.x, w.point.y];
        if v.bulge == 0.0 {
            out.push(b);
        } else {
            out.extend(bulge_points(a, b, v.bulge));
        }
    }
    out
}

/// The distance from a world point to the entity, or `None` for an entity that is not drawn.
#[must_use]
pub fn distance(e: &Entity, p: World) -> Option<f64> {
    match e {
        Entity::Ray { origin, direction } => {
            return Some(half_line_distance(
                p,
                [origin.x, origin.y],
                [direction.x, direction.y],
            ));
        }
        Entity::Xline { origin, direction } => {
            return Some(line_distance(
                p,
                [origin.x, origin.y],
                [direction.x, direction.y],
            ));
        }
        _ => {}
    }
    let pts = outline(e);
    match pts.as_slice() {
        [] => None,
        [only] => Some(((p[0] - only[0]).powi(2) + (p[1] - only[1]).powi(2)).sqrt()),
        _ => pts
            .windows(2)
            .filter_map(|w| Some(point_segment_distance(p, *w.first()?, *w.get(1)?)))
            .reduce(f64::min),
    }
}

/// The grip points of an entity: the points that can be dragged to edit it. Entities whose grips
/// cannot be moved here (splines, ellipse axes) have none.
#[must_use]
pub fn grips(e: &Entity) -> Vec<World> {
    match e {
        Entity::Line(l) => vec![[l.a.x, l.a.y], [l.b.x, l.b.y]],
        Entity::Point(p) => vec![[p.x, p.y]],
        Entity::Point3(p) => vec![[p.x, p.y]],
        Entity::Line3 { a, b } => vec![[a.x, a.y], [b.x, b.y]],
        Entity::Solid3(s) => s.bounds().map_or_else(Vec::new, |(lo, hi)| {
            vec![[(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0]]
        }),
        Entity::Polyline(pl) => pl.vertices.iter().map(|v| [v.point.x, v.point.y]).collect(),
        Entity::Circle(c) => vec![[c.center.x, c.center.y]],
        Entity::Arc { arc, .. } => vec![[arc.center.x, arc.center.y]],
        Entity::Ellipse(el) => vec![[el.center.x, el.center.y]],
        Entity::Text { at, .. } => vec![[at.x, at.y]],
        _ => Vec::new(),
    }
}

/// The entity with grip `index` moved to `to`. `None` when the index is not a grip of this entity.
#[must_use]
pub fn move_grip(e: &Entity, index: usize, to: World) -> Option<Entity> {
    let p = Point2::new(to[0], to[1]);
    let mut out = e.clone();
    match &mut out {
        Entity::Line(l) => match index {
            0 => l.a = p,
            1 => l.b = p,
            _ => return None,
        },
        Entity::Point(q) if index == 0 => *q = p,
        // Moving a plan-view grip of a 3D entity keeps its Z.
        Entity::Point3(q) if index == 0 => *q = mcad_geom::Point3::new(p.x, p.y, q.z),
        // Dragging the centre grip of a solid moves it in plan; Z stays.
        Entity::Solid3(s) if index == 0 => {
            let (lo, hi) = s.bounds()?;
            let (dx, dy) = (to[0] - (lo[0] + hi[0]) / 2.0, to[1] - (lo[1] + hi[1]) / 2.0);
            *s = s.map_points(false, |p| [p[0] + dx, p[1] + dy, p[2]]);
        }
        Entity::Line3 { a, b } => match index {
            0 => *a = mcad_geom::Point3::new(p.x, p.y, a.z),
            1 => *b = mcad_geom::Point3::new(p.x, p.y, b.z),
            _ => return None,
        },
        Entity::Polyline(pl) => pl.vertices.get_mut(index)?.point = p,
        Entity::Circle(c) if index == 0 => c.center = p,
        Entity::Arc { arc, .. } if index == 0 => arc.center = p,
        Entity::Ellipse(el) if index == 0 => el.center = p,
        Entity::Text { at, .. } if index == 0 => *at = p,
        _ => return None,
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcad_geom::{Circle2, LineSeg};

    fn line(a: World, b: World) -> Entity {
        Entity::Line(LineSeg {
            a: Point2::new(a[0], a[1]),
            b: Point2::new(b[0], b[1]),
        })
    }

    #[test]
    fn distance_to_a_line_is_perpendicular_inside_the_segment() {
        let e = line([0.0, 0.0], [10.0, 0.0]);
        assert_eq!(distance(&e, [5.0, 3.0]), Some(3.0));
        // Beyond the end, the distance is to the end point.
        assert_eq!(distance(&e, [13.0, 4.0]), Some(5.0));
    }

    #[test]
    fn distance_to_a_circle_is_to_its_rim() {
        let e = Entity::Circle(Circle2 {
            center: Point2::new(0.0, 0.0),
            radius: 5.0,
        });
        let d = distance(&e, [0.0, 0.0]).unwrap_or(f64::NAN);
        assert!(
            (d - 5.0).abs() < 0.05,
            "centre is about 5 from the rim, got {d}"
        );
    }

    #[test]
    fn rays_have_no_outline_but_are_pickable() {
        let e = Entity::Ray {
            origin: Point2::new(0.0, 0.0),
            direction: mcad_geom::Vector2 { x: 1.0, y: 0.0 },
        };
        assert!(outline(&e).is_empty());
        // Rays have no finite outline, but they are pickable: (1,1) is 1 unit from the ray along +x.
        assert_eq!(distance(&e, [1.0, 1.0]), Some(1.0));
    }

    #[test]
    fn grips_of_a_line_are_its_ends_and_moving_one_moves_only_it() {
        let e = line([0.0, 0.0], [10.0, 0.0]);
        assert_eq!(grips(&e), vec![[0.0, 0.0], [10.0, 0.0]]);
        let moved = move_grip(&e, 1, [12.0, 4.0]).unwrap_or_else(|| e.clone());
        assert_eq!(grips(&moved), vec![[0.0, 0.0], [12.0, 4.0]]);
        assert!(move_grip(&e, 2, [0.0, 0.0]).is_none());
    }

    #[test]
    fn splines_have_no_grips_and_no_move() {
        let fit = [
            Point2::new(0.0, 0.0),
            Point2::new(5.0, 3.0),
            Point2::new(10.0, 0.0),
        ];
        let Ok(curve) = mcad_geom::NurbsCurve::interpolate(&fit, 2) else {
            panic!("spline fit failed");
        };
        let e = Entity::Spline(curve);
        assert!(grips(&e).is_empty());
        assert!(move_grip(&e, 0, [0.0, 0.0]).is_none());
        assert!(outline(&e).len() > 2);
    }

    #[test]
    fn text_is_picked_at_its_anchor() {
        let e = Entity::Text {
            at: Point2::new(2.0, 3.0),
            value: "hi".to_string(),
            height: 2.5,
            rotation_deg: 0.0,
        };
        assert_eq!(distance(&e, [2.0, 3.0]), Some(0.0));
        assert_eq!(grips(&e), vec![[2.0, 3.0]]);
    }
}

#[cfg(test)]
mod shape_tests {
    use super::*;
    use mcad_geom::{Polyline2, Vertex2};

    #[test]
    fn a_semicircle_bulge_passes_through_the_far_side() {
        // Chord from (0,0) to (2,0) with bulge 1 is a half circle of radius 1 centred at (1,0).
        // A positive bulge bulges to the right of the chord, which is below it.
        let pts = bulge_points([0.0, 0.0], [2.0, 0.0], 1.0);
        let lowest = pts.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
        assert!((lowest + 1.0).abs() < 1e-6, "lowest {lowest}");
        let last = pts.last().copied().unwrap_or([f64::NAN; 2]);
        assert!((last[0] - 2.0).abs() < 1e-9 && last[1].abs() < 1e-9);
    }

    #[test]
    fn a_negative_bulge_bulges_the_other_way() {
        let pts = bulge_points([0.0, 0.0], [2.0, 0.0], -1.0);
        let highest = pts.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
        assert!((highest - 1.0).abs() < 1e-6, "highest {highest}");
    }

    #[test]
    fn a_polyline_with_an_arc_segment_is_outlined_along_the_arc() {
        let pl = Polyline2 {
            vertices: vec![
                Vertex2 {
                    point: Point2::new(0.0, 0.0),
                    bulge: 1.0,
                },
                Vertex2 {
                    point: Point2::new(2.0, 0.0),
                    bulge: 0.0,
                },
            ],
            closed: false,
        };
        let pts = outline(&Entity::Polyline(pl));
        assert!(
            pts.iter()
                .any(|p| (p[0] - 1.0).abs() < 0.05 && (p[1] + 1.0).abs() < 0.05)
        );
    }

    #[test]
    fn a_ray_is_picked_on_its_side_only_and_an_xline_both_ways() {
        let ray = Entity::Ray {
            origin: Point2::new(0.0, 0.0),
            direction: mcad_geom::Vector2 { x: 1.0, y: 0.0 },
        };
        assert_eq!(distance(&ray, [5.0, 0.0]), Some(0.0));
        assert_eq!(distance(&ray, [-3.0, 4.0]), Some(5.0));
        let xl = Entity::Xline {
            origin: Point2::new(0.0, 0.0),
            direction: mcad_geom::Vector2 { x: 1.0, y: 0.0 },
        };
        assert_eq!(distance(&xl, [-5.0, 2.0]), Some(2.0));
    }
}

#[cfg(test)]
mod tests3d {
    use super::*;
    use mcad_geom::Point3;

    #[test]
    fn a_3d_line_shows_in_plan_and_keeps_z_when_a_grip_moves() {
        let e = Entity::Line3 {
            a: Point3::new(0.0, 0.0, 1.0),
            b: Point3::new(4.0, 0.0, 5.0),
        };
        assert_eq!(outline(&e), vec![[0.0, 0.0], [4.0, 0.0]]);
        assert_eq!(grips(&e).len(), 2);
        let moved = move_grip(&e, 1, [4.0, 3.0]).expect("grip");
        assert_eq!(
            moved,
            Entity::Line3 {
                a: Point3::new(0.0, 0.0, 1.0),
                b: Point3::new(4.0, 3.0, 5.0),
            }
        );
        assert!(distance(&e, [2.0, 1.0]).is_some_and(|d| (d - 1.0).abs() < 1e-9));
    }
}
