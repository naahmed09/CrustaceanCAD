//! Inquiry commands and groups: DIST (MEASUREGEOM), AREA, ID, LIST, the calculator behind QUICKCALC
//! (CAL), and GROUP, UNGROUP and GROUPSELECT.
//!
//! Results are written to the command line, as the originals do. Groups live in the application
//! for the session; they are not saved in the file yet.

use super::{App, Pending};
use mcad_db::{Entity, Handle};
use std::f64::consts::PI;

type P = [f64; 2];

/// Which inquiry is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Dist,
    Area,
    Id,
    Calc,
}

/// A running inquiry and its points.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Op {
    pub kind: Kind,
    pub pts: Vec<P>,
}

impl Kind {
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "DIST" | "MEASUREGEOM" => Self::Dist,
            "AREA" => Self::Area,
            "ID" => Self::Id,
            "CAL" | "QUICKCALC" => Self::Calc,
            _ => return None,
        })
    }
}

fn parse_point(text: &str, from: Option<P>) -> Option<P> {
    let (rel, body) = text.strip_prefix('@').map_or((false, text), |r| (true, r));
    let (x, y) = body.split_once(',')?;
    let (x, y): (f64, f64) = (x.trim().parse().ok()?, y.trim().parse().ok()?);
    if rel {
        let f = from?;
        Some([f[0] + x, f[1] + y])
    } else {
        Some([x, y])
    }
}

fn shoelace(pts: &[P]) -> (f64, f64) {
    let n = pts.len();
    let mut a = 0.0;
    let mut per = 0.0;
    for i in 0..n {
        let (p, q) = (pts[i], pts[(i + 1) % n]);
        a += p[0] * q[1] - q[0] * p[1];
        per += (q[0] - p[0]).hypot(q[1] - p[1]);
    }
    (a.abs() / 2.0, per)
}

/// Describes one entity for LIST.
fn describe(e: &Entity, layer: &str) -> Vec<String> {
    let mut v = Vec::new();
    match e {
        Entity::Line(l) => {
            v.push(format!("LINE    Layer: {layer}"));
            v.push(format!("  from point, X={:.4}  Y={:.4}", l.a.x, l.a.y));
            v.push(format!("    to point, X={:.4}  Y={:.4}", l.b.x, l.b.y));
            let (dx, dy) = (l.b.x - l.a.x, l.b.y - l.a.y);
            v.push(format!(
                "  Length = {:.4},  Angle in XY Plane = {:.0}",
                dx.hypot(dy),
                dy.atan2(dx).to_degrees().rem_euclid(360.0)
            ));
        }
        Entity::Circle(c) => {
            v.push(format!("CIRCLE    Layer: {layer}"));
            v.push(format!(
                "  center point, X={:.4}  Y={:.4}",
                c.center.x, c.center.y
            ));
            v.push(format!("  radius {:.4}", c.radius));
            v.push(format!("  circumference {:.4}", 2.0 * PI * c.radius));
            v.push(format!("  area {:.4}", PI * c.radius * c.radius));
        }
        Entity::Arc { arc, .. } => {
            v.push(format!("ARC    Layer: {layer}"));
            v.push(format!(
                "  center point, X={:.4}  Y={:.4}",
                arc.center.x, arc.center.y
            ));
            v.push(format!("  radius {:.4}", arc.radius));
            v.push(format!(
                "  start angle {:.0}  end angle {:.0}",
                arc.start.to_degrees(),
                arc.end.to_degrees()
            ));
            v.push(format!(
                "  length {:.4}",
                arc.radius * (arc.end - arc.start)
            ));
        }
        Entity::Polyline(pl) => {
            v.push(format!("LWPOLYLINE    Layer: {layer}"));
            v.push(format!(
                "  {}, {} vertices",
                if pl.closed { "Closed" } else { "Open" },
                pl.vertices.len()
            ));
            for p in &pl.vertices {
                v.push(format!(
                    "  at point  X={:.4}  Y={:.4}",
                    p.point.x, p.point.y
                ));
            }
        }
        Entity::Solid3(s) => {
            v.push(format!("3DSOLID    Layer: {layer}"));
            v.push(format!(
                "  made by {}, {} triangles",
                s.name,
                s.triangles.len()
            ));
            if let Some((lo, hi)) = s.bounds() {
                v.push(format!(
                    "  bounding box, min X={:.4}  Y={:.4}  Z={:.4}",
                    lo[0], lo[1], lo[2]
                ));
                v.push(format!(
                    "                max X={:.4}  Y={:.4}  Z={:.4}",
                    hi[0], hi[1], hi[2]
                ));
            }
            let mp = mcad_brep::solids::mass_properties(&s.triangles);
            v.push(format!(
                "  volume {:.4}  surface area {:.4}",
                mp.volume, mp.area
            ));
            v.push(format!(
                "  centroid X={:.4}  Y={:.4}  Z={:.4}",
                mp.centroid[0], mp.centroid[1], mp.centroid[2]
            ));
        }
        Entity::Line3 { a, b } => {
            v.push(format!("LINE    Layer: {layer}"));
            v.push(format!(
                "  from point, X={:.4}  Y={:.4}  Z={:.4}",
                a.x, a.y, a.z
            ));
            v.push(format!(
                "    to point, X={:.4}  Y={:.4}  Z={:.4}",
                b.x, b.y, b.z
            ));
            let (dx, dy, dz) = (b.x - a.x, b.y - a.y, b.z - a.z);
            v.push(format!(
                "  Length = {:.4},  Angle in XY Plane = {:.0}",
                (dx * dx + dy * dy + dz * dz).sqrt(),
                dy.atan2(dx).to_degrees().rem_euclid(360.0)
            ));
            v.push(format!(
                "  Delta X = {dx:.4}, Delta Y = {dy:.4}, Delta Z = {dz:.4}"
            ));
        }
        Entity::Point3(p) => {
            v.push(format!("POINT    Layer: {layer}"));
            v.push(format!(
                "  at point, X={:.4}  Y={:.4}  Z={:.4}",
                p.x, p.y, p.z
            ));
        }
        Entity::Point(p) => {
            v.push(format!("POINT    Layer: {layer}"));
            v.push(format!("  at point, X={:.4}  Y={:.4}", p.x, p.y));
        }
        Entity::Text {
            at, value, height, ..
        } => {
            v.push(format!("TEXT    Layer: {layer}"));
            v.push(format!("  at point, X={:.4}  Y={:.4}", at.x, at.y));
            v.push(format!("  height {height:.4}"));
            v.push(format!("  text: {value}"));
        }
        Entity::Ellipse(_) => v.push(format!("ELLIPSE    Layer: {layer}")),
        Entity::Spline(_) => v.push(format!("SPLINE    Layer: {layer}")),
        Entity::Ray { .. } => v.push(format!("RAY    Layer: {layer}")),
        Entity::Xline { .. } => v.push(format!("XLINE    Layer: {layer}")),
    }
    v
}

impl App {
    /// Starts an inquiry that needs points or an expression.
    pub(crate) fn start_inquiry(&mut self, kind: Kind) {
        let op = Op {
            kind,
            pts: Vec::new(),
        };
        self.prompt = prompt_for(&op).to_string();
        self.pending = Some(Pending::Inquiry(op));
    }

    /// Typed input (or a clicked point) while an inquiry runs.
    pub(crate) fn inquiry_input(&mut self, mut op: Op, text: &str) {
        match op.kind {
            Kind::Calc => {
                if text.is_empty() {
                    self.prompt.clear();
                    return;
                }
                match calc(text) {
                    Ok(v) => self.log.push(format!("= {}", fmt_num(v))),
                    Err(e) => self.log.push(format!("Cannot evaluate: {e}")),
                }
            }
            Kind::Id => match parse_point(text, None) {
                Some(p) => {
                    self.log
                        .push(format!("X = {:.4}  Y = {:.4}  Z = 0.0000", p[0], p[1]));
                    self.prompt.clear();
                    return;
                }
                None => {
                    if text.is_empty() {
                        self.prompt.clear();
                        return;
                    }
                    self.log.push("Point required.".to_string());
                }
            },
            Kind::Dist => match parse_point(text, op.pts.last().copied()) {
                Some(p) => {
                    op.pts.push(p);
                    if op.pts.len() == 2 {
                        let (a, b) = (op.pts[0], op.pts[1]);
                        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                        self.log.push(format!(
                            "Distance = {:.4},  Angle in XY Plane = {:.0},  Delta X = {:.4},  Delta Y = {:.4}",
                            dx.hypot(dy),
                            dy.atan2(dx).to_degrees().rem_euclid(360.0),
                            dx,
                            dy
                        ));
                        self.prompt.clear();
                        self.last_point = None;
                        return;
                    }
                    self.last_point = Some(p);
                }
                None => {
                    if text.is_empty() {
                        self.prompt.clear();
                        return;
                    }
                    self.log.push("Point required.".to_string());
                }
            },
            Kind::Area => {
                if text.is_empty() {
                    if op.pts.len() >= 3 {
                        let (a, per) = shoelace(&op.pts);
                        self.log
                            .push(format!("Area = {a:.4},  Perimeter = {per:.4}"));
                    } else {
                        self.log.push("Need at least three points.".to_string());
                    }
                    self.prompt.clear();
                    self.last_point = None;
                    return;
                }
                match parse_point(text, op.pts.last().copied()) {
                    Some(p) => {
                        op.pts.push(p);
                        self.last_point = Some(p);
                    }
                    None => self.log.push("Point required.".to_string()),
                }
            }
        }
        self.prompt = prompt_for(&op).to_string();
        self.pending = Some(Pending::Inquiry(op));
    }

    /// LIST: describes the selected objects.
    pub(crate) fn list_selection(&mut self) {
        let handles = self.selected_handles();
        if handles.is_empty() {
            self.log
                .push("Select objects first, then run LIST.".to_string());
            return;
        }
        let layer = self.shell.cad.current_layer.clone();
        for h in handles {
            if let Some(e) = self.entity_of(h) {
                for line in describe(&e, &layer) {
                    self.log.push(line);
                }
            }
        }
    }

    /// MASSPROP: volume, area, centroid and inertia of the selected solids together.
    pub(crate) fn massprop(&mut self) {
        let mut tris: Vec<[[f64; 3]; 3]> = Vec::new();
        let sel = self.selected_handles();
        for (h, e) in self.entities() {
            if let Entity::Solid3(s) = e {
                if sel.is_empty() || sel.contains(&h) {
                    tris.extend(s.triangles.iter().copied());
                }
            }
        }
        if tris.is_empty() {
            self.log.push("No solids to measure.".to_string());
            return;
        }
        let m = mcad_brep::solids::mass_properties(&tris);
        let (c, i) = (m.centroid, m.inertia);
        self.log.push("MASS PROPERTIES (density 1)".to_string());
        self.log.push(format!("  Volume: {:.4}", m.volume));
        self.log.push(format!("  Surface area: {:.4}", m.area));
        self.log.push(format!(
            "  Centroid: X={:.4}  Y={:.4}  Z={:.4}",
            c[0], c[1], c[2]
        ));
        self.log.push(format!(
            "  Moments of inertia about the centroid: Ixx={:.4}  Iyy={:.4}  Izz={:.4}",
            i[0], i[1], i[2]
        ));
        self.log.push(format!(
            "  Products of inertia: Ixy={:.4}  Iyz={:.4}  Izx={:.4}",
            i[3], i[4], i[5]
        ));
    }

    /// GROUP: makes the selected objects one group.
    pub(crate) fn group_selection(&mut self) {
        let sel = self.selected_handles();
        if sel.len() < 2 {
            self.log
                .push("Select two or more objects, then run GROUP.".to_string());
            return;
        }
        self.groups.retain(|g| !sel.iter().any(|h| g.contains(h)));
        let n = self.groups.len() + 1;
        self.groups.push(sel.clone());
        self.log.push(format!(
            "Group *A{n} has been created with {} objects.",
            sel.len()
        ));
    }

    /// UNGROUP: dissolves every group that holds a selected object.
    pub(crate) fn ungroup_selection(&mut self) {
        let sel = self.selected_handles();
        let before = self.groups.len();
        self.groups.retain(|g| !sel.iter().any(|h| g.contains(h)));
        let n = before - self.groups.len();
        self.log.push(format!("{n} group(s) dissolved."));
    }

    /// Adds the other members of any group that holds a picked object.
    pub(crate) fn expand_groups(&self, mut set: Vec<Handle>) -> Vec<Handle> {
        for g in &self.groups {
            if set.iter().any(|h| g.contains(h)) {
                for h in g {
                    if !set.contains(h) {
                        set.push(*h);
                    }
                }
            }
        }
        set
    }
}

fn prompt_for(op: &Op) -> &'static str {
    match (op.kind, op.pts.len()) {
        (Kind::Dist, 0) => "Specify first point:",
        (Kind::Dist, _) => "Specify second point:",
        (Kind::Area, 0) => "Specify first corner point:",
        (Kind::Area, _) => "Specify next corner point, or press Enter for total:",
        (Kind::Id, _) => "Specify point:",
        (Kind::Calc, _) => "Enter an expression:",
    }
}

fn fmt_num(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{v:.0}")
    } else {
        format!("{v:.6}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    }
}

// ---- calculator -----------------------------------------------------------------------------------

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

/// Evaluates an arithmetic expression: `+ - * / ^`, parentheses, `pi`, and the functions
/// `sqrt sin cos tan asin acos atan abs ln log` (angles in degrees).
///
/// # Errors
/// A message when the expression cannot be read.
pub(crate) fn calc(text: &str) -> Result<f64, String> {
    let mut p = Parser {
        s: text.as_bytes(),
        i: 0,
    };
    let v = p.expr()?;
    p.ws();
    if p.i < p.s.len() {
        return Err(format!("unexpected '{}'", p.s[p.i] as char));
    }
    if v.is_finite() {
        Ok(v)
    } else {
        Err("the result is not a number".to_string())
    }
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i] == b' ' {
            self.i += 1;
        }
    }
    fn peek(&mut self) -> Option<u8> {
        self.ws();
        self.s.get(self.i).copied()
    }
    fn expr(&mut self) -> Result<f64, String> {
        let mut v = self.term()?;
        while let Some(c) = self.peek() {
            match c {
                b'+' => {
                    self.i += 1;
                    v += self.term()?;
                }
                b'-' => {
                    self.i += 1;
                    v -= self.term()?;
                }
                _ => break,
            }
        }
        Ok(v)
    }
    fn term(&mut self) -> Result<f64, String> {
        let mut v = self.power()?;
        while let Some(c) = self.peek() {
            match c {
                b'*' => {
                    self.i += 1;
                    v *= self.power()?;
                }
                b'/' => {
                    self.i += 1;
                    let d = self.power()?;
                    if d == 0.0 {
                        return Err("division by zero".to_string());
                    }
                    v /= d;
                }
                _ => break,
            }
        }
        Ok(v)
    }
    fn power(&mut self) -> Result<f64, String> {
        let base = self.unary()?;
        if self.peek() == Some(b'^') {
            self.i += 1;
            let e = self.power()?;
            return Ok(base.powf(e));
        }
        Ok(base)
    }
    fn unary(&mut self) -> Result<f64, String> {
        match self.peek() {
            Some(b'-') => {
                self.i += 1;
                Ok(-self.unary()?)
            }
            Some(b'+') => {
                self.i += 1;
                self.unary()
            }
            _ => self.atom(),
        }
    }
    fn atom(&mut self) -> Result<f64, String> {
        match self.peek() {
            Some(b'(') => {
                self.i += 1;
                let v = self.expr()?;
                if self.peek() != Some(b')') {
                    return Err("missing )".to_string());
                }
                self.i += 1;
                Ok(v)
            }
            Some(c) if c.is_ascii_digit() || c == b'.' => {
                let start = self.i;
                while self.i < self.s.len()
                    && (self.s[self.i].is_ascii_digit() || self.s[self.i] == b'.')
                {
                    self.i += 1;
                }
                std::str::from_utf8(&self.s[start..self.i])
                    .ok()
                    .and_then(|t| t.parse().ok())
                    .ok_or_else(|| "bad number".to_string())
            }
            Some(c) if c.is_ascii_alphabetic() => {
                let start = self.i;
                while self.i < self.s.len() && self.s[self.i].is_ascii_alphabetic() {
                    self.i += 1;
                }
                let name = String::from_utf8_lossy(&self.s[start..self.i]).to_ascii_lowercase();
                if name == "pi" {
                    return Ok(PI);
                }
                if self.peek() != Some(b'(') {
                    return Err(format!("unknown name {name}"));
                }
                self.i += 1;
                let a = self.expr()?;
                if self.peek() != Some(b')') {
                    return Err("missing )".to_string());
                }
                self.i += 1;
                let rad = a.to_radians();
                Ok(match name.as_str() {
                    "sqrt" => a.sqrt(),
                    "sin" => rad.sin(),
                    "cos" => rad.cos(),
                    "tan" => rad.tan(),
                    "asin" => a.asin().to_degrees(),
                    "acos" => a.acos().to_degrees(),
                    "atan" => a.atan().to_degrees(),
                    "abs" => a.abs(),
                    "ln" => a.ln(),
                    "log" => a.log10(),
                    _ => return Err(format!("unknown function {name}")),
                })
            }
            Some(c) => Err(format!("unexpected '{}'", c as char)),
            None => Err("the expression ends too soon".to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcad_geom::{LineSeg, Point2};

    fn line(a: P, b: P) -> Entity {
        Entity::Line(LineSeg {
            a: Point2::new(a[0], a[1]),
            b: Point2::new(b[0], b[1]),
        })
    }

    fn app() -> App {
        let mut a = App::new();
        a.view = crate::View {
            center: [0.0, 0.0],
            px_per_unit: 20.0,
            ..Default::default()
        };
        a
    }

    #[test]
    fn calculator_follows_precedence_and_functions() {
        assert_eq!(calc("2+3*4"), Ok(14.0));
        assert_eq!(calc("(2+3)*4"), Ok(20.0));
        assert_eq!(calc("2^3^2"), Ok(512.0));
        assert_eq!(calc("-3+5"), Ok(2.0));
        assert!((calc("sqrt(16)+sin(90)").unwrap_or(0.0) - 5.0).abs() < 1e-9);
        assert!(calc("1/0").is_err());
        assert!(calc("2+").is_err());
    }

    #[test]
    fn dist_reports_distance_angle_and_deltas() {
        let mut a = app();
        a.submit("DI");
        a.click_world([0.0, 0.0]);
        a.click_world([3.0, 4.0]);
        assert!(
            a.log
                .iter()
                .any(|l| l.contains("Distance = 5.0000") && l.contains("Delta Y = 4.0000"))
        );
    }

    #[test]
    fn area_adds_up_a_polygon_on_enter() {
        let mut a = app();
        a.submit("AREA");
        for p in ["0,0", "4,0", "4,3"] {
            a.submit(p);
        }
        a.submit("");
        assert!(
            a.log
                .iter()
                .any(|l| l.contains("Area = 6.0000") && l.contains("Perimeter = 12.0000"))
        );
    }

    #[test]
    fn list_describes_selected_objects_and_id_reports_a_point() {
        let mut a = app();
        a.add_entity(line([0.0, 0.0], [3.0, 4.0]));
        a.select_all();
        a.submit("LI");
        assert!(a.log.iter().any(|l| l.contains("Length = 5.0000")));
        a.submit("ID");
        a.submit("1,2");
        assert!(a.log.iter().any(|l| l.contains("X = 1.0000  Y = 2.0000")));
    }

    #[test]
    fn grouped_objects_are_selected_together_until_ungrouped() {
        let mut a = app();
        a.add_entity(line([0.0, 0.0], [2.0, 0.0]));
        a.add_entity(line([0.0, 5.0], [2.0, 5.0]));
        a.select_all();
        a.submit("G");
        a.submit("ESC");
        a.click_world([1.0, 0.0]);
        assert_eq!(a.selected_handles().len(), 2);
        a.submit("UNGROUP");
        a.click_world([30.0, 30.0]);
        a.click_world([1.0, 0.0]);
        assert_eq!(a.selected_handles().len(), 1);
    }
}

#[cfg(test)]
mod variant_tests {
    use super::*;

    #[test]
    fn circle_and_arc_variants_run_from_the_app() {
        let mut a = App::new();
        for line in [
            "_CIRCLE3P",
            "1,0",
            "0,1",
            "-1,0",
            "_ARCSCE",
            "1,0",
            "0,0",
            "0,2",
        ] {
            a.submit(line);
        }
        assert_eq!(a.entities().len(), 2, "{:?}", a.log);
        assert!(
            !a.log
                .iter()
                .any(|l| l.contains("not available") || l.contains("Unknown")),
            "{:?}",
            a.log
        );
    }
}
