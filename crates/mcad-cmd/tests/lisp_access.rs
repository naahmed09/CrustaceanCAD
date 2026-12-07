//! LISP drawing access (P9.2) run end to end against a database.

use std::cell::RefCell;
use std::rc::Rc;

use mcad_cmd::lispaccess::{DrawingEnv, install};
use mcad_db::{Handle, ObjectKind, TableKind};
use mcad_lisp::{Interp, LispError, Value};

fn setup() -> (Interp, Rc<RefCell<DrawingEnv>>) {
    let env = Rc::new(RefCell::new(DrawingEnv::default()));
    let mut it = Interp::new();
    install(&mut it, &env);
    (it, env)
}

#[test]
fn entmake_then_entget_reads_back_the_line() {
    let (mut it, _env) = setup();
    let src =
        "(setq l (entmake '((0 . \"LINE\") (8 . \"WALLS\") (10 0.0 0.0 0.0) (11 10.0 5.0 0.0))))
               (cdr (assoc 8 (entget l)))";
    assert_eq!(it.run(src), Ok(Value::Str("WALLS".into())));
    assert_eq!(
        it.run("(cdr (assoc 0 (entget l)))"),
        Ok(Value::Str("LINE".into()))
    );
    assert_eq!(
        it.run("(cdr (assoc 11 (entget l)))"),
        Ok(Value::List(vec![
            Value::Real(10.0),
            Value::Real(5.0),
            Value::Real(0.0)
        ]))
    );
}

#[test]
fn entmod_changes_the_layer_and_geometry() {
    let (mut it, env) = setup();
    it.run("(setq l (entmake '((0 . \"LINE\") (10 0 0 0) (11 1 1 0))))")
        .expect("made");
    let src = "(entmod (cons '(8 . \"DOORS\") (cons '(11 4.0 4.0 0.0) (entget l))))
               (cdr (assoc 8 (entget l)))";
    assert_eq!(it.run(src), Ok(Value::Str("DOORS".into())));
    let handle = Handle(match it.global("l") {
        Some(Value::EName(h)) => *h,
        _ => panic!("no ename"),
    });
    let env = env.borrow();
    match &env.db.get(handle).expect("entity").kind {
        ObjectKind::Entity { geometry, .. } => match geometry {
            mcad_db::Entity::Line(seg) => assert_eq!(seg.b.x, 4.0),
            other => panic!("not a line: {other:?}"),
        },
        other => panic!("not an entity: {other:?}"),
    }
}

#[test]
fn entmod_rejects_a_missing_name_and_bad_codes() {
    let (mut it, _env) = setup();
    it.run("(setq l (entmake '((0 . \"CIRCLE\") (10 0 0 0) (40 2.0))))")
        .expect("made");
    assert!(it.run("(entmod '((8 . \"X\")))").is_err());
    assert!(it.run("(entmod (cons '(-1 . nil) (entget l)))").is_err());
    assert!(it.run("(entmod (cons '(40 . -1.0) (entget l)))").is_err());
}

#[test]
fn entmake_checks_its_input() {
    let (mut it, _env) = setup();
    assert!(
        it.run("(entmake '((0 . \"LINE\") (10 0 0 0)))").is_err(),
        "missing 11"
    );
    assert!(
        it.run("(entmake '((0 . \"CIRCLE\") (10 0 0 0) (40 0.0)))")
            .is_err()
    );
    assert!(it.run("(entmake '((0 . \"SPLINE\")))").is_err());
    assert!(it.run("(entmake '((10 0 0 0)))").is_err());
}

#[test]
fn entdel_erases_and_then_entget_gives_nil() {
    let (mut it, _env) = setup();
    it.run("(setq l (entmake '((0 . \"LINE\") (10 0 0 0) (11 1 0 0))))")
        .expect("made");
    assert!(it.run("(entdel l)").is_ok());
    assert_eq!(it.run("(entget l)"), Ok(Value::Nil));
}

#[test]
fn ssget_window_and_layer_filters() {
    let (mut it, _env) = setup();
    it.run(
        "(entmake '((0 . \"LINE\") (8 . \"WALLS\") (10 0 0 0) (11 2 2 0)))
         (entmake '((0 . \"LINE\") (8 . \"DOORS\") (10 0 0 0) (11 2 2 0)))
         (entmake '((0 . \"CIRCLE\") (8 . \"WALLS\") (10 50 50 0) (40 1.0)))",
    )
    .expect("made");
    assert_eq!(it.run("(sslength (ssget \"X\"))"), Ok(Value::Int(3)));
    assert_eq!(
        it.run("(sslength (ssget \"X\" '((8 . \"WALLS\"))))"),
        Ok(Value::Int(2))
    );
    assert_eq!(
        it.run("(sslength (ssget \"X\" '((0 . \"LINE\") (8 . \"WALLS\"))))"),
        Ok(Value::Int(1))
    );
    assert_eq!(
        it.run("(sslength (ssget \"W\" '(-1 -1 0) '(5 5 0)))"),
        Ok(Value::Int(2))
    );
    assert_eq!(it.run("(ssget \"X\" '((0 . \"TEXT\")))"), Ok(Value::Nil));
    assert_eq!(it.run("(ssget)"), Ok(Value::Nil));
    assert!(it.run("(ssget \"X\" '((62 . 1)))").is_err());
}

#[test]
fn ssname_gives_entity_names_in_order() {
    let (mut it, _env) = setup();
    it.run("(entmake '((0 . \"LINE\") (10 0 0 0) (11 1 1 0)))")
        .expect("made");
    it.run("(entmake '((0 . \"LINE\") (10 0 0 0) (11 1 1 0)))")
        .expect("made");
    it.run("(setq ss (ssget \"X\"))").expect("selected");
    assert_eq!(it.run("(ssname ss 9)"), Ok(Value::Nil));
    assert!(matches!(it.run("(ssname ss 0)"), Ok(Value::EName(_))));
    assert!(it.run("(sslength 5)").is_err());
}

#[test]
fn tblsearch_finds_layers_without_regard_to_case() {
    let (mut it, env) = setup();
    env.borrow_mut()
        .db
        .insert(
            ObjectKind::TableRecord {
                table: TableKind::Layer,
                name: "Walls".into(),
                color: 3,
            },
            None,
        )
        .expect("inserted");
    assert_eq!(
        it.run("(cdr (assoc 62 (tblsearch \"LAYER\" \"WALLS\")))"),
        Ok(Value::Int(3))
    );
    assert_eq!(it.run("(tblsearch \"LAYER\" \"nope\")"), Ok(Value::Nil));
    assert!(it.run("(tblsearch \"WIDGET\" \"x\")").is_err());
}

#[test]
fn dictsearch_finds_an_entry_in_a_dictionary() {
    let (mut it, env) = setup();
    let target = env
        .borrow_mut()
        .db
        .insert(
            ObjectKind::TableRecord {
                table: TableKind::Layer,
                name: "Notes".into(),
                color: 7,
            },
            None,
        )
        .expect("inserted");
    let mut map = std::collections::BTreeMap::new();
    map.insert("Notes".to_string(), target);
    let dict = env
        .borrow_mut()
        .db
        .insert(ObjectKind::Dictionary(map), None)
        .expect("dictionary");
    it.define_native("TESTDICT", move |_| Ok(Value::EName(dict.0)));
    assert_eq!(
        it.run("(cdr (assoc 2 (dictsearch (testdict) \"notes\")))"),
        Ok(Value::Str("Notes".into()))
    );
    assert_eq!(it.run("(dictsearch (testdict) \"zzz\")"), Ok(Value::Nil));
}

#[test]
fn getvar_and_setvar_use_the_variable_type() {
    let (mut it, _env) = setup();
    assert_eq!(
        it.run("(getvar \"LTSCALE\")")
            .map(|v| matches!(v, Value::Real(_))),
        Ok(true)
    );
    assert_eq!(it.run("(setvar \"LTSCALE\" 2.5)"), Ok(Value::Real(2.5)));
    assert_eq!(it.run("(getvar \"LTSCALE\")"), Ok(Value::Real(2.5)));
    assert!(it.run("(getvar \"NOPE_VAR\")").is_err());
    assert!(it.run("(setvar \"LTSCALE\" -1)").is_err(), "out of range");
}

#[test]
fn host_errors_come_back_as_lisp_errors_and_run_handler() {
    let (mut it, _env) = setup();
    let r = it.run("(defun *error* (m) (setq seen m)) (entget 5)");
    assert!(matches!(r, Err(LispError::Type { .. })));
    assert!(it.global("seen").is_some());
}
