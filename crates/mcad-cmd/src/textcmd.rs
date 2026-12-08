//! TEXT: places a single line of text at a start point (P11.5 viewport work).
//!
//! The command asks for a start point, then for the text. The text goes on the current layer,
//! as one undo step. Only single-line text is written here; multi-line MTEXT is not.

use mcad_db::txn::Transaction;
use mcad_db::{Entity, ObjectKind};

use crate::draw::parse_point;
use crate::{Outcome, Session};

/// Registers TEXT and its alias DT.
pub fn install(session: &mut Session) {
    session.register("TEXT", text_cmd);
    session.alias("DT", "TEXT");
}

/// The text command. Its state is in the session's scratch list: the stage, then the start point.
fn text_cmd(s: &mut Session, input: &str) -> Outcome {
    match s.scratch().first().cloned().as_deref() {
        None => {
            s.scratch().push("point".to_string());
            Outcome::Ask("Specify start point:".to_string())
        }
        Some("point") => match parse_point(input, None) {
            Some(p) => {
                let sc = s.scratch();
                sc.clear();
                sc.push("text".to_string());
                sc.push(format!("{} {}", p.x, p.y));
                Outcome::Ask("Enter text:".to_string())
            }
            None => {
                Outcome::Ask("Expected a point, such as 10,20. Specify start point:".to_string())
            }
        },
        Some(_) => {
            let at = s.scratch().get(1).and_then(|v| {
                let mut parts = v.split_whitespace().filter_map(|n| n.parse::<f64>().ok());
                Some(mcad_geom::Point2::new(parts.next()?, parts.next()?))
            });
            s.scratch().clear();
            let value = input.trim().to_string();
            let (Some(at), false) = (at, value.is_empty()) else {
                return Outcome::Done;
            };
            if let Some(doc) = s.document_mut() {
                let layer = doc.current_layer.clone();
                let kind = ObjectKind::Entity {
                    geometry: Entity::Text { at, value },
                    layer,
                    extra: Vec::new(),
                };
                let mut txn = Transaction::new();
                if txn.add(&mut doc.db, kind, None).is_ok() {
                    txn.commit(&mut doc.history);
                    doc.record_db_change();
                }
            }
            Outcome::Done
        }
    }
}
