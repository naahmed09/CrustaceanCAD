//! Property-based robustness for the DCL parser and runner. These are not cargo-fuzz runs: they
//! generate random text and check that nothing panics.

use mcad_ui::dcl::{Event, parse, run};
use proptest::prelude::*;

proptest! {
    #[test]
    fn parser_never_panics(src in "\\PC{0,300}") {
        let _ = parse(&src);
    }

    #[test]
    fn parser_never_panics_on_dcl_like_text(src in "[a-z_ :{};=\"+0-9/*\n]{0,200}") {
        let _ = parse(&src);
    }

    #[test]
    fn runner_never_panics(keys in proptest::collection::vec("[a-z]{0,5}", 0..8)) {
        let defs = parse("d : dialog { : ok_only; : toggle { key = \"t\"; } }").expect("parses");
        let events: Vec<Event> = keys.iter().enumerate().map(|(i, k)| match i % 3 {
            0 => Event::Click(k.clone()),
            1 => Event::Set(k.clone(), "1".into()),
            _ => Event::Action(k.clone(), "x".into()),
        }).collect();
        let _ = run(&defs[0], &events);
    }
}
