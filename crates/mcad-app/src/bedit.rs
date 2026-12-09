//! BEDIT, BSAVE, BCLOSE, ATTDEF and EATTEDIT.
//!
//! BEDIT draws the block's items into the drawing as ordinary entities (attribute definitions
//! as text showing the tag). You edit them with the usual commands; BSAVE or BCLOSE turns every
//! entity added since BEDIT started back into the block's items and redefines the block, which
//! redraws every insert of it. ATTDEF adds an attribute definition while a block is open.
//! EATTEDIT picks an inserted block and asks for each attribute value.
//!
//! Limits: the rest of the drawing stays visible and editable while a block is open (only
//! entities added or moved in from the block count); only one block can be open; ATTDEF needs
//! an open block, and its mode flags (invisible, constant, verify, preset) and prompt text are
//! not offered; BATTMAN and ATTSYNC are not available; nested inserts inside a block are kept
//! but not shown while editing.

use super::{App, Pending};
use mcad_db::blocks::BlockItem;
use mcad_db::txn::Transaction;
use mcad_db::{Entity, Handle, ObjectKind};
use mcad_geom::Point2;

type P = [f64; 2];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    EditName,
    CloseAsk,
    AttTag,
    AttDefault,
    AttPoint,
    AttPick,
    AttValue,
}

/// A running command.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Op {
    pub stage: Stage,
    pub tag: String,
    pub default: String,
    /// EATTEDIT: the insert's position among the inserts, and the tags with their values.
    pub insert: usize,
    pub attrs: Vec<(String, String)>,
    pub entered: Vec<(String, String)>,
}

impl Op {
    fn new(stage: Stage) -> Self {
        Self {
            stage,
            tag: String::new(),
            default: String::new(),
            insert: 0,
            attrs: Vec::new(),
            entered: Vec::new(),
        }
    }
    /// True while a click picks an object.
    pub(crate) fn picking(&self) -> bool {
        self.stage == Stage::AttPick
    }
}

/// The block open for editing.
#[derive(Debug, Clone, Default)]
pub(crate) struct Edit {
    name: String,
    /// Entities that existed before the editor opened; they are not part of the block.
    before: Vec<Handle>,
    /// Text entities that stand for attribute definitions: handle, tag, default.
    attdefs: Vec<(Handle, String, String)>,
    /// Items that are not drawn while editing (nested inserts).
    kept: Vec<BlockItem>,
}

fn parse_point(text: &str) -> Option<P> {
    let (x, y) = text.split_once(',')?;
    Some([x.trim().parse().ok()?, y.trim().parse().ok()?])
}

fn prompt(op: &Op) -> String {
    match op.stage {
        Stage::EditName => "Enter block to edit or [?]:".to_string(),
        Stage::CloseAsk => "Save changes to the block? [Yes/No] <Yes>:".to_string(),
        Stage::AttTag => "Enter attribute tag:".to_string(),
        Stage::AttDefault => "Enter default attribute value:".to_string(),
        Stage::AttPoint => "Specify start point of the attribute:".to_string(),
        Stage::AttPick => "Select a block:".to_string(),
        Stage::AttValue => match op.attrs.get(op.entered.len()) {
            Some((tag, cur)) => format!("Enter new value for {tag} <{cur}>:"),
            None => String::new(),
        },
    }
}

impl App {
    fn block_entities(&self) -> Vec<Handle> {
        self.document().map_or_else(Vec::new, |d| {
            d.db.objects()
                .filter(|r| r.owner.is_none() && matches!(r.kind, ObjectKind::Entity { .. }))
                .map(|r| r.handle)
                .collect()
        })
    }

    fn add_block_entity(&mut self, geometry: Entity, layer: &str) -> Option<Handle> {
        let doc = self.session.document_mut()?;
        let mut txn = Transaction::new();
        let h = txn
            .add(
                &mut doc.db,
                ObjectKind::Entity {
                    geometry,
                    layer: layer.to_string(),
                    extra: Vec::new(),
                },
                None,
            )
            .ok()?;
        txn.commit(&mut doc.history);
        doc.record_db_change();
        Some(h)
    }

    fn block_pending(&mut self, op: Op) {
        self.prompt = prompt(&op);
        self.pending = Some(Pending::Block(op));
    }

    /// Starts BEDIT, BSAVE, BCLOSE, ATTDEF or EATTEDIT.
    pub(crate) fn start_block_cmd(&mut self, name: &str) {
        match name {
            "BEDIT" => {
                if let Some(e) = &self.block_edit {
                    self.log
                        .push(format!("Block \"{}\" is open. Use BCLOSE first.", e.name));
                } else {
                    self.block_pending(Op::new(Stage::EditName));
                }
            }
            "BSAVE" => {
                if self.block_edit.is_none() {
                    self.log.push("No block is open. Use BEDIT.".to_string());
                } else {
                    self.block_save(false);
                }
            }
            "BCLOSE" => {
                if self.block_edit.is_none() {
                    self.log.push("No block is open. Use BEDIT.".to_string());
                } else {
                    self.block_pending(Op::new(Stage::CloseAsk));
                }
            }
            "ATTDEF" => {
                if self.block_edit.is_none() {
                    self.log.push(
                        "ATTDEF adds an attribute to a block: open one with BEDIT first."
                            .to_string(),
                    );
                } else {
                    self.block_pending(Op::new(Stage::AttTag));
                }
            }
            _ => {
                // EATTEDIT: use a selected block's child at once.
                let sel = self.selected_handles().first().copied();
                if let Some(index) = sel.and_then(|h| self.insert_index_of(h)) {
                    self.begin_attribute_values(Op::new(Stage::AttPick), index);
                } else {
                    self.block_pending(Op::new(Stage::AttPick));
                }
            }
        }
    }

    /// The position among the inserts of the insert that owns drawn entity `h`.
    fn insert_index_of(&self, h: Handle) -> Option<usize> {
        let doc = self.document()?;
        let owner = doc.db.get(h)?.owner?;
        doc.db
            .objects()
            .filter(|r| matches!(r.kind, ObjectKind::Insert { .. }))
            .position(|r| r.handle == owner)
    }

    fn begin_attribute_values(&mut self, mut op: Op, index: usize) {
        let attrs = self
            .document()
            .and_then(|d| d.blocks.attributes(index).ok())
            .unwrap_or_default();
        if attrs.is_empty() {
            self.log.push("That block has no attributes.".to_string());
            self.prompt.clear();
            self.pending = None;
            return;
        }
        op.stage = Stage::AttValue;
        op.insert = index;
        op.attrs = attrs;
        op.entered.clear();
        self.block_pending(op);
    }

    /// A click on an object while EATTEDIT waits for a block.
    pub(crate) fn block_pick(&mut self, op: Op, h: Option<Handle>) {
        match h.and_then(|h| self.insert_index_of(h)) {
            Some(index) => self.begin_attribute_values(op, index),
            None => {
                self.log.push("That is not a block.".to_string());
                self.block_pending(op);
            }
        }
    }

    pub(crate) fn block_input(&mut self, mut op: Op, text: &str) {
        let up = text.to_uppercase();
        match op.stage {
            Stage::EditName => {
                if text.is_empty() {
                    self.prompt.clear();
                    return;
                }
                if text == "?" {
                    let names: Vec<String> = self
                        .document()
                        .map(|d| d.blocks.names().iter().map(|n| (*n).to_string()).collect())
                        .unwrap_or_default();
                    self.log.push(if names.is_empty() {
                        "No blocks are defined.".to_string()
                    } else {
                        format!("Blocks: {}", names.join(", "))
                    });
                } else if self.block_open(&up) {
                    self.prompt.clear();
                    return;
                } else {
                    self.log.push(format!("Block \"{up}\" is not defined."));
                }
            }
            Stage::CloseAsk => match up.as_str() {
                "" | "Y" | "YES" => {
                    self.block_save(true);
                    self.prompt.clear();
                    return;
                }
                "N" | "NO" => {
                    self.block_close();
                    self.prompt.clear();
                    return;
                }
                _ => self.log.push("Enter Yes or No.".to_string()),
            },
            Stage::AttTag => {
                if text.is_empty() {
                    self.prompt.clear();
                    return;
                }
                let dup = self
                    .block_edit
                    .as_ref()
                    .is_some_and(|e| e.attdefs.iter().any(|(_, t, _)| *t == up));
                if text.chars().any(char::is_whitespace) {
                    self.log.push("A tag cannot contain spaces.".to_string());
                } else if dup {
                    self.log.push(format!("The tag {up} is already defined."));
                } else {
                    op.tag = up;
                    op.stage = Stage::AttDefault;
                }
            }
            Stage::AttDefault => {
                op.default = text.to_string();
                op.stage = Stage::AttPoint;
            }
            Stage::AttPoint => match parse_point(text) {
                Some(p) => {
                    let geometry = Entity::Text {
                        at: Point2::new(p[0], p[1]),
                        value: op.tag.clone(),
                        height: 2.5,
                        rotation_deg: 0.0,
                    };
                    if let Some(h) = self.add_block_entity(geometry, "0") {
                        if let Some(e) = self.block_edit.as_mut() {
                            e.attdefs.push((h, op.tag.clone(), op.default.clone()));
                        }
                    }
                    self.after_change();
                    self.prompt.clear();
                    return;
                }
                None if text.is_empty() => {
                    self.prompt.clear();
                    return;
                }
                None => self.log.push("Point required.".to_string()),
            },
            Stage::AttPick => {
                if text.is_empty() {
                    self.prompt.clear();
                    return;
                }
                self.log.push("Click a block, or press Enter.".to_string());
            }
            Stage::AttValue => {
                if let Some((tag, cur)) = op.attrs.get(op.entered.len()).cloned() {
                    let value = if text.is_empty() {
                        cur
                    } else {
                        text.to_string()
                    };
                    op.entered.push((tag, value));
                }
                if op.entered.len() == op.attrs.len() {
                    let index = op.insert;
                    let changes: Vec<(String, String)> = op
                        .entered
                        .iter()
                        .zip(&op.attrs)
                        .filter(|(a, b)| a.1 != b.1)
                        .map(|(a, _)| a.clone())
                        .collect();
                    if let Some(doc) = self.session.document_mut() {
                        let (res, ok) = doc.change_blocks_checked(|lib| {
                            for (tag, value) in &changes {
                                lib.edit_attribute(index, tag, value)?;
                            }
                            Ok::<(), mcad_cmd::blockcmd::BlockCmdError>(())
                        });
                        match (res, ok) {
                            (Ok(()), Ok(())) => self
                                .log
                                .push(format!("{} attribute(s) changed.", changes.len())),
                            (Err(e), _) => self.log.push(e.to_string()),
                            (_, Err(e)) => self.log.push(e),
                        }
                    }
                    self.after_change();
                    self.prompt.clear();
                    return;
                }
            }
        }
        self.block_pending(op);
    }

    /// Opens a block: its items are drawn as entities. False if the block is not defined.
    fn block_open(&mut self, name: &str) -> bool {
        let Some(items) = self
            .document()
            .and_then(|d| d.blocks.items(name).map(<[BlockItem]>::to_vec))
        else {
            return false;
        };
        let before = self.block_entities();
        let mut edit = Edit {
            name: name.to_string(),
            before,
            ..Edit::default()
        };
        for item in items {
            match item {
                BlockItem::Entity(g) => {
                    self.add_block_entity(g, "0");
                }
                BlockItem::Layered { geometry, layer } => {
                    self.add_block_entity(geometry, &layer);
                }
                BlockItem::AttDef { tag, default, at } => {
                    let g = Entity::Text {
                        at,
                        value: tag.clone(),
                        height: 2.5,
                        rotation_deg: 0.0,
                    };
                    if let Some(h) = self.add_block_entity(g, "0") {
                        edit.attdefs.push((h, tag, default));
                    }
                }
                other @ BlockItem::Insert(_) => edit.kept.push(other),
            }
        }
        self.log.push(format!(
            "Block \"{name}\" is open. Edit it, then BSAVE or BCLOSE."
        ));
        self.block_edit = Some(edit);
        self.after_change();
        true
    }

    /// Writes the entities added since BEDIT back into the block; closes the editor if asked.
    fn block_save(&mut self, close: bool) {
        let Some(edit) = self.block_edit.clone() else {
            return;
        };
        let mut items: Vec<BlockItem> = Vec::new();
        let mut mine: Vec<Handle> = Vec::new();
        if let Some(doc) = self.document() {
            for rec in doc.db.objects() {
                let ObjectKind::Entity {
                    geometry, layer, ..
                } = &rec.kind
                else {
                    continue;
                };
                if rec.owner.is_some() || edit.before.contains(&rec.handle) {
                    continue;
                }
                mine.push(rec.handle);
                if let Some((_, tag, default)) =
                    edit.attdefs.iter().find(|(h, _, _)| *h == rec.handle)
                {
                    if let Entity::Text { at, .. } = geometry {
                        items.push(BlockItem::AttDef {
                            tag: tag.clone(),
                            default: default.clone(),
                            at: *at,
                        });
                    }
                } else if layer == "0" {
                    items.push(BlockItem::Entity(geometry.clone()));
                } else {
                    items.push(BlockItem::Layered {
                        geometry: geometry.clone(),
                        layer: layer.clone(),
                    });
                }
            }
        }
        items.extend(edit.kept.iter().cloned());
        let name = edit.name.clone();
        let Some(doc) = self.session.document_mut() else {
            return;
        };
        let (res, ok) = doc.change_blocks_checked(|lib| lib.define(&name, items));
        match (res, ok) {
            (Ok(_), Ok(())) => {
                self.log.push(format!("Block \"{name}\" saved."));
                if close {
                    self.block_close();
                }
            }
            (Err(e), _) => self.log.push(e.to_string()),
            (_, Err(e)) => self.log.push(e),
        }
        self.after_change();
    }

    /// Removes the editing copies and closes the editor without saving.
    fn block_close(&mut self) {
        let Some(edit) = self.block_edit.take() else {
            return;
        };
        let mine: Vec<Handle> = self
            .block_entities()
            .into_iter()
            .filter(|h| !edit.before.contains(h))
            .collect();
        if let Some(doc) = self.session.document_mut() {
            for h in mine {
                let mut txn = Transaction::new();
                if txn.erase(&mut doc.db, h).is_ok() {
                    txn.commit(&mut doc.history);
                    doc.record_db_change();
                }
            }
        }
        self.set_selected(Vec::new());
        self.log.push("Block editor closed.".to_string());
        self.after_change();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcad_geom::LineSeg;

    fn line(a: P, b: P) -> Entity {
        Entity::Line(LineSeg {
            a: Point2::new(a[0], a[1]),
            b: Point2::new(b[0], b[1]),
        })
    }

    fn app_with_block() -> App {
        let mut a = App::new();
        a.add_entity(line([0.0, 0.0], [2.0, 0.0]));
        for l in ["BLOCK", "DOOR", "0,0", "-1,-1 5,5", ""] {
            a.submit(l);
        }
        a
    }

    fn drawn_count(a: &App, owner_only: bool) -> usize {
        a.document().map_or(0, |d| {
            d.db.objects()
                .filter(|r| {
                    matches!(r.kind, ObjectKind::Entity { .. }) && r.owner.is_some() == owner_only
                })
                .count()
        })
    }

    #[test]
    fn bedit_edits_a_block_and_redraws_its_inserts() {
        let mut a = App::new();
        a.add_entity(line([0.0, 0.0], [2.0, 0.0]));
        for l in ["BLOCK", "DOOR", "0,0", "-1,-1 5,5", ""] {
            a.submit(l);
        }
        for l in ["INSERT", "DOOR", "10,10", "", ""] {
            a.submit(l);
        }
        assert_eq!(drawn_count(&a, true), 1, "{:?}", a.log);
        a.submit("BEDIT");
        a.submit("DOOR");
        assert!(a.block_edit.is_some(), "{:?}", a.log);
        a.add_entity(line([0.0, 1.0], [2.0, 1.0]));
        a.submit("BCLOSE");
        a.submit("Y");
        assert!(a.block_edit.is_none());
        assert_eq!(drawn_count(&a, true), 2, "{:?}", a.log);
        // The editing copies were removed; the original line and the insert's drawing remain.
        assert_eq!(drawn_count(&a, false), 1);
    }

    #[test]
    fn attdef_and_eattedit_set_an_attribute_value() {
        let mut a = app_with_block();
        for l in [
            "BEDIT", "DOOR", "ATTDEF", "NUM", "101", "1,1", "BSAVE", "BCLOSE", "N",
        ] {
            a.submit(l);
        }
        assert_eq!(
            a.document().map(|d| d.blocks.attdef_tags("DOOR")),
            Some(vec!["NUM".to_string()]),
            "{:?}",
            a.log
        );
        for l in ["INSERT", "DOOR", "10,10", "", ""] {
            a.submit(l);
        }
        let child = a
            .document()
            .and_then(|d| d.db.objects().find(|r| r.owner.is_some()).map(|r| r.handle))
            .expect("a drawn child");
        a.set_selected(vec![child]);
        a.submit("EATTEDIT");
        assert!(a.prompt.contains("NUM"), "{}", a.prompt);
        a.submit("202");
        let attrs = a.document().and_then(|d| d.blocks.attributes(0).ok());
        assert_eq!(attrs, Some(vec![("NUM".to_string(), "202".to_string())]));
    }
}
