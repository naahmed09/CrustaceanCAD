//! Tests for the sheet set model (P11.4, partial).
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::collections::BTreeMap;

use mcad_plot::PageSetup;
use mcad_plot::publish::{Sheet, publish};
use mcad_plot::sheetset::{HEADER, SheetSet, SheetSetError};

fn sample() -> SheetSet {
    let mut set = SheetSet::new();
    set.add("A-101", "Ground floor plan", "floor1.dxf", "Plan")
        .expect("add A-101");
    set.add("A-102", "First floor plan", "floor2.dxf", "Plan")
        .expect("add A-102");
    set.add("S-201", "Section", "sections.dxf", "Sheet")
        .expect("add S-201");
    set
}

fn numbers(set: &SheetSet) -> Vec<&str> {
    set.sheets().iter().map(|s| s.number.as_str()).collect()
}

#[test]
fn add_keeps_order_and_trims() {
    let mut set = SheetSet::new();
    set.add("  A-1 ", " Title ", " f.dxf ", " Plan ")
        .expect("add");
    let s = &set.sheets()[0];
    assert_eq!(s.number, "A-1");
    assert_eq!(s.title, "Title");
    assert_eq!(s.drawing, "f.dxf");
    assert_eq!(s.layout, "Plan");
    assert_eq!(numbers(&sample()), ["A-101", "A-102", "S-201"]);
}

#[test]
fn add_refuses_blank_fields() {
    let mut set = SheetSet::new();
    assert_eq!(
        set.add("  ", "t", "f.dxf", "Plan"),
        Err(SheetSetError::Blank("sheet number"))
    );
    assert_eq!(
        set.add("A-1", "t", " ", "Plan"),
        Err(SheetSetError::Blank("drawing"))
    );
    assert_eq!(
        set.add("A-1", "t", "f.dxf", ""),
        Err(SheetSetError::Blank("layout"))
    );
    assert!(set.sheets().is_empty());
}

#[test]
fn add_refuses_bad_numbers() {
    let mut set = SheetSet::new();
    for bad in ["A/1", "A:1", "A*1", "A?", "A\"1", "A<1>", "A|1", "A\n1"] {
        assert_eq!(
            set.add(bad, "t", "f.dxf", "Plan"),
            Err(SheetSetError::BadNumber(bad.to_string())),
            "{bad:?} should be refused"
        );
    }
    assert!(set.sheets().is_empty());
}

#[test]
fn duplicate_numbers_are_refused_without_regard_to_case() {
    let mut set = sample();
    assert_eq!(
        set.add("a-101", "Other", "x.dxf", "Plan"),
        Err(SheetSetError::DuplicateNumber("a-101".to_string()))
    );
    assert_eq!(set.sheets().len(), 3);
}

#[test]
fn separator_in_title_is_refused() {
    let mut set = SheetSet::new();
    assert_eq!(
        set.add("A-1", "Plan | north", "f.dxf", "Plan"),
        Err(SheetSetError::SeparatorInTitle("Plan | north".to_string()))
    );
    set.add("A-1", "Plan", "f.dxf", "Plan").expect("add");
    assert_eq!(
        set.set_title("A-1", "x|y"),
        Err(SheetSetError::SeparatorInTitle("x|y".to_string()))
    );
    assert_eq!(set.get("A-1").expect("sheet").title, "Plan");
}

#[test]
fn move_to_reorders_and_checks_bounds() {
    let mut set = sample();
    set.move_to("s-201", 0).expect("move");
    assert_eq!(numbers(&set), ["S-201", "A-101", "A-102"]);
    assert_eq!(set.move_to("A-101", 3), Err(SheetSetError::BadPosition(3)));
    assert_eq!(
        set.move_to("Z-9", 0),
        Err(SheetSetError::UnknownSheet("Z-9".to_string()))
    );
    assert_eq!(numbers(&set), ["S-201", "A-101", "A-102"]);
}

#[test]
fn set_title_and_remove() {
    let mut set = sample();
    set.set_title("A-102", "  Level 1  ").expect("set title");
    assert_eq!(set.get("a-102").expect("sheet").title, "Level 1");
    assert_eq!(
        set.set_title("Z-9", "t"),
        Err(SheetSetError::UnknownSheet("Z-9".to_string()))
    );
    assert!(set.remove("A-101"));
    assert!(!set.remove("A-101"));
    assert_eq!(numbers(&set), ["A-102", "S-201"]);
    assert!(set.get("A-101").is_none());
}

#[test]
fn missing_drawings_lists_each_once_in_order() {
    let mut set = sample();
    set.add("A-103", "Roof", "missing.dxf", "Plan")
        .expect("add");
    set.add("A-104", "Roof again", "Missing.dxf", "Plan")
        .expect("add");
    let missing = set.missing_drawings(&["FLOOR1.dxf", "floor2.dxf"]);
    assert_eq!(missing, ["sections.dxf", "missing.dxf"]);
    assert!(
        set.missing_drawings(&["floor1.dxf", "floor2.dxf", "sections.dxf", "missing.dxf"])
            .is_empty()
    );
}

#[test]
fn text_round_trip() {
    let set = sample();
    let text = set.to_text();
    assert!(text.starts_with(HEADER));
    assert!(text.contains("SHEET A-101 | Ground floor plan | floor1.dxf | Plan\n"));
    let back = SheetSet::from_text(&text).expect("parse");
    assert_eq!(back, set);
    assert_eq!(back.to_text(), text);
}

#[test]
fn text_allows_comments_blank_lines_and_empty_titles() {
    let text = "# CrustaceanCAD sheet set v1\n\n# a comment\nSHEET A-1 |  | f.dxf | Plan\n  \n";
    let set = SheetSet::from_text(text).expect("parse");
    assert_eq!(numbers(&set), ["A-1"]);
    assert_eq!(set.sheets()[0].title, "");
}

#[test]
fn parse_errors_carry_line_numbers() {
    let cases: [(&str, usize); 4] = [
        ("# header\nSHEET A-1 | t | f.dxf | Plan\nNOTSHEET x\n", 3),
        ("# header\n\nSHEET A-1 | t | f.dxf\n", 3),
        (
            "SHEET A-1 | t | f.dxf | Plan\nSHEET A-1 | t | f.dxf | Plan\n",
            2,
        ),
        ("SHEET A-1 | a | b | c | d\n", 1),
    ];
    for (text, line) in cases {
        match SheetSet::from_text(text) {
            Err(SheetSetError::Parse { line: got, .. }) => {
                assert_eq!(got, line, "wrong line for {text:?}");
            }
            other => panic!("expected a parse error for {text:?}, got {other:?}"),
        }
    }
}

#[test]
fn publish_list_names_sheets_and_uses_layout_setups() {
    let set = sample();
    let mut setups = BTreeMap::new();
    setups.insert("Plan".to_string(), PageSetup::new("ISO A1"));
    setups.insert("Sheet".to_string(), PageSetup::new("ISO A3"));
    let list = set.publish_list(&setups).expect("list");
    let names: Vec<&str> = list.sheets().iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "A-101 - Ground floor plan",
            "A-102 - First floor plan",
            "S-201 - Section"
        ]
    );
    assert_eq!(list.sheets()[2].setup.name, "ISO A3");
}

#[test]
fn publish_list_uses_number_alone_for_blank_title() {
    let mut set = SheetSet::new();
    set.add("A-1", "", "f.dxf", "Plan").expect("add");
    let mut setups = BTreeMap::new();
    setups.insert("Plan".to_string(), PageSetup::new("p"));
    let list = set.publish_list(&setups).expect("list");
    assert_eq!(list.sheets()[0].name, "A-1");
}

#[test]
fn publish_list_refuses_missing_setup() {
    let set = sample();
    let mut setups = BTreeMap::new();
    setups.insert("Plan".to_string(), PageSetup::new("p"));
    assert_eq!(
        set.publish_list(&setups),
        Err(SheetSetError::MissingSetup("Sheet".to_string()))
    );
}

#[test]
fn publish_writes_named_outputs_and_suffixes_duplicates() {
    let mut set = SheetSet::new();
    // "A - x" from number A and title x, and "A - x" again from the number alone.
    set.add("A", "x", "f.dxf", "Plan").expect("add");
    set.add("A - x", "", "f.dxf", "Plan").expect("add");
    set.add("A-101", "Ground floor plan", "floor1.dxf", "Plan")
        .expect("add");
    let mut setups = BTreeMap::new();
    setups.insert("Plan".to_string(), PageSetup::new("p"));
    let list = set.publish_list(&setups).expect("list");

    let mut out = BTreeMap::new();
    let report = publish(&list, "pdf", &mut out, |sheet: &Sheet| {
        Ok(format!("%PDF {}", sheet.name).into_bytes())
    });
    assert!(report.is_clean());
    assert_eq!(
        report.written,
        ["A - x.pdf", "A - x-2.pdf", "A-101 - Ground floor plan.pdf"]
    );
    assert_eq!(
        out.get("A-101 - Ground floor plan.pdf").map(Vec::as_slice),
        Some(b"%PDF A-101 - Ground floor plan".as_slice())
    );
}

#[test]
fn publish_reports_failed_sheets_and_carries_on() {
    let set = sample();
    let mut setups = BTreeMap::new();
    setups.insert("Plan".to_string(), PageSetup::new("p"));
    setups.insert("Sheet".to_string(), PageSetup::new("p"));
    let list = set.publish_list(&setups).expect("list");
    let mut out = BTreeMap::new();
    let report = publish(&list, "pdf", &mut out, |sheet: &Sheet| {
        if sheet.name.starts_with("A-102") {
            Err("drawing not found".to_string())
        } else {
            Ok(vec![1])
        }
    });
    assert!(!report.is_clean());
    assert_eq!(report.written.len(), 2);
    assert_eq!(
        report.failed,
        [(
            "A-102 - First floor plan".to_string(),
            "drawing not found".to_string()
        )]
    );
}
