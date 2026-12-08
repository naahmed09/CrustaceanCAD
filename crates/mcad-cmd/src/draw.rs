//! Draw commands as line-based state machines (P5.5, partial).
//!
//! Each command reads its prompts one line at a time and collects the entities
//! it produces, which are the drawing's own `mcad_db::Entity` values. Points
//! are `x,y` (absolute) or `@dx,dy` (relative to the last point). Implemented:
//! LINE (with `U` to undo the last segment), CIRCLE (centre and radius, or the
//! `D` diameter option), ARC (three points), RECTANG (two corners, drawn as four
//! lines) and POLYGON (inscribed or circumscribed, drawn as lines).
//!
//! Not done: PLINE, ELLIPSE, SPLINE, POINT, RAY and XLINE need entity types the
//! model does not have yet. RECTANG is drawn as four lines, not one polyline.
//! POLYGON's first vertex angle is our choice until checked against a reference
//! application.

use std::f64::consts::{PI, TAU};

use mcad_db::Entity;
use mcad_geom::{Arc2, Circle2, LineSeg, Point2};

/// The result of one input line.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// The command needs another answer, shown with this prompt.
    Ask(String),
    /// The command finished.
    Done,
    /// The input was not valid for this prompt. The command stays where it is.
    Error(String),
}

/// The circle and arc variants that take their points in a fixed order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Variant {
    /// Circle from two diameter end points.
    Circle2P,
    /// Circle through three points.
    Circle3P,
    /// Arc: start, centre, end.
    ArcSce,
    /// Arc: centre, start, end.
    ArcCse,
    /// Arc: start, end, radius (a negative radius gives the major arc).
    ArcSer,
}

impl Variant {
    fn prompt(self, n: usize) -> &'static str {
        match (self, n) {
            (Self::Circle2P, 0) => "Specify first end point of circle's diameter:",
            (Self::Circle2P, _) => "Specify second end point of circle's diameter:",
            (Self::Circle3P, 0) => "Specify first point on circle:",
            (Self::Circle3P, 1) => "Specify second point on circle:",
            (Self::Circle3P, _) => "Specify third point on circle:",
            (Self::ArcSce | Self::ArcSer, 0) => "Specify start point of arc:",
            (Self::ArcSce, 1) => "Specify center point of arc:",
            (Self::ArcSce, _) => "Specify end point of arc:",
            (Self::ArcCse, 0) => "Specify center point of arc:",
            (Self::ArcCse, 1) => "Specify start point of arc:",
            (Self::ArcCse, _) => "Specify end point of arc:",
            (Self::ArcSer, 1) => "Specify end point of arc:",
            (Self::ArcSer, _) => "Specify radius of arc:",
        }
    }

    fn count(self) -> usize {
        match self {
            Self::Circle2P => 2,
            _ => 3,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum State {
    Idle,
    Point,
    Ray {
        origin: Option<Point2>,
        infinite: bool,
    },
    Pline {
        points: Vec<Point2>,
    },
    Ellipse {
        center: Option<Point2>,
        axis: Option<Point2>,
    },
    Spline {
        fit: Vec<Point2>,
    },
    Line {
        prev: Option<Point2>,
        first: Option<Point2>,
        count: usize,
    },
    Circle {
        center: Option<Point2>,
        diameter: bool,
    },
    Arc {
        points: Vec<Point2>,
    },
    /// A circle or arc variant from a drop-down: its points so far.
    Variant {
        kind: Variant,
        points: Vec<Point2>,
    },
    Rectang {
        first: Option<Point2>,
    },
    PolygonSides,
    PolygonCenter {
        sides: u32,
    },
    PolygonOption {
        sides: u32,
        center: Point2,
    },
    PolygonRadius {
        sides: u32,
        center: Point2,
        inscribed: bool,
    },
}

/// Runs draw commands and keeps the entities they produce.
#[derive(Debug)]
pub struct Drafter {
    state: State,
    last_point: Option<Point2>,
    /// Entities produced so far, in creation order.
    pub entities: Vec<Entity>,
    /// Entity count at the start of the current LINE sequence, so `U` cannot undo beyond it.
    line_start: usize,
}

impl Default for Drafter {
    fn default() -> Self {
        Self {
            state: State::Idle,
            last_point: None,
            entities: Vec::new(),
            line_start: 0,
        }
    }
}

/// Parses `x,y` or `@dx,dy`. A relative point needs a last point.
#[must_use]
pub fn parse_point(text: &str, last: Option<Point2>) -> Option<Point2> {
    let (relative, body) = match text.trim().strip_prefix('@') {
        Some(rest) => (true, rest),
        None => (false, text.trim()),
    };
    let mut parts = body.split(',');
    let x: f64 = parts.next()?.trim().parse().ok()?;
    let y: f64 = parts.next()?.trim().parse().ok()?;
    if parts.next().is_some() || !x.is_finite() || !y.is_finite() {
        return None;
    }
    if relative {
        let base = last?;
        Some(Point2::new(base.x + x, base.y + y))
    } else {
        Some(Point2::new(x, y))
    }
}

/// The circle through three points, or `None` if they are collinear.
#[must_use]
pub fn circumcircle(a: Point2, b: Point2, c: Point2) -> Option<(Point2, f64)> {
    let d = 2.0 * (a.x * (b.y - c.y) + b.x * (c.y - a.y) + c.x * (a.y - b.y));
    if d.abs() < 1e-12 {
        return None;
    }
    let a2 = a.x * a.x + a.y * a.y;
    let b2 = b.x * b.x + b.y * b.y;
    let c2 = c.x * c.x + c.y * c.y;
    let ux = (a2 * (b.y - c.y) + b2 * (c.y - a.y) + c2 * (a.y - b.y)) / d;
    let uy = (a2 * (c.x - b.x) + b2 * (a.x - c.x) + c2 * (b.x - a.x)) / d;
    let center = Point2::new(ux, uy);
    let r = ((a.x - ux).powi(2) + (a.y - uy).powi(2)).sqrt();
    Some((center, r))
}

fn normalize(angle: f64) -> f64 {
    angle.rem_euclid(TAU)
}

impl Drafter {
    /// An empty drafter.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a command by name, such as `LINE`. Returns the first prompt.
    ///
    /// # Errors
    /// Returns the message when the name is not a supported command.
    pub fn start(&mut self, name: &str) -> Result<Step, String> {
        let key = name.trim().to_ascii_uppercase();
        self.state = match key.as_str() {
            "LINE" | "L" => {
                self.line_start = self.entities.len();
                State::Line {
                    prev: None,
                    first: None,
                    count: 0,
                }
            }
            "CIRCLE" | "C" => State::Circle {
                center: None,
                diameter: false,
            },
            "ARC" | "A" => State::Arc { points: Vec::new() },
            "_CIRCLE2P" => State::Variant {
                kind: Variant::Circle2P,
                points: Vec::new(),
            },
            "_CIRCLE3P" => State::Variant {
                kind: Variant::Circle3P,
                points: Vec::new(),
            },
            "_CIRCLED" => State::Circle {
                center: None,
                diameter: true,
            },
            "_ARCSCE" => State::Variant {
                kind: Variant::ArcSce,
                points: Vec::new(),
            },
            "_ARCCSE" => State::Variant {
                kind: Variant::ArcCse,
                points: Vec::new(),
            },
            "_ARCSER" => State::Variant {
                kind: Variant::ArcSer,
                points: Vec::new(),
            },
            "RECTANG" | "REC" => State::Rectang { first: None },
            "POLYGON" | "POL" => State::PolygonSides,
            "POINT" | "PO" => State::Point,
            "RAY" => State::Ray {
                origin: None,
                infinite: false,
            },
            "XLINE" | "XL" => State::Ray {
                origin: None,
                infinite: true,
            },
            "PLINE" | "PL" => State::Pline { points: Vec::new() },
            "ELLIPSE" | "EL" => State::Ellipse {
                center: None,
                axis: None,
            },
            "SPLINE" | "SPL" => State::Spline { fit: Vec::new() },
            other => return Err(format!("{other} is not supported yet")),
        };
        Ok(Step::Ask(self.prompt()))
    }

    fn prompt(&self) -> String {
        match &self.state {
            State::Idle => String::new(),
            State::Point => "Specify a point:".to_string(),
            State::Ray {
                origin: None,
                infinite: false,
            } => "Specify start point:".to_string(),
            State::Ray {
                origin: None,
                infinite: true,
            } => "Specify a point:".to_string(),
            State::Ray { .. } => "Specify through point:".to_string(),
            State::Pline { points } if points.is_empty() => "Specify start point:".to_string(),
            State::Pline { .. } => "Specify next point or [Close], Enter to finish:".to_string(),
            State::Ellipse { center: None, .. } => "Specify center of ellipse:".to_string(),
            State::Ellipse { axis: None, .. } => "Specify endpoint of first axis:".to_string(),
            State::Ellipse { .. } => "Specify distance to other axis:".to_string(),
            State::Spline { fit } if fit.is_empty() => "Specify first point:".to_string(),
            State::Spline { .. } => "Specify next point, Enter to finish:".to_string(),
            State::Line { prev: None, .. } => "Specify first point:".to_string(),
            State::Line { .. } => "Specify next point or [Undo]:".to_string(),
            State::Circle { center: None, .. } => {
                "Specify center point for circle or [3P/2P]:".to_string()
            }
            State::Circle { diameter: true, .. } => "Specify diameter of circle:".to_string(),
            State::Circle { .. } => "Specify radius of circle or [Diameter]:".to_string(),
            State::Arc { points } if points.is_empty() => {
                "Specify start point of arc or [Center]:".to_string()
            }
            State::Arc { points } => format!("Specify point {} on arc:", points.len() + 1),
            State::Variant { kind, points } => kind.prompt(points.len()).to_string(),
            State::Rectang { first: None } => "Specify first corner point:".to_string(),
            State::Rectang { .. } => "Specify other corner point:".to_string(),
            State::PolygonSides => "Enter number of sides <4>:".to_string(),
            State::PolygonCenter { .. } => "Specify center of polygon:".to_string(),
            State::PolygonOption { .. } => {
                "Enter an option [Inscribed in circle/Circumscribed about circle] <I>:".to_string()
            }
            State::PolygonRadius { .. } => "Specify radius of circle:".to_string(),
        }
    }

    /// The prompt the running command is waiting on, or an empty string when none is running.
    #[must_use]
    pub fn current_prompt(&self) -> String {
        self.prompt()
    }

    /// Gives one line of input to the running command.
    pub fn input(&mut self, text: &str) -> Step {
        let text = text.trim();
        let last = self.last_point;
        match self.state.clone() {
            State::Idle => Step::Error("no command is running".to_string()),
            State::Point => self.point_input(text, last),
            State::Ray { origin, infinite } => self.ray_input(text, origin, infinite, last),
            State::Pline { points } => self.pline_input(text, points, last),
            State::Ellipse { center, axis } => self.ellipse_input(text, center, axis, last),
            State::Spline { fit } => self.spline_input(text, fit, last),
            State::Line { prev, first, count } => self.line_input(text, prev, first, count, last),
            State::Circle { center, diameter } => self.circle_input(text, center, diameter, last),
            State::Arc { points } => self.arc_input(text, points, last),
            State::Variant { kind, points } => self.variant_input(text, kind, points, last),
            State::Rectang { first } => self.rectang_input(text, first, last),
            State::PolygonSides => {
                let n = if text.is_empty() {
                    Ok(4)
                } else {
                    text.parse::<u32>()
                };
                match n {
                    Ok(n) if (3..=1024).contains(&n) => {
                        self.state = State::PolygonCenter { sides: n };
                        Step::Ask(self.prompt())
                    }
                    _ => Step::Error("number of sides must be from 3 to 1024".to_string()),
                }
            }
            State::PolygonCenter { sides } => match parse_point(text, last) {
                Some(center) => {
                    self.state = State::PolygonOption { sides, center };
                    Step::Ask(self.prompt())
                }
                None => Step::Error("expected a point".to_string()),
            },
            State::PolygonOption { sides, center } => {
                let inscribed = !text.to_ascii_uppercase().starts_with('C');
                self.state = State::PolygonRadius {
                    sides,
                    center,
                    inscribed,
                };
                Step::Ask(self.prompt())
            }
            State::PolygonRadius {
                sides,
                center,
                inscribed,
            } => match parse_point(text, last) {
                Some(p) => {
                    let r = ((p.x - center.x).powi(2) + (p.y - center.y).powi(2)).sqrt();
                    self.polygon(sides, center, r, inscribed);
                    self.state = State::Idle;
                    Step::Done
                }
                None => match text.parse::<f64>() {
                    Ok(r) if r > 0.0 && r.is_finite() => {
                        self.polygon(sides, center, r, inscribed);
                        self.state = State::Idle;
                        Step::Done
                    }
                    _ => Step::Error("expected a radius or a point".to_string()),
                },
            },
        }
    }

    /// The ghost of the running command with the cursor at `cursor`: what the next point would
    /// add. The point is fed to a copy of the state, so the preview always matches the result.
    /// When it adds nothing yet (a first corner, the second point of an arc), a line from the
    /// last point to the cursor shows where things stand.
    #[must_use]
    pub fn preview(&self, cursor: Point2) -> Vec<Entity> {
        if !self.anchored() {
            return Vec::new();
        }
        // A polyline or spline is stored when it finishes, so its path so far is part of the ghost.
        if let State::Pline { points } | State::Spline { fit: points } = &self.state {
            let mut path = points.clone();
            path.push(cursor);
            return path
                .windows(2)
                .filter_map(|w| match w {
                    [a, b] if a != b => Some(Entity::Line(LineSeg { a: *a, b: *b })),
                    _ => None,
                })
                .collect();
        }
        let mut copy = Drafter {
            state: self.state.clone(),
            last_point: self.last_point,
            entities: Vec::new(),
            line_start: 0,
        };
        let from = self.last_point;
        let text = format!("{},{}", cursor.x, cursor.y);
        if matches!(copy.input(&text), Step::Error(_)) || copy.entities.is_empty() {
            return from
                .filter(|p| *p != cursor)
                .map(|p| Entity::Line(LineSeg { a: p, b: cursor }))
                .into_iter()
                .collect();
        }
        copy.entities
    }

    /// True once the command has a point to rubber-band from. At a "first point" prompt the
    /// remembered last point of an earlier command must not show as a ghost.
    fn anchored(&self) -> bool {
        match &self.state {
            State::Idle | State::Point | State::PolygonSides | State::PolygonCenter { .. } => false,
            State::Line { prev, .. } => prev.is_some(),
            State::Ray { origin, .. } => origin.is_some(),
            State::Ellipse { center, .. } => center.is_some(),
            State::Circle { center, .. } => center.is_some(),
            State::Rectang { first } => first.is_some(),
            State::Arc { points } | State::Variant { points, .. } => !points.is_empty(),
            State::Pline { points } | State::Spline { fit: points } => !points.is_empty(),
            State::PolygonOption { .. } | State::PolygonRadius { .. } => true,
        }
    }

    fn point_input(&mut self, text: &str, last: Option<Point2>) -> Step {
        if text.is_empty() {
            self.state = State::Idle;
            return Step::Done;
        }
        match parse_point(text, last) {
            Some(p) => {
                self.entities.push(Entity::Point(p));
                self.last_point = Some(p);
                Step::Ask(self.prompt())
            }
            None => Step::Error("expected a point".to_string()),
        }
    }

    /// RAY and XLINE: a start point, then a through point. Each pair makes one entity, and the
    /// command asks again until Enter.
    fn ray_input(
        &mut self,
        text: &str,
        origin: Option<Point2>,
        infinite: bool,
        last: Option<Point2>,
    ) -> Step {
        if text.is_empty() {
            self.state = State::Idle;
            return Step::Done;
        }
        let Some(p) = parse_point(text, last) else {
            return Step::Error("expected a point".to_string());
        };
        match origin {
            None => {
                self.state = State::Ray {
                    origin: Some(p),
                    infinite,
                };
                self.last_point = Some(p);
                Step::Ask(self.prompt())
            }
            Some(o) => {
                let direction = mcad_geom::Vector2 {
                    x: p.x - o.x,
                    y: p.y - o.y,
                };
                if direction.x == 0.0 && direction.y == 0.0 {
                    return Step::Error("the through point must differ from the start".to_string());
                }
                self.entities.push(if infinite {
                    Entity::Xline {
                        origin: o,
                        direction,
                    }
                } else {
                    Entity::Ray {
                        origin: o,
                        direction,
                    }
                });
                self.state = State::Ray {
                    origin: None,
                    infinite,
                };
                self.last_point = Some(p);
                Step::Ask(self.prompt())
            }
        }
    }

    /// PLINE: straight segments through the points. Enter finishes it, and `C` closes it.
    fn pline_input(&mut self, text: &str, mut points: Vec<Point2>, last: Option<Point2>) -> Step {
        let upper = text.to_ascii_uppercase();
        if text.is_empty() {
            if points.len() < 2 {
                return Step::Error("a polyline needs at least two points".to_string());
            }
            self.push_pline(points, false);
            self.state = State::Idle;
            return Step::Done;
        }
        if upper == "C" && points.len() >= 3 {
            self.push_pline(points, true);
            self.state = State::Idle;
            return Step::Done;
        }
        match parse_point(text, last) {
            Some(p) => {
                points.push(p);
                self.last_point = Some(p);
                self.state = State::Pline { points };
                Step::Ask(self.prompt())
            }
            None => Step::Error("expected a point, C or Enter".to_string()),
        }
    }

    fn push_pline(&mut self, points: Vec<Point2>, closed: bool) {
        let vertices = points
            .into_iter()
            .map(|point| mcad_geom::Vertex2 { point, bulge: 0.0 })
            .collect();
        self.entities
            .push(Entity::Polyline(mcad_geom::Polyline2 { vertices, closed }));
    }

    /// ELLIPSE: centre, endpoint of the first axis, then the distance to the other axis from the
    /// centre (a point or a number). The ellipse's ratio is that distance over the axis length.
    fn ellipse_input(
        &mut self,
        text: &str,
        center: Option<Point2>,
        axis: Option<Point2>,
        last: Option<Point2>,
    ) -> Step {
        let Some(p) = parse_point(text, last) else {
            if let (Some(c), Some(a)) = (center, axis) {
                if let Ok(d) = text.parse::<f64>() {
                    return self.finish_ellipse(c, a, d);
                }
            }
            return Step::Error("expected a point or a distance".to_string());
        };
        match (center, axis) {
            (None, _) => {
                self.state = State::Ellipse {
                    center: Some(p),
                    axis: None,
                };
                self.last_point = Some(p);
                Step::Ask(self.prompt())
            }
            (Some(c), None) => {
                if p.x == c.x && p.y == c.y {
                    return Step::Error(
                        "the axis endpoint must differ from the centre".to_string(),
                    );
                }
                self.state = State::Ellipse {
                    center: Some(c),
                    axis: Some(p),
                };
                self.last_point = Some(p);
                Step::Ask(self.prompt())
            }
            (Some(c), Some(a)) => {
                // Perpendicular distance from the centre to the point, measured from the axis.
                let (ux, uy) = (a.x - c.x, a.y - c.y);
                let len = (ux * ux + uy * uy).sqrt();
                let dist = ((p.x - c.x) * uy - (p.y - c.y) * ux).abs() / len;
                self.finish_ellipse(c, a, dist)
            }
        }
    }

    fn finish_ellipse(&mut self, center: Point2, axis: Point2, other: f64) -> Step {
        let major = mcad_geom::Vector2 {
            x: axis.x - center.x,
            y: axis.y - center.y,
        };
        let len = (major.x * major.x + major.y * major.y).sqrt();
        let ratio = other / len;
        if !(ratio.is_finite() && ratio > 0.0 && ratio <= 1.0) {
            return Step::Error(
                "the other axis must be positive and no longer than the first".to_string(),
            );
        }
        self.entities.push(Entity::Ellipse(mcad_geom::Ellipse2 {
            center,
            major,
            ratio,
            start: 0.0,
            end: std::f64::consts::TAU,
        }));
        self.state = State::Idle;
        Step::Done
    }

    /// SPLINE: fit points through a cubic (or lower, with two or three points) interpolating
    /// curve. Enter finishes it.
    fn spline_input(&mut self, text: &str, mut fit: Vec<Point2>, last: Option<Point2>) -> Step {
        if text.is_empty() {
            if fit.len() < 2 {
                return Step::Error("a spline needs at least two points".to_string());
            }
            let degree = (fit.len() - 1).min(3);
            return match mcad_geom::NurbsCurve::interpolate(&fit, degree) {
                Ok(curve) => {
                    self.entities.push(Entity::Spline(curve));
                    self.state = State::Idle;
                    Step::Done
                }
                Err(e) => Step::Error(format!("could not fit the spline: {e}")),
            };
        }
        match parse_point(text, last) {
            Some(p) => {
                fit.push(p);
                self.last_point = Some(p);
                self.state = State::Spline { fit };
                Step::Ask(self.prompt())
            }
            None => Step::Error("expected a point or Enter".to_string()),
        }
    }

    fn line_input(
        &mut self,
        text: &str,
        prev: Option<Point2>,
        first: Option<Point2>,
        count: usize,
        last: Option<Point2>,
    ) -> Step {
        if text.is_empty() {
            self.state = State::Idle;
            return Step::Done;
        }
        if text.eq_ignore_ascii_case("U") && prev.is_some() {
            if count > 0 && self.entities.len() > self.line_start {
                self.entities.pop();
                let new_prev = if count == 1 {
                    None
                } else {
                    first.map(|_| self.last_line_end())
                };
                let new_count = count - 1;
                self.last_point = new_prev;
                self.state = State::Line {
                    prev: new_prev,
                    first: if new_count == 0 { None } else { first },
                    count: new_count,
                };
            }
            return Step::Ask(self.prompt());
        }
        let Some(p) = parse_point(text, last.or(prev)) else {
            return Step::Error("expected a point".to_string());
        };
        match prev {
            None => {
                self.last_point = Some(p);
                self.state = State::Line {
                    prev: Some(p),
                    first: Some(p),
                    count: 0,
                };
            }
            Some(a) => {
                self.entities.push(Entity::Line(LineSeg { a, b: p }));
                self.last_point = Some(p);
                self.state = State::Line {
                    prev: Some(p),
                    first,
                    count: count + 1,
                };
            }
        }
        Step::Ask(self.prompt())
    }

    fn last_line_end(&self) -> Point2 {
        match self.entities.last() {
            Some(Entity::Line(seg)) => seg.b,
            _ => Point2::new(0.0, 0.0),
        }
    }

    fn circle_input(
        &mut self,
        text: &str,
        center: Option<Point2>,
        diameter: bool,
        last: Option<Point2>,
    ) -> Step {
        match center {
            None => match parse_point(text, last) {
                _ if text.eq_ignore_ascii_case("3P") || text.eq_ignore_ascii_case("2P") => {
                    let kind = if text.eq_ignore_ascii_case("3P") {
                        Variant::Circle3P
                    } else {
                        Variant::Circle2P
                    };
                    self.state = State::Variant {
                        kind,
                        points: Vec::new(),
                    };
                    Step::Ask(self.prompt())
                }
                Some(c) => {
                    self.last_point = Some(c);
                    self.state = State::Circle {
                        center: Some(c),
                        diameter: false,
                    };
                    Step::Ask(self.prompt())
                }
                None => Step::Error("expected a centre point".to_string()),
            },
            Some(c) => {
                if !diameter && text.eq_ignore_ascii_case("D") {
                    self.state = State::Circle {
                        center: Some(c),
                        diameter: true,
                    };
                    return Step::Ask(self.prompt());
                }
                // A point (a click, or typed coordinates) gives the distance from the centre.
                let value = match parse_point(text, last) {
                    Some(p) => (p.x - c.x).hypot(p.y - c.y),
                    None => match text.parse::<f64>() {
                        Ok(v) => v,
                        Err(_) => return Step::Error("expected a positive number".to_string()),
                    },
                };
                if !(value > 0.0 && value.is_finite()) {
                    return Step::Error("expected a positive number".to_string());
                }
                let r = if diameter { value / 2.0 } else { value };
                self.entities.push(Entity::Circle(Circle2 {
                    center: c,
                    radius: r,
                }));
                self.state = State::Idle;
                Step::Done
            }
        }
    }

    fn arc_input(&mut self, text: &str, mut points: Vec<Point2>, last: Option<Point2>) -> Step {
        if points.is_empty() && text.eq_ignore_ascii_case("C") {
            self.state = State::Variant {
                kind: Variant::ArcCse,
                points,
            };
            return Step::Ask(self.prompt());
        }
        let Some(p) = parse_point(text, last) else {
            return Step::Error("expected a point".to_string());
        };
        points.push(p);
        if points.len() < 3 {
            self.state = State::Arc { points };
            return Step::Ask(self.prompt());
        }
        let (Some(a), Some(b), Some(c)) = (points.first(), points.get(1), points.get(2)) else {
            self.state = State::Idle;
            return Step::Error("three points are needed".to_string());
        };
        let Some((center, radius)) = circumcircle(*a, *b, *c) else {
            self.state = State::Idle;
            return Step::Error("the three points are on one line".to_string());
        };
        let ang = |q: &Point2| normalize((q.y - center.y).atan2(q.x - center.x));
        let (a1, a2, a3) = (ang(a), ang(b), ang(c));
        // The arc runs counter-clockwise from the start through the middle point to the end.
        let (start, end) = if normalize(a2 - a1) < normalize(a3 - a1) {
            (a1, a3)
        } else {
            (a3, a1)
        };
        self.entities.push(Entity::Arc {
            arc: Arc2 {
                center,
                radius,
                start,
                end,
            },
            start_deg: start.to_degrees(),
            end_deg: end.to_degrees(),
        });
        self.last_point = Some(*c);
        self.state = State::Idle;
        Step::Done
    }

    fn variant_input(
        &mut self,
        text: &str,
        kind: Variant,
        mut points: Vec<Point2>,
        last: Option<Point2>,
    ) -> Step {
        if let (Variant::ArcSer, [s, e]) = (kind, points.as_slice()) {
            let (s, e) = (*s, *e);
            let r = match text.parse::<f64>() {
                Ok(r) if r != 0.0 && r.is_finite() => r,
                _ => match parse_point(text, last) {
                    Some(q) => (q.x - e.x).hypot(q.y - e.y),
                    None => return Step::Error("expected a radius".to_string()),
                },
            };
            let (dx, dy) = (e.x - s.x, e.y - s.y);
            let d = dx.hypot(dy);
            let half = d / 2.0;
            if d < 1e-12 || r.abs() < half - 1e-12 {
                self.state = State::Idle;
                return Step::Error("the radius is too small for those end points".to_string());
            }
            let h = (r * r - half * half).max(0.0).sqrt();
            // The minor arc runs counter-clockwise from start to end with its centre on the
            // left of that direction; a negative radius takes the other side.
            let side = if r > 0.0 { 1.0 } else { -1.0 };
            let center = Point2::new(
                (s.x + e.x) / 2.0 - dy / d * h * side,
                (s.y + e.y) / 2.0 + dx / d * h * side,
            );
            self.push_arc(center, r.abs(), s, e);
            self.last_point = Some(e);
            self.state = State::Idle;
            return Step::Done;
        }
        let Some(p) = parse_point(text, last) else {
            return Step::Error("expected a point".to_string());
        };
        points.push(p);
        self.last_point = Some(p);
        if points.len() < kind.count() {
            self.state = State::Variant { kind, points };
            return Step::Ask(self.prompt());
        }
        if kind == Variant::ArcSer {
            self.state = State::Variant { kind, points };
            return Step::Ask(self.prompt());
        }
        self.state = State::Idle;
        match (kind, points.as_slice()) {
            (Variant::Circle2P, [a, b]) => {
                let r = (b.x - a.x).hypot(b.y - a.y) / 2.0;
                if r <= 0.0 {
                    return Step::Error("the two points are the same".to_string());
                }
                self.entities.push(Entity::Circle(Circle2 {
                    center: Point2::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0),
                    radius: r,
                }));
            }
            (Variant::Circle3P, [a, b, c]) => match circumcircle(*a, *b, *c) {
                Some((center, radius)) => {
                    self.entities
                        .push(Entity::Circle(Circle2 { center, radius }));
                }
                None => return Step::Error("the three points are on one line".to_string()),
            },
            (Variant::ArcSce, [s, c, e]) | (Variant::ArcCse, [c, s, e]) => {
                let radius = (s.x - c.x).hypot(s.y - c.y);
                if radius <= 0.0 {
                    return Step::Error("the start point is at the center".to_string());
                }
                self.push_arc(*c, radius, *s, *e);
            }
            _ => {}
        }
        Step::Done
    }

    /// Adds the counter-clockwise arc about `center` from the direction of `s` to the direction
    /// of `e`.
    fn push_arc(&mut self, center: Point2, radius: f64, s: Point2, e: Point2) {
        let ang = |q: Point2| normalize((q.y - center.y).atan2(q.x - center.x));
        let start = ang(s);
        let mut end = ang(e);
        if end <= start {
            end += TAU;
        }
        self.entities.push(Entity::Arc {
            arc: Arc2 {
                center,
                radius,
                start,
                end,
            },
            start_deg: start.to_degrees(),
            end_deg: end.to_degrees(),
        });
    }

    fn rectang_input(&mut self, text: &str, first: Option<Point2>, last: Option<Point2>) -> Step {
        let Some(p) = parse_point(text, last) else {
            return Step::Error("expected a point".to_string());
        };
        match first {
            None => {
                self.last_point = Some(p);
                self.state = State::Rectang { first: Some(p) };
                Step::Ask(self.prompt())
            }
            Some(a) => {
                let b = Point2::new(p.x, a.y);
                let c = p;
                let d = Point2::new(a.x, p.y);
                for (s, e) in [(a, b), (b, c), (c, d), (d, a)] {
                    self.entities.push(Entity::Line(LineSeg { a: s, b: e }));
                }
                self.last_point = Some(p);
                self.state = State::Idle;
                Step::Done
            }
        }
    }

    fn polygon(&mut self, sides: u32, center: Point2, radius: f64, inscribed: bool) {
        // Inscribed: vertices on the circle. Circumscribed: the circle touches the edges, so vertices are at radius / cos(pi / n).
        let r = if inscribed {
            radius
        } else {
            radius / (PI / f64::from(sides)).cos()
        };
        let vertex = |k: u32| {
            let a = PI / 2.0 + TAU * f64::from(k) / f64::from(sides);
            Point2::new(center.x + r * a.cos(), center.y + r * a.sin())
        };
        for k in 0..sides {
            self.entities.push(Entity::Line(LineSeg {
                a: vertex(k),
                b: vertex(k + 1),
            }));
        }
        self.last_point = Some(center);
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]
mod tests {
    use super::*;

    fn run(d: &mut Drafter, cmd: &str, inputs: &[&str]) -> Vec<Step> {
        let mut out = vec![d.start(cmd).expect("command")];
        for i in inputs {
            out.push(d.input(i));
        }
        out
    }

    #[test]
    fn line_with_relative_points_draws_segments() {
        let mut d = Drafter::new();
        run(&mut d, "LINE", &["0,0", "@10,0", "@0,5", ""]);
        assert_eq!(d.entities.len(), 2);
        match d.entities[1] {
            Entity::Line(seg) => {
                assert_eq!((seg.a.x, seg.a.y), (10.0, 0.0));
                assert_eq!((seg.b.x, seg.b.y), (10.0, 5.0));
            }
            _ => panic!("expected a line"),
        }
    }

    #[test]
    fn line_undo_removes_the_last_segment() {
        let mut d = Drafter::new();
        run(&mut d, "LINE", &["0,0", "1,0", "1,1", "U", ""]);
        assert_eq!(d.entities.len(), 1);
    }

    #[test]
    fn circle_radius_can_be_given_by_a_second_point() {
        let mut d = Drafter::new();
        let _ = d.start("CIRCLE");
        let _ = d.input("2,3");
        let step = d.input("5,7");
        assert!(matches!(step, Step::Done));
        match d.entities.first() {
            Some(Entity::Circle(c)) => {
                assert_eq!((c.center.x, c.center.y), (2.0, 3.0));
                assert!((c.radius - 5.0).abs() < 1e-9);
            }
            other => panic!("expected a circle, got {other:?}"),
        }
    }

    #[test]
    fn circle_by_radius_and_by_diameter() {
        let mut d = Drafter::new();
        run(&mut d, "CIRCLE", &["1,1", "2"]);
        run(&mut d, "CIRCLE", &["0,0", "D", "4"]);
        match (&d.entities[0], &d.entities[1]) {
            (Entity::Circle(a), Entity::Circle(b)) => {
                assert_eq!(a.radius, 2.0);
                assert_eq!(b.radius, 2.0);
            }
            _ => panic!("expected circles"),
        }
    }

    #[test]
    fn three_point_arc_runs_through_the_middle_point() {
        let mut d = Drafter::new();
        // Points on the unit circle at 0, 90 and 180 degrees.
        let steps = run(&mut d, "ARC", &["1,0", "0,1", "-1,0"]);
        assert_eq!(steps.last(), Some(&Step::Done));
        match d.entities[0] {
            Entity::Arc {
                arc,
                start_deg,
                end_deg,
            } => {
                assert!((arc.radius - 1.0).abs() < 1e-9);
                assert!(arc.center.x.abs() < 1e-9 && arc.center.y.abs() < 1e-9);
                assert!((start_deg - 0.0).abs() < 1e-9 && (end_deg - 180.0).abs() < 1e-9);
            }
            _ => panic!("expected an arc"),
        }
    }

    #[test]
    fn collinear_arc_points_are_an_error() {
        let mut d = Drafter::new();
        let steps = run(&mut d, "ARC", &["0,0", "1,1", "2,2"]);
        assert!(matches!(
            steps.last(),
            Some(Step::Done) | Some(Step::Error(_))
        ));
        assert!(d.entities.is_empty());
        assert_eq!(
            d.input("1,0"),
            Step::Error("no command is running".to_string())
        );
    }

    #[test]
    fn rectangle_is_four_lines_with_the_right_perimeter() {
        let mut d = Drafter::new();
        run(&mut d, "RECTANG", &["0,0", "@4,3"]);
        assert_eq!(d.entities.len(), 4);
        let perimeter: f64 = d
            .entities
            .iter()
            .map(|e| match e {
                Entity::Line(s) => ((s.b.x - s.a.x).powi(2) + (s.b.y - s.a.y).powi(2)).sqrt(),
                _ => 0.0,
            })
            .sum();
        assert!((perimeter - 14.0).abs() < 1e-9);
    }

    #[test]
    fn polygon_has_the_requested_sides_on_the_circle() {
        let mut d = Drafter::new();
        run(&mut d, "POLYGON", &["6", "0,0", "I", "1"]);
        assert_eq!(d.entities.len(), 6);
        for e in &d.entities {
            if let Entity::Line(s) = e {
                assert!((s.a.x.hypot(s.a.y) - 1.0).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn unsupported_commands_say_so() {
        let mut d = Drafter::new();
        assert!(d.start("MTEXT").is_err());
        assert!(d.start("HATCH").is_err());
        // The new kinds are supported now.
        assert!(d.start("PLINE").is_ok());
    }

    #[test]
    fn bad_input_keeps_the_command_running() {
        let mut d = Drafter::new();
        d.start("CIRCLE").expect("starts");
        assert!(matches!(d.input("abc"), Step::Error(_)));
        assert!(matches!(d.input("0,0"), Step::Ask(_)));
        assert!(matches!(d.input("-3"), Step::Error(_)));
        assert_eq!(d.input("3"), Step::Done);
    }

    #[test]
    fn circle_and_arc_variants_draw_the_expected_shapes() {
        let mut d = Drafter::new();
        run(&mut d, "_CIRCLE2P", &["0,0", "4,0"]);
        match d.entities[0] {
            Entity::Circle(c) => {
                assert!((c.radius - 2.0).abs() < 1e-9 && (c.center.x - 2.0).abs() < 1e-9)
            }
            _ => panic!("circle"),
        }
        let mut d = Drafter::new();
        run(&mut d, "CIRCLE", &["3P", "1,0", "0,1", "-1,0"]);
        match d.entities[0] {
            Entity::Circle(c) => assert!((c.radius - 1.0).abs() < 1e-9),
            _ => panic!("circle"),
        }
        let mut d = Drafter::new();
        run(&mut d, "_ARCSCE", &["1,0", "0,0", "0,5"]);
        match d.entities[0] {
            Entity::Arc { arc, .. } => {
                assert!((arc.radius - 1.0).abs() < 1e-9);
                assert!((arc.end - arc.start - PI / 2.0).abs() < 1e-9);
            }
            _ => panic!("arc"),
        }
        let mut d = Drafter::new();
        run(&mut d, "ARC", &["C", "0,0", "1,0", "0,1"]);
        assert_eq!(d.entities.len(), 1);
        let mut d = Drafter::new();
        run(&mut d, "_ARCSER", &["1,0", "0,1", "1"]);
        match d.entities[0] {
            Entity::Arc { arc, .. } => {
                assert!(arc.center.x.abs() < 1e-9 && arc.center.y.abs() < 1e-9);
                assert!((arc.sweep() - PI / 2.0).abs() < 1e-9);
            }
            _ => panic!("arc"),
        }
        let mut d = Drafter::new();
        run(&mut d, "_ARCSER", &["1,0", "0,1", "-1"]);
        match d.entities[0] {
            Entity::Arc { arc, .. } => assert!((arc.sweep() - 1.5 * PI).abs() < 1e-9),
            _ => panic!("arc"),
        }
    }
}
