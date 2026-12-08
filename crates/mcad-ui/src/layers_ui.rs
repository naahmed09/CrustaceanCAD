//! Layers and object properties: the Layer Properties Manager, the Properties palette, the Select
//! Color dialog and the value lists behind the Color, Linetype and Lineweight drop-downs.
//!
//! The UI holds plain data. The application fills [`PropsUi`] each frame (layer rows, the current
//! defaults and what is selected) and takes the user's changes back as [`UiEdit`] values.
//!
//! Numbers follow DXF. Colour is an AutoCAD Color Index: 0 is ByBlock, 256 is ByLayer and 1 to 255
//! are the indexed colours. Lineweight is in hundredths of a millimetre, with -1 for ByLayer,
//! -2 for ByBlock and -3 for Default.

use egui::{Align2, Color32, Context, RichText, Sense, Stroke, Ui, vec2};

use crate::shell::ShellState;

/// Colour index meaning "take the colour from the layer".
pub const BYLAYER_COLOR: i16 = 256;
/// Colour index meaning "take the colour from the block".
pub const BYBLOCK_COLOR: i16 = 0;
/// Lineweight meaning "take the lineweight from the layer".
pub const BYLAYER_WEIGHT: i16 = -1;
/// Lineweight meaning "take the lineweight from the block".
pub const BYBLOCK_WEIGHT: i16 = -2;
/// Lineweight meaning "the drawing default".
pub const DEFAULT_WEIGHT: i16 = -3;

/// The standard lineweights in hundredths of a millimetre.
pub const WEIGHTS: &[i16] = &[
    0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120, 140, 158, 200,
    211,
];

/// Linetypes the drawing can use, with the dash pattern of each as on/off lengths in units of the
/// pen width (positive is a dash, negative a gap, zero a dot).
pub const LINETYPES: &[(&str, &[f32])] = &[
    ("Continuous", &[]),
    ("DASHED", &[12.0, -6.0]),
    ("HIDDEN", &[6.0, -4.0]),
    ("CENTER", &[24.0, -4.0, 6.0, -4.0]),
    ("PHANTOM", &[24.0, -4.0, 6.0, -4.0, 6.0, -4.0]),
    ("DOT", &[0.0, -5.0]),
    ("DASHDOT", &[12.0, -4.0, 0.0, -4.0]),
    ("DIVIDE", &[12.0, -4.0, 0.0, -4.0, 0.0, -4.0]),
    ("BORDER", &[12.0, -4.0, 12.0, -4.0, 0.0, -4.0]),
];

/// The pattern of a named linetype, or an empty (continuous) one when the name is not known.
#[must_use]
pub fn linetype_pattern(name: &str) -> &'static [f32] {
    LINETYPES
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map_or(&[], |(_, p)| p)
}

/// The names of the colours with a standard name.
#[must_use]
pub fn color_name(index: i16) -> String {
    match index {
        BYLAYER_COLOR => "ByLayer".to_string(),
        BYBLOCK_COLOR => "ByBlock".to_string(),
        1 => "Red".to_string(),
        2 => "Yellow".to_string(),
        3 => "Green".to_string(),
        4 => "Cyan".to_string(),
        5 => "Blue".to_string(),
        6 => "Magenta".to_string(),
        7 => "White".to_string(),
        n => n.to_string(),
    }
}

/// Text for a lineweight value, as the drop-down shows it.
#[must_use]
pub fn weight_name(w: i16) -> String {
    match w {
        BYLAYER_WEIGHT => "ByLayer".to_string(),
        BYBLOCK_WEIGHT => "ByBlock".to_string(),
        DEFAULT_WEIGHT => "Default".to_string(),
        n => format!("{:.2} mm", f32::from(n) / 100.0),
    }
}

/// The screen colour of an AutoCAD Color Index from 1 to 255. Index 7 is white, which reads best
/// on the dark background. Other values give white.
#[must_use]
pub fn aci_rgb(index: i16) -> [u8; 3] {
    let i = match u8::try_from(index) {
        Ok(i) if i >= 1 => i,
        _ => return [255, 255, 255],
    };
    match i {
        1 => [255, 0, 0],
        2 => [255, 255, 0],
        3 => [0, 255, 0],
        4 => [0, 255, 255],
        5 => [0, 0, 255],
        6 => [255, 0, 255],
        7 => [255, 255, 255],
        8 => [128, 128, 128],
        9 => [192, 192, 192],
        250 => [51, 51, 51],
        251 => [91, 91, 91],
        252 => [132, 132, 132],
        253 => [173, 173, 173],
        254 => [214, 214, 214],
        255 => [255, 255, 255],
        n => {
            // 10 to 249: 24 hues in steps of 15 degrees, each in ten shades.
            let hue = f32::from((n - 10) / 10) * 15.0;
            let (s, v) = match (n - 10) % 10 {
                0 => (1.0, 1.0),
                1 => (0.5, 1.0),
                2 => (1.0, 0.65),
                3 => (0.5, 0.65),
                4 => (1.0, 0.5),
                5 => (0.5, 0.5),
                6 => (1.0, 0.3),
                7 => (0.5, 0.3),
                8 => (1.0, 0.15),
                _ => (0.5, 0.15),
            };
            hsv(hue, s, v)
        }
    }
}

fn hsv(h: f32, s: f32, v: f32) -> [u8; 3] {
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let to = |f: f32| ((f + m) * 255.0) as u8;
    [to(r), to(g), to(b)]
}

/// A colour as egui draws it. ByLayer and ByBlock give `fallback`.
#[must_use]
pub fn color32(index: i16, fallback: Color32) -> Color32 {
    if (1..=255).contains(&index) {
        let [r, g, b] = aci_rgb(index);
        Color32::from_rgb(r, g, b)
    } else {
        fallback
    }
}

/// One row of the layer list.
#[derive(Debug, Clone, PartialEq)]
pub struct LayerRow {
    /// Layer name.
    pub name: String,
    /// Colour index, 1 to 255.
    pub color: i16,
    /// Linetype name.
    pub linetype: String,
    /// Lineweight in hundredths of a millimetre, or [`DEFAULT_WEIGHT`].
    pub lineweight: i16,
    /// Switched on.
    pub on: bool,
    /// Frozen.
    pub frozen: bool,
    /// Locked.
    pub locked: bool,
    /// Objects are on this layer.
    pub in_use: bool,
}

/// The settings new objects get (CECOLOR, CELTYPE, CELWEIGHT).
#[derive(Debug, Clone, PartialEq)]
pub struct Current {
    /// Colour index, with 256 for ByLayer.
    pub color: i16,
    /// Linetype name, with "ByLayer" for the layer's.
    pub linetype: String,
    /// Lineweight.
    pub lineweight: i16,
}

impl Default for Current {
    fn default() -> Self {
        Self {
            color: BYLAYER_COLOR,
            linetype: "ByLayer".to_string(),
            lineweight: BYLAYER_WEIGHT,
        }
    }
}

/// What the Properties palette shows for the selected objects. A value is `None` when the objects
/// differ ("*VARIES*").
#[derive(Debug, Clone, PartialEq)]
pub struct SelInfo {
    /// How many objects are selected.
    pub count: usize,
    /// "Line" for one object, or "All (3)".
    pub title: String,
    /// Colour index.
    pub color: Option<i16>,
    /// Layer name.
    pub layer: Option<String>,
    /// Linetype name.
    pub linetype: Option<String>,
    /// Lineweight.
    pub lineweight: Option<i16>,
    /// Name and value of each geometry field, for one selected object.
    pub geometry: Vec<(String, String)>,
}

/// A change to one layer.
#[derive(Debug, Clone, PartialEq)]
pub enum LayerChange {
    /// Switch on or off.
    On(bool),
    /// Freeze or thaw.
    Frozen(bool),
    /// Lock or unlock.
    Locked(bool),
    /// Set the colour index.
    Color(i16),
    /// Set the linetype.
    Linetype(String),
    /// Set the lineweight.
    Lineweight(i16),
    /// Rename.
    Rename(String),
}

/// A change the user asked for.
#[derive(Debug, Clone, PartialEq)]
pub enum UiEdit {
    /// Change a layer.
    Layer(String, LayerChange),
    /// Make a layer named "Layer1", "Layer2" and so on.
    NewLayer,
    /// Delete an unused layer.
    DeleteLayer(String),
    /// Make a layer current.
    SetCurrent(String),
    /// Colour of the selection, or of new objects when nothing is selected.
    SetColor(i16),
    /// Linetype of the selection, or of new objects when nothing is selected.
    SetLinetype(String),
    /// Lineweight of the selection, or of new objects when nothing is selected.
    SetLineweight(i16),
    /// Move the selection to a layer.
    SetLayer(String),
}

/// What the Select Color dialog is choosing a colour for.
#[derive(Debug, Clone, PartialEq)]
pub enum ColorTarget {
    /// The selection, or new objects.
    Object,
    /// A layer.
    Layer(String),
}

/// State of the layer and property windows.
#[derive(Debug, Clone)]
pub struct PropsUi {
    /// The layers, filled by the application each frame.
    pub layers: Vec<LayerRow>,
    /// The current layer.
    pub current_layer: String,
    /// Defaults for new objects.
    pub current: Current,
    /// The selection, if any.
    pub sel: Option<SelInfo>,
    /// The Layer Properties Manager is open.
    pub show_manager: bool,
    /// The Properties palette is open.
    pub show_props: bool,
    /// The Select Color dialog is open for this target.
    pub color_dialog: Option<ColorTarget>,
    /// The layer highlighted in the manager.
    pub highlighted: Option<String>,
    /// A rename in progress: the old and the new name.
    pub renaming: Option<(String, String)>,
    /// Changes the user made, taken by the application.
    pub edits: Vec<UiEdit>,
}

impl Default for PropsUi {
    fn default() -> Self {
        Self {
            layers: Vec::new(),
            current_layer: "0".to_string(),
            current: Current::default(),
            sel: None,
            show_manager: false,
            show_props: false,
            color_dialog: None,
            highlighted: None,
            renaming: None,
            edits: Vec::new(),
        }
    }
}

impl PropsUi {
    /// Takes the changes made since the last call.
    pub fn take_edits(&mut self) -> Vec<UiEdit> {
        std::mem::take(&mut self.edits)
    }

    /// What a Color, Linetype or Lineweight drop-down shows: the selection's value, "*VARIES*", or
    /// the default for new objects when nothing is selected.
    #[must_use]
    pub fn display(&self, key: &str) -> String {
        const VARIES: &str = "*VARIES*";
        match (&self.sel, key) {
            (Some(s), "Color") => s.color.map_or(VARIES.to_string(), color_name),
            (Some(s), "Linetype") => s.linetype.clone().unwrap_or_else(|| VARIES.to_string()),
            (Some(s), "Lineweight") => s.lineweight.map_or(VARIES.to_string(), weight_name),
            (None, "Color") => color_name(self.current.color),
            (None, "Linetype") => self.current.linetype.clone(),
            (None, "Lineweight") => weight_name(self.current.lineweight),
            _ => String::new(),
        }
    }
}

fn swatch(ui: &mut Ui, color: Color32, size: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    ui.painter().rect_filled(r, 1.0, color);
    ui.painter().rect_stroke(
        r,
        1.0,
        Stroke::new(1.0_f32, Color32::from_gray(120)),
        egui::StrokeKind::Inside,
    );
}

/// Menu of colours for a drop-down. Returns the chosen index, or `Some(-1)` for "Select Color...".
pub fn color_menu(ui: &mut Ui, current: Option<i16>, bylayer_block: bool) -> Option<i16> {
    let mut out = None;
    let mut entries: Vec<i16> = Vec::new();
    if bylayer_block {
        entries.extend([BYLAYER_COLOR, BYBLOCK_COLOR]);
    }
    entries.extend(1..=7);
    for c in entries {
        ui.horizontal(|ui| {
            swatch(ui, color32(c, Color32::from_gray(200)), 12.0);
            if ui
                .selectable_label(current == Some(c), color_name(c))
                .clicked()
            {
                out = Some(c);
            }
        });
    }
    if ui.button("Select Color...").clicked() {
        out = Some(-1);
    }
    out
}

/// Menu of linetypes. Returns the chosen name.
pub fn linetype_menu(ui: &mut Ui, current: Option<&str>, bylayer_block: bool) -> Option<String> {
    let mut out = None;
    let mut names: Vec<&str> = Vec::new();
    if bylayer_block {
        names.extend(["ByLayer", "ByBlock"]);
    }
    names.extend(LINETYPES.iter().map(|(n, _)| *n));
    for n in names {
        let sel = current.is_some_and(|c| c.eq_ignore_ascii_case(n));
        if ui.selectable_label(sel, n).clicked() {
            out = Some(n.to_string());
        }
    }
    out
}

/// Menu of lineweights. Returns the chosen value.
pub fn weight_menu(ui: &mut Ui, current: Option<i16>, bylayer_block: bool) -> Option<i16> {
    let mut out = None;
    let mut values: Vec<i16> = Vec::new();
    if bylayer_block {
        values.extend([BYLAYER_WEIGHT, BYBLOCK_WEIGHT]);
    }
    values.push(DEFAULT_WEIGHT);
    values.extend_from_slice(WEIGHTS);
    egui::ScrollArea::vertical()
        .max_height(260.0)
        .show(ui, |ui| {
            for w in values {
                if ui
                    .selectable_label(current == Some(w), weight_name(w))
                    .clicked()
                {
                    out = Some(w);
                }
            }
        });
    out
}

/// Draws the Layer Properties Manager, the Properties palette and the Select Color dialog when they
/// are open. Call once per frame.
pub fn draw(ctx: &Context, st: &mut ShellState) {
    layer_manager(ctx, st);
    properties_palette(ctx, st);
    color_dialog(ctx, st);
}

fn layer_manager(ctx: &Context, st: &mut ShellState) {
    if !st.acad.props.show_manager {
        return;
    }
    let mut open = true;
    let mut edits: Vec<UiEdit> = Vec::new();
    let mut pick_color: Option<String> = None;
    let mut highlighted = st.acad.props.highlighted.clone();
    let mut renaming = st.acad.props.renaming.clone();
    let layers = st.acad.props.layers.clone();
    let current = st.acad.props.current_layer.clone();
    egui::Window::new("Layer Properties Manager")
        .open(&mut open)
        .default_size([640.0, 320.0])
        .resizable(true)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui.button("New Layer").clicked() {
                    edits.push(UiEdit::NewLayer);
                }
                let sel = highlighted.clone();
                if ui
                    .add_enabled(sel.is_some(), egui::Button::new("Delete Layer"))
                    .clicked()
                {
                    if let Some(n) = &sel {
                        edits.push(UiEdit::DeleteLayer(n.clone()));
                    }
                }
                if ui
                    .add_enabled(sel.is_some(), egui::Button::new("Set Current"))
                    .clicked()
                {
                    if let Some(n) = &sel {
                        edits.push(UiEdit::SetCurrent(n.clone()));
                    }
                }
                ui.label(format!("Current layer: {current}"));
            });
            ui.separator();
            egui::ScrollArea::both().show(ui, |ui| {
                egui::Grid::new("layer_grid")
                    .striped(true)
                    .num_columns(8)
                    .min_col_width(24.0)
                    .show(ui, |ui| {
                        for h in [
                            "S",
                            "Name",
                            "On",
                            "Freeze",
                            "Lock",
                            "Color",
                            "Linetype",
                            "Lineweight",
                        ] {
                            ui.label(RichText::new(h).strong());
                        }
                        ui.end_row();
                        for row in &layers {
                            let is_cur = row.name == current;
                            ui.label(if is_cur {
                                ">"
                            } else if row.in_use {
                                "*"
                            } else {
                                ""
                            });
                            if let Some((old, new)) = renaming.as_mut() {
                                if *old == row.name {
                                    let r = ui.text_edit_singleline(new);
                                    if r.lost_focus() {
                                        if ui.input(|i| i.key_pressed(egui::Key::Enter))
                                            && !new.trim().is_empty()
                                            && *new != *old
                                        {
                                            edits.push(UiEdit::Layer(
                                                old.clone(),
                                                LayerChange::Rename(new.trim().to_string()),
                                            ));
                                        }
                                        renaming = None;
                                    } else {
                                        r.request_focus();
                                    }
                                } else {
                                    ui.label(&row.name);
                                }
                            } else {
                                let r = ui.selectable_label(
                                    highlighted.as_deref() == Some(row.name.as_str()),
                                    &row.name,
                                );
                                if r.clicked() {
                                    highlighted = Some(row.name.clone());
                                }
                                if r.double_clicked() && row.name != "0" {
                                    renaming = Some((row.name.clone(), row.name.clone()));
                                }
                            }
                            let mut on = row.on;
                            if ui.checkbox(&mut on, "").on_hover_text("On / Off").changed() {
                                edits.push(UiEdit::Layer(row.name.clone(), LayerChange::On(on)));
                            }
                            let mut frozen = row.frozen;
                            if ui
                                .checkbox(&mut frozen, "")
                                .on_hover_text("Freeze / Thaw")
                                .changed()
                            {
                                edits.push(UiEdit::Layer(
                                    row.name.clone(),
                                    LayerChange::Frozen(frozen),
                                ));
                            }
                            let mut locked = row.locked;
                            if ui
                                .checkbox(&mut locked, "")
                                .on_hover_text("Lock / Unlock")
                                .changed()
                            {
                                edits.push(UiEdit::Layer(
                                    row.name.clone(),
                                    LayerChange::Locked(locked),
                                ));
                            }
                            ui.horizontal(|ui| {
                                swatch(ui, color32(row.color, Color32::WHITE), 14.0);
                                if ui.small_button(color_name(row.color)).clicked() {
                                    pick_color = Some(row.name.clone());
                                }
                            });
                            egui::ComboBox::from_id_salt(("lt", &row.name))
                                .selected_text(&row.linetype)
                                .width(90.0)
                                .show_ui(ui, |ui| {
                                    if let Some(n) = linetype_menu(ui, Some(&row.linetype), false) {
                                        edits.push(UiEdit::Layer(
                                            row.name.clone(),
                                            LayerChange::Linetype(n),
                                        ));
                                    }
                                });
                            egui::ComboBox::from_id_salt(("lw", &row.name))
                                .selected_text(weight_name(row.lineweight))
                                .width(90.0)
                                .show_ui(ui, |ui| {
                                    if let Some(w) = weight_menu(ui, Some(row.lineweight), false) {
                                        edits.push(UiEdit::Layer(
                                            row.name.clone(),
                                            LayerChange::Lineweight(w),
                                        ));
                                    }
                                });
                            ui.end_row();
                        }
                    });
            });
            ui.separator();
            ui.label(format!(
                "{} layers, {} in use",
                layers.len(),
                layers.iter().filter(|l| l.in_use).count()
            ));
        });
    let p = &mut st.acad.props;
    p.show_manager = open;
    p.highlighted = highlighted;
    p.renaming = renaming;
    p.edits.extend(edits);
    if let Some(n) = pick_color {
        p.color_dialog = Some(ColorTarget::Layer(n));
    }
}

fn properties_palette(ctx: &Context, st: &mut ShellState) {
    if !st.acad.props.show_props {
        return;
    }
    let mut open = true;
    let mut edits: Vec<UiEdit> = Vec::new();
    let mut open_colors = false;
    let p = st.acad.props.clone();
    egui::Window::new("Properties")
        .open(&mut open)
        .default_size([260.0, 380.0])
        .anchor(Align2::RIGHT_TOP, vec2(-8.0, 130.0))
        .resizable(true)
        .show(ctx, |ui| {
            let title = p
                .sel
                .as_ref()
                .map_or("No selection".to_string(), |s| s.title.clone());
            ui.label(RichText::new(title).strong());
            ui.separator();
            ui.label(RichText::new("General").strong());
            egui::Grid::new("props_general")
                .num_columns(2)
                .show(ui, |ui| {
                    ui.label("Color");
                    egui::ComboBox::from_id_salt("pc")
                        .selected_text(p.display("Color"))
                        .show_ui(ui, |ui| {
                            let cur = p.sel.as_ref().map_or(Some(p.current.color), |s| s.color);
                            match color_menu(ui, cur, true) {
                                Some(-1) => open_colors = true,
                                Some(c) => edits.push(UiEdit::SetColor(c)),
                                None => {}
                            }
                        });
                    ui.end_row();
                    ui.label("Layer");
                    let layer_text = match &p.sel {
                        Some(s) => s.layer.clone().unwrap_or_else(|| "*VARIES*".to_string()),
                        None => p.current_layer.clone(),
                    };
                    egui::ComboBox::from_id_salt("pl")
                        .selected_text(layer_text)
                        .show_ui(ui, |ui| {
                            for l in &p.layers {
                                if ui.selectable_label(false, &l.name).clicked() {
                                    if p.sel.is_some() {
                                        edits.push(UiEdit::SetLayer(l.name.clone()));
                                    } else {
                                        edits.push(UiEdit::SetCurrent(l.name.clone()));
                                    }
                                }
                            }
                        });
                    ui.end_row();
                    ui.label("Linetype");
                    egui::ComboBox::from_id_salt("pt")
                        .selected_text(p.display("Linetype"))
                        .show_ui(ui, |ui| {
                            let cur = p
                                .sel
                                .as_ref()
                                .map_or(Some(p.current.linetype.clone()), |s| s.linetype.clone());
                            if let Some(n) = linetype_menu(ui, cur.as_deref(), true) {
                                edits.push(UiEdit::SetLinetype(n));
                            }
                        });
                    ui.end_row();
                    ui.label("Lineweight");
                    egui::ComboBox::from_id_salt("pw")
                        .selected_text(p.display("Lineweight"))
                        .show_ui(ui, |ui| {
                            let cur = p
                                .sel
                                .as_ref()
                                .map_or(Some(p.current.lineweight), |s| s.lineweight);
                            if let Some(w) = weight_menu(ui, cur, true) {
                                edits.push(UiEdit::SetLineweight(w));
                            }
                        });
                    ui.end_row();
                });
            if let Some(s) = &p.sel {
                if !s.geometry.is_empty() {
                    ui.add_space(6.0);
                    ui.label(RichText::new("Geometry").strong());
                    egui::Grid::new("props_geometry")
                        .num_columns(2)
                        .show(ui, |ui| {
                            for (k, v) in &s.geometry {
                                ui.label(k);
                                ui.label(v);
                                ui.end_row();
                            }
                        });
                }
            }
        });
    let q = &mut st.acad.props;
    q.show_props = open;
    q.edits.extend(edits);
    if open_colors {
        q.color_dialog = Some(ColorTarget::Object);
    }
}

fn color_dialog(ctx: &Context, st: &mut ShellState) {
    let Some(target) = st.acad.props.color_dialog.clone() else {
        return;
    };
    let mut open = true;
    let mut chosen: Option<i16> = None;
    egui::Window::new("Select Color")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.label("Index Color");
            let cell = 14.0;
            let draw_range = |ui: &mut Ui,
                              range: std::ops::RangeInclusive<i16>,
                              chosen: &mut Option<i16>| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = vec2(1.0, 1.0);
                    for c in range {
                        let (r, resp) = ui.allocate_exact_size(vec2(cell, cell), Sense::click());
                        ui.painter().rect_filled(r, 0.0, color32(c, Color32::WHITE));
                        if resp.hovered() {
                            ui.painter().rect_stroke(
                                r,
                                0.0,
                                Stroke::new(1.5_f32, Color32::WHITE),
                                egui::StrokeKind::Outside,
                            );
                        }
                        if resp.on_hover_text(format!("{c}")).clicked() {
                            *chosen = Some(c);
                        }
                    }
                });
            };
            // Rows of 24 hues, one row for each of the ten shades.
            for shade in 0..10_i16 {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = vec2(1.0, 1.0);
                    for hue in 0..24_i16 {
                        let c = 10 + hue * 10 + shade;
                        let (r, resp) = ui.allocate_exact_size(vec2(cell, cell), Sense::click());
                        ui.painter().rect_filled(r, 0.0, color32(c, Color32::WHITE));
                        if resp.hovered() {
                            ui.painter().rect_stroke(
                                r,
                                0.0,
                                Stroke::new(1.5_f32, Color32::WHITE),
                                egui::StrokeKind::Outside,
                            );
                        }
                        if resp.on_hover_text(format!("{c}")).clicked() {
                            chosen = Some(c);
                        }
                    }
                });
            }
            ui.add_space(4.0);
            ui.label("Gray shades");
            draw_range(ui, 250..=255, &mut chosen);
            ui.label("Standard colors");
            draw_range(ui, 1..=9, &mut chosen);
            ui.add_space(4.0);
            if matches!(target, ColorTarget::Object) {
                ui.horizontal(|ui| {
                    if ui.button("ByLayer").clicked() {
                        chosen = Some(BYLAYER_COLOR);
                    }
                    if ui.button("ByBlock").clicked() {
                        chosen = Some(BYBLOCK_COLOR);
                    }
                });
            }
        });
    let p = &mut st.acad.props;
    if let Some(c) = chosen {
        match &target {
            ColorTarget::Object => p.edits.push(UiEdit::SetColor(c)),
            ColorTarget::Layer(n) => p
                .edits
                .push(UiEdit::Layer(n.clone(), LayerChange::Color(c))),
        }
        p.color_dialog = None;
    } else if !open {
        p.color_dialog = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_table_matches_known_entries() {
        assert_eq!(aci_rgb(1), [255, 0, 0]);
        assert_eq!(aci_rgb(10), [255, 0, 0]);
        assert_eq!(aci_rgb(11), [255, 127, 127]);
        assert_eq!(aci_rgb(12), [165, 0, 0]);
        assert_eq!(aci_rgb(14), [127, 0, 0]);
        assert_eq!(aci_rgb(30), [255, 127, 0]);
        assert_eq!(aci_rgb(250), [51, 51, 51]);
        assert_eq!(aci_rgb(7), [255, 255, 255]);
    }

    #[test]
    fn names_and_defaults() {
        assert_eq!(color_name(256), "ByLayer");
        assert_eq!(color_name(1), "Red");
        assert_eq!(color_name(40), "40");
        assert_eq!(weight_name(25), "0.25 mm");
        assert_eq!(weight_name(-3), "Default");
        let p = PropsUi::default();
        assert_eq!(p.display("Color"), "ByLayer");
        assert_eq!(p.display("Linetype"), "ByLayer");
        assert_eq!(p.display("Lineweight"), "ByLayer");
    }

    #[test]
    fn selection_shows_varies_when_objects_differ() {
        let p = PropsUi {
            sel: Some(SelInfo {
                count: 2,
                title: "All (2)".to_string(),
                color: None,
                layer: Some("0".to_string()),
                linetype: Some("DASHED".to_string()),
                lineweight: None,
                geometry: Vec::new(),
            }),
            ..PropsUi::default()
        };
        assert_eq!(p.display("Color"), "*VARIES*");
        assert_eq!(p.display("Linetype"), "DASHED");
        assert_eq!(p.display("Lineweight"), "*VARIES*");
    }

    #[test]
    fn dashed_has_a_pattern_and_continuous_does_not() {
        assert!(linetype_pattern("dashed").len() >= 2);
        assert!(linetype_pattern("Continuous").is_empty());
        assert!(linetype_pattern("nope").is_empty());
    }
}
