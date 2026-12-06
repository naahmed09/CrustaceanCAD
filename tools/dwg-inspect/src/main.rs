//! dwg-inspect: inspect DWG and DXF files.
//!
//! Phase 0 implements `sniff`. `dump`, `diff` and `compare-dxf` return a typed
//! `Unsupported` error until Phases 1 and 2 provide the readers.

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
        [_, cmd, ..] if ["dump", "diff", "compare-dxf"].contains(&cmd.as_str()) => {
            eprintln!("{cmd}: unsupported in this build (arrives in Phase 1/2)");
            ExitCode::from(3)
        }
        _ => {
            eprintln!(
                "usage: dwg-inspect sniff <file> | dump <file> | diff <a> <b> | compare-dxf <dwg> <dxf>"
            );
            ExitCode::from(2)
        }
    }
}
