//! EXTRUDE and REVOLVE (3D.8): turn closed 2D outlines into solids.
//!
//! Select the outlines (or use the selection), press Enter, then give the height (EXTRUDE) or
//! the two ends of the axis (REVOLVE). Circles, ellipses and closed polylines (with arcs) are
//! outlines. The outlines are replaced by the solids, as one undo step. A bad outline (one that
//! crosses itself, or crosses the axis) changes nothing and the log says why.
//!
//! EXTRUDE takes an optional top scale after the height (a taper), LOFT joins two outlines, and
//! SWEEP moves an outline along a path (select the outline, Enter, select the path, Enter).
//!
//! Not done: taper by angle, partial revolution, regions and
//! outlines made of separate lines (join them with PEDIT first), and extruding on a UCS.

use std::f64::consts::TAU;

use mcad_brep::solids;
use mcad_db::txn::Transaction;
use mcad_db::{Entity, Handle, ObjectKind, SolidMesh};
use mcad_geom::Curve2;

use crate::{App, Pending, pick};

/// Facets round a circle or ellipse.
const SEGMENTS: usize = 48;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Extrude,
    Revolve,
    Loft,
    Sweep,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    Select,
    Height,
    AxisStart,
    AxisEnd,
    Path,
}

/// A running EXTRUDE or REVOLVE.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Op {
    kind: Kind,
    pub(crate) stage: Stage,
    /// The source objects of each outline: one object, or the lines that close up into it.
    profiles: Vec<Vec<Handle>>,
    axis_start: Option<[f64; 2]>,
}

impl Op {
    pub(crate) fn selecting(&self) -> bool {
        matches!(self.stage, Stage::Select | Stage::Path)
    }
}

/// A closed outline in the plan plane.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Profile {
    pub(crate) points: Vec<[f64; 2]>,
    /// A circle or ellipse: its solid gets four lines along its side.
    pub(crate) round: bool,
}

/// The outline of an entity, or `None` when it is not a closed outline.
pub(crate) fn profile_of(e: &Entity) -> Option<Profile> {
    match e {
        Entity::Circle(c) => Some(Profile {
            points: (0..SEGMENTS)
                .map(|i| {
                    let a = TAU * i as f64 / SEGMENTS as f64;
                    [
                        c.center.x + c.radius * a.cos(),
                        c.center.y + c.radius * a.sin(),
                    ]
                })
                .collect(),
            round: true,
        }),
        Entity::Ellipse(el) => {
            let (a, b) = el.param_range();
            if ((b - a) - TAU).abs() > 1e-9 {
                return None;
            }
            Some(Profile {
                points: (0..SEGMENTS)
                    .map(|i| {
                        let p = el.eval(a + TAU * i as f64 / SEGMENTS as f64);
                        [p.x, p.y]
                    })
                    .collect(),
                round: true,
            })
        }
        Entity::Polyline(pl) if pl.closed && pl.vertices.len() >= 3 => {
            let mut points = pick::outline(e);
            // The outline repeats the first point to close; the solid builder wants it once.
            if points.len() > 1 && points.first() == points.last() {
                points.pop();
            }
            Some(Profile {
                points,
                round: false,
            })
        }
        _ => None,
    }
}

/// Groups lines that meet end to end into closed loops. Lines that do not close up are left out.
/// Each loop gives the handles of its lines and its corners in order.
fn close_loops(lines: &[(Handle, [f64; 2], [f64; 2])]) -> Vec<(Vec<Handle>, Vec<[f64; 2]>)> {
    let same = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6;
    let mut used = vec![false; lines.len()];
    let mut loops = Vec::new();
    for start in 0..lines.len() {
        if used.get(start).copied().unwrap_or(true) {
            continue;
        }
        let Some(&(h0, a0, b0)) = lines.get(start) else {
            continue;
        };
        let mut chain_used = vec![start];
        let mut hs = vec![h0];
        let mut pts = vec![a0, b0];
        let mut tip = b0;
        let mut closed = same(tip, a0);
        while !closed {
            let next = lines.iter().enumerate().find(|(i, (_, a, b))| {
                !used.get(*i).copied().unwrap_or(true)
                    && !chain_used.contains(i)
                    && (same(*a, tip) || same(*b, tip))
            });
            let Some((i, &(h, a, b))) = next else { break };
            chain_used.push(i);
            hs.push(h);
            tip = if same(a, tip) { b } else { a };
            pts.push(tip);
            closed = same(tip, a0);
        }
        if closed && hs.len() >= 3 {
            pts.pop();
            for i in chain_used {
                if let Some(u) = used.get_mut(i) {
                    *u = true;
                }
            }
            loops.push((hs, pts));
        }
    }
    loops
}

fn number(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

fn point(text: &str) -> Option<[f64; 2]> {
    let (x, y) = text.trim().split_once(',')?;
    Some([number(x)?, number(y)?])
}

impl App {
    /// Starts EXTRUDE or REVOLVE. Outlines that are already selected are used at once.
    pub(crate) fn start_sweep(&mut self, name: &str) {
        let kind = match name {
            "REVOLVE" => Kind::Revolve,
            "LOFT" => Kind::Loft,
            "SWEEP" => Kind::Sweep,
            _ => Kind::Extrude,
        };
        let op = Op {
            kind,
            stage: Stage::Select,
            profiles: Vec::new(),
            axis_start: None,
        };
        if self.profiles_of(&self.selected_handles()).is_empty() {
            self.prompt = if kind == Kind::Sweep {
                "Select the closed outline to sweep:".to_string()
            } else if kind == Kind::Loft {
                "Select two closed outlines to loft, bottom first:".to_string()
            } else {
                "Select objects to extrude or revolve (closed outlines):".to_string()
            };
            self.pending = Some(Pending::Sweep(op));
        } else {
            self.sweep_enter(op);
        }
    }

    /// The outlines among `handles`: each circle, ellipse and closed polyline, and each closed
    /// loop that separate lines (a rectangle drawn with RECTANG, say) make end to end.
    fn profiles_of(&self, handles: &[Handle]) -> Vec<(Vec<Handle>, Profile)> {
        let Some(doc) = self.session.document() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut lines: Vec<(Handle, [f64; 2], [f64; 2])> = Vec::new();
        for h in handles {
            let Some(ObjectKind::Entity { geometry, .. }) = doc.db.get(*h).map(|r| &r.kind) else {
                continue;
            };
            match geometry {
                Entity::Line(l) => lines.push((*h, [l.a.x, l.a.y], [l.b.x, l.b.y])),
                other => {
                    if let Some(p) = profile_of(other) {
                        out.push((vec![*h], p));
                    }
                }
            }
        }
        for (hs, points) in close_loops(&lines) {
            out.push((
                hs,
                Profile {
                    points,
                    round: false,
                },
            ));
        }
        out
    }

    /// Enter ended the selection.
    fn sweep_enter(&mut self, mut op: Op) {
        let chosen: Vec<Vec<Handle>> = self
            .profiles_of(&self.selected_handles())
            .into_iter()
            .map(|(hs, _)| hs)
            .collect();
        self.set_selected(Vec::new());
        if chosen.is_empty() {
            self.prompt.clear();
            self.log.push(
                "No closed outlines selected (circles, ellipses and closed polylines).".to_string(),
            );
            return;
        }
        self.log.push(format!("{} found", chosen.len()));
        if op.kind == Kind::Sweep && chosen.len() != 1 {
            self.log
                .push("SWEEP needs exactly one closed outline to sweep.".to_string());
            self.prompt.clear();
            return;
        }
        if op.kind == Kind::Loft && chosen.len() != 2 {
            self.log
                .push("LOFT needs exactly two closed outlines.".to_string());
            self.prompt.clear();
            return;
        }
        op.profiles = chosen;
        match op.kind {
            Kind::Extrude => {
                op.stage = Stage::Height;
                self.prompt =
                    "Specify height of extrusion (a number, or height and top scale like 10 0.5):"
                        .to_string();
            }
            Kind::Loft => {
                op.stage = Stage::Height;
                self.prompt = "Specify the distance between the two outlines:".to_string();
            }
            Kind::Sweep => {
                op.stage = Stage::Path;
                self.prompt =
                    "Select the sweep path (a line, arc, polyline or 3D line):".to_string();
            }
            Kind::Revolve => {
                op.stage = Stage::AxisStart;
                self.prompt = "Specify start point of axis:".to_string();
            }
        }
        self.pending = Some(Pending::Sweep(op));
    }

    /// One answer for a running EXTRUDE or REVOLVE.
    pub(crate) fn sweep_input(&mut self, mut op: Op, text: &str) {
        let keep = |app: &mut App, op: Op, msg: &str| {
            app.log.push(msg.to_string());
            app.pending = Some(Pending::Sweep(op));
        };
        match op.stage {
            Stage::Select => {
                if text.trim().is_empty() {
                    self.sweep_enter(op);
                } else {
                    self.pending = Some(Pending::Sweep(op));
                }
            }
            Stage::Path => {
                if text.trim().is_empty() {
                    self.finish_sweep_path(op);
                } else {
                    self.pending = Some(Pending::Sweep(op));
                }
            }
            Stage::Height => {
                let mut it = text.split_whitespace();
                let h = it.next().and_then(number).filter(|h| *h != 0.0);
                let scale = it.next().map(number);
                let bad_scale = matches!(scale, Some(None) | Some(Some(0.0)))
                    || scale.flatten().is_some_and(|v| v < 0.0)
                    || it.next().is_some();
                match h {
                    Some(h) if op.kind == Kind::Loft && scale.is_none() => self.finish_loft(&op, h),
                    Some(h) if op.kind == Kind::Extrude && !bad_scale => {
                        let sc = scale.flatten();
                        self.finish_sweep(&op, |p| make_extrusion(p, h, sc));
                    }
                    _ => keep(
                        self,
                        op,
                        "Enter a non-zero number (and for EXTRUDE an optional positive top scale).",
                    ),
                }
            }
            Stage::AxisStart => match point(text) {
                Some(p) => {
                    op.axis_start = Some(p);
                    op.stage = Stage::AxisEnd;
                    self.prompt = "Specify end point of axis:".to_string();
                    self.pending = Some(Pending::Sweep(op));
                }
                None => keep(self, op, "Enter a point as x,y."),
            },
            Stage::AxisEnd => match (point(text), op.axis_start) {
                (Some(end), Some(start)) if (end[0] - start[0]).hypot(end[1] - start[1]) > 1e-9 => {
                    self.finish_sweep(&op, |p| make_revolution(p, start, end));
                }
                (Some(_), _) => keep(self, op, "The axis needs two different points."),
                _ => keep(self, op, "Enter a point as x,y."),
            },
        }
    }

    /// SWEEP: the path was selected and Enter pressed. The outline is replaced by the solid and
    /// the path stays, as one undo step.
    fn finish_sweep_path(&mut self, op: Op) {
        let picked = self.selected_handles();
        self.set_selected(Vec::new());
        let path = {
            let Some(doc) = self.session.document() else {
                return;
            };
            let mut found: Vec<Vec<[f64; 3]>> = Vec::new();
            for h in &picked {
                if let Some(ObjectKind::Entity {
                    geometry, extra, ..
                }) = doc.db.get(*h).map(|r| &r.kind)
                {
                    if !matches!(geometry, Entity::Solid3(_) | Entity::Point3(_)) {
                        found.extend(crate::view3::wire_polylines_in(geometry, extra));
                    }
                }
            }
            found
        };
        let fail = |app: &mut App, op: Op, msg: &str| {
            app.log.push(msg.to_string());
            app.prompt = "Select the sweep path (a line, arc, polyline or 3D line):".to_string();
            app.pending = Some(Pending::Sweep(op));
        };
        let [path] = path.as_slice() else {
            fail(self, op, "Select exactly one open path.");
            return;
        };
        let Some(profile_handles) = op.profiles.first().cloned() else {
            return;
        };
        let Some((_, profile)) = self
            .profiles_of(&profile_handles)
            .into_iter()
            .find(|(hs, _)| *hs == profile_handles)
        else {
            self.prompt.clear();
            self.log
                .push("SWEEP failed: the outline is gone.".to_string());
            return;
        };
        if picked.iter().any(|h| profile_handles.contains(h)) {
            fail(self, op, "The path cannot be the outline itself.");
            return;
        }
        let tris = match solids::sweep_mesh(&profile.points, path) {
            Ok(t) => t,
            Err(msg) => {
                self.prompt.clear();
                self.log
                    .push(format!("SWEEP failed: {msg}. The drawing is unchanged."));
                return;
            }
        };
        self.prompt.clear();
        let Some(doc) = self.session.document_mut() else {
            return;
        };
        let layer = match profile_handles
            .first()
            .and_then(|h| doc.db.get(*h))
            .map(|r| &r.kind)
        {
            Some(ObjectKind::Entity { layer, .. }) => layer.clone(),
            _ => doc.current_layer.clone(),
        };
        let mut txn = Transaction::new();
        let erased = profile_handles
            .iter()
            .all(|h| txn.erase(&mut doc.db, *h).is_ok());
        let kind = ObjectKind::Entity {
            geometry: Entity::Solid3(SolidMesh::new("SWEEP", tris)),
            layer,
            extra: Vec::new(),
        };
        if !erased || txn.add(&mut doc.db, kind, None).is_err() {
            txn.abort(&mut doc.db);
            return;
        }
        txn.commit(&mut doc.history);
        doc.record_db_change();
        self.log.push("SWEEP: solid made.".to_string());
        self.after_change();
    }

    /// LOFT: joins the first selected outline (at Z = 0) to the second (at Z = `height`) with a
    /// solid, replacing both outlines, as one undo step.
    fn finish_loft(&mut self, op: &Op, height: f64) {
        self.prompt.clear();
        let all: Vec<Handle> = op.profiles.iter().flatten().copied().collect();
        let found = self.profiles_of(&all);
        // Keep the order they were selected in.
        let pick = |hs: &Vec<Handle>| found.iter().find(|(f, _)| f == hs).map(|(_, p)| p.clone());
        let (Some(a), Some(b)) = (
            op.profiles.first().and_then(pick),
            op.profiles.get(1).and_then(pick),
        ) else {
            self.log
                .push("LOFT failed: the outlines are gone.".to_string());
            return;
        };
        let tris = match solids::loft_mesh(&a.points, &b.points, height) {
            Ok(t) => t,
            Err(msg) => {
                self.log
                    .push(format!("LOFT failed: {msg}. The drawing is unchanged."));
                return;
            }
        };
        let Some(doc) = self.session.document_mut() else {
            return;
        };
        let first = op.profiles.first().and_then(|h| h.first()).copied();
        let layer = match first.and_then(|h| doc.db.get(h)).map(|r| &r.kind) {
            Some(ObjectKind::Entity { layer, .. }) => layer.clone(),
            _ => doc.current_layer.clone(),
        };
        let mut txn = Transaction::new();
        let erased = all.iter().all(|h| txn.erase(&mut doc.db, *h).is_ok());
        let kind = ObjectKind::Entity {
            geometry: Entity::Solid3(SolidMesh::new("LOFT", tris)),
            layer,
            extra: Vec::new(),
        };
        if !erased || txn.add(&mut doc.db, kind, None).is_err() {
            txn.abort(&mut doc.db);
            return;
        }
        txn.commit(&mut doc.history);
        doc.record_db_change();
        self.log.push("LOFT: solid made.".to_string());
        self.after_change();
    }

    /// Builds one solid per outline and swaps them for the outlines, as one undo step. If any
    /// outline fails, nothing changes.
    fn finish_sweep(
        &mut self,
        op: &Op,
        make: impl Fn(&Profile) -> Result<(Vec<solids::Tri>, Vec<solids::Seg>), String>,
    ) {
        self.prompt.clear();
        let name = if op.kind == Kind::Extrude {
            "EXTRUDE"
        } else {
            "REVOLVE"
        };
        let all: Vec<Handle> = op.profiles.iter().flatten().copied().collect();
        let profiles = self.profiles_of(&all);
        let mut built = Vec::new();
        for (hs, p) in &profiles {
            match make(p) {
                Ok(m) => built.push((hs.clone(), m)),
                Err(msg) => {
                    self.log
                        .push(format!("{name} failed: {msg}. The drawing is unchanged."));
                    return;
                }
            }
        }
        let Some(doc) = self.session.document_mut() else {
            return;
        };
        let mut txn = Transaction::new();
        for (hs, (tris, lines)) in built {
            let Some(&h) = hs.first() else { continue };
            let layer = match doc.db.get(h).map(|r| &r.kind) {
                Some(ObjectKind::Entity { layer, .. }) => layer.clone(),
                _ => doc.current_layer.clone(),
            };
            let solid = SolidMesh::new(name, tris).with_lines(lines);
            let kind = ObjectKind::Entity {
                geometry: Entity::Solid3(solid),
                layer,
                extra: Vec::new(),
            };
            let erased = hs.iter().all(|x| txn.erase(&mut doc.db, *x).is_ok());
            if !erased || txn.add(&mut doc.db, kind, None).is_err() {
                txn.abort(&mut doc.db);
                return;
            }
        }
        txn.commit(&mut doc.history);
        doc.record_db_change();
        self.log
            .push(format!("{name}: {} solid(s) made.", profiles.len()));
        self.after_change();
    }
}

fn make_extrusion(
    p: &Profile,
    height: f64,
    scale: Option<f64>,
) -> Result<(Vec<solids::Tri>, Vec<solids::Seg>), String> {
    if let Some(s) = scale.filter(|s| (s - 1.0).abs() > 1e-12) {
        let top = solids::scaled_outline(&p.points, s);
        return Ok((solids::loft_mesh(&p.points, &top, height)?, Vec::new()));
    }
    let tris = solids::extrude_mesh(&p.points, height)?;
    let lines = if p.round && p.points.len() >= 4 {
        let n = p.points.len();
        (0..4)
            .filter_map(|q| p.points.get(q * n / 4))
            .map(|pt| [[pt[0], pt[1], 0.0], [pt[0], pt[1], height]])
            .collect()
    } else {
        Vec::new()
    };
    Ok((tris, lines))
}

fn make_revolution(
    p: &Profile,
    start: [f64; 2],
    end: [f64; 2],
) -> Result<(Vec<solids::Tri>, Vec<solids::Seg>), String> {
    let (dx, dy) = (end[0] - start[0], end[1] - start[1]);
    let len = dx.hypot(dy);
    let u = [dx / len, dy / len];
    // The side of the axis the outline lies on gives the radial direction: p = u turned left,
    // or right when the outline is on the right.
    let rel: Vec<[f64; 2]> = p
        .points
        .iter()
        .map(|q| {
            let (x, y) = (q[0] - start[0], q[1] - start[1]);
            [x * u[0] + y * u[1], -x * u[1] + y * u[0]]
        })
        .collect();
    let side = if rel.iter().map(|q| q[1]).sum::<f64>() >= 0.0 {
        1.0
    } else {
        -1.0
    };
    let profile: Vec<[f64; 2]> = rel.iter().map(|q| [q[0], q[1] * side]).collect();
    let local = solids::revolve_mesh(&profile, SEGMENTS)?;
    // Local frame: X along the axis, Y radial in the plan (towards the outline), Z up. Mirrored
    // when the outline is on the right, to keep the frame right-handed.
    let pdir = [-u[1] * side, u[0] * side];
    let map = |q: [f64; 3]| {
        [
            start[0] + q[0] * u[0] + q[1] * pdir[0],
            start[1] + q[0] * u[1] + q[1] * pdir[1],
            q[2],
        ]
    };
    let mut tris: Vec<solids::Tri> = local
        .iter()
        .map(|t| [map(t[0]), map(t[1]), map(t[2])])
        .collect();
    if side < 0.0 {
        // A mirror turns the surface inside out.
        for t in &mut tris {
            t.swap(1, 2);
        }
    }
    Ok((tris, Vec::new()))
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic
)]
mod tests {
    use super::*;

    fn solids_in(app: &App) -> Vec<SolidMesh> {
        app.entities()
            .into_iter()
            .filter_map(|(_, e)| match e {
                Entity::Solid3(s) => Some(s),
                _ => None,
            })
            .collect()
    }

    fn outlines(app: &App) -> Vec<Handle> {
        app.entities()
            .into_iter()
            .filter(|(_, e)| !matches!(e, Entity::Solid3(_)))
            .map(|(h, _)| h)
            .collect()
    }

    #[test]
    fn extrude_a_rectangle_and_a_circle() {
        let mut app = App::new();
        for l in ["RECTANG", "0,0", "4,3", "CIRCLE", "10,0", "2"] {
            app.submit(l);
        }
        let all = outlines(&app);
        assert_eq!(
            all.len(),
            5,
            "a rectangle is four lines, plus the circle: {:?}",
            app.log
        );
        app.set_selected(all);
        app.submit("EXTRUDE");
        assert!(app.prompt.contains("height"), "{}", app.prompt);
        app.submit("5");
        let s = solids_in(&app);
        assert_eq!(s.len(), 2, "{:?}", app.log);
        assert!(outlines(&app).is_empty(), "the outlines became solids");
        let mut v: Vec<f64> = s.iter().map(SolidMesh::volume).collect();
        v.sort_by(f64::total_cmp);
        assert!(
            (v[1] - 4.0 * 3.0 * 5.0).abs() < 1e-9 || (v[0] - 60.0).abs() < 1e-9,
            "{v:?}"
        );
        let circle = v.iter().find(|x| (**x - 60.0).abs() > 1e-6).unwrap();
        assert!((circle - solids::cylinder_volume(2.0, 5.0)).abs() / circle < 0.01);
        // One undo brings the outlines back.
        app.submit("UNDO");
        assert_eq!(solids_in(&app).len(), 0);
        assert_eq!(outlines(&app).len(), 5);
    }

    #[test]
    fn revolve_a_rectangle_about_an_axis_beside_it() {
        let mut app = App::new();
        // A 1 x 2 rectangle from x = 3 to 4, y = 0 to 2, turned about the Y axis: a washer.
        for l in ["RECTANG", "3,0", "4,2"] {
            app.submit(l);
        }
        app.set_selected(outlines(&app));
        app.submit("REVOLVE");
        app.submit("0,0");
        app.submit("0,1");
        let s = solids_in(&app);
        assert_eq!(s.len(), 1, "{:?}", app.log);
        let pappus = TAU * 3.5 * 2.0;
        assert!(
            (s[0].volume() - pappus).abs() / pappus < 0.01,
            "{} vs {pappus}",
            s[0].volume()
        );
        // The washer is centred on the Y axis: its box spans x from -4 to 4.
        let (lo, hi) = s[0].bounds().unwrap();
        assert!(
            (lo[0] + 4.0).abs() < 0.05 && (hi[0] - 4.0).abs() < 0.05,
            "{lo:?} {hi:?}"
        );
        assert!((lo[1] - 0.0).abs() < 1e-9 && (hi[1] - 2.0).abs() < 1e-9);
    }

    #[test]
    fn the_outline_on_the_right_of_the_axis_gives_the_same_solid() {
        let volume = |a: &str, b: &str| {
            let mut app = App::new();
            for l in ["RECTANG", "3,0", "4,2"] {
                app.submit(l);
            }
            app.set_selected(outlines(&app));
            for l in ["REVOLVE", a, b] {
                app.submit(l);
            }
            solids_in(&app)[0].volume()
        };
        let up = volume("0,0", "0,1");
        let down = volume("0,1", "0,0");
        assert!((up - down).abs() < 1e-6, "{up} {down}");
        assert!(up > 0.0);
    }

    #[test]
    fn refused_outlines_change_nothing() {
        let mut app = App::new();
        // A bow tie made as a closed polyline crosses itself.
        for l in ["PLINE", "0,0", "2,2", "2,0", "0,2", "C"] {
            app.submit(l);
        }
        let before = outlines(&app);
        assert_eq!(before.len(), 1, "{:?}", app.log);
        app.set_selected(before.clone());
        app.submit("EXTRUDE");
        app.submit("1");
        assert!(
            app.log.iter().any(|l| l.contains("EXTRUDE failed")),
            "{:?}",
            app.log
        );
        assert_eq!(outlines(&app), before);
        assert!(solids_in(&app).is_empty());
        // A rectangle across the axis cannot be revolved.
        let mut app = App::new();
        for l in ["RECTANG", "-1,0", "1,2"] {
            app.submit(l);
        }
        app.set_selected(outlines(&app));
        for l in ["REVOLVE", "0,0", "0,1"] {
            app.submit(l);
        }
        assert!(
            app.log.iter().any(|l| l.contains("crosses the axis")),
            "{:?}",
            app.log
        );
        assert!(solids_in(&app).is_empty());
    }

    #[test]
    fn nothing_selected_asks_and_a_line_is_not_an_outline() {
        let mut app = App::new();
        for l in ["LINE", "0,0", "1,1", ""] {
            app.submit(l);
        }
        app.submit("EXTRUDE");
        assert!(app.prompt.contains("Select objects"));
        app.set_selected(outlines(&app));
        app.submit("");
        assert!(
            app.log.iter().any(|l| l.contains("No closed outlines")),
            "{:?}",
            app.log
        );
    }

    #[test]
    fn extrude_with_a_top_scale_tapers() {
        let mut app = App::new();
        for l in ["RECTANG", "0,0", "2,2"] {
            app.submit(l);
        }
        let all = outlines(&app);
        app.set_selected(all);
        app.submit("EXTRUDE");
        app.submit("3 0.5");
        let s = solids_in(&app);
        assert_eq!(s.len(), 1, "{:?}", app.log);
        // h/3 (A1 + A2 + sqrt(A1 A2)) with A1 = 4, A2 = 1
        assert!((s[0].volume() - 7.0).abs() < 1e-9, "{}", s[0].volume());
        app.submit("UNDO");
        app.set_selected(outlines(&app));
        app.submit("EXTRUDE");
        app.submit("3 -1");
        assert!(app.log.iter().any(|l| l.contains("positive top scale")));
        assert!(solids_in(&app).is_empty());
    }

    #[test]
    fn loft_joins_two_outlines() {
        let mut app = App::new();
        for l in ["RECTANG", "0,0", "4,4", "CIRCLE", "20,2", "1"] {
            app.submit(l);
        }
        let all = outlines(&app);
        assert_eq!(all.len(), 5, "{:?}", app.log);
        app.set_selected(all);
        app.submit("LOFT");
        // Four lines make one outline and the circle another.
        app.submit("6");
        let s = solids_in(&app);
        assert_eq!(s.len(), 1, "{:?}", app.log);
        let v = s[0].volume();
        let (lo, hi) = (std::f64::consts::PI * 6.0, 16.0 * 6.0);
        assert!(v > lo && v < hi, "{v}");
        app.submit("UNDO");
        assert!(solids_in(&app).is_empty());
        assert_eq!(outlines(&app).len(), 5);
    }

    #[test]
    fn loft_needs_two_outlines() {
        let mut app = App::new();
        for l in ["CIRCLE", "0,0", "1"] {
            app.submit(l);
        }
        app.set_selected(outlines(&app));
        app.submit("LOFT");
        assert!(
            app.log.iter().any(|l| l.contains("exactly two")),
            "{:?}",
            app.log
        );
        assert!(solids_in(&app).is_empty());
    }

    fn handle_of(app: &App, pick: impl Fn(&Entity) -> bool) -> Handle {
        app.entities()
            .into_iter()
            .find(|(_, e)| pick(e))
            .map(|(h, _)| h)
            .expect("entity")
    }

    #[test]
    fn sweep_a_circle_along_a_line() {
        let mut app = App::new();
        for l in ["CIRCLE", "0,0", "1", "LINE", "20,0", "20,10", ""] {
            app.submit(l);
        }
        let circle = handle_of(&app, |e| matches!(e, Entity::Circle(_)));
        let line = handle_of(&app, |e| matches!(e, Entity::Line(_)));
        app.set_selected(vec![circle]);
        app.submit("SWEEP");
        assert!(app.prompt.contains("path"), "{}", app.prompt);
        app.set_selected(vec![line]);
        app.submit("");
        let s = solids_in(&app);
        assert_eq!(s.len(), 1, "{:?}", app.log);
        let want = solids::cylinder_volume(1.0, 10.0);
        assert!(
            (s[0].volume() - want).abs() / want < 0.01,
            "{}",
            s[0].volume()
        );
        // The path stays; undo brings the outline back.
        assert_eq!(outlines(&app).len(), 1);
        app.submit("UNDO");
        assert!(solids_in(&app).is_empty());
        assert_eq!(outlines(&app).len(), 2);
    }

    #[test]
    fn sweep_refuses_a_bad_path_and_asks_again() {
        let mut app = App::new();
        for l in ["CIRCLE", "0,0", "1", "CIRCLE", "9,0", "1"] {
            app.submit(l);
        }
        let all = outlines(&app);
        app.set_selected(vec![all[0]]);
        app.submit("SWEEP");
        // Two objects at once: not one path.
        app.set_selected(all.clone());
        app.submit("");
        assert!(
            app.log.iter().any(|l| l.contains("exactly one")),
            "{:?}",
            app.log
        );
        assert!(solids_in(&app).is_empty());
        // Selecting the outline itself is refused too.
        app.set_selected(vec![all[0]]);
        app.submit("");
        assert!(
            app.log.iter().any(|l| l.contains("cannot be the outline")),
            "{:?}",
            app.log
        );
    }
}
