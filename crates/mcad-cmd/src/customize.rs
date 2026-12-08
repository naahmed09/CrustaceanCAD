//! Customization for P11.2: command aliases in our own text format, an editor that checks them,
//! and an importer for a simple comma-separated alias list.
//!
//! The text format is ours:
//!
//! ```text
//! # CrustaceanCAD customization v1
//! ALIAS LL LINE
//! ```
//!
//! The importer reads lines of the form `ALIAS, COMMAND`, with `;` starting a comment and an
//! optional `*` before the command, which marks a repeating command. This is a reading aid for
//! alias lists in that style. Sample files used by the tests are written for this project. No
//! user's alias files have been tested, since none are available here.
//!
//! Not done: ribbon and palette customization (P11.3 and later), menus, key bindings, and
//! importing other products' customization files beyond the alias list.

use std::collections::BTreeMap;
use std::fmt;

/// The longest alias allowed, in characters.
pub const MAX_ALIAS_LEN: usize = 16;

/// The header written at the top of every customization file.
pub const HEADER: &str = "# CrustaceanCAD customization v1";

/// Why a customization could not be made or read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CustomizeError {
    /// The alias is empty, too long, or has characters not allowed in a command name.
    BadAlias(String),
    /// The command is not one the program knows.
    UnknownCommand(String),
    /// The alias is the name of a command, so it would hide that command.
    Conflict(String),
    /// A line of a file could not be read.
    Parse {
        /// The 1-based line number.
        line: usize,
        /// What was wrong with the line.
        message: String,
    },
}

impl fmt::Display for CustomizeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CustomizeError::BadAlias(a) => write!(f, "{a:?} is not a valid alias"),
            CustomizeError::UnknownCommand(c) => write!(f, "{c} is not a known command"),
            CustomizeError::Conflict(a) => write!(f, "{a} is the name of a command"),
            CustomizeError::Parse { line, message } => write!(f, "line {line}: {message}"),
        }
    }
}

impl std::error::Error for CustomizeError {}

/// The result of importing an alias list: the aliases that were accepted, and the lines that
/// were not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportReport {
    /// The accepted aliases.
    pub imported: Customization,
    /// Each rejected line, with its 1-based number and the reason.
    pub errors: Vec<(usize, CustomizeError)>,
}

/// The customizations: command aliases, kept in order of alias name.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Customization {
    aliases: BTreeMap<String, String>,
}

impl Customization {
    /// An empty customization.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds an alias for a known command. Names are compared without regard to case, and stored
    /// in upper case. An alias that is the name of a known command is refused, because it would
    /// hide that command.
    ///
    /// # Errors
    ///
    /// Returns [`CustomizeError::BadAlias`] for a bad name, [`CustomizeError::UnknownCommand`]
    /// when `command` is not in `known`, and [`CustomizeError::Conflict`] when the alias is a
    /// command name.
    pub fn add_alias(
        &mut self,
        alias: &str,
        command: &str,
        known: &[&str],
    ) -> Result<(), CustomizeError> {
        let name = normalise_alias(alias)?;
        if known.iter().any(|k| k.eq_ignore_ascii_case(&name)) {
            return Err(CustomizeError::Conflict(name));
        }
        let cmd = known
            .iter()
            .find(|k| k.eq_ignore_ascii_case(command.trim()))
            .map(|k| k.to_ascii_uppercase())
            .ok_or_else(|| CustomizeError::UnknownCommand(command.trim().to_ascii_uppercase()))?;
        self.aliases.insert(name, cmd);
        Ok(())
    }

    /// Removes an alias. Returns whether it was there.
    pub fn remove_alias(&mut self, alias: &str) -> bool {
        self.aliases
            .remove(&alias.trim().to_ascii_uppercase())
            .is_some()
    }

    /// The command an alias runs, if the alias is defined.
    #[must_use]
    pub fn resolve(&self, alias: &str) -> Option<&str> {
        self.aliases
            .get(&alias.trim().to_ascii_uppercase())
            .map(String::as_str)
    }

    /// The number of aliases.
    #[must_use]
    pub fn len(&self) -> usize {
        self.aliases.len()
    }

    /// True when there are no aliases.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.aliases.is_empty()
    }

    /// The aliases and their commands, in alias order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.aliases.iter().map(|(a, c)| (a.as_str(), c.as_str()))
    }

    /// The file text: the header, then one `ALIAS name command` line per alias, in order.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut out = String::from(HEADER);
        out.push('\n');
        for (a, c) in &self.aliases {
            out.push_str("ALIAS ");
            out.push_str(a);
            out.push(' ');
            out.push_str(c);
            out.push('\n');
        }
        out
    }

    /// Reads a file in the text format. Blank lines and `#` comments are skipped. Every alias is
    /// checked against `known`, and the first bad line stops the read.
    ///
    /// # Errors
    ///
    /// Returns [`CustomizeError::Parse`] with the line number for a bad line, or the error from
    /// [`Customization::add_alias`] wrapped the same way.
    pub fn from_text(text: &str, known: &[&str]) -> Result<Self, CustomizeError> {
        let mut out = Customization::new();
        for (i, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let parts: Vec<&str> = line.split_whitespace().collect();
            let [keyword, alias, command] = parts.as_slice() else {
                return Err(CustomizeError::Parse {
                    line: i + 1,
                    message: "expected ALIAS name command".to_string(),
                });
            };
            if !keyword.eq_ignore_ascii_case("ALIAS") {
                return Err(CustomizeError::Parse {
                    line: i + 1,
                    message: format!("unknown keyword {keyword}"),
                });
            }
            out.add_alias(alias, command, known)
                .map_err(|e| CustomizeError::Parse {
                    line: i + 1,
                    message: e.to_string(),
                })?;
        }
        Ok(out)
    }

    /// Reads an alias list of `ALIAS, COMMAND` lines. Each bad line is reported, and the rest are
    /// still read. `;` starts a comment, and a `*` before the command is ignored.
    #[must_use]
    pub fn import_alias_list(text: &str, known: &[&str]) -> ImportReport {
        let mut imported = Customization::new();
        let mut errors = Vec::new();
        for (i, raw) in text.lines().enumerate() {
            let line = raw.split(';').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let number = i + 1;
            let Some((alias, command)) = line.split_once(',') else {
                errors.push((
                    number,
                    CustomizeError::Parse {
                        line: number,
                        message: "expected ALIAS, COMMAND".to_string(),
                    },
                ));
                continue;
            };
            let command = command.trim().trim_start_matches('*').trim();
            if let Err(e) = imported.add_alias(alias.trim(), command, known) {
                errors.push((number, e));
            }
        }
        ImportReport { imported, errors }
    }
}

fn normalise_alias(alias: &str) -> Result<String, CustomizeError> {
    let name = alias.trim().to_ascii_uppercase();
    let valid = !name.is_empty()
        && name.len() <= MAX_ALIAS_LEN
        && name.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if valid {
        Ok(name)
    } else {
        Err(CustomizeError::BadAlias(alias.trim().to_string()))
    }
}
