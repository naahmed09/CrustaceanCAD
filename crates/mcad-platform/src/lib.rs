//! mcad-platform: traits for services that differ per OS or per browser.
//!
//! Each trait has default methods that return [`PlatformError::Unsupported`], so an app
//! shell implements only what it supports and nothing fails silently (brief §5, "No
//! silent stubs").
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

/// Crate identifier, used by smoke tests and diagnostics.
pub const CRATE_NAME: &str = "mcad-platform";

/// Error returned by platform services.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlatformError {
    /// This edition does not implement the service yet. The string names the operation.
    Unsupported(&'static str),
    /// The service exists but failed, for example a file could not be read.
    Failed(String),
}

impl std::fmt::Display for PlatformError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PlatformError::Unsupported(op) => write!(f, "unsupported on this platform: {op}"),
            PlatformError::Failed(msg) => write!(f, "platform error: {msg}"),
        }
    }
}

impl std::error::Error for PlatformError {}

/// Result alias for platform services.
pub type PlatformResult<T> = Result<T, PlatformError>;

/// Reading and writing files chosen by the user.
pub trait FileSystem {
    /// Reads the full contents of a file.
    fn read(&self, _path: &str) -> PlatformResult<Vec<u8>> {
        Err(PlatformError::Unsupported("FileSystem::read"))
    }
    /// Writes bytes to a file, replacing it.
    fn write(&self, _path: &str, _bytes: &[u8]) -> PlatformResult<()> {
        Err(PlatformError::Unsupported("FileSystem::write"))
    }
}

/// Native open and save dialogs (web: File System Access API).
pub trait FileDialogs {
    /// Asks the user to pick a file to open. `None` means the user cancelled.
    fn pick_open(&self, _filter: &str) -> PlatformResult<Option<String>> {
        Err(PlatformError::Unsupported("FileDialogs::pick_open"))
    }
}

/// System clipboard.
pub trait Clipboard {
    /// Returns clipboard text, if any.
    fn read_text(&self) -> PlatformResult<Option<String>> {
        Err(PlatformError::Unsupported("Clipboard::read_text"))
    }
    /// Replaces clipboard text.
    fn write_text(&self, _text: &str) -> PlatformResult<()> {
        Err(PlatformError::Unsupported("Clipboard::write_text"))
    }
}

/// Input method (IME) for in-place text editing (P6.5). The platform shows the
/// composition (marked) text and commits the final text. No edition implements this yet.
pub trait ImeInput {
    /// Shows `text` as the uncommitted composition at the caret.
    fn set_marked_text(&self, _text: &str) -> PlatformResult<()> {
        Err(PlatformError::Unsupported("ImeInput::set_marked_text"))
    }
    /// Commits `text` and clears the composition.
    fn commit_text(&self, _text: &str) -> PlatformResult<()> {
        Err(PlatformError::Unsupported("ImeInput::commit_text"))
    }
    /// Clears the composition without committing anything.
    fn cancel_marked_text(&self) -> PlatformResult<()> {
        Err(PlatformError::Unsupported("ImeInput::cancel_marked_text"))
    }
}

/// Settings storage: registry or profile for system variables later.
pub trait Settings {
    /// Reads a setting by key.
    fn get(&self, _key: &str) -> PlatformResult<Option<String>> {
        Err(PlatformError::Unsupported("Settings::get"))
    }
    /// Stores a setting.
    fn set(&self, _key: &str, _value: &str) -> PlatformResult<()> {
        Err(PlatformError::Unsupported("Settings::set"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Nothing;
    impl FileSystem for Nothing {}
    impl Clipboard for Nothing {}
    impl Settings for Nothing {}

    #[test]
    fn default_methods_report_unsupported() {
        assert_eq!(
            Nothing.read("a.dxf"),
            Err(PlatformError::Unsupported("FileSystem::read"))
        );
        assert_eq!(
            Nothing.write_text("x"),
            Err(PlatformError::Unsupported("Clipboard::write_text"))
        );
        assert_eq!(
            Nothing.get("k"),
            Err(PlatformError::Unsupported("Settings::get"))
        );
    }

    #[test]
    fn error_messages_name_the_operation() {
        let msg = PlatformError::Unsupported("FileDialogs::pick_open").to_string();
        assert!(msg.contains("pick_open"));
    }
}
