//! Keeps the block library in step with the database (ADR-0016).
//!
//! `BlockLibrary` is the model the BLOCK, INSERT and ATTEDIT commands edit. The database holds
//! the same data as objects, so it is saved with the drawing and undone with it. A change to the
//! library is written to the database here, inside one transaction, and so is one undo step.

use std::collections::BTreeMap;

use mcad_db::blocks::{InsertSpec, definitions};
use mcad_db::dimstyle::DimStyles;
use mcad_db::txn::{History, Transaction};
use mcad_db::{Database, Handle, ObjectKind};

use crate::blockcmd::BlockLibrary;

/// Builds the library from the database: its definitions, and its inserts in handle order.
#[must_use]
pub fn load_blocks(db: &Database) -> BlockLibrary {
    let inserts: Vec<InsertSpec> = insert_handles(db)
        .into_iter()
        .filter_map(|h| match db.get(h).map(|r| &r.kind) {
            Some(ObjectKind::Insert { spec, .. }) => Some(spec.clone()),
            _ => None,
        })
        .collect();
    BlockLibrary::load(definitions(db), inserts)
}

/// The dimension styles of a database, by name.
#[must_use]
pub fn styles(db: &Database) -> DimStyles {
    let mut out = DimStyles::default();
    for rec in db.objects() {
        if let ObjectKind::DimStyle(style) = &rec.kind {
            out.insert(style.clone());
        }
    }
    out
}

/// Writes the difference between two library states into the database as one undo step.
///
/// # Errors
/// A text description of the first database refusal. Nothing is kept when this fails.
pub fn sync_blocks(
    db: &mut Database,
    history: &mut History,
    before: &BlockLibrary,
    after: &BlockLibrary,
    layer: &str,
) -> Result<(), String> {
    let mut txn = Transaction::new();
    match apply(db, &mut txn, before, after, layer) {
        Ok(()) => {
            txn.commit(history);
            Ok(())
        }
        Err(e) => {
            txn.abort(db);
            Err(e)
        }
    }
}

fn apply(
    db: &mut Database,
    txn: &mut Transaction,
    before: &BlockLibrary,
    after: &BlockLibrary,
    layer: &str,
) -> Result<(), String> {
    let text = |e: &dyn std::fmt::Display| e.to_string();
    // Block definitions: replace changed ones, add new ones, erase removed ones.
    let existing: BTreeMap<String, Handle> = db
        .objects()
        .filter_map(|r| match &r.kind {
            ObjectKind::Block { name, .. } => Some((name.clone(), r.handle)),
            _ => None,
        })
        .collect();
    for (name, items) in after.definitions() {
        let kind = ObjectKind::Block {
            name: name.clone(),
            items: items.clone(),
        };
        match existing.get(name) {
            Some(h) => {
                if before.definitions().get(name) != Some(items) {
                    txn.modify(db, *h, kind).map_err(|e| text(&e))?;
                }
            }
            None => {
                txn.add(db, kind, None).map_err(|e| text(&e))?;
            }
        }
    }
    for (name, h) in &existing {
        if !after.definitions().contains_key(name) {
            txn.erase(db, *h).map_err(|e| text(&e))?;
        }
    }
    // Inserts: the library's list is positional, matching the insert objects in handle order.
    let handles = insert_handles(db);
    let defs_changed = before.definitions() != after.definitions();
    for (i, spec) in after.inserts().iter().enumerate() {
        match handles.get(i).copied() {
            Some(h) => {
                let (current, kept_layer) = match db.get(h).map(|r| &r.kind) {
                    Some(ObjectKind::Insert { spec, layer }) => (spec.clone(), layer.clone()),
                    _ => return Err(format!("insert {h} is missing")),
                };
                if current != *spec {
                    txn.modify(
                        db,
                        h,
                        ObjectKind::Insert {
                            spec: spec.clone(),
                            layer: kept_layer,
                        },
                    )
                    .map_err(|e| text(&e))?;
                    redraw(db, txn, h)?;
                } else if defs_changed {
                    redraw(db, txn, h)?;
                }
            }
            None => {
                let h = txn
                    .add(
                        db,
                        ObjectKind::Insert {
                            spec: spec.clone(),
                            layer: layer.to_string(),
                        },
                        None,
                    )
                    .map_err(|e| text(&e))?;
                redraw(db, txn, h)?;
            }
        }
    }
    for h in handles.into_iter().skip(after.inserts().len()) {
        erase_drawn(db, txn, h)?;
        txn.erase(db, h).map_err(|e| text(&e))?;
    }
    Ok(())
}

/// The insert objects, in handle order.
fn insert_handles(db: &Database) -> Vec<Handle> {
    db.objects()
        .filter(|r| matches!(r.kind, ObjectKind::Insert { .. }))
        .map(|r| r.handle)
        .collect()
}

/// Erases the entities an insert owns and draws them again from its definition.
fn redraw(db: &mut Database, txn: &mut Transaction, insert: Handle) -> Result<(), String> {
    erase_drawn(db, txn, insert)?;
    let layer = match db.get(insert).map(|r| &r.kind) {
        Some(ObjectKind::Insert { layer, .. }) => layer.clone(),
        _ => return Err(format!("{insert} is not an insert")),
    };
    let entities = mcad_db::blocks::drawn_entities(db, insert).map_err(|e| e.to_string())?;
    for geometry in entities {
        txn.add(
            db,
            ObjectKind::Entity {
                geometry,
                layer: layer.clone(),
                extra: Vec::new(),
            },
            Some(insert),
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Erases the entities owned by `owner`.
fn erase_drawn(db: &mut Database, txn: &mut Transaction, owner: Handle) -> Result<(), String> {
    let children: Vec<Handle> = db
        .objects()
        .filter(|r| r.owner == Some(owner) && matches!(r.kind, ObjectKind::Entity { .. }))
        .map(|r| r.handle)
        .collect();
    for h in children {
        txn.erase(db, h).map_err(|e| e.to_string())?;
    }
    Ok(())
}
