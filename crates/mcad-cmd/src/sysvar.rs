//! System variables: typed values with ranges, and drawing or profile scope (P5.2).
//!
//! Drawing-scope variables are saved with the drawing. Profile-scope variables
//! are not. The built-in set is deliberately small. Defaults here are our own
//! and are not yet checked against a reference application, so each one needs
//! confirming before the set grows (see docs/STATUS.md).

use std::collections::BTreeMap;

/// The type a variable holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VarType {
    /// Whole number within the range.
    Int,
    /// Real number within the range.
    Real,
    /// Free text, with no range.
    Text,
}

/// Where a variable's value is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Saved with the drawing.
    Drawing,
    /// Kept per user profile, not saved with the drawing.
    Profile,
}

/// The definition of one system variable.
#[derive(Debug, Clone, PartialEq)]
pub struct SysVarDef {
    /// Name, upper-cased.
    pub name: &'static str,
    /// Value type.
    pub kind: VarType,
    /// Lowest allowed value, for Int and Real.
    pub min: f64,
    /// Highest allowed value, for Int and Real.
    pub max: f64,
    /// Default value, as text.
    pub default: &'static str,
    /// Where the value is stored.
    pub scope: Scope,
}

/// Why a variable operation failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SysVarError {
    /// No variable has this name.
    Unknown(String),
    /// The value is not of the variable's type.
    BadType {
        /// Variable name.
        name: String,
        /// The text given.
        value: String,
    },
    /// The value is outside the allowed range.
    OutOfRange {
        /// Variable name.
        name: String,
        /// The value given.
        value: String,
    },
    /// A saved drawing block has a line that is not `NAME=value`.
    BadSavedLine(String),
}

impl std::fmt::Display for SysVarError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unknown(n) => write!(f, "unknown system variable {n}"),
            Self::BadType { name, value } => write!(f, "{name} does not accept {value:?}"),
            Self::OutOfRange { name, value } => write!(f, "{name} is out of range: {value}"),
            Self::BadSavedLine(l) => write!(f, "bad saved line: {l:?}"),
        }
    }
}

impl std::error::Error for SysVarError {}

/// The built-in definitions. Defaults and ranges are our own, pending a check against a reference application.
#[must_use]
pub fn builtin_defs() -> Vec<SysVarDef> {
    vec![
        SysVarDef {
            name: "LTSCALE",
            kind: VarType::Real,
            min: 1e-9,
            max: 1e9,
            default: "1",
            scope: Scope::Drawing,
        },
        SysVarDef {
            name: "ORTHOMODE",
            kind: VarType::Int,
            min: 0.0,
            max: 1.0,
            default: "0",
            scope: Scope::Drawing,
        },
        SysVarDef {
            name: "SNAPANG",
            kind: VarType::Real,
            min: -360.0,
            max: 360.0,
            default: "0",
            scope: Scope::Drawing,
        },
        SysVarDef {
            name: "CLAYER",
            kind: VarType::Text,
            min: 0.0,
            max: 0.0,
            default: "0",
            scope: Scope::Drawing,
        },
        SysVarDef {
            name: "PICKFIRST",
            kind: VarType::Int,
            min: 0.0,
            max: 1.0,
            default: "1",
            scope: Scope::Profile,
        },
    ]
}

/// A registry of variables and their current values.
#[derive(Debug, Clone)]
pub struct Registry {
    defs: BTreeMap<&'static str, SysVarDef>,
    values: BTreeMap<&'static str, String>,
}

impl Default for Registry {
    fn default() -> Self {
        Self::with_defs(builtin_defs())
    }
}

impl Registry {
    /// A registry with the built-in variables at their defaults.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A registry with the given definitions, each set to its default.
    #[must_use]
    pub fn with_defs(defs: Vec<SysVarDef>) -> Self {
        let mut out = Self {
            defs: BTreeMap::new(),
            values: BTreeMap::new(),
        };
        for d in defs {
            out.values.insert(d.name, d.default.to_string());
            out.defs.insert(d.name, d);
        }
        out
    }

    /// The type of a variable, or `None` if there is no such variable. The name is matched
    /// without regard to case.
    #[must_use]
    pub fn kind(&self, name: &str) -> Option<VarType> {
        self.defs
            .get(name.trim().to_ascii_uppercase().as_str())
            .map(|d| d.kind)
    }

    /// Sets a variable. The name is matched without regard to case, and the value is checked against its type and range.
    ///
    /// # Errors
    /// See [`SysVarError`].
    pub fn set(&mut self, name: &str, value: &str) -> Result<(), SysVarError> {
        let key = name.trim().to_ascii_uppercase();
        let def = self
            .defs
            .get(key.as_str())
            .cloned()
            .ok_or_else(|| SysVarError::Unknown(key.clone()))?;
        let text = value.trim().to_string();
        match def.kind {
            VarType::Text => {}
            VarType::Int => {
                let v: i64 = text.parse().map_err(|_| SysVarError::BadType {
                    name: def.name.to_string(),
                    value: text.clone(),
                })?;
                check_range(&def, v as f64, &text)?;
            }
            VarType::Real => {
                let v: f64 = text.parse().map_err(|_| SysVarError::BadType {
                    name: def.name.to_string(),
                    value: text.clone(),
                })?;
                if !v.is_finite() {
                    return Err(SysVarError::BadType {
                        name: def.name.to_string(),
                        value: text,
                    });
                }
                check_range(&def, v, &text)?;
            }
        }
        self.values.insert(def.name, text);
        Ok(())
    }

    /// The current value as text.
    ///
    /// # Errors
    /// [`SysVarError::Unknown`] if no variable has this name.
    pub fn get(&self, name: &str) -> Result<&str, SysVarError> {
        let key = name.trim().to_ascii_uppercase();
        self.values
            .get(key.as_str())
            .map(String::as_str)
            .ok_or(SysVarError::Unknown(key))
    }

    /// Serialises the drawing-scope variables as `NAME=value` lines, sorted by name.
    #[must_use]
    pub fn save_drawing(&self) -> String {
        let mut out = String::new();
        for (name, def) in &self.defs {
            if def.scope == Scope::Drawing {
                if let Some(v) = self.values.get(name) {
                    out.push_str(name);
                    out.push('=');
                    out.push_str(v);
                    out.push('\n');
                }
            }
        }
        out
    }

    /// Loads drawing-scope values saved by [`Registry::save_drawing`]. Profile-scope values are left alone.
    ///
    /// # Errors
    /// The first bad line, or any value that fails its check.
    pub fn load_drawing(&mut self, text: &str) -> Result<(), SysVarError> {
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let (name, value) = line
                .split_once('=')
                .ok_or_else(|| SysVarError::BadSavedLine(line.to_string()))?;
            self.set(name, value)?;
        }
        Ok(())
    }
}

fn check_range(def: &SysVarDef, v: f64, text: &str) -> Result<(), SysVarError> {
    if v < def.min || v > def.max {
        return Err(SysVarError::OutOfRange {
            name: def.name.to_string(),
            value: text.to_string(),
        });
    }
    Ok(())
}

/// SETVAR: `SETVAR name value`. Returns the message for the transcript.
///
/// # Errors
/// See [`SysVarError`].
pub fn setvar(reg: &mut Registry, args: &str) -> Result<String, SysVarError> {
    let mut parts = args.trim().splitn(2, char::is_whitespace);
    let name = parts.next().unwrap_or("");
    let value = parts.next().unwrap_or("");
    reg.set(name, value)?;
    Ok(format!(
        "{} = {}",
        name.to_ascii_uppercase(),
        reg.get(name)?
    ))
}

/// GETVAR: `GETVAR name`. Returns the value for the transcript.
///
/// # Errors
/// [`SysVarError::Unknown`] if no variable has this name.
pub fn getvar(reg: &Registry, name: &str) -> Result<String, SysVarError> {
    Ok(reg.get(name)?.to_string())
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_loaded() {
        let reg = Registry::new();
        assert_eq!(reg.get("ltscale").expect("known"), "1");
        assert_eq!(reg.get("PICKFIRST").expect("known"), "1");
    }

    #[test]
    fn values_are_checked_against_type_and_range() {
        let mut reg = Registry::new();
        reg.set("ORTHOMODE", "1").expect("in range");
        assert!(matches!(
            reg.set("ORTHOMODE", "2"),
            Err(SysVarError::OutOfRange { .. })
        ));
        assert!(matches!(
            reg.set("ORTHOMODE", "1.5"),
            Err(SysVarError::BadType { .. })
        ));
        assert!(matches!(
            reg.set("LTSCALE", "-1"),
            Err(SysVarError::OutOfRange { .. })
        ));
        assert!(matches!(
            reg.set("LTSCALE", "nan"),
            Err(SysVarError::BadType { .. })
        ));
        assert!(matches!(reg.set("NOPE", "1"), Err(SysVarError::Unknown(_))));
        // A failed set leaves the old value in place.
        assert_eq!(reg.get("ORTHOMODE").expect("known"), "1");
    }

    #[test]
    fn text_variables_take_any_value() {
        let mut reg = Registry::new();
        reg.set("CLAYER", "Walls").expect("text");
        assert_eq!(reg.get("CLAYER").expect("known"), "Walls");
    }

    #[test]
    fn drawing_values_round_trip_and_profile_values_are_not_saved() {
        let mut reg = Registry::new();
        reg.set("LTSCALE", "2.5").expect("ok");
        reg.set("PICKFIRST", "0").expect("ok");
        let saved = reg.save_drawing();
        assert!(saved.contains("LTSCALE=2.5"));
        assert!(!saved.contains("PICKFIRST"));

        let mut reopened = Registry::new();
        reopened.set("PICKFIRST", "0").expect("profile kept");
        reopened.load_drawing(&saved).expect("loads");
        assert_eq!(reopened.get("LTSCALE").expect("known"), "2.5");
        assert_eq!(reopened.get("PICKFIRST").expect("known"), "0");
        assert_eq!(reopened.save_drawing(), saved);
    }

    #[test]
    fn bad_saved_lines_are_reported() {
        let mut reg = Registry::new();
        assert!(matches!(
            reg.load_drawing("LTSCALE 2"),
            Err(SysVarError::BadSavedLine(_))
        ));
        assert!(matches!(
            reg.load_drawing("LTSCALE=-4"),
            Err(SysVarError::OutOfRange { .. })
        ));
    }

    #[test]
    fn setvar_and_getvar_report_values() {
        let mut reg = Registry::new();
        assert_eq!(setvar(&mut reg, "ltscale 3").expect("ok"), "LTSCALE = 3");
        assert_eq!(getvar(&reg, "LTSCALE").expect("ok"), "3");
        assert!(setvar(&mut reg, "LTSCALE").is_err());
    }
}
