//! Browser entry point for CrustaceanCAD: the full shell (`mcad_app::App`) drawn into the page canvas.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[cfg(target_arch = "wasm32")]
mod web;

#[cfg(target_arch = "wasm32")]
pub use web::{mount_and_draw_once, start};
