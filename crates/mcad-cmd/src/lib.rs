//! mcad-cmd: command registry, aliases, prompts and the headless `.scr` runner (P5.1, partial).
//!
//! The registry maps command names and aliases to handlers. Lookup ignores
//! case, and an unambiguous prefix completes to the full name. A handler is
//! given the sequence of answers it asks for. The `.scr` runner feeds a script
//! line by line to the session and records what happened. Drawing commands
//! are not implemented yet (P5.5 onward).
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

pub mod annotcmd;
pub mod annotedit;
pub mod annotgeom;
pub mod blockcmd;
pub mod blockedit;
pub mod clipedit;
pub mod collab;
pub mod constraintcmd;
pub mod constraints;
pub mod customize;
pub mod dbcmd;
pub mod dimcmd;
pub mod dimstylecmd;
pub mod docsync;
pub mod draw;
pub mod dynblock;
pub mod geomods;
pub mod lispaccess;
pub mod lispcmd;
pub mod manage;
pub mod modify;
pub mod prompt;
pub mod reactors;
pub mod selection;
pub mod snap;
pub mod solidcmd;
pub mod sysvar;
pub mod textcmd;
pub mod undo;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

pub use prompt::{Answer, Prompt, PromptError};

/// Crate identifier, used by smoke tests and diagnostics.
pub const CRATE_NAME: &str = "mcad-cmd";

/// What a command handler reports after one input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The command finished.
    Done,
    /// The command needs another answer, shown with this prompt text.
    Ask(String),
    /// The command was cancelled with Esc.
    Cancelled,
    /// The command failed, with a message for the transcript.
    Error(String),
}

/// A command handler. It receives each typed answer in turn, and returns what happens next.
pub type Handler = fn(&mut Session, &str) -> Outcome;

/// A command handler that can hold state, such as a host-side closure or a plugin instance.
pub type BoxedHandler = Box<dyn FnMut(&mut Session, &str) -> Outcome>;

/// A registered command: a plain function or a boxed handler shared between calls.
#[derive(Clone)]
enum Cmd {
    Plain(Handler),
    Boxed(Rc<RefCell<BoxedHandler>>),
}

impl std::fmt::Debug for Cmd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Cmd::Plain(_) => write!(f, "Cmd::Plain"),
            Cmd::Boxed(_) => write!(f, "Cmd::Boxed"),
        }
    }
}

fn call_cmd(cmd: &Cmd, s: &mut Session, text: &str) -> Outcome {
    match cmd {
        Cmd::Plain(f) => f(s, text),
        Cmd::Boxed(f) => {
            let rc = Rc::clone(f);
            let mut f = rc.borrow_mut();
            f(s, text)
        }
    }
}

/// One step of the document journal.
#[derive(Debug, Clone)]
enum Step {
    /// A committed change to the database. Its undo and redo live in `Document::history`.
    Db,
}

/// An open drawing: its database, its block library, and the journal of their changes.
///
/// UNDO and REDO go through one journal, so they undo the last change of either kind. A block
/// change is one step. A database change is one step, made with [`Document::record_db_change`].
#[derive(Debug, Default)]
pub struct Document {
    /// The drawing's objects.
    pub db: mcad_db::Database,
    /// Undo and redo steps for `db`.
    pub history: mcad_db::txn::History,
    /// The layer new entities go on (CLAYER).
    pub current_layer: String,
    /// The block definitions and inserts of the drawing. The database holds the same data
    /// (ADR-0016); this is the model the block commands edit.
    pub blocks: blockcmd::BlockLibrary,
    undo_steps: Vec<Step>,
    redo_steps: Vec<Step>,
}

impl Document {
    /// Notes that one database change was just committed, so UNDO can find it.
    pub fn record_db_change(&mut self) {
        self.undo_steps.push(Step::Db);
        self.redo_steps.clear();
        // The change is already committed as the last history step. Dimensions that follow
        // a changed entity update in a step of their own, which is then joined to that change
        // so one UNDO reverts both (ADR-0018).
        let depth = self.history.undo_depth();
        if depth > 0 {
            // Constrained geometry is solved first, so dimensions follow the solved shapes.
            let solved = constraints::refresh(self);
            let followed = dimcmd::refresh_anchored(self) || solved;
            // An annotation whose drawn entities were all erased goes with them.
            let pruned = annotgeom::prune_orphans(self);
            if followed || pruned {
                self.history.merge_since(depth - 1);
            }
        }
    }

    /// Applies a change to the block library. The change is written to the database as one undo
    /// step. A call that leaves the library as it was adds no step.
    pub fn change_blocks<R>(&mut self, f: impl FnOnce(&mut blockcmd::BlockLibrary) -> R) -> R {
        self.change_blocks_checked(f).0
    }

    /// Like [`Document::change_blocks`], and also returns the database's answer. When the
    /// database refuses the change, the library goes back to its state before the call.
    pub fn change_blocks_checked<R>(
        &mut self,
        f: impl FnOnce(&mut blockcmd::BlockLibrary) -> R,
    ) -> (R, Result<(), String>) {
        let before = self.blocks.clone();
        let result = f(&mut self.blocks);
        if self.blocks == before {
            return (result, Ok(()));
        }
        let layer = self.current_layer.clone();
        match docsync::sync_blocks(
            &mut self.db,
            &mut self.history,
            &before,
            &self.blocks,
            &layer,
        ) {
            Ok(()) => {
                self.record_db_change();
                (result, Ok(()))
            }
            Err(e) => {
                self.blocks = before;
                (result, Err(e))
            }
        }
    }

    /// Rebuilds the block library from the database after an undo or redo of a database step.
    fn reload_blocks(&mut self) {
        self.blocks = docsync::load_blocks(&self.db);
    }

    /// The dimension styles of the drawing, read from the database.
    #[must_use]
    pub fn dim_styles(&self) -> mcad_db::dimstyle::DimStyles {
        docsync::styles(&self.db)
    }

    /// The current dimension style's name (header variable `$DIMSTYLE`), STANDARD when unset.
    #[must_use]
    pub fn current_dim_style(&self) -> String {
        self.db
            .header()
            .iter()
            .find(|h| h.name == "$DIMSTYLE")
            .and_then(|h| match &h.value {
                mcad_db::RawValue::Str(t) => Some(t.to_ascii_uppercase()),
                _ => None,
            })
            .unwrap_or_else(|| "STANDARD".to_string())
    }

    /// Makes a style the current one (DIMSTYLE SET). The name must exist.
    ///
    /// # Errors
    /// A text description when no style has that name.
    pub fn set_current_dim_style(&mut self, name: &str) -> Result<(), String> {
        let upper = name.to_ascii_uppercase();
        // STANDARD exists implicitly: until a style is stored, it has the defaults.
        if upper != "STANDARD" && self.dim_styles().get(&upper).is_none() {
            return Err(format!("no dimension style named {upper}"));
        }
        self.db
            .set_header("$DIMSTYLE", mcad_db::RawValue::Str(upper));
        Ok(())
    }

    /// Adds a style, or replaces the one with its name, as one undo step.
    ///
    /// # Errors
    /// A text description of the refusal.
    pub fn store_dim_style(&mut self, style: mcad_db::dimstyle::DimStyle) -> Result<(), String> {
        let mut txn = mcad_db::txn::Transaction::new();
        let existing = self
            .db
            .table_lookup(mcad_db::TableKind::DimStyle, &style.name);
        let result = match existing {
            Some(h) => txn.modify(&mut self.db, h, mcad_db::ObjectKind::DimStyle(style)),
            None => txn
                .add(&mut self.db, mcad_db::ObjectKind::DimStyle(style), None)
                .map(|_| ()),
        };
        match result {
            Ok(()) => {
                txn.commit(&mut self.history);
                self.record_db_change();
                Ok(())
            }
            Err(e) => {
                txn.abort(&mut self.db);
                Err(e.to_string())
            }
        }
    }

    /// Undoes the last journal step. Returns false when there is nothing to undo.
    pub fn undo_step(&mut self) -> bool {
        let Some(step) = self.undo_steps.pop() else {
            return false;
        };
        match step {
            Step::Db => {
                if crate::undo::undo(&mut self.db, &mut self.history) {
                    self.reload_blocks();
                    self.redo_steps.push(Step::Db);
                    true
                } else {
                    false
                }
            }
        }
    }

    /// Redoes the last undone journal step. Returns false when there is nothing to redo.
    pub fn redo_step(&mut self) -> bool {
        let Some(step) = self.redo_steps.pop() else {
            return false;
        };
        match step {
            Step::Db => {
                if crate::undo::redo(&mut self.db, &mut self.history) {
                    self.reload_blocks();
                    self.undo_steps.push(Step::Db);
                    true
                } else {
                    false
                }
            }
        }
    }
}

/// The state a running command needs: the last command for repeat, and the transcript.
#[derive(Debug, Default)]
pub struct Session {
    commands: BTreeMap<String, Cmd>,
    aliases: BTreeMap<String, String>,
    active: Option<(String, String)>,
    last: Option<String>,
    transcript: Vec<String>,
    scratch: Vec<String>,
    starts: u64,
    doc: Option<Document>,
    starting: bool,
    previewers: BTreeMap<String, Previewer>,
}

/// Makes the ghost of a command in progress: the entities it would add if the next point were
/// at the given place.
type PreviewFn = dyn Fn(&Session, mcad_geom::Point2) -> Vec<mcad_db::Entity>;

#[derive(Clone)]
struct Previewer(Rc<PreviewFn>);

impl std::fmt::Debug for Previewer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Previewer")
    }
}

/// Why a name could not be resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LookupError {
    /// No command or alias matches.
    Unknown(String),
    /// More than one command starts with the typed text. The candidates are sorted.
    Ambiguous(Vec<String>),
}

impl std::fmt::Display for LookupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unknown(n) => write!(f, "unknown command {n}"),
            Self::Ambiguous(c) => write!(f, "ambiguous command, could be {}", c.join(", ")),
        }
    }
}

impl std::error::Error for LookupError {}

impl Session {
    /// An empty session with no commands.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a command under its full name, upper-cased.
    pub fn register(&mut self, name: &str, handler: Handler) {
        self.commands
            .insert(name.to_ascii_uppercase(), Cmd::Plain(handler));
    }

    /// Registers a command whose handler keeps state, such as a plugin instance.
    pub fn register_boxed(
        &mut self,
        name: &str,
        handler: impl FnMut(&mut Session, &str) -> Outcome + 'static,
    ) {
        let boxed: BoxedHandler = Box::new(handler);
        self.commands.insert(
            name.to_ascii_uppercase(),
            Cmd::Boxed(Rc::new(RefCell::new(boxed))),
        );
    }

    /// Registers the live preview of a command: given the cursor, the entities the command
    /// would add if the next point were there. Drawn as a ghost while the command waits.
    pub fn register_preview(
        &mut self,
        name: &str,
        f: impl Fn(&Session, mcad_geom::Point2) -> Vec<mcad_db::Entity> + 'static,
    ) {
        self.previewers
            .insert(name.to_ascii_uppercase(), Previewer(Rc::new(f)));
    }

    /// The ghost of the running command with the cursor at `cursor`. Empty when no command is
    /// running or it has no preview.
    #[must_use]
    pub fn preview(&self, cursor: mcad_geom::Point2) -> Vec<mcad_db::Entity> {
        let Some(name) = self.active_command() else {
            return Vec::new();
        };
        self.previewers
            .get(&name.to_ascii_uppercase())
            .map_or_else(Vec::new, |p| (p.0)(self, cursor))
    }

    /// The answers kept by the running command, read only.
    #[must_use]
    pub fn scratch_ref(&self) -> &[String] {
        &self.scratch
    }

    /// The name of the command that is running, if one is.
    #[must_use]
    pub fn active_command(&self) -> Option<&str> {
        self.active.as_ref().map(|(name, _)| name.as_str())
    }

    /// The name of the last command started, if any.
    #[must_use]
    pub fn last_command(&self) -> Option<&str> {
        self.last.as_deref()
    }

    /// How many commands have been started in this session. A reactor compares this before and
    /// after an input to see whether the input started a command.
    #[must_use]
    pub fn command_count(&self) -> u64 {
        self.starts
    }

    /// True when a command is registered under exactly this name (without regard to case).
    #[must_use]
    pub fn has_command(&self, name: &str) -> bool {
        self.commands
            .contains_key(&name.trim().to_ascii_uppercase())
    }

    /// Adds an alias, such as `L` for `LINE`, like a `.pgp` entry.
    pub fn alias(&mut self, alias: &str, target: &str) {
        self.aliases
            .insert(alias.to_ascii_uppercase(), target.to_ascii_uppercase());
    }

    /// Resolves a typed name to a command name: exact name, then alias, then unique prefix.
    ///
    /// # Errors
    /// [`LookupError`] when nothing matches or the prefix is ambiguous.
    pub fn resolve(&self, typed: &str) -> Result<String, LookupError> {
        let key = typed.trim().to_ascii_uppercase();
        if self.commands.contains_key(&key) {
            return Ok(key);
        }
        if let Some(target) = self.aliases.get(&key) {
            return Ok(target.clone());
        }
        let candidates: Vec<String> = self
            .commands
            .keys()
            .filter(|name| name.starts_with(&key) && !key.is_empty())
            .cloned()
            .collect();
        match candidates.len() {
            0 => Err(LookupError::Unknown(typed.trim().to_string())),
            1 => Ok(candidates.into_iter().next().unwrap_or_default()),
            _ => Err(LookupError::Ambiguous(candidates)),
        }
    }

    /// Types one line of input. An empty line repeats the last command when none is running.
    /// Esc (the text `^C` or `ESC`) cancels the running command.
    pub fn input(&mut self, line: &str) -> Outcome {
        let text = line.trim();
        if text.eq_ignore_ascii_case("ESC") || text == "^C" {
            self.active = None;
            self.transcript.push("*Cancel*".to_string());
            return Outcome::Cancelled;
        }
        if self.active.is_none() {
            if text.is_empty() {
                let Some(last) = self.last.clone() else {
                    return Outcome::Done;
                };
                return self.start(&last, "");
            }
            let name = match self.resolve(text) {
                Ok(n) => n,
                Err(e) => {
                    self.transcript.push(e.to_string());
                    return Outcome::Error(e.to_string());
                }
            };
            return self.start(&name, "");
        }
        let Some((name, _)) = self.active.clone() else {
            return Outcome::Done;
        };
        let Some(handler) = self.commands.get(&name).cloned() else {
            self.active = None;
            return Outcome::Error(format!("no handler for {name}"));
        };
        let outcome = call_cmd(&handler, self, text);
        self.finish_or_continue(&name, outcome)
    }

    /// Answers kept by the running command. A handler pushes what it needs between inputs, and
    /// the list is cleared when the next command starts. It is not cleared when a command ends,
    /// so a caller can read what the last command collected.
    pub fn scratch(&mut self) -> &mut Vec<String> {
        &mut self.scratch
    }

    fn start(&mut self, name: &str, args: &str) -> Outcome {
        self.starts += 1;
        self.scratch.clear();
        self.last = Some(name.to_string());
        self.transcript.push(format!("Command: {name}"));
        let Some(handler) = self.commands.get(name).cloned() else {
            return Outcome::Error(format!("no handler for {name}"));
        };
        self.active = Some((name.to_string(), args.to_string()));
        self.starting = true;
        let outcome = call_cmd(&handler, self, args);
        self.starting = false;
        self.finish_or_continue(name, outcome)
    }

    fn finish_or_continue(&mut self, name: &str, outcome: Outcome) -> Outcome {
        match &outcome {
            Outcome::Ask(prompt) => {
                self.transcript.push(prompt.clone());
            }
            Outcome::Done | Outcome::Cancelled | Outcome::Error(_) => {
                if matches!(outcome, Outcome::Error(_)) {
                    self.transcript.push(format!("{name} failed"));
                }
                self.active = None;
            }
        }
        outcome
    }

    /// Opens a drawing for the session. Commands that change geometry store it here.
    pub fn attach_document(&mut self, db: mcad_db::Database) {
        let blocks = docsync::load_blocks(&db);
        self.doc = Some(Document {
            db,
            history: mcad_db::txn::History::default(),
            current_layer: "0".to_string(),
            blocks,
            undo_steps: Vec::new(),
            redo_steps: Vec::new(),
        });
    }

    /// The open drawing, if one is attached.
    #[must_use]
    pub fn document(&self) -> Option<&Document> {
        self.doc.as_ref()
    }

    /// The open drawing, mutably, if one is attached.
    pub fn document_mut(&mut self) -> Option<&mut Document> {
        self.doc.as_mut()
    }

    /// True while a command is handling the first call that starts it, rather than an answer.
    #[must_use]
    pub fn is_starting(&self) -> bool {
        self.starting
    }

    /// Adds a line to the transcript, for a command that reports a result without a prompt.
    pub fn note(&mut self, text: &str) {
        self.transcript.push(text.to_string());
    }

    /// Lines of the transcript so far.
    #[must_use]
    pub fn transcript(&self) -> &[String] {
        &self.transcript
    }
}

/// Runs a script: one command or answer per line. Blank lines and lines starting with `;` are skipped.
/// Returns the transcript, which records each step and any errors.
pub fn run_scr(session: &mut Session, script: &str) -> Vec<String> {
    for line in script.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') {
            continue;
        }
        let _ = session.input(trimmed);
    }
    session.transcript().to_vec()
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn line(_: &mut Session, args: &str) -> Outcome {
        if args.is_empty() {
            Outcome::Ask("Specify first point:".to_string())
        } else {
            Outcome::Done
        }
    }

    fn circle(_: &mut Session, _: &str) -> Outcome {
        Outcome::Done
    }

    fn session() -> Session {
        let mut s = Session::new();
        s.register("LINE", line);
        s.register("CIRCLE", circle);
        s.alias("L", "LINE");
        s
    }

    #[test]
    fn names_aliases_and_prefixes_resolve() {
        let s = session();
        assert_eq!(s.resolve("line").as_deref(), Ok("LINE"));
        assert_eq!(s.resolve("L").as_deref(), Ok("LINE"));
        assert_eq!(s.resolve("CIR").as_deref(), Ok("CIRCLE"));
        assert!(matches!(s.resolve("XYZ"), Err(LookupError::Unknown(_))));
    }

    #[test]
    fn ambiguous_prefixes_list_candidates() {
        let mut s = Session::new();
        s.register("ARC", circle);
        s.register("ARRAY", circle);
        assert_eq!(
            s.resolve("AR"),
            Err(LookupError::Ambiguous(vec![
                "ARC".to_string(),
                "ARRAY".to_string()
            ]))
        );
    }

    #[test]
    fn enter_repeats_the_last_command() {
        let mut s = session();
        assert_eq!(
            s.input("L"),
            Outcome::Ask("Specify first point:".to_string())
        );
        assert_eq!(s.input("1,1"), Outcome::Done);
        assert_eq!(
            s.input(""),
            Outcome::Ask("Specify first point:".to_string())
        );
    }

    #[test]
    fn escape_cancels_a_running_command() {
        let mut s = session();
        let _ = s.input("LINE");
        assert_eq!(s.input("ESC"), Outcome::Cancelled);
        assert_eq!(
            s.input(""),
            Outcome::Ask("Specify first point:".to_string())
        );
    }

    #[test]
    fn scr_runner_skips_comments_and_records_the_transcript() {
        let mut s = session();
        let log = run_scr(&mut s, "; draw\nL\n1,1\n\nNOPE\n");
        assert!(log.iter().any(|l| l.contains("Command: LINE")));
        assert!(log.iter().any(|l| l.contains("unknown command NOPE")));
    }
}
