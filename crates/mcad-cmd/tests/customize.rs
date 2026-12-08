//! Customization (P11.2): alias editing and checks, the text format round trip, and import of an
//! alias list with per-line errors. The sample files are written for this project.

use mcad_cmd::customize::{Customization, CustomizeError, HEADER};
use proptest::prelude::*;

const KNOWN: &[&str] = &[
    "LINE", "CIRCLE", "ARC", "MOVE", "COPY", "ROTATE", "SCALE", "MIRROR", "TEXT", "LAYER", "BLOCK",
    "INSERT",
];

#[test]
fn an_alias_resolves_case_insensitively_and_is_stored_upper_case() {
    let mut c = Customization::new();
    c.add_alias("ll", "line", KNOWN).expect("add");
    assert_eq!(c.resolve("LL"), Some("LINE"));
    assert_eq!(c.resolve("Ll"), Some("LINE"));
    assert_eq!(c.resolve("CC"), None);
}

#[test]
fn an_alias_to_an_unknown_command_is_refused() {
    let mut c = Customization::new();
    assert_eq!(
        c.add_alias("TR", "TRIM", KNOWN).unwrap_err(),
        CustomizeError::UnknownCommand("TRIM".to_string())
    );
    assert!(c.is_empty());
}

#[test]
fn an_alias_that_is_a_command_name_is_refused() {
    let mut c = Customization::new();
    assert_eq!(
        c.add_alias("circle", "ARC", KNOWN).unwrap_err(),
        CustomizeError::Conflict("CIRCLE".to_string())
    );
}

#[test]
fn bad_alias_names_are_refused() {
    let mut c = Customization::new();
    for bad in [
        "",
        "   ",
        "1LINE",
        "LINE-X",
        "A B",
        "THIS_NAME_IS_FAR_TOO_LONG",
    ] {
        assert!(
            matches!(
                c.add_alias(bad, "LINE", KNOWN),
                Err(CustomizeError::BadAlias(_))
            ),
            "{bad:?} should be refused"
        );
    }
    assert!(c.is_empty());
}

#[test]
fn remove_reports_whether_the_alias_was_there() {
    let mut c = Customization::new();
    c.add_alias("LL", "LINE", KNOWN).expect("add");
    assert!(c.remove_alias("ll"));
    assert!(!c.remove_alias("LL"));
    assert_eq!(c.resolve("LL"), None);
}

#[test]
fn the_text_format_round_trips_in_alias_order() {
    let mut c = Customization::new();
    c.add_alias("CC", "CIRCLE", KNOWN).expect("add");
    c.add_alias("LL", "LINE", KNOWN).expect("add");
    let text = c.to_text();
    assert!(text.starts_with(HEADER));
    assert!(text.contains("ALIAS CC CIRCLE\nALIAS LL LINE\n"));
    let back = Customization::from_text(&text, KNOWN).expect("read back");
    assert_eq!(back, c);
}

#[test]
fn a_bad_line_in_the_text_format_is_reported_with_its_number() {
    let text = format!("{HEADER}\n\nALIAS LL LINE\nALIAS XX TRIM\n");
    match Customization::from_text(&text, KNOWN) {
        Err(CustomizeError::Parse { line, .. }) => assert_eq!(line, 4),
        other => panic!("expected a parse error at line 4, got {other:?}"),
    }
}

#[test]
fn a_wrong_keyword_or_field_count_is_a_parse_error() {
    assert!(matches!(
        Customization::from_text("BIND LL LINE\n", KNOWN),
        Err(CustomizeError::Parse { line: 1, .. })
    ));
    assert!(matches!(
        Customization::from_text("ALIAS LL\n", KNOWN),
        Err(CustomizeError::Parse { line: 1, .. })
    ));
}

#[test]
fn an_alias_list_import_keeps_good_lines_and_reports_the_rest() {
    // A sample written for this project, in the comma-separated style.
    let sample = "\
; CrustaceanCAD sample alias list
LL, LINE            ; a plain alias
CC, *CIRCLE         ; a repeating command, the star is ignored
XX, TRIM            ; not a known command
bad line with no comma
LL2, MOVE
CIRCLE, ARC         ; would hide a command name
";
    let report = Customization::import_alias_list(sample, KNOWN);
    assert_eq!(report.imported.resolve("LL"), Some("LINE"));
    assert_eq!(report.imported.resolve("CC"), Some("CIRCLE"));
    assert_eq!(report.imported.resolve("LL2"), Some("MOVE"));
    assert_eq!(report.imported.len(), 3);
    let lines: Vec<usize> = report.errors.iter().map(|(n, _)| *n).collect();
    assert_eq!(lines, vec![4, 5, 7]);
    assert!(matches!(
        report.errors[0].1,
        CustomizeError::UnknownCommand(_)
    ));
    assert!(matches!(report.errors[1].1, CustomizeError::Parse { .. }));
    assert!(matches!(report.errors[2].1, CustomizeError::Conflict(_)));
}

#[test]
fn an_empty_or_comment_only_import_is_empty() {
    let report = Customization::import_alias_list("; nothing here\n\n", KNOWN);
    assert!(report.imported.is_empty());
    assert!(report.errors.is_empty());
}

proptest! {
    /// Any set of valid aliases to known commands survives the text round trip.
    #[test]
    fn random_customizations_round_trip(pairs in proptest::collection::vec(("[A-Z][A-Z0-9_]{0,7}", 0usize..KNOWN.len()), 0..12)) {
        let mut c = Customization::new();
        for (alias, idx) in &pairs {
            // Aliases that collide with a command name are refused, and that is fine here.
            let _ = c.add_alias(alias, KNOWN[*idx], KNOWN);
        }
        let back = Customization::from_text(&c.to_text(), KNOWN).expect("round trip");
        prop_assert_eq!(back, c);
    }
}
