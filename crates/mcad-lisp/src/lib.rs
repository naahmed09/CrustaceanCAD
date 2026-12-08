//! mcad-lisp: the LISP-style core (P9.1, partial).
//!
//! What is here: a reader (atoms, strings, quotes, comments), an evaluator with dynamic scope,
//! `defun` with locals, the common special forms, arithmetic, comparison, logic, list and string
//! functions, `princ`, and a `*error*` hook. Behaviour follows the public classic CAD LISP language as we
//! understand it. Nothing is checked against a reference application yet.
//!
//! Not done: dotted pairs, `lambda`, `eval`, `apply`, the `vl-*` and `vlax-*` extensions, the
//! `command` and drawing functions, and file I/O (P9.2 to P9.4).
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::fmt;

mod builtins;
mod eval;
mod reader;
pub mod value;
mod vl;

pub use eval::Interp;
pub use reader::read_all;
pub use value::Value;

/// Crate identifier, used by smoke tests and diagnostics.
pub const CRATE_NAME: &str = "mcad-lisp";

/// An error from reading or evaluating.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LispError {
    /// The source text does not read.
    Syntax(String),
    /// A symbol has no value.
    Unbound(String),
    /// A function name is not defined.
    UnknownFunction(String),
    /// A function got the wrong number of arguments.
    Arity {
        /// The function name.
        name: String,
        /// How many arguments were passed.
        got: usize,
    },
    /// An argument has the wrong type.
    Type {
        /// The function name.
        name: String,
        /// What was expected.
        expected: &'static str,
    },
    /// Division or remainder by zero.
    DivideByZero,
    /// An integer or real result is out of range.
    Overflow,
    /// The run used more evaluation steps than allowed.
    StepLimit,
    /// Calls are nested more deeply than allowed.
    DepthLimit,
    /// Any other error.
    Custom(String),
}

impl fmt::Display for LispError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LispError::Syntax(m) => write!(f, "syntax error: {m}"),
            LispError::Unbound(n) => write!(f, "unbound symbol {n}"),
            LispError::UnknownFunction(n) => write!(f, "unknown function {n}"),
            LispError::Arity { name, got } => {
                write!(f, "{name}: wrong number of arguments ({got})")
            }
            LispError::Type { name, expected } => write!(f, "{name}: expected {expected}"),
            LispError::DivideByZero => write!(f, "divide by zero"),
            LispError::Overflow => write!(f, "arithmetic overflow"),
            LispError::StepLimit => write!(f, "step limit exceeded"),
            LispError::DepthLimit => write!(f, "nesting limit exceeded"),
            LispError::Custom(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for LispError {}

pub(crate) fn arity(name: &str, got: usize) -> LispError {
    LispError::Arity {
        name: name.to_string(),
        got,
    }
}

pub(crate) fn type_err(name: &str, expected: &'static str) -> LispError {
    LispError::Type {
        name: name.to_string(),
        expected,
    }
}
