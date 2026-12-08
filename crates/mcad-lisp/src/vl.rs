//! extended LISP functions (P9.4, partial): the `vl-*` functions that work on values and text, and
//! a `vlax-` subset that needs no COM (`vlax-3d-point`). Any other `vla-` or `vlax-` name fails
//! with a clear error, because COM is not available.
//!
//! Not done: the functions that take a function argument (`vl-remove-if`, `vl-sort`,
//! `vl-position` with a predicate), since there are no lambdas yet; `vl-catch-all-apply` and
//! `vl-catch-all-error-p`; COM (`vlax-get`, `vlax-put`, `vlax-invoke`, `vla-*`); and the
//! filename directory function. Names and results are unconfirmed against a reference application.

use crate::builtins::values_equal;
use crate::value::Value;
use crate::{LispError, arity, type_err};

type R = Result<Value, LispError>;

/// Calls the extended LISP function `name`, or returns `None` if there is no such function.
pub(crate) fn apply(name: &str, args: &[Value]) -> Option<R> {
    let result = match name {
        "VL-CONSP" => {
            one(name, args).map(|x| Value::from_bool(matches!(x, Value::List(_) | Value::Pair(..))))
        }
        "VL-SYMBOLP" => {
            one(name, args).map(|x| Value::from_bool(matches!(x, Value::Sym(_) | Value::Nil)))
        }
        "VL-STRINGP" => one(name, args).map(|x| Value::from_bool(matches!(x, Value::Str(_)))),
        "VL-LIST-LENGTH" => one(name, args).and_then(|l| match l {
            Value::Nil => Ok(Value::Int(0)),
            Value::List(items) => Ok(Value::Int(items.len() as i64)),
            _ => Err(type_err(name, "list")),
        }),
        "VL-POSITION" => two(name, args).and_then(|(item, l)| match l {
            Value::Nil => Ok(Value::Nil),
            Value::List(items) => Ok(items
                .iter()
                .position(|x| values_equal(item, x))
                .map_or(Value::Nil, |i| Value::Int(i as i64))),
            _ => Err(type_err(name, "list")),
        }),
        "VL-STRING-SEARCH" => string_search(name, args),
        "VL-STRING-POSITION" => string_position(name, args),
        "VL-STRING-LEFT-TRIM" => trim(name, args, true, false),
        "VL-STRING-RIGHT-TRIM" => trim(name, args, false, true),
        "VL-STRING-TRIM" => trim(name, args, true, true),
        "VL-STRING->LIST" => one(name, args).and_then(|s| match s {
            Value::Str(s) => Ok(Value::list(
                s.chars()
                    .map(|c| Value::Int(i64::from(u32::from(c))))
                    .collect(),
            )),
            _ => Err(type_err(name, "string")),
        }),
        "VL-LIST->STRING" => one(name, args).and_then(|l| {
            let codes = match l {
                Value::Nil => Vec::new(),
                Value::List(items) => items.clone(),
                _ => return Err(type_err(name, "list")),
            };
            let mut out = String::new();
            for c in codes {
                let Value::Int(code) = c else {
                    return Err(type_err(name, "list of integers"));
                };
                let ch = u32::try_from(code)
                    .ok()
                    .and_then(char::from_u32)
                    .ok_or_else(|| {
                        LispError::Custom("vl-list->string: code out of range".into())
                    })?;
                out.push(ch);
            }
            Ok(Value::Str(out))
        }),
        "VL-PRINC-TO-STRING" => one(name, args).map(|x| Value::Str(x.to_string())),
        "VL-PRIN1-TO-STRING" => one(name, args).map(|x| match x {
            Value::Str(s) => Value::Str(format!(
                "\"{}\"",
                s.replace('\\', "\\\\").replace('"', "\\\"")
            )),
            other => Value::Str(other.to_string()),
        }),
        "VL-FILENAME-BASE" => one(name, args).and_then(|f| {
            let f = text(name, f)?;
            let base = f.rsplit(['/', '\\']).next().unwrap_or("");
            let stem = base.rsplit_once('.').map_or(base, |(s, _)| s);
            Ok(Value::Str(stem.to_string()))
        }),
        "VL-FILENAME-EXTENSION" => one(name, args).and_then(|f| {
            let f = text(name, f)?;
            let base = f.rsplit(['/', '\\']).next().unwrap_or("");
            Ok(match base.rsplit_once('.') {
                Some((_, ext)) => Value::Str(ext.to_string()),
                None => Value::Nil,
            })
        }),
        "VL-LOAD-COM" => Ok(Value::Nil),
        "VLAX-3D-POINT" => vlax_point(name, args),
        n if n.starts_with("VLA") => {
            Err(LispError::Custom(format!("{name}: COM is not available")))
        }
        _ => return None,
    };
    Some(result)
}

fn one<'a>(name: &str, args: &'a [Value]) -> Result<&'a Value, LispError> {
    match args {
        [x] => Ok(x),
        _ => Err(arity(name, args.len())),
    }
}

fn two<'a>(name: &str, args: &'a [Value]) -> Result<(&'a Value, &'a Value), LispError> {
    match args {
        [x, y] => Ok((x, y)),
        _ => Err(arity(name, args.len())),
    }
}

fn text<'a>(name: &str, v: &'a Value) -> Result<&'a str, LispError> {
    match v {
        Value::Str(s) => Ok(s),
        _ => Err(type_err(name, "string")),
    }
}

/// `(vl-string-search pattern string [start])`: the character index of the first match at or
/// after `start`, or nil.
fn string_search(name: &str, args: &[Value]) -> R {
    let (pat, s, start) = match args {
        [p, s] => (p, s, 0),
        [p, s, Value::Int(st)] if *st >= 0 => (p, s, usize::try_from(*st).unwrap_or(0)),
        _ => return Err(arity(name, args.len())),
    };
    let pat: Vec<char> = text(name, pat)?.chars().collect();
    let hay: Vec<char> = text(name, s)?.chars().collect();
    if pat.len() > hay.len() {
        return Ok(Value::Nil);
    }
    let found = (start..=hay.len().saturating_sub(pat.len()))
        .find(|&i| hay.iter().skip(i).take(pat.len()).eq(pat.iter()));
    Ok(found.map_or(Value::Nil, |i| Value::Int(i as i64)))
}

/// `(vl-string-position char-code string [start])`: the index of the first character with that
/// code, or nil.
fn string_position(name: &str, args: &[Value]) -> R {
    let (code, s, start) = match args {
        [Value::Int(c), s] => (*c, s, 0),
        [Value::Int(c), s, Value::Int(st)] if *st >= 0 => {
            (*c, s, usize::try_from(*st).unwrap_or(0))
        }
        _ => return Err(type_err(name, "character code, string and optional start")),
    };
    let target = u32::try_from(code).ok().and_then(char::from_u32);
    let found = text(name, s)?
        .chars()
        .enumerate()
        .skip(start)
        .find(|(_, c)| Some(*c) == target)
        .map(|(i, _)| i);
    Ok(found.map_or(Value::Nil, |i| Value::Int(i as i64)))
}

/// Trims characters from either end. The form with two arguments is `(chars string)`, as in
/// classic CAD LISP. The one-argument form trims whitespace.
fn trim(name: &str, args: &[Value], left: bool, right: bool) -> R {
    let (s, chars): (&str, Option<&str>) = match args {
        [s] => (text(name, s)?, None),
        [set, s] => (text(name, s)?, Some(text(name, set)?)),
        _ => return Err(arity(name, args.len())),
    };
    let is_trim = |c: char| match chars {
        Some(set) => set.contains(c),
        None => c.is_whitespace(),
    };
    let mut out = s;
    if left {
        out = out.trim_start_matches(is_trim);
    }
    if right {
        out = out.trim_end_matches(is_trim);
    }
    Ok(Value::Str(out.to_string()))
}

/// `(vlax-3d-point x y [z])` or `(vlax-3d-point '(x y [z]))`: a three-item point list.
fn vlax_point(name: &str, args: &[Value]) -> R {
    let nums: Vec<f64> = match args {
        [Value::List(items)] => items.iter().map(real).collect::<Result<_, _>>()?,
        [_, _] | [_, _, _] => args.iter().map(real).collect::<Result<_, _>>()?,
        _ => return Err(arity(name, args.len())),
    };
    let [x, y, z @ ..] = nums.as_slice() else {
        return Err(type_err(name, "point"));
    };
    Ok(Value::List(vec![
        Value::Real(*x),
        Value::Real(*y),
        Value::Real(z.first().copied().unwrap_or(0.0)),
    ]))
}

fn real(v: &Value) -> Result<f64, LispError> {
    match v {
        Value::Int(i) => Ok(*i as f64),
        Value::Real(r) if r.is_finite() => Ok(*r),
        _ => Err(type_err("VLAX-3D-POINT", "number")),
    }
}
