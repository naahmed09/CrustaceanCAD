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
//! style defaults are unverified against AutoCAD.

use std::cell::RefCell;
use std::rc::Rc;

use mcad_db::dimstyle::{DimRecord, DimStyles, DimValue};
use mcad_db::txn::Transaction;
use mcad_db::{Database, Entity, Handle, ObjectKind, TableKind};
use mcad_dim::DimError;
use mcad_dim::leader::{LeaderStyle, leader};
use mcad_dim::{DimBlock, DimParams, Piece};
use mcad_geom::{LineSeg, Point2};

use crate::draw::parse_point;
use crate::undo::add_entities;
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

/// Regenerates the drawn entities of a stored linear dimension from its record and style, in
/// the transaction. The old entities it owns are erased first (ADR-0017).
///
/// # Errors
/// A text description when `dimension` is not a dimension or the geometry cannot be made.
pub fn regenerate(
    db: &mut Database,
    txn: &mut Transaction,
    dimension: Handle,
    styles: &DimStyles,
) -> Result<(), String> {
    let record = match db.get(dimension).map(|r| &r.kind) {
        Some(ObjectKind::Dimension(record)) => record.clone(),
        _ => return Err(format!("{dimension} is not a dimension")),
    };
    let params = dim_params_for(styles, &record.style);
    let block = mcad_dim::linear(
        record.p1,
        record.p2,
        record.direction,
        record.line_at,
        &params,
    )
    .map_err(|e| e.to_string())?;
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
        let style = LeaderStyle::default();
        let result = leader(points, &style);
        points.clear();
        return finish(s, result);
    }
    let Some(p) = parse_point(text, last) else {
        return Outcome::Ask(format!("expected a point. {}", prompt(kind, points.len())));
    };
    points.push(p);
    let need = match kind {
        Kind::Linear | Kind::Aligned | Kind::Baseline | Kind::Continue => 3,
        Kind::Radius | Kind::Diameter => 2,
        Kind::Leader => return Outcome::Ask(prompt(kind, points.len())),
    };
    if points.len() < need {
        return Outcome::Ask(prompt(kind, points.len()));
    }
    let (style, layer, styles) = match s.document() {
        Some(d) => (
            d.current_dim_style(),
            d.current_layer.clone(),
            d.dim_styles(),
        ),
        None => return Outcome::Error("no drawing is open".to_string()),
    };
    let params = dim_params_for(&styles, &style);
    let linear = match (kind, points.as_slice()) {
        (Kind::Linear | Kind::Baseline | Kind::Continue, &[p1, p2, dim]) => {
            // Measure along x when the feature points are more apart in x, otherwise along y.
            let direction = if (p2.x - p1.x).abs() >= (p2.y - p1.y).abs() {
                mcad_geom::Vector2::new(1.0, 0.0)
            } else {
                mcad_geom::Vector2::new(0.0, 1.0)
            };
            *memory.borrow_mut() = Some(LastLinear { p1, p2, direction });
            Some((p1, p2, dim, direction, false))
        }
        (Kind::Aligned, &[p1, p2, dim]) => {
            let direction = mcad_geom::Vector2::new(p2.x - p1.x, p2.y - p1.y);
            *memory.borrow_mut() = Some(LastLinear { p1, p2, direction });
            Some((p1, p2, dim, direction, true))
        }
        _ => None,
    };
    if let Some((p1, p2, line_at, direction, aligned)) = linear {
        points.clear();
        return store_linear(
            s,
            DimRecord {
                style,
                p1,
                p2,
                line_at,
                direction,
                aligned,
                layer,
            },
        );
    }
    let result = match (kind, points.as_slice()) {
        (Kind::Radius | Kind::Diameter, &[c, on]) => {
            let (dx, dy) = (on.x - c.x, on.y - c.y);
            let radius = (dx * dx + dy * dy).sqrt();
            let angle = dy.atan2(dx).to_degrees();
            if kind == Kind::Radius {
                mcad_dim::radial(c, radius, angle, &params)
            } else {
                mcad_dim::diameter(c, radius, angle, &params)
            }
        }
        _ => Err(mcad_dim::DimError::TooFewPoints),
    };
    points.clear();
    finish(s, result)
}

/// Stores a linear dimension as an object that keeps its points, and draws it (ADR-0017).
fn store_linear(s: &mut Session, record: DimRecord) -> Outcome {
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

/// Stores a generated block on the current layer and ends the command. Failures end it too,
/// with the reason as the message.
fn finish(s: &mut Session, result: Result<DimBlock, DimError>) -> Outcome {
    let block = match result {
        Ok(b) => b,
        Err(e) => return Outcome::Error(e.to_string()),
    };
    let entities = piece_entities(&block);
    let Some(doc) = s.document_mut() else {
        return Outcome::Error("no drawing is open".to_string());
    };
    let layer = doc.current_layer.clone();
    match add_entities(&mut doc.db, &mut doc.history, &entities, &layer) {
        Ok(_) => {
            doc.record_db_change();
            Outcome::Done
        }
        Err(e) => Outcome::Error(format!("could not store the dimension: {e}")),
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
}
