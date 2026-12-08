//! Command integration for LISP (P9.3, partial).
//!
//! `command` and `vl-cmdf` type a sequence of answers into the command session (`crate::Session`) in
//! `DrawingEnv::session`, one per argument. Strings are typed as they are, numbers are typed as
//! text, and a point list such as `(1.0 2.0)` is typed as `1,2`. A nil argument is skipped, and
//! `""` is Enter. A cancelled or failed command is returned as a LISP error.
//!
//! The get functions (`getpoint`, `getstring`, `getint`, `getreal`, `getdist`) do not read a
//! user. They take the next text from `DrawingEnv::inputs`, and an empty queue is an error.
//! `ESC` in the queue gives nil, as Esc does in a reference application.
//!
//! Not done: a live user; re-prompting after a bad answer (the error is returned instead);
//! keyword checks from `initget`; `getkword`, `getcorner`, `getangle` and entity selection
//! prompts; and the drawing command handlers, which the host registers on the session.
//! Whether `command` matches the reference application on edge cases is unconfirmed.

use std::cell::RefCell;
use std::rc::Rc;

use mcad_lisp::{Interp, LispError, Value};

use crate::Outcome;
use crate::draw::parse_point;
use crate::lispaccess::{DrawingEnv, point_of, point_value};

type R = Result<Value, LispError>;

/// Adds `command`, `vl-cmdf` and the get functions to `interp`. They share `env` with the host.
pub fn install(interp: &mut Interp, env: &Rc<RefCell<DrawingEnv>>) {
    let e = Rc::clone(env);
    interp.define_native("COMMAND", move |a| command(&mut e.borrow_mut(), a));
    let e = Rc::clone(env);
    interp.define_native("VL-CMDF", move |a| command(&mut e.borrow_mut(), a));
    let e = Rc::clone(env);
    interp.define_native("GETPOINT", move |a| getpoint(&mut e.borrow_mut(), a));
    let e = Rc::clone(env);
    interp.define_native("GETSTRING", move |a| getstring(&mut e.borrow_mut(), a));
    let e = Rc::clone(env);
    interp.define_native("GETINT", move |a| {
        getnumber(&mut e.borrow_mut(), a, Kind::Int)
    });
    let e = Rc::clone(env);
    interp.define_native("GETREAL", move |a| {
        getnumber(&mut e.borrow_mut(), a, Kind::Real)
    });
    let e = Rc::clone(env);
    interp.define_native("GETDIST", move |a| {
        getnumber(&mut e.borrow_mut(), a, Kind::Real)
    });
}

fn custom(msg: impl Into<String>) -> LispError {
    LispError::Custom(msg.into())
}

/// The text one argument types into a command, or `None` for a nil argument.
fn token(v: &Value) -> Result<Option<String>, LispError> {
    Ok(Some(match v {
        Value::Nil => return Ok(None),
        Value::Str(s) => s.clone(),
        Value::Int(i) => i.to_string(),
        Value::Real(r) => r.to_string(),
        Value::List(_) => {
            let p = point_of("COMMAND", v)?;
            format!("{},{}", p.x, p.y)
        }
        _ => {
            return Err(LispError::Type {
                name: "COMMAND".into(),
                expected: "string, number or point",
            });
        }
    }))
}

fn command(env: &mut DrawingEnv, args: &[Value]) -> R {
    for arg in args {
        let Some(text) = token(arg)? else {
            continue;
        };
        match env.session.input(&text) {
            Outcome::Ask(_) | Outcome::Done => {}
            Outcome::Cancelled => return Err(custom("command cancelled")),
            Outcome::Error(msg) => return Err(custom(msg)),
        }
    }
    Ok(Value::Nil)
}

/// Takes the next scripted answer, recording the prompt. `Ok(None)` means Esc.
fn next_input(env: &mut DrawingEnv, prompt: Option<&Value>) -> Result<Option<String>, LispError> {
    if let Some(Value::Str(p)) = prompt {
        env.prompts.push(p.clone());
    }
    match env.inputs.pop_front() {
        None => Err(custom("no scripted input for this prompt")),
        Some(t) if t.eq_ignore_ascii_case("ESC") => Ok(None),
        Some(t) => Ok(Some(t)),
    }
}

fn getpoint(env: &mut DrawingEnv, args: &[Value]) -> R {
    let Some(text) = next_input(env, args.first())? else {
        return Ok(Value::Nil);
    };
    match parse_point(&text, None) {
        Some(p) => Ok(point_value(p)),
        None => Err(custom(format!("getpoint: {text} is not a point"))),
    }
}

fn getstring(env: &mut DrawingEnv, args: &[Value]) -> R {
    let prompt = args.iter().find(|a| matches!(a, Value::Str(_)));
    Ok(match next_input(env, prompt)? {
        Some(text) => Value::Str(text),
        None => Value::Nil,
    })
}

#[derive(Clone, Copy)]
enum Kind {
    Int,
    Real,
}

fn getnumber(env: &mut DrawingEnv, args: &[Value], kind: Kind) -> R {
    let Some(text) = next_input(env, args.first())? else {
        return Ok(Value::Nil);
    };
    let t = text.trim();
    match kind {
        Kind::Int => t
            .parse::<i64>()
            .map(Value::Int)
            .map_err(|_| custom(format!("getint: {text} is not an integer"))),
        Kind::Real => t
            .parse::<f64>()
            .ok()
            .filter(|r| r.is_finite())
            .map(Value::Real)
            .ok_or_else(|| custom(format!("getreal: {text} is not a number"))),
    }
}
