//! Constraint and parameter records (kept as XRECORDs) survive a DXF write and read, in both
//! the ASCII and the binary form.
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use mcad_db::{Database, ObjectKind, RawValue};
use mcad_dxf::reader::read_pairs;
use mcad_dxf::writer::{write_ascii, write_binary};
use mcad_dxf::{ascii, binary};

fn s(t: &str) -> RawValue {
    RawValue::Str(t.to_string())
}

fn records() -> Vec<Vec<(i32, RawValue)>> {
    vec![
        vec![
            (2, s("MCAD_CONSTRAINT")),
            (3, s("DISTANCE")),
            (1, s("d1")),
            (4, s("width / 2 + 5")),
            (90, RawValue::Int(27)),
            (91, RawValue::Int(0)),
            (90, RawValue::Int(27)),
            (91, RawValue::Int(1)),
            (40, RawValue::Real(12.5)),
        ],
        vec![
            (2, s("MCAD_CONSTRAINT")),
            (3, s("TANGENT")),
            (90, RawValue::Int(30)),
            (91, RawValue::Int(-1)),
            (90, RawValue::Int(31)),
            (91, RawValue::Int(-1)),
            (40, RawValue::Real(1.0)),
            (41, RawValue::Real(-1.0)),
        ],
        vec![(2, s("MCAD_PARAM")), (1, s("width")), (4, s("40"))],
    ]
}

fn xrecords(db: &Database) -> Vec<Vec<(i32, RawValue)>> {
    db.objects()
        .filter_map(|o| match &o.kind {
            ObjectKind::Xrecord(raw) => Some(raw.clone()),
            _ => None,
        })
        .collect()
}

fn sample() -> Database {
    let mut db = Database::new();
    for r in records() {
        db.insert(ObjectKind::Xrecord(r), None).expect("insert");
    }
    db
}

#[test]
fn constraint_records_round_trip_in_ascii() {
    let text = write_ascii(&sample());
    let doc = read_pairs(&ascii::parse(&text).expect("parse")).expect("read");
    assert_eq!(xrecords(&doc.db), records());
}

#[test]
fn constraint_records_round_trip_in_binary() {
    let bytes = write_binary(&sample());
    let doc = read_pairs(&binary::parse(&bytes).expect("parse")).expect("read");
    assert_eq!(xrecords(&doc.db), records());
}
