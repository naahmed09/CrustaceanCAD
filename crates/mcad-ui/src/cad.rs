//! The drafting workspace chrome: title bar with the application menu and quick access toolbar,
//! optional menu bar, tabbed ribbon, drawing tabs, command line and status bar, plus the
//! navigation widgets drawn over the drawing (view cube and navigation bar).
//!
//! The arrangement follows the long-standing conventions of 2D drafting programs so that someone
//! used to them finds every control where they expect it: the same tab names, the same panel
//! names and order, the same status bar toggles, the same function keys, and the same command
//! names and short aliases. The artwork, colours and wording of the interface are our own.

use crate::icons;
use crate::shell::ShellState;
use egui::{
    Align2, Color32, Context, FontId, Frame, Margin, Painter, Pos2, Rect, Response, Sense, Stroke,
    Ui, pos2, vec2,
};

// ---- colours (our own palette) --------------------------------------------------------------

/// Title bar, tab row, status bar and command line.
pub const BAR: Color32 = Color32::from_rgb(45, 52, 64);
/// Ribbon body.
pub const RIBBON: Color32 = Color32::from_rgb(58, 67, 82);
/// Panel title strip at the bottom of each ribbon panel.
pub const PANEL_TITLE: Color32 = Color32::from_rgb(50, 58, 72);
/// Drawing area background in model space.
pub const VIEWPORT: Color32 = Color32::from_rgb(33, 40, 48);
/// Text on bars.
pub const TEXT: Color32 = Color32::from_rgb(222, 226, 233);
/// Dim text.
pub const TEXT_DIM: Color32 = Color32::from_rgb(150, 160, 176);
/// Highlight for the active toggle or tab.
pub const ACCENT: Color32 = Color32::from_rgb(72, 150, 232);
const HOVER: Color32 = Color32::from_rgb(86, 99, 120);
const PRESS: Color32 = Color32::from_rgb(64, 118, 190);
const EDGE: Color32 = Color32::from_rgb(33, 39, 49);
const LINE: Color32 = Color32::from_rgb(82, 93, 112);

const TITLE_H: f32 = 32.0;
const TAB_H: f32 = 24.0;
const RIB_H: f32 = 106.0;
const DOC_H: f32 = 26.0;
const ROW_H: f32 = 24.0;
const STATUS_H: f32 = 26.0;

/// Names of the ribbon tabs, in order.
pub const TAB_NAMES: [&str; 11] = [
    "Home",
    "Insert",
    "Annotate",
    "Parametric",
    "View",
    "Manage",
    "Output",
    "Add-ins",
    "Collaborate",
    "Express Tools",
    "Featured Apps",
];

/// Short names for commands, in the order of the default alias file of long-standing drafting
/// programs. Installed on the command session by the application.
pub const ALIASES: &[(&str, &str)] = &[
    ("ED", "DDEDIT"),
    ("TE", "TABLEDIT"),
    ("A", "ARC"),
    ("AR", "ARRAY"),
    ("B", "BLOCK"),
    ("BR", "BREAK"),
    ("C", "CIRCLE"),
    ("CHA", "CHAMFER"),
    ("CO", "COPY"),
    ("CP", "COPY"),
    ("D", "DIMSTYLE"),
    ("DAL", "DIMALIGNED"),
    ("DAN", "DIMANGULAR"),
    ("DDI", "DIMDIAMETER"),
    ("DI", "DIST"),
    ("DIMDIA", "DIMDIAMETER"),
    ("DLI", "DIMLINEAR"),
    ("DRA", "DIMRADIUS"),
    ("DT", "TEXT"),
    ("E", "ERASE"),
    ("EX", "EXTEND"),
    ("EXIT", "QUIT"),
    ("F", "FILLET"),
    ("G", "GROUP"),
    ("H", "HATCH"),
    ("I", "INSERT"),
    ("J", "JOIN"),
    ("LA", "LAYER"),
    ("LE", "QLEADER"),
    ("LI", "LIST"),
    ("LT", "LINETYPE"),
    ("M", "MOVE"),
    ("MA", "MATCHPROP"),
    ("MI", "MIRROR"),
    ("ML", "MLINE"),
    ("MT", "MTEXT"),
    ("O", "OFFSET"),
    ("P", "PAN"),
    ("PE", "PEDIT"),
    ("PR", "PROPERTIES"),
    ("RO", "ROTATE"),
    ("S", "STRETCH"),
    ("SC", "SCALE"),
    ("ST", "STYLE"),
    ("T", "MTEXT"),
    ("TR", "TRIM"),
    ("X", "EXPLODE"),
    ("Z", "ZOOM"),
    ("MS", "MSPACE"),
    ("PS", "PSPACE"),
    ("OS", "OSNAP"),
    ("DS", "DSETTINGS"),
    ("MV", "MVIEW"),
    ("MS", "MSPACE"),
    ("PS", "PSPACE"),
    ("SE", "DSETTINGS"),
    ("ID", "ID"),
    ("PU", "PURGE"),
    ("RE", "REGEN"),
    ("U", "UNDO"),
    ("UN", "UNITS"),
    ("PLOT", "PLOT"),
    ("QS", "QSAVE"),
    ("CTRL+Z", "UNDO"),
];

// ---- ribbon content -----------------------------------------------------------------------------
//
// One panel is a title and a list of items separated by `;`. An item is `KIND|Label|COMMAND|icon`
// with an optional fifth field `v` for a button that has a drop-down. KIND is `L` for a large
// button, `S` for a small button with a label (stacked three to a column), and `I` for an
// icon-only button (stacked three to a column). `LAYERS` and `PROPS` stand for the layer and
// property drop-down groups.

type PanelSpec = (&'static str, &'static str);

const HOME: &[PanelSpec] = &[
    (
        "Draw",
        "L|Line|LINE|line;L|Polyline|PLINE|pline;L|Circle|CIRCLE|circle|v;L|Arc|ARC|arc|v;I|Rectangle|RECTANG|rect;I|Hatch|HATCH|hatch|v;I|Table|TABLE|table;I|Ellipse|ELLIPSE|ellipse;I|Polygon|POLYGON|polygon;I|Spline|SPLINE|spline",
    ),
    (
        "Modify",
        "S|Move|MOVE|move;S|Copy|COPY|copy;S|Stretch|STRETCH|stretch;S|Rotate|ROTATE|rotate;S|Mirror|MIRROR|mirror;S|Scale|SCALE|scale;S|Trim|TRIM|trim|v;S|Fillet|FILLET|fillet|v;S|Array|ARRAY|array|v;I|Erase|ERASE|erase;I|Explode|EXPLODE|explode;I|Offset|OFFSET|offset",
    ),
    (
        "Annotation",
        "L|Text|MTEXT|text|v;L|Dimension|DIMLINEAR|dim|v;S|Leader|MLEADER|leader|v;S|Table|TABLE|table;S|Annotate|ANNOTATIONMONITOR|attrib|v",
    ),
    ("Layers", "L|Layer Properties|LAYER|layers;LAYERS"),
    (
        "Block",
        "L|Insert|INSERT|insert|v;S|Create|BLOCK|block;S|Edit|BEDIT|editblock;S|Edit Attributes|EATTEDIT|attrib|v",
    ),
    ("Properties", "L|Match Properties|MATCHPROP|match;PROPS"),
    (
        "Groups",
        "L|Group|GROUP|group|v;S|Ungroup|UNGROUP|ungroup;S|Select Group|GROUPSELECT|selcycle",
    ),
    (
        "Utilities",
        "L|Measure|MEASUREGEOM|measure|v;S|Quick Calc|QUICKCALC|calc",
    ),
    (
        "Clipboard",
        "L|Paste|PASTECLIP|paste|v;S|Cut|CUTCLIP|cut;S|Copy Clip|COPYCLIP|copy",
    ),
    ("View", "L|Base|BASE|navcube|v"),
];

const INSERT: &[PanelSpec] = &[
    (
        "Block",
        "L|Insert|INSERT|insert|v;S|Create Block|BLOCK|block;S|Edit Block|BEDIT|editblock;S|Edit Attributes|EATTEDIT|attrib|v",
    ),
    (
        "Block Definition",
        "L|Define Attributes|ATTDEF|attrib;S|Block Editor|BEDIT|editblock;S|Manage Attributes|BATTMAN|list;S|Write Block|WBLOCK|save",
    ),
    (
        "Reference",
        "L|Attach|ATTACH|xref;S|Clip|CLIP|trim;S|Adjust|IMAGEADJUST|scale;S|Frames|FRAME|rect",
    ),
    ("Import", "L|Import|IMPORT|open"),
    (
        "Data",
        "L|Data Extraction|DATAEXTRACTION|table;S|Link Data|DATALINK|xref",
    ),
    ("Linking & Extraction", "L|Link Data|DATALINK|xref"),
    ("Location", "L|Set Location|GEOGRAPHICLOCATION|point|v"),
];

const ANNOTATE: &[PanelSpec] = &[
    (
        "Text",
        "L|Multiline Text|MTEXT|mtext|v;S|Single Line|TEXT|text;S|Edit Text|DDEDIT|text;S|Find|FIND|search;S|Spell Check|SPELL|text",
    ),
    (
        "Dimensions",
        "L|Dimension|DIMLINEAR|dim|v;S|Linear|DIMLINEAR|dim;S|Aligned|DIMALIGNED|dim;S|Radius|DIMRADIUS|dim;S|Diameter|DIMDIAMETER|dim;S|Angular|DIMANGULAR|dim;S|Continue|DIMCONTINUE|dim;S|Baseline|DIMBASELINE|dim;S|Update|DIMSTYLE|dim",
    ),
    (
        "Leaders",
        "L|Multileader|MLEADER|leader|v;S|Add Leader|MLEADEREDIT|leader;S|Align|MLEADERALIGN|leader",
    ),
    ("Tables", "L|Table|TABLE|table;S|Edit Cell|TABLEDIT|table"),
    (
        "Markup",
        "L|Revision Cloud|REVCLOUD|cloud|v;S|Wipeout|WIPEOUT|rect",
    ),
    (
        "Annotation Scaling",
        "L|Add/Delete Scales|OBJECTSCALE|scale;S|Sync Scale Positions|SCALELISTEDIT|list",
    ),
];

const PARAMETRIC: &[PanelSpec] = &[
    (
        "Geometric",
        "L|Auto Constrain|AUTOCONSTRAIN|polar;S|Coincident|GCCOINCIDENT|point;S|Collinear|GCCOLLINEAR|line;S|Concentric|GCCONCENTRIC|circle;S|Fixed|GCFIXED|point;S|Parallel|GCPARALLEL|line;S|Perpendicular|GCPERPENDICULAR|ortho;S|Horizontal|GCHORIZONTAL|line;S|Vertical|GCVERTICAL|line;S|Tangent|GCTANGENT|circle;S|Smooth|GCSMOOTH|arc;S|Symmetric|GCSYMMETRIC|mirror;S|Equal|GCEQUAL|dist",
    ),
    (
        "Dimensional",
        "L|Linear|DCLINEAR|dim;S|Aligned|DCALIGNED|dim;S|Horizontal|DCHORIZONTAL|dim;S|Vertical|DCVERTICAL|dim;S|Radius|DCRADIUS|dim;S|Diameter|DCDIAMETER|dim;S|Angular|DCANGULAR|dim",
    ),
    (
        "Manage",
        "L|Delete Constraints|DELCONSTRAINT|erase;S|Parameters Manager|PARAMETERS|list",
    ),
    (
        "Constraint Bars",
        "L|Show All|SHOWCONSTRAINTS|props;S|Hide All|HIDECONSTRAINTS|props;S|Toggle|CONSTRAINTBAR|props",
    ),
];

const VIEW: &[PanelSpec] = &[
    (
        "Viewport Tools",
        "L|UCS Icon|UCSICON|polar;S|Cursor|CURSORSIZE|point;S|Grid|GRID|grid;S|Navigation Bar|NAVBAR|panels;S|Nav Cube|NAVVCUBE|navcube",
    ),
    (
        "Named Views",
        "L|View Manager|VIEW|navcube;S|Top|VIEW3D TOP|navcube;S|Bottom|VIEW3D BOTTOM|navcube;S|Front|VIEW3D FRONT|navcube",
    ),
    (
        "Model Viewports",
        "L|Named|VPORTS|panels;S|Join|VPJOIN|join",
    ),
    (
        "Palettes",
        "L|Properties|PROPERTIES|props;S|Tool Palettes|TOOLPALETTES|panels;S|Sheet Set Manager|SSM|table;S|Layers|LAYER|layers",
    ),
    (
        "Interface",
        "L|Switch Windows|WINDOWSWITCH|panels;S|File Tabs|FILETAB|panels;S|Layout Tabs|LAYOUTTAB|panels",
    ),
];

const MANAGE: &[PanelSpec] = &[
    (
        "Action Recorder",
        "L|Record|ACTRECORD|point;S|Play|ACTPLAY|zoom;S|Manage Actions|ACTMANAGER|list",
    ),
    (
        "Customization",
        "L|User Interface|CUI|gear;S|Tool Palettes|TOOLPALETTES|panels;S|Edit Aliases|ALIASEDIT|list",
    ),
    (
        "Applications",
        "L|Load Application|APPLOAD|open;S|Run Script|SCRIPT|calc",
    ),
    (
        "CAD Standards",
        "L|Configure|STANDARDS|list;S|Check|CHECKSTANDARDS|match",
    ),
    (
        "Cleanup",
        "L|Purge|PURGE|erase;S|Audit|AUDIT|match;S|Recover|RECOVER|open",
    ),
];

const OUTPUT: &[PanelSpec] = &[
    (
        "Plot",
        "L|Plot|PLOT|plot;S|Preview|PREVIEW|zoom;S|Batch Plot|PUBLISH|table;S|View Plot and Publish Details|PLOTDETAILS|list",
    ),
    (
        "Export to PDF",
        "L|Export|EXPORTPDF|pdf|v;S|Page Setup|PAGESETUP|gear",
    ),
    (
        "Export",
        "L|Export|EXPORT|saveas|v;S|SVG|SVGOUT|save;S|PNG|PNGOUT|save;S|DXF|DXFOUT|save",
    ),
];

const ADDINS: &[PanelSpec] = &[(
    "Content",
    "L|Load Application|APPLOAD|open;S|Run Script|SCRIPT|calc",
)];

const COLLAB: &[PanelSpec] = &[
    (
        "Share",
        "L|Share|SHARE|cloud;S|Share Design View|SHAREVIEW|navcube",
    ),
    (
        "Compare",
        "L|Compare|COMPARE|match;S|Compare Settings|COMPARESETTINGS|gear",
    ),
    ("Conflicts", "L|Review Conflicts|CONFLICTS|list"),
];

const EXPRESS: &[PanelSpec] = &[
    ("Blocks", "L|Explode Attributes|BURST|explode"),
    (
        "Text",
        "L|Explode Text|TXTEXP|text;S|Convert Text|TCASE|text",
    ),
    (
        "Layers",
        "L|Layer Manager|LMAN|layers;S|Layer Walk|LAYWALK|layers",
    ),
];

const FEATURED: &[PanelSpec] = &[("Featured Apps", "L|Browse Apps|APPSTORE|cloud")];

fn tab_panels(i: usize) -> &'static [PanelSpec] {
    match i {
        0 => HOME,
        1 => INSERT,
        2 => ANNOTATE,
        3 => PARAMETRIC,
        4 => VIEW,
        5 => MANAGE,
        6 => OUTPUT,
        7 => ADDINS,
        8 => COLLAB,
        9 => EXPRESS,
        _ => FEATURED,
    }
}

/// Every command named by a ribbon button, so the application can tell a command we know of but
/// have not built from one that does not exist.
#[must_use]
pub fn ribbon_commands() -> Vec<String> {
    let mut out = Vec::new();
    for t in 0..TAB_NAMES.len() {
        for (_, spec) in tab_panels(t) {
            for item in spec.split(';') {
                let f: Vec<&str> = item.split('|').collect();
                if f.len() >= 3 {
                    out.push(f[2].to_string());
                }
            }
        }
    }
    out
}

/// The commands in the drop-down under a split button, as `(label, command)`.
fn alternates(cmd: &str) -> &'static [(&'static str, &'static str)] {
    match cmd {
        "CIRCLE" => &[
            ("Center, Radius", "CIRCLE"),
            ("Center, Diameter", "_CIRCLED"),
            ("2-Point", "_CIRCLE2P"),
            ("3-Point", "_CIRCLE3P"),
            ("Tan, Tan, Radius", "CIRCLE"),
        ],
        "ARC" => &[
            ("3-Point", "ARC"),
            ("Start, Center, End", "_ARCSCE"),
            ("Start, End, Radius", "_ARCSER"),
            ("Center, Start, End", "_ARCCSE"),
        ],
        "TRIM" => &[("Trim", "TRIM"), ("Extend", "EXTEND")],
        "FILLET" => &[
            ("Fillet", "FILLET"),
            ("Chamfer", "CHAMFER"),
            ("Blend Curves", "BLEND"),
        ],
        "ARRAY" => &[
            ("Rectangular Array", "ARRAYRECT"),
            ("Path Array", "ARRAYPATH"),
            ("Polar Array", "ARRAYPOLAR"),
        ],
        "DIMLINEAR" => &[
            ("Linear", "DIMLINEAR"),
            ("Aligned", "DIMALIGNED"),
            ("Angular", "DIMANGULAR"),
            ("Radius", "DIMRADIUS"),
            ("Diameter", "DIMDIAMETER"),
            ("Ordinate", "DIMORDINATE"),
        ],
        "MTEXT" => &[("Multiline Text", "MTEXT"), ("Single Line Text", "TEXT")],
        "INSERT" => &[
            ("Insert Block...", "INSERT"),
            ("Recent Blocks...", "INSERT"),
        ],
        "HATCH" => &[
            ("Hatch", "HATCH"),
            ("Gradient", "GRADIENT"),
            ("Boundary", "BOUNDARY"),
        ],
        "PASTECLIP" => &[
            ("Paste", "PASTECLIP"),
            ("Paste as Block", "PASTEBLOCK"),
            ("Paste to Original Coordinates", "PASTEORIG"),
        ],
        "MEASUREGEOM" => &[
            ("Distance", "DIST"),
            ("Radius", "MEASUREGEOM"),
            ("Angle", "MEASUREGEOM"),
            ("Area", "AREA"),
        ],
        "GROUP" => &[("Group", "GROUP"), ("Ungroup", "UNGROUP")],
        _ => &[],
    }
}

// ---- state --------------------------------------------------------------------------------------

/// What the chrome remembers between frames.
#[derive(Debug)]
pub struct CadState {
    /// The application menu is open.
    pub menu_open: bool,
    /// The classic menu bar is shown under the title bar.
    pub menubar: bool,
    /// The ribbon is collapsed to its tab row.
    pub ribbon_min: bool,
    /// Open drawing tabs. Index 0 is the Start tab.
    pub docs: Vec<String>,
    /// Index of the active tab.
    pub active_doc: usize,
    /// 0 is Model, then the layouts.
    pub layout: usize,
    /// Layout names.
    pub layouts: Vec<String>,
    /// Grid display (F7).
    pub grid: bool,
    /// Snap mode (F9).
    pub snap: bool,
    /// Ortho mode (F8).
    pub ortho: bool,
    /// Polar tracking (F10).
    pub polar: bool,
    /// Object snap (F3).
    pub osnap: bool,
    /// Object snap tracking (F11).
    pub otrack: bool,
    /// Dynamic input (F12).
    pub dynin: bool,
    /// Lineweight display.
    pub lweight: bool,
    /// Transparency display.
    pub transp: bool,
    /// Selection cycling.
    pub selcycle: bool,
    /// Isometric drafting.
    pub iso: bool,
    /// The tool palettes panel is shown.
    pub show_palettes: bool,
    /// Current layer name.
    pub current_layer: String,
    /// Names of the layers.
    pub layer_names: Vec<String>,
    /// Hand tool active on the navigation bar.
    pub pan_mode: bool,
    /// Orbit tool active on the navigation bar: dragging turns the view.
    pub orbit_mode: bool,
    /// The navigation wheel is open.
    pub wheel: bool,
    /// Lines for the command line, from the chrome (for example, "not available in the browser").
    pub notes: Vec<String>,
    /// Cursor position in world units, for the status bar.
    pub cursor: [f64; 2],
    /// Index of the visual style label in the viewport.
    pub visual_style: usize,
    /// Name of the open drop-down, if any.
    pub popup: Option<String>,
    /// Whether the view cube is shown.
    pub show_navcube: bool,
    /// Whether the navigation bar is shown.
    pub show_navbar: bool,
    /// Whether the command line is shown.
    pub show_cmdline: bool,
    /// Annotation scale label.
    pub anno_scale: String,
    /// Snap and grid spacing, polar increment, units, workspace and the settings window.
    pub draft: crate::drafting::DraftSettings,
    /// Layers and object properties: the manager, the palette and the drop-down values.
    pub props: crate::layers_ui::PropsUi,
}

impl Default for CadState {
    fn default() -> Self {
        Self {
            menu_open: false,
            menubar: false,
            ribbon_min: false,
            docs: vec!["Start".to_string(), "Drawing1".to_string()],
            active_doc: 1,
            layout: 0,
            layouts: vec!["Layout1".to_string(), "Layout2".to_string()],
            grid: true,
            snap: false,
            ortho: false,
            polar: false,
            osnap: true,
            otrack: false,
            dynin: true,
            lweight: false,
            transp: false,
            selcycle: false,
            iso: false,
            show_palettes: false,
            current_layer: "0".to_string(),
            layer_names: vec!["0".to_string()],
            pan_mode: false,
            orbit_mode: false,
            wheel: false,
            notes: Vec::new(),
            cursor: [0.0, 0.0],
            visual_style: 0,
            popup: None,
            show_navcube: true,
            show_navbar: true,
            show_cmdline: true,
            anno_scale: "1:1".to_string(),
            draft: crate::drafting::DraftSettings::default(),
            props: crate::layers_ui::PropsUi::default(),
        }
    }
}

impl CadState {
    /// Toggles the setting behind a function key, if the key is one. Returns the line the command
    /// line should show, as `<Grid off>`.
    pub fn function_key(&mut self, key: egui::Key) -> Option<String> {
        let (name, flag) = match key {
            egui::Key::F3 => ("Object Snap", &mut self.osnap),
            egui::Key::F7 => ("Grid", &mut self.grid),
            egui::Key::F8 => ("Ortho", &mut self.ortho),
            egui::Key::F9 => ("Snap", &mut self.snap),
            egui::Key::F10 => ("Polar", &mut self.polar),
            egui::Key::F11 => ("Object Snap Tracking", &mut self.otrack),
            egui::Key::F12 => ("Dynamic Input", &mut self.dynin),
            egui::Key::F5 => {
                let plane = self.draft.next_iso_plane();
                return Some(format!("<Isoplane {plane}>"));
            }
            _ => return None,
        };
        *flag = !*flag;
        let state = if *flag { "on" } else { "off" };
        Some(format!("<{name} {state}>"))
    }
}

// ---- style --------------------------------------------------------------------------------------

/// Installs the dark look for every egui widget.
pub fn apply_style(ctx: &Context) {
    ctx.style_mut(|s| {
        let v = &mut s.visuals;
        *v = egui::Visuals::dark();
        v.panel_fill = BAR;
        v.window_fill = Color32::from_rgb(52, 60, 74);
        v.extreme_bg_color = Color32::from_rgb(30, 35, 44);
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = PRESS;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
        v.widgets.inactive.weak_bg_fill = Color32::from_rgb(62, 72, 90);
        v.widgets.hovered.weak_bg_fill = HOVER;
        v.window_stroke = Stroke::new(1.0_f32, LINE);
        s.spacing.item_spacing = vec2(6.0, 2.0);
        s.spacing.button_padding = vec2(6.0, 2.0);
        s.text_styles
            .insert(egui::TextStyle::Body, FontId::proportional(12.5));
        s.text_styles
            .insert(egui::TextStyle::Button, FontId::proportional(12.5));
    });
}

// ---- small helpers --------------------------------------------------------------------------------

fn text_w(ui: &Ui, s: &str, size: f32) -> f32 {
    ui.painter()
        .layout_no_wrap(s.to_string(), FontId::proportional(size), Color32::WHITE)
        .size()
        .x
}

fn hit(ui: &mut Ui, rect: Rect, key: &str) -> Response {
    ui.interact(rect, ui.id().with(key), Sense::click())
}

fn hover_bg(p: &Painter, rect: Rect, r: &Response, on: bool) {
    if r.is_pointer_button_down_on() {
        p.rect_filled(rect, 2.0, PRESS);
    } else if on {
        p.rect_filled(rect, 2.0, Color32::from_rgb(52, 112, 186));
    } else if r.hovered() {
        p.rect_filled(rect, 2.0, HOVER);
        p.rect_stroke(
            rect,
            2.0,
            Stroke::new(1.0_f32, Color32::from_rgb(120, 136, 160)),
            egui::StrokeKind::Inside,
        );
    }
}

fn caret(p: &Painter, c: Pos2, col: Color32) {
    p.add(egui::Shape::convex_polygon(
        vec![
            c + vec2(-3.0, -1.5),
            c + vec2(3.0, -1.5),
            c + vec2(0.0, 2.0),
        ],
        col,
        Stroke::NONE,
    ));
}

struct Spec<'a> {
    kind: &'a str,
    label: &'a str,
    cmd: &'a str,
    icon: &'a str,
    drop: bool,
}

fn parse(item: &str) -> Spec<'_> {
    let f: Vec<&str> = item.split('|').collect();
    Spec {
        kind: f.first().copied().unwrap_or(""),
        label: f.get(1).copied().unwrap_or(""),
        cmd: f.get(2).copied().unwrap_or(""),
        icon: f.get(3).copied().unwrap_or(""),
        drop: f.get(4).is_some(),
    }
}

// ---- title bar, menu bar, tabs -----------------------------------------------------------------

/// Draws everything above the drawing area: title bar, menu bar, ribbon tabs, ribbon and
/// drawing tabs. Commands the user chose are queued in `st.commands`.
pub fn top(ctx: &Context, st: &mut ShellState, title: &str) {
    st.button_rects.clear();
    title_bar(ctx, st, title);
    if st.cad.menubar {
        menu_bar(ctx, st);
    }
    ribbon_tabs(ctx, st);
    if !st.cad.ribbon_min {
        ribbon_body(ctx, st);
    }
    doc_tabs(ctx, st);
    app_menu(ctx, st);
    popups(ctx, st);
    crate::drafting::settings_window(ctx, &mut st.cad);
}

/// The app mark: a mechanical crab claw drawn as white technical line art, centred on `c`.
/// `r` is the half-size of the tile it sits on.
fn logo_mark(p: &egui::Painter, c: Pos2, r: f32) {
    let white = Color32::WHITE;
    let stroke = egui::Stroke::new((r * 0.15).max(1.2), white);
    // The artwork is drawn on a 1024-unit canvas, tilted 12 degrees, then scaled to the tile.
    let k = r * 2.0 / 1060.0;
    let (sn, cs) = (-12.0f32.to_radians()).sin_cos();
    let tf = |x: f32, y: f32| {
        let (dx, dy) = (x - 560.0, y - 470.0);
        c + vec2((dx * cs - dy * sn) * k, (dx * sn + dy * cs) * k)
    };
    let bez = |pts: &mut Vec<Pos2>, q: [(f32, f32); 4]| {
        for i in 0..=10 {
            let t = i as f32 / 10.0;
            let u = 1.0 - t;
            let x = u * u * u * q[0].0
                + 3.0 * u * u * t * q[1].0
                + 3.0 * u * t * t * q[2].0
                + t * t * t * q[3].0;
            let y = u * u * u * q[0].1
                + 3.0 * u * u * t * q[1].1
                + 3.0 * u * t * t * q[2].1
                + t * t * t * q[3].1;
            pts.push(tf(x, y));
        }
    };
    // Palm.
    let palm: Vec<Pos2> = (0..32)
        .map(|i| {
            let a = std::f32::consts::TAU * i as f32 / 32.0;
            tf(500.0 + 200.0 * a.cos(), 640.0 + 170.0 * a.sin())
        })
        .collect();
    p.add(egui::Shape::closed_line(palm, stroke));
    // Fixed finger.
    let mut fix = Vec::new();
    bez(
        &mut fix,
        [
            (340.0, 560.0),
            (300.0, 400.0),
            (360.0, 250.0),
            (500.0, 150.0),
        ],
    );
    bez(
        &mut fix,
        [
            (500.0, 150.0),
            (490.0, 260.0),
            (520.0, 350.0),
            (600.0, 440.0),
        ],
    );
    fix.push(tf(560.0, 640.0));
    p.add(egui::Shape::closed_line(fix, stroke));
    // Hinged jaw.
    let mut dac = Vec::new();
    bez(
        &mut dac,
        [
            (610.0, 480.0),
            (740.0, 440.0),
            (830.0, 330.0),
            (790.0, 140.0),
        ],
    );
    bez(
        &mut dac,
        [
            (790.0, 140.0),
            (760.0, 280.0),
            (690.0, 350.0),
            (540.0, 400.0),
        ],
    );
    p.add(egui::Shape::closed_line(dac, stroke));
    p.circle_filled(tf(610.0, 470.0), r * 0.16, white);
}

fn title_bar(ctx: &Context, st: &mut ShellState, title: &str) {
    egui::TopBottomPanel::top("cad_title")
        .exact_height(TITLE_H)
        .frame(Frame::new().fill(BAR))
        .show(ctx, |ui| {
            let full = ui.max_rect();
            let p = ui.painter().clone();
            // Application button: a rounded tile with our own mark.
            let app = Rect::from_min_size(full.min + vec2(4.0, 3.0), vec2(26.0, 26.0));
            let r = hit(ui, app, "appbtn").on_hover_text("Application menu");
            p.rect_filled(
                app,
                5.0,
                if r.hovered() {
                    Color32::from_rgb(40, 110, 200)
                } else {
                    ACCENT
                },
            );
            logo_mark(&p, app.center(), 12.0);
            if r.clicked() {
                st.cad.menu_open = !st.cad.menu_open;
            }
            // Quick access toolbar.
            let mut x = app.max.x + 8.0;
            for (icon, tip, cmd) in [
                ("new", "New", "NEW"),
                ("open", "Open", "OPEN"),
                ("save", "Save", "QSAVE"),
                ("saveas", "Save As", "SAVEAS"),
                ("plot", "Plot", "PLOT"),
                ("undo", "Undo", "UNDO"),
                ("redo", "Redo", "REDO"),
            ] {
                let b = Rect::from_min_size(pos2(x, full.min.y + 5.0), vec2(22.0, 22.0));
                let r = hit(ui, b, tip).on_hover_text(tip);
                hover_bg(&p, b, &r, false);
                icons::draw(&p, b.shrink(3.0), icon);
                if r.clicked() {
                    st.commands.push(cmd.to_string());
                }
                x += 24.0;
            }
            // Customize quick access toolbar arrow.
            let cb = Rect::from_min_size(pos2(x, full.min.y + 5.0), vec2(14.0, 22.0));
            let r = hit(ui, cb, "qat-drop").on_hover_text("Customize Quick Access Toolbar");
            hover_bg(&p, cb, &r, false);
            caret(&p, cb.center(), TEXT);
            if r.clicked() {
                st.cad.popup = Some("qat".to_string());
                st.popup_anchor = Some(pos2(cb.min.x, cb.max.y));
            }
            // Title in the centre.
            let full_title = format!(
                "{title}  [{}]",
                st.cad
                    .docs
                    .get(st.cad.active_doc)
                    .map_or("Drawing1", String::as_str)
            );
            p.text(
                pos2(full.center().x, full.center().y),
                Align2::CENTER_CENTER,
                full_title,
                FontId::proportional(13.0),
                TEXT,
            );
            // Search box and help on the right. There is no sign-in: the app works without an account.
            let help =
                Rect::from_min_size(pos2(full.max.x - 30.0, full.min.y + 5.0), vec2(22.0, 22.0));
            let r = hit(ui, help, "help").on_hover_text("Help (F1)");
            hover_bg(&p, help, &r, false);
            icons::draw(&p, help.shrink(3.0), "help");
            if r.clicked() {
                st.commands.push("HELP".to_string());
            }
            let search = Rect::from_min_size(
                pos2(help.min.x - 220.0, full.min.y + 5.0),
                vec2(212.0, 22.0),
            );
            p.rect_filled(search, 2.0, Color32::from_rgb(34, 40, 50));
            p.rect_stroke(
                search,
                2.0,
                Stroke::new(1.0_f32, LINE),
                egui::StrokeKind::Inside,
            );
            p.text(
                search.min + vec2(8.0, 11.0),
                Align2::LEFT_CENTER,
                "Type a keyword or phrase",
                FontId::proportional(12.0),
                TEXT_DIM,
            );
            icons::draw(
                &p,
                Rect::from_min_size(search.max - vec2(20.0, 19.0), vec2(16.0, 16.0)),
                "search",
            );
        });
}

/// The classic pull-down menus, as `(menu, entries)`. A `-` entry is a separator.
fn classic_menus() -> Vec<(&'static str, Vec<(&'static str, &'static str)>)> {
    vec![
        (
            "File",
            vec![
                ("New...", "NEW"),
                ("Open...", "OPEN"),
                ("Save", "QSAVE"),
                ("Save As...", "SAVEAS"),
                ("-", ""),
                ("Plot...", "PLOT"),
                ("Export...", "EXPORT"),
                ("-", ""),
                ("Close", "CLOSE"),
                ("Exit", "QUIT"),
            ],
        ),
        (
            "Edit",
            vec![
                ("Undo", "UNDO"),
                ("Redo", "REDO"),
                ("-", ""),
                ("Cut", "CUTCLIP"),
                ("Copy", "COPYCLIP"),
                ("Paste", "PASTECLIP"),
                ("-", ""),
                ("Select All", "AI_SELALL"),
            ],
        ),
        (
            "View",
            vec![
                ("Regen", "REGEN"),
                ("Zoom Extents", "ZOOM E"),
                ("Zoom Window", "ZOOM W"),
                ("Pan", "PAN"),
                ("-", ""),
                ("Named Views...", "VIEW"),
                ("Toolbars", "TOOLBAR"),
            ],
        ),
        (
            "Insert",
            vec![
                ("Block...", "INSERT"),
                ("DWG Reference...", "XATTACH"),
                ("Image Reference...", "IMAGEATTACH"),
                ("Field...", "FIELD"),
            ],
        ),
        (
            "Format",
            vec![
                ("Layer...", "LAYER"),
                ("Color...", "COLOR"),
                ("Linetype...", "LINETYPE"),
                ("Lineweight...", "LWEIGHT"),
                ("Text Style...", "STYLE"),
                ("Dimension Style...", "DIMSTYLE"),
                ("Table Style...", "TABLESTYLE"),
                ("Units...", "UNITS"),
            ],
        ),
        (
            "Tools",
            vec![
                ("Properties", "PROPERTIES"),
                ("Tool Palettes", "TOOLPALETTES"),
                ("Command Line", "COMMANDLINE"),
                ("-", ""),
                ("Drafting Settings...", "DSETTINGS"),
                ("Options...", "OPTIONS"),
            ],
        ),
        (
            "Draw",
            vec![
                ("Line", "LINE"),
                ("Ray", "RAY"),
                ("Construction Line", "XLINE"),
                ("Polyline", "PLINE"),
                ("Polygon", "POLYGON"),
                ("Rectangle", "RECTANG"),
                ("Arc", "ARC"),
                ("Circle", "CIRCLE"),
                ("Spline", "SPLINE"),
                ("Ellipse", "ELLIPSE"),
                ("-", ""),
                ("Block", "BLOCK"),
                ("Point", "POINT"),
                ("Hatch...", "HATCH"),
                ("Table...", "TABLE"),
                ("Text", "MTEXT"),
            ],
        ),
        (
            "Dimension",
            vec![
                ("Linear", "DIMLINEAR"),
                ("Aligned", "DIMALIGNED"),
                ("Radius", "DIMRADIUS"),
                ("Diameter", "DIMDIAMETER"),
                ("Angle", "DIMANGULAR"),
                ("Baseline", "DIMBASELINE"),
                ("Continue", "DIMCONTINUE"),
                ("Leader", "QLEADER"),
                ("-", ""),
                ("Dimension Style...", "DIMSTYLE"),
            ],
        ),
        (
            "Modify",
            vec![
                ("Properties", "PROPERTIES"),
                ("Match Properties", "MATCHPROP"),
                ("-", ""),
                ("Erase", "ERASE"),
                ("Copy", "COPY"),
                ("Mirror", "MIRROR"),
                ("Offset", "OFFSET"),
                ("Array...", "ARRAY"),
                ("Move", "MOVE"),
                ("Rotate", "ROTATE"),
                ("Scale", "SCALE"),
                ("Stretch", "STRETCH"),
                ("Trim", "TRIM"),
                ("Extend", "EXTEND"),
                ("Break", "BREAK"),
                ("Join", "JOIN"),
                ("Chamfer", "CHAMFER"),
                ("Fillet", "FILLET"),
                ("Explode", "EXPLODE"),
            ],
        ),
        (
            "Window",
            vec![
                ("Cascade", "WINDOWCASCADE"),
                ("Tile Horizontally", "WINDOWTILEH"),
                ("Tile Vertically", "WINDOWTILEV"),
            ],
        ),
        ("Help", vec![("Help", "HELP"), ("About", "ABOUT")]),
    ]
}

fn menu_bar(ctx: &Context, st: &mut ShellState) {
    egui::TopBottomPanel::top("cad_menubar")
        .exact_height(22.0)
        .frame(Frame::new().fill(BAR).inner_margin(Margin::symmetric(4, 0)))
        .show(ctx, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                for (title, entries) in classic_menus() {
                    ui.menu_button(title, |ui| {
                        for (label, cmd) in entries {
                            if label == "-" {
                                ui.separator();
                            } else if ui.button(label).clicked() {
                                st.commands.push(cmd.to_string());
                                ui.close();
                            }
                        }
                    });
                }
            });
        });
}

fn ribbon_tabs(ctx: &Context, st: &mut ShellState) {
    egui::TopBottomPanel::top("cad_tabs")
        .exact_height(TAB_H)
        .frame(Frame::new().fill(BAR))
        .show(ctx, |ui| {
            let full = ui.max_rect();
            let p = ui.painter().clone();
            let mut x = full.min.x + 8.0;
            for (i, name) in TAB_NAMES.iter().enumerate() {
                let w = text_w(ui, name, 12.5) + 20.0;
                let r = Rect::from_min_size(pos2(x, full.min.y + 2.0), vec2(w, TAB_H - 2.0));
                let resp = hit(ui, r, name);
                let active = i == st.active_tab;
                if active {
                    p.rect_filled(r, 2.0, RIBBON);
                } else if resp.hovered() {
                    p.rect_filled(r, 2.0, Color32::from_rgb(54, 62, 77));
                }
                p.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    name,
                    FontId::proportional(12.5),
                    if active { Color32::WHITE } else { TEXT },
                );
                if resp.clicked() {
                    if active {
                        st.cad.ribbon_min = !st.cad.ribbon_min;
                    } else {
                        st.active_tab = i;
                        st.cad.ribbon_min = false;
                    }
                }
                x += w + 1.0;
            }
            // Minimise-ribbon arrow at the right.
            let m = Rect::from_min_size(
                pos2(full.max.x - 26.0, full.min.y + 2.0),
                vec2(22.0, TAB_H - 4.0),
            );
            let r = hit(ui, m, "min").on_hover_text("Minimize ribbon");
            hover_bg(&p, m, &r, false);
            caret(&p, m.center(), TEXT);
            if r.clicked() {
                st.cad.ribbon_min = !st.cad.ribbon_min;
            }
        });
}

fn ribbon_body(ctx: &Context, st: &mut ShellState) {
    egui::TopBottomPanel::top("cad_ribbon")
        .exact_height(RIB_H)
        .frame(Frame::new().fill(RIBBON).stroke(Stroke::new(1.0_f32, EDGE)))
        .show(ctx, |ui| {
            let full = ui.max_rect();
            let tab = st.active_tab;
            let panels = tab_panels(tab);
            // Measure each panel without painting it, so panels that do not fit can collapse
            // into a single button, as a narrow window needs.
            let mut widths = Vec::new();
            {
                let mut dry = ui.new_child(egui::UiBuilder::new().max_rect(full).invisible());
                let kept = st.button_rects.len();
                for (title, spec) in panels {
                    widths.push(ribbon_panel(&mut dry, st, full.min, title, spec));
                }
                st.button_rects.truncate(kept);
            }
            const STUB: f32 = 62.0;
            let avail = full.width() - 6.0;
            let mut collapsed = vec![false; panels.len()];
            let mut total: f32 = widths.iter().sum();
            let mut i = panels.len();
            while total > avail && i > 1 {
                i -= 1;
                if widths[i] > STUB {
                    total -= widths[i] - STUB;
                    collapsed[i] = true;
                }
            }
            let mut x = full.min.x + 2.0;
            for (idx, (title, spec)) in panels.iter().enumerate() {
                if collapsed[idx] {
                    collapsed_panel(ui, st, pos2(x, full.min.y), tab, idx, title, spec, STUB);
                    x += STUB;
                } else {
                    x += ribbon_panel(ui, st, pos2(x, full.min.y), title, spec);
                }
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn collapsed_panel(
    ui: &mut Ui,
    st: &mut ShellState,
    origin: Pos2,
    tab: usize,
    idx: usize,
    title: &str,
    spec: &str,
    w: f32,
) {
    let p = ui.painter().clone();
    let icon = parse(spec.split(';').next().unwrap_or("")).icon;
    let rect = Rect::from_min_size(origin + vec2(2.0, 4.0), vec2(w - 4.0, RIB_H - 8.0));
    let r = hit(ui, rect, &format!("collapsed{tab}{idx}")).on_hover_text(title.to_string());
    hover_bg(&p, rect, &r, false);
    icons::draw(
        &p,
        Rect::from_center_size(pos2(rect.center().x, rect.min.y + 24.0), vec2(30.0, 30.0)),
        icon,
    );
    let first = title.split(' ').next().unwrap_or(title);
    p.text(
        pos2(rect.center().x, rect.min.y + 52.0),
        Align2::CENTER_CENTER,
        first,
        FontId::proportional(11.5),
        TEXT,
    );
    caret(&p, pos2(rect.center().x, rect.min.y + 66.0), TEXT_DIM);
    p.line_segment(
        [
            pos2(origin.x + w, origin.y + 4.0),
            pos2(origin.x + w, origin.y + RIB_H - 3.0),
        ],
        Stroke::new(1.0_f32, LINE),
    );
    if r.clicked() {
        st.cad.popup = Some(format!("panel:{tab}:{idx}"));
        st.popup_anchor = Some(pos2(rect.min.x, rect.max.y));
    }
}

/// Draws one ribbon panel at `origin`. Returns its width.
fn ribbon_panel(ui: &mut Ui, st: &mut ShellState, origin: Pos2, title: &str, spec: &str) -> f32 {
    let p = ui.painter().clone();
    let top = origin.y + 4.0;
    let mut x = origin.x + 4.0;
    let items: Vec<&str> = spec.split(';').collect();
    let mut i = 0;
    while i < items.len() {
        let s = parse(items[i]);
        match s.kind {
            "L" => {
                x += large_button(ui, st, pos2(x, top), &s) + 2.0;
                i += 1;
            }
            "S" | "I" => {
                // Gather up to three of the same kind into one column.
                let mut col = vec![];
                while i < items.len() && col.len() < 3 {
                    let n = parse(items[i]);
                    if n.kind != s.kind {
                        break;
                    }
                    col.push(n);
                    i += 1;
                }
                let mut w: f32 = 0.0;
                for (row, b) in col.iter().enumerate() {
                    let y = top + row as f32 * ROW_H;
                    w = w.max(small_button(ui, st, pos2(x, y), b, s.kind == "I"));
                }
                x += w + 2.0;
            }
            _ => {
                if s.kind == "LAYERS" {
                    x += layer_group(ui, st, pos2(x, top)) + 4.0;
                } else if s.kind == "PROPS" {
                    x += property_group(ui, st, pos2(x, top)) + 4.0;
                }
                i += 1;
            }
        }
    }
    let w = (x - origin.x + 2.0).max(text_w(ui, title, 11.5) + 26.0);
    // Title strip.
    let strip = Rect::from_min_size(pos2(origin.x, origin.y + RIB_H - 18.0), vec2(w, 17.0));
    p.rect_filled(strip, 0.0, PANEL_TITLE);
    p.text(
        strip.center() - vec2(4.0, 0.0),
        Align2::CENTER_CENTER,
        title,
        FontId::proportional(11.5),
        TEXT_DIM,
    );
    caret(&p, pos2(strip.max.x - 9.0, strip.center().y), TEXT_DIM);
    p.line_segment(
        [
            pos2(origin.x + w, origin.y + 4.0),
            pos2(origin.x + w, origin.y + RIB_H - 3.0),
        ],
        Stroke::new(1.0_f32, LINE),
    );
    w
}

fn large_button(ui: &mut Ui, st: &mut ShellState, at: Pos2, s: &Spec) -> f32 {
    let p = ui.painter().clone();
    let words: Vec<&str> = s.label.splitn(2, ' ').collect();
    let widest = words
        .iter()
        .map(|w| text_w(ui, w, 11.5))
        .fold(0.0, f32::max);
    let w = (widest + 12.0).max(46.0);
    let rect = Rect::from_min_size(at, vec2(w, 3.0 * ROW_H));
    let r = hit(
        ui,
        rect,
        &format!("L{}{}{}{}", s.cmd, s.label, at.x as i32, at.y as i32),
    );
    hover_bg(&p, rect, &r, false);
    icons::draw(
        &p,
        Rect::from_center_size(pos2(rect.center().x, rect.min.y + 20.0), vec2(30.0, 30.0)),
        s.icon,
    );
    let font = FontId::proportional(11.5);
    p.text(
        pos2(rect.center().x, rect.min.y + 44.0),
        Align2::CENTER_CENTER,
        words[0],
        font.clone(),
        TEXT,
    );
    if let Some(second) = words.get(1) {
        let off = if s.drop { -4.0 } else { 0.0 };
        p.text(
            pos2(rect.center().x + off, rect.min.y + 57.0),
            Align2::CENTER_CENTER,
            second,
            font,
            TEXT,
        );
        if s.drop {
            caret(
                &p,
                pos2(
                    rect.center().x + text_w(ui, second, 11.5) / 2.0 + 2.0,
                    rect.min.y + 57.0,
                ),
                TEXT_DIM,
            );
        }
    } else if s.drop {
        caret(&p, pos2(rect.center().x, rect.min.y + 58.0), TEXT_DIM);
    }
    let r = r.on_hover_text(format!("{}\nCommand: {}", s.label, s.cmd));
    st.button_rects.push((s.cmd.to_string(), rect));
    if r.clicked() {
        let lower = r
            .interact_pointer_pos()
            .is_some_and(|pos| pos.y > rect.min.y + 50.0);
        if s.drop && lower && !alternates(s.cmd).is_empty() {
            st.cad.popup = Some(format!("alt:{}", s.cmd));
            st.popup_anchor = Some(pos2(rect.min.x, rect.max.y));
        } else {
            st.commands.push(s.cmd.to_string());
        }
    }
    w
}

fn small_button(ui: &mut Ui, st: &mut ShellState, at: Pos2, s: &Spec, icon_only: bool) -> f32 {
    let p = ui.painter().clone();
    let w = if icon_only {
        ROW_H
    } else {
        26.0 + text_w(ui, s.label, 12.0) + if s.drop { 14.0 } else { 6.0 }
    };
    let rect = Rect::from_min_size(at, vec2(w, ROW_H - 1.0));
    let r = hit(
        ui,
        rect,
        &format!("S{}{}{}{}", s.cmd, s.label, at.x as i32, at.y as i32),
    );
    hover_bg(&p, rect, &r, false);
    icons::draw(
        &p,
        Rect::from_min_size(rect.min + vec2(4.0, 3.5), vec2(16.0, 16.0)),
        s.icon,
    );
    if !icon_only {
        p.text(
            rect.min + vec2(25.0, rect.height() / 2.0),
            Align2::LEFT_CENTER,
            s.label,
            FontId::proportional(12.0),
            TEXT,
        );
        if s.drop {
            caret(&p, pos2(rect.max.x - 8.0, rect.center().y), TEXT_DIM);
        }
    }
    let r = r.on_hover_text(format!("{}\nCommand: {}", s.label, s.cmd));
    st.button_rects.push((s.cmd.to_string(), rect));
    if r.clicked() {
        let right = r
            .interact_pointer_pos()
            .is_some_and(|pos| pos.x > rect.max.x - 14.0);
        if s.drop && right && !alternates(s.cmd).is_empty() {
            st.cad.popup = Some(format!("alt:{}", s.cmd));
            st.popup_anchor = Some(pos2(rect.min.x, rect.max.y));
        } else {
            st.commands.push(s.cmd.to_string());
        }
    }
    w
}

fn combo(ui: &mut Ui, rect: Rect, key: &str, icons_left: &[&str], label: &str) -> Response {
    let p = ui.painter().clone();
    let r = hit(ui, rect, key);
    p.rect_filled(rect, 2.0, Color32::from_rgb(34, 40, 50));
    p.rect_stroke(
        rect,
        2.0,
        Stroke::new(
            1.0_f32,
            if r.hovered() {
                Color32::from_rgb(130, 146, 172)
            } else {
                LINE
            },
        ),
        egui::StrokeKind::Inside,
    );
    let mut x = rect.min.x + 3.0;
    for ic in icons_left {
        icons::draw(
            &p,
            Rect::from_min_size(pos2(x, rect.min.y + 3.0), vec2(15.0, 15.0)),
            ic,
        );
        x += 17.0;
    }
    p.text(
        pos2(x + 3.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.0),
        TEXT,
    );
    caret(&p, pos2(rect.max.x - 9.0, rect.center().y), TEXT);
    r
}

fn layer_group(ui: &mut Ui, st: &mut ShellState, at: Pos2) -> f32 {
    let p = ui.painter().clone();
    let w = 176.0;
    let rect = Rect::from_min_size(at + vec2(0.0, 1.0), vec2(w, 22.0));
    let name = st.cad.current_layer.clone();
    let r = combo(
        ui,
        rect,
        "layercombo",
        &["bulb", "sun", "lock", "swatch"],
        &name,
    )
    .on_hover_text("Layer control");
    if r.clicked() {
        st.cad.popup = Some("layers".to_string());
        st.popup_anchor = Some(pos2(rect.min.x, rect.max.y));
    }
    let row = [
        ("layer-cur", "Make Object's Layer Current", "LAYMCUR"),
        ("match", "Match Layer", "LAYMCH"),
        ("undo", "Previous Layer", "LAYERP"),
        ("layers", "Isolate", "LAYISO"),
        ("bulb", "Layer Off", "LAYOFF"),
        ("sun", "Layer Freeze", "LAYFRZ"),
        ("lock", "Layer Lock", "LAYLCK"),
        ("erase", "Layer Delete", "LAYDEL"),
    ];
    for (n, (ic, tip, cmd)) in row.iter().enumerate() {
        let y = at.y + ROW_H + (n / 4) as f32 * ROW_H;
        let b = Rect::from_min_size(
            pos2(at.x + (n % 4) as f32 * 26.0, y),
            vec2(24.0, ROW_H - 1.0),
        );
        let r = hit(ui, b, cmd).on_hover_text(format!("{tip}\nCommand: {cmd}"));
        hover_bg(&p, b, &r, false);
        icons::draw(&p, b.shrink(4.0), ic);
        st.button_rects.push(((*cmd).to_string(), b));
        if r.clicked() {
            st.commands.push((*cmd).to_string());
        }
    }
    w
}

fn property_group(ui: &mut Ui, st: &mut ShellState, at: Pos2) -> f32 {
    let w = 128.0;
    for (n, (ic, key)) in [
        ("swatch", "Color"),
        ("line", "Linetype"),
        ("lweight", "Lineweight"),
    ]
    .iter()
    .enumerate()
    {
        let rect = Rect::from_min_size(at + vec2(0.0, 1.0 + n as f32 * ROW_H), vec2(w, 22.0));
        let label = st.cad.props.display(key);
        let r = combo(ui, rect, key, &[ic], &label).on_hover_text(format!("{key} control"));
        if r.clicked() {
            st.cad.popup = Some(format!("prop:{key}"));
            st.popup_anchor = Some(pos2(rect.min.x, rect.max.y));
        }
    }
    w
}

fn doc_tabs(ctx: &Context, st: &mut ShellState) {
    egui::TopBottomPanel::top("cad_doctabs")
        .exact_height(DOC_H)
        .frame(Frame::new().fill(BAR))
        .show(ctx, |ui| {
            let full = ui.max_rect();
            let p = ui.painter().clone();
            let mut x = full.min.x + 4.0;
            let docs = st.cad.docs.clone();
            let mut close: Option<usize> = None;
            for (i, name) in docs.iter().enumerate() {
                let label = if i == 0 {
                    name.clone()
                } else {
                    format!("{name}*")
                };
                let tw = text_w(ui, &label, 12.5);
                let w = tw + if i == 0 { 28.0 } else { 46.0 };
                let r = Rect::from_min_size(pos2(x, full.min.y + 3.0), vec2(w, DOC_H - 3.0));
                let resp = hit(ui, r, &format!("doc{i}"));
                let active = i == st.cad.active_doc;
                p.rect_filled(
                    r,
                    3.0,
                    if active {
                        VIEWPORT
                    } else if resp.hovered() {
                        Color32::from_rgb(56, 65, 80)
                    } else {
                        Color32::from_rgb(40, 47, 58)
                    },
                );
                p.text(
                    r.min + vec2(12.0, r.height() / 2.0),
                    Align2::LEFT_CENTER,
                    &label,
                    FontId::proportional(12.5),
                    if active { Color32::WHITE } else { TEXT },
                );
                if resp.clicked() {
                    st.cad.active_doc = i;
                }
                if i > 0 {
                    let cx = Rect::from_center_size(
                        pos2(r.max.x - 14.0, r.center().y),
                        vec2(16.0, 16.0),
                    );
                    let cr = hit(ui, cx, &format!("docx{i}"));
                    hover_bg(&p, cx, &cr, false);
                    let c = cx.center();
                    p.line_segment(
                        [c + vec2(-3.0, -3.0), c + vec2(3.0, 3.0)],
                        Stroke::new(1.3_f32, TEXT),
                    );
                    p.line_segment(
                        [c + vec2(-3.0, 3.0), c + vec2(3.0, -3.0)],
                        Stroke::new(1.3_f32, TEXT),
                    );
                    if cr.clicked() {
                        close = Some(i);
                    }
                }
                x += w + 2.0;
            }
            let plus = Rect::from_min_size(pos2(x + 2.0, full.min.y + 4.0), vec2(22.0, 20.0));
            let r = hit(ui, plus, "docplus").on_hover_text("New drawing");
            hover_bg(&p, plus, &r, false);
            let c = plus.center();
            p.line_segment(
                [c + vec2(-5.0, 0.0), c + vec2(5.0, 0.0)],
                Stroke::new(1.5_f32, TEXT),
            );
            p.line_segment(
                [c + vec2(0.0, -5.0), c + vec2(0.0, 5.0)],
                Stroke::new(1.5_f32, TEXT),
            );
            if r.clicked() {
                st.cad.notes.push(
                    "This edition holds one drawing at a time, so a new tab is not opened."
                        .to_string(),
                );
            }
            if let Some(i) = close {
                st.cad.notes.push(format!(
                    "Close {}: this edition keeps its one drawing open.",
                    docs[i]
                ));
            }
        });
}

// ---- application menu and pop-ups -------------------------------------------------------------------

fn app_menu(ctx: &Context, st: &mut ShellState) {
    if !st.cad.menu_open {
        return;
    }
    let entries: &[(&str, &str, &str)] = &[
        ("new", "New", "NEW"),
        ("open", "Open", "OPEN"),
        ("save", "Save", "QSAVE"),
        ("saveas", "Save As", "SAVEAS"),
        ("saveas", "Export", "EXPORT"),
        ("cloud", "Publish", "PUBLISH"),
        ("plot", "Print", "PLOT"),
        ("gear", "Drawing Utilities", "DWGPROPS"),
        ("erase", "Close", "CLOSE"),
    ];
    let area = egui::Area::new(egui::Id::new("cad_appmenu"))
        .fixed_pos(pos2(4.0, TITLE_H))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            Frame::popup(ui.style())
                .fill(Color32::from_rgb(48, 56, 70))
                .show(ui, |ui| {
                    ui.set_min_size(vec2(430.0, 330.0));
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(180.0);
                            for (ic, label, cmd) in entries {
                                let (rect, _) =
                                    ui.allocate_exact_size(vec2(180.0, 30.0), Sense::hover());
                                let r = ui.interact(rect, ui.id().with(cmd), Sense::click());
                                let p = ui.painter();
                                hover_bg(p, rect, &r, false);
                                icons::draw(
                                    p,
                                    Rect::from_min_size(
                                        rect.min + vec2(6.0, 5.0),
                                        vec2(20.0, 20.0),
                                    ),
                                    ic,
                                );
                                p.text(
                                    rect.min + vec2(36.0, 15.0),
                                    Align2::LEFT_CENTER,
                                    label,
                                    FontId::proportional(13.0),
                                    TEXT,
                                );
                                if r.clicked() {
                                    st.commands.push((*cmd).to_string());
                                    st.cad.menu_open = false;
                                }
                            }
                        });
                        ui.separator();
                        ui.vertical(|ui| {
                            ui.set_width(220.0);
                            ui.label(egui::RichText::new("Recent Documents").color(TEXT_DIM));
                            ui.add_space(4.0);
                            ui.label("Drawing1");
                            ui.label(
                                egui::RichText::new("No other recent documents").color(TEXT_DIM),
                            );
                        });
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("Options").clicked() {
                            st.commands.push("OPTIONS".to_string());
                            st.cad.menu_open = false;
                        }
                        if ui.button("Exit CrustaceanCAD").clicked() {
                            st.commands.push("QUIT".to_string());
                            st.cad.menu_open = false;
                        }
                    });
                });
        });
    let clicked_out = ctx.input(|i| i.pointer.any_pressed())
        && ctx.input(|i| i.pointer.interact_pos()).is_some_and(|pos| {
            !area.response.rect.contains(pos) && pos.x > 34.0 || pos.y > TITLE_H + 340.0
        });
    if clicked_out {
        st.cad.menu_open = false;
    }
}

fn popups(ctx: &Context, st: &mut ShellState) {
    let Some(kind) = st.cad.popup.clone() else {
        return;
    };
    let anchor = st.popup_anchor.unwrap_or(pos2(10.0, 60.0));
    let mut chosen: Option<String> = None;
    let mut note: Option<String> = None;
    type StateEdit = Box<dyn FnOnce(&mut CadState)>;
    let mut action: Option<StateEdit> = None;
    // Status bar drop-downs open upward from their button.
    let from_status = kind.starts_with("st:");
    let area = egui::Area::new(egui::Id::new("cad_popup"))
        .fixed_pos(anchor)
        .pivot(if from_status {
            Align2::RIGHT_BOTTOM
        } else {
            Align2::LEFT_TOP
        })
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_min_width(150.0);
                if let Some(rest) = kind.strip_prefix("st:") {
                    if crate::drafting::status_popup(ui, rest, &mut st.cad) {
                        chosen = Some(String::new());
                    }
                } else if let Some(cmd) = kind.strip_prefix("alt:") {
                    for (label, c) in alternates(cmd) {
                        if ui.selectable_label(false, *label).clicked() {
                            chosen = Some((*c).to_string());
                        }
                    }
                } else if kind == "layers" {
                    for n in &st.cad.layer_names {
                        if ui.selectable_label(*n == st.cad.current_layer, n).clicked() {
                            chosen = Some(format!("CLAYER {n}"));
                        }
                    }
                    ui.separator();
                    if ui.button("Layer Properties Manager...").clicked() {
                        chosen = Some("LAYER".to_string());
                    }
                } else if let Some(k) = kind.strip_prefix("prop:") {
                    let sel = st.cad.props.sel.clone();
                    let cur = st.cad.props.current.clone();
                    let mut edit: Option<crate::layers_ui::UiEdit> = None;
                    match k {
                        "Color" => {
                            let now = sel.as_ref().map_or(Some(cur.color), |s| s.color);
                            match crate::layers_ui::color_menu(ui, now, true) {
                                Some(-1) => {
                                    action = Some(Box::new(|a: &mut CadState| {
                                        a.props.color_dialog =
                                            Some(crate::layers_ui::ColorTarget::Object);
                                    }));
                                }
                                Some(c) => edit = Some(crate::layers_ui::UiEdit::SetColor(c)),
                                None => {}
                            }
                        }
                        "Linetype" => {
                            let now = sel
                                .as_ref()
                                .map_or(Some(cur.linetype.clone()), |s| s.linetype.clone());
                            if let Some(n) =
                                crate::layers_ui::linetype_menu(ui, now.as_deref(), true)
                            {
                                edit = Some(crate::layers_ui::UiEdit::SetLinetype(n));
                            }
                        }
                        _ => {
                            let now = sel.as_ref().map_or(Some(cur.lineweight), |s| s.lineweight);
                            if let Some(w) = crate::layers_ui::weight_menu(ui, now, true) {
                                edit = Some(crate::layers_ui::UiEdit::SetLineweight(w));
                            }
                        }
                    }
                    if let Some(e) = edit {
                        action = Some(Box::new(move |a: &mut CadState| a.props.edits.push(e)));
                    }
                } else if let Some(rest) = kind.strip_prefix("panel:") {
                    let mut it = rest.split(':');
                    let tab: usize = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                    let idx: usize = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                    if let Some((_, spec)) = tab_panels(tab).get(idx) {
                        for item in spec.split(';') {
                            let sp = parse(item);
                            if sp.cmd.is_empty() {
                                continue;
                            }
                            if ui.button(sp.label).clicked() {
                                chosen = Some(sp.cmd.to_string());
                            }
                        }
                    }
                } else if kind == "ctx" {
                    for (label, cmd) in [
                        ("Repeat last command", "\u{1}"),
                        ("-", ""),
                        ("Cut", "CUTCLIP"),
                        ("Copy", "COPYCLIP"),
                        ("Paste", "PASTECLIP"),
                        ("-", ""),
                        ("Select All", "AI_SELALL"),
                        ("Zoom", "ZOOM"),
                        ("Pan", "PAN"),
                        ("-", ""),
                        ("Options...", "OPTIONS"),
                    ] {
                        if label == "-" {
                            ui.separator();
                        } else if ui.button(label).clicked() {
                            chosen = Some(if cmd == "\u{1}" {
                                " ".to_string()
                            } else {
                                cmd.to_string()
                            });
                        }
                    }
                } else if kind == "qat" {
                    let mut mb = st.cad.menubar;
                    if ui.checkbox(&mut mb, "Show Menu Bar").clicked() {
                        action = Some(Box::new(move |a| a.menubar = mb));
                    }
                    let mut cl = st.cad.show_cmdline;
                    if ui.checkbox(&mut cl, "Command Line").clicked() {
                        action = Some(Box::new(move |a| a.show_cmdline = cl));
                    }
                } else if let Some(rest) = kind.strip_prefix("vp:") {
                    let items: &[&str] = match rest {
                        "view" => &[
                            "Top",
                            "Bottom",
                            "Left",
                            "Right",
                            "Front",
                            "Back",
                            "SW Isometric",
                            "SE Isometric",
                            "NE Isometric",
                            "NW Isometric",
                        ],
                        "style" => &[
                            "2D Wireframe",
                            "Wireframe",
                            "Hidden",
                            "Realistic",
                            "Shaded",
                            "Shaded with Edges",
                            "Shades of Gray",
                            "Sketchy",
                            "X-ray",
                        ],
                        _ => &[
                            "Maximize Viewport",
                            "Viewport Configuration List",
                            "Show NavCube",
                            "Show Navigation Bar",
                        ],
                    };
                    for (i, it) in items.iter().enumerate() {
                        if ui.selectable_label(false, *it).clicked() {
                            if rest == "style" {
                                action = Some(Box::new(move |a| a.visual_style = i));
                            } else if *it == "Show NavCube" {
                                action = Some(Box::new(|a| a.show_navcube = !a.show_navcube));
                            } else if *it == "Show Navigation Bar" {
                                action = Some(Box::new(|a| a.show_navbar = !a.show_navbar));
                            } else if rest == "view" && i != 0 {
                                note = Some(format!(
                                    "{it} view needs 3D, which this edition does not have yet."
                                ));
                            }
                            chosen = Some(String::new());
                        }
                    }
                }
            });
        });
    if let Some(a) = action {
        a(&mut st.cad);
        st.cad.popup = None;
    }
    if let Some(n) = note {
        st.cad.notes.push(n);
        st.cad.popup = None;
    }
    if let Some(c) = chosen {
        if !c.is_empty() {
            st.commands.push(c);
        }
        st.cad.popup = None;
    }
    let outside = ctx.input(|i| i.pointer.any_pressed())
        && ctx
            .input(|i| i.pointer.interact_pos())
            .is_some_and(|pos| !area.response.rect.contains(pos));
    if outside && st.cad.popup.as_deref() == Some(kind.as_str()) {
        st.cad.popup = None;
    }
}

// ---- command line and status bar ------------------------------------------------------------------

/// Id of the command line's text box, so the application can move focus to it when the user types.
#[must_use]
pub fn command_input_id() -> egui::Id {
    egui::Id::new("cad_command_input")
}

/// Draws the docked command line. Returns the line the user entered, if any.
pub fn command_line(
    ctx: &Context,
    st: &mut ShellState,
    log: &[String],
    input: &mut String,
    prompt: &str,
) -> Option<String> {
    let mut entered = None;
    if !st.cad.show_cmdline {
        return None;
    }
    egui::TopBottomPanel::bottom("cad_cmdline")
        .exact_height(92.0)
        .frame(
            Frame::new()
                .fill(Color32::from_rgb(40, 46, 57))
                .stroke(Stroke::new(1.0_f32, EDGE))
                .inner_margin(Margin::symmetric(4, 3)),
        )
        .show(ctx, |ui| {
            let full = ui.max_rect();
            let p = ui.painter().clone();
            // Left strip: close and customise buttons.
            let strip = Rect::from_min_size(full.min, vec2(26.0, full.height()));
            p.rect_filled(strip, 0.0, Color32::from_rgb(50, 58, 72));
            for (n, (ic, tip)) in [("erase", "Close"), ("gear", "Customize")]
                .iter()
                .enumerate()
            {
                let b = Rect::from_min_size(
                    strip.min + vec2(3.0, 3.0 + n as f32 * 24.0),
                    vec2(20.0, 20.0),
                );
                let r = hit(ui, b, tip).on_hover_text(*tip);
                hover_bg(&p, b, &r, false);
                icons::draw(&p, b.shrink(3.0), ic);
                if r.clicked() && n == 0 {
                    st.cad.show_cmdline = false;
                }
            }
            let body = Rect::from_min_max(full.min + vec2(32.0, 0.0), full.max);
            let mut ui2 = ui.new_child(egui::UiBuilder::new().max_rect(body));
            let start = log.len().saturating_sub(3);
            let shown: Vec<&String> = log.iter().skip(start).collect();
            for (n, line) in shown.iter().enumerate() {
                let fade = 120 + 40 * n as u8;
                ui2.label(
                    egui::RichText::new(line.as_str())
                        .monospace()
                        .size(12.5)
                        .color(Color32::from_gray(fade.min(220))),
                );
            }
            for _ in shown.len()..3 {
                ui2.label(" ");
            }
            ui2.horizontal(|ui| {
                let label = if prompt.is_empty() {
                    "Type a command".to_string()
                } else {
                    prompt.to_string()
                };
                let hint = if prompt.is_empty() {
                    label.clone()
                } else {
                    String::new()
                };
                if !prompt.is_empty() {
                    ui.label(
                        egui::RichText::new(prompt.to_string())
                            .monospace()
                            .size(12.5)
                            .color(Color32::from_rgb(240, 200, 120)),
                    );
                } else {
                    ui.label(
                        egui::RichText::new(">_")
                            .monospace()
                            .size(12.5)
                            .color(ACCENT),
                    );
                }
                let edit = egui::TextEdit::singleline(input)
                    .id(command_input_id())
                    .frame(false)
                    .font(FontId::monospace(12.5))
                    .hint_text(egui::RichText::new(hint).color(TEXT_DIM))
                    .desired_width(f32::INFINITY);
                let response = ui.add(edit);
                if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    entered = Some(std::mem::take(input));
                    response.request_focus();
                }
            });
        });
    entered
}

/// Draws the status bar with layout tabs, coordinates and the drafting toggles. Returns nothing:
/// toggles change `st.cad` directly and commands are queued in `st.commands`.
pub fn status_bar(ctx: &Context, st: &mut ShellState) {
    egui::TopBottomPanel::bottom("cad_status")
        .exact_height(STATUS_H)
        .frame(Frame::new().fill(BAR).stroke(Stroke::new(1.0_f32, EDGE)))
        .show(ctx, |ui| {
            let full = ui.max_rect();
            let p = ui.painter().clone();
            let mut x = full.min.x + 6.0;
            // Model / layout tabs.
            let mut tabs: Vec<String> = vec!["Model".to_string()];
            tabs.extend(st.cad.layouts.iter().cloned());
            for (i, name) in tabs.iter().enumerate() {
                let w = text_w(ui, name, 12.5) + 18.0;
                let r = Rect::from_min_size(pos2(x, full.min.y + 2.0), vec2(w, STATUS_H - 3.0));
                let resp = hit(ui, r, &format!("lay{i}"));
                let active = i == st.cad.layout;
                if active {
                    p.rect_filled(r, 2.0, VIEWPORT);
                    p.line_segment([r.left_top(), r.right_top()], Stroke::new(2.0_f32, ACCENT));
                } else if resp.hovered() {
                    p.rect_filled(r, 2.0, HOVER);
                }
                p.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    name,
                    FontId::proportional(12.5),
                    if active { Color32::WHITE } else { TEXT },
                );
                if resp.clicked() {
                    st.cad.layout = i;
                }
                x += w + 1.0;
            }
            let plus = Rect::from_min_size(pos2(x + 2.0, full.min.y + 3.0), vec2(20.0, 20.0));
            let r = hit(ui, plus, "layplus").on_hover_text("New layout");
            hover_bg(&p, plus, &r, false);
            p.text(
                plus.center(),
                Align2::CENTER_CENTER,
                "+",
                FontId::proportional(15.0),
                TEXT,
            );
            if r.clicked() {
                let n = st.cad.layouts.len() + 1;
                st.cad.layouts.push(format!("Layout{n}"));
            }
            x = plus.max.x + 14.0;
            // Coordinates.
            let c = st.cad.cursor;
            p.text(
                pos2(x, full.center().y),
                Align2::LEFT_CENTER,
                format!(
                    "{}, {}, {}",
                    st.cad.draft.units.format(c[0]),
                    st.cad.draft.units.format(c[1]),
                    st.cad.draft.units.format(0.0)
                ),
                FontId::monospace(12.0),
                TEXT_DIM,
            );

            // Toggles from the right edge.
            let mut rx = full.max.x - 6.0;
            // Customization and workspace.
            for (key, ic) in [("custom", "menu"), ("units", "units"), ("ws", "gear")] {
                let tip = match key {
                    "custom" => "Customization".to_string(),
                    "units" => format!("Units: {}", st.cad.draft.units.name()),
                    _ => format!(
                        "Workspace: {}",
                        crate::drafting::WORKSPACES[st.cad.draft.workspace]
                    ),
                };
                let b = Rect::from_min_size(pos2(rx - 24.0, full.min.y + 2.0), vec2(24.0, 22.0));
                let r = hit(ui, b, key).on_hover_text(tip);
                hover_bg(&p, b, &r, false);
                icons::draw(&p, b.shrink(4.0), ic);
                if r.clicked() {
                    st.cad.popup = Some(format!("st:{key}"));
                    st.popup_anchor = Some(pos2(b.max.x, b.min.y));
                }
                rx -= 26.0;
            }
            let scale = st.cad.anno_scale.clone();
            let sw = text_w(ui, &scale, 12.0) + 14.0;
            let b = Rect::from_min_size(pos2(rx - sw, full.min.y + 2.0), vec2(sw, 22.0));
            let r = hit(ui, b, "scale").on_hover_text("Annotation Scale");
            hover_bg(&p, b, &r, false);
            p.text(
                b.center(),
                Align2::CENTER_CENTER,
                &scale,
                FontId::proportional(12.0),
                TEXT,
            );
            if r.clicked() {
                st.cad.popup = Some("st:scale".to_string());
                st.popup_anchor = Some(pos2(b.max.x, b.min.y));
            }
            rx -= sw + 8.0;
            let toggles: [(&str, &str, &str); 12] = [
                ("selcycle", "selcycle", "Selection Cycling"),
                ("transp", "transp", "Show/Hide Transparency"),
                ("lweight", "lweight", "Show/Hide Lineweight"),
                ("osnap", "osnap", "Object Snap (F3)"),
                ("otrack", "otrack", "Object Snap Tracking (F11)"),
                ("iso", "iso", "Isometric Drafting"),
                ("polar", "polar", "Polar Tracking (F10)"),
                ("ortho", "ortho", "Ortho Mode (F8)"),
                ("dynin", "dynin", "Dynamic Input (F12)"),
                ("snap", "snap", "Snap Mode (F9)"),
                ("grid", "grid", "Grid Display (F7)"),
                ("model", "navcube", "Model or Paper space"),
            ];
            for (key, ic, tip) in toggles {
                if !st.cad.draft.shows(key) {
                    continue;
                }
                let b = Rect::from_min_size(pos2(rx - 26.0, full.min.y + 1.0), vec2(26.0, 24.0));
                let r = hit(ui, b, key).on_hover_text(tip);
                let on = match key {
                    "selcycle" => st.cad.selcycle,
                    "transp" => st.cad.transp,
                    "lweight" => st.cad.lweight,
                    "osnap" => st.cad.osnap,
                    "otrack" => st.cad.otrack,
                    "iso" => st.cad.iso,
                    "polar" => st.cad.polar,
                    "ortho" => st.cad.ortho,
                    "dynin" => st.cad.dynin,
                    "snap" => st.cad.snap,
                    "grid" => st.cad.grid,
                    _ => false,
                };
                hover_bg(&p, b, &r, on);
                icons::draw(&p, b.shrink(5.0), ic);
                if r.secondary_clicked() && matches!(key, "grid" | "snap" | "polar" | "otrack") {
                    st.cad.draft.open_on(if key == "polar" || key == "otrack" {
                        1
                    } else {
                        0
                    });
                }
                if r.clicked() {
                    let state = if on { "off" } else { "on" };
                    let line = match key {
                        "selcycle" => Some(format!("<Selection cycling {state}>")),
                        "lweight" => Some(format!("<Lineweight display {state}>")),
                        "otrack" => Some(format!("<Object Snap Tracking {state}>")),
                        "iso" => Some(format!(
                            "<Isometric drafting {state}> Isoplane {} (F5 changes plane)",
                            crate::drafting::ISO_PLANES[st.cad.draft.iso_plane]
                        )),
                        "transp" => Some(format!(
                            "<Transparency display {state}> Object transparency is not stored in this edition yet, so nothing changes on screen."
                        )),
                        _ => None,
                    };
                    st.cad.notes.extend(line);
                    match key {
                        "model" => crate::drafting::toggle_space(&mut st.cad),
                        "selcycle" => st.cad.selcycle = !on,
                        "transp" => st.cad.transp = !on,
                        "lweight" => st.cad.lweight = !on,
                        "osnap" => st.cad.osnap = !on,
                        "otrack" => st.cad.otrack = !on,
                        "iso" => st.cad.iso = !on,
                        "polar" => st.cad.polar = !on,
                        "ortho" => st.cad.ortho = !on,
                        "dynin" => st.cad.dynin = !on,
                        "snap" => st.cad.snap = !on,
                        "grid" => st.cad.grid = !on,
                        _ => {}
                    }
                }
                rx -= 27.0;
            }
            // "MODEL" label to the left of the toggles.
            let label = if st.cad.layout == 0 {
                "MODEL"
            } else {
                "PAPER"
            };
            let lw = text_w(ui, label, 12.0) + 10.0;
            let lb = Rect::from_min_size(pos2(rx - 8.0 - lw, full.min.y + 2.0), vec2(lw, 22.0));
            let lr = hit(ui, lb, "modellabel").on_hover_text("Switch between Model and Layout");
            hover_bg(&p, lb, &lr, false);
            p.text(
                lb.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(12.0),
                TEXT,
            );
            if lr.clicked() {
                crate::drafting::toggle_space(&mut st.cad);
            }
        });
}

// ---- over-the-drawing widgets ------------------------------------------------------------------------

/// What the user did on the navigation bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavAction {
    /// Nothing.
    None,
    /// Fit the drawing in the window.
    ZoomExtents,
    /// Zoom in one step.
    ZoomIn,
    /// Zoom out one step.
    ZoomOut,
}

/// Draws the navigation bar down the right side of `rect` and returns what was clicked.
pub fn nav_bar(ui: &mut Ui, rect: Rect, st: &mut ShellState) -> NavAction {
    let p = ui.painter().clone();
    let mut action = NavAction::None;
    let items: [(&str, &str); 5] = [
        ("wheel", "Full Navigation Wheel"),
        ("pan", "Pan (hand)"),
        ("zoomext", "Zoom Extents"),
        ("orbit", "Orbit"),
        ("navcube", "Motion playback"),
    ];
    let bar = Rect::from_min_size(
        pos2(rect.max.x - 36.0, rect.center().y - 80.0),
        vec2(30.0, 160.0),
    );
    p.rect_filled(bar, 4.0, Color32::from_rgba_unmultiplied(50, 58, 74, 230));
    p.rect_stroke(
        bar,
        4.0,
        Stroke::new(1.0_f32, LINE),
        egui::StrokeKind::Inside,
    );
    for (n, (ic, tip)) in items.iter().enumerate() {
        let b = Rect::from_min_size(bar.min + vec2(2.0, 2.0 + n as f32 * 31.0), vec2(26.0, 28.0));
        let r = hit(ui, b, tip).on_hover_text(*tip);
        let on = match *ic {
            "pan" => st.cad.pan_mode,
            "orbit" => st.cad.orbit_mode,
            "wheel" => st.cad.wheel,
            _ => false,
        };
        hover_bg(&p, b, &r, on);
        icons::draw(&p, b.shrink(4.0), ic);
        if r.clicked() {
            match *ic {
                "pan" => {
                    st.cad.pan_mode = !st.cad.pan_mode;
                    st.cad.orbit_mode = false;
                    st.cad.wheel = false;
                }
                "orbit" => {
                    st.cad.orbit_mode = !st.cad.orbit_mode;
                    st.cad.pan_mode = false;
                    st.cad.wheel = false;
                    if st.cad.orbit_mode {
                        st.cad
                            .notes
                            .push("Drag sideways to turn the view. Press Esc to exit.".to_string());
                    }
                }
                "wheel" => {
                    st.cad.wheel = !st.cad.wheel;
                    st.cad.pan_mode = false;
                    st.cad.orbit_mode = false;
                    if st.cad.wheel {
                        st.cad.notes.push(
                            "Navigation wheel: drag a wedge to zoom, pan or turn the view; click Rewind to go back. Press Esc to close.".to_string(),
                        );
                    }
                }
                "zoomext" => action = NavAction::ZoomExtents,
                "navcube" => st.cad.notes.push(
                    "Motion playback needs 3D, which this edition does not have yet.".to_string(),
                ),
                _ => {}
            }
        }
    }
    action
}

/// Draws the Start tab content: a plain page with a way to start drawing.
pub fn start_page(ui: &mut Ui, st: &mut ShellState) {
    let full = ui.max_rect();
    let p = ui.painter().clone();
    p.rect_filled(full, 0.0, Color32::from_rgb(40, 47, 58));
    let c = full.center_top() + vec2(0.0, 120.0);
    p.text(
        c,
        Align2::CENTER_CENTER,
        "Get started",
        FontId::proportional(28.0),
        Color32::WHITE,
    );
    let card = Rect::from_center_size(c + vec2(0.0, 130.0), vec2(260.0, 150.0));
    let r = hit(ui, card, "startcard");
    p.rect_filled(
        card,
        6.0,
        if r.hovered() {
            Color32::from_rgb(70, 84, 106)
        } else {
            Color32::from_rgb(56, 66, 82)
        },
    );
    icons::draw(
        &p,
        Rect::from_center_size(card.center() - vec2(0.0, 18.0), vec2(56.0, 56.0)),
        "new",
    );
    p.text(
        card.center() + vec2(0.0, 40.0),
        Align2::CENTER_CENTER,
        "Start Drawing",
        FontId::proportional(16.0),
        TEXT,
    );
    if r.clicked() {
        st.cad.active_doc = 1;
    }
    p.text(
        c + vec2(0.0, 250.0),
        Align2::CENTER_CENTER,
        "Recent: Drawing1",
        FontId::proportional(13.0),
        TEXT_DIM,
    );
}
