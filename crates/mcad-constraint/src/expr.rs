//! A small expression language for parameters: numbers, names, `+ - * / ^`, parentheses and a
//! few functions. Trigonometric functions work in degrees, to match angle dimensions.

use std::collections::BTreeMap;
use std::fmt;

/// Why a parameter expression could not be evaluated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExprError {
    /// The text is not a valid expression.
    Syntax(String),
    /// A name has no definition.
    UnknownName(String),
    /// Parameters refer to each other in a loop. Holds a name on the loop.
    Cycle(String),
    /// A function was called with the wrong number of arguments, or does not exist.
    BadCall(String),
    /// The result is not a finite number (divide by zero, square root of a negative).
    NotFinite,
}

impl fmt::Display for ExprError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(m) => write!(f, "syntax error: {m}"),
            Self::UnknownName(n) => write!(f, "unknown parameter {n}"),
            Self::Cycle(n) => write!(f, "parameter {n} depends on itself"),
            Self::BadCall(n) => write!(f, "bad call of {n}"),
            Self::NotFinite => write!(f, "result is not a finite number"),
        }
    }
}

impl std::error::Error for ExprError {}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Name(String),
    Op(char),
    Comma,
}

fn lex(src: &str) -> Result<Vec<Tok>, ExprError> {
    let chars: Vec<char> = src.chars().collect();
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
            // An exponent such as 1e-3.
            if chars.get(i).is_some_and(|d| *d == 'e' || *d == 'E') {
                let mut j = i + 1;
                if chars.get(j).is_some_and(|d| *d == '+' || *d == '-') {
                    j += 1;
                }
                if chars.get(j).is_some_and(char::is_ascii_digit) {
                    while chars.get(j).is_some_and(char::is_ascii_digit) {
                        j += 1;
                    }
                    i = j;
                }
            }
            let text: String = chars.get(start..i).unwrap_or(&[]).iter().collect();
            let v = text
                .parse::<f64>()
                .map_err(|_| ExprError::Syntax(format!("bad number {text}")))?;
            out.push(Tok::Num(v));
        } else if c.is_alphabetic() || c == '_' {
            let start = i;
            while chars
                .get(i)
                .is_some_and(|d| d.is_alphanumeric() || *d == '_')
            {
                i += 1;
            }
            out.push(Tok::Name(
                chars.get(start..i).unwrap_or(&[]).iter().collect(),
            ));
        } else if "+-*/^()".contains(c) {
            out.push(Tok::Op(c));
            i += 1;
        } else if c == ',' {
            out.push(Tok::Comma);
            i += 1;
        } else {
            return Err(ExprError::Syntax(format!("unexpected character {c}")));
        }
    }
    Ok(out)
}

/// A parsed expression.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    /// A number.
    Num(f64),
    /// A parameter name.
    Name(String),
    /// Negation.
    Neg(Box<Expr>),
    /// A binary operation with its operator character.
    Bin(char, Box<Expr>, Box<Expr>),
    /// A function call.
    Call(String, Vec<Expr>),
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }
    fn eat_op(&mut self, c: char) -> bool {
        if self.peek() == Some(&Tok::Op(c)) {
            self.pos += 1;
            true
        } else {
            false
        }
    }
    fn sum(&mut self) -> Result<Expr, ExprError> {
        let mut lhs = self.product()?;
        loop {
            let op = if self.eat_op('+') {
                '+'
            } else if self.eat_op('-') {
                '-'
            } else {
                return Ok(lhs);
            };
            let rhs = self.product()?;
            lhs = Expr::Bin(op, Box::new(lhs), Box::new(rhs));
        }
    }
    fn product(&mut self) -> Result<Expr, ExprError> {
        let mut lhs = self.unary()?;
        loop {
            let op = if self.eat_op('*') {
                '*'
            } else if self.eat_op('/') {
                '/'
            } else {
                return Ok(lhs);
            };
            let rhs = self.unary()?;
            lhs = Expr::Bin(op, Box::new(lhs), Box::new(rhs));
        }
    }
    fn unary(&mut self) -> Result<Expr, ExprError> {
        if self.eat_op('-') {
            return Ok(Expr::Neg(Box::new(self.unary()?)));
        }
        if self.eat_op('+') {
            return self.unary();
        }
        self.power()
    }
    fn power(&mut self) -> Result<Expr, ExprError> {
        let base = self.atom()?;
        if self.eat_op('^') {
            // Right associative, and binds tighter than a unary minus on its left.
            let exp = self.unary()?;
            return Ok(Expr::Bin('^', Box::new(base), Box::new(exp)));
        }
        Ok(base)
    }
    fn atom(&mut self) -> Result<Expr, ExprError> {
        match self.peek().cloned() {
            Some(Tok::Num(v)) => {
                self.pos += 1;
                Ok(Expr::Num(v))
            }
            Some(Tok::Name(n)) => {
                self.pos += 1;
                if self.eat_op('(') {
                    let mut args = Vec::new();
                    if !self.eat_op(')') {
                        loop {
                            args.push(self.sum()?);
                            if self.peek() == Some(&Tok::Comma) {
                                self.pos += 1;
                            } else if self.eat_op(')') {
                                break;
                            } else {
                                return Err(ExprError::Syntax("expected , or )".into()));
                            }
                        }
                    }
                    Ok(Expr::Call(n.to_ascii_lowercase(), args))
                } else {
                    Ok(Expr::Name(n))
                }
            }
            Some(Tok::Op('(')) => {
                self.pos += 1;
                let e = self.sum()?;
                if self.eat_op(')') {
                    Ok(e)
                } else {
                    Err(ExprError::Syntax("missing )".into()))
                }
            }
            _ => Err(ExprError::Syntax("expected a value".into())),
        }
    }
}

impl Expr {
    /// Parses expression text.
    ///
    /// # Errors
    /// [`ExprError::Syntax`] when the text is not an expression.
    pub fn parse(src: &str) -> Result<Self, ExprError> {
        let mut p = Parser {
            toks: lex(src)?,
            pos: 0,
        };
        let e = p.sum()?;
        if p.pos != p.toks.len() {
            return Err(ExprError::Syntax("unexpected text after expression".into()));
        }
        Ok(e)
    }

    /// The names the expression refers to, in order of appearance.
    #[must_use]
    pub fn names(&self) -> Vec<String> {
        let mut out = Vec::new();
        self.collect(&mut out);
        out
    }

    fn collect(&self, out: &mut Vec<String>) {
        match self {
            Self::Num(_) => {}
            Self::Name(n) => out.push(n.clone()),
            Self::Neg(e) => e.collect(out),
            Self::Bin(_, a, b) => {
                a.collect(out);
                b.collect(out);
            }
            Self::Call(_, args) => args.iter().for_each(|a| a.collect(out)),
        }
    }

    /// Evaluates with `lookup` supplying the value of each name.
    ///
    /// # Errors
    /// An [`ExprError`] for an unknown name, a bad call, or a non-finite result.
    pub fn eval(&self, lookup: &dyn Fn(&str) -> Result<f64, ExprError>) -> Result<f64, ExprError> {
        let v = match self {
            Self::Num(v) => *v,
            Self::Name(n) => match n.to_ascii_lowercase().as_str() {
                "pi" => std::f64::consts::PI,
                _ => lookup(n)?,
            },
            Self::Neg(e) => -e.eval(lookup)?,
            Self::Bin(op, a, b) => {
                let (x, y) = (a.eval(lookup)?, b.eval(lookup)?);
                match op {
                    '+' => x + y,
                    '-' => x - y,
                    '*' => x * y,
                    '/' => x / y,
                    _ => x.powf(y),
                }
            }
            Self::Call(name, args) => {
                let vals = args
                    .iter()
                    .map(|a| a.eval(lookup))
                    .collect::<Result<Vec<_>, _>>()?;
                call(name, &vals)?
            }
        };
        if v.is_finite() {
            Ok(v)
        } else {
            Err(ExprError::NotFinite)
        }
    }
}

fn call(name: &str, a: &[f64]) -> Result<f64, ExprError> {
    let bad = || ExprError::BadCall(name.to_string());
    match (name, a) {
        ("sin", [x]) => Ok(x.to_radians().sin()),
        ("cos", [x]) => Ok(x.to_radians().cos()),
        ("tan", [x]) => Ok(x.to_radians().tan()),
        ("asin", [x]) => Ok(x.asin().to_degrees()),
        ("acos", [x]) => Ok(x.acos().to_degrees()),
        ("atan", [x]) => Ok(x.atan().to_degrees()),
        ("sqrt", [x]) => Ok(x.sqrt()),
        ("abs", [x]) => Ok(x.abs()),
        ("round", [x]) => Ok(x.round()),
        ("floor", [x]) => Ok(x.floor()),
        ("ceil", [x]) => Ok(x.ceil()),
        ("min", [x, y]) => Ok(x.min(*y)),
        ("max", [x, y]) => Ok(x.max(*y)),
        (
            "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "sqrt" | "abs" | "round" | "floor"
            | "ceil" | "min" | "max",
            _,
        ) => Err(bad()),
        _ => Err(bad()),
    }
}

/// Resolves a set of named definitions, each an expression that may use the others.
///
/// # Errors
/// The first [`ExprError`] met: a syntax error, an unknown name, or a cycle.
pub fn resolve_all(defs: &[(String, String)]) -> Result<BTreeMap<String, f64>, ExprError> {
    let mut parsed: BTreeMap<String, Expr> = BTreeMap::new();
    for (name, text) in defs {
        parsed.insert(name.to_ascii_lowercase(), Expr::parse(text)?);
    }
    let mut done: BTreeMap<String, f64> = BTreeMap::new();
    let mut stack: Vec<String> = Vec::new();
    for name in parsed.keys() {
        eval_name(name, &parsed, &mut done, &mut stack)?;
    }
    // Report under the names as written.
    Ok(defs
        .iter()
        .filter_map(|(n, _)| done.get(&n.to_ascii_lowercase()).map(|v| (n.clone(), *v)))
        .collect())
}

fn eval_name(
    name: &str,
    parsed: &BTreeMap<String, Expr>,
    done: &mut BTreeMap<String, f64>,
    stack: &mut Vec<String>,
) -> Result<f64, ExprError> {
    let key = name.to_ascii_lowercase();
    if let Some(v) = done.get(&key) {
        return Ok(*v);
    }
    if stack.contains(&key) {
        return Err(ExprError::Cycle(name.to_string()));
    }
    let Some(expr) = parsed.get(&key) else {
        return Err(ExprError::UnknownName(name.to_string()));
    };
    stack.push(key.clone());
    // Evaluate dependencies first, so errors name the right parameter.
    for dep in expr.names() {
        if !dep.eq_ignore_ascii_case("pi") {
            eval_name(&dep, parsed, done, stack)?;
        }
    }
    let v = expr.eval(&|n| {
        done.get(&n.to_ascii_lowercase())
            .copied()
            .ok_or_else(|| ExprError::UnknownName(n.to_string()))
    })?;
    stack.pop();
    done.insert(key, v);
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(s: &str) -> Result<f64, ExprError> {
        Expr::parse(s)?.eval(&|n| Err(ExprError::UnknownName(n.to_string())))
    }

    #[test]
    fn arithmetic_and_precedence() {
        assert_eq!(ev("1 + 2 * 3"), Ok(7.0));
        assert_eq!(ev("(1 + 2) * 3"), Ok(9.0));
        assert_eq!(ev("-2 ^ 2"), Ok(-4.0));
        assert_eq!(ev("2 ^ 3 ^ 2"), Ok(512.0));
        assert_eq!(ev("10 / 4"), Ok(2.5));
        assert_eq!(ev("1e-3 * 1000"), Ok(1.0));
    }

    #[test]
    fn functions_use_degrees() {
        let v = ev("sin(30)").unwrap_or(f64::NAN);
        assert!((v - 0.5).abs() < 1e-12);
        assert_eq!(ev("max(2, 9)"), Ok(9.0));
        assert!(matches!(ev("sqrt(1, 2)"), Err(ExprError::BadCall(_))));
        assert!(matches!(ev("foo(1)"), Err(ExprError::BadCall(_))));
    }

    #[test]
    fn errors() {
        assert!(matches!(ev("1 +"), Err(ExprError::Syntax(_))));
        assert!(matches!(ev("1 / 0"), Err(ExprError::NotFinite)));
        assert!(matches!(ev("x"), Err(ExprError::UnknownName(_))));
        assert!(matches!(ev("2 $ 3"), Err(ExprError::Syntax(_))));
    }

    #[test]
    fn parameters_refer_to_each_other_in_any_order() {
        let defs = vec![
            ("b".to_string(), "a * 2".to_string()),
            ("a".to_string(), "10".to_string()),
            ("c".to_string(), "B + a".to_string()),
        ];
        let r = resolve_all(&defs).unwrap_or_default();
        assert_eq!(r.get("b"), Some(&20.0));
        assert_eq!(r.get("c"), Some(&30.0));
    }

    #[test]
    fn cycles_and_unknowns_are_reported() {
        let cyc = vec![
            ("a".to_string(), "b".to_string()),
            ("b".to_string(), "a".to_string()),
        ];
        assert!(matches!(resolve_all(&cyc), Err(ExprError::Cycle(_))));
        let unk = vec![("a".to_string(), "zz + 1".to_string())];
        assert!(matches!(resolve_all(&unk), Err(ExprError::UnknownName(_))));
    }
}
