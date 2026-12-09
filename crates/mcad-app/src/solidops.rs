//! UNION, SUBTRACT and INTERSECT on solids (3D.9).
//!
//! The commands use the selection like ERASE does: select the solids, then Enter. SUBTRACT asks
//! twice: the solids to subtract from, then the solids to take away. Each command is one undo
//! step: the originals are erased and one new solid is added on the first solid's layer. When
//! the kernel cannot do the operation, nothing changes and the log says why.
//!
//! Limits: see `mcad_brep::solids::mesh_boolean` (each solid must be a single closed piece
//! without a hole through it, so a torus is refused), and the solids are faceted meshes.

use mcad_brep::solids::{BoolOp, mesh_boolean};
use mcad_db::txn::Transaction;
use mcad_db::{Entity, Handle, ObjectKind, SolidMesh};

use crate::{App, Pending};

/// Which command, and how far along it is.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Op {
    kind: Kind,
    /// SUBTRACT: the solids chosen to subtract from, once the first Enter was pressed.
    base: Option<Vec<Handle>>,
    /// CHAMFEREDGE and FILLETEDGE: the size, once typed.
    size: Option<f64>,
    /// CHAMFEREDGE and FILLETEDGE: the first end of the edge, once given (world coordinates).
    first: Option<[f64; 3]>,
    /// PRESSPULL: the solid and triangle of the face that was clicked.
    face: Option<(Handle, usize)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Union,
    Subtract,
    Intersect,
    Slice,
    Chamfer,
    Fillet,
    PressPull,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Union => "UNION",
            Kind::Subtract => "SUBTRACT",
            Kind::Intersect => "INTERSECT",
            Kind::Slice => "SLICE",
            Kind::Chamfer => "CHAMFEREDGE",
            Kind::Fillet => "FILLETEDGE",
            Kind::PressPull => "PRESSPULL",
        }
    }
}

type Tris = Vec<[[f64; 3]; 3]>;

/// The parts of `tris` on each side of the plane `coord[axis] = at`; a side with nothing is
/// left out, so a plane that misses the solid gives an empty list.
fn slice_mesh(tris: &[[[f64; 3]; 3]], axis: usize, at: f64) -> Result<Vec<Tris>, String> {
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for t in tris {
        for p in t {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
    }
    if axis > 2 || at <= lo[axis] || at >= hi[axis] {
        return Ok(Vec::new());
    }
    let span = (0..3)
        .map(|k| hi[k] - lo[k])
        .fold(0.0_f64, f64::max)
        .max(1.0);
    let pad = span;
    let mut out = Vec::new();
    for upper in [false, true] {
        // A box covering one side of the plane, larger than the solid in the other axes.
        let mut size = [0.0; 3];
        let mut origin = [0.0; 3];
        for k in 0..3 {
            if k == axis {
                size[k] = pad;
                origin[k] = if upper { at } else { at - pad };
            } else {
                size[k] = hi[k] - lo[k] + 2.0 * pad;
                origin[k] = lo[k] - pad;
            }
        }
        let b =
            mcad_brep::solids::box_mesh(size[0], size[1], size[2]).map_err(|e| e.to_string())?;
        let b = mcad_brep::solids::translate(&b, origin);
        let part = mesh_boolean(tris, &b, BoolOp::Intersect)?;
        if !part.is_empty() {
            out.push(part);
        }
    }
    Ok(out)
}

impl Op {
    /// True once the command has its solids and waits for typed answers (SLICE's plane, the
    /// size and the edge ends of CHAMFEREDGE and FILLETEDGE).
    pub(crate) fn is_slicing(&self) -> bool {
        match self.kind {
            Kind::Slice | Kind::Chamfer | Kind::Fillet => self.base.is_some(),
            Kind::PressPull => self.face.is_some(),
            _ => false,
        }
    }

    /// True while PRESSPULL waits for a click on a face.
    pub(crate) fn wants_face(&self) -> bool {
        self.kind == Kind::PressPull && self.face.is_none()
    }

    /// True when the next answer is an edge end, so a click in the view can give it.
    pub(crate) fn wants_point(&self) -> bool {
        matches!(self.kind, Kind::Chamfer | Kind::Fillet) && self.size.is_some()
    }
}

impl App {
    /// The solids among `handles`, with their triangles, in order.
    fn solids_of(&self, handles: &[Handle]) -> Vec<(Handle, Tris)> {
        let Some(doc) = self.session.document() else {
            return Vec::new();
        };
        handles
            .iter()
            .filter_map(|h| match &doc.db.get(*h)?.kind {
                ObjectKind::Entity {
                    geometry: Entity::Solid3(s),
                    ..
                } => Some((*h, s.triangles.as_ref().clone())),
                _ => None,
            })
            .collect()
    }

    /// Starts UNION, SUBTRACT or INTERSECT. Solids that are already selected are used at once
    /// for UNION and INTERSECT, and are the first set for SUBTRACT.
    pub(crate) fn start_solid_op(&mut self, name: &str) {
        let kind = match name {
            "UNION" => Kind::Union,
            "SUBTRACT" => Kind::Subtract,
            "SLICE" => Kind::Slice,
            "CHAMFEREDGE" => Kind::Chamfer,
            "FILLETEDGE" => Kind::Fillet,
            "PRESSPULL" => Kind::PressPull,
            _ => Kind::Intersect,
        };
        let op = Op {
            kind,
            base: None,
            size: None,
            first: None,
            face: None,
        };
        if kind == Kind::PressPull {
            if self.view3.is_none() {
                self.enter_3d("SE");
            }
            self.prompt = "Click a flat face of a solid:".to_string();
            self.pending = Some(Pending::Solid(op));
            return;
        }
        if self.solids_of(&self.selected_handles()).is_empty() {
            self.prompt = if kind == Kind::Subtract {
                "Select solids to subtract from:".to_string()
            } else if kind == Kind::Slice {
                "Select solids to slice:".to_string()
            } else if matches!(kind, Kind::Chamfer | Kind::Fillet) {
                "Select the solid to blend:".to_string()
            } else {
                "Select solids:".to_string()
            };
            self.pending = Some(Pending::Solid(op));
        } else {
            self.solid_op_enter(op);
        }
    }

    /// Enter was pressed: take the selection for the current step.
    pub(crate) fn solid_op_enter(&mut self, mut op: Op) {
        let chosen: Vec<Handle> = self
            .solids_of(&self.selected_handles())
            .into_iter()
            .map(|(h, _)| h)
            .collect();
        self.set_selected(Vec::new());
        self.prompt.clear();
        if chosen.is_empty() {
            self.log.push("No solids selected.".to_string());
            return;
        }
        if op.kind == Kind::Subtract && op.base.is_none() {
            self.log.push(format!("{} found", chosen.len()));
            op.base = Some(chosen);
            self.prompt = "Select solids to subtract:".to_string();
            self.pending = Some(Pending::Solid(op));
            return;
        }
        if matches!(op.kind, Kind::Chamfer | Kind::Fillet) {
            if chosen.len() != 1 {
                self.log.push("Select exactly one solid.".to_string());
                self.pending = Some(Pending::Solid(op));
                self.prompt = "Select the solid to blend:".to_string();
                return;
            }
            op.base = Some(chosen);
            self.prompt = if op.kind == Kind::Chamfer {
                "Specify chamfer distance:".to_string()
            } else {
                "Specify fillet radius:".to_string()
            };
            self.pending = Some(Pending::Solid(op));
            return;
        }
        if op.kind == Kind::Slice {
            self.log.push(format!("{} found", chosen.len()));
            op.base = Some(chosen);
            self.prompt = "Slice plane, an axis and where it cuts (X 2, Y 0, Z 1.5):".to_string();
            self.pending = Some(Pending::Solid(op));
            return;
        }
        let result = match (&op.kind, &op.base) {
            (Kind::Subtract, Some(base)) => self.do_subtract(base, &chosen),
            (Kind::Union, _) => self.do_fold(&chosen, BoolOp::Union),
            _ => self.do_fold(&chosen, BoolOp::Intersect),
        };
        match result {
            Ok((erased, mesh)) => {
                self.replace_solids(&erased, vec![mesh]);
                self.log.push(format!("{}: done.", op.kind.name()));
            }
            Err(msg) => self.log.push(format!(
                "{} failed: {msg}. The drawing is unchanged.",
                op.kind.name()
            )),
        }
    }

    /// SLICE: the plane was typed. Each chosen solid is replaced by its two halves (a half that
    /// is empty is dropped), as one undo step.
    pub(crate) fn slice_input(&mut self, op: Op, text: &str) {
        if op.kind == Kind::PressPull {
            self.press_input(op, text);
            return;
        }
        if op.kind != Kind::Slice {
            self.blend_input(op, text);
            return;
        }
        let parts: Vec<&str> = text.split_whitespace().collect();
        let plane = match parts.as_slice() {
            [a, d] => d
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .and_then(|d| match a.to_ascii_uppercase().as_str() {
                    "X" => Some((0, d)),
                    "Y" => Some((1, d)),
                    "Z" => Some((2, d)),
                    _ => None,
                }),
            _ => None,
        };
        let Some((axis, at)) = plane else {
            self.log
                .push("Type an axis and a position, like Z 2.".to_string());
            self.prompt = "Slice plane, an axis and where it cuts (X 2, Y 0, Z 1.5):".to_string();
            self.pending = Some(Pending::Solid(op));
            return;
        };
        self.prompt.clear();
        let base = op.base.clone().unwrap_or_default();
        let mut results: Vec<Tris> = Vec::new();
        let mut erased = Vec::new();
        for (h, t) in self.solids_of(&base) {
            match slice_mesh(&t, axis, at) {
                Ok(parts) if !parts.is_empty() => {
                    erased.push(h);
                    results.extend(parts);
                }
                Ok(_) => self
                    .log
                    .push("The plane does not cut the solid.".to_string()),
                Err(msg) => {
                    self.log
                        .push(format!("SLICE failed: {msg}. The drawing is unchanged."));
                    return;
                }
            }
        }
        if erased.is_empty() {
            return;
        }
        let n = results.len();
        self.replace_solids(&erased, results);
        self.log.push(format!("SLICE: {n} solids."));
    }

    /// PRESSPULL: a face was clicked (the solid and one of its triangles).
    pub(crate) fn presspull_face(&mut self, solid: Handle, triangle: usize) {
        let Some(Pending::Solid(mut op)) = self.pending.take() else {
            return;
        };
        op.face = Some((solid, triangle));
        self.prompt = "Specify the distance (negative pushes the face in):".to_string();
        self.pending = Some(Pending::Solid(op));
    }

    /// PRESSPULL: the distance was typed.
    fn press_input(&mut self, op: Op, text: &str) {
        let Some(d) = text
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v != 0.0)
        else {
            self.log.push("Enter a non-zero number.".to_string());
            self.pending = Some(Pending::Solid(op));
            return;
        };
        self.prompt.clear();
        let Some((h, tri)) = op.face else { return };
        let Some((_, tris)) = self.solids_of(&[h]).into_iter().next() else {
            self.log.push("The solid is gone.".to_string());
            return;
        };
        match mcad_brep::solids::press_pull(&tris, tri, d) {
            Ok(mesh) => {
                self.replace_solids(&[h], vec![mesh]);
                self.log.push("PRESSPULL: done.".to_string());
            }
            Err(msg) => self.log.push(format!(
                "PRESSPULL failed: {msg}. The drawing is unchanged."
            )),
        }
    }

    /// CHAMFEREDGE and FILLETEDGE: the size, then the two ends of the edge (points in the UCS,
    /// typed or clicked on a snap), then the blend is made.
    fn blend_input(&mut self, mut op: Op, text: &str) {
        let again = |app: &mut App, op: Op, msg: &str, prompt: &str| {
            app.log.push(msg.to_string());
            app.prompt = prompt.to_string();
            app.pending = Some(Pending::Solid(op));
        };
        if op.size.is_none() {
            match text
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && *v > 0.0)
            {
                Some(v) => {
                    op.size = Some(v);
                    self.prompt =
                        "Specify the first end of the edge (click a corner or type x,y,z):"
                            .to_string();
                    self.pending = Some(Pending::Solid(op));
                }
                None => again(self, op, "Enter a positive number.", "Specify size:"),
            }
            return;
        }
        let Some(local) = mcad_cmd::solidcmd::parse_point3(text, None) else {
            again(
                self,
                op,
                "Enter a point as x,y,z.",
                "Specify an end of the edge:",
            );
            return;
        };
        let world = self.ucs.to_world(local);
        let Some(first) = op.first else {
            op.first = Some(world);
            self.prompt = "Specify the other end of the edge:".to_string();
            self.pending = Some(Pending::Solid(op));
            return;
        };
        self.prompt.clear();
        let size = op.size.unwrap_or(1.0);
        let blend = if op.kind == Kind::Chamfer {
            mcad_brep::solids::EdgeBlend::Chamfer(size)
        } else {
            mcad_brep::solids::EdgeBlend::Fillet(size)
        };
        let base = op.base.clone().unwrap_or_default();
        let Some((h, tris)) = self.solids_of(&base).into_iter().next() else {
            self.log.push("The solid is gone.".to_string());
            return;
        };
        match mcad_brep::solids::blend_edge(&tris, first, world, blend) {
            Ok(mesh) => {
                self.replace_solids(&[h], vec![mesh]);
                self.log.push(format!("{}: done.", op.kind.name()));
            }
            Err(msg) => self.log.push(format!(
                "{} failed: {msg}. The drawing is unchanged.",
                op.kind.name()
            )),
        }
    }

    /// Combines all `handles` with one operation, in order.
    fn do_fold(&self, handles: &[Handle], op: BoolOp) -> Result<(Vec<Handle>, Tris), String> {
        let solids = self.solids_of(handles);
        let [(_, first), rest @ ..] = solids.as_slice() else {
            return Err("select at least two solids".to_string());
        };
        if rest.is_empty() {
            return Err("select at least two solids".to_string());
        }
        let mut acc = first.clone();
        for (_, t) in rest {
            acc = mesh_boolean(&acc, t, op)?;
        }
        Ok((solids.iter().map(|(h, _)| *h).collect(), acc))
    }

    fn do_subtract(&self, base: &[Handle], away: &[Handle]) -> Result<(Vec<Handle>, Tris), String> {
        let (mut erased, mut acc) = self.do_fold_or_single(base)?;
        for (h, t) in self.solids_of(away) {
            if erased.contains(&h) {
                return Err("a solid cannot be subtracted from itself".to_string());
            }
            acc = mesh_boolean(&acc, &t, BoolOp::Subtract)?;
            erased.push(h);
        }
        if acc.is_empty() {
            return Err("nothing is left of the solid".to_string());
        }
        Ok((erased, acc))
    }

    /// The union of `handles`, or the one solid when there is only one.
    fn do_fold_or_single(&self, handles: &[Handle]) -> Result<(Vec<Handle>, Tris), String> {
        match self.solids_of(handles).as_slice() {
            [(h, t)] => Ok((vec![*h], t.clone())),
            _ => self.do_fold(handles, BoolOp::Union),
        }
    }

    /// Erases `erased` and adds the result, as one undo step.
    fn replace_solids(&mut self, erased: &[Handle], results: Vec<Tris>) {
        let Some(doc) = self.session.document_mut() else {
            return;
        };
        let layer = erased
            .first()
            .and_then(|h| doc.db.get(*h))
            .and_then(|r| match &r.kind {
                ObjectKind::Entity { layer, .. } => Some(layer.clone()),
                _ => None,
            })
            .unwrap_or_else(|| doc.current_layer.clone());
        let mut txn = Transaction::new();
        for h in erased {
            if txn.erase(&mut doc.db, *h).is_err() {
                txn.abort(&mut doc.db);
                return;
            }
        }
        for triangles in results {
            let kind = ObjectKind::Entity {
                geometry: Entity::Solid3(SolidMesh::new("SOLID", triangles)),
                layer: layer.clone(),
                extra: Vec::new(),
            };
            if txn.add(&mut doc.db, kind, None).is_err() {
                txn.abort(&mut doc.db);
                return;
            }
        }
        txn.commit(&mut doc.history);
        doc.record_db_change();
        self.after_change();
    }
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

    fn solids(app: &App) -> Vec<(Handle, SolidMesh)> {
        app.entities()
            .into_iter()
            .filter_map(|(h, e)| match e {
                Entity::Solid3(s) => Some((h, s)),
                _ => None,
            })
            .collect()
    }

    fn make(app: &mut App, lines: &[&str]) {
        for l in lines {
            app.submit(l);
        }
    }

    #[test]
    fn union_and_intersect_of_two_boxes() {
        let mut app = App::new();
        make(
            &mut app,
            &["BOX", "0,0", "2,2", "2", "BOX", "1,1,1", "3,3", "2"],
        );
        let all: Vec<Handle> = solids(&app).iter().map(|(h, _)| *h).collect();
        app.set_selected(all.clone());
        app.submit("UNION");
        let s = solids(&app);
        assert_eq!(s.len(), 1);
        assert!((s[0].1.volume() - 15.0).abs() < 1e-6, "{}", s[0].1.volume());
        // One undo step brings both boxes back.
        app.submit("UNDO");
        assert_eq!(solids(&app).len(), 2);
        let all: Vec<Handle> = solids(&app).iter().map(|(h, _)| *h).collect();
        app.set_selected(all);
        app.submit("INTERSECT");
        let s = solids(&app);
        assert_eq!(s.len(), 1);
        assert!((s[0].1.volume() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn subtract_asks_twice_and_leaves_a_blind_hole() {
        let mut app = App::new();
        make(
            &mut app,
            &["BOX", "0,0", "10,10", "4", "CYLINDER", "5,5,2", "2", "6"],
        );
        let all = solids(&app);
        let (boxh, cylh) = (all[0].0, all[1].0);
        app.submit("SUBTRACT");
        assert!(app.prompt.contains("subtract from"));
        app.set_selected(vec![boxh]);
        app.submit("");
        assert!(app.prompt.contains("to subtract"), "{}", app.prompt);
        app.set_selected(vec![cylh]);
        app.submit("");
        let s = solids(&app);
        assert_eq!(s.len(), 1, "{:?}", app.log.last());
        let cyl_area =
            mcad_brep::solids::volume(&mcad_brep::solids::cylinder_mesh(2.0, 1.0, 48).unwrap());
        let expected = 400.0 - cyl_area * 2.0;
        assert!(
            (s[0].1.volume() - expected).abs() < 1e-6 * expected,
            "{} vs {expected}",
            s[0].1.volume()
        );
    }

    #[test]
    fn a_failed_operation_changes_nothing_and_says_why() {
        let mut app = App::new();
        make(&mut app, &["BOX", "0,0", "1,1", "1"]);
        let all: Vec<Handle> = solids(&app).iter().map(|(h, _)| *h).collect();
        app.set_selected(all);
        app.submit("UNION");
        assert_eq!(solids(&app).len(), 1, "the solid is still there");
        assert!(
            app.log.iter().any(|l| l.contains("UNION failed")),
            "{:?}",
            app.log
        );
    }

    #[test]
    fn selecting_by_pick_then_enter_and_too_few_solids() {
        let mut app = App::new();
        make(&mut app, &["BOX", "0,0", "1,1", "1"]);
        app.submit("UNION");
        assert!(app.prompt.contains("Select solids"));
        let h = solids(&app)[0].0;
        app.set_selected(vec![h]);
        app.submit("");
        assert!(
            app.log.iter().any(|l| l.contains("at least two")),
            "{:?}",
            app.log
        );
        assert_eq!(solids(&app).len(), 1);
    }

    #[test]
    fn massprop_reports_a_box() {
        let mut app = App::new();
        make(&mut app, &["BOX", "0,0", "2,2", "2", "MASSPROP"]);
        let log = app.log.join("\n");
        assert!(log.contains("Volume: 8.0000"), "{log}");
        assert!(
            log.contains("Centroid: X=1.0000  Y=1.0000  Z=1.0000"),
            "{log}"
        );
        assert!(log.contains("Ixx=5.3333"), "{log}");
    }

    #[test]
    fn slice_cuts_a_box_in_two() {
        let mut app = App::new();
        make(&mut app, &["BOX", "0,0", "2,2", "4", "SLICE"]);
        // nothing selected: select it first
        let h = solids(&app)[0].0;
        app.set_selected(vec![h]);
        make(&mut app, &[""]);
        make(&mut app, &["Z 1"]);
        let s = solids(&app);
        assert_eq!(s.len(), 2, "{:?}", app.log);
        let mut v: Vec<f64> = s.iter().map(|(_, m)| m.volume()).collect();
        v.sort_by(f64::total_cmp);
        assert!(
            (v[0] - 4.0).abs() < 1e-6 && (v[1] - 12.0).abs() < 1e-6,
            "{v:?}"
        );
        app.submit("U");
        assert_eq!(solids(&app).len(), 1);
    }

    #[test]
    fn slice_that_misses_changes_nothing() {
        let mut app = App::new();
        make(&mut app, &["BOX", "0,0", "2,2", "4"]);
        let h = solids(&app)[0].0;
        app.set_selected(vec![h]);
        make(&mut app, &["SLICE", "Z 9"]);
        assert_eq!(solids(&app).len(), 1);
    }

    #[test]
    fn elevation_lifts_clicked_solids() {
        let mut app = App::new();
        make(&mut app, &["ELEV 3", "BOX"]);
        app.click_world([0.0, 0.0]);
        app.click_world([2.0, 2.0]);
        make(&mut app, &["1"]);
        let s = solids(&app);
        assert_eq!(s.len(), 1, "{:?}", app.log);
        let (lo, hi) = s[0].1.bounds().unwrap();
        assert!(
            (lo[2] - 3.0).abs() < 1e-9 && (hi[2] - 4.0).abs() < 1e-9,
            "{lo:?} {hi:?}"
        );
        make(&mut app, &["ELEV x"]);
        assert!((app.elevation - 3.0).abs() < 1e-12);
    }

    #[test]
    fn snaps_find_box_corners_in_3d() {
        let mut app = App::new();
        make(&mut app, &["BOX", "0,0", "4,4", "4", "3DORBIT"]);
        let v = app.view3.expect("3d");
        let (w, h) = (800.0, 600.0);
        let s = v.camera().project([4.0, 4.0, 4.0], w, h).expect("visible");
        let hit = app.snap3(&v, s.x + 3.0, s.y - 2.0, w, h).expect("snap");
        assert_eq!(hit.1, "Endpoint");
        assert!(
            (hit.0[2] - 4.0).abs() < 1e-9 && (hit.0[0] - 4.0).abs() < 1e-9,
            "{hit:?}"
        );
        // Far from any edge point: nothing.
        assert!(app.snap3(&v, 5.0, 5.0, w, h).is_none());
        app.shell.cad.osnap = false;
        assert!(app.snap3(&v, s.x, s.y, w, h).is_none());
    }

    #[test]
    fn solids_are_built_in_the_ucs() {
        let mut app = App::new();
        make(&mut app, &["UCS X 90", "BOX", "0,0", "2,2", "3"]);
        let s = solids(&app);
        assert_eq!(s.len(), 1, "{:?}", app.log);
        let (lo, hi) = s[0].1.bounds().unwrap();
        let want_lo = [0.0, -3.0, 0.0];
        let want_hi = [2.0, 0.0, 2.0];
        for k in 0..3 {
            assert!((lo[k] - want_lo[k]).abs() < 1e-9, "{lo:?}");
            assert!((hi[k] - want_hi[k]).abs() < 1e-9, "{hi:?}");
        }
        assert!((s[0].1.volume() - 12.0).abs() < 1e-9);
        make(&mut app, &["UCS WORLD", "BOX", "0,0", "1,1", "1"]);
        assert_eq!(solids(&app).len(), 2);
        let m = solids(&app)
            .iter()
            .map(|(_, m)| m.volume())
            .fold(f64::MAX, f64::min);
        assert!((m - 1.0).abs() < 1e-9);
    }

    #[test]
    fn ucs_errors_are_logged() {
        let mut app = App::new();
        make(&mut app, &["UCS 3POINT 0,0,0 1,0,0 2,0,0"]);
        assert!(app.ucs.is_world());
        assert!(
            app.log.iter().any(|l| l.contains("in a line")),
            "{:?}",
            app.log
        );
    }

    #[test]
    fn chamfer_and_fillet_an_edge() {
        let mut app = App::new();
        make(&mut app, &["BOX", "0,0", "10,10", "10"]);
        let h = solids(&app)[0].0;
        app.set_selected(vec![h]);
        make(&mut app, &["CHAMFEREDGE", "2", "0,0,0", "0,0,10"]);
        let v = solids(&app)[0].1.volume();
        assert!((v - 980.0).abs() < 1e-6, "{v} {:?}", app.log);
        // Undo restores the box.
        app.submit("U");
        assert!((solids(&app)[0].1.volume() - 1000.0).abs() < 1e-6);
        // Clicked ends: the second one on a snap at Z = 10.
        let h = solids(&app)[0].0;
        app.set_selected(vec![h]);
        make(&mut app, &["FILLETEDGE", "2"]);
        app.click_world([10.0, 10.0]);
        app.click_z = Some(10.0);
        app.click_world([10.0, 10.0]);
        let v = solids(&app)[0].1.volume();
        assert!(v < 1000.0 && v > 985.0, "{v} {:?}", app.log);
    }

    #[test]
    fn blend_refusals_leave_the_solid() {
        let mut app = App::new();
        make(&mut app, &["BOX", "0,0", "10,10", "10"]);
        let h = solids(&app)[0].0;
        app.set_selected(vec![h]);
        make(&mut app, &["CHAMFEREDGE", "-1"]);
        assert!(app.log.iter().any(|l| l.contains("positive")));
        make(&mut app, &["50", "0,0,0", "0,0,10"]);
        assert!((solids(&app)[0].1.volume() - 1000.0).abs() < 1e-6);
        assert!(
            app.log.iter().any(|l| l.contains("does not fit")),
            "{:?}",
            app.log
        );
    }

    #[test]
    fn picking_in_3d_finds_faces_and_lines() {
        let mut app = App::new();
        make(
            &mut app,
            &[
                "BOX", "0,0", "4,4", "4", "LINE", "10,0", "10,6", "", "3DORBIT",
            ],
        );
        let v = app.view3.expect("3d");
        let (w, h) = (800.0, 600.0);
        let cam = v.camera();
        let solid = solids(&app)[0].0;
        let line = app
            .entities()
            .into_iter()
            .find(|(_, e)| matches!(e, Entity::Line { .. }))
            .map(|(h, _)| h)
            .expect("line");
        let c = cam.project([2.0, 2.0, 2.0], w, h).expect("visible");
        assert_eq!(app.pick3(&v, c.x, c.y, w, h), Some(solid));
        let m = cam.project([10.0, 3.0, 0.0], w, h).expect("visible");
        assert_eq!(app.pick3(&v, m.x + 3.0, m.y, w, h), Some(line));
        assert_eq!(app.pick3(&v, 2.0, 2.0, w, h), None);
        // A selected solid is the noun for the next command.
        app.set_selected(vec![solid]);
        make(&mut app, &["MASSPROP"]);
        assert!(
            app.log.iter().any(|l| l.contains("Volume: 64.0000")),
            "{:?}",
            app.log
        );
    }

    #[test]
    fn a_torus_can_be_cut_by_a_box() {
        let mut app = App::new();
        make(
            &mut app,
            &["TORUS", "0,0", "5", "1", "BOX", "4,-1", "6,1", "4"],
        );
        // The box stands at x 4..6, y -1..1, from Z = 0 up: it crosses the tube's upper half.
        let all: Vec<Handle> = solids(&app).iter().map(|(h, _)| *h).collect();
        let torus = all[0];
        app.set_selected(vec![torus]);
        make(&mut app, &["SUBTRACT"]);
        let boxh = all[1];
        app.set_selected(vec![boxh]);
        make(&mut app, &[""]);
        let s = solids(&app);
        assert_eq!(s.len(), 1, "{:?}", app.log);
        assert!(s[0].1.volume() < mcad_brep::solids::torus_volume(5.0, 1.0));
    }

    #[test]
    fn presspull_pulls_and_pushes_a_clicked_face() {
        let mut app = App::new();
        make(&mut app, &["BOX", "0,0", "4,4", "2", "PRESSPULL"]);
        assert!(app.view3.is_some(), "PRESSPULL shows the 3D view");
        let v = app.view3.expect("3d");
        let (w, h) = (800.0, 600.0);
        // The top face (Z = 2) seen from the south-east isometric view.
        let c = v.camera().project([2.0, 2.0, 2.0], w, h).expect("visible");
        let (solid, tri) = app.pick_face3(&v, c.x, c.y, w, h).expect("face");
        app.presspull_face(solid, tri);
        assert!(app.prompt.contains("distance"), "{}", app.prompt);
        make(&mut app, &["0"]);
        assert!(app.log.iter().any(|l| l.contains("non-zero")));
        make(&mut app, &["3"]);
        let s = solids(&app);
        assert_eq!(s.len(), 1, "{:?}", app.log);
        assert!(
            (s[0].1.volume() - 4.0 * 4.0 * 5.0).abs() < 1e-6,
            "{}",
            s[0].1.volume()
        );
        app.submit("U");
        assert!((solids(&app)[0].1.volume() - 32.0).abs() < 1e-6);
    }
}
