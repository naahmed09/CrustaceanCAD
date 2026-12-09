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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Union,
    Subtract,
    Intersect,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Union => "UNION",
            Kind::Subtract => "SUBTRACT",
            Kind::Intersect => "INTERSECT",
        }
    }
}

type Tris = Vec<[[f64; 3]; 3]>;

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
            _ => Kind::Intersect,
        };
        let op = Op { kind, base: None };
        if self.solids_of(&self.selected_handles()).is_empty() {
            self.prompt = if kind == Kind::Subtract {
                "Select solids to subtract from:".to_string()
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
        let result = match (&op.kind, &op.base) {
            (Kind::Subtract, Some(base)) => self.do_subtract(base, &chosen),
            (Kind::Union, _) => self.do_fold(&chosen, BoolOp::Union),
            _ => self.do_fold(&chosen, BoolOp::Intersect),
        };
        match result {
            Ok((erased, mesh)) => {
                self.replace_solids(&erased, mesh);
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
    fn replace_solids(&mut self, erased: &[Handle], triangles: Tris) {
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
        let kind = ObjectKind::Entity {
            geometry: Entity::Solid3(SolidMesh::new("SOLID", triangles)),
            layer,
            extra: Vec::new(),
        };
        if txn.add(&mut doc.db, kind, None).is_err() {
            txn.abort(&mut doc.db);
            return;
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
        make(
            &mut app,
            &["TORUS", "0,0", "5", "1", "BOX", "0,0", "1,1", "1"],
        );
        let all: Vec<Handle> = solids(&app).iter().map(|(h, _)| *h).collect();
        app.set_selected(all);
        app.submit("UNION");
        assert_eq!(solids(&app).len(), 2, "both solids are still there");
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
}
