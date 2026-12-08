//! Round trips for the entity kinds added in P11.8: polylines, ellipses, splines, points, rays
//! and xlines. ASCII and binary, on our own generated documents only (not checked against files
//! from other producers).
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use mcad_db::diff::diff;
use mcad_db::{Database, Entity, ObjectKind};
use mcad_dxf::ascii;
use mcad_dxf::binary;
use mcad_dxf::reader::read_pairs;
use mcad_dxf::writer::{write_ascii, write_binary};
use mcad_geom::{Ellipse2, NurbsCurve, Point2, Polyline2, Vector2, Vertex2};

fn sample() -> Database {
    let mut db = Database::new();
    let spline = NurbsCurve::interpolate(
        &[
            Point2::new(0.0, 0.0),
            Point2::new(1.0, 2.0),
            Point2::new(3.0, 1.0),
            Point2::new(4.0, 4.0),
        ],
        3,
    )
    .expect("interpolate");
    let geometry = vec![
        Entity::Polyline(Polyline2 {
            vertices: vec![
                Vertex2 {
                    point: Point2::new(0.0, 0.0),
                    bulge: 0.5,
                },
                Vertex2 {
                    point: Point2::new(4.0, 0.0),
                    bulge: 0.0,
                },
                Vertex2 {
                    point: Point2::new(4.0, 3.0),
                    bulge: -0.25,
                },
            ],
            closed: true,
        }),
        Entity::Ellipse(Ellipse2 {
            center: Point2::new(1.0, 1.0),
            major: Vector2 { x: 4.0, y: 0.0 },
            ratio: 0.5,
            start: 0.0,
            end: std::f64::consts::TAU,
        }),
        Entity::Spline(spline),
        Entity::Point(Point2::new(2.5, -1.0)),
        Entity::Ray {
            origin: Point2::new(0.0, 5.0),
            direction: Vector2 { x: 1.0, y: -1.0 },
        },
        Entity::Xline {
            origin: Point2::new(-2.0, 0.0),
            direction: Vector2 { x: 0.0, y: 1.0 },
        },
        Entity::Text {
            at: Point2::new(1.5, -2.0),
            value: "Plan, level 1".to_string(),
            height: 3.5,
            rotation_deg: 30.0,
        },
    ];
    for g in geometry {
        db.insert(
            ObjectKind::Entity {
                geometry: g,
                layer: "0".to_string(),
                extra: vec![],
            },
            None,
        )
        .expect("insert");
    }
    db
}

#[test]
fn ascii_round_trip_keeps_every_new_kind() {
    let db = sample();
    let text = write_ascii(&db);
    let again = read_pairs(&ascii::parse(&text).expect("parse")).expect("read");
    assert_eq!(
        diff(&db, &again.db),
        vec![],
        "ASCII round trip changed the drawing"
    );
    assert_eq!(
        again.report.unknown_objects, 0,
        "every new kind should be read"
    );
}

#[test]
fn binary_round_trip_keeps_every_new_kind() {
    let db = sample();
    let bytes = write_binary(&db);
    let pairs = binary::parse(&bytes).expect("binary parses");
    let again = read_pairs(&pairs).expect("read");
    assert_eq!(
        diff(&db, &again.db),
        vec![],
        "binary round trip changed the drawing"
    );
}

#[test]
fn rewriting_after_a_read_is_identical() {
    let db = sample();
    let text = write_ascii(&db);
    let again = read_pairs(&ascii::parse(&text).expect("parse")).expect("read");
    assert_eq!(write_ascii(&again.db), text);
}

#[test]
fn a_polyline_with_no_vertex_count_is_kept_as_unknown() {
    // Without the vertex count (90) the record cannot be modelled, so it is kept verbatim.
    let text = "0\r\nSECTION\r\n2\r\nENTITIES\r\n0\r\nLWPOLYLINE\r\n8\r\n0\r\n10\r\n1.0\r\n20\r\n2.0\r\n0\r\nENDSEC\r\n0\r\nEOF\r\n";
    let doc = read_pairs(&ascii::parse(text).expect("parse")).expect("read");
    assert_eq!(doc.report.unknown_objects, 1, "kept as an unknown object");
    let entities = doc
        .db
        .objects()
        .filter(|o| matches!(o.kind, ObjectKind::Entity { .. }))
        .count();
    assert_eq!(entities, 0, "a polyline without 90 is not modelled");
}

#[test]
fn text_without_height_or_rotation_reads_the_defaults() {
    let text = "0\r\nSECTION\r\n2\r\nENTITIES\r\n0\r\nTEXT\r\n8\r\n0\r\n10\r\n1.0\r\n20\r\n2.0\r\n1\r\nhi\r\n0\r\nENDSEC\r\n0\r\nEOF\r\n";
    let doc = read_pairs(&ascii::parse(text).expect("parse")).expect("read");
    let found = doc.db.objects().find_map(|o| match &o.kind {
        ObjectKind::Entity {
            geometry:
                Entity::Text {
                    height,
                    rotation_deg,
                    ..
                },
            ..
        } => Some((*height, *rotation_deg)),
        _ => None,
    });
    assert_eq!(found, Some((mcad_db::DEFAULT_TEXT_HEIGHT, 0.0)));
}
