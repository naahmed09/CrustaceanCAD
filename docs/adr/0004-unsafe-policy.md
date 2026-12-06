# ADR-0004: unsafe policy

Status: accepted

## Context
The brief forbids unsafe code outside clearly marked FFI and platform modules.

## Decision
`unsafe_code` is denied at the workspace level. A module that needs it adds a narrow `#[allow(unsafe_code)]` with a `// SAFETY:` comment on every block. Parser crates also deny `unwrap`, `expect`, `panic` and direct indexing (set in each crate's `lib.rs`).

## Consequences
Reviewers can grep for `allow(unsafe_code)` to audit unsafe use.
