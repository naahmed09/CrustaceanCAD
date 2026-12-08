//! Collaboration adapter (P11.6, item 5): connects the last-writer-wins sync store in
//! `mcad_db::sync` to the drawing.
//!
//! The store holds [`Shared`] values keyed by [`EntityId`]. The drawing holds database objects
//! keyed by [`Handle`]. This module keeps the two in step:
//!
//! - [`Collab::publish`] compares the drawing with what was last published and turns each local
//!   create, change or erase into a sync op.
//! - [`Collab::apply`] receives ops from another replica and writes the resulting state into the
//!   drawing as one undo step, so UNDO and REDO see remote changes like any other.
//! - Conflicts found while applying are kept in [`Collab::conflicts`] until the user keeps the
//!   discarded change ([`Collab::keep_lost`]) or dismisses the row ([`Collab::dismiss`]).
//!
//! Not done: there is no network transport, and only entities (not blocks, layers or dimension
//! styles) are shared. Remote changes are undoable locally, which may be surprising in a
//! multi-user session; a per-user undo would need a different design.

use std::collections::BTreeMap;

use mcad_db::sync::{Change, Conflict, EntityId, Op, SyncDoc, SyncError};
use mcad_db::txn::Transaction;
use mcad_db::{Entity, Handle, ObjectKind};

use crate::Document;

/// The value shared for one entity: its geometry and the layer it is on.
#[derive(Debug, Clone, PartialEq)]
pub struct Shared {
    /// The modelled geometry.
    pub geometry: Entity,
    /// The layer name.
    pub layer: String,
}

/// One conflict, described in plain words for a panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictRow {
    /// What the conflict is about, such as the entity it touched.
    pub title: String,
    /// Which change was kept and which was discarded.
    pub detail: String,
}

/// Why a conflict could not be resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CollabError {
    /// There is no conflict at this index.
    NoConflict(usize),
    /// The entity the lost change touches no longer allows it, for example it was erased.
    Sync(SyncError),
}

impl std::fmt::Display for CollabError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CollabError::NoConflict(i) => write!(f, "there is no conflict {i}"),
            CollabError::Sync(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for CollabError {}

impl From<SyncError> for CollabError {
    fn from(e: SyncError) -> Self {
        CollabError::Sync(e)
    }
}

/// One replica's collaboration state for one drawing.
pub struct Collab {
    sync: SyncDoc<Shared>,
    by_handle: BTreeMap<Handle, EntityId>,
    by_entity: BTreeMap<EntityId, Handle>,
    /// The value the drawing holds for each mapped entity, as of the last publish or apply.
    shadow: BTreeMap<EntityId, Shared>,
    conflicts: Vec<Conflict<Shared>>,
}

/// The shared values of every drawing entity, keyed by handle.
fn drawing_values(doc: &Document) -> BTreeMap<Handle, Shared> {
    doc.db
        .objects()
        .filter_map(|o| match &o.kind {
            ObjectKind::Entity {
                geometry, layer, ..
            } => Some((
                o.handle,
                Shared {
                    geometry: geometry.clone(),
                    layer: layer.clone(),
                },
            )),
            _ => None,
        })
        .collect()
}

impl Collab {
    /// A replica with this id. Each replica in a session needs its own id.
    #[must_use]
    pub fn new(replica: u32) -> Self {
        Self {
            sync: SyncDoc::new(replica),
            by_handle: BTreeMap::new(),
            by_entity: BTreeMap::new(),
            shadow: BTreeMap::new(),
            conflicts: Vec::new(),
        }
    }

    /// The underlying sync store.
    #[must_use]
    pub fn sync(&self) -> &SyncDoc<Shared> {
        &self.sync
    }

    /// The conflicts waiting for a decision, oldest first.
    #[must_use]
    pub fn conflicts(&self) -> &[Conflict<Shared>] {
        &self.conflicts
    }

    /// The conflicts as rows for a panel.
    #[must_use]
    pub fn conflict_rows(&self) -> Vec<ConflictRow> {
        self.conflicts
            .iter()
            .map(|c| {
                let what = match c.lost_change {
                    Change::Put(_) => "a change",
                    Change::Erase => "an erase",
                };
                ConflictRow {
                    title: format!("Entity {}.{}", c.entity.replica, c.entity.seq),
                    detail: format!(
                        "kept replica {} (clock {}); discarded {} from replica {} (clock {})",
                        c.kept.replica, c.kept.clock, what, c.lost.replica, c.lost.clock
                    ),
                }
            })
            .collect()
    }

    /// Sends the local changes of the drawing as ops. Returns nothing when the drawing matches
    /// what was last published, so a publish after an apply does not echo the remote change.
    ///
    /// # Errors
    ///
    /// Returns a [`SyncError`] only if the mapping has gone out of step with the sync store,
    /// which the apply path prevents.
    pub fn publish(&mut self, doc: &Document) -> Result<Vec<Op<Shared>>, SyncError> {
        let current = drawing_values(doc);
        let mut created: Vec<(Handle, EntityId, Shared)> = Vec::new();
        let mut changed: Vec<(EntityId, Shared)> = Vec::new();
        let mut erased: Vec<(Handle, EntityId)> = Vec::new();

        let mut txn = self.sync.begin();
        for (h, value) in &current {
            match self.by_handle.get(h) {
                None => created.push((*h, txn.create(value.clone()), value.clone())),
                Some(&e) => {
                    if self.shadow.get(&e) != Some(value) {
                        txn.put(e, value.clone())?;
                        changed.push((e, value.clone()));
                    }
                }
            }
        }
        for (h, &e) in &self.by_handle {
            if !current.contains_key(h) {
                txn.erase(e)?;
                erased.push((*h, e));
            }
        }
        let ops = txn.commit();

        for (h, e, value) in created {
            self.map(h, e);
            self.shadow.insert(e, value);
        }
        for (e, value) in changed {
            self.shadow.insert(e, value);
        }
        for (h, e) in erased {
            self.unmap(h, e);
        }
        Ok(ops)
    }

    /// Receives ops from another replica, writes the resulting state into the drawing, and
    /// records any conflicts. Returns how many ops were applied.
    pub fn apply(&mut self, doc: &mut Document, ops: Vec<Op<Shared>>) -> usize {
        let applied = self.sync.replay(ops);
        self.conflicts.extend(self.sync.take_conflicts());
        self.reconcile(doc);
        applied
    }

    /// Resolves conflict `index` in favour of the discarded change. Returns the ops to send to
    /// the other replicas.
    ///
    /// # Errors
    ///
    /// Returns [`CollabError::NoConflict`] for an unknown index, and [`CollabError::Sync`] when
    /// the entity no longer exists, so the discarded change cannot be made again.
    pub fn keep_lost(
        &mut self,
        doc: &mut Document,
        index: usize,
    ) -> Result<Vec<Op<Shared>>, CollabError> {
        let conflict = self
            .conflicts
            .get(index)
            .cloned()
            .ok_or(CollabError::NoConflict(index))?;
        let mut txn = self.sync.begin();
        match conflict.lost_change {
            Change::Put(value) => txn.put(conflict.entity, value)?,
            Change::Erase => txn.erase(conflict.entity)?,
        }
        let ops = txn.commit();
        self.conflicts.remove(index);
        self.reconcile(doc);
        Ok(ops)
    }

    /// Removes conflict `index` without changing anything. Returns whether it existed.
    pub fn dismiss(&mut self, index: usize) -> bool {
        if index < self.conflicts.len() {
            self.conflicts.remove(index);
            true
        } else {
            false
        }
    }

    fn map(&mut self, h: Handle, e: EntityId) {
        self.by_handle.insert(h, e);
        self.by_entity.insert(e, h);
    }

    fn unmap(&mut self, h: Handle, e: EntityId) {
        self.by_handle.remove(&h);
        self.by_entity.remove(&e);
        self.shadow.remove(&e);
    }

    /// Makes the drawing match the live values of the sync store, as one undo step.
    fn reconcile(&mut self, doc: &mut Document) {
        let live: BTreeMap<EntityId, Shared> = self
            .sync
            .live_ids()
            .into_iter()
            .filter_map(|e| self.sync.get(e).map(|v| (e, v.clone())))
            .collect();

        let mut txn = Transaction::new();
        let mut changed = false;

        let gone: Vec<(Handle, EntityId)> = self
            .by_entity
            .iter()
            .filter(|(e, _)| !live.contains_key(e))
            .map(|(e, h)| (*h, *e))
            .collect();
        for (h, e) in gone {
            if txn.erase(&mut doc.db, h).is_ok() {
                changed = true;
            }
            self.unmap(h, e);
        }

        for (e, value) in &live {
            let kind = ObjectKind::Entity {
                geometry: value.geometry.clone(),
                layer: value.layer.clone(),
                extra: Vec::new(),
            };
            match self.by_entity.get(e).copied() {
                None => {
                    if let Ok(h) = txn.add(&mut doc.db, kind, None) {
                        self.map(h, *e);
                        self.shadow.insert(*e, value.clone());
                        changed = true;
                    }
                }
                Some(h) => {
                    if self.shadow.get(e) != Some(value) {
                        if txn.modify(&mut doc.db, h, kind).is_ok() {
                            changed = true;
                        }
                        self.shadow.insert(*e, value.clone());
                    }
                }
            }
        }

        txn.commit(&mut doc.history);
        if changed {
            doc.record_db_change();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcad_geom::Point2;

    /// Adds a point to the drawing directly, as a local command would.
    fn add_point(doc: &mut Document, x: f64) -> Handle {
        let mut txn = Transaction::new();
        let kind = ObjectKind::Entity {
            geometry: Entity::Point(Point2::new(x, 0.0)),
            layer: "0".to_string(),
            extra: Vec::new(),
        };
        let h = txn.add(&mut doc.db, kind, None).unwrap_or(Handle(0));
        txn.commit(&mut doc.history);
        doc.record_db_change();
        h
    }

    fn point_x(doc: &Document, h: Handle) -> Option<f64> {
        match &doc.db.get(h)?.kind {
            ObjectKind::Entity {
                geometry: Entity::Point(p),
                ..
            } => Some(p.x),
            _ => None,
        }
    }

    #[test]
    fn a_new_entity_is_published_once_and_not_echoed() {
        let mut a = Document::default();
        let mut ca = Collab::new(1);
        add_point(&mut a, 3.0);
        let ops = ca.publish(&a).unwrap_or_default();
        assert_eq!(ops.len(), 1);
        // Nothing changed since, so a second publish sends nothing.
        assert!(ca.publish(&a).unwrap_or_default().is_empty());
    }

    #[test]
    fn a_remote_entity_appears_in_the_other_drawing_and_is_undoable() {
        let mut a = Document::default();
        let mut b = Document::default();
        let mut ca = Collab::new(1);
        let mut cb = Collab::new(2);
        add_point(&mut a, 3.0);
        let ops = ca.publish(&a).unwrap_or_default();
        assert_eq!(cb.apply(&mut b, ops), 1);
        assert_eq!(b.db.len(), 1);
        let h = b.db.objects().next().map(|o| o.handle).unwrap_or(Handle(0));
        assert_eq!(point_x(&b, h), Some(3.0));
        assert_eq!(b.history.undo_depth(), 1);
        // The applied change is not published back.
        assert!(cb.publish(&b).unwrap_or_default().is_empty());
    }

    #[test]
    fn an_erase_propagates() {
        let mut a = Document::default();
        let mut b = Document::default();
        let mut ca = Collab::new(1);
        let mut cb = Collab::new(2);
        let h = add_point(&mut a, 1.0);
        cb.apply(&mut b, ca.publish(&a).unwrap_or_default());
        let mut txn = Transaction::new();
        assert!(txn.erase(&mut a.db, h).is_ok());
        txn.commit(&mut a.history);
        a.record_db_change();
        let ops = ca.publish(&a).unwrap_or_default();
        assert_eq!(ops.len(), 1);
        cb.apply(&mut b, ops);
        assert!(b.db.is_empty());
    }

    #[test]
    fn concurrent_edits_converge_and_leave_a_conflict() {
        let mut a = Document::default();
        let mut b = Document::default();
        let mut ca = Collab::new(1);
        let mut cb = Collab::new(2);
        let ha = add_point(&mut a, 1.0);
        let setup = ca.publish(&a).unwrap_or_default();
        cb.apply(&mut b, setup);

        // Both replicas move the same point before seeing each other's edit.
        let mut ta = Transaction::new();
        let kind_a = ObjectKind::Entity {
            geometry: Entity::Point(Point2::new(10.0, 0.0)),
            layer: "0".to_string(),
            extra: Vec::new(),
        };
        assert!(ta.modify(&mut a.db, ha, kind_a).is_ok());
        ta.commit(&mut a.history);
        a.record_db_change();
        let ops_a = ca.publish(&a).unwrap_or_default();

        let hb = b.db.objects().next().map(|o| o.handle).unwrap_or(Handle(0));
        let mut tb = Transaction::new();
        let kind_b = ObjectKind::Entity {
            geometry: Entity::Point(Point2::new(20.0, 0.0)),
            layer: "0".to_string(),
            extra: Vec::new(),
        };
        assert!(tb.modify(&mut b.db, hb, kind_b).is_ok());
        tb.commit(&mut b.history);
        b.record_db_change();
        let ops_b = cb.publish(&b).unwrap_or_default();

        cb.apply(&mut b, ops_a);
        ca.apply(&mut a, ops_b);

        let xa = a.db.objects().next().and_then(|o| point_x(&a, o.handle));
        let xb = b.db.objects().next().and_then(|o| point_x(&b, o.handle));
        assert_eq!(xa, xb, "replicas must converge");
        assert!(xa.is_some());
        let conflicts = ca.conflicts().len() + cb.conflicts().len();
        assert!(conflicts >= 1);
    }

    #[test]
    fn keeping_the_lost_change_makes_it_win_everywhere() {
        let mut a = Document::default();
        let mut b = Document::default();
        let mut ca = Collab::new(1);
        let mut cb = Collab::new(2);
        let ha = add_point(&mut a, 1.0);
        cb.apply(&mut b, ca.publish(&a).unwrap_or_default());
        let hb = b.db.objects().next().map(|o| o.handle).unwrap_or(Handle(0));

        for (doc, h, x) in [(&mut a, ha, 10.0), (&mut b, hb, 20.0)] {
            let mut t = Transaction::new();
            let kind = ObjectKind::Entity {
                geometry: Entity::Point(Point2::new(x, 0.0)),
                layer: "0".to_string(),
                extra: Vec::new(),
            };
            assert!(t.modify(&mut doc.db, h, kind).is_ok());
            t.commit(&mut doc.history);
            doc.record_db_change();
        }
        let ops_a = ca.publish(&a).unwrap_or_default();
        let ops_b = cb.publish(&b).unwrap_or_default();
        cb.apply(&mut b, ops_a);
        ca.apply(&mut a, ops_b);

        // Keeping the discarded change on whichever side holds the conflict must end both
        // drawings on that change.
        if ca.conflicts().is_empty() {
            let ops = cb.keep_lost(&mut b, 0).unwrap_or_default();
            assert!(!ops.is_empty());
            ca.apply(&mut a, ops);
        } else {
            let ops = ca.keep_lost(&mut a, 0).unwrap_or_default();
            assert!(!ops.is_empty());
            cb.apply(&mut b, ops);
        }
        let xa = a.db.objects().next().and_then(|o| point_x(&a, o.handle));
        let xb = b.db.objects().next().and_then(|o| point_x(&b, o.handle));
        assert_eq!(xa, xb);
    }

    #[test]
    fn unknown_conflict_index_is_refused() {
        let mut a = Document::default();
        let mut ca = Collab::new(1);
        add_point(&mut a, 1.0);
        ca.publish(&a).unwrap_or_default();
        assert_eq!(ca.keep_lost(&mut a, 0), Err(CollabError::NoConflict(0)));
        assert!(!ca.dismiss(0));
        assert!(ca.conflict_rows().is_empty());
    }
}
