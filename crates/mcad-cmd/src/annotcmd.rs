//! HATCH, MTEXT, TABLE, MLEADER and DIMANGULAR on the typed command line.
//!
//! Each asks for points and values one line at a time (a click arrives as `x,y`) and stores an
//! annotation object (see `mcad_db::annot`) that owns the lines and text that draw it.
//!
//! - HATCH picks internal points, like the usual drafting flow: the smallest closed outline around
//!   each point is the boundary, and outlines inside it are islands. `T` changes the pattern,
//!   scale and angle. Not done: selecting boundary objects, gradients, associativity.
//! - MTEXT asks for two corners (the box width), then the text, with `\P` for a new paragraph.
//!   Not done: the in-place editor, columns, justification, fonts.
//! - TABLE asks for the corner, the grid and the cell text, one cell at a time.
//! - MLEADER asks for the arrow point, the landing point and the note.
//! - DIMANGULAR asks for a vertex, a point on each ray and where the arc goes.

use std::cell::RefCell;
use std::rc::Rc;

use mcad_db::{AnnotShape, Annotation, DEFAULT_TEXT_HEIGHT, Entity};
use mcad_geom::{LineSeg, Point2};

use crate::annotgeom::{boundary_at, entities_for, store};
use crate::dimcmd::dim_params_for;
use crate::draw::parse_point;
use crate::{Outcome, Session};

/// The last pattern settings, which HATCH offers again.
#[derive(Debug, Clone, PartialEq)]
struct HatchSettings {
    pattern: String,
    scale: f64,
    angle_deg: f64,
}

impl Default for HatchSettings {
    fn default() -> Self {
        Self {
            pattern: "ANSI31".to_string(),
            scale: 1.0,
            angle_deg: 0.0,
        }
    }
}

fn stage(s: &mut Session) -> Option<String> {
    s.scratch().first().cloned()
}

fn set_stage(s: &mut Session, name: &str) {
    let sc = s.scratch();
    if sc.is_empty() {
        sc.push(name.to_string());
    } else if let Some(first) = sc.first_mut() {
        *first = name.to_string();
    }
}

/// The point stored at scratch position `i`.
fn stored_point(s: &mut Session, i: usize) -> Option<Point2> {
    let text = s.scratch().get(i)?.clone();
    parse_point(&text, None)
}

fn push_point(s: &mut Session, p: Point2) {
    s.scratch().push(format!("{},{}", p.x, p.y));
}

fn positive(text: &str, default: f64) -> Option<f64> {
    let t = text.trim();
    if t.is_empty() {
        Some(default)
    } else {
        t.parse::<f64>().ok().filter(|v| *v > 0.0 && v.is_finite())
    }
}

fn finish(s: &mut Session, shape: AnnotShape, decimals: usize) -> Outcome {
    s.scratch().clear();
    let Some(doc) = s.document_mut() else {
        return Outcome::Error("no drawing is open".to_string());
    };
    let layer = doc.current_layer.clone();
    match store(doc, Annotation { layer, shape }, decimals) {
        Ok(_) => Outcome::Done,
        Err(e) => Outcome::Error(format!("could not draw it: {e}")),
    }
}

fn hatch(s: &mut Session, input: &str, settings: &RefCell<HatchSettings>) -> Outcome {
    let ask_pick = "Pick internal point or [seTtings] (Enter to apply):".to_string();
    let Some(current) = stage(s) else {
        set_stage(s, "pick");
        let st = settings.borrow().clone();
        return Outcome::Ask(format!(
            "Current hatch: {}, scale {}, angle {}. {ask_pick}",
            st.pattern, st.scale, st.angle_deg
        ));
    };
    let text = input.trim();
    match current.as_str() {
        "pick" => {
            if text.is_empty() {
                // Apply: the loops collected so far are in the scratch list after the stage.
                let loops: Vec<Vec<Point2>> = s
                    .scratch()
                    .iter()
                    .skip(1)
                    .map(|l| {
                        l.split(';')
                            .filter_map(|p| parse_point(p, None))
                            .collect::<Vec<_>>()
                    })
                    .collect();
                if loops.is_empty() {
                    s.scratch().clear();
                    return Outcome::Cancelled;
                }
                let st = settings.borrow().clone();
                return finish(
                    s,
                    AnnotShape::Hatch {
                        loops,
                        pattern: st.pattern,
                        scale: st.scale,
                        angle_deg: st.angle_deg,
                    },
                    4,
                );
            }
            if text.eq_ignore_ascii_case("T") || text.eq_ignore_ascii_case("SETTINGS") {
                set_stage(s, "pattern");
                let names = mcad_hatch::builtin::NAMES.join(", ");
                return Outcome::Ask(format!(
                    "Enter pattern name ({names}) <{}>:",
                    settings.borrow().pattern
                ));
            }
            let Some(p) = parse_point(text, None) else {
                return Outcome::Ask(format!("Expected a point such as 10,20. {ask_pick}"));
            };
            let found = s.document().and_then(|d| boundary_at(&d.db, p));
            match found {
                Some(loops) => {
                    for l in &loops {
                        let line = l
                            .iter()
                            .map(|q| format!("{},{}", q.x, q.y))
                            .collect::<Vec<_>>()
                            .join(";");
                        s.scratch().push(line);
                    }
                    s.note(&format!("{} loop(s) selected.", loops.len()));
                    Outcome::Ask(ask_pick)
                }
                None => Outcome::Ask(format!("Valid hatch boundary not found. {ask_pick}")),
            }
        }
        "pattern" => {
            let name = if text.is_empty() {
                settings.borrow().pattern.clone()
            } else {
                text.to_ascii_uppercase()
            };
            if !mcad_hatch::builtin::NAMES.contains(&name.as_str()) {
                return Outcome::Ask(format!(
                    "Unknown pattern {name}. Enter pattern name ({}):",
                    mcad_hatch::builtin::NAMES.join(", ")
                ));
            }
            settings.borrow_mut().pattern = name;
            set_stage(s, "scale");
            Outcome::Ask(format!("Specify scale <{}>:", settings.borrow().scale))
        }
        "scale" => {
            let Some(v) = positive(text, settings.borrow().scale) else {
                return Outcome::Ask("Expected a positive scale. Specify scale:".to_string());
            };
            settings.borrow_mut().scale = v;
            set_stage(s, "angle");
            Outcome::Ask(format!("Specify angle <{}>:", settings.borrow().angle_deg))
        }
        _ => {
            let v = if text.is_empty() {
                Some(settings.borrow().angle_deg)
            } else {
                text.parse::<f64>().ok().filter(|v| v.is_finite())
            };
            let Some(v) = v else {
                return Outcome::Ask("Expected an angle in degrees. Specify angle:".to_string());
            };
            settings.borrow_mut().angle_deg = v;
            set_stage(s, "pick");
            Outcome::Ask(ask_pick)
        }
    }
}

fn mtext(s: &mut Session, input: &str) -> Outcome {
    let text = input.trim();
    let Some(current) = stage(s) else {
        set_stage(s, "corner1");
        return Outcome::Ask("Specify first corner:".to_string());
    };
    match current.as_str() {
        "corner1" => match parse_point(text, None) {
            Some(p) => {
                push_point(s, p);
                set_stage(s, "corner2");
                Outcome::Ask("Specify opposite corner or [Height]:".to_string())
            }
            None => Outcome::Ask("Expected a point such as 10,20. Specify first corner:".into()),
        },
        "corner2" => {
            if text.eq_ignore_ascii_case("H") || text.eq_ignore_ascii_case("HEIGHT") {
                set_stage(s, "height");
                return Outcome::Ask(format!("Specify height <{DEFAULT_TEXT_HEIGHT}>:"));
            }
            let Some(p) = parse_point(text, stored_point(s, 1)) else {
                return Outcome::Ask(
                    "Expected a point such as 10,20. Specify opposite corner or [Height]:".into(),
                );
            };
            push_point(s, p);
            set_stage(s, "text");
            Outcome::Ask("Enter text (use \\P for a new paragraph):".to_string())
        }
        "height" => {
            let Some(h) = positive(text, DEFAULT_TEXT_HEIGHT) else {
                return Outcome::Ask("Expected a positive height. Specify height:".to_string());
            };
            s.scratch().push(format!("h{h}"));
            set_stage(s, "corner2");
            Outcome::Ask("Specify opposite corner:".to_string())
        }
        _ => {
            let first = stored_point(s, 1);
            let height = s
                .scratch()
                .iter()
                .find_map(|v| v.strip_prefix('h').and_then(|n| n.parse::<f64>().ok()))
                .unwrap_or(DEFAULT_TEXT_HEIGHT);
            let second = s
                .scratch()
                .iter()
                .skip(2)
                .find_map(|v| parse_point(v, None));
            let (Some(a), Some(b)) = (first, second) else {
                s.scratch().clear();
                return Outcome::Cancelled;
            };
            if text.is_empty() {
                s.scratch().clear();
                return Outcome::Cancelled;
            }
            // The box hangs from its top-left corner.
            let at = Point2::new(a.x.min(b.x), a.y.max(b.y));
            finish(
                s,
                AnnotShape::MText {
                    at,
                    width: (a.x - b.x).abs(),
                    height,
                    text: text.to_string(),
                },
                4,
            )
        }
    }
}

/// The name of a cell, such as `A1` for the first row and column.
pub(crate) fn cell_name(row: usize, col: usize) -> String {
    let mut letters = String::new();
    let mut n = col;
    loop {
        letters.insert(0, char::from(b'A' + u8::try_from(n % 26).unwrap_or(0)));
        if n < 26 {
            break;
        }
        n = n / 26 - 1;
    }
    format!("{letters}{}", row + 1)
}

fn table(s: &mut Session, input: &str) -> Outcome {
    let text = input.trim();
    let Some(current) = stage(s) else {
        set_stage(s, "point");
        return Outcome::Ask("Specify insertion point:".to_string());
    };
    // scratch: [stage, point, cols, rows, col_width, row_height, cell texts...]
    let ask_cell = |s: &mut Session| {
        let cols = s
            .scratch()
            .get(2)
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(1);
        let filled = s.scratch().len().saturating_sub(6);
        Outcome::Ask(format!(
            "Enter text for cell {} or press Enter to finish:",
            cell_name(filled / cols.max(1), filled % cols.max(1))
        ))
    };
    match current.as_str() {
        "point" => match parse_point(text, None) {
            Some(p) => {
                push_point(s, p);
                set_stage(s, "cols");
                Outcome::Ask("Enter number of columns <4>:".to_string())
            }
            None => Outcome::Ask("Expected a point such as 10,20. Specify insertion point:".into()),
        },
        "cols" | "rows" => {
            let (default, next, ask) = if current == "cols" {
                (4.0, "rows", "Enter number of rows <3>:")
            } else {
                (3.0, "colw", "Specify column width <25>:")
            };
            match positive(text, default).filter(|v| v.fract() == 0.0 && *v <= 200.0) {
                Some(n) => {
                    s.scratch().push(format!("{n}"));
                    set_stage(s, next);
                    Outcome::Ask(ask.to_string())
                }
                None => Outcome::Ask(format!(
                    "Expected a whole number from 1 to 200. {}",
                    if current == "cols" {
                        "Enter number of columns:"
                    } else {
                        "Enter number of rows:"
                    }
                )),
            }
        }
        "colw" => match positive(text, 25.0) {
            Some(w) => {
                s.scratch().push(format!("{w}"));
                set_stage(s, "rowh");
                Outcome::Ask("Specify row height <8>:".to_string())
            }
            None => Outcome::Ask("Expected a positive width. Specify column width:".into()),
        },
        "rowh" => match positive(text, 8.0) {
            Some(h) => {
                s.scratch().push(format!("{h}"));
                set_stage(s, "cells");
                ask_cell(s)
            }
            None => Outcome::Ask("Expected a positive height. Specify row height:".into()),
        },
        _ => {
            let cols = s
                .scratch()
                .get(2)
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(1);
            let rows = s
                .scratch()
                .get(3)
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(1);
            let filled = s.scratch().len().saturating_sub(6);
            if !text.is_empty() && filled + 1 < rows * cols {
                s.scratch().push(text.to_string());
                return ask_cell(s);
            }
            if !text.is_empty() {
                s.scratch().push(text.to_string());
            }
            let sc = s.scratch().clone();
            let at = stored_point(s, 1);
            let num = |i: usize| sc.get(i).and_then(|v| v.parse::<f64>().ok());
            let (Some(at), Some(cw), Some(rh)) = (at, num(4), num(5)) else {
                s.scratch().clear();
                return Outcome::Cancelled;
            };
            let mut cells: Vec<String> = sc.iter().skip(6).cloned().collect();
            cells.resize(rows * cols, String::new());
            finish(
                s,
                AnnotShape::Table {
                    at,
                    col_widths: vec![cw; cols],
                    row_heights: vec![rh; rows],
                    cells,
                },
                4,
            )
        }
    }
}

fn mleader(s: &mut Session, input: &str) -> Outcome {
    let text = input.trim();
    let Some(current) = stage(s) else {
        set_stage(s, "arrow");
        return Outcome::Ask("Specify leader arrowhead location:".to_string());
    };
    match current.as_str() {
        "arrow" => match parse_point(text, None) {
            Some(p) => {
                push_point(s, p);
                set_stage(s, "landing");
                Outcome::Ask("Specify leader landing location:".to_string())
            }
            None => Outcome::Ask(
                "Expected a point such as 10,20. Specify leader arrowhead location:".into(),
            ),
        },
        "landing" => match parse_point(text, stored_point(s, 1)) {
            Some(p) => {
                push_point(s, p);
                set_stage(s, "text");
                Outcome::Ask("Enter text (Enter for none):".to_string())
            }
            None => Outcome::Ask(
                "Expected a point such as 10,20. Specify leader landing location:".into(),
            ),
        },
        _ => {
            let (Some(arrow), Some(landing)) = (stored_point(s, 1), stored_point(s, 2)) else {
                s.scratch().clear();
                return Outcome::Cancelled;
            };
            finish(
                s,
                AnnotShape::MLeader {
                    arrow,
                    landing,
                    text: text.to_string(),
                    height: DEFAULT_TEXT_HEIGHT,
                },
                4,
            )
        }
    }
}

fn dimangular(s: &mut Session, input: &str) -> Outcome {
    let text = input.trim();
    let prompts = [
        "Specify angle vertex:",
        "Specify first angle endpoint:",
        "Specify second angle endpoint:",
        "Specify dimension arc line location:",
    ];
    if stage(s).is_none() {
        set_stage(s, "points");
        return Outcome::Ask(prompts[0].to_string());
    }
    let have = s.scratch().len().saturating_sub(1);
    let last = stored_point(s, have);
    let Some(p) = parse_point(text, last) else {
        let ask = prompts.get(have).copied().unwrap_or(prompts[0]);
        return Outcome::Ask(format!("Expected a point such as 10,20. {ask}"));
    };
    push_point(s, p);
    if have + 1 < prompts.len() {
        return Outcome::Ask(
            prompts
                .get(have + 1)
                .copied()
                .unwrap_or(prompts[0])
                .to_string(),
        );
    }
    let pts: Vec<Point2> = (1..=4).filter_map(|i| stored_point(s, i)).collect();
    let (Some(&vertex), Some(&first), Some(&second), Some(&arc_at)) =
        (pts.first(), pts.get(1), pts.get(2), pts.get(3))
    else {
        s.scratch().clear();
        return Outcome::Cancelled;
    };
    let (height, decimals) = s.document().map_or((DEFAULT_TEXT_HEIGHT, 4), |d| {
        let params = dim_params_for(&d.dim_styles(), &d.current_dim_style());
        (params.text_height, params.decimals)
    });
    finish(
        s,
        AnnotShape::AngularDim {
            vertex,
            first,
            second,
            arc_at,
            height,
        },
        decimals,
    )
}

fn line(a: Point2, b: Point2) -> Entity {
    Entity::Line(LineSeg { a, b })
}

fn rect(a: Point2, b: Point2) -> Vec<Entity> {
    let (c, d) = (Point2::new(a.x, b.y), Point2::new(b.x, a.y));
    vec![line(a, c), line(c, b), line(b, d), line(d, a)]
}

fn drawn(shape: &AnnotShape, decimals: usize) -> Vec<Entity> {
    entities_for(shape, decimals).unwrap_or_default()
}

fn scratch_point(s: &Session, i: usize) -> Option<Point2> {
    parse_point(s.scratch_ref().get(i)?, None)
}

fn scratch_num(s: &Session, i: usize) -> Option<f64> {
    s.scratch_ref().get(i)?.parse::<f64>().ok()
}

fn mtext_ghost(s: &Session, cursor: Point2) -> Vec<Entity> {
    let Some(a) = scratch_point(s, 1) else {
        return Vec::new();
    };
    // Before the second corner is given the box follows the cursor; after, it stays.
    let b = s
        .scratch_ref()
        .iter()
        .skip(2)
        .find_map(|v| parse_point(v, None))
        .unwrap_or(cursor);
    rect(a, b)
}

fn table_ghost(s: &Session, cursor: Point2) -> Vec<Entity> {
    let at = scratch_point(s, 1).unwrap_or(cursor);
    let count =
        |i: usize, default: f64| scratch_num(s, i).unwrap_or(default).clamp(1.0, 200.0) as usize;
    let (cols, rows) = (count(2, 4.0), count(3, 3.0));
    let cw = scratch_num(s, 4).unwrap_or(25.0);
    let rh = scratch_num(s, 5).unwrap_or(8.0);
    drawn(
        &AnnotShape::Table {
            at,
            col_widths: vec![cw; cols],
            row_heights: vec![rh; rows],
            cells: Vec::new(),
        },
        4,
    )
}

fn mleader_ghost(s: &Session, cursor: Point2) -> Vec<Entity> {
    let Some(arrow) = scratch_point(s, 1) else {
        return Vec::new();
    };
    let landing = scratch_point(s, 2).unwrap_or(cursor);
    if landing == arrow {
        return Vec::new();
    }
    drawn(
        &AnnotShape::MLeader {
            arrow,
            landing,
            text: String::new(),
            height: DEFAULT_TEXT_HEIGHT,
        },
        4,
    )
}

fn dimangular_ghost(s: &Session, cursor: Point2) -> Vec<Entity> {
    let pts: Vec<Point2> = (1..=3).filter_map(|i| scratch_point(s, i)).collect();
    let Some(&vertex) = pts.first() else {
        return Vec::new();
    };
    let (height, decimals) = s.document().map_or((DEFAULT_TEXT_HEIGHT, 4), |d| {
        let params = dim_params_for(&d.dim_styles(), &d.current_dim_style());
        (params.text_height, params.decimals)
    });
    match pts.as_slice() {
        [_] => vec![line(vertex, cursor)],
        [_, first] => vec![line(vertex, *first), line(vertex, cursor)],
        [_, first, second] => {
            let shape = AnnotShape::AngularDim {
                vertex,
                first: *first,
                second: *second,
                arc_at: cursor,
                height,
            };
            let mut out = drawn(&shape, decimals);
            out.push(line(vertex, *first));
            out.push(line(vertex, *second));
            out
        }
        _ => Vec::new(),
    }
}

fn hatch_ghost(s: &Session, cursor: Point2, settings: &HatchSettings) -> Vec<Entity> {
    if s.scratch_ref().first().map(String::as_str) != Some("pick") {
        return Vec::new();
    }
    let Some(doc) = s.document() else {
        return Vec::new();
    };
    // Outlines already picked, then the one the cursor is over.
    let mut loops: Vec<Vec<Point2>> = s
        .scratch_ref()
        .iter()
        .skip(1)
        .map(|l| l.split(';').filter_map(|p| parse_point(p, None)).collect())
        .collect();
    if doc.db.objects().count() < 5000 {
        if let Some(found) = boundary_at(&doc.db, cursor) {
            loops.extend(found);
        }
    }
    if loops.is_empty() {
        return Vec::new();
    }
    let mut out = drawn(
        &AnnotShape::Hatch {
            loops: loops.clone(),
            pattern: settings.pattern.clone(),
            scale: settings.scale,
            angle_deg: settings.angle_deg,
        },
        4,
    );
    for l in &loops {
        for (i, a) in l.iter().enumerate() {
            if let Some(b) = l.get((i + 1) % l.len()) {
                out.push(line(*a, *b));
            }
        }
    }
    out
}

/// Registers HATCH, MTEXT, TABLE, MLEADER and DIMANGULAR.
pub fn install(session: &mut Session) {
    let settings = Rc::new(RefCell::new(HatchSettings::default()));
    let shown = Rc::clone(&settings);
    session.register_preview("HATCH", move |s, c| hatch_ghost(s, c, &shown.borrow()));
    session.register_preview("MTEXT", mtext_ghost);
    session.register_preview("TABLE", table_ghost);
    session.register_preview("MLEADER", mleader_ghost);
    session.register_preview("DIMANGULAR", dimangular_ghost);
    session.register_boxed("HATCH", move |s, t| hatch(s, t, &settings));
    session.register("MTEXT", mtext);
    session.register("TABLE", table);
    session.register("MLEADER", mleader);
    session.register("DIMANGULAR", dimangular);
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcad_db::{Database, Entity, ObjectKind};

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

    fn annotations(s: &Session) -> Vec<Annotation> {
        s.document()
            .map(|d| {
                d.db.objects()
                    .filter_map(|r| match &r.kind {
                        ObjectKind::Annotation(a) => Some(a.clone()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn drawn(s: &Session) -> usize {
        s.document().map_or(0, |d| {
            d.db.objects()
                .filter(|r| r.owner.is_some() && matches!(r.kind, ObjectKind::Entity { .. }))
                .count()
        })
    }

    fn square(s: &mut Session) {
        run(s, &["RECTANG", "0,0", "20,20"]);
    }

    #[test]
    fn hatch_fills_the_square_around_the_picked_point() {
        let mut s = session();
        square(&mut s);
        run(&mut s, &["HATCH", "10,10", ""]);
        let found = annotations(&s);
        assert_eq!(found.len(), 1);
        assert!(
            matches!(found.first().map(|a| &a.shape), Some(AnnotShape::Hatch { loops, .. }) if loops.len() == 1)
        );
        assert!(drawn(&s) > 3);
    }

    #[test]
    fn hatch_outside_any_outline_asks_again_and_adds_nothing() {
        let mut s = session();
        square(&mut s);
        s.input("HATCH");
        let again = s.input("100,100");
        assert!(matches!(again, Outcome::Ask(ref p) if p.contains("not found")));
        s.input("");
        assert!(annotations(&s).is_empty());
    }

    #[test]
    fn hatch_settings_change_the_pattern_and_are_remembered() {
        let mut s = session();
        square(&mut s);
        run(&mut s, &["HATCH", "T", "net", "2", "30", "10,10", ""]);
        run(&mut s, &["HATCH", "10,10", ""]);
        let found = annotations(&s);
        let want = |a: &Annotation| matches!(&a.shape, AnnotShape::Hatch { pattern, scale, angle_deg, .. } if pattern == "NET" && *scale == 2.0 && *angle_deg == 30.0);
        assert_eq!(found.len(), 2);
        assert!(found.iter().all(want));
    }

    #[test]
    fn hatch_undoes_as_one_step() {
        let mut s = session();
        square(&mut s);
        let before = drawn(&s);
        run(&mut s, &["HATCH", "10,10", ""]);
        assert!(drawn(&s) > before);
        s.input("UNDO");
        assert_eq!((annotations(&s).len(), drawn(&s)), (0, before));
    }

    #[test]
    fn mtext_wraps_to_the_box_and_hangs_from_the_top_left() {
        let mut s = session();
        run(
            &mut s,
            &["MTEXT", "10,20", "H", "1", "15,10", "aaaa bbbb cccc"],
        );
        let texts: Vec<String> = s
            .document()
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
            .unwrap_or_default();
        assert_eq!(texts, vec!["aaaa", "bbbb", "cccc"]);
        assert!(matches!(annotations(&s).first().map(|a| a.shape.clone()),
            Some(AnnotShape::MText { at, width, height, .. }) if at.x == 10.0 && at.y == 20.0 && width == 5.0 && height == 1.0));
    }

    #[test]
    fn table_collects_cells_row_by_row() {
        let mut s = session();
        run(
            &mut s,
            &["TABLE", "0,0", "2", "2", "10", "5", "a", "b", "c", ""],
        );
        let found = annotations(&s);
        assert!(
            matches!(found.first().map(|a| &a.shape), Some(AnnotShape::Table { cells, col_widths, row_heights, .. })
            if cells == &["a", "b", "c", ""] && col_widths.len() == 2 && row_heights.len() == 2)
        );
    }

    #[test]
    fn mleader_and_angular_dimension_draw_geometry() {
        let mut s = session();
        run(&mut s, &["MLEADER", "0,0", "10,10", "note"]);
        run(&mut s, &["DIMANGULAR", "0,0", "10,0", "0,10", "6,6"]);
        assert_eq!(annotations(&s).len(), 2);
        assert!(drawn(&s) > 10);
        assert_eq!(cell_name(0, 0), "A1");
        assert_eq!(cell_name(1, 27), "AB2");
    }
}
