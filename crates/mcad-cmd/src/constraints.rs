//! Constraints in the drawing database (ADR-0020).
//!
//! A constraint is stored as an XRECORD that names the entities it ties together by handle, and
//! by grip index where it names a point (the end of a line, the centre of a circle). Dimension
//! values and the user's named parameters are stored the same way. [`load`] turns the records
//! and the entities they name into an `mcad_constraint::Sketch`; [`commit`] writes the solved
//! geometry and any changed records back as one undo step. After any change to the drawing,
//! [`refresh`] solves again, so constrained geometry follows an edit.

use std::collections::BTreeMap;

use mcad_constraint::{Constraint, Dim, GeomId, Item, PointId, Sketch, TangentKind};
use mcad_db::txn::Transaction;
use mcad_db::{Database, Entity, Handle, ObjectKind, RawValue};
use mcad_geom::{Arc2, Circle2, LineSeg, Point2};

use crate::Document;

/// Marks an XRECORD as a constraint (group 2).
pub const MARKER: &str = "MCAD_CONSTRAINT";
/// Marks an XRECORD as a named parameter (group 2).
pub const PARAM_MARKER: &str = "MCAD_PARAM";

/// How a point or object is pointed at: an entity, and which grip of it, if one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Ref {
    /// The entity.
    pub handle: Handle,
    /// The grip index (see `mcad_db::grip_points`), or `None` for the whole entity.
    pub grip: Option<usize>,
}

pub(crate) fn is_constrainable(e: &Entity) -> bool {
    matches!(
        e,
        Entity::Line(_) | Entity::Circle(_) | Entity::Arc { .. } | Entity::Point(_)
    )
}

// ---- records -------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
struct Stored {
    kind: String,
    refs: Vec<Ref>,
    name: String,
    expr: String,
    nums: Vec<f64>,
}

fn real(v: &RawValue) -> Option<f64> {
    match v {
        RawValue::Real(r) => Some(*r),
        RawValue::Int(i) => Some(*i as f64),
        RawValue::Str(_) => None,
    }
}

fn int(v: &RawValue) -> Option<i64> {
    match v {
        RawValue::Int(i) => Some(*i),
        RawValue::Real(r) if r.fract() == 0.0 => Some(*r as i64),
        _ => None,
    }
}

fn text(v: &RawValue) -> Option<&str> {
    match v {
        RawValue::Str(s) => Some(s),
        _ => None,
    }
}

fn marked(raw: &[(i32, RawValue)], marker: &str) -> bool {
    raw.iter()
        .any(|(c, v)| *c == 2 && text(v).is_some_and(|t| t == marker))
}

fn decode(raw: &[(i32, RawValue)]) -> Option<Stored> {
    if !marked(raw, MARKER) {
        return None;
    }
    let mut st = Stored {
        kind: String::new(),
        refs: Vec::new(),
        name: String::new(),
        expr: String::new(),
        nums: Vec::new(),
    };
    let mut pending: Option<Handle> = None;
    for (code, v) in raw {
        match code {
            1 => st.name = text(v)?.to_string(),
            3 => st.kind = text(v)?.to_string(),
            4 => st.expr = text(v)?.to_string(),
            40..=42 => st.nums.push(real(v)?),
            90 => pending = Some(Handle(u64::try_from(int(v)?).ok()?)),
            91 => {
                let h = pending.take()?;
                let g = int(v)?;
                st.refs.push(Ref {
                    handle: h,
                    grip: usize::try_from(g).ok(),
                });
            }
            _ => {}
        }
    }
    (!st.kind.is_empty()).then_some(st)
}

fn encode(st: &Stored) -> Vec<(i32, RawValue)> {
    let s = |t: &str| RawValue::Str(t.to_string());
    let mut out = vec![(2, s(MARKER)), (3, s(&st.kind))];
    if !st.name.is_empty() {
        out.push((1, s(&st.name)));
    }
    if !st.expr.is_empty() {
        out.push((4, s(&st.expr)));
    }
    for r in &st.refs {
        out.push((90, RawValue::Int(i64::try_from(r.handle.0).unwrap_or(0))));
        out.push((
            91,
            RawValue::Int(r.grip.map_or(-1, |g| i64::try_from(g).unwrap_or(-1))),
        ));
    }
    for (i, n) in st.nums.iter().enumerate() {
        out.push((
            40 + i32::try_from(i.min(2)).unwrap_or(2),
            RawValue::Real(*n),
        ));
    }
    out
}

fn decode_param(raw: &[(i32, RawValue)]) -> Option<(String, String)> {
    if !marked(raw, PARAM_MARKER) {
        return None;
    }
    let name = raw
        .iter()
        .find(|(c, _)| *c == 1)
        .and_then(|(_, v)| text(v))?;
    let expr = raw
        .iter()
        .find(|(c, _)| *c == 4)
        .and_then(|(_, v)| text(v))?;
    Some((name.to_string(), expr.to_string()))
}

fn encode_param(name: &str, expr: &str) -> Vec<(i32, RawValue)> {
    let s = |t: &str| RawValue::Str(t.to_string());
    vec![(2, s(PARAM_MARKER)), (1, s(name)), (4, s(expr))]
}

/// The parts of a constraint that the record keeps besides its references.
fn kind_of(c: &Constraint) -> (&'static str, Vec<f64>) {
    use Constraint as C;
    match c {
        C::Coincident(..) => ("COINCIDENT", vec![]),
        C::PointOnCurve(..) => ("POINTONCURVE", vec![]),
        C::Collinear(..) => ("COLLINEAR", vec![]),
        C::Parallel(..) => ("PARALLEL", vec![]),
        C::Perpendicular(..) => ("PERPENDICULAR", vec![]),
        C::Horizontal(_) => ("HORIZONTAL", vec![]),
        C::Vertical(_) => ("VERTICAL", vec![]),
        C::HorizontalPoints(..) => ("HORIZONTALPOINTS", vec![]),
        C::VerticalPoints(..) => ("VERTICALPOINTS", vec![]),
        C::Equal(..) => ("EQUAL", vec![]),
        C::Fixed { x, y, .. } => ("FIXED", vec![*x, *y]),
        C::FixedRadius { value, .. } => ("FIXEDRADIUS", vec![*value]),
        C::Concentric(..) => ("CONCENTRIC", vec![]),
        C::Tangent { kind, .. } => ("TANGENT", vec![kind.k[0], kind.k[1]]),
        C::Symmetric(..) => ("SYMMETRIC", vec![]),
        C::Smooth { .. } => ("SMOOTH", vec![]),
        C::Distance(_, _, d) => ("DISTANCE", vec![d.value]),
        C::HorizontalDistance(_, _, d) => ("HDISTANCE", vec![d.value]),
        C::VerticalDistance(_, _, d) => ("VDISTANCE", vec![d.value]),
        C::Radius(_, d) => ("RADIUS", vec![d.value]),
        C::Diameter(_, d) => ("DIAMETER", vec![d.value]),
        C::Angle(_, _, d) => ("ANGLE", vec![d.value]),
    }
}

fn build(st: &Stored, items: &[Item]) -> Option<Constraint> {
    use Constraint as C;
    use Item::{Geom as G, Point as P};
    let dim = |v: Option<&f64>| Dim {
        value: v.copied().unwrap_or(0.0),
        expr: (!st.expr.is_empty()).then(|| st.expr.clone()),
        name: st.name.clone(),
    };
    let n = |i: usize| st.nums.get(i).copied();
    Some(match (st.kind.as_str(), items) {
        ("COINCIDENT", [P(a), P(b)]) => C::Coincident(*a, *b),
        ("POINTONCURVE", [P(a), G(g)]) => C::PointOnCurve(*a, *g),
        ("COLLINEAR", [G(a), G(b)]) => C::Collinear(*a, *b),
        ("PARALLEL", [G(a), G(b)]) => C::Parallel(*a, *b),
        ("PERPENDICULAR", [G(a), G(b)]) => C::Perpendicular(*a, *b),
        ("HORIZONTAL", [G(g)]) => C::Horizontal(*g),
        ("VERTICAL", [G(g)]) => C::Vertical(*g),
        ("HORIZONTALPOINTS", [P(a), P(b)]) => C::HorizontalPoints(*a, *b),
        ("VERTICALPOINTS", [P(a), P(b)]) => C::VerticalPoints(*a, *b),
        ("EQUAL", [G(a), G(b)]) => C::Equal(*a, *b),
        ("FIXED", [P(p)]) => C::Fixed {
            p: *p,
            x: n(0)?,
            y: n(1)?,
        },
        ("FIXEDRADIUS", [G(g)]) => C::FixedRadius {
            g: *g,
            value: n(0)?,
        },
        ("CONCENTRIC", [G(a), G(b)]) => C::Concentric(*a, *b),
        ("TANGENT", [G(a), G(b)]) => C::Tangent {
            a: *a,
            b: *b,
            kind: TangentKind { k: [n(0)?, n(1)?] },
        },
        ("SYMMETRIC", [P(a), P(b), G(g)]) => C::Symmetric(*a, *b, *g),
        ("SMOOTH", [G(a), P(pa), G(b), P(pb)]) => C::Smooth {
            a: *a,
            pa: *pa,
            b: *b,
            pb: *pb,
        },
        ("DISTANCE", [P(a), P(b)]) => C::Distance(*a, *b, dim(st.nums.first())),
        ("HDISTANCE", [P(a), P(b)]) => C::HorizontalDistance(*a, *b, dim(st.nums.first())),
        ("VDISTANCE", [P(a), P(b)]) => C::VerticalDistance(*a, *b, dim(st.nums.first())),
        ("RADIUS", [G(g)]) => C::Radius(*g, dim(st.nums.first())),
        ("DIAMETER", [G(g)]) => C::Diameter(*g, dim(st.nums.first())),
        ("ANGLE", [G(a), G(b)]) => C::Angle(*a, *b, dim(st.nums.first())),
        _ => return None,
    })
}

// ---- the model: a sketch tied to the drawing -------------------------------------------------

/// A sketch built from the drawing, with the bookkeeping to write it back.
#[derive(Debug, Clone)]
pub struct Model {
    /// The sketch. Constraints and parameters may be added or removed on it directly through
    /// the methods below, so the records stay in step.
    pub sketch: Sketch,
    /// Entity of each curve, by `GeomId`.
    geoms: Vec<Handle>,
    geom_of: BTreeMap<Handle, GeomId>,
    /// Entity and grip of each point, by `PointId`.
    points: Vec<(Handle, usize)>,
    point_of: BTreeMap<(Handle, usize), PointId>,
    /// The record behind each constraint of the sketch, `None` for a new one.
    records: Vec<Option<Handle>>,
    /// The record behind each parameter of the sketch.
    param_records: Vec<Option<Handle>>,
    /// Records whose constraint or parameter was removed.
    deleted: Vec<Handle>,
    /// Records that name something that no longer exists. They are left alone.
    initial: Sketch,
}

impl Model {
    fn empty() -> Self {
        Self {
            sketch: Sketch::new(),
            geoms: Vec::new(),
            geom_of: BTreeMap::new(),
            points: Vec::new(),
            point_of: BTreeMap::new(),
            records: Vec::new(),
            param_records: Vec::new(),
            deleted: Vec::new(),
            initial: Sketch::new(),
        }
    }

    /// Brings an entity into the sketch. Returns its curve, or `None` when it cannot be
    /// constrained or does not exist.
    pub fn include(&mut self, db: &Database, h: Handle) -> Option<GeomId> {
        if let Some(g) = self.geom_of.get(&h) {
            return Some(*g);
        }
        let ObjectKind::Entity { geometry, .. } = &db.get(h)?.kind else {
            return None;
        };
        let g = match geometry {
            Entity::Line(l) => self.sketch.add_line((l.a.x, l.a.y), (l.b.x, l.b.y)),
            Entity::Circle(c) => self.sketch.add_circle((c.center.x, c.center.y), c.radius),
            Entity::Arc { arc, .. } => {
                self.sketch
                    .add_arc((arc.center.x, arc.center.y), arc.radius, arc.start, arc.end)
            }
            Entity::Point(p) => self.sketch.add_point_geom(p.x, p.y),
            _ => return None,
        };
        self.geoms.push(h);
        self.geom_of.insert(h, g);
        let pts: Vec<PointId> = match self.sketch.geom(g)? {
            mcad_constraint::Geom::Point(p) => vec![p],
            mcad_constraint::Geom::Line { a, b } => vec![a, b],
            mcad_constraint::Geom::Circle { center, .. } => vec![center],
            mcad_constraint::Geom::Arc { center, start, end } => vec![center, start, end],
        };
        for (i, p) in pts.into_iter().enumerate() {
            // Points are numbered in the order they were made, so this keeps `points` aligned.
            while self.points.len() <= p.0 {
                self.points.push((h, i));
            }
            if let Some(slot) = self.points.get_mut(p.0) {
                *slot = (h, i);
            }
            self.point_of.insert((h, i), p);
        }
        Some(g)
    }

    /// The sketch item a reference names, bringing the entity in if need be.
    pub fn item(&mut self, db: &Database, r: Ref) -> Option<Item> {
        let g = self.include(db, r.handle)?;
        match r.grip {
            None => Some(Item::Geom(g)),
            Some(i) => self.point_of.get(&(r.handle, i)).map(|p| Item::Point(*p)),
        }
    }

    /// The reference for a sketch item.
    #[must_use]
    pub fn reference(&self, it: Item) -> Option<Ref> {
        match it {
            Item::Geom(g) => self.geoms.get(g.0).map(|h| Ref {
                handle: *h,
                grip: None,
            }),
            Item::Point(p) => self.points.get(p.0).map(|(h, i)| Ref {
                handle: *h,
                grip: Some(*i),
            }),
        }
    }

    /// The entity behind a curve.
    #[must_use]
    pub fn entity_of(&self, g: GeomId) -> Option<Handle> {
        self.geoms.get(g.0).copied()
    }

    /// Adds a constraint (validated), as a new record.
    ///
    /// # Errors
    /// The model's refusal, as text.
    pub fn add(&mut self, c: Constraint) -> Result<usize, String> {
        let i = self.sketch.add_constraint(c).map_err(|e| e.to_string())?;
        self.records.push(None);
        Ok(i)
    }

    /// Removes the constraint at `index`, and its record.
    pub fn remove(&mut self, index: usize) -> bool {
        if self.sketch.remove_constraint(index).is_none() {
            return false;
        }
        if let Some(Some(h)) = (index < self.records.len()).then(|| self.records.remove(index)) {
            self.deleted.push(h);
        }
        true
    }

    /// Removes every constraint that touches an item. Returns how many.
    pub fn remove_on(&mut self, item: Item) -> usize {
        let mut n = 0;
        for k in (0..self.sketch.constraints().len()).rev() {
            if self.sketch.constraint_touches(k, item) && self.remove(k) {
                n += 1;
            }
        }
        n
    }

    /// Sets a user parameter, adding it when the name is new.
    pub fn set_param(&mut self, name: &str, expr: &str) {
        if let Some(i) = self
            .sketch
            .params
            .iter()
            .position(|(n, _)| n.eq_ignore_ascii_case(name))
        {
            if let Some(slot) = self.sketch.params.get_mut(i) {
                slot.1 = expr.to_string();
            }
        } else {
            self.sketch
                .params
                .push((name.to_string(), expr.to_string()));
            self.param_records.push(None);
        }
    }

    /// Removes a user parameter. Returns false when there is none by that name.
    pub fn remove_param(&mut self, name: &str) -> bool {
        let Some(i) = self
            .sketch
            .params
            .iter()
            .position(|(n, _)| n.eq_ignore_ascii_case(name))
        else {
            return false;
        };
        self.sketch.params.remove(i);
        if let Some(Some(h)) = (i < self.param_records.len()).then(|| self.param_records.remove(i))
        {
            self.deleted.push(h);
        }
        true
    }
}

/// Reads the constraints and parameters of the drawing into a model, with the entities they
/// name. `extra` entities are brought in too, for a constraint about to be added.
#[must_use]
pub fn load(db: &Database, extra: &[Handle]) -> Model {
    let mut m = Model::empty();
    let mut params = Vec::new();
    let mut cons = Vec::new();
    for rec in db.objects() {
        if let ObjectKind::Xrecord(raw) = &rec.kind {
            if let Some(st) = decode(raw) {
                cons.push((rec.handle, st));
            } else if let Some(p) = decode_param(raw) {
                params.push((rec.handle, p));
            }
        }
    }
    for (h, (name, expr)) in params {
        m.sketch.params.push((name, expr));
        m.param_records.push(Some(h));
    }
    for h in extra {
        m.include(db, *h);
    }
    for (h, st) in cons {
        let items: Option<Vec<Item>> = st.refs.iter().map(|r| m.item(db, *r)).collect();
        let Some(items) = items else { continue };
        let Some(c) = build(&st, &items) else {
            continue;
        };
        if m.sketch.add_constraint(c).is_ok() {
            m.records.push(Some(h));
        }
    }
    m.initial = m.sketch.clone();
    m
}

/// True when the drawing holds any constraint or parameter record.
#[must_use]
pub fn has_records(db: &Database) -> bool {
    db.objects().any(|r| {
        matches!(&r.kind, ObjectKind::Xrecord(raw) if marked(raw, MARKER) || marked(raw, PARAM_MARKER))
    })
}

fn moved(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() > 1e-9 || (a.1 - b.1).abs() > 1e-9
}

/// The new geometry of an entity from the solved sketch, when it moved.
fn solved_entity(
    m: &Model,
    g: GeomId,
    old: &Entity,
    deg: &mut Option<(f64, f64)>,
) -> Option<Entity> {
    use mcad_constraint::Geom;
    let (now, was) = (&m.sketch, &m.initial);
    let pt = |s: &Sketch, p: PointId| s.point(p);
    match (now.geom(g)?, old) {
        (Geom::Line { a, b }, Entity::Line(_)) => {
            let (na, nb) = (pt(now, a)?, pt(now, b)?);
            if !moved(na, pt(was, a)?) && !moved(nb, pt(was, b)?) {
                return None;
            }
            Some(Entity::Line(LineSeg {
                a: Point2::new(na.0, na.1),
                b: Point2::new(nb.0, nb.1),
            }))
        }
        (Geom::Circle { center, .. }, Entity::Circle(_)) => {
            let (nc, nr) = (pt(now, center)?, now.radius(g)?);
            if !moved(nc, pt(was, center)?) && (nr - was.radius(g)?).abs() <= 1e-9 {
                return None;
            }
            Some(Entity::Circle(Circle2 {
                center: Point2::new(nc.0, nc.1),
                radius: nr,
            }))
        }
        (Geom::Arc { center, start, end }, Entity::Arc { .. }) => {
            let (nc, ns, ne) = (pt(now, center)?, pt(now, start)?, pt(now, end)?);
            if !moved(nc, pt(was, center)?)
                && !moved(ns, pt(was, start)?)
                && !moved(ne, pt(was, end)?)
            {
                return None;
            }
            let radius = (ns.0 - nc.0).hypot(ns.1 - nc.1);
            let a0 = (ns.1 - nc.1).atan2(ns.0 - nc.0);
            let mut a1 = (ne.1 - nc.1).atan2(ne.0 - nc.0);
            while a1 <= a0 {
                a1 += std::f64::consts::TAU;
            }
            *deg = Some((
                a0.to_degrees().rem_euclid(360.0),
                a1.to_degrees().rem_euclid(360.0),
            ));
            Some(Entity::Arc {
                arc: Arc2 {
                    center: Point2::new(nc.0, nc.1),
                    radius,
                    start: a0,
                    end: a1,
                },
                start_deg: 0.0,
                end_deg: 0.0,
            })
        }
        (Geom::Point(p), Entity::Point(_)) => {
            let np = pt(now, p)?;
            if !moved(np, pt(was, p)?) {
                return None;
            }
            Some(Entity::Point(Point2::new(np.0, np.1)))
        }
        _ => None,
    }
}

/// Writes the model's geometry and records to the drawing as one undo step. Returns true when
/// anything changed. The caller notes the change with `Document::record_db_change` (or, when
/// it is already inside that call, does not).
///
/// # Errors
/// The database's refusal, as text. Nothing is written then.
pub fn commit(doc: &mut Document, m: &Model) -> Result<bool, String> {
    let mut txn = Transaction::new();
    let result = write(doc, m, &mut txn);
    match result {
        Ok(()) => {
            let changed = txn_has_changes(&txn);
            txn.commit(&mut doc.history);
            Ok(changed)
        }
        Err(e) => {
            txn.abort(&mut doc.db);
            Err(e)
        }
    }
}

fn txn_has_changes(txn: &Transaction) -> bool {
    txn.change_count() > 0
}

fn write(doc: &mut Document, m: &Model, txn: &mut Transaction) -> Result<(), String> {
    let e = |x: mcad_db::DbError| x.to_string();
    // Geometry.
    for (i, h) in m.geoms.iter().enumerate() {
        let g = GeomId(i);
        let Some(rec) = doc.db.get(*h) else { continue };
        let ObjectKind::Entity {
            geometry,
            layer,
            extra,
        } = &rec.kind
        else {
            continue;
        };
        let mut deg = None;
        let Some(mut new) = solved_entity(m, g, geometry, &mut deg) else {
            continue;
        };
        if let (
            Entity::Arc {
                start_deg, end_deg, ..
            },
            Some((s, en)),
        ) = (&mut new, deg)
        {
            *start_deg = s;
            *end_deg = en;
        }
        let kind = ObjectKind::Entity {
            geometry: new,
            layer: layer.clone(),
            extra: extra.clone(),
        };
        txn.modify(&mut doc.db, *h, kind).map_err(e)?;
    }
    // Records for constraints.
    for (i, c) in m.sketch.constraints().iter().enumerate() {
        let (kind, nums) = kind_of(c);
        let refs: Option<Vec<Ref>> = c.items().into_iter().map(|it| m.reference(it)).collect();
        let Some(refs) = refs else { continue };
        let (name, expr) = c.dim().map_or((String::new(), String::new()), |d| {
            (d.name.clone(), d.expr.clone().unwrap_or_default())
        });
        let raw = encode(&Stored {
            kind: kind.to_string(),
            refs,
            name,
            expr,
            nums,
        });
        match m.records.get(i).copied().flatten() {
            Some(h) => {
                let same = matches!(doc.db.get(h).map(|r| &r.kind), Some(ObjectKind::Xrecord(old)) if *old == raw);
                if !same {
                    txn.modify(&mut doc.db, h, ObjectKind::Xrecord(raw))
                        .map_err(e)?;
                }
            }
            None => {
                txn.add(&mut doc.db, ObjectKind::Xrecord(raw), None)
                    .map_err(e)?;
            }
        }
    }
    // Records for parameters.
    for (i, (name, expr)) in m.sketch.params.iter().enumerate() {
        let raw = encode_param(name, expr);
        match m.param_records.get(i).copied().flatten() {
            Some(h) => {
                let same = matches!(doc.db.get(h).map(|r| &r.kind), Some(ObjectKind::Xrecord(old)) if *old == raw);
                if !same {
                    txn.modify(&mut doc.db, h, ObjectKind::Xrecord(raw))
                        .map_err(e)?;
                }
            }
            None => {
                txn.add(&mut doc.db, ObjectKind::Xrecord(raw), None)
                    .map_err(e)?;
            }
        }
    }
    for h in &m.deleted {
        if doc.db.get(*h).is_some() {
            txn.erase(&mut doc.db, *h).map_err(e)?;
        }
    }
    Ok(())
}

/// Solves the constraints of the drawing again and writes the result, joined to the change that
/// called for it. Does nothing when the drawing has no constraints, or when they cannot all
/// hold (the geometry is then left as the user made it).
pub fn refresh(doc: &mut Document) -> bool {
    if !has_records(&doc.db) {
        return false;
    }
    let mut m = load(&doc.db, &[]);
    if m.sketch.constraints().is_empty() {
        return false;
    }
    if m.sketch.solve().is_err() {
        return false;
    }
    commit(doc, &m).unwrap_or(false)
}

// ---- what to show on the canvas ----------------------------------------------------------------

/// One small tag of a constraint bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Badge {
    /// Short text drawn in the tag.
    pub text: String,
    /// A longer description, for a hover.
    pub tip: String,
}

/// A constraint bar: the geometric constraints on one object or point, shown together.
#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    /// Where the bar is anchored, in drawing units.
    pub at: Point2,
    /// The tags, in the order the constraints were made.
    pub badges: Vec<Badge>,
}

/// A dimensional constraint, drawn as a label between the things it measures.
#[derive(Debug, Clone, PartialEq)]
pub struct DimLabel {
    /// Start of the measured span.
    pub from: Point2,
    /// End of the measured span.
    pub to: Point2,
    /// The label, such as `d1 = 25` or `d2 = w * 2 = 40`.
    pub text: String,
}

/// What the canvas shows for the constraints of a drawing.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Overlay {
    /// Constraint bars.
    pub bars: Vec<Bar>,
    /// Dimension labels.
    pub dims: Vec<DimLabel>,
}

fn badge_of(c: &Constraint) -> (&'static str, &'static str) {
    use Constraint as C;
    match c {
        C::Coincident(..) => ("C", "Coincident"),
        C::PointOnCurve(..) => ("C", "Coincident (point on object)"),
        C::Collinear(..) => ("Co", "Collinear"),
        C::Parallel(..) => ("//", "Parallel"),
        C::Perpendicular(..) => ("|_", "Perpendicular"),
        C::Horizontal(_) | C::HorizontalPoints(..) => ("H", "Horizontal"),
        C::Vertical(_) | C::VerticalPoints(..) => ("V", "Vertical"),
        C::Equal(..) => ("=", "Equal"),
        C::Fixed { .. } | C::FixedRadius { .. } => ("Fx", "Fixed"),
        C::Concentric(..) => ("Cn", "Concentric"),
        C::Tangent { .. } => ("T", "Tangent"),
        C::Symmetric(..) => ("Sy", "Symmetric"),
        C::Smooth { .. } => ("Sm", "Smooth"),
        _ => ("", ""),
    }
}

fn anchor_of(m: &Model, it: Item) -> Option<Point2> {
    use mcad_constraint::Geom;
    let at = |x: (f64, f64)| Point2::new(x.0, x.1);
    match it {
        Item::Point(p) => m.sketch.point(p).map(at),
        Item::Geom(g) => match m.sketch.geom(g)? {
            Geom::Point(p) => m.sketch.point(p).map(at),
            Geom::Line { a, b } => {
                let (p, q) = (m.sketch.point(a)?, m.sketch.point(b)?);
                Some(Point2::new((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0))
            }
            Geom::Circle { center, .. } => {
                let (c, r) = (m.sketch.point(center)?, m.sketch.radius(g)?);
                let k = std::f64::consts::FRAC_1_SQRT_2;
                Some(Point2::new(c.0 + r * k, c.1 + r * k))
            }
            Geom::Arc { center, start, end } => {
                let c = m.sketch.point(center)?;
                let (s, e) = (m.sketch.point(start)?, m.sketch.point(end)?);
                let r = m.sketch.radius(g)?;
                let a0 = (s.1 - c.1).atan2(s.0 - c.0);
                let mut a1 = (e.1 - c.1).atan2(e.0 - c.0);
                while a1 <= a0 {
                    a1 += std::f64::consts::TAU;
                }
                let mid = (a0 + a1) / 2.0;
                Some(Point2::new(c.0 + r * mid.cos(), c.1 + r * mid.sin()))
            }
        },
    }
}

/// The constraint bars and dimension labels for a drawing.
#[must_use]
pub fn overlay(db: &Database) -> Overlay {
    let mut out = Overlay::default();
    if !has_records(db) {
        return out;
    }
    let m = load(db, &[]);
    let values = m.sketch.parameter_values().unwrap_or_default();
    let value_of = |n: &str| {
        values
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(n))
            .map(|(_, v)| *v)
    };
    // Bars are grouped by where they anchor, so several constraints on one line share a bar.
    let mut groups: Vec<(Point2, Vec<Badge>)> = Vec::new();
    for c in m.sketch.constraints() {
        if let Some(d) = c.dim() {
            let items = c.items();
            let pts: Vec<Point2> = items.iter().filter_map(|it| anchor_of(&m, *it)).collect();
            let (from, to) = match (c, pts.as_slice()) {
                (Constraint::Radius(g, _) | Constraint::Diameter(g, _), _) => {
                    let ctr = m.sketch.center(*g).map(|x| Point2::new(x.0, x.1));
                    (ctr, pts.first().copied())
                }
                (_, [a, b, ..]) => (Some(*a), Some(*b)),
                (_, [a]) => (Some(*a), Some(*a)),
                _ => (None, None),
            };
            let (Some(from), Some(to)) = (from, to) else {
                continue;
            };
            let v = value_of(&d.name).unwrap_or(d.value);
            let prefix = match c {
                Constraint::Radius(..) => "R",
                Constraint::Diameter(..) => "D",
                _ => "",
            };
            let text = match &d.expr {
                Some(e) => format!("{} = {e} = {prefix}{v:.4}", d.name),
                None => format!("{} = {prefix}{v:.4}", d.name),
            };
            out.dims.push(DimLabel { from, to, text });
            continue;
        }
        let (text, tip) = badge_of(c);
        let Some(first) = c.items().first().copied() else {
            continue;
        };
        let Some(at) = anchor_of(&m, first) else {
            continue;
        };
        let badge = Badge {
            text: text.to_string(),
            tip: tip.to_string(),
        };
        match groups
            .iter_mut()
            .find(|(p, _)| (p.x - at.x).abs() < 1e-9 && (p.y - at.y).abs() < 1e-9)
        {
            Some((_, list)) => list.push(badge),
            None => groups.push((at, vec![badge])),
        }
    }
    out.bars = groups
        .into_iter()
        .map(|(at, badges)| Bar { at, badges })
        .collect();
    out
}
