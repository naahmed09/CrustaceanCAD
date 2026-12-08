//! Errors from reading a DWG file.

use crate::bits::BitError;
use std::fmt;

/// Why a DWG file could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DwgError {
    /// The bytes do not start with a DWG version code.
    NotDwg,
    /// The version is a real DWG version this reader does not decode yet.
    UnsupportedVersion(String),
    /// A structure in the file is cut short or inconsistent.
    Corrupt(String),
    /// A bit-level read failed.
    Bits(BitError),
}

impl fmt::Display for DwgError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotDwg => write!(f, "not a DWG file"),
            Self::UnsupportedVersion(v) => write!(
                f,
                "DWG version {v} is not supported yet (supported: AC1018, AC1024, AC1027, AC1032)"
            ),
            Self::Corrupt(m) => write!(f, "damaged DWG file: {m}"),
            Self::Bits(e) => write!(f, "damaged DWG data: {e}"),
        }
    }
}

impl std::error::Error for DwgError {}

impl From<BitError> for DwgError {
    fn from(e: BitError) -> Self {
        Self::Bits(e)
    }
}

pub(crate) fn corrupt<T>(msg: &str) -> Result<T, DwgError> {
    Err(DwgError::Corrupt(msg.to_string()))
}
