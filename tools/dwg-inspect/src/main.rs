//! dwg-inspect: inspect DWG and DXF files.
//!
//! `sniff` names the file family. `sections` lists the sections of an AC1018-family DWG,
//! `dump` prints what the DWG reader recovered, and `compare-dxf` checks a DWG against the DXF
//! export of the same drawing. `diff` is not built yet.

use mcad_dwg::{FileKind, sniff};
use std::process::ExitCode;

fn describe(kind: &FileKind) -> String {
    match kind {
        FileKind::Dwg { version } => format!("dwg {version}"),
        FileKind::DxfBinary => "dxf binary".into(),
        FileKind::DxfAscii => "dxf ascii".into(),
        FileKind::Unknown => "unknown".into(),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    match args.as_slice() {
        [_, cmd, path] if cmd == "sniff" => match std::fs::read(path) {
            Ok(bytes) => {
                let kind = sniff(&bytes);
                println!("{path}: {}", describe(&kind));
                if kind == FileKind::Unknown {
                    ExitCode::FAILURE
                } else {
                    ExitCode::SUCCESS
                }
            }
            Err(e) => {
                eprintln!("cannot read {path}: {e}");
                ExitCode::FAILURE
            }
        },
        [_, cmd, path] if cmd == "sections" => with_file(path, |bytes| {
            let c = mcad_dwg::container::parse(bytes).map_err(|e| e.to_string())?;
            println!("{} codepage {}", c.version, c.codepage);
            for (name, data) in c.sections.iter().filter(|(n, _)| !n.is_empty()) {
                println!("{name:28} {:>8} bytes", data.len());
            }
            Ok(())
        }),
        [_, cmd, path] if cmd == "dump" => with_file(path, |bytes| {
            let (db, report) = mcad_dwg::read_dwg(bytes).map_err(|e| e.to_string())?;
            println!("{report:#?}");
            for e in entity_lines(&db) {
                println!("{e}");
            }
            Ok(())
        }),
        [_, cmd, dwg, dxf] if cmd == "compare-dxf" => compare(dwg, dxf),
        [_, cmd, ..] if ["diff"].contains(&cmd.as_str()) => {
            eprintln!("{cmd}: unsupported in this build (arrives in Phase 1/2)");
            ExitCode::from(3)
        }
        _ => {
            eprintln!(
                "usage: dwg-inspect sniff <file> | sections <dwg> | dump <dwg> | compare-dxf <dwg> <dxf>"
            );
            ExitCode::from(2)
        }
    }
}

fn with_file(path: &str, f: impl FnOnce(&[u8]) -> Result<(), String>) -> ExitCode {
    match std::fs::read(path) {
        Ok(bytes) => match f(&bytes) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{path}: {e}");
                ExitCode::FAILURE
            }
        },
        Err(e) => {
            eprintln!("cannot read {path}: {e}");
            ExitCode::FAILURE
        }
    }
}

/// One text line per entity: geometry rounded to 9 decimals, so two databases can be compared.
fn entity_lines(db: &mcad_db::Database) -> Vec<String> {
    let mut v: Vec<String> = db
        .objects()
        .filter_map(|r| match &r.kind {
            mcad_db::ObjectKind::Entity {
                geometry, layer, ..
            } => Some(format!(
                "{layer}: {}",
                round_debug(&format!("{geometry:?}"))
            )),
            mcad_db::ObjectKind::Annotation(a) => Some(format!(
                "{}: {}",
                a.layer,
                round_debug(&format!("{:?}", a.shape))
            )),
            _ => None,
        })
        .collect();
    v.sort();
    v
}

/// Rewrites every decimal number in `s` with 9 decimals.
fn round_debug(s: &str) -> String {
    let mut out = String::new();
    let mut tok = String::new();
    let flush = |tok: &mut String, out: &mut String| {
        if tok.contains('.') {
            if let Ok(x) = tok.parse::<f64>() {
                out.push_str(&format!("{:.9}", if x == 0.0 { 0.0 } else { x }));
                tok.clear();
                return;
            }
        }
        out.push_str(tok);
        tok.clear();
    };
    for c in s.chars() {
        if c.is_ascii_digit() || c == '.' || c == '-' || c == 'e' && !tok.is_empty() {
            tok.push(c);
        } else {
            flush(&mut tok, &mut out);
            out.push(c);
        }
    }
    flush(&mut tok, &mut out);
    out
}

fn compare(dwg: &str, dxf: &str) -> ExitCode {
    let (Ok(a), Ok(b)) = (std::fs::read(dwg), std::fs::read(dxf)) else {
        eprintln!("cannot read the input files");
        return ExitCode::FAILURE;
    };
    let from_dwg = match mcad_dwg::read_dwg(&a) {
        Ok((db, _)) => entity_lines(&db),
        Err(e) => {
            eprintln!("{dwg}: {e}");
            return ExitCode::FAILURE;
        }
    };
    let text = String::from_utf8_lossy(&b);
    let from_dxf = match mcad_dxf::ascii::parse(&text)
        .map_err(|e| e.to_string())
        .and_then(|p| mcad_dxf::reader::read_pairs(&p).map_err(|e| e.to_string()))
    {
        Ok(doc) => entity_lines(&doc.db),
        Err(e) => {
            eprintln!("{dxf}: {e}");
            return ExitCode::FAILURE;
        }
    };
    if from_dwg == from_dxf {
        println!("match: {} entities", from_dwg.len());
        return ExitCode::SUCCESS;
    }
    println!("DWG only:");
    for l in from_dwg.iter().filter(|l| !from_dxf.contains(l)) {
        println!("  {l}");
    }
    println!("DXF only:");
    for l in from_dxf.iter().filter(|l| !from_dwg.contains(l)) {
        println!("  {l}");
    }
    ExitCode::FAILURE
}
