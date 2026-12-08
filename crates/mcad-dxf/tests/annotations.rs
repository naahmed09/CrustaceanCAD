//! HATCH and MTEXT in DXF: written from the annotation record and read back into one. Our own
//! output only; the layouts follow the DXF reference but are not checked against other programs.
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use mcad_db::{AnnotShape, Annotation, Database, Entity, ObjectKind};
use mcad_dxf::ascii;
use mcad_dxf::binary;
use mcad_dxf::reader::read_pairs;
use mcad_dxf::writer::{write_ascii, write_binary};
use mcad_geom::{LineSeg, Point2};

fn p(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

fn sample() -> Database {
    let mut db = Database::new();
    let hatch = db
        .insert(
            ObjectKind::Annotation(Annotation {
                layer: "HATCHES".into(),
                shape: AnnotShape::Hatch {
                    loops: vec![
                        vec![p(0.0, 0.0), p(10.0, 0.0), p(10.0, 10.0), p(0.0, 10.0)],
                        vec![p(4.0, 4.0), p(6.0, 4.0), p(6.0, 6.0), p(4.0, 6.0)],
                    ],
                    pattern: "ANSI31".into(),
                    scale: 2.0,
                    angle_deg: 15.0,
                },
            }),
            None,
        )
        .expect("hatch");
    // A drawn entity of the hatch: left out of the file, because the HATCH draws it.
    db.insert(
        ObjectKind::Entity {
            geometry: Entity::Line(LineSeg {
                a: p(0.0, 0.0),
                b: p(1.0, 1.0),
            }),
            layer: "HATCHES".into(),
            extra: Vec::new(),
        },
        Some(hatch),
    )
    .expect("child");
    db.insert(
        ObjectKind::Annotation(Annotation {
            layer: "0".into(),
            shape: AnnotShape::Hatch {
                loops: vec![vec![p(0.0, 0.0), p(2.0, 0.0), p(1.0, 2.0)]],
                pattern: "SOLID".into(),
                scale: 1.0,
                angle_deg: 0.0,
            },
        }),
        None,
    )
    .expect("solid");
    let long = "word ".repeat(120);
    db.insert(
        ObjectKind::Annotation(Annotation {
            layer: "NOTES".into(),
            shape: AnnotShape::MText {
                at: p(5.0, 20.0),
                width: 30.0,
                height: 2.5,
                text: format!("{long}\\Pend"),
            },
        }),
        None,
    )
    .expect("mtext");
    // An annotation without its own DXF entity: its drawn entities go out as plain entities.
    let table = db
        .insert(
            ObjectKind::Annotation(Annotation {
                layer: "0".into(),
                shape: AnnotShape::MLeader {
                    arrow: p(0.0, 0.0),
                    landing: p(5.0, 5.0),
                    text: "n".into(),
                    height: 1.0,
                },
            }),
            None,
        )
        .expect("mleader");
    db.insert(
        ObjectKind::Entity {
            geometry: Entity::Line(LineSeg {
                a: p(0.0, 0.0),
                b: p(5.0, 5.0),
            }),
            layer: "0".into(),
            extra: Vec::new(),
        },
        Some(table),
    )
    .expect("leader line");
    db
}

fn annotations(db: &Database) -> Vec<Annotation> {
    db.objects()
        .filter_map(|r| match &r.kind {
            ObjectKind::Annotation(a) => Some(a.clone()),
            _ => None,
        })
        .collect()
}

fn check(db: &Database) {
    let found = annotations(db);
    assert_eq!(found.len(), 3, "two hatches and one mtext come back");
    let mut want = annotations(&sample());
    want.retain(|a| a.shape.has_dxf_entity());
    for a in &want {
        assert!(found.contains(a), "missing {a:?}");
    }
    // The hatch's drawn line is not in the file; the leader's line is, as a plain line.
    let lines: Vec<_> = db
        .objects()
        .filter_map(|r| match &r.kind {
            ObjectKind::Entity {
                geometry: Entity::Line(l),
                ..
            } => Some(*l),
            _ => None,
        })
        .collect();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].b, p(5.0, 5.0));
}

#[test]
fn hatch_and_mtext_round_trip_in_ascii() {
    let text = write_ascii(&sample());
    assert!(text.contains("AcDbHatch") && text.contains("AcDbMText"));
    let doc = read_pairs(&ascii::parse(&text).expect("parse")).expect("read");
    check(&doc.db);
    assert_eq!(doc.report.unknown_objects, 0);
}

#[test]
fn hatch_and_mtext_round_trip_in_binary() {
    let bytes = write_binary(&sample());
    let doc = read_pairs(&binary::parse(&bytes).expect("parse")).expect("read");
    check(&doc.db);
}

#[test]
fn a_hatch_with_edge_path_boundaries_is_read() {
    // A boundary made of four line edges and an unknown pattern name kept as unknown.
    let edges = "92\r\n1\r\n93\r\n4\r\n\
        72\r\n1\r\n10\r\n0.0\r\n20\r\n0.0\r\n11\r\n4.0\r\n21\r\n0.0\r\n\
        72\r\n1\r\n10\r\n4.0\r\n20\r\n0.0\r\n11\r\n4.0\r\n21\r\n4.0\r\n\
        72\r\n1\r\n10\r\n4.0\r\n20\r\n4.0\r\n11\r\n0.0\r\n21\r\n4.0\r\n\
        72\r\n1\r\n10\r\n0.0\r\n20\r\n4.0\r\n11\r\n0.0\r\n21\r\n0.0\r\n97\r\n0\r\n";
    let make = |name: &str| {
        format!(
            "0\r\nSECTION\r\n2\r\nENTITIES\r\n0\r\nHATCH\r\n8\r\n0\r\n2\r\n{name}\r\n70\r\n0\r\n91\r\n1\r\n{edges}75\r\n0\r\n76\r\n1\r\n52\r\n0.0\r\n41\r\n1.0\r\n0\r\nENDSEC\r\n0\r\nEOF\r\n"
        )
    };
    let doc = read_pairs(&ascii::parse(&make("LINE")).expect("parse")).expect("read");
    let found = annotations(&doc.db);
    assert!(
        matches!(&found[0].shape, AnnotShape::Hatch { loops, pattern, .. }
        if loops[0].len() == 4 && pattern == "LINE")
    );
    let odd = read_pairs(&ascii::parse(&make("MYPATTERN")).expect("parse")).expect("read");
    assert!(annotations(&odd.db).is_empty());
    assert_eq!(odd.report.unknown_objects, 1);
}
