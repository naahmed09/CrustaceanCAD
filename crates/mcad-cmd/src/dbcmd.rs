//! Connects the typed command line to the drawing database (P11.8, partial).
//!
//! `install` registers the draw commands and UNDO and REDO on a session. A draw command
//! stores each entity in the attached drawing as soon as the command produces it, as one undo
//! step per produced batch. With no drawing attached, entities stay in the command's own list.
//!
//! Known limit: `U` inside a LINE sequence removes the segment from the command's list only.
//! If that segment was already stored, the database keeps it. Use `UNDO` to remove it.

use std::cell::RefCell;
use std::rc::Rc;

use mcad_db::Entity;

use crate::draw::{Drafter, Step};
use crate::undo::add_entities;
use crate::{Outcome, Session};

/// The draw commands by full name.
pub const DRAW_COMMANDS: [&str; 17] = [
    "LINE",
    "CIRCLE",
    "ARC",
    "RECTANG",
    "POLYGON",
    "POINT",
    "RAY",
    "XLINE",
    "PLINE",
    "ELLIPSE",
    "SPLINE",
    "_CIRCLE2P",
    "_CIRCLE3P",
    "_CIRCLED",
    "_ARCSCE",
    "_ARCCSE",
    "_ARCSER",
];

/// The short names for the draw commands, as in the default `.pgp` file.
pub const ALIASES: [(&str, &str); 10] = [
    ("L", "LINE"),
    ("C", "CIRCLE"),
    ("A", "ARC"),
    ("REC", "RECTANG"),
    ("POL", "POLYGON"),
    ("PO", "POINT"),
    ("XL", "XLINE"),
    ("PL", "PLINE"),
    ("EL", "ELLIPSE"),
    ("SPL", "SPLINE"),
];

struct Shared {
    drafter: Drafter,
    /// How many of the drafter's entities have been stored (or passed over with no drawing).
    flushed: usize,
}

/// Registers the draw commands, their aliases, UNDO and REDO on `session`.
pub fn install(session: &mut Session) {
    let shared = Rc::new(RefCell::new(Shared {
        drafter: Drafter::new(),
        flushed: 0,
    }));
    for name in DRAW_COMMANDS {
        let ghost = Rc::clone(&shared);
        session.register_preview(name, move |_, cursor| {
            ghost.borrow().drafter.preview(cursor)
        });
        let shared = Rc::clone(&shared);
        session.register_boxed(name, move |s, text| {
            let mut st = shared.borrow_mut();
            let outcome = if s.is_starting() {
                match st.drafter.start(name) {
                    Ok(step) => step_outcome(step, &st.drafter),
                    Err(msg) => Outcome::Error(msg),
                }
            } else {
                let step = st.drafter.input(text);
                step_outcome(step, &st.drafter)
            };
            let len = st.drafter.entities.len();
            let fresh: Vec<Entity> = st
                .drafter
                .entities
                .get(st.flushed..)
                .map(<[Entity]>::to_vec)
                .unwrap_or_default();
            st.flushed = len;
            if let Some(doc) = s.document_mut() {
                if !fresh.is_empty() {
                    let layer = doc.current_layer.clone();
                    if let Err(e) = add_entities(&mut doc.db, &mut doc.history, &fresh, &layer) {
                        return Outcome::Error(format!("could not store the entities: {e}"));
                    }
                    doc.record_db_change();
                }
            }
            outcome
        });
    }
    for (alias, target) in ALIASES {
        session.alias(alias, target);
    }
    session.register("UNDO", undo_command);
    crate::dimcmd::install(session);
    crate::dimstylecmd::install(session);
    crate::blockedit::install(session);
    crate::textcmd::install(session);
    crate::annotcmd::install(session);
    crate::annotedit::install(session);
    crate::constraintcmd::install(session);
    crate::solidcmd::install(session);
    session.register("REDO", redo_command);
}

/// Maps a drafter step to a command outcome. A bad answer keeps the command running, with the
/// message and the prompt that is still waiting.
fn step_outcome(step: Step, drafter: &Drafter) -> Outcome {
    match step {
        Step::Ask(prompt) => Outcome::Ask(prompt),
        Step::Done => Outcome::Done,
        Step::Error(msg) => Outcome::Ask(format!("{msg}. {}", drafter.current_prompt())),
    }
}

fn undo_command(s: &mut Session, _: &str) -> Outcome {
    match s.document_mut() {
        Some(doc) => {
            if doc.undo_step() {
                Outcome::Done
            } else {
                Outcome::Error("nothing to undo".to_string())
            }
        }
        None => Outcome::Error("no drawing is open".to_string()),
    }
}

fn redo_command(s: &mut Session, _: &str) -> Outcome {
    match s.document_mut() {
        Some(doc) => {
            if doc.redo_step() {
                Outcome::Done
            } else {
                Outcome::Error("nothing to redo".to_string())
            }
        }
        None => Outcome::Error("no drawing is open".to_string()),
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use mcad_db::Database;

    /// Types every line, including empty ones, which end a command. (`run_scr` skips blank lines.)
    fn typed(s: &mut Session, script: &str) {
        for line in script.lines() {
            let _ = s.input(line);
        }
    }

    fn session() -> Session {
        let mut s = Session::new();
        install(&mut s);
        s.attach_document(Database::new());
        s
    }

    fn count(s: &Session) -> usize {
        s.document().map_or(0, |d| d.db.objects().count())
    }

    #[test]
    fn a_typed_line_is_stored_in_the_database() {
        let mut s = session();
        typed(
            &mut s,
            "LINE
0,0
10,0

",
        );
        assert_eq!(count(&s), 1);
    }

    #[test]
    fn undo_removes_the_last_stored_entity_and_redo_restores_it() {
        let mut s = session();
        typed(
            &mut s,
            "CIRCLE
0,0
5
LINE
0,0
1,1

",
        );
        assert_eq!(count(&s), 2);
        typed(&mut s, "UNDO");
        assert_eq!(count(&s), 1);
        typed(&mut s, "REDO");
        assert_eq!(count(&s), 2);
    }

    #[test]
    fn aliases_reach_the_same_commands() {
        let mut s = session();
        typed(
            &mut s,
            "PL
0,0
4,0
4,3
C
",
        );
        assert_eq!(count(&s), 1);
        let closed = s
            .document()
            .expect("document")
            .db
            .objects()
            .any(|o| matches!(&o.kind, mcad_db::ObjectKind::Entity { geometry: Entity::Polyline(p), .. } if p.closed));
        assert!(closed, "C should close the polyline");
    }

    #[test]
    fn new_entity_commands_store_their_kinds() {
        let mut s = session();
        typed(
            &mut s,
            "POINT
1,2

RAY
0,0
1,0

XLINE
0,0
0,1

ELLIPSE
0,0
4,0
2
SPLINE
0,0
1,2
3,1
4,4

",
        );
        let kinds: Vec<&str> = s
            .document()
            .expect("document")
            .db
            .objects()
            .filter_map(|o| match &o.kind {
                mcad_db::ObjectKind::Entity { geometry, .. } => Some(match geometry {
                    Entity::Point(_) => "POINT",
                    Entity::Ray { .. } => "RAY",
                    Entity::Xline { .. } => "XLINE",
                    Entity::Ellipse(_) => "ELLIPSE",
                    Entity::Spline(_) => "SPLINE",
                    _ => "OTHER",
                }),
                _ => None,
            })
            .collect();
        assert_eq!(kinds, ["POINT", "RAY", "XLINE", "ELLIPSE", "SPLINE"]);
    }

    #[test]
    fn without_a_drawing_undo_says_so() {
        let mut s = Session::new();
        install(&mut s);
        assert!(matches!(s.input("UNDO"), Outcome::Error(_)));
    }
}
