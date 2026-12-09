//! Drawing on the UCS (UCS data model, step 3).
//!
//! While the UCS is not the world system, the 2D drawing commands work in the UCS's own 2D
//! coordinates, exactly as they do in the plan view (typed points are UCS points; clicks in the
//! 3D view are on the UCS plane). When a command ends, the entities it made are moved onto the
//! UCS plane: a circle, arc, polyline or text gets the plane's normal and elevation (the DXF
//! object coordinate system) with its 2D coordinates turned into that plane's axes, a line
//! becomes a 3D line, and a point a 3D point. The whole command is one undo step.
//!
//! Not done: ellipses, splines, hatches and dimensions are left where the command made them (in
//! the world plane) and the log says so.

use mcad_db::blocks::{Transform2, transform_entity};
use mcad_db::plane::{Plane, set_plane};
use mcad_db::txn::Transaction;
use mcad_db::{Entity, Handle, ObjectKind};
use mcad_geom::{Point2, Point3};

use crate::App;

/// Command bookkeeping for drawing on the UCS.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct UcsRun {
    /// The undo depth and the largest handle when the running command started.
    started: Option<(usize, u64)>,
}

impl App {
    fn max_handle(&self) -> u64 {
        self.session
            .document()
            .and_then(|d| d.db.objects().map(|o| o.handle.0).max())
            .unwrap_or(0)
    }

    fn undo_depth_now(&self) -> usize {
        self.session
            .document()
            .map_or(0, |d| d.history.undo_depth())
    }

    /// Runs `step`, then (when the UCS is not the world system and a command has just ended)
    /// moves what the command made onto the UCS plane, in the same undo step.
    pub(crate) fn with_ucs_drawing(&mut self, step: impl FnOnce(&mut App)) {
        if self.ucs.is_world() {
            self.ucs_run = UcsRun::default();
            step(self);
            return;
        }
        let was_active = self.session.active_command().is_some();
        let before = (self.undo_depth_now(), self.max_handle());
        step(self);
        let active = self.session.active_command().is_some();
        if !was_active && active {
            self.ucs_run.started = Some(before);
        } else if !active {
            let (depth, mark) = self.ucs_run.started.take().unwrap_or(before);
            if self.max_handle() > mark {
                self.place_on_ucs(mark, depth);
            }
        }
    }

    /// Moves the plain 2D entities with handles above `mark` onto the UCS plane, and joins the
    /// undo steps since `depth` into one.
    fn place_on_ucs(&mut self, mark: u64, depth: usize) {
        let ucs = self.ucs;
        let plane = Plane::new(
            ucs.z,
            ucs.origin[0] * ucs.z[0] + ucs.origin[1] * ucs.z[1] + ucs.origin[2] * ucs.z[2],
        );
        let (ax, ay, _) = plane.axes();
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let angle = dot(ay, ucs.x).atan2(dot(ax, ucs.x)).to_degrees();
        let t = Transform2::insert(
            Point2::new(dot(ax, ucs.origin), dot(ay, ucs.origin)),
            1.0,
            1.0,
            angle,
        );
        let mut jobs: Vec<(Handle, ObjectKind)> = Vec::new();
        let mut skipped = 0usize;
        if let Some(doc) = self.session.document() {
            for o in doc.db.objects().filter(|o| o.handle.0 > mark) {
                let ObjectKind::Entity {
                    geometry,
                    layer,
                    extra,
                } = &o.kind
                else {
                    continue;
                };
                let new = match geometry {
                    Entity::Line(l) => Some((
                        Entity::Line3 {
                            a: world3(&ucs, l.a),
                            b: world3(&ucs, l.b),
                        },
                        extra.clone(),
                    )),
                    Entity::Point(p) => Some((Entity::Point3(world3(&ucs, *p)), extra.clone())),
                    Entity::Circle(_)
                    | Entity::Arc { .. }
                    | Entity::Polyline(_)
                    | Entity::Text { .. }
                        if mcad_db::plane::plane_of(geometry, extra).is_world() =>
                    {
                        transform_entity(geometry, &t).ok().map(|g| {
                            let mut ex = extra.clone();
                            set_plane(&g, &mut ex, plane);
                            (g, ex)
                        })
                    }
                    Entity::Ellipse(_)
                    | Entity::Spline { .. }
                    | Entity::Ray { .. }
                    | Entity::Xline { .. } => {
                        skipped += 1;
                        None
                    }
                    _ => None,
                };
                if let Some((g, ex)) = new {
                    jobs.push((
                        o.handle,
                        ObjectKind::Entity {
                            geometry: g,
                            layer: layer.clone(),
                            extra: ex,
                        },
                    ));
                }
            }
        }
        if skipped > 0 {
            self.log.push(format!(
                "{skipped} object(s) (ellipse, spline or ray) stay in the world plane: they cannot be placed on a UCS yet."
            ));
        }
        if jobs.is_empty() {
            return;
        }
        let Some(doc) = self.session.document_mut() else {
            return;
        };
        let mut txn = Transaction::new();
        for (h, kind) in jobs {
            if txn.modify(&mut doc.db, h, kind).is_err() {
                txn.abort(&mut doc.db);
                return;
            }
        }
        txn.commit(&mut doc.history);
        doc.history.merge_since(depth);
        doc.record_db_change();
        self.after_change();
    }
}

fn world3(u: &crate::ucs::Ucs, p: Point2) -> Point3 {
    let w = u.to_world([p.x, p.y, 0.0]);
    Point3::new(w[0], w[1], w[2])
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::indexing_slicing, clippy::unwrap_used)]
mod tests {
    use super::*;
    use mcad_db::plane::plane_of;

    fn flat_entities(app: &App) -> Vec<(Entity, Vec<(i32, mcad_db::RawValue)>)> {
        app.session
            .document()
            .expect("document")
            .db
            .objects()
            .filter_map(|o| match &o.kind {
                ObjectKind::Entity {
                    geometry, extra, ..
                } => Some((geometry.clone(), extra.clone())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_circle_drawn_on_a_turned_ucs_lies_in_its_plane() {
        let mut app = App::new();
        for l in ["UCS X 90", "CIRCLE", "0,0", "2"] {
            app.submit(l);
        }
        let es = flat_entities(&app);
        assert_eq!(es.len(), 1, "{:?}", app.log);
        let (g, extra) = &es[0];
        let plane = plane_of(g, extra);
        assert!(!plane.is_world());
        // Local Y goes to world Z, so the circle is in the world XZ plane (y = 0), radius 2.
        for line in crate::view3::wire_polylines_in(g, extra) {
            for p in line {
                assert!(p[1].abs() < 1e-9, "{p:?}");
                assert!(
                    ((p[0].powi(2) + p[2].powi(2)).sqrt() - 2.0).abs() < 1e-9,
                    "{p:?}"
                );
            }
        }
        // One undo removes the circle.
        app.submit("U");
        assert!(flat_entities(&app).is_empty());
    }

    #[test]
    fn lines_become_3d_lines_and_the_origin_and_elevation_count() {
        let mut app = App::new();
        for l in ["UCS ORIGIN 5,0,0", "LINE", "0,0", "3,0", ""] {
            app.submit(l);
        }
        let es = flat_entities(&app);
        assert_eq!(es.len(), 1, "{:?}", app.log);
        match &es[0].0 {
            Entity::Line3 { a, b } => {
                assert!((a.x - 5.0).abs() < 1e-9 && (b.x - 8.0).abs() < 1e-9 && b.y == 0.0);
            }
            other => panic!("{other:?}"),
        }
        // A raised UCS puts a circle at that height, with the world normal and an elevation.
        let mut app = App::new();
        for l in ["UCS ORIGIN 0,0,4", "CIRCLE", "1,1", "1"] {
            app.submit(l);
        }
        let es = flat_entities(&app);
        let p = plane_of(&es[0].0, &es[0].1);
        assert!(
            (p.elevation - 4.0).abs() < 1e-9 && p.normal == [0.0, 0.0, 1.0],
            "{p:?}"
        );
        let lines = crate::view3::wire_polylines_in(&es[0].0, &es[0].1);
        assert!(lines[0].iter().all(|q| (q[2] - 4.0).abs() < 1e-9));
    }

    #[test]
    fn a_rotated_ucs_turns_the_shape_in_its_plane() {
        // UCS turned 90 degrees about Z: local X is world Y. A line along local X is along world Y.
        let mut app = App::new();
        for l in ["UCS Z 90", "LINE", "0,0", "4,0", ""] {
            app.submit(l);
        }
        match &flat_entities(&app)[0].0 {
            Entity::Line3 { a, b } => {
                assert!(a.x.abs() < 1e-9 && a.y.abs() < 1e-9);
                assert!(b.x.abs() < 1e-9 && (b.y - 4.0).abs() < 1e-9, "{b:?}");
            }
            other => panic!("{other:?}"),
        }
        // Back in the world system, commands draw plainly again.
        app.submit("UCS WORLD");
        for l in ["LINE", "0,0", "1,0", ""] {
            app.submit(l);
        }
        assert!(
            flat_entities(&app)
                .iter()
                .any(|(g, _)| matches!(g, Entity::Line(_)))
        );
    }
}
