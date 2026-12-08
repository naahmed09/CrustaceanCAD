//! The geometry behind HATCH, MTEXT, TABLE, MLEADER and DIMANGULAR: finding the closed outline
//! around a point, and turning an [`Annotation`] into the lines, points and text that draw it.
//!
//! Hatch boundaries are found among closed polylines, circles, ellipses and chains of lines and
//! arcs that close up. Curves become short straight edges. Text is laid out with an average
//! character width, because no font is loaded.

use std::collections::BTreeMap;
use std::f64::consts::TAU;

use mcad_db::txn::Transaction;
use mcad_db::{AnnotShape, Annotation, Database, Entity, Handle, ObjectKind};
use mcad_dim::leader::{LeaderStyle, multileader};
use mcad_dim::{DimBlock, Piece};
use mcad_geom::{Curve2, LineSeg, Point2};

/// Average width of a character, as a fraction of the text height.
pub const CHAR_WIDTH: f64 = 0.6;
/// Distance between baselines of consecutive text lines, as a multiple of the height.
pub const LINE_PITCH: f64 = 1.667;
/// The most hatch lines made for one hatch, so a tiny scale cannot freeze the drawing.
const MAX_ROWS: f64 = 20_000.0;

type Loop = Vec<Point2>;

fn arc_points(center: Point2, radius: f64, start: f64, sweep: f64) -> Vec<Point2> {
    let n = ((sweep.abs() / (TAU / 72.0)).ceil() as usize).max(2);
    (0..=n)
        .map(|i| {
            let a = start + sweep * (i as f64) / (n as f64);
            Point2::new(center.x + radius * a.cos(), center.y + radius * a.sin())
        })
        .collect()
}

use mcad_geom::curve2::bulge_points as segment_points;

fn path_of(e: &Entity) -> Option<Vec<Point2>> {
    match e {
        Entity::Line(l) => Some(vec![l.a, l.b]),
        Entity::Arc { arc, .. } => Some(arc_points(arc.center, arc.radius, arc.start, arc.sweep())),
        Entity::Polyline(p) if !p.closed => {
            let mut out: Vec<Point2> = Vec::new();
            for w in p.vertices.windows(2) {
                if let [a, b] = w {
                    out.extend(segment_points(a.point, b.point, a.bulge));
                }
            }
            (out.len() >= 2).then_some(out)
        }
        _ => None,
    }
}

fn closed_of(e: &Entity) -> Option<Loop> {
    match e {
        Entity::Circle(c) => {
            let mut pts = arc_points(c.center, c.radius, 0.0, TAU);
            pts.pop();
            Some(pts)
        }
        Entity::Ellipse(el) if (el.end - el.start - TAU).abs() < 1e-9 => {
            let n = 72;
            Some(
                (0..n)
                    .map(|i| el.eval(el.start + TAU * (i as f64) / (n as f64)))
                    .collect(),
            )
        }
        Entity::Polyline(p) if p.closed && p.vertices.len() >= 3 => {
            let mut out: Vec<Point2> = Vec::new();
            let n = p.vertices.len();
            for i in 0..n {
                if let (Some(a), Some(b)) = (p.vertices.get(i), p.vertices.get((i + 1) % n)) {
                    let mut seg = segment_points(a.point, b.point, a.bulge);
                    seg.pop();
                    out.extend(seg);
                }
            }
            Some(out)
        }
        _ => None,
    }
}

fn key(p: Point2) -> (i64, i64) {
    ((p.x * 1e6).round() as i64, (p.y * 1e6).round() as i64)
}

/// Chains of open paths that close up into one simple loop: every joint touches exactly two
/// paths.
fn chained_loops(paths: &[Vec<Point2>]) -> Vec<Loop> {
    let mut at: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
    for (i, p) in paths.iter().enumerate() {
        for end in [p.first(), p.last()].into_iter().flatten() {
            at.entry(key(*end)).or_default().push(i);
        }
    }
    let mut seen = vec![false; paths.len()];
    let mut out = Vec::new();
    for start in 0..paths.len() {
        if seen.get(start).copied().unwrap_or(true) {
            continue;
        }
        let mut chain: Vec<usize> = vec![start];
        let mut pts: Loop = paths.get(start).cloned().unwrap_or_default();
        let mut closed = false;
        let mut ok = true;
        loop {
            let Some(tail) = pts.last().copied() else {
                ok = false;
                break;
            };
            let touching = at.get(&key(tail)).cloned().unwrap_or_default();
            if touching.len() != 2 {
                ok = false;
                break;
            }
            let Some(&next) = touching.iter().find(|i| {
                **i != chain.last().copied().unwrap_or(usize::MAX)
                    || chain.len() == 1 && **i != start
            }) else {
                ok = false;
                break;
            };
            if next == start {
                closed = true;
                break;
            }
            if chain.contains(&next) {
                ok = false;
                break;
            }
            let Some(np) = paths.get(next) else {
                ok = false;
                break;
            };
            chain.push(next);
            if np.first().is_some_and(|f| key(*f) == key(tail)) {
                pts.extend(np.iter().skip(1));
            } else {
                pts.extend(np.iter().rev().skip(1));
            }
        }
        for i in &chain {
            if let Some(s) = seen.get_mut(*i) {
                *s = true;
            }
        }
        if ok && closed {
            pts.pop();
            if pts.len() >= 3 {
                out.push(pts);
            }
        }
    }
    out
}

/// Every closed outline in the drawing that is not itself part of an annotation or block.
#[must_use]
pub fn closed_loops(db: &Database) -> Vec<Loop> {
    let mut loops = Vec::new();
    let mut paths = Vec::new();
    for r in db.objects().filter(|r| r.owner.is_none()) {
        let ObjectKind::Entity { geometry, .. } = &r.kind else {
            continue;
        };
        if let Some(l) = closed_of(geometry) {
            loops.push(l);
        } else if let Some(p) = path_of(geometry) {
            paths.push(p);
        }
    }
    loops.extend(chained_loops(&paths));
    loops
}

/// Signed-free area of a polygon.
#[must_use]
pub fn area(poly: &[Point2]) -> f64 {
    let n = poly.len();
    let mut sum = 0.0;
    for i in 0..n {
        if let (Some(a), Some(b)) = (poly.get(i), poly.get((i + 1) % n)) {
            sum += a.x * b.y - b.x * a.y;
        }
    }
    sum.abs() / 2.0
}

/// True when `p` is inside the polygon (even-odd rule).
#[must_use]
pub fn contains(poly: &[Point2], p: Point2) -> bool {
    let n = poly.len();
    let mut inside = false;
    for i in 0..n {
        if let (Some(a), Some(b)) = (poly.get(i), poly.get((i + 1) % n)) {
            if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
                inside = !inside;
            }
        }
    }
    inside
}

/// The loops a hatch picked at `p` covers: the smallest closed outline around `p`, then every
/// outline inside it (islands, filled by the even-odd rule). `None` when no outline surrounds `p`.
#[must_use]
pub fn boundary_at(db: &Database, p: Point2) -> Option<Vec<Loop>> {
    let all = closed_loops(db);
    let outer = all
        .iter()
        .filter(|l| contains(l, p))
        .min_by(|a, b| area(a).total_cmp(&area(b)))?
        .clone();
    let mut out = vec![outer.clone()];
    for l in &all {
        if l != &outer && area(l) < area(&outer) && l.iter().all(|q| contains(&outer, *q)) {
            out.push(l.clone());
        }
    }
    Some(out)
}

fn rotate(v: (f64, f64), deg: f64) -> (f64, f64) {
    let (s, c) = deg.to_radians().sin_cos();
    (v.0 * c - v.1 * s, v.0 * s + v.1 * c)
}

/// One family of hatch lines: angle, base, offset, dashes, scale.
type Family = (f64, (f64, f64), (f64, f64), Vec<f64>, f64);

fn hatch_entities(
    loops: &[Loop],
    pattern: &str,
    scale: f64,
    angle_deg: f64,
) -> Result<Vec<Entity>, String> {
    let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    for p in loops.iter().flatten() {
        lo = (lo.0.min(p.x), lo.1.min(p.y));
        hi = (hi.0.max(p.x), hi.1.max(p.y));
    }
    let diag = (hi.0 - lo.0).hypot(hi.1 - lo.1);
    if !diag.is_finite() || diag <= 0.0 {
        return Err("the hatch boundary has no size".to_string());
    }
    if pattern.eq_ignore_ascii_case("SOLID") {
        // The viewport fills the area itself. The entities are the outline, which can be picked
        // and keeps the hatch alive.
        let mut edges = Vec::new();
        for l in loops {
            for (i, a) in l.iter().enumerate() {
                if let Some(b) = l.get((i + 1) % l.len()) {
                    edges.push(Entity::Line(LineSeg { a: *a, b: *b }));
                }
            }
        }
        return Ok(edges);
    }
    let def = mcad_hatch::builtin::builtin(pattern)
        .ok_or_else(|| format!("unknown hatch pattern {pattern}"))?;
    let families: Vec<Family> = def
        .lines
        .iter()
        .map(|l| {
            (
                l.angle_deg + angle_deg,
                rotate(l.base, angle_deg),
                rotate(l.offset, angle_deg),
                l.dashes.clone(),
                scale,
            )
        })
        .collect();

    let mut out = Vec::new();
    for (angle, base, offset, dashes, sc) in families {
        let row = offset.1.abs() * sc;
        if row <= 0.0 || diag / row > MAX_ROWS {
            return Err("the pattern scale is too small for this boundary".to_string());
        }
        let segs = mcad_hatch::generate::family_segments(loops, angle, base, offset, &dashes, sc)
            .map_err(|e| e.to_string())?;
        for (a, b) in segs {
            if (a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9 {
                out.push(Entity::Point(a));
            } else {
                out.push(Entity::Line(LineSeg { a, b }));
            }
        }
        if out.len() > 200_000 {
            return Err("the pattern scale is too small for this boundary".to_string());
        }
    }
    Ok(out)
}

fn text_at(x: f64, y: f64, value: &str, height: f64) -> Entity {
    Entity::Text {
        at: Point2::new(x, y),
        value: value.to_string(),
        height,
        rotation_deg: 0.0,
    }
}

/// Plain lines of MTEXT markup, wrapped to `width` (zero for no wrapping).
#[must_use]
pub fn wrap(markup: &str, width: f64, height: f64) -> Vec<String> {
    let plain = mcad_text::mtext::parse(markup).plain();
    let per_line = if width > 0.0 {
        ((width / (height * CHAR_WIDTH)).floor() as usize).max(1)
    } else {
        usize::MAX
    };
    let mut lines = Vec::new();
    for para in plain.split('\n') {
        let mut cur = String::new();
        for word in para.split_whitespace() {
            let need = cur.chars().count() + usize::from(!cur.is_empty()) + word.chars().count();
            if !cur.is_empty() && need > per_line {
                lines.push(std::mem::take(&mut cur));
            }
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(word);
        }
        lines.push(cur);
    }
    lines
}

fn mtext_entities(at: Point2, width: f64, height: f64, markup: &str) -> Vec<Entity> {
    wrap(markup, width, height)
        .iter()
        .enumerate()
        .filter(|(_, l)| !l.is_empty())
        .map(|(i, l)| {
            text_at(
                at.x,
                at.y - height - LINE_PITCH * height * (i as f64),
                l,
                height,
            )
        })
        .collect()
}

fn table_entities(
    at: Point2,
    col_widths: &[f64],
    row_heights: &[f64],
    cells: &[String],
) -> Vec<Entity> {
    let total_w: f64 = col_widths.iter().sum();
    let total_h: f64 = row_heights.iter().sum();
    let mut out = Vec::new();
    let mut y = at.y;
    let line = |a: Point2, b: Point2| Entity::Line(LineSeg { a, b });
    out.push(line(Point2::new(at.x, y), Point2::new(at.x + total_w, y)));
    for h in row_heights {
        y -= h;
        out.push(line(Point2::new(at.x, y), Point2::new(at.x + total_w, y)));
    }
    let mut x = at.x;
    out.push(line(Point2::new(x, at.y), Point2::new(x, at.y - total_h)));
    for w in col_widths {
        x += w;
        out.push(line(Point2::new(x, at.y), Point2::new(x, at.y - total_h)));
    }
    let cols = col_widths.len();
    let mut top = at.y;
    for (r, rh) in row_heights.iter().enumerate() {
        let mut left = at.x;
        for (c, cw) in col_widths.iter().enumerate() {
            let text = cells.get(r * cols + c).map_or("", String::as_str);
            let plain = mcad_text::mtext::parse(text).plain();
            let th = rh * 0.4;
            if !plain.is_empty() {
                out.push(text_at(
                    left + th * 0.5,
                    top - rh + (rh - th) / 2.0,
                    &plain,
                    th,
                ));
            }
            left += cw;
        }
        top -= rh;
    }
    out
}

/// The entities for a dimension-style block. Arrowheads become outlines. Text pieces are
/// anchored at their middle, so they are moved to a left-baseline start.
#[must_use]
pub fn block_entities(block: &DimBlock) -> Vec<Entity> {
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
                height,
                rotation_deg,
            } => {
                let half = value.chars().count() as f64 * height * CHAR_WIDTH / 2.0;
                out.push(Entity::Text {
                    at: Point2::new(at.x - half, at.y - height / 2.0),
                    value: value.clone(),
                    height: *height,
                    rotation_deg: *rotation_deg,
                });
            }
        }
    }
    out
}

/// The entities that draw an annotation.
///
/// # Errors
/// A text description when the annotation cannot be drawn, such as an unknown pattern or a
/// degenerate leader.
pub fn entities_for(shape: &AnnotShape, decimals: usize) -> Result<Vec<Entity>, String> {
    match shape {
        AnnotShape::Hatch {
            loops,
            pattern,
            scale,
            angle_deg,
        } => hatch_entities(loops, pattern, *scale, *angle_deg),
        AnnotShape::MText {
            at,
            width,
            height,
            text,
        } => Ok(mtext_entities(*at, *width, *height, text)),
        AnnotShape::Table {
            at,
            col_widths,
            row_heights,
            cells,
        } => Ok(table_entities(*at, col_widths, row_heights, cells)),
        AnnotShape::MLeader {
            arrow,
            landing,
            text,
            height,
        } => {
            let style = LeaderStyle {
                arrow_size: *height,
                landing: height * 2.0,
                text_gap: height * 0.5,
                text_height: *height,
            };
            let block =
                multileader(&[*arrow], *landing, text, &style).map_err(|e| e.to_string())?;
            Ok(block_entities(&block))
        }
        AnnotShape::AngularDim {
            vertex,
            first,
            second,
            arc_at,
            height,
        } => {
            let block =
                mcad_dim::angular::angular(*vertex, *first, *second, *arc_at, *height, decimals)
                    .map_err(|e| e.to_string())?;
            Ok(block_entities(&block))
        }
    }
}

/// Erases the entities an annotation owns and draws it again, in the transaction.
///
/// # Errors
/// A text description when `handle` is not an annotation or it cannot be drawn.
pub fn regenerate(
    db: &mut Database,
    txn: &mut Transaction,
    handle: Handle,
    decimals: usize,
) -> Result<(), String> {
    let Annotation { layer, shape } = match db.get(handle).map(|r| &r.kind) {
        Some(ObjectKind::Annotation(a)) => a.clone(),
        _ => return Err(format!("{handle} is not an annotation")),
    };
    let fresh = entities_for(&shape, decimals)?;
    let old: Vec<Handle> = db
        .objects()
        .filter(|r| r.owner == Some(handle) && matches!(r.kind, ObjectKind::Entity { .. }))
        .map(|r| r.handle)
        .collect();
    for h in old {
        txn.erase(db, h).map_err(|e| e.to_string())?;
    }
    for geometry in fresh {
        txn.add(
            db,
            ObjectKind::Entity {
                geometry,
                layer: layer.clone(),
                extra: Vec::new(),
            },
            Some(handle),
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Stores a new annotation and draws it.
///
/// # Errors
/// A text description when the annotation cannot be drawn. Nothing is stored then.
pub fn store(
    doc: &mut crate::Document,
    annotation: Annotation,
    decimals: usize,
) -> Result<Handle, String> {
    let mut txn = Transaction::new();
    let result = txn
        .add(&mut doc.db, ObjectKind::Annotation(annotation), None)
        .map_err(|e| e.to_string())
        .and_then(|h| regenerate(&mut doc.db, &mut txn, h, decimals).map(|()| h));
    match result {
        Ok(h) => {
            txn.commit(&mut doc.history);
            doc.record_db_change();
            Ok(h)
        }
        Err(e) => {
            txn.abort(&mut doc.db);
            Err(e)
        }
    }
}

/// Draws every annotation that has no drawn entities yet, such as those just read from a file.
/// Not undoable: it is part of opening the drawing. Returns how many were drawn.
pub fn draw_missing(db: &mut Database, decimals: usize) -> usize {
    let missing: Vec<Handle> = db
        .objects()
        .filter(|r| matches!(r.kind, ObjectKind::Annotation(_)))
        .filter(|r| {
            !db.objects()
                .any(|c| c.owner == Some(r.handle) && matches!(c.kind, ObjectKind::Entity { .. }))
        })
        .map(|r| r.handle)
        .collect();
    let mut drawn = 0;
    for h in missing {
        let mut txn = Transaction::new();
        if regenerate(db, &mut txn, h, decimals).is_ok() {
            // Forget the history of the open: dropping the transaction without committing it
            // leaves the changes in place and out of the undo stack.
            drawn += 1;
        } else {
            txn.abort(db);
        }
    }
    drawn
}

/// Erases annotations that no longer own any drawn entity, because the user erased them all.
/// Returns true when any went. One transaction, committed to the history.
pub fn prune_orphans(doc: &mut crate::Document) -> bool {
    let orphans: Vec<Handle> = doc
        .db
        .objects()
        .filter(|r| matches!(r.kind, ObjectKind::Annotation(_)))
        .filter(|r| {
            !doc.db
                .objects()
                .any(|c| c.owner == Some(r.handle) && matches!(c.kind, ObjectKind::Entity { .. }))
        })
        .map(|r| r.handle)
        .collect();
    if orphans.is_empty() {
        return false;
    }
    let mut txn = Transaction::new();
    for h in orphans {
        if txn.erase(&mut doc.db, h).is_err() {
            txn.abort(&mut doc.db);
            return false;
        }
    }
    txn.commit(&mut doc.history);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcad_geom::{Circle2, Polyline2, Vertex2};

    fn p(x: f64, y: f64) -> Point2 {
        Point2::new(x, y)
    }

    fn line(db: &mut Database, a: Point2, b: Point2) {
        let _ = db.insert(
            ObjectKind::Entity {
                geometry: Entity::Line(LineSeg { a, b }),
                layer: "0".into(),
                extra: Vec::new(),
            },
            None,
        );
    }

    #[test]
    fn four_lines_that_close_up_are_a_boundary_and_a_circle_inside_is_an_island() {
        let mut db = Database::new();
        for (a, b) in [
            (p(0.0, 0.0), p(10.0, 0.0)),
            (p(10.0, 0.0), p(10.0, 10.0)),
            (p(10.0, 10.0), p(0.0, 10.0)),
            (p(0.0, 10.0), p(0.0, 0.0)),
        ] {
            line(&mut db, a, b);
        }
        let _ = db.insert(
            ObjectKind::Entity {
                geometry: Entity::Circle(Circle2 {
                    center: p(5.0, 5.0),
                    radius: 2.0,
                }),
                layer: "0".into(),
                extra: Vec::new(),
            },
            None,
        );
        let at_corner = boundary_at(&db, p(1.0, 1.0));
        assert_eq!(at_corner.map(|l| l.len()), Some(2));
        let in_island = boundary_at(&db, p(5.0, 5.0));
        assert_eq!(in_island.map(|l| l.len()), Some(1));
        assert!(boundary_at(&db, p(50.0, 50.0)).is_none());
    }

    #[test]
    fn open_lines_are_not_a_boundary() {
        let mut db = Database::new();
        line(&mut db, p(0.0, 0.0), p(10.0, 0.0));
        line(&mut db, p(10.0, 0.0), p(10.0, 10.0));
        line(&mut db, p(10.0, 10.0), p(0.0, 10.0));
        assert!(boundary_at(&db, p(5.0, 5.0)).is_none());
    }

    #[test]
    fn a_pattern_fills_inside_the_boundary_only() {
        let square = vec![p(0.0, 0.0), p(10.0, 0.0), p(10.0, 10.0), p(0.0, 10.0)];
        let es = hatch_entities(&[square], "ANSI31", 1.0, 0.0).unwrap_or_default();
        assert!(!es.is_empty());
        assert!(es.iter().all(|e| match e {
            Entity::Line(l) =>
                [l.a, l.b].iter().all(|q| q.x >= -1e-6
                    && q.x <= 10.0 + 1e-6
                    && q.y >= -1e-6
                    && q.y <= 10.0 + 1e-6),
            _ => false,
        }));
    }

    #[test]
    fn solid_and_tiny_scales_are_handled() {
        let square = vec![p(0.0, 0.0), p(10.0, 0.0), p(10.0, 10.0), p(0.0, 10.0)];
        assert!(hatch_entities(std::slice::from_ref(&square), "SOLID", 1.0, 0.0).is_ok());
        assert!(hatch_entities(std::slice::from_ref(&square), "ANSI31", 1e-6, 0.0).is_err());
        assert!(hatch_entities(&[square], "NOPE", 1.0, 0.0).is_err());
    }

    #[test]
    fn text_wraps_at_the_box_width() {
        // Eight characters of height 1 take 4.8 units.
        let lines = wrap("aaaa bbbb cccc", 5.0, 1.0);
        assert_eq!(lines, vec!["aaaa", "bbbb", "cccc"]);
        assert_eq!(wrap("one\\Ptwo", 0.0, 1.0), vec!["one", "two"]);
    }

    #[test]
    fn a_table_has_grid_lines_and_cell_text() {
        let es = table_entities(
            p(0.0, 0.0),
            &[10.0, 10.0],
            &[5.0, 5.0],
            &["a".into(), "".into(), "c".into(), "d".into()],
        );
        let lines = es.iter().filter(|e| matches!(e, Entity::Line(_))).count();
        let texts = es
            .iter()
            .filter(|e| matches!(e, Entity::Text { .. }))
            .count();
        assert_eq!((lines, texts), (6, 3));
    }

    #[test]
    fn a_closed_polyline_with_an_arc_is_a_boundary() {
        let mut db = Database::new();
        let pl = Polyline2 {
            vertices: vec![
                Vertex2 {
                    point: p(0.0, 0.0),
                    bulge: 1.0,
                },
                Vertex2 {
                    point: p(10.0, 0.0),
                    bulge: 0.0,
                },
                Vertex2 {
                    point: p(10.0, 10.0),
                    bulge: 0.0,
                },
            ],
            closed: true,
        };
        let _ = db.insert(
            ObjectKind::Entity {
                geometry: Entity::Polyline(pl),
                layer: "0".into(),
                extra: Vec::new(),
            },
            None,
        );
        assert!(boundary_at(&db, p(8.0, 2.0)).is_some());
    }
}
