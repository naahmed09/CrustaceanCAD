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
    // Annotations without a DXF entity of their own: kept as records, with their drawn entities
    // written as plain entities that a reader of this program leaves out.
    db.insert(
        ObjectKind::Annotation(Annotation {
            layer: "T".into(),
            shape: AnnotShape::Table {
                at: p(0.0, 0.0),
                col_widths: vec![10.0, 12.5],
                row_heights: vec![5.0, 6.0],
                cells: vec!["a".into(), String::new(), "c d".into(), "\\Pz".into()],
            },
        }),
        None,
    )
    .expect("table");
    db.insert(
        ObjectKind::Annotation(Annotation {
            layer: "D".into(),
            shape: AnnotShape::AngularDim {
                vertex: p(0.0, 0.0),
                first: p(10.0, 0.0),
                second: p(0.0, 10.0),
                arc_at: p(6.0, 6.0),
                height: 0.18,
            },
        }),
        None,
    )
    .expect("angular");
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
    let want = annotations(&sample());
    assert_eq!(found.len(), want.len(), "every annotation comes back");
    for a in &want {
        assert!(found.contains(a), "missing {a:?}");
    }
    // The drawn entities are in the file as plain entities, but a reader of this program leaves
    // them out, since each record draws them again.
    let drawn = db
        .objects()
        .filter(|r| matches!(r.kind, ObjectKind::Entity { .. }))
        .count();
    assert_eq!(drawn, 0);
}

#[test]
fn hatch_and_mtext_round_trip_in_ascii() {
    let text = write_ascii(&sample());
    assert!(text.contains("AcDbHatch") && text.contains("AcDbMText"));
    // A program that does not know the records still gets the plain geometry.
    assert!(text.matches("\r\nLINE\r\n").count() >= 1);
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

#[test]
fn a_table_whose_record_is_missing_stays_as_plain_entities() {
    let text = write_ascii(&sample());
    // Drop every XRECORD (and so every annotation record): the tagged entities must stay.
    let mut pairs = ascii::parse(&text).expect("parse");
    pairs.retain(|p| {
        !(p.code == 2 && matches!(&p.value, mcad_db::RawValue::Str(v) if v == "MCAD_ANNOTATION"))
    });
    let doc = read_pairs(&pairs).expect("read");
    // With the marker gone the records are plain XRECORDs, so no annotation is restored and the
    // entities that drew the leader stay in the drawing.
    assert!(
        annotations(&doc.db)
            .iter()
            .all(|a| a.shape.has_dxf_entity())
    );
    let lines = doc
        .db
        .objects()
        .filter(|r| {
            matches!(
                &r.kind,
                ObjectKind::Entity {
                    geometry: Entity::Line(_),
                    ..
                }
            )
        })
        .count();
    assert!(lines >= 1);
}
