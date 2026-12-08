//! DWG versions this crate reads, and what differs between them.
//!
//! Only AC1032 is checked against real files. The other versions follow the public ODA
//! specification and are **unverified** until a sample of each is available.

/// A DWG release that shares the AC1018 file container.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Version {
    /// AC1018, AutoCAD 2004.
    R2004,
    /// AC1024, 2010.
    R2010,
    /// AC1027, 2013.
    R2013,
    /// AC1032, 2018.
    R2018,
}

impl Version {
    /// The version for a file's six-character code.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "AC1018" => Some(Self::R2004),
            "AC1024" => Some(Self::R2010),
            "AC1027" => Some(Self::R2013),
            "AC1032" => Some(Self::R2018),
            _ => None,
        }
    }

    /// The six-character code.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::R2004 => "AC1018",
            Self::R2010 => "AC1024",
            Self::R2013 => "AC1027",
            Self::R2018 => "AC1032",
        }
    }

    /// Objects carry the size of their handle stream and a separate UTF-16 string stream.
    #[must_use]
    pub fn has_string_stream(self) -> bool {
        self >= Self::R2010
    }

    /// Objects carry a "has binary data" flag after the extension dictionary flag.
    #[must_use]
    pub fn has_ds_flag(self) -> bool {
        self >= Self::R2013
    }
}
