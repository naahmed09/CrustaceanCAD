//! DIVIDE, MEASURE, LENGTHEN and ALIGN.
//!
//! - DIVIDE puts point objects that split a line, arc, circle or polyline into equal parts.
//!   MEASURE puts them at a fixed distance from the start. (The Block option of both is not done.)
//! - LENGTHEN changes the length of a line or arc by DElta, Percent or Total: click the object
//!   near the end to change. Clicking an object without an option shows its length. (DYnamic
//!   and polylines are not done.)
//! - ALIGN moves, rotates and (optionally) scales the selected objects from one or two pairs of
//!   source and destination points. (The 3D three-point form is not done.)

use super::edit2::path_info;
use super::modify::{self, Xf};
use super::{App, Pending, replace_geometry};
use mcad_db::{Entity, Handle};
use mcad_geom::{Arc2, LineSeg, Point2};

type P = [f64; 2];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Divide,
    Measure,
    Lengthen,
    Align,
}

impl Kind {
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "DIVIDE" => Self::Divide,
            "MEASURE" => Self::Measure,
            "LENGTHEN" => Self::Lengthen,
            "ALIGN" => Self::Align,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    /// ALIGN: collecting objects.
    Select,
    /// Waiting for a click on an object.
    Pick,
    Number,
    Length,
    LenOption,
    LenValue,
    SrcA,
    DstA,
    SrcB,
    DstB,
    Scale,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Op {
    pub kind: Kind,
    pub stage: Stage,
    pub pts: Vec<P>,
    /// The object DIVIDE or MEASURE chose.
    pub first: Option<Handle>,
    /// LENGTHEN: the option letter (D, P or T) and its value.
    pub mode: char,
    pub value: f64,
}

impl Op {
    /// True while clicks add to the selection.
    pub(crate) fn selecting(&self) -> bool {
        self.stage == Stage::Select
    }
    /// True while a click picks one object.
    pub(crate) fn picking(&self) -> bool {
        self.stage == Stage::Pick
    }
}

fn prompt(op: &Op) -> String {
    match (op.kind, op.stage) {
        (Kind::Divide, Stage::Pick) => "Select object to divide:".to_string(),
        (Kind::Measure, Stage::Pick) => "Select object to measure:".to_string(),
        (Kind::Divide, _) => "Enter the number of segments:".to_string(),
        (Kind::Measure, _) => "Specify length of segment:".to_string(),
        (Kind::Lengthen, Stage::LenOption) => {
            "Select an object or [DElta/Percent/Total]:".to_string()
        }
        (Kind::Lengthen, Stage::LenValue) => match op.mode {
            'D' => "Enter delta length (negative shortens):".to_string(),
            'P' => "Enter percentage length (100 keeps it):".to_string(),
            _ => "Specify total length:".to_string(),
        },
        (Kind::Lengthen, _) => {
            "Select an object to change (near the end), Enter to finish:".to_string()
        }
        (Kind::Align, Stage::Select) => "Select objects:".to_string(),
        (Kind::Align, Stage::SrcA) => "Specify first source point:".to_string(),
        (Kind::Align, Stage::DstA) => "Specify first destination point:".to_string(),
        (Kind::Align, Stage::SrcB) => {
            "Specify second source point, or Enter to move only:".to_string()
        }
        (Kind::Align, Stage::DstB) => "Specify second destination point:".to_string(),
        (Kind::Align, _) => "Scale objects based on alignment points? [Yes/No] <No>:".to_string(),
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

/// The length of a line or arc, or `None` for other objects.
fn length_of(e: &Entity) -> Option<f64> {
    match e {
        Entity::Line(l) => Some((l.b.x - l.a.x).hypot(l.b.y - l.a.y)),
        Entity::Arc { arc, .. } => Some(arc.radius * (arc.end - arc.start)),
        _ => None,
    }
}

/// `e` with the end nearer to `near` moved so the length changes by `delta`.
fn lengthened(e: &Entity, delta: f64, near: P) -> Option<Entity> {
    match e {
        Entity::Line(l) => {
            let len = length_of(e)?;
            if len + delta <= 1e-9 {
                return None;
            }
            let u = [(l.b.x - l.a.x) / len, (l.b.y - l.a.y) / len];
            let da = (near[0] - l.a.x).hypot(near[1] - l.a.y);
            let db = (near[0] - l.b.x).hypot(near[1] - l.b.y);
            Some(Entity::Line(if db <= da {
                LineSeg {
                    a: l.a,
                    b: Point2::new(l.b.x + u[0] * delta, l.b.y + u[1] * delta),
                }
            } else {
                LineSeg {
                    a: Point2::new(l.a.x - u[0] * delta, l.a.y - u[1] * delta),
                    b: l.b,
                }
            }))
        }
        Entity::Arc { arc, .. } => {
            let dang = delta / arc.radius;
            let sweep = arc.end - arc.start + dang;
            if sweep <= 1e-9 || sweep > std::f64::consts::TAU {
                return None;
            }
            let at = |a: f64| {
                [
                    arc.center.x + arc.radius * a.cos(),
                    arc.center.y + arc.radius * a.sin(),
                ]
            };
            let (ps, pe) = (at(arc.start), at(arc.end));
            let ds = (near[0] - ps[0]).hypot(near[1] - ps[1]);
            let de = (near[0] - pe[0]).hypot(near[1] - pe[1]);
            let (start, end) = if de <= ds {
                (arc.start, arc.end + dang)
            } else {
                (arc.start - dang, arc.end)
            };
            Some(Entity::Arc {
                arc: Arc2 {
                    center: arc.center,
                    radius: arc.radius,
                    start,
                    end,
                },
                start_deg: start.to_degrees(),
                end_deg: end.to_degrees(),
            })
        }
        _ => None,
    }
}

impl App {
    pub(crate) fn start_tool(&mut self, kind: Kind) {
        let stage = match kind {
            Kind::Divide | Kind::Measure => Stage::Pick,
            Kind::Lengthen => Stage::LenOption,
            Kind::Align => {
                if self.selected_handles().is_empty() {
                    Stage::Select
                } else {
                    Stage::SrcA
                }
            }
        };
        let op = Op {
            kind,
            stage,
            pts: Vec::new(),
            first: None,
            mode: ' ',
            value: 0.0,
        };
        self.prompt = prompt(&op);
        self.pending = Some(Pending::Tool(op));
    }

    fn tool_pending(&mut self, op: Op) {
        self.prompt = prompt(&op);
        self.pending = Some(Pending::Tool(op));
    }

    /// A click on an object while DIVIDE, MEASURE or LENGTHEN wants one.
    pub(crate) fn tool_pick(&mut self, mut op: Op, h: Option<Handle>, at: P) {
        let ent = h.and_then(|h| Some((h, self.flat_entity_of(h)?)));
        match (op.kind, ent) {
            (Kind::Divide | Kind::Measure, _)
                if h.and_then(|h| self.entity_of(h))
                    .is_some_and(|e| path_info(&e).is_some()) =>
            {
                let Some(h) = h else { return };
                op.first = Some(h);
                op.stage = if op.kind == Kind::Divide {
                    Stage::Number
                } else {
                    Stage::Length
                };
            }
            (Kind::Divide | Kind::Measure, _) => self
                .log
                .push("Pick a line, arc, circle or polyline.".to_string()),
            (Kind::Lengthen, Some((h, e))) => {
                let Some(len) = length_of(&e) else {
                    self.log
                        .push("LENGTHEN works on lines and arcs.".to_string());
                    return self.tool_pending(op);
                };
                match op.mode {
                    ' ' => {
                        let extra = match &e {
                            Entity::Arc { arc, .. } => format!(
                                ", included angle = {:.4}",
                                (arc.end - arc.start).to_degrees()
                            ),
                            _ => String::new(),
                        };
                        self.log.push(format!("Current length: {len:.4}{extra}"));
                    }
                    mode => {
                        let delta = match mode {
                            'D' => op.value,
                            'P' => len * op.value / 100.0 - len,
                            _ => op.value - len,
                        };
                        match lengthened(&e, delta, at) {
                            Some(n) => {
                                if let Some(doc) = self.session.document_mut() {
                                    replace_geometry(doc, h, n);
                                }
                                self.after_change();
                            }
                            None => self
                                .log
                                .push("That length is not possible for this object.".to_string()),
                        }
                    }
                }
            }
            (Kind::Lengthen, None) => self.log.push("Pick a line or arc.".to_string()),
            _ => {}
        }
        self.tool_pending(op);
    }

    pub(crate) fn tool_input(&mut self, mut op: Op, text: &str) {
        let up = text.trim().to_uppercase();
        match op.stage {
            Stage::Pick => {
                if text.is_empty() {
                    self.prompt.clear();
                    return;
                }
                self.log
                    .push("Click an object, or press Enter to finish.".to_string());
            }
            Stage::Select => {
                if text.is_empty() {
                    if self.selected_handles().is_empty() {
                        self.prompt.clear();
                        return;
                    }
                    op.stage = Stage::SrcA;
                }
            }
            Stage::Number => match text.parse::<u32>().ok().filter(|n| (2..=32767).contains(n)) {
                Some(n) => {
                    self.finish_divide(&op, n);
                    self.prompt.clear();
                    return;
                }
                None if text.is_empty() => {
                    self.prompt.clear();
                    return;
                }
                None => self
                    .log
                    .push("Enter a whole number from 2 to 32767.".to_string()),
            },
            Stage::Length => match text.parse::<f64>().ok().filter(|v| *v > 0.0) {
                Some(v) => {
                    self.finish_measure(&op, v);
                    self.prompt.clear();
                    return;
                }
                None if text.is_empty() => {
                    self.prompt.clear();
                    return;
                }
                None => self.log.push("Requires a positive length.".to_string()),
            },
            Stage::LenOption => match up.as_str() {
                "" => {
                    self.prompt.clear();
                    return;
                }
                "DE" | "D" | "DELTA" => {
                    op.mode = 'D';
                    op.stage = Stage::LenValue;
                }
                "P" | "PERCENT" => {
                    op.mode = 'P';
                    op.stage = Stage::LenValue;
                }
                "T" | "TOTAL" => {
                    op.mode = 'T';
                    op.stage = Stage::LenValue;
                }
                _ => self
                    .log
                    .push("Click an object, or type DE, P or T.".to_string()),
            },
            Stage::LenValue => match text
                .parse::<f64>()
                .ok()
                .filter(|v| if op.mode == 'D' { *v != 0.0 } else { *v > 0.0 })
            {
                Some(v) => {
                    op.value = v;
                    op.stage = Stage::Pick;
                }
                None if text.is_empty() => {
                    self.prompt.clear();
                    return;
                }
                None => self.log.push("Enter a valid number.".to_string()),
            },
            Stage::SrcA | Stage::DstA | Stage::SrcB | Stage::DstB => {
                match parse_point(text, op.pts.last().copied()) {
                    Some(p) => {
                        op.pts.push(p);
                        op.stage = match op.stage {
                            Stage::SrcA => Stage::DstA,
                            Stage::DstA => Stage::SrcB,
                            Stage::SrcB => Stage::DstB,
                            _ => Stage::Scale,
                        };
                    }
                    None if text.is_empty() && op.stage == Stage::SrcB => {
                        self.finish_align(&op, false);
                        self.prompt.clear();
                        return;
                    }
                    None if text.is_empty() => {
                        self.prompt.clear();
                        return;
                    }
                    None => self.log.push("Point required.".to_string()),
                }
            }
            Stage::Scale => match up.as_str() {
                "" | "N" | "NO" | "Y" | "YES" => {
                    self.finish_align(&op, up.starts_with('Y'));
                    self.prompt.clear();
                    return;
                }
                _ => self.log.push("Enter Y or N.".to_string()),
            },
        }
        self.tool_pending(op);
    }

    /// The object plane of the entity `h`, the world plane when there is none.
    fn plane_of_handle(&self, h: Option<Handle>) -> mcad_db::plane::Plane {
        h.and_then(|h| {
            Some(mcad_db::plane::plane_of(
                &self.entity_of(h)?,
                &self.extra_of(h),
            ))
        })
        .unwrap_or(mcad_db::plane::Plane::WORLD)
    }

    fn finish_divide(&mut self, op: &Op, n: u32) {
        let Some(e) = op.first.and_then(|h| self.entity_of(h)) else {
            return;
        };
        let Some(info) = path_info(&e) else { return };
        let plane = self.plane_of_handle(op.first);
        let pts: Vec<P> = if info.closed {
            let step = info.total / f64::from(n);
            (0..n)
                .filter_map(|k| info.at(step * f64::from(k)))
                .collect()
        } else {
            let step = info.total / f64::from(n);
            (1..n)
                .filter_map(|k| info.at(step * f64::from(k)))
                .collect()
        };
        for p in &pts {
            self.add_entity(point_in(&plane, *p));
        }
        self.log.push(format!("{} point(s) added.", pts.len()));
    }

    fn finish_measure(&mut self, op: &Op, len: f64) {
        let Some(e) = op.first.and_then(|h| self.entity_of(h)) else {
            return;
        };
        let Some(info) = path_info(&e) else { return };
        let plane = self.plane_of_handle(op.first);
        let mut added = 0;
        let mut s = len;
        while s < info.total - 1e-9 {
            if let Some(p) = info.at(s) {
                self.add_entity(point_in(&plane, p));
                added += 1;
            }
            s += len;
        }
        self.log.push(format!("{added} point(s) added."));
    }

    fn finish_align(&mut self, op: &Op, scale: bool) {
        let Some(&s1) = op.pts.first() else { return };
        let Some(&d1) = op.pts.get(1) else { return };
        let t = [d1[0] - s1[0], d1[1] - s1[1]];
        let mut steps = vec![Xf::Translate(t)];
        if let (Some(&s2), Some(&d2)) = (op.pts.get(2), op.pts.get(3)) {
            let s2m = [s2[0] + t[0], s2[1] + t[1]];
            let (vs, vd) = (
                [s2m[0] - d1[0], s2m[1] - d1[1]],
                [d2[0] - d1[0], d2[1] - d1[1]],
            );
            let (ls, ld) = (vs[0].hypot(vs[1]), vd[0].hypot(vd[1]));
            if ls > 1e-12 && ld > 1e-12 {
                let rad = vd[1].atan2(vd[0]) - vs[1].atan2(vs[0]);
                steps.push(Xf::Rotate { c: d1, rad });
                if scale {
                    steps.push(Xf::Scale { c: d1, s: ld / ls });
                }
            }
        }
        let mut moved = 0;
        for h in self.selected_handles() {
            let Some(mut e) = self.flat_entity_of(h) else {
                continue;
            };
            let mut ok = true;
            for xf in &steps {
                match modify::transform(&e, *xf) {
                    Some(n) => e = n,
                    None => {
                        ok = false;
                        break;
                    }
                }
            }
            if ok {
                if let Some(doc) = self.session.document_mut() {
                    replace_geometry(doc, h, e);
                }
                moved += 1;
            }
        }
        self.log.push(format!("{moved} object(s) aligned."));
        self.after_change();
    }
}

/// A point at plane coordinates `p`: a plain point in the world plane, a 3D point anywhere else.
fn point_in(plane: &mcad_db::plane::Plane, p: P) -> Entity {
    if plane.is_world() {
        return Entity::Point(Point2::new(p[0], p[1]));
    }
    let w = plane.to_world(p[0], p[1]);
    Entity::Point3(mcad_geom::Point3::new(w[0], w[1], w[2]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(a: P, b: P) -> Entity {
        Entity::Line(LineSeg {
            a: Point2::new(a[0], a[1]),
            b: Point2::new(b[0], b[1]),
        })
    }

    fn points(a: &App) -> Vec<P> {
        let mut v: Vec<P> = a
            .entities()
            .into_iter()
            .filter_map(|(_, e)| match e {
                Entity::Point(p) => Some([p.x, p.y]),
                _ => None,
            })
            .collect();
        v.sort_by(|x, y| x[0].total_cmp(&y[0]));
        v
    }

    #[test]
    fn divide_and_measure_place_points_along_a_line() {
        let mut a = App::new();
        a.add_entity(line([0.0, 0.0], [10.0, 0.0]));
        a.submit("DIVIDE");
        a.click_world([5.0, 0.0]);
        a.submit("4");
        let xs: Vec<f64> = points(&a).iter().map(|p| p[0]).collect();
        assert_eq!(xs, vec![2.5, 5.0, 7.5], "{:?}", a.log);
        let mut b = App::new();
        b.add_entity(line([0.0, 0.0], [10.0, 0.0]));
        b.submit("MEASURE");
        b.click_world([5.0, 0.0]);
        b.submit("3");
        let xs: Vec<f64> = points(&b).iter().map(|p| p[0]).collect();
        assert_eq!(xs, vec![3.0, 6.0, 9.0], "{:?}", b.log);
    }

    #[test]
    fn lengthen_changes_the_end_nearer_the_click() {
        let mut a = App::new();
        a.add_entity(line([0.0, 0.0], [10.0, 0.0]));
        a.submit("LENGTHEN");
        a.submit("DE");
        a.submit("2");
        a.click_world([9.5, 0.0]);
        a.click_world([0.5, 0.0]);
        let l = a.entities().into_iter().find_map(|(_, e)| match e {
            Entity::Line(l) => Some(l),
            _ => None,
        });
        let l = l.expect("line");
        assert!(
            (l.a.x + 2.0).abs() < 1e-9 && (l.b.x - 12.0).abs() < 1e-9,
            "{l:?}"
        );
        a.submit("");
        a.submit("LENGTHEN");
        a.submit("T");
        a.submit("5");
        a.click_world([11.0, 0.0]);
        let l = a.entities().into_iter().find_map(|(_, e)| match e {
            Entity::Line(l) => Some(l),
            _ => None,
        });
        let l = l.expect("line");
        assert!((l.b.x - l.a.x - 5.0).abs() < 1e-9, "{l:?}");
    }

    #[test]
    fn align_moves_rotates_and_scales_by_two_point_pairs() {
        let mut a = App::new();
        a.add_entity(line([0.0, 0.0], [2.0, 0.0]));
        a.select_all();
        a.submit("ALIGN");
        for p in ["0,0", "10,10", "2,0", "10,14", "Y"] {
            a.submit(p);
        }
        let l = a.entities().into_iter().find_map(|(_, e)| match e {
            Entity::Line(l) => Some(l),
            _ => None,
        });
        let l = l.expect("line");
        // The segment now runs from (10,10) to (10,14): rotated a quarter turn and doubled.
        assert!(
            (l.a.x - 10.0).abs() < 1e-9 && (l.a.y - 10.0).abs() < 1e-9,
            "{l:?}"
        );
        assert!(
            (l.b.x - 10.0).abs() < 1e-9 && (l.b.y - 14.0).abs() < 1e-9,
            "{l:?}"
        );
    }

    #[test]
    fn divide_a_tilted_circle_puts_points_on_it_in_space() {
        let mut a = App::new();
        let c = Entity::Circle(mcad_geom::Circle2 {
            center: Point2::new(0.0, 0.0),
            radius: 2.0,
        });
        let mut extra = Vec::new();
        let s = std::f64::consts::FRAC_1_SQRT_2;
        mcad_db::plane::set_plane(&c, &mut extra, mcad_db::plane::Plane::new([s, 0.0, s], 0.0));
        a.add_entity_with(c, extra);
        a.submit("DIVIDE");
        // The plan shows the circle as an ellipse through (0, 2).
        a.click_world([0.0, 2.0]);
        a.submit("4");
        let pts: Vec<[f64; 3]> = a
            .entities()
            .into_iter()
            .filter_map(|(_, e)| match e {
                Entity::Point3(p) => Some([p.x, p.y, p.z]),
                _ => None,
            })
            .collect();
        assert_eq!(pts.len(), 4, "{:?}", a.log);
        for p in pts {
            // On the sphere of radius 2 about the origin, and in the plane n . p = 0.
            let r = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
            assert!((r - 2.0).abs() < 1e-9, "{p:?}");
            assert!((p[0] * s + p[2] * s).abs() < 1e-9, "{p:?}");
        }
    }
}
