//! Undo commands and command groups (P5.9, partial).
//!
//! - `U` undoes the last step, `REDO` redoes one, and `MREDO n` redoes `n` steps.
//! - `UNDO` marks and `BACK` step back to a mark. [`mark`] records the current
//!   depth and [`back`] undoes until that depth is reached again.
//! - [`group`] runs several commands and joins their steps into one, so one `U`
//!   removes the whole group (the reference application's `UNDO Begin`/`End`).
//!
//! The floor-plan test drives the drafter and transactions directly, not the typed
//! command line. The command line handlers have no database access yet.
//! Comparing the result with a reference DWG needs reference files and is not done.

use mcad_db::txn::{History, Transaction};
use mcad_db::{Database, Entity, Handle, ObjectKind};

/// Records the current undo depth, to step back to with [`back`].
#[must_use]
pub fn mark(history: &History) -> usize {
    history.undo_depth()
}

/// BACK: undoes every step after `mark`. Returns how many steps were undone.
pub fn back(db: &mut Database, history: &mut History, mark: usize) -> usize {
    history.undo_to(db, mark)
}

/// U: undoes one step. Returns false when there is nothing to undo.
pub fn undo(db: &mut Database, history: &mut History) -> bool {
    history.undo(db)
}

/// REDO: redoes one step. Returns false when there is nothing to redo.
pub fn redo(db: &mut Database, history: &mut History) -> bool {
    history.redo(db)
}

/// MREDO: redoes up to `count` steps. Returns how many were redone.
pub fn mredo(db: &mut Database, history: &mut History, count: usize) -> usize {
    (0..count).take_while(|_| history.redo(db)).count()
}

/// Runs `f` and joins every step it records into one undo step. Steps from before the
/// call are left alone.
pub fn group<T>(
    db: &mut Database,
    history: &mut History,
    f: impl FnOnce(&mut Database, &mut History) -> T,
) -> T {
    let start = history.undo_depth();
    let result = f(db, history);
    history.merge_since(start);
    result
}

/// Adds drawing entities on a layer, in one transaction. Returns their handles.
pub fn add_entities(
    db: &mut Database,
    history: &mut History,
    entities: &[Entity],
    layer: &str,
) -> Result<Vec<Handle>, mcad_db::DbError> {
    let mut tx = Transaction::new();
    let mut handles = Vec::with_capacity(entities.len());
    for geometry in entities {
        let kind = ObjectKind::Entity {
            geometry: geometry.clone(),
            layer: layer.to_string(),
            extra: vec![],
        };
        match tx.add(db, kind, None) {
            Ok(h) => handles.push(h),
            Err(e) => {
                tx.abort(db);
                return Err(e);
            }
        }
    }
    tx.commit(history);
    Ok(handles)
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use crate::draw::{Drafter, Step};
    use crate::manage::{GripKind, set_entity_layer, stretch_entity};
    use mcad_geom::Point2;

    fn drawn(d: &mut Drafter, name: &str, input: &[&str]) {
        match d.start(name).expect("command") {
            Step::Ask(_) => {}
            other => panic!("expected a prompt, got {other:?}"),
        }
        for text in input {
            let _ = d.input(text);
        }
    }

    fn layer_of(db: &Database, h: Handle) -> String {
        match &db.get(h).expect("object").kind {
            ObjectKind::Entity { layer, .. } => layer.clone(),
            other => panic!("not an entity: {other:?}"),
        }
    }

    fn end_of_first_line(db: &Database, h: Handle) -> Point2 {
        match &db.get(h).expect("object").kind {
            ObjectKind::Entity {
                geometry: Entity::Line(s),
                ..
            } => s.b,
            other => panic!("not a line: {other:?}"),
        }
    }

    #[test]
    fn floor_plan_builds_edits_and_steps_back_and_forth() {
        // Drawing the floor plan, as one command group per step.
        let mut db = Database::new();
        let mut history = History::default();
        let empty = mark(&history);

        // Step 1: a 10 x 8 room (four walls) on layer WALLS, as one group.
        let mut room = Drafter::new();
        drawn(&mut room, "RECTANG", &["0,0", "@10,8"]);
        assert_eq!(room.entities.len(), 4);
        let walls = group(&mut db, &mut history, |db, h| {
            add_entities(db, h, &room.entities, "WALLS").expect("walls")
        });
        let after_walls = mark(&history);
        assert_eq!(walls.len(), 4);
        assert_eq!(db.len(), 4);

        // Step 2: a door arc and a partition, on layer DOORS and WALLS, one group.
        let mut door = Drafter::new();
        drawn(&mut door, "ARC", &["10,4", "9.3,6.3", "7.5,8"]);
        assert_eq!(door.entities.len(), 1);
        let door_handles = group(&mut db, &mut history, |db, h| {
            add_entities(db, h, &door.entities, "DOORS").expect("door")
        });
        assert_eq!(history.undo_depth(), 2);

        // Step 3: move the first wall's end and put the door on layer SWING, one group.
        let wall_end = walls[0];
        let door_layer = door_handles[0];
        group(&mut db, &mut history, |db, h| {
            set_entity_layer(db, h, door_layer, "SWING").expect("layer");
            stretch_entity(db, h, wall_end, GripKind::End(1), Point2::new(11.0, 0.0))
                .expect("stretch");
        });
        assert_eq!(layer_of(&db, door_layer), "SWING");
        assert_eq!(end_of_first_line(&db, wall_end), Point2::new(11.0, 0.0));
        let edited = db.clone();

        // U undoes the whole step 3 group in one go.
        assert!(undo(&mut db, &mut history));
        assert_eq!(layer_of(&db, door_layer), "DOORS");
        assert_eq!(end_of_first_line(&db, wall_end), Point2::new(10.0, 0.0));

        // REDO brings step 3 back exactly.
        assert!(redo(&mut db, &mut history));
        assert_eq!(db, edited);

        // BACK to the mark taken before the room was drawn removes everything.
        let undone = back(&mut db, &mut history, empty);
        assert_eq!(undone, 3);
        assert!(db.is_empty());

        // MREDO 2 restores the room and the door, not step 3.
        assert_eq!(mredo(&mut db, &mut history, 2), 2);
        assert_eq!(db.len(), 5);
        assert_eq!(history.undo_depth(), 2);
        assert_eq!(mark(&history), after_walls + 1);
    }

    #[test]
    fn a_new_command_after_back_clears_redo() {
        let mut db = Database::new();
        let mut history = History::default();
        let mut room = Drafter::new();
        drawn(&mut room, "LINE", &["0,0", "5,0", ""]);
        add_entities(&mut db, &mut history, &room.entities, "0").expect("line");
        undo(&mut db, &mut history);
        add_entities(&mut db, &mut history, &room.entities, "0").expect("line");
        assert!(!redo(&mut db, &mut history));
    }
}
