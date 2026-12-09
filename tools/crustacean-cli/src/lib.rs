//! crustacean-cli: drive CrustaceanCAD without a window.
//!
//! [`Headless`] wraps the same application object the desktop editor uses, so every typed
//! command behaves as it does on the command line. It opens DWG and DXF files, runs command
//! scripts, answers questions about the drawing and saves or exports it as DXF, DWG or PDF.
//! The `crustacean` binary is a thin command-line front end to it.

use mcad_app::App;
use mcad_db::{Entity, ObjectKind};
use std::collections::BTreeMap;
use std::path::Path;

/// Output formats [`Headless::save`] can write, chosen by file extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// ASCII DXF.
    Dxf,
    /// DWG, 2018 format.
    Dwg,
    /// A one-page PDF plot of the drawing extents.
    Pdf,
}

impl Format {
    /// The format for a file name, from its extension, ignoring case.
    ///
    /// # Errors
    /// A message when the extension is missing or not one of `dxf`, `dwg` and `pdf`.
    pub fn from_path(path: &str) -> Result<Self, String> {
        let ext = Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        match ext.as_deref() {
            Some("dxf") => Ok(Self::Dxf),
            Some("dwg") => Ok(Self::Dwg),
            Some("pdf") => Ok(Self::Pdf),
            _ => Err(format!("{path}: output must end in .dxf, .dwg or .pdf")),
        }
    }
}

/// What running a script did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunReport {
    /// Transcript lines the script produced, in order.
    pub log: Vec<String>,
    /// Lines that reported a failure, a subset of `log`.
    pub errors: Vec<String>,
    /// The prompt of a command still waiting for input when the script ended. The command is
    /// cancelled so the next script starts clean.
    pub unfinished: Option<String>,
}

impl RunReport {
    /// True when no line failed and no command was left waiting.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.errors.is_empty() && self.unfinished.is_none()
    }
}

/// A summary of the open drawing.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Summary {
    /// Entity counts by type name, such as `LINE`.
    pub entities: BTreeMap<String, usize>,
    /// Entity counts by layer.
    pub layers: BTreeMap<String, usize>,
    /// Lower-left and upper-right corners of the drawing, when it has any outline points.
    pub extents: Option<([f64; 2], [f64; 2])>,
}

impl Summary {
    /// Total number of entities.
    #[must_use]
    pub fn total(&self) -> usize {
        self.entities.values().sum()
    }
}

/// One entity, described for a query.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityInfo {
    /// Database handle, in hexadecimal.
    pub handle: String,
    /// Type name, such as `LINE`.
    pub kind: &'static str,
    /// Layer name.
    pub layer: String,
    /// A short text description of the geometry.
    pub detail: String,
}

/// A headless editing session.
pub struct Headless {
    app: App,
    seen: usize,
    seen_errors: usize,
}

impl Default for Headless {
    fn default() -> Self {
        Self::new()
    }
}

impl Headless {
    /// A session with an empty drawing.
    #[must_use]
    pub fn new() -> Self {
        let app = App::new();
        let seen = app.log.len();
        Self {
            app,
            seen,
            seen_errors: 0,
        }
    }

    /// Opens a DWG or DXF file, replacing the current drawing. The format is read from the
    /// file's contents, not its name.
    ///
    /// # Errors
    /// A message when the file cannot be read or is not a supported drawing.
    pub fn open(&mut self, path: &str) -> Result<String, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("cannot read {path}: {e}"))?;
        self.app.open_bytes(path, &bytes);
        let lines = self.take_log();
        if let Some(bad) = lines.iter().find(|l| l.starts_with("Cannot open")) {
            return Err(bad.clone());
        }
        Ok(lines.join("\n"))
    }

    /// Replaces the drawing with an empty one.
    pub fn new_drawing(&mut self) {
        self.app.new_drawing();
        self.take_log();
    }

    /// Runs one command or answer, as if typed and entered.
    pub fn run_line(&mut self, line: &str) -> RunReport {
        self.run_script(line)
    }

    /// Runs a script: one command or answer per line. Blank lines and lines starting with `;`
    /// are skipped. A command still waiting at the end is cancelled and reported.
    pub fn run_script(&mut self, script: &str) -> RunReport {
        for line in script.lines() {
            let t = line.trim();
            if t.is_empty() || t.starts_with(';') {
                continue;
            }
            // Blank lines are skipped, so a bare Enter is written `<enter>`.
            let input = if t.eq_ignore_ascii_case(ENTER) { "" } else { t };
            self.app.submit(input);
        }
        let unfinished = if self.app.prompt.is_empty() {
            None
        } else {
            let p = self.app.prompt.clone();
            self.app.submit("ESC");
            Some(p)
        };
        let log = self.take_log();
        let mut errors: Vec<String> = self
            .app
            .errors
            .get(self.seen_errors..)
            .unwrap_or_default()
            .to_vec();
        self.seen_errors = self.app.errors.len();
        for l in &log {
            if is_error(l) && !errors.contains(l) {
                errors.push(l.clone());
            }
        }
        RunReport {
            log,
            errors,
            unfinished,
        }
    }

    fn take_log(&mut self) -> Vec<String> {
        let out = self.app.log.get(self.seen..).unwrap_or_default().to_vec();
        self.seen = self.app.log.len();
        out
    }

    /// Writes the drawing to `path` as DXF, DWG or PDF, by extension. Returns a note about
    /// anything the format left out.
    ///
    /// # Errors
    /// A message when there is no drawing, the extension is unknown, or the write fails.
    pub fn save(&self, path: &str) -> Result<String, String> {
        let (bytes, note) = match Format::from_path(path)? {
            Format::Pdf => (self.app.plot_pdf()?, String::new()),
            Format::Dxf | Format::Dwg => self
                .app
                .save_bytes_as(path)
                .ok_or("No drawing is open.")??,
        };
        std::fs::write(path, bytes).map_err(|e| format!("cannot write {path}: {e}"))?;
        Ok(note)
    }

    /// Counts the entities of the open drawing.
    #[must_use]
    pub fn summary(&self) -> Summary {
        let mut s = Summary::default();
        let Some(doc) = self.app.document() else {
            return s;
        };
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for o in doc.db.objects() {
            let ObjectKind::Entity {
                geometry, layer, ..
            } = &o.kind
            else {
                continue;
            };
            *s.entities
                .entry(kind_name(geometry).to_string())
                .or_default() += 1;
            *s.layers.entry(layer.clone()).or_default() += 1;
            for p in mcad_app::pick::outline(geometry) {
                lo = [lo[0].min(p[0]), lo[1].min(p[1])];
                hi = [hi[0].max(p[0]), hi[1].max(p[1])];
            }
        }
        if lo[0] <= hi[0] {
            s.extents = Some((lo, hi));
        }
        s
    }

    /// Lists entities, optionally only those of one type or one layer (both without regard to
    /// case), up to `limit` of them.
    #[must_use]
    pub fn entities(
        &self,
        kind: Option<&str>,
        layer: Option<&str>,
        limit: usize,
    ) -> Vec<EntityInfo> {
        let Some(doc) = self.app.document() else {
            return Vec::new();
        };
        doc.db
            .objects()
            .filter_map(|o| {
                let ObjectKind::Entity {
                    geometry, layer: l, ..
                } = &o.kind
                else {
                    return None;
                };
                let k = kind_name(geometry);
                if kind.is_some_and(|w| !w.eq_ignore_ascii_case(k))
                    || layer.is_some_and(|w| !w.eq_ignore_ascii_case(l))
                {
                    return None;
                }
                Some(EntityInfo {
                    handle: format!("{:X}", o.handle.0),
                    kind: k,
                    layer: l.clone(),
                    detail: describe(geometry),
                })
            })
            .take(limit)
            .collect()
    }
}

/// The script word for pressing Enter on an empty line.
pub const ENTER: &str = "<enter>";

/// Log lines the application writes for a failure without going through the session's error
/// path, such as a file that could not be written.
fn is_error(line: &str) -> bool {
    line.starts_with("Cannot") || line.starts_with("Invalid") || line.starts_with("No drawing")
}

/// The DXF-style name of an entity type.
#[must_use]
pub fn kind_name(e: &Entity) -> &'static str {
    match e {
        Entity::Line(_) | Entity::Line3 { .. } => "LINE",
        Entity::Circle(_) => "CIRCLE",
        Entity::Arc { .. } => "ARC",
        Entity::Text { .. } => "TEXT",
        Entity::Polyline(_) => "LWPOLYLINE",
        Entity::Ellipse(_) => "ELLIPSE",
        Entity::Spline(_) => "SPLINE",
        Entity::Point(_) | Entity::Point3(_) => "POINT",
        Entity::Solid3(_) => "3DSOLID",
        Entity::Ray { .. } => "RAY",
        Entity::Xline { .. } => "XLINE",
    }
}

fn describe(e: &Entity) -> String {
    let pt = |x: f64, y: f64| format!("({x:.4},{y:.4})");
    match e {
        Entity::Line(l) => format!("from {} to {}", pt(l.a.x, l.a.y), pt(l.b.x, l.b.y)),
        Entity::Circle(c) => format!(
            "center {} radius {:.4}",
            pt(c.center.x, c.center.y),
            c.radius
        ),
        Entity::Arc {
            arc,
            start_deg,
            end_deg,
        } => format!(
            "center {} radius {:.4} from {start_deg:.2} to {end_deg:.2} degrees",
            pt(arc.center.x, arc.center.y),
            arc.radius
        ),
        Entity::Text {
            at, value, height, ..
        } => format!("at {} height {height:.4} {value:?}", pt(at.x, at.y)),
        Entity::Point(p) => format!("at {}", pt(p.x, p.y)),
        Entity::Line3 { a, b } => format!(
            "from ({:.4},{:.4},{:.4}) to ({:.4},{:.4},{:.4})",
            a.x, a.y, a.z, b.x, b.y, b.z
        ),
        Entity::Point3(p) => format!("at ({:.4},{:.4},{:.4})", p.x, p.y, p.z),
        other => format!("{} entity", kind_name(other)),
    }
}
