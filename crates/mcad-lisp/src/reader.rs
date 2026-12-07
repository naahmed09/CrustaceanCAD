//! The reader: text to values. Comments start with `;` and run to the end of the line.
//! Symbols are read in upper case. `()` is nil, and `'x` reads as `(QUOTE x)`.

use std::iter::Peekable;
use std::str::Chars;

use crate::LispError;
use crate::value::Value;

/// Deepest nesting the reader accepts.
const MAX_DEPTH: usize = 256;

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Open,
    Close,
    Quote,
    Str(String),
    Atom(String),
}

/// Reads every form in `src`.
///
/// # Errors
///
/// Returns [`LispError::Syntax`] for an unbalanced list, an unterminated string or nesting
/// deeper than the reader allows.
pub fn read_all(src: &str) -> Result<Vec<Value>, LispError> {
    let toks = tokenize(src)?;
    let mut p = Parser {
        toks: &toks,
        pos: 0,
    };
    let mut out = Vec::new();
    while p.pos < toks.len() {
        out.push(p.expr(0)?);
    }
    Ok(out)
}

fn tokenize(src: &str) -> Result<Vec<Tok>, LispError> {
    let mut toks = Vec::new();
    let mut chars = src.chars().peekable();
    while let Some(&c) = chars.peek() {
        match c {
            c if c.is_whitespace() => {
                chars.next();
            }
            ';' => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            '(' => {
                chars.next();
                toks.push(Tok::Open);
            }
            ')' => {
                chars.next();
                toks.push(Tok::Close);
            }
            '\'' => {
                chars.next();
                toks.push(Tok::Quote);
            }
            '"' => {
                chars.next();
                toks.push(Tok::Str(read_string(&mut chars)?));
            }
            _ => {
                let mut atom = String::new();
                while let Some(&c) = chars.peek() {
                    if c.is_whitespace() || "()'\";".contains(c) {
                        break;
                    }
                    atom.push(c);
                    chars.next();
                }
                toks.push(Tok::Atom(atom));
            }
        }
    }
    Ok(toks)
}

fn read_string(chars: &mut Peekable<Chars<'_>>) -> Result<String, LispError> {
    let mut s = String::new();
    loop {
        match chars.next() {
            None => return Err(LispError::Syntax("unterminated string".into())),
            Some('"') => return Ok(s),
            Some('\\') => match chars.next() {
                None => return Err(LispError::Syntax("unterminated string".into())),
                Some('n') => s.push('\n'),
                Some(c) => s.push(c),
            },
            Some(c) => s.push(c),
        }
    }
}

fn atom(text: &str) -> Value {
    if let Ok(i) = text.parse::<i64>() {
        return Value::Int(i);
    }
    let looks_real = text.chars().any(|c| c.is_ascii_digit())
        && text
            .chars()
            .all(|c| c.is_ascii_digit() || "+-.eE".contains(c));
    if looks_real {
        if let Ok(r) = text.parse::<f64>() {
            if r.is_finite() {
                return Value::Real(r);
            }
        }
    }
    let upper = text.to_uppercase();
    if upper == "NIL" {
        Value::Nil
    } else {
        Value::Sym(upper)
    }
}

struct Parser<'a> {
    toks: &'a [Tok],
    pos: usize,
}

impl Parser<'_> {
    fn expr(&mut self, depth: usize) -> Result<Value, LispError> {
        if depth > MAX_DEPTH {
            return Err(LispError::Syntax("nesting too deep".into()));
        }
        let Some(tok) = self.toks.get(self.pos) else {
            return Err(LispError::Syntax("unexpected end of input".into()));
        };
        self.pos += 1;
        match tok {
            Tok::Open => {
                let mut items = Vec::new();
                loop {
                    match self.toks.get(self.pos) {
                        None => return Err(LispError::Syntax("missing )".into())),
                        Some(Tok::Atom(dot)) if dot == "." => {
                            if items.is_empty() {
                                return Err(LispError::Syntax("dot without a car".into()));
                            }
                            self.pos += 1;
                            let tail = self.expr(depth + 1)?;
                            match self.toks.get(self.pos) {
                                Some(Tok::Close) => self.pos += 1,
                                _ => {
                                    return Err(LispError::Syntax(
                                        "expected ) after dotted tail".into(),
                                    ));
                                }
                            }
                            let mut acc = tail;
                            for item in items.into_iter().rev() {
                                acc = Value::cons(item, acc);
                            }
                            return Ok(acc);
                        }
                        Some(Tok::Close) => {
                            self.pos += 1;
                            return Ok(Value::list(items));
                        }
                        Some(_) => items.push(self.expr(depth + 1)?),
                    }
                }
            }
            Tok::Close => Err(LispError::Syntax("unexpected )".into())),
            Tok::Quote => {
                let e = self.expr(depth + 1)?;
                Ok(Value::List(vec![Value::Sym("QUOTE".into()), e]))
            }
            Tok::Str(s) => Ok(Value::Str(s.clone())),
            Tok::Atom(a) => Ok(atom(a)),
        }
    }
}
