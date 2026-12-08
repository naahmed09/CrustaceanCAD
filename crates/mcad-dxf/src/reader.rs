//! Turns group pairs into a [`Database`] (P1.7). Unknown entities and objects are kept
//! verbatim, and everything the model does not interpret goes into `extra` so it can be
//! written back. Problems are recorded in the [`ReadReport`]; reading never panics.

use crate::pairs::Pair;
use crate::writer::{ANNOTATION_APP, ANNOTATION_MARKER, DIMENSION_MARKER};
use mcad_db::dimstyle::{self, Anchor, DimKind, DimRecord, DimShape, DimStyle, DimValue};
use mcad_db::{AnnotShape, Annotation};
use mcad_db::{
    BlockItem, Database, DbError, Entity, Handle, InsertSpec, ObjectKind, RawValue, TableKind,
};
use mcad_geom::{Arc2, Circle2, LineSeg, Point2, Vector2};
use std::collections::{BTreeMap, BTreeSet};

/// What happened while reading: nothing silently dropped.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ReadReport {
    /// Warnings, one per recovered problem.
    pub warnings: Vec<String>,
    /// Entities or objects kept as opaque data because their type is not modelled.
    pub unknown_objects: usize,
    /// Sections that were read but not interpreted.
    pub skipped_sections: Vec<String>,
}

/// A read result: the database plus the report.
#[derive(Debug, Clone)]
pub struct Document {
    /// The document content.
    pub db: Database,
    /// What was recovered or skipped.
    pub report: ReadReport,
}

/// Errors that stop the read entirely. Recoverable problems go in the report instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadError {
    /// A database operation failed in a way the reader cannot recover from.
    Db(String),
}

impl From<DbError> for ReadError {
    fn from(e: DbError) -> Self {
        ReadError::Db(e.to_string())
    }
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReadError::Db(m) => write!(f, "database error: {m}"),
        }
    }
}

impl std::error::Error for ReadError {}

/// Reads a sequence of group pairs into a document.
pub fn read_pairs(pairs: &[Pair]) -> Result<Document, ReadError> {
    let mut db = Database::new();
    let mut report = ReadReport::default();
    let parts = sections(pairs);
    let claimed = claimed_dimensions(&parts);
    let annotations = claimed_annotations(&parts);
    for (name, body) in parts {
        match name.as_str() {
            "HEADER" => read_header(&mut db, body, &mut report),
            "TABLES" => read_tables(&mut db, body, &mut report)?,
            "BLOCKS" => read_blocks(&mut db, body, &mut report, &claimed)?,
            "ENTITIES" => read_entities(&mut db, body, &mut report, &claimed, &annotations)?,
            "OBJECTS" => read_objects(&mut db, body, &mut report)?,
            other => report.skipped_sections.push(other.to_string()),
        }
    }
    draw_inserts(&mut db, &mut report)?;
    Ok(Document { db, report })
}

/// Splits the stream into `(section name, body pairs)` between SECTION and ENDSEC.
fn sections(pairs: &[Pair]) -> Vec<(String, &[Pair])> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < pairs.len() {
        let is_section = pairs
            .get(i)
            .is_some_and(|p| p.code == 0 && is_str(&p.value, "SECTION"));
        if !is_section {
            i += 1;
            continue;
        }
        let name = pairs
            .get(i + 1)
            .and_then(|p| if p.code == 2 { str_of(&p.value) } else { None })
            .unwrap_or_default();
        let start = i + 2;
        let end = pairs
            .get(start..)
            .unwrap_or(&[])
            .iter()
            .position(|p| p.code == 0 && is_str(&p.value, "ENDSEC"))
            .map(|k| start + k)
            .unwrap_or(pairs.len());
        out.push((name, pairs.get(start..end).unwrap_or(&[])));
        i = end + 1;
    }
    out
}

fn is_str(v: &RawValue, s: &str) -> bool {
    matches!(v, RawValue::Str(t) if t == s)
}

fn str_of(v: &RawValue) -> Option<String> {
    match v {
        RawValue::Str(s) => Some(s.clone()),
        _ => None,
    }
}

fn real_of(v: &RawValue) -> Option<f64> {
    match v {
        RawValue::Real(r) => Some(*r),
        RawValue::Int(i) => Some(*i as f64),
        RawValue::Str(_) => None,
    }
}

fn handle_of(v: &RawValue) -> Option<Handle> {
    match v {
        // Handle 0 is reserved: it means "no handle", as for an object without an owner.
        RawValue::Str(s) => u64::from_str_radix(s.trim(), 16)
            .ok()
            .filter(|h| *h != 0)
            .map(Handle),
        _ => None,
    }
}

/// Splits a section body into records: each starts at a group code 0.
fn records(body: &[Pair]) -> Vec<(String, &[Pair])> {
    let mut out: Vec<(String, &[Pair])> = Vec::new();
    let mut starts: Vec<usize> = body
        .iter()
        .enumerate()
        .filter(|(_, p)| p.code == 0)
        .map(|(i, _)| i)
        .collect();
    starts.push(body.len());
    for w in starts.windows(2) {
        let (Some(&s), Some(&e)) = (w.first(), w.get(1)) else {
            continue;
        };
        let Some(first) = body.get(s) else { continue };
        let kind = str_of(&first.value).unwrap_or_default();
        out.push((kind, body.get(s + 1..e).unwrap_or(&[])));
    }
    out
}

fn read_header(db: &mut Database, body: &[Pair], report: &mut ReadReport) {
    let mut i = 0;
    while i < body.len() {
        let Some(p) = body.get(i) else { break };
        if p.code == 9 {
            let name = str_of(&p.value).unwrap_or_default();
            // The value is the first group after the variable name.
            match body.get(i + 1) {
                Some(v) => db.set_header(&name, v.value.clone()),
                None => report.warnings.push(format!("header {name} has no value")),
            }
            i += 2;
        } else {
            i += 1;
        }
    }
}

fn read_tables(db: &mut Database, body: &[Pair], report: &mut ReadReport) -> Result<(), ReadError> {
    let mut i = 0;
    while i < body.len() {
        let is_table = body
            .get(i)
            .is_some_and(|p| p.code == 0 && is_str(&p.value, "TABLE"));
        if !is_table {
            i += 1;
            continue;
        }
        let table_name = body
            .get(i + 1)
            .and_then(|p| if p.code == 2 { str_of(&p.value) } else { None })
            .unwrap_or_default();
        let table = match table_name.as_str() {
            "LAYER" => Some(TableKind::Layer),
            "LTYPE" => Some(TableKind::LineType),
            "STYLE" => Some(TableKind::Style),
            "DIMSTYLE" => Some(TableKind::DimStyle),
            "BLOCK_RECORD" => Some(TableKind::BlockRecord),
            "APPID" => Some(TableKind::AppId),
            _ => None,
        };
        let end = body
            .get(i + 1..)
            .unwrap_or(&[])
            .iter()
            .position(|p| p.code == 0 && is_str(&p.value, "ENDTAB"))
            .map(|k| i + 1 + k)
            .unwrap_or(body.len());
        let records_body = body.get(i + 2..end).unwrap_or(&[]);
        for (kind, rec) in records(records_body) {
            let Some(table) = table else { continue };
            if kind != table_name {
                // Table control records (for example the count record) have their own kind.
                continue;
            }
            let mut handle = None;
            let mut name = None;
            let mut color = 0i16;
            let mut owner = None;
            let mut extra: Vec<(i32, RawValue)> = Vec::new();
            for p in rec {
                match p.code {
                    5 => handle = handle_of(&p.value),
                    330 => owner = handle_of(&p.value),
                    2 => name = str_of(&p.value),
                    62 => {
                        if let RawValue::Int(c) = p.value {
                            color = c as i16;
                        }
                    }
                    _ => extra.push((p.code, p.value.clone())),
                }
            }
            let Some(name) = name else {
                report
                    .warnings
                    .push(format!("{table_name} record without a name skipped"));
                continue;
            };
            if table == TableKind::BlockRecord && dimension_of_name(&name).is_some() {
                // The writer makes these again from their dimensions.
                continue;
            }
            if table == TableKind::AppId && name == crate::writer::STYLE_APP {
                // Written by the writer for dimension style extended data; not a user object.
                continue;
            }
            let kind = match table {
                // Named blocks are created here, so their handles survive; BLOCKS fills them in.
                // Anonymous ones such as *Model_Space stay plain records.
                TableKind::BlockRecord if !name.starts_with('*') => ObjectKind::Block {
                    name,
                    items: Vec::new(),
                },
                TableKind::DimStyle => ObjectKind::DimStyle(dim_style_of(&name, &extra, report)),
                _ => ObjectKind::TableRecord { table, name, color },
            };
            place(db, handle, kind, owner)?;
        }
        i = end + 1;
    }
    Ok(())
}

/// Inserts at the file's handle when there is one, otherwise at a new handle.
fn place(
    db: &mut Database,
    handle: Option<Handle>,
    kind: ObjectKind,
    owner: Option<Handle>,
) -> Result<Handle, ReadError> {
    match handle {
        Some(h) => {
            db.insert_with_handle(h, kind, owner)?;
            Ok(h)
        }
        None => Ok(db.insert(kind, owner)?),
    }
}

/// Splits a record into its handle, owner, layer and remaining codes.
type Split = (Option<Handle>, Option<Handle>, String, Vec<(i32, RawValue)>);

fn split_record(rec: &[Pair]) -> Split {
    let mut handle = None;
    let mut owner = None;
    let mut layer = String::from("0");
    let mut codes: Vec<(i32, RawValue)> = Vec::new();
    for p in rec {
        match p.code {
            5 => handle = handle_of(&p.value),
            330 => owner = handle_of(&p.value),
            8 => layer = str_of(&p.value).unwrap_or_else(|| "0".into()),
            _ => codes.push((p.code, p.value.clone())),
        }
    }
    (handle, owner, layer, codes)
}

/// The text of the first group with `code`.
fn str_code(codes: &[(i32, RawValue)], code: i32) -> Option<String> {
    codes
        .iter()
        .find(|(c, _)| *c == code)
        .and_then(|(_, v)| str_of(v))
}

/// The modelled geometry of an entity record, with the codes it used.
fn geometry_of(kind: &str, codes: &[(i32, RawValue)]) -> Option<(Entity, Vec<usize>)> {
    match kind {
        "LINE" => build_line(codes),
        "CIRCLE" => build_circle(codes),
        "ARC" => build_arc(codes),
        "TEXT" => build_text(codes),
        "LWPOLYLINE" => build_polyline(codes),
        "ELLIPSE" => build_ellipse(codes),
        "SPLINE" => build_spline(codes),
        "POINT" => build_point(codes),
        "RAY" => build_ray(codes, false),
        "XLINE" => build_ray(codes, true),
        _ => None,
    }
}

/// The parameters of an INSERT record. Missing values take the reference application's defaults.
fn insert_spec(codes: &[(i32, RawValue)], attribs: BTreeMap<String, String>) -> Option<InsertSpec> {
    let block = str_code(codes, 2)?.trim().to_ascii_uppercase();
    let (_, x) = find_real(codes, 10)?;
    let (_, y) = find_real(codes, 20)?;
    let real = |code: i32, default: f64| find_real(codes, code).map_or(default, |(_, v)| v);
    let count =
        |code: i32| find_int(codes, code).map_or(1, |(_, v)| v.clamp(1, i64::from(u32::MAX)));
    let rows = count(71);
    let cols = count(70);
    Some(InsertSpec {
        block,
        at: Point2::new(x, y),
        sx: real(41, 1.0),
        sy: real(42, 1.0),
        rotation_deg: real(50, 0.0),
        rows: u32::try_from(rows).unwrap_or(1),
        cols: u32::try_from(cols).unwrap_or(1),
        row_spacing: real(45, 0.0),
        col_spacing: real(44, 0.0),
        attribs,
    })
}

/// The dimensions whose XRECORD (the full record) is in the file. Their DIMENSION entity and
/// anonymous block are the drawing's copy of them, and are not read twice (ADR-0018).
fn claimed_dimensions(parts: &[(String, &[Pair])]) -> BTreeSet<Handle> {
    let mut out = BTreeSet::new();
    for (name, body) in parts {
        if name != "OBJECTS" {
            continue;
        }
        for (kind, rec) in records(body) {
            if kind != "XRECORD" {
                continue;
            }
            let marked = rec
                .iter()
                .any(|p| p.code == 2 && is_str(&p.value, DIMENSION_MARKER));
            if marked {
                if let Some(h) = rec
                    .iter()
                    .find(|p| p.code == 5)
                    .and_then(|p| handle_of(&p.value))
                {
                    out.insert(h);
                }
            }
        }
    }
    out
}

/// The dimension a `*D` anonymous block name belongs to, if the name is one.
fn dimension_of_name(name: &str) -> Option<Handle> {
    let digits = name.strip_prefix("*D")?;
    u64::from_str_radix(digits, 16).ok().map(Handle)
}

fn read_entities(
    db: &mut Database,
    body: &[Pair],
    report: &mut ReadReport,
    claimed: &BTreeSet<Handle>,
    annotations: &BTreeSet<Handle>,
) -> Result<(), ReadError> {
    let recs = records(body);
    let mut i = 0;
    while let Some((kind, rec)) = recs.get(i) {
        i += 1;
        // The plain entities that draw a restored annotation are drawn again from its record.
        if annotation_child_of(rec).is_some_and(|h| annotations.contains(&h)) {
            continue;
        }
        // A DIMENSION whose record is in the file is restored from that record.
        if kind == "DIMENSION"
            && rec
                .iter()
                .find(|p| p.code == 2)
                .and_then(|p| str_of(&p.value))
                .and_then(|n| dimension_of_name(&n))
                .is_some_and(|h| claimed.contains(&h))
        {
            continue;
        }
        if kind == "INSERT" {
            // ATTRIB records follow their INSERT, ending with SEQEND.
            let mut attribs: Vec<&[Pair]> = Vec::new();
            while let Some((next, arec)) = recs.get(i) {
                if next == "ATTRIB" {
                    attribs.push(arec);
                } else if next != "SEQEND" {
                    break;
                }
                i += 1;
                if next == "SEQEND" {
                    break;
                }
            }
            read_insert(db, rec, &attribs, report)?;
        } else {
            read_entity(db, kind, rec, report)?;
        }
    }
    Ok(())
}

fn read_insert(
    db: &mut Database,
    rec: &[Pair],
    attribs: &[&[Pair]],
    report: &mut ReadReport,
) -> Result<(), ReadError> {
    let (handle, owner, layer, codes) = split_record(rec);
    let mut values = BTreeMap::new();
    for a in attribs {
        let (_, _, _, acodes) = split_record(a);
        if let (Some(tag), Some(value)) = (str_code(&acodes, 2), str_code(&acodes, 1)) {
            values.insert(tag.trim().to_ascii_uppercase(), value);
        }
    }
    match insert_spec(&codes, values) {
        Some(spec) => {
            place(db, handle, ObjectKind::Insert { spec, layer }, owner)?;
        }
        None => report
            .warnings
            .push("INSERT without a block name or insertion point skipped".to_string()),
    }
    Ok(())
}

fn read_entity(
    db: &mut Database,
    kind: &str,
    rec: &[Pair],
    report: &mut ReadReport,
) -> Result<(), ReadError> {
    let (handle, owner, layer, codes) = split_record(rec);
    if let Some(shape) = annotation_of(kind, &codes) {
        place(
            db,
            handle,
            ObjectKind::Annotation(Annotation { layer, shape }),
            // A HATCH's group 330 names source objects, not an owner.
            None,
        )?;
        return Ok(());
    }
    match geometry_of(kind, &codes) {
        Some((geometry, modelled)) => {
            let extra: Vec<(i32, RawValue)> = codes
                .into_iter()
                .enumerate()
                .filter(|(i, _)| !modelled.contains(i))
                .map(|(_, c)| c)
                .collect();
            place(
                db,
                handle,
                ObjectKind::Entity {
                    geometry,
                    layer,
                    extra,
                },
                owner,
            )?;
        }
        None => {
            report.unknown_objects += 1;
            // Keep every pair after the class name verbatim, so the writer can reproduce the
            // record in its original order.
            let raw: Vec<(i32, RawValue)> = rec
                .iter()
                .filter(|p| p.code != 0)
                .map(|p| (p.code, p.value.clone()))
                .collect();
            place(
                db,
                handle,
                ObjectKind::Unknown {
                    class: kind.to_string(),
                    raw,
                },
                owner,
            )?;
        }
    }
    Ok(())
}

/// Reads BLOCKS: each named block fills in the items of the block object read from TABLES.
/// Blocks whose names start with `*` (model and paper space) are skipped.
fn read_blocks(
    db: &mut Database,
    body: &[Pair],
    report: &mut ReadReport,
    claimed: &BTreeSet<Handle>,
) -> Result<(), ReadError> {
    let mut current: Option<(Handle, String, Vec<BlockItem>)> = None;
    // The dimension whose drawn entities this anonymous block holds, when it is one we restore.
    let mut anonymous: Option<Handle> = None;
    let mut skipping = false;
    for (kind, rec) in records(body) {
        match kind.as_str() {
            "BLOCK" => {
                let (_, _, _, codes) = split_record(rec);
                let name = str_code(&codes, 2)
                    .unwrap_or_default()
                    .trim()
                    .to_ascii_uppercase();
                let dim = dimension_of_name(&name).filter(|h| claimed.contains(h));
                let is_anonymous = dimension_of_name(&name).is_some();
                // Model and paper space are skipped. Other anonymous dimension blocks are kept as
                // blocks, so nothing in the file is lost.
                skipping = name.is_empty() || (name.starts_with('*') && !is_anonymous);
                current = None;
                anonymous = dim;
                if skipping {
                    report.warnings.push(format!("block {name:?} skipped"));
                } else if dim.is_none() {
                    let handle = match db.table_lookup(TableKind::BlockRecord, &name) {
                        Some(h) => h,
                        None => place(
                            db,
                            None,
                            ObjectKind::Block {
                                name: name.clone(),
                                items: Vec::new(),
                            },
                            None,
                        )?,
                    };
                    current = Some((handle, name, Vec::new()));
                }
            }
            "ENDBLK" => {
                if let Some((handle, name, items)) = current.take() {
                    db.replace_kind(handle, ObjectKind::Block { name, items })?;
                }
                anonymous = None;
                skipping = false;
            }
            _ if skipping => {}
            _ if anonymous.is_some() => {
                // The drawn entities of a restored dimension: they are its own objects.
                let Some(dim) = anonymous else { continue };
                let (handle, _, layer, codes) = split_record(rec);
                match geometry_of(&kind, &codes) {
                    Some((geometry, _)) => {
                        place(
                            db,
                            handle,
                            ObjectKind::Entity {
                                geometry,
                                layer,
                                extra: Vec::new(),
                            },
                            Some(dim),
                        )?;
                    }
                    None => report.unknown_objects += 1,
                }
            }
            _ => {
                let Some((_, _, items)) = current.as_mut() else {
                    continue;
                };
                let (_, _, layer, codes) = split_record(rec);
                match kind.as_str() {
                    "ATTDEF" => {
                        let (Some(tag), Some((_, x)), Some((_, y))) = (
                            str_code(&codes, 2),
                            find_real(&codes, 10),
                            find_real(&codes, 20),
                        ) else {
                            report
                                .warnings
                                .push("ATTDEF without a tag skipped".to_string());
                            continue;
                        };
                        items.push(BlockItem::AttDef {
                            tag,
                            default: str_code(&codes, 1).unwrap_or_default(),
                            at: Point2::new(x, y),
                        });
                    }
                    "INSERT" => match insert_spec(&codes, BTreeMap::new()) {
                        Some(spec) => items.push(BlockItem::Insert(spec)),
                        None => report.warnings.push("nested INSERT skipped".to_string()),
                    },
                    other => match geometry_of(other, &codes) {
                        Some((geometry, _)) if layer == "0" => {
                            items.push(BlockItem::Entity(geometry));
                        }
                        Some((geometry, _)) => items.push(BlockItem::Layered { geometry, layer }),
                        None => report.unknown_objects += 1,
                    },
                }
            }
        }
    }
    Ok(())
}

/// Draws the entities of every insert from its block definition (ADR-0016). They are owned by
/// the insert, as they are at run time.
fn draw_inserts(db: &mut Database, report: &mut ReadReport) -> Result<(), ReadError> {
    let inserts: Vec<(Handle, String)> = db
        .objects()
        .filter_map(|r| match &r.kind {
            ObjectKind::Insert { layer, .. } => Some((r.handle, layer.clone())),
            _ => None,
        })
        .collect();
    for (handle, layer) in inserts {
        match mcad_db::blocks::drawn_entities(db, handle) {
            Ok(entities) => {
                for geometry in entities {
                    db.insert(
                        ObjectKind::Entity {
                            geometry,
                            layer: layer.clone(),
                            extra: Vec::new(),
                        },
                        Some(handle),
                    )?;
                }
            }
            Err(e) => report
                .warnings
                .push(format!("insert {handle} is not drawn: {e}")),
        }
    }
    Ok(())
}

/// Reads a DIMSTYLE record: its name and the variables whose group codes are known.
fn dim_style_of(name: &str, extra: &[(i32, RawValue)], report: &mut ReadReport) -> DimStyle {
    let mut style = DimStyle::new(name);
    // Extended data: the parent follows the PARENT tag.
    let parent = extra.windows(2).find_map(|w| match w {
        [(1000, RawValue::Str(tag)), (1000, RawValue::Str(name))] if tag == "PARENT" => {
            Some(name.clone())
        }
        _ => None,
    });
    style.parent = parent;
    for (code, value) in extra {
        let Some(var) = dimstyle::var_for_code(*code) else {
            continue;
        };
        let kind = dimstyle::var(var).map(|v| v.kind);
        let parsed = match (kind, value) {
            (Some(DimKind::Real), RawValue::Real(v)) => Some(DimValue::Real(*v)),
            (Some(DimKind::Real), RawValue::Int(i)) => Some(DimValue::Real(*i as f64)),
            (Some(DimKind::Int), RawValue::Int(i)) => i32::try_from(*i).ok().map(DimValue::Int),
            (Some(DimKind::Text), RawValue::Str(t)) => Some(DimValue::Text(t.clone())),
            (Some(DimKind::Text), RawValue::Int(i)) => u32::try_from(*i)
                .ok()
                .and_then(char::from_u32)
                .map(|c| DimValue::Text(c.to_string())),
            _ => None,
        };
        let stored = parsed.is_some_and(|v| style.set_value(var, v).is_ok());
        if !stored {
            report
                .warnings
                .push(format!("DIMSTYLE {name}: {var} has an unexpected value"));
        }
    }
    style
}

/// Reads a dimension record written by the writer, if this XRECORD is one.
fn dimension_of(codes: &[(i32, RawValue)]) -> Option<DimRecord> {
    let marked = codes
        .iter()
        .any(|(c, v)| *c == 2 && is_str(v, DIMENSION_MARKER));
    if !marked {
        return None;
    }
    let points: Vec<Point2> = codes
        .iter()
        .filter(|(c, _)| *c == 10)
        .filter_map(|(_, v)| real_of(v))
        .zip(
            codes
                .iter()
                .filter(|(c, _)| *c == 20)
                .filter_map(|(_, v)| real_of(v)),
        )
        .map(|(x, y)| Point2::new(x, y))
        .collect();
    let shape_code = find_int(codes, 70).map_or(0, |(_, v)| v);
    let shape = match shape_code {
        0 | 1 => {
            let [p1, p2, line_at] = points.as_slice() else {
                return None;
            };
            let (_, dx) = find_real(codes, 11)?;
            let (_, dy) = find_real(codes, 21)?;
            DimShape::Linear {
                p1: *p1,
                p2: *p2,
                line_at: *line_at,
                direction: Vector2::new(dx, dy),
                aligned: shape_code == 1,
            }
        }
        2 | 3 => {
            let [centre, on] = points.as_slice() else {
                return None;
            };
            DimShape::Radial {
                centre: *centre,
                on: *on,
                diameter: shape_code == 3,
            }
        }
        4 => DimShape::Leader { points },
        _ => return None,
    };
    // Anchors: each is a slot (90), an entity (340) and a grip (91), in that order.
    let slots: Vec<usize> = codes
        .iter()
        .filter(|(c, _)| *c == 90)
        .filter_map(|(_, v)| match v {
            RawValue::Int(i) => usize::try_from(*i).ok(),
            _ => None,
        })
        .collect();
    let entities: Vec<Handle> = codes
        .iter()
        .filter(|(c, _)| *c == 340)
        .filter_map(|(_, v)| handle_of(v))
        .collect();
    let grips: Vec<usize> = codes
        .iter()
        .filter(|(c, _)| *c == 91)
        .filter_map(|(_, v)| match v {
            RawValue::Int(i) => usize::try_from(*i).ok(),
            _ => None,
        })
        .collect();
    let anchors = slots
        .iter()
        .zip(entities.iter())
        .zip(grips.iter())
        .map(|((slot, entity), grip)| Anchor {
            slot: *slot,
            entity: *entity,
            grip: *grip,
        })
        .collect();
    Some(DimRecord {
        style: str_code(codes, 3).unwrap_or_else(|| "STANDARD".to_string()),
        layer: str_code(codes, 8).unwrap_or_else(|| "0".to_string()),
        shape,
        anchors,
    })
}

/// Finds the first value for `code` among `codes`, returning its index too.
fn find_real(codes: &[(i32, RawValue)], code: i32) -> Option<(usize, f64)> {
    codes
        .iter()
        .enumerate()
        .find(|(_, (c, _))| *c == code)
        .and_then(|(i, (_, v))| real_of(v).map(|r| (i, r)))
}

fn build_line(codes: &[(i32, RawValue)]) -> Option<(Entity, Vec<usize>)> {
    let (ia, x1) = find_real(codes, 10)?;
    let (ib, y1) = find_real(codes, 20)?;
    let (ic, x2) = find_real(codes, 11)?;
    let (id, y2) = find_real(codes, 21)?;
    // Z values (30, 31) make a 3D line only when one is non-zero. A zero or missing Z leaves
    // the codes in the extra data, as before, so 2D files round-trip unchanged.
    let z1 = find_real(codes, 30);
    let z2 = find_real(codes, 31);
    let mut used = vec![ia, ib, ic, id];
    if z1.is_some_and(|(_, z)| z != 0.0) || z2.is_some_and(|(_, z)| z != 0.0) {
        used.extend(z1.map(|(i, _)| i));
        used.extend(z2.map(|(i, _)| i));
        let geometry = Entity::Line3 {
            a: mcad_geom::Point3::new(x1, y1, z1.map_or(0.0, |(_, z)| z)),
            b: mcad_geom::Point3::new(x2, y2, z2.map_or(0.0, |(_, z)| z)),
        };
        return Some((geometry, used));
    }
    let geometry = Entity::Line(LineSeg {
        a: Point2::new(x1, y1),
        b: Point2::new(x2, y2),
    });
    Some((geometry, used))
}

fn build_circle(codes: &[(i32, RawValue)]) -> Option<(Entity, Vec<usize>)> {
    let (ia, x) = find_real(codes, 10)?;
    let (ib, y) = find_real(codes, 20)?;
    let (ic, r) = find_real(codes, 40)?;
    if r.is_nan() || r <= 0.0 {
        return None;
    }
    Some((
        Entity::Circle(Circle2 {
            center: Point2::new(x, y),
            radius: r,
        }),
        vec![ia, ib, ic],
    ))
}

/// The arc geometry for DXF start and end angles given in degrees (counter-clockwise from
/// start to end). Used by the reader and by tests that build matching data.
pub fn arc_geometry(center: Point2, radius: f64, start_deg: f64, end_deg: f64) -> Arc2 {
    let start = start_deg.to_radians();
    let mut end = end_deg.to_radians();
    while end <= start {
        end += std::f64::consts::TAU;
    }
    let sweep = (end - start).min(std::f64::consts::TAU);
    Arc2 {
        center,
        radius,
        start,
        end: start + sweep,
    }
}

fn build_arc(codes: &[(i32, RawValue)]) -> Option<(Entity, Vec<usize>)> {
    let (ia, x) = find_real(codes, 10)?;
    let (ib, y) = find_real(codes, 20)?;
    let (ic, r) = find_real(codes, 40)?;
    let (id, start_deg) = find_real(codes, 50)?;
    let (ie, end_deg) = find_real(codes, 51)?;
    if r.is_nan() || r <= 0.0 {
        return None;
    }
    Some((
        Entity::Arc {
            arc: arc_geometry(Point2::new(x, y), r, start_deg, end_deg),
            start_deg,
            end_deg,
        },
        vec![ia, ib, ic, id, ie],
    ))
}

fn find_int(codes: &[(i32, RawValue)], code: i32) -> Option<(usize, i64)> {
    codes
        .iter()
        .enumerate()
        .find(|(_, (c, _))| *c == code)
        .and_then(|(i, (_, v))| match v {
            RawValue::Int(n) => Some((i, *n)),
            _ => None,
        })
}

/// LWPOLYLINE: count (90) and closed flag (70), then vertices as 10, 20 and an optional 42 bulge.
fn build_polyline(codes: &[(i32, RawValue)]) -> Option<(Entity, Vec<usize>)> {
    let mut used = Vec::new();
    let (ic, _) = find_int(codes, 90)?;
    used.push(ic);
    let closed = match find_int(codes, 70) {
        Some((i, flag)) => {
            used.push(i);
            flag & 1 == 1
        }
        None => false,
    };
    let mut vertices: Vec<mcad_geom::Vertex2> = Vec::new();
    for (i, (c, v)) in codes.iter().enumerate() {
        match c {
            10 => {
                vertices.push(mcad_geom::Vertex2 {
                    point: Point2::new(real_of(v)?, 0.0),
                    bulge: 0.0,
                });
                used.push(i);
            }
            20 => {
                vertices.last_mut()?.point.y = real_of(v)?;
                used.push(i);
            }
            42 => {
                vertices.last_mut()?.bulge = real_of(v)?;
                used.push(i);
            }
            _ => {}
        }
    }
    Some((
        Entity::Polyline(mcad_geom::Polyline2 { vertices, closed }),
        used,
    ))
}

/// ELLIPSE: centre (10, 20), major axis end relative to the centre (11, 21), ratio (40), and the
/// start and end parameters in radians (41, 42).
fn build_ellipse(codes: &[(i32, RawValue)]) -> Option<(Entity, Vec<usize>)> {
    let (ia, cx) = find_real(codes, 10)?;
    let (ib, cy) = find_real(codes, 20)?;
    let (ic, mx) = find_real(codes, 11)?;
    let (id, my) = find_real(codes, 21)?;
    let (ie, ratio) = find_real(codes, 40)?;
    let (if_, start) = find_real(codes, 41)?;
    let (ig, end) = find_real(codes, 42)?;
    let ellipse = mcad_geom::Ellipse2 {
        center: Point2::new(cx, cy),
        major: mcad_geom::Vector2 { x: mx, y: my },
        ratio,
        start,
        end,
    };
    Some((Entity::Ellipse(ellipse), vec![ia, ib, ic, id, ie, if_, ig]))
}

/// SPLINE: flags (70, kept as read), degree (71), knot and control counts (72, 73), knots (40),
/// control points (10, 20) and weights (41).
fn build_spline(codes: &[(i32, RawValue)]) -> Option<(Entity, Vec<usize>)> {
    let mut used = Vec::new();
    let (idg, degree) = find_int(codes, 71)?;
    used.push(idg);
    for c in [70, 72, 73] {
        if let Some((i, _)) = find_int(codes, c) {
            used.push(i);
        }
    }
    let mut knots = Vec::new();
    let mut weights = Vec::new();
    let mut points: Vec<Point2> = Vec::new();
    for (i, (c, v)) in codes.iter().enumerate() {
        match c {
            40 => {
                knots.push(real_of(v)?);
                used.push(i);
            }
            41 => {
                weights.push(real_of(v)?);
                used.push(i);
            }
            10 => {
                points.push(Point2::new(real_of(v)?, 0.0));
                used.push(i);
            }
            20 => {
                points.last_mut()?.y = real_of(v)?;
                used.push(i);
            }
            _ => {}
        }
    }
    let degree = usize::try_from(degree).ok()?;
    let curve = mcad_geom::NurbsCurve::new(degree, knots, points, weights).ok()?;
    Some((Entity::Spline(curve), used))
}

fn build_point(codes: &[(i32, RawValue)]) -> Option<(Entity, Vec<usize>)> {
    let (ia, x) = find_real(codes, 10)?;
    let (ib, y) = find_real(codes, 20)?;
    if let Some((ic, z)) = find_real(codes, 30).filter(|(_, z)| *z != 0.0) {
        return Some((
            Entity::Point3(mcad_geom::Point3::new(x, y, z)),
            vec![ia, ib, ic],
        ));
    }
    Some((Entity::Point(Point2::new(x, y)), vec![ia, ib]))
}

/// RAY and XLINE: origin (10, 20) and direction (11, 21).
fn build_ray(codes: &[(i32, RawValue)], infinite_both: bool) -> Option<(Entity, Vec<usize>)> {
    let (ia, x) = find_real(codes, 10)?;
    let (ib, y) = find_real(codes, 20)?;
    let (ic, dx) = find_real(codes, 11)?;
    let (id, dy) = find_real(codes, 21)?;
    let origin = Point2::new(x, y);
    let direction = mcad_geom::Vector2 { x: dx, y: dy };
    let geometry = if infinite_both {
        Entity::Xline { origin, direction }
    } else {
        Entity::Ray { origin, direction }
    };
    Some((geometry, vec![ia, ib, ic, id]))
}

fn build_text(codes: &[(i32, RawValue)]) -> Option<(Entity, Vec<usize>)> {
    let (ia, x) = find_real(codes, 10)?;
    let (ib, y) = find_real(codes, 20)?;
    let (ic, value) = codes
        .iter()
        .enumerate()
        .find(|(_, (c, _))| *c == 1)
        .and_then(|(i, (_, v))| str_of(v).map(|s| (i, s)))?;
    // Height (40) and rotation (50) are optional; a missing height takes the default.
    let height_code = find_real(codes, 40);
    let rotation_code = find_real(codes, 50);
    let height = height_code
        .map(|(_, h)| h)
        .filter(|h| *h > 0.0)
        .unwrap_or(mcad_db::DEFAULT_TEXT_HEIGHT);
    let rotation_deg = rotation_code.map_or(0.0, |(_, r)| r);
    // Codes that are modelled here are consumed, so the writer does not emit them twice.
    let mut consumed = vec![ia, ib, ic];
    consumed.extend(height_code.map(|(i, _)| i));
    consumed.extend(rotation_code.map(|(i, _)| i));
    Some((
        Entity::Text {
            at: Point2::new(x, y),
            value,
            height,
            rotation_deg,
        },
        consumed,
    ))
}

fn read_objects(
    db: &mut Database,
    body: &[Pair],
    report: &mut ReadReport,
) -> Result<(), ReadError> {
    for (kind, rec) in records(body) {
        let mut handle = None;
        let mut owner = None;
        let mut codes: Vec<(i32, RawValue)> = Vec::new();
        for p in rec {
            match p.code {
                5 => handle = handle_of(&p.value),
                330 => owner = handle_of(&p.value),
                _ => codes.push((p.code, p.value.clone())),
            }
        }
        let object = match kind.as_str() {
            "DICTIONARY" => {
                let mut map: BTreeMap<String, Handle> = BTreeMap::new();
                let mut pending_name: Option<String> = None;
                for (code, v) in &codes {
                    match (code, v) {
                        (3, RawValue::Str(n)) => pending_name = Some(n.clone()),
                        (350, v) => {
                            if let (Some(n), Some(h)) = (pending_name.take(), handle_of(v)) {
                                map.insert(n, h);
                            }
                        }
                        _ => {}
                    }
                }
                ObjectKind::Dictionary(map)
            }
            "XRECORD" => match (dimension_of(&codes), annotation_record_of(&codes)) {
                (Some(record), _) => ObjectKind::Dimension(record),
                (None, Some(a)) => ObjectKind::Annotation(a),
                (None, None) => ObjectKind::Xrecord(codes),
            },
            _ => {
                report.unknown_objects += 1;
                let raw: Vec<(i32, RawValue)> = rec
                    .iter()
                    .filter(|p| p.code != 0)
                    .map(|p| (p.code, p.value.clone()))
                    .collect();
                ObjectKind::Unknown { class: kind, raw }
            }
        };
        place(db, handle, object, owner)?;
    }
    Ok(())
}

fn real_at(codes: &[(i32, RawValue)], i: usize, code: i32) -> Option<f64> {
    match codes.get(i)? {
        (c, RawValue::Real(v)) if *c == code => Some(*v),
        (c, RawValue::Int(v)) if *c == code => Some(*v as f64),
        _ => None,
    }
}

fn int_at(codes: &[(i32, RawValue)], i: usize, code: i32) -> Option<i64> {
    match codes.get(i)? {
        (c, RawValue::Int(v)) if *c == code => Some(*v),
        (c, RawValue::Real(v)) if *c == code => Some(*v as i64),
        _ => None,
    }
}

/// The boundary loops of a HATCH, from the first group 91. Polyline paths and edge paths made of
/// lines and arcs are read; anything else (ellipse or spline edges) gives `None`.
fn hatch_loops(codes: &[(i32, RawValue)], start: usize) -> Option<(Vec<Vec<Point2>>, usize)> {
    let count = usize::try_from(int_at(codes, start, 91)?).ok()?;
    let mut i = start + 1;
    let mut loops = Vec::new();
    for _ in 0..count {
        let flags = int_at(codes, i, 92)?;
        i += 1;
        let mut pts: Vec<Point2> = Vec::new();
        if flags & 2 != 0 {
            let bulges = int_at(codes, i, 72)? != 0;
            let closed = int_at(codes, i + 1, 73)? != 0;
            let n = usize::try_from(int_at(codes, i + 2, 93)?).ok()?;
            i += 3;
            let mut verts: Vec<(Point2, f64)> = Vec::new();
            for _ in 0..n {
                let x = real_at(codes, i, 10)?;
                let y = real_at(codes, i + 1, 20)?;
                i += 2;
                let b = if bulges {
                    let b = real_at(codes, i, 42)?;
                    i += 1;
                    b
                } else {
                    0.0
                };
                verts.push((Point2::new(x, y), b));
            }
            let m = verts.len();
            let segs = if closed { m } else { m.saturating_sub(1) };
            for k in 0..segs {
                let (a, b) = (verts.get(k)?, verts.get((k + 1) % m)?);
                let mut seg = mcad_geom::curve2::bulge_points(a.0, b.0, a.1);
                seg.pop();
                pts.extend(seg);
            }
            if !closed {
                pts.push(verts.last()?.0);
            }
        } else {
            let edges = usize::try_from(int_at(codes, i, 93)?).ok()?;
            i += 1;
            for _ in 0..edges {
                match int_at(codes, i, 72)? {
                    1 => {
                        let a = Point2::new(real_at(codes, i + 1, 10)?, real_at(codes, i + 2, 20)?);
                        pts.push(a);
                        // The end point is the next edge's start, or the loop's first point.
                        real_at(codes, i + 3, 11)?;
                        i += 5;
                    }
                    2 => {
                        let c = Point2::new(real_at(codes, i + 1, 10)?, real_at(codes, i + 2, 20)?);
                        let r = real_at(codes, i + 3, 40)?;
                        let a0 = real_at(codes, i + 4, 50)?.to_radians();
                        let a1 = real_at(codes, i + 5, 51)?.to_radians();
                        let ccw = int_at(codes, i + 6, 73)? != 0;
                        i += 7;
                        let sweep = if ccw {
                            (a1 - a0).rem_euclid(std::f64::consts::TAU)
                        } else {
                            -(a0 - a1).rem_euclid(std::f64::consts::TAU)
                        };
                        let n =
                            ((sweep.abs() / (std::f64::consts::TAU / 72.0)).ceil() as usize).max(2);
                        for k in 0..n {
                            let t = a0 + sweep * (k as f64) / (n as f64);
                            pts.push(Point2::new(c.x + r * t.cos(), c.y + r * t.sin()));
                        }
                    }
                    _ => return None,
                }
            }
        }
        // Source object count (group 97). The handles that follow are group 330, which the
        // record split has already taken as the owner, so they are not in `codes`.
        int_at(codes, i, 97)?;
        i += 1;
        if pts.len() < 3 {
            return None;
        }
        loops.push(pts);
    }
    Some((loops, i))
}

/// A HATCH or MTEXT as an annotation. `None` when the record is not one, or it uses something
/// this model does not hold (such as a pattern it does not know), so it is kept as read.
fn annotation_of(kind: &str, codes: &[(i32, RawValue)]) -> Option<AnnotShape> {
    match kind {
        "HATCH" => {
            let start = codes.iter().position(|(c, _)| *c == 91)?;
            let (loops, _) = hatch_loops(codes, start)?;
            let name = str_code(codes, 2)?.trim().to_ascii_uppercase();
            let solid = codes
                .iter()
                .any(|(c, v)| *c == 70 && matches!(v, RawValue::Int(1)));
            let pattern = if solid { "SOLID".to_string() } else { name };
            if pattern != "SOLID" && mcad_hatch::builtin::builtin(&pattern).is_none() {
                return None;
            }
            let after = codes.get(start..)?;
            let value = |code: i32, default: f64| {
                after
                    .iter()
                    .find(|(c, _)| *c == code)
                    .and_then(|(_, v)| match v {
                        RawValue::Real(x) => Some(*x),
                        RawValue::Int(x) => Some(*x as f64),
                        RawValue::Str(_) => None,
                    })
                    .unwrap_or(default)
            };
            let scale = value(41, 1.0);
            Some(AnnotShape::Hatch {
                loops,
                pattern,
                scale: if scale > 0.0 { scale } else { 1.0 },
                angle_deg: value(52, 0.0),
            })
        }
        "MTEXT" => {
            let (_, x) = find_real(codes, 10)?;
            let (_, y) = find_real(codes, 20)?;
            let height = find_real(codes, 40)
                .map(|(_, h)| h)
                .filter(|h| *h > 0.0)
                .unwrap_or(mcad_db::DEFAULT_TEXT_HEIGHT);
            let width = find_real(codes, 41).map_or(0.0, |(_, w)| w.max(0.0));
            let attach = codes
                .iter()
                .find(|(c, _)| *c == 71)
                .and_then(|(_, v)| match v {
                    RawValue::Int(i) => Some(*i),
                    _ => None,
                })
                .unwrap_or(1);
            // Only the horizontal part of the attachment point is honoured: the box is held by
            // its top-left corner, so centre and right attachments shift by the width.
            let shift = match (attach - 1).rem_euclid(3) {
                1 => width / 2.0,
                2 => width,
                _ => 0.0,
            };
            let mut text = String::new();
            for (c, v) in codes {
                if let (3, RawValue::Str(t)) = (c, v) {
                    text.push_str(t);
                }
            }
            if let Some(t) = str_code(codes, 1) {
                text.push_str(&t);
            }
            Some(AnnotShape::MText {
                at: Point2::new(x - shift, y),
                width,
                height,
                text,
            })
        }
        _ => None,
    }
}

/// The handles of annotation records in OBJECTS.
fn claimed_annotations(parts: &[(String, &[Pair])]) -> BTreeSet<Handle> {
    let mut out = BTreeSet::new();
    for (name, body) in parts {
        if name != "OBJECTS" {
            continue;
        }
        for (kind, rec) in records(body) {
            let marked = kind == "XRECORD"
                && rec
                    .iter()
                    .any(|p| p.code == 2 && is_str(&p.value, ANNOTATION_MARKER));
            if let (true, Some(h)) = (
                marked,
                rec.iter()
                    .find(|p| p.code == 5)
                    .and_then(|p| handle_of(&p.value)),
            ) {
                out.insert(h);
            }
        }
    }
    out
}

/// The annotation record an entity's extended data says it draws, if it says so.
fn annotation_child_of(rec: &[Pair]) -> Option<Handle> {
    let at = rec
        .iter()
        .position(|p| p.code == 1001 && is_str(&p.value, ANNOTATION_APP))?;
    rec.get(at + 1)
        .filter(|p| p.code == 1000)
        .and_then(|p| handle_of(&p.value))
}

/// A table, multileader or angular dimension from its XRECORD.
fn annotation_record_of(codes: &[(i32, RawValue)]) -> Option<Annotation> {
    if !codes
        .iter()
        .any(|(c, v)| *c == 2 && is_str(v, ANNOTATION_MARKER))
    {
        return None;
    }
    let layer = str_code(codes, 8).unwrap_or_else(|| "0".to_string());
    let kind = codes.iter().find_map(|(c, v)| match (c, v) {
        (70, RawValue::Int(k)) => Some(*k),
        _ => None,
    })?;
    let reals = |code: i32| -> Vec<f64> {
        codes
            .iter()
            .filter(|(c, _)| *c == code)
            .filter_map(|(_, v)| real_of(v))
            .collect()
    };
    let point = |code: i32| -> Option<Point2> {
        Some(Point2::new(
            *reals(code).first()?,
            *reals(code + 10).first()?,
        ))
    };
    let height = reals(40).first().copied().filter(|h| *h > 0.0);
    let shape = match kind {
        1 => {
            let cols = usize::try_from(int_code(codes, 90)?).ok()?;
            let rows = usize::try_from(int_code(codes, 91)?).ok()?;
            let widths = reals(40);
            let heights = reals(41);
            let cells: Vec<String> = codes
                .iter()
                .filter(|(c, _)| *c == 1)
                .filter_map(|(_, v)| str_of(v))
                .collect();
            if cols == 0
                || rows == 0
                || widths.len() != cols
                || heights.len() != rows
                || cells.len() != cols * rows
                || widths.iter().chain(&heights).any(|v| *v <= 0.0)
            {
                return None;
            }
            AnnotShape::Table {
                at: point(10)?,
                col_widths: widths,
                row_heights: heights,
                cells,
            }
        }
        2 => AnnotShape::MLeader {
            arrow: point(10)?,
            landing: point(11)?,
            text: str_code(codes, 1).unwrap_or_default(),
            height: height?,
        },
        3 => AnnotShape::AngularDim {
            vertex: point(10)?,
            first: point(11)?,
            second: point(12)?,
            arc_at: point(13)?,
            height: height?,
        },
        _ => return None,
    };
    Some(Annotation { layer, shape })
}

fn int_code(codes: &[(i32, RawValue)], code: i32) -> Option<i64> {
    codes.iter().find_map(|(c, v)| match (c, v) {
        (c, RawValue::Int(i)) if *c == code => Some(*i),
        _ => None,
    })
}
