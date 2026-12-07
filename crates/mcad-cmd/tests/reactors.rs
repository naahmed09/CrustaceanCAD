//! Reactors (P9.8): object, editor and command events, topic filtering and removal.

use std::cell::RefCell;
use std::rc::Rc;

use mcad_cmd::reactors::{Event, ObjectEvent, Reactors, Topic};
use mcad_cmd::{Outcome, Session};
use mcad_db::{Database, Entity, Handle, ObjectKind, TableKind};
use mcad_geom::{LineSeg, Point2};

type Log = Rc<RefCell<Vec<Event>>>;

fn log() -> Log {
    Rc::new(RefCell::new(Vec::new()))
}

fn line_kind() -> ObjectKind {
    ObjectKind::Entity {
        geometry: Entity::Line(LineSeg {
            a: Point2::new(0.0, 0.0),
            b: Point2::new(1.0, 1.0),
        }),
        layer: "0".into(),
        extra: Vec::new(),
    }
}

#[test]
fn object_changes_are_reported_in_order() {
    let mut hub = Reactors::new();
    let mut db = Database::new();
    let seen = log();
    let s = Rc::clone(&seen);
    hub.subscribe(&[Topic::Object], move |e| s.borrow_mut().push(e.clone()));
    let h = hub.db_insert(&mut db, line_kind(), None).expect("inserted");
    hub.db_replace(&mut db, h, line_kind()).expect("replaced");
    hub.db_erase(&mut db, h).expect("erased");
    assert_eq!(
        *seen.borrow(),
        vec![
            Event::Object(ObjectEvent::Inserted(h)),
            Event::Object(ObjectEvent::Modified(h)),
            Event::Object(ObjectEvent::Erased(h)),
        ]
    );
}

#[test]
fn a_failed_change_reports_nothing() {
    let mut hub = Reactors::new();
    let mut db = Database::new();
    let seen = log();
    let s = Rc::clone(&seen);
    hub.subscribe(&[Topic::Object], move |e| s.borrow_mut().push(e.clone()));
    assert!(hub.db_erase(&mut db, Handle(999)).is_err());
    assert!(seen.borrow().is_empty());
}

#[test]
fn subscribers_only_hear_their_topics() {
    let mut hub = Reactors::new();
    let mut db = Database::new();
    let objects = log();
    let commands = log();
    let o = Rc::clone(&objects);
    let c = Rc::clone(&commands);
    hub.subscribe(&[Topic::Object], move |e| o.borrow_mut().push(e.clone()));
    hub.subscribe(&[Topic::Command], move |e| c.borrow_mut().push(e.clone()));
    hub.db_insert(&mut db, line_kind(), None).expect("inserted");
    assert_eq!(objects.borrow().len(), 1);
    assert!(commands.borrow().is_empty());
}

#[test]
fn a_removed_subscription_hears_nothing_more() {
    let mut hub = Reactors::new();
    let mut db = Database::new();
    let seen = log();
    let s = Rc::clone(&seen);
    let id = hub.subscribe(&[Topic::Object], move |e| s.borrow_mut().push(e.clone()));
    hub.db_insert(&mut db, line_kind(), None).expect("inserted");
    assert!(hub.remove(id));
    assert!(!hub.remove(id), "a second remove finds nothing");
    hub.db_insert(&mut db, line_kind(), None).expect("inserted");
    assert_eq!(seen.borrow().len(), 1);
    assert!(hub.is_empty());
}

#[test]
fn a_line_command_reports_its_start_prompts_and_end() {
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
    let mut session = Session::new();
    session.register("LINE", line);
    let mut hub = Reactors::new();
    let seen = log();
    let s = Rc::clone(&seen);
    hub.subscribe(&[Topic::Command, Topic::Editor], move |e| {
        s.borrow_mut().push(e.clone())
    });
    assert_eq!(
        hub.input(&mut session, "LINE"),
        Outcome::Ask("Specify first point:".into())
    );
    hub.input(&mut session, "0,0");
    hub.input(&mut session, "1,1");
    assert_eq!(
        *seen.borrow(),
        vec![
            Event::CommandStarted("LINE".into()),
            Event::Prompt("Specify first point:".into()),
            Event::Prompt("Specify next point:".into()),
            Event::CommandEnded {
                name: "LINE".into(),
                ok: true
            },
        ]
    );
}

#[test]
fn a_cancelled_command_ends_with_ok_false() {
    fn wait(_: &mut Session, _: &str) -> Outcome {
        Outcome::Ask("Pick:".into())
    }
    let mut session = Session::new();
    session.register("PICK", wait);
    let mut hub = Reactors::new();
    let seen = log();
    let s = Rc::clone(&seen);
    hub.subscribe(&[Topic::Command, Topic::Editor], move |e| {
        s.borrow_mut().push(e.clone())
    });
    hub.input(&mut session, "PICK");
    hub.input(&mut session, "ESC");
    let events = seen.borrow().clone();
    assert!(events.contains(&Event::Cancelled));
    assert_eq!(
        events.last(),
        Some(&Event::CommandEnded {
            name: "PICK".into(),
            ok: false
        })
    );
}

#[test]
fn an_unknown_command_reports_an_error_and_no_start() {
    let mut session = Session::new();
    let mut hub = Reactors::new();
    let seen = log();
    let s = Rc::clone(&seen);
    hub.subscribe(&[Topic::Command, Topic::Editor], move |e| {
        s.borrow_mut().push(e.clone())
    });
    let outcome = hub.input(&mut session, "NOSUCH");
    assert!(matches!(outcome, Outcome::Error(_)));
    let events = seen.borrow().clone();
    assert_eq!(events.len(), 1);
    assert!(matches!(&events[0], Event::Error(m) if m.contains("unknown command")));
}

#[test]
fn an_object_reactor_can_track_a_table_record_too() {
    let mut hub = Reactors::new();
    let mut db = Database::new();
    let seen = log();
    let s = Rc::clone(&seen);
    hub.subscribe(&[Topic::Object], move |e| s.borrow_mut().push(e.clone()));
    let rec = ObjectKind::TableRecord {
        table: TableKind::Layer,
        name: "WALLS".into(),
        color: 3,
    };
    let h = hub.db_insert(&mut db, rec, None).expect("inserted");
    assert_eq!(
        *seen.borrow(),
        vec![Event::Object(ObjectEvent::Inserted(h))]
    );
}
