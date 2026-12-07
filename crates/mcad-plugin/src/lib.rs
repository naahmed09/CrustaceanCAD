//! The Rust plugin API (P9.6, partial).
//!
//! A plugin is a Rust type that implements [`Plugin`]. It names itself and the API version it was
//! written for, and it adds commands through a [`Registrar`]. A [`PluginHost`] loads plugins into
//! a command [`Session`]. Loading checks the API version, rejects duplicate plugin names, and
//! refuses a command that clashes with an existing one. A plugin that fails any check adds
//! nothing, so loading is all or nothing.
//!
//! Plugins are compiled into the application and registered by the host. That is how loading
//! works on desktop here. Loading a compiled library at run time would need `unsafe` code (to call
//! into a `dlopen`-style loader), and the workspace forbids `unsafe` outside the platform layer,
//! so it needs a decision first. See the STATUS entry for P9.6.
//!
//! Not done: dynamic library loading, the WASM plugin runtime (P9.7), reactors (P9.8), plugin
//! settings and LISP access to plugins.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashSet;
use std::fmt;

pub use mcad_cmd::{BoxedHandler, Handler, Outcome, Session};

pub mod sample;
pub mod wasm;

/// The plugin API version this crate provides. A plugin must declare the same version.
pub const API_VERSION: u32 = 1;

/// What a plugin says about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginInfo {
    /// The plugin name. It must be unique in a host.
    pub name: String,
    /// The plugin's own version text.
    pub version: String,
    /// The API version the plugin was written for.
    pub api_version: u32,
}

/// A plugin. Implement this on a type and pass it to [`PluginHost::load`].
pub trait Plugin {
    /// The plugin's name, version and API version.
    fn info(&self) -> PluginInfo;

    /// Adds the plugin's commands to `reg`.
    fn register(&self, reg: &mut Registrar);
}

/// Collects the commands a plugin adds.
#[derive(Default)]
pub struct Registrar {
    commands: Vec<(String, Handler)>,
}

impl Registrar {
    /// Adds a command under `name`. The name is matched without regard to case.
    pub fn command(&mut self, name: &str, handler: Handler) {
        self.commands.push((name.to_string(), handler));
    }
}

/// Why a plugin was not loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginError {
    /// The plugin's name is empty.
    EmptyName,
    /// The plugin was written for another API version.
    ApiMismatch {
        /// The plugin name.
        plugin: String,
        /// The version this host provides.
        expected: u32,
        /// The version the plugin declared.
        found: u32,
    },
    /// A plugin with this name is already loaded.
    DuplicatePlugin(String),
    /// A command the plugin adds already exists, or appears twice in the plugin.
    CommandConflict {
        /// The plugin name.
        plugin: String,
        /// The command name that clashes.
        command: String,
    },
}

impl fmt::Display for PluginError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PluginError::EmptyName => write!(f, "plugin name is empty"),
            PluginError::ApiMismatch {
                plugin,
                expected,
                found,
            } => write!(
                f,
                "plugin {plugin} was written for API {found}, this host provides API {expected}"
            ),
            PluginError::DuplicatePlugin(p) => write!(f, "plugin {p} is already loaded"),
            PluginError::CommandConflict { plugin, command } => {
                write!(
                    f,
                    "plugin {plugin} adds command {command}, which already exists"
                )
            }
        }
    }
}

impl std::error::Error for PluginError {}

/// Loads plugins into a command session.
#[derive(Default)]
pub struct PluginHost {
    loaded: Vec<PluginInfo>,
}

impl PluginHost {
    /// An empty host.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Loads `plugin` into `session`. Nothing is added unless every check passes.
    ///
    /// # Errors
    ///
    /// Returns the first failed check as a [`PluginError`].
    pub fn load(&mut self, plugin: &dyn Plugin, session: &mut Session) -> Result<(), PluginError> {
        let info = plugin.info();
        if info.name.trim().is_empty() {
            return Err(PluginError::EmptyName);
        }
        if info.api_version != API_VERSION {
            return Err(PluginError::ApiMismatch {
                plugin: info.name,
                expected: API_VERSION,
                found: info.api_version,
            });
        }
        if self.loaded.iter().any(|p| p.name == info.name) {
            return Err(PluginError::DuplicatePlugin(info.name));
        }
        let mut reg = Registrar::default();
        plugin.register(&mut reg);
        let mut seen = HashSet::new();
        for (name, _) in &reg.commands {
            let key = name.trim().to_ascii_uppercase();
            if session.has_command(&key) || !seen.insert(key) {
                return Err(PluginError::CommandConflict {
                    plugin: info.name,
                    command: name.clone(),
                });
            }
        }
        for (name, handler) in reg.commands {
            session.register(&name, handler);
        }
        self.loaded.push(info);
        Ok(())
    }

    /// The plugins loaded so far, in load order.
    #[must_use]
    pub fn loaded(&self) -> &[PluginInfo] {
        &self.loaded
    }
}
