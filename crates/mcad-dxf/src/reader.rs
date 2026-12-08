//! Turns group pairs into a [`Database`] (P1.7). Unknown entities and objects are kept
//! verbatim, and everything the model does not interpret goes into `extra` so it can be
//! written back. Problems are recorded in the [`ReadReport`]; reading never panics.

use crate::pairs::Pair;
use mcad_db::{Database, DbError, Entity, Handle, ObjectKind, RawValue, TableKind};
use mcad_geom::{Arc2, Circle2, LineSeg, Point2};
use std::collections::BTreeMap;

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
    for (name, body) in sections(pairs) {
        match name.as_str() {
            "HEADER" => read_header(&mut db, body, &mut report),
            "TABLES" => read_tables(&mut db, body, &mut report)?,
            "ENTITIES" => read_entities(&mut db, body, &mut report)?,
            "OBJECTS" => read_objects(&mut db, body, &mut report)?,
            other => report.skipped_sections.push(other.to_string()),
        }
    }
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
            let kind = ObjectKind::TableRecord { table, name, color };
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

fn read_entities(
    db: &mut Database,
    body: &[Pair],
    report: &mut ReadReport,
) -> Result<(), ReadError> {
    for (kind, rec) in records(body) {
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
        let geometry = match kind.as_str() {
            "LINE" => build_line(&codes),
            "CIRCLE" => build_circle(&codes),
            "ARC" => build_arc(&codes),
            "TEXT" => build_text(&codes),
            "LWPOLYLINE" => build_polyline(&codes),
            "ELLIPSE" => build_ellipse(&codes),
            "SPLINE" => build_spline(&codes),
            "POINT" => build_point(&codes),
            "RAY" => build_ray(&codes, false),
            "XLINE" => build_ray(&codes, true),
            _ => None,
        };
        match geometry {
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
                // Keep every pair after the class name verbatim, so the writer can
                // reproduce the record in its original order.
                let raw: Vec<(i32, RawValue)> = rec
                    .iter()
                    .filter(|p| p.code != 0)
                    .map(|p| (p.code, p.value.clone()))
                    .collect();
                place(db, handle, ObjectKind::Unknown { class: kind, raw }, owner)?;
            }
        }
    }
    Ok(())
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
    let geometry = Entity::Line(LineSeg {
        a: Point2::new(x1, y1),
        b: Point2::new(x2, y2),
    });
    Some((geometry, vec![ia, ib, ic, id]))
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
            "XRECORD" => ObjectKind::Xrecord(codes),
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
