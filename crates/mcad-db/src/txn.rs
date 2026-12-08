//! Transactions and the undo journal (P1.6). Each committed transaction is one undo step.
//! Undo and redo restore exact earlier states.

use crate::{Database, DbError, Handle, ObjectKind, ObjectRecord};

/// One reversible change.
#[derive(Debug, Clone, PartialEq)]
enum Change {
    /// An object was added: undo removes it.
    Added(Handle),
    /// An object was erased: undo restores the full record.
    Erased(ObjectRecord),
    /// An object's kind was replaced: undo restores the old kind.
    Modified(Handle, ObjectKind),
}

/// A batch of changes made under one transaction.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Transaction {
    changes: Vec<Change>,
}

/// Undo and redo history for a database.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct History {
    undo: Vec<Vec<Change>>,
    redo: Vec<Vec<Change>>,
}

impl History {
    /// Number of undo steps available.
    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }
}

impl Transaction {
    /// Starts an empty transaction.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds an object within the transaction.
    pub fn add(
        &mut self,
        db: &mut Database,
        kind: ObjectKind,
        owner: Option<Handle>,
    ) -> Result<Handle, DbError> {
        let h = db.insert(kind, owner)?;
        self.changes.push(Change::Added(h));
        Ok(h)
    }

    /// Erases an object within the transaction.
    pub fn erase(&mut self, db: &mut Database, h: Handle) -> Result<(), DbError> {
        let rec = db.erase(h)?;
        self.changes.push(Change::Erased(rec));
        Ok(())
    }

    /// Replaces an object's kind within the transaction.
    pub fn modify(
        &mut self,
        db: &mut Database,
        h: Handle,
        kind: ObjectKind,
    ) -> Result<(), DbError> {
        let old = db.replace_kind(h, kind)?;
        self.changes.push(Change::Modified(h, old));
        Ok(())
    }

    /// How many changes the transaction holds so far.
    #[must_use]
    pub fn change_count(&self) -> usize {
        self.changes.len()
    }

    /// Commits: the changes become one undo step. Empty transactions record nothing.
    pub fn commit(self, history: &mut History) {
        if !self.changes.is_empty() {
            history.undo.push(self.changes);
            history.redo.clear();
        }
    }

    /// Aborts: every change made so far is reverted, and nothing is recorded.
    pub fn abort(self, db: &mut Database) {
        revert(db, self.changes);
    }
}

/// Applies the inverse of `changes` in reverse order, returning the forward changes that
/// would redo them.
fn revert(db: &mut Database, changes: Vec<Change>) -> Vec<Change> {
    let mut forward = Vec::with_capacity(changes.len());
    for change in changes.into_iter().rev() {
        match change {
            Change::Added(h) => {
                if let Ok(rec) = db.erase(h) {
                    forward.push(Change::Erased(rec));
                }
            }
            Change::Erased(rec) => {
                let h = rec.handle;
                let kind = rec.kind.clone();
                if db.insert_with_handle(h, kind, rec.owner).is_ok() {
                    forward.push(Change::Added(h));
                }
            }
            Change::Modified(h, old) => {
                if let Ok(current) = db.replace_kind(h, old) {
                    forward.push(Change::Modified(h, current));
                }
            }
        }
    }
    forward.reverse();
    forward
}

impl History {
    /// Undoes the most recent transaction. Returns false when there is nothing to undo.
    pub fn undo(&mut self, db: &mut Database) -> bool {
        match self.undo.pop() {
            Some(changes) => {
                let forward = revert(db, changes);
                self.redo.push(forward);
                true
            }
            None => false,
        }
    }

    /// Redoes the most recently undone transaction.
    pub fn redo(&mut self, db: &mut Database) -> bool {
        match self.redo.pop() {
            Some(changes) => {
                let inverse = revert(db, changes);
                self.undo.push(inverse);
                true
            }
            None => false,
        }
    }
}

impl History {
    /// Undoes steps until `depth` steps remain, as BACK does with a mark. Returns how many
    /// steps were undone. A depth at or above the current depth undoes nothing.
    pub fn undo_to(&mut self, db: &mut Database, depth: usize) -> usize {
        let mut undone = 0;
        while self.undo.len() > depth && self.undo(db) {
            undone += 1;
        }
        undone
    }

    /// Joins every step recorded after `depth` into one step, so a group of commands
    /// undoes with a single U. Does nothing when fewer than two steps were recorded.
    pub fn merge_since(&mut self, depth: usize) {
        if self.undo.len() < depth.saturating_add(2) {
            return;
        }
        let merged: Vec<Change> = self.undo.drain(depth..).flatten().collect();
        self.undo.push(merged);
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use crate::{Entity, TableKind};
    use mcad_geom::{LineSeg, Point2};
    use proptest::prelude::*;

    fn line(x: f64) -> ObjectKind {
        ObjectKind::Entity {
            geometry: Entity::Line(LineSeg {
                a: Point2::new(x, 0.0),
                b: Point2::new(x + 1.0, 0.0),
            }),
            layer: "0".into(),
            extra: vec![],
        }
    }

    #[test]
    fn undo_and_redo_restore_states() {
        let mut db = Database::new();
        let mut hist = History::default();
        let before = db.clone();
        let mut t = Transaction::new();
        let h = t.add(&mut db, line(0.0), None).expect("add");
        t.commit(&mut hist);
        let after = db.clone();
        assert!(hist.undo(&mut db));
        assert_eq!(db, before);
        assert!(hist.redo(&mut db));
        assert_eq!(db, after);
        assert!(db.get(h).is_some());
    }

    #[test]
    fn abort_leaves_no_trace() {
        let mut db = Database::new();
        let mut hist = History::default();
        let before = db.clone();
        let mut t = Transaction::new();
        t.add(&mut db, line(0.0), None).expect("add");
        t.abort(&mut db);
        assert_eq!(db.len(), before.len());
        assert_eq!(hist.undo_depth(), 0);
        assert!(!hist.undo(&mut db));
    }

    #[test]
    fn a_new_change_clears_redo() {
        let mut db = Database::new();
        let mut hist = History::default();
        let mut t = Transaction::new();
        t.add(&mut db, line(0.0), None).expect("add");
        t.commit(&mut hist);
        hist.undo(&mut db);
        let mut t2 = Transaction::new();
        t2.add(&mut db, line(5.0), None).expect("add");
        t2.commit(&mut hist);
        assert!(!hist.redo(&mut db));
    }

    #[test]
    fn erase_and_table_names_are_undone() {
        let mut db = Database::new();
        let mut hist = History::default();
        let mut t = Transaction::new();
        let h = t
            .add(
                &mut db,
                ObjectKind::TableRecord {
                    table: TableKind::Layer,
                    name: "Walls".into(),
                    color: 1,
                },
                None,
            )
            .expect("add");
        t.commit(&mut hist);
        let before = db.clone();
        let mut t2 = Transaction::new();
        t2.erase(&mut db, h).expect("erase");
        t2.commit(&mut hist);
        hist.undo(&mut db);
        assert_eq!(db, before);
        assert_eq!(db.table_lookup(TableKind::Layer, "walls"), Some(h));
    }

    proptest! {
        /// Random sequences of adds, erases and edits: undoing everything returns the empty
        /// database, and redoing everything returns the final state.
        #[test]
        fn undo_all_then_redo_all_round_trips(ops in prop::collection::vec((0u8..3, -10.0..10.0f64), 1..40)) {
            let mut db = Database::new();
            let mut hist = History::default();
            let start = db.clone();
            let mut handles: Vec<Handle> = Vec::new();
            for (op, x) in ops {
                let mut t = Transaction::new();
                match op {
                    0 => {
                        let h = t.add(&mut db, line(x), None).expect("add");
                        handles.push(h);
                    }
                    1 => {
                        if let Some(h) = handles.pop() {
                            let _ = t.erase(&mut db, h);
                        }
                    }
                    _ => {
                        if let Some(h) = handles.last().copied() {
                            let _ = t.modify(&mut db, h, line(x));
                        }
                    }
                }
                t.commit(&mut hist);
            }
            let end = db.clone();
            while hist.undo(&mut db) {}
            prop_assert_eq!(&db, &start);
            while hist.redo(&mut db) {}
            prop_assert_eq!(&db, &end);
        }
    }

    #[test]
    fn grouped_steps_undo_as_one_and_back_stops_at_a_mark() {
        let mut db = Database::new();
        let mut hist = History::default();
        let start = db.clone();
        for x in 0..3 {
            let mut t = Transaction::new();
            t.add(&mut db, line(f64::from(x)), None).expect("add");
            t.commit(&mut hist);
        }
        hist.merge_since(0);
        assert_eq!(hist.undo_depth(), 1);
        assert!(hist.undo(&mut db));
        assert_eq!(db, start);
        assert!(hist.redo(&mut db));
        assert_eq!(db.len(), start.len() + 3);
    }

    #[test]
    fn undo_to_stops_at_mark() {
        let mut db = Database::new();
        let mut hist = History::default();
        for x in 0..4 {
            let mut t = Transaction::new();
            t.add(&mut db, line(f64::from(x)), None).expect("add");
            t.commit(&mut hist);
        }
        assert_eq!(hist.undo_to(&mut db, 2), 2);
        assert_eq!(hist.undo_depth(), 2);
        assert_eq!(db.len(), 2);
        assert_eq!(hist.undo_to(&mut db, 5), 0);
    }
}
