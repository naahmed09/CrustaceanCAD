//! Matrix gate (P11.7): `docs/COMPATIBILITY.md` must use only the allowed status values, and
//! every row that is not `none` must name its tests.
#![allow(clippy::expect_used, clippy::panic)]

const MATRIX: &str = include_str!("../../../docs/COMPATIBILITY.md");
const STATUSES: [&str; 5] = ["none", "read", "write", "round-trip", "edit"];

/// The table rows, as (feature, status, tests), without the header and separator lines.
fn rows() -> Vec<(String, String, String)> {
    MATRIX
        .lines()
        .filter(|l| l.starts_with('|'))
        .skip(2)
        .map(|l| {
            let cells: Vec<&str> = l.trim_matches('|').split('|').map(str::trim).collect();
            assert_eq!(cells.len(), 5, "row must have five cells: {l}");
            (
                cells[0].to_string(),
                cells[2].to_string(),
                cells[3].to_string(),
            )
        })
        .collect()
}

#[test]
fn every_status_is_an_allowed_value() {
    let rows = rows();
    assert!(
        rows.len() > 40,
        "matrix parse looks wrong: {} rows",
        rows.len()
    );
    for (feature, status, _) in &rows {
        assert!(
            STATUSES.contains(&status.as_str()),
            "{feature}: unknown status {status:?}"
        );
    }
}

#[test]
fn every_non_none_row_names_its_tests() {
    for (feature, status, tests) in rows() {
        if status != "none" {
            assert!(
                !tests.is_empty() && tests != "—",
                "{feature}: status {status} needs tests"
            );
        }
    }
}

#[test]
fn no_row_claims_validation_against_reference() {
    // Validation needs real files and reference applications, which the repository does not have.
    for (feature, status, _) in rows() {
        assert!(
            !matches!(status.as_str(), "validated" | "reference"),
            "{feature}: validated statuses are not possible yet"
        );
    }
}
