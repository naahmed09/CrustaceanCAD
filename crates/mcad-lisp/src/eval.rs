//! The evaluator: special forms, user functions (`defun`) and the `*error*` hook.
//!
//! Variables are dynamically scoped, as in classic CAD LISP: a function sees the locals of the functions
//! that called it. Globals are the variables set outside any function.

use std::collections::HashMap;
use std::rc::Rc;

use crate::value::Value;
use crate::{LispError, arity, builtins, read_all, type_err, vl};

const DEFAULT_MAX_STEPS: u64 = 2_000_000;
const DEFAULT_MAX_DEPTH: usize = 100;

#[derive(Debug)]
struct Defun {
    params: Vec<String>,
    locals: Vec<String>,
    body: Vec<Value>,
}

/// A function implemented by the host, such as the drawing access functions.
pub type Native = Box<dyn FnMut(&[Value]) -> Result<Value, LispError>>;

/// An interpreter: globals, dynamic locals, user functions, host natives and the `princ`
/// output.
pub struct Interp {
    natives: HashMap<String, Native>,
    globals: HashMap<String, Value>,
    locals: Vec<(String, Value)>,
    defuns: HashMap<String, Rc<Defun>>,
    output: String,
    steps: u64,
    max_steps: u64,
    depth: usize,
    max_depth: usize,
    in_error_handler: bool,
}

impl Default for Interp {
    fn default() -> Self {
        Self::new()
    }
}

impl Interp {
    /// A new interpreter with default limits.
    #[must_use]
    pub fn new() -> Self {
        Self::with_limits(DEFAULT_MAX_STEPS, DEFAULT_MAX_DEPTH)
    }

    /// A new interpreter that stops a run after `max_steps` evaluation steps, or when calls nest
    /// deeper than `max_depth`.
    #[must_use]
    pub fn with_limits(max_steps: u64, max_depth: usize) -> Self {
        let mut globals = HashMap::new();
        globals.insert("T".to_string(), Value::Sym("T".to_string()));
        Self {
            natives: HashMap::new(),
            globals,
            locals: Vec::new(),
            defuns: HashMap::new(),
            output: String::new(),
            steps: 0,
            max_steps,
            depth: 0,
            max_depth,
            in_error_handler: false,
        }
    }

    /// Adds a host function. The name is upper case, as the reader gives symbols. A host
    /// function is found after user functions and before the built-ins, so it can add a name
    /// but not replace a built-in such as `car`.
    pub fn define_native(
        &mut self,
        name: &str,
        f: impl FnMut(&[Value]) -> Result<Value, LispError> + 'static,
    ) {
        self.natives.insert(name.to_uppercase(), Box::new(f));
    }

    /// Text written by `princ` so far.
    #[must_use]
    pub fn output(&self) -> &str {
        &self.output
    }

    /// A global variable, by name. The name is case-insensitive.
    #[must_use]
    pub fn global(&self, name: &str) -> Option<&Value> {
        self.globals.get(&name.to_uppercase())
    }

    /// Reads and evaluates every form in `src` and returns the value of the last one. If a form
    /// fails and the program defined `*error*`, that function is called with the message first.
    ///
    /// # Errors
    ///
    /// Returns the first error, whether from reading or evaluating.
    pub fn run(&mut self, src: &str) -> Result<Value, LispError> {
        let forms = read_all(src)?;
        self.steps = 0;
        let mut last = Value::Nil;
        for form in &forms {
            match self.eval(form) {
                Ok(v) => last = v,
                Err(e) => {
                    self.call_error_handler(&e);
                    return Err(e);
                }
            }
        }
        Ok(last)
    }

    fn call_error_handler(&mut self, err: &LispError) {
        if self.in_error_handler || !self.defuns.contains_key("*ERROR*") {
            return;
        }
        self.in_error_handler = true;
        self.steps = 0;
        let _ = self.call_defun("*ERROR*", vec![Value::Str(err.to_string())]);
        self.in_error_handler = false;
    }

    fn eval(&mut self, expr: &Value) -> Result<Value, LispError> {
        self.steps += 1;
        if self.steps > self.max_steps {
            return Err(LispError::StepLimit);
        }
        match expr {
            Value::Sym(name) => self.lookup(name),
            Value::List(items) => self.eval_list(items),
            other => Ok(other.clone()),
        }
    }

    fn lookup(&self, name: &str) -> Result<Value, LispError> {
        if let Some(entry) = self.locals.iter().rev().find(|e| e.0 == name) {
            return Ok(entry.1.clone());
        }
        self.globals
            .get(name)
            .cloned()
            .ok_or_else(|| LispError::Unbound(name.to_string()))
    }

    fn assign(&mut self, name: &str, value: Value) {
        if let Some(slot) = self.locals.iter_mut().rev().find(|e| e.0 == name) {
            slot.1 = value;
        } else {
            self.globals.insert(name.to_string(), value);
        }
    }

    fn eval_list(&mut self, items: &[Value]) -> Result<Value, LispError> {
        let Some((head, args)) = items.split_first() else {
            return Ok(Value::Nil);
        };
        let name = match head {
            Value::Sym(name) => name.as_str(),
            _ => return Err(LispError::Custom("illegal function call".into())),
        };
        match name {
            "QUOTE" => match args {
                [x] => Ok(x.clone()),
                _ => Err(arity("QUOTE", args.len())),
            },
            "IF" => self.form_if(args),
            "COND" => self.form_cond(args),
            "PROGN" => self.progn(args),
            "SETQ" => self.form_setq(args),
            "WHILE" => self.form_while(args),
            "FOREACH" => self.form_foreach(args),
            "AND" => self.form_and(args),
            "OR" => self.form_or(args),
            "DEFUN" => self.form_defun(args),
            _ => {
                let argv = self.eval_args(args)?;
                if self.defuns.contains_key(name) {
                    self.call_defun(name, argv)
                } else if let Some(native) = self.natives.get_mut(name) {
                    native(&argv)
                } else {
                    match builtins::apply(name, &argv, &mut self.output)
                        .or_else(|| vl::apply(name, &argv))
                    {
                        Some(result) => result,
                        None => Err(LispError::UnknownFunction(name.to_string())),
                    }
                }
            }
        }
    }

    fn eval_args(&mut self, args: &[Value]) -> Result<Vec<Value>, LispError> {
        args.iter().map(|a| self.eval(a)).collect()
    }

    fn progn(&mut self, forms: &[Value]) -> Result<Value, LispError> {
        let mut last = Value::Nil;
        for form in forms {
            last = self.eval(form)?;
        }
        Ok(last)
    }

    fn form_if(&mut self, args: &[Value]) -> Result<Value, LispError> {
        match args {
            [test, then] => {
                if self.eval(test)?.is_true() {
                    self.eval(then)
                } else {
                    Ok(Value::Nil)
                }
            }
            [test, then, otherwise] => {
                if self.eval(test)?.is_true() {
                    self.eval(then)
                } else {
                    self.eval(otherwise)
                }
            }
            _ => Err(arity("IF", args.len())),
        }
    }

    fn form_cond(&mut self, clauses: &[Value]) -> Result<Value, LispError> {
        for clause in clauses {
            let parts: &[Value] = match clause {
                Value::List(parts) => parts,
                Value::Nil => &[],
                _ => return Err(type_err("COND", "clause list")),
            };
            let Some((test, body)) = parts.split_first() else {
                continue;
            };
            let value = self.eval(test)?;
            if value.is_true() {
                return if body.is_empty() {
                    Ok(value)
                } else {
                    self.progn(body)
                };
            }
        }
        Ok(Value::Nil)
    }

    fn form_setq(&mut self, args: &[Value]) -> Result<Value, LispError> {
        let mut last = Value::Nil;
        for pair in args.chunks(2) {
            match pair {
                [Value::Sym(name), expr] => {
                    let value = self.eval(expr)?;
                    self.assign(name, value.clone());
                    last = value;
                }
                [_, _] => return Err(type_err("SETQ", "symbol")),
                _ => return Err(arity("SETQ", args.len())),
            }
        }
        Ok(last)
    }

    fn form_while(&mut self, args: &[Value]) -> Result<Value, LispError> {
        match args {
            [test, body @ ..] => {
                while self.eval(test)?.is_true() {
                    self.progn(body)?;
                }
                Ok(Value::Nil)
            }
            _ => Err(arity("WHILE", args.len())),
        }
    }

    fn form_foreach(&mut self, args: &[Value]) -> Result<Value, LispError> {
        let [Value::Sym(var), list_expr, body @ ..] = args else {
            return Err(arity("FOREACH", args.len()));
        };
        let items = match self.eval(list_expr)? {
            Value::List(items) => items,
            Value::Nil => Vec::new(),
            _ => return Err(type_err("FOREACH", "list")),
        };
        let base = self.locals.len();
        self.locals.push((var.clone(), Value::Nil));
        let mut last = Value::Nil;
        for item in items {
            if let Some(slot) = self.locals.get_mut(base) {
                slot.1 = item;
            }
            match self.progn(body) {
                Ok(v) => last = v,
                Err(e) => {
                    self.locals.truncate(base);
                    return Err(e);
                }
            }
        }
        self.locals.truncate(base);
        Ok(last)
    }

    fn form_and(&mut self, args: &[Value]) -> Result<Value, LispError> {
        let mut last = Value::from_bool(true);
        for arg in args {
            let value = self.eval(arg)?;
            if !value.is_true() {
                return Ok(Value::Nil);
            }
            last = value;
        }
        Ok(last)
    }

    fn form_or(&mut self, args: &[Value]) -> Result<Value, LispError> {
        for arg in args {
            let value = self.eval(arg)?;
            if value.is_true() {
                return Ok(value);
            }
        }
        Ok(Value::Nil)
    }

    fn form_defun(&mut self, args: &[Value]) -> Result<Value, LispError> {
        match args {
            [Value::Sym(name), params, body @ ..] => {
                let (params, locals) = parse_params(params)?;
                self.defuns.insert(
                    name.clone(),
                    Rc::new(Defun {
                        params,
                        locals,
                        body: body.to_vec(),
                    }),
                );
                Ok(Value::Sym(name.clone()))
            }
            _ => Err(arity("DEFUN", args.len())),
        }
    }

    fn call_defun(&mut self, name: &str, argv: Vec<Value>) -> Result<Value, LispError> {
        let def = self
            .defuns
            .get(name)
            .cloned()
            .ok_or_else(|| LispError::UnknownFunction(name.to_string()))?;
        if argv.len() != def.params.len() {
            return Err(arity(name, argv.len()));
        }
        if self.depth >= self.max_depth {
            return Err(LispError::DepthLimit);
        }
        let base = self.locals.len();
        self.depth += 1;
        self.locals.extend(def.params.iter().cloned().zip(argv));
        self.locals
            .extend(def.locals.iter().map(|l| (l.clone(), Value::Nil)));
        let result = self.progn(&def.body);
        self.locals.truncate(base);
        self.depth -= 1;
        result
    }
}

/// Splits a `defun` parameter list at `/`: names before it are parameters, names after it are
/// locals.
fn parse_params(v: &Value) -> Result<(Vec<String>, Vec<String>), LispError> {
    let items: &[Value] = match v {
        Value::Nil => &[],
        Value::List(items) => items,
        _ => return Err(type_err("DEFUN", "parameter list")),
    };
    let mut params = Vec::new();
    let mut locals = Vec::new();
    let mut in_locals = false;
    for item in items {
        match item {
            Value::Sym(s) if s == "/" => in_locals = true,
            Value::Sym(s) if in_locals => locals.push(s.clone()),
            Value::Sym(s) => params.push(s.clone()),
            _ => return Err(type_err("DEFUN", "symbol")),
        }
    }
    Ok((params, locals))
}
