//! DCL parsing, golden dump and scripted runs (P9.5).

use mcad_ui::dcl::{DclError, Event, parse, run};

const SRC: &str = include_str!("golden/basic.dcl");
const GOLDEN: &str = include_str!("golden/basic.dump");

fn one() -> mcad_ui::dcl::DialogDef {
    let mut defs = parse(SRC).expect("parses");
    assert_eq!(defs.len(), 1);
    defs.remove(0)
}

#[test]
fn golden_dump_matches() {
    assert_eq!(one().dump(), GOLDEN);
}

#[test]
fn strings_join_and_comments_are_skipped() {
    let defs =
        parse("d : dialog { /* block */ label = \"a\" + \"b\"; // line\n }").expect("parses");
    assert_eq!(
        defs[0].root.attrs.get("label").map(String::as_str),
        Some("ab")
    );
}

#[test]
fn several_dialogs_in_one_file() {
    let defs = parse("a : dialog { } b : dialog { }").expect("parses");
    let names: Vec<&str> = defs.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names, vec!["a", "b"]);
}

#[test]
fn bad_text_is_a_syntax_error() {
    assert!(matches!(parse("d : dialog {"), Err(DclError::Syntax(_))));
    assert!(matches!(parse("d : widget { }"), Err(DclError::Syntax(_))));
    assert!(matches!(
        parse("d : dialog { : nothing { } }"),
        Err(DclError::Syntax(_))
    ));
    assert!(matches!(
        parse("d : dialog { a = ; }"),
        Err(DclError::Syntax(_))
    ));
    assert!(matches!(
        parse("d : dialog { a = \"open }"),
        Err(DclError::Syntax(_))
    ));
    assert!(matches!(
        parse("d : dialog { a = 1 + 2; }"),
        Err(DclError::Syntax(_))
    ));
}

#[test]
fn ok_cancel_closes_with_status_one_or_zero() {
    let def = one();
    let ok = run(
        &def,
        &[
            Event::Set("name".into(), "LAYER1".into()),
            Event::Click("accept".into()),
        ],
    )
    .expect("runs");
    assert_eq!(ok.status, 1);
    assert_eq!(ok.values.get("name").map(String::as_str), Some("LAYER1"));
    let cancel = run(&def, &[Event::Click("cancel".into())]).expect("runs");
    assert_eq!(cancel.status, 0);
}

#[test]
fn toggles_flip_and_actions_run_their_callbacks() {
    let def = one();
    let out = run(
        &def,
        &[
            Event::Action("help".into(), "(princ \"help\")".into()),
            Event::Click("frozen".into()),
            Event::Click("help".into()),
            Event::Click("accept".into()),
        ],
    )
    .expect("runs");
    assert_eq!(out.values.get("frozen").map(String::as_str), Some("1"));
    assert_eq!(out.callbacks, vec!["(princ \"help\")".to_string()]);
}

#[test]
fn cancel_button_closes_the_dialog() {
    let out = run(&one(), &[Event::Click("close".into())]).expect("runs");
    assert_eq!(out.status, 0);
}

#[test]
fn run_errors_are_reported() {
    let def = one();
    assert!(matches!(
        run(&def, &[Event::Click("nope".into())]),
        Err(DclError::Run(_))
    ));
    assert!(matches!(
        run(&def, &[Event::Set("frozen".into(), "maybe".into())]),
        Err(DclError::Run(_))
    ));
    assert!(
        matches!(run(&def, &[Event::Click("help".into())]), Err(DclError::Run(m)) if m.contains("did not close"))
    );
    assert!(matches!(
        run(&def, &[Event::Click("accept".into()), Event::Click("help".into())]),
        Err(DclError::Run(m)) if m.contains("after the dialog closed")
    ));
}
