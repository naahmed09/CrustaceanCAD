//! End-to-end tests for the headless session: script, save, reopen, query.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use crustacean_cli::{Format, Headless};

fn tmp(name: &str) -> String {
    let dir = std::env::temp_dir().join(format!("crustacean-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name).to_string_lossy().into_owned()
}

const SCRIPT: &str = "LINE\n0,0\n10,0\n10,5\n<enter>\nCIRCLE\n5,5\n3\n";

#[test]
fn script_draws_and_round_trips_through_dxf_and_dwg() {
    let mut h = Headless::new();
    let report = h.run_script(SCRIPT);
    assert!(report.is_clean(), "{report:?}");
    let s = h.summary();
    assert_eq!(s.entities.get("LINE"), Some(&2));
    assert_eq!(s.entities.get("CIRCLE"), Some(&1));
    for name in ["rt.dxf", "rt.dwg"] {
        let path = tmp(name);
        h.save(&path).unwrap();
        let mut again = Headless::new();
        again.open(&path).unwrap();
        assert_eq!(again.summary().total(), 3, "{name}");
    }
}

#[test]
fn pdf_export_writes_a_pdf() {
    let mut h = Headless::new();
    h.run_script(SCRIPT);
    let path = tmp("out.pdf");
    h.save(&path).unwrap();
    assert!(std::fs::read(&path).unwrap().starts_with(b"%PDF"));
}

#[test]
fn unknown_commands_and_unfinished_commands_are_reported() {
    let mut h = Headless::new();
    let r = h.run_script("NOSUCHTHING");
    assert!(!r.is_clean());
    assert_eq!(r.errors.len(), 1);
    let r = h.run_script("LINE\n1,1");
    assert!(r.unfinished.is_some());
    // The unfinished command was cancelled, so the next script starts clean.
    assert!(h.run_script("CIRCLE\n0,0\n1").is_clean());
}

#[test]
fn entity_query_filters_by_type_and_layer() {
    let mut h = Headless::new();
    h.run_script(SCRIPT);
    assert_eq!(h.entities(Some("line"), None, 10).len(), 2);
    assert_eq!(h.entities(None, Some("nope"), 10).len(), 0);
    assert_eq!(h.entities(None, None, 1).len(), 1);
}

#[test]
fn bad_inputs_are_errors() {
    assert!(Format::from_path("x.png").is_err());
    assert!(Headless::new().open("/nonexistent/file.dxf").is_err());
}
