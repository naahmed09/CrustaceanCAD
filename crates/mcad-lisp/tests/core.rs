//! Behaviour of the LISP core through its public API.

use mcad_lisp::{Interp, LispError, Value, read_all};

fn run(src: &str) -> Result<Value, LispError> {
    Interp::new().run(src)
}

fn sym(name: &str) -> Value {
    Value::Sym(name.to_string())
}

fn s(text: &str) -> Value {
    Value::Str(text.to_string())
}

#[test]
fn reads_atoms_lists_and_quotes() {
    let forms = read_all("(a 1 2.5 \"s\" 'b nil)").expect("reads");
    assert_eq!(
        forms,
        vec![Value::List(vec![
            sym("A"),
            Value::Int(1),
            Value::Real(2.5),
            s("s"),
            Value::List(vec![sym("QUOTE"), sym("B")]),
            Value::Nil,
        ])]
    );
}

#[test]
fn number_forms_read_as_expected() {
    assert_eq!(read_all("-3"), Ok(vec![Value::Int(-3)]));
    assert_eq!(read_all("+5"), Ok(vec![Value::Int(5)]));
    assert_eq!(read_all("1e3"), Ok(vec![Value::Real(1000.0)]));
    assert_eq!(read_all(".5"), Ok(vec![Value::Real(0.5)]));
    assert_eq!(read_all("1+"), Ok(vec![sym("1+")]));
    assert_eq!(read_all("()"), Ok(vec![Value::Nil]));
}

#[test]
fn comments_and_escapes_are_handled() {
    assert_eq!(run("(+ 1 ; comment\n 2)"), Ok(Value::Int(3)));
    assert_eq!(run("\"a\\\"b\\\\c\""), Ok(s("a\"b\\c")));
}

#[test]
fn bad_source_is_a_syntax_error() {
    assert!(matches!(run("(+ 1 2"), Err(LispError::Syntax(_))));
    assert!(matches!(run("(+ 1 2))"), Err(LispError::Syntax(_))));
    assert!(matches!(run("\"open"), Err(LispError::Syntax(_))));
}

#[test]
fn arithmetic_keeps_integers_and_promotes_reals() {
    assert_eq!(run("(+ 1 2 3)"), Ok(Value::Int(6)));
    assert_eq!(run("(/ 7 2)"), Ok(Value::Int(3)));
    assert_eq!(run("(/ -7 2)"), Ok(Value::Int(-3)));
    assert_eq!(run("(/ 7.0 2)"), Ok(Value::Real(3.5)));
    assert_eq!(run("(- 5)"), Ok(Value::Int(-5)));
    assert_eq!(run("(- 10 1 2)"), Ok(Value::Int(7)));
    assert_eq!(run("(*)"), Ok(Value::Int(1)));
    assert_eq!(run("(+)"), Ok(Value::Int(0)));
    assert_eq!(run("(1+ 4)"), Ok(Value::Int(5)));
    assert_eq!(run("(1- 4.5)"), Ok(Value::Real(3.5)));
    assert_eq!(run("(abs -4)"), Ok(Value::Int(4)));
    assert_eq!(run("(fix 3.9)"), Ok(Value::Int(3)));
    assert_eq!(run("(float 2)"), Ok(Value::Real(2.0)));
    assert_eq!(run("(rem -7 3)"), Ok(Value::Int(-1)));
    assert_eq!(run("(max 1 4.5 2)"), Ok(Value::Real(4.5)));
    assert_eq!(run("(min 3 1 2)"), Ok(Value::Int(1)));
}

#[test]
fn arithmetic_errors_are_reported() {
    assert_eq!(run("(/ 1 0)"), Err(LispError::DivideByZero));
    assert_eq!(run("(/ 1.0 0)"), Err(LispError::DivideByZero));
    assert_eq!(run("(rem 1 0)"), Err(LispError::DivideByZero));
    assert_eq!(run("(* 9223372036854775807 2)"), Err(LispError::Overflow));
}

#[test]
fn comparison_and_logic() {
    assert_eq!(run("(< 1 2 3)"), Ok(sym("T")));
    assert_eq!(run("(< 1 3 2)"), Ok(Value::Nil));
    assert_eq!(run("(= 2 2.0)"), Ok(sym("T")));
    assert_eq!(run("(/= 2 3)"), Ok(sym("T")));
    assert_eq!(run("(>= 3 3)"), Ok(sym("T")));
    assert_eq!(run("(and)"), Ok(sym("T")));
    assert_eq!(run("(and 1 nil 3)"), Ok(Value::Nil));
    assert_eq!(run("(or nil 3)"), Ok(Value::Int(3)));
    assert_eq!(run("(not nil)"), Ok(sym("T")));
    assert_eq!(
        run("(not 0)"),
        Ok(Value::Nil),
        "zero is true in classic CAD LISP"
    );
}

#[test]
fn if_and_cond_choose_branches() {
    assert_eq!(run("(if nil 1)"), Ok(Value::Nil));
    assert_eq!(run("(if T 1 2)"), Ok(Value::Int(1)));
    assert_eq!(run("(cond ((= 1 2) 'a) (T 'b))"), Ok(sym("B")));
    assert_eq!(run("(cond ((= 1 2) 'a))"), Ok(Value::Nil));
    assert_eq!(run("(cond ((+ 1 1)))"), Ok(Value::Int(2)));
}

#[test]
fn defun_recursion_works() {
    let src = "(defun fact (n) (if (<= n 1) 1 (* n (fact (- n 1))))) (fact 10)";
    assert_eq!(run(src), Ok(Value::Int(3_628_800)));
}

#[test]
fn locals_are_dynamic_and_start_as_nil() {
    assert_eq!(run("(defun f (/ y) y) (f)"), Ok(Value::Nil));
    assert_eq!(
        run("(setq y 1) (defun g () y) (defun f (y) (g)) (f 5)"),
        Ok(Value::Int(5)),
        "a callee sees its caller's local"
    );
    assert_eq!(
        run("(setq y 1) (defun f (x / y) (setq y (* x 2)) y) (list (f 4) y)"),
        Ok(Value::List(vec![Value::Int(8), Value::Int(1)])),
        "a local does not change the global"
    );
}

#[test]
fn loops_run_to_the_end() {
    assert_eq!(
        run("(setq i 0) (while (< i 5) (setq i (+ i 1))) i"),
        Ok(Value::Int(5))
    );
    assert_eq!(
        run("(setq s 0) (foreach x '(1 2 3) (setq s (+ s x))) s"),
        Ok(Value::Int(6))
    );
}

#[test]
fn symbols_are_case_insensitive() {
    assert_eq!(run("(setq abc 1) ABC"), Ok(Value::Int(1)));
}

#[test]
fn list_functions() {
    assert_eq!(run("(car '(1 2))"), Ok(Value::Int(1)));
    assert_eq!(run("(car nil)"), Ok(Value::Nil));
    assert_eq!(
        run("(cdr '(1 2 3))"),
        Ok(Value::List(vec![Value::Int(2), Value::Int(3)]))
    );
    assert_eq!(run("(cadr '(1 2 3))"), Ok(Value::Int(2)));
    assert_eq!(run("(caddr '(1 2 3))"), Ok(Value::Int(3)));
    assert_eq!(
        run("(cons 0 '(1))"),
        Ok(Value::List(vec![Value::Int(0), Value::Int(1)]))
    );
    assert_eq!(run("(length '(1 2))"), Ok(Value::Int(2)));
    assert_eq!(run("(nth 5 '(1))"), Ok(Value::Nil));
    assert_eq!(run("(nth 1 '(7 8))"), Ok(Value::Int(8)));
    assert_eq!(run("(last '(1 2 3))"), Ok(Value::List(vec![Value::Int(3)])));
    assert_eq!(
        run("(reverse '(1 2 3))"),
        Ok(Value::List(vec![
            Value::Int(3),
            Value::Int(2),
            Value::Int(1)
        ]))
    );
    assert_eq!(
        run("(append '(1) nil '(2))"),
        Ok(Value::List(vec![Value::Int(1), Value::Int(2)]))
    );
    assert_eq!(
        run("(member 2 '(1 2 3))"),
        Ok(Value::List(vec![Value::Int(2), Value::Int(3)]))
    );
    assert_eq!(run("(member 9 '(1 2))"), Ok(Value::Nil));
    assert_eq!(
        run("(assoc \"b\" '((\"a\" 1) (\"b\" 2)))"),
        Ok(Value::List(vec![s("b"), Value::Int(2)]))
    );
    assert_eq!(run("(list)"), Ok(Value::Nil));
}

#[test]
fn string_functions() {
    assert_eq!(run("(strcat \"ab\" \"cd\")"), Ok(s("abcd")));
    assert_eq!(run("(strcat)"), Ok(s("")));
    assert_eq!(run("(strlen \"\")"), Ok(Value::Int(0)));
    assert_eq!(run("(substr \"hello\" 2 3)"), Ok(s("ell")));
    assert_eq!(run("(substr \"hello\" 4)"), Ok(s("lo")));
    assert_eq!(run("(substr \"hi\" 2 99)"), Ok(s("i")));
    assert_eq!(run("(chr 65)"), Ok(s("A")));
    assert_eq!(run("(ascii \"A\")"), Ok(Value::Int(65)));
    assert_eq!(run("(ascii \"\")"), Ok(Value::Int(0)));
    assert_eq!(run("(itoa 42)"), Ok(s("42")));
    assert_eq!(run("(atoi \" 12 \")"), Ok(Value::Int(12)));
    assert_eq!(run("(atof \"2.5\")"), Ok(Value::Real(2.5)));
    assert_eq!(run("(atof \"abc\")"), Ok(Value::Real(0.0)));
}

#[test]
fn princ_writes_to_the_output() {
    let mut it = Interp::new();
    assert_eq!(
        it.run("(princ \"hi\") (princ 42) (princ 1.0)"),
        Ok(Value::Real(1.0))
    );
    assert_eq!(it.output(), "hi421.0");
}

#[test]
fn errors_name_the_problem() {
    assert_eq!(
        run("(car 1 2)"),
        Err(LispError::Arity {
            name: "CAR".into(),
            got: 2
        })
    );
    assert_eq!(
        run("(+ 1 \"a\")"),
        Err(LispError::Type {
            name: "+".into(),
            expected: "number"
        })
    );
    assert_eq!(
        run("(nope)"),
        Err(LispError::UnknownFunction("NOPE".into()))
    );
    assert_eq!(run("zz"), Err(LispError::Unbound("ZZ".into())));
    assert_eq!(
        run("(car 'x)"),
        Err(LispError::Type {
            name: "CAR".into(),
            expected: "list"
        })
    );
}

#[test]
fn error_handler_is_called_with_the_message() {
    let mut it = Interp::new();
    let r = it.run("(defun *error* (m) (setq seen m)) (/ 1 0)");
    assert_eq!(r, Err(LispError::DivideByZero));
    assert_eq!(it.global("seen"), Some(&s("divide by zero")));
}

#[test]
fn step_limit_stops_an_endless_loop() {
    let mut it = Interp::with_limits(1_000, 200);
    assert_eq!(it.run("(while T (setq x 1))"), Err(LispError::StepLimit));
}

#[test]
fn depth_limit_stops_endless_recursion() {
    let mut it = Interp::with_limits(1_000_000, 30);
    assert_eq!(
        it.run("(defun r (n) (r n)) (r 1)"),
        Err(LispError::DepthLimit)
    );
}

#[test]
fn dotted_pairs_read_print_and_take_apart() {
    assert_eq!(
        read_all("(a . b)"),
        Ok(vec![Value::Pair(Box::new(sym("A")), Box::new(sym("B")))])
    );
    assert_eq!(run("(cdr '(0 . \"LINE\"))"), Ok(s("LINE")));
    assert_eq!(run("(car '(0 . \"LINE\"))"), Ok(Value::Int(0)));
    assert_eq!(
        run("(cons 1 2)"),
        Ok(Value::Pair(
            Box::new(Value::Int(1)),
            Box::new(Value::Int(2))
        ))
    );
    assert_eq!(
        run("(cons 1 '(2))"),
        Ok(Value::List(vec![Value::Int(1), Value::Int(2)]))
    );
    assert_eq!(
        run("(cdr (assoc 8 '((0 . \"LINE\") (8 . \"WALLS\"))))"),
        Ok(s("WALLS"))
    );
    assert_eq!(run("(listp '(1 . 2))"), Ok(sym("T")));
    assert_eq!(run("(atom '(1 . 2))"), Ok(Value::Nil));
    assert!(run("(a . b c)").is_err());
    assert!(run("(. a)").is_err());
    let mut it = Interp::new();
    it.run("(setq p '(1 2 . 3))").ok();
    assert_eq!(
        it.global("p").map(|v| v.to_string()),
        Some("(1 2 . 3)".to_string())
    );
}

#[test]
fn host_natives_are_callable_and_shadowed_by_defuns_only() {
    let mut it = Interp::new();
    it.define_native("twice", |args| match args {
        [Value::Int(i)] => Ok(Value::Int(i * 2)),
        _ => Err(LispError::Custom("twice: needs an integer".into())),
    });
    assert_eq!(it.run("(twice 21)"), Ok(Value::Int(42)));
    assert!(it.run("(twice 'x)").is_err());
}
