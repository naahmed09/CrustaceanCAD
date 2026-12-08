//! Fields in text: expression fields, variable fields, evaluation and update rules
//! (P6.7, partial).
//!
//! A field sits in MTEXT source between `%<` and `>%`. Two kinds are read:
//!
//! - `\AcExpr <expression> \f "%lu<n>"`: an arithmetic expression over numbers and named
//!   values, with `+ - * / ^`, parentheses and unary minus. The optional format sets the
//!   decimal places with `%lu<n>` (default 2).
//! - `\AcVar <name>`: the value of one named variable.
//!
//! [`evaluate`] works out a field from a context of named values. A field that cannot be
//! evaluated (unknown name, division by zero, bad syntax, too deep) gives a
//! [`FieldError`] and never panics. [`UpdateRule::Manual`] fields keep their cached text
//! until asked. [`UpdateRule::OnChange`] fields are re-evaluated whenever the context
//! changes.
//!
//! The field syntax and the `%lu` format are our reading of the public conventions and are
//! **unvalidated against a reference application**. Field results must be checked against a reference
//! application, which needs reference files.
//!
//! Not done: other field kinds (object properties, sheet and block fields), `%pr` and other
//! format codes, and updating fields when drawing geometry changes (the drawing does not
//! link to fields yet).

use std::collections::HashMap;
use std::fmt;

/// Deepest parenthesis nesting an expression may have.
const MAX_DEPTH: usize = 64;

/// Errors from reading or evaluating a field.
#[derive(Debug, Clone, PartialEq)]
pub enum FieldError {
    /// The expression has bad syntax.
    Syntax(String),
    /// A name is not in the context.
    UnknownName(String),
    /// Division by zero or a result that is not finite.
    NotFinite,
    /// The expression is nested too deeply.
    TooDeep,
}

impl fmt::Display for FieldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(s) => write!(f, "cannot read expression: {s}"),
            Self::UnknownName(n) => write!(f, "unknown name {n}"),
            Self::NotFinite => write!(f, "the result is not a finite number"),
            Self::TooDeep => write!(f, "the expression is nested too deeply"),
        }
    }
}

impl std::error::Error for FieldError {}

/// When a field is re-evaluated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateRule {
    /// Only when asked. The cached text stays until then.
    Manual,
    /// Whenever the context changes.
    OnChange,
}

/// A field read from source: its kind, and its format.
#[derive(Debug, Clone, PartialEq)]
pub enum Field {
    /// An expression with decimal places.
    Expr {
        /// The expression text.
        expr: String,
        /// Decimal places from `%lu<n>`, default 2.
        decimals: usize,
    },
    /// The value of one named variable.
    Var {
        /// The variable name.
        name: String,
    },
}

/// Reads the body of one field, between `%<` and `>%`.
///
/// # Errors
/// [`FieldError::Syntax`] for a body that is neither `\AcExpr` nor `\AcVar`.
pub fn parse_field(body: &str) -> Result<Field, FieldError> {
    let body = body.trim();
    if let Some(rest) = body.strip_prefix("\\AcVar") {
        let name = rest.trim();
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(FieldError::Syntax(body.to_string()));
        }
        return Ok(Field::Var {
            name: name.to_string(),
        });
    }
    if let Some(rest) = body.strip_prefix("\\AcExpr") {
        let (expr, format) = match rest.find("\\f") {
            Some(i) => (&rest[..i], Some(&rest[i + 2..])),
            None => (rest, None),
        };
        let decimals = match format {
            None => 2,
            Some(f) => {
                let f = f.trim().trim_matches('"');
                match f.strip_prefix("%lu") {
                    Some(n) => n
                        .parse::<usize>()
                        .map_err(|_| FieldError::Syntax(body.to_string()))?,
                    None => return Err(FieldError::Syntax(body.to_string())),
                }
            }
        };
        if decimals > 15 {
            return Err(FieldError::Syntax(body.to_string()));
        }
        return Ok(Field::Expr {
            expr: expr.trim().to_string(),
            decimals,
        });
    }
    Err(FieldError::Syntax(body.to_string()))
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Name(String),
    Op(char),
}

fn tokenize(s: &str) -> Result<Vec<Tok>, FieldError> {
    let chars: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() || c == '.' {
            let start = i;
            while chars
                .get(i)
                .is_some_and(|d| d.is_ascii_digit() || *d == '.')
            {
                i += 1;
            }
            let text: String = chars.get(start..i).unwrap_or(&[]).iter().collect();
            let v: f64 = text.parse().map_err(|_| FieldError::Syntax(text.clone()))?;
            out.push(Tok::Num(v));
        } else if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while chars
                .get(i)
                .is_some_and(|d| d.is_ascii_alphanumeric() || *d == '_')
            {
                i += 1;
            }
            out.push(Tok::Name(
                chars.get(start..i).unwrap_or(&[]).iter().collect(),
            ));
        } else if "+-*/^()".contains(c) {
            out.push(Tok::Op(c));
            i += 1;
        } else {
            return Err(FieldError::Syntax(c.to_string()));
        }
    }
    Ok(out)
}

struct Parser<'a> {
    toks: Vec<Tok>,
    pos: usize,
    ctx: &'a HashMap<String, f64>,
    depth: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn expr(&mut self) -> Result<f64, FieldError> {
        let mut v = self.term()?;
        while let Some(Tok::Op(op @ ('+' | '-'))) = self.peek().cloned() {
            self.pos += 1;
            let r = self.term()?;
            v = if op == '+' { v + r } else { v - r };
        }
        Ok(v)
    }

    fn term(&mut self) -> Result<f64, FieldError> {
        let mut v = self.power()?;
        while let Some(Tok::Op(op @ ('*' | '/'))) = self.peek().cloned() {
            self.pos += 1;
            let r = self.power()?;
            v = if op == '*' {
                v * r
            } else {
                if r == 0.0 {
                    return Err(FieldError::NotFinite);
                }
                v / r
            };
        }
        Ok(v)
    }

    fn power(&mut self) -> Result<f64, FieldError> {
        let base = self.unary()?;
        if let Some(Tok::Op('^')) = self.peek() {
            self.pos += 1;
            let exp = self.power()?;
            return Ok(base.powf(exp));
        }
        Ok(base)
    }

    fn unary(&mut self) -> Result<f64, FieldError> {
        if let Some(Tok::Op('-')) = self.peek() {
            self.pos += 1;
            return Ok(-self.unary()?);
        }
        self.atom()
    }

    fn atom(&mut self) -> Result<f64, FieldError> {
        let tok = self
            .peek()
            .cloned()
            .ok_or_else(|| FieldError::Syntax("unexpected end".into()))?;
        self.pos += 1;
        match tok {
            Tok::Num(v) => Ok(v),
            Tok::Name(n) => self.ctx.get(&n).copied().ok_or(FieldError::UnknownName(n)),
            Tok::Op('(') => {
                self.depth += 1;
                if self.depth > MAX_DEPTH {
                    return Err(FieldError::TooDeep);
                }
                let v = self.expr()?;
                self.depth -= 1;
                match self.peek() {
                    Some(Tok::Op(')')) => {
                        self.pos += 1;
                        Ok(v)
                    }
                    _ => Err(FieldError::Syntax("missing )".into())),
                }
            }
            Tok::Op(c) => Err(FieldError::Syntax(c.to_string())),
        }
    }
}

/// Evaluates an arithmetic expression over the named values in `ctx`.
///
/// # Errors
/// See [`FieldError`]. Never panics, whatever the input.
pub fn evaluate_expr(expr: &str, ctx: &HashMap<String, f64>) -> Result<f64, FieldError> {
    let toks = tokenize(expr)?;
    let mut p = Parser {
        toks,
        pos: 0,
        ctx,
        depth: 0,
    };
    let v = p.expr()?;
    if p.pos != p.toks.len() {
        return Err(FieldError::Syntax("trailing input".into()));
    }
    if !v.is_finite() {
        return Err(FieldError::NotFinite);
    }
    Ok(v)
}

/// Evaluates a field to its display text.
///
/// # Errors
/// As [`evaluate_expr`], or [`FieldError::UnknownName`] for a variable field.
pub fn evaluate(field: &Field, ctx: &HashMap<String, f64>) -> Result<String, FieldError> {
    match field {
        Field::Expr { expr, decimals } => {
            let v = evaluate_expr(expr, ctx)?;
            Ok(format!("{v:.decimals$}"))
        }
        Field::Var { name } => {
            let v = ctx
                .get(name)
                .copied()
                .ok_or_else(|| FieldError::UnknownName(name.clone()))?;
            if !v.is_finite() {
                return Err(FieldError::NotFinite);
            }
            Ok(format!("{v}"))
        }
    }
}

/// A field in text, with its cached result and update rule.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldInstance {
    /// The field.
    pub field: Field,
    /// When it is re-evaluated.
    pub rule: UpdateRule,
    /// The last result shown.
    pub cached: String,
}

impl FieldInstance {
    /// Creates a field and evaluates it now.
    ///
    /// # Errors
    /// As [`evaluate`].
    pub fn new(
        field: Field,
        rule: UpdateRule,
        ctx: &HashMap<String, f64>,
    ) -> Result<Self, FieldError> {
        let cached = evaluate(&field, ctx)?;
        Ok(Self {
            field,
            rule,
            cached,
        })
    }

    /// Applies the update rule for a context that changed. Returns true when the cached
    /// text changed. Manual fields are left alone.
    ///
    /// # Errors
    /// As [`evaluate`]. The cached text is kept when the field cannot be evaluated.
    pub fn on_context_change(&mut self, ctx: &HashMap<String, f64>) -> Result<bool, FieldError> {
        if self.rule == UpdateRule::Manual {
            return Ok(false);
        }
        let next = evaluate(&self.field, ctx)?;
        let changed = next != self.cached;
        self.cached = next;
        Ok(changed)
    }

    /// Re-evaluates now, whatever the rule.
    ///
    /// # Errors
    /// As [`evaluate`].
    pub fn update(&mut self, ctx: &HashMap<String, f64>) -> Result<(), FieldError> {
        self.cached = evaluate(&self.field, ctx)?;
        Ok(())
    }
}

/// Finds the fields in MTEXT source. Returns each field's byte range (from `%<` to `>%`,
/// inclusive) and its body. Unclosed fields are not returned.
#[must_use]
pub fn find_fields(source: &str) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    let mut rest = source;
    let mut offset = 0;
    while let Some(start) = rest.find("%<") {
        let body_start = start + 2;
        match rest[body_start..].find(">%") {
            Some(end) => {
                let body = &rest[body_start..body_start + end];
                let from = offset + start;
                let to = offset + body_start + end + 2;
                out.push((from, to, body.to_string()));
                offset += body_start + end + 2;
                rest = &rest[body_start + end + 2..];
            }
            None => break,
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn ctx() -> HashMap<String, f64> {
        let mut c = HashMap::new();
        c.insert("width".to_string(), 4.0);
        c.insert("height".to_string(), 2.5);
        c
    }

    #[test]
    fn arithmetic_follows_precedence_and_parentheses() {
        let c = ctx();
        assert_eq!(evaluate_expr("1 + 2 * 3", &c), Ok(7.0));
        assert_eq!(evaluate_expr("(1 + 2) * 3", &c), Ok(9.0));
        assert_eq!(evaluate_expr("2 ^ 3 ^ 2", &c), Ok(512.0));
        assert_eq!(evaluate_expr("-width + 10", &c), Ok(6.0));
        assert_eq!(evaluate_expr("width * height", &c), Ok(10.0));
    }

    #[test]
    fn errors_are_reported_not_panicked() {
        let c = ctx();
        assert!(matches!(
            evaluate_expr("depth + 1", &c),
            Err(FieldError::UnknownName(_))
        ));
        assert_eq!(evaluate_expr("1 / 0", &c), Err(FieldError::NotFinite));
        assert!(matches!(
            evaluate_expr("(1 + 2", &c),
            Err(FieldError::Syntax(_))
        ));
        assert!(matches!(
            evaluate_expr("1 2", &c),
            Err(FieldError::Syntax(_))
        ));
        assert_eq!(evaluate_expr("10 ^ 400", &c), Err(FieldError::NotFinite));
        let deep = format!("{}1{}", "(".repeat(100), ")".repeat(100));
        assert_eq!(evaluate_expr(&deep, &c), Err(FieldError::TooDeep));
    }

    #[test]
    fn field_bodies_are_read() {
        assert_eq!(
            parse_field("\\AcExpr width * height \\f \"%lu3\""),
            Ok(Field::Expr {
                expr: "width * height".into(),
                decimals: 3
            })
        );
        assert_eq!(
            parse_field("\\AcExpr width"),
            Ok(Field::Expr {
                expr: "width".into(),
                decimals: 2
            })
        );
        assert_eq!(
            parse_field("\\AcVar width"),
            Ok(Field::Var {
                name: "width".into()
            })
        );
        assert!(parse_field("\\AcVar wid th").is_err());
        assert!(parse_field("\\AcObj something").is_err());
    }

    #[test]
    fn fields_are_found_in_source() {
        let src = "Area %<\\AcExpr width * height>% m2 and %<\\AcVar width>%";
        let found = find_fields(src);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].2, "\\AcExpr width * height");
        assert!(find_fields("open %< never closed").is_empty());
    }

    #[test]
    fn manual_fields_keep_their_text_and_change_fields_follow_the_context() {
        let mut c = ctx();
        let mut manual = FieldInstance::new(
            Field::Var {
                name: "width".into(),
            },
            UpdateRule::Manual,
            &c,
        )
        .expect("field");
        let mut live = FieldInstance::new(
            Field::Expr {
                expr: "width * 2".into(),
                decimals: 1,
            },
            UpdateRule::OnChange,
            &c,
        )
        .expect("field");
        assert_eq!(live.cached, "8.0");
        c.insert("width".to_string(), 5.0);
        assert_eq!(manual.on_context_change(&c), Ok(false));
        assert_eq!(manual.cached, "4");
        assert_eq!(live.on_context_change(&c), Ok(true));
        assert_eq!(live.cached, "10.0");
        manual.update(&c).expect("update");
        assert_eq!(manual.cached, "5");
    }

    #[test]
    fn a_field_that_cannot_evaluate_keeps_its_cache() {
        let c = ctx();
        let mut f = FieldInstance::new(
            Field::Expr {
                expr: "width".into(),
                decimals: 0,
            },
            UpdateRule::OnChange,
            &c,
        )
        .expect("field");
        let empty = HashMap::new();
        assert!(f.on_context_change(&empty).is_err());
        assert_eq!(f.cached, "4");
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod fuzz_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn arbitrary_expressions_never_panic(s in "[ -~]{0,80}") {
            let ctx = HashMap::new();
            let _ = evaluate_expr(&s, &ctx);
            let _ = parse_field(&s);
            let _ = find_fields(&s);
        }

        #[test]
        fn valid_sums_match_rust_arithmetic(a in -1000i32..1000, b in 1i32..1000) {
            let ctx = HashMap::new();
            let expr = format!("({a}) + {b} * 2");
            let v = evaluate_expr(&expr, &ctx).expect("valid");
            prop_assert!((v - (f64::from(a) + f64::from(b) * 2.0)).abs() < 1e-9);
        }
    }
}
