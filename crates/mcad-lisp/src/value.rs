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
    /// A non-empty list.
    List(Vec<Value>),
}

impl Value {
    /// True for every value except nil. Zero is true, as in AutoLISP.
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
        }
    }
}
