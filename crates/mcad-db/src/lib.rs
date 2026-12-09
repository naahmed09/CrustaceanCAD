//! mcad-db: the document database. Every object has a handle, an owner, reactors and optional
//! extension dictionaries and xdata. Every change goes through an undoable transaction
//! (ADR-0001). The audit checks structural invariants and reports, never panics.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use mcad_geom::{Arc2, Circle2, LineSeg, Point2};

pub mod annot;
pub use annot::{AnnotShape, Annotation};
pub use blocks::{BlockItem, InsertSpec};
pub use dimstyle::{DimRecord, DimStyle};
use std::collections::BTreeMap;
use std::fmt;

/// Crate identifier, used by smoke tests and diagnostics.
pub const CRATE_NAME: &str = "mcad-db";

/// A persistent object identifier (DXF group codes 5, 105, 330–369 use these).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Handle(pub u64);

impl fmt::Display for Handle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:X}", self.0)
    }
}

/// The symbol tables defined by DXF.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TableKind {
    /// Layers.
    Layer,
    /// Linetypes.
    LineType,
    /// Text styles.
    Style,
    /// Dimension styles.
    DimStyle,
    /// Block records.
    BlockRecord,
    /// Application IDs.
    AppId,
}

/// Height used for text that does not give one.
pub const DEFAULT_TEXT_HEIGHT: f64 = 2.5;

/// A solid held as a closed triangle mesh (3D.6): `name` says how it was made (BOX, CYLINDER,
/// and so on), `triangles` are counter-clockwise seen from outside. The mesh is shared, so
/// cloning an entity does not copy it.
#[derive(Debug, Clone, PartialEq)]
pub struct SolidMesh {
    /// What made the solid.
    pub name: String,
    /// The triangles.
    pub triangles: std::sync::Arc<Vec<[[f64; 3]; 3]>>,
    /// Extra lines a wireframe shows on a smooth surface (a cylinder's sides, a sphere's
    /// meridians). Creases and rims come from the triangles and are not listed here.
    pub lines: std::sync::Arc<Vec<[[f64; 3]; 2]>>,
}

impl SolidMesh {
    /// A solid from its triangles.
    #[must_use]
    pub fn new(name: &str, triangles: Vec<[[f64; 3]; 3]>) -> Self {
        Self {
            name: name.to_string(),
            triangles: std::sync::Arc::new(triangles),
            lines: std::sync::Arc::new(Vec::new()),
        }
    }

    /// The same solid with surface lines for the wireframe.
    #[must_use]
    pub fn with_lines(mut self, lines: Vec<[[f64; 3]; 2]>) -> Self {
        self.lines = std::sync::Arc::new(lines);
        self
    }

    /// The box around the mesh as (min, max), or `None` when it has no triangles.
    #[must_use]
    pub fn bounds(&self) -> Option<([f64; 3], [f64; 3])> {
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for p in self.triangles.iter().flatten() {
            for i in 0..3 {
                min[i] = min[i].min(p[i]);
                max[i] = max[i].max(p[i]);
            }
        }
        (min[0] <= max[0]).then_some((min, max))
    }

    /// The enclosed volume (positive for a mesh wound outwards).
    #[must_use]
    pub fn volume(&self) -> f64 {
        self.triangles
            .iter()
            .map(|t| {
                let (a, b, c) = (t[0], t[1], t[2]);
                (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                    + a[2] * (b[0] * c[1] - b[1] * c[0]))
                    / 6.0
            })
            .sum()
    }

    /// The mesh with every point passed through `f`. A map that turns the solid inside out
    /// (a mirror) is the caller's to flag with `flip`, which reverses each triangle.
    #[must_use]
    pub fn map_points(&self, flip: bool, f: impl Fn([f64; 3]) -> [f64; 3]) -> Self {
        let triangles = self
            .triangles
            .iter()
            .map(|t| {
                if flip {
                    [f(t[0]), f(t[2]), f(t[1])]
                } else {
                    [f(t[0]), f(t[1]), f(t[2])]
                }
            })
            .collect();
        let lines = self.lines.iter().map(|l| [f(l[0]), f(l[1])]).collect();
        Self {
            name: self.name.clone(),
            triangles: std::sync::Arc::new(triangles),
            lines: std::sync::Arc::new(lines),
        }
    }
}

/// Typed entity data. Only the geometry the early phases need; other entity types arrive with
/// their readers, and unknown ones are kept as [`ObjectKind::Unknown`].
#[derive(Debug, Clone, PartialEq)]
pub enum Entity {
    /// LINE.
    Line(LineSeg),
    /// CIRCLE.
    Circle(Circle2),
    /// ARC. `arc` is the geometry in radians; the DXF angles in degrees are kept as read so
    /// a write reproduces them exactly (degrees to radians and back is not exact).
    Arc {
        /// Geometry, counter-clockwise from start to end.
        arc: Arc2,
        /// Start angle as stored in the file, in degrees.
        start_deg: f64,
        /// End angle as stored in the file, in degrees.
        end_deg: f64,
    },
    /// TEXT: position, string, height and rotation.
    Text {
        /// Insertion point (DXF group codes 10 and 20).
        at: Point2,
        /// Text contents (group code 1).
        value: String,
        /// Text height in drawing units (group code 40). Always positive.
        height: f64,
        /// Rotation in degrees, counter-clockwise (group code 50).
        rotation_deg: f64,
    },
    /// LWPOLYLINE: vertices with bulges, and whether it is closed.
    Polyline(mcad_geom::Polyline2),
    /// ELLIPSE (a full ellipse, or an arc of one, by its parameter range).
    Ellipse(mcad_geom::Ellipse2),
    /// SPLINE: a NURBS curve, as stored in the file.
    Spline(mcad_geom::NurbsCurve),
    /// POINT.
    Point(Point2),
    /// RAY: starts at `origin` and runs in `direction` without end.
    Ray {
        /// Start point.
        origin: Point2,
        /// Direction (not normalised).
        direction: mcad_geom::Vector2,
    },
    /// LINE with a Z coordinate on either end (DXF group codes 10/20/30 and 11/21/31).
    /// A LINE whose two Z values are both zero stays [`Entity::Line`].
    Line3 {
        /// Start point.
        a: mcad_geom::Point3,
        /// End point.
        b: mcad_geom::Point3,
    },
    /// A 3D solid held as a triangle mesh. Written to DXF as 3DFACE entities.
    Solid3(SolidMesh),
    /// POINT with a Z coordinate (group codes 10/20/30). A POINT at Z = 0 stays [`Entity::Point`].
    Point3(mcad_geom::Point3),
    /// XLINE: a construction line through `origin` in both directions.
    Xline {
        /// A point on the line.
        origin: Point2,
        /// Direction (not normalised).
        direction: mcad_geom::Vector2,
    },
}

/// One group-code value kept verbatim for objects we do not understand.
#[derive(Debug, Clone, PartialEq)]
pub enum RawValue {
    /// String value (group codes 0–9).
    Str(String),
    /// Integer value (group codes 60–99 and similar).
    Int(i64),
    /// Floating-point value (group codes 10–59).
    Real(f64),
}

/// Extended data value keyed by application name.
#[derive(Debug, Clone, PartialEq)]
pub enum XValue {
    /// String.
    Str(String),
    /// Real.
    Real(f64),
    /// Integer.
    Int(i64),
}

/// The kind of an object.
#[derive(Debug, Clone, PartialEq)]
pub enum ObjectKind {
    /// A drawing entity: its geometry, its layer, and any group codes not modelled above
    /// (kept so a writer can reproduce them).
    Entity {
        /// The modelled geometry.
        geometry: Entity,
        /// Layer name (group code 8).
        layer: String,
        /// Group codes the model does not interpret, in file order.
        extra: Vec<(i32, RawValue)>,
    },
    /// A symbol table record with a name and colour index (layers) or other data.
    TableRecord {
        /// Which table this record belongs to.
        table: TableKind,
        /// The record name, as the user sees it.
        name: String,
        /// Layer colour index, or 0 for other tables.
        color: i16,
    },
    /// A dictionary mapping names to object handles.
    Dictionary(BTreeMap<String, Handle>),
    /// An XRECORD holding raw group data, with the codes as read.
    Xrecord(Vec<(i32, RawValue)>),
    /// A block definition (BLOCK). Registered in the block record table under its name.
    /// Its drawn entities are not stored here; each insert of it owns its own.
    Block {
        /// The block name, upper-cased.
        name: String,
        /// The items the block draws, in order.
        items: Vec<BlockItem>,
    },
    /// A placed block reference (INSERT). Its drawn entities are objects owned by it, and are
    /// regenerated from the definition when the insert changes (ADR-0016).
    Insert {
        /// The insert's parameters.
        spec: InsertSpec,
        /// Layer of the insert (group code 8).
        layer: String,
    },
    /// A dimension style (DIMSTYLE). Registered in the dimension style table under its name.
    DimStyle(DimStyle),
    /// A hatch, multiline text, table, multileader or angular dimension. Its drawn entities are
    /// objects owned by it.
    Annotation(Annotation),
    /// A linear-family dimension that keeps the points it measures (ADR-0017). Its drawn
    /// entities are objects owned by it.
    Dimension(DimRecord),
    /// An object whose class we do not understand: kept so it can be written back unchanged.
    Unknown {
        /// The DXF class name.
        class: String,
        /// The group codes and values as read, in file order.
        raw: Vec<(i32, RawValue)>,
    },
}

/// The grip points of an entity, in a fixed order. A dimension can be anchored to one of them
/// (ADR-0018). A spline has none.
#[must_use]
pub fn grip_points(e: &Entity) -> Vec<Point2> {
    match e {
        Entity::Line(l) => vec![l.a, l.b],
        Entity::Circle(c) => vec![c.center],
        Entity::Arc { arc, .. } => {
            let at = |a: f64| {
                Point2::new(
                    arc.center.x + arc.radius * a.cos(),
                    arc.center.y + arc.radius * a.sin(),
                )
            };
            vec![arc.center, at(arc.start), at(arc.end)]
        }
        Entity::Text { at, .. } => vec![*at],
        Entity::Polyline(p) => p.vertices.iter().map(|v| v.point).collect(),
        Entity::Ellipse(el) => vec![el.center],
        Entity::Spline(_) => Vec::new(),
        Entity::Point(p) => vec![*p],
        // 3D entities grip at their plan-view (X, Y) position.
        Entity::Line3 { a, b } => vec![Point2::new(a.x, a.y), Point2::new(b.x, b.y)],
        Entity::Point3(p) => vec![Point2::new(p.x, p.y)],
        // A solid grips at the plan-view centre of its box.
        Entity::Solid3(s) => s.bounds().map_or_else(Vec::new, |(lo, hi)| {
            vec![Point2::new((lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0)]
        }),
        Entity::Ray { origin, .. } | Entity::Xline { origin, .. } => vec![*origin],
    }
}

/// The symbol table and name an object is registered under, if any.
fn registered_name(kind: &ObjectKind) -> Option<(TableKind, String)> {
    match kind {
        ObjectKind::TableRecord { table, name, .. } => Some((*table, name.clone())),
        ObjectKind::Block { name, .. } => Some((TableKind::BlockRecord, name.clone())),
        ObjectKind::DimStyle(style) => Some((TableKind::DimStyle, style.name.clone())),
        _ => None,
    }
}

/// One object and its relationships.
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectRecord {
    /// This object's handle.
    pub handle: Handle,
    /// Owner handle (block record, dictionary, or owner of the object).
    pub owner: Option<Handle>,
    /// What the object is.
    pub kind: ObjectKind,
    /// Objects that observe this one (reactors, group code 102 in DXF).
    pub reactors: Vec<Handle>,
    /// Extension dictionary handle, if any.
    pub ext_dict: Option<Handle>,
    /// Extended data, keyed by application name.
    pub xdata: BTreeMap<String, Vec<XValue>>,
}

/// One header variable, in file order.
#[derive(Debug, Clone, PartialEq)]
pub struct HeaderVar {
    /// The variable name, such as `$INSUNITS`.
    pub name: String,
    /// Its value.
    pub value: RawValue,
}

/// Problems found by [`Database::audit`]. An empty report means the structure is sound.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct AuditReport {
    /// Pairs `(object, missing target)` where a reference points to no object.
    pub dangling: Vec<(Handle, Handle)>,
    /// Handles that appear on more than one object.
    pub duplicates: Vec<Handle>,
    /// Owner chains that loop back on themselves.
    pub owner_cycles: Vec<Handle>,
}

impl AuditReport {
    /// True when no problem was found.
    pub fn is_clean(&self) -> bool {
        self.dangling.is_empty() && self.duplicates.is_empty() && self.owner_cycles.is_empty()
    }
}

/// The in-memory document.
#[derive(Debug, Clone, Default)]
pub struct Database {
    objects: BTreeMap<Handle, ObjectRecord>,
    next_handle: u64,
    tables: BTreeMap<TableKind, BTreeMap<String, Handle>>,
    header: Vec<HeaderVar>,
}

/// Two databases are equal when they hold the same objects, names and header. The handle
/// allocator position is not part of the document's content, so it is ignored.
impl PartialEq for Database {
    fn eq(&self, other: &Self) -> bool {
        self.objects == other.objects && self.tables == other.tables && self.header == other.header
    }
}

impl Database {
    /// An empty database. Handles start at 1, as in DXF files.
    pub fn new() -> Self {
        Self {
            next_handle: 1,
            ..Self::default()
        }
    }

    /// Sets the next handle to assign (for files with a `$HANDSEED`). Never goes backwards.
    pub fn set_handle_seed(&mut self, seed: u64) {
        self.next_handle = self.next_handle.max(seed);
    }

    /// Number of live objects.
    pub fn len(&self) -> usize {
        self.objects.len()
    }

    /// True when there are no objects.
    pub fn is_empty(&self) -> bool {
        self.objects.is_empty()
    }

    /// Looks an object up by handle.
    pub fn get(&self, h: Handle) -> Option<&ObjectRecord> {
        self.objects.get(&h)
    }

    /// All live objects in creation order.
    pub fn objects(&self) -> impl Iterator<Item = &ObjectRecord> {
        self.objects.values()
    }

    /// Inserts an object with a freshly assigned handle and registers it in its table if it is
    /// a table record. Returns the new handle.
    pub fn insert(&mut self, kind: ObjectKind, owner: Option<Handle>) -> Result<Handle, DbError> {
        let handle = Handle(self.next_handle);
        self.next_handle += 1;
        self.insert_with_handle(handle, kind, owner)?;
        Ok(handle)
    }

    /// Inserts an object at a known handle (used by readers). Fails if the handle is taken.
    pub fn insert_with_handle(
        &mut self,
        handle: Handle,
        kind: ObjectKind,
        owner: Option<Handle>,
    ) -> Result<(), DbError> {
        if self.objects.contains_key(&handle) {
            return Err(DbError::DuplicateHandle(handle));
        }
        if let Some((table, name)) = registered_name(&kind) {
            let key = name.to_lowercase();
            let names = self.tables.entry(table).or_default();
            if names.contains_key(&key) {
                return Err(DbError::DuplicateName(name));
            }
            names.insert(key, handle);
        }
        self.next_handle = self.next_handle.max(handle.0 + 1);
        let record = ObjectRecord {
            handle,
            owner,
            kind,
            reactors: Vec::new(),
            ext_dict: None,
            xdata: BTreeMap::new(),
        };
        self.objects.insert(handle, record);
        Ok(())
    }

    /// Removes an object. Table names are unregistered so the name can be reused.
    pub fn erase(&mut self, h: Handle) -> Result<ObjectRecord, DbError> {
        let record = self.objects.remove(&h).ok_or(DbError::NoSuchObject(h))?;
        if let Some((table, name)) = registered_name(&record.kind) {
            if let Some(names) = self.tables.get_mut(&table) {
                names.remove(&name.to_lowercase());
            }
        }
        Ok(record)
    }

    /// Replaces an object's kind in place (used for edits; transactions record the old one).
    pub fn replace_kind(&mut self, h: Handle, kind: ObjectKind) -> Result<ObjectKind, DbError> {
        let record = self.objects.get_mut(&h).ok_or(DbError::NoSuchObject(h))?;
        let old_name = registered_name(&record.kind);
        let new_name = registered_name(&kind);
        let old = std::mem::replace(&mut record.kind, kind);
        // A renamed table record is found under its new name from now on.
        if old_name != new_name {
            if let Some((table, name)) = old_name {
                if let Some(names) = self.tables.get_mut(&table) {
                    names.remove(&name.to_lowercase());
                }
            }
            if let Some((table, name)) = new_name {
                self.tables
                    .entry(table)
                    .or_default()
                    .insert(name.to_lowercase(), h);
            }
        }
        Ok(old)
    }

    /// Looks up a named record in a symbol table, case-insensitively.
    pub fn table_lookup(&self, table: TableKind, name: &str) -> Option<Handle> {
        self.tables.get(&table)?.get(&name.to_lowercase()).copied()
    }

    /// Sets (or replaces) a header variable.
    pub fn set_header(&mut self, name: &str, value: RawValue) {
        match self.header.iter_mut().find(|v| v.name == name) {
            Some(v) => v.value = value,
            None => self.header.push(HeaderVar {
                name: name.to_string(),
                value,
            }),
        }
    }

    /// Header variables in the order they were set.
    pub fn header(&self) -> &[HeaderVar] {
        &self.header
    }

    /// Checks structural invariants: every reference resolves, handles are unique, and owner
    /// chains terminate. Returns a report; never panics.
    pub fn audit(&self) -> AuditReport {
        // Keys of a map are unique by construction; check that each record's own handle
        // matches the key it is stored under, which is what a corrupted map would break.
        let mut report = AuditReport {
            duplicates: self
                .objects
                .iter()
                .filter(|(k, rec)| **k != rec.handle)
                .map(|(k, _)| *k)
                .collect(),
            ..AuditReport::default()
        };
        for rec in self.objects() {
            let refs = references(rec);
            for target in refs {
                if !self.objects.contains_key(&target) {
                    report.dangling.push((rec.handle, target));
                }
            }
            // Walk the owner chain; a chain longer than the object count must loop.
            let mut cur = rec.owner;
            let mut steps = 0usize;
            while let Some(h) = cur {
                steps += 1;
                if steps > self.objects.len() + 1 {
                    report.owner_cycles.push(rec.handle);
                    break;
                }
                cur = self.get(h).and_then(|o| o.owner);
            }
        }
        report
    }
}

/// Handles referenced by an object (owner, reactors, extension dictionary, dictionary values).
fn references(rec: &ObjectRecord) -> Vec<Handle> {
    let mut out: Vec<Handle> = Vec::new();
    out.extend(rec.owner);
    out.extend(rec.reactors.iter().copied());
    out.extend(rec.ext_dict);
    if let ObjectKind::Dictionary(map) = &rec.kind {
        out.extend(map.values().copied());
    }
    out
}

/// Errors from database operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DbError {
    /// The handle is already used by another object.
    DuplicateHandle(Handle),
    /// The table already has a record with this name.
    DuplicateName(String),
    /// No live object has this handle.
    NoSuchObject(Handle),
}

impl fmt::Display for DbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DbError::DuplicateHandle(h) => write!(f, "handle {h} already in use"),
            DbError::DuplicateName(n) => write!(f, "name '{n}' already exists in its table"),
            DbError::NoSuchObject(h) => write!(f, "no object with handle {h}"),
        }
    }
}

impl std::error::Error for DbError {}

pub mod blocks;
pub mod diff;
pub mod dimstyle;
pub mod plane;
pub mod sync;
pub mod txn;
pub mod xref;
pub mod xrefmgr;

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn layer(name: &str) -> ObjectKind {
        ObjectKind::TableRecord {
            table: TableKind::Layer,
            name: name.into(),
            color: 7,
        }
    }

    #[test]
    fn insert_and_lookup_by_handle_and_name() {
        let mut db = Database::new();
        let h = db.insert(layer("Walls"), None).expect("insert");
        assert_eq!(db.table_lookup(TableKind::Layer, "walls"), Some(h));
        assert!(db.get(h).is_some());
        assert_eq!(db.len(), 1);
    }

    #[test]
    fn renaming_a_record_moves_its_name_in_the_table() {
        let mut db = Database::new();
        let h = db.insert(layer("Old"), None).expect("insert");
        db.replace_kind(h, layer("New")).expect("replace");
        assert_eq!(db.table_lookup(TableKind::Layer, "new"), Some(h));
        assert!(db.table_lookup(TableKind::Layer, "old").is_none());
    }

    #[test]
    fn duplicate_names_are_rejected_case_insensitively() {
        let mut db = Database::new();
        db.insert(layer("A"), None).expect("first");
        assert_eq!(
            db.insert(layer("a"), None),
            Err(DbError::DuplicateName("a".into()))
        );
    }

    #[test]
    fn erase_frees_the_name() {
        let mut db = Database::new();
        let h = db.insert(layer("Temp"), None).expect("insert");
        db.erase(h).expect("erase");
        assert!(db.table_lookup(TableKind::Layer, "temp").is_none());
        assert!(db.insert(layer("Temp"), None).is_ok());
    }

    #[test]
    fn audit_finds_dangling_owner() {
        let mut db = Database::new();
        db.insert(ObjectKind::Xrecord(vec![]), Some(Handle(999)))
            .expect("insert");
        let report = db.audit();
        assert_eq!(report.dangling.len(), 1);
        assert!(!report.is_clean());
    }

    #[test]
    fn audit_is_clean_for_a_sound_document() {
        let mut db = Database::new();
        let owner = db
            .insert(ObjectKind::Dictionary(BTreeMap::new()), None)
            .expect("dict");
        db.insert(ObjectKind::Xrecord(vec![]), Some(owner))
            .expect("child");
        assert!(db.audit().is_clean());
    }

    #[test]
    fn audit_reports_a_loop_instead_of_hanging() {
        let mut db = Database::new();
        let a = db.insert(ObjectKind::Xrecord(vec![]), None).expect("a");
        let b = db.insert(ObjectKind::Xrecord(vec![]), Some(a)).expect("b");
        // Make a's owner b, creating a cycle.
        db.replace_kind(a, ObjectKind::Xrecord(vec![]))
            .expect("kind");
        if let Some(rec) = db.objects.get_mut(&a) {
            rec.owner = Some(b);
        }
        assert!(!db.audit().owner_cycles.is_empty());
    }

    #[test]
    fn header_variables_keep_order_and_update_in_place() {
        let mut db = Database::new();
        db.set_header("$INSUNITS", RawValue::Int(4));
        db.set_header("$LUNITS", RawValue::Int(2));
        db.set_header("$INSUNITS", RawValue::Int(6));
        let names: Vec<&str> = db.header().iter().map(|h| h.name.as_str()).collect();
        assert_eq!(names, vec!["$INSUNITS", "$LUNITS"]);
        assert_eq!(db.header()[0].value, RawValue::Int(6));
    }
}
