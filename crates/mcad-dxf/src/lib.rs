//! mcad-dxf: DXF reader and writer, ASCII (P1.7) and binary (P1.8), and the ASCII/binary
//! writers (P1.9). Parsers never panic: malformed input becomes an error or a report entry.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

pub mod ascii;
pub mod binary;
pub mod pairs;
pub mod reader;
pub mod writer;

/// Crate identifier, used by smoke tests and diagnostics.
pub const CRATE_NAME: &str = "mcad-dxf";
