//! DCL dialogs (P9.5, partial): a parser for the dialog language, a canonical text dump for
//! golden checks, and a scripted runner that plays user events against a dialog and returns
//! its values, its callbacks and the status it closed with.
//!
//! Grammar (as we read it): a file is a list of `name : dialog { ... }` blocks. A block holds
//! `key = value;` attributes and child tiles `: kind { ... }`. Values are strings (with `+` to
//! join them), numbers, or bare words such as `true`. Comments are `//` and `/* */`.
//!
//! Not done: rendering (no egui yet, so no golden images), `list_box` and `image` behaviour,
//! `layout` attributes, `action` attributes on tiles, and the LISP functions (`new_dialog`,
//! `start_dialog`, `set_tile`, `get_tile`, `action_tile`, `done_dialog`) which will call this
//! module when the host wires them. Whether the parser and runner match the reference application is unconfirmed.

use std::collections::BTreeMap;
use std::fmt;

/// Deepest tile nesting the parser accepts.
const MAX_DEPTH: usize = 64;

/// Tile kinds the parser accepts.
pub const TILE_KINDS: &[&str] = &[
    "column",
    "row",
    "boxed_column",
    "boxed_row",
    "radio_column",
    "radio_row",
    "button",
    "ok_only",
    "ok_cancel",
    "edit_box",
    "text",
    "text_part",
    "toggle",
    "spacer",
    "radio_button",
    "list_box",
    "image",
];

/// An error from parsing or running a dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DclError {
    /// The text does not parse. The message gives the position.
    Syntax(String),
    /// A run failed: an unknown key, a bad value, or a dialog that never closed.
    Run(String),
}

impl fmt::Display for DclError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DclError::Syntax(m) => write!(f, "DCL syntax error: {m}"),
            DclError::Run(m) => write!(f, "DCL run error: {m}"),
        }
    }
}

impl std::error::Error for DclError {}

/// A tile: its kind, its attributes and its children.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tile {
    /// The tile kind, such as `button`.
    pub kind: String,
    /// Attributes, sorted by name.
    pub attrs: BTreeMap<String, String>,
    /// Child tiles in order.
    pub children: Vec<Tile>,
}

/// A dialog definition: its name and its root tile (always a `dialog`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogDef {
    /// The dialog name.
    pub name: String,
    /// The `dialog` tile, with the attributes and children.
    pub root: Tile,
}

/// Parses every dialog in `src`.
///
/// # Errors
///
/// Returns [`DclError::Syntax`] for malformed text, unknown tile kinds, or nesting too deep.
pub fn parse(src: &str) -> Result<Vec<DialogDef>, DclError> {
    let toks = lex(src)?;
    let mut p = Parser {
        toks: &toks,
        pos: 0,
    };
    let mut out = Vec::new();
    while p.pos < toks.len() {
        out.push(p.dialog()?);
    }
    Ok(out)
}

impl DialogDef {
    /// A canonical text form: one line per tile, indented by depth, with sorted attributes.
    /// Golden tests compare this text.
    #[must_use]
    pub fn dump(&self) -> String {
        let mut out = format!("dialog {}\n", self.name);
        dump_tile(&self.root, 1, &mut out);
        out
    }

    /// The tile with `key`, searched depth first, or `None`.
    #[must_use]
    pub fn find(&self, key: &str) -> Option<&Tile> {
        find_in(&self.root, key)
    }
}

fn dump_tile(t: &Tile, depth: usize, out: &mut String) {
    out.push_str(&"  ".repeat(depth));
    out.push_str(&t.kind);
    for (k, v) in &t.attrs {
        out.push_str(&format!(" {k}={v:?}"));
    }
    out.push('\n');
    for c in &t.children {
        dump_tile(c, depth + 1, out);
    }
}

fn find_in<'a>(t: &'a Tile, key: &str) -> Option<&'a Tile> {
    if t.attrs.get("key").map(String::as_str) == Some(key) {
        return Some(t);
    }
    t.children.iter().find_map(|c| find_in(c, key))
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Word(String),
    Str(String),
    Num(String),
    Sym(char),
}

fn lex(src: &str) -> Result<Vec<Tok>, DclError> {
    let mut toks = Vec::new();
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        if c.is_whitespace() {
            i += 1;
        } else if c == '/' && chars.get(i + 1) == Some(&'/') {
            while chars.get(i).is_some_and(|&c| c != '\n') {
                i += 1;
            }
        } else if c == '/' && chars.get(i + 1) == Some(&'*') {
            i += 2;
            loop {
                match chars.get(i) {
                    None => return Err(DclError::Syntax("unterminated comment".into())),
                    Some('*') if chars.get(i + 1) == Some(&'/') => {
                        i += 2;
                        break;
                    }
                    Some(_) => i += 1,
                }
            }
        } else if "{};=:+".contains(c) {
            toks.push(Tok::Sym(c));
            i += 1;
        } else if c == '"' {
            i += 1;
            let mut s = String::new();
            loop {
                match chars.get(i) {
                    None => return Err(DclError::Syntax("unterminated string".into())),
                    Some('"') => {
                        i += 1;
                        break;
                    }
                    Some('\\') => {
                        match chars.get(i + 1) {
                            Some(&n) => s.push(n),
                            None => return Err(DclError::Syntax("unterminated string".into())),
                        }
                        i += 2;
                    }
                    Some(&ch) => {
                        s.push(ch);
                        i += 1;
                    }
                }
            }
            toks.push(Tok::Str(s));
        } else if c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.' {
            let start = i;
            while chars
                .get(i)
                .is_some_and(|&c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
            {
                i += 1;
            }
            let word: String = chars.iter().skip(start).take(i - start).collect();
            if word
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_digit() || c == '-' || c == '.')
            {
                toks.push(Tok::Num(word));
            } else {
                toks.push(Tok::Word(word));
            }
        } else {
            return Err(DclError::Syntax(format!("unexpected character {c:?}")));
        }
    }
    Ok(toks)
}

struct Parser<'a> {
    toks: &'a [Tok],
    pos: usize,
}

impl Parser<'_> {
    fn next(&mut self) -> Result<Tok, DclError> {
        let t = self
            .toks
            .get(self.pos)
            .cloned()
            .ok_or_else(|| DclError::Syntax("unexpected end of file".into()))?;
        self.pos += 1;
        Ok(t)
    }

    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn expect_sym(&mut self, c: char) -> Result<(), DclError> {
        match self.next()? {
            Tok::Sym(s) if s == c => Ok(()),
            other => Err(DclError::Syntax(format!("expected {c:?}, found {other:?}"))),
        }
    }

    fn eat_sym(&mut self, c: char) -> bool {
        if self.peek() == Some(&Tok::Sym(c)) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn dialog(&mut self) -> Result<DialogDef, DclError> {
        let name = match self.next()? {
            Tok::Word(w) => w,
            other => {
                return Err(DclError::Syntax(format!(
                    "expected a dialog name, found {other:?}"
                )));
            }
        };
        self.expect_sym(':')?;
        match self.next()? {
            Tok::Word(w) if w == "dialog" => {}
            other => {
                return Err(DclError::Syntax(format!(
                    "expected dialog, found {other:?}"
                )));
            }
        }
        self.expect_sym('{')?;
        let mut root = Tile {
            kind: "dialog".into(),
            attrs: BTreeMap::new(),
            children: Vec::new(),
        };
        self.body(&mut root, 1)?;
        self.eat_sym(';');
        Ok(DialogDef { name, root })
    }

    /// Reads attributes and children up to the closing brace.
    fn body(&mut self, tile: &mut Tile, depth: usize) -> Result<(), DclError> {
        if depth > MAX_DEPTH {
            return Err(DclError::Syntax("nesting too deep".into()));
        }
        loop {
            if self.eat_sym('}') {
                return Ok(());
            }
            if self.eat_sym(':') {
                let kind = match self.next()? {
                    Tok::Word(w) => w,
                    other => {
                        return Err(DclError::Syntax(format!(
                            "expected a tile kind, found {other:?}"
                        )));
                    }
                };
                if !TILE_KINDS.contains(&kind.as_str()) {
                    return Err(DclError::Syntax(format!("unknown tile kind {kind}")));
                }
                let mut child = Tile {
                    kind,
                    attrs: BTreeMap::new(),
                    children: Vec::new(),
                };
                if self.eat_sym(';') {
                    tile.children.push(child);
                    continue;
                }
                self.expect_sym('{')?;
                self.body(&mut child, depth + 1)?;
                self.eat_sym(';');
                tile.children.push(child);
            } else {
                let key = match self.next()? {
                    Tok::Word(w) => w,
                    other => {
                        return Err(DclError::Syntax(format!(
                            "expected an attribute, found {other:?}"
                        )));
                    }
                };
                self.expect_sym('=')?;
                let value = self.value()?;
                self.expect_sym(';')?;
                tile.attrs.insert(key, value);
            }
        }
    }

    /// A value: strings joined with `+`, or one number or word.
    fn value(&mut self) -> Result<String, DclError> {
        let mut out = match self.next()? {
            Tok::Str(s) => s,
            Tok::Num(n) => n,
            Tok::Word(w) => w,
            other => {
                return Err(DclError::Syntax(format!(
                    "expected a value, found {other:?}"
                )));
            }
        };
        while self.eat_sym('+') {
            match self.next()? {
                Tok::Str(s) => out.push_str(&s),
                other => {
                    return Err(DclError::Syntax(format!(
                        "only strings join with +, found {other:?}"
                    )));
                }
            }
        }
        Ok(out)
    }
}

/// An event a user makes in a dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Sets a tile's value (an edit box or a toggle, which takes `0` or `1`).
    Set(String, String),
    /// Registers the callback text for a tile, as `action_tile` does.
    Action(String, String),
    /// Clicks a tile.
    Click(String),
}

/// What a finished run left behind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// The status the dialog closed with: 1 for OK, 0 for cancel.
    pub status: i32,
    /// Final values of the keyed tiles that hold one.
    pub values: BTreeMap<String, String>,
    /// Callback texts for the clicks that ran one, in order.
    pub callbacks: Vec<String>,
}

/// Plays `events` against the dialog and returns the result. Clicking `accept` on an OK tile
/// closes with status 1, clicking `cancel` on a cancel button or a cancel tile closes with 0.
///
/// # Errors
///
/// Returns [`DclError::Run`] for an unknown key, a bad value, events after the dialog closed,
/// or a run that ends without closing.
pub fn run(def: &DialogDef, events: &[Event]) -> Result<Outcome, DclError> {
    let mut values = BTreeMap::new();
    let mut actions: BTreeMap<String, String> = BTreeMap::new();
    collect_values(&def.root, &mut values);
    let mut callbacks = Vec::new();
    let mut closed: Option<i32> = None;
    for ev in events {
        if closed.is_some() {
            return Err(DclError::Run("event after the dialog closed".into()));
        }
        match ev {
            Event::Set(key, value) => {
                let tile = def
                    .find(key)
                    .ok_or_else(|| DclError::Run(format!("no tile with key {key}")))?;
                if tile.kind == "toggle" && value != "0" && value != "1" {
                    return Err(DclError::Run(format!("toggle {key} takes 0 or 1")));
                }
                if tile.kind == "text" || tile.kind == "button" {
                    return Err(DclError::Run(format!("tile {key} does not hold a value")));
                }
                values.insert(key.clone(), value.clone());
            }
            Event::Action(key, text) => {
                if def.find(key).is_none() {
                    return Err(DclError::Run(format!("no tile with key {key}")));
                }
                actions.insert(key.clone(), text.clone());
            }
            Event::Click(key) => {
                let tile = tile_for_click(def, key)
                    .ok_or_else(|| DclError::Run(format!("no tile with key {key}")))?;
                match tile.kind.as_str() {
                    "ok_only" | "ok_cancel" if key == "accept" => closed = Some(1),
                    "ok_cancel" if key == "cancel" => closed = Some(0),
                    "toggle" => {
                        let flipped = if values.get(key).map(String::as_str) == Some("1") {
                            "0"
                        } else {
                            "1"
                        };
                        values.insert(key.clone(), flipped.into());
                    }
                    _ => {
                        if let Some(text) = actions.get(key) {
                            callbacks.push(text.clone());
                        }
                        if tile.attrs.get("is_cancel").map(String::as_str) == Some("true") {
                            closed = Some(0);
                        }
                    }
                }
            }
        }
    }
    let status = closed.ok_or_else(|| DclError::Run("the dialog did not close".into()))?;
    Ok(Outcome {
        status,
        values,
        callbacks,
    })
}

/// The tile a click on `key` means. OK tiles without a key answer to `accept`, and cancel
/// tiles without a key answer to `cancel`, as their built-in keys.
fn tile_for_click<'a>(def: &'a DialogDef, key: &str) -> Option<&'a Tile> {
    def.find(key).or_else(|| {
        if key != "accept" && key != "cancel" {
            return None;
        }
        find_unkeyed_ok(&def.root)
    })
}

fn find_unkeyed_ok(t: &Tile) -> Option<&Tile> {
    if (t.kind == "ok_only" || t.kind == "ok_cancel") && !t.attrs.contains_key("key") {
        return Some(t);
    }
    t.children.iter().find_map(find_unkeyed_ok)
}

fn collect_values(t: &Tile, out: &mut BTreeMap<String, String>) {
    if let (Some(key), Some(value)) = (t.attrs.get("key"), t.attrs.get("value")) {
        out.insert(key.clone(), value.clone());
    }
    for c in &t.children {
        collect_values(c, out);
    }
}
