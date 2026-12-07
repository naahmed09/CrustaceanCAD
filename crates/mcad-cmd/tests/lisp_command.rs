//! LISP command integration (P9.3): `command`, `vl-cmdf` and the get functions against a
//! command session with a two-point LINE handler.

use std::cell::RefCell;
use std::rc::Rc;

use mcad_cmd::lispaccess::DrawingEnv;
use mcad_cmd::lispcmd::install;
use mcad_cmd::{Outcome, Session};
use mcad_lisp::{Interp, LispError, Value};

/// A LINE that asks for two points. The points it gets are kept in the session scratch list.
fn line(s: &mut Session, text: &str) -> Outcome {
    if !text.is_empty() {
        s.scratch().push(text.to_string());
    }
    match s.scratch().len() {
        0 => Outcome::Ask("Specify first point:".into()),
        1 => Outcome::Ask("Specify next point:".into()),
        _ => Outcome::Done,
    }
}

fn setup() -> (Interp, Rc<RefCell<DrawingEnv>>) {
    let env = Rc::new(RefCell::new(DrawingEnv::default()));
    env.borrow_mut().session.register("LINE", line);
    let mut it = Interp::new();
    install(&mut it, &env);
    (it, env)
}

fn scratch(env: &Rc<RefCell<DrawingEnv>>) -> Vec<String> {
    env.borrow_mut().session.scratch().clone()
}

#[test]
fn command_types_strings_numbers_and_points() {
    let (mut it, env) = setup();
    assert_eq!(it.run("(command \"LINE\" '(0 0) '(10 0))"), Ok(Value::Nil));
    assert_eq!(scratch(&env), vec!["0,0".to_string(), "10,0".to_string()]);
}

#[test]
fn vl_cmdf_is_the_same_as_command() {
    let (mut it, env) = setup();
    it.run("(vl-cmdf \"LINE\" '(1.5 2) '(3 4.25))")
        .expect("ran");
    assert_eq!(
        scratch(&env),
        vec!["1.5,2".to_string(), "3,4.25".to_string()]
    );
}

#[test]
fn nil_arguments_are_skipped() {
    let (mut it, env) = setup();
    it.run("(command \"LINE\" nil '(0 0) nil '(1 1))")
        .expect("ran");
    assert_eq!(scratch(&env), vec!["0,0".to_string(), "1,1".to_string()]);
}

#[test]
fn unknown_command_is_a_lisp_error() {
    let (mut it, _env) = setup();
    let r = it.run("(command \"NOSUCH\")");
    assert!(matches!(r, Err(LispError::Custom(m)) if m.contains("unknown command")));
}

#[test]
fn esc_cancels_the_command_as_an_error() {
    let (mut it, _env) = setup();
    assert_eq!(
        it.run("(command \"LINE\" '(0 0) \"ESC\")"),
        Err(LispError::Custom("command cancelled".into()))
    );
}

#[test]
fn get_functions_read_scripted_input_and_record_prompts() {
    let (mut it, env) = setup();
    env.borrow_mut().inputs.extend([
        "3,4".to_string(),
        "name".to_string(),
        "12".to_string(),
        "2.5".to_string(),
    ]);
    assert_eq!(
        it.run("(getpoint \"Pick a point:\")"),
        Ok(Value::List(vec![
            Value::Real(3.0),
            Value::Real(4.0),
            Value::Real(0.0)
        ]))
    );
    assert_eq!(
        it.run("(getstring \"Name:\")"),
        Ok(Value::Str("name".into()))
    );
    assert_eq!(it.run("(getint)"), Ok(Value::Int(12)));
    assert_eq!(it.run("(getreal)"), Ok(Value::Real(2.5)));
    assert_eq!(
        env.borrow().prompts,
        vec!["Pick a point:".to_string(), "Name:".to_string()]
    );
}

#[test]
fn esc_in_a_get_function_gives_nil() {
    let (mut it, env) = setup();
    env.borrow_mut().inputs.push_back("ESC".into());
    assert_eq!(it.run("(getpoint)"), Ok(Value::Nil));
}

#[test]
fn a_get_function_with_no_input_is_an_error() {
    let (mut it, _env) = setup();
    assert!(it.run("(getstring \"Name:\")").is_err());
}

#[test]
fn bad_numbers_and_points_are_errors() {
    let (mut it, env) = setup();
    env.borrow_mut()
        .inputs
        .extend(["x".to_string(), "abc".to_string(), "nan".to_string()]);
    assert!(it.run("(getint)").is_err());
    assert!(it.run("(getpoint)").is_err());
    assert!(it.run("(getreal)").is_err());
}

#[test]
fn a_lisp_program_can_draw_with_get_functions_and_command() {
    let (mut it, env) = setup();
    env.borrow_mut()
        .inputs
        .extend(["0,0".to_string(), "5,5".to_string()]);
    let src =
        "(setq p1 (getpoint \"First:\")) (setq p2 (getpoint \"Second:\")) (command \"LINE\" p1 p2)";
    assert_eq!(it.run(src), Ok(Value::Nil));
    assert_eq!(scratch(&env), vec!["0,0".to_string(), "5,5".to_string()]);
}
