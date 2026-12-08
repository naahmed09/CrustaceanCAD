//! Geometry for the viewport: outlines for drawing and picking, grips for editing, and moving a grip
//! (P11.5 viewport work). Pure functions over `mcad_db::Entity`, so they can be tested without a
//! window.
//!
//! Curves are approximated by points. Bulges on polylines are ignored in the outline, so an arc
//! segment shows as a straight chord. That is labelled in docs/STATUS.md.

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
        Entity::Polyline(pl) => {
            let mut pts: Vec<World> = pl.vertices.iter().map(|v| [v.point.x, v.point.y]).collect();
            if pl.closed {
                if let Some(first) = pts.first().copied() {
                    pts.push(first);
                }
            }
            pts
        }
        Entity::Point(p) => vec![[p.x, p.y]],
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

/// The distance from a world point to the entity, or `None` for an entity that is not drawn.
#[must_use]
pub fn distance(e: &Entity, p: World) -> Option<f64> {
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
    fn rays_have_no_outline_and_no_distance() {
        let e = Entity::Ray {
            origin: Point2::new(0.0, 0.0),
            direction: mcad_geom::Vector2 { x: 1.0, y: 0.0 },
        };
        assert!(outline(&e).is_empty());
        assert_eq!(distance(&e, [1.0, 1.0]), None);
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
        };
        assert_eq!(distance(&e, [2.0, 3.0]), Some(0.0));
        assert_eq!(grips(&e), vec![[2.0, 3.0]]);
    }
}
