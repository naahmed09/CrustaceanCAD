//! Object planes (OCS normal and elevation) survive DXF round trips (UCS data model, step 1).
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use mcad_db::diff::diff;
use mcad_db::plane::plane_of;
use mcad_db::{Entity, ObjectKind};
use mcad_dxf::reader::read_pairs;
use mcad_dxf::writer::{write_ascii, write_binary};
use mcad_dxf::{ascii, binary};

const FILE: &str = "0\r\nSECTION\r\n2\r\nENTITIES\r\n\
0\r\nCIRCLE\r\n8\r\n0\r\n10\r\n1.0\r\n20\r\n2.0\r\n30\r\n5.0\r\n40\r\n3.0\r\n210\r\n0.0\r\n220\r\n1.0\r\n230\r\n0.0\r\n\
0\r\nLWPOLYLINE\r\n8\r\n0\r\n90\r\n3\r\n70\r\n1\r\n38\r\n2.5\r\n10\r\n0.0\r\n20\r\n0.0\r\n10\r\n4.0\r\n20\r\n0.0\r\n10\r\n0.0\r\n20\r\n3.0\r\n210\r\n1.0\r\n220\r\n0.0\r\n230\r\n0.0\r\n\
0\r\nCIRCLE\r\n8\r\n0\r\n10\r\n0.0\r\n20\r\n0.0\r\n40\r\n1.0\r\n\
0\r\nENDSEC\r\n0\r\nEOF\r\n";

fn planes(db: &mcad_db::Database) -> Vec<([f64; 3], f64)> {
    db.objects()
        .filter_map(|o| match &o.kind {
            ObjectKind::Entity {
                geometry: g @ (Entity::Circle(_) | Entity::Polyline(_)),
                extra,
                ..
            } => {
                let p = plane_of(g, extra);
                Some((p.normal, p.elevation))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn a_file_with_object_planes_is_read_with_them() {
    let doc = read_pairs(&ascii::parse(FILE).expect("parse")).expect("read");
    let p = planes(&doc.db);
    assert_eq!(p.len(), 3);
    assert_eq!(p[0], ([0.0, 1.0, 0.0], 5.0));
    assert_eq!(p[1], ([1.0, 0.0, 0.0], 2.5));
    assert_eq!(p[2], ([0.0, 0.0, 1.0], 0.0));
}

#[test]
fn object_planes_survive_ascii_and_binary_round_trips() {
    let doc = read_pairs(&ascii::parse(FILE).expect("parse")).expect("read");
    let a = read_pairs(&ascii::parse(&write_ascii(&doc.db)).expect("parse")).expect("read");
    assert_eq!(diff(&doc.db, &a.db), vec![]);
    assert_eq!(planes(&doc.db), planes(&a.db));
    let b = read_pairs(&binary::parse(&write_binary(&doc.db)).expect("parse")).expect("read");
    assert_eq!(planes(&doc.db), planes(&b.db));
}
