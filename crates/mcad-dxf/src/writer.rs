//! Writes a [`Database`] as DXF (P1.9), in ASCII or binary. Output is deterministic: the same
//! database always produces the same bytes. Real numbers use the shortest text that parses
//! back to the same value.

use crate::binary::{SENTINEL, int_is_32_bit};
use crate::pairs::{Pair, ValueKind, value_kind, value_text};
use mcad_db::dimstyle::{self, DimRecord, DimShape, DimValue};
use mcad_db::{AnnotShape, Annotation};
use mcad_db::{BlockItem, Database, Entity, Handle, InsertSpec, ObjectKind, RawValue, TableKind};
use std::collections::{BTreeMap, BTreeSet};

/// Converts the database to group pairs in a fixed section order.
pub fn to_pairs(db: &Database) -> Vec<Pair> {
    let mut out = Vec::new();
    let mut push = |code: i32, value: RawValue| out.push(Pair { code, value });
    let s = |t: &str| RawValue::Str(t.to_string());
    // Handles for entities that have no object of their own (block items, the BLOCK and
    // ENDBLK records), above every handle in the database.
    let mut fresh = db.objects().map(|r| r.handle.0).max().unwrap_or(0) + 1;
    // HEADER
    push(0, s("SECTION"));
    push(2, s("HEADER"));
    for hv in db.header() {
        push(9, s(&hv.name));
        let code = match hv.value {
            RawValue::Str(_) => 1,
            RawValue::Int(_) => 70,
            RawValue::Real(_) => 40,
        };
        push(code, hv.value.clone());
    }
    push(0, s("ENDSEC"));
    // Dimensions that are written as DIMENSION entities, each with an anonymous block (ADR-0018).
    let dim_blocks: BTreeMap<Handle, DimHandles> = db
        .objects()
        .filter(|r| matches!(&r.kind, ObjectKind::Dimension(d) if d.shape.has_block()))
        .map(|r| {
            let h = DimHandles {
                record: take_fresh(&mut fresh),
                begin: take_fresh(&mut fresh),
                end: take_fresh(&mut fresh),
                entity: take_fresh(&mut fresh),
            };
            (r.handle, h)
        })
        .collect();
    // TABLES
    push(0, s("SECTION"));
    push(2, s("TABLES"));
    for (table, kind_name) in [
        (TableKind::LineType, "LTYPE"),
        (TableKind::Layer, "LAYER"),
        (TableKind::Style, "STYLE"),
        (TableKind::DimStyle, "DIMSTYLE"),
        (TableKind::BlockRecord, "BLOCK_RECORD"),
        (TableKind::AppId, "APPID"),
    ] {
        push(0, s("TABLE"));
        push(2, s(kind_name));
        for rec in db.objects() {
            let (name, color, style) = match &rec.kind {
                ObjectKind::TableRecord {
                    table: t,
                    name,
                    color,
                } if *t == table => (name.clone(), *color, None),
                ObjectKind::Block { name, .. } if table == TableKind::BlockRecord => {
                    (name.clone(), 0, None)
                }
                ObjectKind::DimStyle(style) if table == TableKind::DimStyle => {
                    (style.name.clone(), 0, Some(style))
                }
                _ => continue,
            };
            push(0, s(kind_name));
            push(5, s(&format!("{}", rec.handle)));
            if let Some(o) = rec.owner {
                push(330, s(&format!("{o}")));
            }
            push(2, s(&name));
            if table == TableKind::Layer {
                push(62, RawValue::Int(i64::from(color)));
            }
            if let Some(style) = style {
                push(70, RawValue::Int(0));
                for (var, value) in style.own_values() {
                    if let Some(code) = dimstyle::dxf_code(var) {
                        push(code, dim_raw(code, value));
                    }
                }
                // The parent style is not a DXF group, so it goes in extended data (group 1001).
                if let Some(parent) = &style.parent {
                    push(1001, s(STYLE_APP));
                    push(1000, s("PARENT"));
                    push(1000, s(parent));
                }
            }
        }
        if table == TableKind::AppId && !db.objects().any(|r| matches!(&r.kind, ObjectKind::TableRecord { table: TableKind::AppId, name, .. } if name == STYLE_APP)) {
            // The application name used by the extended data of dimension styles.
            push(0, s("APPID"));
            push(5, s(&format!("{}", take_fresh(&mut fresh))));
            push(100, s("AcDbSymbolTableRecord"));
            push(100, s("AcDbRegAppTableRecord"));
            push(2, s(STYLE_APP));
            push(70, RawValue::Int(0));
        }
        if table == TableKind::BlockRecord {
            for (dim, h) in &dim_blocks {
                push(0, s("BLOCK_RECORD"));
                push(5, s(&format!("{}", h.record)));
                push(100, s("AcDbSymbolTableRecord"));
                push(100, s("AcDbBlockTableRecord"));
                push(2, s(&anonymous_name(*dim)));
            }
        }
        push(0, s("ENDTAB"));
    }
    push(0, s("ENDSEC"));
    // BLOCKS: one BLOCK ... ENDBLK per block definition (ADR-0016).
    push(0, s("SECTION"));
    push(2, s("BLOCKS"));
    for rec in db.objects() {
        let ObjectKind::Block { name, items } = &rec.kind else {
            continue;
        };
        let begin = take_fresh(&mut fresh);
        push(0, s("BLOCK"));
        push(5, s(&format!("{begin}")));
        push(330, s(&format!("{}", rec.handle)));
        push(100, s("AcDbEntity"));
        push(8, s("0"));
        push(100, s("AcDbBlockBegin"));
        push(2, s(name));
        push(70, RawValue::Int(0));
        push(10, RawValue::Real(0.0));
        push(20, RawValue::Real(0.0));
        push(3, s(name));
        for item in items {
            write_block_item(&mut push, item, rec.handle, &mut fresh);
        }
        let end = take_fresh(&mut fresh);
        push(0, s("ENDBLK"));
        push(5, s(&format!("{end}")));
        push(330, s(&format!("{}", rec.handle)));
        push(100, s("AcDbEntity"));
        push(8, s("0"));
    }
    // The anonymous block of each dimension holds its drawn entities.
    for (dim, h) in &dim_blocks {
        let name = anonymous_name(*dim);
        push(0, s("BLOCK"));
        push(5, s(&format!("{}", h.begin)));
        push(330, s(&format!("{}", h.record)));
        push(100, s("AcDbEntity"));
        push(8, s("0"));
        push(100, s("AcDbBlockBegin"));
        push(2, s(&name));
        push(70, RawValue::Int(1));
        push(10, RawValue::Real(0.0));
        push(20, RawValue::Real(0.0));
        push(3, s(&name));
        for rec in db.objects().filter(|r| r.owner == Some(*dim)) {
            if let ObjectKind::Entity {
                geometry,
                layer,
                extra,
            } = &rec.kind
            {
                write_entity(
                    &mut push,
                    rec.handle,
                    Some(h.record),
                    geometry,
                    layer,
                    extra,
                );
            }
        }
        push(0, s("ENDBLK"));
        push(5, s(&format!("{}", h.end)));
        push(330, s(&format!("{}", h.record)));
        push(100, s("AcDbEntity"));
        push(8, s("0"));
    }
    push(0, s("ENDSEC"));
    // ENTITIES. An insert's drawn entities are left out: the INSERT draws them (ADR-0016).
    push(0, s("SECTION"));
    push(2, s("ENTITIES"));
    let inserts: BTreeSet<Handle> = db
        .objects()
        .filter(|r| matches!(r.kind, ObjectKind::Insert { .. }))
        .map(|r| r.handle)
        .collect();
    // Annotations written as their own entity (HATCH, MTEXT) leave out the entities that draw
    // them. The drawn entities of the other kinds are written as plain entities.
    let annotations: BTreeMap<Handle, bool> = db
        .objects()
        .filter_map(|r| match &r.kind {
            ObjectKind::Annotation(a) => Some((r.handle, a.shape.has_dxf_entity())),
            _ => None,
        })
        .collect();
    for rec in db.objects() {
        if rec.owner.is_some_and(|o| {
            inserts.contains(&o)
                || dim_blocks.contains_key(&o)
                || annotations.get(&o).copied().unwrap_or(false)
        }) {
            continue;
        }
        match &rec.kind {
            ObjectKind::Entity {
                geometry,
                layer,
                extra,
            } => {
                let owner = rec.owner.filter(|o| !annotations.contains_key(o));
                let mut tagged = extra.clone();
                if let Some(a) = rec.owner.filter(|o| annotations.contains_key(o)) {
                    tagged.push((1001, RawValue::Str(ANNOTATION_APP.to_string())));
                    tagged.push((1000, RawValue::Str(format!("{a}"))));
                }
                write_entity(&mut push, rec.handle, owner, geometry, layer, &tagged);
            }
            ObjectKind::Annotation(a) => write_annotation(&mut push, rec.handle, a),
            ObjectKind::Insert { spec, layer } => {
                write_insert(&mut push, rec.handle, rec.owner, spec, layer);
            }
            ObjectKind::Dimension(d) => {
                if let Some(h) = dim_blocks.get(&rec.handle) {
                    write_dimension_entity(&mut push, h.entity, anonymous_name(rec.handle), d);
                }
            }
            _ => {}
        }
    }
    push(0, s("ENDSEC"));
    // OBJECTS
    push(0, s("SECTION"));
    push(2, s("OBJECTS"));
    for rec in db.objects() {
        match &rec.kind {
            ObjectKind::Dictionary(map) => {
                push(0, s("DICTIONARY"));
                push(5, s(&format!("{}", rec.handle)));
                if let Some(o) = rec.owner {
                    push(330, s(&format!("{o}")));
                }
                for (name, h) in map {
                    push(3, s(name));
                    push(350, s(&format!("{h}")));
                }
            }
            ObjectKind::Xrecord(raw) => {
                push(0, s("XRECORD"));
                push(5, s(&format!("{}", rec.handle)));
                if let Some(o) = rec.owner {
                    push(330, s(&format!("{o}")));
                }
                for (c, v) in raw {
                    push(*c, v.clone());
                }
            }
            ObjectKind::Dimension(d) => {
                // The full record, so a reader gets back what the DIMENSION entity cannot say:
                // anchors, and leaders, which have no DIMENSION entity (ADR-0017, ADR-0018).
                push(0, s("XRECORD"));
                push(5, s(&format!("{}", rec.handle)));
                push(100, s("AcDbXrecord"));
                push(2, s(DIMENSION_MARKER));
                push(3, s(&d.style));
                push(8, s(&d.layer));
                push(70, RawValue::Int(i64::from(shape_code(&d.shape))));
                for p in d.shape.points() {
                    push(10, RawValue::Real(p.x));
                    push(20, RawValue::Real(p.y));
                }
                if let DimShape::Linear { direction, .. } = &d.shape {
                    push(11, RawValue::Real(direction.x));
                    push(21, RawValue::Real(direction.y));
                }
                for a in &d.anchors {
                    push(90, RawValue::Int(i64::try_from(a.slot).unwrap_or(0)));
                    push(340, s(&format!("{}", a.entity)));
                    push(91, RawValue::Int(i64::try_from(a.grip).unwrap_or(0)));
                }
            }
            ObjectKind::Annotation(a) if !a.shape.has_dxf_entity() => {
                write_annotation_record(&mut push, rec.handle, a);
            }
            ObjectKind::Unknown { class, raw } => {
                push(0, s(class));
                for (c, v) in raw {
                    push(*c, v.clone());
                }
            }
            _ => {}
        }
    }
    push(0, s("ENDSEC"));
    push(0, s("EOF"));
    out
}

/// The application name whose extended data carries a dimension style's parent.
pub const STYLE_APP: &str = "MCAD_DIMSTYLE";

/// The handles written for one dimension's DIMENSION entity and its anonymous block.
struct DimHandles {
    /// The anonymous block's BLOCK_RECORD.
    record: Handle,
    /// The BLOCK record.
    begin: Handle,
    /// The ENDBLK record.
    end: Handle,
    /// The DIMENSION entity.
    entity: Handle,
}

/// The name of a dimension's anonymous block: `*D` and the dimension's handle. The reader uses
/// the handle to find the dimension again.
#[must_use]
pub fn anonymous_name(dim: Handle) -> String {
    format!("*D{dim}")
}

/// The DXF shape code of a dimension record (group 70 of the DIMENSION entity, and of our
/// XRECORD): 0 linear, 1 aligned, 2 radius, 3 diameter, 4 leader.
fn shape_code(shape: &DimShape) -> i32 {
    match shape {
        DimShape::Linear { aligned: false, .. } => 0,
        DimShape::Linear { aligned: true, .. } => 1,
        DimShape::Radial {
            diameter: false, ..
        } => 2,
        DimShape::Radial { diameter: true, .. } => 3,
        DimShape::Leader { .. } => 4,
    }
}

/// Writes a DIMENSION entity. Its definition point, measured points and type are the DXF
/// ones: for a radius the on-circle point is the definition point and the centre is group 15.
fn write_dimension_entity(
    push: &mut impl FnMut(i32, RawValue),
    handle: Handle,
    block: String,
    d: &DimRecord,
) {
    let s = |t: &str| RawValue::Str(t.to_string());
    let r = RawValue::Real;
    push(0, s("DIMENSION"));
    push(5, s(&format!("{handle}")));
    push(100, s("AcDbEntity"));
    push(8, s(&d.layer));
    push(100, s("AcDbDimension"));
    push(2, s(&block));
    push(3, s(&d.style));
    push(70, RawValue::Int(i64::from(shape_code(&d.shape))));
    match &d.shape {
        DimShape::Linear {
            p1,
            p2,
            line_at,
            direction,
            ..
        } => {
            push(10, r(line_at.x));
            push(20, r(line_at.y));
            push(13, r(p1.x));
            push(23, r(p1.y));
            push(14, r(p2.x));
            push(24, r(p2.y));
            push(50, r(direction.y.atan2(direction.x).to_degrees()));
        }
        DimShape::Radial { centre, on, .. } => {
            push(10, r(on.x));
            push(20, r(on.y));
            push(15, r(centre.x));
            push(25, r(centre.y));
        }
        DimShape::Leader { .. } => {}
    }
}

/// The text that marks a dimension record in the OBJECTS section.
pub const DIMENSION_MARKER: &str = "MCAD_DIMENSION";

/// Marks the XRECORD that keeps a table, multileader or angular dimension, so a reader of this
/// program gets back the editable annotation and not just the lines and text that draw it.
pub const ANNOTATION_MARKER: &str = "MCAD_ANNOTATION";

/// The extended-data application name on the plain entities that draw such an annotation. The
/// value (group 1000) is the handle of the annotation record, so a reader that restores the
/// record can leave them out and draw them again.
pub const ANNOTATION_APP: &str = "MCAD_ANNOT";

/// Takes the next fresh handle.
fn take_fresh(fresh: &mut u64) -> Handle {
    let h = Handle(*fresh);
    *fresh += 1;
    h
}

/// A dimension style value as a DXF value.
fn dim_raw(code: i32, value: &DimValue) -> RawValue {
    match value {
        // DIMDSEP is a character, written as its code point (group 278 is an integer in DXF).
        DimValue::Text(t) if code == 278 => {
            RawValue::Int(t.chars().next().map_or(46, |c| i64::from(u32::from(c))))
        }
        DimValue::Real(v) => RawValue::Real(*v),
        DimValue::Int(i) => RawValue::Int(i64::from(*i)),
        DimValue::Text(t) => RawValue::Str(t.clone()),
    }
}

/// Writes one item of a block definition.
fn write_block_item(
    push: &mut impl FnMut(i32, RawValue),
    item: &BlockItem,
    owner: Handle,
    fresh: &mut u64,
) {
    let s = |t: &str| RawValue::Str(t.to_string());
    let r = RawValue::Real;
    match item {
        BlockItem::Entity(e) => {
            let h = take_fresh(fresh);
            write_entity(push, h, Some(owner), e, "0", &[]);
        }
        BlockItem::Layered { geometry, layer } => {
            let h = take_fresh(fresh);
            write_entity(push, h, Some(owner), geometry, layer, &[]);
        }
        BlockItem::Insert(spec) => {
            let h = take_fresh(fresh);
            write_insert(push, h, Some(owner), spec, "0");
        }
        BlockItem::AttDef { tag, default, at } => {
            let h = take_fresh(fresh);
            push(0, s("ATTDEF"));
            push(5, s(&format!("{h}")));
            push(330, s(&format!("{owner}")));
            push(100, s("AcDbEntity"));
            push(8, s("0"));
            push(100, s("AcDbText"));
            push(10, r(at.x));
            push(20, r(at.y));
            push(40, r(mcad_db::DEFAULT_TEXT_HEIGHT));
            push(1, s(default));
            push(2, s(tag));
        }
    }
}

/// Writes an INSERT and its ATTRIB values, followed by SEQEND when there are any.
fn write_insert(
    push: &mut impl FnMut(i32, RawValue),
    handle: Handle,
    owner: Option<Handle>,
    spec: &InsertSpec,
    layer: &str,
) {
    let s = |t: &str| RawValue::Str(t.to_string());
    let r = RawValue::Real;
    push(0, s("INSERT"));
    push(5, s(&format!("{handle}")));
    if let Some(o) = owner {
        push(330, s(&format!("{o}")));
    }
    push(100, s("AcDbEntity"));
    push(8, s(layer));
    push(100, s("AcDbBlockReference"));
    push(2, s(&spec.block));
    push(10, r(spec.at.x));
    push(20, r(spec.at.y));
    push(41, r(spec.sx));
    push(42, r(spec.sy));
    push(50, r(spec.rotation_deg));
    push(70, RawValue::Int(i64::from(spec.cols)));
    push(71, RawValue::Int(i64::from(spec.rows)));
    push(44, r(spec.col_spacing));
    push(45, r(spec.row_spacing));
    for (tag, value) in &spec.attribs {
        push(0, s("ATTRIB"));
        push(100, s("AcDbEntity"));
        push(8, s(layer));
        push(100, s("AcDbAttribute"));
        push(2, s(tag));
        push(1, s(value));
        push(10, r(spec.at.x));
        push(20, r(spec.at.y));
    }
    if !spec.attribs.is_empty() {
        push(0, s("SEQEND"));
        push(8, s(layer));
    }
}

fn write_entity(
    push: &mut impl FnMut(i32, RawValue),
    handle: Handle,
    owner: Option<Handle>,
    geometry: &Entity,
    layer: &str,
    extra: &[(i32, RawValue)],
) {
    let s = |t: &str| RawValue::Str(t.to_string());
    let r = RawValue::Real;
    // A solid has no DXF form without ACIS data. It is written as one 3DFACE per triangle, which
    // other programs show as a faceted surface. The first face carries the entity's handle.
    if let Entity::Solid3(solid) = geometry {
        for (i, tri) in solid.triangles.iter().enumerate() {
            push(0, s("3DFACE"));
            if i == 0 {
                push(5, s(&format!("{handle}")));
                if let Some(o) = owner {
                    push(330, s(&format!("{o}")));
                }
            }
            push(8, s(layer));
            // Corners 1 to 4; a triangle repeats the third corner as the fourth.
            for (k, p) in [tri[0], tri[1], tri[2], tri[2]].iter().enumerate() {
                let k = i32::try_from(k).unwrap_or(0);
                push(10 + k, r(p[0]));
                push(20 + k, r(p[1]));
                push(30 + k, r(p[2]));
            }
        }
        for (c, v) in extra {
            push(*c, v.clone());
        }
        return;
    }
    let type_name = match geometry {
        Entity::Line(_) | Entity::Line3 { .. } => "LINE",
        Entity::Circle(_) => "CIRCLE",
        Entity::Arc { .. } => "ARC",
        Entity::Text { .. } => "TEXT",
        Entity::Polyline(_) => "LWPOLYLINE",
        Entity::Ellipse(_) => "ELLIPSE",
        Entity::Spline(_) => "SPLINE",
        Entity::Point(_) | Entity::Point3(_) => "POINT",
        Entity::Solid3(_) => "3DFACE",
        Entity::Ray { .. } => "RAY",
        Entity::Xline { .. } => "XLINE",
    };
    push(0, s(type_name));
    push(5, s(&format!("{handle}")));
    if let Some(o) = owner {
        push(330, s(&format!("{o}")));
    }
    push(8, s(layer));
    match geometry {
        Entity::Solid3(_) => {}
        Entity::Line(l) => {
            push(10, r(l.a.x));
            push(20, r(l.a.y));
            push(11, r(l.b.x));
            push(21, r(l.b.y));
        }
        Entity::Circle(c) => {
            push(10, r(c.center.x));
            push(20, r(c.center.y));
            push(40, r(c.radius));
        }
        Entity::Arc {
            arc,
            start_deg,
            end_deg,
        } => {
            push(10, r(arc.center.x));
            push(20, r(arc.center.y));
            push(40, r(arc.radius));
            push(50, r(*start_deg));
            push(51, r(*end_deg));
        }
        Entity::Text {
            at,
            value,
            height,
            rotation_deg,
        } => {
            push(10, r(at.x));
            push(20, r(at.y));
            push(40, r(*height));
            push(1, s(value));
            push(50, r(*rotation_deg));
        }
        Entity::Polyline(pl) => {
            push(
                90,
                RawValue::Int(i64::try_from(pl.vertices.len()).unwrap_or(i64::MAX)),
            );
            push(70, RawValue::Int(i64::from(pl.closed)));
            for v in &pl.vertices {
                push(10, r(v.point.x));
                push(20, r(v.point.y));
                push(42, r(v.bulge));
            }
        }
        Entity::Ellipse(el) => {
            push(10, r(el.center.x));
            push(20, r(el.center.y));
            push(11, r(el.major.x));
            push(21, r(el.major.y));
            push(40, r(el.ratio));
            push(41, r(el.start));
            push(42, r(el.end));
        }
        Entity::Spline(c) => {
            // Flag 8 marks a planar spline. Counts are written so a reader can check them.
            push(70, RawValue::Int(8));
            push(
                71,
                RawValue::Int(i64::try_from(c.degree()).unwrap_or(i64::MAX)),
            );
            push(
                72,
                RawValue::Int(i64::try_from(c.knots().len()).unwrap_or(i64::MAX)),
            );
            push(
                73,
                RawValue::Int(i64::try_from(c.control_points().len()).unwrap_or(i64::MAX)),
            );
            for k in c.knots() {
                push(40, r(*k));
            }
            for p in c.control_points() {
                push(10, r(p.x));
                push(20, r(p.y));
            }
            for w in c.weights() {
                push(41, r(*w));
            }
        }
        Entity::Point(p) => {
            push(10, r(p.x));
            push(20, r(p.y));
        }
        Entity::Line3 { a, b } => {
            push(10, r(a.x));
            push(20, r(a.y));
            push(30, r(a.z));
            push(11, r(b.x));
            push(21, r(b.y));
            push(31, r(b.z));
        }
        Entity::Point3(p) => {
            push(10, r(p.x));
            push(20, r(p.y));
            push(30, r(p.z));
        }
        Entity::Ray { origin, direction } | Entity::Xline { origin, direction } => {
            push(10, r(origin.x));
            push(20, r(origin.y));
            push(11, r(direction.x));
            push(21, r(direction.y));
        }
    }
    for (c, v) in extra {
        push(*c, v.clone());
    }
}

/// Writes the database as ASCII DXF text with CRLF line endings.
pub fn write_ascii(db: &Database) -> String {
    let mut out = String::new();
    for p in to_pairs(db) {
        out.push_str(&format!("{:>3}\r\n", p.code));
        out.push_str(&value_text(&p.value));
        out.push_str("\r\n");
    }
    out
}

/// Writes the database as binary DXF (layout described in `binary.rs`).
pub fn write_binary(db: &Database) -> Vec<u8> {
    let mut out = SENTINEL.to_vec();
    for p in to_pairs(db) {
        let code = p.code as u16;
        out.extend_from_slice(&code.to_le_bytes());
        match value_kind(p.code) {
            ValueKind::Str => {
                if let RawValue::Str(t) = &p.value {
                    if (310..=319).contains(&p.code) {
                        // Binary chunks were stored as hex text; write them back as bytes.
                        let bytes: Vec<u8> = (0..t.len() / 2)
                            .filter_map(|i| u8::from_str_radix(t.get(i * 2..i * 2 + 2)?, 16).ok())
                            .collect();
                        out.push(bytes.len() as u8);
                        out.extend_from_slice(&bytes);
                    } else {
                        out.extend_from_slice(t.as_bytes());
                        out.push(0);
                    }
                }
            }
            ValueKind::Real => {
                let v = match p.value {
                    RawValue::Real(v) => v,
                    RawValue::Int(i) => i as f64,
                    RawValue::Str(_) => 0.0,
                };
                out.extend_from_slice(&v.to_le_bytes());
            }
            ValueKind::Int => {
                let v = match p.value {
                    RawValue::Int(i) => i,
                    RawValue::Real(r) => r as i64,
                    RawValue::Str(_) => 0,
                };
                if int_is_32_bit(p.code) {
                    out.extend_from_slice(&(v as i32).to_le_bytes());
                } else {
                    out.extend_from_slice(&(v as i16).to_le_bytes());
                }
            }
        }
    }
    out
}

/// Writes a HATCH or MTEXT annotation as its DXF entity. Other kinds write nothing here: their
/// drawn entities are written on their own.
fn write_annotation(push: &mut impl FnMut(i32, RawValue), handle: Handle, a: &Annotation) {
    let s = |t: &str| RawValue::Str(t.to_string());
    let r = RawValue::Real;
    let int = |v: usize| RawValue::Int(i64::try_from(v).unwrap_or(i64::MAX));
    match &a.shape {
        AnnotShape::Hatch {
            loops,
            pattern,
            scale,
            angle_deg,
        } => {
            let solid = pattern.eq_ignore_ascii_case("SOLID");
            let def = if solid {
                None
            } else {
                mcad_hatch::builtin::builtin(pattern)
            };
            push(0, s("HATCH"));
            push(5, s(&format!("{handle}")));
            push(100, s("AcDbEntity"));
            push(8, s(&a.layer));
            push(100, s("AcDbHatch"));
            for c in [10, 20, 30] {
                push(c, r(0.0));
            }
            push(210, r(0.0));
            push(220, r(0.0));
            push(230, r(1.0));
            push(2, s(&pattern.to_ascii_uppercase()));
            push(70, RawValue::Int(i64::from(solid)));
            push(71, RawValue::Int(0));
            push(91, int(loops.len()));
            for (i, lp) in loops.iter().enumerate() {
                // 1 = external, 2 = polyline path.
                push(92, RawValue::Int(if i == 0 { 3 } else { 2 }));
                push(72, RawValue::Int(0));
                push(73, RawValue::Int(1));
                push(93, int(lp.len()));
                for p in lp {
                    push(10, r(p.x));
                    push(20, r(p.y));
                }
                push(97, RawValue::Int(0));
            }
            push(75, RawValue::Int(0));
            push(76, RawValue::Int(1));
            if let Some(def) = def {
                push(52, r(*angle_deg));
                push(41, r(*scale));
                push(77, RawValue::Int(0));
                push(78, int(def.lines.len()));
                // The family lines are written already turned by the angle and scaled.
                let (sin, cos) = angle_deg.to_radians().sin_cos();
                let turn = |v: (f64, f64)| (v.0 * cos - v.1 * sin, v.0 * sin + v.1 * cos);
                for l in &def.lines {
                    let (bx, by) = turn(l.base);
                    let (ox, oy) = turn(l.offset);
                    push(53, r(l.angle_deg + angle_deg));
                    push(43, r(bx * scale));
                    push(44, r(by * scale));
                    push(45, r(ox * scale));
                    push(46, r(oy * scale));
                    push(79, int(l.dashes.len()));
                    for d in &l.dashes {
                        push(49, r(d * scale));
                    }
                }
            }
            push(98, RawValue::Int(0));
        }
        AnnotShape::MText {
            at,
            width,
            height,
            text,
        } => {
            push(0, s("MTEXT"));
            push(5, s(&format!("{handle}")));
            push(100, s("AcDbEntity"));
            push(8, s(&a.layer));
            push(100, s("AcDbMText"));
            push(10, r(at.x));
            push(20, r(at.y));
            push(30, r(0.0));
            push(40, r(*height));
            push(41, r(*width));
            push(71, RawValue::Int(1));
            push(72, RawValue::Int(1));
            // Text goes in chunks of at most 250 characters: code 3 for all but the last.
            let chars: Vec<char> = text.chars().collect();
            let mut chunks: Vec<String> = chars.chunks(250).map(|c| c.iter().collect()).collect();
            let last = chunks.pop().unwrap_or_default();
            for c in chunks {
                push(3, s(&c));
            }
            push(1, s(&last));
        }
        _ => {}
    }
}

/// Writes the XRECORD for an annotation that has no DXF entity of its own (table, multileader,
/// angular dimension). HATCH and MTEXT are entities and need none.
fn write_annotation_record(push: &mut impl FnMut(i32, RawValue), handle: Handle, a: &Annotation) {
    let s = |t: &str| RawValue::Str(t.to_string());
    let r = RawValue::Real;
    let pt = |push: &mut dyn FnMut(i32, RawValue), c: i32, p: &mcad_geom::Point2| {
        push(c, RawValue::Real(p.x));
        push(c + 10, RawValue::Real(p.y));
    };
    let kind = match &a.shape {
        AnnotShape::Table { .. } => 1,
        AnnotShape::MLeader { .. } => 2,
        AnnotShape::AngularDim { .. } => 3,
        AnnotShape::Hatch { .. } | AnnotShape::MText { .. } => return,
    };
    push(0, s("XRECORD"));
    push(5, s(&format!("{handle}")));
    push(100, s("AcDbXrecord"));
    push(2, s(ANNOTATION_MARKER));
    push(8, s(&a.layer));
    push(70, RawValue::Int(kind));
    match &a.shape {
        AnnotShape::Table {
            at,
            col_widths,
            row_heights,
            cells,
        } => {
            pt(push, 10, at);
            push(
                90,
                RawValue::Int(i64::try_from(col_widths.len()).unwrap_or(0)),
            );
            push(
                91,
                RawValue::Int(i64::try_from(row_heights.len()).unwrap_or(0)),
            );
            for w in col_widths {
                push(40, r(*w));
            }
            for h in row_heights {
                push(41, r(*h));
            }
            for c in cells {
                push(1, s(c));
            }
        }
        AnnotShape::MLeader {
            arrow,
            landing,
            text,
            height,
        } => {
            pt(push, 10, arrow);
            pt(push, 11, landing);
            push(40, r(*height));
            push(1, s(text));
        }
        AnnotShape::AngularDim {
            vertex,
            first,
            second,
            arc_at,
            height,
        } => {
            pt(push, 10, vertex);
            pt(push, 11, first);
            pt(push, 12, second);
            pt(push, 13, arc_at);
            push(40, r(*height));
        }
        AnnotShape::Hatch { .. } | AnnotShape::MText { .. } => {}
    }
}
