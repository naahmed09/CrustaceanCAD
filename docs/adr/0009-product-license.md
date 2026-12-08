# ADR-0009: Product license (placeholder)

Status: accepted as a placeholder (2026-12-06), open for review

## Context
The plan left the product license as an open question. Phase 0 needs a value in `Cargo.toml` and a `LICENSE` file.

## Decision
CrustaceanCAD is proprietary, all rights reserved, until the owner chooses otherwise. Crates are marked `LicenseRef-Proprietary` and exempt from the dependency policy's own-crate check.

## Consequences
Easy to change before any public release. Choosing an open-source license later means re-checking every dependency against it.
