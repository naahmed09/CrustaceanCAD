//! Block commands: BLOCK, INSERT, WBLOCK, BEDIT and redefinition (P7.1, partial).
//!
//! - [`BlockLibrary`] holds the block definitions of a drawing. Names are case-blind
//!   and stored upper-case. Names may not contain the characters AutoCAD forbids.
//! - BLOCK defines a block from items (`define`). Defining an existing name redefines it.
//!   Inserts look the block up by name when they are expanded, so every insert of a
//!   redefined block shows the new definition, including inserts nested in other blocks.
//! - INSERT expands a block at a point with scale and rotation (`insert`) through
//!   `mcad_db::blocks::expand`.
//! - WBLOCK copies a definition into another library (`wblock`), which stands in for a
//!   separate drawing file.
//! - BEDIT opens one definition for editing in a working copy (`begin_edit`). `add_to_edit`
//!   adds items, `commit_edit` replaces the definition, `cancel_edit` discards the copy.
//!
//! The library is not yet part of the drawing's undo journal, so these changes cannot be
//! undone with U. The script runner (`run_script`) reads a short text form of these commands.
//!
//! Not done: BLOCK from selected drawing entities, attribute editing (ATTDEF, ATTEDIT,
//! ATTSYNC is P7.2), saving the library into the drawing file, and the block editor's
//! palette and grips. Whether redefining a block updates inserts exactly as AutoCAD does
//! (including the warnings it gives) needs AutoCAD to check: **unvalidated**.

use std::collections::BTreeMap;

use mcad_db::Entity;
use mcad_db::blocks::{BlockError, BlockItem, InsertSpec, expand};
use mcad_geom::{Circle2, LineSeg, Point2};

/// Characters AutoCAD does not allow in block names.
const FORBIDDEN: &[char] = &['<', '>', '/', '\\', '"', ':', ';', '?', '*', '|', '=', '`'];

/// Errors from block commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockCmdError {
    /// The name is empty or contains a forbidden character.
    BadName(String),
    /// No block has this name.
    Undefined(String),
    /// BEDIT is already open on a block.
    AlreadyEditing(String),
    /// No block is open for editing.
    NotEditing,
    /// The block could not be expanded (see [`BlockError`]).
    Expand(BlockError),
}

impl std::fmt::Display for BlockCmdError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadName(n) => write!(f, "'{n}' is not a valid block name"),
            Self::Undefined(n) => write!(f, "no block named {n}"),
            Self::AlreadyEditing(n) => write!(f, "block {n} is already open in the block editor"),
            Self::NotEditing => write!(f, "no block is open in the block editor"),
            Self::Expand(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for BlockCmdError {}

impl From<BlockError> for BlockCmdError {
    fn from(e: BlockError) -> Self {
        Self::Expand(e)
    }
}

/// Whether a BLOCK created a new definition or redefined one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Defined {
    /// The name was new.
    New,
    /// The name existed and its definition was replaced.
    Redefined,
}

/// The block definitions of a drawing, with at most one block open in BEDIT.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BlockLibrary {
    defs: BTreeMap<String, Vec<BlockItem>>,
    editing: Option<(String, Vec<BlockItem>)>,
}

fn normalise(name: &str) -> Result<String, BlockCmdError> {
    let n = name.trim().to_ascii_uppercase();
    if n.is_empty() || n.chars().any(|c| FORBIDDEN.contains(&c) || c.is_control()) {
        return Err(BlockCmdError::BadName(name.to_string()));
    }
    Ok(n)
}

impl BlockLibrary {
    /// Defines a block (BLOCK). Redefining an existing name replaces its items.
    ///
    /// # Errors
    /// [`BlockCmdError::BadName`] for an invalid name.
    pub fn define(&mut self, name: &str, items: Vec<BlockItem>) -> Result<Defined, BlockCmdError> {
        let n = normalise(name)?;
        let existed = self.defs.insert(n, items).is_some();
        Ok(if existed {
            Defined::Redefined
        } else {
            Defined::New
        })
    }

    /// The items of a block, if defined.
    #[must_use]
    pub fn items(&self, name: &str) -> Option<&[BlockItem]> {
        self.defs
            .get(&name.trim().to_ascii_uppercase())
            .map(Vec::as_slice)
    }

    /// Names of all defined blocks, in order.
    #[must_use]
    pub fn names(&self) -> Vec<&str> {
        self.defs.keys().map(String::as_str).collect()
    }

    /// Inserts a block (INSERT) and returns the world-space entities it draws.
    ///
    /// # Errors
    /// [`BlockCmdError::Undefined`] when the block is not defined, or an expansion error.
    pub fn insert(
        &self,
        name: &str,
        at: Point2,
        sx: f64,
        sy: f64,
        rotation_deg: f64,
    ) -> Result<Vec<Entity>, BlockCmdError> {
        let n = name.trim().to_ascii_uppercase();
        if !self.defs.contains_key(&n) {
            return Err(BlockCmdError::Undefined(n));
        }
        let spec = InsertSpec {
            block: n,
            at,
            sx,
            sy,
            rotation_deg,
            rows: 1,
            cols: 1,
            row_spacing: 0.0,
            col_spacing: 0.0,
            attribs: BTreeMap::new(),
        };
        Ok(expand(&self.defs, &spec)?)
    }

    /// Copies a block into another library (WBLOCK), under `new_name`.
    ///
    /// # Errors
    /// [`BlockCmdError::Undefined`] or [`BlockCmdError::BadName`].
    pub fn wblock(
        &self,
        name: &str,
        into: &mut BlockLibrary,
        new_name: &str,
    ) -> Result<(), BlockCmdError> {
        let items = self
            .items(name)
            .ok_or_else(|| BlockCmdError::Undefined(name.trim().to_ascii_uppercase()))?
            .to_vec();
        into.define(new_name, items)?;
        Ok(())
    }

    /// Opens a block for editing (BEDIT). Only one block is open at a time.
    ///
    /// # Errors
    /// [`BlockCmdError::Undefined`] or [`BlockCmdError::AlreadyEditing`].
    pub fn begin_edit(&mut self, name: &str) -> Result<(), BlockCmdError> {
        if let Some((open, _)) = &self.editing {
            return Err(BlockCmdError::AlreadyEditing(open.clone()));
        }
        let n = name.trim().to_ascii_uppercase();
        let items = self
            .defs
            .get(&n)
            .ok_or_else(|| BlockCmdError::Undefined(n.clone()))?
            .clone();
        self.editing = Some((n, items));
        Ok(())
    }

    /// Adds an item to the block open in BEDIT.
    ///
    /// # Errors
    /// [`BlockCmdError::NotEditing`].
    pub fn add_to_edit(&mut self, item: BlockItem) -> Result<(), BlockCmdError> {
        match &mut self.editing {
            Some((_, items)) => {
                items.push(item);
                Ok(())
            }
            None => Err(BlockCmdError::NotEditing),
        }
    }

    /// Saves the block open in BEDIT and closes the editor (the working copy replaces
    /// the definition, as a redefinition).
    ///
    /// # Errors
    /// [`BlockCmdError::NotEditing`].
    pub fn commit_edit(&mut self) -> Result<(), BlockCmdError> {
        let (name, items) = self.editing.take().ok_or(BlockCmdError::NotEditing)?;
        self.defs.insert(name, items);
        Ok(())
    }

    /// Discards the working copy and closes the editor.
    ///
    /// # Errors
    /// [`BlockCmdError::NotEditing`].
    pub fn cancel_edit(&mut self) -> Result<(), BlockCmdError> {
        self.editing
            .take()
            .map(|_| ())
            .ok_or(BlockCmdError::NotEditing)
    }

    /// Whether a block is open in BEDIT.
    #[must_use]
    pub fn editing(&self) -> Option<&str> {
        self.editing.as_ref().map(|(n, _)| n.as_str())
    }
}

/// Runs a short block script. Lines:
/// - `BLOCK name` starts a definition; `LINE x1 y1 x2 y2` and `CIRCLE cx cy r` add to it;
///   `ENDBLOCK` defines it.
/// - `INSERT name x y sx sy rot` returns its entities into `out`.
/// - `WBLOCK name newname` copies a block into `copy`.
/// - `BEDIT name`, then `LINE`/`CIRCLE` lines, then `BEDITSAVE` or `BEDITCANCEL`.
///
/// Blank lines and lines starting with `;` are skipped.
///
/// # Errors
/// A message naming the line that failed.
pub fn run_script(
    lib: &mut BlockLibrary,
    copy: &mut BlockLibrary,
    out: &mut Vec<Entity>,
    script: &str,
) -> Result<(), String> {
    let mut pending: Option<(String, Vec<BlockItem>)> = None;
    for raw in script.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        let fail = |m: &str| format!("{m}: {line}");
        let parts: Vec<&str> = line.split_whitespace().collect();
        let num = |i: usize| -> Result<f64, String> {
            parts
                .get(i)
                .and_then(|v| v.parse::<f64>().ok())
                .ok_or_else(|| fail("expected a number"))
        };
        let item_for = |pending_items: &mut Vec<BlockItem>| -> Result<(), String> {
            match parts.first().copied() {
                Some("LINE") => {
                    let e = Entity::Line(LineSeg {
                        a: Point2::new(num(1)?, num(2)?),
                        b: Point2::new(num(3)?, num(4)?),
                    });
                    pending_items.push(BlockItem::Entity(e));
                    Ok(())
                }
                Some("CIRCLE") => {
                    let e = Entity::Circle(Circle2 {
                        center: Point2::new(num(1)?, num(2)?),
                        radius: num(3)?,
                    });
                    pending_items.push(BlockItem::Entity(e));
                    Ok(())
                }
                _ => Err(fail("unknown command")),
            }
        };
        match parts
            .first()
            .copied()
            .map(str::to_ascii_uppercase)
            .as_deref()
        {
            Some("BLOCK") => {
                let name = parts.get(1).ok_or_else(|| fail("BLOCK needs a name"))?;
                pending = Some(((*name).to_string(), Vec::new()));
            }
            Some("ENDBLOCK") => {
                let (name, items) = pending
                    .take()
                    .ok_or_else(|| fail("ENDBLOCK without BLOCK"))?;
                lib.define(&name, items).map_err(|e| fail(&e.to_string()))?;
            }
            Some("LINE") | Some("CIRCLE") => {
                if let Some((_, items)) = pending.as_mut() {
                    item_for(items)?;
                } else if lib.editing().is_some() {
                    let mut items = Vec::new();
                    item_for(&mut items)?;
                    for it in items {
                        lib.add_to_edit(it).map_err(|e| fail(&e.to_string()))?;
                    }
                } else {
                    return Err(fail("geometry outside a BLOCK or BEDIT"));
                }
            }
            Some("INSERT") => {
                let name = parts.get(1).ok_or_else(|| fail("INSERT needs a name"))?;
                let at = Point2::new(num(2)?, num(3)?);
                let ents = lib
                    .insert(name, at, num(4)?, num(5)?, num(6)?)
                    .map_err(|e| fail(&e.to_string()))?;
                out.extend(ents);
            }
            Some("WBLOCK") => {
                let name = parts.get(1).ok_or_else(|| fail("WBLOCK needs a name"))?;
                let new = parts
                    .get(2)
                    .ok_or_else(|| fail("WBLOCK needs a new name"))?;
                lib.wblock(name, copy, new)
                    .map_err(|e| fail(&e.to_string()))?;
            }
            Some("BEDIT") => {
                let name = parts.get(1).ok_or_else(|| fail("BEDIT needs a name"))?;
                lib.begin_edit(name).map_err(|e| fail(&e.to_string()))?;
            }
            Some("BEDITSAVE") => lib.commit_edit().map_err(|e| fail(&e.to_string()))?,
            Some("BEDITCANCEL") => lib.cancel_edit().map_err(|e| fail(&e.to_string()))?,
            _ => return Err(fail("unknown command")),
        }
    }
    if pending.is_some() {
        return Err("BLOCK without ENDBLOCK at end of script".to_string());
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn line(x: f64) -> BlockItem {
        BlockItem::Entity(Entity::Line(LineSeg {
            a: Point2::new(x, 0.0),
            b: Point2::new(x + 1.0, 0.0),
        }))
    }

    fn run(script: &str) -> (BlockLibrary, BlockLibrary, Vec<Entity>, Result<(), String>) {
        let mut lib = BlockLibrary::default();
        let mut copy = BlockLibrary::default();
        let mut out = Vec::new();
        let r = run_script(&mut lib, &mut copy, &mut out, script);
        (lib, copy, out, r)
    }

    #[test]
    fn names_are_case_blind_and_forbidden_characters_are_refused() {
        let mut lib = BlockLibrary::default();
        assert_eq!(lib.define("door", vec![line(0.0)]), Ok(Defined::New));
        assert!(lib.items("DOOR").is_some());
        assert_eq!(lib.define("Door", vec![]), Ok(Defined::Redefined));
        assert!(matches!(
            lib.define("a|b", vec![]),
            Err(BlockCmdError::BadName(_))
        ));
        assert!(matches!(
            lib.define("  ", vec![]),
            Err(BlockCmdError::BadName(_))
        ));
    }

    #[test]
    fn insert_scales_rotates_and_moves_the_block() {
        let mut lib = BlockLibrary::default();
        lib.define("L", vec![line(0.0)]).expect("define");
        let ents = lib
            .insert("L", Point2::new(10.0, 0.0), 2.0, 2.0, 90.0)
            .expect("insert");
        let Entity::Line(s) = &ents[0] else {
            panic!("line expected")
        };
        // (0,0)-(1,0) scaled by 2, rotated 90 degrees, then moved to (10,0).
        assert!((s.a.x - 10.0).abs() < 1e-9 && s.a.y.abs() < 1e-9);
        assert!((s.b.x - 10.0).abs() < 1e-9 && (s.b.y - 2.0).abs() < 1e-9);
        assert!(matches!(
            lib.insert("NOPE", Point2::new(0.0, 0.0), 1.0, 1.0, 0.0),
            Err(BlockCmdError::Undefined(_))
        ));
    }

    #[test]
    fn redefining_a_block_changes_every_insert_of_it_and_of_blocks_that_nest_it() {
        let mut lib = BlockLibrary::default();
        lib.define("INNER", vec![line(0.0)]).expect("define");
        lib.define(
            "OUTER",
            vec![BlockItem::Insert(InsertSpec {
                block: "INNER".into(),
                at: Point2::new(5.0, 0.0),
                sx: 1.0,
                sy: 1.0,
                rotation_deg: 0.0,
                rows: 1,
                cols: 1,
                row_spacing: 0.0,
                col_spacing: 0.0,
                attribs: BTreeMap::new(),
            })],
        )
        .expect("define");
        assert_eq!(
            lib.insert("OUTER", Point2::new(0.0, 0.0), 1.0, 1.0, 0.0)
                .expect("insert")
                .len(),
            1
        );
        lib.define("INNER", vec![line(0.0), line(3.0)])
            .expect("redefine");
        assert_eq!(
            lib.insert("OUTER", Point2::new(0.0, 0.0), 1.0, 1.0, 0.0)
                .expect("insert")
                .len(),
            2
        );
    }

    #[test]
    fn bedit_saves_or_discards_one_block_at_a_time() {
        let mut lib = BlockLibrary::default();
        lib.define("A", vec![line(0.0)]).expect("define");
        lib.define("B", vec![]).expect("define");
        lib.begin_edit("A").expect("open");
        assert_eq!(
            lib.begin_edit("B"),
            Err(BlockCmdError::AlreadyEditing("A".into()))
        );
        lib.add_to_edit(line(7.0)).expect("add");
        lib.cancel_edit().expect("cancel");
        assert_eq!(lib.items("A").expect("A").len(), 1);
        lib.begin_edit("A").expect("open");
        lib.add_to_edit(line(7.0)).expect("add");
        lib.commit_edit().expect("save");
        assert_eq!(lib.items("A").expect("A").len(), 2);
        assert_eq!(lib.commit_edit(), Err(BlockCmdError::NotEditing));
    }

    #[test]
    fn wblock_copies_a_block_out_without_touching_the_original() {
        let mut lib = BlockLibrary::default();
        lib.define("WALL", vec![line(0.0)]).expect("define");
        let mut out = BlockLibrary::default();
        lib.wblock("WALL", &mut out, "WALL_COPY").expect("wblock");
        assert_eq!(out.items("WALL_COPY").expect("copy").len(), 1);
        assert_eq!(lib.names(), vec!["WALL"]);
    }

    #[test]
    fn a_script_defines_inserts_redefines_and_exports() {
        let (lib, copy, out, r) = run("; a door made of one line and a circle\n\
             BLOCK DOOR\n\
             LINE 0 0 1 0\n\
             CIRCLE 0 0 1\n\
             ENDBLOCK\n\
             INSERT DOOR 10 0 1 1 0\n\
             WBLOCK DOOR DOOR_OUT\n\
             BEDIT DOOR\n\
             LINE 0 5 1 5\n\
             BEDITSAVE\n\
             INSERT DOOR 0 0 1 1 0\n");
        assert_eq!(r, Ok(()));
        assert_eq!(out.len(), 2 + 3);
        assert_eq!(lib.items("DOOR").expect("door").len(), 3);
        assert_eq!(copy.items("DOOR_OUT").expect("copy").len(), 2);
        assert!(lib.editing().is_none());
    }

    #[test]
    fn script_errors_name_the_line() {
        let (_, _, _, r) = run("BLOCK X\nLINE 0 0 1 0\n");
        assert!(r.is_err());
        let (_, _, _, r) = run("INSERT MISSING 0 0 1 1 0\n");
        assert!(r.expect_err("error").contains("MISSING"));
        let (_, _, _, r) = run("LINE 0 0 1 0\n");
        assert!(r.is_err());
    }
}
