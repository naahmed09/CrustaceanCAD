//! CHAMFER, BREAK, JOIN, STRETCH and ARRAY (rectangular and polar), run by the application.
//!
//! Limits: CHAMFER and BREAK work on lines. JOIN merges lines that touch end to end (into one
//! line when they are collinear, otherwise into a polyline). STRETCH moves line ends, circle and
//! arc centres, points, text anchors and polyline vertices that lie inside the window. ARRAY has
//! no path option yet.

use super::{App, Pending, modify, replace_geometry};
use mcad_cmd::geomods;
use mcad_db::{Entity, Handle};
use mcad_geom::{LineSeg, Point2, Polyline2, Vertex2};

type P = [f64; 2];

/// Which command is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Chamfer,
    Break,
    Join,
    Stretch,
    Array,
    Pedit,
}

impl Kind {
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "CHAMFER" => Self::Chamfer,
            "BREAK" => Self::Break,
            "JOIN" => Self::Join,
            "STRETCH" => Self::Stretch,
            "ARRAY" => Self::Array,
            "PEDIT" => Self::Pedit,
            _ => return None,
        })
    }
}

/// Where the command is in its prompts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    /// Collecting objects with clicks or a window; Enter ends.
    Select,
    Corner1,
    Corner2,
    Base,
    Second,
    Dist1,
    Dist2,
    PickFirst,
    PickSecond,
    BreakFirst,
    BreakSecond,
    ArrayType,
    Rows,
    Cols,
    RowSpacing,
    ColSpacing,
    PolarCenter,
    PolarCount,
    PolarAngle,
    /// PEDIT: asking whether to turn a line or arc into a polyline.
    PeditConvert,
    /// PEDIT: waiting for an option keyword.
    PeditOpt,
    /// STRETCH: the points of a crossing polygon.
    PolyPts,
    /// BREAK: asking for a new first break point.
    BreakNewFirst,
    /// ARRAY path: choosing the path object.
    PathPick,
    /// ARRAY path: the number of items.
    PathCount,
}

/// A running command and what it has collected.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Op {
    pub kind: Kind,
    pub stage: Stage,
    pub pts: Vec<P>,
    pub nums: Vec<f64>,
    pub first: Option<Handle>,
    /// PEDIT: the polylines being edited.
    pub targets: Vec<Handle>,
    /// PEDIT: what to put back for the U option, newest last.
    pub undo: Vec<(Handle, Entity)>,
}

impl Op {
    /// True while clicks pick objects rather than give points.
    pub(crate) fn selecting(&self) -> bool {
        matches!(
            self.stage,
            Stage::Select
                | Stage::PickFirst
                | Stage::PickSecond
                | Stage::BreakFirst
                | Stage::PathPick
        )
    }
}

/// A line, arc, circle or polyline flattened to a path, with the length up to each point.
pub(super) struct PathInfo {
    flat: Vec<Point2>,
    cum: Vec<f64>,
    /// True for a circle or a closed polyline.
    pub closed: bool,
    /// The whole length.
    pub total: f64,
}

impl PathInfo {
    /// The point `s` along the path (clamped to its ends).
    pub(super) fn at(&self, s: f64) -> Option<P> {
        let s = s.clamp(0.0, self.total);
        let i = self
            .cum
            .iter()
            .rposition(|c| *c <= s)
            .unwrap_or(0)
            .min(self.flat.len() - 2);
        let seg = self.cum.get(i + 1)? - self.cum.get(i)?;
        let t = if seg > 0.0 {
            (s - self.cum.get(i)?) / seg
        } else {
            0.0
        };
        let (a, b) = (self.flat.get(i)?, self.flat.get(i + 1)?);
        Some([a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t])
    }
}

/// The path of a line, arc, circle or polyline. `None` for other objects or an empty path.
pub(super) fn path_info(e: &Entity) -> Option<PathInfo> {
    use mcad_geom::Curve2;
    use mcad_geom::curve2::bulge_points;
    let (flat, closed): (Vec<Point2>, bool) = match e {
        Entity::Line(l) => (vec![l.a, l.b], false),
        Entity::Arc { arc, .. } => {
            let sweep = arc.end - arc.start;
            let k = ((sweep.abs() / 0.05).ceil() as usize).max(2);
            (
                (0..=k)
                    .map(|i| arc.eval(arc.start + sweep * i as f64 / k as f64))
                    .collect(),
                false,
            )
        }
        Entity::Circle(c) => (
            (0..=180)
                .map(|i| {
                    let t = std::f64::consts::TAU * f64::from(i) / 180.0;
                    Point2::new(
                        c.center.x + c.radius * t.cos(),
                        c.center.y + c.radius * t.sin(),
                    )
                })
                .collect(),
            true,
        ),
        Entity::Polyline(pl) => {
            let v = &pl.vertices;
            let count = if pl.closed {
                v.len()
            } else {
                v.len().saturating_sub(1)
            };
            let mut pts: Vec<Point2> = Vec::new();
            for i in 0..count {
                let (a, b) = (v.get(i)?, v.get((i + 1) % v.len())?);
                let seg = bulge_points(a.point, b.point, a.bulge);
                pts.extend(seg.into_iter().skip(usize::from(i > 0)));
            }
            (pts, pl.closed)
        }
        _ => return None,
    };
    if flat.len() < 2 {
        return None;
    }
    let mut cum = vec![0.0];
    for w in flat.windows(2) {
        let last = *cum.last()?;
        cum.push(last + (w[1].x - w[0].x).hypot(w[1].y - w[0].y));
    }
    let total = *cum.last()?;
    (total > 0.0).then_some(PathInfo {
        flat,
        cum,
        closed,
        total,
    })
}

/// `n` points spaced evenly along a line, arc, circle or polyline, the first at its start.
/// `None` for other objects or fewer than two items.
fn path_points(e: &Entity, n: u32) -> Option<Vec<P>> {
    if n < 2 {
        return None;
    }
    let info = path_info(e)?;
    let step = if info.closed {
        info.total / f64::from(n)
    } else {
        info.total / f64::from(n - 1)
    };
    (0..n).map(|k| info.at(step * f64::from(k))).collect()
}

fn pt(p: Point2) -> P {
    [p.x, p.y]
}
fn p2(p: P) -> Point2 {
    Point2::new(p[0], p[1])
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

fn prompt_for(op: &Op) -> String {
    match op.stage {
        Stage::Select => match op.kind {
            Kind::Join => "Select objects to join:".to_string(),
            Kind::Pedit => super::pedit::prompt(op),
            _ => "Select objects:".to_string(),
        },
        Stage::Corner1 => "Specify first corner or [CPolygon]:".to_string(),
        Stage::PolyPts => "Specify next polygon point, or Enter to finish:".to_string(),
        Stage::BreakNewFirst => "Specify first break point:".to_string(),
        Stage::Corner2 => "Specify opposite corner:".to_string(),
        Stage::Base => "Specify base point:".to_string(),
        Stage::Second => "Specify second point of displacement:".to_string(),
        Stage::Dist1 => "Specify first chamfer distance:".to_string(),
        Stage::Dist2 => "Specify second chamfer distance:".to_string(),
        Stage::PickFirst => "Select first line or [Distance]:".to_string(),
        Stage::PickSecond => "Select second line:".to_string(),
        Stage::BreakFirst => "Select object to break:".to_string(),
        Stage::BreakSecond if op.nums.first() == Some(&1.0) => "Specify break point:".to_string(),
        Stage::BreakSecond => "Specify second break point or [First point]:".to_string(),
        Stage::ArrayType => "Enter array type [Rectangular/PAth/POlar] <Rectangular>:".to_string(),
        Stage::PathPick => "Select path curve (line, arc, circle or polyline):".to_string(),
        Stage::PathCount => "Enter number of items along the path:".to_string(),
        Stage::Rows => "Enter the number of rows:".to_string(),
        Stage::Cols => "Enter the number of columns:".to_string(),
        Stage::RowSpacing => "Specify the distance between rows:".to_string(),
        Stage::ColSpacing => "Specify the distance between columns:".to_string(),
        Stage::PolarCenter => "Specify center point of array:".to_string(),
        Stage::PolarCount => "Enter number of items in the array:".to_string(),
        Stage::PolarAngle => "Specify the angle to fill (+=ccw, -=cw) <360>:".to_string(),
        Stage::PeditConvert | Stage::PeditOpt => super::pedit::prompt(op),
    }
}

/// The crossing window of STRETCH: a rectangle, or a polygon (the CP option).
#[derive(Debug, Clone, PartialEq)]
enum Win {
    Rect(P, P),
    Poly(Vec<P>),
}

impl Win {
    fn contains(&self, p: Point2) -> bool {
        match self {
            Self::Rect(lo, hi) => p.x >= lo[0] && p.x <= hi[0] && p.y >= lo[1] && p.y <= hi[1],
            Self::Poly(v) => {
                // Even-odd rule.
                let mut inside = false;
                let mut j = v.len().wrapping_sub(1);
                for (i, a) in v.iter().enumerate() {
                    let Some(b) = v.get(j) else { break };
                    if (a[1] > p.y) != (b[1] > p.y)
                        && p.x < (b[0] - a[0]) * (p.y - a[1]) / (b[1] - a[1]) + a[0]
                    {
                        inside = !inside;
                    }
                    j = i;
                }
                inside
            }
        }
    }
}

/// The window, the base point and the target of a STRETCH from what the op has collected.
fn stretch_parts(op: &Op) -> Option<(Win, P, Option<P>)> {
    if let Some(n) = op.nums.first().map(|n| *n as usize) {
        let poly = op.pts.get(..n)?.to_vec();
        return Some((Win::Poly(poly), *op.pts.get(n)?, op.pts.get(n + 1).copied()));
    }
    let (a, b) = (op.pts.first()?, op.pts.get(1)?);
    let win = Win::Rect(
        [a[0].min(b[0]), a[1].min(b[1])],
        [a[0].max(b[0]), a[1].max(b[1])],
    );
    Some((win, *op.pts.get(2)?, op.pts.get(3).copied()))
}

/// Moves the points of `e` that lie inside the window by `d`.
fn stretch_entity(e: &Entity, win: &Win, d: P) -> Entity {
    let inside = |p: Point2| win.contains(p);
    let sh = |p: Point2| {
        if inside(p) {
            Point2::new(p.x + d[0], p.y + d[1])
        } else {
            p
        }
    };
    match e {
        Entity::Line(l) => Entity::Line(LineSeg {
            a: sh(l.a),
            b: sh(l.b),
        }),
        Entity::Circle(c) => {
            let mut c = *c;
            c.center = sh(c.center);
            Entity::Circle(c)
        }
        Entity::Arc {
            arc,
            start_deg,
            end_deg,
        } => {
            let mut a = *arc;
            a.center = sh(a.center);
            Entity::Arc {
                arc: a,
                start_deg: *start_deg,
                end_deg: *end_deg,
            }
        }
        Entity::Point(p) => Entity::Point(sh(*p)),
        Entity::Point3(p) => {
            let q = sh(Point2::new(p.x, p.y));
            Entity::Point3(mcad_geom::Point3::new(q.x, q.y, p.z))
        }
        Entity::Solid3(s) => Entity::Solid3(s.map_points(false, |p| {
            let q = sh(Point2::new(p[0], p[1]));
            [q.x, q.y, p[2]]
        })),
        Entity::Line3 { a, b } => {
            let (pa, pb) = (sh(Point2::new(a.x, a.y)), sh(Point2::new(b.x, b.y)));
            Entity::Line3 {
                a: mcad_geom::Point3::new(pa.x, pa.y, a.z),
                b: mcad_geom::Point3::new(pb.x, pb.y, b.z),
            }
        }
        Entity::Text {
            at,
            value,
            height,
            rotation_deg,
        } => Entity::Text {
            at: sh(*at),
            value: value.clone(),
            height: *height,
            rotation_deg: *rotation_deg,
        },
        Entity::Polyline(pl) => {
            let mut pl = pl.clone();
            for v in &mut pl.vertices {
                v.point = sh(v.point);
            }
            Entity::Polyline(pl)
        }
        other => other.clone(),
    }
}

/// Joins lines that meet end to end. Returns the joined entity, or `None` if they do not chain.
fn join_lines(lines: &[LineSeg]) -> Option<Entity> {
    let close = |a: Point2, b: Point2| (a.x - b.x).hypot(a.y - b.y) < 1e-6;
    let mut rest: Vec<LineSeg> = lines.to_vec();
    let first = rest.pop()?;
    let mut chain = vec![first.a, first.b];
    while !rest.is_empty() {
        let tail = *chain.last()?;
        let head = chain[0];
        let idx = rest.iter().position(|l| {
            close(l.a, tail) || close(l.b, tail) || close(l.a, head) || close(l.b, head)
        })?;
        let l = rest.remove(idx);
        if close(l.a, tail) {
            chain.push(l.b);
        } else if close(l.b, tail) {
            chain.push(l.a);
        } else if close(l.b, head) {
            chain.insert(0, l.a);
        } else {
            chain.insert(0, l.b);
        }
    }
    let (a, b) = (chain[0], *chain.last()?);
    let collinear = chain.windows(3).all(|w| {
        let cross = (w[1].x - w[0].x) * (w[2].y - w[1].y) - (w[1].y - w[0].y) * (w[2].x - w[1].x);
        cross.abs() < 1e-9
    });
    if collinear {
        return Some(Entity::Line(LineSeg { a, b }));
    }
    let closed = chain.len() > 2 && close(a, b);
    if closed {
        chain.pop();
    }
    Some(Entity::Polyline(Polyline2 {
        vertices: chain
            .into_iter()
            .map(|point| Vertex2 { point, bulge: 0.0 })
            .collect(),
        closed,
    }))
}

impl App {
    /// Starts one of the commands.
    /// ARRAYRECT, ARRAYPOLAR and ARRAYPATH: with objects already selected the type is preset.
    pub(crate) fn start_array_variant(&mut self, kind: &str) {
        self.start_edit2(Kind::Array);
        if let Some(Pending::Edit2(op)) = self.pending.take() {
            if op.stage == Stage::ArrayType {
                let key = match kind {
                    "ARRAYPOLAR" => "PO",
                    "ARRAYPATH" => "PA",
                    _ => "R",
                };
                self.edit2_input(op, key);
            } else {
                self.pending = Some(Pending::Edit2(op));
            }
        }
    }

    /// BREAKATPOINT: pick a line, then the one point to split it at.
    pub(crate) fn start_break_at_point(&mut self) {
        self.start_edit2(Kind::Break);
        if let Some(Pending::Edit2(op)) = &mut self.pending {
            op.nums = vec![1.0];
        }
    }

    pub(crate) fn start_edit2(&mut self, kind: Kind) {
        if kind == Kind::Pedit {
            self.pedit_start();
            return;
        }
        let have = self.selected_handles().len();
        let stage = match kind {
            Kind::Pedit => Stage::Select,
            Kind::Chamfer => Stage::PickFirst,
            Kind::Break => Stage::BreakFirst,
            Kind::Stretch => Stage::Corner1,
            Kind::Join | Kind::Array => {
                if have > 0 {
                    self.log.push(format!("{have} found"));
                    if kind == Kind::Join {
                        Stage::Select
                    } else {
                        Stage::ArrayType
                    }
                } else {
                    Stage::Select
                }
            }
        };
        let mut op = Op {
            kind,
            stage,
            pts: Vec::new(),
            nums: Vec::new(),
            first: None,
            targets: Vec::new(),
            undo: Vec::new(),
        };
        if kind == Kind::Chamfer {
            self.log.push(format!(
                "Chamfer distances: {} and {}",
                self.chamfer_d.0, self.chamfer_d.1
            ));
        }
        if kind == Kind::Join && have > 0 {
            // A preselection is joined at once.
            self.join_selection();
            self.prompt.clear();
            return;
        }
        if kind == Kind::Stretch {
            op.stage = Stage::Corner1;
        }
        self.prompt = prompt_for(&op);
        self.pending = Some(Pending::Edit2(op));
    }

    /// Typed input while one of the commands runs.
    pub(crate) fn edit2_input(&mut self, mut op: Op, text: &str) {
        if op.kind == Kind::Pedit {
            self.pedit_input(op, text);
            return;
        }
        let num = text.parse::<f64>().ok();
        match op.stage {
            Stage::Select => {
                if text.is_empty() {
                    let n = self.selected_handles().len();
                    if n == 0 {
                        self.prompt.clear();
                        return;
                    }
                    self.log.push(format!("{n} found"));
                    if op.kind == Kind::Join {
                        self.join_selection();
                        self.prompt.clear();
                        return;
                    }
                    op.stage = Stage::ArrayType;
                }
            }
            Stage::Corner1 if text.eq_ignore_ascii_case("CP") => {
                op.pts.clear();
                op.stage = Stage::PolyPts;
            }
            Stage::PolyPts => match parse_point(text, op.pts.last().copied()) {
                Some(p) => op.pts.push(p),
                None if text.is_empty() && op.pts.len() >= 3 => {
                    op.nums = vec![op.pts.len() as f64];
                    op.stage = Stage::Base;
                }
                None if text.is_empty() => {
                    self.prompt.clear();
                    return;
                }
                None => self.log.push("Point required.".to_string()),
            },
            Stage::BreakNewFirst => match parse_point(text, None) {
                Some(p) => {
                    op.pts = vec![p];
                    op.stage = Stage::BreakSecond;
                }
                None => self.log.push("Point required.".to_string()),
            },
            Stage::Corner1 | Stage::Corner2 | Stage::Base | Stage::Second | Stage::PolarCenter => {
                match parse_point(text, op.pts.last().copied()) {
                    Some(p) => {
                        op.pts.push(p);
                        op.stage = match op.stage {
                            Stage::Corner1 => Stage::Corner2,
                            Stage::Corner2 => Stage::Base,
                            Stage::Base => Stage::Second,
                            Stage::PolarCenter => Stage::PolarCount,
                            _ => {
                                self.finish_stretch(&op);
                                self.prompt.clear();
                                return;
                            }
                        };
                    }
                    None if text.is_empty() => {
                        self.prompt.clear();
                        return;
                    }
                    None => self
                        .log
                        .push("Point or option keyword required.".to_string()),
                }
            }
            Stage::PickFirst
                if text.eq_ignore_ascii_case("D") || text.eq_ignore_ascii_case("DISTANCE") =>
            {
                op.stage = Stage::Dist1;
            }
            Stage::Dist1 => match num.filter(|d| *d >= 0.0) {
                Some(d) => {
                    op.nums = vec![d];
                    op.stage = Stage::Dist2;
                }
                None => self
                    .log
                    .push("Requires a non-negative distance.".to_string()),
            },
            Stage::Dist2 => {
                let d1 = op.nums.first().copied().unwrap_or(0.0);
                let d2 = if text.is_empty() {
                    Some(d1)
                } else {
                    num.filter(|d| *d >= 0.0)
                };
                match d2 {
                    Some(d2) => {
                        self.chamfer_d = (d1, d2);
                        op.nums.clear();
                        op.stage = Stage::PickFirst;
                    }
                    None => self
                        .log
                        .push("Requires a non-negative distance.".to_string()),
                }
            }
            Stage::ArrayType => {
                let up = text.to_ascii_uppercase();
                if up.is_empty() || up.starts_with('R') {
                    op.stage = Stage::Rows;
                } else if up.starts_with("PO") {
                    op.stage = Stage::PolarCenter;
                } else if up.starts_with("PA") {
                    op.stage = Stage::PathPick;
                } else {
                    self.log.push("Enter R, PA or PO.".to_string());
                }
            }
            Stage::PathPick => {
                if text.is_empty() {
                    self.prompt.clear();
                    return;
                }
                self.log
                    .push("Click the path curve, or press Enter to cancel.".to_string());
            }
            Stage::PathCount => match text.parse::<u32>().ok().filter(|n| *n >= 2) {
                Some(n) => {
                    self.finish_array_path(&op, n);
                    self.prompt.clear();
                    return;
                }
                None if text.is_empty() => {
                    self.prompt.clear();
                    return;
                }
                None => self
                    .log
                    .push("Enter a whole number of at least 2.".to_string()),
            },
            Stage::Rows | Stage::Cols => match text.parse::<u32>().ok().filter(|n| *n >= 1) {
                Some(n) => {
                    op.nums.push(f64::from(n));
                    op.stage = if op.stage == Stage::Rows {
                        Stage::Cols
                    } else {
                        Stage::RowSpacing
                    };
                }
                None => self
                    .log
                    .push("Requires a whole number of 1 or more.".to_string()),
            },
            Stage::RowSpacing | Stage::ColSpacing => match num {
                Some(d) => {
                    op.nums.push(d);
                    if op.stage == Stage::RowSpacing {
                        op.stage = Stage::ColSpacing;
                    } else {
                        self.finish_array_rect(&op);
                        self.prompt.clear();
                        return;
                    }
                }
                None => self.log.push("Requires a number.".to_string()),
            },
            Stage::PolarCount => match text.parse::<u32>().ok().filter(|n| *n >= 2) {
                Some(n) => {
                    op.nums = vec![f64::from(n)];
                    op.stage = Stage::PolarAngle;
                }
                None => self
                    .log
                    .push("Requires a whole number of 2 or more.".to_string()),
            },
            Stage::PolarAngle => {
                let angle = if text.is_empty() { Some(360.0) } else { num };
                match angle {
                    Some(a) if a != 0.0 => {
                        op.nums.push(a);
                        self.finish_array_polar(&op);
                        self.prompt.clear();
                        return;
                    }
                    _ => self.log.push("Requires a non-zero angle.".to_string()),
                }
            }
            Stage::BreakSecond if text.eq_ignore_ascii_case("F") && op.nums.is_empty() => {
                op.stage = Stage::BreakNewFirst;
            }
            Stage::BreakSecond => match (text == "@")
                .then(|| op.pts.first().copied())
                .flatten()
                .or_else(|| parse_point(text, None))
            {
                Some(p) => {
                    if op.nums.first() == Some(&1.0) {
                        op.pts = vec![p];
                    }
                    self.finish_break(&op, p);
                    self.prompt.clear();
                    return;
                }
                None if text.is_empty() => {
                    self.prompt.clear();
                    return;
                }
                None => self
                    .log
                    .push("Point or option keyword required.".to_string()),
            },
            Stage::PeditConvert | Stage::PeditOpt => {}
            Stage::PickFirst | Stage::PickSecond | Stage::BreakFirst => {
                if text.is_empty() {
                    self.prompt.clear();
                    return;
                }
                self.log
                    .push("Click an object, or press Enter to finish.".to_string());
            }
        }
        self.prompt = prompt_for(&op);
        self.pending = Some(Pending::Edit2(op));
    }

    /// A click at a world point while one of the commands runs and wants an object.
    pub(crate) fn edit2_pick(&mut self, mut op: Op, point: P) {
        let hit = self
            .pick(point, super::PICK_RADIUS_PX / self.view.px_per_unit)
            .and_then(|h| Some((h, self.flat_entity_of(h)?)));
        match (op.stage, hit) {
            (Stage::PickFirst, Some((h, Entity::Line(_)))) => {
                op.first = Some(h);
                op.stage = Stage::PickSecond;
            }
            (Stage::PickSecond, Some((h, Entity::Line(_)))) if Some(h) != op.first => {
                if let Some(first) = op.first.take() {
                    self.chamfer_lines(first, h);
                }
                op.stage = Stage::PickFirst;
            }
            (Stage::PathPick, Some((h, e))) => {
                if path_points(&e, 2).is_some() && !self.selected_handles().contains(&h) {
                    op.first = Some(h);
                    op.stage = Stage::PathCount;
                } else {
                    self.log.push(
                        "Pick a line, arc, circle or polyline that is not selected.".to_string(),
                    );
                }
            }
            (Stage::BreakFirst, Some((h, Entity::Line(_)))) => {
                op.first = Some(h);
                op.pts = vec![point];
                op.stage = Stage::BreakSecond;
            }
            (Stage::BreakFirst, Some(_)) => self
                .log
                .push("BREAK works on lines in this edition.".to_string()),
            (Stage::PickFirst | Stage::PickSecond, _) => self.log.push("Pick a line.".to_string()),
            _ => {}
        }
        self.prompt = prompt_for(&op);
        self.pending = Some(Pending::Edit2(op));
        self.after_change();
    }

    /// The ghost of the running command with the cursor at `cursor`: STRETCH shows the crossing
    /// window and then the objects as they would end up, and CHAMFER shows the corner cut once
    /// the first line is chosen and the cursor is over the second.
    pub(crate) fn edit2_preview(&self, cursor: P) -> Vec<Entity> {
        let Some(Pending::Edit2(op)) = &self.pending else {
            return Vec::new();
        };
        let line = |a: P, b: P| {
            Entity::Line(LineSeg {
                a: Point2::new(a[0], a[1]),
                b: Point2::new(b[0], b[1]),
            })
        };
        match (op.kind, op.stage) {
            (Kind::Stretch, Stage::Corner2) => op.pts.first().map_or_else(Vec::new, |a| {
                let c = [[a[0], a[1]], [cursor[0], a[1]], cursor, [a[0], cursor[1]]];
                (0..4).map(|i| line(c[i], c[(i + 1) % 4])).collect()
            }),
            (Kind::Stretch, Stage::PolyPts) => {
                let mut v = op.pts.clone();
                v.push(cursor);
                (0..v.len())
                    .filter_map(|i| Some(line(*v.get(i)?, *v.get((i + 1) % v.len())?)))
                    .collect()
            }
            (Kind::Stretch, Stage::Second) => {
                let Some((win, base, _)) = stretch_parts(op) else {
                    return Vec::new();
                };
                let d = [cursor[0] - base[0], cursor[1] - base[1]];
                let mut out: Vec<Entity> = self
                    .entities()
                    .into_iter()
                    .filter_map(|(_, e)| {
                        let n = stretch_entity(&e, &win, d);
                        (n != e).then_some(n)
                    })
                    .collect();
                out.push(line(base, cursor));
                out
            }
            (Kind::Break, Stage::BreakSecond) => self
                .break_result(op, cursor)
                .ok()
                .map(|(_, a, b)| {
                    let mut v = vec![Entity::Line(a)];
                    v.extend(b.map(Entity::Line));
                    v
                })
                .unwrap_or_default(),
            (Kind::Array, Stage::RowSpacing | Stage::ColSpacing) => {
                let (Some(&rows), Some(&cols)) = (op.nums.first(), op.nums.get(1)) else {
                    return Vec::new();
                };
                let origin = self.array_origin();
                // The spacing follows the cursor's offset from the selection, row spacing
                // vertically and column spacing horizontally.
                let (rs, cs) = if op.stage == Stage::RowSpacing {
                    let d = cursor[1] - origin[1];
                    (d, d)
                } else {
                    (
                        op.nums.get(2).copied().unwrap_or(0.0),
                        cursor[0] - origin[0],
                    )
                };
                self.array_rect_items(rows as u32, cols as u32, rs, cs)
            }
            (Kind::Array, Stage::PolarCount | Stage::PolarAngle) => {
                let Some(&centre) = op.pts.first() else {
                    return Vec::new();
                };
                let n = op.nums.first().map_or(6, |n| *n as u32);
                self.array_polar_items(centre, n, 360.0)
            }
            (Kind::Chamfer, Stage::PickSecond) => {
                let (Some(h1), Some((h2, Entity::Line(l2)))) = (
                    op.first,
                    self.pick(cursor, super::PICK_RADIUS_PX / self.view.px_per_unit)
                        .and_then(|h| Some((h, self.flat_entity_of(h)?))),
                ) else {
                    return Vec::new();
                };
                let Some(Entity::Line(l1)) = self.flat_entity_of(h1) else {
                    return Vec::new();
                };
                if h1 == h2 {
                    return Vec::new();
                }
                geomods::chamfer(l1, l2, self.chamfer_d.0, self.chamfer_d.1)
                    .map(|(a, b, c)| {
                        let mut v = vec![Entity::Line(a), Entity::Line(b)];
                        if c.a != c.b {
                            v.push(Entity::Line(c));
                        }
                        v
                    })
                    .unwrap_or_default()
            }
            _ => Vec::new(),
        }
    }

    /// A reference point of the selection (its first grip), which array spacing is measured from.
    fn array_origin(&self) -> P {
        self.selected_handles()
            .into_iter()
            .filter_map(|h| self.flat_entity_of(h))
            .flat_map(|e| mcad_db::grip_points(&e))
            .map(pt)
            .next()
            .unwrap_or([0.0, 0.0])
    }

    fn chamfer_lines(&mut self, h1: Handle, h2: Handle) {
        let (Some(Entity::Line(l1)), Some(Entity::Line(l2))) =
            (self.flat_entity_of(h1), self.flat_entity_of(h2))
        else {
            return;
        };
        match geomods::chamfer(l1, l2, self.chamfer_d.0, self.chamfer_d.1) {
            Ok((a, b, c)) => {
                if let Some(doc) = self.session.document_mut() {
                    replace_geometry(doc, h1, Entity::Line(a));
                    replace_geometry(doc, h2, Entity::Line(b));
                }
                if c.a != c.b {
                    self.add_entity(Entity::Line(c));
                }
            }
            Err(e) => self.log.push(format!("{e}")),
        }
    }

    /// What BREAK leaves with the break from the first point to `second`: the shortened line and
    /// the other piece, if there is one.
    fn break_result(
        &self,
        op: &Op,
        second: P,
    ) -> Result<(Handle, LineSeg, Option<LineSeg>), String> {
        let (Some(h), Some(first)) = (op.first, op.pts.first().copied()) else {
            return Err("no break point was given".to_string());
        };
        let Some(Entity::Line(l)) = self.flat_entity_of(h) else {
            return Err("BREAK works on lines in this edition.".to_string());
        };
        let project = |p: P| {
            let (a, b) = (pt(l.a), pt(l.b));
            let d = [b[0] - a[0], b[1] - a[1]];
            let dd = d[0] * d[0] + d[1] * d[1];
            let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / dd).clamp(0.0, 1.0);
            [a[0] + t * d[0], a[1] + t * d[1]]
        };
        let (q1, q2) = (project(first), project(second));
        geomods::break_line(l, p2(q1), p2(q2))
            .map(|(a, b)| (h, a, (b.a != b.b).then_some(b)))
            .map_err(|e| format!("{e}"))
    }

    /// Finishes BREAK once the second point is given (by click or typed).
    pub(crate) fn finish_break(&mut self, op: &Op, second: P) {
        match self.break_result(op, second) {
            Ok((h, a, b)) => {
                if let Some(doc) = self.session.document_mut() {
                    replace_geometry(doc, h, Entity::Line(a));
                }
                if let Some(b) = b {
                    self.add_entity(Entity::Line(b));
                }
            }
            Err(e) => self.log.push(e),
        }
        self.after_change();
    }

    fn finish_stretch(&mut self, op: &Op) {
        let Some((win, base, Some(to))) = stretch_parts(op) else {
            return;
        };
        let d = [to[0] - base[0], to[1] - base[1]];
        let mut moved = 0;
        for (h, e) in self.entities() {
            let n = stretch_entity(&e, &win, d);
            if n != e {
                if let Some(doc) = self.session.document_mut() {
                    replace_geometry(doc, h, n);
                }
                moved += 1;
            }
        }
        self.log.push(format!("{moved} object(s) stretched."));
        self.after_change();
    }

    /// The copies a rectangular array adds: `rows` by `cols` of the selection, spaced `rs` and
    /// `cs`, not counting the original.
    fn array_rect_items(&self, rows: u32, cols: u32, rs: f64, cs: f64) -> Vec<Entity> {
        let items: Vec<Entity> = self
            .selected_handles()
            .into_iter()
            .filter_map(|h| self.flat_entity_of(h))
            .collect();
        let mut out = Vec::new();
        for r in 0..rows {
            for c in 0..cols {
                if r == 0 && c == 0 {
                    continue;
                }
                let d = [f64::from(c) * cs, f64::from(r) * rs];
                out.extend(
                    items
                        .iter()
                        .filter_map(|e| modify::transform(e, modify::Xf::Translate(d))),
                );
            }
        }
        out
    }

    /// The copies a polar array adds: `n` items about `centre` over `angle` degrees.
    fn array_polar_items(&self, centre: P, n: u32, angle: f64) -> Vec<Entity> {
        if n < 2 {
            return Vec::new();
        }
        let step = if (angle.abs() - 360.0).abs() < 1e-9 {
            angle / f64::from(n)
        } else {
            angle / f64::from(n - 1)
        };
        let items: Vec<Entity> = self
            .selected_handles()
            .into_iter()
            .filter_map(|h| self.flat_entity_of(h))
            .collect();
        let mut out = Vec::new();
        for k in 1..n {
            let rad = (step * f64::from(k)).to_radians();
            out.extend(
                items
                    .iter()
                    .filter_map(|e| modify::transform(e, modify::Xf::Rotate { c: centre, rad })),
            );
        }
        out
    }

    fn finish_array_rect(&mut self, op: &Op) {
        let [rows, cols, rs, cs] = [op.nums[0], op.nums[1], op.nums[2], op.nums[3]];
        let added = self.array_rect_items(rows as u32, cols as u32, rs, cs);
        let n = added.len();
        for e in added {
            self.add_entity(e);
        }
        self.log.push(format!("{n} object(s) added."));
    }

    /// PATH array: `n` items along the path, the first at the path's start. The selection stays
    /// where it is and the copies are moved by each point's offset from the start.
    fn finish_array_path(&mut self, op: &Op, n: u32) {
        let Some(path) = op.first.and_then(|h| self.flat_entity_of(h)) else {
            return;
        };
        let Some(points) = path_points(&path, n) else {
            return;
        };
        let items: Vec<Entity> = self
            .selected_handles()
            .into_iter()
            .filter_map(|h| self.flat_entity_of(h))
            .collect();
        let start = points[0];
        let mut added = 0;
        for p in points.iter().skip(1) {
            let d = [p[0] - start[0], p[1] - start[1]];
            for e in &items {
                if let Some(x) = modify::transform(e, modify::Xf::Translate(d)) {
                    self.add_entity(x);
                    added += 1;
                }
            }
        }
        self.log.push(format!("{added} object(s) added."));
    }

    fn finish_array_polar(&mut self, op: &Op) {
        let Some(&centre) = op.pts.first() else {
            return;
        };
        let added = self.array_polar_items(centre, op.nums[0] as u32, op.nums[1]);
        let n = added.len();
        for e in added {
            self.add_entity(e);
        }
        self.log.push(format!("{n} object(s) added."));
    }

    fn join_selection(&mut self) {
        let handles = self.selected_handles();
        let lines: Vec<(Handle, LineSeg)> = handles
            .iter()
            .filter_map(|h| match self.flat_entity_of(*h) {
                Some(Entity::Line(l)) => Some((*h, l)),
                _ => None,
            })
            .collect();
        if lines.len() < 2 {
            self.log
                .push("Select at least two lines to join.".to_string());
            return;
        }
        let segs: Vec<LineSeg> = lines.iter().map(|(_, l)| *l).collect();
        match join_lines(&segs) {
            Some(e) => {
                for (h, _) in &lines {
                    self.erase_one(*h);
                }
                self.add_entity(e);
                self.set_selected(Vec::new());
                self.log.push(format!("{} objects joined.", lines.len()));
            }
            None => self
                .log
                .push("The lines do not meet end to end.".to_string()),
        }
        self.after_change();
    }

    pub(super) fn erase_one(&mut self, h: Handle) {
        if let Some(doc) = self.session.document_mut() {
            let mut txn = mcad_db::txn::Transaction::new();
            if txn.erase(&mut doc.db, h).is_ok() {
                txn.commit(&mut doc.history);
                doc.record_db_change();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(a: P, b: P) -> Entity {
        Entity::Line(LineSeg { a: p2(a), b: p2(b) })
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

    fn count(a: &App) -> usize {
        a.entities().len()
    }

    #[test]
    fn chamfer_cuts_the_corner_with_a_new_line() {
        let mut a = app();
        a.add_entity(line([0.0, 0.0], [5.0, 0.0]));
        a.add_entity(line([5.0, 0.0], [5.0, 5.0]));
        a.submit("CHA");
        a.submit("D");
        a.submit("1");
        a.submit("1");
        a.click_world([2.0, 0.0]);
        a.click_world([5.0, 3.0]);
        assert_eq!(count(&a), 3);
    }

    #[test]
    fn chamfer_and_stretch_preview_without_changing_the_drawing() {
        let mut a = app();
        a.add_entity(line([0.0, 0.0], [5.0, 0.0]));
        a.add_entity(line([5.0, 0.0], [5.0, 5.0]));
        a.submit("CHA");
        a.submit("D");
        a.submit("1");
        a.submit("1");
        a.click_world([2.0, 0.0]);
        assert_eq!(
            a.edit2_preview([5.0, 3.0]).len(),
            3,
            "two trimmed lines and the cut"
        );
        assert!(
            a.edit2_preview([9.0, 9.0]).is_empty(),
            "nothing under the cursor"
        );
        assert_eq!(count(&a), 2);
        a.submit("");
        a.submit("S");
        a.submit("3,-1");
        assert_eq!(
            a.edit2_preview([5.0, 1.0]).len(),
            4,
            "the window rubber band"
        );
        a.submit("5,1");
        a.submit("4,0");
        let g = a.edit2_preview([6.0, 0.0]);
        assert!(
            g.iter()
                .any(|e| matches!(e, Entity::Line(l) if l.a.x == 0.0 && l.b.x == 7.0))
        );
        assert_eq!(count(&a), 2);
    }

    #[test]
    fn break_and_array_preview_without_changing_the_drawing() {
        let mut a = app();
        a.add_entity(line([0.0, 0.0], [10.0, 0.0]));
        a.submit("BR");
        a.click_world([3.0, 0.0]);
        assert_eq!(a.edit2_preview([6.0, 0.0]).len(), 2, "the two pieces left");
        assert_eq!(count(&a), 1);
        a.submit("");
        a.select_all();
        a.submit("AR");
        a.submit("R");
        a.submit("2");
        a.submit("3");
        let g = a.edit2_preview([0.0, 2.0]);
        assert_eq!(g.len(), 5, "2 by 3 copies without the original");
        assert_eq!(count(&a), 1);
        a.submit("2");
        assert_eq!(a.edit2_preview([4.0, 0.0]).len(), 5);
        a.submit("2");
        a.set_selected(Vec::new());
        a.select_all();
        a.submit("AR");
        a.submit("PO");
        a.submit("0,0");
        a.submit("4");
        assert_eq!(
            a.edit2_preview([1.0, 1.0]).len(),
            a.selected_handles().len() * 3
        );
    }

    #[test]
    fn break_removes_the_part_between_two_points() {
        let mut a = app();
        a.add_entity(line([0.0, 0.0], [10.0, 0.0]));
        a.submit("BR");
        a.click_world([3.0, 0.0]);
        a.click_world([6.0, 0.0]);
        assert_eq!(count(&a), 2);
    }

    fn ends(a: &App) -> Vec<(f64, f64)> {
        let mut v: Vec<(f64, f64)> = a
            .entities()
            .into_iter()
            .filter_map(|(_, e)| match e {
                Entity::Line(l) => Some((l.a.x, l.b.x)),
                _ => None,
            })
            .collect();
        v.sort_by(|x, y| x.0.total_cmp(&y.0));
        v
    }

    #[test]
    fn break_at_point_splits_without_a_gap_and_at_sign_means_the_first_point() {
        let mut a = app();
        a.add_entity(line([0.0, 0.0], [10.0, 0.0]));
        a.submit("BREAKATPOINT");
        a.click_world([4.0, 0.0]);
        a.click_world([4.0, 0.0]);
        assert_eq!(ends(&a), vec![(0.0, 4.0), (4.0, 10.0)]);
        let mut b = app();
        b.add_entity(line([0.0, 0.0], [10.0, 0.0]));
        b.submit("BR");
        b.click_world([3.0, 0.0]);
        b.submit("@");
        assert_eq!(ends(&b), vec![(0.0, 3.0), (3.0, 10.0)]);
        let mut c = app();
        c.add_entity(line([0.0, 0.0], [10.0, 0.0]));
        c.submit("BR");
        c.click_world([3.0, 0.0]);
        c.submit("F");
        c.submit("2,0");
        c.submit("5,0");
        assert_eq!(ends(&c), vec![(0.0, 2.0), (5.0, 10.0)]);
    }

    #[test]
    fn stretch_with_a_crossing_polygon_moves_only_what_is_inside() {
        let mut a = app();
        a.add_entity(line([0.0, 0.0], [4.0, 0.0]));
        a.add_entity(line([0.0, 5.0], [4.0, 5.0]));
        a.submit("S");
        a.submit("CP");
        for p in ["3,-1", "5,-1", "5,1", "3,1"] {
            a.submit(p);
        }
        a.submit("");
        a.submit("4,0");
        a.submit("6,0");
        assert_eq!(ends(&a), vec![(0.0, 6.0), (0.0, 4.0)]);
    }

    #[test]
    fn path_array_places_copies_evenly_along_a_line_and_a_circle() {
        let mut a = app();
        a.add_entity(Entity::Point(Point2::new(0.0, 1.0)));
        a.add_entity(line([0.0, 0.0], [10.0, 0.0]));
        let hs: Vec<Handle> = a.entities().into_iter().map(|(h, _)| h).collect();
        a.set_selected(vec![hs[0]]);
        a.submit("ARRAY");
        a.submit("PA");
        a.click_world([5.0, 0.0]);
        a.submit("3");
        let xs: Vec<f64> = a
            .entities()
            .into_iter()
            .filter_map(|(_, e)| match e {
                Entity::Point(p) => Some(p.x),
                _ => None,
            })
            .collect();
        assert_eq!(xs.len(), 3, "{:?}", a.log);
        assert!(
            xs.iter().any(|x| (x - 5.0).abs() < 1e-9) && xs.iter().any(|x| (x - 10.0).abs() < 1e-9)
        );
        let pts = path_points(
            &Entity::Circle(mcad_geom::Circle2 {
                center: Point2::new(0.0, 0.0),
                radius: 1.0,
            }),
            4,
        );
        let pts = pts.unwrap_or_default();
        assert_eq!(pts.len(), 4);
        assert!((pts[1][0]).abs() < 1e-2 && (pts[1][1] - 1.0).abs() < 1e-2);
    }

    #[test]
    fn the_array_drop_down_presets_the_type() {
        let mut a = app();
        a.add_entity(line([0.0, 0.0], [1.0, 0.0]));
        a.select_all();
        a.submit("ARRAYPATH");
        assert!(a.prompt.contains("path curve"), "{}", a.prompt);
    }

    #[test]
    fn join_merges_collinear_lines_and_chains_others_into_a_polyline() {
        let mut a = app();
        a.add_entity(line([0.0, 0.0], [2.0, 0.0]));
        a.add_entity(line([2.0, 0.0], [5.0, 0.0]));
        a.select_all();
        a.submit("J");
        assert_eq!(count(&a), 1);
        let mut b = app();
        b.add_entity(line([0.0, 0.0], [2.0, 0.0]));
        b.add_entity(line([2.0, 0.0], [2.0, 3.0]));
        b.select_all();
        b.submit("J");
        assert!(
            b.entities()
                .iter()
                .any(|(_, e)| matches!(e, Entity::Polyline(_)))
        );
    }

    #[test]
    fn stretch_moves_only_the_ends_inside_the_window() {
        let mut a = app();
        a.add_entity(line([0.0, 0.0], [4.0, 0.0]));
        a.submit("S");
        a.submit("3,-1");
        a.submit("5,1");
        a.submit("4,0");
        a.submit("6,0");
        let l = a.entities().into_iter().find_map(|(_, e)| match e {
            Entity::Line(l) => Some(l),
            _ => None,
        });
        assert!(l.is_some_and(|l| l.a.x == 0.0 && l.b.x == 6.0));
    }

    #[test]
    fn array_rectangular_and_polar_add_copies() {
        let mut a = app();
        a.add_entity(line([0.0, 0.0], [1.0, 0.0]));
        a.select_all();
        a.submit("AR");
        a.submit("R");
        a.submit("2");
        a.submit("3");
        a.submit("2");
        a.submit("2");
        assert_eq!(count(&a), 6);
        let mut b = app();
        b.add_entity(line([1.0, 0.0], [2.0, 0.0]));
        b.select_all();
        b.submit("AR");
        b.submit("PO");
        b.submit("0,0");
        b.submit("4");
        b.submit("");
        assert_eq!(count(&b), 4);
    }
}
