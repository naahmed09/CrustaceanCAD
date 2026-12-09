//! MOVE, COPY, ROTATE, SCALE and MIRROR, run by the application: select objects, give a base
//! point, then the second input. The prompts and order follow the usual drafting-program flow.

use super::{App, Pending};
use mcad_db::{Entity, Handle, ObjectKind};
use mcad_geom::Point2;

/// Which edit is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Move,
    Copy,
    Rotate,
    Scale,
    Mirror,
}

impl Kind {
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "MOVE" => Self::Move,
            "COPY" => Self::Copy,
            "ROTATE" => Self::Rotate,
            "SCALE" => Self::Scale,
            "MIRROR" => Self::Mirror,
            _ => return None,
        })
    }
}

/// Where the command is in its prompts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Stage {
    Select,
    Base,
    Second,
    MirrorSecond,
    EraseSource,
}

/// A running edit.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Op {
    pub kind: Kind,
    pub stage: Stage,
    pub base: Option<[f64; 2]>,
    pub mirror_end: Option<[f64; 2]>,
}

/// A change of position, turn, size or side.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Xf {
    Translate([f64; 2]),
    Rotate { c: [f64; 2], rad: f64 },
    Scale { c: [f64; 2], s: f64 },
    Mirror { a: [f64; 2], b: [f64; 2] },
}

impl Xf {
    fn point(self, p: [f64; 2]) -> [f64; 2] {
        match self {
            Self::Translate(d) => [p[0] + d[0], p[1] + d[1]],
            Self::Rotate { c, rad } => {
                let (s, co) = rad.sin_cos();
                let (x, y) = (p[0] - c[0], p[1] - c[1]);
                [c[0] + x * co - y * s, c[1] + x * s + y * co]
            }
            Self::Scale { c, s } => [c[0] + (p[0] - c[0]) * s, c[1] + (p[1] - c[1]) * s],
            Self::Mirror { a, b } => {
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let len2 = dx * dx + dy * dy;
                if len2 == 0.0 {
                    return p;
                }
                let t = ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2;
                let foot = [a[0] + t * dx, a[1] + t * dy];
                [2.0 * foot[0] - p[0], 2.0 * foot[1] - p[1]]
            }
        }
    }

    fn pt2(self, p: Point2) -> Point2 {
        let q = self.point([p.x, p.y]);
        Point2::new(q[0], q[1])
    }
}

/// A map of world points, as an edit moves a flat entity in space.
type WorldMap = Box<dyn Fn([f64; 3]) -> [f64; 3]>;

/// Like [`transform`], for an entity that may lie in a tilted object plane (its unmodelled group
/// codes are `extra`). The plan change is read as a move of the whole entity in space: a
/// translation along the ground, a turn about the vertical axis through the centre point, or a
/// scale about that point. The entity keeps its shape and gets the new normal and elevation. A
/// mirror of such an entity is not done (`None`).
pub(crate) fn transform_planar(
    e: &Entity,
    extra: &[(i32, mcad_db::RawValue)],
    xf: Xf,
) -> Option<(Entity, Vec<(i32, mcad_db::RawValue)>)> {
    use mcad_db::plane::plane_of;
    let plane = plane_of(e, extra);
    if plane.is_world() {
        return transform(e, xf).map(|n| (n, extra.to_vec()));
    }
    let (f, n2): (WorldMap, [f64; 3]) = match xf {
        Xf::Mirror { .. } => return None,
        Xf::Translate(d) => (
            Box::new(move |p| [p[0] + d[0], p[1] + d[1], p[2]]),
            plane.normal,
        ),
        Xf::Rotate { c, rad } => {
            let (sn, cs) = rad.sin_cos();
            let n = plane.normal;
            (
                Box::new(move |p| {
                    let (x, y) = (p[0] - c[0], p[1] - c[1]);
                    [c[0] + x * cs - y * sn, c[1] + x * sn + y * cs, p[2]]
                }),
                [n[0] * cs - n[1] * sn, n[0] * sn + n[1] * cs, n[2]],
            )
        }
        Xf::Scale { c, s } => (
            Box::new(move |p| [c[0] + (p[0] - c[0]) * s, c[1] + (p[1] - c[1]) * s, p[2] * s]),
            plane.normal,
        ),
    };
    place_planar(e, extra, &*f, n2)
}

/// Moves a flat entity in space by the world map `f` (a rigid motion, or a uniform scale) whose
/// effect on a direction is the one that takes the plane's normal to `n2`. The entity keeps its
/// shape and gets the new normal and elevation. Works for entities in the world plane too.
pub(crate) fn place_planar(
    e: &Entity,
    extra: &[(i32, mcad_db::RawValue)],
    f: &dyn Fn([f64; 3]) -> [f64; 3],
    n2: [f64; 3],
) -> Option<(Entity, Vec<(i32, mcad_db::RawValue)>)> {
    use mcad_db::blocks::{Transform2, transform_entity};
    use mcad_db::plane::{Plane, plane_of, set_plane};
    let plane = plane_of(e, extra);
    let (o, u) = (plane.to_world(0.0, 0.0), plane.to_world(1.0, 0.0));
    let (fo, fu) = (f(o), f(u));
    let elevation = fo[0] * n2[0] + fo[1] * n2[1] + fo[2] * n2[2];
    let p2 = Plane::new(n2, elevation);
    let (lo, lu) = (p2.from_world(fo), p2.from_world(fu));
    let (dx, dy) = (lu[0] - lo[0], lu[1] - lo[1]);
    let scale = dx.hypot(dy);
    if scale.is_nan() || scale <= 1e-12 {
        return None;
    }
    let t = Transform2::insert(
        Point2::new(lo[0], lo[1]),
        scale,
        scale,
        dy.atan2(dx).to_degrees(),
    );
    let g = transform_entity(e, &t).ok()?;
    let mut ex = extra.to_vec();
    set_plane(&g, &mut ex, p2);
    Some((g, ex))
}

/// The entity after the change, or `None` for kinds this edit does not handle yet.
pub(crate) fn transform(e: &Entity, xf: Xf) -> Option<Entity> {
    Some(match e {
        Entity::Line(l) => Entity::Line(mcad_geom::LineSeg {
            a: xf.pt2(l.a),
            b: xf.pt2(l.b),
        }),
        Entity::Point(p) => Entity::Point(xf.pt2(*p)),
        Entity::Circle(c) => {
            let mut c = *c;
            c.center = xf.pt2(c.center);
            if let Xf::Scale { s, .. } = xf {
                c.radius *= s.abs();
            }
            Entity::Circle(c)
        }
        Entity::Arc {
            arc,
            start_deg,
            end_deg,
        } => {
            let mut a = *arc;
            let (mut sd, mut ed) = (*start_deg, *end_deg);
            a.center = xf.pt2(a.center);
            match xf {
                Xf::Rotate { rad, .. } => {
                    a.start += rad;
                    a.end += rad;
                    sd += rad.to_degrees();
                    ed += rad.to_degrees();
                }
                Xf::Scale { s, .. } => a.radius *= s.abs(),
                Xf::Mirror { a: p, b: q } => {
                    let phi = (q[1] - p[1]).atan2(q[0] - p[0]);
                    let (ns, ne) = (2.0 * phi - arc.end, 2.0 * phi - arc.start);
                    a.start = ns;
                    a.end = ne;
                    while a.end <= a.start {
                        a.end += std::f64::consts::TAU;
                    }
                    sd = a.start.to_degrees().rem_euclid(360.0);
                    ed = a.end.to_degrees();
                }
                Xf::Translate(_) => {}
            }
            Entity::Arc {
                arc: a,
                start_deg: sd,
                end_deg: ed,
            }
        }
        Entity::Polyline(pl) => {
            let mut pl = pl.clone();
            for v in &mut pl.vertices {
                v.point = xf.pt2(v.point);
                if matches!(xf, Xf::Mirror { .. }) {
                    v.bulge = -v.bulge;
                }
            }
            Entity::Polyline(pl)
        }
        Entity::Text {
            at,
            value,
            height,
            rotation_deg,
        } => {
            let mut rot = *rotation_deg;
            let mut h = *height;
            match xf {
                Xf::Rotate { rad, .. } => rot += rad.to_degrees(),
                Xf::Scale { s, .. } => h *= s.abs(),
                _ => {}
            }
            Entity::Text {
                at: xf.pt2(*at),
                value: value.clone(),
                height: h,
                rotation_deg: rot,
            }
        }
        _ => return None,
    })
}

/// Reads `x,y` or `@dx,dy` (relative to `from`).
pub(crate) fn parse_point(text: &str, from: Option<[f64; 2]>) -> Option<[f64; 2]> {
    let (rel, body) = text
        .strip_prefix('@')
        .map_or((false, text), |rest| (true, rest));
    let (x, y) = body.split_once(',')?;
    let (x, y): (f64, f64) = (x.trim().parse().ok()?, y.trim().parse().ok()?);
    if rel {
        let f = from?;
        Some([f[0] + x, f[1] + y])
    } else {
        Some([x, y])
    }
}

impl App {
    /// Starts one of the edits. Objects already selected are used as they are.
    pub(crate) fn start_modify(&mut self, kind: Kind) {
        let have = self.selected_handles().len();
        let mut op = Op {
            kind,
            stage: Stage::Select,
            base: None,
            mirror_end: None,
        };
        if have > 0 {
            self.log.push(format!("{have} found"));
            op.stage = Stage::Base;
        }
        self.prompt = prompt_for(&op).to_string();
        self.pending = Some(Pending::Modify(op));
    }

    /// Handles one input line while an edit runs.
    pub(crate) fn modify_input(&mut self, mut op: Op, text: &str) {
        let up = text.to_ascii_uppercase();
        match op.stage {
            Stage::Select => {
                if text.is_empty() {
                    if self.selected_handles().is_empty() {
                        self.prompt.clear();
                        return;
                    }
                    let n = self.selected_handles().len();
                    self.log.push(format!("{n} found"));
                    op.stage = Stage::Base;
                }
            }
            Stage::Base => match parse_point(text, self.last_point) {
                Some(p) => {
                    op.base = Some(p);
                    self.last_point = Some(p);
                    op.stage = if op.kind == Kind::Mirror {
                        Stage::MirrorSecond
                    } else {
                        Stage::Second
                    };
                }
                None => {
                    if text.is_empty() {
                        self.prompt.clear();
                        self.last_point = None;
                        return;
                    }
                    self.log
                        .push("Point or option keyword required.".to_string());
                }
            },
            Stage::Second => {
                let base = op.base.unwrap_or([0.0, 0.0]);
                let xf = match op.kind {
                    Kind::Move | Kind::Copy => parse_point(text, Some(base))
                        .map(|p| Xf::Translate([p[0] - base[0], p[1] - base[1]])),
                    Kind::Rotate => parse_point(text, Some(base))
                        .map(|p| Xf::Rotate {
                            c: base,
                            rad: (p[1] - base[1]).atan2(p[0] - base[0]),
                        })
                        .or_else(|| {
                            text.parse::<f64>().ok().map(|d| Xf::Rotate {
                                c: base,
                                rad: d.to_radians(),
                            })
                        }),
                    Kind::Scale => text
                        .parse::<f64>()
                        .ok()
                        .filter(|s| *s > 0.0)
                        .map(|s| Xf::Scale { c: base, s }),
                    Kind::Mirror => None,
                };
                match xf {
                    Some(xf) => {
                        self.apply_xf(xf, op.kind == Kind::Copy);
                        if op.kind != Kind::Copy {
                            self.prompt.clear();
                            self.last_point = None;
                            return;
                        }
                    }
                    None if text.is_empty() => {
                        self.prompt.clear();
                        self.last_point = None;
                        return;
                    }
                    None => self.log.push("Invalid input.".to_string()),
                }
            }
            Stage::MirrorSecond => match parse_point(text, op.base) {
                Some(p) => {
                    op.mirror_end = Some(p);
                    op.stage = Stage::EraseSource;
                }
                None => self
                    .log
                    .push("Point or option keyword required.".to_string()),
            },
            Stage::EraseSource => {
                if let (Some(a), Some(b)) = (op.base, op.mirror_end) {
                    let erase = up.starts_with('Y');
                    self.mirror_selection(a, b, erase);
                }
                self.prompt.clear();
                self.last_point = None;
                return;
            }
        }
        self.prompt = prompt_for(&op).to_string();
        self.pending = Some(Pending::Modify(op));
    }

    /// Applies a change to the selected entities, or adds changed copies of them.
    fn apply_xf(&mut self, xf: Xf, copy: bool) {
        let mut skipped = 0;
        for (h, e) in self.selected_entities() {
            let extra = self.extra_of(h);
            match transform_planar(&e, &extra, xf) {
                Some((n, ex)) if copy => self.add_entity_with(n, ex),
                Some((n, ex)) => {
                    if let Some(doc) = self.session.document_mut() {
                        crate::replace_entity(doc, h, n, ex);
                    }
                }
                None => skipped += 1,
            }
        }
        if skipped > 0 {
            self.log.push(format!(
                "{skipped} object(s) of a kind this edit does not handle yet were left alone."
            ));
        }
        self.after_change();
    }

    fn mirror_selection(&mut self, a: [f64; 2], b: [f64; 2], erase: bool) {
        let xf = Xf::Mirror { a, b };
        let items = self.selected_entities();
        for (h, e) in &items {
            let extra = self.extra_of(*h);
            if let Some((n, ex)) = transform_planar(e, &extra, xf) {
                self.add_entity_with(n, ex);
            } else {
                self.log
                    .push("An object in a tilted plane cannot be mirrored yet.".to_string());
            }
        }
        if erase {
            self.delete_selection();
        }
    }

    /// The unmodelled group codes of entity `h` (its object plane among them).
    pub(crate) fn extra_of(&self, h: Handle) -> Vec<(i32, mcad_db::RawValue)> {
        match self.document().and_then(|d| d.db.get(h)).map(|r| &r.kind) {
            Some(ObjectKind::Entity { extra, .. }) => extra.clone(),
            _ => Vec::new(),
        }
    }

    pub(crate) fn selected_entities(&self) -> Vec<(Handle, Entity)> {
        self.selected_handles()
            .into_iter()
            .filter_map(|h| match &self.document()?.db.get(h)?.kind {
                ObjectKind::Entity { geometry, .. } => Some((h, geometry.clone())),
                _ => None,
            })
            .collect()
    }

    /// The transform the running edit would apply with the cursor at `cursor`, for the preview.
    pub(crate) fn modify_preview(&self, cursor: [f64; 2]) -> Option<Xf> {
        let Some(Pending::Modify(op)) = &self.pending else {
            return None;
        };
        let base = op.base?;
        match (op.kind, op.stage) {
            (Kind::Move | Kind::Copy, Stage::Second) => {
                Some(Xf::Translate([cursor[0] - base[0], cursor[1] - base[1]]))
            }
            (Kind::Rotate, Stage::Second) => Some(Xf::Rotate {
                c: base,
                rad: (cursor[1] - base[1]).atan2(cursor[0] - base[0]),
            }),
            (Kind::Scale, Stage::Second) => {
                // The factor is the cursor's distance from the base point over the distance of
                // the selection's farthest point, so dragging that point to the cursor gives 1.
                let reach = self
                    .selected_handles()
                    .into_iter()
                    .filter_map(|h| self.entity_of(h))
                    .flat_map(|e| mcad_db::grip_points(&e))
                    .map(|g| (g.x - base[0]).hypot(g.y - base[1]))
                    .fold(0.0_f64, f64::max);
                let reach = if reach > 0.0 { reach } else { 1.0 };
                let s = (cursor[0] - base[0]).hypot(cursor[1] - base[1]) / reach;
                (s > 1e-9).then_some(Xf::Scale { c: base, s })
            }
            (Kind::Mirror, Stage::MirrorSecond) => Some(Xf::Mirror { a: base, b: cursor }),
            _ => None,
        }
    }
}

fn prompt_for(op: &Op) -> &'static str {
    match (op.kind, op.stage) {
        (_, Stage::Select) => "Select objects:",
        (Kind::Mirror, Stage::Base) => "Specify first point of mirror line:",
        (_, Stage::Base) => "Specify base point:",
        (Kind::Move | Kind::Copy, Stage::Second) => {
            "Specify second point or <use first point as displacement>:"
        }
        (Kind::Rotate, Stage::Second) => "Specify rotation angle or point:",
        (Kind::Scale | Kind::Mirror, Stage::Second) => "Specify scale factor:",
        (_, Stage::MirrorSecond) => "Specify second point of mirror line:",
        (_, Stage::EraseSource) => "Erase source objects? [Yes/No] <N>:",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcad_geom::LineSeg;

    fn line_app() -> App {
        let mut app = App::new();
        app.add_entity(Entity::Line(LineSeg {
            a: Point2::new(0.0, 0.0),
            b: Point2::new(2.0, 0.0),
        }));
        app.select_all();
        app
    }

    fn the_line(app: &App) -> Option<LineSeg> {
        app.entities().into_iter().find_map(|(_, e)| match e {
            Entity::Line(l) => Some(l),
            _ => None,
        })
    }

    #[test]
    fn move_with_a_preselection_asks_for_a_base_point_then_moves() {
        let mut app = line_app();
        app.submit("M");
        assert_eq!(app.prompt, "Specify base point:");
        app.submit("0,0");
        app.submit("5,3");
        let l = the_line(&app);
        assert_eq!(l.map(|l| (l.a.x, l.a.y)), Some((5.0, 3.0)));
        assert!(app.prompt.is_empty());
    }

    #[test]
    fn copy_keeps_the_original_and_repeats_until_enter() {
        let mut app = line_app();
        app.submit("CO");
        app.submit("0,0");
        app.submit("0,1");
        app.submit("0,2");
        app.submit("");
        assert_eq!(app.entities().len(), 3);
    }

    #[test]
    fn rotate_by_an_angle_turns_about_the_base_point() {
        let mut app = line_app();
        app.submit("RO");
        app.submit("0,0");
        app.submit("90");
        let l = the_line(&app);
        assert!(l.is_some_and(|l| (l.b.x).abs() < 1e-9 && (l.b.y - 2.0).abs() < 1e-9));
    }

    #[test]
    fn scale_and_mirror_work_and_one_undo_step_per_entity() {
        let mut app = line_app();
        app.submit("SC");
        app.submit("0,0");
        app.submit("2");
        assert_eq!(the_line(&app).map(|l| l.b.x), Some(4.0));
        app.submit("MI");
        app.submit("0,0");
        app.submit("0,1");
        app.submit("N");
        let mirrored = app
            .entities()
            .into_iter()
            .filter_map(|(_, e)| match e {
                Entity::Line(l) => Some(l.b.x),
                _ => None,
            })
            .any(|x| (x + 4.0).abs() < 1e-9);
        assert!(mirrored);
    }

    #[test]
    fn scale_previews_by_the_cursor_distance_over_the_far_point() {
        let mut app = line_app();
        app.submit("SC");
        app.submit("0,0");
        // The line reaches 2 from the base point, so a cursor at 4 doubles it.
        assert!(matches!(
            app.modify_preview([4.0, 0.0]),
            Some(Xf::Scale { s, .. }) if (s - 2.0).abs() < 1e-9
        ));
        assert_eq!(the_line(&app).map(|l| l.b.x), Some(2.0));
    }

    #[test]
    fn without_a_selection_the_command_asks_for_objects_first() {
        let mut app = App::new();
        app.add_entity(Entity::Line(LineSeg {
            a: Point2::new(0.0, 0.0),
            b: Point2::new(2.0, 0.0),
        }));
        app.submit("MOVE");
        assert_eq!(app.prompt, "Select objects:");
        app.click_world([1.0, 0.0]);
        app.submit("");
        assert_eq!(app.prompt, "Specify base point:");
    }

    fn tilted_circle_app() -> (App, Handle) {
        use mcad_db::RawValue;
        let mut app = App::new();
        let extra = vec![
            (210, RawValue::Real(0.0)),
            (220, RawValue::Real(1.0)),
            (230, RawValue::Real(0.0)),
            (30, RawValue::Real(5.0)),
        ];
        let h = app
            .session
            .document_mut()
            .expect("document")
            .db
            .insert(
                ObjectKind::Entity {
                    geometry: Entity::Circle(mcad_geom::Circle2 {
                        center: Point2::new(1.0, 2.0),
                        radius: 3.0,
                    }),
                    layer: "0".to_string(),
                    extra,
                },
                None,
            )
            .expect("insert");
        (app, h)
    }

    /// The centre (box middle) and radius (largest distance from the centre) of an entity in space.
    fn centre_and_radius(app: &App, h: Handle) -> ([f64; 3], f64) {
        let doc = app.session.document().expect("document");
        let Some(ObjectKind::Entity {
            geometry, extra, ..
        }) = doc.db.get(h).map(|r| &r.kind)
        else {
            panic!("no entity");
        };
        let pts: Vec<[f64; 3]> = crate::view3::wire_polylines_in(geometry, extra)
            .into_iter()
            .flatten()
            .collect();
        let mut c = [0.0; 3];
        for k in 0..3 {
            let lo = pts.iter().map(|p| p[k]).fold(f64::MAX, f64::min);
            let hi = pts.iter().map(|p| p[k]).fold(f64::MIN, f64::max);
            c[k] = (lo + hi) / 2.0;
        }
        let r = pts
            .iter()
            .map(|p| ((p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2) + (p[2] - c[2]).powi(2)).sqrt())
            .fold(0.0, f64::max);
        (c, r)
    }

    fn near3(a: [f64; 3], b: [f64; 3]) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-6)
    }

    #[test]
    fn a_tilted_circle_moves_turns_and_scales_as_a_whole() {
        let (app, h) = tilted_circle_app();
        // Start: centre (-1, 5, 2), radius 3.
        let (c, r) = centre_and_radius(&app, h);
        assert!(
            near3(c, [-1.0, 5.0, 2.0]) && (r - 3.0).abs() < 1e-6,
            "{c:?} {r}"
        );
        let e = app.entity_of(h).expect("entity");
        let extra = app.extra_of(h);
        let apply = |xf: Xf| {
            let (g, ex) = transform_planar(&e, &extra, xf).expect("edit");
            let mut a2 = tilted_circle_app().0;
            let h2 = a2
                .session
                .document()
                .expect("d")
                .db
                .objects()
                .next()
                .expect("o")
                .handle;
            crate::replace_entity(a2.session.document_mut().expect("d"), h2, g, ex);
            centre_and_radius(&a2, h2)
        };
        let (c, r) = apply(Xf::Translate([2.0, 3.0]));
        assert!(
            near3(c, [1.0, 8.0, 2.0]) && (r - 3.0).abs() < 1e-6,
            "{c:?} {r}"
        );
        let (c, r) = apply(Xf::Rotate {
            c: [0.0, 0.0],
            rad: std::f64::consts::FRAC_PI_2,
        });
        assert!(
            near3(c, [-5.0, -1.0, 2.0]) && (r - 3.0).abs() < 1e-6,
            "{c:?} {r}"
        );
        let (c, r) = apply(Xf::Scale {
            c: [0.0, 0.0],
            s: 2.0,
        });
        assert!(
            near3(c, [-2.0, 10.0, 4.0]) && (r - 6.0).abs() < 1e-6,
            "{c:?} {r}"
        );
        assert!(
            transform_planar(
                &e,
                &extra,
                Xf::Mirror {
                    a: [0.0, 0.0],
                    b: [1.0, 0.0]
                }
            )
            .is_none()
        );
    }

    #[test]
    fn move_and_copy_commands_keep_the_plane() {
        let (mut app, h) = tilted_circle_app();
        app.set_selected(vec![h]);
        app.submit("MOVE");
        app.click_world([0.0, 0.0]);
        app.click_world([2.0, 3.0]);
        let (c, _) = centre_and_radius(&app, h);
        assert!(near3(c, [1.0, 8.0, 2.0]), "{c:?} {:?}", app.log);
        app.set_selected(vec![h]);
        app.submit("COPY");
        app.click_world([0.0, 0.0]);
        app.click_world([10.0, 0.0]);
        app.submit("");
        let count = app
            .session
            .document()
            .expect("d")
            .db
            .objects()
            .filter(|o| matches!(o.kind, ObjectKind::Entity { .. }))
            .count();
        assert_eq!(count, 2, "{:?}", app.log);
        let copy = app
            .session
            .document()
            .expect("d")
            .db
            .objects()
            .map(|o| o.handle)
            .find(|x| *x != h)
            .expect("copy");
        let (c, _) = centre_and_radius(&app, copy);
        assert!(near3(c, [11.0, 8.0, 2.0]), "{c:?}");
    }
}
