//! Dimension, leader and layer commands on the typed command line (P11.9, partial).
//!
//! DIMLINEAR, DIMALIGNED, DIMRADIUS, DIMDIAMETER and LEADER collect their points one line at a
//! time, then generate the geometry with `mcad-dim` using the drawing's current dimension style.
//! Linear, aligned, baseline and continue dimensions are stored as objects that keep their
//! measured points and regenerate when their style changes (ADR-0017). Radius, diameter and
//! leader results are plain lines and text. CLAYER sets the current layer, creating it if needed.
//!
//! Not done: a dimension does not follow the entity it measures. Arrowheads are stored as
//! outlines (the filled arrow is not a model entity). Text is stored without its rotation. The
//! style defaults are unverified against a reference application.

use std::cell::RefCell;
use std::rc::Rc;

use mcad_db::dimstyle::{Anchor, DimRecord, DimShape, DimStyles, DimValue};
use mcad_db::txn::Transaction;
use mcad_db::{Database, Entity, Handle, ObjectKind, TableKind};
use mcad_dim::DimError;
use mcad_dim::leader::{LeaderStyle, leader};
use mcad_dim::{DimBlock, DimParams, Piece};
use mcad_geom::{LineSeg, Point2};

use crate::draw::parse_point;
use crate::{Document, Outcome, Session};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Linear,
    Aligned,
    Radius,
    Diameter,
    Leader,
    /// DIMBASELINE: a linear dimension from the first origin of the previous one.
    Baseline,
    /// DIMCONTINUE: a linear dimension from the second origin of the previous one.
    Continue,
}

/// The feature points and direction of the last linear dimension, which baseline and continue
/// start from.
#[derive(Debug, Clone, Copy, PartialEq)]
struct LastLinear {
    p1: Point2,
    p2: Point2,
    direction: mcad_geom::Vector2,
}

fn prompt(kind: Kind, have: usize) -> String {
    match (kind, have) {
        (Kind::Linear | Kind::Aligned, 0) => "Specify first extension line origin:".into(),
        (Kind::Linear | Kind::Aligned, 1) => "Specify second extension line origin:".into(),
        (Kind::Linear | Kind::Aligned, _) => "Specify dimension line location:".into(),
        (Kind::Baseline | Kind::Continue, 0 | 1) => "Specify second extension line origin:".into(),
        (Kind::Baseline | Kind::Continue, _) => "Specify dimension line location:".into(),
        (Kind::Radius | Kind::Diameter, 0) => "Specify centre point:".into(),
        (Kind::Radius | Kind::Diameter, _) => "Specify point on the circle:".into(),
        (Kind::Leader, 0) => "Specify leader start point:".into(),
        (Kind::Leader, _) => "Specify next point, Enter to finish:".into(),
    }
}

fn real(styles: &DimStyles, style: &str, name: &str) -> Option<f64> {
    match styles.resolve(style, name) {
        Ok(DimValue::Real(v)) => Some(v),
        Ok(DimValue::Int(i)) => Some(f64::from(i)),
        _ => None,
    }
}

/// The dimension parameters of the `STANDARD` style. Anything unset keeps the `mcad-dim`
/// default.
#[must_use]
pub fn dim_params(styles: &DimStyles) -> DimParams {
    dim_params_for(styles, "STANDARD")
}

/// The dimension parameters of the named style, with its parents. Anything unset keeps the
/// `mcad-dim` default.
#[must_use]
pub fn dim_params_for(styles: &DimStyles, style: &str) -> DimParams {
    let d = DimParams::default();
    let decimals = match styles.resolve(style, "DIMDEC") {
        Ok(DimValue::Int(i)) => usize::try_from(i).unwrap_or(d.decimals),
        _ => d.decimals,
    };
    DimParams {
        arrow_size: real(styles, style, "DIMASZ").unwrap_or(d.arrow_size),
        ext_offset: real(styles, style, "DIMEXO").unwrap_or(d.ext_offset),
        ext_extension: real(styles, style, "DIMEXE").unwrap_or(d.ext_extension),
        text_gap: real(styles, style, "DIMGAP").unwrap_or(d.text_gap),
        text_height: real(styles, style, "DIMTXT").unwrap_or(d.text_height),
        decimals,
    }
}

/// Makes the drawn pieces of a dimension record with the given parameters (ADR-0017, ADR-0018).
fn build(record: &DimRecord, params: &DimParams) -> Result<DimBlock, DimError> {
    match &record.shape {
        DimShape::Linear {
            p1,
            p2,
            line_at,
            direction,
            ..
        } => mcad_dim::linear(*p1, *p2, *direction, *line_at, params),
        DimShape::Radial {
            centre,
            on,
            diameter,
        } => {
            let (dx, dy) = (on.x - centre.x, on.y - centre.y);
            let radius = (dx * dx + dy * dy).sqrt();
            let angle = dy.atan2(dx).to_degrees();
            if *diameter {
                mcad_dim::diameter(*centre, radius, angle, params)
            } else {
                mcad_dim::radial(*centre, radius, angle, params)
            }
        }
        DimShape::Leader { points } => leader(points, &LeaderStyle::default()),
    }
}

/// Regenerates the drawn entities of a stored dimension from its record and style, in the
/// transaction. Anchored points first follow their entities, and the record is updated if they
/// moved. The old drawn entities it owns are erased first.
///
/// # Errors
/// A text description when `dimension` is not a dimension or the geometry cannot be made.
pub fn regenerate(
    db: &mut Database,
    txn: &mut Transaction,
    dimension: Handle,
    styles: &DimStyles,
) -> Result<(), String> {
    let mut record = match db.get(dimension).map(|r| &r.kind) {
        Some(ObjectKind::Dimension(record)) => record.clone(),
        _ => return Err(format!("{dimension} is not a dimension")),
    };
    if record.resolve_anchors(db) {
        txn.modify(db, dimension, ObjectKind::Dimension(record.clone()))
            .map_err(|e| e.to_string())?;
    }
    let params = dim_params_for(styles, &record.style);
    let block = build(&record, &params).map_err(|e| e.to_string())?;
    let old: Vec<Handle> = db
        .objects()
        .filter(|r| r.owner == Some(dimension) && matches!(r.kind, ObjectKind::Entity { .. }))
        .map(|r| r.handle)
        .collect();
    for h in old {
        txn.erase(db, h).map_err(|e| e.to_string())?;
    }
    for geometry in piece_entities(&block) {
        txn.add(
            db,
            ObjectKind::Entity {
                geometry,
                layer: record.layer.clone(),
                extra: Vec::new(),
            },
            Some(dimension),
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Moves the anchored points of every dimension that follows a changed entity, and regenerates
/// those dimensions. Returns true when any dimension changed. Called after each database change,
/// so the change and its dimension updates undo together (ADR-0018).
pub fn refresh_anchored(doc: &mut Document) -> bool {
    let styles = doc.dim_styles();
    let candidates: Vec<Handle> = doc
        .db
        .objects()
        .filter_map(|r| match &r.kind {
            ObjectKind::Dimension(rec) if !rec.anchors.is_empty() => {
                let mut probe = rec.clone();
                probe.resolve_anchors(&doc.db).then_some(r.handle)
            }
            _ => None,
        })
        .collect();
    if candidates.is_empty() {
        return false;
    }
    let mut txn = Transaction::new();
    for h in &candidates {
        if let Err(e) = regenerate(&mut doc.db, &mut txn, *h, &styles) {
            txn.abort(&mut doc.db);
            drop(e);
            return false;
        }
    }
    txn.commit(&mut doc.history);
    true
}

/// How far, in drawing units, a typed point may be from a grip and still snap to it. The
/// command line has no cursor, so this stands in for the object snap aperture.
pub const DIM_SNAP_APERTURE: f64 = 0.5;

/// The grip nearest to `p` within [`DIM_SNAP_APERTURE`], or `p` itself when there is none. A
/// measured point snapped this way lands exactly on the grip, so it can be anchored (ADR-0018).
#[must_use]
pub fn snap_to_grip(db: &Database, p: Point2) -> Point2 {
    let mut best: Option<(f64, Point2)> = None;
    for r in db.objects() {
        let ObjectKind::Entity { geometry, .. } = &r.kind else {
            continue;
        };
        for g in mcad_db::grip_points(geometry) {
            let d = ((g.x - p.x).powi(2) + (g.y - p.y).powi(2)).sqrt();
            if d <= DIM_SNAP_APERTURE && best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, g));
            }
        }
    }
    best.map_or(p, |(_, g)| g)
}

/// The anchors for measured points: each point that sits on a grip of an entity follows it.
#[must_use]
pub fn anchors_for(db: &Database, points: &[Point2]) -> Vec<Anchor> {
    let mut out = Vec::new();
    for (slot, p) in points.iter().enumerate() {
        let found = db.objects().find_map(|r| match &r.kind {
            ObjectKind::Entity { geometry, .. } => mcad_db::grip_points(geometry)
                .iter()
                .position(|g| (g.x - p.x).abs() < 1e-9 && (g.y - p.y).abs() < 1e-9)
                .map(|grip| Anchor {
                    slot,
                    entity: r.handle,
                    grip,
                }),
            _ => None,
        });
        out.extend(found);
    }
    out
}

/// Regenerates every stored dimension that uses the named style, as one undo step. Returns how
/// many were regenerated.
///
/// # Errors
/// A text description of the first failure. Nothing changes when this fails.
pub fn regenerate_style(doc: &mut Document, style: &str) -> Result<usize, String> {
    let styles = doc.dim_styles();
    let users: Vec<Handle> = doc
        .db
        .objects()
        .filter_map(|r| match &r.kind {
            ObjectKind::Dimension(rec) if rec.style.eq_ignore_ascii_case(style) => Some(r.handle),
            _ => None,
        })
        .collect();
    let mut txn = Transaction::new();
    for h in &users {
        if let Err(e) = regenerate(&mut doc.db, &mut txn, *h, &styles) {
            txn.abort(&mut doc.db);
            return Err(e);
        }
    }
    if !users.is_empty() {
        txn.commit(&mut doc.history);
        doc.record_db_change();
    }
    Ok(users.len())
}

/// Turns generated pieces into drawing entities. An arrowhead becomes its outline, and text
/// loses its rotation.
#[must_use]
pub fn piece_entities(block: &DimBlock) -> Vec<Entity> {
    let mut out = Vec::new();
    for piece in &block.pieces {
        match piece {
            Piece::Line(seg) => out.push(Entity::Line(*seg)),
            Piece::Arrow([a, b, c]) => {
                for (p, q) in [(a, b), (b, c), (c, a)] {
                    out.push(Entity::Line(LineSeg { a: *p, b: *q }));
                }
            }
            Piece::Text {
                at,
                value,
                rotation_deg,
                ..
            } => out.push(Entity::Text {
                at: *at,
                value: value.clone(),
                height: mcad_db::DEFAULT_TEXT_HEIGHT,
                rotation_deg: *rotation_deg,
            }),
        }
    }
    out
}

/// Makes `name` a layer if it is not one already, and sets it as the current layer.
///
/// # Errors
/// The database error text, if the layer record cannot be added.
pub fn set_current_layer(doc: &mut Document, name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("a layer needs a name".to_string());
    }
    if doc.db.table_lookup(TableKind::Layer, name).is_none() {
        let mut tx = Transaction::new();
        let kind = ObjectKind::TableRecord {
            table: TableKind::Layer,
            name: name.to_string(),
            color: 7,
        };
        match tx.add(&mut doc.db, kind, None) {
            Ok(_) => {
                tx.commit(&mut doc.history);
                doc.record_db_change();
            }
            Err(e) => {
                tx.abort(&mut doc.db);
                return Err(format!("could not create layer {name}: {e}"));
            }
        }
    }
    doc.current_layer = name.to_string();
    Ok(())
}

/// Runs one dimension or leader command with one line of input.
fn run(
    kind: Kind,
    s: &mut Session,
    text: &str,
    points: &mut Vec<Point2>,
    memory: &RefCell<Option<LastLinear>>,
) -> Outcome {
    if s.is_starting() {
        points.clear();
        if s.document().is_none() {
            return Outcome::Error("no drawing is open".to_string());
        }
        if matches!(kind, Kind::Baseline | Kind::Continue) {
            let Some(last) = *memory.borrow() else {
                return Outcome::Error("no linear dimension to continue from".to_string());
            };
            // Baseline keeps the first origin of the last dimension; continue keeps the second.
            points.push(if kind == Kind::Baseline {
                last.p1
            } else {
                last.p2
            });
            return Outcome::Ask(prompt(kind, 1));
        }
        return Outcome::Ask(prompt(kind, 0));
    }
    let last = points.last().copied();
    if kind == Kind::Leader && text.is_empty() {
        if points.len() < 2 {
            points.clear();
            return Outcome::Error("a leader needs at least two points".to_string());
        }
        let measured = points.clone();
        points.clear();
        let (style, layer) = match s.document() {
            Some(d) => (d.current_dim_style(), d.current_layer.clone()),
            None => return Outcome::Error("no drawing is open".to_string()),
        };
        let anchors = s
            .document()
            .map(|d| anchors_for(&d.db, &measured))
            .unwrap_or_default();
        return store_dimension(
            s,
            DimRecord {
                style,
                layer,
                shape: DimShape::Leader { points: measured },
                anchors,
            },
        );
    }
    let Some(typed) = parse_point(text, last) else {
        return Outcome::Ask(format!("expected a point. {}", prompt(kind, points.len())));
    };
    let p = s.document().map_or(typed, |d| snap_to_grip(&d.db, typed));
    points.push(p);
    let need = match kind {
        Kind::Linear | Kind::Aligned | Kind::Baseline | Kind::Continue => 3,
        Kind::Radius | Kind::Diameter => 2,
        Kind::Leader => return Outcome::Ask(prompt(kind, points.len())),
    };
    if points.len() < need {
        return Outcome::Ask(prompt(kind, points.len()));
    }
    let (style, layer) = match s.document() {
        Some(d) => (d.current_dim_style(), d.current_layer.clone()),
        None => return Outcome::Error("no drawing is open".to_string()),
    };
    let shape = match (kind, points.as_slice()) {
        (Kind::Linear | Kind::Baseline | Kind::Continue, &[p1, p2, dim]) => {
            // Measure along x when the feature points are more apart in x, otherwise along y.
            let direction = if (p2.x - p1.x).abs() >= (p2.y - p1.y).abs() {
                mcad_geom::Vector2::new(1.0, 0.0)
            } else {
                mcad_geom::Vector2::new(0.0, 1.0)
            };
            *memory.borrow_mut() = Some(LastLinear { p1, p2, direction });
            DimShape::Linear {
                p1,
                p2,
                line_at: dim,
                direction,
                aligned: false,
            }
        }
        (Kind::Aligned, &[p1, p2, dim]) => {
            let direction = mcad_geom::Vector2::new(p2.x - p1.x, p2.y - p1.y);
            *memory.borrow_mut() = Some(LastLinear { p1, p2, direction });
            DimShape::Linear {
                p1,
                p2,
                line_at: dim,
                direction,
                aligned: true,
            }
        }
        (Kind::Radius | Kind::Diameter, &[centre, on]) => DimShape::Radial {
            centre,
            on,
            diameter: kind == Kind::Diameter,
        },
        _ => {
            points.clear();
            return Outcome::Error(DimError::TooFewPoints.to_string());
        }
    };
    let measured = shape.points();
    points.clear();
    let anchors = s
        .document()
        .map(|d| anchors_for(&d.db, &measured))
        .unwrap_or_default();
    store_dimension(
        s,
        DimRecord {
            style,
            layer,
            shape,
            anchors,
        },
    )
}

/// Stores a dimension as an object that keeps its points and anchors, and draws it (ADR-0017,
/// ADR-0018).
fn store_dimension(s: &mut Session, record: DimRecord) -> Outcome {
    let Some(doc) = s.document_mut() else {
        return Outcome::Error("no drawing is open".to_string());
    };
    let styles = doc.dim_styles();
    let mut txn = Transaction::new();
    let result = txn
        .add(&mut doc.db, ObjectKind::Dimension(record), None)
        .map_err(|e| e.to_string())
        .and_then(|h| regenerate(&mut doc.db, &mut txn, h, &styles));
    match result {
        Ok(()) => {
            txn.commit(&mut doc.history);
            doc.record_db_change();
            Outcome::Done
        }
        Err(e) => {
            txn.abort(&mut doc.db);
            Outcome::Error(format!("could not store the dimension: {e}"))
        }
    }
}

fn clayer(s: &mut Session, text: &str) -> Outcome {
    if s.is_starting() {
        return Outcome::Ask("Enter name of layer to be made current:".to_string());
    }
    let Some(doc) = s.document_mut() else {
        return Outcome::Error("no drawing is open".to_string());
    };
    match set_current_layer(doc, text) {
        Ok(()) => Outcome::Done,
        Err(e) => Outcome::Error(e),
    }
}

/// The ghost of a dimension or leader while its next point follows the cursor: the points
/// given so far, with the cursor as the next one. Before a dimension has enough points to be
/// drawn, a line runs from the last point to the cursor.
fn ghost(kind: Kind, points: &[Point2], cursor: Point2, s: &Session) -> Vec<Entity> {
    let Some(doc) = s.document() else {
        return Vec::new();
    };
    let mut pts = points.to_vec();
    pts.push(cursor);
    let shape = match (kind, pts.as_slice()) {
        (Kind::Linear | Kind::Baseline | Kind::Continue, &[p1, p2, dim]) => {
            let direction = if (p2.x - p1.x).abs() >= (p2.y - p1.y).abs() {
                mcad_geom::Vector2::new(1.0, 0.0)
            } else {
                mcad_geom::Vector2::new(0.0, 1.0)
            };
            Some(DimShape::Linear {
                p1,
                p2,
                line_at: dim,
                direction,
                aligned: false,
            })
        }
        (Kind::Aligned, &[p1, p2, dim]) => Some(DimShape::Linear {
            p1,
            p2,
            line_at: dim,
            direction: mcad_geom::Vector2::new(p2.x - p1.x, p2.y - p1.y),
            aligned: true,
        }),
        (Kind::Radius | Kind::Diameter, &[centre, on]) => Some(DimShape::Radial {
            centre,
            on,
            diameter: kind == Kind::Diameter,
        }),
        (Kind::Leader, p) if p.len() >= 2 => Some(DimShape::Leader { points: p.to_vec() }),
        _ => None,
    };
    let styles = doc.dim_styles();
    let style = doc.current_dim_style();
    let record = shape.map(|shape| DimRecord {
        style: style.clone(),
        layer: doc.current_layer.clone(),
        shape,
        anchors: Vec::new(),
    });
    match record.and_then(|r| build(&r, &dim_params_for(&styles, &style)).ok()) {
        Some(block) => piece_entities(&block),
        None => points
            .last()
            .map(|p| Entity::Line(LineSeg { a: *p, b: cursor }))
            .into_iter()
            .collect(),
    }
}

/// Registers the dimension and leader commands, their aliases, and CLAYER on `session`.
pub fn install(session: &mut Session) {
    let points: Rc<RefCell<Vec<Point2>>> = Rc::new(RefCell::new(Vec::new()));
    let memory: Rc<RefCell<Option<LastLinear>>> = Rc::new(RefCell::new(None));
    for (name, kind) in [
        ("DIMLINEAR", Kind::Linear),
        ("DIMALIGNED", Kind::Aligned),
        ("DIMRADIUS", Kind::Radius),
        ("DIMDIAMETER", Kind::Diameter),
        ("LEADER", Kind::Leader),
        ("DIMBASELINE", Kind::Baseline),
        ("DIMCONTINUE", Kind::Continue),
    ] {
        let shown = Rc::clone(&points);
        session.register_preview(name, move |s, cursor| {
            ghost(kind, &shown.borrow(), cursor, s)
        });
        let points = Rc::clone(&points);
        let memory = Rc::clone(&memory);
        session.register_boxed(name, move |s, text| {
            let mut pts = points.borrow_mut();
            run(kind, s, text, &mut pts, &memory)
        });
    }
    for (alias, target) in [
        ("DLI", "DIMLINEAR"),
        ("DAL", "DIMALIGNED"),
        ("DRA", "DIMRADIUS"),
        ("DDI", "DIMDIAMETER"),
        ("DBA", "DIMBASELINE"),
        ("DCO", "DIMCONTINUE"),
    ] {
        session.alias(alias, target);
    }
    session.register("CLAYER", clayer);
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use mcad_db::Database;

    fn session() -> Session {
        let mut s = Session::new();
        crate::dbcmd::install(&mut s);
        s.attach_document(Database::new());
        s
    }

    fn typed(s: &mut Session, script: &str) -> Vec<Outcome> {
        script.lines().map(|l| s.input(l)).collect()
    }

    fn entities(s: &Session) -> Vec<(String, Entity)> {
        s.document()
            .expect("document")
            .db
            .objects()
            .filter_map(|o| match &o.kind {
                ObjectKind::Entity {
                    geometry, layer, ..
                } => Some((layer.clone(), geometry.clone())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn linear_dimension_stores_lines_and_a_label() {
        let mut s = session();
        typed(&mut s, "DIMLINEAR\n0,0\n4,0\n0,2\n");
        let all = entities(&s);
        assert!(!all.is_empty());
        assert!(
            all.iter()
                .any(|(_, e)| matches!(e, Entity::Text { value, .. } if value == "4.0000"))
        );
        assert!(all.iter().all(|(layer, _)| layer == "0"));
    }

    #[test]
    fn radius_and_diameter_labels_are_right() {
        let mut s = session();
        typed(&mut s, "DIMRADIUS\n0,0\n3,0\n");
        typed(&mut s, "DIMDIAMETER\n0,0\n5,0\n");
        let labels: Vec<String> = entities(&s)
            .into_iter()
            .filter_map(|(_, e)| match e {
                Entity::Text { value, .. } => Some(value),
                _ => None,
            })
            .collect();
        assert!(labels.contains(&"R3.0000".to_string()), "{labels:?}");
        assert!(
            labels.contains(&"\u{00D8}10.0000".to_string()),
            "{labels:?}"
        );
    }

    #[test]
    fn coincident_feature_points_are_refused() {
        let mut s = session();
        let out = typed(&mut s, "DIMLINEAR\n1,1\n1,1\n0,3\n");
        assert!(matches!(out.last(), Some(Outcome::Error(_))));
        assert!(entities(&s).is_empty());
    }

    #[test]
    fn leader_needs_two_points_and_ends_on_enter() {
        let mut s = session();
        let out = typed(&mut s, "LEADER\n0,0\n\n");
        assert!(matches!(out.last(), Some(Outcome::Error(_))));
        typed(&mut s, "LEADER\n0,0\n2,2\n5,2\n\n");
        assert!(!entities(&s).is_empty());
    }

    #[test]
    fn clayer_sets_the_layer_for_new_entities() {
        let mut s = session();
        typed(&mut s, "CLAYER\nWalls\n");
        typed(&mut s, "LINE\n0,0\n1,0\n\n");
        let layers: Vec<String> = entities(&s).into_iter().map(|(l, _)| l).collect();
        assert_eq!(layers, ["Walls"]);
        assert!(
            s.document()
                .expect("doc")
                .db
                .table_lookup(TableKind::Layer, "Walls")
                .is_some()
        );
    }

    #[test]
    fn dimension_style_changes_the_label_precision() {
        let mut s = session();
        let mut style = mcad_db::dimstyle::DimStyle::new("STANDARD");
        style.set_text("DIMDEC", "1").expect("set");
        s.document_mut()
            .expect("doc")
            .store_dim_style(style)
            .expect("store");
        typed(&mut s, "DIMRADIUS\n0,0\n3,0\n");
        let labels: Vec<String> = entities(&s)
            .into_iter()
            .filter_map(|(_, e)| match e {
                Entity::Text { value, .. } => Some(value),
                _ => None,
            })
            .collect();
        assert!(labels.contains(&"R3.0".to_string()), "{labels:?}");
    }

    fn texts(s: &Session) -> Vec<String> {
        entities(s)
            .into_iter()
            .filter_map(|(_, e)| match e {
                Entity::Text { value, .. } => Some(value),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn baseline_measures_from_the_first_origin_of_the_last_dimension() {
        let mut s = session();
        typed(&mut s, "DIMLINEAR\n0,0\n10,0\n5,3\n");
        assert_eq!(texts(&s), vec!["10.0000".to_string()]);
        typed(&mut s, "DIMBASELINE\n25,0\n25,3\n");
        // From the first origin (0,0) to (25,0): 25 units.
        assert!(
            texts(&s).contains(&"25.0000".to_string()),
            "{:?}",
            texts(&s)
        );
    }

    #[test]
    fn continue_measures_from_the_second_origin_of_the_last_dimension() {
        let mut s = session();
        typed(&mut s, "DIMLINEAR\n0,0\n10,0\n5,3\n");
        typed(&mut s, "DIMCONTINUE\n16,0\n16,3\n");
        // From the second origin (10,0) to (16,0): 6 units.
        assert!(texts(&s).contains(&"6.0000".to_string()), "{:?}", texts(&s));
    }

    #[test]
    fn baseline_without_a_previous_dimension_is_refused() {
        let mut s = session();
        let out = typed(&mut s, "DIMBASELINE\n");
        assert!(
            matches!(out.first(), Some(Outcome::Error(m)) if m.contains("no linear dimension"))
        );
        assert!(texts(&s).is_empty());
    }

    /// Moves the end of the first line in the drawing to `to`, as a grip edit would.
    fn move_line_end(s: &mut Session, to: Point2) {
        let doc = s.document_mut().expect("doc");
        let found = doc.db.objects().find_map(|r| match &r.kind {
            ObjectKind::Entity {
                geometry: Entity::Line(l),
                layer,
                ..
            } => Some((r.handle, *l, layer.clone())),
            _ => None,
        });
        let (h, line, layer) = found.expect("a line");
        let mut txn = Transaction::new();
        txn.modify(
            &mut doc.db,
            h,
            ObjectKind::Entity {
                geometry: Entity::Line(LineSeg { a: line.a, b: to }),
                layer,
                extra: Vec::new(),
            },
        )
        .expect("modify");
        txn.commit(&mut doc.history);
        doc.record_db_change();
    }

    fn dimension_shapes(s: &Session) -> Vec<mcad_db::dimstyle::DimShape> {
        s.document()
            .map(|d| {
                d.db.objects()
                    .filter_map(|r| match &r.kind {
                        ObjectKind::Dimension(rec) => Some(rec.shape.clone()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn a_linear_dimension_follows_the_line_end_it_measures() {
        let mut s = session();
        typed(&mut s, "LINE\n0,0\n4,0\n\n");
        typed(&mut s, "DIMLINEAR\n0,0\n4,0\n0,2\n");
        assert!(texts(&s).iter().any(|t| t == "4.0000"), "{:?}", texts(&s));
        move_line_end(&mut s, Point2::new(6.0, 0.0));
        let shapes = dimension_shapes(&s);
        let [mcad_db::dimstyle::DimShape::Linear { p2, .. }] = shapes.as_slice() else {
            panic!("one linear dimension expected: {shapes:?}");
        };
        assert_eq!(
            *p2,
            Point2::new(6.0, 0.0),
            "the second point followed the grip"
        );
        assert!(texts(&s).iter().any(|t| t == "6.0000"), "{:?}", texts(&s));
    }

    #[test]
    fn undo_reverts_the_grip_move_and_the_dimension_together() {
        let mut s = session();
        typed(&mut s, "LINE\n0,0\n4,0\n\n");
        typed(&mut s, "DIMLINEAR\n0,0\n4,0\n0,2\n");
        move_line_end(&mut s, Point2::new(6.0, 0.0));
        typed(&mut s, "UNDO");
        assert!(texts(&s).iter().any(|t| t == "4.0000"), "{:?}", texts(&s));
        assert!(!texts(&s).iter().any(|t| t == "6.0000"));
    }

    #[test]
    fn a_radius_follows_its_circle_centre() {
        let mut s = session();
        typed(&mut s, "CIRCLE\n0,0\n3\n");
        typed(&mut s, "DIMRADIUS\n0,0\n3,0\n");
        let centre_of = |s: &Session| -> Option<Point2> {
            s.document()?.db.objects().find_map(|r| match &r.kind {
                ObjectKind::Entity {
                    geometry: Entity::Circle(c),
                    ..
                } => Some(c.center),
                _ => None,
            })
        };
        assert_eq!(centre_of(&s), Some(Point2::new(0.0, 0.0)));
        let doc = s.document_mut().expect("doc");
        let found = doc.db.objects().find_map(|r| match &r.kind {
            ObjectKind::Entity {
                geometry: Entity::Circle(c),
                layer,
                ..
            } => Some((r.handle, *c, layer.clone())),
            _ => None,
        });
        let (h, circle, layer) = found.expect("a circle");
        let mut txn = Transaction::new();
        txn.modify(
            &mut doc.db,
            h,
            ObjectKind::Entity {
                geometry: Entity::Circle(mcad_geom::Circle2 {
                    center: Point2::new(1.0, 0.0),
                    ..circle
                }),
                layer,
                extra: Vec::new(),
            },
        )
        .expect("modify");
        txn.commit(&mut doc.history);
        doc.record_db_change();
        let shapes = dimension_shapes(&s);
        let [mcad_db::dimstyle::DimShape::Radial { centre, .. }] = shapes.as_slice() else {
            panic!("one radial dimension expected: {shapes:?}");
        };
        assert_eq!(*centre, Point2::new(1.0, 0.0));
    }

    #[test]
    fn a_typed_point_near_a_grip_snaps_to_it_and_the_dimension_follows() {
        let mut s = session();
        typed(&mut s, "LINE\n0,0\n4,0\n\n");
        // 3.9,0.05 is within the aperture of the end at 4,0, so it snaps there.
        typed(&mut s, "DIMLINEAR\n0,0\n3.9,0.05\n0,2\n");
        let shapes = dimension_shapes(&s);
        let [mcad_db::dimstyle::DimShape::Linear { p2, .. }] = shapes.as_slice() else {
            panic!("one linear dimension expected: {shapes:?}");
        };
        assert_eq!(*p2, Point2::new(4.0, 0.0), "the point snapped to the grip");
        move_line_end(&mut s, Point2::new(6.0, 0.0));
        let shapes = dimension_shapes(&s);
        let [mcad_db::dimstyle::DimShape::Linear { p2, .. }] = shapes.as_slice() else {
            panic!("one linear dimension expected: {shapes:?}");
        };
        assert_eq!(
            *p2,
            Point2::new(6.0, 0.0),
            "the snapped point now follows the grip"
        );
    }

    #[test]
    fn a_typed_point_far_from_every_grip_does_not_snap() {
        let mut s = session();
        typed(&mut s, "LINE\n0,0\n4,0\n\n");
        typed(&mut s, "DIMLINEAR\n0,0\n3,1\n0,2\n");
        let shapes = dimension_shapes(&s);
        let [mcad_db::dimstyle::DimShape::Linear { p2, .. }] = shapes.as_slice() else {
            panic!("one linear dimension expected: {shapes:?}");
        };
        assert_eq!(*p2, Point2::new(3.0, 1.0));
    }
}
