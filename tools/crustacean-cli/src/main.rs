//! `crustacean`: run CrustaceanCAD commands without a window.

use crustacean_cli::{Headless, RunReport};
use std::io::Read;
use std::process::ExitCode;

const USAGE: &str = "\
usage:
  crustacean run [--open FILE] [-c COMMAND]... [--script FILE|-] [--save OUT]... [--keep-going] [-q]
  crustacean convert IN OUT
  crustacean info FILE [--list] [--type TYPE] [--layer LAYER] [--limit N]

run      Opens FILE (DWG or DXF) or starts an empty drawing, feeds it the commands and the
         script (one command or answer per line, `;` starts a comment,
         `<enter>` presses Enter), then saves each OUT.
         OUT ends in .dxf, .dwg or .pdf. If a command fails or is left waiting for input, the
         exit status is 1 and nothing is saved unless --keep-going is given.
convert  Reads IN and writes OUT, in the format of OUT's extension.
info     Prints entity counts, layers and extents. --list also lists entities.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("run") => run(&args[1..]),
        Some("convert") => convert(&args[1..]),
        Some("info") => info(&args[1..]),
        Some("help" | "--help" | "-h") => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        _ => Err(Fail::Usage("missing or unknown subcommand".into())),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(Fail::Usage(m)) => {
            eprintln!("crustacean: {m}\n\n{USAGE}");
            ExitCode::from(2)
        }
        Err(Fail::Run(m)) => {
            eprintln!("crustacean: {m}");
            ExitCode::FAILURE
        }
    }
}

enum Fail {
    Usage(String),
    Run(String),
}

impl From<String> for Fail {
    fn from(m: String) -> Self {
        Fail::Run(m)
    }
}

/// The value after a flag.
fn value<'a>(it: &mut std::slice::Iter<'a, String>, flag: &str) -> Result<&'a String, Fail> {
    it.next()
        .ok_or_else(|| Fail::Usage(format!("{flag} needs a value")))
}

fn run(args: &[String]) -> Result<(), Fail> {
    let (mut open, mut saves, mut script) = (None, Vec::new(), String::new());
    let (mut keep_going, mut quiet) = (false, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--open" => open = Some(value(&mut it, a)?.clone()),
            "--save" => saves.push(value(&mut it, a)?.clone()),
            "-c" | "--command" => {
                script.push_str(value(&mut it, a)?);
                script.push('\n');
            }
            "--script" => {
                let path = value(&mut it, a)?;
                let text = if path == "-" {
                    let mut s = String::new();
                    std::io::stdin()
                        .read_to_string(&mut s)
                        .map_err(|e| format!("cannot read standard input: {e}"))?;
                    s
                } else {
                    std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?
                };
                script.push_str(&text);
                script.push('\n');
            }
            "--keep-going" => keep_going = true,
            "-q" | "--quiet" => quiet = true,
            other => return Err(Fail::Usage(format!("unknown option {other}"))),
        }
    }
    let mut h = Headless::new();
    if let Some(path) = &open {
        let note = h.open(path)?;
        if !quiet {
            println!("{note}");
        }
    }
    let report = h.run_script(&script);
    print_report(&report, quiet);
    if !report.is_clean() && !keep_going {
        return Err(Fail::Run(
            "script did not finish cleanly, nothing saved".into(),
        ));
    }
    for out in &saves {
        let note = h.save(out)?;
        if !quiet {
            println!("Saved {out}");
            if !note.is_empty() {
                println!("{note}");
            }
        }
    }
    if report.is_clean() {
        Ok(())
    } else {
        Err(Fail::Run("script had errors".into()))
    }
}

fn print_report(r: &RunReport, quiet: bool) {
    if !quiet {
        for l in &r.log {
            println!("{l}");
        }
    }
    for e in &r.errors {
        eprintln!("error: {e}");
    }
    if let Some(p) = &r.unfinished {
        eprintln!("error: a command was still waiting for input: {p}");
    }
}

fn convert(args: &[String]) -> Result<(), Fail> {
    let [input, output] = args else {
        return Err(Fail::Usage("convert takes IN and OUT".into()));
    };
    let mut h = Headless::new();
    h.open(input)?;
    let note = h.save(output)?;
    println!("Wrote {output}");
    if !note.is_empty() {
        println!("{note}");
    }
    Ok(())
}

fn info(args: &[String]) -> Result<(), Fail> {
    let (mut file, mut list, mut kind, mut layer, mut limit) = (None, false, None, None, 100);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--list" => list = true,
            "--type" => kind = Some(value(&mut it, a)?.clone()),
            "--layer" => layer = Some(value(&mut it, a)?.clone()),
            "--limit" => {
                limit = value(&mut it, a)?
                    .parse()
                    .map_err(|_| Fail::Usage("--limit needs a number".into()))?;
            }
            f if !f.starts_with('-') && file.is_none() => file = Some(f.to_string()),
            other => return Err(Fail::Usage(format!("unknown option {other}"))),
        }
    }
    let file = file.ok_or_else(|| Fail::Usage("info needs a FILE".into()))?;
    let mut h = Headless::new();
    h.open(&file)?;
    let s = h.summary();
    println!("{file}: {} entities", s.total());
    for (k, n) in &s.entities {
        println!("  {k:12} {n}");
    }
    println!("layers:");
    for (k, n) in &s.layers {
        println!("  {k:12} {n}");
    }
    if let Some((lo, hi)) = s.extents {
        println!("extents: ({},{}) to ({},{})", lo[0], lo[1], hi[0], hi[1]);
    }
    if list {
        for e in h.entities(kind.as_deref(), layer.as_deref(), limit) {
            println!("{} {} [{}] {}", e.handle, e.kind, e.layer, e.detail);
        }
    }
    Ok(())
}
