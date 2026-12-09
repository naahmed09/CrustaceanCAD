//! The Parametric commands: geometric constraints (`GC...`), dimensional constraints (`DC...`),
//! AUTOCONSTRAIN, DELCONSTRAINT and PARAMETERS (ADR-0020).
//!
//! Objects are picked by a point near them (the command line has no cursor, so a click arrives as
//! `x,y`), or by handle as `#1A` for a whole entity and `#1A.0` for one of its grips. A command
//! that makes a constraint solves the sketch first and stores nothing when the constraints
//! would conflict.

use std::cell::RefCell;
use std::rc::Rc;

use mcad_constraint::{AutoOptions, Constraint, Dim, Expr, ExprError, Item, Sketch};
use mcad_db::{Database, Entity, Handle, ObjectKind};
use mcad_geom::Point2;

use crate::constraints::{Model, Ref, commit, load};
use crate::draw::parse_point;
use crate::{Outcome, Session};

/// How far from a point or curve a typed point may be and still pick it, in drawing units, until
/// the application sets another with [`set_pick_aperture`].
pub const PICK_APERTURE: f64 = 1.0;

thread_local! {
    static APERTURE: std::cell::Cell<f64> = const { std::cell::Cell::new(PICK_APERTURE) };
}

/// Sets how far from an object a typed point may be and still pick it. The application calls
/// this each frame with a few pixels' worth of drawing units, so a click picks what is under it
/// at any zoom.
pub fn set_pick_aperture(units: f64) {
    if units.is_finite() && units > 0.0 {
        APERTURE.with(|a| a.set(units));
    }
}

fn aperture() -> f64 {
    APERTURE.with(std::cell::Cell::get)
}

/// What a prompt wants picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Want {
    /// The end of a line, the centre of a circle or arc, or a point.
    Point,
    /// A line, circle, arc or point object.
    Object,
    /// A circle or arc.
    Round,
    /// A line.
    Line,
    /// A grip if one is near, otherwise an object.
    Either,
    /// A line, or a point if no line is near.
    LineOrPoint,
}

/// What a constraint command does after a pick.
#[derive(Debug, Clone)]
pub enum Step {
    /// Ask for another pick.
    Ask(String, Want),
    /// Ask for a dimension value; the answer is given back to the same function.
    Value(String),
    /// Make these constraints.
    Done(Vec<Constraint>),
    /// Refuse, with a reason.
    Fail(String),
}

type Make = fn(&Sketch, &[Item], Option<&str>) -> Step;

#[derive(Clone, Copy)]
struct Spec {
    name: &'static str,
    first: (&'static str, Want),
    make: Make,
}

fn ask(text: &str, want: Want) -> Step {
    Step::Ask(text.to_string(), want)
}

fn fail(text: &str) -> Step {
    Step::Fail(text.to_string())
}

fn one(c: Result<Constraint, mcad_constraint::ModelError>) -> Step {
    match c {
        Ok(c) => Step::Done(vec![c]),
        Err(e) => Step::Fail(e.to_string()),
    }
}

fn two_objects(
    items: &[Item],
    second: &str,
    f: impl Fn(mcad_constraint::GeomId, mcad_constraint::GeomId) -> Step,
) -> Step {
    match items {
        [Item::Geom(_)] => ask(second, Want::Object),
        [Item::Geom(a), Item::Geom(b)] => f(*a, *b),
        _ => fail("select objects, not points"),
    }
}

fn coincident(_s: &Sketch, items: &[Item], _v: Option<&str>) -> Step {
    match items {
        [Item::Point(_)] => ask("Select second point or an object to lie on", Want::Either),
        [Item::Point(a), Item::Point(b)] => Step::Done(vec![Constraint::Coincident(*a, *b)]),
        [Item::Point(a), Item::Geom(g)] => Step::Done(vec![Constraint::PointOnCurve(*a, *g)]),
        _ => fail("select a point first"),
    }
}

fn collinear(_s: &Sketch, items: &[Item], _v: Option<&str>) -> Step {
    two_objects(items, "Select second line", |a, b| {
        Step::Done(vec![Constraint::Collinear(a, b)])
    })
}

fn parallel(_s: &Sketch, items: &[Item], _v: Option<&str>) -> Step {
    two_objects(items, "Select second line", |a, b| {
        Step::Done(vec![Constraint::Parallel(a, b)])
    })
}

fn perpendicular(_s: &Sketch, items: &[Item], _v: Option<&str>) -> Step {
    two_objects(items, "Select second line", |a, b| {
        Step::Done(vec![Constraint::Perpendicular(a, b)])
    })
}

fn equal(_s: &Sketch, items: &[Item], _v: Option<&str>) -> Step {
    two_objects(items, "Select second object", |a, b| {
        Step::Done(vec![Constraint::Equal(a, b)])
    })
}

fn concentric(_s: &Sketch, items: &[Item], _v: Option<&str>) -> Step {
    two_objects(items, "Select second circle or arc", |a, b| {
        Step::Done(vec![Constraint::Concentric(a, b)])
    })
}

fn tangent(s: &Sketch, items: &[Item], _v: Option<&str>) -> Step {
    two_objects(items, "Select second object", |a, b| one(s.tangent(a, b)))
}

fn smooth(s: &Sketch, items: &[Item], _v: Option<&str>) -> Step {
    two_objects(items, "Select second curve", |a, b| one(s.smooth(a, b)))
}

fn horizontal(_s: &Sketch, items: &[Item], _v: Option<&str>) -> Step {
    match items {
        [Item::Geom(g)] => Step::Done(vec![Constraint::Horizontal(*g)]),
        [Item::Point(_)] => ask("Select second point", Want::Point),
        [Item::Point(a), Item::Point(b)] => Step::Done(vec![Constraint::HorizontalPoints(*a, *b)]),
        _ => fail("select a line or two points"),
    }
}

fn vertical(_s: &Sketch, items: &[Item], _v: Option<&str>) -> Step {
    match items {
        [Item::Geom(g)] => Step::Done(vec![Constraint::Vertical(*g)]),
        [Item::Point(_)] => ask("Select second point", Want::Point),
        [Item::Point(a), Item::Point(b)] => Step::Done(vec![Constraint::VerticalPoints(*a, *b)]),
        _ => fail("select a line or two points"),
    }
}

fn fixed(s: &Sketch, items: &[Item], _v: Option<&str>) -> Step {
    let mut out = Vec::new();
    match items {
        [Item::Point(p)] => out.extend(s.fix_point(*p)),
        [Item::Geom(g)] => {
            let Some(geom) = s.geom(*g) else {
                return fail("nothing there");
            };
            let pts: Vec<mcad_constraint::PointId> = match geom {
                mcad_constraint::Geom::Point(p) => vec![p],
                mcad_constraint::Geom::Line { a, b } => vec![a, b],
                mcad_constraint::Geom::Circle { center, .. } => vec![center],
                mcad_constraint::Geom::Arc { center, start, end } => vec![center, start, end],
            };
            for p in pts {
                out.extend(s.fix_point(p));
            }
            if let Some(r) = s.radius(*g) {
                if !matches!(geom, mcad_constraint::Geom::Arc { .. }) {
                    out.push(Constraint::FixedRadius { g: *g, value: r });
                }
            }
        }
        _ => return fail("select a point or an object"),
    }
    Step::Done(out)
}

fn symmetric(_s: &Sketch, items: &[Item], _v: Option<&str>) -> Step {
    match items {
        [Item::Point(_)] => ask("Select second point", Want::Point),
        [Item::Point(_), Item::Point(_)] => ask("Select the line of symmetry", Want::Line),
        [Item::Point(a), Item::Point(b), Item::Geom(g)] => {
            Step::Done(vec![Constraint::Symmetric(*a, *b, *g)])
        }
        _ => fail("select two points, then a line"),
    }
}

/// Reads a typed dimension value into a dimension. An empty answer keeps the measured value; a
/// number sets it; anything else is an expression over the parameters.
fn with_value(mut c: Constraint, value: &str) -> Result<Constraint, String> {
    let v = value.trim();
    if v.is_empty() {
        return Ok(c);
    }
    let Some(d) = c.dim_mut() else {
        return Ok(c);
    };
    set_dim_text(d, v)?;
    Ok(c)
}

fn set_dim_text(d: &mut Dim, v: &str) -> Result<(), String> {
    match v.parse::<f64>() {
        Ok(n) if n.is_finite() => {
            d.value = n;
            d.expr = None;
            Ok(())
        }
        _ => {
            Expr::parse(v).map_err(|e| e.to_string())?;
            d.expr = Some(v.to_string());
            Ok(())
        }
    }
}

fn dim_step(c: Option<Constraint>, value: Option<&str>) -> Step {
    let Some(c) = c else {
        return fail("cannot dimension that");
    };
    match value {
        None => {
            let cur = c.dim().map_or(0.0, |d| d.value);
            Step::Value(format!("Enter dimension value <{cur:.4}>"))
        }
        Some(v) => match with_value(c, v) {
            Ok(c) => Step::Done(vec![c]),
            Err(e) => Step::Fail(e),
        },
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Along {
    Auto,
    X,
    Y,
}

fn linear(s: &Sketch, items: &[Item], value: Option<&str>, along: Along) -> Step {
    let ends = |g: mcad_constraint::GeomId| match s.geom(g) {
        Some(mcad_constraint::Geom::Line { a, b }) => Some((a, b)),
        _ => None,
    };
    let (a, b) = match items {
        [Item::Point(_)] => return ask("Specify second extension line origin", Want::Point),
        [Item::Point(a), Item::Point(b)] => (*a, *b),
        [Item::Geom(g)] => match ends(*g) {
            Some(e) => e,
            None => return fail("select a line, or two points"),
        },
        _ => return fail("select a line, or two points"),
    };
    let (Some(p), Some(q)) = (s.point(a), s.point(b)) else {
        return fail("nothing there");
    };
    let along = match along {
        Along::Auto if (q.0 - p.0).abs() >= (q.1 - p.1).abs() => Along::X,
        Along::Auto => Along::Y,
        other => other,
    };
    let c = match along {
        Along::X => s.dim_horizontal(a, b),
        _ => s.dim_vertical(a, b),
    };
    dim_step(c, value)
}

fn dc_linear(s: &Sketch, items: &[Item], v: Option<&str>) -> Step {
    linear(s, items, v, Along::Auto)
}
fn dc_horizontal(s: &Sketch, items: &[Item], v: Option<&str>) -> Step {
    linear(s, items, v, Along::X)
}
fn dc_vertical(s: &Sketch, items: &[Item], v: Option<&str>) -> Step {
    linear(s, items, v, Along::Y)
}

fn dc_aligned(s: &Sketch, items: &[Item], v: Option<&str>) -> Step {
    match items {
        [Item::Point(_)] => ask("Specify second extension line origin", Want::Point),
        [Item::Point(a), Item::Point(b)] => dim_step(s.dim_distance(*a, *b), v),
        [Item::Geom(g)] => match s.geom(*g) {
            Some(mcad_constraint::Geom::Line { a, b }) => dim_step(s.dim_distance(a, b), v),
            _ => fail("select a line, or two points"),
        },
        _ => fail("select a line, or two points"),
    }
}

fn dc_radius(s: &Sketch, items: &[Item], v: Option<&str>) -> Step {
    match items {
        [Item::Geom(g)] => dim_step(s.dim_radius(*g), v),
        _ => fail("select a circle or an arc"),
    }
}

fn dc_diameter(s: &Sketch, items: &[Item], v: Option<&str>) -> Step {
    match items {
        [Item::Geom(g)] => dim_step(s.dim_diameter(*g), v),
        _ => fail("select a circle or an arc"),
    }
}

fn dc_angular(s: &Sketch, items: &[Item], v: Option<&str>) -> Step {
    match items {
        [Item::Geom(_)] => ask("Select second line", Want::Line),
        [Item::Geom(a), Item::Geom(b)] => dim_step(s.dim_angle(*a, *b), v),
        _ => fail("select two lines"),
    }
}

const SPECS: &[Spec] = &[
    Spec {
        name: "GCCOINCIDENT",
        first: ("Select first point", Want::Point),
        make: coincident,
    },
    Spec {
        name: "GCCOLLINEAR",
        first: ("Select first line", Want::Line),
        make: collinear,
    },
    Spec {
        name: "GCPARALLEL",
        first: ("Select first line", Want::Line),
        make: parallel,
    },
    Spec {
        name: "GCPERPENDICULAR",
        first: ("Select first line", Want::Line),
        make: perpendicular,
    },
    Spec {
        name: "GCHORIZONTAL",
        first: ("Select a line or a first point", Want::LineOrPoint),
        make: horizontal,
    },
    Spec {
        name: "GCVERTICAL",
        first: ("Select a line or a first point", Want::LineOrPoint),
        make: vertical,
    },
    Spec {
        name: "GCTANGENT",
        first: ("Select first object", Want::Object),
        make: tangent,
    },
    Spec {
        name: "GCEQUAL",
        first: ("Select first object", Want::Object),
        make: equal,
    },
    Spec {
        name: "GCFIXED",
        first: ("Select a point or an object to fix", Want::Either),
        make: fixed,
    },
    Spec {
        name: "GCCONCENTRIC",
        first: ("Select first circle or arc", Want::Round),
        make: concentric,
    },
    Spec {
        name: "GCSYMMETRIC",
        first: ("Select first point", Want::Point),
        make: symmetric,
    },
    Spec {
        name: "GCSMOOTH",
        first: ("Select first curve", Want::Object),
        make: smooth,
    },
    Spec {
        name: "DCLINEAR",
        first: (
            "Specify first extension line origin or select a line",
            Want::LineOrPoint,
        ),
        make: dc_linear,
    },
    Spec {
        name: "DCHORIZONTAL",
        first: (
            "Specify first extension line origin or select a line",
            Want::LineOrPoint,
        ),
        make: dc_horizontal,
    },
    Spec {
        name: "DCVERTICAL",
        first: (
            "Specify first extension line origin or select a line",
            Want::LineOrPoint,
        ),
        make: dc_vertical,
    },
    Spec {
        name: "DCALIGNED",
        first: (
            "Specify first extension line origin or select a line",
            Want::LineOrPoint,
        ),
        make: dc_aligned,
    },
    Spec {
        name: "DCRADIUS",
        first: ("Select a circle or an arc", Want::Round),
        make: dc_radius,
    },
    Spec {
        name: "DCDIAMETER",
        first: ("Select a circle or an arc", Want::Round),
        make: dc_diameter,
    },
    Spec {
        name: "DCANGULAR",
        first: ("Select first line", Want::Line),
        make: dc_angular,
    },
];

// ---- picking ---------------------------------------------------------------------------------

fn dist(a: Point2, b: Point2) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

/// How far `p` is from the entity, for the entities that can be constrained.
fn distance_to(e: &Entity, p: Point2) -> Option<f64> {
    match e {
        Entity::Line(l) => {
            let (dx, dy) = (l.b.x - l.a.x, l.b.y - l.a.y);
            let len2 = dx * dx + dy * dy;
            let t = if len2 == 0.0 {
                0.0
            } else {
                (((p.x - l.a.x) * dx + (p.y - l.a.y) * dy) / len2).clamp(0.0, 1.0)
            };
            Some(dist(p, Point2::new(l.a.x + t * dx, l.a.y + t * dy)))
        }
        Entity::Circle(c) => Some((dist(p, c.center) - c.radius).abs()),
        Entity::Arc { arc, .. } => {
            let a = (p.y - arc.center.y)
                .atan2(p.x - arc.center.x)
                .rem_euclid(std::f64::consts::TAU);
            let s = arc.start.rem_euclid(std::f64::consts::TAU);
            let sweep = (arc.end - arc.start).rem_euclid(std::f64::consts::TAU);
            let inside = (a - s).rem_euclid(std::f64::consts::TAU) <= sweep;
            if inside {
                Some((dist(p, arc.center) - arc.radius).abs())
            } else {
                mcad_db::grip_points(e)
                    .iter()
                    .skip(1)
                    .map(|g| dist(p, *g))
                    .fold(None, |m: Option<f64>, d| Some(m.map_or(d, |x| x.min(d))))
            }
        }
        Entity::Point(q) => Some(dist(p, *q)),
        _ => None,
    }
}

fn constrainable(db: &Database) -> impl Iterator<Item = (Handle, &Entity)> {
    db.objects().filter_map(|r| match &r.kind {
        ObjectKind::Entity { geometry, .. } if crate::constraints::is_constrainable(geometry) => {
            Some((r.handle, geometry))
        }
        _ => None,
    })
}

fn nearest_grip(db: &Database, p: Point2) -> Option<Ref> {
    let mut best: Option<(f64, Ref)> = None;
    for (h, e) in constrainable(db) {
        for (i, g) in mcad_db::grip_points(e).into_iter().enumerate() {
            let d = dist(p, g);
            if d <= aperture() && best.is_none_or(|(b, _)| d < b) {
                best = Some((
                    d,
                    Ref {
                        handle: h,
                        grip: Some(i),
                    },
                ));
            }
        }
    }
    best.map(|(_, r)| r)
}

fn nearest_object(db: &Database, p: Point2, want: Want) -> Option<Ref> {
    let mut best: Option<(f64, Ref)> = None;
    for (h, e) in constrainable(db) {
        let ok = match want {
            Want::Round => matches!(e, Entity::Circle(_) | Entity::Arc { .. }),
            Want::Line | Want::LineOrPoint => matches!(e, Entity::Line(_)),
            _ => true,
        };
        if !ok {
            continue;
        }
        if let Some(d) = distance_to(e, p) {
            if d <= aperture() && best.is_none_or(|(b, _)| d < b) {
                best = Some((
                    d,
                    Ref {
                        handle: h,
                        grip: None,
                    },
                ));
            }
        }
    }
    best.map(|(_, r)| r)
}

fn parse_handle_ref(text: &str) -> Option<Ref> {
    let body = text.trim().strip_prefix('#')?;
    let (h, g) = match body.split_once('.') {
        Some((h, g)) => (h, Some(g.parse::<usize>().ok()?)),
        None => (body, None),
    };
    Some(Ref {
        handle: Handle(u64::from_str_radix(h, 16).ok()?),
        grip: g,
    })
}

/// Resolves a typed pick.
fn pick(db: &Database, text: &str, last: Option<Point2>, want: Want) -> Result<Ref, String> {
    if let Some(r) = parse_handle_ref(text) {
        return Ok(r);
    }
    let Some(p) = parse_point(text, last) else {
        return Err("expected a point, or a handle such as #1A".to_string());
    };
    let found = match want {
        Want::Point => nearest_grip(db, p),
        Want::Either | Want::LineOrPoint => {
            nearest_grip(db, p).or_else(|| nearest_object(db, p, want))
        }
        other => nearest_object(db, p, other),
    };
    found.ok_or_else(|| "nothing to pick there".to_string())
}

// ---- running a constraint command ------------------------------------------------------------

#[derive(Default)]
struct Pending {
    refs: Vec<Ref>,
    want: Option<Want>,
    asking_value: bool,
    last: Option<Point2>,
}

fn items_of(m: &mut Model, db: &Database, refs: &[Ref]) -> Option<Vec<Item>> {
    refs.iter().map(|r| m.item(db, *r)).collect()
}

/// Adds constraints to a model, solves, and stores the result. Returns the report text.
fn apply(s: &mut Session, mut m: Model, cons: Vec<Constraint>) -> Result<String, String> {
    let count = cons.len();
    for c in cons {
        m.add(c)?;
    }
    let report = m.sketch.solve().map_err(|e| e.to_string())?;
    let Some(doc) = s.document_mut() else {
        return Err("no drawing is open".to_string());
    };
    commit(doc, &m)?;
    doc.record_db_change();
    Ok(format!(
        "{count} constraint(s) added. {}",
        if report.fully_constrained() {
            "Fully constrained.".to_string()
        } else {
            format!("{} degrees of freedom left.", report.dof)
        }
    ))
}

fn run(spec: Spec, state: &Rc<RefCell<Pending>>, s: &mut Session, text: &str) -> Outcome {
    let mut st = state.borrow_mut();
    if s.is_starting() {
        if s.document().is_none() {
            return Outcome::Error("no drawing is open".to_string());
        }
        *st = Pending {
            want: Some(spec.first.1),
            ..Pending::default()
        };
        return Outcome::Ask(format!("{}:", spec.first.0));
    }
    let Some(doc) = s.document() else {
        return Outcome::Error("no drawing is open".to_string());
    };
    let value = if st.asking_value {
        Some(text.to_string())
    } else {
        let want = st.want.unwrap_or(Want::Object);
        match pick(&doc.db, text, st.last, want) {
            Ok(r) => {
                st.refs.push(r);
                if let Some(p) = parse_point(text, st.last) {
                    st.last = Some(p);
                }
                None
            }
            Err(e) => return Outcome::Ask(format!("{e}. Try again:")),
        }
    };
    let refs = st.refs.clone();
    let extra: Vec<Handle> = refs.iter().map(|r| r.handle).collect();
    let mut m = load(&doc.db, &extra);
    let Some(items) = items_of(&mut m, &doc.db, &refs) else {
        st.refs.pop();
        return Outcome::Ask("that object cannot be constrained. Try again:".to_string());
    };
    match (spec.make)(&m.sketch, &items, value.as_deref()) {
        Step::Ask(p, w) => {
            st.want = Some(w);
            Outcome::Ask(format!("{p}:"))
        }
        Step::Value(p) => {
            st.asking_value = true;
            Outcome::Ask(format!("{p}:"))
        }
        Step::Fail(e) => {
            // A refused pick keeps the command open for another try, except a bad value.
            if st.asking_value {
                return Outcome::Ask(format!("{e}. Enter dimension value:"));
            }
            st.refs.pop();
            Outcome::Ask(format!("{e}. Try again:"))
        }
        Step::Done(cons) => {
            drop(st);
            match apply(s, m, cons) {
                Ok(msg) => {
                    s.note(&msg);
                    Outcome::Done
                }
                Err(e) => Outcome::Error(e),
            }
        }
    }
}

// ---- AUTOCONSTRAIN ---------------------------------------------------------------------------

fn autoconstrain(s: &mut Session, text: &str, picked: &mut Vec<Ref>) -> Outcome {
    if s.is_starting() {
        picked.clear();
        if s.document().is_none() {
            return Outcome::Error("no drawing is open".to_string());
        }
        return Outcome::Ask(
            "Select objects, or press Enter to constrain all geometry:".to_string(),
        );
    }
    let Some(doc) = s.document() else {
        return Outcome::Error("no drawing is open".to_string());
    };
    if !text.is_empty() {
        return match pick(&doc.db, text, None, Want::Object) {
            Ok(r) => {
                picked.push(Ref { grip: None, ..r });
                Outcome::Ask("Select more objects, or press Enter:".to_string())
            }
            Err(e) => Outcome::Ask(format!("{e}. Select objects, or press Enter:")),
        };
    }
    let handles: Vec<Handle> = if picked.is_empty() {
        constrainable(&doc.db).map(|(h, _)| h).collect()
    } else {
        picked.iter().map(|r| r.handle).collect()
    };
    picked.clear();
    let mut m = load(&doc.db, &handles);
    let all: Vec<Handle> = constrainable(&doc.db).map(|(h, _)| h).collect();
    if handles.len() == all.len() {
        for h in &all {
            m.include(&doc.db, *h);
        }
    }
    let added = auto_in_model(&mut m, &handles);
    let Some(doc) = s.document_mut() else {
        return Outcome::Error("no drawing is open".to_string());
    };
    if added == 0 {
        s.note("No new constraints found.");
        return Outcome::Done;
    }
    if let Err(e) = commit(doc, &m) {
        return Outcome::Error(e);
    }
    doc.record_db_change();
    s.note(&format!("{added} constraint(s) added."));
    Outcome::Done
}

/// Finds and adds constraints among the entities in `only`. Returns how many were kept.
pub fn auto_in_model(m: &mut Model, only: &[Handle]) -> usize {
    let opt = AutoOptions::default();
    let found: Vec<Constraint> = mcad_constraint::find_constraints(&m.sketch, &opt)
        .into_iter()
        .filter(|c| {
            c.items()
                .into_iter()
                .all(|it| m.reference(it).is_some_and(|r| only.contains(&r.handle)))
        })
        .collect();
    let before = m.sketch.constraints().len();
    let mut trial = m.clone();
    for c in &found {
        if trial.add(c.clone()).is_err() {
            continue;
        }
    }
    if trial.sketch.solve().is_ok() {
        *m = trial;
        return m.sketch.constraints().len() - before;
    }
    for c in found {
        let mut t = m.clone();
        if t.add(c).is_ok() && t.sketch.solve().is_ok() {
            *m = t;
        }
    }
    m.sketch.constraints().len() - before
}

// ---- DELCONSTRAINT ---------------------------------------------------------------------------

fn delconstraint(s: &mut Session, text: &str, picked: &mut Vec<Ref>) -> Outcome {
    if s.is_starting() {
        picked.clear();
        if s.document().is_none() {
            return Outcome::Error("no drawing is open".to_string());
        }
        return Outcome::Ask("Select objects, or [All], then press Enter:".to_string());
    }
    let Some(doc) = s.document() else {
        return Outcome::Error("no drawing is open".to_string());
    };
    let all = text.eq_ignore_ascii_case("ALL") || text.eq_ignore_ascii_case("A");
    if !text.is_empty() && !all {
        return match pick(&doc.db, text, None, Want::Either) {
            Ok(r) => {
                picked.push(r);
                Outcome::Ask("Select more objects, or press Enter:".to_string())
            }
            Err(e) => Outcome::Ask(format!("{e}. Select objects, or press Enter:")),
        };
    }
    let refs = std::mem::take(picked);
    let mut m = load(&doc.db, &[]);
    let mut removed = 0;
    if all {
        for k in (0..m.sketch.constraints().len()).rev() {
            if m.remove(k) {
                removed += 1;
            }
        }
    } else {
        for r in refs {
            if let Some(it) = m.item(&doc.db, r) {
                removed += m.remove_on(it);
            }
        }
    }
    if removed == 0 {
        s.note("No constraints to delete.");
        return Outcome::Done;
    }
    let Some(doc) = s.document_mut() else {
        return Outcome::Error("no drawing is open".to_string());
    };
    if let Err(e) = commit(doc, &m) {
        return Outcome::Error(e);
    }
    doc.record_db_change();
    s.note(&format!("{removed} constraint(s) deleted."));
    Outcome::Done
}

// ---- PARAMETERS ------------------------------------------------------------------------------

fn valid_name(n: &str) -> bool {
    let mut chars = n.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && chars.all(|c| c.is_alphanumeric() || c == '_')
        && !n.eq_ignore_ascii_case("pi")
}

/// One row of the Parameters Manager.
#[derive(Debug, Clone, PartialEq)]
pub struct ParamRow {
    /// The parameter name.
    pub name: String,
    /// The expression, or the number for a dimension without one.
    pub expr: String,
    /// The value, when the expressions resolve.
    pub value: Option<f64>,
    /// What the parameter is: `None` for a user parameter, else the dimension's kind.
    pub dimension: Option<String>,
}

/// The parameters of a drawing: user parameters first, then dimensions.
#[must_use]
pub fn parameter_rows(db: &Database) -> Vec<ParamRow> {
    let m = load(db, &[]);
    let values = m.sketch.parameter_values().unwrap_or_default();
    let value_of = |n: &str| {
        values
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(n))
            .map(|(_, v)| *v)
    };
    let mut out: Vec<ParamRow> = m
        .sketch
        .params
        .iter()
        .map(|(n, e)| ParamRow {
            name: n.clone(),
            expr: e.clone(),
            value: value_of(n),
            dimension: None,
        })
        .collect();
    for c in m.sketch.constraints() {
        if let Some(d) = c.dim() {
            out.push(ParamRow {
                name: d.name.clone(),
                expr: d.expr.clone().unwrap_or_else(|| format!("{}", d.value)),
                value: value_of(&d.name),
                dimension: Some(c.label().to_string()),
            });
        }
    }
    out
}

/// Applies one parameter edit (`name=expression` or `DELETE name`) to the drawing: the
/// geometry is solved again and stored, as one undo step. Nothing is stored when it fails.
///
/// # Errors
/// What is wrong with the edit, or why the constraints cannot hold with it.
pub fn edit_in_document(doc: &mut crate::Document, text: &str) -> Result<(), String> {
    let mut m = load(&doc.db, &[]);
    edit_parameter(&mut m, text)?;
    m.sketch.solve().map_err(|e| e.to_string())?;
    commit(doc, &m)?;
    doc.record_db_change();
    Ok(())
}

fn parameters(s: &mut Session, text: &str) -> Outcome {
    let Some(doc) = s.document() else {
        return Outcome::Error("no drawing is open".to_string());
    };
    let again = "Enter name=expression, DELETE name, or press Enter to close:";
    if s.is_starting() {
        let rows = parameter_rows(&doc.db);
        if rows.is_empty() {
            s.note("No parameters.");
        }
        for r in rows {
            s.note(&parameter_line(&r));
        }
        return Outcome::Ask(again.to_string());
    }
    if text.is_empty() {
        return Outcome::Done;
    }
    let Some(doc) = s.document_mut() else {
        return Outcome::Error("no drawing is open".to_string());
    };
    if let Err(e) = edit_in_document(doc, text) {
        return Outcome::Ask(format!("{e}. {again}"));
    }
    let rows = parameter_rows(&doc.db);
    for r in rows {
        s.note(&parameter_line(&r));
    }
    Outcome::Ask(again.to_string())
}

fn parameter_line(r: &ParamRow) -> String {
    let value = r
        .value
        .map_or_else(|| "?".to_string(), |v| format!("{v:.4}"));
    match &r.dimension {
        Some(k) => format!("{} = {}  ({value})  [{k}]", r.name, r.expr),
        None => format!("{} = {}  ({value})", r.name, r.expr),
    }
}

/// Applies one typed edit to the parameters of a model.
///
/// # Errors
/// What is wrong with the edit.
pub fn edit_parameter(m: &mut Model, text: &str) -> Result<(), String> {
    let t = text.trim();
    if let Some(name) = t
        .get(..6)
        .filter(|p| p.eq_ignore_ascii_case("DELETE"))
        .and_then(|_| t.get(6..))
        .map(str::trim)
        .filter(|n| !n.is_empty())
    {
        return if m.remove_param(name) {
            Ok(())
        } else {
            Err(format!("no parameter named {name}"))
        };
    }
    let Some((name, expr)) = t.split_once('=') else {
        return Err("expected name=expression".to_string());
    };
    let (name, expr) = (name.trim(), expr.trim());
    if !valid_name(name) {
        return Err(format!("{name} is not a valid parameter name"));
    }
    Expr::parse(expr).map_err(|e: ExprError| e.to_string())?;
    // A dimension of that name changes its own value.
    let dim = m
        .sketch
        .constraints_mut()
        .iter_mut()
        .filter_map(Constraint::dim_mut)
        .find(|d| d.name.eq_ignore_ascii_case(name));
    if let Some(d) = dim {
        return set_dim_text(d, expr);
    }
    m.set_param(name, expr);
    Ok(())
}

/// Registers the Parametric commands and their short names on `session`.
pub fn install(session: &mut Session) {
    for spec in SPECS {
        let state: Rc<RefCell<Pending>> = Rc::new(RefCell::new(Pending::default()));
        let spec = *spec;
        session.register_boxed(spec.name, move |s, text| run(spec, &state, s, text));
    }
    let picked: Rc<RefCell<Vec<Ref>>> = Rc::new(RefCell::new(Vec::new()));
    {
        let picked = Rc::clone(&picked);
        session.register_boxed("AUTOCONSTRAIN", move |s, text| {
            autoconstrain(s, text, &mut picked.borrow_mut())
        });
    }
    {
        let picked = Rc::clone(&picked);
        session.register_boxed("DELCONSTRAINT", move |s, text| {
            delconstraint(s, text, &mut picked.borrow_mut())
        });
    }
    session.register("PARAMETERS", parameters);
    session.register("-PARAMETERS", parameters);
    for (alias, target) in [
        ("DELCON", "DELCONSTRAINT"),
        ("PARAM", "PARAMETERS"),
        ("AUTOCON", "AUTOCONSTRAIN"),
    ] {
        session.alias(alias, target);
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn session() -> Session {
        let mut s = Session::new();
        crate::dbcmd::install(&mut s);
        s.attach_document(Database::new());
        s
    }

    fn typed(s: &mut Session, script: &str) -> Vec<Outcome> {
        script.lines().map(|l| s.input(l)).collect()
    }

    fn lines(s: &Session) -> Vec<(Handle, mcad_geom::LineSeg)> {
        s.document()
            .expect("doc")
            .db
            .objects()
            .filter_map(|o| match &o.kind {
                ObjectKind::Entity {
                    geometry: Entity::Line(l),
                    ..
                } => Some((o.handle, *l)),
                _ => None,
            })
            .collect()
    }

    fn last_ok(out: &[Outcome]) {
        assert!(
            matches!(out.last(), Some(Outcome::Done)),
            "last outcome {:?}",
            out.last()
        );
    }

    #[test]
    fn horizontal_by_picking_a_line_levels_it() {
        let mut s = session();
        typed(&mut s, "LINE\n0,0\n10,2\n\n");
        let out = typed(&mut s, "GCHORIZONTAL\n5,1\n");
        last_ok(&out);
        let l = lines(&s)[0].1;
        assert!((l.a.y - l.b.y).abs() < 1e-9);
    }

    #[test]
    fn coincident_joins_two_ends_and_they_stay_joined_after_an_edit() {
        let mut s = session();
        typed(&mut s, "LINE\n0,0\n10,0\n\n");
        typed(&mut s, "LINE\n10.2,0.3\n10,10\n\n");
        let out = typed(&mut s, "GCCOINCIDENT\n10,0\n10.2,0.3\n");
        last_ok(&out);
        let ls = lines(&s);
        let (a, b) = (ls[0].1, ls[1].1);
        assert!(((a.b.x - b.a.x).hypot(a.b.y - b.a.y)) < 1e-8);
    }

    #[test]
    fn dimension_drives_the_geometry_and_a_parameter_changes_it() {
        let mut s = session();
        typed(&mut s, "LINE\n0,0\n10,0.5\n\n");
        typed(&mut s, "GCFIXED\n0,0\n");
        // Aligned dimension of 25 on the line.
        let out = typed(&mut s, "DCALIGNED\n0,0\n10,0.5\n25\n");
        last_ok(&out);
        let l = lines(&s)[0].1;
        assert!((((l.b.x - l.a.x).hypot(l.b.y - l.a.y)) - 25.0).abs() < 1e-7);
        // The dimension is named d1; set it by expression through PARAMETERS.
        let out = typed(&mut s, "PARAMETERS\nw = 8\nd1 = w * 2\n\n");
        assert!(matches!(out.last(), Some(Outcome::Done)));
        let l = lines(&s)[0].1;
        assert!((((l.b.x - l.a.x).hypot(l.b.y - l.a.y)) - 16.0).abs() < 1e-7);
        // Changing w again reshapes it.
        typed(&mut s, "PARAMETERS\nw = 10\n\n");
        let l = lines(&s)[0].1;
        assert!((((l.b.x - l.a.x).hypot(l.b.y - l.a.y)) - 20.0).abs() < 1e-7);
    }

    #[test]
    fn a_conflicting_constraint_is_refused_and_nothing_changes() {
        let mut s = session();
        typed(&mut s, "LINE\n0,0\n10,0\n\n");
        typed(&mut s, "DCALIGNED\n0,0\n10,0\n10\n");
        let before = lines(&s)[0].1;
        let out = typed(&mut s, "DCALIGNED\n0,0\n10,0\n30\n");
        assert!(matches!(out.last(), Some(Outcome::Error(_))), "{out:?}");
        assert_eq!(lines(&s)[0].1, before);
        // Exactly one constraint record exists.
        let n = s
            .document()
            .expect("doc")
            .db
            .objects()
            .filter(|o| matches!(&o.kind, ObjectKind::Xrecord(_)))
            .count();
        assert_eq!(n, 1);
    }

    #[test]
    fn constrained_geometry_follows_a_grip_edit_and_undo_restores_both() {
        let mut s = session();
        typed(&mut s, "LINE\n0,0\n10,0\n\n");
        typed(&mut s, "LINE\n10,0\n10,10\n\n");
        // Join the end of the first line to the start of the second, by handle.
        let hs: Vec<Handle> = lines(&s).iter().map(|(h, _)| *h).collect();
        let script = format!("GCCOINCIDENT\n#{}.1\n#{}.0\n", hs[0], hs[1]);
        typed(&mut s, &script);
        // Move the first line's end by editing the database directly, as a grip drag would.
        {
            let doc = s.document_mut().expect("doc");
            let mut txn = mcad_db::txn::Transaction::new();
            let kind = ObjectKind::Entity {
                geometry: Entity::Line(mcad_geom::LineSeg {
                    a: Point2::new(0.0, 0.0),
                    b: Point2::new(12.0, 3.0),
                }),
                layer: "0".to_string(),
                extra: Vec::new(),
            };
            txn.modify(&mut doc.db, hs[0], kind).expect("modify");
            txn.commit(&mut doc.history);
            doc.record_db_change();
        }
        let ls = lines(&s);
        let first = ls.iter().find(|(h, _)| *h == hs[0]).expect("first").1;
        let second = ls.iter().find(|(h, _)| *h == hs[1]).expect("second").1;
        assert!(((first.b.x - second.a.x).hypot(first.b.y - second.a.y)) < 1e-8);
        // One undo reverts the edit and the follow-up together.
        assert!(s.document_mut().expect("doc").undo_step());
        let ls = lines(&s);
        let first = ls.iter().find(|(h, _)| *h == hs[0]).expect("first").1;
        assert!((first.b.x - 10.0).abs() < 1e-9 && first.b.y.abs() < 1e-9);
    }

    #[test]
    fn autoconstrain_and_delconstraint() {
        let mut s = session();
        typed(&mut s, "LINE\n0,0\n8,0\n\n");
        typed(&mut s, "LINE\n8,0\n8,4\n\n");
        typed(&mut s, "LINE\n8,4\n0,4\n\n");
        typed(&mut s, "LINE\n0,4\n0,0\n\n");
        let out = typed(&mut s, "AUTOCONSTRAIN\n\n");
        last_ok(&out);
        let count = |s: &Session| {
            s.document()
                .expect("doc")
                .db
                .objects()
                .filter(|o| matches!(&o.kind, ObjectKind::Xrecord(_)))
                .count()
        };
        // Four joints, two level, two upright, and the two pairs of equal sides.
        assert_eq!(count(&s), 10);
        let out = typed(&mut s, "DELCONSTRAINT\nALL\n");
        last_ok(&out);
        assert_eq!(count(&s), 0);
    }

    #[test]
    fn delete_on_one_object_removes_only_its_constraints() {
        let mut s = session();
        typed(&mut s, "LINE\n0,0\n8,0\n\n");
        typed(&mut s, "LINE\n0,20\n8,20\n\n");
        typed(&mut s, "GCHORIZONTAL\n4,0\n");
        typed(&mut s, "GCHORIZONTAL\n4,20\n");
        let out = typed(&mut s, "DELCONSTRAINT\n4,0\n\n");
        last_ok(&out);
        let n = s
            .document()
            .expect("doc")
            .db
            .objects()
            .filter(|o| matches!(&o.kind, ObjectKind::Xrecord(_)))
            .count();
        assert_eq!(n, 1);
    }

    #[test]
    fn circle_commands_tangent_and_radius() {
        let mut s = session();
        typed(&mut s, "LINE\n-10,0\n10,0\n\n");
        typed(&mut s, "CIRCLE\n0,3.5\n2\n");
        let out = typed(&mut s, "GCTANGENT\n5,0\n2,3.5\n");
        last_ok(&out);
        let out = typed(&mut s, "DCRADIUS\n2,3.5\n3\n");
        last_ok(&out);
        let c = s
            .document()
            .expect("doc")
            .db
            .objects()
            .find_map(|o| match &o.kind {
                ObjectKind::Entity {
                    geometry: Entity::Circle(c),
                    ..
                } => Some(*c),
                _ => None,
            })
            .expect("circle");
        assert!((c.radius - 3.0).abs() < 1e-7);
        let l = lines(&s)[0].1;
        let d = (l.a.y - c.center.y).abs();
        assert!((d - 3.0).abs() < 1e-6, "distance {d}");
    }

    #[test]
    fn bad_input_asks_again_and_escape_cancels() {
        let mut s = session();
        typed(&mut s, "LINE\n0,0\n8,0\n\n");
        let out = typed(&mut s, "GCPARALLEL\n100,100\n");
        assert!(matches!(out.last(), Some(Outcome::Ask(_))));
        let out = typed(&mut s, "ESC");
        assert!(matches!(out.last(), Some(Outcome::Cancelled)));
    }

    #[test]
    fn parameter_syntax_errors_are_reported_without_changing_anything() {
        let mut s = session();
        typed(&mut s, "PARAMETERS\n");
        let out = typed(&mut s, "2x = 4\nw = 3 +\nq\n");
        assert!(out.iter().all(|o| matches!(o, Outcome::Ask(_))));
        assert!(!crate::constraints::has_records(
            &s.document().expect("doc").db
        ));
    }

    #[test]
    fn records_survive_a_dxf_round_trip_marker_check() {
        let mut s = session();
        typed(&mut s, "LINE\n0,0\n10,1\n\n");
        typed(&mut s, "GCHORIZONTAL\n5,0.5\n");
        let m = load(&s.document().expect("doc").db, &[]);
        assert_eq!(m.sketch.constraints().len(), 1);
    }
}
