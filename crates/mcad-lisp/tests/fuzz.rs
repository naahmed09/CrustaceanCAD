//! Property-based robustness checks. These are not cargo-fuzz runs: they generate random
//! input and check that nothing panics, and that integer arithmetic agrees with Rust.

use mcad_lisp::{Interp, Value, read_all};
use proptest::prelude::*;

proptest! {
    #[test]
    fn reader_never_panics(src in "\\PC{0,200}") {
        let _ = read_all(&src);
    }

    #[test]
    fn interpreter_never_panics_on_random_programs(src in "[() '\"a-z0-9+*/;.=<>-]{0,80}") {
        let mut it = Interp::with_limits(5_000, 30);
        let _ = it.run(&src);
    }

    #[test]
    fn integer_addition_matches_rust(a in any::<i32>(), b in any::<i32>()) {
        let src = format!("(+ {a} {b})");
        prop_assert_eq!(Interp::new().run(&src), Ok(Value::Int(i64::from(a) + i64::from(b))));
    }

    #[test]
    fn integer_multiplication_matches_rust(a in any::<i32>(), b in any::<i32>()) {
        let src = format!("(* {a} {b})");
        prop_assert_eq!(Interp::new().run(&src), Ok(Value::Int(i64::from(a) * i64::from(b))));
    }
}
