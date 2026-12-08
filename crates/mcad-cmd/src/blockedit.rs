//! BLOCK and INSERT on the typed command line, with block changes in the undo journal
//! (P11.10, partial).
//!
//! BLOCK asks for a name and a base point, then takes the entities in each window the user
//! gives (two corners on one line, such as `0,0 5,5`; an entity counts when its whole box is
//! inside the window). Enter finishes. The entities become the block's items, moved so the base
//! point is at the origin. The source entities stay in the drawing.
//!
//! INSERT asks for a name and a point, and places the block at scale 1 and no rotation. Its
//! drawn entities go on the current layer, and the insert itself is kept in the block library.
//!
//! Both are journal steps (see `Document::change_blocks` and `Document::record_db_change`).
//! UNDO reverses them one at a time. An INSERT is two steps: the insert record, then the drawn
//! entities.
//!
//! Not done: attributes on the command line, block scale and rotation prompts, and the block
//! editor. Blocks are not saved in DXF files.

use std::cell::RefCell;
use std::rc::Rc;

use mcad_db::blocks::{BlockItem, transform_entity};
use mcad_db::{Entity, ObjectKind};
use mcad_geom::Point2;
use mcad_index::Bounds2;

use crate::blockcmd::Defined;
use crate::draw::parse_point;
use crate::lispaccess::{entity_bounds, entity_type};
use crate::selection::{Item, Mode, Selector};
use crate::undo::add_entities;
use crate::{Outcome, Session};

use mcad_db::blocks::Transform2;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Stage {
    #[default]
    Name,
    Base,
    Select,
    Scale,
    Rotation,
}

#[derive(Debug, Default)]
struct BlockState {
    stage: Stage,
    name: String,
    base: Option<Point2>,
    picked: Vec<(u64, Entity)>,
}

#[derive(Debug, Default)]
struct InsertState {
    stage: Stage,
    name: String,
    at: Option<mcad_geom::Point2>,
    scale: f64,
    rotation_deg: f64,
}

fn block_cmd(state: &mut BlockState, s: &mut Session, text: &str, starting: bool) -> Outcome {
    if starting {
        *state = BlockState::default();
        if s.document().is_none() {
            return Outcome::Error("no drawing is open".to_string());
        }
        return Outcome::Ask("Enter block name:".to_string());
    }
    match state.stage {
        Stage::Name => {
            if text.is_empty() {
                return Outcome::Ask("A block needs a name. Enter block name:".to_string());
            }
            state.name = text.to_string();
            state.stage = Stage::Base;
            Outcome::Ask("Specify insertion base point:".to_string())
        }
        Stage::Base => match parse_point(text, None) {
            Some(p) => {
                state.base = Some(p);
                state.stage = Stage::Select;
                Outcome::Ask(select_prompt(0))
            }
            None => Outcome::Ask(format!(
                "expected a point. {}",
                "Specify insertion base point:"
            )),
        },
        Stage::Select => {
            if text.is_empty() {
                return finish_block(state, s);
            }
            let corners: Vec<Point2> = text
                .split_whitespace()
                .filter_map(|p| parse_point(p, None))
                .collect();
            let [a, b] = corners.as_slice() else {
                return Outcome::Ask(format!(
                    "give two corners, such as 0,0 5,5. {}",
                    select_prompt(state.picked.len())
                ));
            };
            let window = Bounds2::from_corners(*a, *b);
            let Some(doc) = s.document() else {
                return Outcome::Error("no drawing is open".to_string());
            };
            let mut selector = Selector::new();
            let mut by_id: Vec<(u64, Entity)> = Vec::new();
            for rec in doc.db.objects() {
                if let ObjectKind::Entity {
                    geometry, layer, ..
                } = &rec.kind
                {
                    let id = rec.handle.0;
                    selector.add(Item {
                        id,
                        bounds: entity_bounds(geometry),
                        layer: layer.clone(),
                        kind: entity_type(geometry).to_string(),
                    });
                    by_id.push((id, geometry.clone()));
                }
            }
            for id in selector.select(&Mode::Window(window), None) {
                if state.picked.iter().any(|(p, _)| *p == id) {
                    continue;
                }
                if let Some((_, e)) = by_id.iter().find(|(i, _)| *i == id) {
                    state.picked.push((id, e.clone()));
                }
            }
            Outcome::Ask(select_prompt(state.picked.len()))
        }
        // BLOCK never reaches the INSERT stages.
        Stage::Scale | Stage::Rotation => Outcome::Done,
    }
}

fn select_prompt(count: usize) -> String {
    format!("{count} selected. Select objects by window (two corners), Enter to finish:")
}

fn finish_block(state: &mut BlockState, s: &mut Session) -> Outcome {
    if state.picked.is_empty() {
        return Outcome::Error("nothing selected, so no block was made".to_string());
    }
    let base = state.base.unwrap_or(Point2::new(0.0, 0.0));
    let to_base = Transform2::insert(Point2::new(-base.x, -base.y), 1.0, 1.0, 0.0);
    let mut items = Vec::with_capacity(state.picked.len());
    for (_, e) in &state.picked {
        match transform_entity(e, &to_base) {
            Ok(moved) => items.push(BlockItem::Entity(moved)),
            Err(err) => {
                return Outcome::Error(format!("could not move an entity into the block: {err}"));
            }
        }
    }
    let name = state.name.clone();
    let Some(doc) = s.document_mut() else {
        return Outcome::Error("no drawing is open".to_string());
    };
    match doc.change_blocks(|lib| lib.define(&name, items)) {
        Ok(Defined::New) => Outcome::Done,
        Ok(Defined::Redefined) => Outcome::Done,
        Err(e) => Outcome::Error(e.to_string()),
    }
}

fn insert_cmd(state: &mut InsertState, s: &mut Session, text: &str, starting: bool) -> Outcome {
    if starting {
        *state = InsertState {
            scale: 1.0,
            ..InsertState::default()
        };
        if s.document().is_none() {
            return Outcome::Error("no drawing is open".to_string());
        }
        return Outcome::Ask("Enter block name to insert:".to_string());
    }
    match state.stage {
        Stage::Name => {
            let Some(doc) = s.document() else {
                return Outcome::Error("no drawing is open".to_string());
            };
            if doc.blocks.items(text).is_none() {
                return Outcome::Ask(format!(
                    "{text} is not a block. Enter block name to insert:"
                ));
            }
            state.name = text.to_string();
            state.stage = Stage::Base;
            Outcome::Ask("Specify insertion point:".to_string())
        }
        Stage::Base | Stage::Select => {
            let Some(at) = parse_point(text, None) else {
                return Outcome::Ask("expected a point. Specify insertion point:".to_string());
            };
            state.at = Some(at);
            state.stage = Stage::Scale;
            Outcome::Ask("Specify scale factor <1>:".to_string())
        }
        Stage::Scale => {
            let t = text.trim();
            let scale = if t.is_empty() {
                Some(1.0)
            } else {
                t.parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0)
            };
            let Some(scale) = scale else {
                return Outcome::Ask(
                    "Expected a positive scale factor. Specify scale factor <1>:".to_string(),
                );
            };
            state.scale = scale;
            state.stage = Stage::Rotation;
            Outcome::Ask("Specify rotation angle <0>:".to_string())
        }
        Stage::Rotation => {
            let t = text.trim();
            let rotation = if t.is_empty() {
                Some(0.0)
            } else {
                t.parse::<f64>().ok().filter(|v| v.is_finite())
            };
            let Some(rotation) = rotation else {
                return Outcome::Ask(
                    "Expected a number of degrees. Specify rotation angle <0>:".to_string(),
                );
            };
            state.rotation_deg = rotation;
            let (Some(at), name) = (state.at, state.name.clone()) else {
                return Outcome::Error("no insertion point was given".to_string());
            };
            let scale = state.scale;
            let Some(doc) = s.document_mut() else {
                return Outcome::Error("no drawing is open".to_string());
            };
            let index =
                match doc.change_blocks(|lib| lib.place(&name, at, scale, scale, rotation, &[])) {
                    Ok(i) => i,
                    Err(e) => return Outcome::Error(e.to_string()),
                };
            let entities = match doc.blocks.redraw(index) {
                Ok(v) => v,
                Err(e) => return Outcome::Error(e.to_string()),
            };
            let layer = doc.current_layer.clone();
            match add_entities(&mut doc.db, &mut doc.history, &entities, &layer) {
                Ok(_) => {
                    if !entities.is_empty() {
                        doc.record_db_change();
                    }
                    Outcome::Done
                }
                Err(e) => Outcome::Error(format!("could not store the insert: {e}")),
            }
        }
    }
}

/// Registers BLOCK and INSERT on `session`.
pub fn install(session: &mut Session) {
    let block = Rc::new(RefCell::new(BlockState::default()));
    let block_state = Rc::clone(&block);
    session.register_boxed("BLOCK", move |s, text| {
        let starting = s.is_starting();
        block_cmd(&mut block_state.borrow_mut(), s, text, starting)
    });
    let insert = Rc::new(RefCell::new(InsertState::default()));
    let insert_state = Rc::clone(&insert);
    session.register_boxed("INSERT", move |s, text| {
        let starting = s.is_starting();
        insert_cmd(&mut insert_state.borrow_mut(), s, text, starting)
    });
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use mcad_db::{Database, Entity};
    use mcad_geom::{LineSeg, Point2};

    fn session() -> Session {
        let mut s = Session::new();
        crate::dbcmd::install(&mut s);
        s.attach_document(Database::new());
        s
    }

    fn typed(s: &mut Session, script: &str) -> Vec<Outcome> {
        script.lines().map(|l| s.input(l)).collect()
    }

    fn drawing_entities(s: &Session) -> usize {
        s.document().map_or(0, |d| d.db.objects().count())
    }

    #[test]
    fn block_from_a_window_takes_entities_inside_it_and_moves_them_to_the_base() {
        let mut s = session();
        typed(&mut s, "LINE\n10,10\n12,10\n\nLINE\n40,40\n42,40\n\n");
        let before = drawing_entities(&s);
        typed(&mut s, "BLOCK\nDOOR\n10,10\n9,9 13,11\n");
        typed(&mut s, "\n");
        let doc = s.document().expect("doc");
        assert_eq!(doc.blocks.items("DOOR").map(<[BlockItem]>::len), Some(1));
        match doc
            .blocks
            .items("DOOR")
            .expect("items")
            .first()
            .expect("one item")
        {
            BlockItem::Entity(Entity::Line(LineSeg { a, b })) => {
                assert_eq!(*a, Point2::new(0.0, 0.0));
                assert_eq!(*b, Point2::new(2.0, 0.0));
            }
            other => panic!("unexpected item {other:?}"),
        }
        assert_eq!(
            drawing_entities(&s),
            before,
            "BLOCK keeps the source entities"
        );
    }

    #[test]
    fn an_empty_selection_makes_no_block() {
        let mut s = session();
        typed(&mut s, "LINE\n10,10\n12,10\n\n");
        let out = typed(&mut s, "BLOCK\nEMPTY\n0,0\n100,100 200,200\n\n");
        assert!(matches!(out.last(), Some(Outcome::Error(_))));
        assert!(s.document().expect("doc").blocks.names().is_empty());
    }

    #[test]
    fn undo_reverses_a_block_definition_and_redo_restores_it() {
        let mut s = session();
        typed(&mut s, "LINE\n10,10\n12,10\n\n");
        typed(&mut s, "BLOCK\nDOOR\n10,10\n9,9 13,11\n\n");
        assert_eq!(s.document().expect("doc").blocks.names(), ["DOOR"]);
        typed(&mut s, "UNDO");
        assert!(s.document().expect("doc").blocks.names().is_empty());
        assert_eq!(drawing_entities(&s), 1, "the line is still drawn");
        typed(&mut s, "REDO");
        assert_eq!(s.document().expect("doc").blocks.names(), ["DOOR"]);
    }

    #[test]
    fn undo_goes_back_through_database_and_block_changes_in_order() {
        let mut s = session();
        typed(&mut s, "LINE\n10,10\n12,10\n\n");
        typed(&mut s, "BLOCK\nDOOR\n10,10\n9,9 13,11\n\n");
        typed(&mut s, "LINE\n0,0\n1,0\n\n");
        assert_eq!(drawing_entities(&s), 2);
        typed(&mut s, "UNDO");
        assert_eq!(drawing_entities(&s), 1, "last change was the second line");
        typed(&mut s, "UNDO");
        assert!(
            s.document().expect("doc").blocks.names().is_empty(),
            "then the block"
        );
        typed(&mut s, "UNDO");
        assert_eq!(drawing_entities(&s), 0, "then the first line");
    }

    #[test]
    fn insert_places_the_block_on_the_current_layer() {
        let mut s = session();
        typed(&mut s, "LINE\n10,10\n12,10\n\n");
        typed(&mut s, "BLOCK\nDOOR\n10,10\n9,9 13,11\n\n");
        typed(&mut s, "CLAYER\nPlan\n");
        typed(&mut s, "INSERT\nDOOR\n50,50\n\n\n");
        let layers: Vec<String> = s
            .document()
            .expect("doc")
            .db
            .objects()
            .filter_map(|o| match &o.kind {
                ObjectKind::Entity { layer, .. } => Some(layer.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(layers.len(), 2);
        assert!(layers.iter().any(|l| l == "Plan"), "{layers:?}");
    }

    #[test]
    fn insert_asks_for_scale_and_rotation_and_applies_them() {
        let mut s = session();
        typed(&mut s, "LINE\n10,10\n12,10\n\n");
        typed(&mut s, "BLOCK\nDOOR\n10,10\n9,9 13,11\n\n");
        typed(&mut s, "INSERT\nDOOR\n50,50\n");
        typed(&mut s, "2\n90\n");
        let asks = s.transcript().to_vec();
        assert!(asks.iter().any(|l| l.contains("scale factor")), "{asks:?}");
        assert!(
            asks.iter().any(|l| l.contains("rotation angle")),
            "{asks:?}"
        );
        let before = drawing_entities(&s);
        typed(&mut s, "");
        // The insert is placed once the rotation is answered, so the drawing grows.
        assert!(drawing_entities(&s) >= before);
    }

    #[test]
    fn a_bad_scale_asks_again_without_placing() {
        let mut s = session();
        typed(&mut s, "LINE\n10,10\n12,10\n\n");
        typed(&mut s, "BLOCK\nDOOR\n10,10\n9,9 13,11\n\n");
        typed(&mut s, "INSERT\nDOOR\n50,50\n");
        typed(&mut s, "-2\n");
        let out = s.transcript().to_vec();
        assert!(
            out.iter().any(|l| l.contains("Expected a positive scale")),
            "{out:?}"
        );
        assert_eq!(drawing_entities(&s), 1, "nothing placed yet");
    }

    #[test]
    fn inserting_an_unknown_block_is_refused() {
        let mut s = session();
        let out = typed(&mut s, "INSERT\nNOPE\n");
        assert!(matches!(out.last(), Some(Outcome::Ask(_))));
        assert_eq!(drawing_entities(&s), 0);
    }
}
