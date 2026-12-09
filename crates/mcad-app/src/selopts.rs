//! Selection options: Previous, Last and ALL typed at any "Select objects" prompt, SELECTSIMILAR,
//! and a command-line QSELECT (object type, then layer).
//!
//! Not done: Fence, WPolygon and CPolygon at a selection prompt, Remove and Add modes, QSELECT's
//! property and value filters (colour, linetype, and so on), and picking by selection cycling.

use super::{App, Pending, edit2, modify};
use mcad_db::{Entity, Handle};

/// The name a person uses for an entity's type.
pub(crate) fn kind_name(e: &Entity) -> String {
    match e {
        Entity::Line(_) | Entity::Line3 { .. } => "LINE".to_string(),
        Entity::Circle(_) => "CIRCLE".to_string(),
        Entity::Arc { .. } => "ARC".to_string(),
        Entity::Text { .. } => "TEXT".to_string(),
        Entity::Polyline(_) => "POLYLINE".to_string(),
        Entity::Ellipse(_) => "ELLIPSE".to_string(),
        Entity::Spline(_) => "SPLINE".to_string(),
        Entity::Point(_) | Entity::Point3(_) => "POINT".to_string(),
        Entity::Ray { .. } => "RAY".to_string(),
        Entity::Xline { .. } => "XLINE".to_string(),
        other => format!("{other:?}")
            .split(['(', ' ', '{'])
            .next()
            .unwrap_or("OBJECT")
            .to_uppercase(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    Type,
    Layer,
}

/// A running QSELECT.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Op {
    pub stage: Stage,
    pub kind: String,
}

impl App {
    /// True while a command is collecting objects.
    fn collecting_objects(&self) -> bool {
        match &self.pending {
            Some(Pending::Erase | Pending::Clip(_)) => true,
            Some(Pending::Modify(op)) => op.stage == modify::Stage::Select,
            Some(Pending::Edit2(op)) => op.stage == edit2::Stage::Select,
            _ => false,
        }
    }

    /// Handles P, L and ALL typed while objects are being collected. True if it took the word.
    pub(crate) fn select_option(&mut self, up: &str) -> bool {
        if !self.collecting_objects() {
            return false;
        }
        let found: Vec<Handle> = match up {
            "P" | "PREVIOUS" => {
                let alive: Vec<Handle> = self
                    .entities()
                    .into_iter()
                    .map(|(h, _)| h)
                    .filter(|h| self.prev_selection.contains(h))
                    .collect();
                if alive.is_empty() {
                    self.log.push("No previous selection.".to_string());
                    return true;
                }
                alive
            }
            "L" | "LAST" => match self.selectable_entities().into_iter().map(|(h, _)| h).max() {
                Some(h) => vec![h],
                None => {
                    self.log.push("Nothing to select.".to_string());
                    return true;
                }
            },
            "ALL" => self
                .selectable_entities()
                .into_iter()
                .map(|(h, _)| h)
                .collect(),
            _ => return false,
        };
        let mut set = self.selected_handles();
        for h in &found {
            if !set.contains(h) {
                set.push(*h);
            }
        }
        self.log.push(format!("{} found", found.len()));
        self.set_selected(set);
        true
    }

    /// SELECTSIMILAR: selects every object of the same type and layer as one already selected.
    pub(crate) fn select_similar(&mut self) {
        let have = self.selected_handles();
        if have.is_empty() {
            self.log
                .push("Select an object first, then run SELECTSIMILAR.".to_string());
            return;
        }
        let keys: Vec<(String, String)> = have
            .iter()
            .filter_map(|h| {
                Some((
                    kind_name(&self.entity_of(*h)?),
                    self.props_of_handle(*h)?.layer,
                ))
            })
            .collect();
        let set: Vec<Handle> = self
            .selectable_entities()
            .into_iter()
            .filter(|(h, e)| {
                self.props_of_handle(*h)
                    .is_some_and(|p| keys.contains(&(kind_name(e), p.layer)))
            })
            .map(|(h, _)| h)
            .collect();
        self.log.push(format!("{} found", set.len()));
        self.set_selected(set);
    }

    pub(crate) fn start_qselect(&mut self) {
        let op = Op {
            stage: Stage::Type,
            kind: String::new(),
        };
        self.prompt = qprompt(&op);
        self.pending = Some(Pending::Qsel(op));
    }

    pub(crate) fn qselect_input(&mut self, mut op: Op, text: &str) {
        let up = text.trim().to_uppercase();
        match op.stage {
            Stage::Type => {
                let known = [
                    "LINE", "CIRCLE", "ARC", "POLYLINE", "TEXT", "POINT", "ELLIPSE", "SPLINE",
                ];
                let pick = if up.is_empty() || up == "ALL" || up == "A" {
                    Some(String::new())
                } else {
                    known
                        .iter()
                        .find(|k| k.starts_with(&up))
                        .map(|k| (*k).to_string())
                };
                match pick {
                    Some(k) => {
                        op.kind = k;
                        op.stage = Stage::Layer;
                    }
                    None => self.log.push("Unknown object type.".to_string()),
                }
            }
            Stage::Layer => {
                let layer = text.trim();
                let set: Vec<Handle> = self
                    .selectable_entities()
                    .into_iter()
                    .filter(|(h, e)| {
                        (op.kind.is_empty() || kind_name(e) == op.kind)
                            && (layer.is_empty()
                                || layer.eq_ignore_ascii_case("ALL")
                                || self
                                    .props_of_handle(*h)
                                    .is_some_and(|p| p.layer.eq_ignore_ascii_case(layer)))
                    })
                    .map(|(h, _)| h)
                    .collect();
                self.log.push(format!("{} found", set.len()));
                self.set_selected(set);
                self.prompt.clear();
                return;
            }
        }
        self.prompt = qprompt(&op);
        self.pending = Some(Pending::Qsel(op));
    }
}

fn qprompt(op: &Op) -> String {
    match op.stage {
        Stage::Type => {
            "Enter object type [All/Line/Circle/Arc/Polyline/Text/Point/Ellipse/Spline] <All>:"
                .to_string()
        }
        Stage::Layer => "Enter layer name <all>:".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcad_geom::{Circle2, LineSeg, Point2};

    fn line(x: f64) -> Entity {
        Entity::Line(LineSeg {
            a: Point2::new(x, 0.0),
            b: Point2::new(x, 1.0),
        })
    }

    fn app() -> App {
        let mut a = App::new();
        a.add_entity(line(0.0));
        a.add_entity(line(5.0));
        a.add_entity(Entity::Circle(Circle2 {
            center: Point2::new(9.0, 9.0),
            radius: 1.0,
        }));
        a
    }

    #[test]
    fn all_last_and_previous_work_at_a_select_prompt() {
        let mut a = app();
        a.submit("ERASE");
        a.submit("L");
        assert_eq!(a.selected_handles().len(), 1);
        a.submit("");
        assert_eq!(a.entities().len(), 2);
        a.submit("MOVE");
        a.submit("ALL");
        assert_eq!(a.selected_handles().len(), 2, "{:?}", a.log);
        a.submit("");
        a.submit("0,0");
        a.submit("1,0");
        a.submit("MOVE");
        a.submit("P");
        assert_eq!(a.selected_handles().len(), 2, "{:?}", a.log);
    }

    #[test]
    fn selectsimilar_and_qselect_pick_by_type_and_layer() {
        let mut a = app();
        let first = a.entities().first().map(|(h, _)| *h);
        a.set_selected(first.into_iter().collect());
        a.submit("SELECTSIMILAR");
        assert_eq!(a.selected_handles().len(), 2);
        a.set_selected(Vec::new());
        a.submit("QSELECT");
        a.submit("CIRCLE");
        a.submit("");
        assert_eq!(a.selected_handles().len(), 1, "{:?}", a.log);
    }
}
