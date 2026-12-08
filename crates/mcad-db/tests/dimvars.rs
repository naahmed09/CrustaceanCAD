//! The DIM* variable table (P11.9, partial). Names and defaults are ours, from the public DXF
//! conventions as we know them, and are not checked against a reference application.
#![allow(clippy::expect_used, clippy::panic)]

use mcad_db::dimstyle::{DIM_VARS, DimKind, parse_value, var};
use std::collections::BTreeSet;

#[test]
fn names_are_unique_and_use_the_dim_prefix() {
    let mut seen = BTreeSet::new();
    for v in DIM_VARS {
        assert!(v.name.starts_with("DIM"), "{} lacks the DIM prefix", v.name);
        assert!(seen.insert(v.name), "{} is listed twice", v.name);
    }
    assert!(
        DIM_VARS.len() >= 60,
        "expected the wider set, got {}",
        DIM_VARS.len()
    );
}

#[test]
fn every_default_parses_as_its_kind() {
    for v in DIM_VARS {
        let kind = v.kind;
        if kind == DimKind::Text {
            continue;
        }
        parse_value(kind, v.default)
            .unwrap_or_else(|e| panic!("{} default {:?}: {e}", v.name, v.default));
    }
}

#[test]
fn lookup_ignores_case_and_rejects_unknown_names() {
    assert!(var("dimasz").is_some());
    assert!(var("DIMNOPE").is_none());
}
