//! mcad-dwg: DWG reader (AC1024 and later: container, object map, model-space entities) and
//! format sniffing. The writer is not built yet.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

pub mod bits;
pub mod container;
pub mod entities;
pub mod error;
pub mod lz77;
pub mod objbuild;
pub mod objects;
pub mod raw;
pub mod read;
pub mod version;
pub mod write;
pub mod write_container;

pub use error::DwgError;
pub use read::{DwgReport, read_dwg};

/// Crate identifier, used by smoke tests and diagnostics.
pub const CRATE_NAME: &str = "mcad-dwg";

/// Which CAD file family a byte sequence appears to belong to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileKind {
    /// A DWG drawing, with its 6-byte version code such as `AC1032`.
    Dwg {
        /// Version code such as `AC1032`.
        version: String,
    },
    /// A binary DXF file.
    DxfBinary,
    /// An ASCII DXF file.
    DxfAscii,
    /// Anything else.
    Unknown,
}

/// The DWG version codes the format defines, from R13 through AC1032.
pub const KNOWN_DWG_VERSIONS: &[&str] = &[
    "AC1009", "AC1012", "AC1014", "AC1015", "AC1018", "AC1021", "AC1024", "AC1027", "AC1032",
];

const BINARY_DXF_SENTINEL: &[u8] = b"AutoCAD Binary DXF\r\n\x1a\0";

/// Identifies the file family from its first bytes. Never panics on any input.
pub fn sniff(bytes: &[u8]) -> FileKind {
    if let Some(head) = bytes.get(..6) {
        if let Ok(code) = std::str::from_utf8(head) {
            if KNOWN_DWG_VERSIONS.contains(&code) {
                return FileKind::Dwg {
                    version: code.to_string(),
                };
            }
        }
    }
    if bytes.starts_with(BINARY_DXF_SENTINEL) {
        return FileKind::DxfBinary;
    }
    // ASCII DXF starts with group code 0 followed by SECTION or another record name.
    let text = match std::str::from_utf8(bytes.get(..bytes.len().min(256)).unwrap_or(&[])) {
        Ok(t) => t,
        Err(_) => return FileKind::Unknown,
    };
    let mut lines = text.lines().map(str::trim);
    if lines.next() == Some("0") && lines.next().is_some_and(|l| !l.is_empty()) {
        return FileKind::DxfAscii;
    }
    FileKind::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crate_name_is_set() {
        assert!(!CRATE_NAME.is_empty());
    }

    #[test]
    fn recognises_dwg_versions() {
        assert_eq!(
            sniff(b"AC1032\0\0\0"),
            FileKind::Dwg {
                version: "AC1032".into()
            }
        );
        assert_eq!(
            sniff(b"AC1009"),
            FileKind::Dwg {
                version: "AC1009".into()
            }
        );
    }

    #[test]
    #[allow(clippy::expect_used)]
    fn recognises_real_ac1032_sample() {
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/corpus/dwg/drawing-sample-ac1032.dwg"
        ))
        .expect("corpus sample present");
        assert_eq!(
            sniff(&bytes),
            FileKind::Dwg {
                version: "AC1032".into()
            }
        );
    }

    #[test]
    fn rejects_unknown_dwg_version() {
        assert_eq!(sniff(b"AC9999"), FileKind::Unknown);
    }

    #[test]
    fn recognises_binary_dxf() {
        assert_eq!(sniff(BINARY_DXF_SENTINEL), FileKind::DxfBinary);
    }

    #[test]
    #[allow(clippy::expect_used)]
    fn recognises_ascii_dxf_in_seed_corpus() {
        let text = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/corpus/seed/one-line.dxf"
        ))
        .expect("seed file present");
        assert_eq!(sniff(&text), FileKind::DxfAscii);
    }

    #[test]
    fn garbage_and_empty_input_are_unknown() {
        assert_eq!(sniff(b""), FileKind::Unknown);
        assert_eq!(sniff(&[0xff, 0xfe, 0x00, 0x01]), FileKind::Unknown);
        assert_eq!(sniff(b"hello world"), FileKind::Unknown);
    }
}
