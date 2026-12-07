//! Runs the routine corpus in `corpus/`. Each `.lsp` file has an entry in `MANIFEST.txt` with
//! its license and status, and an `.out` file with the expected `princ` output (for a
//! `supported` routine) or the expected error message (for an `error` routine).

use std::collections::HashMap;
use std::path::PathBuf;

use mcad_lisp::Interp;

fn corpus_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("corpus")
}

/// Name to (license, status), from the manifest.
fn manifest() -> HashMap<String, (String, String)> {
    let text = std::fs::read_to_string(corpus_dir().join("MANIFEST.txt")).unwrap_or_default();
    text.lines()
        .filter(|l| !l.trim_start().starts_with('#') && !l.trim().is_empty())
        .filter_map(|l| {
            let parts: Vec<&str> = l.split('|').map(str::trim).collect();
            match parts.as_slice() {
                [name, license, status] => Some((
                    (*name).to_string(),
                    ((*license).to_string(), (*status).to_string()),
                )),
                _ => None,
            }
        })
        .collect()
}

/// Each routine as (name, status, passed).
fn results() -> Vec<(String, String, bool)> {
    let m = manifest();
    let mut out = Vec::new();
    let Ok(dir) = std::fs::read_dir(corpus_dir()) else {
        return out;
    };
    for entry in dir.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("lsp") {
            continue;
        }
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        let status = m.get(&name).map(|(_, s)| s.clone()).unwrap_or_default();
        let src = std::fs::read_to_string(&path).unwrap_or_default();
        let expected = std::fs::read_to_string(path.with_extension("out")).unwrap_or_default();
        let mut it = Interp::new();
        let run = it.run(&src);
        let passed = match (status.as_str(), run) {
            ("supported", Ok(_)) => it.output() == expected,
            ("error", Err(e)) => e.to_string() == expected,
            _ => false,
        };
        out.push((name, status, passed));
    }
    out.sort();
    out
}

#[test]
fn every_routine_has_a_license_and_a_status() {
    let m = manifest();
    let found = results();
    assert!(
        found.len() >= 5,
        "the corpus should have at least 5 routines, found {}",
        found.len()
    );
    for (name, status, _) in &found {
        let (license, _) = m
            .get(name)
            .unwrap_or_else(|| panic!("{name} is not in MANIFEST.txt"));
        assert!(!license.is_empty(), "{name} has no license");
        assert!(
            status == "supported" || status == "error",
            "{name} has status {status:?}"
        );
    }
}

#[test]
fn every_supported_routine_passes_and_overall_rate_is_at_least_ninety_percent() {
    let found = results();
    let total = found.len();
    let passed = found.iter().filter(|(_, _, ok)| *ok).count();
    let failing: Vec<&str> = found
        .iter()
        .filter(|(_, _, ok)| !ok)
        .map(|(n, _, _)| n.as_str())
        .collect();
    let supported_fail: Vec<&str> = found
        .iter()
        .filter(|(_, s, ok)| s == "supported" && !ok)
        .map(|(n, _, _)| n.as_str())
        .collect();
    assert!(
        supported_fail.is_empty(),
        "supported routines failing: {supported_fail:?}"
    );
    assert!(
        passed * 10 >= total * 9,
        "{passed} of {total} pass; failing: {failing:?}"
    );
}
