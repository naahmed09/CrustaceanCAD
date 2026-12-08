//! Cloud storage for open and save (P11.5, partial).
//!
//! The application talks to a [`CloudStorage`] trait, and each edition supplies the provider
//! behind it. This module holds the parts that do not depend on a provider:
//!
//! - [`CloudPath`]: a document address such as `box:/projects/site.dxf`. The provider name is
//!   lower case letters, digits and `-`. The path must be absolute, with no empty, `.` or `..`
//!   segments and no backslashes, so a document cannot escape its folder.
//! - [`Revision`]: an opaque version token the provider returns with each read and write.
//! - [`open_document`] and [`save_document`]: save uses the revision from the open. If the
//!   document changed in the meantime, the save is refused with [`CloudError::Conflict`] and
//!   nothing is overwritten.
//! - [`VirtualCloud`]: an in-memory provider for tests. It can be taken offline per provider.
//!
//! No real provider is implemented. Each trait method reports `Unsupported` by default, as the
//! other platform traits do. Provider SDKs, sign-in and token storage are not in this crate, so
//! they are not checked here against any live service.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// A document in a cloud provider, parsed from `provider:/path`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudPath {
    provider: String,
    path: String,
}

impl CloudPath {
    /// Parses `provider:/path`.
    ///
    /// # Errors
    /// [`CloudError::BadPath`] when the provider name is empty or has other characters, when the
    /// path is not absolute, or when it has an empty, `.` or `..` segment or a backslash.
    pub fn parse(text: &str) -> Result<Self, CloudError> {
        let bad = |why: &str| CloudError::BadPath(format!("{text:?}: {why}"));
        let (provider, path) = text
            .split_once(":/")
            .ok_or_else(|| bad("expected provider:/path"))?;
        if provider.is_empty()
            || !provider
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            return Err(bad(
                "the provider name must be lower case letters, digits or -",
            ));
        }
        if path.contains('\\') {
            return Err(bad("use / in paths, not \\"));
        }
        if path.is_empty()
            || path
                .split('/')
                .any(|s| s.is_empty() || s == "." || s == "..")
        {
            return Err(bad("the path has an empty, . or .. segment"));
        }
        Ok(Self {
            provider: provider.to_string(),
            path: format!("/{path}"),
        })
    }

    /// The provider name, such as `box`.
    #[must_use]
    pub fn provider(&self) -> &str {
        &self.provider
    }

    /// The absolute path within the provider, starting with `/`.
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }
}

impl fmt::Display for CloudPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.provider, self.path)
    }
}

/// An opaque version token for a stored document. Equal tokens mean the same stored bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Revision(pub u64);

/// Why a cloud operation was refused or failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloudError {
    /// The address is not `provider:/path` in the form [`CloudPath::parse`] accepts.
    BadPath(String),
    /// No provider with this name is connected.
    UnknownProvider(String),
    /// The provider is connected but offline, or its sign-in has expired.
    Unavailable(String),
    /// No document at this address.
    NotFound(String),
    /// The document changed since it was opened. The save was not done.
    Conflict {
        /// The document's address.
        path: String,
        /// The revision now stored.
        current: Revision,
    },
    /// This edition does not implement the operation.
    Unsupported(&'static str),
}

impl fmt::Display for CloudError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CloudError::BadPath(m) => write!(f, "bad cloud path {m}"),
            CloudError::UnknownProvider(p) => write!(f, "no cloud provider named {p} is connected"),
            CloudError::Unavailable(p) => write!(f, "cloud provider {p} is unavailable"),
            CloudError::NotFound(p) => write!(f, "no document at {p}"),
            CloudError::Conflict { path, .. } => {
                write!(
                    f,
                    "{path} changed since it was opened; the save was not done"
                )
            }
            CloudError::Unsupported(op) => write!(f, "unsupported on this platform: {op}"),
        }
    }
}

impl std::error::Error for CloudError {}

/// Result alias for cloud operations.
pub type CloudResult<T> = Result<T, CloudError>;

/// Read and write documents in cloud providers. Each method defaults to `Unsupported`.
pub trait CloudStorage {
    /// Reads a document and the revision it has now.
    fn read(&self, _path: &CloudPath) -> CloudResult<(Vec<u8>, Revision)> {
        Err(CloudError::Unsupported("CloudStorage::read"))
    }
    /// Writes a document. When `expected` is given, the write happens only if the stored
    /// revision still equals it. Returns the new revision.
    fn write(
        &self,
        _path: &CloudPath,
        _bytes: &[u8],
        _expected: Option<Revision>,
    ) -> CloudResult<Revision> {
        Err(CloudError::Unsupported("CloudStorage::write"))
    }
}

/// Opens a document. Returns its bytes and the revision to pass back when saving.
///
/// # Errors
/// Any error from [`CloudStorage::read`].
pub fn open_document(
    store: &dyn CloudStorage,
    path: &CloudPath,
) -> CloudResult<(Vec<u8>, Revision)> {
    store.read(path)
}

/// Saves a document that was opened at `opened`. Pass `None` for a new document, which must
/// not already exist.
///
/// # Errors
/// [`CloudError::Conflict`] when the stored revision differs from `opened`, and any error from
/// [`CloudStorage::write`].
pub fn save_document(
    store: &dyn CloudStorage,
    path: &CloudPath,
    bytes: &[u8],
    opened: Option<Revision>,
) -> CloudResult<Revision> {
    store.write(path, bytes, opened)
}

/// Stored documents of one provider, by path, each with its bytes and revision.
type Documents = BTreeMap<String, (Vec<u8>, Revision)>;

/// An in-memory provider for tests. It stands in for a real provider and keeps every stored
/// document with its revision. Each provider can be set offline.
#[derive(Debug, Default)]
pub struct VirtualCloud {
    providers: RefCell<BTreeMap<String, Documents>>,
    offline: RefCell<BTreeSet<String>>,
    next: RefCell<u64>,
}

impl VirtualCloud {
    /// An empty virtual cloud with no providers connected.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Connects a provider, so its documents can be used.
    pub fn connect(&self, provider: &str) {
        self.providers
            .borrow_mut()
            .entry(provider.to_string())
            .or_default();
    }

    /// Sets a provider offline or back online.
    pub fn set_offline(&self, provider: &str, offline: bool) {
        let mut set = self.offline.borrow_mut();
        if offline {
            set.insert(provider.to_string());
        } else {
            set.remove(provider);
        }
    }

    /// Returns the stored bytes at an address, with no revision check. Test helper.
    #[must_use]
    pub fn stored(&self, path: &CloudPath) -> Option<Vec<u8>> {
        self.providers
            .borrow()
            .get(path.provider())?
            .get(path.path())
            .map(|(b, _)| b.clone())
    }

    /// Checks that the provider is connected and online, and returns nothing on success.
    fn check(&self, provider: &str) -> CloudResult<()> {
        if !self.providers.borrow().contains_key(provider) {
            return Err(CloudError::UnknownProvider(provider.to_string()));
        }
        if self.offline.borrow().contains(provider) {
            return Err(CloudError::Unavailable(provider.to_string()));
        }
        Ok(())
    }

    fn new_revision(&self) -> Revision {
        let mut n = self.next.borrow_mut();
        *n += 1;
        Revision(*n)
    }
}

impl CloudStorage for VirtualCloud {
    fn read(&self, path: &CloudPath) -> CloudResult<(Vec<u8>, Revision)> {
        self.check(path.provider())?;
        self.providers
            .borrow()
            .get(path.provider())
            .and_then(|docs| docs.get(path.path()))
            .cloned()
            .ok_or_else(|| CloudError::NotFound(path.to_string()))
    }

    fn write(
        &self,
        path: &CloudPath,
        bytes: &[u8],
        expected: Option<Revision>,
    ) -> CloudResult<Revision> {
        self.check(path.provider())?;
        let current = self
            .providers
            .borrow()
            .get(path.provider())
            .and_then(|docs| docs.get(path.path()))
            .map(|(_, r)| *r);
        match (expected, current) {
            // Opened at a revision, and it is still the stored one.
            (Some(e), Some(c)) if e == c => {}
            // A new document, and nothing is stored there yet.
            (None, None) => {}
            // Opened at a revision, but the document has since been removed.
            (Some(_), None) => return Err(CloudError::NotFound(path.to_string())),
            // Anything else is a change this save would overwrite, or a new save over an
            // existing document.
            (_, Some(c)) => {
                return Err(CloudError::Conflict {
                    path: path.to_string(),
                    current: c,
                });
            }
        }
        let rev = self.new_revision();
        self.providers
            .borrow_mut()
            .entry(path.provider().to_string())
            .or_default()
            .insert(path.path().to_string(), (bytes.to_vec(), rev));
        Ok(rev)
    }
}
