#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]
//! Reads the redacted AC1032 corpus sample and checks it against its DXF export.

use mcad_db::{AnnotShape, Entity, ObjectKind};

fn sample() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/corpus/dwg/drawing-sample-ac1032.dwg"
    ))
    .unwrap_or_default()
}

#[test]
#[allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
fn reads_four_lines_and_one_text_like_the_dxf_export() {
    let (db, report) = mcad_dwg::read_dwg(&sample()).expect("sample opens");
    assert_eq!(report.version, "AC1032");
    assert_eq!(report.failed, 0, "{report:?}");
    let mut lines = Vec::new();
    let mut texts = Vec::new();
    for rec in db.objects() {
        if let ObjectKind::Entity {
            geometry, layer, ..
        } = &rec.kind
        {
            assert_eq!(layer, "0");
            match geometry {
                Entity::Line(l) => lines.push((l.a.x, l.a.y, l.b.x, l.b.y)),
                other => panic!("unexpected entity {other:?}"),
            }
        }
        if let ObjectKind::Annotation(a) = &rec.kind {
            assert_eq!(a.layer, "0");
            if let AnnotShape::MText {
                at, text, height, ..
            } = &a.shape
            {
                texts.push((at.x, at.y, text.clone(), *height));
            }
        }
    }
    assert_eq!(lines.len(), 4);
    let first = lines.first().copied().expect("a line");
    // From the DXF export: LINE 10/20 and 11/21 of the first entity.
    // The DXF export prints 16 significant digits; the DWG holds the full doubles.
    let want = (
        9.373707910331878,
        8.958847506685673,
        15.56513651463721,
        18.30734553936043,
    );
    for (got, want) in [
        (first.0, want.0),
        (first.1, want.1),
        (first.2, want.2),
        (first.3, want.3),
    ] {
        assert!((got - want).abs() < 1e-12, "{got} vs {want}");
    }
    assert_eq!(texts.len(), 1);
    let t = texts.first().expect("a text");
    assert_eq!(t.2, "NAS");
    assert!((t.0 - 11.68734703304944).abs() < 1e-12 && (t.1 - 6.678726071364278).abs() < 1e-12);
    assert!((t.3 - 0.2).abs() < 1e-12);
    assert!(report.unsupported.is_empty(), "{report:?}");
    assert_eq!(report.layers, 1);
}

#[test]
fn truncating_or_flipping_bytes_never_panics() {
    let bytes = sample();
    for cut in (0..bytes.len()).step_by(997) {
        let _ = mcad_dwg::read_dwg(bytes.get(..cut).unwrap_or(&[]));
    }
    for i in (0x80..bytes.len()).step_by(211) {
        let mut b = bytes.clone();
        if let Some(x) = b.get_mut(i) {
            *x ^= 0xA5;
        }
        let _ = mcad_dwg::read_dwg(&b);
    }
}

#[test]
fn container_round_trips_every_section() {
    use mcad_dwg::{container, write_container};
    let original = container::parse(&sample()).expect("parse");
    let small = [
        "AcDb:Preview",
        "AcDb:SummaryInfo",
        "AcDb:AppInfo",
        "AcDb:AppInfoHistory",
    ];
    let sections: Vec<(String, Vec<u8>, bool)> = original
        .sections
        .iter()
        .filter(|(n, _)| !n.is_empty())
        .map(|(n, d)| (n.clone(), d.clone(), !small.contains(&n.as_str())))
        .collect();
    let bytes = write_container::write("AC1032", original.codepage, &sections).expect("write");
    let again = container::parse(&bytes).expect("reparse");
    assert_eq!(again.version, "AC1032");
    for (name, data, _) in &sections {
        assert_eq!(again.sections.get(name), Some(data), "section {name}");
    }
    // The drawing itself still reads the same.
    let (db, _) = mcad_dwg::read_dwg(&bytes).expect("reads");
    assert_eq!(
        db.objects().count(),
        mcad_dwg::read_dwg(&sample())
            .expect("orig")
            .0
            .objects()
            .count()
    );
}

#[test]
fn written_drawing_reads_back() {
    use mcad_geom::{Circle2, LineSeg, Point2};
    let mut db = mcad_db::Database::new();
    db.insert(
        mcad_db::ObjectKind::TableRecord {
            table: mcad_db::TableKind::Layer,
            name: "WALLS".into(),
            color: 3,
        },
        None,
    )
    .expect("layer");
    let ents = [
        Entity::Line(LineSeg {
            a: Point2::new(0.0, 0.0),
            b: Point2::new(10.5, 3.25),
        }),
        Entity::Circle(Circle2 {
            center: Point2::new(5.0, 5.0),
            radius: 2.5,
        }),
        Entity::Point(Point2::new(1.0, 2.0)),
        Entity::Text {
            at: Point2::new(1.0, 1.0),
            value: "héllo".into(),
            height: 0.5,
            rotation_deg: 30.0,
        },
    ];
    for e in &ents {
        db.insert(
            mcad_db::ObjectKind::Entity {
                geometry: e.clone(),
                layer: "WALLS".into(),
                extra: vec![],
            },
            None,
        )
        .expect("entity");
    }
    let (bytes, report) = mcad_dwg::write::write_dwg(&db).expect("writes");
    assert_eq!(report.entities, 4, "{report:?}");
    assert_eq!(report.layers, 1);
    let (back, rep) = mcad_dwg::read_dwg(&bytes).expect("reads back");
    assert_eq!(rep.failed, 0, "{rep:?}");
    assert!(rep.unsupported.is_empty(), "{rep:?}");
    let mut got: Vec<(String, Entity)> = back
        .objects()
        .filter_map(|r| match &r.kind {
            ObjectKind::Entity {
                geometry, layer, ..
            } => Some((layer.clone(), geometry.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(got.len(), 4);
    for (layer, _) in &got {
        assert_eq!(layer, "WALLS");
    }
    got.sort_by(|a, b| format!("{:?}", a.1).cmp(&format!("{:?}", b.1)));
    for e in &ents {
        assert!(
            got.iter().any(|(_, g)| match (g, e) {
                (
                    Entity::Text {
                        value: a,
                        rotation_deg: ra,
                        ..
                    },
                    Entity::Text {
                        value: b,
                        rotation_deg: rb,
                        ..
                    },
                ) => a == b && (ra - rb).abs() < 1e-9,
                _ => g == e,
            }),
            "missing {e:?}"
        );
    }
}
