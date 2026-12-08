//! corpus-runner: validates the test corpus manifest.
//!
//! Usage: `corpus-runner validate <manifest.toml>`. Subcommands for round-trip and
//! open tests arrive in Phases 1 and 2.

use std::process::ExitCode;

/// One `[[file]]` table from the manifest.
#[derive(Debug, Default)]
struct Entry {
    path: String,
    format: String,
    version: Option<String>,
    producer: String,
    source: String,
    license: String,
    expected: String,
    sha256: Option<String>,
}

/// Parses the restricted TOML subset the manifest uses: `[[file]]` tables and
/// `key = "value"` lines. Other lines (comments, blanks) are skipped. Keeping this
/// small avoids a dependency that would need a license decision (see docs/adr/0005).
fn parse_manifest(text: &str) -> Result<Vec<Entry>, String> {
    let mut entries: Vec<Entry> = Vec::new();
    for (n, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line == "[[file]]" {
            entries.push(Entry::default());
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| format!("line {}: expected key = \"value\"", n + 1))?;
        if key.trim() == "tags" {
            continue; // Tag lists are informational; the validator does not use them.
        }
        let value = value.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .ok_or_else(|| format!("line {}: value must be a quoted string", n + 1))?;
        let entry = entries
            .last_mut()
            .ok_or_else(|| format!("line {}: key outside a [[file]] table", n + 1))?;
        match key.trim() {
            "path" => entry.path = value.into(),
            "format" => entry.format = value.into(),
            "version" => entry.version = Some(value.into()),
            "producer" => entry.producer = value.into(),
            "source" => entry.source = value.into(),
            "license" => entry.license = value.into(),
            "expected" => entry.expected = value.into(),
            "sha256" => entry.sha256 = Some(value.into()),
            other => return Err(format!("line {}: unknown key '{other}'", n + 1)),
        }
    }
    Ok(entries)
}

const FORMATS: &[&str] = &["dxf-ascii", "dxf-binary", "dwg"];
const EXPECTED: &[&str] = &["opens", "round-trip", "render", "known-failure"];

/// Checks one manifest entry and returns a list of problems. An empty list means it is valid.
fn check_entry(e: &Entry) -> Vec<String> {
    let mut problems = Vec::new();
    if !FORMATS.contains(&e.format.as_str()) {
        problems.push(format!("unknown format '{}'", e.format));
    }
    if !EXPECTED.contains(&e.expected.as_str()) {
        problems.push(format!("unknown expected '{}'", e.expected));
    }
    if e.format == "dwg" && e.version.is_none() {
        problems.push("dwg entries must name a version".into());
    }
    for (field, value) in [
        ("producer", &e.producer),
        ("source", &e.source),
        ("license", &e.license),
    ] {
        if value.trim().is_empty() {
            problems.push(format!("{field} is empty"));
        }
    }
    if let Some(hash) = &e.sha256 {
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            problems.push("sha256 must be 64 hex digits".into());
        }
    }
    problems
}

fn validate(path: &str) -> Result<usize, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    let entries = parse_manifest(&text).map_err(|e| format!("bad manifest: {e}"))?;
    let base = std::path::Path::new(path)
        .parent()
        .unwrap_or(std::path::Path::new("."));
    let mut failures = 0;
    for e in &entries {
        let mut problems = check_entry(e);
        if !base.join(&e.path).is_file() {
            problems.push("file missing".into());
        }
        if !problems.is_empty() {
            failures += 1;
            println!("FAIL {}: {}", e.path, problems.join("; "));
        }
    }
    println!("{} entries, {} invalid", entries.len(), failures);
    Ok(failures)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    match args.as_slice() {
        [_, cmd, path] if cmd == "validate" => match validate(path) {
            Ok(0) => ExitCode::SUCCESS,
            Ok(_) => ExitCode::FAILURE,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        },
        _ => {
            eprintln!("usage: corpus-runner validate <manifest.toml>");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(format: &str, expected: &str, version: Option<&str>) -> Entry {
        Entry {
            path: "x".into(),
            format: format.into(),
            version: version.map(Into::into),
            producer: "p".into(),
            source: "s".into(),
            license: "l".into(),
            expected: expected.into(),
            sha256: None,
        }
    }

    #[test]
    fn valid_entry_passes() {
        assert!(check_entry(&entry("dxf-ascii", "opens", None)).is_empty());
    }

    #[test]
    fn dwg_requires_version() {
        assert_eq!(check_entry(&entry("dwg", "opens", None)).len(), 1);
    }

    #[test]
    fn unknown_format_and_expectation_are_reported() {
        assert_eq!(check_entry(&entry("pdf", "magic", None)).len(), 2);
    }
}

#[cfg(test)]
mod parse_tests {
    use super::*;

    #[test]
    fn parses_tables_and_skips_tags() {
        let text = "# c\n[[file]]\npath = \"a.dxf\"\nformat = \"dxf-ascii\"\nproducer = \"p\"\nsource = \"s\"\nlicense = \"l\"\nexpected = \"opens\"\ntags = [\"x\"]\n";
        let entries = parse_manifest(text).expect("valid");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path, "a.dxf");
        assert_eq!(entries[0].expected, "opens");
    }

    #[test]
    fn accepts_sha256_and_rejects_malformed_one() {
        let good = "[[file]]\npath = \"a.dwg\"\nformat = \"dwg\"\nversion = \"AC1032\"\nproducer = \"p\"\nsource = \"s\"\nlicense = \"l\"\nexpected = \"opens\"\nsha256 = \"9a250e96e2e972179dbc9c811e0c99a15f2dcd9d906c1312268b97cc589ddc3a\"\n";
        let entries = parse_manifest(good).expect("valid");
        assert!(check_entry(&entries[0]).is_empty());
        let mut bad = entries.into_iter().next().expect("one entry");
        bad.sha256 = Some("xyz".into());
        assert_eq!(check_entry(&bad).len(), 1);
    }

    #[test]
    fn rejects_key_outside_table() {
        assert!(parse_manifest("path = \"x\"\n").is_err());
    }
}
