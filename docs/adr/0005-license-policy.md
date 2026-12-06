# ADR-0005: Dependency and license policy

Status: accepted (2026-12-06, under the approved plan's P0.2)

## Context
The brief allows only permissively licensed crates (MIT, Apache-2.0, BSD, Zlib) and forbids copying GPL code. Every dependency must be recorded in `docs/LICENSES.md`.

## Decision
- `deny.toml` allows MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause and Zlib. Any other license fails `cargo deny check`.
- GPL, LGPL, AGPL and MPL are not on the allowlist.
- Only crates.io is an allowed source. Git dependencies are denied until an ADR allows them.
- New dependencies over an agreed size or transitive-count threshold need the person's approval first.

## Open
- Some core crates use ISC, Unicode-3.0 or BSL-1.0. They are not allowed yet. The plan proposes adding them; that change is waiting for approval.

## Consequences
The first dependency that needs one of those licenses will fail CI until the allowlist is amended by a new ADR.

## Amendment (2026-12-06)
Unicode-3.0 is added to the allowlist, approved by naahmed09 for the windowing and GPU stack (winit, wgpu). Unicode-3.0 is permissive; it was not in the brief's original list.

## Amendment 2 (2026-12-06)
ISC and CC0-1.0 are added to the allowlist, approved by naahmed09 (libloading and hexf-parse, pulled in by the wgpu stack). Both are permissive.
