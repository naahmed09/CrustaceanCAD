//! TEXT: places a single line of text at a start point, with a height and a rotation.
//!
//! The command asks for a start point, the height, the rotation, then the text. A blank height or
//! rotation takes the default. The text goes on the current layer, as one undo step. Only
//! single-line text is written here; multi-line MTEXT is not.

use mcad_db::txn::Transaction;
use mcad_db::{DEFAULT_TEXT_HEIGHT, Entity, ObjectKind};

use mcad_geom::Point2;

use crate::draw::parse_point;
use crate::{Outcome, Session};

/// Registers TEXT and its alias DT.
pub fn install(session: &mut Session) {
    session.register("TEXT", text_cmd);
    session.register_preview("TEXT", text_ghost);
    session.alias("DT", "TEXT");
}

/// The ghost of TEXT: a line from the start point to the cursor, and a sample of the text. While
/// the height is asked, the distance to the cursor is the height; while the rotation is asked,
/// the direction to the cursor is the rotation.
fn text_ghost(s: &Session, cursor: Point2) -> Vec<Entity> {
    let sc = s.scratch_ref();
    let stage = sc.first().map(String::as_str);
    let Some(at) = sc.get(1).and_then(|p| {
        let mut n = p.split_whitespace().filter_map(|v| v.parse::<f64>().ok());
        Some(Point2::new(n.next()?, n.next()?))
    }) else {
        return Vec::new();
    };
    let (dx, dy) = (cursor.x - at.x, cursor.y - at.y);
    let dist = dx.hypot(dy);
    let (height, rotation_deg) = match stage {
        Some("height") => (dist, 0.0),
        Some("rotation") => (
            sc.get(2)
                .and_then(|h| h.parse().ok())
                .unwrap_or(DEFAULT_TEXT_HEIGHT),
            dy.atan2(dx).to_degrees(),
        ),
        _ => return Vec::new(),
    };
    let mut out = vec![Entity::Line(mcad_geom::LineSeg { a: at, b: cursor })];
    if height > 0.0 && height.is_finite() {
        out.push(Entity::Text {
            at,
            value: "Abc".to_string(),
            height,
            rotation_deg,
        });
    }
    out
}

const ASK_HEIGHT: &str = "Specify text height <2.5>:";
const ASK_ROTATION: &str = "Specify rotation angle <0>:";

/// Replaces the stage name at the front of the scratch list.
fn set_stage(s: &mut Session, stage: &str) {
    if let Some(first) = s.scratch().first_mut() {
        *first = stage.to_string();
    }
}

/// The text command. Its state is in the session's scratch list: the stage, then the answers so
/// far, in order: the point as `x y`, the height, and the rotation.
fn text_cmd(s: &mut Session, input: &str) -> Outcome {
    let stage = s.scratch().first().cloned();
    match stage.as_deref() {
        None => {
            s.scratch().push("point".to_string());
            Outcome::Ask("Specify start point:".to_string())
        }
        Some("point") => match parse_point(input, None) {
            Some(p) => {
                let sc = s.scratch();
                sc.clear();
                sc.push("height".to_string());
                sc.push(format!("{} {}", p.x, p.y));
                Outcome::Ask(ASK_HEIGHT.to_string())
            }
            None => {
                Outcome::Ask("Expected a point, such as 10,20. Specify start point:".to_string())
            }
        },
        Some("height") => {
            let text = input.trim();
            let height = if text.is_empty() {
                Some(DEFAULT_TEXT_HEIGHT)
            } else {
                text.parse::<f64>().ok().filter(|h| *h > 0.0)
            };
            let Some(height) = height else {
                return Outcome::Ask(format!("Expected a positive height. {ASK_HEIGHT}"));
            };
            s.scratch().push(height.to_string());
            set_stage(s, "rotation");
            Outcome::Ask(ASK_ROTATION.to_string())
        }
        Some("rotation") => {
            let text = input.trim();
            let rotation = if text.is_empty() {
                Some(0.0)
            } else {
                text.parse::<f64>().ok()
            };
            let Some(rotation) = rotation else {
                return Outcome::Ask(format!("Expected a number of degrees. {ASK_ROTATION}"));
            };
            s.scratch().push(rotation.to_string());
            set_stage(s, "text");
            Outcome::Ask("Enter text:".to_string())
        }
        Some(_) => {
            let answers = s.scratch().clone();
            s.scratch().clear();
            let value = input.trim().to_string();
            let parsed = (|| {
                let point = answers.get(1)?;
                let mut nums = point
                    .split_whitespace()
                    .filter_map(|n| n.parse::<f64>().ok());
                let at = mcad_geom::Point2::new(nums.next()?, nums.next()?);
                let height = answers.get(2)?.parse::<f64>().ok()?;
                let rotation_deg = answers.get(3)?.parse::<f64>().ok()?;
                Some((at, height, rotation_deg))
            })();
            let (Some((at, height, rotation_deg)), false) = (parsed, value.is_empty()) else {
                return Outcome::Done;
            };
            if let Some(doc) = s.document_mut() {
                let layer = doc.current_layer.clone();
                let kind = ObjectKind::Entity {
                    geometry: Entity::Text {
                        at,
                        value,
                        height,
                        rotation_deg,
                    },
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

    fn texts(s: &Session) -> Vec<(f64, f64, f64)> {
        s.document()
            .map(|d| {
                d.db.objects()
                    .filter_map(|o| match &o.kind {
                        ObjectKind::Entity {
                            geometry:
                                Entity::Text {
                                    height,
                                    rotation_deg,
                                    at,
                                    ..
                                },
                            ..
                        } => Some((*height, *rotation_deg, at.x)),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn height_and_rotation_are_asked_for_and_stored() {
        let mut s = session();
        for line in ["TEXT", "1,2", "3.5", "45", "hello"] {
            s.input(line);
        }
        assert_eq!(texts(&s), vec![(3.5, 45.0, 1.0)]);
    }

    #[test]
    fn blank_answers_take_the_defaults() {
        let mut s = session();
        for line in ["TEXT", "0,0", "", "", "x"] {
            s.input(line);
        }
        assert_eq!(texts(&s), vec![(DEFAULT_TEXT_HEIGHT, 0.0, 0.0)]);
    }

    #[test]
    fn a_bad_height_asks_again_and_adds_nothing_until_answered() {
        let mut s = session();
        s.input("TEXT");
        s.input("0,0");
        let retry = s.input("-4");
        assert!(matches!(retry, Outcome::Ask(ref p) if p.contains("positive height")));
        assert!(texts(&s).is_empty());
    }
}
