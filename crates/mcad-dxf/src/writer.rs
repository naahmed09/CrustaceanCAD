//! Writes a [`Database`] as DXF (P1.9), in ASCII or binary. Output is deterministic: the same
//! database always produces the same bytes. Real numbers use the shortest text that parses
//! back to the same value.

use crate::binary::{SENTINEL, int_is_32_bit};
use crate::pairs::{Pair, ValueKind, value_kind, value_text};
use mcad_db::{Database, Entity, Handle, ObjectKind, RawValue, TableKind};

/// Converts the database to group pairs in a fixed section order.
pub fn to_pairs(db: &Database) -> Vec<Pair> {
    let mut out = Vec::new();
    let mut push = |code: i32, value: RawValue| out.push(Pair { code, value });
    let s = |t: &str| RawValue::Str(t.to_string());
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
            if let ObjectKind::TableRecord {
                table: t,
                name,
                color,
            } = &rec.kind
            {
                if *t != table {
                    continue;
                }
                push(0, s(kind_name));
                push(5, s(&format!("{}", rec.handle)));
                if let Some(o) = rec.owner {
                    push(330, s(&format!("{o}")));
                }
                push(2, s(name));
                if table == TableKind::Layer {
                    push(62, RawValue::Int(i64::from(*color)));
                }
            }
        }
        push(0, s("ENDTAB"));
    }
    push(0, s("ENDSEC"));
    // ENTITIES
    push(0, s("SECTION"));
    push(2, s("ENTITIES"));
    for rec in db.objects() {
        if let ObjectKind::Entity {
            geometry,
            layer,
            extra,
        } = &rec.kind
        {
            write_entity(&mut push, rec.handle, rec.owner, geometry, layer, extra);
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
    let type_name = match geometry {
        Entity::Line(_) => "LINE",
        Entity::Circle(_) => "CIRCLE",
        Entity::Arc { .. } => "ARC",
        Entity::Text { .. } => "TEXT",
        Entity::Polyline(_) => "LWPOLYLINE",
        Entity::Ellipse(_) => "ELLIPSE",
        Entity::Spline(_) => "SPLINE",
        Entity::Point(_) => "POINT",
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
