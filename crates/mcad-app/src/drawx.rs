//! DONUT and REVCLOUD.
//!
//! - DONUT draws a ring as two concentric circles (inside and outside diameter); an inside
//!   diameter of 0 draws one circle. There is no fill, because the drawing model has no filled
//!   polyline or solid fill yet.
//! - REVCLOUD draws a revision cloud as a closed polyline of arcs: Rectangular (two corners) and
//!   Polygonal (points, Enter to close), with an adjustable arc length. Freehand, Object, Style
//!   and Modify are not done.

use super::{App, Pending};
use mcad_db::Entity;
use mcad_geom::{Circle2, Point2, Polyline2, Vertex2};

type P = [f64; 2];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Donut,
    Revcloud,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    DonutInside,
    DonutOutside,
    DonutPlace,
    CloudOption,
    CloudArcLength,
    CloudCorner1,
    CloudCorner2,
    CloudPoints,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Op {
    pub kind: Kind,
    pub stage: Stage,
    pub pts: Vec<P>,
}

fn prompt(op: &Op, app: &App) -> String {
    match op.stage {
        Stage::DonutInside => format!("Specify inside diameter of donut <{}>:", app.donut.0),
        Stage::DonutOutside => format!("Specify outside diameter of donut <{}>:", app.donut.1),
        Stage::DonutPlace => "Specify center of donut or <exit>:".to_string(),
        Stage::CloudOption => format!(
            "Specify first corner point or [Arc length/Rectangular/Polygonal] <Rectangular> (arc length {}):",
            app.cloud_len
        ),
        Stage::CloudArcLength => format!("Specify arc length <{}>:", app.cloud_len),
        Stage::CloudCorner1 => "Specify first corner point:".to_string(),
        Stage::CloudCorner2 => "Specify opposite corner point:".to_string(),
        Stage::CloudPoints => "Specify next point, or Enter to close the cloud:".to_string(),
    }
}

fn parse_point(text: &str, from: Option<P>) -> Option<P> {
    let (rel, body) = text.strip_prefix('@').map_or((false, text), |r| (true, r));
    let (x, y) = body.split_once(',')?;
    let (x, y): (f64, f64) = (x.trim().parse().ok()?, y.trim().parse().ok()?);
    if rel {
        let f = from?;
        Some([f[0] + x, f[1] + y])
    } else {
        Some([x, y])
    }
}

/// The closed polyline of arcs that clouds `corners` (a closed outline) with arcs about `arc`
/// long. `None` for fewer than three corners or no area.
pub(crate) fn cloud(corners: &[P], arc: f64) -> Option<Polyline2> {
    if corners.len() < 3 || arc <= 0.0 {
        return None;
    }
    let area: f64 = (0..corners.len())
        .map(|i| {
            let (p, q) = (corners[i], corners[(i + 1) % corners.len()]);
            p[0] * q[1] - q[0] * p[1]
        })
        .sum::<f64>()
        / 2.0;
    if area.abs() < 1e-12 {
        return None;
    }
    // Arcs bulge outward: a positive bulge bulges to the right of the direction of travel,
    // which is outward for a counter-clockwise outline.
    let bulge = if area > 0.0 { 0.5 } else { -0.5 };
    let mut vertices = Vec::new();
    for i in 0..corners.len() {
        let (p, q) = (corners[i], corners[(i + 1) % corners.len()]);
        let len = (q[0] - p[0]).hypot(q[1] - p[1]);
        let n = ((len / arc).round() as usize).max(1);
        for k in 0..n {
            let t = k as f64 / n as f64;
            vertices.push(Vertex2 {
                point: Point2::new(p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t),
                bulge,
            });
        }
    }
    Some(Polyline2 {
        vertices,
        closed: true,
    })
}

impl App {
    pub(crate) fn start_drawx(&mut self, kind: Kind) {
        let stage = match kind {
            Kind::Donut => Stage::DonutInside,
            Kind::Revcloud => Stage::CloudOption,
        };
        let op = Op {
            kind,
            stage,
            pts: Vec::new(),
        };
        self.prompt = prompt(&op, self);
        self.pending = Some(Pending::Drawx(op));
    }

    pub(crate) fn drawx_input(&mut self, mut op: Op, text: &str) {
        let up = text.trim().to_uppercase();
        match op.stage {
            Stage::DonutInside => {
                if text.is_empty() {
                    op.stage = Stage::DonutOutside;
                } else if let Some(v) = text.parse::<f64>().ok().filter(|v| *v >= 0.0) {
                    self.donut.0 = v;
                    op.stage = Stage::DonutOutside;
                } else {
                    self.log.push("Requires a non-negative number.".to_string());
                }
            }
            Stage::DonutOutside => {
                let v = if text.is_empty() {
                    Some(self.donut.1)
                } else {
                    text.parse::<f64>().ok()
                };
                match v.filter(|v| *v > 0.0 && *v >= self.donut.0) {
                    Some(v) => {
                        self.donut.1 = v;
                        op.stage = Stage::DonutPlace;
                    }
                    None => self.log.push(
                        "The outside diameter must be positive and not less than the inside one."
                            .to_string(),
                    ),
                }
            }
            Stage::DonutPlace => match parse_point(text, None) {
                Some(c) => {
                    let (di, dout) = self.donut;
                    let at = Point2::new(c[0], c[1]);
                    if di > 0.0 {
                        self.add_entity(Entity::Circle(Circle2 {
                            center: at,
                            radius: di / 2.0,
                        }));
                    }
                    self.add_entity(Entity::Circle(Circle2 {
                        center: at,
                        radius: dout / 2.0,
                    }));
                }
                None if text.is_empty() => {
                    self.prompt.clear();
                    return;
                }
                None => self.log.push("Point required.".to_string()),
            },
            Stage::CloudOption => match up.as_str() {
                "A" | "ARC" => op.stage = Stage::CloudArcLength,
                "P" | "POLYGONAL" => {
                    op.pts.clear();
                    op.stage = Stage::CloudPoints;
                }
                "R" | "RECTANGULAR" | "" => op.stage = Stage::CloudCorner1,
                _ => match parse_point(text, None) {
                    Some(p) => {
                        op.pts = vec![p];
                        op.stage = Stage::CloudCorner2;
                    }
                    None => self
                        .log
                        .push("Type A, R or P, or click the first corner.".to_string()),
                },
            },
            Stage::CloudArcLength => {
                if let Some(v) = text.parse::<f64>().ok().filter(|v| *v > 0.0) {
                    self.cloud_len = v;
                    op.stage = Stage::CloudOption;
                } else if text.is_empty() {
                    op.stage = Stage::CloudOption;
                } else {
                    self.log.push("Requires a positive length.".to_string());
                }
            }
            Stage::CloudCorner1 => match parse_point(text, None) {
                Some(p) => {
                    op.pts = vec![p];
                    op.stage = Stage::CloudCorner2;
                }
                None if text.is_empty() => {
                    self.prompt.clear();
                    return;
                }
                None => self.log.push("Point required.".to_string()),
            },
            Stage::CloudCorner2 => match (
                op.pts.first().copied(),
                parse_point(text, op.pts.first().copied()),
            ) {
                (Some(a), Some(b)) => {
                    let outline = [a, [b[0], a[1]], b, [a[0], b[1]]];
                    self.finish_cloud(&outline);
                    self.prompt.clear();
                    return;
                }
                (_, None) if text.is_empty() => {
                    self.prompt.clear();
                    return;
                }
                _ => self.log.push("Point required.".to_string()),
            },
            Stage::CloudPoints => match parse_point(text, op.pts.last().copied()) {
                Some(p) => op.pts.push(p),
                None if text.is_empty() => {
                    let outline = op.pts.clone();
                    self.finish_cloud(&outline);
                    self.prompt.clear();
                    return;
                }
                None => self.log.push("Point required.".to_string()),
            },
        }
        self.prompt = prompt(&op, self);
        self.pending = Some(Pending::Drawx(op));
    }

    fn finish_cloud(&mut self, outline: &[P]) {
        match cloud(outline, self.cloud_len) {
            Some(pl) => self.add_entity(Entity::Polyline(pl)),
            None => self
                .log
                .push("The cloud needs at least three points that enclose an area.".to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn circles(a: &App) -> Vec<f64> {
        let mut v: Vec<f64> = a
            .entities()
            .into_iter()
            .filter_map(|(_, e)| match e {
                Entity::Circle(c) => Some(c.radius),
                _ => None,
            })
            .collect();
        v.sort_by(f64::total_cmp);
        v
    }

    #[test]
    fn donut_draws_an_inner_and_an_outer_circle_at_each_click() {
        let mut a = App::new();
        for l in ["DONUT", "2", "6", "0,0", "10,0", ""] {
            a.submit(l);
        }
        assert_eq!(circles(&a), vec![1.0, 1.0, 3.0, 3.0], "{:?}", a.log);
        assert!(a.pending.is_none());
    }

    #[test]
    fn revcloud_makes_a_closed_polyline_of_outward_arcs() {
        let mut a = App::new();
        a.submit("REVCLOUD");
        a.submit("R");
        a.submit("0,0");
        a.submit("4,2");
        let pl = a.entities().into_iter().find_map(|(_, e)| match e {
            Entity::Polyline(p) => Some(p),
            _ => None,
        });
        let pl = pl.expect("a polyline");
        assert!(pl.closed);
        // 4 + 2 + 4 + 2 = 12 units of edge at 0.5 per arc gives 24 arcs.
        assert_eq!(pl.vertices.len(), 24);
        assert!(pl.vertices.iter().all(|v| v.bulge > 0.0));
        // A clockwise outline bulges the other way.
        let cw = cloud(&[[0.0, 0.0], [0.0, 2.0], [4.0, 2.0], [4.0, 0.0]], 1.0);
        assert!(cw.is_some_and(|p| p.vertices.iter().all(|v| v.bulge < 0.0)));
    }
}
