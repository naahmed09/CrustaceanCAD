//! Round trips for block definitions, inserts, dimension styles and linear dimensions (ADR-0016,
//! ADR-0017). Our own generated documents only. The group codes are not checked against a reference application.
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::collections::BTreeMap;

use mcad_db::dimstyle::{DimRecord, DimShape, DimStyle, DimValue};
use mcad_db::{BlockItem, Database, Entity, Handle, InsertSpec, ObjectKind};
use mcad_dxf::ascii;
use mcad_dxf::binary;
use mcad_dxf::reader::read_pairs;
use mcad_dxf::writer::{write_ascii, write_binary};
use mcad_geom::{LineSeg, Point2, Vector2};

struct Sample {
    db: Database,
    insert: Handle,
    dimension: Handle,
}

fn sample() -> Sample {
    let mut db = Database::new();
    db.insert(
        ObjectKind::Block {
            name: "DOOR".into(),
            items: vec![
                BlockItem::Entity(Entity::Line(LineSeg {
                    a: Point2::new(0.0, 0.0),
                    b: Point2::new(1.0, 0.0),
                })),
                BlockItem::AttDef {
                    tag: "NUM".into(),
                    default: "1".into(),
                    at: Point2::new(0.5, 0.5),
                },
            ],
        },
        None,
    )
    .expect("block");
    let mut attribs = BTreeMap::new();
    attribs.insert("NUM".to_string(), "7".to_string());
    let spec = InsertSpec {
        block: "DOOR".into(),
        at: Point2::new(10.0, 20.0),
        sx: 2.0,
        sy: 2.0,
        rotation_deg: 90.0,
        rows: 1,
        cols: 1,
        row_spacing: 0.0,
        col_spacing: 0.0,
        attribs,
    };
    let insert = db
        .insert(
            ObjectKind::Insert {
                spec,
                layer: "0".into(),
            },
            None,
        )
        .expect("insert");
    for geometry in mcad_db::blocks::drawn_entities(&db, insert).expect("expand") {
        db.insert(
            ObjectKind::Entity {
                geometry,
                layer: "0".into(),
                extra: Vec::new(),
            },
            Some(insert),
        )
        .expect("child");
    }
    let mut style = DimStyle::new("arch");
    style.set_text("DIMASZ", "3").expect("arrow size");
    db.insert(ObjectKind::DimStyle(style), None).expect("style");
    let dimension = db
        .insert(
            ObjectKind::Dimension(DimRecord {
                style: "ARCH".into(),
                layer: "0".into(),
                shape: DimShape::Linear {
                    p1: Point2::new(0.0, 0.0),
                    p2: Point2::new(5.0, 0.0),
                    line_at: Point2::new(0.0, 2.0),
                    direction: Vector2::new(1.0, 0.0),
                    aligned: false,
                },
                anchors: Vec::new(),
            }),
            None,
        )
        .expect("dimension");
    // The dimension's drawn entities, owned by it.
    db.insert(
        ObjectKind::Entity {
            geometry: Entity::Line(LineSeg {
                a: Point2::new(0.0, 0.0),
                b: Point2::new(5.0, 0.0),
            }),
            layer: "0".into(),
            extra: Vec::new(),
        },
        Some(dimension),
    )
    .expect("dimension line");
    Sample {
        db,
        insert,
        dimension,
    }
}

fn children(db: &Database, owner: Handle) -> usize {
    db.objects()
        .filter(|r| r.owner == Some(owner) && matches!(r.kind, ObjectKind::Entity { .. }))
        .count()
}

fn check(again: &Database, original: &Sample) {
    let block = again
        .table_lookup(mcad_db::TableKind::BlockRecord, "DOOR")
        .and_then(|h| again.get(h))
        .expect("block read back");
    let ObjectKind::Block { items, .. } = &block.kind else {
        panic!("DOOR is not a block");
    };
    assert_eq!(items.len(), 2, "both items come back");
    assert!(matches!(items.get(1), Some(BlockItem::AttDef { tag, .. }) if tag == "NUM"));

    let insert = again
        .get(original.insert)
        .expect("insert kept under its handle");
    let ObjectKind::Insert { spec, layer } = &insert.kind else {
        panic!("not an insert");
    };
    assert_eq!(spec.block, "DOOR");
    assert_eq!(spec.at, Point2::new(10.0, 20.0));
    assert_eq!((spec.sx, spec.sy, spec.rotation_deg), (2.0, 2.0, 90.0));
    assert_eq!(spec.attribs.get("NUM").map(String::as_str), Some("7"));
    assert_eq!(layer, "0");
    assert_eq!(
        children(again, original.insert),
        children(&original.db, original.insert),
        "the insert redraws the entities it drew before saving"
    );

    let style = again.get(
        again
            .table_lookup(mcad_db::TableKind::DimStyle, "ARCH")
            .expect("style"),
    );
    let style = style.expect("style record");
    let ObjectKind::DimStyle(style) = &style.kind else {
        panic!("not a dimension style");
    };
    assert_eq!(style.own("DIMASZ"), Some(&DimValue::Real(3.0)));

    let dim = again.get(original.dimension).expect("dimension kept");
    assert_eq!(
        dim.kind,
        ObjectKind::Dimension(DimRecord {
            style: "ARCH".into(),
            layer: "0".into(),
            shape: DimShape::Linear {
                p1: Point2::new(0.0, 0.0),
                p2: Point2::new(5.0, 0.0),
                line_at: Point2::new(0.0, 2.0),
                direction: Vector2::new(1.0, 0.0),
                aligned: false,
            },
            anchors: Vec::new(),
        })
    );
    assert_eq!(
        children(again, original.dimension),
        children(&original.db, original.dimension),
        "the dimension keeps its drawn entities"
    );
}

#[test]
fn ascii_round_trip_keeps_blocks_inserts_styles_and_dimensions() {
    let original = sample();
    let text = write_ascii(&original.db);
    let again = read_pairs(&ascii::parse(&text).expect("parse")).expect("read");
    check(&again.db, &original);
    assert!(
        !text.contains("\nLINE\n8\n0\n") || text.matches("LINE").count() == 1,
        "the insert's drawn line is not written twice"
    );
}

#[test]
fn binary_round_trip_keeps_blocks_inserts_styles_and_dimensions() {
    let original = sample();
    let bytes = write_binary(&original.db);
    let pairs = binary::parse(&bytes).expect("parse");
    let again = read_pairs(&pairs).expect("read");
    check(&again.db, &original);
}

#[test]
fn a_block_named_like_model_space_is_not_read_as_a_user_block() {
    let text = "0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n5\nA\n2\n*Model_Space\n0\nENDBLK\n5\nB\n0\nENDSEC\n0\nEOF\n";
    let doc = read_pairs(&ascii::parse(text).expect("parse")).expect("read");
    assert!(
        doc.db
            .table_lookup(mcad_db::TableKind::BlockRecord, "*Model_Space")
            .is_none()
    );
}

#[test]
fn block_items_keep_their_layer() {
    let mut db = Database::new();
    db.insert(
        ObjectKind::Block {
            name: "WALL".into(),
            items: vec![
                BlockItem::Entity(Entity::Line(LineSeg {
                    a: Point2::new(0.0, 0.0),
                    b: Point2::new(1.0, 0.0),
                })),
                BlockItem::Layered {
                    geometry: Entity::Line(LineSeg {
                        a: Point2::new(0.0, 1.0),
                        b: Point2::new(1.0, 1.0),
                    }),
                    layer: "WALLS".into(),
                },
            ],
        },
        None,
    )
    .expect("block");
    let text = write_ascii(&db);
    assert!(
        text.contains("WALLS"),
        "the layered item is written with its layer"
    );
    let again = read_pairs(&ascii::parse(&text).expect("parse")).expect("read");
    let block = again
        .db
        .table_lookup(mcad_db::TableKind::BlockRecord, "WALL")
        .and_then(|h| again.db.get(h))
        .expect("block");
    let ObjectKind::Block { items, .. } = &block.kind else {
        panic!("not a block");
    };
    assert_eq!(items.len(), 2);
    assert!(matches!(&items[1], BlockItem::Layered { layer, .. } if layer == "WALLS"));
    assert!(matches!(&items[0], BlockItem::Entity(_)));
}

#[test]
fn every_dimension_variable_round_trips_in_a_dimstyle_record() {
    use mcad_db::dimstyle::{DIM_VARS, dxf_code};
    let mut db = Database::new();
    let mut base = DimStyle::new("BASE");
    let mut child = DimStyle::new("CHILD");
    child.parent = Some("BASE".into());
    for v in DIM_VARS {
        assert!(dxf_code(v.name).is_some(), "{} has no DXF code", v.name);
        base.set_text(v.name, v.default).expect("default parses");
    }
    child.set_text("DIMASZ", "3").expect("arrow size");
    let expected: Vec<(String, String)> = base
        .own_values()
        .map(|(n, v)| (n.to_string(), v.to_string()))
        .collect();
    db.insert(ObjectKind::DimStyle(base.clone()), None)
        .expect("base");
    db.insert(ObjectKind::DimStyle(child.clone()), None)
        .expect("child");
    let text = write_ascii(&db);
    let again = read_pairs(&ascii::parse(&text).expect("parse")).expect("read");
    assert!(
        again.report.warnings.is_empty(),
        "{:?}",
        again.report.warnings
    );
    let read = |name: &str| {
        again
            .db
            .table_lookup(mcad_db::TableKind::DimStyle, name)
            .and_then(|h| again.db.get(h))
            .and_then(|r| match &r.kind {
                ObjectKind::DimStyle(s) => Some(s.clone()),
                _ => None,
            })
            .expect("style read back")
    };
    let base_back = read("BASE");
    let got: Vec<(String, String)> = base_back
        .own_values()
        .map(|(n, v)| (n.to_string(), v.to_string()))
        .collect();
    assert_eq!(got, expected, "all {} variables come back", DIM_VARS.len());
    assert_eq!(read("CHILD").parent.as_deref(), Some("BASE"));
}

#[test]
fn dimensions_are_written_as_dimension_entities_and_keep_their_anchors() {
    use mcad_db::dimstyle::Anchor;
    let mut db = Database::new();
    let line = db
        .insert(
            ObjectKind::Entity {
                geometry: Entity::Line(LineSeg {
                    a: Point2::new(0.0, 0.0),
                    b: Point2::new(4.0, 0.0),
                }),
                layer: "0".into(),
                extra: Vec::new(),
            },
            None,
        )
        .expect("line");
    let linear = db
        .insert(
            ObjectKind::Dimension(DimRecord {
                style: "STANDARD".into(),
                layer: "0".into(),
                shape: DimShape::Linear {
                    p1: Point2::new(0.0, 0.0),
                    p2: Point2::new(4.0, 0.0),
                    line_at: Point2::new(0.0, 2.0),
                    direction: Vector2::new(1.0, 0.0),
                    aligned: false,
                },
                anchors: vec![
                    Anchor {
                        slot: 0,
                        entity: line,
                        grip: 0,
                    },
                    Anchor {
                        slot: 1,
                        entity: line,
                        grip: 1,
                    },
                ],
            }),
            None,
        )
        .expect("linear");
    let leader = db
        .insert(
            ObjectKind::Dimension(DimRecord {
                style: "STANDARD".into(),
                layer: "0".into(),
                shape: DimShape::Leader {
                    points: vec![Point2::new(0.0, 0.0), Point2::new(1.0, 1.0)],
                },
                anchors: Vec::new(),
            }),
            None,
        )
        .expect("leader");
    for owner in [linear, leader] {
        db.insert(
            ObjectKind::Entity {
                geometry: Entity::Line(LineSeg {
                    a: Point2::new(0.0, 0.0),
                    b: Point2::new(1.0, 0.0),
                }),
                layer: "0".into(),
                extra: Vec::new(),
            },
            Some(owner),
        )
        .expect("drawn");
    }
    let text = write_ascii(&db);
    assert_eq!(
        text.lines().filter(|l| *l == "DIMENSION").count(),
        1,
        "a linear dimension is a DIMENSION entity; a leader is not"
    );
    let again = read_pairs(&ascii::parse(&text).expect("parse")).expect("read");
    let get = |h| again.db.get(h).map(|r| r.kind.clone());
    assert_eq!(get(linear), db.get(linear).map(|r| r.kind.clone()));
    assert_eq!(get(leader), db.get(leader).map(|r| r.kind.clone()));
    assert_eq!(
        children(&again.db, linear),
        1,
        "the linear keeps its drawn entity"
    );
    assert_eq!(
        children(&again.db, leader),
        1,
        "the leader keeps its drawn entity"
    );
}
