//! Built-in functions: arithmetic, comparison, logic, lists, strings and `princ`.
//!
//! Each function gets its arguments already evaluated. Names are upper case, as the reader
//! produces them.

use std::cmp::Ordering;

use crate::value::Value;
use crate::{LispError, arity, type_err};

type R = Result<Value, LispError>;

#[derive(Debug, Clone, Copy)]
enum Num {
    I(i64),
    R(f64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Add,
    Sub,
    Mul,
    Div,
}

/// Calls the built-in `name` with `args`, or returns `None` if there is no such built-in.
pub(crate) fn apply(name: &str, args: &[Value], out: &mut String) -> Option<R> {
    let result = match name {
        "+" => fold(name, args, Op::Add),
        "-" => fold(name, args, Op::Sub),
        "*" => fold(name, args, Op::Mul),
        "/" => fold(name, args, Op::Div),
        "1+" => unary(name, args, |n| arith(Op::Add, n, Num::I(1))),
        "1-" => unary(name, args, |n| arith(Op::Sub, n, Num::I(1))),
        "ABS" => unary(name, args, abs_num),
        "FIX" => unary(name, args, fix_num),
        "FLOAT" => unary(name, args, |n| Ok(Num::R(to_f(n)))),
        "REM" => rem(name, args),
        "MAX" => extreme(name, args, Ordering::Greater),
        "MIN" => extreme(name, args, Ordering::Less),
        "=" => compare(name, args, |o| o == Ordering::Equal),
        "/=" => match args {
            [_, _] => compare(name, args, |o| o != Ordering::Equal),
            _ => Err(arity(name, args.len())),
        },
        "<" => compare(name, args, |o| o == Ordering::Less),
        ">" => compare(name, args, |o| o == Ordering::Greater),
        "<=" => compare(name, args, |o| o != Ordering::Greater),
        ">=" => compare(name, args, |o| o != Ordering::Less),
        "NOT" | "NULL" => one(name, args).map(|x| Value::from_bool(!x.is_true())),
        "ATOM" => one(name, args)
            .map(|x| Value::from_bool(!matches!(x, Value::List(_) | Value::Pair(..)))),
        "LISTP" => one(name, args)
            .map(|x| Value::from_bool(matches!(x, Value::List(_) | Value::Pair(..) | Value::Nil))),
        "CAR" => one(name, args).and_then(|x| car_of(name, x)),
        "CDR" => one(name, args).and_then(|x| cdr_of(name, x)),
        "CADR" => one(name, args).and_then(|x| car_of(name, &cdr_of(name, x)?)),
        "CADDR" => one(name, args).and_then(|x| car_of(name, &cdr_of(name, &cdr_of(name, x)?)?)),
        "CONS" => two(name, args).map(|(x, l)| Value::cons(x.clone(), l.clone())),
        "LIST" => Ok(Value::list(args.to_vec())),
        "APPEND" => append(name, args),
        "LENGTH" => one(name, args)
            .and_then(|l| list_items(name, l))
            .map(|items| Value::Int(items.len() as i64)),
        "NTH" => two(name, args).and_then(|(n, l)| nth(name, n, l)),
        "LAST" => one(name, args).and_then(|l| {
            list_items(name, l).map(|items| match items.last() {
                Some(x) => Value::list(vec![x.clone()]),
                None => Value::Nil,
            })
        }),
        "REVERSE" => one(name, args).and_then(|l| {
            let mut items = list_items(name, l)?.to_vec();
            items.reverse();
            Ok(Value::list(items))
        }),
        "MEMBER" => two(name, args).and_then(|(x, l)| member(name, x, l)),
        "ASSOC" => two(name, args).and_then(|(key, l)| assoc(name, key, l)),
        "STRCAT" => strcat(name, args),
        "STRLEN" => one(name, args).and_then(|s| match s {
            Value::Str(s) => Ok(Value::Int(s.chars().count() as i64)),
            _ => Err(type_err(name, "string")),
        }),
        "SUBSTR" => substr(name, args),
        "CHR" => one(name, args).and_then(|n| match n {
            Value::Int(i) => u32::try_from(*i)
                .ok()
                .and_then(char::from_u32)
                .map(|c| Value::Str(c.to_string()))
                .ok_or_else(|| LispError::Custom("chr: code out of range".into())),
            _ => Err(type_err(name, "integer")),
        }),
        "ASCII" => one(name, args).and_then(|s| match s {
            Value::Str(s) => Ok(Value::Int(
                s.chars().next().map_or(0, |c| i64::from(u32::from(c))),
            )),
            _ => Err(type_err(name, "string")),
        }),
        "ITOA" => one(name, args).and_then(|n| match n {
            Value::Int(i) => Ok(Value::Str(i.to_string())),
            _ => Err(type_err(name, "integer")),
        }),
        "ATOI" => one(name, args).and_then(|s| match s {
            Value::Str(s) => Ok(Value::Int(s.trim().parse::<i64>().unwrap_or(0))),
            _ => Err(type_err(name, "string")),
        }),
        "ATOF" => one(name, args).and_then(|s| match s {
            Value::Str(s) => Ok(Value::Real(
                s.trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|r| r.is_finite())
                    .unwrap_or(0.0),
            )),
            _ => Err(type_err(name, "string")),
        }),
        "PRINC" => match args {
            [] => Ok(Value::Nil),
            [x] => {
                out.push_str(&x.to_string());
                Ok(x.clone())
            }
            _ => Err(arity(name, args.len())),
        },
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

fn num(name: &str, v: &Value) -> Result<Num, LispError> {
    match v {
        Value::Int(i) => Ok(Num::I(*i)),
        Value::Real(r) => Ok(Num::R(*r)),
        _ => Err(type_err(name, "number")),
    }
}

fn nums_of(name: &str, args: &[Value]) -> Result<Vec<Num>, LispError> {
    args.iter().map(|v| num(name, v)).collect()
}

fn to_f(n: Num) -> f64 {
    match n {
        Num::I(i) => i as f64,
        Num::R(r) => r,
    }
}

fn to_value(n: Num) -> Value {
    match n {
        Num::I(i) => Value::Int(i),
        Num::R(r) => Value::Real(r),
    }
}

fn cmp_num(a: Num, b: Num) -> Ordering {
    match (a, b) {
        (Num::I(x), Num::I(y)) => x.cmp(&y),
        _ => to_f(a).partial_cmp(&to_f(b)).unwrap_or(Ordering::Equal),
    }
}

fn arith(op: Op, a: Num, b: Num) -> Result<Num, LispError> {
    if let (Num::I(x), Num::I(y)) = (a, b) {
        let r = match op {
            Op::Add => x.checked_add(y),
            Op::Sub => x.checked_sub(y),
            Op::Mul => x.checked_mul(y),
            Op::Div => {
                if y == 0 {
                    return Err(LispError::DivideByZero);
                }
                x.checked_div(y)
            }
        };
        return r.map(Num::I).ok_or(LispError::Overflow);
    }
    let (x, y) = (to_f(a), to_f(b));
    let r = match op {
        Op::Add => x + y,
        Op::Sub => x - y,
        Op::Mul => x * y,
        Op::Div => {
            if y == 0.0 {
                return Err(LispError::DivideByZero);
            }
            x / y
        }
    };
    if r.is_finite() {
        Ok(Num::R(r))
    } else {
        Err(LispError::Overflow)
    }
}

/// `(+ a b ...)`, `(- a)` negates, `(/ a)` reciprocal. Integer division truncates.
fn fold(name: &str, args: &[Value], op: Op) -> R {
    let nums = nums_of(name, args)?;
    match nums.as_slice() {
        [] => match op {
            Op::Add => Ok(Value::Int(0)),
            Op::Mul => Ok(Value::Int(1)),
            _ => Err(arity(name, 0)),
        },
        [x] => match op {
            Op::Sub => Ok(to_value(arith(Op::Sub, Num::I(0), *x)?)),
            Op::Div => Ok(to_value(arith(Op::Div, Num::I(1), *x)?)),
            _ => Ok(to_value(*x)),
        },
        [first, rest @ ..] => {
            let mut acc = *first;
            for x in rest {
                acc = arith(op, acc, *x)?;
            }
            Ok(to_value(acc))
        }
    }
}

fn unary(name: &str, args: &[Value], f: impl FnOnce(Num) -> Result<Num, LispError>) -> R {
    let n = num(name, one(name, args)?)?;
    f(n).map(to_value)
}

fn abs_num(n: Num) -> Result<Num, LispError> {
    match n {
        Num::I(i) => i.checked_abs().map(Num::I).ok_or(LispError::Overflow),
        Num::R(r) => Ok(Num::R(r.abs())),
    }
}

fn fix_num(n: Num) -> Result<Num, LispError> {
    match n {
        Num::I(i) => Ok(Num::I(i)),
        Num::R(r) => {
            let t = r.trunc();
            if (-9.2e18..=9.2e18).contains(&t) {
                Ok(Num::I(t as i64))
            } else {
                Err(LispError::Overflow)
            }
        }
    }
}

fn rem(name: &str, args: &[Value]) -> R {
    let (a, b) = match args {
        [a, b] => (num(name, a)?, num(name, b)?),
        _ => return Err(arity(name, args.len())),
    };
    match (a, b) {
        (Num::I(x), Num::I(y)) => {
            if y == 0 {
                return Err(LispError::DivideByZero);
            }
            x.checked_rem(y).map(Value::Int).ok_or(LispError::Overflow)
        }
        _ => {
            let (x, y) = (to_f(a), to_f(b));
            if y == 0.0 {
                Err(LispError::DivideByZero)
            } else {
                Ok(Value::Real(x % y))
            }
        }
    }
}

/// `max` and `min`: returns the argument that wins, unchanged in type.
fn extreme(name: &str, args: &[Value], want: Ordering) -> R {
    let nums = nums_of(name, args)?;
    let Some((first, rest)) = nums.split_first() else {
        return Err(arity(name, 0));
    };
    let mut best = *first;
    for n in rest {
        if cmp_num(*n, best) == want {
            best = *n;
        }
    }
    Ok(to_value(best))
}

fn compare(name: &str, args: &[Value], ok: fn(Ordering) -> bool) -> R {
    let nums = nums_of(name, args)?;
    if nums.len() < 2 {
        return Err(arity(name, nums.len()));
    }
    let holds = nums.windows(2).all(|w| match w {
        [a, b] => ok(cmp_num(*a, *b)),
        _ => false,
    });
    Ok(Value::from_bool(holds))
}

/// Equality for `member` and `assoc`: numbers compare by value, and lists compare item by item.
pub(crate) fn values_equal(a: &Value, b: &Value) -> bool {
    if let (Ok(x), Ok(y)) = (num("=", a), num("=", b)) {
        return cmp_num(x, y) == Ordering::Equal;
    }
    match (a, b) {
        (Value::Nil, Value::Nil) => true,
        (Value::Str(x), Value::Str(y)) | (Value::Sym(x), Value::Sym(y)) => x == y,
        (Value::List(x), Value::List(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| values_equal(p, q))
        }
        (Value::Pair(a1, d1), Value::Pair(a2, d2)) => values_equal(a1, a2) && values_equal(d1, d2),
        (Value::EName(x), Value::EName(y)) => x == y,
        (Value::SelSet(x), Value::SelSet(y)) => x == y,
        _ => false,
    }
}

fn list_items<'a>(name: &str, v: &'a Value) -> Result<&'a [Value], LispError> {
    match v {
        Value::Nil => Ok(&[]),
        Value::List(items) => Ok(items),
        _ => Err(type_err(name, "list")),
    }
}

fn car_of(name: &str, v: &Value) -> R {
    match v {
        Value::Pair(car, _) => Ok((**car).clone()),
        _ => Ok(list_items(name, v)?.first().cloned().unwrap_or(Value::Nil)),
    }
}

/// The car of a list or pair, if it has one.
fn head(v: &Value) -> Option<&Value> {
    match v {
        Value::Pair(car, _) => Some(car),
        Value::List(items) => items.first(),
        _ => None,
    }
}

fn cdr_of(name: &str, v: &Value) -> R {
    match v {
        Value::Pair(_, cdr) => Ok((**cdr).clone()),
        _ => Ok(Value::list(
            list_items(name, v)?.get(1..).unwrap_or(&[]).to_vec(),
        )),
    }
}

fn append(name: &str, args: &[Value]) -> R {
    let mut out = Vec::new();
    for a in args {
        out.extend_from_slice(list_items(name, a)?);
    }
    Ok(Value::list(out))
}

fn nth(name: &str, n: &Value, l: &Value) -> R {
    let idx = match n {
        Value::Int(i) if *i >= 0 => usize::try_from(*i).unwrap_or(usize::MAX),
        _ => return Err(type_err(name, "non-negative integer")),
    };
    Ok(list_items(name, l)?.get(idx).cloned().unwrap_or(Value::Nil))
}

fn member(name: &str, x: &Value, l: &Value) -> R {
    let items = list_items(name, l)?;
    for (i, item) in items.iter().enumerate() {
        if values_equal(x, item) {
            return Ok(Value::list(items.get(i..).unwrap_or(&[]).to_vec()));
        }
    }
    Ok(Value::Nil)
}

fn assoc(name: &str, key: &Value, l: &Value) -> R {
    let items = list_items(name, l)?;
    Ok(items
        .iter()
        .find(|item| head(item).is_some_and(|k| values_equal(key, k)))
        .cloned()
        .unwrap_or(Value::Nil))
}

fn strcat(name: &str, args: &[Value]) -> R {
    let mut s = String::new();
    for a in args {
        match a {
            Value::Str(x) => s.push_str(x),
            _ => return Err(type_err(name, "string")),
        }
    }
    Ok(Value::Str(s))
}

/// `(substr string start [length])`. `start` is 1-based. A length past the end is cut short.
fn substr(name: &str, args: &[Value]) -> R {
    let (s, start, len) = match args {
        [Value::Str(s), Value::Int(st)] => (s, *st, None),
        [Value::Str(s), Value::Int(st), Value::Int(l)] => (s, *st, Some(*l)),
        _ => return Err(type_err(name, "string and integer start")),
    };
    let chars: Vec<char> = s.chars().collect();
    let total = i64::try_from(chars.len()).unwrap_or(i64::MAX);
    if start < 1 || start > total + 1 {
        return Err(LispError::Custom("substr: start out of range".into()));
    }
    let from = usize::try_from(start - 1).unwrap_or(0);
    let available = chars.len() - from;
    let take = match len {
        None => available,
        Some(l) if l < 0 => return Err(LispError::Custom("substr: negative length".into())),
        Some(l) => usize::try_from(l).unwrap_or(usize::MAX).min(available),
    };
    Ok(Value::Str(chars.iter().skip(from).take(take).collect()))
}
