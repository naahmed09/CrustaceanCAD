//! Live previews: what each placement command would add if the next point were at the cursor.
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use mcad_cmd::Session;
use mcad_db::{Database, Entity};
use mcad_geom::Point2;

fn session(lines: &[&str]) -> Session {
    let mut s = Session::new();
    mcad_cmd::dbcmd::install(&mut s);
    s.attach_document(Database::new());
    for l in lines {
        s.input(l);
    }
    s
}

fn at(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

fn count(es: &[Entity], f: impl Fn(&Entity) -> bool) -> usize {
    es.iter().filter(|e| f(e)).count()
}

fn is_line(e: &Entity) -> bool {
    matches!(e, Entity::Line(_))
}
fn is_text(e: &Entity) -> bool {
    matches!(e, Entity::Text { .. })
}

#[test]
fn no_running_command_has_no_preview() {
    assert!(session(&[]).preview(at(1.0, 1.0)).is_empty());
}

#[test]
fn draw_commands_show_what_the_next_point_would_make() {
    let s = session(&["CIRCLE", "0,0"]);
    let g = s.preview(at(5.0, 0.0));
    assert!(matches!(g.as_slice(), [Entity::Circle(c)] if (c.radius - 5.0).abs() < 1e-9));
    let s = session(&["RECTANG", "0,0"]);
    assert_eq!(count(&s.preview(at(4.0, 3.0)), is_line), 4);
    let s = session(&["ARC", "0,0", "5,5"]);
    assert!(matches!(
        s.preview(at(10.0, 0.0)).as_slice(),
        [Entity::Arc { .. }]
    ));
    // Nothing yet to anchor to.
    assert!(session(&["LINE"]).preview(at(1.0, 1.0)).is_empty());
}

#[test]
fn a_dimension_follows_the_cursor_through_its_steps() {
    let s = session(&["DIMLINEAR", "0,0"]);
    assert_eq!(s.preview(at(10.0, 0.0)).len(), 1);
    let s = session(&["DIMLINEAR", "0,0", "10,0"]);
    let g = s.preview(at(5.0, 4.0));
    assert!(count(&g, is_line) > 3 && count(&g, is_text) == 1);
    let s = session(&["DIMRADIUS", "0,0"]);
    assert!(count(&s.preview(at(3.0, 0.0)), is_text) == 1);
    let s = session(&["LEADER", "0,0"]);
    assert!(count(&s.preview(at(3.0, 3.0)), is_line) >= 1);
    let s = session(&["LEADER", "0,0", "3,3"]);
    assert!(count(&s.preview(at(6.0, 3.0)), is_line) >= 2);
}

#[test]
fn angular_dimension_shows_rays_then_the_whole_dimension() {
    let s = session(&["DIMANGULAR", "0,0"]);
    assert_eq!(s.preview(at(5.0, 0.0)).len(), 1);
    let s = session(&["DIMANGULAR", "0,0", "10,0"]);
    assert_eq!(s.preview(at(0.0, 10.0)).len(), 2);
    let s = session(&["DIMANGULAR", "0,0", "10,0", "0,10"]);
    assert_eq!(count(&s.preview(at(6.0, 6.0)), is_text), 1);
}

#[test]
fn text_shows_height_then_rotation() {
    let s = session(&["TEXT", "0,0"]);
    let g = s.preview(at(0.0, 4.0));
    assert!(matches!(g.get(1), Some(Entity::Text { height, .. }) if (*height - 4.0).abs() < 1e-9));
    let s = session(&["TEXT", "0,0", "2"]);
    let g = s.preview(at(0.0, 5.0));
    assert!(
        matches!(g.get(1), Some(Entity::Text { height, rotation_deg, .. })
        if (*height - 2.0).abs() < 1e-9 && (*rotation_deg - 90.0).abs() < 1e-9)
    );
}

#[test]
fn mtext_table_and_mleader_follow_the_cursor() {
    let s = session(&["MTEXT", "0,10"]);
    assert_eq!(count(&s.preview(at(8.0, 0.0)), is_line), 4);
    let s = session(&["TABLE"]);
    let g = s.preview(at(5.0, 5.0));
    assert!(count(&g, is_line) >= 9, "a 4 by 3 grid has 9 lines");
    let s = session(&["MLEADER", "0,0"]);
    assert!(count(&s.preview(at(5.0, 5.0)), is_line) >= 2);
}

#[test]
fn hatch_shows_the_outline_under_the_cursor_and_its_fill() {
    let s = session(&["RECTANG", "0,0", "20,20", "HATCH"]);
    let g = s.preview(at(10.0, 10.0));
    assert!(count(&g, is_line) > 4, "outline plus pattern lines");
    assert!(s.preview(at(100.0, 100.0)).is_empty());
}

#[test]
fn insert_shows_the_block_at_the_cursor_scaled_and_turned() {
    let s = session(&[
        "LINE",
        "0,0",
        "2,0",
        "",
        "BLOCK",
        "B1",
        "0,0",
        "-1,-1 3,1",
        "",
        "INSERT",
        "B1",
    ]);
    let g = s.preview(at(20.0, 20.0));
    assert!(matches!(g.as_slice(), [Entity::Line(l)] if (l.a.x - 20.0).abs() < 1e-9));
    let s = session(&[
        "LINE",
        "0,0",
        "2,0",
        "",
        "BLOCK",
        "B1",
        "0,0",
        "-1,-1 3,1",
        "",
        "INSERT",
        "B1",
        "10,10",
    ]);
    let g = s.preview(at(10.0, 14.0));
    assert!(matches!(g.as_slice(), [Entity::Line(l)] if (l.b.x - 18.0).abs() < 1e-9));
}

#[test]
fn no_ghost_at_a_first_point_prompt_after_an_earlier_command() {
    for cmd in [
        "LINE",
        "CIRCLE",
        "ARC",
        "RECTANG",
        "POLYGON",
        "PLINE",
        "ELLIPSE",
        "SPLINE",
        "RAY",
        "XLINE",
        "MOVE",
        "COPY",
        "TEXT",
        "MTEXT",
        "HATCH",
        "MLEADER",
        "DIMLINEAR",
        "DIMALIGNED",
        "DIMANGULAR",
        "DIMRADIUS",
        "DIMDIAMETER",
    ] {
        for ending in ["ESC", ""] {
            let mut s = session(&["LINE", "0,0", "5,5", ending, "ESC"]);
            s.input(cmd);
            let ghost = s.preview(at(9.0, 9.0));
            assert!(
                ghost.is_empty(),
                "{cmd} after {ending:?} shows {} ghost(s)",
                ghost.len()
            );
        }
    }
}
