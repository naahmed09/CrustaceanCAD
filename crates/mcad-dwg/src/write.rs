//! Writes a [`Database`] as an AC1032 DWG file. **Not yet checked in a reference application.**
//!
//! The file is built from a template: the structural objects of the corpus sample (table
//! controls, dictionaries, standard styles, header variables) are kept, the sample's own
//! model-space entities are dropped, and the database's layers and entities are added as new
//! objects. The result is verified only by reading it back with this crate's reader.
//!
//! Written: LAYER, LINE, CIRCLE, ARC, POINT, TEXT, MTEXT and LWPOLYLINE. Entities that belong to
//! an INSERT are written as plain entities (blocks are flattened). Anything else is counted in
//! [`WriteReport::skipped`].
//!
//! Known limits: the file keeps the template's header variables, GUIDs and timestamps; layer
//! on/off, frozen and locked states are not written; linetypes, text styles and colours of
//! single entities are not written (everything is by layer).

use crate::bits::{BitReader, BitWriter};
use crate::container;
use crate::entities::{self, Space, kind};
use crate::error::{DwgError, corrupt};
use crate::objbuild::{ObjWriter, crc16};
use crate::objects::{open_object, parse_object_map};
use crate::write_container;
use mcad_db::{AnnotShape, Database, Entity, ObjectKind, TableKind};
use std::collections::{BTreeMap, BTreeSet};

static TEMPLATE: &[u8] = include_bytes!("../../../tests/corpus/dwg/drawing-sample-ac1032.dwg");

/// What was written and what was left out.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct WriteReport {
    /// Layers written (not counting layer 0, which the template has).
    pub layers: usize,
    /// Entities written.
    pub entities: usize,
    /// Descriptions of database objects that could not be written, with counts.
    pub skipped: BTreeMap<String, usize>,
}

impl WriteReport {
    /// A short note for the command line log, empty when everything was written.
    #[must_use]
    pub fn note(&self) -> String {
        if self.skipped.is_empty() {
            return String::new();
        }
        let parts: Vec<String> = self
            .skipped
            .iter()
            .map(|(k, n)| format!("{n} {k}"))
            .collect();
        format!("Not written to the DWG: {}.", parts.join(", "))
    }
}

struct Obj {
    handle: u64,
    bytes: Vec<u8>,
}

fn obj_len(data: &[u8], offset: usize) -> Result<usize, DwgError> {
    let mut r = BitReader::new(data);
    r.seek_bit(offset * 8);
    let size = usize::try_from(r.read_ms()?).map_err(|_| DwgError::Corrupt("size".into()))?;
    let hb = crate::objects::read_umc(&mut r)?;
    let _ = hb;
    Ok(r.bit_pos() / 8 - offset + size + 2)
}

fn copy_bits(data: &[u8], start: usize, n: usize, w: &mut BitWriter) -> Result<(), DwgError> {
    let mut r = BitReader::new(data);
    r.seek_bit(start);
    let mut left = n;
    while left > 0 {
        let k = left.min(32) as u32;
        w.write_bits(r.read_bits(k)?, k);
        left -= k as usize;
    }
    Ok(())
}

/// Reads handle references from the handle stream of an object until `count` are read.
fn read_handles(
    obj: &mut crate::objects::RawObject<'_>,
    count: usize,
) -> Result<Vec<(u8, u64)>, DwgError> {
    (0..count).map(|_| Ok(obj.handles.read_h()?)).collect()
}

/// Rebuilds a table control or block header with extra handles in its list.
fn extend_list_object(
    data: &[u8],
    offset: usize,
    kind_code: u32,
    extra: &[u64],
    list_code: u8,
    drop: &BTreeSet<u64>,
) -> Result<Vec<u8>, DwgError> {
    let mut obj = open_object(data, offset)?;
    let main_start = obj.main.bit_pos();
    let main_end = obj.main_end;
    let (_, own) = obj.main.read_h()?;
    if obj.main.read_bs()? != 0 || obj.main.read_bl()? != 0 {
        return corrupt("template object has extended data or reactors");
    }
    let xdic_missing = obj.main.read_bit()?;
    let ds = obj.main.read_bit()?;
    let after_prefix = obj.main.bit_pos();
    let is_block = kind_code == u32::from(entities::kind::BLOCK_HEADER as u8);
    let mut w = ObjWriter::new();
    w.main.write_h(0, own);
    w.main.write_bs(0);
    w.main.write_bl(0);
    w.main.write_b(xdic_missing);
    w.main.write_b(ds);
    let mut handles;
    if is_block {
        // Seven flag bits, the owned-object count, then bits kept as they are.
        copy_bits(data, after_prefix, 7, &mut w.main)?;
        obj.main.seek_bit(after_prefix + 7);
        let n = obj.main.read_bl()? as usize;
        let tail_start = obj.main.bit_pos();
        let fixed_before = 3 + usize::from(!xdic_missing); // owner, [xdic], null, block entity
        handles = read_handles(&mut obj, fixed_before + n + 2)?;
        let tail: Vec<(u8, u64)> = handles.split_off(fixed_before + n);
        let entries = handles.split_off(fixed_before);
        handles.extend(entries.into_iter().filter(|(_, v)| !drop.contains(v)));
        let kept = handles.len() - fixed_before;
        for e in extra {
            handles.push((list_code, *e));
        }
        handles.extend(tail);
        // The count sits before the kept tail bits in the main stream, so write it now.
        let mut head = BitWriter::new();
        head.write_bl((kept + extra.len()) as u32);
        let mut rebuilt = BitWriter::new();
        rebuilt.append(&w.main);
        w.main = rebuilt;
        let tail_bits = {
            let mut t = BitWriter::new();
            copy_bits(
                data,
                tail_start,
                main_end.saturating_sub(tail_start),
                &mut t,
            )?;
            t
        };
        w.main.append(&head);
        w.main.append(&tail_bits);
        if let Some(s) = obj.strings.take() {
            let mut tmp = BitWriter::new();
            copy_bits(data, s.bit_pos(), obj.string_bits, &mut tmp)?;
            w.strings.append(&tmp);
            w.force_strings();
        }
    } else {
        obj.main.seek_bit(after_prefix);
        let n = obj.main.read_bl()? as usize;
        w.main.write_bl((n + extra.len()) as u32);
        let fixed = 1 + usize::from(!xdic_missing);
        handles = read_handles(&mut obj, fixed + n)?;
        for e in extra {
            handles.push((list_code, *e));
        }
    }
    let _ = main_start;
    for (c, v) in handles {
        w.handles.write_h(c, v);
    }
    Ok(w.finish(kind_code))
}

fn entity_common(w: &mut ObjWriter, handle: u64, layer: u64) {
    w.main.write_h(0, handle);
    w.main.write_bs(0); // no extended data
    w.main.write_b(false); // no proxy graphics
    w.main.write_bb(2); // model space
    w.main.write_bl(0); // reactors
    w.main.write_b(true); // no extension dictionary
    w.main.write_b(false); // no binary data
    w.main.write_bs(0x100); // colour by layer
    w.main.write_bd(1.0); // linetype scale
    w.main.write_bb(0); // linetype by layer
    w.main.write_bb(0); // plot style by layer
    w.main.write_bb(0); // material by layer
    w.main.write_rc(0); // shadow flags
    for _ in 0..3 {
        w.main.write_b(false); // visual style flags
    }
    w.main.write_bs(0); // visible
    w.main.write_rc(29); // lineweight by layer
    w.handles.write_h(5, layer);
}

fn write_dd_full(w: &mut BitWriter, v: f64) {
    w.write_bb(3);
    w.write_rd(v);
}

fn write_xy_dd(w: &mut BitWriter, prev: (f64, f64), p: (f64, f64)) {
    for (a, b) in [(prev.0, p.0), (prev.1, p.1)] {
        if a == b {
            w.write_bb(0);
        } else {
            write_dd_full(w, b);
        }
    }
}

fn encode_entity(e: &Entity, handle: u64, layer: u64) -> Option<Vec<u8>> {
    let mut w = ObjWriter::new();
    entity_common(&mut w, handle, layer);
    let code = match e {
        Entity::Line(l) => {
            w.main.write_b(true); // z is zero
            w.main.write_rd(l.a.x);
            write_dd_full(&mut w.main, l.b.x);
            w.main.write_rd(l.a.y);
            write_dd_full(&mut w.main, l.b.y);
            kind::LINE
        }
        Entity::Circle(c) => {
            for v in [c.center.x, c.center.y, 0.0, c.radius] {
                w.main.write_bd(v);
            }
            w.main.write_bt(0.0);
            w.main.write_be([0.0, 0.0, 1.0]);
            kind::CIRCLE
        }
        Entity::Arc { arc, .. } => {
            for v in [arc.center.x, arc.center.y, 0.0, arc.radius] {
                w.main.write_bd(v);
            }
            w.main.write_bt(0.0);
            w.main.write_be([0.0, 0.0, 1.0]);
            w.main.write_bd(arc.start);
            w.main.write_bd(arc.end);
            kind::ARC
        }
        Entity::Point(p) => {
            for v in [p.x, p.y, 0.0] {
                w.main.write_bd(v);
            }
            w.main.write_bt(0.0);
            w.main.write_be([0.0, 0.0, 1.0]);
            w.main.write_bd(0.0);
            kind::POINT
        }
        Entity::Text {
            at,
            value,
            height,
            rotation_deg,
        } => {
            // Data flags: no elevation (1), alignment point equals insertion (2), no oblique (4),
            // default width factor (0x10), generation (0x20), horizontal (0x40), vertical (0x80).
            let rot = rotation_deg.to_radians();
            let mut flags = 0x01 | 0x02 | 0x04 | 0x10 | 0x20 | 0x40 | 0x80;
            if rot == 0.0 {
                flags |= 0x08;
            }
            w.main.write_rc(flags);
            w.main.write_rd(at.x);
            w.main.write_rd(at.y);
            w.main.write_be([0.0, 0.0, 1.0]);
            w.main.write_bt(0.0);
            if rot != 0.0 {
                w.main.write_rd(rot);
            }
            w.main.write_rd(*height);
            w.string(value);
            // Text style handle: the first style in the template's table is "Standard".
            w.handles.write_h(5, 0x11);
            kind::TEXT
        }
        Entity::Polyline(p) => {
            let has_bulge = p.vertices.iter().any(|v| v.bulge != 0.0);
            let mut flag: u16 = 0;
            if has_bulge {
                flag |= 16;
            }
            if p.closed {
                flag |= 512;
            }
            w.main.write_bs(flag);
            w.main.write_bl(p.vertices.len() as u32);
            if has_bulge {
                w.main.write_bl(p.vertices.len() as u32);
            }
            let mut prev: Option<(f64, f64)> = None;
            for v in &p.vertices {
                let cur = (v.point.x, v.point.y);
                match prev {
                    None => {
                        w.main.write_rd(cur.0);
                        w.main.write_rd(cur.1);
                    }
                    Some(pv) => write_xy_dd(&mut w.main, pv, cur),
                }
                prev = Some(cur);
            }
            if has_bulge {
                for v in &p.vertices {
                    w.main.write_bd(v.bulge);
                }
            }
            kind::LWPOLYLINE
        }
        _ => return None,
    };
    Some(w.finish(code))
}

fn encode_mtext(
    at: (f64, f64),
    width: f64,
    height: f64,
    text: &str,
    handle: u64,
    layer: u64,
) -> Vec<u8> {
    let mut w = ObjWriter::new();
    entity_common(&mut w, handle, layer);
    for v in [at.0, at.1, 0.0] {
        w.main.write_bd(v); // insertion point
    }
    for v in [0.0, 0.0, 1.0] {
        w.main.write_bd(v); // extrusion
    }
    for v in [1.0, 0.0, 0.0] {
        w.main.write_bd(v); // x axis direction
    }
    w.main.write_bd(width);
    w.main.write_bd(0.0); // rectangle height
    w.main.write_bd(height);
    w.main.write_bs(1); // attachment: top left
    w.main.write_bs(5); // drawing direction: by style
    w.main.write_bd(height); // extents height
    w.main.write_bd(width); // extents width
    w.string(text);
    w.main.write_bs(1); // line spacing style
    w.main.write_bd(1.0); // line spacing factor
    w.main.write_b(false);
    w.main.write_bl(0); // no background
    w.handles.write_h(5, 0x11); // text style
    w.finish(kind::MTEXT)
}

fn encode_layer(name: &str, aci: i16, handle: u64, template_handles: &[(u8, u64)]) -> Vec<u8> {
    let mut w = ObjWriter::new();
    w.main.write_h(0, handle);
    w.main.write_bs(0);
    w.main.write_bl(0);
    w.main.write_b(true); // no extension dictionary
    w.main.write_b(false);
    w.string(name);
    w.main.write_bs(0);
    w.main.write_bs(0x03F0); // visible, plotted, default lineweight
    w.main.write_bs(0);
    w.main
        .write_bl(0xC200_0000 | u32::from(aci.unsigned_abs().clamp(1, 255)));
    w.main.write_rc(0);
    for (i, (c, v)) in template_handles.iter().enumerate() {
        if i != 1 {
            // Entry 1 is the template layer's extension dictionary; new layers have none.
            w.handles.write_h(*c, *v);
        }
    }
    w.finish(kind::LAYER)
}

/// Where the seed (next free handle) is stored in the template's header sections.
fn patch_seed(header: &mut [u8], aux: &mut [u8], old: u64, new: u64) -> Result<(), DwgError> {
    // AuxHeader: a little-endian 32-bit copy of the seed.
    let old32 = (old as u32).to_le_bytes();
    let hits: Vec<usize> = (0..aux.len().saturating_sub(3))
        .filter(|i| aux.get(*i..*i + 4) == Some(old32.as_slice()))
        .collect();
    let [at] = hits.as_slice() else {
        return corrupt("template seed not found in the auxiliary header");
    };
    if let Some(d) = aux.get_mut(*at..*at + 4) {
        d.copy_from_slice(&(new as u32).to_le_bytes());
    }
    // Header: the seed as a handle reference (code 0, two bytes) at some bit offset.
    if old > 0xFFFF || new > 0xFFFF {
        return Err(DwgError::Corrupt(
            "drawing too large to write yet (over 65,535 objects)".into(),
        ));
    }
    // Header: the seed as a handle reference (code 0, two bytes: 0x02 then the value) at any bit.
    let total = header.len() * 8;
    let mut found = Vec::new();
    let mut r = BitReader::new(header);
    for pos in 0..total.saturating_sub(24) {
        r.seek_bit(pos);
        if r.read_bits(8).ok() == Some(0x02) && r.read_bits(16).ok() == Some(old) {
            found.push(pos);
        }
    }
    let [pos] = found.as_slice() else {
        return corrupt("template seed not found in the header");
    };
    let pos = *pos;
    let value = (0x02u64 << 16) | new;
    for i in 0..24 {
        let bit = (value >> (23 - i)) & 1;
        let at = pos + i;
        if let Some(byte) = header.get_mut(at / 8) {
            let mask = 0x80u8 >> (at % 8);
            if bit == 1 {
                *byte |= mask;
            } else {
                *byte &= !mask;
            }
        }
    }
    // The header section ends with a CRC over bytes 16..len-18 (size field and data).
    let end = header.len().saturating_sub(18);
    let crc = crc16(header.get(16..end).unwrap_or(&[]));
    if let Some(d) = header.get_mut(end..end + 2) {
        d.copy_from_slice(&crc.to_le_bytes());
    }
    Ok(())
}

fn build_handle_map(objects: &[Obj], first_offset: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut entries: Vec<u8> = Vec::new();
    let (mut last_handle, mut last_loc) = (0u64, 0i64);
    let mut offset = first_offset as i64;
    let flush = |entries: &mut Vec<u8>, out: &mut Vec<u8>| {
        if entries.is_empty() {
            return;
        }
        let size = entries.len() + 2;
        let mut page = vec![(size >> 8) as u8, size as u8];
        page.extend_from_slice(entries);
        let crc = crc16(&page);
        out.extend_from_slice(&page);
        out.extend_from_slice(&crc.to_be_bytes());
        entries.clear();
    };
    for o in objects {
        let mut e = BitWriter::new();
        let mut dh = o.handle - last_handle;
        loop {
            let low = (dh & 0x7F) as u8;
            dh >>= 7;
            if dh == 0 {
                e.write_rc(low);
                break;
            }
            e.write_rc(low | 0x80);
        }
        e.write_mc(offset - last_loc);
        entries.extend_from_slice(&e.into_bytes());
        last_handle = o.handle;
        last_loc = offset;
        offset += o.bytes.len() as i64;
        if entries.len() > 2000 {
            flush(&mut entries, &mut out);
            last_handle = last_handle.min(last_handle); // deltas continue across pages
        }
    }
    flush(&mut entries, &mut out);
    out.extend_from_slice(&[0x00, 0x02]);
    out.extend_from_slice(&crc16(&[0x00, 0x02]).to_be_bytes());
    out
}

/// Writes `db` as an AC1032 DWG file.
///
/// # Errors
/// [`DwgError`] when the built-in template cannot be read or the drawing does not fit the format.
pub fn write_dwg(db: &Database) -> Result<(Vec<u8>, WriteReport), DwgError> {
    let c = container::parse(TEMPLATE)?;
    let empty = Vec::new();
    let data = c.sections.get("AcDb:AcDbObjects").unwrap_or(&empty);
    let map = parse_object_map(c.sections.get("AcDb:Handles").unwrap_or(&empty))?;
    let mut report = WriteReport::default();

    // Split the template into object records; find what we must edit.
    let mut keep: Vec<Obj> = Vec::new();
    let mut model_space: Option<u64> = None;
    let mut layer_control: Option<u64> = None;
    let mut layer_zero: Option<u64> = None;
    let mut ms_entities: BTreeSet<u64> = BTreeSet::new();
    let mut offsets: BTreeMap<u64, usize> = BTreeMap::new();
    for (&handle, &offset) in &map {
        offsets.insert(handle, offset);
        let len = obj_len(data, offset)?;
        let bytes = data
            .get(offset..offset + len)
            .map_or_else(|| corrupt("object past its section"), Ok)?
            .to_vec();
        let mut obj = open_object(data, offset)?;
        let k = obj.kind;
        if kind::ENTITIES.contains(&k) {
            if let Ok(head) = entities::read_entity_header(&mut obj) {
                if head.space == Space::Model {
                    ms_entities.insert(handle);
                    continue; // the template's own drawing is dropped
                }
            }
        } else if k == kind::BLOCK_HEADER {
            if let Ok((h, name)) = entities::read_block_header_name(&mut obj) {
                if name.eq_ignore_ascii_case("*Model_Space") {
                    model_space = Some(h);
                }
            }
        } else if k == 50 && layer_control.is_none() {
            layer_control = Some(handle);
        } else if k == kind::LAYER {
            if let Ok((h, rec)) = entities::read_layer(&mut obj) {
                if rec.name == "0" {
                    layer_zero = Some(h);
                }
            }
        }
        keep.push(Obj { handle, bytes });
    }
    let (Some(ms), Some(lc), Some(l0)) = (model_space, layer_control, layer_zero) else {
        return corrupt("template lacks model space, layer table or layer 0");
    };
    let max_handle = map.keys().next_back().copied().unwrap_or(0);
    let seed_old = {
        let aux = c.sections.get("AcDb:AuxHeader").unwrap_or(&empty);
        let cands: Vec<u64> = (0..aux.len().saturating_sub(3))
            .filter_map(|i| {
                let v = u64::from(u32::from_le_bytes([
                    *aux.get(i)?,
                    *aux.get(i + 1)?,
                    *aux.get(i + 2)?,
                    *aux.get(i + 3)?,
                ]));
                (v > max_handle && v <= max_handle + 0x40).then_some(v)
            })
            .collect();
        match cands.as_slice() {
            [v] => *v,
            _ => return corrupt("template seed not found"),
        }
    };
    let mut next = seed_old;

    // Layers.
    let l0_handles = {
        let off = offsets.get(&l0).copied().unwrap_or(0);
        let mut o = open_object(data, off)?;
        // Prefix, then the 7 handles the template layer holds (owner, dictionary, 5 references).
        let _ = entities::read_layer(&mut o);
        let mut o = open_object(data, off)?;
        let _ = entities::read_layer(&mut o)?;
        let mut hs = Vec::new();
        while hs.len() < 7 {
            hs.push(o.handles.read_h()?);
        }
        hs
    };
    let mut layer_handles: BTreeMap<String, u64> = BTreeMap::new();
    layer_handles.insert("0".to_string(), l0);
    let mut new_objects: Vec<Obj> = Vec::new();
    let mut new_layer_list: Vec<u64> = Vec::new();
    for rec in db.objects() {
        if let ObjectKind::TableRecord {
            table: TableKind::Layer,
            name,
            color,
        } = &rec.kind
        {
            if layer_handles.keys().any(|k| k.eq_ignore_ascii_case(name)) {
                continue;
            }
            let h = next;
            next += 1;
            layer_handles.insert(name.clone(), h);
            new_layer_list.push(h);
            new_objects.push(Obj {
                handle: h,
                bytes: encode_layer(name, *color, h, &l0_handles),
            });
            report.layers += 1;
        }
    }

    // Entities.
    let owned_by_drawn: BTreeSet<_> = db
        .objects()
        .filter_map(|r| match &r.kind {
            ObjectKind::Annotation(a) if a.shape.has_dxf_entity() => Some(r.handle),
            _ => None,
        })
        .collect();
    let mut entity_handles: Vec<u64> = Vec::new();
    for rec in db.objects() {
        let layer_of = |name: &str, report: &mut WriteReport| -> u64 {
            let _ = &report;
            layer_handles
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map_or(l0, |(_, h)| *h)
        };
        match &rec.kind {
            ObjectKind::Entity {
                geometry, layer, ..
            } => {
                if rec.owner.is_some_and(|o| owned_by_drawn.contains(&o)) {
                    continue;
                }
                let h = next;
                let lh = layer_of(layer, &mut report);
                match encode_entity(geometry, h, lh) {
                    Some(bytes) => {
                        next += 1;
                        entity_handles.push(h);
                        new_objects.push(Obj { handle: h, bytes });
                        report.entities += 1;
                    }
                    None => {
                        *report
                            .skipped
                            .entry("entities of types not supported yet".into())
                            .or_insert(0) += 1
                    }
                }
            }
            ObjectKind::Annotation(a) => match &a.shape {
                AnnotShape::MText {
                    at,
                    width,
                    height,
                    text,
                } => {
                    let h = next;
                    next += 1;
                    let lh = layer_of(&a.layer, &mut report);
                    entity_handles.push(h);
                    new_objects.push(Obj {
                        handle: h,
                        bytes: encode_mtext((at.x, at.y), *width, *height, text, h, lh),
                    });
                    report.entities += 1;
                }
                _ => {
                    *report
                        .skipped
                        .entry("hatches, tables and other annotations".into())
                        .or_insert(0) += 1
                }
            },
            ObjectKind::Insert { .. } | ObjectKind::Dimension(_) => {
                *report
                    .skipped
                    .entry("block references and dimensions (their drawn lines are written)".into())
                    .or_insert(0) += 0;
            }
            _ => {}
        }
    }
    report.skipped.retain(|_, n| *n > 0);

    // Edit the lists in the template's model space and layer table.
    for o in &mut keep {
        if o.handle == lc {
            let off = offsets.get(&lc).copied().unwrap_or(0);
            o.bytes = extend_list_object(data, off, 50, &new_layer_list, 2, &BTreeSet::new())?;
        } else if o.handle == ms {
            let off = offsets.get(&ms).copied().unwrap_or(0);
            o.bytes = extend_list_object(
                data,
                off,
                u32::from(kind::BLOCK_HEADER as u8),
                &entity_handles,
                3,
                &ms_entities,
            )?;
        }
    }
    // The template's model-space list still names its dropped entities; remove them.
    let _ = ms_entities;
    keep.extend(new_objects);
    keep.sort_by_key(|o| o.handle);

    // Sections.
    let prefix = data.get(..4).unwrap_or(&[]).to_vec();
    let mut objects_section = prefix.clone();
    for o in &keep {
        objects_section.extend_from_slice(&o.bytes);
    }
    let handles_section = build_handle_map(&keep, prefix.len());
    let mut header = c.sections.get("AcDb:Header").cloned().unwrap_or_default();
    let mut aux = c
        .sections
        .get("AcDb:AuxHeader")
        .cloned()
        .unwrap_or_default();
    patch_seed(&mut header, &mut aux, seed_old, next)?;
    let mut free = c
        .sections
        .get("AcDb:ObjFreeSpace")
        .cloned()
        .unwrap_or_default();
    if let Some(d) = free.get_mut(8..12) {
        d.copy_from_slice(&(keep.len() as u32).to_le_bytes());
    }

    let small = [
        "AcDb:Preview",
        "AcDb:SummaryInfo",
        "AcDb:AppInfo",
        "AcDb:AppInfoHistory",
    ];
    let mut sections: Vec<(String, Vec<u8>, bool)> = Vec::new();
    for (name, bytes) in &c.sections {
        if name.is_empty() {
            continue;
        }
        let bytes = match name.as_str() {
            "AcDb:AcDbObjects" => objects_section.clone(),
            "AcDb:Handles" => handles_section.clone(),
            "AcDb:Header" => header.clone(),
            "AcDb:AuxHeader" => aux.clone(),
            "AcDb:ObjFreeSpace" => free.clone(),
            _ => bytes.clone(),
        };
        sections.push((name.clone(), bytes, !small.contains(&name.as_str())));
    }
    let file = write_container::write("AC1032", c.codepage, &sections)?;
    Ok((file, report))
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unwrap_used
)]
mod tests {
    use super::*;
    use mcad_geom::{LineSeg, Point2};

    /// the reference application's LINE record in the sample and ours decode to the same entity, layer and handle.
    /// The records need not be byte-identical: `DD` fields have several valid forms.
    #[test]
    fn line_encoding_matches_the_sample_semantically() {
        let c = container::parse(TEMPLATE).expect("parse");
        let data = c.sections.get("AcDb:AcDbObjects").expect("objects");
        let map = parse_object_map(c.sections.get("AcDb:Handles").expect("handles")).expect("map");
        let off = *map.get(&0x265).expect("line");
        let len = obj_len(data, off).expect("len");
        let original = data.get(off..off + len).expect("bytes");
        let line = Entity::Line(LineSeg {
            a: Point2::new(9.373_707_910_331_879, 8.958_847_506_685_673),
            b: Point2::new(15.565_136_514_637_212, 18.307_345_539_360_433),
        });
        let ours = encode_entity(&line, 0x265, 0x10).expect("encodes");
        // Both records read back as the same entity on the same layer.
        for bytes in [original, ours.as_slice()] {
            let mut o = open_object(bytes, 0).expect("opens");
            let head = entities::read_entity_header(&mut o).expect("header");
            assert_eq!((head.handle, head.layer), (0x265, 0x10));
            let body = entities::read_entity_body(&mut o, kind::LINE).expect("body");
            assert_eq!(body, Some(entities::Decoded::Geometry(line.clone())),);
        }
    }
}
