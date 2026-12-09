//! Layers and object properties: layer state (on, frozen, locked, linetype, lineweight), the
//! Layer Properties Manager and Properties palette back end, the layer commands (LAYMCUR, LAYMCH,
//! LAYERP, LAYISO, LAYUNISO, LAYOFF, LAYON, LAYFRZ, LAYTHW, LAYLCK, LAYULK, LAYDEL), MATCHPROP,
//! and how an object's colour, linetype and lineweight are read and drawn.
//!
//! An object keeps its own colour (group 62), linetype (6) and lineweight (370) in its extra group
//! codes, so they round-trip through DXF. A layer's colour lives in the layer record, negative when
//! the layer is off, as in DXF. A layer's frozen and locked state, linetype and lineweight are kept
//! by the application only for now: they are not saved in the file and UNDO does not revert them.

use std::collections::{BTreeMap, HashSet};

use egui::{Color32, Shape, Stroke};
use mcad_cmd::Document;
use mcad_db::txn::Transaction;
use mcad_db::{Entity, Handle, ObjectKind, RawValue, TableKind};
use mcad_ui::layers_ui::{
    self as lu, BYBLOCK_COLOR, BYLAYER_COLOR, BYLAYER_WEIGHT, DEFAULT_WEIGHT, LayerChange,
    LayerRow, SelInfo, UiEdit,
};

use super::{App, Pending, pick};

/// Application-side layer settings that the layer record does not hold.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LayerExtra {
    pub frozen: bool,
    pub locked: bool,
    pub linetype: String,
    pub lineweight: i16,
}

impl Default for LayerExtra {
    fn default() -> Self {
        Self {
            frozen: false,
            locked: false,
            linetype: "Continuous".to_string(),
            lineweight: DEFAULT_WEIGHT,
        }
    }
}

/// Layer state kept by the application.
#[derive(Debug, Default)]
pub(crate) struct LayerState {
    extra: BTreeMap<String, LayerExtra>,
    /// The layer that was current before the last change, for LAYERP.
    prev: Option<String>,
    /// Layers LAYISO switched off, for LAYUNISO.
    isolated: Vec<String>,
    /// Entities already seen, so only new ones get the current colour, linetype and lineweight.
    seen: HashSet<Handle>,
}

impl LayerState {
    /// Forgets everything, for a new or opened drawing.
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }
}

/// What a layer command does to the layers of the chosen objects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LayerOp {
    MakeCurrent,
    Off,
    Freeze,
    Lock,
    Isolate,
    Delete,
    /// LAYMCH, first step: choose the objects to move.
    MatchSelect,
    /// LAYMCH, second step: choose an object on the destination layer.
    MatchDest,
}

impl LayerOp {
    fn prompt(self) -> &'static str {
        match self {
            Self::MakeCurrent => "Select object whose layer will become current:",
            Self::Off => "Select an object on the layer to be turned off:",
            Self::Freeze => "Select an object on the layer to be frozen:",
            Self::Lock => "Select an object on the layer to be locked:",
            Self::Isolate => "Select an object on the layer to be isolated:",
            Self::Delete => "Select an object on the layer to be deleted:",
            Self::MatchSelect => "Select objects to be changed:",
            Self::MatchDest => "Select object on destination layer:",
        }
    }
}

/// MATCHPROP: pick the source, then the objects to change.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum MatchStage {
    Source,
    Dest(Handle),
}

/// An object's own colour, linetype and lineweight, and its layer.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct EntityProps {
    pub layer: String,
    pub color: i16,
    pub linetype: String,
    pub lineweight: i16,
}

fn int_of(extra: &[(i32, RawValue)], code: i32) -> Option<i64> {
    extra.iter().find_map(|(c, v)| match v {
        RawValue::Int(n) if *c == code => Some(*n),
        _ => None,
    })
}

fn str_of(extra: &[(i32, RawValue)], code: i32) -> Option<String> {
    extra.iter().find_map(|(c, v)| match v {
        RawValue::Str(s) if *c == code => Some(s.clone()),
        _ => None,
    })
}

fn set_extra(extra: &mut Vec<(i32, RawValue)>, code: i32, value: Option<RawValue>) {
    extra.retain(|(c, _)| *c != code);
    if let Some(v) = value {
        extra.push((code, v));
    }
}

/// The colour, linetype and lineweight an object asks for, from its group codes.
pub(crate) fn props_of(layer: &str, extra: &[(i32, RawValue)]) -> EntityProps {
    let color = int_of(extra, 62)
        .and_then(|n| i16::try_from(n).ok())
        .unwrap_or(BYLAYER_COLOR);
    let linetype = match str_of(extra, 6) {
        Some(s) if s.eq_ignore_ascii_case("BYBLOCK") => "ByBlock".to_string(),
        Some(s) if s.eq_ignore_ascii_case("BYLAYER") => "ByLayer".to_string(),
        Some(s) => canonical_linetype(&s),
        None => "ByLayer".to_string(),
    };
    let lineweight = int_of(extra, 370)
        .and_then(|n| i16::try_from(n).ok())
        .unwrap_or(BYLAYER_WEIGHT);
    EntityProps {
        layer: layer.to_string(),
        color,
        linetype,
        lineweight,
    }
}

fn canonical_linetype(name: &str) -> String {
    lu::LINETYPES
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map_or_else(|| name.to_string(), |(n, _)| (*n).to_string())
}

fn with_color(extra: &mut Vec<(i32, RawValue)>, c: i16) {
    set_extra(
        extra,
        62,
        (c != BYLAYER_COLOR).then_some(RawValue::Int(i64::from(c))),
    );
}

fn with_linetype(extra: &mut Vec<(i32, RawValue)>, name: &str) {
    let v = if name.eq_ignore_ascii_case("ByLayer") {
        None
    } else if name.eq_ignore_ascii_case("ByBlock") {
        Some(RawValue::Str("BYBLOCK".to_string()))
    } else {
        Some(RawValue::Str(name.to_string()))
    };
    set_extra(extra, 6, v);
}

fn with_lineweight(extra: &mut Vec<(i32, RawValue)>, w: i16) {
    set_extra(
        extra,
        370,
        (w != BYLAYER_WEIGHT).then_some(RawValue::Int(i64::from(w))),
    );
}

/// Dashes along a polyline: `pattern` is dash and gap lengths in units of `unit` pixels (a
/// positive number is a dash, a negative one a gap, zero a dot). An empty pattern is a solid line.
pub(crate) fn pattern_shapes(
    points: &[egui::Pos2],
    stroke: Stroke,
    pattern: &[f32],
    unit: f32,
) -> Vec<Shape> {
    let mut out = Vec::new();
    if pattern.is_empty() || unit <= 0.0 {
        out.push(Shape::line(points.to_vec(), stroke));
        return out;
    }
    let mut idx = 0_usize;
    let mut left = pattern.first().copied().unwrap_or(1.0).abs() * unit;
    let mut pen_down = pattern.first().copied().unwrap_or(1.0) >= 0.0;
    let dot = |l: f32| if l == 0.0 { 1.0 } else { l };
    left = dot(left);
    let mut run: Vec<egui::Pos2> = Vec::new();
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = a.distance(b);
        if len <= 0.0 {
            continue;
        }
        let dir = (b - a) / len;
        let mut at = 0.0_f32;
        if pen_down && run.is_empty() {
            run.push(a);
        }
        while at < len {
            let step = left.min(len - at);
            at += step;
            left -= step;
            let here = a + dir * at;
            if pen_down {
                run.push(here);
            }
            if left <= 1e-4 {
                if pen_down && run.len() >= 2 {
                    out.push(Shape::line(std::mem::take(&mut run), stroke));
                } else {
                    run.clear();
                }
                idx = (idx + 1) % pattern.len();
                let next = pattern.get(idx).copied().unwrap_or(1.0);
                pen_down = next >= 0.0;
                left = dot(next.abs() * unit);
                if pen_down {
                    run.push(here);
                }
            }
        }
    }
    if pen_down && run.len() >= 2 {
        out.push(Shape::line(run, stroke));
    }
    out
}

/// Pixels per pattern unit. Dashes keep their screen size when the view zooms.
const DASH_UNIT: f32 = 1.2;

impl App {
    // ---- reading layers ----------------------------------------------------------------------

    /// The layer records of the drawing as `(handle, name, signed colour)`.
    fn layer_records(&self) -> Vec<(Handle, String, i16)> {
        self.document()
            .map(|d| {
                d.db.objects()
                    .filter_map(|o| match &o.kind {
                        ObjectKind::TableRecord {
                            table: TableKind::Layer,
                            name,
                            color,
                        } => Some((o.handle, name.clone(), *color)),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn layer_color(&self, name: &str) -> i16 {
        self.layer_records()
            .into_iter()
            .find(|(_, n, _)| n.eq_ignore_ascii_case(name))
            .map_or(7, |(_, _, c)| if c == 0 { 7 } else { c.abs() })
    }

    fn layer_on(&self, name: &str) -> bool {
        self.layer_records()
            .into_iter()
            .find(|(_, n, _)| n.eq_ignore_ascii_case(name))
            .is_none_or(|(_, _, c)| c >= 0)
    }

    fn layer_extra(&self, name: &str) -> LayerExtra {
        self.lay
            .extra
            .get(&name.to_ascii_uppercase())
            .cloned()
            .unwrap_or_default()
    }

    /// Whether objects on the layer are drawn and can be snapped to: on and not frozen.
    pub(crate) fn layer_visible(&self, name: &str) -> bool {
        self.layer_on(name) && !self.layer_extra(name).frozen
    }

    /// Whether the layer is locked, so its objects cannot be selected or changed.
    pub(crate) fn layer_locked(&self, name: &str) -> bool {
        self.layer_extra(name).locked
    }

    /// Every layer name, in the order shown: "0" first, then the others as the file lists them.
    pub(super) fn layer_names(&self) -> Vec<String> {
        let mut names: Vec<String> = vec!["0".to_string()];
        let mut add = |n: &str| {
            if !names.iter().any(|x| x.eq_ignore_ascii_case(n)) {
                names.push(n.to_string());
            }
        };
        for (_, n, _) in self.layer_records() {
            add(&n);
        }
        if let Some(d) = self.document() {
            add(&d.current_layer);
            for o in d.db.objects() {
                if let ObjectKind::Entity { layer, .. } = &o.kind {
                    add(layer);
                }
            }
        }
        names
    }

    fn layer_rows(&self) -> Vec<LayerRow> {
        let used: HashSet<String> = self
            .document()
            .map(|d| {
                d.db.objects()
                    .filter_map(|o| match &o.kind {
                        ObjectKind::Entity { layer, .. } => Some(layer.to_ascii_uppercase()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.layer_names()
            .into_iter()
            .map(|name| {
                let x = self.layer_extra(&name);
                LayerRow {
                    color: self.layer_color(&name),
                    on: self.layer_on(&name),
                    in_use: used.contains(&name.to_ascii_uppercase()),
                    linetype: x.linetype,
                    lineweight: x.lineweight,
                    frozen: x.frozen,
                    locked: x.locked,
                    name,
                }
            })
            .collect()
    }

    /// The layer, colour, linetype and lineweight an entity asks for.
    pub(crate) fn props_of_handle(&self, h: Handle) -> Option<EntityProps> {
        match &self.document()?.db.get(h)?.kind {
            ObjectKind::Entity { layer, extra, .. } => Some(props_of(layer, extra)),
            _ => None,
        }
    }

    // ---- drawing -----------------------------------------------------------------------------

    /// The screen colour, pen width and dash pattern of an entity, after resolving ByLayer and
    /// ByBlock. `fallback` is the colour used for white, which is the foreground.
    pub(crate) fn entity_style(
        &self,
        layer: &str,
        extra: &[(i32, RawValue)],
        fallback: Color32,
    ) -> (Color32, f32, &'static [f32]) {
        let p = props_of(layer, extra);
        let lx = self.layer_extra(layer);
        let color_index = match p.color {
            BYLAYER_COLOR => self.layer_color(layer),
            BYBLOCK_COLOR => 7,
            n => n,
        };
        let color = if color_index == 7 {
            fallback
        } else {
            lu::color32(color_index, fallback)
        };
        let weight = match p.lineweight {
            BYLAYER_WEIGHT => lx.lineweight,
            n => n,
        };
        let width = if self.shell.cad.lweight && weight >= 0 {
            (1.0 + f32::from(weight) / 100.0 * 2.0).max(1.0)
        } else {
            1.2
        };
        let name = match p.linetype.as_str() {
            "ByLayer" => lx.linetype,
            "ByBlock" => "Continuous".to_string(),
            other => other.to_string(),
        };
        (color, width, lu::linetype_pattern(&name))
    }

    /// Draws an entity with a dash pattern when it has one.
    pub(crate) fn draw_patterned(
        painter: &egui::Painter,
        view: &super::View,
        center: egui::Pos2,
        geometry: &Entity,
        stroke: Stroke,
        pattern: &[f32],
    ) {
        if pattern.is_empty()
            || matches!(
                geometry,
                Entity::Text { .. }
                    | Entity::Ray { .. }
                    | Entity::Xline { .. }
                    | Entity::Point(_)
                    | Entity::Point3(_)
            )
        {
            super::draw_entity(painter, view, center, geometry, stroke, false);
            return;
        }
        let pts: Vec<egui::Pos2> = pick::outline(geometry)
            .iter()
            .map(|p| super::to_screen(view, center, *p))
            .collect();
        if pts.len() >= 2 {
            painter.extend(pattern_shapes(&pts, stroke, pattern, DASH_UNIT * 3.0));
        }
    }

    // ---- editing the drawing -----------------------------------------------------------------

    /// Runs `f` on the document and records everything it changed as one undo step.
    fn edit_db(&mut self, f: impl FnOnce(&mut Document) -> bool) {
        let Some(doc) = self.session.document_mut() else {
            return;
        };
        let before = doc.history.undo_depth();
        let changed = f(doc);
        let depth = doc.history.undo_depth();
        if changed && depth > before {
            if depth > before + 1 {
                doc.history.merge_since(before);
            }
            doc.record_db_change();
        }
        self.after_change();
    }

    fn make_layer_record(doc: &mut Document, name: &str, color: i16) -> bool {
        if doc.db.table_lookup(TableKind::Layer, name).is_some() {
            return false;
        }
        let mut tx = Transaction::new();
        let kind = ObjectKind::TableRecord {
            table: TableKind::Layer,
            name: name.to_string(),
            color,
        };
        match tx.add(&mut doc.db, kind, None) {
            Ok(_) => {
                tx.commit(&mut doc.history);
                true
            }
            Err(_) => {
                tx.abort(&mut doc.db);
                false
            }
        }
    }

    /// Sets a layer's colour and on state in its record, making the record when the layer has none.
    fn set_layer_record(&mut self, name: &str, color: Option<i16>, on: Option<bool>) {
        let name = name.to_string();
        self.edit_db(|doc| {
            let mut changed = false;
            if doc.db.table_lookup(TableKind::Layer, &name).is_none() {
                changed |= Self::make_layer_record(doc, &name, 7);
            }
            let Some(h) = doc.db.table_lookup(TableKind::Layer, &name) else {
                return changed;
            };
            let Some(ObjectKind::TableRecord {
                table,
                name: rec_name,
                color: old,
            }) = doc.db.get(h).map(|r| r.kind.clone())
            else {
                return changed;
            };
            let on_now = on.unwrap_or(old >= 0);
            let mag = color.unwrap_or(if old == 0 { 7 } else { old.abs() });
            let new = if on_now { mag } else { -mag };
            if new != old {
                let mut tx = Transaction::new();
                let kind = ObjectKind::TableRecord {
                    table,
                    name: rec_name,
                    color: new,
                };
                if tx.modify(&mut doc.db, h, kind).is_ok() {
                    tx.commit(&mut doc.history);
                    changed = true;
                }
            }
            changed
        });
    }

    /// Changes group codes or the layer of entities, as one undo step.
    fn change_entities(
        &mut self,
        handles: &[Handle],
        f: impl Fn(&mut String, &mut Vec<(i32, RawValue)>),
    ) {
        let handles = handles.to_vec();
        self.edit_db(|doc| {
            let mut changed = false;
            for h in handles {
                let Some(ObjectKind::Entity {
                    geometry,
                    mut layer,
                    mut extra,
                }) = doc.db.get(h).map(|r| r.kind.clone())
                else {
                    continue;
                };
                let (l0, e0) = (layer.clone(), extra.clone());
                f(&mut layer, &mut extra);
                if layer == l0 && extra == e0 {
                    continue;
                }
                let mut tx = Transaction::new();
                let kind = ObjectKind::Entity {
                    geometry,
                    layer,
                    extra,
                };
                if tx.modify(&mut doc.db, h, kind).is_ok() {
                    tx.commit(&mut doc.history);
                    changed = true;
                }
            }
            changed
        });
    }

    fn set_current_layer_named(&mut self, name: &str) {
        let name = name.to_string();
        let mut previous = None;
        if let Some(doc) = self.session.document_mut() {
            if doc.current_layer != name {
                previous = Some(std::mem::replace(&mut doc.current_layer, name));
            }
        }
        if previous.is_some() {
            self.lay.prev = previous;
        }
    }

    fn new_layer_name(&self) -> String {
        let names = self.layer_names();
        (1..)
            .map(|i| format!("Layer{i}"))
            .find(|n| !names.iter().any(|x| x.eq_ignore_ascii_case(n)))
            .unwrap_or_else(|| "Layer1".to_string())
    }

    fn rename_layer(&mut self, old: &str, new: &str) {
        if old == "0" {
            self.log.push("Layer 0 cannot be renamed.".to_string());
            return;
        }
        if self
            .layer_names()
            .iter()
            .any(|n| n.eq_ignore_ascii_case(new) && !n.eq_ignore_ascii_case(old))
        {
            self.log.push(format!("Layer {new} already exists."));
            return;
        }
        let (old_s, new_s) = (old.to_string(), new.to_string());
        self.edit_db(|doc| {
            let mut changed = false;
            if let Some(h) = doc.db.table_lookup(TableKind::Layer, &old_s) {
                if let Some(ObjectKind::TableRecord { table, color, .. }) =
                    doc.db.get(h).map(|r| r.kind.clone())
                {
                    let mut tx = Transaction::new();
                    let kind = ObjectKind::TableRecord {
                        table,
                        name: new_s.clone(),
                        color,
                    };
                    if tx.modify(&mut doc.db, h, kind).is_ok() {
                        tx.commit(&mut doc.history);
                        changed = true;
                    }
                }
            }
            let ents: Vec<Handle> = doc
                .db
                .objects()
                .filter_map(|o| match &o.kind {
                    ObjectKind::Entity { layer, .. } if layer.eq_ignore_ascii_case(&old_s) => {
                        Some(o.handle)
                    }
                    _ => None,
                })
                .collect();
            for h in ents {
                if let Some(ObjectKind::Entity {
                    geometry, extra, ..
                }) = doc.db.get(h).map(|r| r.kind.clone())
                {
                    let mut tx = Transaction::new();
                    let kind = ObjectKind::Entity {
                        geometry,
                        layer: new_s.clone(),
                        extra,
                    };
                    if tx.modify(&mut doc.db, h, kind).is_ok() {
                        tx.commit(&mut doc.history);
                        changed = true;
                    }
                }
            }
            if doc.current_layer.eq_ignore_ascii_case(&old_s) {
                doc.current_layer = new_s.clone();
            }
            changed
        });
        if let Some(x) = self.lay.extra.remove(&old.to_ascii_uppercase()) {
            self.lay.extra.insert(new.to_ascii_uppercase(), x);
        }
    }

    pub(super) fn delete_layer(&mut self, name: &str) {
        if name == "0" {
            self.log.push("Layer 0 cannot be deleted.".to_string());
            return;
        }
        let current = self.document().map(|d| d.current_layer.clone());
        if current.is_some_and(|c| c.eq_ignore_ascii_case(name)) {
            self.log.push(format!(
                "Layer {name} is the current layer and cannot be deleted."
            ));
            return;
        }
        let used = self.document().is_some_and(|d| {
            d.db.objects().any(|o| {
                matches!(&o.kind, ObjectKind::Entity { layer, .. } if layer.eq_ignore_ascii_case(name))
            })
        });
        if used {
            self.log.push(format!(
                "Layer {name} has objects on it and cannot be deleted."
            ));
            return;
        }
        let n = name.to_string();
        self.edit_db(|doc| {
            let Some(h) = doc.db.table_lookup(TableKind::Layer, &n) else {
                return false;
            };
            let mut tx = Transaction::new();
            let ok = tx.erase(&mut doc.db, h).is_ok();
            tx.commit(&mut doc.history);
            ok
        });
        self.lay.extra.remove(&name.to_ascii_uppercase());
    }

    // ---- selection ---------------------------------------------------------------------------

    /// Layers of the selected objects, without repeats.
    fn selected_layers(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for h in self.selected_handles() {
            if let Some(p) = self.props_of_handle(h) {
                if !out.iter().any(|n| n.eq_ignore_ascii_case(&p.layer)) {
                    out.push(p.layer);
                }
            }
        }
        out
    }

    /// The nearest entity to a point on a layer that is shown. With `unlocked` the layer must not
    /// be locked either, as for something to be changed.
    pub(crate) fn pick_entity(&self, p: [f64; 2], tol: f64, unlocked: bool) -> Option<Handle> {
        let doc = self.document()?;
        doc.db
            .objects()
            .filter_map(|o| match &o.kind {
                ObjectKind::Entity {
                    geometry,
                    layer,
                    extra,
                } if self.layer_visible(layer) && !(unlocked && self.layer_locked(layer)) => {
                    let flat = crate::view3::plan_standin(geometry, extra);
                    pick::distance(flat.as_ref().unwrap_or(geometry), p)
                        .filter(|d| *d <= tol)
                        .map(|d| (d, o.handle))
                }
                _ => None,
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, h)| h)
    }

    // ---- the windows -------------------------------------------------------------------------

    /// Fills the data the layer and property windows show. Called once per frame.
    pub(crate) fn sync_props_ui(&mut self) {
        let rows = self.layer_rows();
        let current = self
            .document()
            .map_or_else(|| "0".to_string(), |d| d.current_layer.clone());
        let sel = self.sel_info();
        self.shell.cad.layer_names = rows.iter().map(|r| r.name.clone()).collect();
        let p = &mut self.shell.cad.props;
        p.layers = rows;
        p.current_layer = current;
        p.sel = sel;
    }

    fn sel_info(&self) -> Option<SelInfo> {
        let handles = self.selected_handles();
        let props: Vec<(Handle, EntityProps)> = handles
            .iter()
            .filter_map(|h| self.props_of_handle(*h).map(|p| (*h, p)))
            .collect();
        let first = props.first()?;
        let same =
            |f: &dyn Fn(&EntityProps) -> String| props.iter().all(|(_, p)| f(p) == f(&first.1));
        let title = if props.len() == 1 {
            self.entity_of(first.0)
                .map_or("Object".to_string(), |e| kind_name(&e).to_string())
        } else {
            format!("All ({})", props.len())
        };
        let geometry = if props.len() == 1 {
            self.entity_of(first.0)
                .map(|e| geometry_rows(&e))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        Some(SelInfo {
            count: props.len(),
            title,
            color: same(&|p| p.color.to_string()).then_some(first.1.color),
            layer: same(&|p| p.layer.to_ascii_uppercase()).then(|| first.1.layer.clone()),
            linetype: same(&|p| p.linetype.to_ascii_uppercase()).then(|| first.1.linetype.clone()),
            lineweight: same(&|p| p.lineweight.to_string()).then_some(first.1.lineweight),
            geometry,
        })
    }

    /// Applies what the user changed in the layer and property windows.
    pub(crate) fn apply_ui_edits(&mut self) {
        let edits = self.shell.cad.props.take_edits();
        for e in edits {
            match e {
                UiEdit::Layer(name, change) => self.apply_layer_change(&name, change),
                UiEdit::NewLayer => {
                    let n = self.new_layer_name();
                    self.edit_db(|doc| Self::make_layer_record(doc, &n, 7));
                    self.shell.cad.props.highlighted = Some(n);
                }
                UiEdit::DeleteLayer(n) => self.delete_layer(&n),
                UiEdit::SetCurrent(n) => {
                    self.set_current_layer_named(&n);
                    self.log.push(format!("Current layer is now {n}."));
                }
                UiEdit::SetColor(c) => {
                    let sel = self.editable_selection();
                    if sel.is_empty() {
                        self.shell.cad.props.current.color = c;
                    } else {
                        self.change_entities(&sel, |_, x| with_color(x, c));
                    }
                }
                UiEdit::SetLinetype(n) => {
                    let sel = self.editable_selection();
                    if sel.is_empty() {
                        self.shell.cad.props.current.linetype = n;
                    } else {
                        self.change_entities(&sel, |_, x| with_linetype(x, &n));
                    }
                }
                UiEdit::SetLineweight(w) => {
                    let sel = self.editable_selection();
                    if sel.is_empty() {
                        self.shell.cad.props.current.lineweight = w;
                    } else {
                        self.change_entities(&sel, |_, x| with_lineweight(x, w));
                    }
                }
                UiEdit::SetLayer(n) => {
                    let sel = self.editable_selection();
                    self.change_entities(&sel, |l, _| *l = n.clone());
                }
            }
        }
    }

    fn editable_selection(&self) -> Vec<Handle> {
        self.selected_handles()
            .into_iter()
            .filter(|h| {
                self.props_of_handle(*h)
                    .is_some_and(|p| !self.layer_locked(&p.layer))
            })
            .collect()
    }

    fn apply_layer_change(&mut self, name: &str, change: LayerChange) {
        let key = name.to_ascii_uppercase();
        match change {
            LayerChange::On(on) => self.set_layer_record(name, None, Some(on)),
            LayerChange::Color(c) => self.set_layer_record(name, Some(c), None),
            LayerChange::Frozen(f) => self.lay.extra.entry(key).or_default().frozen = f,
            LayerChange::Locked(l) => self.lay.extra.entry(key).or_default().locked = l,
            LayerChange::Linetype(t) => self.lay.extra.entry(key).or_default().linetype = t,
            LayerChange::Lineweight(w) => self.lay.extra.entry(key).or_default().lineweight = w,
            LayerChange::Rename(new) => {
                self.rename_layer(name, &new);
                if self.shell.cad.props.highlighted.as_deref() == Some(name) {
                    self.shell.cad.props.highlighted = Some(new);
                }
            }
        }
    }

    /// Gives entities added since the last call the current colour, linetype and lineweight, when
    /// those are not ByLayer. The change joins the step that added them.
    pub(crate) fn stamp_new_entities(&mut self) {
        let cur = self.shell.cad.props.current.clone();
        let Some(doc) = self.session.document() else {
            return;
        };
        let new: Vec<Handle> = doc
            .db
            .objects()
            .filter(|o| {
                matches!(o.kind, ObjectKind::Entity { .. }) && !self.lay.seen.contains(&o.handle)
            })
            .map(|o| o.handle)
            .collect();
        if new.is_empty() {
            return;
        }
        self.lay.seen.extend(new.iter().copied());
        let default = lu::Current::default();
        if cur == default {
            return;
        }
        let Some(doc) = self.session.document_mut() else {
            return;
        };
        let before = doc.history.undo_depth();
        for h in new {
            let Some(ObjectKind::Entity {
                geometry,
                layer,
                mut extra,
            }) = doc.db.get(h).map(|r| r.kind.clone())
            else {
                continue;
            };
            let own = props_of(&layer, &extra);
            if own.color == BYLAYER_COLOR {
                with_color(&mut extra, cur.color);
            }
            if own.linetype == "ByLayer" {
                with_linetype(&mut extra, &cur.linetype);
            }
            if own.lineweight == BYLAYER_WEIGHT {
                with_lineweight(&mut extra, cur.lineweight);
            }
            let mut tx = Transaction::new();
            let kind = ObjectKind::Entity {
                geometry,
                layer,
                extra,
            };
            if tx.modify(&mut doc.db, h, kind).is_ok() {
                tx.commit(&mut doc.history);
            }
        }
        let depth = doc.history.undo_depth();
        if depth > before {
            // Join the stamps to the step that added the entities.
            doc.history.merge_since(before.saturating_sub(1));
        }
    }

    // ---- commands ----------------------------------------------------------------------------

    /// Runs the layer and property commands the application owns. Returns true for one of them.
    pub(crate) fn run_layer_command(&mut self, name: &str) -> bool {
        match name {
            "LAYER" | "LAYERCLOSE" => {
                let open = name == "LAYER" && !self.shell.cad.props.show_manager;
                self.shell.cad.props.show_manager = open;
            }
            "PROPERTIES" => self.shell.cad.props.show_props = true,
            "PROPERTIESCLOSE" => self.shell.cad.props.show_props = false,
            "COLOR" | "COLOUR" => {
                self.shell.cad.props.color_dialog = Some(lu::ColorTarget::Object);
            }
            "LAYERP" => match self.lay.prev.clone() {
                Some(p) => {
                    self.set_current_layer_named(&p);
                    self.log.push(format!("Restored previous layer: {p}"));
                }
                None => self.log.push("No previous layer to restore.".to_string()),
            },
            "LAYMCUR" => self.start_layer_op(LayerOp::MakeCurrent),
            "LAYOFF" => self.start_layer_op(LayerOp::Off),
            "LAYFRZ" => self.start_layer_op(LayerOp::Freeze),
            "LAYLCK" => self.start_layer_op(LayerOp::Lock),
            "LAYISO" => self.start_layer_op(LayerOp::Isolate),
            "LAYDEL" => self.start_layer_op(LayerOp::Delete),
            "LAYMCH" => {
                if self.selected_handles().is_empty() {
                    self.prompt = LayerOp::MatchSelect.prompt().to_string();
                    self.pending = Some(Pending::Layer(LayerOp::MatchSelect));
                } else {
                    self.prompt = LayerOp::MatchDest.prompt().to_string();
                    self.pending = Some(Pending::Layer(LayerOp::MatchDest));
                }
            }
            "LAYON" => self.layer_all(|l| l.0 = Some(true), "All layers are on."),
            "LAYTHW" => self.layer_all(|l| l.1 = Some(false), "All layers are thawed."),
            "LAYULK" => self.layer_all(|l| l.2 = Some(false), "All layers are unlocked."),
            "LAYUNISO" => self.unisolate(),
            "MATCHPROP" => {
                self.prompt = "Select source object:".to_string();
                self.pending = Some(Pending::Match(MatchStage::Source));
            }
            _ => return false,
        }
        true
    }

    fn start_layer_op(&mut self, op: LayerOp) {
        if self.selected_handles().is_empty() {
            self.prompt = op.prompt().to_string();
            self.pending = Some(Pending::Layer(op));
        } else {
            let layers = self.selected_layers();
            self.finish_layer_op(op, &layers);
        }
    }

    /// Typed input while a layer command waits: Enter ends it, and so does anything else except
    /// for LAYMCH's selection step.
    pub(crate) fn layer_input(&mut self, op: LayerOp, text: &str) {
        self.prompt.clear();
        if op == LayerOp::MatchSelect && text.trim().is_empty() {
            if self.selected_handles().is_empty() {
                return;
            }
            self.prompt = LayerOp::MatchDest.prompt().to_string();
            self.pending = Some(Pending::Layer(LayerOp::MatchDest));
        } else if op == LayerOp::MatchSelect {
            self.prompt = op.prompt().to_string();
            self.pending = Some(Pending::Layer(op));
        }
    }

    /// A click while a layer command or MATCHPROP waits for an object.
    pub(crate) fn layer_click(&mut self, point: [f64; 2]) {
        let tol = super::PICK_RADIUS_PX / self.view.px_per_unit;
        match self.pending.clone() {
            Some(Pending::Layer(op)) => {
                let Some(h) = self.pick_entity(point, tol, false) else {
                    return;
                };
                let Some(p) = self.props_of_handle(h) else {
                    return;
                };
                self.pending = None;
                self.prompt.clear();
                if op == LayerOp::MatchDest {
                    let sel = self.editable_selection();
                    let n = sel.len();
                    let target = p.layer.clone();
                    self.change_entities(&sel, |l, _| *l = target.clone());
                    self.log
                        .push(format!("{n} object(s) changed to layer {}.", p.layer));
                } else {
                    self.finish_layer_op(op, std::slice::from_ref(&p.layer));
                }
            }
            Some(Pending::Match(stage)) => self.match_click(stage, point, tol),
            _ => {}
        }
    }

    fn match_click(&mut self, stage: MatchStage, point: [f64; 2], tol: f64) {
        match stage {
            MatchStage::Source => {
                let Some(h) = self.pick_entity(point, tol, false) else {
                    return;
                };
                self.set_selected(Vec::new());
                self.prompt = "Select destination object(s) or [Settings]:".to_string();
                self.pending = Some(Pending::Match(MatchStage::Dest(h)));
            }
            MatchStage::Dest(src) => {
                let Some(h) = self.pick_entity(point, tol, true) else {
                    return;
                };
                self.match_properties(src, h);
            }
        }
    }

    /// Typed input during MATCHPROP: Enter ends the command.
    pub(crate) fn match_input(&mut self, stage: &MatchStage, text: &str) {
        let up = text.trim().to_ascii_uppercase();
        if up.is_empty() {
            self.prompt.clear();
        } else if up.starts_with('S') {
            self.log
                .push("Settings: color, layer, linetype and lineweight are matched.".to_string());
            self.pending = Some(Pending::Match(stage.clone()));
        } else {
            self.pending = Some(Pending::Match(stage.clone()));
        }
    }

    /// Copies the source's layer, colour, linetype and lineweight to the destination.
    fn match_properties(&mut self, src: Handle, dest: Handle) {
        let Some(p) = self.props_of_handle(src) else {
            return;
        };
        if src == dest {
            return;
        }
        self.change_entities(&[dest], |l, x| {
            *l = p.layer.clone();
            with_color(x, p.color);
            with_linetype(x, &p.linetype);
            with_lineweight(x, p.lineweight);
        });
    }

    fn finish_layer_op(&mut self, op: LayerOp, layers: &[String]) {
        self.prompt.clear();
        match op {
            LayerOp::MakeCurrent => {
                if let Some(n) = layers.first() {
                    self.set_current_layer_named(n);
                    self.log.push(format!("{n} is now the current layer."));
                }
            }
            LayerOp::Off => {
                for n in layers {
                    self.set_layer_record(n, None, Some(false));
                    self.log.push(format!("Layer {n} has been turned off."));
                }
            }
            LayerOp::Freeze => {
                for n in layers {
                    if self
                        .document()
                        .is_some_and(|d| d.current_layer.eq_ignore_ascii_case(n))
                    {
                        self.log
                            .push(format!("Layer {n} is current and cannot be frozen."));
                        continue;
                    }
                    self.lay
                        .extra
                        .entry(n.to_ascii_uppercase())
                        .or_default()
                        .frozen = true;
                    self.log.push(format!("Layer {n} has been frozen."));
                }
            }
            LayerOp::Lock => {
                for n in layers {
                    self.lay
                        .extra
                        .entry(n.to_ascii_uppercase())
                        .or_default()
                        .locked = true;
                    self.log.push(format!("Layer {n} has been locked."));
                }
                self.set_selected(Vec::new());
            }
            LayerOp::Isolate => self.isolate(layers),
            LayerOp::Delete => {
                for n in layers {
                    // Objects on the layer go with it, in the same undo step.
                    let name = n.clone();
                    let ents: Vec<Handle> = self
                        .document()
                        .map(|d| {
                            d.db.objects()
                                .filter_map(|o| match &o.kind {
                                    ObjectKind::Entity { layer, .. }
                                        if layer.eq_ignore_ascii_case(&name) =>
                                    {
                                        Some(o.handle)
                                    }
                                    _ => None,
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    if name == "0"
                        || self
                            .document()
                            .is_some_and(|d| d.current_layer.eq_ignore_ascii_case(&name))
                    {
                        self.log.push(format!(
                            "Layer {name} is current or layer 0 and cannot be deleted."
                        ));
                        continue;
                    }
                    let count = ents.len();
                    let n2 = name.clone();
                    self.edit_db(|doc| {
                        let mut changed = false;
                        for h in ents {
                            let mut tx = Transaction::new();
                            if tx.erase(&mut doc.db, h).is_ok() {
                                tx.commit(&mut doc.history);
                                changed = true;
                            }
                        }
                        if let Some(h) = doc.db.table_lookup(TableKind::Layer, &n2) {
                            let mut tx = Transaction::new();
                            if tx.erase(&mut doc.db, h).is_ok() {
                                tx.commit(&mut doc.history);
                                changed = true;
                            }
                        }
                        changed
                    });
                    self.lay.extra.remove(&name.to_ascii_uppercase());
                    self.set_selected(Vec::new());
                    self.log.push(format!(
                        "Layer {name} and {count} object(s) on it were deleted."
                    ));
                }
            }
            LayerOp::MatchSelect | LayerOp::MatchDest => {}
        }
    }

    fn isolate(&mut self, keep: &[String]) {
        let others: Vec<String> = self
            .layer_names()
            .into_iter()
            .filter(|n| {
                !keep.iter().any(|k| k.eq_ignore_ascii_case(n))
                    && self.layer_on(n)
                    && !self
                        .document()
                        .is_some_and(|d| d.current_layer.eq_ignore_ascii_case(n))
            })
            .collect();
        let count = others.len();
        let names = others.clone();
        self.edit_db(|doc| {
            let mut changed = false;
            for n in &names {
                changed |= Self::set_on_in(doc, n, false);
            }
            changed
        });
        for n in others {
            if !self.lay.isolated.iter().any(|x| x.eq_ignore_ascii_case(&n)) {
                self.lay.isolated.push(n);
            }
        }
        self.log
            .push(format!("{count} layer(s) have been turned off."));
    }

    fn set_on_in(doc: &mut Document, name: &str, on: bool) -> bool {
        let mut changed = false;
        if doc.db.table_lookup(TableKind::Layer, name).is_none() {
            changed |= Self::make_layer_record(doc, name, 7);
        }
        let Some(h) = doc.db.table_lookup(TableKind::Layer, name) else {
            return changed;
        };
        let Some(ObjectKind::TableRecord {
            table,
            name: rec_name,
            color,
        }) = doc.db.get(h).map(|r| r.kind.clone())
        else {
            return changed;
        };
        let mag = if color == 0 { 7 } else { color.abs() };
        let new = if on { mag } else { -mag };
        if new != color {
            let mut tx = Transaction::new();
            let kind = ObjectKind::TableRecord {
                table,
                name: rec_name,
                color: new,
            };
            if tx.modify(&mut doc.db, h, kind).is_ok() {
                tx.commit(&mut doc.history);
                changed = true;
            }
        }
        changed
    }

    fn unisolate(&mut self) {
        let names = std::mem::take(&mut self.lay.isolated);
        if names.is_empty() {
            self.log.push("No layers are isolated.".to_string());
            return;
        }
        let n = names.len();
        self.edit_db(|doc| {
            let mut changed = false;
            for name in &names {
                changed |= Self::set_on_in(doc, name, true);
            }
            changed
        });
        self.log.push(format!("{n} layer(s) have been restored."));
    }

    /// LAYON, LAYTHW and LAYULK. The tuple is (on, frozen, locked) to set.
    fn layer_all(
        &mut self,
        f: impl Fn(&mut (Option<bool>, Option<bool>, Option<bool>)),
        msg: &str,
    ) {
        let mut set = (None, None, None);
        f(&mut set);
        let names = self.layer_names();
        if let Some(on) = set.0 {
            self.edit_db(|doc| {
                let mut changed = false;
                for n in &names {
                    changed |= Self::set_on_in(doc, n, on);
                }
                changed
            });
        }
        for n in &names {
            let e = self.lay.extra.entry(n.to_ascii_uppercase()).or_default();
            if let Some(v) = set.1 {
                e.frozen = v;
            }
            if let Some(v) = set.2 {
                e.locked = v;
            }
        }
        self.lay.isolated.clear();
        self.log.push(msg.to_string());
    }
}

fn kind_name(e: &Entity) -> &'static str {
    match e {
        Entity::Line(_) | Entity::Line3 { .. } => "Line",
        Entity::Circle(_) => "Circle",
        Entity::Arc { .. } => "Arc",
        Entity::Text { .. } => "Text",
        Entity::Polyline(_) => "Polyline",
        Entity::Ellipse(_) => "Ellipse",
        Entity::Spline(_) => "Spline",
        Entity::Point(_) | Entity::Point3(_) => "Point",
        Entity::Solid3(_) => "3D solid",
        Entity::Ray { .. } => "Ray",
        Entity::Xline { .. } => "Construction line",
    }
}

fn num(v: f64) -> String {
    format!("{v:.4}")
}

/// Name and value of the geometry fields the Properties palette shows for one object.
fn geometry_rows(e: &Entity) -> Vec<(String, String)> {
    let row = |k: &str, v: String| (k.to_string(), v);
    match e {
        Entity::Line(l) => {
            let (dx, dy) = (l.b.x - l.a.x, l.b.y - l.a.y);
            vec![
                row("Start X", num(l.a.x)),
                row("Start Y", num(l.a.y)),
                row("End X", num(l.b.x)),
                row("End Y", num(l.b.y)),
                row("Delta X", num(dx)),
                row("Delta Y", num(dy)),
                row("Length", num(dx.hypot(dy))),
                row("Angle", num(dy.atan2(dx).to_degrees().rem_euclid(360.0))),
            ]
        }
        Entity::Circle(c) => vec![
            row("Center X", num(c.center.x)),
            row("Center Y", num(c.center.y)),
            row("Radius", num(c.radius)),
            row("Diameter", num(c.radius * 2.0)),
            row("Circumference", num(c.radius * std::f64::consts::TAU)),
            row("Area", num(std::f64::consts::PI * c.radius * c.radius)),
        ],
        Entity::Arc {
            arc,
            start_deg,
            end_deg,
        } => vec![
            row("Center X", num(arc.center.x)),
            row("Center Y", num(arc.center.y)),
            row("Radius", num(arc.radius)),
            row("Start angle", num(*start_deg)),
            row("End angle", num(*end_deg)),
        ],
        Entity::Text {
            at,
            value,
            height,
            rotation_deg,
        } => vec![
            row("Contents", value.clone()),
            row("Position X", num(at.x)),
            row("Position Y", num(at.y)),
            row("Height", num(*height)),
            row("Rotation", num(*rotation_deg)),
        ],
        Entity::Point(p) => vec![row("Position X", num(p.x)), row("Position Y", num(p.y))],
        _ => Vec::new(),
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn line_app() -> App {
        let mut app = App::new();
        app.submit("LINE");
        app.submit("0,0");
        app.submit("10,0");
        app.submit("");
        app
    }

    fn only(app: &App) -> Handle {
        app.entities().first().expect("one entity").0
    }

    #[test]
    fn dash_pattern_splits_a_line_into_dashes() {
        let pts = [egui::pos2(0.0, 0.0), egui::pos2(100.0, 0.0)];
        let solid = pattern_shapes(&pts, Stroke::new(1.0_f32, Color32::WHITE), &[], 1.0);
        assert_eq!(solid.len(), 1);
        let dashed = pattern_shapes(
            &pts,
            Stroke::new(1.0_f32, Color32::WHITE),
            &[10.0, -10.0],
            1.0,
        );
        assert_eq!(dashed.len(), 5);
    }

    #[test]
    fn layer_off_hides_objects_and_undo_brings_them_back() {
        let mut app = line_app();
        app.set_layer_record("0", None, Some(false));
        assert!(app.entities().is_empty());
        app.submit("U");
        assert_eq!(app.entities().len(), 1);
    }

    #[test]
    fn frozen_and_locked_layers() {
        let mut app = line_app();
        app.apply_layer_change("0", LayerChange::Locked(true));
        assert!(app.pick_entity([5.0, 0.0], 0.5, true).is_none());
        assert!(app.pick_entity([5.0, 0.0], 0.5, false).is_some());
        app.apply_layer_change("0", LayerChange::Frozen(true));
        assert!(app.pick_entity([5.0, 0.0], 0.5, false).is_none());
    }

    #[test]
    fn color_set_on_selection_is_one_undo_step_and_saved_in_the_entity() {
        let mut app = line_app();
        let h = only(&app);
        app.set_selected(vec![h]);
        app.shell.cad.props.edits.push(UiEdit::SetColor(1));
        app.shell
            .cad
            .props
            .edits
            .push(UiEdit::SetLinetype("DASHED".to_string()));
        app.apply_ui_edits();
        let p = app.props_of_handle(h).expect("props");
        assert_eq!((p.color, p.linetype.as_str()), (1, "DASHED"));
        app.submit("U");
        let p = app.props_of_handle(h).expect("props");
        assert_eq!((p.color, p.linetype.as_str()), (1, "ByLayer"));
        app.submit("U");
        let p = app.props_of_handle(h).expect("props");
        assert_eq!((p.color, p.linetype.as_str()), (256, "ByLayer"));
    }

    #[test]
    fn new_objects_take_the_current_color() {
        let mut app = App::new();
        app.shell.cad.props.edits.push(UiEdit::SetColor(3));
        app.apply_ui_edits();
        app.submit("LINE");
        app.submit("0,0");
        app.submit("5,5");
        app.submit("");
        let h = only(&app);
        assert_eq!(app.props_of_handle(h).expect("props").color, 3);
        app.submit("U");
        assert!(app.entities().is_empty());
    }

    #[test]
    fn new_layer_rename_and_delete() {
        let mut app = line_app();
        app.shell.cad.props.edits.push(UiEdit::NewLayer);
        app.apply_ui_edits();
        assert!(app.layer_names().contains(&"Layer1".to_string()));
        app.apply_layer_change("Layer1", LayerChange::Rename("Walls".to_string()));
        assert!(app.layer_names().contains(&"Walls".to_string()));
        app.shell
            .cad
            .props
            .edits
            .push(UiEdit::SetCurrent("Walls".to_string()));
        app.apply_ui_edits();
        app.delete_layer("Walls");
        assert!(
            app.layer_names().contains(&"Walls".to_string()),
            "current layer stays"
        );
        app.shell
            .cad
            .props
            .edits
            .push(UiEdit::SetCurrent("0".to_string()));
        app.apply_ui_edits();
        app.delete_layer("Walls");
        assert!(!app.layer_names().contains(&"Walls".to_string()));
    }

    #[test]
    fn layer_commands_work_on_the_selected_object() {
        let mut app = line_app();
        let h = only(&app);
        app.submit("CLAYER");
        app.submit("Walls");
        app.submit("LINE");
        app.submit("0,5");
        app.submit("10,5");
        app.submit("");
        let walls = app
            .entities()
            .into_iter()
            .map(|e| e.0)
            .find(|e| *e != h)
            .expect("second");
        app.set_selected(vec![walls]);
        app.submit("LAYOFF");
        assert!(!app.layer_on("Walls") || !app.layer_visible("Walls"));
        // Walls is current; switch to 0 by selecting the first line.
        app.set_selected(vec![h]);
        app.submit("LAYMCUR");
        assert_eq!(app.document().expect("doc").current_layer, "0");
        app.submit("LAYERP");
        assert_eq!(app.document().expect("doc").current_layer, "Walls");
    }

    #[test]
    fn matchprop_copies_layer_and_color() {
        let mut app = line_app();
        let a = only(&app);
        app.submit("CLAYER");
        app.submit("Walls");
        app.submit("LINE");
        app.submit("0,5");
        app.submit("10,5");
        app.submit("");
        let b = app
            .entities()
            .into_iter()
            .map(|e| e.0)
            .find(|e| *e != a)
            .expect("second");
        app.set_selected(vec![b]);
        app.shell.cad.props.edits.push(UiEdit::SetColor(2));
        app.apply_ui_edits();
        app.set_selected(Vec::new());
        app.submit("MATCHPROP");
        app.click_world([5.0, 5.0]);
        app.click_world([5.0, 0.0]);
        app.submit("");
        let p = app.props_of_handle(a).expect("props");
        assert_eq!((p.layer.as_str(), p.color), ("Walls", 2));
    }

    #[test]
    fn isolate_then_unisolate() {
        let mut app = line_app();
        let h = only(&app);
        app.submit("CLAYER");
        app.submit("Walls");
        app.submit("LINE");
        app.submit("0,5");
        app.submit("10,5");
        app.submit("");
        app.submit("CLAYER");
        app.submit("0");
        app.set_selected(vec![h]);
        app.submit("LAYISO");
        assert!(!app.layer_on("Walls"));
        app.submit("LAYUNISO");
        assert!(app.layer_on("Walls"));
    }
}
