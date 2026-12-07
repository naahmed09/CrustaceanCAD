//! WASM plugins (P9.7, partial): a manifest, a capability model, the host's policy, and the load
//! flow that instantiates a module through a [`WasmRuntime`] and registers its commands.
//!
//! Capabilities are denied by default. A plugin's manifest names what it needs, and the host's
//! [`Policy`] decides what it may have. Loading refuses a plugin that needs more than the policy
//! grants, and an instance only sees the capabilities its manifest asked for. Each command the
//! plugin adds is a call into the instance. The instance answers in a line protocol (see
//! [`interpret`]).
//!
//! The runtime is a trait. This crate ships only a test runtime, [`FakeRuntime`], which runs Rust
//! code under a module key and does not sandbox anything. A real sandbox is not added yet:
//! wasmtime on desktop (Apache-2.0, pending dependency and licence review) and the browser's
//! WebAssembly engine on web. Fuel limits are passed through but the test runtime does not
//! enforce them.
//!
//! Not done: a real sandbox and `.wasm` binaries; host imports beyond the capability checks;
//! fuel enforcement; and the web edition.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fmt;
use std::rc::Rc;

use mcad_cmd::{Outcome, Session};

use crate::API_VERSION;

/// What a plugin may ask the host for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Capability {
    /// Read the drawing.
    ReadDrawing,
    /// Change the drawing.
    WriteDrawing,
    /// Add commands to the session.
    RegisterCommands,
    /// Read and write files.
    Filesystem,
    /// Make network requests.
    Network,
}

impl Capability {
    /// The name used in manifests.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Capability::ReadDrawing => "read_drawing",
            Capability::WriteDrawing => "write_drawing",
            Capability::RegisterCommands => "register_commands",
            Capability::Filesystem => "filesystem",
            Capability::Network => "network",
        }
    }

    /// The capability with this manifest name.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        [
            Capability::ReadDrawing,
            Capability::WriteDrawing,
            Capability::RegisterCommands,
            Capability::Filesystem,
            Capability::Network,
        ]
        .into_iter()
        .find(|c| c.name() == s)
    }
}

/// A parsed manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    /// The plugin name.
    pub name: String,
    /// The plugin's version text.
    pub version: String,
    /// The API version the plugin was written for.
    pub api_version: u32,
    /// The capabilities the plugin asks for.
    pub capabilities: BTreeSet<Capability>,
    /// Commands the plugin adds, as (command name, export name) pairs.
    pub commands: Vec<(String, String)>,
}

/// What the host allows. Anything not granted is denied.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Policy {
    granted: BTreeSet<Capability>,
}

impl Policy {
    /// A policy that grants nothing.
    #[must_use]
    pub fn deny_all() -> Self {
        Self::default()
    }

    /// Adds a grant.
    #[must_use]
    pub fn grant(mut self, cap: Capability) -> Self {
        self.granted.insert(cap);
        self
    }

    /// True when `cap` is granted.
    #[must_use]
    pub fn allows(&self, cap: Capability) -> bool {
        self.granted.contains(&cap)
    }
}

/// The capabilities one instance may use: its manifest's request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Grants {
    caps: BTreeSet<Capability>,
}

impl Grants {
    /// True when the instance has `cap`.
    #[must_use]
    pub fn has(&self, cap: Capability) -> bool {
        self.caps.contains(&cap)
    }

    /// Fails with [`WasmError::CapabilityDenied`] unless the instance has `cap`. Host functions
    /// call this before they act.
    ///
    /// # Errors
    ///
    /// Returns [`WasmError::CapabilityDenied`] when the capability is missing.
    pub fn require(&self, cap: Capability) -> Result<(), WasmError> {
        if self.has(cap) {
            Ok(())
        } else {
            Err(WasmError::CapabilityDenied {
                plugin: String::new(),
                capability: cap,
            })
        }
    }
}

/// A running module instance.
pub trait WasmInstance {
    /// Calls an export with the text the user typed. Returns the reply in the line protocol.
    ///
    /// # Errors
    ///
    /// Returns [`WasmError::Runtime`] when the call fails.
    fn call(&mut self, export: &str, input: &str) -> Result<String, WasmError>;
}

/// A runtime that turns module bytes into instances.
pub trait WasmRuntime {
    /// Instantiates `bytes` with the given grants and a fuel limit.
    ///
    /// # Errors
    ///
    /// Returns [`WasmError::Runtime`] when the module cannot be instantiated.
    fn instantiate(
        &mut self,
        bytes: &[u8],
        grants: &Grants,
        max_steps: u64,
    ) -> Result<Box<dyn WasmInstance>, WasmError>;
}

/// Why a WASM plugin was refused or failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WasmError {
    /// The manifest does not parse.
    Manifest(String),
    /// The plugin was written for another API version.
    ApiMismatch {
        /// Expected version.
        expected: u32,
        /// Declared version.
        found: u32,
    },
    /// The plugin asks for a capability the policy does not grant, or an instance used a
    /// capability it does not have.
    CapabilityDenied {
        /// The plugin name (empty when the check happened inside an instance).
        plugin: String,
        /// The capability.
        capability: Capability,
    },
    /// A command clashes with an existing one, or repeats within the plugin.
    CommandConflict {
        /// The plugin name.
        plugin: String,
        /// The command name.
        command: String,
    },
    /// The runtime failed.
    Runtime(String),
}

impl fmt::Display for WasmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WasmError::Manifest(m) => write!(f, "manifest: {m}"),
            WasmError::ApiMismatch { expected, found } => {
                write!(
                    f,
                    "plugin was written for API {found}, host provides {expected}"
                )
            }
            WasmError::CapabilityDenied { plugin, capability } => {
                write!(
                    f,
                    "plugin {plugin} needs the {} capability, which is denied",
                    capability.name()
                )
            }
            WasmError::CommandConflict { plugin, command } => {
                write!(
                    f,
                    "plugin {plugin} adds command {command}, which already exists"
                )
            }
            WasmError::Runtime(m) => write!(f, "runtime: {m}"),
        }
    }
}

impl std::error::Error for WasmError {}

/// Reads a manifest. Each line is `key = value`. Keys: `name`, `version`, `api`, `capability`
/// (repeatable), and `command` (value `NAME export`, repeatable). `#` starts a comment.
///
/// # Errors
///
/// Returns [`WasmError::Manifest`] for an unknown key, an unknown capability, a bad command line,
/// or a missing `name`, `version` or `api`.
pub fn parse_manifest(text: &str) -> Result<Manifest, WasmError> {
    let mut name = None;
    let mut version = None;
    let mut api = None;
    let mut capabilities = BTreeSet::new();
    let mut commands = Vec::new();
    for (n, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .map(|(k, v)| (k.trim(), v.trim()))
            .ok_or_else(|| WasmError::Manifest(format!("line {}: expected key = value", n + 1)))?;
        match key {
            "name" => name = Some(value.to_string()),
            "version" => version = Some(value.to_string()),
            "api" => {
                api = Some(value.parse::<u32>().map_err(|_| {
                    WasmError::Manifest(format!("line {}: api must be a whole number", n + 1))
                })?)
            }
            "capability" => {
                let cap = Capability::parse(value).ok_or_else(|| {
                    WasmError::Manifest(format!("line {}: unknown capability {value}", n + 1))
                })?;
                capabilities.insert(cap);
            }
            "command" => {
                let mut parts = value.split_whitespace();
                match (parts.next(), parts.next(), parts.next()) {
                    (Some(cmd), Some(export), None) => {
                        commands.push((cmd.to_string(), export.to_string()))
                    }
                    _ => {
                        return Err(WasmError::Manifest(format!(
                            "line {}: command needs NAME and export",
                            n + 1
                        )));
                    }
                }
            }
            other => {
                return Err(WasmError::Manifest(format!(
                    "line {}: unknown key {other}",
                    n + 1
                )));
            }
        }
    }
    Ok(Manifest {
        name: name.ok_or_else(|| WasmError::Manifest("name is missing".into()))?,
        version: version.ok_or_else(|| WasmError::Manifest("version is missing".into()))?,
        api_version: api.ok_or_else(|| WasmError::Manifest("api is missing".into()))?,
        capabilities,
        commands,
    })
}

/// Turns one reply from an instance into an outcome. Lines are `push TEXT` (adds TEXT to the
/// session scratch list), `ask PROMPT` (asks for more input), `done`, or `error MESSAGE`. The
/// last `ask` or `error` wins. Without either, the outcome is `Done`.
pub fn interpret(reply: &str, s: &mut Session) -> Outcome {
    let mut outcome = Outcome::Done;
    for line in reply.lines() {
        let line = line.trim_end();
        if let Some(text) = line.strip_prefix("push ") {
            s.scratch().push(text.to_string());
        } else if let Some(prompt) = line.strip_prefix("ask ") {
            outcome = Outcome::Ask(prompt.to_string());
        } else if let Some(msg) = line.strip_prefix("error ") {
            outcome = Outcome::Error(msg.to_string());
        }
    }
    outcome
}

/// Loads WASM plugins into a session.
#[derive(Default)]
pub struct WasmHost;

impl WasmHost {
    /// Loads a plugin: parses its manifest, checks the API version and the policy, checks the
    /// commands, instantiates the module, and registers the commands. Nothing is added unless
    /// every check passes.
    ///
    /// # Errors
    ///
    /// Returns the first failed check as a [`WasmError`].
    pub fn load(
        manifest_text: &str,
        module: &[u8],
        policy: &Policy,
        runtime: &mut dyn WasmRuntime,
        session: &mut Session,
        max_steps: u64,
    ) -> Result<Manifest, WasmError> {
        let manifest = parse_manifest(manifest_text)?;
        if manifest.api_version != API_VERSION {
            return Err(WasmError::ApiMismatch {
                expected: API_VERSION,
                found: manifest.api_version,
            });
        }
        for cap in &manifest.capabilities {
            if !policy.allows(*cap) {
                return Err(WasmError::CapabilityDenied {
                    plugin: manifest.name.clone(),
                    capability: *cap,
                });
            }
        }
        if !manifest.commands.is_empty()
            && !manifest
                .capabilities
                .contains(&Capability::RegisterCommands)
        {
            return Err(WasmError::CapabilityDenied {
                plugin: manifest.name.clone(),
                capability: Capability::RegisterCommands,
            });
        }
        let mut seen = BTreeSet::new();
        for (cmd, _) in &manifest.commands {
            let key = cmd.trim().to_ascii_uppercase();
            if session.has_command(&key) || !seen.insert(key) {
                return Err(WasmError::CommandConflict {
                    plugin: manifest.name.clone(),
                    command: cmd.clone(),
                });
            }
        }
        let grants = Grants {
            caps: manifest.capabilities.clone(),
        };
        let instance = runtime.instantiate(module, &grants, max_steps)?;
        let shared: Rc<RefCell<Box<dyn WasmInstance>>> = Rc::new(RefCell::new(instance));
        for (cmd, export) in &manifest.commands {
            let inst = Rc::clone(&shared);
            let export = export.clone();
            session.register_boxed(cmd, move |s, text| {
                let reply = inst.borrow_mut().call(&export, text);
                match reply {
                    Ok(r) => interpret(&r, s),
                    Err(e) => Outcome::Error(e.to_string()),
                }
            });
        }
        Ok(manifest)
    }
}

type Factory = Rc<dyn Fn(&Grants) -> Box<dyn WasmInstance>>;

/// The test runtime. Module bytes are a key, and the factory for that key is Rust code. It runs
/// no WebAssembly and enforces no limits, so it is for tests and the sample only.
#[derive(Default)]
pub struct FakeRuntime {
    modules: Vec<(Vec<u8>, Factory)>,
}

impl FakeRuntime {
    /// An empty runtime.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Makes `key` instantiate with `factory`.
    pub fn add(
        &mut self,
        key: &[u8],
        factory: impl Fn(&Grants) -> Box<dyn WasmInstance> + 'static,
    ) {
        self.modules.push((key.to_vec(), Rc::new(factory)));
    }
}

impl WasmRuntime for FakeRuntime {
    fn instantiate(
        &mut self,
        bytes: &[u8],
        grants: &Grants,
        _max_steps: u64,
    ) -> Result<Box<dyn WasmInstance>, WasmError> {
        self.modules
            .iter()
            .find(|(k, _)| k.as_slice() == bytes)
            .map(|(_, f)| f(grants))
            .ok_or_else(|| WasmError::Runtime("no such module in the test runtime".into()))
    }
}

/// The sample WASM plugin's module key and manifest.
pub const SAMPLE_MODULE: &[u8] = b"sample-wasm-module-v1";

/// The sample manifest. It adds `SAMPLEWASM`, which asks for a name and keeps it, and
/// `SAMPLEWRITE`, which needs the `write_drawing` capability.
pub const SAMPLE_MANIFEST: &str = "name = sample-wasm\nversion = 0.1.0\napi = 1\ncapability = register_commands\ncommand = SAMPLEWASM hello\ncommand = SAMPLEWRITE write\n";

/// A test runtime with the sample module. `hello` asks for a name and keeps it. `write` checks
/// `write_drawing` and fails without it.
#[must_use]
pub fn sample_runtime() -> FakeRuntime {
    let mut rt = FakeRuntime::new();
    rt.add(SAMPLE_MODULE, |grants| {
        Box::new(SampleInstance {
            grants: grants.clone(),
        })
    });
    rt
}

struct SampleInstance {
    grants: Grants,
}

impl WasmInstance for SampleInstance {
    fn call(&mut self, export: &str, input: &str) -> Result<String, WasmError> {
        match export {
            "hello" => Ok(if input.is_empty() {
                "ask Enter a name:".to_string()
            } else {
                format!("push {input}\ndone")
            }),
            "write" => match self.grants.require(Capability::WriteDrawing) {
                Ok(()) => Ok("done".to_string()),
                Err(_) => Ok("error write_drawing is not granted to sample-wasm".to_string()),
            },
            other => Err(WasmError::Runtime(format!("no export named {other}"))),
        }
    }
}
