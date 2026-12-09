//! 3D lines and points: DXF round trips with Z values (3D.1).
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use mcad_db::diff::diff;
use mcad_db::{Database, Entity, ObjectKind};
use mcad_dxf::ascii;
use mcad_dxf::binary;
use mcad_dxf::reader::read_pairs;
use mcad_dxf::writer::{write_ascii, write_binary};
use mcad_geom::{LineSeg, Point2, Point3};

fn sample() -> Database {
    let mut db = Database::new();
    for g in [
        Entity::Line3 {
            a: Point3::new(0.0, 0.0, 0.0),
            b: Point3::new(1.0, 2.0, 3.0),
        },
        Entity::Line3 {
            a: Point3::new(1.0, 1.0, -4.5),
            b: Point3::new(2.0, 2.0, 0.0),
        },
        Entity::Point3(Point3::new(5.0, 6.0, 7.0)),
        // Flat entities stay flat.
        Entity::Line(LineSeg {
            a: Point2::new(0.0, 0.0),
            b: Point2::new(3.0, 4.0),
        }),
        Entity::Point(Point2::new(9.0, 9.0)),
    ] {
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
fn ascii_round_trip_keeps_z() {
    let db = sample();
    let again = read_pairs(&ascii::parse(&write_ascii(&db)).expect("parse")).expect("read");
    assert_eq!(diff(&db, &again.db), vec![]);
}

#[test]
fn binary_round_trip_keeps_z() {
    let db = sample();
    let pairs = binary::parse(&write_binary(&db)).expect("parse");
    let again = read_pairs(&pairs).expect("read");
    assert_eq!(diff(&db, &again.db), vec![]);
}

#[test]
fn a_line_with_nonzero_z_reads_as_3d_and_zero_z_stays_flat() {
    let text = "0\r\nSECTION\r\n2\r\nENTITIES\r\n\
0\r\nLINE\r\n8\r\n0\r\n10\r\n0.0\r\n20\r\n0.0\r\n30\r\n0.0\r\n11\r\n1.0\r\n21\r\n1.0\r\n31\r\n2.0\r\n\
0\r\nLINE\r\n8\r\n0\r\n10\r\n0.0\r\n20\r\n0.0\r\n30\r\n0.0\r\n11\r\n1.0\r\n21\r\n1.0\r\n31\r\n0.0\r\n\
0\r\nENDSEC\r\n0\r\nEOF\r\n";
    let doc = read_pairs(&ascii::parse(text).expect("parse")).expect("read");
    let geoms: Vec<Entity> = doc
        .db
        .objects()
        .filter_map(|o| match &o.kind {
            ObjectKind::Entity { geometry, .. } => Some(geometry.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(geoms.len(), 2);
    assert!(matches!(geoms[0], Entity::Line3 { b, .. } if b.z == 2.0));
    assert!(matches!(geoms[1], Entity::Line(_)));
}

#[test]
fn a_solid_is_written_as_3dface_triangles_and_the_file_still_reads() {
    let tris = vec![
        [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        [[0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    ];
    let mut db = Database::new();
    db.insert(
        ObjectKind::Entity {
            geometry: Entity::Solid3(mcad_db::SolidMesh::new("BOX", tris)),
            layer: "0".to_string(),
            extra: vec![],
        },
        None,
    )
    .expect("insert");
    let text = write_ascii(&db);
    assert_eq!(text.matches("3DFACE").count(), 2, "one 3DFACE per triangle");
    // A triangle repeats corner 3 as corner 4: groups 13, 23 and 33 equal 12, 22 and 32.
    let pairs = ascii::parse(&text).expect("parse");
    let value = |code: i32| -> Vec<f64> {
        pairs
            .iter()
            .filter(|p| p.code == code)
            .filter_map(|p| match &p.value {
                mcad_db::RawValue::Real(r) => Some(*r),
                _ => None,
            })
            .collect()
    };
    for (a, b) in [(12, 13), (22, 23), (32, 33)] {
        assert_eq!(value(a), value(b), "group {b} repeats group {a}");
    }
    assert_eq!(value(33).len(), 2);
    let again = read_pairs(&ascii::parse(&text).expect("parse")).expect("read");
    // Our reader keeps 3DFACE verbatim for now; the file must still load.
    assert!(again.db.objects().count() >= 1);
}
