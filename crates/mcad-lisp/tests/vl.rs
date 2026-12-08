//! extended LISP functions (P9.4).

use mcad_lisp::{Interp, LispError, Value};

fn run(src: &str) -> Result<Value, LispError> {
    Interp::new().run(src)
}

fn s(t: &str) -> Value {
    Value::Str(t.into())
}

#[test]
fn type_predicates() {
    assert_eq!(run("(vl-consp '(1))"), Ok(Value::Sym("T".into())));
    assert_eq!(run("(vl-consp nil)"), Ok(Value::Nil));
    assert_eq!(run("(vl-symbolp 'abc)"), Ok(Value::Sym("T".into())));
    assert_eq!(run("(vl-stringp \"x\")"), Ok(Value::Sym("T".into())));
    assert_eq!(run("(vl-stringp 1)"), Ok(Value::Nil));
}

#[test]
fn list_functions() {
    assert_eq!(run("(vl-list-length '(1 2 3))"), Ok(Value::Int(3)));
    assert_eq!(run("(vl-list-length nil)"), Ok(Value::Int(0)));
    assert_eq!(run("(vl-position 5 '(1 5 5))"), Ok(Value::Int(1)));
    assert_eq!(run("(vl-position 9 '(1 5))"), Ok(Value::Nil));
}

#[test]
fn string_search_and_position() {
    assert_eq!(
        run("(vl-string-search \"lo\" \"hello\")"),
        Ok(Value::Int(3))
    );
    assert_eq!(run("(vl-string-search \"x\" \"hello\")"), Ok(Value::Nil));
    assert_eq!(
        run("(vl-string-search \"l\" \"hello\" 3)"),
        Ok(Value::Int(3))
    );
    assert_eq!(
        run("(vl-string-search \"hello!\" \"hello\")"),
        Ok(Value::Nil)
    );
    assert_eq!(run("(vl-string-position 108 \"hello\")"), Ok(Value::Int(2)));
    assert_eq!(
        run("(vl-string-position 108 \"hello\" 3)"),
        Ok(Value::Int(3))
    );
}

#[test]
fn trimming() {
    assert_eq!(run("(vl-string-trim \"  a b  \")"), Ok(s("a b")));
    assert_eq!(run("(vl-string-left-trim \"x\" \"xxaxx\")"), Ok(s("axx")));
    assert_eq!(run("(vl-string-right-trim \"x\" \"xxaxx\")"), Ok(s("xxa")));
}

#[test]
fn character_lists_and_printing() {
    assert_eq!(
        run("(vl-string->list \"AB\")"),
        Ok(Value::List(vec![Value::Int(65), Value::Int(66)]))
    );
    assert_eq!(run("(vl-list->string '(72 105))"), Ok(s("Hi")));
    assert_eq!(run("(vl-princ-to-string \"x\")"), Ok(s("x")));
    assert_eq!(run("(vl-prin1-to-string \"a\\\"b\")"), Ok(s("\"a\\\"b\"")));
    assert_eq!(run("(vl-prin1-to-string 4)"), Ok(s("4")));
    assert!(run("(vl-list->string '(-1))").is_err());
}

#[test]
fn filename_parts() {
    assert_eq!(
        run("(vl-filename-base \"C:\\\\dwg\\\\plan.dwg\")"),
        Ok(s("plan"))
    );
    assert_eq!(run("(vl-filename-base \"plan\")"), Ok(s("plan")));
    assert_eq!(run("(vl-filename-extension \"plan.dwg\")"), Ok(s("dwg")));
    assert_eq!(run("(vl-filename-extension \"plan\")"), Ok(Value::Nil));
}

#[test]
fn vlax_point_and_com_refusal() {
    assert_eq!(
        run("(vlax-3d-point 1 2 3)"),
        Ok(Value::List(vec![
            Value::Real(1.0),
            Value::Real(2.0),
            Value::Real(3.0)
        ]))
    );
    assert_eq!(
        run("(vlax-3d-point '(4 5))"),
        Ok(Value::List(vec![
            Value::Real(4.0),
            Value::Real(5.0),
            Value::Real(0.0)
        ]))
    );
    assert!(
        matches!(run("(vlax-invoke nil \"Foo\")"), Err(LispError::Custom(m)) if m.contains("COM is not available"))
    );
    assert_eq!(run("(vl-load-com)"), Ok(Value::Nil));
}
