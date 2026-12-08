//! Values of the LISP core.

use std::fmt;

/// A value: nil, an integer, a real, a string, a symbol or a list.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// The empty list, and false.
    Nil,
    /// A 64-bit integer.
    Int(i64),
    /// A finite real number.
    Real(f64),
    /// A string.
    Str(String),
    /// A symbol, stored in upper case.
    Sym(String),
    /// A non-empty proper list.
    List(Vec<Value>),
    /// A dotted pair `(car . cdr)` whose cdr is neither nil nor a list. Built with
    /// [`Value::cons`], which picks a list when the cdr is one.
    Pair(Box<Value>, Box<Value>),
    /// An entity name: the handle of a database object, opaque to LISP code.
    EName(u64),
    /// A selection set: entity names in ascending order.
    SelSet(Vec<u64>),
}

impl Value {
    /// True for every value except nil. Zero is true, as in classic CAD LISP.
    #[must_use]
    pub fn is_true(&self) -> bool {
        !matches!(self, Value::Nil)
    }

    /// The symbol `T` for true, nil for false.
    #[must_use]
    pub fn from_bool(b: bool) -> Value {
        if b {
            Value::Sym("T".to_string())
        } else {
            Value::Nil
        }
    }

    /// `(car . cdr)`. A nil cdr gives a one-item list, and a list cdr gives a longer list, so
    /// pairs only appear where the cdr is a real atom.
    #[must_use]
    pub fn cons(car: Value, cdr: Value) -> Value {
        match cdr {
            Value::Nil => Value::List(vec![car]),
            Value::List(mut items) => {
                items.insert(0, car);
                Value::List(items)
            }
            other => Value::Pair(Box::new(car), Box::new(other)),
        }
    }

    /// A list of `items`. An empty list is nil.
    #[must_use]
    pub fn list(items: Vec<Value>) -> Value {
        if items.is_empty() {
            Value::Nil
        } else {
            Value::List(items)
        }
    }
}

/// Printed form, as `princ` writes it: strings are not quoted, reals keep a decimal point.
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Nil => write!(f, "nil"),
            Value::Int(i) => write!(f, "{i}"),
            Value::Real(r) => write!(f, "{r:?}"),
            Value::Str(s) | Value::Sym(s) => write!(f, "{s}"),
            Value::List(items) => {
                write!(f, "(")?;
                for (i, v) in items.iter().enumerate() {
                    if i > 0 {
                        write!(f, " ")?;
                    }
                    write!(f, "{v}")?;
                }
                write!(f, ")")
            }
            Value::Pair(car, cdr) => {
                write!(f, "({car}")?;
                let mut tail: &Value = cdr;
                loop {
                    match tail {
                        Value::Pair(a, d) => {
                            write!(f, " {a}")?;
                            tail = d;
                        }
                        Value::Nil => break,
                        other => {
                            write!(f, " . {other}")?;
                            break;
                        }
                    }
                }
                write!(f, ")")
            }
            Value::EName(h) => write!(f, "<Entity name: {h:X}>"),
            Value::SelSet(ids) => write!(f, "<Selection set: {}>", ids.len()),
        }
    }
}
