//! Drafting settings behind the status bar: snap and grid spacing, isometric plane, polar
//! increment, display units, annotation scale and workspace choice, plus the Drafting Settings
//! window (DSETTINGS) and the drop-downs of the status bar buttons.
//!
//! This is the state and the widgets. The drawing area reads the values from [`DraftSettings`]
//! when it snaps, draws the grid and constrains the cursor.

use crate::acad::AcadState;
use egui::{Context, Ui};

/// Display units for the coordinate readout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Units {
    /// 1234.5678
    #[default]
    Decimal,
    /// 1.2346E+03
    Scientific,
    /// Feet and decimal inches: 102'-10.5678"
    Engineering,
    /// Feet and fractional inches: 102'-10 1/2"
    Architectural,
    /// Whole units and fractions: 1234 5/8
    Fractional,
}

impl Units {
    /// Every unit format, in menu order.
    pub const ALL: [Units; 5] = [
        Units::Decimal,
        Units::Scientific,
        Units::Engineering,
        Units::Architectural,
        Units::Fractional,
    ];

    /// The name shown in menus.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Units::Decimal => "Decimal",
            Units::Scientific => "Scientific",
            Units::Engineering => "Engineering",
            Units::Architectural => "Architectural",
            Units::Fractional => "Fractional",
        }
    }

    /// Formats a length in drawing units (inches for the feet-and-inches formats).
    #[must_use]
    pub fn format(self, v: f64) -> String {
        match self {
            Units::Decimal => format!("{v:.4}"),
            Units::Scientific => format!("{v:.4E}"),
            Units::Engineering => {
                let (sign, a) = split_sign(v);
                let feet = (a / 12.0).floor();
                format!("{sign}{feet:.0}'-{:.4}\"", a - feet * 12.0)
            }
            Units::Architectural => {
                let (sign, a) = split_sign(v);
                let (whole, frac) = to_fraction(a, 64);
                let feet = whole / 12;
                format!("{sign}{feet}'-{}\"", mixed(whole % 12, frac))
            }
            Units::Fractional => {
                let (sign, a) = split_sign(v);
                let (whole, frac) = to_fraction(a, 64);
                format!("{sign}{}", mixed(whole, frac))
            }
        }
    }
}

fn split_sign(v: f64) -> (&'static str, f64) {
    if v < 0.0 { ("-", -v) } else { ("", v) }
}

/// Splits `a` into whole units and a reduced fraction `(numerator, denominator)` of at most
/// `1/denom` resolution. The numerator is 0 for a whole number.
fn to_fraction(a: f64, denom: u64) -> (u64, (u64, u64)) {
    let total = (a * denom as f64).round() as u64;
    let (whole, rem) = (total / denom, total % denom);
    if rem == 0 {
        return (whole, (0, 1));
    }
    let g = gcd(rem, denom);
    (whole, (rem / g, denom / g))
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

fn mixed(whole: u64, (n, d): (u64, u64)) -> String {
    match (whole, n) {
        (w, 0) => format!("{w}"),
        (0, n) => format!("{n}/{d}"),
        (w, n) => format!("{w} {n}/{d}"),
    }
}

/// The workspaces the workspace button offers.
pub const WORKSPACES: [&str; 3] = ["Drafting & Annotation", "Drafting Classic", "Minimal"];

/// The annotation scales the scale button offers.
pub const ANNO_SCALES: [&str; 14] = [
    "1:1", "1:2", "1:4", "1:5", "1:8", "1:10", "1:16", "1:20", "1:50", "1:100", "2:1", "4:1",
    "8:1", "10:1",
];

/// Polar tracking increments the settings window offers, in degrees.
pub const POLAR_INCREMENTS: [f64; 8] = [90.0, 45.0, 30.0, 22.5, 18.0, 15.0, 10.0, 5.0];

/// The status bar toggles, as `(key, menu label)`, in the order of the customization menu.
pub const STATUS_ITEMS: [(&str, &str); 12] = [
    ("model", "Model or Paper space"),
    ("grid", "Grid"),
    ("snap", "Snap Mode"),
    ("dynin", "Dynamic Input"),
    ("ortho", "Ortho Mode"),
    ("polar", "Polar Tracking"),
    ("iso", "Isometric Drafting"),
    ("otrack", "Object Snap Tracking"),
    ("osnap", "Object Snap"),
    ("lweight", "Lineweight"),
    ("transp", "Transparency"),
    ("selcycle", "Selection Cycling"),
];

/// The three isometric planes, in the order F5 cycles through them.
pub const ISO_PLANES: [&str; 3] = ["Left", "Top", "Right"];

/// Drafting settings the user can change.
#[derive(Debug, Clone, PartialEq)]
pub struct DraftSettings {
    /// Snap spacing in drawing units.
    pub snap_spacing: f64,
    /// Grid spacing in drawing units.
    pub grid_spacing: f64,
    /// Polar tracking increment in degrees.
    pub polar_increment: f64,
    /// Current isometric plane, an index into [`ISO_PLANES`].
    pub iso_plane: usize,
    /// Display units for the coordinate readout.
    pub units: Units,
    /// Index into [`WORKSPACES`].
    pub workspace: usize,
    /// Status bar toggles hidden through the customization menu, by key.
    pub hidden: Vec<String>,
    /// The Drafting Settings window is open.
    pub open: bool,
    /// Tab of the settings window: 0 snap and grid, 1 polar tracking, 2 selection.
    pub tab: usize,
    /// Text being edited in the snap spacing box.
    pub snap_text: String,
    /// Text being edited in the grid spacing box.
    pub grid_text: String,
    /// Layout that the MODEL button returns to.
    pub last_layout: usize,
}

impl Default for DraftSettings {
    fn default() -> Self {
        Self {
            snap_spacing: 0.5,
            grid_spacing: 1.0,
            polar_increment: 90.0,
            iso_plane: 1,
            units: Units::Decimal,
            workspace: 0,
            hidden: Vec::new(),
            open: false,
            tab: 0,
            snap_text: String::new(),
            grid_text: String::new(),
            last_layout: 1,
        }
    }
}

impl DraftSettings {
    /// True when the status bar toggle `key` is shown.
    #[must_use]
    pub fn shows(&self, key: &str) -> bool {
        !self.hidden.iter().any(|h| h == key)
    }

    /// Opens the settings window on a tab, with the text boxes filled from the current values.
    pub fn open_on(&mut self, tab: usize) {
        self.open = true;
        self.tab = tab;
        self.snap_text = format!("{}", self.snap_spacing);
        self.grid_text = format!("{}", self.grid_spacing);
    }

    /// Moves to the next isometric plane and returns its name.
    pub fn next_iso_plane(&mut self) -> &'static str {
        self.iso_plane = (self.iso_plane + 1) % ISO_PLANES.len();
        ISO_PLANES[self.iso_plane]
    }

    /// The directions, in degrees, of the two axes of the current isometric plane.
    #[must_use]
    pub fn iso_axes(&self) -> [f64; 2] {
        match self.iso_plane {
            0 => [90.0, 150.0],
            1 => [30.0, 150.0],
            _ => [30.0, 90.0],
        }
    }
}

/// Switches workspace: the drafting workspace keeps the ribbon and hides the menu bar, the
/// classic one adds the menu bar and tool palettes, and the minimal one collapses the ribbon.
pub fn set_workspace(a: &mut AcadState, index: usize) {
    let index = index.min(WORKSPACES.len() - 1);
    a.draft.workspace = index;
    match index {
        0 => {
            a.menubar = false;
            a.ribbon_min = false;
            a.show_palettes = false;
            a.show_navbar = true;
        }
        1 => {
            a.menubar = true;
            a.ribbon_min = false;
            a.show_palettes = true;
            a.show_navbar = true;
        }
        _ => {
            a.menubar = false;
            a.ribbon_min = true;
            a.show_palettes = false;
            a.show_navbar = false;
        }
    }
    a.notes.push(format!("Workspace: {}", WORKSPACES[index]));
}

/// Switches between Model and the last layout used, as the MODEL button does.
pub fn toggle_space(a: &mut AcadState) {
    if a.layout == 0 {
        a.layout = a.draft.last_layout.clamp(1, a.layouts.len().max(1));
    } else {
        a.draft.last_layout = a.layout;
        a.layout = 0;
    }
}

/// Fills a status bar drop-down. `kind` is `scale`, `units`, `ws` or `custom`. Returns true when
/// the user chose something and the drop-down should close.
pub fn status_popup(ui: &mut Ui, kind: &str, a: &mut AcadState) -> bool {
    let mut done = false;
    match kind {
        "scale" => {
            for s in ANNO_SCALES {
                if ui.selectable_label(a.anno_scale == s, s).clicked() {
                    a.anno_scale = s.to_string();
                    a.notes.push(format!("Annotation scale: {s}"));
                    done = true;
                }
            }
        }
        "units" => {
            for u in Units::ALL {
                if ui.selectable_label(a.draft.units == u, u.name()).clicked() {
                    a.draft.units = u;
                    a.notes.push(format!("Units: {}", u.name()));
                    done = true;
                }
            }
        }
        "ws" => {
            for (i, w) in WORKSPACES.iter().enumerate() {
                if ui.selectable_label(a.draft.workspace == i, *w).clicked() {
                    set_workspace(a, i);
                    done = true;
                }
            }
        }
        "custom" => {
            for (key, label) in STATUS_ITEMS {
                let mut on = a.draft.shows(key);
                if ui.checkbox(&mut on, label).clicked() {
                    if on {
                        a.draft.hidden.retain(|h| h != key);
                    } else {
                        a.draft.hidden.push(key.to_string());
                    }
                }
            }
        }
        _ => {}
    }
    done
}

fn parse_positive(s: &str) -> Option<f64> {
    s.trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v > 0.0)
}

/// Draws the Drafting Settings window when it is open.
pub fn settings_window(ctx: &Context, a: &mut AcadState) {
    if !a.draft.open {
        return;
    }
    let mut open = true;
    egui::Window::new("Drafting Settings")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_width(360.0)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                for (i, t) in ["Snap and Grid", "Polar Tracking", "Selection"]
                    .iter()
                    .enumerate()
                {
                    if ui.selectable_label(a.draft.tab == i, *t).clicked() {
                        a.draft.tab = i;
                    }
                }
            });
            ui.separator();
            match a.draft.tab {
                0 => {
                    ui.checkbox(&mut a.snap, "Snap On (F9)");
                    ui.horizontal(|ui| {
                        ui.label("Snap spacing");
                        let r = ui.text_edit_singleline(&mut a.draft.snap_text);
                        if r.changed() {
                            if let Some(v) = parse_positive(&a.draft.snap_text) {
                                a.draft.snap_spacing = v;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut a.iso, false, "Rectangular snap");
                        ui.radio_value(&mut a.iso, true, "Isometric snap");
                    });
                    ui.separator();
                    ui.checkbox(&mut a.grid, "Grid On (F7)");
                    ui.horizontal(|ui| {
                        ui.label("Grid spacing");
                        let r = ui.text_edit_singleline(&mut a.draft.grid_text);
                        if r.changed() {
                            if let Some(v) = parse_positive(&a.draft.grid_text) {
                                a.draft.grid_spacing = v;
                            }
                        }
                    });
                    let bad = parse_positive(&a.draft.snap_text).is_none()
                        || parse_positive(&a.draft.grid_text).is_none();
                    if bad {
                        ui.colored_label(
                            egui::Color32::from_rgb(240, 160, 120),
                            "Spacing must be a number above zero.",
                        );
                    }
                }
                1 => {
                    ui.checkbox(&mut a.polar, "Polar Tracking On (F10)");
                    ui.horizontal(|ui| {
                        ui.label("Increment angle");
                        egui::ComboBox::from_id_salt("polar_inc")
                            .selected_text(format!("{}", a.draft.polar_increment))
                            .show_ui(ui, |ui| {
                                for v in POLAR_INCREMENTS {
                                    ui.selectable_value(
                                        &mut a.draft.polar_increment,
                                        v,
                                        format!("{v}"),
                                    );
                                }
                            });
                    });
                    ui.checkbox(&mut a.otrack, "Object Snap Tracking On (F11)");
                    ui.checkbox(&mut a.ortho, "Ortho Mode On (F8)");
                }
                _ => {
                    ui.checkbox(&mut a.selcycle, "Allow selection cycling");
                    ui.checkbox(&mut a.osnap, "Object Snap On (F3)");
                    ui.checkbox(&mut a.dynin, "Enable Dynamic Input (F12)");
                }
            }
            ui.separator();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Close").clicked() {
                    a.draft.open = false;
                }
            });
        });
    if !open {
        a.draft.open = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimal_and_scientific() {
        assert_eq!(Units::Decimal.format(1234.5), "1234.5000");
        assert_eq!(Units::Scientific.format(1234.5), "1.2345E3");
    }

    #[test]
    fn architectural_uses_feet_inches_and_fractions() {
        assert_eq!(Units::Architectural.format(30.5), "2'-6 1/2\"");
        assert_eq!(Units::Architectural.format(24.0), "2'-0\"");
        assert_eq!(Units::Architectural.format(-0.25), "-0'-1/4\"");
    }

    #[test]
    fn engineering_uses_feet_and_decimal_inches() {
        assert_eq!(Units::Engineering.format(30.5), "2'-6.5000\"");
    }

    #[test]
    fn fractional_mixes_whole_and_fraction() {
        assert_eq!(Units::Fractional.format(3.75), "3 3/4");
        assert_eq!(Units::Fractional.format(2.0), "2");
        assert_eq!(Units::Fractional.format(0.5), "1/2");
    }

    #[test]
    fn iso_plane_cycles_left_top_right() {
        let mut d = DraftSettings::default();
        assert_eq!(ISO_PLANES[d.iso_plane], "Top");
        assert_eq!(d.next_iso_plane(), "Right");
        assert_eq!(d.next_iso_plane(), "Left");
        assert_eq!(d.next_iso_plane(), "Top");
        assert_eq!(d.iso_axes(), [30.0, 150.0]);
    }

    #[test]
    fn workspace_switch_changes_chrome() {
        let mut a = AcadState::default();
        set_workspace(&mut a, 1);
        assert!(a.menubar && a.show_palettes);
        set_workspace(&mut a, 2);
        assert!(a.ribbon_min && !a.show_navbar);
        set_workspace(&mut a, 0);
        assert!(!a.menubar && !a.ribbon_min && a.show_navbar);
    }

    #[test]
    fn hidden_toggles_are_remembered() {
        let mut d = DraftSettings::default();
        assert!(d.shows("grid"));
        d.hidden.push("grid".into());
        assert!(!d.shows("grid"));
    }
}
