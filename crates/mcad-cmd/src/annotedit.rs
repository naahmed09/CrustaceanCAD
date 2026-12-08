//! DDEDIT and TABLEDIT: change the text of multiline text, single-line text and table cells, and
//! add or remove table rows and columns.
//!
//! Both pick with a point (a click arrives as `x,y`), as the other commands do. There is no
//! in-place editor: the current text is shown on the command line and the new text is typed.
//! Table editing changes the stored annotation and draws it again, as one undo step per change.

use mcad_db::txn::Transaction;
use mcad_db::{AnnotShape, Annotation, Database, Entity, Handle, ObjectKind};
use mcad_geom::Point2;

use crate::annotgeom::{CHAR_WIDTH, LINE_PITCH, regenerate, wrap};
use crate::draw::parse_point;
use crate::{Outcome, Session};

/// The text of the multiline text, or the single-line text, under `p`.
#[derive(Debug, Clone, PartialEq)]
enum Target {
    MText(Handle),
    Text(Handle),
}

fn mtext_box(at: Point2, width: f64, height: f64, text: &str) -> (Point2, Point2) {
    let lines = wrap(text, width, height);
    let w = if width > 0.0 {
        width
    } else {
        lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as f64 * height * CHAR_WIDTH
    };
    let h = height + LINE_PITCH * height * (lines.len().max(1) - 1) as f64;
    (Point2::new(at.x, at.y - h), Point2::new(at.x + w, at.y))
}

fn inside(lo: Point2, hi: Point2, p: Point2, slack: f64) -> bool {
    p.x >= lo.x - slack && p.x <= hi.x + slack && p.y >= lo.y - slack && p.y <= hi.y + slack
}

fn target_at(db: &Database, p: Point2) -> Option<Target> {
    for r in db.objects() {
        match &r.kind {
            ObjectKind::Annotation(Annotation {
                shape:
                    AnnotShape::MText {
                        at,
                        width,
                        height,
                        text,
                    },
                ..
            }) => {
                let (lo, hi) = mtext_box(*at, *width, *height, text);
                if inside(lo, hi, p, *height * 0.25) {
                    return Some(Target::MText(r.handle));
                }
            }
            ObjectKind::Entity {
                geometry:
                    Entity::Text {
                        at,
                        value,
                        height,
                        rotation_deg,
                    },
                ..
            } if r.owner.is_none() && *rotation_deg == 0.0 => {
                let w = value.chars().count() as f64 * height * CHAR_WIDTH;
                if inside(*at, Point2::new(at.x + w, at.y + height), p, *height * 0.25) {
                    return Some(Target::Text(r.handle));
                }
            }
            _ => {}
        }
    }
    None
}

/// The table under `p` and the cell (row, column) the point is in.
fn cell_at(db: &Database, p: Point2) -> Option<(Handle, usize, usize)> {
    for r in db.objects() {
        let ObjectKind::Annotation(Annotation {
            shape:
                AnnotShape::Table {
                    at,
                    col_widths,
                    row_heights,
                    ..
                },
            ..
        }) = &r.kind
        else {
            continue;
        };
        let (w, h): (f64, f64) = (col_widths.iter().sum(), row_heights.iter().sum());
        if p.x < at.x || p.x > at.x + w || p.y > at.y || p.y < at.y - h {
            continue;
        }
        let mut x = at.x;
        let col = col_widths.iter().position(|cw| {
            x += cw;
            p.x <= x
        })?;
        let mut y = at.y;
        let row = row_heights.iter().position(|rh| {
            y -= rh;
            p.y >= y
        })?;
        return Some((r.handle, row, col));
    }
    None
}

fn annotation(db: &Database, h: Handle) -> Option<Annotation> {
    match db.get(h).map(|r| &r.kind) {
        Some(ObjectKind::Annotation(a)) => Some(a.clone()),
        _ => None,
    }
}

/// Replaces an annotation's shape and draws it again, as one undo step.
fn update(s: &mut Session, h: Handle, shape: AnnotShape) -> Result<(), String> {
    let doc = s.document_mut().ok_or("no drawing is open")?;
    let layer = annotation(&doc.db, h).ok_or("that object is gone")?.layer;
    let mut txn = Transaction::new();
    let done = txn
        .modify(
            &mut doc.db,
            h,
            ObjectKind::Annotation(Annotation { layer, shape }),
        )
        .map_err(|e| e.to_string())
        .and_then(|()| regenerate(&mut doc.db, &mut txn, h, 4));
    match done {
        Ok(()) => {
            txn.commit(&mut doc.history);
            doc.record_db_change();
            Ok(())
        }
        Err(e) => {
            txn.abort(&mut doc.db);
            Err(e)
        }
    }
}

fn stage(s: &mut Session) -> Option<String> {
    s.scratch().first().cloned()
}

fn ddedit(s: &mut Session, input: &str) -> Outcome {
    let text = input.trim();
    let Some(current) = stage(s) else {
        s.scratch().push("pick".to_string());
        return Outcome::Ask("Select an annotation object:".to_string());
    };
    if current == "pick" {
        let Some(p) = parse_point(text, None) else {
            return Outcome::Ask(
                "Expected a point such as 10,20. Select an annotation object:".into(),
            );
        };
        let found = s.document().and_then(|d| target_at(&d.db, p));
        let Some(target) = found else {
            return Outcome::Ask("Nothing to edit there. Select an annotation object:".into());
        };
        let (kind, h, now) = match &target {
            Target::MText(h) => match s.document().and_then(|d| annotation(&d.db, *h)) {
                Some(Annotation {
                    shape: AnnotShape::MText { text, .. },
                    ..
                }) => ("m", *h, text),
                _ => return Outcome::Cancelled,
            },
            Target::Text(h) => match s.document().and_then(|d| d.db.get(*h)).map(|r| &r.kind) {
                Some(ObjectKind::Entity {
                    geometry: Entity::Text { value, .. },
                    ..
                }) => ("t", *h, value.clone()),
                _ => return Outcome::Cancelled,
            },
        };
        let sc = s.scratch();
        sc.clear();
        sc.push("text".to_string());
        sc.push(kind.to_string());
        sc.push(format!("{h}"));
        return Outcome::Ask(format!(
            "Current text: {now}  Enter new text, or Enter to keep it:"
        ));
    }
    // Stage "text": scratch is [stage, kind, handle].
    let (kind, handle) = {
        let sc = s.scratch();
        (
            sc.get(1).cloned().unwrap_or_default(),
            sc.get(2)
                .and_then(|h| u64::from_str_radix(h, 16).ok())
                .map(Handle),
        )
    };
    s.scratch().clear();
    let Some(h) = handle else {
        return Outcome::Cancelled;
    };
    if text.is_empty() {
        return Outcome::Done;
    }
    let result = if kind == "m" {
        match s.document().and_then(|d| annotation(&d.db, h)) {
            Some(Annotation {
                shape:
                    AnnotShape::MText {
                        at, width, height, ..
                    },
                ..
            }) => update(
                s,
                h,
                AnnotShape::MText {
                    at,
                    width,
                    height,
                    text: text.to_string(),
                },
            ),
            _ => Err("that object is gone".to_string()),
        }
    } else {
        edit_plain_text(s, h, text)
    };
    match result {
        Ok(()) => Outcome::Done,
        Err(e) => Outcome::Error(e),
    }
}

fn edit_plain_text(s: &mut Session, h: Handle, value: &str) -> Result<(), String> {
    let doc = s.document_mut().ok_or("no drawing is open")?;
    let Some(ObjectKind::Entity {
        geometry:
            Entity::Text {
                at,
                height,
                rotation_deg,
                ..
            },
        layer,
        extra,
    }) = doc.db.get(h).map(|r| r.kind.clone())
    else {
        return Err("that text is gone".to_string());
    };
    let mut txn = Transaction::new();
    let kind = ObjectKind::Entity {
        geometry: Entity::Text {
            at,
            value: value.to_string(),
            height,
            rotation_deg,
        },
        layer,
        extra,
    };
    match txn.modify(&mut doc.db, h, kind) {
        Ok(()) => {
            txn.commit(&mut doc.history);
            doc.record_db_change();
            Ok(())
        }
        Err(e) => {
            txn.abort(&mut doc.db);
            Err(e.to_string())
        }
    }
}

/// The name of a cell, such as `A1`.
fn cell_name(row: usize, col: usize) -> String {
    crate::annotcmd::cell_name(row, col)
}

const TABLE_OPTIONS: &str = "[Insert row/Insert column/Delete row/Delete column]";

fn tabledit(s: &mut Session, input: &str) -> Outcome {
    let text = input.trim();
    let ask_pick = "Select a table cell, or press Enter to finish:".to_string();
    let Some(current) = stage(s) else {
        s.scratch().push("pick".to_string());
        return Outcome::Ask(ask_pick);
    };
    if current == "pick" {
        if text.is_empty() {
            s.scratch().clear();
            return Outcome::Done;
        }
        let Some(p) = parse_point(text, None) else {
            return Outcome::Ask(format!("Expected a point such as 10,20. {ask_pick}"));
        };
        let Some((h, row, col)) = s.document().and_then(|d| cell_at(&d.db, p)) else {
            return Outcome::Ask(format!("That point is not in a table. {ask_pick}"));
        };
        let now = match s.document().and_then(|d| annotation(&d.db, h)) {
            Some(Annotation {
                shape:
                    AnnotShape::Table {
                        col_widths, cells, ..
                    },
                ..
            }) => cells
                .get(row * col_widths.len() + col)
                .cloned()
                .unwrap_or_default(),
            _ => return Outcome::Cancelled,
        };
        let sc = s.scratch();
        sc.clear();
        sc.push("cell".to_string());
        sc.push(format!("{h}"));
        sc.push(row.to_string());
        sc.push(col.to_string());
        return Outcome::Ask(format!(
            "Cell {} <{now}>: enter text, or {TABLE_OPTIONS} (IR, IC, DR, DC), Enter to keep:",
            cell_name(row, col)
        ));
    }
    // Stage "cell": scratch is [stage, handle, row, col].
    let parts: Vec<String> = s.scratch().clone();
    s.scratch().clear();
    s.scratch().push("pick".to_string());
    let (Some(h), Some(row), Some(col)) = (
        parts
            .get(1)
            .and_then(|h| u64::from_str_radix(h, 16).ok())
            .map(Handle),
        parts.get(2).and_then(|v| v.parse::<usize>().ok()),
        parts.get(3).and_then(|v| v.parse::<usize>().ok()),
    ) else {
        return Outcome::Cancelled;
    };
    let Some(Annotation {
        shape:
            AnnotShape::Table {
                at,
                mut col_widths,
                mut row_heights,
                mut cells,
            },
        ..
    }) = s.document().and_then(|d| annotation(&d.db, h))
    else {
        return Outcome::Cancelled;
    };
    let cols = col_widths.len();
    match text.to_ascii_uppercase().as_str() {
        "" => return Outcome::Ask(ask_pick),
        "IR" => {
            let height = row_heights.get(row).copied().unwrap_or(8.0);
            row_heights.insert(row + 1, height);
            let at_cell = (row + 1) * cols;
            for _ in 0..cols {
                cells.insert(at_cell.min(cells.len()), String::new());
            }
        }
        "IC" => {
            let width = col_widths.get(col).copied().unwrap_or(25.0);
            col_widths.insert(col + 1, width);
            let mut out = Vec::with_capacity(cells.len() + row_heights.len());
            for chunk in cells.chunks(cols.max(1)) {
                for (c, cell) in chunk.iter().enumerate() {
                    out.push(cell.clone());
                    if c == col {
                        out.push(String::new());
                    }
                }
            }
            cells = out;
        }
        "DR" => {
            if row_heights.len() < 2 {
                return Outcome::Ask(format!("A table needs at least one row. {ask_pick}"));
            }
            row_heights.remove(row);
            cells.drain(row * cols..(row + 1) * cols);
        }
        "DC" => {
            if cols < 2 {
                return Outcome::Ask(format!("A table needs at least one column. {ask_pick}"));
            }
            col_widths.remove(col);
            let mut out = Vec::new();
            for chunk in cells.chunks(cols) {
                out.extend(
                    chunk
                        .iter()
                        .enumerate()
                        .filter(|(c, _)| *c != col)
                        .map(|(_, v)| v.clone()),
                );
            }
            cells = out;
        }
        _ => {
            let i = row * cols + col;
            cells.resize(cols * row_heights.len(), String::new());
            if let Some(cell) = cells.get_mut(i) {
                *cell = text.to_string();
            }
        }
    }
    match update(
        s,
        h,
        AnnotShape::Table {
            at,
            col_widths,
            row_heights,
            cells,
        },
    ) {
        Ok(()) => Outcome::Ask(ask_pick),
        Err(e) => Outcome::Error(e),
    }
}

/// Registers DDEDIT and TABLEDIT.
pub fn install(session: &mut Session) {
    session.register("DDEDIT", ddedit);
    session.register("TABLEDIT", tabledit);
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcad_db::Database;

    fn session() -> Session {
        let mut s = Session::new();
        crate::dbcmd::install(&mut s);
        s.attach_document(Database::new());
        s
    }

    fn run(s: &mut Session, lines: &[&str]) {
        for l in lines {
            s.input(l);
        }
    }

    fn the_table(s: &Session) -> Option<AnnotShape> {
        s.document()?.db.objects().find_map(|r| match &r.kind {
            ObjectKind::Annotation(Annotation {
                shape: shape @ AnnotShape::Table { .. },
                ..
            }) => Some(shape.clone()),
            _ => None,
        })
    }

    fn texts(s: &Session) -> Vec<String> {
        s.document()
            .map(|d| {
                d.db.objects()
                    .filter_map(|r| match &r.kind {
                        ObjectKind::Entity {
                            geometry: Entity::Text { value, .. },
                            ..
                        } => Some(value.clone()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn ddedit_changes_multiline_text_and_redraws_it() {
        let mut s = session();
        run(&mut s, &["MTEXT", "0,10", "H", "1", "20,0", "old words"]);
        run(&mut s, &["DDEDIT", "3,9", "new words"]);
        assert_eq!(texts(&s), vec!["new words"]);
        s.input("UNDO");
        assert_eq!(texts(&s), vec!["old words"]);
    }

    #[test]
    fn ddedit_changes_single_line_text_and_enter_keeps_it() {
        let mut s = session();
        run(&mut s, &["TEXT", "5,5", "2", "0", "hello"]);
        run(&mut s, &["DDEDIT", "6,6", ""]);
        assert_eq!(texts(&s), vec!["hello"]);
        run(&mut s, &["DDEDIT", "6,6", "bye"]);
        assert_eq!(texts(&s), vec!["bye"]);
    }

    #[test]
    fn ddedit_with_nothing_under_the_point_asks_again() {
        let mut s = session();
        s.input("DDEDIT");
        assert!(matches!(s.input("50,50"), Outcome::Ask(p) if p.contains("Nothing to edit")));
    }

    #[test]
    fn tabledit_sets_cell_text_and_adds_and_removes_rows_and_columns() {
        let mut s = session();
        run(
            &mut s,
            &["TABLE", "0,0", "2", "2", "10", "5", "a", "b", "c", "d"],
        );
        // The second row, first column is centred around (5,-7.5).
        run(&mut s, &["TABLEDIT", "5,-7", "C"]);
        assert!(
            matches!(the_table(&s), Some(AnnotShape::Table { cells, .. }) if cells == ["a", "b", "C", "d"])
        );
        run(&mut s, &["5,-2", "IR"]);
        assert!(
            matches!(the_table(&s), Some(AnnotShape::Table { row_heights, cells, .. })
            if row_heights.len() == 3 && cells == ["a", "b", "", "", "C", "d"])
        );
        run(&mut s, &["5,-2", "IC"]);
        assert!(
            matches!(the_table(&s), Some(AnnotShape::Table { col_widths, cells, .. })
            if col_widths.len() == 3 && cells.len() == 9 && cells.get(1).map(String::as_str) == Some(""))
        );
        run(&mut s, &["5,-2", "DC", "5,-2", "DR", ""]);
        assert!(
            matches!(the_table(&s), Some(AnnotShape::Table { col_widths, row_heights, cells, .. })
            if col_widths.len() == 2 && row_heights.len() == 2 && cells == ["", "", "", "d"])
        );
        // Each change drew the table again.
        assert!(texts(&s).contains(&"d".to_string()));
    }

    #[test]
    fn tabledit_outside_a_table_asks_again() {
        let mut s = session();
        s.input("TABLEDIT");
        assert!(matches!(s.input("1,1"), Outcome::Ask(p) if p.contains("not in a table")));
    }
}
