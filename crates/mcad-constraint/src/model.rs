//! The sketch model: points, curves built on them, and the constraints between them.
//!
//! Every curve is made of points (two variables each) and, for a circle, one radius variable.
//! Two lines that meet do not share a point; a [`Constraint::Coincident`] joins them. This keeps
//! the model uniform and lets the solver treat each constraint as a few equations.

use std::fmt;

/// A point in the sketch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PointId(pub usize);

/// A curve (or a bare point) in the sketch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GeomId(pub usize);

/// What a [`GeomId`] stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Geom {
    /// A bare point.
    Point(PointId),
    /// A line segment, treated as an infinite line where a constraint needs a line.
    Line {
        /// First end.
        a: PointId,
        /// Second end.
        b: PointId,
    },
    /// A circle; the radius is a variable of its own.
    Circle {
        /// Centre.
        center: PointId,
        /// Index of the radius variable.
        radius: usize,
    },
    /// A circular arc, counter-clockwise from `start` to `end`. Its radius is the distance
    /// from the centre to the start, and the end is kept at the same distance.
    Arc {
        /// Centre.
        center: PointId,
        /// Start point.
        start: PointId,
        /// End point.
        end: PointId,
    },
}

/// A dimension value: a number, optionally driven by an expression over named parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct Dim {
    /// The current value. Lengths in drawing units, angles in degrees.
    pub value: f64,
    /// When set, the value is recomputed from this expression before each solve.
    pub expr: Option<String>,
    /// The parameter name of this dimension, such as `d1`.
    pub name: String,
}

impl Dim {
    /// A fixed numeric dimension.
    #[must_use]
    pub fn new(name: &str, value: f64) -> Self {
        Self {
            value,
            expr: None,
            name: name.to_string(),
        }
    }
}

/// How two circular curves touch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TangentKind {
    /// Multipliers of the two radii in `distance = k0 * r0 + k1 * r1`: (1, 1) for outside
    /// contact, (1, -1) or (-1, 1) for one inside the other.
    pub k: [f64; 2],
}

/// A constraint between curves and points.
#[derive(Debug, Clone, PartialEq)]
pub enum Constraint {
    /// Two points are the same point.
    Coincident(PointId, PointId),
    /// A point lies on a line (extended) or on a circle or arc.
    PointOnCurve(PointId, GeomId),
    /// Two lines lie on one line.
    Collinear(GeomId, GeomId),
    /// Two lines are parallel.
    Parallel(GeomId, GeomId),
    /// Two lines are at right angles.
    Perpendicular(GeomId, GeomId),
    /// A line is horizontal.
    Horizontal(GeomId),
    /// A line is vertical.
    Vertical(GeomId),
    /// Two points are level.
    HorizontalPoints(PointId, PointId),
    /// Two points are one above the other.
    VerticalPoints(PointId, PointId),
    /// Two lines are equally long, or two circular curves have equal radii.
    Equal(GeomId, GeomId),
    /// A point stays where it is.
    Fixed {
        /// The point.
        p: PointId,
        /// X it is held at.
        x: f64,
        /// Y it is held at.
        y: f64,
    },
    /// A circle or arc keeps its radius.
    FixedRadius {
        /// The circle or arc.
        g: GeomId,
        /// The radius it is held at.
        value: f64,
    },
    /// Two circular curves share a centre.
    Concentric(GeomId, GeomId),
    /// A line touches a circular curve, or two circular curves touch.
    Tangent {
        /// First curve.
        a: GeomId,
        /// Second curve.
        b: GeomId,
        /// Which side of contact, for two circular curves.
        kind: TangentKind,
    },
    /// Two points mirror each other across a line.
    Symmetric(PointId, PointId, GeomId),
    /// Two curves join at their end points with a common tangent direction.
    Smooth {
        /// First curve.
        a: GeomId,
        /// The end of `a` that joins.
        pa: PointId,
        /// Second curve.
        b: GeomId,
        /// The end of `b` that joins.
        pb: PointId,
    },
    /// Distance between two points.
    Distance(PointId, PointId, Dim),
    /// Signed horizontal distance from the first point to the second.
    HorizontalDistance(PointId, PointId, Dim),
    /// Signed vertical distance from the first point to the second.
    VerticalDistance(PointId, PointId, Dim),
    /// Radius of a circle or arc.
    Radius(GeomId, Dim),
    /// Diameter of a circle or arc.
    Diameter(GeomId, Dim),
    /// Angle from the first line's direction to the second's, in degrees.
    Angle(GeomId, GeomId, Dim),
}

/// What an operation refers to: a point or a whole curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    /// A point.
    Point(PointId),
    /// A curve.
    Geom(GeomId),
}

impl Constraint {
    /// The points and curves the constraint touches.
    #[must_use]
    pub fn items(&self) -> Vec<Item> {
        use Constraint as C;
        use Item::{Geom as G, Point as P};
        match self {
            C::Coincident(a, b)
            | C::HorizontalPoints(a, b)
            | C::VerticalPoints(a, b)
            | C::Distance(a, b, _)
            | C::HorizontalDistance(a, b, _)
            | C::VerticalDistance(a, b, _) => vec![P(*a), P(*b)],
            C::PointOnCurve(p, g) => vec![P(*p), G(*g)],
            C::Collinear(a, b)
            | C::Parallel(a, b)
            | C::Perpendicular(a, b)
            | C::Equal(a, b)
            | C::Concentric(a, b)
            | C::Angle(a, b, _)
            | C::Tangent { a, b, .. } => vec![G(*a), G(*b)],
            C::Horizontal(g) | C::Vertical(g) | C::FixedRadius { g, .. } => vec![G(*g)],
            C::Radius(g, _) | C::Diameter(g, _) => vec![G(*g)],
            C::Fixed { p, .. } => vec![P(*p)],
            C::Symmetric(a, b, g) => vec![P(*a), P(*b), G(*g)],
            C::Smooth { a, pa, b, pb } => vec![G(*a), P(*pa), G(*b), P(*pb)],
        }
    }

    /// The dimension, for a dimensional constraint.
    #[must_use]
    pub fn dim(&self) -> Option<&Dim> {
        match self {
            Self::Distance(_, _, d)
            | Self::HorizontalDistance(_, _, d)
            | Self::VerticalDistance(_, _, d)
            | Self::Radius(_, d)
            | Self::Diameter(_, d)
            | Self::Angle(_, _, d) => Some(d),
            _ => None,
        }
    }

    /// The dimension, mutably.
    pub fn dim_mut(&mut self) -> Option<&mut Dim> {
        match self {
            Self::Distance(_, _, d)
            | Self::HorizontalDistance(_, _, d)
            | Self::VerticalDistance(_, _, d)
            | Self::Radius(_, d)
            | Self::Diameter(_, d)
            | Self::Angle(_, _, d) => Some(d),
            _ => None,
        }
    }

    /// True for a constraint that sets a size, which the Parameters Manager lists.
    #[must_use]
    pub fn is_dimensional(&self) -> bool {
        self.dim().is_some()
    }

    /// A short name for the constraint, used in messages and the constraint bar.
    #[must_use]
    pub fn label(&self) -> &'static str {
        match self {
            Self::Coincident(..) => "Coincident",
            Self::PointOnCurve(..) => "Point on curve",
            Self::Collinear(..) => "Collinear",
            Self::Parallel(..) => "Parallel",
            Self::Perpendicular(..) => "Perpendicular",
            Self::Horizontal(_) | Self::HorizontalPoints(..) => "Horizontal",
            Self::Vertical(_) | Self::VerticalPoints(..) => "Vertical",
            Self::Equal(..) => "Equal",
            Self::Fixed { .. } | Self::FixedRadius { .. } => "Fixed",
            Self::Concentric(..) => "Concentric",
            Self::Tangent { .. } => "Tangent",
            Self::Symmetric(..) => "Symmetric",
            Self::Smooth { .. } => "Smooth",
            Self::Distance(..) => "Aligned",
            Self::HorizontalDistance(..) => "Horizontal distance",
            Self::VerticalDistance(..) => "Vertical distance",
            Self::Radius(..) => "Radius",
            Self::Diameter(..) => "Diameter",
            Self::Angle(..) => "Angle",
        }
    }
}

/// Why a constraint could not be added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelError {
    /// A point or curve does not exist.
    NoSuchItem,
    /// The constraint does not apply to this kind of curve.
    WrongKind(&'static str),
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSuchItem => write!(f, "the constraint refers to something that does not exist"),
            Self::WrongKind(c) => write!(f, "{c} cannot be applied to these objects"),
        }
    }
}

impl std::error::Error for ModelError {}

/// A set of points, curves, constraints and named parameters, with the values of all variables.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sketch {
    /// The variable values: x and y of each point, and circle radii.
    pub vars: Vec<f64>,
    pub(crate) points: Vec<[usize; 2]>,
    pub(crate) geoms: Vec<Geom>,
    pub(crate) constraints: Vec<Constraint>,
    /// User parameters: a name and the expression that defines it.
    pub params: Vec<(String, String)>,
}

impl Sketch {
    /// An empty sketch.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a point.
    pub fn add_point(&mut self, x: f64, y: f64) -> PointId {
        let i = self.vars.len();
        self.vars.push(x);
        self.vars.push(y);
        self.points.push([i, i + 1]);
        PointId(self.points.len() - 1)
    }

    /// Adds a bare point as a curve, so constraints can name it as an object.
    pub fn add_point_geom(&mut self, x: f64, y: f64) -> GeomId {
        let p = self.add_point(x, y);
        self.push_geom(Geom::Point(p))
    }

    /// Adds a line segment with its own two end points.
    pub fn add_line(&mut self, a: (f64, f64), b: (f64, f64)) -> GeomId {
        let pa = self.add_point(a.0, a.1);
        let pb = self.add_point(b.0, b.1);
        self.push_geom(Geom::Line { a: pa, b: pb })
    }

    /// Adds a circle.
    pub fn add_circle(&mut self, center: (f64, f64), radius: f64) -> GeomId {
        let c = self.add_point(center.0, center.1);
        self.vars.push(radius);
        let radius = self.vars.len() - 1;
        self.push_geom(Geom::Circle { center: c, radius })
    }

    /// Adds an arc by its centre, radius and angles in radians, counter-clockwise.
    pub fn add_arc(&mut self, center: (f64, f64), radius: f64, start: f64, end: f64) -> GeomId {
        let c = self.add_point(center.0, center.1);
        let s = self.add_point(
            center.0 + radius * start.cos(),
            center.1 + radius * start.sin(),
        );
        let e = self.add_point(center.0 + radius * end.cos(), center.1 + radius * end.sin());
        self.push_geom(Geom::Arc {
            center: c,
            start: s,
            end: e,
        })
    }

    fn push_geom(&mut self, g: Geom) -> GeomId {
        self.geoms.push(g);
        GeomId(self.geoms.len() - 1)
    }

    /// The curve behind an id.
    #[must_use]
    pub fn geom(&self, g: GeomId) -> Option<Geom> {
        self.geoms.get(g.0).copied()
    }

    /// How many curves there are.
    #[must_use]
    pub fn geom_count(&self) -> usize {
        self.geoms.len()
    }

    /// How many points there are.
    #[must_use]
    pub fn point_count(&self) -> usize {
        self.points.len()
    }

    /// The position of a point.
    #[must_use]
    pub fn point(&self, p: PointId) -> Option<(f64, f64)> {
        let [i, j] = *self.points.get(p.0)?;
        Some((*self.vars.get(i)?, *self.vars.get(j)?))
    }

    /// The radius of a circle or arc at the current values.
    #[must_use]
    pub fn radius(&self, g: GeomId) -> Option<f64> {
        match self.geom(g)? {
            Geom::Circle { radius, .. } => self.vars.get(radius).copied(),
            Geom::Arc { center, start, .. } => {
                let (cx, cy) = self.point(center)?;
                let (sx, sy) = self.point(start)?;
                Some((sx - cx).hypot(sy - cy))
            }
            _ => None,
        }
    }

    /// The constraints, in the order they were added.
    #[must_use]
    pub fn constraints(&self) -> &[Constraint] {
        &self.constraints
    }

    /// Mutable access to the constraints, for editing a dimension.
    pub fn constraints_mut(&mut self) -> &mut [Constraint] {
        &mut self.constraints
    }

    /// Removes the constraint at `index`. Returns it, or `None` when out of range.
    pub fn remove_constraint(&mut self, index: usize) -> Option<Constraint> {
        (index < self.constraints.len()).then(|| self.constraints.remove(index))
    }

    /// True when the constraint at `index` touches `item` (a point, a curve, or one of a
    /// curve's points).
    #[must_use]
    pub fn constraint_touches(&self, index: usize, item: Item) -> bool {
        self.constraints
            .get(index)
            .is_some_and(|c| touches(self, c, item))
    }

    /// Removes every constraint that touches `item`. Returns how many were removed.
    pub fn remove_constraints_on(&mut self, item: Item) -> usize {
        let before = self.constraints.len();
        let keep: Vec<bool> = self
            .constraints
            .iter()
            .map(|c| !touches(self, c, item))
            .collect();
        let mut flags = keep.into_iter();
        self.constraints.retain(|_| flags.next().unwrap_or(true));
        before - self.constraints.len()
    }

    fn check_geom(&self, g: GeomId) -> Result<Geom, ModelError> {
        self.geom(g).ok_or(ModelError::NoSuchItem)
    }

    fn check_point(&self, p: PointId) -> Result<(), ModelError> {
        if p.0 < self.points.len() {
            Ok(())
        } else {
            Err(ModelError::NoSuchItem)
        }
    }

    fn is_line(&self, g: GeomId) -> Result<bool, ModelError> {
        Ok(matches!(self.check_geom(g)?, Geom::Line { .. }))
    }

    fn is_round(&self, g: GeomId) -> Result<bool, ModelError> {
        Ok(matches!(
            self.check_geom(g)?,
            Geom::Circle { .. } | Geom::Arc { .. }
        ))
    }

    /// Checks that a constraint refers to real things of the right kinds.
    ///
    /// # Errors
    /// A [`ModelError`] saying what is wrong.
    pub fn validate(&self, c: &Constraint) -> Result<(), ModelError> {
        use Constraint as C;
        let wrong = |ok: bool| {
            if ok {
                Ok(())
            } else {
                Err(ModelError::WrongKind(c.label()))
            }
        };
        for it in c.items() {
            match it {
                Item::Point(p) => self.check_point(p)?,
                Item::Geom(g) => {
                    self.check_geom(g)?;
                }
            }
        }
        match c {
            C::Coincident(..)
            | C::HorizontalPoints(..)
            | C::VerticalPoints(..)
            | C::Fixed { .. }
            | C::Distance(..)
            | C::HorizontalDistance(..)
            | C::VerticalDistance(..) => Ok(()),
            C::PointOnCurve(_, g) => wrong(self.is_line(*g)? || self.is_round(*g)?),
            C::Collinear(a, b) | C::Parallel(a, b) | C::Perpendicular(a, b) | C::Angle(a, b, _) => {
                wrong(self.is_line(*a)? && self.is_line(*b)?)
            }
            C::Horizontal(g) | C::Vertical(g) => wrong(self.is_line(*g)?),
            C::Symmetric(_, _, g) => wrong(self.is_line(*g)?),
            C::Equal(a, b) => wrong(
                (self.is_line(*a)? && self.is_line(*b)?)
                    || (self.is_round(*a)? && self.is_round(*b)?),
            ),
            C::Concentric(a, b) => wrong(self.is_round(*a)? && self.is_round(*b)?),
            C::FixedRadius { g, .. } | C::Radius(g, _) | C::Diameter(g, _) => {
                wrong(self.is_round(*g)?)
            }
            C::Tangent { a, b, .. } => wrong(
                (self.is_line(*a)? && self.is_round(*b)?)
                    || (self.is_round(*a)? && self.is_line(*b)?)
                    || (self.is_round(*a)? && self.is_round(*b)?),
            ),
            C::Smooth { a, pa, b, pb } => {
                let ends = |g: GeomId, p: PointId| match self.geom(g) {
                    Some(Geom::Line { a, b }) => p == a || p == b,
                    Some(Geom::Arc { start, end, .. }) => p == start || p == end,
                    _ => false,
                };
                wrong(ends(*a, *pa) && ends(*b, *pb))
            }
        }
    }

    /// Adds a constraint and returns its index.
    ///
    /// # Errors
    /// A [`ModelError`] when it refers to missing things or to the wrong kind of curve.
    pub fn add_constraint(&mut self, c: Constraint) -> Result<usize, ModelError> {
        self.validate(&c)?;
        self.constraints.push(c);
        Ok(self.constraints.len() - 1)
    }

    /// A tangent constraint between two curves, choosing the side of contact from where they
    /// are now.
    ///
    /// # Errors
    /// A [`ModelError`] when the curves cannot be tangent.
    pub fn tangent(&self, a: GeomId, b: GeomId) -> Result<Constraint, ModelError> {
        let c = Constraint::Tangent {
            a,
            b,
            kind: TangentKind { k: [1.0, 1.0] },
        };
        self.validate(&c)?;
        let mut k = [1.0, 1.0];
        if let (Some(ra), Some(rb)) = (self.radius(a), self.radius(b)) {
            let (ca, cb) = (self.center(a), self.center(b));
            if let (Some(ca), Some(cb)) = (ca, cb) {
                let d = (ca.0 - cb.0).hypot(ca.1 - cb.1);
                let outside = (d - (ra + rb)).abs();
                let inside = (d - (ra - rb).abs()).abs();
                if inside < outside {
                    k = if ra >= rb { [1.0, -1.0] } else { [-1.0, 1.0] };
                }
            }
        }
        Ok(Constraint::Tangent {
            a,
            b,
            kind: TangentKind { k },
        })
    }

    /// A smooth joint between two curves, using the pair of their ends that are closest.
    ///
    /// # Errors
    /// [`ModelError::WrongKind`] unless both are lines or arcs.
    pub fn smooth(&self, a: GeomId, b: GeomId) -> Result<Constraint, ModelError> {
        let ends = |g: GeomId| -> Option<Vec<PointId>> {
            match self.geom(g)? {
                Geom::Line { a, b } => Some(vec![a, b]),
                Geom::Arc { start, end, .. } => Some(vec![start, end]),
                _ => None,
            }
        };
        let (ea, eb) = (
            ends(a).ok_or(ModelError::WrongKind("Smooth"))?,
            ends(b).ok_or(ModelError::WrongKind("Smooth"))?,
        );
        let mut best: Option<(f64, PointId, PointId)> = None;
        for &pa in &ea {
            for &pb in &eb {
                if let (Some(x), Some(y)) = (self.point(pa), self.point(pb)) {
                    let d = (x.0 - y.0).hypot(x.1 - y.1);
                    if best.is_none_or(|(bd, _, _)| d < bd) {
                        best = Some((d, pa, pb));
                    }
                }
            }
        }
        let (_, pa, pb) = best.ok_or(ModelError::NoSuchItem)?;
        Ok(Constraint::Smooth { a, pa, b, pb })
    }

    /// The centre of a circle or arc.
    #[must_use]
    pub fn center(&self, g: GeomId) -> Option<(f64, f64)> {
        match self.geom(g)? {
            Geom::Circle { center, .. } | Geom::Arc { center, .. } => self.point(center),
            _ => None,
        }
    }

    /// A fixed-position constraint holding `p` where it is now.
    #[must_use]
    pub fn fix_point(&self, p: PointId) -> Option<Constraint> {
        let (x, y) = self.point(p)?;
        Some(Constraint::Fixed { p, x, y })
    }

    /// The next unused dimension name, `d1`, `d2`, and so on.
    #[must_use]
    pub fn next_dim_name(&self) -> String {
        let mut n = 1;
        loop {
            let name = format!("d{n}");
            let used = self
                .constraints
                .iter()
                .filter_map(Constraint::dim)
                .any(|d| d.name.eq_ignore_ascii_case(&name))
                || self
                    .params
                    .iter()
                    .any(|(p, _)| p.eq_ignore_ascii_case(&name));
            if !used {
                return name;
            }
            n += 1;
        }
    }

    /// A distance dimension holding the points where they are now.
    #[must_use]
    pub fn dim_distance(&self, a: PointId, b: PointId) -> Option<Constraint> {
        let (p, q) = (self.point(a)?, self.point(b)?);
        Some(Constraint::Distance(
            a,
            b,
            Dim::new(&self.next_dim_name(), (q.0 - p.0).hypot(q.1 - p.1)),
        ))
    }

    /// A horizontal distance dimension holding the points where they are now.
    #[must_use]
    pub fn dim_horizontal(&self, a: PointId, b: PointId) -> Option<Constraint> {
        let (p, q) = (self.point(a)?, self.point(b)?);
        Some(Constraint::HorizontalDistance(
            a,
            b,
            Dim::new(&self.next_dim_name(), q.0 - p.0),
        ))
    }

    /// A vertical distance dimension holding the points where they are now.
    #[must_use]
    pub fn dim_vertical(&self, a: PointId, b: PointId) -> Option<Constraint> {
        let (p, q) = (self.point(a)?, self.point(b)?);
        Some(Constraint::VerticalDistance(
            a,
            b,
            Dim::new(&self.next_dim_name(), q.1 - p.1),
        ))
    }

    /// A radius dimension holding the curve at its current radius.
    #[must_use]
    pub fn dim_radius(&self, g: GeomId) -> Option<Constraint> {
        Some(Constraint::Radius(
            g,
            Dim::new(&self.next_dim_name(), self.radius(g)?),
        ))
    }

    /// A diameter dimension holding the curve at its current size.
    #[must_use]
    pub fn dim_diameter(&self, g: GeomId) -> Option<Constraint> {
        Some(Constraint::Diameter(
            g,
            Dim::new(&self.next_dim_name(), 2.0 * self.radius(g)?),
        ))
    }

    /// An angle dimension between two lines, in degrees, holding them at their current angle.
    #[must_use]
    pub fn dim_angle(&self, a: GeomId, b: GeomId) -> Option<Constraint> {
        let (d1, d2) = (self.direction(a)?, self.direction(b)?);
        let deg = (d1.0 * d2.1 - d1.1 * d2.0)
            .atan2(d1.0 * d2.0 + d1.1 * d2.1)
            .to_degrees();
        Some(Constraint::Angle(
            a,
            b,
            Dim::new(&self.next_dim_name(), deg),
        ))
    }

    /// The direction vector of a line, from its first end to its second.
    #[must_use]
    pub fn direction(&self, g: GeomId) -> Option<(f64, f64)> {
        let Geom::Line { a, b } = self.geom(g)? else {
            return None;
        };
        let (p, q) = (self.point(a)?, self.point(b)?);
        Some((q.0 - p.0, q.1 - p.1))
    }
}

fn geom_points(s: &Sketch, g: GeomId) -> Vec<PointId> {
    match s.geom(g) {
        Some(Geom::Point(p)) => vec![p],
        Some(Geom::Line { a, b }) => vec![a, b],
        Some(Geom::Circle { center, .. }) => vec![center],
        Some(Geom::Arc { center, start, end }) => vec![center, start, end],
        None => Vec::new(),
    }
}

fn touches(s: &Sketch, c: &Constraint, item: Item) -> bool {
    c.items().into_iter().any(|it| match (it, item) {
        (Item::Point(a), Item::Point(b)) => a == b,
        (Item::Geom(a), Item::Geom(b)) => a == b,
        // A curve's own points count as touching it, and it as touching them.
        (Item::Geom(g), Item::Point(p)) | (Item::Point(p), Item::Geom(g)) => {
            geom_points(s, g).contains(&p)
        }
    })
}
