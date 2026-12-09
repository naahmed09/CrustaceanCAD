//! Drawing access for LISP (P9.2, partial): `entget`, `entmod`, `entmake`, `entdel`, `ssget`,
//! `sslength`, `ssname`, `tblsearch`, `dictsearch`, `getvar` and `setvar`.
//!
//! The functions are host natives on an [`Interp`], installed with [`install`]. They work on a
//! [`DrawingEnv`] shared with the host. Entity names are the database handles, so a name stays
//! valid until its entity is erased.
//!
//! Entity data is an association list of group codes, as classic CAD LISP gives it. Points are
//! `(code x y 0.0)` lists. Only LINE, CIRCLE, ARC and TEXT can be made or changed. Other object
//! kinds are returned by `entget` only where noted, and `dictsearch` returns entities and table
//! records.
//!
//! Not done: point and window picks inside `ssget` (they need a user), `entnext`, `entsel`, and
//! `ssget` filters other than the type (0) and layer (8) codes. Group codes other than those
//! listed above are read but not written by `entmod`. Whether the codes and the `getvar` results
//! match the reference application is unconfirmed.

use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::f64::consts::TAU;
use std::rc::Rc;

use mcad_db::{Database, Entity, Handle, ObjectKind, ObjectRecord, RawValue, TableKind};
use mcad_geom::{Arc2, Circle2, LineSeg, Point2};
use mcad_index::Bounds2;
use mcad_lisp::{Interp, LispError, Value};

use crate::Session;
use crate::selection::{Filter, Item, Mode, Selector};
use crate::sysvar::{Registry, SysVarError, VarType};

type R = Result<Value, LispError>;

/// The drawing, its system variables, and the most recent selection.
pub struct DrawingEnv {
    /// The drawing database.
    pub db: Database,
    /// The system variables.
    pub vars: Registry,
    /// The command session that `command` and `vl-cmdf` drive. The host registers the command
    /// handlers on it.
    pub session: Session,
    /// Scripted answers for `getpoint`, `getstring` and the other get functions, used in order.
    /// The text `ESC` makes a get function return nil.
    pub inputs: VecDeque<String>,
    /// Prompts shown to the get functions, in order.
    pub prompts: Vec<String>,
    previous: Vec<u64>,
    last: Option<u64>,
}

impl Default for DrawingEnv {
    fn default() -> Self {
        Self {
            db: Database::new(),
            vars: Registry::new(),
            session: Session::new(),
            inputs: VecDeque::new(),
            prompts: Vec::new(),
            previous: Vec::new(),
            last: None,
        }
    }
}

/// Adds the drawing functions to `interp`. They share `env` with the host.
pub fn install(interp: &mut Interp, env: &Rc<RefCell<DrawingEnv>>) {
    let e = Rc::clone(env);
    interp.define_native("ENTGET", move |a| entget(&e.borrow(), a));
    let e = Rc::clone(env);
    interp.define_native("ENTMOD", move |a| entmod(&mut e.borrow_mut(), a));
    let e = Rc::clone(env);
    interp.define_native("ENTMAKE", move |a| entmake(&mut e.borrow_mut(), a));
    let e = Rc::clone(env);
    interp.define_native("ENTDEL", move |a| entdel(&mut e.borrow_mut(), a));
    let e = Rc::clone(env);
    interp.define_native("SSGET", move |a| ssget(&mut e.borrow_mut(), a));
    interp.define_native("SSLENGTH", sslength);
    interp.define_native("SSNAME", ssname);
    let e = Rc::clone(env);
    interp.define_native("TBLSEARCH", move |a| tblsearch(&e.borrow(), a));
    let e = Rc::clone(env);
    interp.define_native("DICTSEARCH", move |a| dictsearch(&e.borrow(), a));
    let e = Rc::clone(env);
    interp.define_native("GETVAR", move |a| getvar(&e.borrow(), a));
    let e = Rc::clone(env);
    interp.define_native("SETVAR", move |a| setvar(&mut e.borrow_mut(), a));
}

fn arity(name: &str, got: usize) -> LispError {
    LispError::Arity {
        name: name.to_string(),
        got,
    }
}

fn type_err(name: &str, expected: &'static str) -> LispError {
    LispError::Type {
        name: name.to_string(),
        expected,
    }
}

fn custom(msg: impl Into<String>) -> LispError {
    LispError::Custom(msg.into())
}

fn sysvar_err(e: SysVarError) -> LispError {
    custom(format!("{e:?}"))
}

fn ename(h: Handle) -> Value {
    Value::EName(h.0)
}

fn handle_of(name: &str, v: &Value) -> Result<Handle, LispError> {
    match v {
        Value::EName(h) => Ok(Handle(*h)),
        _ => Err(type_err(name, "entity name")),
    }
}

pub(crate) fn real_of(name: &str, v: &Value) -> Result<f64, LispError> {
    let r = match v {
        Value::Int(i) => *i as f64,
        Value::Real(r) => *r,
        _ => return Err(type_err(name, "number")),
    };
    if r.is_finite() {
        Ok(r)
    } else {
        Err(type_err(name, "finite number"))
    }
}

pub(crate) fn int_of(name: &str, v: &Value) -> Result<i64, LispError> {
    match v {
        Value::Int(i) => Ok(*i),
        _ => Err(type_err(name, "integer")),
    }
}

pub(crate) fn str_of(name: &str, v: &Value) -> Result<String, LispError> {
    match v {
        Value::Str(s) => Ok(s.clone()),
        _ => Err(type_err(name, "string")),
    }
}

pub(crate) fn point_of(name: &str, v: &Value) -> Result<Point2, LispError> {
    match v {
        Value::List(items) => match items.as_slice() {
            [x, y, ..] => Ok(Point2::new(real_of(name, x)?, real_of(name, y)?)),
            _ => Err(type_err(name, "point")),
        },
        _ => Err(type_err(name, "point")),
    }
}

pub(crate) fn point_value(p: Point2) -> Value {
    Value::List(vec![Value::Real(p.x), Value::Real(p.y), Value::Real(0.0)])
}

/// The items of an association list.
fn alist_items<'a>(name: &str, v: &'a Value) -> Result<&'a [Value], LispError> {
    match v {
        Value::Nil => Ok(&[]),
        Value::List(items) => Ok(items),
        _ => Err(type_err(name, "association list")),
    }
}

/// Splits one association-list item into its group code and its data.
fn split_item(name: &str, item: &Value) -> Result<(i64, Value), LispError> {
    match item {
        Value::Pair(car, cdr) => Ok((int_of(name, car)?, (**cdr).clone())),
        Value::List(items) => match items.split_first() {
            // A one-value item such as (40 2.0) gives the bare value. Several values, such as
            // a point, stay a list.
            Some((code, [single])) => Ok((int_of(name, code)?, single.clone())),
            Some((code, rest)) => Ok((int_of(name, code)?, Value::list(rest.to_vec()))),
            None => Err(type_err(name, "group code pair")),
        },
        _ => Err(type_err(name, "group code pair")),
    }
}

fn pair(code: i64, data: Value) -> Value {
    Value::cons(Value::Int(code), data)
}

fn point_code(code: i64, p: Point2) -> Value {
    Value::cons(Value::Int(code), point_value(p))
}

/// A 3D point as a dotted-list group, `(code x y z)`, the way a reference application's
/// entity list shows a point with a Z value.
fn point3_code(code: i64, p: mcad_geom::Point3) -> Value {
    Value::list(vec![
        Value::Int(code),
        Value::Real(p.x),
        Value::Real(p.y),
        Value::Real(p.z),
    ])
}

fn raw_value(raw: &RawValue) -> Value {
    match raw {
        RawValue::Str(s) => Value::Str(s.clone()),
        RawValue::Int(i) => Value::Int(*i),
        RawValue::Real(r) => Value::Real(*r),
    }
}

fn table_name(t: TableKind) -> &'static str {
    match t {
        TableKind::Layer => "LAYER",
        TableKind::LineType => "LTYPE",
        TableKind::Style => "STYLE",
        TableKind::DimStyle => "DIMSTYLE",
        TableKind::BlockRecord => "BLOCK",
        TableKind::AppId => "APPID",
    }
}

fn table_kind(name: &str, s: &str) -> Result<TableKind, LispError> {
    match s.to_ascii_uppercase().as_str() {
        "LAYER" => Ok(TableKind::Layer),
        "LTYPE" => Ok(TableKind::LineType),
        "STYLE" => Ok(TableKind::Style),
        "DIMSTYLE" => Ok(TableKind::DimStyle),
        "BLOCK" => Ok(TableKind::BlockRecord),
        "APPID" => Ok(TableKind::AppId),
        _ => Err(custom(format!("{name}: unknown table {s}"))),
    }
}

pub(crate) fn entity_type(e: &Entity) -> &'static str {
    match e {
        Entity::Line(_) => "LINE",
        Entity::Circle(_) => "CIRCLE",
        Entity::Arc { .. } => "ARC",
        Entity::Text { .. } => "TEXT",
        Entity::Polyline(_) => "LWPOLYLINE",
        Entity::Ellipse(_) => "ELLIPSE",
        Entity::Spline(_) => "SPLINE",
        Entity::Point(_) => "POINT",
        Entity::Line3 { .. } => "LINE",
        Entity::Point3(_) => "POINT",
        Entity::Solid3(_) => "3DSOLID",
        Entity::Ray { .. } => "RAY",
        Entity::Xline { .. } => "XLINE",
    }
}

/// The association list for an object, or `None` for kinds `entget` does not describe.
fn object_alist(h: Handle, rec: &ObjectRecord) -> Option<Value> {
    let head = |ty: &str| {
        vec![
            pair(-1, ename(h)),
            pair(0, Value::Str(ty.to_string())),
            pair(5, Value::Str(format!("{h}"))),
        ]
    };
    match &rec.kind {
        ObjectKind::Entity {
            geometry,
            layer,
            extra,
        } => {
            let mut items = head(entity_type(geometry));
            items.push(pair(8, Value::Str(layer.clone())));
            match geometry {
                Entity::Line(seg) => {
                    items.push(point_code(10, seg.a));
                    items.push(point_code(11, seg.b));
                }
                Entity::Circle(c) => {
                    items.push(point_code(10, c.center));
                    items.push(pair(40, Value::Real(c.radius)));
                }
                Entity::Arc {
                    arc,
                    start_deg,
                    end_deg,
                } => {
                    items.push(point_code(10, arc.center));
                    items.push(pair(40, Value::Real(arc.radius)));
                    items.push(pair(50, Value::Real(*start_deg)));
                    items.push(pair(51, Value::Real(*end_deg)));
                }
                Entity::Text { at, value, .. } => {
                    items.push(point_code(10, *at));
                    items.push(pair(1, Value::Str(value.clone())));
                }
                Entity::Polyline(pl) => {
                    let n = i64::try_from(pl.vertices.len()).unwrap_or(i64::MAX);
                    items.push(pair(90, Value::Int(n)));
                    items.push(pair(70, Value::Int(i64::from(pl.closed))));
                    for v in &pl.vertices {
                        items.push(point_code(10, v.point));
                        items.push(pair(42, Value::Real(v.bulge)));
                    }
                }
                Entity::Ellipse(el) => {
                    items.push(point_code(10, el.center));
                    items.push(point_code(11, Point2::new(el.major.x, el.major.y)));
                    items.push(pair(40, Value::Real(el.ratio)));
                    items.push(pair(41, Value::Real(el.start)));
                    items.push(pair(42, Value::Real(el.end)));
                }
                Entity::Spline(c) => {
                    let degree = i64::try_from(c.degree()).unwrap_or(i64::MAX);
                    items.push(pair(71, Value::Int(degree)));
                    for p in c.control_points() {
                        items.push(point_code(10, *p));
                    }
                    for k in c.knots() {
                        items.push(pair(40, Value::Real(*k)));
                    }
                    for w in c.weights() {
                        items.push(pair(41, Value::Real(*w)));
                    }
                }
                Entity::Point(p) => {
                    items.push(point_code(10, *p));
                }
                Entity::Line3 { a, b } => {
                    items.push(point3_code(10, *a));
                    items.push(point3_code(11, *b));
                }
                Entity::Point3(p) => {
                    items.push(point3_code(10, *p));
                }
                Entity::Solid3(s) => {
                    items.push(pair(2, Value::Str(s.name.clone())));
                    items.push(pair(90, Value::Int(s.triangles.len() as i64)));
                }
                Entity::Ray { origin, direction } | Entity::Xline { origin, direction } => {
                    items.push(point_code(10, *origin));
                    items.push(point_code(11, Point2::new(direction.x, direction.y)));
                }
            }
            for (code, raw) in extra {
                items.push(pair(i64::from(*code), raw_value(raw)));
            }
            Some(Value::list(items))
        }
        ObjectKind::TableRecord { table, name, color } => {
            let mut items = head(table_name(*table));
            items.push(pair(2, Value::Str(name.clone())));
            items.push(pair(62, Value::Int(i64::from(*color))));
            Some(Value::list(items))
        }
        ObjectKind::Unknown { class, raw } => {
            let mut items = head(class);
            for (code, value) in raw {
                items.push(pair(i64::from(*code), raw_value(value)));
            }
            Some(Value::list(items))
        }
        _ => None,
    }
}

fn entget(env: &DrawingEnv, args: &[Value]) -> R {
    let [e] = args else {
        return Err(arity("ENTGET", args.len()));
    };
    let h = handle_of("ENTGET", e)?;
    Ok(env
        .db
        .get(h)
        .and_then(|rec| object_alist(h, rec))
        .unwrap_or(Value::Nil))
}

fn entmod(env: &mut DrawingEnv, args: &[Value]) -> R {
    let [alist] = args else {
        return Err(arity("ENTMOD", args.len()));
    };
    let items = alist_items("ENTMOD", alist)?;
    let mut seen = HashSet::new();
    let mut target = None;
    let mut changes = Vec::new();
    for item in items {
        let (code, data) = split_item("ENTMOD", item)?;
        if !seen.insert(code) {
            // The first pair for a code wins, as with assoc.
            continue;
        }
        if code == -1 {
            target = Some(handle_of("ENTMOD", &data)?);
        } else {
            changes.push((code, data));
        }
    }
    let h = target.ok_or_else(|| custom("ENTMOD: the list has no (-1 . ename)"))?;
    let rec = env
        .db
        .get(h)
        .ok_or_else(|| custom("ENTMOD: entity no longer exists"))?;
    let ObjectKind::Entity {
        geometry,
        layer,
        extra,
    } = &rec.kind
    else {
        return Err(custom("ENTMOD: only entities can be changed"));
    };
    let mut geometry = geometry.clone();
    let mut layer = layer.clone();
    for (code, data) in &changes {
        let code = *code;
        match (code, &mut geometry) {
            (8, _) => layer = str_of("ENTMOD", data)?,
            (5 | 0, _) => {}
            (10, Entity::Line(seg)) => seg.a = point_of("ENTMOD", data)?,
            (11, Entity::Line(seg)) => seg.b = point_of("ENTMOD", data)?,
            (10, Entity::Circle(c)) => c.center = point_of("ENTMOD", data)?,
            (10, Entity::Arc { arc, .. }) => arc.center = point_of("ENTMOD", data)?,
            (10, Entity::Text { at, .. }) => *at = point_of("ENTMOD", data)?,
            (40, Entity::Circle(c)) => c.radius = positive("ENTMOD", data)?,
            (40, Entity::Arc { arc, .. }) => arc.radius = positive("ENTMOD", data)?,
            (50, Entity::Arc { arc, start_deg, .. }) => {
                *start_deg = real_of("ENTMOD", data)?;
                arc.start = start_deg.to_radians();
            }
            (51, Entity::Arc { arc, end_deg, .. }) => {
                *end_deg = real_of("ENTMOD", data)?;
                arc.end = end_deg.to_radians();
            }
            (1, Entity::Text { value, .. }) => *value = str_of("ENTMOD", data)?,
            _ => {
                return Err(custom(format!(
                    "ENTMOD: group code {code} is not supported here"
                )));
            }
        }
    }
    let extra = extra.clone();
    env.db
        .replace_kind(
            h,
            ObjectKind::Entity {
                geometry,
                layer,
                extra,
            },
        )
        .map_err(|e| custom(e.to_string()))?;
    Ok(ename(h))
}

fn positive(name: &str, v: &Value) -> Result<f64, LispError> {
    let r = real_of(name, v)?;
    if r > 0.0 {
        Ok(r)
    } else {
        Err(custom(format!("{name}: radius must be positive")))
    }
}

fn entmake(env: &mut DrawingEnv, args: &[Value]) -> R {
    let [alist] = args else {
        return Err(arity("ENTMAKE", args.len()));
    };
    let mut ty = None;
    let mut layer = String::from("0");
    let mut codes: Vec<(i64, Value)> = Vec::new();
    for item in alist_items("ENTMAKE", alist)? {
        let (code, data) = split_item("ENTMAKE", item)?;
        match code {
            0 => ty = Some(str_of("ENTMAKE", &data)?.to_ascii_uppercase()),
            8 => layer = str_of("ENTMAKE", &data)?,
            _ => codes.push((code, data)),
        }
    }
    let find = |code: i64| codes.iter().find(|(c, _)| *c == code).map(|(_, d)| d);
    let need =
        |code: i64| find(code).ok_or_else(|| custom(format!("ENTMAKE: missing group code {code}")));
    let geometry = match ty.as_deref() {
        Some("LINE") => Entity::Line(LineSeg {
            a: point_of("ENTMAKE", need(10)?)?,
            b: point_of("ENTMAKE", need(11)?)?,
        }),
        Some("CIRCLE") => Entity::Circle(Circle2 {
            center: point_of("ENTMAKE", need(10)?)?,
            radius: positive("ENTMAKE", need(40)?)?,
        }),
        Some("ARC") => {
            let center = point_of("ENTMAKE", need(10)?)?;
            let radius = positive("ENTMAKE", need(40)?)?;
            let start_deg = real_of("ENTMAKE", need(50)?)?;
            let end_deg = real_of("ENTMAKE", need(51)?)?;
            let sweep = (end_deg - start_deg).rem_euclid(360.0);
            if sweep == 0.0 {
                return Err(custom("ENTMAKE: arc sweep is zero"));
            }
            let start = start_deg.to_radians();
            Entity::Arc {
                arc: Arc2 {
                    center,
                    radius,
                    start,
                    end: start + sweep.to_radians().min(TAU),
                },
                start_deg,
                end_deg,
            }
        }
        Some("TEXT") => Entity::Text {
            at: point_of("ENTMAKE", need(10)?)?,
            value: str_of("ENTMAKE", need(1)?)?,
            height: mcad_db::DEFAULT_TEXT_HEIGHT,
            rotation_deg: 0.0,
        },
        Some(other) => return Err(custom(format!("ENTMAKE: type {other} is not supported"))),
        None => return Err(custom("ENTMAKE: the list has no (0 . type)")),
    };
    let h = env
        .db
        .insert(
            ObjectKind::Entity {
                geometry,
                layer,
                extra: Vec::new(),
            },
            None,
        )
        .map_err(|e| custom(e.to_string()))?;
    env.last = Some(h.0);
    Ok(ename(h))
}

fn entdel(env: &mut DrawingEnv, args: &[Value]) -> R {
    let [e] = args else {
        return Err(arity("ENTDEL", args.len()));
    };
    let h = handle_of("ENTDEL", e)?;
    Ok(match env.db.erase(h) {
        Ok(_) => ename(h),
        Err(_) => Value::Nil,
    })
}

pub(crate) fn entity_bounds(e: &Entity) -> Bounds2 {
    match e {
        Entity::Line(seg) => Bounds2::from_corners(seg.a, seg.b),
        Entity::Circle(c) => around(c.center, c.radius),
        Entity::Arc { arc, .. } => around(arc.center, arc.radius),
        Entity::Text { at, .. } => Bounds2::from_corners(*at, *at),
        Entity::Point(p) => Bounds2::from_corners(*p, *p),
        // The plan-view box of a 3D entity.
        Entity::Line3 { a, b } => {
            Bounds2::from_corners(Point2::new(a.x, a.y), Point2::new(b.x, b.y))
        }
        Entity::Point3(p) => Bounds2::from_corners(Point2::new(p.x, p.y), Point2::new(p.x, p.y)),
        Entity::Solid3(s) => s.bounds().map_or_else(
            || Bounds2::from_corners(Point2::new(0.0, 0.0), Point2::new(0.0, 0.0)),
            |(lo, hi)| Bounds2::from_corners(Point2::new(lo[0], lo[1]), Point2::new(hi[0], hi[1])),
        ),
        Entity::Polyline(pl) => points_bounds(pl.vertices.iter().map(|v| v.point)),
        // A bulge can reach past its vertices, so this box is not conservative for bulged
        // segments. It is exact for straight polylines.
        Entity::Ellipse(el) => {
            let r = (el.major.x * el.major.x + el.major.y * el.major.y).sqrt();
            around(el.center, r)
        }
        // A B-spline lies inside the hull of its control points when weights are positive.
        Entity::Spline(c) => points_bounds(c.control_points().iter().copied()),
        // Rays and xlines are unbounded. Their box is the origin only, so box selection is
        // approximate for them.
        Entity::Ray { origin, .. } | Entity::Xline { origin, .. } => {
            Bounds2::from_corners(*origin, *origin)
        }
    }
}

/// The box around a set of points, or the origin when there are none.
fn points_bounds(points: impl Iterator<Item = Point2>) -> Bounds2 {
    let mut lo = Point2::new(f64::INFINITY, f64::INFINITY);
    let mut hi = Point2::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut any = false;
    for p in points {
        any = true;
        lo = Point2::new(lo.x.min(p.x), lo.y.min(p.y));
        hi = Point2::new(hi.x.max(p.x), hi.y.max(p.y));
    }
    if any {
        Bounds2::from_corners(lo, hi)
    } else {
        Bounds2::from_corners(Point2::new(0.0, 0.0), Point2::new(0.0, 0.0))
    }
}

/// The box around a circle, which is also a conservative box for an arc.
fn around(center: Point2, r: f64) -> Bounds2 {
    Bounds2::from_corners(
        Point2::new(center.x - r, center.y - r),
        Point2::new(center.x + r, center.y + r),
    )
}

fn parse_filter(v: &Value) -> Result<Filter, LispError> {
    let mut filter = Filter::default();
    for item in alist_items("SSGET", v)? {
        let (code, data) = split_item("SSGET", item)?;
        match code {
            0 => filter.kind = Some(str_of("SSGET", &data)?.to_ascii_uppercase()),
            8 => filter.layer = Some(str_of("SSGET", &data)?),
            other => {
                return Err(custom(format!(
                    "SSGET: filter code {other} is not supported"
                )));
            }
        }
    }
    Ok(filter)
}

fn ssget(env: &mut DrawingEnv, args: &[Value]) -> R {
    let Some((first, rest)) = args.split_first() else {
        // Without a mode the real command asks the user. There is no user here.
        return Ok(Value::Nil);
    };
    let word = str_of("SSGET", first)?.to_ascii_uppercase();
    let (mode, rest): (Option<Mode>, &[Value]) = match (word.as_str(), rest) {
        ("X", r) => (Some(Mode::All), r),
        ("W", [p, q, r @ ..]) => (
            Some(Mode::Window(Bounds2::from_corners(
                point_of("SSGET", p)?,
                point_of("SSGET", q)?,
            ))),
            r,
        ),
        ("C", [p, q, r @ ..]) => (
            Some(Mode::Crossing(Bounds2::from_corners(
                point_of("SSGET", p)?,
                point_of("SSGET", q)?,
            ))),
            r,
        ),
        ("L", r) => (Some(Mode::Last), r),
        ("P", r) => (None, r),
        ("W" | "C", _) => return Err(arity("SSGET", args.len())),
        (other, _) => return Err(custom(format!("SSGET: mode {other} is not supported"))),
    };
    let filter = match rest.first() {
        Some(v) => Some(parse_filter(v)?),
        None => None,
    };
    let ids = match mode {
        None => {
            if filter.is_some() {
                return Err(custom("SSGET: a filter with P is not supported"));
            }
            env.previous.clone()
        }
        Some(mode) => {
            let mut selector = Selector::new();
            for rec in env.db.objects() {
                if let ObjectKind::Entity {
                    geometry, layer, ..
                } = &rec.kind
                {
                    selector.add(Item {
                        id: rec.handle.0,
                        bounds: entity_bounds(geometry),
                        layer: layer.clone(),
                        kind: entity_type(geometry).to_string(),
                    });
                }
            }
            selector.select(&mode, filter.as_ref())
        }
    };
    env.previous = ids.clone();
    env.last = ids.last().copied().or(env.last);
    Ok(if ids.is_empty() {
        Value::Nil
    } else {
        Value::SelSet(ids)
    })
}

fn sslength(args: &[Value]) -> R {
    match args {
        [Value::SelSet(ids)] => Ok(Value::Int(ids.len() as i64)),
        [_] => Err(type_err("SSLENGTH", "selection set")),
        _ => Err(arity("SSLENGTH", args.len())),
    }
}

fn ssname(args: &[Value]) -> R {
    match args {
        [Value::SelSet(ids), i] => {
            let idx = usize::try_from(int_of("SSNAME", i)?).unwrap_or(usize::MAX);
            Ok(ids.get(idx).map_or(Value::Nil, |id| Value::EName(*id)))
        }
        [_, _] => Err(type_err("SSNAME", "selection set")),
        _ => Err(arity("SSNAME", args.len())),
    }
}

fn tblsearch(env: &DrawingEnv, args: &[Value]) -> R {
    let [table, name] = args else {
        return Err(arity("TBLSEARCH", args.len()));
    };
    let kind = table_kind("TBLSEARCH", &str_of("TBLSEARCH", table)?)?;
    let wanted = str_of("TBLSEARCH", name)?;
    let found = env.db.objects().find(|rec| {
        matches!(&rec.kind, ObjectKind::TableRecord { table, name, .. }
            if *table == kind && name.eq_ignore_ascii_case(&wanted))
    });
    Ok(found
        .and_then(|rec| object_alist(rec.handle, rec))
        .unwrap_or(Value::Nil))
}

fn dictsearch(env: &DrawingEnv, args: &[Value]) -> R {
    let [dict, key] = args else {
        return Err(arity("DICTSEARCH", args.len()));
    };
    let dh = handle_of("DICTSEARCH", dict)?;
    let wanted = str_of("DICTSEARCH", key)?;
    let Some(ObjectKind::Dictionary(map)) = env.db.get(dh).map(|r| &r.kind) else {
        return Ok(Value::Nil);
    };
    let Some(target) = map
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(&wanted))
        .map(|(_, h)| *h)
    else {
        return Ok(Value::Nil);
    };
    Ok(env
        .db
        .get(target)
        .and_then(|rec| object_alist(target, rec))
        .unwrap_or(Value::Nil))
}

fn getvar(env: &DrawingEnv, args: &[Value]) -> R {
    let [name] = args else {
        return Err(arity("GETVAR", args.len()));
    };
    let name = str_of("GETVAR", name)?;
    let kind = env
        .vars
        .kind(&name)
        .ok_or_else(|| custom(format!("GETVAR: unknown variable {name}")))?;
    let text = env.vars.get(&name).map_err(sysvar_err)?;
    match kind {
        VarType::Int => text
            .parse::<i64>()
            .map(Value::Int)
            .map_err(|_| custom("GETVAR: stored value is not an integer")),
        VarType::Real => text
            .parse::<f64>()
            .map(Value::Real)
            .map_err(|_| custom("GETVAR: stored value is not a number")),
        VarType::Text => Ok(Value::Str(text.to_string())),
    }
}

fn setvar(env: &mut DrawingEnv, args: &[Value]) -> R {
    let [name, value] = args else {
        return Err(arity("SETVAR", args.len()));
    };
    let name = str_of("SETVAR", name)?;
    let text = match value {
        Value::Int(i) => i.to_string(),
        Value::Real(r) => r.to_string(),
        Value::Str(s) => s.clone(),
        _ => return Err(type_err("SETVAR", "number or string")),
    };
    env.vars.set(&name, &text).map_err(sysvar_err)?;
    Ok(value.clone())
}
