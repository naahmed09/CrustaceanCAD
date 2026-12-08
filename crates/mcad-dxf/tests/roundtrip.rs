//! P1.7–P1.10 gates: read, write, re-read, and compare semantically. Byte output must be
//! deterministic, and the binary form must carry the same content as the ASCII form.
#![allow(clippy::expect_used)]

use mcad_db::diff::diff;
use mcad_db::{Database, Entity, ObjectKind, TableKind};
use mcad_dxf::ascii;
use mcad_dxf::binary;
use mcad_dxf::pairs::Pair;
use mcad_dxf::reader::arc_geometry;
use mcad_dxf::reader::read_pairs;
use mcad_dxf::writer::{to_pairs, write_ascii, write_binary};
use mcad_geom::{Circle2, LineSeg, Point2};
use proptest::prelude::*;

const SAMPLE: &str = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1009\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n0\nLAYER\n5\n10\n2\nWalls\n62\n3\n0\nENDTAB\n0\nENDSEC\n\
0\nSECTION\n2\nENTITIES\n\
0\nLINE\n5\n20\n8\nWalls\n10\n0.1\n20\n0\n11\n10.25\n21\n5\n\
0\nCIRCLE\n5\n21\n8\nWalls\n10\n1\n20\n2\n40\n3.5\n\
0\nARC\n5\n22\n8\n0\n10\n0\n20\n0\n40\n2\n50\n30\n51\n120\n\
0\nTEXT\n5\n23\n8\n0\n10\n4\n20\n4\n40\n2.5\n1\nHello\n\
0\nPOINT\n5\n24\n8\n0\n10\n7\n20\n8\n30\n0\n\
0\nENDSEC\n\
0\nSECTION\n2\nOBJECTS\n\
0\nDICTIONARY\n5\n30\n330\n0\n3\nACAD_GROUP\n350\n31\n\
0\nXRECORD\n5\n31\n330\n30\n1\nnote\n70\n9\n\
0\nENDSEC\n0\nEOF\n";

fn sample_document() -> mcad_dxf::reader::Document {
    let pairs = ascii::parse(SAMPLE).expect("sample parses");
    read_pairs(&pairs).expect("sample reads")
}

#[test]
fn sample_reads_entities_tables_and_objects() {
    let doc = sample_document();
    assert!(doc.report.warnings.is_empty(), "{:?}", doc.report.warnings);
    assert_eq!(
        doc.report.unknown_objects, 0,
        "POINT is modelled since P11.8"
    );
    assert!(doc.db.table_lookup(TableKind::Layer, "walls").is_some());
    assert!(doc.db.audit().is_clean());
    assert_eq!(doc.db.header().len(), 2);
}

#[test]
fn ascii_round_trip_is_semantically_equal_and_deterministic() {
    let doc = sample_document();
    let text1 = write_ascii(&doc.db);
    let text2 = write_ascii(&doc.db);
    assert_eq!(text1, text2, "same database must write the same bytes");
    let again = read_pairs(&ascii::parse(&text1).expect("parse")).expect("read");
    assert_eq!(diff(&doc.db, &again.db), vec![]);
    assert_eq!(write_ascii(&again.db), text1, "second write is identical");
}

#[test]
fn binary_round_trip_carries_the_same_content() {
    let doc = sample_document();
    let bytes = write_binary(&doc.db);
    let pairs = binary::parse(&bytes).expect("binary parses");
    let again = read_pairs(&pairs).expect("read");
    assert_eq!(diff(&doc.db, &again.db), vec![]);
}

#[test]
fn binary_and_ascii_pairs_agree_on_the_sample() {
    let doc = sample_document();
    let from_text: Vec<Pair> = ascii::parse(&write_ascii(&doc.db)).expect("parse");
    let from_bytes: Vec<Pair> = binary::parse(&write_binary(&doc.db)).expect("parse");
    assert_eq!(from_text, from_bytes);
    assert_eq!(from_text, to_pairs(&doc.db));
}

#[test]
fn seed_corpus_files_round_trip() {
    for name in ["empty.dxf", "one-line.dxf"] {
        let path = format!(
            "{}/../../tests/corpus/seed/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        let text = std::fs::read_to_string(&path).expect("seed file");
        let doc = read_pairs(&ascii::parse(&text).expect("parse")).expect("read");
        let again = read_pairs(&ascii::parse(&write_ascii(&doc.db)).expect("parse")).expect("read");
        assert_eq!(diff(&doc.db, &again.db), vec![], "{name}");
    }
}

fn line_kind(x: f64, y: f64, layer: &str) -> ObjectKind {
    ObjectKind::Entity {
        geometry: Entity::Line(LineSeg {
            a: Point2::new(x, y),
            b: Point2::new(y, x),
        }),
        layer: layer.to_string(),
        extra: vec![],
    }
}

proptest! {
    #[test]
    fn random_documents_round_trip_both_forms(
        items in prop::collection::vec((-1.0e6..1.0e6f64, -1.0e6..1.0e6f64, 0.001..1.0e4f64, 0u8..3), 0..30),
    ) {
        let mut db = Database::new();
        for (i, (x, y, r, kind)) in items.iter().enumerate() {
            let kind = match kind {
                0 => line_kind(*x, *y, "0"),
                1 => ObjectKind::Entity {
                    geometry: Entity::Circle(Circle2 { center: Point2::new(*x, *y), radius: *r }),
                    layer: "Walls".into(),
                    extra: vec![(62, mcad_db::RawValue::Int(i as i64))],
                },
                _ => ObjectKind::Entity {
                    geometry: Entity::Arc {
                        arc: arc_geometry(Point2::new(*x, *y), *r, *x, *y),
                        start_deg: *x,
                        end_deg: *y,
                    },
                    layer: "0".into(),
                    extra: vec![],
                },
            };
            db.insert(kind, None).expect("insert");
        }
        let text = write_ascii(&db);
        let from_text = read_pairs(&ascii::parse(&text).expect("parse")).expect("read");
        prop_assert_eq!(diff(&db, &from_text.db), vec![]);
        let bytes = write_binary(&db);
        let from_bytes = read_pairs(&binary::parse(&bytes).expect("parse")).expect("read");
        prop_assert_eq!(diff(&db, &from_bytes.db), vec![]);
    }

    #[test]
    fn garbage_input_never_panics(bytes in prop::collection::vec(any::<u8>(), 0..400)) {
        let _ = binary::parse(&bytes);
        let text = String::from_utf8_lossy(&bytes);
        if let Ok(pairs) = ascii::parse(&text) {
            let _ = read_pairs(&pairs);
        }
    }
}
