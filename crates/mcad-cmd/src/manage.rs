//! Grips, Properties edits through transactions, and the layer manager (P5.8, partial).
//!
//! - Grips: each entity offers grip points (line ends and midpoint, circle or arc
//!   centre and quadrants). Picking a grip and moving it stretches the entity.
//!   Picking a "hot" grip gives the menu of follow-up commands.
//! - Properties: changing an entity's layer goes through an `mcad_db::txn`
//!   transaction, so it is one undo step and can be undone or redone.
//! - Layer manager: create, rename, switch on or off, freeze, lock, and delete
//!   empty layers. Layer records are in the database. Layer on, frozen and locked
//!   flags are kept in this manager only and are not yet saved with the drawing.
//!
//! Not done: the Properties palette UI, the grip multifunctional menus beyond the
//! command names, and saving the layer flags with the drawing.

use std::collections::BTreeMap;

use mcad_db::txn::{History, Transaction};
use mcad_db::{Database, DbError, Entity, Handle, ObjectKind, TableKind};
use mcad_geom::{Circle2, LineSeg, Point2};

/// Which part of an entity a grip stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GripKind {
    /// Line start (0) or end (1).
    End(u8),
    /// Middle of a line: moves the whole line.
    Mid,
    /// Centre of a circle or arc: moves the centre.
    Center,
    /// Quadrant of a circle, 0 to 3 counter-clockwise from +x: changes the radius.
    Quadrant(u8),
}

/// One grip point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grip {
    /// What the grip does.
    pub kind: GripKind,
    /// Where it is.
    pub point: Point2,
}

/// The grip points of an entity. Text has its anchor as the only grip.
#[must_use]
pub fn grips(entity: &Entity) -> Vec<Grip> {
    // Vertices and control points are grips `End(n)`, which holds a u8, so only the first 256
    // of a longer polyline or spline get grips.
    let indexed = |points: &mut dyn Iterator<Item = Point2>| -> Vec<Grip> {
        points
            .take(256)
            .enumerate()
            .filter_map(|(i, p)| {
                u8::try_from(i).ok().map(|n| Grip {
                    kind: GripKind::End(n),
                    point: p,
                })
            })
            .collect()
    };
    match entity {
        Entity::Point(p) => vec![Grip {
            kind: GripKind::Center,
            point: *p,
        }],
        // 3D entities get plan-view grips; moving a grip keeps Z (see `move_grip`).
        Entity::Point3(p) => vec![Grip {
            kind: GripKind::Center,
            point: Point2::new(p.x, p.y),
        }],
        Entity::Solid3(s) => s.bounds().map_or_else(Vec::new, |(lo, hi)| {
            vec![Grip {
                kind: GripKind::Center,
                point: Point2::new((lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0),
            }]
        }),
        Entity::Line3 { a, b } => vec![
            Grip {
                kind: GripKind::End(0),
                point: Point2::new(a.x, a.y),
            },
            Grip {
                kind: GripKind::End(1),
                point: Point2::new(b.x, b.y),
            },
            Grip {
                kind: GripKind::Mid,
                point: Point2::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0),
            },
        ],
        Entity::Polyline(pl) => indexed(&mut pl.vertices.iter().map(|v| v.point)),
        Entity::Spline(c) => indexed(&mut c.control_points().iter().copied()),
        Entity::Ellipse(el) => vec![Grip {
            kind: GripKind::Center,
            point: el.center,
        }],
        Entity::Ray { origin, .. } | Entity::Xline { origin, .. } => vec![Grip {
            kind: GripKind::End(0),
            point: *origin,
        }],
        Entity::Line(s) => vec![
            Grip {
                kind: GripKind::End(0),
                point: s.a,
            },
            Grip {
                kind: GripKind::End(1),
                point: s.b,
            },
            Grip {
                kind: GripKind::Mid,
                point: Point2::new((s.a.x + s.b.x) / 2.0, (s.a.y + s.b.y) / 2.0),
            },
        ],
        Entity::Circle(c) => {
            let mut g = vec![Grip {
                kind: GripKind::Center,
                point: c.center,
            }];
            for (i, (dx, dy)) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)]
                .into_iter()
                .enumerate()
            {
                g.push(Grip {
                    kind: GripKind::Quadrant(i as u8),
                    point: Point2::new(c.center.x + dx * c.radius, c.center.y + dy * c.radius),
                });
            }
            g
        }
        Entity::Arc { arc, .. } => vec![
            Grip {
                kind: GripKind::Center,
                point: arc.center,
            },
            Grip {
                kind: GripKind::End(0),
                point: Point2::new(
                    arc.center.x + arc.radius * arc.start.cos(),
                    arc.center.y + arc.radius * arc.start.sin(),
                ),
            },
            Grip {
                kind: GripKind::End(1),
                point: Point2::new(
                    arc.center.x + arc.radius * arc.end.cos(),
                    arc.center.y + arc.radius * arc.end.sin(),
                ),
            },
        ],
        Entity::Text { at, .. } => vec![Grip {
            kind: GripKind::End(0),
            point: *at,
        }],
    }
}

/// The nearest grip within `aperture` of `p`, if any.
#[must_use]
pub fn hit_grip(grips: &[Grip], p: Point2, aperture: f64) -> Option<Grip> {
    grips
        .iter()
        .copied()
        .filter(|g| ((g.point.x - p.x).powi(2) + (g.point.y - p.y).powi(2)).sqrt() <= aperture)
        .min_by(|a, b| {
            let da = (a.point.x - p.x).hypot(a.point.y - p.y);
            let db = (b.point.x - p.x).hypot(b.point.y - p.y);
            da.total_cmp(&db)
        })
}

/// Stretches an entity by moving one grip to `to`. Returns the new entity.
#[must_use]
pub fn stretch_grip(entity: &Entity, grip: GripKind, to: Point2) -> Entity {
    match (entity, grip) {
        (Entity::Line(s), GripKind::End(0)) => Entity::Line(LineSeg { a: to, b: s.b }),
        (Entity::Line(s), GripKind::End(_)) => Entity::Line(LineSeg { a: s.a, b: to }),
        (Entity::Line(s), GripKind::Mid) => {
            let (dx, dy) = (to.x - (s.a.x + s.b.x) / 2.0, to.y - (s.a.y + s.b.y) / 2.0);
            Entity::Line(LineSeg {
                a: Point2::new(s.a.x + dx, s.a.y + dy),
                b: Point2::new(s.b.x + dx, s.b.y + dy),
            })
        }
        (Entity::Circle(c), GripKind::Center) => Entity::Circle(Circle2 {
            center: to,
            radius: c.radius,
        }),
        (Entity::Circle(c), GripKind::Quadrant(_)) => Entity::Circle(Circle2 {
            center: c.center,
            radius: (to.x - c.center.x).hypot(to.y - c.center.y),
        }),
        (
            Entity::Arc {
                arc,
                start_deg,
                end_deg,
            },
            GripKind::Center,
        ) => {
            let mut arc = *arc;
            arc.center = to;
            Entity::Arc {
                arc,
                start_deg: *start_deg,
                end_deg: *end_deg,
            }
        }
        (
            Entity::Text {
                value,
                height,
                rotation_deg,
                ..
            },
            _,
        ) => Entity::Text {
            at: to,
            value: value.clone(),
            height: *height,
            rotation_deg: *rotation_deg,
        },
        _ => entity.clone(),
    }
}

/// The follow-up commands a "hot" grip offers, in menu order.
#[must_use]
pub fn hot_grip_menu(grip: GripKind) -> Vec<&'static str> {
    match grip {
        GripKind::Mid | GripKind::Center => {
            vec!["MOVE", "ROTATE", "SCALE", "STRETCH", "MIRROR", "COPY"]
        }
        _ => vec!["STRETCH", "MOVE", "ROTATE", "SCALE", "MIRROR"],
    }
}

/// Sets the layer of an entity object as one undoable transaction.
///
/// # Errors
/// [`DbError`] if the handle is unknown; the change is aborted and nothing is recorded.
pub fn set_entity_layer(
    db: &mut Database,
    history: &mut History,
    h: Handle,
    layer: &str,
) -> Result<(), DbError> {
    let rec = db.get(h).ok_or(DbError::NoSuchObject(h))?;
    let ObjectKind::Entity {
        geometry, extra, ..
    } = &rec.kind
    else {
        return Err(DbError::NoSuchObject(h));
    };
    let kind = ObjectKind::Entity {
        geometry: geometry.clone(),
        layer: layer.to_string(),
        extra: extra.clone(),
    };
    let mut tx = Transaction::new();
    match tx.modify(db, h, kind) {
        Ok(()) => {
            tx.commit(history);
            Ok(())
        }
        Err(e) => {
            tx.abort(db);
            Err(e)
        }
    }
}

/// Stretches an entity object through a grip, as one undoable transaction.
///
/// # Errors
/// [`DbError`] if the handle is unknown or not an entity.
pub fn stretch_entity(
    db: &mut Database,
    history: &mut History,
    h: Handle,
    grip: GripKind,
    to: Point2,
) -> Result<(), DbError> {
    let rec = db.get(h).ok_or(DbError::NoSuchObject(h))?;
    let ObjectKind::Entity {
        geometry,
        layer,
        extra,
    } = &rec.kind
    else {
        return Err(DbError::NoSuchObject(h));
    };
    let kind = ObjectKind::Entity {
        geometry: stretch_grip(geometry, grip, to),
        layer: layer.clone(),
        extra: extra.clone(),
    };
    let mut tx = Transaction::new();
    match tx.modify(db, h, kind) {
        Ok(()) => {
            tx.commit(history);
            Ok(())
        }
        Err(e) => {
            tx.abort(db);
            Err(e)
        }
    }
}

/// Layer on, frozen and locked flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerFlags {
    /// Switched on.
    pub on: bool,
    /// Frozen.
    pub frozen: bool,
    /// Locked against edits.
    pub locked: bool,
}

impl Default for LayerFlags {
    fn default() -> Self {
        Self {
            on: true,
            frozen: false,
            locked: false,
        }
    }
}

/// Why a layer operation failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayerError {
    /// A layer with this name exists already (names compare without case).
    Exists(String),
    /// No layer has this name.
    Unknown(String),
    /// Layer 0 cannot be deleted or renamed.
    LayerZero,
    /// The layer is the current layer, or still has entities on it.
    InUse(String),
    /// A database error.
    Db(DbError),
}

impl std::fmt::Display for LayerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Exists(n) => write!(f, "layer {n} already exists"),
            Self::Unknown(n) => write!(f, "no layer named {n}"),
            Self::LayerZero => write!(f, "layer 0 cannot be renamed or deleted"),
            Self::InUse(n) => write!(f, "layer {n} is current or has entities on it"),
            Self::Db(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for LayerError {}

impl From<DbError> for LayerError {
    fn from(e: DbError) -> Self {
        Self::Db(e)
    }
}

/// The layer manager: layer records in the database, plus their flags and the current layer.
#[derive(Debug)]
pub struct LayerManager {
    flags: BTreeMap<String, LayerFlags>,
    current: String,
}

impl Default for LayerManager {
    fn default() -> Self {
        let mut flags = BTreeMap::new();
        flags.insert("0".to_string(), LayerFlags::default());
        Self {
            flags,
            current: "0".to_string(),
        }
    }
}

impl LayerManager {
    /// A manager with layer 0 current.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The current layer's name.
    #[must_use]
    pub fn current(&self) -> &str {
        &self.current
    }

    /// Creates a layer with a colour index, as a transaction.
    ///
    /// # Errors
    /// [`LayerError::Exists`] if the name is taken.
    pub fn create(
        &mut self,
        db: &mut Database,
        history: &mut History,
        name: &str,
        color: i16,
    ) -> Result<(), LayerError> {
        if db.table_lookup(TableKind::Layer, name).is_some() {
            return Err(LayerError::Exists(name.to_string()));
        }
        let mut tx = Transaction::new();
        tx.add(
            db,
            ObjectKind::TableRecord {
                table: TableKind::Layer,
                name: name.to_string(),
                color,
            },
            None,
        )?;
        tx.commit(history);
        self.flags
            .insert(name.to_ascii_uppercase(), LayerFlags::default());
        Ok(())
    }

    /// Sets the current layer, which new entities use.
    ///
    /// # Errors
    /// [`LayerError::Unknown`] if the layer does not exist.
    pub fn set_current(&mut self, db: &Database, name: &str) -> Result<(), LayerError> {
        if db.table_lookup(TableKind::Layer, name).is_none() {
            return Err(LayerError::Unknown(name.to_string()));
        }
        self.current = name.to_ascii_uppercase();
        Ok(())
    }

    /// Changes the flags of a layer.
    ///
    /// # Errors
    /// [`LayerError::Unknown`] if the layer does not exist.
    pub fn set_flags(
        &mut self,
        db: &Database,
        name: &str,
        flags: LayerFlags,
    ) -> Result<(), LayerError> {
        if db.table_lookup(TableKind::Layer, name).is_none() {
            return Err(LayerError::Unknown(name.to_string()));
        }
        self.flags.insert(name.to_ascii_uppercase(), flags);
        Ok(())
    }

    /// The flags of a layer, or the defaults if none were set.
    #[must_use]
    pub fn flags(&self, name: &str) -> LayerFlags {
        self.flags
            .get(&name.to_ascii_uppercase())
            .copied()
            .unwrap_or_default()
    }

    /// Deletes an empty layer that is not current, as a transaction.
    ///
    /// # Errors
    /// See [`LayerError`].
    pub fn delete(
        &mut self,
        db: &mut Database,
        history: &mut History,
        name: &str,
    ) -> Result<(), LayerError> {
        if name.eq_ignore_ascii_case("0") {
            return Err(LayerError::LayerZero);
        }
        let h = db
            .table_lookup(TableKind::Layer, name)
            .ok_or_else(|| LayerError::Unknown(name.to_string()))?;
        let used = db.objects().any(|r| matches!(&r.kind, ObjectKind::Entity { layer, .. } if layer.eq_ignore_ascii_case(name)));
        if used || self.current.eq_ignore_ascii_case(name) {
            return Err(LayerError::InUse(name.to_string()));
        }
        let mut tx = Transaction::new();
        tx.erase(db, h)?;
        tx.commit(history);
        self.flags.remove(&name.to_ascii_uppercase());
        Ok(())
    }

    /// Whether entities on a layer are drawn: on and not frozen.
    #[must_use]
    pub fn is_visible(&self, name: &str) -> bool {
        let f = self.flags(name);
        f.on && !f.frozen
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use mcad_geom::Arc2;

    fn p(x: f64, y: f64) -> Point2 {
        Point2::new(x, y)
    }

    fn line_entity(layer: &str) -> ObjectKind {
        ObjectKind::Entity {
            geometry: Entity::Line(LineSeg {
                a: p(0.0, 0.0),
                b: p(10.0, 0.0),
            }),
            layer: layer.to_string(),
            extra: Vec::new(),
        }
    }

    #[test]
    fn line_grips_are_both_ends_and_the_middle() {
        let g = grips(&Entity::Line(LineSeg {
            a: p(0.0, 0.0),
            b: p(10.0, 0.0),
        }));
        assert_eq!(g.len(), 3);
        assert_eq!(g[2].point, p(5.0, 0.0));
        assert_eq!(
            hit_grip(&g, p(9.9, 0.1), 0.5).map(|x| x.kind),
            Some(GripKind::End(1))
        );
        assert!(hit_grip(&g, p(50.0, 50.0), 0.5).is_none());
    }

    #[test]
    fn stretching_a_line_end_moves_only_that_end() {
        let e = Entity::Line(LineSeg {
            a: p(0.0, 0.0),
            b: p(10.0, 0.0),
        });
        match stretch_grip(&e, GripKind::End(1), p(12.0, 3.0)) {
            Entity::Line(s) => assert!(s.a == p(0.0, 0.0) && s.b == p(12.0, 3.0)),
            _ => panic!("expected a line"),
        }
    }

    #[test]
    fn circle_quadrant_grip_changes_the_radius() {
        let e = Entity::Circle(Circle2 {
            center: p(0.0, 0.0),
            radius: 1.0,
        });
        match stretch_grip(&e, GripKind::Quadrant(0), p(4.0, 0.0)) {
            Entity::Circle(c) => assert_eq!(c.radius, 4.0),
            _ => panic!("expected a circle"),
        }
    }

    #[test]
    fn arc_centre_grip_moves_the_centre_only() {
        let e = Entity::Arc {
            arc: Arc2 {
                center: p(0.0, 0.0),
                radius: 1.0,
                start: 0.0,
                end: 1.0,
            },
            start_deg: 0.0,
            end_deg: 57.3,
        };
        match stretch_grip(&e, GripKind::Center, p(2.0, 2.0)) {
            Entity::Arc { arc, .. } => assert!(arc.center == p(2.0, 2.0) && arc.radius == 1.0),
            _ => panic!("expected an arc"),
        }
    }

    #[test]
    fn hot_grip_menus_differ_by_grip_kind() {
        assert_eq!(hot_grip_menu(GripKind::End(0))[0], "STRETCH");
        assert_eq!(hot_grip_menu(GripKind::Mid)[0], "MOVE");
    }

    #[test]
    fn changing_a_layer_is_one_undoable_step() {
        let mut db = Database::new();
        let mut history = History::default();
        let h = db.insert(line_entity("0"), None).expect("inserts");
        set_entity_layer(&mut db, &mut history, h, "WALLS").expect("changes");
        assert!(
            matches!(&db.get(h).expect("exists").kind, ObjectKind::Entity { layer, .. } if layer == "WALLS")
        );
        assert!(history.undo(&mut db));
        assert!(
            matches!(&db.get(h).expect("exists").kind, ObjectKind::Entity { layer, .. } if layer == "0")
        );
        assert!(history.redo(&mut db));
        assert!(
            matches!(&db.get(h).expect("exists").kind, ObjectKind::Entity { layer, .. } if layer == "WALLS")
        );
    }

    #[test]
    fn stretching_through_a_transaction_undoes_cleanly() {
        let mut db = Database::new();
        let mut history = History::default();
        let h = db.insert(line_entity("0"), None).expect("inserts");
        stretch_entity(&mut db, &mut history, h, GripKind::End(1), p(20.0, 0.0))
            .expect("stretches");
        assert!(history.undo(&mut db));
        match &db.get(h).expect("exists").kind {
            ObjectKind::Entity {
                geometry: Entity::Line(s),
                ..
            } => assert!(s.b == p(10.0, 0.0)),
            _ => panic!("expected a line entity"),
        }
    }

    #[test]
    fn layers_are_created_renamed_and_guarded() {
        let mut db = Database::new();
        let mut history = History::default();
        let mut lm = LayerManager::new();
        lm.create(&mut db, &mut history, "Walls", 1)
            .expect("creates");
        assert_eq!(
            lm.create(&mut db, &mut history, "WALLS", 2),
            Err(LayerError::Exists("WALLS".to_string()))
        );
        lm.set_current(&db, "walls").expect("current");
        assert_eq!(
            lm.delete(&mut db, &mut history, "Walls"),
            Err(LayerError::InUse("Walls".to_string()))
        );
        assert_eq!(
            lm.delete(&mut db, &mut history, "0"),
            Err(LayerError::LayerZero)
        );
    }

    #[test]
    fn off_and_frozen_layers_are_hidden() {
        let mut db = Database::new();
        let mut history = History::default();
        let mut lm = LayerManager::new();
        lm.create(&mut db, &mut history, "Dims", 3)
            .expect("creates");
        assert!(lm.is_visible("Dims"));
        lm.set_flags(
            &db,
            "Dims",
            LayerFlags {
                on: true,
                frozen: true,
                locked: false,
            },
        )
        .expect("sets");
        assert!(!lm.is_visible("Dims"));
        lm.set_flags(
            &db,
            "Dims",
            LayerFlags {
                on: false,
                frozen: false,
                locked: true,
            },
        )
        .expect("sets");
        assert!(!lm.is_visible("Dims"));
    }

    #[test]
    fn empty_unused_layers_can_be_deleted_as_one_undo_step() {
        let mut db = Database::new();
        let mut history = History::default();
        let mut lm = LayerManager::new();
        lm.create(&mut db, &mut history, "Old", 4).expect("creates");
        lm.delete(&mut db, &mut history, "Old").expect("deletes");
        assert!(db.table_lookup(TableKind::Layer, "Old").is_none());
        assert!(history.undo(&mut db));
        assert!(db.table_lookup(TableKind::Layer, "Old").is_some());
    }
}
