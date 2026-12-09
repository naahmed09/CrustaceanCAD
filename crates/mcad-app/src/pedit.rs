//! PEDIT: edit a polyline. Close, Open, Join, Reverse and Undo work; a line or arc can be turned
//! into a polyline first. Several polylines can be selected, and Close, Open and Reverse apply to
//! each. Width, Edit vertex, Fit, Spline, Decurve and Ltype gen are not available yet (polylines
//! have no width in the drawing model). Undo here steps back through this command's own changes;
//! after a Join use the normal UNDO.

use super::edit2::{Kind, Op, Stage};
use super::{App, Pending, replace_geometry};
use mcad_db::{Entity, Handle};
use mcad_geom::{Point2, Polyline2, Vertex2, curve2::bulge_from_arc};

const TOL: f64 = 1e-6;

/// The prompt for the PEDIT stages.
pub(super) fn prompt(op: &Op) -> String {
    match op.stage {
        Stage::PeditConvert => {
            "Object selected is not a polyline.  Do you want to turn it into one? [Yes/No] <Y>:"
                .to_string()
        }
        Stage::PeditOpt => {
            let closed = op
                .targets
                .first()
                .is_some_and(|_| op.nums.first() == Some(&1.0));
            format!(
                "Enter an option [{}/Join/Width/Edit vertex/Fit/Spline/Decurve/Ltype gen/Reverse/Undo]:",
                if closed { "Open" } else { "Close" }
            )
        }
        _ if op.first.is_some() => "Select objects to join:".to_string(),
        _ => "Select polyline or [Multiple]:".to_string(),
    }
}

/// A line, arc or polyline as a polyline.
fn to_polyline(e: &Entity) -> Option<Polyline2> {
    match e {
        Entity::Polyline(p) => Some(p.clone()),
        Entity::Line(l) => Some(Polyline2 {
            vertices: vec![
                Vertex2 {
                    point: l.a,
                    bulge: 0.0,
                },
                Vertex2 {
                    point: l.b,
                    bulge: 0.0,
                },
            ],
            closed: false,
        }),
        Entity::Arc { arc, .. } => {
            let at = |a: f64| {
                Point2::new(
                    arc.center.x + arc.radius * a.cos(),
                    arc.center.y + arc.radius * a.sin(),
                )
            };
            Some(Polyline2 {
                vertices: vec![
                    Vertex2 {
                        point: at(arc.start),
                        bulge: bulge_from_arc(arc),
                    },
                    Vertex2 {
                        point: at(arc.end),
                        bulge: 0.0,
                    },
                ],
                closed: false,
            })
        }
        _ => None,
    }
}

fn near(a: Point2, b: Point2) -> bool {
    (a.x - b.x).hypot(a.y - b.y) < TOL
}

/// The same path run the other way. A reversed arc segment bulges the opposite way.
pub(crate) fn reversed(p: &Polyline2) -> Polyline2 {
    let n = p.vertices.len();
    let vertices = (0..n)
        .map(|j| {
            let bulge = if j == n - 1 && !p.closed {
                0.0
            } else {
                -p.vertices[(n + n - 2 - j) % n].bulge
            };
            Vertex2 {
                point: p.vertices[n - 1 - j].point,
                bulge,
            }
        })
        .collect();
    Polyline2 {
        vertices,
        closed: p.closed,
    }
}

/// Joins open pieces that meet end to end onto `base`. Returns the result and how many pieces
/// were used (by index into `pieces`).
pub(crate) fn join_pieces(base: Polyline2, pieces: &[Polyline2]) -> (Polyline2, Vec<usize>) {
    let mut cur = base;
    let mut used: Vec<usize> = Vec::new();
    let mut progress = true;
    while progress && !cur.closed {
        progress = false;
        for (i, piece) in pieces.iter().enumerate() {
            if used.contains(&i) || piece.closed || piece.vertices.len() < 2 {
                continue;
            }
            let (head, tail) = (
                cur.vertices[0].point,
                cur.vertices[cur.vertices.len() - 1].point,
            );
            let (ph, pt) = (
                piece.vertices[0].point,
                piece.vertices[piece.vertices.len() - 1].point,
            );
            if near(tail, ph) || near(tail, pt) {
                let piece = if near(tail, ph) {
                    piece.clone()
                } else {
                    reversed(piece)
                };
                let last = cur.vertices.len() - 1;
                cur.vertices[last].bulge = piece.vertices[0].bulge;
                cur.vertices.extend(piece.vertices.into_iter().skip(1));
            } else if near(head, pt) || near(head, ph) {
                let piece = if near(head, pt) {
                    piece.clone()
                } else {
                    reversed(piece)
                };
                let mut v = piece.vertices;
                v.pop();
                v.extend(cur.vertices);
                cur.vertices = v;
            } else {
                continue;
            }
            used.push(i);
            progress = true;
        }
    }
    // A chain that ends where it starts is closed.
    if cur.vertices.len() > 2 && !cur.closed {
        let (a, b) = (
            cur.vertices[0].point,
            cur.vertices[cur.vertices.len() - 1].point,
        );
        if near(a, b) {
            cur.vertices.pop();
            cur.closed = true;
        }
    }
    (cur, used)
}

impl App {
    pub(crate) fn pedit_start(&mut self) {
        let op = Op {
            kind: Kind::Pedit,
            stage: Stage::Select,
            pts: Vec::new(),
            nums: Vec::new(),
            first: None,
            targets: Vec::new(),
            undo: Vec::new(),
        };
        let have = self.selected_handles();
        if have.is_empty() {
            self.prompt = prompt(&op);
            self.pending = Some(Pending::Edit2(op));
        } else {
            self.pedit_input(op, "");
        }
    }

    fn pedit_done(&mut self) {
        self.prompt.clear();
        self.pending = None;
        self.after_change();
    }

    fn pedit_set(&mut self, op: &mut Op, h: Handle, new: Entity) {
        if let Some(old) = self.flat_entity_of(h) {
            op.undo.push((h, old));
        }
        if let Some(doc) = self.session.document_mut() {
            replace_geometry(doc, h, new);
        }
    }

    pub(crate) fn pedit_input(&mut self, mut op: Op, text: &str) {
        let up = text.trim().to_uppercase();
        match op.stage {
            Stage::Select if op.first.is_some() => {
                // Choosing objects to join onto the first polyline.
                if !text.is_empty() {
                    self.log
                        .push("Click objects, or press Enter to join.".to_string());
                } else {
                    let base = op.first.take();
                    self.pedit_join(&mut op, base);
                    op.stage = Stage::PeditOpt;
                }
            }
            Stage::Select => {
                if up == "M" || up == "MULTIPLE" {
                    self.log.push("Select objects:".to_string());
                } else if !text.is_empty() {
                    self.log
                        .push("Click an object, or press Enter.".to_string());
                } else {
                    let hs = self.selected_handles();
                    if hs.is_empty() {
                        return self.pedit_done();
                    }
                    let kinds: Vec<Option<Entity>> =
                        hs.iter().map(|h| self.flat_entity_of(*h)).collect();
                    let all_poly = kinds.iter().all(|e| matches!(e, Some(Entity::Polyline(_))));
                    let convertible = kinds.iter().all(|e| {
                        matches!(
                            e,
                            Some(Entity::Polyline(_) | Entity::Line(_) | Entity::Arc { .. })
                        )
                    });
                    if !convertible {
                        self.log.push("Select a polyline, line or arc.".to_string());
                        self.set_selected(Vec::new());
                    } else {
                        op.targets = hs;
                        op.stage = if all_poly {
                            Stage::PeditOpt
                        } else {
                            Stage::PeditConvert
                        };
                    }
                }
            }
            Stage::PeditConvert => {
                if up.is_empty() || up == "Y" || up == "YES" {
                    let targets = op.targets.clone();
                    for h in targets {
                        if let Some(p) = self.flat_entity_of(h).as_ref().and_then(to_polyline) {
                            self.pedit_set(&mut op, h, Entity::Polyline(p));
                        }
                    }
                    op.stage = Stage::PeditOpt;
                } else if up == "N" || up == "NO" {
                    return self.pedit_done();
                } else {
                    self.log.push("Enter Y or N.".to_string());
                }
            }
            Stage::PeditOpt => match up.as_str() {
                "" | "X" | "EXIT" => return self.pedit_done(),
                "C" | "CLOSE" | "O" | "OPEN" => {
                    let close = up.starts_with('C');
                    let targets = op.targets.clone();
                    for h in targets {
                        if let Some(Entity::Polyline(mut p)) = self.flat_entity_of(h) {
                            if p.closed != close {
                                p.closed = close;
                                self.pedit_set(&mut op, h, Entity::Polyline(p));
                            }
                        }
                    }
                }
                "R" | "REVERSE" => {
                    let targets = op.targets.clone();
                    for h in targets {
                        if let Some(Entity::Polyline(p)) = self.flat_entity_of(h) {
                            self.pedit_set(&mut op, h, Entity::Polyline(reversed(&p)));
                        }
                    }
                }
                "J" | "JOIN" => {
                    self.set_selected(Vec::new());
                    op.first = op.targets.first().copied();
                    op.stage = Stage::Select;
                }
                "U" | "UNDO" => match op.undo.pop() {
                    Some((h, old)) => {
                        if let Some(doc) = self.session.document_mut() {
                            replace_geometry(doc, h, old);
                        }
                    }
                    None => self.log.push("Everything has been undone.".to_string()),
                },
                "W" | "WIDTH" | "E" | "EDIT" | "F" | "FIT" | "S" | "SPLINE" | "D" | "DECURVE"
                | "L" | "LTYPE" => self
                    .log
                    .push("That PEDIT option is not available in this edition yet.".to_string()),
                _ => self.log.push("Invalid option keyword.".to_string()),
            },
            _ => return self.pedit_done(),
        }
        // The prompt offers Open or Close by the state of the first polyline.
        let closed = op
            .targets
            .first()
            .and_then(|h| self.flat_entity_of(*h))
            .is_some_and(|e| matches!(e, Entity::Polyline(p) if p.closed));
        op.nums = vec![f64::from(u8::from(closed))];
        self.prompt = prompt(&op);
        self.pending = Some(Pending::Edit2(op));
    }

    fn pedit_join(&mut self, op: &mut Op, base: Option<Handle>) {
        let Some(base) = base else { return };
        let Some(Entity::Polyline(mut cur)) = self.flat_entity_of(base) else {
            return;
        };
        let others: Vec<Handle> = self
            .selected_handles()
            .into_iter()
            .filter(|h| *h != base)
            .collect();
        let pieces: Vec<Option<Polyline2>> = others
            .iter()
            .map(|h| self.flat_entity_of(*h).as_ref().and_then(to_polyline))
            .collect();
        let idx: Vec<usize> = (0..pieces.len()).filter(|i| pieces[*i].is_some()).collect();
        let list: Vec<Polyline2> = idx.iter().filter_map(|i| pieces[*i].clone()).collect();
        let (joined, used) = join_pieces(cur.clone(), &list);
        if used.is_empty() {
            self.log.push("0 segments added to polyline".to_string());
        } else {
            cur = joined;
            for u in &used {
                let h = others[idx[*u]];
                if let Some(doc) = self.session.document_mut() {
                    let mut txn = mcad_db::txn::Transaction::new();
                    if txn.erase(&mut doc.db, h).is_ok() {
                        txn.commit(&mut doc.history);
                        doc.record_db_change();
                    }
                }
            }
            if let Some(doc) = self.session.document_mut() {
                replace_geometry(doc, base, Entity::Polyline(cur));
            }
            op.undo.clear();
            self.log
                .push(format!("{} segments added to polyline", used.len()));
        }
        self.set_selected(vec![base]);
        op.targets = vec![base];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f64, y: f64, b: f64) -> Vertex2 {
        Vertex2 {
            point: Point2::new(x, y),
            bulge: b,
        }
    }

    fn app() -> App {
        let mut a = App::new();
        a.view = crate::View {
            center: [0.0, 0.0],
            px_per_unit: 20.0,
            twist: 0.0,
        };
        a
    }

    fn pl(a: &App, h: Handle) -> Polyline2 {
        match a.flat_entity_of(h) {
            Some(Entity::Polyline(p)) => p,
            other => panic!("not a polyline: {other:?}"),
        }
    }

    #[test]
    fn reversing_flips_the_bulge_signs() {
        let p = Polyline2 {
            vertices: vec![v(0.0, 0.0, 0.5), v(1.0, 0.0, 0.0), v(2.0, 1.0, 0.0)],
            closed: false,
        };
        let r = reversed(&p);
        assert_eq!(r.vertices[0].point, Point2::new(2.0, 1.0));
        assert_eq!(r.vertices[0].bulge, 0.0);
        assert!((r.vertices[1].bulge + 0.5).abs() < 1e-12);
        assert_eq!(r.vertices[2].point, Point2::new(0.0, 0.0));
        assert_eq!(reversed(&r), p);
        let q = Polyline2 {
            vertices: vec![v(0.0, 0.0, 0.5), v(1.0, 0.0, 0.0)],
            closed: false,
        };
        assert!((reversed(&q).vertices[0].bulge + 0.5).abs() < 1e-12);
    }

    #[test]
    fn joining_chains_pieces_in_either_direction_and_closes_a_loop() {
        let base = Polyline2 {
            vertices: vec![v(0.0, 0.0, 0.0), v(1.0, 0.0, 0.0)],
            closed: false,
        };
        let a = Polyline2 {
            vertices: vec![v(1.0, 1.0, 0.0), v(1.0, 0.0, 0.0)],
            closed: false,
        };
        let b = Polyline2 {
            vertices: vec![v(1.0, 1.0, 0.0), v(0.0, 0.0, 0.0)],
            closed: false,
        };
        let (j, used) = join_pieces(base, &[a, b]);
        assert_eq!(used.len(), 2);
        assert!(j.closed);
        assert_eq!(j.vertices.len(), 3);
    }

    #[test]
    fn pedit_closes_converts_and_joins() {
        let mut a = app();
        a.add_line([0.0, 0.0], [4.0, 0.0]);
        a.add_line([4.0, 0.0], [4.0, 3.0]);
        let hs: Vec<Handle> = a
            .selectable_entities()
            .into_iter()
            .map(|(h, _)| h)
            .collect();
        a.set_selected(vec![hs[0]]);
        a.submit("PEDIT");
        assert!(a.prompt.contains("turn it into one"), "{}", a.prompt);
        a.submit("Y");
        assert!(a.prompt.contains("Close"), "{}", a.prompt);
        a.submit("J");
        a.set_selected(vec![hs[1]]);
        a.submit("");
        assert_eq!(pl(&a, hs[0]).vertices.len(), 3);
        a.submit("C");
        assert!(pl(&a, hs[0]).closed);
        assert!(a.prompt.contains("Open"), "{}", a.prompt);
        a.submit("O");
        assert!(!pl(&a, hs[0]).closed);
        a.submit("R");
        assert_eq!(pl(&a, hs[0]).vertices[0].point, Point2::new(4.0, 3.0));
        a.submit("U");
        assert_eq!(pl(&a, hs[0]).vertices[0].point, Point2::new(0.0, 0.0));
        a.submit("");
        assert!(a.pending.is_none());
    }
}
