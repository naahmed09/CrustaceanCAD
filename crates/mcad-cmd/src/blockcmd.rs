//! Block commands: BLOCK, INSERT, WBLOCK, BEDIT and redefinition (P7.1, partial).
//!
//! - [`BlockLibrary`] holds the block definitions of a drawing. Names are case-blind
//!   and stored upper-case. Names may not contain the characters the reference application forbids.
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
//! palette and grips. Whether redefining a block updates inserts exactly as the reference application does
//! (including the warnings it gives) needs a reference application to check: **unvalidated**.

use std::collections::BTreeMap;

use mcad_db::Entity;
use mcad_db::blocks::{BlockError, BlockItem, InsertSpec, expand};
use mcad_geom::{Circle2, LineSeg, Point2};

/// Characters the reference application does not allow in block names.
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
    /// An attribute tag is empty or contains a space.
    BadTag(String),
    /// The block already has an attribute definition with this tag.
    DuplicateTag(String),
    /// The block has no attribute definition with this tag.
    UnknownTag(String),
    /// No placed insert has this index.
    NoInsert(usize),
}

impl std::fmt::Display for BlockCmdError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadName(n) => write!(f, "'{n}' is not a valid block name"),
            Self::Undefined(n) => write!(f, "no block named {n}"),
            Self::AlreadyEditing(n) => write!(f, "block {n} is already open in the block editor"),
            Self::NotEditing => write!(f, "no block is open in the block editor"),
            Self::Expand(e) => write!(f, "{e}"),
            Self::BadTag(t) => write!(f, "'{t}' is not a valid attribute tag"),
            Self::DuplicateTag(t) => write!(f, "the block already has attribute {t}"),
            Self::UnknownTag(t) => write!(f, "the block has no attribute {t}"),
            Self::NoInsert(i) => write!(f, "no placed insert number {i}"),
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
    inserts: Vec<InsertSpec>,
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

    /// Builds a library from the definitions and inserts stored in a database (ADR-0016).
    #[must_use]
    pub fn load(defs: BTreeMap<String, Vec<BlockItem>>, inserts: Vec<InsertSpec>) -> Self {
        Self {
            defs,
            editing: None,
            inserts,
        }
    }

    /// Every definition, by name.
    #[must_use]
    pub fn definitions(&self) -> &BTreeMap<String, Vec<BlockItem>> {
        &self.defs
    }

    /// The placed inserts, in the order they were placed.
    #[must_use]
    pub fn inserts(&self) -> &[InsertSpec] {
        &self.inserts
    }

    /// Removes the block definitions that nothing uses (PURGE): not placed, not nested in a
    /// block that is kept, and not open in BEDIT. Returns the removed names.
    pub fn purge_unused(&mut self) -> Vec<String> {
        let mut keep: Vec<String> = self
            .inserts
            .iter()
            .map(|i| i.block.to_ascii_uppercase())
            .collect();
        if let Some((open, _)) = &self.editing {
            keep.push(open.clone());
        }
        let mut i = 0;
        while let Some(name) = keep.get(i).cloned() {
            i += 1;
            for item in self.defs.get(&name).into_iter().flatten() {
                if let BlockItem::Insert(s) = item {
                    let n = s.block.to_ascii_uppercase();
                    if !keep.contains(&n) {
                        keep.push(n);
                    }
                }
            }
        }
        let gone: Vec<String> = self
            .defs
            .keys()
            .filter(|k| !keep.contains(k))
            .cloned()
            .collect();
        for k in &gone {
            self.defs.remove(k);
        }
        gone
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

    /// Adds an attribute definition (ATTDEF) to a block. The tag is upper-cased and must be
    /// unique within the block.
    ///
    /// # Errors
    /// [`BlockCmdError::Undefined`], [`BlockCmdError::BadTag`] or
    /// [`BlockCmdError::DuplicateTag`].
    pub fn attdef(
        &mut self,
        block: &str,
        tag: &str,
        default: &str,
        at: Point2,
    ) -> Result<(), BlockCmdError> {
        let n = block.trim().to_ascii_uppercase();
        let t = tag.trim().to_ascii_uppercase();
        if t.is_empty() || t.chars().any(char::is_whitespace) {
            return Err(BlockCmdError::BadTag(tag.to_string()));
        }
        let items = self
            .defs
            .get_mut(&n)
            .ok_or_else(|| BlockCmdError::Undefined(n.clone()))?;
        let exists = items
            .iter()
            .any(|it| matches!(it, BlockItem::AttDef { tag, .. } if *tag == t));
        if exists {
            return Err(BlockCmdError::DuplicateTag(t));
        }
        items.push(BlockItem::AttDef {
            tag: t,
            default: default.to_string(),
            at,
        });
        Ok(())
    }

    /// The attribute tags a block defines, in order.
    #[must_use]
    pub fn attdef_tags(&self, block: &str) -> Vec<String> {
        self.items(block)
            .unwrap_or(&[])
            .iter()
            .filter_map(|it| match it {
                BlockItem::AttDef { tag, .. } => Some(tag.clone()),
                _ => None,
            })
            .collect()
    }

    /// Places a block as a stored insert (INSERT with attributes). Values are given by tag
    /// and must be attribute definitions of the block. Returns the insert's index.
    ///
    /// # Errors
    /// [`BlockCmdError::Undefined`], [`BlockCmdError::UnknownTag`] or an expansion error.
    pub fn place(
        &mut self,
        name: &str,
        at: Point2,
        sx: f64,
        sy: f64,
        rotation_deg: f64,
        values: &[(&str, &str)],
    ) -> Result<usize, BlockCmdError> {
        let n = name.trim().to_ascii_uppercase();
        if !self.defs.contains_key(&n) {
            return Err(BlockCmdError::Undefined(n));
        }
        let defined = self.attdef_tags(&n);
        let mut attribs = BTreeMap::new();
        for (tag, value) in values {
            let t = tag.trim().to_ascii_uppercase();
            if !defined.contains(&t) {
                return Err(BlockCmdError::UnknownTag(t));
            }
            attribs.insert(t, (*value).to_string());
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
            attribs,
        };
        // Expand once now, so a block that cannot be drawn is refused at placement.
        expand(&self.defs, &spec)?;
        self.inserts.push(spec);
        Ok(self.inserts.len() - 1)
    }

    /// The entities a placed insert draws now.
    ///
    /// # Errors
    /// [`BlockCmdError::NoInsert`] or an expansion error.
    pub fn redraw(&self, index: usize) -> Result<Vec<Entity>, BlockCmdError> {
        let spec = self
            .inserts
            .get(index)
            .ok_or(BlockCmdError::NoInsert(index))?;
        Ok(expand(&self.defs, spec)?)
    }

    /// ATTEDIT: sets one attribute value of a placed insert. The tag must be defined by the
    /// insert's block.
    ///
    /// # Errors
    /// [`BlockCmdError::NoInsert`], [`BlockCmdError::UnknownTag`].
    pub fn edit_attribute(
        &mut self,
        index: usize,
        tag: &str,
        value: &str,
    ) -> Result<(), BlockCmdError> {
        let block = self
            .inserts
            .get(index)
            .ok_or(BlockCmdError::NoInsert(index))?
            .block
            .clone();
        let t = tag.trim().to_ascii_uppercase();
        if !self.attdef_tags(&block).contains(&t) {
            return Err(BlockCmdError::UnknownTag(t));
        }
        if let Some(spec) = self.inserts.get_mut(index) {
            spec.attribs.insert(t, value.to_string());
        }
        Ok(())
    }

    /// The attribute manager's view of a placed insert: each defined tag with its value.
    /// A tag with no value shows the block's default.
    ///
    /// # Errors
    /// [`BlockCmdError::NoInsert`].
    pub fn attributes(&self, index: usize) -> Result<Vec<(String, String)>, BlockCmdError> {
        let spec = self
            .inserts
            .get(index)
            .ok_or(BlockCmdError::NoInsert(index))?;
        let mut out = Vec::new();
        for it in self.items(&spec.block).unwrap_or(&[]) {
            if let BlockItem::AttDef { tag, default, .. } = it {
                let value = spec
                    .attribs
                    .get(tag)
                    .cloned()
                    .unwrap_or_else(|| default.clone());
                out.push((tag.clone(), value));
            }
        }
        Ok(out)
    }

    /// ATTSYNC: after a block's attribute definitions change, updates every placed insert
    /// of it. Tags that are new get their default stored. Values for tags that still exist
    /// are kept. Values for tags that were removed are dropped. Returns how many inserts
    /// changed.
    pub fn attsync(&mut self, block: &str) -> usize {
        let n = block.trim().to_ascii_uppercase();
        let defined: Vec<(String, String)> = self
            .items(&n)
            .unwrap_or(&[])
            .iter()
            .filter_map(|it| match it {
                BlockItem::AttDef { tag, default, .. } => Some((tag.clone(), default.clone())),
                _ => None,
            })
            .collect();
        let mut changed = 0;
        for spec in self.inserts.iter_mut().filter(|s| s.block == n) {
            let before = spec.attribs.clone();
            spec.attribs
                .retain(|tag, _| defined.iter().any(|(t, _)| t == tag));
            for (tag, default) in &defined {
                spec.attribs
                    .entry(tag.clone())
                    .or_insert_with(|| default.clone());
            }
            if spec.attribs != before {
                changed += 1;
            }
        }
        changed
    }

    /// Number of placed inserts.
    #[must_use]
    pub fn insert_count(&self) -> usize {
        self.inserts.len()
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
            Some("ATTDEF") => {
                let block = parts
                    .get(1)
                    .ok_or_else(|| fail("ATTDEF needs a block name"))?;
                let tag = parts.get(2).ok_or_else(|| fail("ATTDEF needs a tag"))?;
                let default = parts.get(3).ok_or_else(|| fail("ATTDEF needs a default"))?;
                let at = Point2::new(num(4)?, num(5)?);
                lib.attdef(block, tag, default, at)
                    .map_err(|e| fail(&e.to_string()))?;
            }
            Some("PLACE") => {
                let name = parts.get(1).ok_or_else(|| fail("PLACE needs a name"))?;
                let at = Point2::new(num(2)?, num(3)?);
                let mut values = Vec::new();
                for kv in parts.iter().skip(7) {
                    let (k, v) = kv
                        .split_once('=')
                        .ok_or_else(|| fail("attribute values are tag=value"))?;
                    values.push((k, v));
                }
                lib.place(name, at, num(4)?, num(5)?, num(6)?, &values)
                    .map_err(|e| fail(&e.to_string()))?;
            }
            Some("ATTEDIT") => {
                let index: usize = parts
                    .get(1)
                    .and_then(|v| v.parse().ok())
                    .ok_or_else(|| fail("ATTEDIT needs an insert number"))?;
                let tag = parts.get(2).ok_or_else(|| fail("ATTEDIT needs a tag"))?;
                let value = parts.get(3..).map(|v| v.join(" ")).unwrap_or_default();
                lib.edit_attribute(index, tag, &value)
                    .map_err(|e| fail(&e.to_string()))?;
            }
            Some("ATTSYNC") => {
                let block = parts
                    .get(1)
                    .ok_or_else(|| fail("ATTSYNC needs a block name"))?;
                lib.attsync(block);
            }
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
    fn purge_keeps_placed_blocks_and_the_blocks_nested_in_them() {
        let mut lib = BlockLibrary::default();
        let nested = BlockItem::Insert(InsertSpec {
            block: "INNER".into(),
            at: Point2::new(0.0, 0.0),
            sx: 1.0,
            sy: 1.0,
            rotation_deg: 0.0,
            rows: 1,
            cols: 1,
            row_spacing: 0.0,
            col_spacing: 0.0,
            attribs: BTreeMap::new(),
        });
        for (n, items) in [
            ("INNER", vec![line(0.0)]),
            ("OUTER", vec![nested]),
            ("SPARE", vec![line(2.0)]),
        ] {
            lib.define(n, items).expect("defines");
        }
        lib.place("outer", Point2::new(0.0, 0.0), 1.0, 1.0, 0.0, &[])
            .expect("places");
        assert_eq!(lib.purge_unused(), vec!["SPARE".to_string()]);
        assert_eq!(lib.names(), vec!["INNER", "OUTER"]);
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

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod attrib_tests {
    use super::*;

    fn texts(ents: &[Entity]) -> Vec<String> {
        ents.iter()
            .filter_map(|e| match e {
                Entity::Text { value, .. } => Some(value.clone()),
                _ => None,
            })
            .collect()
    }

    fn door() -> BlockLibrary {
        let mut lib = BlockLibrary::default();
        lib.define("DOOR", vec![line_item()]).expect("define");
        lib.attdef("DOOR", "mark", "D?", Point2::new(0.0, 1.0))
            .expect("attdef");
        lib
    }

    fn line_item() -> BlockItem {
        BlockItem::Entity(Entity::Line(LineSeg {
            a: Point2::new(0.0, 0.0),
            b: Point2::new(1.0, 0.0),
        }))
    }

    #[test]
    fn attribute_tags_are_checked_and_unique() {
        let mut lib = door();
        assert_eq!(lib.attdef_tags("door"), vec!["MARK".to_string()]);
        assert_eq!(
            lib.attdef("DOOR", "mark", "x", Point2::new(0.0, 0.0)),
            Err(BlockCmdError::DuplicateTag("MARK".into()))
        );
        assert!(matches!(
            lib.attdef("DOOR", "bad tag", "", Point2::new(0.0, 0.0)),
            Err(BlockCmdError::BadTag(_))
        ));
        assert!(matches!(
            lib.attdef("NOPE", "T", "", Point2::new(0.0, 0.0)),
            Err(BlockCmdError::Undefined(_))
        ));
    }

    #[test]
    fn a_placed_insert_shows_its_value_or_the_default() {
        let mut lib = door();
        let a = lib
            .place("DOOR", Point2::new(0.0, 0.0), 1.0, 1.0, 0.0, &[])
            .expect("place");
        let b = lib
            .place(
                "DOOR",
                Point2::new(5.0, 0.0),
                1.0,
                1.0,
                0.0,
                &[("mark", "D1")],
            )
            .expect("place");
        assert_eq!(
            texts(&lib.redraw(a).expect("redraw")),
            vec!["D?".to_string()]
        );
        assert_eq!(
            texts(&lib.redraw(b).expect("redraw")),
            vec!["D1".to_string()]
        );
        assert_eq!(lib.insert_count(), 2);
    }

    #[test]
    fn unknown_tags_are_refused_at_placement_and_in_edits() {
        let mut lib = door();
        assert!(matches!(
            lib.place(
                "DOOR",
                Point2::new(0.0, 0.0),
                1.0,
                1.0,
                0.0,
                &[("nope", "x")]
            ),
            Err(BlockCmdError::UnknownTag(_))
        ));
        let i = lib
            .place("DOOR", Point2::new(0.0, 0.0), 1.0, 1.0, 0.0, &[])
            .expect("place");
        assert!(matches!(
            lib.edit_attribute(i, "nope", "x"),
            Err(BlockCmdError::UnknownTag(_))
        ));
        assert!(matches!(
            lib.edit_attribute(9, "mark", "x"),
            Err(BlockCmdError::NoInsert(9))
        ));
    }

    #[test]
    fn attedit_changes_the_drawn_text_of_one_insert_only() {
        let mut lib = door();
        let a = lib
            .place("DOOR", Point2::new(0.0, 0.0), 1.0, 1.0, 0.0, &[])
            .expect("place");
        let b = lib
            .place("DOOR", Point2::new(5.0, 0.0), 1.0, 1.0, 0.0, &[])
            .expect("place");
        lib.edit_attribute(a, "mark", "W7").expect("edit");
        assert_eq!(
            texts(&lib.redraw(a).expect("redraw")),
            vec!["W7".to_string()]
        );
        assert_eq!(
            texts(&lib.redraw(b).expect("redraw")),
            vec!["D?".to_string()]
        );
        assert_eq!(
            lib.attributes(a).expect("view"),
            vec![("MARK".to_string(), "W7".to_string())]
        );
    }

    #[test]
    fn attsync_adds_new_tags_with_defaults_and_keeps_values() {
        let mut lib = door();
        let a = lib
            .place(
                "DOOR",
                Point2::new(0.0, 0.0),
                1.0,
                1.0,
                0.0,
                &[("mark", "K1")],
            )
            .expect("place");
        lib.attdef("DOOR", "room", "R?", Point2::new(0.0, 2.0))
            .expect("attdef");
        assert_eq!(
            lib.attsync("DOOR"),
            1,
            "the new tag is stored with its default"
        );
        assert_eq!(
            lib.attributes(a).expect("view"),
            vec![
                ("MARK".to_string(), "K1".to_string()),
                ("ROOM".to_string(), "R?".to_string())
            ]
        );
        lib.edit_attribute(a, "room", "101").expect("edit");
        assert_eq!(
            lib.attsync("door"),
            0,
            "nothing is missing, so nothing changes"
        );
        assert_eq!(lib.attributes(a).expect("view")[1].1, "101");
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod attrib_script_tests {
    use super::*;

    #[test]
    fn a_script_defines_places_edits_and_syncs_attributes() {
        let mut lib = BlockLibrary::default();
        let mut copy = BlockLibrary::default();
        let mut out = Vec::new();
        let script = "\
BLOCK DOOR
LINE 0 0 1 0
ENDBLOCK
ATTDEF DOOR MARK D? 0 1
PLACE DOOR 0 0 1 1 0 MARK=D1
PLACE DOOR 5 0 1 1 0
ATTEDIT 1 MARK kitchen door
ATTDEF DOOR ROOM R? 0 2
ATTSYNC DOOR
";
        run_script(&mut lib, &mut copy, &mut out, script).expect("script");
        assert_eq!(lib.insert_count(), 2);
        assert_eq!(
            lib.attributes(0).expect("view"),
            vec![
                ("MARK".to_string(), "D1".to_string()),
                ("ROOM".to_string(), "R?".to_string())
            ]
        );
        assert_eq!(
            lib.attributes(1).expect("view")[0],
            ("MARK".to_string(), "kitchen door".to_string())
        );
        // Placement errors name the line.
        let err = run_script(
            &mut lib,
            &mut copy,
            &mut out,
            "PLACE DOOR 0 0 1 1 0 NOPE=x\n",
        )
        .expect_err("error");
        assert!(err.contains("NOPE"));
        let err =
            run_script(&mut lib, &mut copy, &mut out, "ATTEDIT 9 MARK x\n").expect_err("error");
        assert!(err.contains("9"));
    }
}
